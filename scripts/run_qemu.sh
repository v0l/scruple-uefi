#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

ACCEPT=${ACCEPT:-3}
TIMEOUT=${TIMEOUT:-300}
ACCEL=${ACCEL:-kvm}
CPUS=${CPUS:-1}
MEM=${MEM:-2048}
FULL_MEM=${FULL_MEM:-false}
THREADS=${THREADS:-0}

cargo build --release -p scruple-uefi
EFI=target/x86_64-uefi-sse/release/scruple-uefi.efi

(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"')
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool

ESP=$(mktemp -d)
trap 'kill ${POOL_PID:-0} ${QEMU_PID:-0} 2>/dev/null || true; rm -rf "$ESP"' EXIT
mkdir -p "$ESP/EFI/BOOT"
cp "$EFI" "$ESP/EFI/BOOT/BOOTX64.EFI"
cat > "$ESP/scruple.conf" <<EOF
pool=${POOL_ADDR:-10.0.2.2:9090}
address=dxsl1selftest
worker=selftest
threads=$THREADS
full_mem=$FULL_MEM
jit=${JIT:-true}
stop_after=$ACCEPT
dashboard=${DASHBOARD:-false}
thermal=${THERMAL_ON:-false}
EOF
if [ -n "${FAKE_FAN:-}" ]; then echo "fake_fan=$FAKE_FAN" >> "$ESP/scruple.conf"; fi
if [ -n "${NTP_CONF:-}" ]; then
    echo "ntp=$NTP_CONF" >> "$ESP/scruple.conf"
elif [ -n "${NTP_MODE:-}" ]; then
    echo "ntp=10.0.2.2:${NTP_PORT:-12323}" >> "$ESP/scruple.conf"
else
    echo "ntp=off" >> "$ESP/scruple.conf"
fi
if [ -n "${CRASH_TEST:-}" ] || [ -n "${CRASH_AT:-}" ]; then
    [ -n "${CRASH_TEST:-}" ] && echo "crash_test=$CRASH_TEST" >> "$ESP/scruple.conf"
    [ -n "${CRASH_AT:-}" ] && echo "crash_at=$CRASH_AT" >> "$ESP/scruple.conf"
    echo "watchdog=${WATCHDOG:-20}" >> "$ESP/scruple.conf"
    NO_REBOOT=""
else
    NO_REBOOT="-no-reboot"
fi
if [ -n "${FAKE_TEMP:-}" ]; then
    echo "fake_temp=$FAKE_TEMP" >> "$ESP/scruple.conf"
    echo "temp_max=${TEMP_MAX:-85}" >> "$ESP/scruple.conf"
    echo "temp_crit=${TEMP_CRIT:-95}" >> "$ESP/scruple.conf"
fi
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$ESP/vars.fd"

if [ -n "${NTP_MODE:-}" ]; then
    export NTP_BIND="0.0.0.0:${NTP_PORT:-12323}"
fi
if [ "${TLS:-0}" = "1" ]; then
    "$POOL" 0.0.0.0:9090 "$ESP/pool-ca.der" pool.test > "$ESP/pool.log" 2>&1 &
    sed -i 's#^pool=.*#pool=wss://10.0.2.2:9090#' "$ESP/scruple.conf"
    echo "sni=${SNI:-pool.test}" >> "$ESP/scruple.conf"
else
    "$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
fi
POOL_PID=$!
sleep 1

qemu-system-x86_64 \
    -machine q35 -cpu host -smp "$CPUS" -m "$MEM" -accel "$ACCEL" ${RTC_BASE:+-rtc base=$RTC_BASE} \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$ESP/vars.fd" \
    -drive format=raw,file=fat:rw:"$ESP" \
    -netdev user,id=n0 -device e1000,netdev=n0 \
    -display none -serial stdio -monitor none $NO_REBOOT > "$ESP/qemu.log" 2>&1 &
QEMU_PID=$!

for _ in $(seq 1 "$TIMEOUT"); do
    if ! kill -0 $QEMU_PID 2>/dev/null; then break; fi
    if grep -q "SELFTEST OK" "$ESP/qemu.log" 2>/dev/null; then break; fi
    sleep 1
done

echo "=== guest console ==="
sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/qemu.log" | grep -v '^\s*$' | tail -400
echo "=== pool log ==="
cat "$ESP/pool.log"
grep -q "SELFTEST OK" "$ESP/qemu.log"
if [ -n "${MAX_ABOVE_TARGET:-}" ]; then
    above=$(grep -o "ABOVE_TARGET_LATE [0-9]*" "$ESP/pool.log" | tail -1 | awk '{print $2}')
    echo "shares above the raised target: ${above:-none} (max allowed $MAX_ABOVE_TARGET)"
    grep -q "RAISING difficulty" "$ESP/pool.log"
    [ -n "$above" ] && [ "$above" -le "$MAX_ABOVE_TARGET" ]
fi
if [ -n "${FAKE_TEMP:-}" ]; then
    log=$(sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/qemu.log")
    grep "thermal:" <<< "$log" | head -20 || true
    grep -q "mining threads .* -> 0 of" <<< "$log"
    grep -qE "mining threads 0 -> [1-9]" <<< "$log"
fi
if [ -n "${EXPECT_RECOVERY:-}" ]; then
    log=$(sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/qemu.log")
    grep -E "crash test|guard:|PANIC|rebooting" <<< "$log" | head -20 || true
    grep -q "$EXPECT_RECOVERY" <<< "$log"
fi
if [ -n "${EXPECT_NTP:-}" ]; then
    log=$(sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/qemu.log")
    grep -E "^ntp:" <<< "$log" | head -8 || true
    grep -q "$EXPECT_NTP" <<< "$log"
fi
if [ -n "${EXPECT_CONNECTIONS:-}" ]; then
    got=$(grep -c "^client connected" "$ESP/pool.log" || true)
    echo "pool saw $got connections, expected at least $EXPECT_CONNECTIONS"
    [ "$got" -ge "$EXPECT_CONNECTIONS" ]
fi
