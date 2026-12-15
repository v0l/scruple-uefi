#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export DASHBOARD=true
source scripts/lib_qemu_ui.sh
(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"')
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool
setup_esp
trap 'kill ${POOL_PID:-0} ${QEMU_PID:-0} 2>/dev/null || true; rm -rf "$ESP"' EXIT
{
    echo "fake_temp=${FAKE_TEMP:-45:80:40}"
    echo "fake_fan=${FAKE_FAN:-2400}"
    echo "thermal=true"
    echo "full_mem=${FULL_MEM:-false}"
    echo "temp_max=95"
    echo "temp_crit=99"
    if [ -n "${SETUP_MODE:-}" ]; then echo "mode=$SETUP_MODE"; fi
} >> "$ESP/scruple.conf"
"$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
POOL_PID=$!
sleep 1
start_qemu
wait_log "mode set:" 60
echo "dashboard up, mining"
wait_log "pool:" 120
if [ "${FULL_MEM:-false}" = true ]; then
    wait_log "status building the 2 GB dataset" 120
fi
wait_log "status mining" 240
shot d1-connected
for i in 2 3 4; do
    sleep "${GAP:-20}"
    shot "d$i"
done
log | grep -E "^heartbeat" | tail -2
log | grep -E "^heartbeat" | tail -1 | grep -q "status mining"
log | grep -E "share ack|hashrate|fan:|thermal:" | tail -8
stop_qemu
accepted=$(log | grep -c "share ack accepted=true" || true)
echo "accepted shares: $accepted"
[ "$accepted" -ge 1 ]
echo "DASHBOARD OK"
