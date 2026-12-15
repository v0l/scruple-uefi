#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export DASHBOARD=true NO_CONF=1
source scripts/lib_qemu_ui.sh
setup_esp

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

edit_text_row() {
    local row=$1 text=$2
    press_until ret "focus: edit field"
    for _ in $(seq 1 40); do keys backspace; done
    typeit "$text"
    keys ret
    wait_log "focus: row $row" 20
}

go_to_apply() {
    press_until left "focus: category 0"
    press_until down "focus: category 1"
    press_until down "focus: category 2"
    press_until down "focus: category 3"
    press_until right "focus: row actions/save"
}

wait_exit() {
    for _ in $(seq 1 60); do
        kill -0 "$QEMU_PID" 2>/dev/null || return 0
        sleep 1
    done
    echo "the machine did not restart"; return 1
}

echo "== boot 1: no config at all, the settings screen opens by itself"
start_qemu
wait_log "mode set:" 60
wait_log "focus: category 0" 30
if log | grep -q "^nic "; then echo "mining started without a config"; exit 1; fi
shot 1-first-run
press_until right "focus: row pool/pool"
press_until down "focus: row pool/path"
press_until down "focus: row pool/address"
edit_text_row pool/address "xsl1typedaddress"
press_until down "focus: row pool/worker"
edit_text_row pool/worker "glassworker"
shot 2-filled
go_to_apply
keys ret
wait_log "config: saved to NVRAM, restarting the miner" 30
wait_exit
stop_qemu

echo "== boot 2: saved settings win, the dashboard is up, the miner mines for them"
start_qemu
wait_log "config: using settings saved in NVRAM" 60
wait_log "worker glassworker" 30
wait_log "heartbeat: fps" 30
if log | grep -q "focus: category"; then echo "settings opened on a configured machine"; exit 1; fi
log | grep -E "^config:|^pool " | head -3
shot 3-dashboard

echo "== boot 2: S opens the settings over the running miner"
press_until s "focus: category 0"
shot 4-s-opens-settings
press_until right "focus: row pool/pool"
press_until down "focus: row pool/path"
press_until down "focus: row pool/address"
press_until down "focus: row pool/worker"
edit_text_row pool/worker "restarted"
go_to_apply
keys ret
wait_log "config: saved to NVRAM, restarting the miner" 30
wait_exit
stop_qemu

echo "== boot 3: the new worker name is in use"
start_qemu
wait_log "worker restarted" 60
press_until s "focus: category 0"
echo "== boot 3: Esc leaves the settings and the dashboard keeps drawing"
keys esc
for _ in $(seq 1 30); do
    if log | grep "^heartbeat" | tail -1 | grep -q "dashboard frames"; then break; fi
    sleep 1
done
log | grep "^heartbeat" | tail -1 | grep -q "dashboard frames"
shot 5-after-esc

echo "== boot 3: reset deletes the saved settings and restarts"
press_until s "focus: category 0"
press_until down "focus: category 1"
press_until down "focus: category 2"
press_until down "focus: category 3"
press_until right "focus: row actions/save"
press_until down "focus: row actions/reset"
keys ret
wait_log "saved settings deleted, restarting the miner" 30
wait_exit
stop_qemu

echo "== boot 4: nothing saved and no file, so it asks again"
start_qemu
wait_log "focus: category 0" 60
if log | grep -q "^nic "; then echo "mining started without a config"; exit 1; fi
stop_qemu
echo "SETUP SCREEN OK"
