# scruple-uefi

Bare metal [scruple](https://github.com/scruple-money/scruple) pool miner. It is a single UEFI program: the firmware loads it straight from a USB stick, so there is no Linux kernel, no bootloader and no operating system. It mines RandomX over `scruple-pool-v1` and shows a live dashboard on the screen.

![The miner screen](docs/mining.png)

The picture is a QEMU run against a test pool with one core. The temperature and fan lines are simulated.

## Use it

1. Put `scruple-uefi.efi` on a FAT32 USB stick as `EFI/BOOT/BOOTX64.EFI`, or build a Ventoy ISO with `scripts/make_iso.sh`.
2. Boot the machine from it with Secure Boot off.
3. With no config it opens the settings screen. Enter your payout address, pick Apply, and the miner starts.

From then on it boots straight into the dashboard. Press S at any time to open the settings. Apply saves them and restarts the miner in place, without rebooting the machine. Esc closes the settings without saving.

In the settings, Up and Down move, Right goes into a category, Left goes back, Enter edits a text row or flips a toggle. A text row opens an edit page where Enter keeps the value and a bad value stays on the page with the reason.

## The dashboard

- Pool, worker and payout address, with a status light and the clock.
- Cards with a status light for hashrate (with a bar against the best), shares, temperature (with a bar against the stop limit), CPU clock, fan and threads. The clock and fan cards appear only when the machine gives a reading.
- Charts of hashrate, temperature and fan speed over the last 30 minutes, one point every 10 seconds.
- A share log with a verdict badge, age and difficulty, and an event log. Both scroll inside their own panels.
- Uptime, block height, share difficulty, average hashrate, reconnects and IP address.

It redraws about four times a second and keeps drawing while the 2 GB dataset builds, with a percentage in the status.

## Settings

Settings are saved in UEFI NVRAM under this app's own variables, so they survive reboots and do not touch anything else in the firmware. They win over `scruple.conf`. Delete saved settings in the Apply category to go back to the file.

You can also put a `scruple.conf` in the root of any drive, not just the boot one. The app reads every drive, and a broken file on one does not hide a good one on another. The Import row on the Pool page reads them again while mining. Fan speed is read from the embedded controller; set the registers with `fan_ec=LOW:HIGH` or turn it off with `fan_ec=off`. See `configs/example.conf`.

```
pool=wss://pool.example.org:443
path=/
address=<your payout address>
worker=rig-1
threads=0
full_mem=true
```

| Key | Meaning |
|---|---|
| `pool` | `ws://host:port` or `wss://host:port`. A bare `host:port` is plain `ws`. |
| `path` | WebSocket path, default `/`. |
| `address` | Payout address. Required: without one the settings screen opens. |
| `worker` | Worker name shown on the pool. |
| `threads` | `0` measures at start and keeps the fastest count (all threads against one per core, and a cache sized count when the cache is small). A number fixes it. |
| `full_mem` | `true` uses the 2 GB dataset, `false` the 256 MB light mode. |
| `turbo` | `true` (default) asks an Intel CPU for its top turbo ratio, which firmware leaves at base. Skipped when the BIOS has turbo off or the CPU has no SpeedStep. |
| `thermal`, `temp_target`, `temp_crit` | Off by default: the temperature is shown and the motherboard manages heat. With `thermal=true` the miner sheds one thread at a time above `temp_target` (default 80) after a heat soak, adds them back slowly, and stops above `temp_crit` (default 95). |
| `debug_port` | Starts the debug server on this port. Off by default. See below. |
| `log_part` | The partition id (the `PARTUUID` that `blkid` prints) of a FAT32 volume to write `scruple-boot.log` to. Nothing is written unless it is set. Every volume id is printed at boot. |
| `ntp` | `auto` asks the DHCP server's NTP servers, then `ntp.ubuntu.com`, then `time.google.com`. `host[:port]` forces one, `off` keeps the firmware clock. |
| `watchdog` | Seconds without progress before the machine resets. `0` is off. Default 120. |
| `dashboard` | `false` keeps the plain text log instead of the dashboard. |
| `mode` | Screen mode as `WIDTHxHEIGHT`. Default is the largest one the firmware offers. |
| `sni` | Name checked against the pool certificate when `pool` is an IP address. |

To trust a private pool CA, put its DER file next to `scruple.conf` as `pool-ca.der`.

## What it does for you

- **Network:** DHCP, DNS and TCP from `smoltcp` over the firmware's own network driver, so any card the firmware can use works. There is no Wi-Fi.
- **TLS:** `rustls` with the pure Rust `rustls-rustcrypto` provider and the Mozilla root set.
- **Clock:** the firmware RTC, corrected over NTP, because certificate checks need the right time.
- **Reconnect:** exponential backoff from 1 to 60 seconds, a lost DHCP lease forces a reconnect, and stale shares are dropped when the pool retargets.
- **Cores:** every enabled core through the firmware's MP services.
- **Watchdog and panics:** the watchdog resets a hung machine. A panic prints the message, stores the location in NVRAM and reboots.
- **Safe mode:** the app leaves a breadcrumb before each risky step (opening the display, the setup screen, reading the temperature sensor). If a boot dies in one, the next boot says so and works around it: first the firmware's plain draw call instead of direct framebuffer writes, then without that screen or sensor.
- **No graphics output:** the app mines with the plain text log. With no config and no screen it tells you to add `address=` to `scruple.conf`.

Temperature comes from the CPU's own sensor (AMD SMN, decoded the way Linux `k10temp` does, or Intel DTS) and is skipped under a hypervisor. A reading above 125 C is treated as a bad read and shown as n/a. The clock card measures the real clock from the APERF and MPERF counters. Fan speed comes from the embedded controller (`fan_ec`) or, failing that, a Super I/O chip found by its ID (ITE IT86xx and IT87xx, Nuvoton NCT67xx), and the Fan card and graph appear only when one of them answers. ACPI has no fan object on the boards I looked at, so it is not used.

At start the app generates a small piece of machine code and runs it once to check the mining engine. If the firmware blocks that, or the result is wrong, it stops with a message saying the machine is not supported or code execution is blocked in the BIOS. There is no slower fallback.

## Debug server

Set `debug_port=8080` and the app serves a small HTTP server on the machine's address. **It has no password and no TLS: anyone who can reach the port can read the log and screen, change the settings and reboot the machine. Use it on a trusted LAN only.** It is off unless you set the port.

| Route | What it gives |
|---|---|
| `GET /` | The list of routes. |
| `GET /screen.bmp?scale=N` | The live screen as a BMP. |
| `GET /log?n=N` | The last N log lines. |
| `GET /config`, `POST /config` | The running config. A POST of `scruple.conf` lines merges onto it, saves it and restarts the miner. A bad body gets a 400 with the reason and changes nothing. |
| `POST /reboot` | A cold reset. Before it, the app asks the firmware to boot the same entry again (`BootNext`), which works on some machines and not on others, so a PXE machine may need its boot order set to try the network first. |
| `GET /safe`, `POST /safe/clear` | The features safe mode switched off after a crash, and a way to forget them. |
| `GET /cpu` | Clocks, limits, turbo state and the raw temperature registers with each die. |
| `GET /superio` | The Super I/O chip and its hardware monitor registers. |
| `GET /acpi`, `GET /acpi/<name>.aml` | The ACPI tables the firmware hands over. |

## Layout

| Path | What it is |
|---|---|
| `crates/scruple-uefi/` | The app. `main.rs` is the miner loop, `app.rs` switches between the dashboard (`dash.rs`) and the settings (`glass_setup.rs`, `setup.rs`), `stats.rs` holds the numbers the dashboard shows. |
| `crates/randomx-uefi/` | The node's own RandomX C++ (JIT included), vendored and built for UEFI with a small shim. |
| `tools/testpool/` | A host pool that checks every share with `scruple`'s own `RandomXEngine`, plus host tests of the shared modules. |
| `scripts/` | QEMU runs (`run_qemu.sh`), the full matrix (`test_matrix.sh`), screen journeys with screenshots (`run_dashboard.sh`, `run_setup_screen.sh`), and `make_iso.sh`. |

The screens are drawn with [glass_bench](https://github.com/v0l/glass_bench), a software renderer that writes straight into the firmware framebuffer.

## Build

Needs a nightly toolchain with `rust-src`, and `clang` and `llvm-ar` for RandomX. The build uses a custom UEFI target with SSE2 and AES on.

```bash
cargo build --release
```

The output is `target/x86_64-uefi-sse/release/scruple-uefi.efi`.

## Test

Needs `qemu-system-x86_64`, OVMF and KVM.

```bash
scripts/test_matrix.sh
scripts/run_dashboard.sh
cd tools/testpool && cargo +stable test --release --target x86_64-unknown-linux-gnu --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"'
```

`test_matrix.sh` boots the app under OVMF against the test pool and covers plain and TLS connections, reconnects, difficulty changes, NTP, the settings journey, the dashboard, forced panics and hangs, safe mode, thermal throttling and the 2 GB dataset on 8 cores.

## Boot on hardware

Copy the `.efi` to `EFI/BOOT/BOOTX64.EFI` on a FAT32 stick, with an optional `scruple.conf` in its root, and boot with Secure Boot off. For Ventoy, run `CONF=my.conf scripts/make_iso.sh` and copy `scruple-miner.iso` to the stick.

### Network boot

Put `scruple-uefi.efi` and a `scruple.conf` on a TFTP server and point DHCP at it (`next-server` and the boot file name). After a PXE boot the app asks the same server for `scruple.conf` beside the boot file, if no drive has one. The dashboard shows the machine, CPU, RAM and the fan status from the firmware's own tables.
