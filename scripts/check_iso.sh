#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

ISO=${1:?usage: check_iso.sh scruple-miner.iso}
test -s "$ISO"

first_existing() {
    for f in "$@"; do
        if [ -f "$f" ]; then
            echo "$f"
            return 0
        fi
    done
    return 1
}

CODE=${OVMF_CODE:-$(first_existing /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/qemu/OVMF_CODE.fd || true)}
VARS=${OVMF_VARS:-$(first_existing /usr/share/OVMF/OVMF_VARS_4M.fd /usr/share/OVMF/OVMF_VARS.fd /usr/share/edk2/ovmf/OVMF_VARS.fd /usr/share/qemu/OVMF_VARS.fd || true)}
if [ -z "$CODE" ] || [ -z "$VARS" ]; then
    echo "OVMF firmware not found, looked in /usr/share/OVMF, /usr/share/edk2/ovmf and /usr/share/qemu"
    ls /usr/share/OVMF /usr/share/edk2 /usr/share/qemu 2>&1 | head -20
    exit 1
fi
echo "firmware: $CODE and $VARS"

WORK=$(mktemp -d)
QEMU_PID=
cleanup() {
    if [ -n "$QEMU_PID" ]; then kill "$QEMU_PID" 2>/dev/null || true; fi
    rm -rf "$WORK"
}
trap cleanup EXIT
cp "$VARS" "$WORK/vars.fd"

ACCEL=tcg
CPU=max
if [ -w /dev/kvm ]; then
    ACCEL=kvm
    CPU=host
fi
echo "accelerator: $ACCEL"

qemu-system-x86_64 \
    -machine q35 -m 2048 -accel "$ACCEL" -cpu "$CPU" \
    -drive if=pflash,format=raw,readonly=on,file="$CODE" \
    -drive if=pflash,format=raw,file="$WORK/vars.fd" \
    -drive format=raw,media=cdrom,readonly=on,file="$ISO" \
    -netdev user,id=n0 -device e1000,netdev=n0 \
    -device VGA -device qemu-xhci -device usb-kbd \
    -display none -serial file:"$WORK/serial.log" -monitor none -no-reboot \
    > "$WORK/qemu.log" 2>&1 &
QEMU_PID=$!

LIMIT=${CHECK_SECS:-420}
for _ in $(seq 1 "$LIMIT"); do
    if grep -q "focus: category 0" "$WORK/serial.log" 2>/dev/null; then
        echo "ISO OK: booted to the settings screen"
        exit 0
    fi
    if ! kill -0 "$QEMU_PID" 2>/dev/null; then break; fi
    sleep 1
done
echo "the ISO did not reach the settings screen within ${LIMIT}s"
sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$WORK/serial.log" 2>/dev/null | tail -30
tail -5 "$WORK/qemu.log"
exit 1
