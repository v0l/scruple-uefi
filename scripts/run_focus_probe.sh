#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export DASHBOARD=true NO_CONF=1
source scripts/lib_qemu_ui.sh
setup_esp

settle() { sleep "${1:-1.5}"; }
focus() { log | grep -E "^focus:" | tail -1 | sed 's/^focus: //'; }
press() { keys "$1"; settle 1.2; echo "$1 -> $(focus)"; }

start_qemu
wait_log "mode set:" 60
wait_log "focus: category 0" 30
echo "start: $(focus)"
echo "== down x6 on the category list, the order must be category 1, 2, 3, 4 and stay in the categories"
for _ in 1 2 3 4 5 6; do press down; done
echo "== up x6"
for _ in 1 2 3 4 5 6; do press up; done
echo "== right opens the page, then down x3 stays in rows, up x3 stays in rows"
press right
for _ in 1 2 3; do press down; done
for _ in 1 2 3; do press up; done
stop_qemu
