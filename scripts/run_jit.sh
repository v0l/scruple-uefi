#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
setup_esp
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=fileworker
threads=1
ntp=off
thermal=false
jit=false
watchdog=15
EOF
fail() { echo "FAIL: $*"; stop_qemu; exit 1; }

echo "== boot 1: the engine test passes and mining goes on, an old jit=false line is ignored"
start_qemu
wait_log "jit: the mining engine works" 90 || fail "the engine test did not pass"
wait_log "step: starting network" 60 || fail "the miner did not go on after the test"
log | grep -E "^jit:" | head -3
log | grep -qi "interpreter" && fail "the interpreter is still mentioned"
stop_qemu

echo "== boot 2: a hang inside the engine test"
echo "crash_at=testing the mining engine" >> "$ESP/scruple.conf"
start_qemu
for _ in $(seq 1 80); do kill -0 $QEMU_PID 2>/dev/null || break; sleep 1; done
if kill -0 $QEMU_PID 2>/dev/null; then fail "the hang inside the engine test was not reset by the watchdog"; fi
echo "the watchdog reset the hung machine"
stop_qemu

echo "== boot 3: the next boot says the machine is unsupported and waits for a key"
grep -v '^crash_at=' "$ESP/scruple.conf" > "$ESP/scruple.conf.new"
mv "$ESP/scruple.conf.new" "$ESP/scruple.conf"
start_qemu
wait_log "jit: CrashedLastBoot" 90 || fail "the failure was not reported"
sleep 4
shot jit-failure
bright=$(python3 - "$SHOTS/jit-failure.ppm" <<'PY'
import sys
d = open(sys.argv[1], 'rb').read().split(b'\n', 3)
w, h = map(int, d[1].split())
px = d[3]
n = sum(1 for i in range(0, len(px), 3 * 11) if px[i] > 180 and px[i+1] > 180 and px[i+2] > 180)
print(n)
PY
)
echo "bright pixels on the failure screen: $bright"
[ "$bright" -gt 200 ] || fail "the failure screen shows nothing"
log | grep -q "jit: the mining engine works" && fail "mining went on past the failure"
echo "== any key tests again and mining goes on"
keys ret
wait_log "jit: the mining engine works" 90 || fail "the retry did not pass"
stop_qemu
echo "JIT FAILURE SCREEN OK"
