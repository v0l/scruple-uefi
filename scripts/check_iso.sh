#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

ISO=${1:?usage: check_iso.sh scruple-miner.iso}
test -s "$ISO"

WORK=$(mktemp -d)
trap 'kill ${QEMU_PID:-0} 2>/dev/null || true; rm -rf "$WORK"' EXIT
CODE=${OVMF_CODE:-$(ls /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd 2>/dev/null | head -1)}
VARS=${OVMF_VARS:-$(ls /usr/share/OVMF/OVMF_VARS_4M.fd /usr/share/OVMF/OVMF_VARS.fd 2>/dev/null | head -1)}
test -f "$CODE" -a -f "$VARS" || { echo "OVMF not found"; exit 1; }
cp "$VARS" "$WORK/vars.fd"

ACCEL=tcg
if [ -w /dev/kvm ]; then ACCEL=kvm; fi

qemu-system-x86_64 \
    -machine q35 -m 2048 -accel "$ACCEL" -cpu max \
    -drive if=pflash,format=raw,readonly=on,file="$CODE" \
    -drive if=pflash,format=raw,file="$WORK/vars.fd" \
    -cdrom "$ISO" -boot d \
    -netdev user,id=n0 -device e1000,netdev=n0 \
    -device VGA -device qemu-xhci -device usb-kbd \
    -display none -serial file:"$WORK/serial.log" -monitor none -no-reboot \
    > "$WORK/qemu.log" 2>&1 &
QEMU_PID=$!

for _ in $(seq 1 240); do
    if grep -q "focus: category 0" "$WORK/serial.log" 2>/dev/null; then
        echo "ISO OK: booted to the settings screen"
        exit 0
    fi
    if ! kill -0 "$QEMU_PID" 2>/dev/null; then break; fi
    sleep 1
done
echo "the ISO did not reach the settings screen"
sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$WORK/serial.log" 2>/dev/null | tail -30
tail -5 "$WORK/qemu.log"
exit 1
