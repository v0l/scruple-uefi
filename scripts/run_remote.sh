#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
NIC_ARGS="-netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0"
URL=http://127.0.0.1:18080
fail() { echo "FAIL: $*"; stop_qemu; exit 1; }
setup_esp
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromfile
worker=fileworker
threads=1
ntp=off
thermal=false
debug_port=8080
EOF
start_qemu
wait_log "debug: http on port 8080" 90 || fail "no debug server"

echo "== GET /config shows the running config"
curl -s -m 10 $URL/config | grep -E "^worker=|^debug_port="

echo "== wrong verbs are refused"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST $URL/log); echo "POST /log $code"; [ "$code" = 405 ] || fail "expected 405, got $code"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" $URL/reboot); echo "GET /reboot $code"; [ "$code" = 405 ] || fail "expected 405, got $code"

echo "== a bad body is refused and changes nothing"
curl -s -m 10 -w " %{http_code}\n" -X POST --data "threads=lots" $URL/config
curl -s -m 10 $URL/config | grep -E "^worker="

echo "== a good body saves and restarts the miner with the new worker"
curl -s -m 10 -w " %{http_code}\n" -X POST --data "worker=remote7" $URL/config
wait_log "worker remote7" 60 || fail "the miner did not restart with the new worker"
wait_log "debug: http on port 8080" 60
sleep 3
curl -s -m 10 $URL/config | grep -E "^worker="
stop_qemu

echo "== the saved config is used on the next boot and the file still supplies the rest"
start_qemu
wait_log "config: using settings saved in NVRAM" 60 || fail "nothing saved"
wait_log "worker remote7" 30 || fail "the saved worker was not used"
wait_log "debug: http on port 8080" 60 || fail "debug port lost after the save"

echo "== reboot"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST $URL/reboot)
echo "$code"; [ "$code" = 200 ] || fail "reboot expected 200, got $code"
wait_log "debug: resetting the machine now" 30 || fail "no reset line"
for _ in $(seq 1 30); do
    kill -0 $QEMU_PID 2>/dev/null || break
    sleep 1
done
if kill -0 $QEMU_PID 2>/dev/null; then fail "the machine did not reset"; fi
echo "the machine reset (qemu runs with -no-reboot, so it exits on a reset)"
stop_qemu
echo "REMOTE CONFIG AND REBOOT OK"
