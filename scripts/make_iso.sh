#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

CONF=${CONF:-}
OUT=${OUT:-scruple-miner.iso}
if [ -n "$CONF" ]; then test -f "$CONF" || { echo "missing $CONF"; exit 1; }; fi

cargo build --release -p scruple-uefi
EFI=target/x86_64-uefi-sse/release/scruple-uefi.efi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/iso"
dd if=/dev/zero of="$WORK/iso/efiboot.img" bs=1M count=4 status=none
mformat -i "$WORK/iso/efiboot.img" -v SCRUPLE ::
mmd -i "$WORK/iso/efiboot.img" ::/EFI ::/EFI/BOOT
mcopy -i "$WORK/iso/efiboot.img" "$EFI" ::/EFI/BOOT/BOOTX64.EFI
if [ -n "$CONF" ]; then mcopy -i "$WORK/iso/efiboot.img" "$CONF" ::/scruple.conf; fi
if [ -f pool-ca.der ]; then mcopy -i "$WORK/iso/efiboot.img" pool-ca.der ::/pool-ca.der; fi

xorriso -as mkisofs -V SCRUPLE_MINER -R -J \
    -e efiboot.img -no-emul-boot -isohybrid-gpt-basdat \
    -o "$OUT" "$WORK/iso" 2> /dev/null
ls -la "$OUT"
