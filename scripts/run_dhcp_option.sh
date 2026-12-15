#!/bin/bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

if [ -z "${INSIDE_NS:-}" ]; then
    exec unshare -Urn env INSIDE_NS=1 "$0" "$@"
fi

TIMEOUT=${TIMEOUT:-200}
NTP_OPTION=${NTP_OPTION:-10.0.3.1}
DHCP_NTP_PORT=123
CPUS=${CPUS:-2}
ACCEPT=${ACCEPT:-2}

cargo build --release -p scruple-uefi
EFI=target/x86_64-uefi-sse/release/scruple-uefi.efi
(cd tools/testpool && cargo +stable build --release --target x86_64-unknown-linux-gnu \
    --config 'unstable.build-std=[]' --config 'build.target="x86_64-unknown-linux-gnu"')
POOL=tools/testpool/target/x86_64-unknown-linux-gnu/release/testpool

ESP=$(mktemp -d)
trap 'kill ${POOL_PID:-0} ${QEMU_PID:-0} ${DHCP_PID:-0} 2>/dev/null || true; rm -rf "$ESP"' EXIT

ip link set lo up
ip tuntap add dev tap0 mode tap
ip addr add 10.0.3.1/24 dev tap0
ip link set tap0 up

cat > "$ESP/udhcpd.conf" <<EOF
start 10.0.3.100
end 10.0.3.110
interface tap0
lease_file $ESP/leases
opt subnet 255.255.255.0
opt router 10.0.3.1
opt dns 10.0.3.1
${NTP_OPTION:+opt ntpsrv $NTP_OPTION}
EOF
touch "$ESP/leases"
busybox udhcpd -f -S "$ESP/udhcpd.conf" > "$ESP/dhcp.log" 2>&1 &
DHCP_PID=$!

mkdir -p "$ESP/EFI/BOOT"
cp "$EFI" "$ESP/EFI/BOOT/BOOTX64.EFI"
cat > "$ESP/scruple.conf" <<EOF
pool=10.0.3.1:9090
address=dxsl1selftest
worker=selftest
threads=0
stop_after=$ACCEPT
ntp=auto
EOF
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$ESP/vars.fd"

NTP_BIND="0.0.0.0:123" NTP_MODE=${NTP_SERVER_MODE:-ok} "$POOL" 0.0.0.0:9090 > "$ESP/pool.log" 2>&1 &
POOL_PID=$!
sleep 1

qemu-system-x86_64 \
    -machine q35 -cpu host -smp "$CPUS" -m 2048 -accel kvm \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$ESP/vars.fd" \
    -drive format=raw,file=fat:rw:"$ESP" \
    -netdev tap,id=n0,ifname=tap0,script=no,downscript=no -device e1000,netdev=n0 \
    -display none -serial stdio -monitor none -no-reboot > "$ESP/qemu.log" 2>&1 &
QEMU_PID=$!

for _ in $(seq 1 "$TIMEOUT"); do
    if ! kill -0 $QEMU_PID 2>/dev/null; then break; fi
    if grep -q "SELFTEST OK" "$ESP/qemu.log" 2>/dev/null; then break; fi
    sleep 1
done

log=$(sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g; s/\r//g' "$ESP/qemu.log")
grep -E "^dhcp:|^ntp:|SELFTEST" <<< "$log" | head -10 || true
echo "=== ntp server log ==="
grep -E "NTP" "$ESP/pool.log" | head -4 || true
grep -q "SELFTEST OK" <<< "$log"
EXPECT=${EXPECT_NTP:-"ntp: 10.0.3.1 (dhcp) answered"}
grep -qF "$EXPECT" <<< "$log"
