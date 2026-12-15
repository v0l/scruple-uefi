#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
DASHBOARD=true
NIC_ARGS="-netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0"
setup_esp
echo "debug_port=8080" >> "$ESP/scruple.conf"
start_qemu
wait_log "debug: http on port 8080" 90 || { echo "debug server did not start"; stop_qemu; exit 1; }
sleep 12
OUT=${OUT:-/tmp/scruple-debug}
mkdir -p "$OUT"
rm -f "$OUT"/*
echo "== index"
curl -s -m 10 http://127.0.0.1:18080/ | head -8
echo "== log"
curl -s -m 10 "http://127.0.0.1:18080/log?n=5" | head -6
echo "== bad paths"
curl -s -m 10 -o /dev/null -w "%{http_code} /nope\n" http://127.0.0.1:18080/nope
curl -s -m 10 -o /dev/null -w "%{http_code} POST\n" -X POST http://127.0.0.1:18080/log
echo "== acpi"
curl -s -m 20 http://127.0.0.1:18080/acpi | head -12
curl -s -m 30 -o "$OUT/DSDT.aml" -w "%{http_code} %{size_download} bytes DSDT\n" http://127.0.0.1:18080/acpi/DSDT.aml
head -c 4 "$OUT/DSDT.aml"; echo
curl -s -m 10 -o /dev/null -w "%{http_code} missing table\n" http://127.0.0.1:18080/acpi/ZZZZ.aml
echo "== superio"
curl -s -m 20 http://127.0.0.1:18080/superio | head -3
log | grep -E "superio:" | head -3
echo "== screen"
curl -s -m 30 -o "$OUT/screen.bmp" -w "%{http_code} %{size_download} bytes\n" http://127.0.0.1:18080/screen.bmp
curl -s -m 30 -o "$OUT/half.bmp" -w "%{http_code} %{size_download} bytes scale=2\n" "http://127.0.0.1:18080/screen.bmp?scale=2"
shot dump
file "$OUT/screen.bmp" "$OUT/half.bmp" | cut -c1-150
echo "== twice in a row"
curl -s -m 30 -o /dev/null -w "%{http_code}\n" http://127.0.0.1:18080/log
curl -s -m 30 -o /dev/null -w "%{http_code}\n" http://127.0.0.1:18080/screen.bmp
echo "== mining still runs"
log | grep -E "hashrate|tcp: connecting" | tail -2
stop_qemu
python3 - "$OUT/screen.bmp" "$SHOTS/dump.ppm" <<'PY'
import sys, struct
b = open(sys.argv[1], 'rb').read()
w, h = struct.unpack('<ii', b[18:26])
row = (w * 3 + 3) // 4 * 4
d = open(sys.argv[2], 'rb').read().split(b'\n', 3)
pw, ph = map(int, d[1].split())
px = d[3]
print("bmp", w, "x", h, "ppm", pw, "x", ph)
if (w, h) != (pw, ph):
    sys.exit("size differs")
diff = 0
total = 0
for y in range(0, h, 7):
    br = b[54 + (h - 1 - y) * row: 54 + (h - y) * row]
    for x in range(0, w, 7):
        bb, g, r = br[x*3], br[x*3+1], br[x*3+2]
        o = (y * w + x) * 3
        total += 1
        if abs(r - px[o]) > 12 or abs(g - px[o+1]) > 12 or abs(bb - px[o+2]) > 12:
            diff += 1
print("sampled", total, "differing", diff)
sys.exit(0 if diff * 50 < total else 1)
PY
echo "exit $?"
