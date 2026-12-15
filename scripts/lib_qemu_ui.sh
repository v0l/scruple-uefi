cargo build --release -p scruple-uefi
EFI=target/x86_64-uefi-sse/release/scruple-uefi.efi
W=${W:-1280}
H=${H:-800}
SHOTS=${SHOTS:-/tmp/scruple-glass}

setup_esp() {
    ESP=$(mktemp -d)
    trap 'kill ${QEMU_PID:-0} 2>/dev/null || true; rm -rf "$ESP"' EXIT
    mkdir -p "$ESP/EFI/BOOT" "$SHOTS"
    rm -f "$SHOTS"/*.ppm "$SHOTS"/*.png
    cp "$EFI" "$ESP/EFI/BOOT/BOOTX64.EFI"
    cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=fileworker
threads=1
ntp=off
thermal=false
dashboard=${DASHBOARD:-false}
EOF
    if [ -n "${SETUP_MODE:-}" ]; then echo "mode=$SETUP_MODE" >> "$ESP/scruple.conf"; fi
    if [ -n "${NO_CONF:-}" ]; then rm -f "$ESP/scruple.conf"; fi
    cp /usr/share/OVMF/OVMF_VARS_4M.fd "$ESP/vars.fd"
    MON="$ESP/mon.sock"
}

start_qemu() {
    rm -f "$MON" "$ESP/serial.log"
    qemu-system-x86_64 \
        -machine q35,i8042=off -cpu host -smp ${CPUS:-1} -m ${MEM:-2048} -accel kvm \
        -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,format=raw,file="$ESP/vars.fd" \
        ${DISK_ARGS:--drive format=raw,file=fat:rw:"$ESP"} \
        ${NIC_ARGS:--netdev user,id=n0 -device e1000,netdev=n0} \
        -device VGA,id=vga,xres="$W",yres="$H" -device qemu-xhci -device usb-kbd \
        -display none -serial file:"$ESP/serial.log" \
        -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
    QEMU_PID=$!
    for _ in $(seq 1 50); do [ -S "$MON" ] && break; sleep 0.2; done
}

stop_qemu() { kill $QEMU_PID 2>/dev/null || true; wait $QEMU_PID 2>/dev/null || true; }

mon() { printf '%s\n' "$1" | socat - UNIX-CONNECT:"$MON" > /dev/null; sleep "${2:-0.3}"; }
keys() { for k in "$@"; do mon "sendkey $k" 0.7; done; }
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

shot() {
    mon "screendump $SHOTS/$1.ppm" 0.8
    python3 - "$SHOTS/$1.ppm" <<'PY'
import struct, zlib, sys
f = sys.argv[1]
d = open(f, 'rb').read().split(b'\n', 3)
w, h = map(int, d[1].split())
px = d[3]
raw = b''.join(b'\x00' + px[y*w*3:(y+1)*w*3] for y in range(h))
def ch(t, b):
    c = struct.pack('>I', len(b)) + t + b
    return c + struct.pack('>I', zlib.crc32(t + b) & 0xffffffff)
open(f.replace('.ppm', '.png'), 'wb').write(b'\x89PNG\r\n\x1a\n' + ch(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + ch(b'IDAT', zlib.compress(raw)) + ch(b'IEND', b''))
PY
}

log() { sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/serial.log" 2>/dev/null; }

wait_log() {
    for _ in $(seq 1 "${2:-60}"); do
        if log | grep -qF "$1"; then return 0; fi
        sleep 1
    done
    echo "timed out waiting for: $1"; log | tail -12
    return 1
}
