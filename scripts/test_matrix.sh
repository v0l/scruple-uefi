#!/bin/bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

run() {
    local name=$1; shift
    local script=scripts/run_qemu.sh
    if [ "${1:-}" = "--script" ]; then script=$2; shift 2; fi
    if env "$@" "$script" > "/tmp/scruple-uefi-matrix-$name.log" 2>&1; then
        echo "PASS $name: $(grep -o 'SELFTEST OK.*' "/tmp/scruple-uefi-matrix-$name.log" | tail -1)"
    else
        echo "FAIL $name (see /tmp/scruple-uefi-matrix-$name.log)"
        FAILED=1
    fi
}

FAILED=0
run ws-1core CPUS=1 ACCEPT=3
run ws-4core CPUS=4 ACCEPT=8
run wss-2core TLS=1 CPUS=2 ACCEPT=3
run reconnect CPUS=2 ACCEPT=6 DROP_AFTER=2 EXPECT_CONNECTIONS=3 TIMEOUT=400
run vardiff CPUS=2 ACCEPT=8 RAISE_AFTER=4 MAX_ABOVE_TARGET=0 TIMEOUT=400
run vardiff-ack CPUS=2 ACCEPT=12 RAISE_AFTER=4 RAISE_VIA=ack MAX_ABOVE_TARGET=0 TIMEOUT=400
run ntp-fixes-clock TLS=1 CPUS=2 ACCEPT=2 CERT_FROM_YEAR=2026 RTC_BASE=2020-01-01T00:00:00 NTP_MODE=ok EXPECT_NTP=clock.offset TIMEOUT=120
run ntp-silent CPUS=2 ACCEPT=2 NTP_MODE=silent EXPECT_NTP=keeping.the.firmware.clock TIMEOUT=120
run ntp-spoofed CPUS=2 ACCEPT=2 NTP_MODE=wrong-originate EXPECT_NTP=ignoring.reply TIMEOUT=120
run ntp-dhcp-option --script scripts/run_dhcp_option.sh TIMEOUT=200
run ntp-dhcp-dead-falls-back --script scripts/run_dhcp_option.sh NTP_SERVER_MODE=silent EXPECT_NTP="trying the next server" TIMEOUT=200
run setup-screen --script scripts/run_setup_screen.sh TIMEOUT=300
run dashboard --script scripts/run_dashboard.sh TIMEOUT=300
run crash-panic CPUS=2 ACCEPT=6 CRASH_TEST=panic:6 WATCHDOG=15 EXPECT_RECOVERY=previous.run.ended.in.a.panic TIMEOUT=300
run crash-hang CPUS=2 ACCEPT=6 CRASH_TEST=hang:6 WATCHDOG=15 EXPECT_RECOVERY=previous.run.did.not.finish.cleanly TIMEOUT=300
run safe-mode-display CPUS=2 ACCEPT=3 DASHBOARD=true CRASH_AT="opening the display" WATCHDOG=15 EXPECT_RECOVERY="safe mode: using .blt,dashboard. workarounds" TIMEOUT=400
run safe-mode-sensor CPUS=2 ACCEPT=3 THERMAL_ON=true CRASH_AT="reading the thermal sensor" WATCHDOG=15 EXPECT_RECOVERY="safe mode: using .thermal. workarounds" TIMEOUT=300
run thermal CPUS=4 ACCEPT=600 FAKE_TEMP=60:100:6 TEMP_MAX=80 TEMP_CRIT=90 TIMEOUT=400
run full-8core CPUS=8 MEM=8192 FULL_MEM=true ACCEPT=20 TIMEOUT=500
exit $FAILED
