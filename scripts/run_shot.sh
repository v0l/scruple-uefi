#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
setup_esp
echo "log_part=be1afdfa-01" >> "$ESP/scruple.conf"
if [ -n "${FAKE_TEMP:-}" ]; then echo "fake_temp=$FAKE_TEMP" >> "$ESP/scruple.conf"; fi
if [ -n "${FAKE_FAN:-}" ]; then echo "fake_fan=$FAKE_FAN" >> "$ESP/scruple.conf"; fi
start_qemu
sleep "${WAIT:-35}"
shot "${SHOT_NAME:-sysinfo}"
stop_qemu
echo "$SHOTS/${SHOT_NAME:-sysinfo}.png"
