#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
setup_esp
sed -i 's/^pool=.*/pool=10.0.2.2:1/' "$ESP/scruple.conf"
start_qemu
sleep "${WAIT:-60}"
shot idle
echo "== heartbeats while the dashboard is idle"
log | grep "^heartbeat" | tail -8
stop_qemu
test -s "$ESP/scruple-boot.log" || { echo "no scruple-boot.log written"; exit 1; }
grep -q "step: cores started" "$ESP/scruple-boot.log" || { echo "boot log stops early"; exit 1; }
echo BOOTLOG OK
