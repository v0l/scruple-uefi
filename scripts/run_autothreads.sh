#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"' > /dev/null 2>&1)
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool
setup_esp
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=autothreads
threads=0
ntp=off
thermal=false
debug_port=8080
EOF
fail() { echo "FAIL: $*"; stop_qemu; exit 1; }
"$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
POOL_PID=$!
trap 'kill $POOL_PID ${QEMU_PID:-0} 2>/dev/null || true' EXIT
sleep 1
rm -f "$MON" "$ESP/serial.log"
qemu-system-x86_64 \
    -machine q35,i8042=off -cpu host -smp 4,sockets=1,cores=2,threads=2 -m 2048 -accel kvm \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$ESP/vars.fd" \
    -drive format=raw,file=fat:rw:"$ESP" \
    -netdev user,id=n0 -device e1000,netdev=n0 \
    -device VGA,id=vga,xres="$W",yres="$H" -display none -serial file:"$ESP/serial.log" \
    -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
QEMU_PID=$!
wait_log "threads: " 120 || fail "no topology line"
log | grep -E "^threads:" | head -2
wait_log "threads: trying" 120 || fail "the tuner never started a trial"
wait_log "H/s, using " 180 || fail "the tuner never chose"
log | grep -E "^threads:" | tail -3
log | grep -E "^threads:.*H/s, using" | grep -qE "using [0-9]+$" || fail "no choice in the summary"
before=$(log | grep -c "share ack accepted=true")
for _ in $(seq 1 60); do
    now=$(log | grep -c "share ack accepted=true")
    [ "$now" -gt "$before" ] && break
    sleep 1
done
[ "$now" -gt "$before" ] || fail "no shares after the choice"
echo "== a fixed threads value skips the tuner"
stop_qemu
grep -v '^threads=' "$ESP/scruple.conf" > "$ESP/scruple.conf.new"
echo "threads=2" >> "$ESP/scruple.conf.new"
mv "$ESP/scruple.conf.new" "$ESP/scruple.conf"
rm -f "$MON" "$ESP/serial.log"
qemu-system-x86_64 \
    -machine q35,i8042=off -cpu host -smp 4,sockets=1,cores=2,threads=2 -m 2048 -accel kvm \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$ESP/vars.fd" \
    -drive format=raw,file=fat:rw:"$ESP" \
    -netdev user,id=n0 -device e1000,netdev=n0 \
    -device VGA,id=vga,xres="$W",yres="$H" -display none -serial file:"$ESP/serial.log" \
    -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
QEMU_PID=$!
wait_log "share ack accepted=true" 120 || fail "no share with fixed threads"
log | grep -q "^threads:" && fail "the tuner ran with a fixed threads value"
stop_qemu
echo "AUTO THREADS OK"
