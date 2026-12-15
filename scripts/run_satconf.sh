#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
setup_esp
sed -i 's/^pool=.*/pool=10.0.2.2:1/' "$ESP/scruple.conf"

echo "== boot 1: no log_part, the volume ids are printed and no log file is written"
start_qemu
sleep "${WAIT:-30}"
log | grep -E "^volume [0-9]+: id|^bootlog:"
ID=$(log | sed -n 's/^volume [0-9]*: id \([0-9a-f-]*\)$/\1/p' | head -1)
stop_qemu
test ! -e "$ESP/scruple-boot.log" || { echo "log written without log_part"; exit 1; }
test -n "$ID" || { echo "no volume id was printed"; exit 1; }

echo "== boot 2: log_part=$ID, the log lands on that volume"
echo "log_part=$ID" >> "$ESP/scruple.conf"
start_qemu
sleep "${WAIT:-30}"
log | grep -E "^bootlog:"
shot idle
echo "== heartbeats while the dashboard is idle"
log | grep "^heartbeat" | tail -3
stop_qemu
test -s "$ESP/scruple-boot.log" || { echo "no scruple-boot.log written"; exit 1; }
grep -q "step: cores started" "$ESP/scruple-boot.log" || { echo "boot log stops early"; exit 1; }
grep -q "volume 0: id" "$ESP/scruple-boot.log" || { echo "lines before the volume was chosen were lost"; exit 1; }

echo "== boot 3: a wrong id writes nothing and says so"
rm -f "$ESP/scruple-boot.log"
sed -i 's/^log_part=.*/log_part=deadbeef-09/' "$ESP/scruple.conf"
start_qemu
sleep "${WAIT:-30}"
log | grep -E "^bootlog:"
stop_qemu
test ! -e "$ESP/scruple-boot.log" || { echo "log written for a wrong id"; exit 1; }
echo BOOTLOG OK
