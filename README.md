# scruple-os

A UEFI application that mines a `scruple-pool-v1` pool with no operating system. The firmware loads it straight from the EFI system partition, so there is no Linux kernel and no bootloader.

- Network: the firmware's raw packet interface, with `smoltcp` for DHCP, DNS and TCP. WebSocket and the pool messages are in `src/ws.rs` and `src/pool.rs`.
- Mining: `../randomx-nostd`, a `no_std` RandomX that hashes identically to `randomx-rs` (tested against the official vectors and the repo's own engine). Light mode (256 MB) by default, full mode (2 GB dataset) with `full_mem=true`.
- Cores: all enabled processors through UEFI MP Services, or `threads=N`.
- Plain `ws://` and `wss://`. TLS is `rustls` with the pure Rust `rustls-rustcrypto` provider and the Mozilla root set. The clock for certificate checks comes from the firmware RTC, so the machine's time must be right. To trust a private pool CA, put its DER file next to `scruple.conf` as `pool-ca.der`. `sni=` overrides the name checked against the certificate when `pool=` is an IP address.

## Configure

Put a `scruple.conf` next to the boot file on the boot volume:

```
pool=wss://pool.example.org:443
path=/
address=<your payout address>
worker=rig-1
threads=0
full_mem=true
stop_after=0
```

`threads=0` means every core. `stop_after=N` exits after N accepted shares and is for tests. Without the file the defaults point at `10.0.2.2:9090`.

## Build

Needs a nightly toolchain with `rust-src` (the build uses a custom UEFI target with SSE2 and AES enabled).

```bash
cargo build --release
```

The output is `target/x86_64-uefi-sse/release/scruple-os.efi`.

## Test in QEMU

Needs `qemu-system-x86_64`, OVMF and KVM. The script builds a pool that validates every share with `scruple`'s own `RandomXEngine`, boots the app under OVMF, and passes when the pool accepts the shares.

```bash
CPUS=8 MEM=8192 FULL_MEM=true ACCEPT=40 ./run_qemu.sh
TLS=1 CPUS=2 ./run_qemu.sh
./test_matrix.sh
```

Host-side tests for the shared code: `cd testpool && cargo +stable test --release --target x86_64-unknown-linux-gnu --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"'`

## Boot on hardware

Copy the `.efi` to `EFI/BOOT/BOOTX64.EFI` and your `scruple.conf` to the root of a FAT32 USB stick, then boot it with Secure Boot off.
