#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export DASHBOARD=true NO_CONF=1
source scripts/lib_qemu_ui.sh
setup_esp

STICK=$(mktemp -d)
trap 'kill ${QEMU_PID:-0} ${POOL_PID:-0} 2>/dev/null || true; rm -rf "$ESP" "$STICK"' EXIT

(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"' 2>&1 | tail -1)
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool
"$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
POOL_PID=$!
sleep 1

write_stick() {
    cat > "$STICK/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=$1
worker=$2
threads=1
ntp=off
thermal=false
EOF
}

start_with_stick() {
    rm -f "$MON" "$ESP/serial.log"
    qemu-system-x86_64 \
        -machine q35,i8042=off -cpu host -smp 1 -m 2048 -accel kvm \
        -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,format=raw,file="$ESP/vars.fd" \
        -drive format=raw,file=fat:rw:"$ESP" \
        -drive format=raw,file=fat:rw:"$STICK" \
        -netdev user,id=n0 -device e1000,netdev=n0 \
        -device VGA,id=vga,xres="$W",yres="$H" -device qemu-xhci -device usb-kbd \
        -display none -serial file:"$ESP/serial.log" \
        -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
    QEMU_PID=$!
    for _ in $(seq 1 50); do [ -S "$MON" ] && break; sleep 0.2; done
}

press_until() {
    local key=$1 want=$2 tries=${3:-6}
    for _ in $(seq 1 "$tries"); do
        keys "$key"
        for _ in 1 2 3 4 5; do
            if log | grep -qF "$want"; then return 0; fi
            sleep 0.5
        done
    done
    echo "never saw: $want after pressing $key"; log | grep -E "^focus" | tail -6
    return 1
}

echo "== boot 1: no config on the boot drive, a valid one on the second drive"
write_stick xsl1fromthestick stickworker
start_with_stick
wait_log "config: loaded scruple.conf from drive 1" 60
wait_log "worker stickworker" 60
if log | grep -q "focus: category"; then echo "settings opened although a drive had a config"; exit 1; fi
wait_log "share ack accepted=true" 120
echo "mining with the address and worker from the stick"
stop_qemu

echo "== boot 2: a broken file leaves settings open"
printf 'address=\nbogus=1\n' > "$STICK/scruple.conf"
start_with_stick
wait_log "focus: category 0" 60
log | grep -E "^import:|^config:" | head -4
shot 1-broken-file
stop_qemu

echo "== boot 3: mining, press S, then Import reads the stick again"
write_stick xsl1imported importedworker
start_with_stick
wait_log "worker importedworker" 60
wait_log "heartbeat: fps" 60
mark=$(log | grep -c "import: drive 1 has scruple.conf")
press_until s "focus: category 0"
press_until right "focus: row pool/import"
shot 2-import-row
for _ in 1 2 3 4 5 6; do
    keys ret
    sleep 2
    now=$(log | grep -c "import: drive 1 has scruple.conf")
    if [ "$now" -gt "$mark" ]; then break; fi
done
[ "$now" -gt "$mark" ] || { echo "Import did nothing"; exit 1; }
sleep 1
shot 3-imported
press_until down "focus: row pool/pool"
press_until down "focus: row pool/path"
press_until down "focus: row pool/address"
shot 4-address-filled
stop_qemu
echo "IMPORT OK"
