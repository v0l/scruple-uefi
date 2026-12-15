#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
NIC_ARGS="-netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0"
URL=http://127.0.0.1:18080
TOKEN=remote-token-1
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

echo "== GET /config is open and shows the running config"
curl -s -m 10 $URL/config | grep -E "^worker=|^debug_token" 

echo "== POST with no token configured is forbidden"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST --data "worker=x" $URL/config)
echo "$code"; [ "$code" = 403 ] || fail "expected 403, got $code"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST $URL/reboot)
echo "$code"; [ "$code" = 403 ] || fail "reboot without a token expected 403, got $code"
stop_qemu

echo "== now with a token in the file"
echo "debug_token=$TOKEN" >> "$ESP/scruple.conf"
start_qemu
wait_log "debug: http on port 8080" 90 || fail "no debug server with a token"
curl -s -m 10 $URL/config | grep -E "debug_token" 
curl -s -m 10 $URL/config | grep -q "$TOKEN" && fail "the token leaked in GET /config"

echo "== wrong token"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST -H "Authorization: Bearer wrong-token-9" --data "worker=x" $URL/config)
echo "$code"; [ "$code" = 401 ] || fail "expected 401, got $code"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST --data "worker=x" $URL/config)
echo "$code"; [ "$code" = 401 ] || fail "no header expected 401, got $code"

echo "== bad body is refused and changes nothing"
curl -s -m 10 -w " %{http_code}\n" -X POST -H "Authorization: Bearer $TOKEN" --data "threads=lots" $URL/config
curl -s -m 10 $URL/config | grep -E "^worker="

echo "== good body saves and restarts the miner with the new worker"
curl -s -m 10 -w " %{http_code}\n" -X POST -H "Authorization: Bearer $TOKEN" --data "worker=remote7" $URL/config
wait_log "worker remote7" 60 || fail "the miner did not restart with the new worker"
wait_log "debug: http on port 8080" 60
sleep 3
curl -s -m 10 $URL/config | grep -E "^worker="
curl -s -m 10 $URL/config | grep -q "debug_token=" && fail "token leaked after restart"
stop_qemu

echo "== the saved config is used on the next boot, and the file still supplies the rest"
start_qemu
wait_log "config: using settings saved in NVRAM" 60 || fail "nothing saved"
wait_log "worker remote7" 30 || fail "the saved worker was not used"
wait_log "debug: http on port 8080" 60 || fail "debug port lost after the save"

echo "== reboot"
code=$(curl -s -m 10 -o /dev/null -w "%{http_code}" -X POST -H "Authorization: Bearer $TOKEN" $URL/reboot)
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
