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

impl SnpDevice {
    pub fn open() -> uefi::Result<Self> {
        let mut handles = boot::find_handles::<SimpleNetwork>().unwrap_or_default();
        if handles.is_empty() {
            uefi::println!("net: no network handle yet, connecting all firmware drivers");
            connect_all();
            handles = boot::find_handles::<SimpleNetwork>().unwrap_or_default();
        }
        if handles.is_empty() {
            list_pci_nics();
            return Err(uefi::Error::from(uefi::Status::NOT_FOUND));
        }
        uefi::println!("net: {} network handle(s)", handles.len());
        let mut last = uefi::Error::from(uefi::Status::NOT_FOUND);
        for (i, handle) in handles.into_iter().enumerate() {
            match Self::try_handle(i, handle) {
                Ok(dev) => return Ok(dev),
                Err(e) => {
                    uefi::println!("net[{i}]: rejected: {:?}", e.status());
                    last = e;
                }
            }
        }
        Err(last)
    }

    fn try_handle(i: usize, handle: uefi::Handle) -> uefi::Result<Self> {
        let mut snp = boot::open_protocol_exclusive::<SimpleNetwork>(handle).map_err(|e| {
            uefi::println!("net[{i}]: exclusive open failed {:?}", e.status());
            e
        })?;
        {
            let m = snp.mode();
            let a = m.current_address.0;
            uefi::println!(
                "net[{i}]: state {:?} mac {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} media_detect {} media {}",
                m.state, a[0], a[1], a[2], a[3], a[4], a[5],
                bool::from(m.media_present_supported), bool::from(m.media_present)
            );
        }
        if snp.mode().state == NetworkState::STOPPED {
            snp.start().map_err(|e| {
                uefi::println!("net[{i}]: start failed {:?}", e.status());
                e
            })?;
        }
        if snp.mode().state == NetworkState::STARTED {
            snp.initialize(0, 0).map_err(|e| {
                uefi::println!("net[{i}]: initialize failed {:?}", e.status());
                e
            })?;
        }
        let mask = snp.mode().receive_filter_mask;
        let wanted = (ReceiveFlags::UNICAST | ReceiveFlags::BROADCAST | ReceiveFlags::PROMISCUOUS).bits() & mask;
        if let Err(e) = snp.receive_filters(ReceiveFlags::from_bits_truncate(wanted), ReceiveFlags::empty(), false, None) {
            uefi::println!("net[{i}]: receive_filters {:?}, continuing", e.status());
            let basic = (ReceiveFlags::UNICAST | ReceiveFlags::BROADCAST).bits() & mask;
            if let Err(e2) = snp.receive_filters(ReceiveFlags::from_bits_truncate(basic), ReceiveFlags::empty(), false, None) {
                uefi::println!("net[{i}]: receive_filters retry {:?}, continuing", e2.status());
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

fn connect_all() {
    if let Ok(all) = boot::locate_handle_buffer(boot::SearchType::AllHandles) {
        for h in all.iter() {
            let _ = boot::connect_controller(*h, &[], None, true);
        }
    }
}

fn list_pci_nics() {
    use uefi::proto::pci::root_bridge::PciRootBridgeIo;
    use uefi::proto::pci::PciIoAddress;
    let Ok(handles) = boot::find_handles::<PciRootBridgeIo>() else {
        uefi::println!("net: no PCI root bridge access");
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
                uefi::println!("net: pci nic {:02x}:{:02x}.{} vendor {:04x} device {:04x}", a.bus, a.dev, a.fun, idv & 0xffff, idv >> 16);
            }
        }
    }
    if found == 0 {
        uefi::println!("net: no PCI network controllers found");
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