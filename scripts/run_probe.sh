#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=${DASHBOARD:-true}
setup_esp
echo "log_part=be1afdfa-01" >> "$ESP/scruple.conf"
start_qemu
sleep "${WAIT:-25}"
echo "== serial: faults"
log | grep -E "Exception|RIP " | head -3 || true
stop_qemu
echo "== boot log file"
tail -${TAIL:-30} "$ESP/scruple-boot.log" || true
