#!/usr/bin/env bash
cd "$(dirname "$0")/.."
source scripts/lib_qemu_ui.sh
setup_esp
TFTP=$(mktemp -d)
cp "$EFI" "$TFTP/scruple-uefi.efi"
cat > "$TFTP/scruple.conf" <<EOF
pool=10.0.2.2:9090
address=xsl1fromtftp
worker=tftpworker
threads=1
ntp=off
thermal=false
dashboard=false
EOF
rm -rf "$ESP/EFI" "$ESP/scruple.conf"
mkdir -p "$ESP/empty"
NIC_ARGS="-netdev user,id=n0,tftp=$TFTP,bootfile=scruple-uefi.efi -device e1000,netdev=n0,bootindex=0"
DISK_ARGS="-drive format=raw,file=fat:rw:$ESP/empty"
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$ESP/vars.fd"
echo "== PXE boot with no config on any drive: the config must come from the TFTP server"
start_qemu
for _ in $(seq 1 90); do log | grep -q "worker tftpworker" && break; sleep 1; done
log | grep -E "^import:|^config:|^pool " | head -8
stop_qemu
rm -rf "$TFTP"
log | grep -q "worker tftpworker" && echo PXE CONFIG OK || { echo "config was not loaded over TFTP"; log | tail -15; exit 1; }
