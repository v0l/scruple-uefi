#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

CONF=${CONF:-scruple.conf}
OUT=${OUT:-scruple-miner.iso}
test -f "$CONF" || { echo "missing $CONF"; exit 1; }

cargo build --release -p scruple-uefi
EFI=target/x86_64-uefi-sse/release/scruple-uefi.efi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/iso"
dd if=/dev/zero of="$WORK/iso/efiboot.img" bs=1M count=4 status=none
mformat -i "$WORK/iso/efiboot.img" -v SCRUPLE ::
mmd -i "$WORK/iso/efiboot.img" ::/EFI ::/EFI/BOOT
mcopy -i "$WORK/iso/efiboot.img" "$EFI" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$WORK/iso/efiboot.img" "$CONF" ::/scruple.conf
if [ -f pool-ca.der ]; then mcopy -i "$WORK/iso/efiboot.img" pool-ca.der ::/pool-ca.der; fi

xorriso -as mkisofs -V SCRUPLE_MINER -R -J \
    -e efiboot.img -no-emul-boot -isohybrid-gpt-basdat \
    -o "$OUT" "$WORK/iso" 2> /dev/null
ls -la "$OUT"
