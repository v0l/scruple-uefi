use alloc::vec;
use alloc::vec::Vec;

use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;
use uefi::boot::{self, ScopedProtocol};
use uefi::proto::network::snp::{NetworkState, ReceiveFlags, SimpleNetwork};

pub struct SnpDevice {
    snp: ScopedProtocol<SimpleNetwork>,
    mtu: usize,
    mac: [u8; 6],
}

fn net_step(text: &str) {
    net_mark(text);
    let _ = crate::dash_run::pump(true);
}

fn net_mark(text: &str) {
    let _ = crate::stats::with(|s| s.status = alloc::format!("{text}..."));
    say!("net: {text}");
    crate::guard::breadcrumb(&alloc::format!("net: {text}"));
}

impl SnpDevice {
    pub fn open() -> uefi::Result<Self> {
        net_step("looking for network handles");
        let mut handles = boot::find_handles::<SimpleNetwork>().unwrap_or_default();
        say!("net: {} network handle(s) before connecting anything", handles.len());
        for d in network_pci_devices() {
            say!("net: pci network device {} at {}", d.id, d.path);
        }
        if handles.is_empty() {
            net_step("no handle yet, connecting all firmware drivers");
            connect_all();
            net_mark("drivers connected, no drawing until the handles are read");
            handles = boot::find_handles::<SimpleNetwork>().unwrap_or_default();
            net_mark(&alloc::format!("found {} network handle(s) after connecting", handles.len()));
        }
        if handles.is_empty() {
            list_pci_nics();
            return Err(uefi::Error::from(uefi::Status::NOT_FOUND));
        }
        say!("net: {} network handle(s)", handles.len());
        let mut last = uefi::Error::from(uefi::Status::NOT_FOUND);
        for (i, handle) in handles.into_iter().enumerate() {
            match Self::try_handle(i, handle) {
                Ok(dev) => return Ok(dev),
                Err(e) => {
                    say!("net[{i}]: rejected: {:?}", e.status());
                    last = e;
                }
            }
        }
        Err(last)
    }

    fn try_handle(i: usize, handle: uefi::Handle) -> uefi::Result<Self> {
        net_mark(&alloc::format!("opening handle {i}"));
        let mut snp = boot::open_protocol_exclusive::<SimpleNetwork>(handle).map_err(|e| {
            say!("net[{i}]: exclusive open failed {:?}", e.status());
            e
        })?;
        {
            let m = snp.mode();
            let a = m.current_address.0;
            say!(
                "net[{i}]: state {:?} mac {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} media_detect {} media {}",
                m.state, a[0], a[1], a[2], a[3], a[4], a[5],
                bool::from(m.media_present_supported), bool::from(m.media_present)
            );
        }
        if snp.mode().state == NetworkState::STOPPED {
            net_mark(&alloc::format!("starting handle {i}"));
            snp.start().map_err(|e| {
                say!("net[{i}]: start failed {:?}", e.status());
                e
            })?;
        }
        if snp.mode().state == NetworkState::STARTED {
            net_mark(&alloc::format!("initializing handle {i}"));
            snp.initialize(0, 0).map_err(|e| {
                say!("net[{i}]: initialize failed {:?}", e.status());
                e
            })?;
        }
        let mask = snp.mode().receive_filter_mask;
        net_mark(&alloc::format!("setting receive filters on handle {i}"));
        let wanted = (ReceiveFlags::UNICAST | ReceiveFlags::BROADCAST | ReceiveFlags::PROMISCUOUS).bits() & mask;
        if let Err(e) = snp.receive_filters(ReceiveFlags::from_bits_truncate(wanted), ReceiveFlags::empty(), false, None) {
            say!("net[{i}]: receive_filters {:?}, continuing", e.status());
            let basic = (ReceiveFlags::UNICAST | ReceiveFlags::BROADCAST).bits() & mask;
            if let Err(e2) = snp.receive_filters(ReceiveFlags::from_bits_truncate(basic), ReceiveFlags::empty(), false, None) {
                say!("net[{i}]: receive_filters retry {:?}, continuing", e2.status());
            }
        }
        let mode = snp.mode();
        let mut mac = [0u8; 6];
        mac.copy_from_slice(&mode.current_address.0[..6]);
        let mtu = (mode.max_packet_size as usize).max(1500);
        Ok(Self { snp, mtu, mac })
    }

    pub fn mac(&self) -> [u8; 6] {
        self.mac
    }

    pub fn media_present(&self) -> bool {
        self.snp.mode().media_present.into()
    }
}

pub fn open_shared<P: uefi::proto::ProtocolPointer + ?Sized>(handle: uefi::Handle) -> uefi::Result<ScopedProtocol<P>> {
    unsafe {
        boot::open_protocol::<P>(
            boot::OpenProtocolParams { handle, agent: boot::image_handle(), controller: None },
            boot::OpenProtocolAttributes::GetProtocol,
        )
    }
}

fn path_text(h: uefi::Handle) -> alloc::string::String {
    open_shared::<uefi::proto::device_path::DevicePath>(h)
        .map(|p| alloc::format!("{}", &*p))
        .unwrap_or_default()
}

#[derive(Debug)]
#[repr(transparent)]
#[uefi::proto::unsafe_protocol(uefi_raw::protocol::pci::io::PciIoProtocol::GUID)]
struct PciIo(uefi_raw::protocol::pci::io::PciIoProtocol);

const PCI_CLASS_NETWORK: u8 = 0x02;

fn pci_config_u32(io: &mut PciIo, offset: u32) -> Option<u32> {
    use uefi_raw::protocol::pci::io::PciIoProtocolWidth;
    let mut word: u32 = 0;
    let this: *mut uefi_raw::protocol::pci::io::PciIoProtocol = &mut io.0;
    let status = unsafe {
        ((*this).pci.read)(this, PciIoProtocolWidth::UINT32, offset, 1, (&mut word as *mut u32).cast())
    };
    if status.is_success() { Some(word) } else { None }
}

struct NetPci {
    handle: uefi::Handle,
    id: alloc::string::String,
    path: alloc::string::String,
}

fn pci_location(io: &mut PciIo) -> alloc::string::String {
    let this: *mut uefi_raw::protocol::pci::io::PciIoProtocol = &mut io.0;
    let (mut seg, mut bus, mut dev, mut fun) = (0usize, 0usize, 0usize, 0usize);
    let status = unsafe { ((*this).get_location)(this, &mut seg, &mut bus, &mut dev, &mut fun) };
    if status.is_success() {
        alloc::format!("{seg:x}:{bus:02x}:{dev:02x}.{fun}")
    } else {
        alloc::string::String::from("unknown location")
    }
}

fn network_pci_devices() -> Vec<NetPci> {
    let mut out = Vec::new();
    let handles = boot::find_handles::<PciIo>().unwrap_or_default();
    say!("net: scanning {} PCI device handle(s)", handles.len());
    for (n, h) in handles.into_iter().enumerate() {
        crate::bootlog::line(&alloc::format!("net: scan {n}: opening the pci protocol"));
        let Ok(mut io) = open_shared::<PciIo>(h) else {
            crate::bootlog::line(&alloc::format!("net: scan {n}: cannot open"));
            continue;
        };
        crate::bootlog::line(&alloc::format!("net: scan {n}: reading location"));
        let location = pci_location(&mut io);
        crate::bootlog::line(&alloc::format!("net: scan {n}: at {location}, reading class"));
        let Some(class_word) = pci_config_u32(&mut io, 8) else {
            crate::bootlog::line(&alloc::format!("net: scan {n}: class read failed"));
            continue;
        };
        crate::bootlog::line(&alloc::format!("net: scan {n}: class {:#04x}", class_word >> 24));
        if (class_word >> 24) as u8 != PCI_CLASS_NETWORK {
            continue;
        }
        crate::bootlog::line("net: scan: reading id");
        let Some(id_word) = pci_config_u32(&mut io, 0) else { continue };
        let id = crate::safe::pci_id((id_word & 0xffff) as u16, (id_word >> 16) as u16);
        out.push(NetPci { handle: h, id, path: location });
    }
    out
}

fn network_handle_count() -> usize {
    boot::find_handles::<SimpleNetwork>().map(|h| h.len()).unwrap_or(0)
}

fn connect_network_controllers() -> usize {
    let disabled = crate::guard::disabled_features();
    let devices = network_pci_devices();
    say!("net: {} PCI network controller(s) found", devices.len());
    for d in &devices {
        say!("net: pci {} at {}", d.id, d.path);
    }
    let mut connected = 0;
    for d in &devices {
        if crate::safe::has(&disabled, &crate::safe::pci_skip_feature(&d.id)) {
            say!("net: skipping pci {}, an earlier boot died connecting it. Delete saved settings to try again", d.id);
            continue;
        }
        crate::guard::risky(&crate::safe::pci_step(&d.id), || {
            let _ = boot::connect_controller(d.handle, &[], None, true);
        });
        connected += 1;
        let handles = network_handle_count();
        say!("net: after connecting pci {}: {} network handle(s)", d.id, handles);
        if handles > 0 {
            break;
        }
    }
    connected
}

fn connect_all() {
    let n = connect_network_controllers();
    say!("net: connected {n} PCI network controller(s)");
}

fn list_pci_nics() {
    use uefi::proto::pci::root_bridge::PciRootBridgeIo;
    use uefi::proto::pci::PciIoAddress;
    let Ok(handles) = boot::find_handles::<PciRootBridgeIo>() else {
        say!("net: no PCI root bridge access");
        return;
    };
    let mut found = 0;
    for h in handles {
        let Ok(mut rb) = boot::open_protocol_exclusive::<PciRootBridgeIo>(h) else { continue };
        let Ok(tree) = rb.enumerate() else { continue };
        let addrs: Vec<PciIoAddress> = tree.iter().copied().collect();
        for a in addrs {
            let mut id = a;
            id.reg = 0;
            let mut cls = a;
            cls.reg = 8;
            let (Ok(idv), Ok(clv)) = (rb.pci().read_one::<u32>(id), rb.pci().read_one::<u32>(cls)) else { continue };
            if (clv >> 24) as u8 == 0x02 {
                found += 1;
                say!("net: pci nic {:02x}:{:02x}.{} vendor {:04x} device {:04x}", a.bus, a.dev, a.fun, idv & 0xffff, idv >> 16);
            }
        }
    }
    if found == 0 {
        say!("net: no PCI network controllers found");
    }
}

pub struct SnpRx(Vec<u8>);

pub struct SnpTx<'a>(&'a mut ScopedProtocol<SimpleNetwork>);

impl RxToken for SnpRx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl<'a> TxToken for SnpTx<'a> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut buf = vec![0u8; len];
        let r = f(&mut buf);
        let _ = self.0.transmit_blocking(0, &mut buf, None, None, None);
        r
    }
}

impl Device for SnpDevice {
    type RxToken<'a> = SnpRx;
    type TxToken<'a> = SnpTx<'a>;

    fn receive(&mut self, _timestamp: Instant) -> Option<(SnpRx, SnpTx<'_>)> {
        let mut buf = vec![0u8; self.mtu + 64];
        match self.snp.receive(&mut buf, None, None, None, None) {
            Ok(n) => {
                buf.truncate(n);
                Some((SnpRx(buf), SnpTx(&mut self.snp)))
            }
            Err(_) => None,
        }
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<SnpTx<'_>> {
        Some(SnpTx(&mut self.snp))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = self.mtu + 14;
        caps
    }
}