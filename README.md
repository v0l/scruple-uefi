# scruple-uefi

A UEFI application that mines a `scruple-pool-v1` pool with no operating system. The firmware loads it straight from the EFI system partition, so there is no Linux kernel and no bootloader.

## Layout

| Path | What it is |
|---|---|
| `crates/scruple-uefi/` | The app. `net.rs` is the network device over the firmware's packet interface, `link.rs` and `tls.rs` the plain and TLS transports, `ws.rs` and `pool.rs` the WebSocket and pool protocol, `miner.rs` and `worker.rs` the mining engine and multi-core workers, `conf.rs` the config file. |
| `crates/randomx-uefi/` | The node's own RandomX C++ (JIT included), vendored and built for UEFI with a small shim. |
| `tools/testpool/` | A host pool that validates every share with `scruple`'s own `RandomXEngine`, plus host-side tests of the shared modules. |
| `scripts/` | `run_qemu.sh` (boot under OVMF), `test_matrix.sh` (all QEMU cases), `run_dashboard.sh` and `run_setup_screen.sh` (screen journeys with screenshots), `make_iso.sh` (hybrid ISO for Ventoy). |
| `configs/` | An example `scruple.conf`. |

Network is `smoltcp` for DHCP, DNS and TCP over the firmware's raw packet interface. TLS is `rustls` with the pure Rust `rustls-rustcrypto` provider and the Mozilla root set. The clock for certificate checks comes from the firmware RTC, so the machine's time must be right.

## Configure

Put a `scruple.conf` next to the boot file on the boot volume. See `configs/example.conf`.

```
pool=wss://pool.example.org:443
path=/
address=<your payout address>
worker=rig-1
threads=0
full_mem=true
jit=true
stop_after=0
```

- `threads=0` means every enabled core. `full_mem=true` uses the 2 GB dataset, otherwise 256 MB light mode.
- `jit=false` forces the RandomX interpreter. `stop_after=N` exits after N accepted shares and is for tests.
- To trust a private pool CA, put its DER file next to `scruple.conf` as `pool-ca.der`. `sni=` overrides the name checked against the certificate when `pool=` is an IP address.
- Without the file the defaults point at `10.0.2.2:9090`, and an empty `address` is a config error.
- `thermal=true` throttles threads above `temp_max` (default 85) and stops mining above `temp_crit` (default 95). It needs a real AMD or Intel sensor and is skipped under a hypervisor.
- `ntp=auto` (default) asks the DHCP server's NTP servers first, then `ntp.ubuntu.com`, then `time.google.com`. `ntp=host[:port]` forces one server and `ntp=off` keeps the firmware clock.
- `watchdog=120` resets the machine if the app stops responding for that many seconds. A panic prints the message, waits 10 seconds and reboots.
- `dashboard=true` (default) shows the miner screen. `fake_temp=start:peak:seconds` and `fake_fan=rpm` simulate readings for tests.

## Setup screen

At boot the app prints `press S for setup` for `setup_wait` seconds (default 4, `0` skips it). Press S to open the setup screen, drawn with [glass_bench](https://github.com/v0l/glass_bench) straight into the firmware framebuffer. It has four categories: Pool, Mining, System and Save and start.

- Up and Down move, Right enters the rows of a category, Left goes back to the categories, Enter edits a text row or flips a toggle, Esc starts without saving.
- A text row opens an edit page: type, then Enter or Done to keep it, Cancel to drop it. A bad value stays on the page with the reason.
- Save and start writes the settings to UEFI NVRAM under this app's own variable, and they win over `scruple.conf`. Delete saved settings removes them again.
- `setup_mode=WIDTHxHEIGHT` picks the screen mode, otherwise the largest one is used. With no graphics output the app skips the screen and mines with the current settings.

An unattended machine boots straight through after the wait.

## Miner screen

Once running, the app shows a live dashboard on the same framebuffer, redrawn about four times a second. It has the pool and worker, stat cards for hashrate (current and best), shares (accepted, rejected, blocks), temperature, fan and threads, line charts of hashrate, temperature and fan speed over the last two minutes, the share log with age and difficulty, and the event log. The footer shows uptime, block height, share difficulty, average hashrate, reconnects and IP address.

- The dashboard draws through the whole start, including the 2 GB dataset build, with a progress percentage in the status.
- Esc closes it and prints the last log lines on the text console. Mining carries on. `dashboard=false` skips it and keeps the plain console log.
- Without a graphics output the app falls back to the console log by itself.
- Fan speed is read from the embedded controller on ThinkPads only, found from the SMBIOS system record. Every other machine shows `n/a`. Temperature needs the sensor described above.

## Build

Needs a nightly toolchain with `rust-src`, and `clang` and `llvm-ar` for RandomX. The build uses a custom UEFI target with SSE2 and AES enabled.

```bash
cargo build --release
```

The output is `target/x86_64-uefi-sse/release/scruple-uefi.efi`.

## Test in QEMU

Needs `qemu-system-x86_64`, OVMF and KVM. The script builds the test pool, boots the app under OVMF, and passes when the pool accepts the shares.

```bash
CPUS=8 MEM=8192 FULL_MEM=true ACCEPT=40 scripts/run_qemu.sh
TLS=1 CPUS=2 scripts/run_qemu.sh
scripts/test_matrix.sh
```

Host-side tests for the shared code:

```bash
cd tools/testpool && cargo +stable test --release --target x86_64-unknown-linux-gnu --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"'
```

## Boot on hardware

Copy the `.efi` to `EFI/BOOT/BOOTX64.EFI` and your `scruple.conf` to the root of a FAT32 USB stick, then boot it with Secure Boot off. For Ventoy, build an ISO with `CONF=my.conf scripts/make_iso.sh` and copy it to the stick.
