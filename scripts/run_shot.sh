#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
setup_esp
echo "log_part=be1afdfa-01" >> "$ESP/scruple.conf"
start_qemu
sleep "${WAIT:-35}"
shot "${SHOT_NAME:-sysinfo}"
stop_qemu
echo "$SHOTS/${SHOT_NAME:-sysinfo}.png"
