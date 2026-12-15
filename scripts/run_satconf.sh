#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
setup_esp
start_qemu
sleep "${WAIT:-40}"
stop_qemu
test -s "$ESP/scruple-boot.log" || { echo "no scruple-boot.log written"; exit 1; }
cat "$ESP/scruple-boot.log"
grep -q "step: cores started" "$ESP/scruple-boot.log" || { echo "boot log stops early"; exit 1; }
echo BOOTLOG OK
