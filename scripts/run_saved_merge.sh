#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
NIC_ARGS="-netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0"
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
echo "== a config saved by an older build (no debug_port line) sits in NVRAM; the file asks for debug_port=8080"
start_qemu
wait_log "mode set:" 60
wait_log "focus: category 0" 5 >/dev/null 2>&1 || true
press_until() {
    local key=$1 want=$2 tries=${3:-6}
    for _ in $(seq 1 "$tries"); do
        keys "$key"
        for _ in 1 2 3 4 5; do
            if log | grep -qF "$want"; then return 0; fi
            sleep 0.5
        done
    done
    echo "never saw: $want"; return 1
}
wait_log "debug: http on port 8080" 60 || { echo "no debug server on a fresh boot"; stop_qemu; exit 1; }
press_until s "focus: category 0"
press_until left "focus: category 0"
press_until down "focus: category 1"
press_until down "focus: category 2"
press_until down "focus: category 3"
press_until right "focus: row actions/save"
keys ret
wait_log "config: saved to NVRAM, restarting the miner" 30
sleep 6
stop_qemu
echo "== second boot: saved settings present, the file's debug_port must still apply"
start_qemu
wait_log "config: using settings saved in NVRAM" 60
wait_log "debug: http on port 8080" 60 || { echo "debug server missing after a save"; stop_qemu; exit 1; }
curl -s -m 10 http://127.0.0.1:18080/ | head -3
stop_qemu
echo DEBUG KEY SURVIVES SAVE OK
