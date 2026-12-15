#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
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

echo "== boot 1: open the setup screen, edit the worker name, save"
start_qemu
sleep 3
keys s
wait_log "mode set:" 40
sleep 1.5
shot 1-menu
press_until right "focus: row pool/pool"
press_until down "focus: row pool/path"
press_until down "focus: row pool/address"
press_until down "focus: row pool/worker"
press_until ret "focus: edit field"
sleep 0.5
shot 2-edit
for _ in $(seq 1 14); do keys backspace; done
typeit "glassworker"
sleep 0.5
shot 3-typed
keys ret
wait_log "focus: row pool/worker" 20
sleep 1
shot 4-after-edit
press_until left "focus: category 0"
press_until down "focus: category 1"
press_until down "focus: category 2"
press_until down "focus: category 3"
press_until right "focus: row actions/save"
shot 5-actions
keys ret
wait_log "config: saved to NVRAM" 30
sleep 1
shot 6-after-save
stop_qemu

echo "== boot 2: no keys, the saved values must win over scruple.conf"
start_qemu
wait_log "config: using settings saved in NVRAM" 60
wait_log "worker glassworker" 20
log | grep -E "^config:|^pool " | head -4
stop_qemu

echo "== boot 3: open setup, delete the saved settings"
start_qemu
sleep 3
keys s
wait_log "mode set:" 40
sleep 1.5
press_until down "focus: category 1"
press_until down "focus: category 2"
press_until down "focus: category 3"
press_until right "focus: row actions/save"
press_until down "focus: row actions/start"
press_until down "focus: row actions/reset"
keys ret
wait_log "saved settings deleted" 30
stop_qemu

echo "== boot 4: after the reset the file settings are used"
start_qemu
wait_log "worker fileworker" 60
log | grep -E "^config:|^pool " | head -3
stop_qemu
echo "SETUP SCREEN OK"
