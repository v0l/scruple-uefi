#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
CONF=${CONF:-/tmp/sat-server.conf}
setup_esp
cp "$CONF" "$ESP/scruple.conf"
CPUS=${CPUS:-4}
MEM=${MEM:-6144}
start_qemu
sleep "${WAIT:-60}"
shot satconf
log | tail -60
stop_qemu
