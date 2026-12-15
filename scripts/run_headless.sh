#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
setup_esp
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=headless
threads=1
ntp=off
thermal=false
debug_port=8080
EOF
fail() { echo "FAIL: $*"; stop_qemu; exit 1; }
(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"' > /dev/null 2>&1)
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool
"$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
POOL_PID=$!
trap 'kill $POOL_PID ${QEMU_PID:-0} 2>/dev/null || true' EXIT
sleep 1
rm -f "$MON" "$ESP/serial.log"
qemu-system-x86_64 \
    -machine q35,i8042=off -cpu host -smp 2 -m 2048 -accel kvm \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$ESP/vars.fd" \
    -drive format=raw,file=fat:rw:"$ESP" \
    -netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0 \
    -vga none -display none -serial file:"$ESP/serial.log" \
    -monitor unix:"$MON",server,nowait -no-reboot > "$ESP/qemu.log" 2>&1 &
QEMU_PID=$!
wait_log "jit: the mining engine works" 90 || fail "no engine test without a display"
wait_log "debug: http on port 8080" 60 || fail "no debug server without a display"
wait_log "share ack accepted=true" 120 || fail "no accepted share without a display"
log | grep -E "display:|no graphics|jit:|accepted=true" | head -4
echo "== debug port answers with no display"
curl -s -m 10 http://127.0.0.1:18080/config | grep -E "^worker="
code=000
for _ in 1 2 3 4 5 6; do
    code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" "http://127.0.0.1:18080/screen.bmp")
    [ "$code" != 000 ] && break
    sleep 1
done
echo "screen.bmp with no screen: $code"
[ "$code" = 503 ] || fail "expected 503 with no screen, got $code"
stop_qemu
echo "HEADLESS MINING OK"
