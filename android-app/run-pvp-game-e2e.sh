#!/usr/bin/env bash
# Two devices, a whole game, one settlement.
#
# `run-pvp-stake-e2e.sh` stops where both stakes are held. This continues: the match is begun, seven plies are played
# by the two devices themselves — each signing its own moves — the winner reports the result, the loser tries the same
# and is refused, and the service is asked what it settled.
#
# The script coordinates and asserts; it never signs anything. Every signature comes from a device's own wallet, and
# the only thing the two devices agree on is what the service says.
#
# Usage: ./run-pvp-game-e2e.sh            (requirement: the games service on 127.0.0.1:8095, schema 29)
#   AVD_A, AVD_B, SERVICE_URL, BOOT_TIMEOUT, EXPECT_CHARGE, GAMES_DB_PATH override.
#   ADDRESSES_ONLY=on boots, installs, prints each device's wallet address and stops — the step before a funded run.
#   PVP_PHRASE_A_FILE / PVP_PHRASE_B_FILE give each device its own phrase; without them the test's public phrases
#   apply, which is fine for dust and wrong for anything funded.
#
# GAMES_DB_PATH is required, not optional: the settled match is charged into `match_charges` in that database and
# the last step reads the row back. Without it the run could only rewrite the sentence "the charge row exists" —
# it would have nothing to look at.
#
# EXPECT_CHARGE=off (default) proves the match settled and the charge row exists; the transfer itself is refused
# because these wallets hold nothing on chain 3. EXPECT_CHARGE=on is the LIVE case: two funded wallets, and the
# charge has to reach `settled` with a transaction hash.
set -uo pipefail
cd "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)" || exit 1
. ./env.sh

PKG=cc.ultranet.ultraverse
RUNNER="$PKG.test/androidx.test.runner.AndroidJUnitRunner"
CLASS="$PKG.PvpStakeDeviceTest"
APK=app/build/outputs/apk/debug/app-debug.apk
TEST_APK=app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
# The service binary that answers `pool-audit`; the script sits in android-app/, the binary in the repo's target/.
GAMES_BIN=${GAMES_BIN:-$(CDPATH= cd -- .. && pwd)/target/debug/ultranet-games}
AVD_A=${AVD_A:-$(emulator -list-avds | head -1)}
AVD_B=${AVD_B:-UltraVerse_E2E_B}
SERVICE_URL=${SERVICE_URL:-http://127.0.0.1:8095/api/games}
BOOT_TIMEOUT=${BOOT_TIMEOUT:-420}
EXPECT_CHARGE=${EXPECT_CHARGE:-off}
# The phrase each device derives its wallet from, when a run is going to be funded. Hex is not involved: these are
# the 12 words, in a file outside the repository, pushed to the device and deleted from no place else.
PVP_PHRASE_A_FILE=${PVP_PHRASE_A_FILE:-}
PVP_PHRASE_B_FILE=${PVP_PHRASE_B_FILE:-}
# Print what each device's wallet is and stop, so a funded run can be told which addresses to pay into.
ADDRESSES_ONLY=${ADDRESSES_ONLY:-off}
PIDS=()

log() { printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }
die() { printf '[%s] cannot run: %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; exit 2; }
marker() { adb -s "$1" logcat -d -s PVP:I 2>/dev/null | grep -o "$2=[^ ]*" | tail -1 | cut -d= -f2; }
# One field of the service's transcript answer, so a before/after comparison needs no other tool.
moves_field() { curl -fsS -m 10 --noproxy '*' "$1/moves" | python3 -c "import json,sys; print(json.load(sys.stdin).get('$2',''))"; }

cleanup() {
    for serial in emulator-5554 emulator-5556; do
        # The buffers die with the device: keep what the flows logged before the emulator is gone.
        timeout 20 adb -s "$serial" logcat -d -s PVP:I > "build/e2e-$serial.logcat" 2>/dev/null
        timeout 30 adb -s "$serial" emu kill >/dev/null 2>&1
    done
    for pid in "${PIDS[@]:-}"; do kill "$pid" 2>/dev/null; done
}
trap cleanup EXIT INT TERM

# ---------------------------------------------------------------- preflight
curl -fsS --noproxy '*' "$SERVICE_URL/status" >/dev/null 2>&1 || die "no games service at $SERVICE_URL"
[ -f "$APK" ] && [ -f "$TEST_APK" ] || die "build the APKs first: ./gradlew :app:assembleDebug :app:assembleDebugAndroidTest"

image_package() {
    if [ -n "${IMAGE_PACKAGE:-}" ]; then printf '%s' "$IMAGE_PACKAGE"; return; fi
    local rel
    rel=$(cd "$ANDROID_HOME/system-images" 2>/dev/null && find . -mindepth 3 -maxdepth 3 -type d | head -1)
    [ -n "$rel" ] && printf 'system-images;%s' "$(printf '%s' "${rel#./}" | tr '/' ';')"
}

if ! emulator -list-avds | grep -qx "$AVD_B"; then
    package=$(image_package)
    [ -n "$package" ] || die "cannot tell which system image to clone; set IMAGE_PACKAGE"
    log "creating $AVD_B from $package"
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
    timeout 60 adb -s "$serial" uninstall "$PKG.test" >/dev/null 2>&1
    timeout 60 adb -s "$serial" uninstall "$PKG" >/dev/null 2>&1
    : > "$log"
    timeout 300 adb -s "$serial" install -r -t "$APK" >> "$log" 2>&1 || { tail -n 3 "$log" >&2; return 1; }
    timeout 300 adb -s "$serial" install -r -t "$TEST_APK" >> "$log" 2>&1 || { tail -n 3 "$log" >&2; return 1; }
    timeout 30 adb -s "$serial" shell pm clear "$PKG" >/dev/null 2>&1
    # The phrase is pushed after the app data is cleared, so a funded run's wallet is the one the file names. With no
    # file the test's own phrases apply — and a stale file from an earlier funded run is removed, so a run cannot
    # silently inherit a wallet somebody paid into.
    phrase_file=""
    case "$serial" in
        emulator-5554) phrase_file=$PVP_PHRASE_A_FILE ;;
        emulator-5556) phrase_file=$PVP_PHRASE_B_FILE ;;
    esac
    if [ -n "$phrase_file" ]; then
        [ -f "$phrase_file" ] || die "no phrase file at $phrase_file for $serial"
        timeout 30 adb -s "$serial" push "$phrase_file" /data/local/tmp/pvp-phrase >/dev/null 2>&1 \
            || die "could not push the phrase file to $serial"
        log "$serial carries its own phrase"
    else
        timeout 20 adb -s "$serial" shell rm -f /data/local/tmp/pvp-phrase >/dev/null 2>&1
    fi
    adb -s "$serial" logcat -c
}

run_role() {
    local serial="$1" method="$2"; shift 2
    local logfile="build/e2e-$serial-$method.log"
    local logcatfile="build/e2e-$serial-$method.logcat"
    # Every role starts with an empty buffer: a line from an earlier role would look like a changed identity.
    timeout 20 adb -s "$serial" logcat -c >/dev/null 2>&1
    timeout 600 adb -s "$serial" shell am instrument -w -r \
        -e class "$CLASS#$method" "$@" "$RUNNER" > "$logfile" 2>&1
    local status=$?
    # Only what this role logged: the buffer was cleared a moment ago and nothing else runs on the device.
    timeout 30 adb -s "$serial" logcat -d -v threadtime > "$logcatfile" 2>/dev/null
    [ "$status" -eq 0 ] || return "$status"
    grep -q "OK (1 test)" "$logfile"
}

# ---------------------------------------------------------------- the run
# A role is run for a device, and the device decides the wallet: A carries the marker, B does not.
run_for() {
    local serial="$1"; shift
    if [ "$serial" = "emulator-5554" ]; then
        run_role "$serial" "$@" -e pvpWalletA 1
    else
        run_role "$serial" "$@"
    fi
}

A=emulator-5554
B=emulator-5556
start_device "$AVD_A" 5554 || die "$AVD_A did not boot"
start_device "$AVD_B" 5556 || die "$AVD_B did not boot"
install_on "$A" || die "the APK did not install on A"
install_on "$B" || die "the APK did not install on B"

# A funded run starts here: the phrase decides the wallet, so the addresses have to be read off the devices before
# anyone is asked to pay into them. Nothing is signed and no match is declared in this mode.
if [ "$ADDRESSES_ONLY" = "on" ]; then
    run_for "$A" whoami -e pvpRole whoami || die "A did not say which wallet it holds"
    ADDRESS_A=$(marker "$A" "ADDRESS")
    run_for "$B" whoami -e pvpRole whoami || die "B did not say which wallet it holds"
    ADDRESS_B=$(marker "$B" "ADDRESS")
    [ -n "$ADDRESS_A" ] && [ -n "$ADDRESS_B" ] || die "a device did not report an address"
    echo
    echo "ADDRESSES A=$ADDRESS_A B=$ADDRESS_B"
    log "nothing was signed; fund these two addresses before a funded run"
    exit 0
fi

log "A announces its address; the two devices are different wallets by phrase, not by chance"
run_for "$A" announce -e pvpRole announce || die "A did not announce"
HOST=$(marker "$A" "ADDRESS")
[ -n "$HOST" ] || die "A did not announce an address; see build/e2e-$A-announce.log"
log "A is ${HOST:0:12}…"

log "B declares the match naming A and stakes its side; A accepts and stakes its own"
run_for "$B" declareAndStake -e pvpRole declare -e pvpHostAddress "$HOST" &
DECLARING=$!
CODE=""
for _ in $(seq 1 60); do
    CODE=$(marker "$B" "DECLARED")
    [ -n "$CODE" ] && break
    sleep 2
done
[ -n "$CODE" ] || die "B never declared a match; see build/e2e-$B-declareAndStake.log"
log "B declared $CODE"

run_for "$A" acceptAndStake -e pvpRole accept -e pvpCode "$CODE" || die "A did not reach both stakes held"
wait "$DECLARING" 2>/dev/null || die "B never reported both stakes held"

MATCH_URL="$SERVICE_URL/matches/530bc94d06453de7d659cf0c5ca53487/$CODE"
MATCH=$(curl -fsS --noproxy '*' "$MATCH_URL")
printf '%s' "$MATCH" | grep -q '"white":"held"' || die "the service does not report white held: $MATCH"
printf '%s' "$MATCH" | grep -q '"black":"held"' || die "the service does not report black held: $MATCH"
log "both stakes held; A is White (it declared first and the lobby names the host as White is not assumed here)"

# Who plays White: the service says which address is white, and the roles follow from it rather than from a guess.
WHITE=$(printf '%s' "$MATCH" | python3 -c 'import json,sys; print(json.load(sys.stdin)["white"])')
A_SIDE=$([ "$HOST" = "$WHITE" ] && printf white || printf black)
B_SIDE=$([ "$A_SIDE" = white ] && printf black || printf white)
log "A plays $A_SIDE, B plays $B_SIDE"

run_for "$B" startGame -e pvpRole start -e pvpCode "$CODE" || die "B could not begin the match"
PLAYING=$(marker "$B" "PLAYING")
[ "$PLAYING" = "$CODE" ] || die "B did not report the match playing"
log "the match is playing"

# N3a: a fresh process reads the match back before anyone moves. The empty board has to come from the service as
# much as the played one does — a board that is only right once moves exist was never rebuilt.
log "a fresh process on B reads the match back from the service"
run_for "$B" reconnect -e pvpRole reconnect -e pvpCode "$CODE" -e pvpExpectPlies 0 \
    || die "B could not read the match back"
grep -q "RECONNECTED=0 .*state=playing" "build/e2e-$B-reconnect.logcat" \
    || die "the reconnect did not see the match playing at zero plies; see build/e2e-$B-reconnect.logcat"
cp "build/e2e-$B-reconnect.logcat" build/e2e-reconnect-0.logcat

# N1: a ply the black device may not play, signed with its own key and posted anyway. The board flow refuses this
# locally, so the role posts the message itself — the refusal has to be the service's, and nothing may be stored.
OUT_OF_TURN=$([ "$A_SIDE" = black ] && printf '%s' "$A" || printf '%s' "$B")
BEFORE_PLIES=$(moves_field "$MATCH_URL" plies)
BEFORE_DIGEST=$(moves_field "$MATCH_URL" transcript_digest)
log "the black device plays a ply that is not its own"
run_for "$OUT_OF_TURN" playOutOfTurn -e pvpRole outOfTurn -e pvpCode "$CODE" \
    || log "note: the out-of-turn role exited non-zero; the refusal line decides"
grep -q "OUT_OF_TURN=not_your_turn" "build/e2e-$OUT_OF_TURN-playOutOfTurn.logcat" \
    || die "the service did not refuse the ply out of turn; see build/e2e-$OUT_OF_TURN-playOutOfTurn.logcat"
[ "$(moves_field "$MATCH_URL" plies)" = "$BEFORE_PLIES" ] || die "a refused ply was stored"
[ "$(moves_field "$MATCH_URL" transcript_digest)" = "$BEFORE_DIGEST" ] || die "a refused ply moved the transcript"
log "the refused ply left the transcript at $BEFORE_PLIES plies, same digest"

run_for "$A" playMyPlies -e pvpRole play -e pvpCode "$CODE" -e pvpSide "$A_SIDE" &
APLAY=$!
run_for "$B" playMyPlies -e pvpRole play -e pvpCode "$CODE" -e pvpSide "$B_SIDE" || die "B did not finish its plies"
wait "$APLAY" || die "A did not finish its plies"
log "seven plies played by the two devices themselves"

FINISHED=$(curl -fsS --noproxy '*' "$SERVICE_URL/matches/530bc94d06453de7d659cf0c5ca53487/$CODE/moves")
printf '%s' "$FINISHED" | grep -q '"outcome":"white_wins"' || die "the transcript is not the mate: $FINISHED"
printf '%s' "$FINISHED" | grep -q '"plies":7' || die "the transcript is not seven plies: $FINISHED"

# N3b: the same fresh process, now that the moves exist. The played board has to be rebuilt out of the transcript.
log "a fresh process on B rebuilds the finished game from the transcript alone"
run_for "$B" reconnect -e pvpRole reconnect -e pvpCode "$CODE" -e pvpExpectPlies 7 \
    || die "B could not rebuild the finished game"
grep -q "RECONNECTED=7 .*finished=true" "build/e2e-$B-reconnect.logcat" \
    || die "the reconnect did not see a finished seven-ply game; see build/e2e-$B-reconnect.logcat"
cp "build/e2e-$B-reconnect.logcat" build/e2e-reconnect-7.logcat

log "the winner reports the finished game"
WINNER=$A; WINNER_SIDE=$A_SIDE; LOSER=$B; LOSER_SIDE=$B_SIDE
[ "$A_SIDE" = "black" ] && { WINNER=$B; WINNER_SIDE=$B_SIDE; LOSER=$A; LOSER_SIDE=$A_SIDE; }
# The addresses come from the service's own report, not from a marker: only the announcing device ever logs one,
# and an empty opponent argument makes `am` misread the command line as an invalid user id.
side_address() {
    printf '%s' "$MATCH" | python3 -c "import json,sys; m=json.load(sys.stdin); print(m['$1'])"
}
if [ "$WINNER_SIDE" = "white" ]; then
    WINNER_ADDRESS=$(side_address white); LOSER_ADDRESS=$(side_address black)
else
    WINNER_ADDRESS=$(side_address black); LOSER_ADDRESS=$(side_address white)
fi
[ -n "$WINNER_ADDRESS" ] && [ -n "$LOSER_ADDRESS" ] || die "the match report named no players: $MATCH"
WINNER_OPPONENT=$LOSER_ADDRESS

# N2: the same game reported with three plies instead of seven. Signed and posted like a real result, so the
# refusal has to be the service's; that the real report afterwards settles is what proves nothing was written.
BEFORE_SHORT=$(moves_field "$MATCH_URL" transcript_digest)
log "the loser reports the same game with three plies instead of seven"
run_for "$LOSER" reportShort -e pvpRole shortReport -e pvpCode "$CODE" -e pvpSide "$LOSER_SIDE" \
    -e pvpOpponent "$WINNER_ADDRESS" \
    || log "note: the short-report role exited non-zero; the refusal line decides"
grep -q "SHORT_REPORT=transcript_mismatch" "build/e2e-$LOSER-reportShort.logcat" \
    || die "a three-ply report was not refused for the transcript; see build/e2e-$LOSER-reportShort.logcat"
[ "$(moves_field "$MATCH_URL" match_state)" = "playing" ] || die "a refused report changed the match's state"
[ "$(moves_field "$MATCH_URL" transcript_digest)" = "$BEFORE_SHORT" ] || die "a refused report moved the transcript"
log "the short report was refused, and the match is still playing"

run_for "$WINNER" reportGame -e pvpRole report -e pvpCode "$CODE" -e pvpSide "$WINNER_SIDE" -e pvpOpponent "$WINNER_OPPONENT" \
    || die "the winner could not report the game"
[ "$(marker "$WINNER" "SETTLED")" = "$CODE" ] || die "the winner's report did not settle the match"

log "the loser reports the same game, and the service refuses it as already settled"
run_for "$LOSER" reportGame -e pvpRole report -e pvpCode "$CODE" -e pvpSide "$LOSER_SIDE" -e pvpOpponent "$WINNER_ADDRESS" \
    || log "note: the loser's role exited non-zero; the refusal line decides"
# One device, one key: every role of a run has to open the same stored wallet, or a refusal is about the
# harness rather than the move. Compared here — before the refusal is believed and before the settlement is
# read — so a changed identity cannot pass for a decision the service made.
#
# A role that logged no line is a failure, not a skip. The first version of this check treated it as a skip and
# therefore compared nothing: the line carried the whole 5 184-character Dilithium key, `logcat` cut it at 4 000,
# and the address it was supposed to prove never reached the buffer. It now logs a fingerprint with the address
# and createdAt in front of it.
same_wallet() {
    local serial="$1"; shift
    local first="" role line
    for role in "$@"; do
        # The role name is camelCase for the newer checks, so the class is both cases: `[a-z]*` stopped at the
        # capital and reported a line that was there as missing.
        line=$(grep -o "WALLET role=[A-Za-z]* address=[0-9a-f]* createdAt=[0-9]* keyHash=[0-9a-f]* keyLength=[0-9]*" \
            "build/e2e-$serial-$role.logcat" 2>/dev/null | head -1 | sed 's/role=[A-Za-z]* //')
        [ -n "$line" ] || { printf 'no WALLET line in the %s role on %s\n' "$role" "$serial" >&2; return 1; }
        if [ -z "$first" ]; then
            first="$line"
        elif [ "$line" != "$first" ]; then
            printf 'the wallet changed between roles on %s:\n  %s\n  %s\n' "$serial" "$first" "$line" >&2
            return 1
        fi
    done
    printf '%s' "$first"
}

# The point of the original mismatch: the key that signs has to be the key the record holds, in every role that
# signs. Roles that never sign (the lobby ones) log no SIGNED line, and that is not a pass or a failure.
signed_matches() {
    local serial="$1" stored="$2"; shift 2
    local role signed
    for role in "$@"; do
        signed=$(grep -o "SIGNED role=[A-Za-z]* address=[0-9a-f]*" "build/e2e-$serial-$role.logcat" 2>/dev/null \
            | head -1 | cut -d= -f3)
        [ -n "$signed" ] || continue
        if [ "$signed" != "$stored" ]; then
            printf 'the %s role on %s signed as %s, but the stored wallet is %s\n' \
                "$role" "$serial" "$signed" "$stored" >&2
            return 1
        fi
    done
}

# The roles differ per device: the negative checks run on whichever side the service made white or black. The names
# are the *methods*, because the log file is named after the method and not after the `pvpRole` marker it carries.
A_ROLES="announce acceptAndStake playMyPlies reportGame"
B_ROLES="declareAndStake startGame reconnect playMyPlies reportGame"
if [ "$OUT_OF_TURN" = "$A" ]; then A_ROLES="$A_ROLES playOutOfTurn"; else B_ROLES="$B_ROLES playOutOfTurn"; fi
if [ "$LOSER" = "$A" ]; then A_ROLES="$A_ROLES reportShort"; else B_ROLES="$B_ROLES reportShort"; fi
A_WALLET=$(same_wallet "$A" $A_ROLES) || die "A opened a different wallet in different roles"
B_WALLET=$(same_wallet "$B" $B_ROLES) || die "B opened a different wallet in different roles"
A_ADDRESS=$(printf '%s' "$A_WALLET" | sed -n 's/.*address=\([0-9a-f]*\).*/\1/p')
B_ADDRESS=$(printf '%s' "$B_WALLET" | sed -n 's/.*address=\([0-9a-f]*\).*/\1/p')
signed_matches "$A" "$A_ADDRESS" announce acceptAndStake playMyPlies reportGame \
    || die "a role on A signed with a key that is not the stored wallet"
signed_matches "$B" "$B_ADDRESS" declareAndStake startGame playMyPlies reportGame \
    || die "a role on B signed with a key that is not the stored wallet"
log "one key per device across every role: A ${A_ADDRESS:0:12}…, B ${B_ADDRESS:0:12}…"

grep -q "ALREADY_SETTLED" "build/e2e-$LOSER-reportGame.logcat" || die "the second report was not refused; see build/e2e-$LOSER-reportGame.logcat"

SETTLED=$(curl -fsS --noproxy '*' "$MATCH_URL")
printf '%s' "$SETTLED" | grep -q '"state":"settled"' || die "the match is not settled: $SETTLED"
log "the service reports the match settled"

MOVES=$(curl -fsS --noproxy '*' "$MATCH_URL/moves")
printf '%s' "$MOVES" | grep -q '"plies":7' || die "the transcript is not seven plies: $MOVES"
printf '%s' "$MOVES" | grep -q '"verified":true' || die "the transcript is not verified: $MOVES"
MOVES_DIGEST=$(printf '%s' "$MOVES" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("transcript_digest",""))')
[ -n "$MOVES_DIGEST" ] || die "the transcript carries no digest: $MOVES"
log "transcript_digest=${MOVES_DIGEST:0:16}… plies=7 verified=true"
# The report names two digests: the event's own bytes, and the transcript it was recorded for. The second is the
# one `/moves` answers with, so that is what is held against it — the two are different quantities and comparing
# the first to it only ever compares a receipt to a game. A missing value is a failure: the binding has to be
# named to be checked.
TRANSCRIPT=$(grep -o "TRANSCRIPT=[0-9a-f]*" "build/e2e-$WINNER-reportGame.logcat" 2>/dev/null | head -1 | cut -d= -f2)
[ -n "$TRANSCRIPT" ] || die "the winner's report named no transcript digest; the binding cannot be checked"
[ "$TRANSCRIPT" = "$MOVES_DIGEST" ] \
    || die "the report bound transcript ${TRANSCRIPT:0:16}… but the service answers ${MOVES_DIGEST:0:16}…"
log "the report bound the transcript the service answers with: ${TRANSCRIPT:0:16}…"
EVENT=$(grep -o "DIGEST=[0-9a-f]*" "build/e2e-$WINNER-reportGame.logcat" 2>/dev/null | head -1 | cut -d= -f2)
log "the event's own digest (a different quantity): ${EVENT:0:16}…"

# A third report: there is nothing left to record, and the transcript must not move.
BEFORE_DIGEST=$MOVES_DIGEST
run_for "$LOSER" reportGame -e pvpRole report -e pvpCode "$CODE" -e pvpSide "$LOSER_SIDE" -e pvpOpponent "$WINNER_ADDRESS" \
    >/dev/null 2>&1 || true
grep -q "ALREADY_SETTLED" "build/e2e-$LOSER-reportGame.logcat" || die "a third report was not refused"
AFTER_DIGEST=$(curl -fsS --noproxy '*' "$MATCH_URL/moves" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("transcript_digest",""))')
[ "$AFTER_DIGEST" = "$BEFORE_DIGEST" ] \
    || die "the transcript moved after a refused report: ${BEFORE_DIGEST:0:16}… → ${AFTER_DIGEST:0:16}…"
log "a third report is refused and the transcript did not move"

# ---------------------------------------------------------------- the money
# `pool-audit` is a subcommand of the service binary, not a route: it opens the store itself and prints one line
# per open charge. Read it through a copy — the service runs with WAL, so SQLite's own backup API is the only
# consistent read that never opens the live file for writing.
[ -n "${GAMES_DB_PATH:-}" ] || die "set GAMES_DB_PATH to the service's database, or the charge row is not read"
case "$GAMES_DB_PATH" in
    /*) GAMES_DB_ABS=$GAMES_DB_PATH ;;
    *) die "GAMES_DB_PATH must be an absolute path; this script changes directory before it reads it" ;;
esac
[ -f "$GAMES_DB_ABS" ] || die "no database at $GAMES_DB_ABS"
[ -x "$GAMES_BIN" ] || die "no service binary at $GAMES_BIN; build it with: cargo build --bin ultranet-games"
mkdir -p build/e2e-audit
AUDIT_COPY="build/e2e-audit/games-$CODE.db"
# How long a funded run gives the worker to relay the transfer and watch it mined. `settled` cannot exist the
# instant the report returns: the row is written `queued` by the settling transaction, and the worker submits the
# loser's own pre-signed envelope afterwards.
CHARGE_WAIT=${CHARGE_WAIT:-300}

# A consistent copy of the store, re-taken on every look: the worker keeps writing while it is being watched.
audit_copy() {
    rm -f "$AUDIT_COPY" "$AUDIT_COPY-wal" "$AUDIT_COPY-shm"
    python3 - "$GAMES_DB_ABS" "$AUDIT_COPY" <<'PY'
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as live, sqlite3.connect(sys.argv[2]) as copy:
    live.backup(copy)
PY
}

# state|detail|attempts|tx_hash|amount_units for this match, empty while the row does not exist yet.
read_charge() {
    audit_copy || return 1
    python3 - "$AUDIT_COPY" "$CODE" <<'PY'
import sqlite3, sys
rows = sqlite3.connect(sys.argv[1]).execute(
    "SELECT state, detail, attempts, tx_hash, amount_units FROM match_charges WHERE match_id = ?",
    (sys.argv[2],),
).fetchall()
print("|".join("" if value is None else str(value) for value in rows[0]) if rows else "")
PY
}

# One row per match, written by the transaction that settled it: the loser's stake, and what became of it.
CHARGE=$(read_charge) || die "could not read $GAMES_DB_ABS"
[ -n "$CHARGE" ] || die "the match settled with no match_charges row: nothing was claimed from the loser's stake"
IFS='|' read -r CHARGE_STATE CHARGE_DETAIL CHARGE_ATTEMPTS CHARGE_TX CHARGE_UNITS <<<"$CHARGE"
case "$CHARGE_STATE" in
    queued|submitted|settled|failed) ;;
    *) die "match_charges holds an unknown state '$CHARGE_STATE' for $CODE" ;;
esac

if [ "$EXPECT_CHARGE" = "on" ]; then
    # Waiting is part of the claim. A funded run that asserted at this instant would fail while the worker was
    # doing exactly what it should, and the faucet's per-address cooldown means a retry costs a day.
    started=$(date -u +%s)
    deadline=$((started + CHARGE_WAIT))
    while [ "$CHARGE_STATE" != "settled" ]; do
        [ "$CHARGE_STATE" = "failed" ] && die "the worker failed the charge: ${CHARGE_DETAIL:-no reason recorded}"
        [ "$(date -u +%s)" -ge "$deadline" ] \
            && die "the charge is still $CHARGE_STATE after ${CHARGE_WAIT}s; check the transfer against the chain"
        sleep 5
        CHARGE=$(read_charge) || die "could not read $GAMES_DB_ABS while waiting"
        IFS='|' read -r CHARGE_STATE CHARGE_DETAIL CHARGE_ATTEMPTS CHARGE_TX CHARGE_UNITS <<<"$CHARGE"
    done
    log "the worker settled the charge after $(( $(date -u +%s) - started ))s"
fi

log "match_charges: $CODE $CHARGE_STATE, $CHARGE_UNITS unit(s), ${CHARGE_ATTEMPTS:-0} attempt(s)${CHARGE_DETAIL:+, reason: $CHARGE_DETAIL}"

# The operator's own view has to agree, or the row is not the row the audit reads. Re-taken, because a funded run
# may have waited minutes for the worker.
audit_copy || die "could not copy $GAMES_DB_ABS for pool-audit"
GAMES_DB_PATH="$AUDIT_COPY" "$GAMES_BIN" pool-audit > build/e2e-audit/pool-audit.txt 2>&1 \
    || log "note: pool-audit exited non-zero; its PROBLEM lines are in build/e2e-audit/pool-audit.txt"
if [ "$CHARGE_STATE" = "settled" ]; then
    # A settled charge has left the open list, so the audit counts it instead of listing it.
    grep -qE "^PvP charges: .*, [1-9][0-9]* settled" build/e2e-audit/pool-audit.txt \
        || die "pool-audit counts no settled charge, but $CODE is settled; see build/e2e-audit/pool-audit.txt"
    log "pool-audit counts the charge as settled: $CODE left the open list"
else
    grep -q "^  $CHARGE_STATE  *$CODE" build/e2e-audit/pool-audit.txt \
        || die "pool-audit does not list $CODE as $CHARGE_STATE; see build/e2e-audit/pool-audit.txt"
    log "pool-audit lists $CODE as $CHARGE_STATE"
fi

if [ "$EXPECT_CHARGE" = "on" ]; then
    [ -n "$CHARGE_TX" ] || die "EXPECT_CHARGE=on but the settled charge carries no transaction hash"
    log "the charge settled: $CHARGE_TX"
else
    log "EXPECT_CHARGE=off: the row exists and is $CHARGE_STATE — the transfer is refused by an unfunded wallet"
fi

echo
echo "PASS  two devices, seven plies, one report, a refused second report, match $CODE settled (EXPECT_CHARGE=$EXPECT_CHARGE)"
