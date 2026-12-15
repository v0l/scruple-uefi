#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
NIC_ARGS="-nodefaults"
setup_esp
echo "log_part=be1afdfa-01" >> "$ESP/scruple.conf"
echo "== no network card at all: the screen must say so and stay up"
start_qemu
sleep "${WAIT:-30}"
shot nonic
log | grep -E "No network|no usable|network cards" | head -4
stop_qemu
grep -q "No network cards were found" "$ESP/scruple-boot.log" || { echo "report missing from the boot log"; exit 1; }
python3 - "$SHOTS/nonic.ppm" <<'PY'
import sys
d = open(sys.argv[1], 'rb').read().split(b'\n', 3)
w, h = map(int, d[1].split())
px = d[3]
lit = sum(1 for i in range(0, len(px), 3) if px[i] > 160 and px[i+1] > 160 and px[i+2] > 160)
print("bright pixels on screen:", lit)
sys.exit(0 if lit > 1500 else 1)
PY
echo NO NIC REPORT OK
