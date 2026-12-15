#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source scripts/lib_qemu_ui.sh
setup_esp
start_qemu
sleep 3
keys s
wait_log "mode set:" 40
sleep 1.5
shot s0
n=1
for step in "$@"; do
    keys $step; sleep 0.8
    sleep 0.6
    shot "s$n-$step"
    n=$((n + 1))
done
log | grep -E "^focus:|^heartbeat" | tail -20
