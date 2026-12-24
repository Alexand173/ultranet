#!/usr/bin/env bash
# Two devices, two wallets, two signatures: the PvP stake E2E.
#
# One emulator cannot show this. Each side signs its own declaration and its own stake with its own wallet, and the
# only thing they agree on is what the service says, so the run needs two installations and a real exchange between
# them. The devices are coordinated by the service and by this script: B prints the code it declared, the script
# reads it from logcat and hands it to A, and both then wait for the service to report both stakes held.
#
# The negative case is a deliberately skewed server clock: the terms carry a deadline the service considers dead,
# and nothing may look agreed afterwards. The phone's own clock is not touched — it no longer decides anything.
#
# Status 2026-12-24: NOT YET GREEN. Both emulators boot, both installs succeed, and the run stops at the first step
# (A announces its address) because no `PVP ADDRESS` marker reaches logcat. The two argument bugs found so far — a
# BIP39 phrase re-split by `adb shell`, and a negative number read as an option by `am` — are fixed; the remaining
# one is in the announce step itself. Do not quote this run as evidence until it prints PASS.
#
# Usage: ./run-pvp-stake-e2e.sh            (requirement: the games service on 127.0.0.1:8095, schema 27)
#   AVD_A, AVD_B, SERVICE_URL, BOOT_TIMEOUT override.
set -uo pipefail
cd "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)" || exit 1
. ./env.sh

PKG=cc.ultranet.ultraverse
RUNNER="$PKG.test/androidx.test.runner.AndroidJUnitRunner"
CLASS="$PKG.PvpStakeDeviceTest"
APK=app/build/outputs/apk/debug/app-debug.apk
TEST_APK=app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
AVD_A=${AVD_A:-$(emulator -list-avds | head -1)}
AVD_B=${AVD_B:-UltraVerse_E2E_B}
SERVICE_URL=${SERVICE_URL:-http://127.0.0.1:8095/api/games}
BOOT_TIMEOUT=${BOOT_TIMEOUT:-420}
PIDS=()

log() { printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }
die() { printf '[%s] cannot run: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; exit 2; }
marker() { adb -s "$1" logcat -d -s PVP:I 2>/dev/null | grep -o "$2=[^ ]*" | tail -1 | cut -d= -f2; }

cleanup() {
    for serial in emulator-5554 emulator-5556; do timeout 30 adb -s "$serial" emu kill >/dev/null 2>&1; done
    for pid in "${PIDS[@]:-}"; do kill "$pid" 2>/dev/null; done
}
trap cleanup EXIT INT TERM

# ---------------------------------------------------------------- preflight
curl -fsS "$SERVICE_URL/status" >/dev/null 2>&1 || die "no games service at $SERVICE_URL"
[ -f "$APK" ] && [ -f "$TEST_APK" ] || die "build the APKs first: ./gradlew :app:assembleDebug :app:assembleDebugAndroidTest"

# The system image the existing AVD runs on, named the way avdmanager wants it. Read from the SDK rather than from
# the AVD's config.ini, which does not carry the package path on every emulator build.
image_package() {
    if [ -n "${IMAGE_PACKAGE:-}" ]; then printf '%s' "$IMAGE_PACKAGE"; return; fi
    local rel
    rel=$(cd "$ANDROID_HOME/system-images" 2>/dev/null && find . -mindepth 3 -maxdepth 3 -type d | head -1)
    [ -n "$rel" ] && printf 'system-images;%s' "$(printf '%s' "${rel#./}" | tr '/' ';')"
}

if ! emulator -list-avds | grep -qx "$AVD_B"; then
    package=$(image_package)
    [ -n "$package" ] || die "cannot tell which system image to clone; set IMAGE_PACKAGE"
    log "creating $AVD_B from $package (a second writable userdata is what makes a second wallet possible)"
    echo no | avdmanager create avd -n "$AVD_B" -k "$package" --force >/dev/null || die "could not create $AVD_B"
fi

start_device() {
    local avd="$1" port="$2"
    log "booting $avd on port $port"
    nohup emulator -avd "$avd" -port "$port" -no-window -no-audio -no-boot-anim -no-snapshot \
        -gpu swiftshader_indirect -memory 2048 -cores 2 > "build/e2e-$port.log" 2>&1 &
    PIDS+=("$!")
    local waited=0 serial="emulator-$port"
    while ((waited < BOOT_TIMEOUT)); do
        if [ "$(timeout 15 adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ]; then
            log "$avd booted after ${waited}s"
            return 0
        fi
        sleep 5
        waited=$((waited + 5))
    done
    return 1
}

install_on() {
    local serial="$1" log="build/e2e-$1-install.log"
    # An AVD that ran a different build keeps it, and a debug APK over a release install is refused as
    # INSTALL_FAILED_UPDATE_INCOMPATIBLE. Removing first makes the run independent of what the image last saw.
    timeout 60 adb -s "$serial" uninstall "$PKG.test" >/dev/null 2>&1
    timeout 60 adb -s "$serial" uninstall "$PKG" >/dev/null 2>&1
    : > "$log"
    timeout 300 adb -s "$serial" install -r -t "$APK" >> "$log" 2>&1 || { tail -n 3 "$log" >&2; return 1; }
    timeout 300 adb -s "$serial" install -r -t "$TEST_APK" >> "$log" 2>&1 || { tail -n 3 "$log" >&2; return 1; }
    timeout 30 adb -s "$serial" shell pm clear "$PKG" >/dev/null 2>&1
}

run_role() {
    local serial="$1" method="$2"; shift 2
    timeout 300 adb -s "$serial" shell am instrument -w -r \
        -e class "$CLASS#$method" "$@" "$RUNNER" > "build/e2e-$serial-$method.log" 2>&1
}

# ---------------------------------------------------------------- the run
A=emulator-5554
B=emulator-5556
start_device "$AVD_A" 5554 || die "$AVD_A did not boot"
start_device "$AVD_B" 5556 || die "$AVD_B did not boot"
install_on "$A" || die "the APK did not install on A"
install_on "$B" || die "the APK did not install on B"

log "A announces its address; the two devices are different wallets by phrase, not by chance"
run_role "$A" announce -e pvpRole announce
HOST=$(marker "$A" "ADDRESS")
[ -n "$HOST" ] || die "A did not announce an address; see build/e2e-$A-announce.log"
log "A is ${HOST:0:12}…"

log "B declares the match naming A, and stakes its own side once A accepts"
run_role "$B" declareAndStake -e pvpRole declare -e pvpHostAddress "$HOST" &
DECLARING=$!

CODE=""
for _ in $(seq 1 60); do
    CODE=$(marker "$B" "DECLARED")
    [ -n "$CODE" ] && break
    sleep 2
done
[ -n "$CODE" ] || die "B never declared a match; see build/e2e-$B-declareAndStake.log"
log "B declared ${CODE}; A accepts it and stakes its side"

run_role "$A" acceptAndStake -e pvpRole accept -e pvpCode "$CODE" >>/dev/null 2>&1
A_OK=$(grep -c "OK (1 test)" "build/e2e-$A-acceptAndStake.log" 2>/dev/null || true)
wait "$DECLARING" 2>/dev/null
B_OK=$(grep -c "OK (1 test)" "build/e2e-$B-declareAndStake.log" 2>/dev/null || true)
[ "${A_OK:-0}" -ge 1 ] || die "A did not reach both stakes held; see build/e2e-$A-acceptAndStake.log"
[ "${B_OK:-0}" -ge 1 ] || die "B did not reach both stakes held; see build/e2e-$B-declareAndStake.log"

MATCH=$(curl -fsS "$SERVICE_URL/matches/530bc94d06453de7d659cf0c5ca53487/$CODE")
printf '%s' "$MATCH" | grep -q '"white":"held"' || die "the service does not report white held: $MATCH"
printf '%s' "$MATCH" | grep -q '"black":"held"' || die "the service does not report black held: $MATCH"
log "the service reports both stakes held for $CODE"

log "negative: a skewed server clock must be refused, and must not look agreed"
run_role "$A" aSkewedServerClockIsRefused -e pvpRole skewed -e pvpCode "$CODE" -e pvpSkew dead >/dev/null 2>&1
grep -q "OK (1 test)" "build/e2e-$A-aSkewedServerClockIsRefused.log" \
    || die "a dead deadline was not refused; see build/e2e-$A-aSkewedServerClockIsRefused.log"
log "a dead deadline was refused with bad_terms"

echo
echo "PASS  two devices, two wallets, two signatures, both stakes held ($CODE); a skewed clock refused"
