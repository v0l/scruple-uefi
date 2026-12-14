#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo build --release -p scruple-os
EFI=target/x86_64-uefi-sse/release/scruple-os.efi

ESP=$(mktemp -d)
trap 'kill ${QEMU_PID:-0} 2>/dev/null || true; rm -rf "$ESP"' EXIT
mkdir -p "$ESP/EFI/BOOT"
cp "$EFI" "$ESP/EFI/BOOT/BOOTX64.EFI"
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=fileworker
threads=1
ntp=off
thermal=false
setup_wait=${SETUP_WAIT:-6}
EOF
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$ESP/vars.fd"
MON="$ESP/mon.sock"
SHOTS=${SHOTS:-/tmp/scruple-tui}
mkdir -p "$SHOTS"
rm -f "$SHOTS"/*.ppm "$SHOTS"/*.png

start_qemu() {
    qemu-system-x86_64 \
        -machine q35 -cpu host -smp 1 -m 2048 -accel kvm \
        -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,format=raw,file="$ESP/vars.fd" \
        -drive format=raw,file=fat:rw:"$ESP" \
        -netdev user,id=n0 -device e1000,netdev=n0 \
        -display none -serial file:"$ESP/serial.log" \
        -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
    QEMU_PID=$!
    for _ in $(seq 1 50); do [ -S "$MON" ] && break; sleep 0.2; done
}

mon() { printf '%s\n' "$1" | socat - UNIX-CONNECT:"$MON" > /dev/null; sleep "${2:-0.3}"; }
keys() { for k in "$@"; do mon "sendkey $k" 0.25; done; }
typeit() {
    local s=$1 i c
    for ((i = 0; i < ${#s}; i++)); do
        c=${s:i:1}
        case "$c" in
            .) keys dot ;;
            :) keys shift-semicolon ;;
            /) keys slash ;;
            -) keys minus ;;
            ' ') keys spc ;;
            [A-Z]) keys "shift-$(tr 'A-Z' 'a-z' <<< "$c")" ;;
            *) keys "$c" ;;
        esac
    done
}
shot() { mon "screendump $SHOTS/$1.ppm" 0.6; }
log() { sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/serial.log" 2>/dev/null; }
wait_for() {
    for _ in $(seq 1 "${2:-60}"); do
        if log | grep -qF "$1"; then return 0; fi
        sleep 1
    done
    echo "timed out waiting for: $1"; log | tail -15
    return 1
}

echo "== boot 1: open setup, change the worker and the address, save"
start_qemu
sleep 4
shot 1-prompt
keys s
sleep 1
shot 2-menu
keys down down down
keys ret
sleep 0.5
mon "sendkey delete" 0.3
typeit "tuiworker"
keys ret
sleep 0.5
shot 3-after-edit
keys up
keys ret
sleep 0.5
mon "sendkey delete" 0.3
typeit "xsl1fromscreen"
keys ret
shot 4-address-edited
keys s
wait_for "config: saved to NVRAM" 30
echo "saved on screen"
kill $QEMU_PID 2>/dev/null; wait $QEMU_PID 2>/dev/null || true

echo "== boot 2: no keys, the saved values must win over scruple.conf"
rm -f "$ESP/serial.log"
start_qemu
wait_for "config: using settings saved in NVRAM" 40
wait_for "worker tuiworker" 20
log | grep -E "^config:|^pool " | head -4
kill $QEMU_PID 2>/dev/null; wait $QEMU_PID 2>/dev/null || true

echo "== boot 3: open setup again, press r to reset, the file must win again"
rm -f "$ESP/serial.log"
start_qemu
sleep 4
keys s
sleep 1
shot 5-before-reset
keys r
wait_for "saved settings deleted" 30
kill $QEMU_PID 2>/dev/null; wait $QEMU_PID 2>/dev/null || true

echo "== boot 4: after the reset the file settings are used"
rm -f "$ESP/serial.log"
start_qemu
wait_for "worker fileworker" 40
log | grep -E "^config:|^pool " | head -3
kill $QEMU_PID 2>/dev/null; wait $QEMU_PID 2>/dev/null || true
echo "SETUP SCREEN OK"
