#!/usr/bin/env bash
# P1 deployment: ultranet-games with schema 22 and signed chess results.
#
# Run as root ON the production host, inside the approved P1 window. Every step is a gate: the first failure
# exits, and nothing after it runs.
#
# WHAT TO DO IF THIS STOPS
#   * Before step 5 (install): nothing has been replaced. `systemctl start ultranet-games` restores service
#     with the old binary and the old database; the backup directory is left for inspection.
#   * After step 5 (install) but before step 6 succeeds: the new binary may already have migrated the database
#     to schema 22, and the old binary refuses schema 22. Do NOT start the old binary against the migrated
#     database. Run rollback.sh with the printed backup directory: it stops the service, restores the old
#     binary, replaces the whole state set from the archive, proves the restored database, and starts.
#   * After step 7 fails: same as above. A partial state is never repaired by hand-editing; the archive is the
#     only source of truth.
set -Eeuo pipefail
trap 'rc=$?; echo "STOP: line $LINENO failed (rc=$rc); nothing further will run." >&2; exit "$rc"' ERR

NEW_HASH=862fd470f463d2f5cb237f6b5000958cfc2ee221017cb1b659a339679d6428d8
NEW_BIN=/root/ultranet-games.862fd470
LIVE_BIN=/opt/ultranet-games/ultranet-games
STATE=/var/lib/ultranet-games
UNIT=ultranet-games
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
BK=/root/gate2-backup/$STAMP

# The backup directory exists before the first byte is written anywhere.
install -d -m 0700 /root/gate2-backup
install -d -m 0700 "$BK"

say() { printf '\n== %s\n' "$*"; }

say "0. what is running now, before anything is touched"
test -f "$NEW_BIN" || { echo "missing candidate $NEW_BIN"; exit 1; }
[ "$(sha256sum "$NEW_BIN" | cut -d' ' -f1)" = "$NEW_HASH" ] || { echo "candidate hash mismatch"; exit 1; }
PID=$(systemctl show -p MainPID --value "$UNIT")
if [ -z "$PID" ] || [ "$PID" = "0" ]; then echo "no main PID for $UNIT"; exit 1; fi
echo "main pid:  $PID"
echo "exe:       $(readlink "/proc/$PID/exe")"
EXE_HASH=$(sha256sum "/proc/$PID/exe" | cut -d' ' -f1)
DISK_HASH=$(sha256sum "$LIVE_BIN" | cut -d' ' -f1)
echo "running exe sha256: $EXE_HASH"
echo "on-disk  sha256:    $DISK_HASH"
if [ "$EXE_HASH" != "$DISK_HASH" ]; then
  echo "the running program is not the file on disk; refusing to replace either"
  exit 1
fi
printf '%s\n' "$EXE_HASH" > "$BK/RUNNING-EXE-SHA256"
df -h /opt "$STATE" | tail -2
systemctl status "$UNIT" --no-pager > "$BK/status-before.txt" 2>&1 || true
curl -s http://127.0.0.1:8095/api/games/status > "$BK/games-status-before.json" || true

say "1. stop the service so the database is quiescent"
systemctl stop "$UNIT"
if systemctl is-active --quiet "$UNIT"; then
  echo "service is still active after stop"
  exit 1
fi

say "2. back up the running binary and prove it is the program that was running"
cp -a "$LIVE_BIN" "$BK/ultranet-games.$EXE_HASH"
BACKUP_HASH=$(sha256sum "$BK/ultranet-games.$EXE_HASH" | cut -d' ' -f1)
echo "backup sha256: $BACKUP_HASH"
if [ "$BACKUP_HASH" != "$EXE_HASH" ]; then
  echo "the backup copy is not the program that was running; nothing has been replaced"
  exit 1
fi
printf '%s\n' "$EXE_HASH" > "$BK/OLD-BINARY-SHA256"
stat -c '%n %s %U:%G %a' "$LIVE_BIN" "$BK/ultranet-games.$EXE_HASH"

say "3. snapshot the state directory (whichever of db, -wal, -shm, .fence exist)"
shopt -s nullglob
state_files=("$STATE"/games.db*)
if [ "${#state_files[@]}" -eq 0 ]; then echo "no database found in $STATE"; exit 1; fi
printf '%s\n' "${state_files[@]}"
tar -C "$STATE" -czf "$BK/games-state.tar.gz" -- "${state_files[@]##*/}"
[ -s "$BK/games-state.tar.gz" ] || { echo "state archive is empty"; exit 1; }
sha256sum "$BK/games-state.tar.gz" | tee "$BK/games-state.tar.gz.sha256"

say "4. prove the archive is complete and usable BEFORE installing anything"
tar -tzf "$BK/games-state.tar.gz" > "$BK/games-state.list" || { echo "archive unreadable"; exit 1; }
cat "$BK/games-state.list"
VERIFY=""
trap 'rc=$?; [ -n "${VERIFY:-}" ] && rm -rf "$VERIFY"; exit "$rc"' EXIT
VERIFY=$(mktemp -d)
tar -C "$VERIFY" -xzf "$BK/games-state.tar.gz"
python3 - "$VERIFY/games.db" <<'PY' | tee "$BK/restore-proof.txt"
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])          # throwaway copy: replaying its -wal is the point
print("archived copy schema:", con.execute("select value from meta where key='schema_version'").fetchone()[0])
print("archived copy integrity:", con.execute("pragma integrity_check").fetchone()[0])
PY
grep -qx "archived copy integrity: ok" "$BK/restore-proof.txt" || { echo "archive failed integrity"; exit 1; }

say "5. install the candidate and prove the installed bytes"
install -o root -g root -m 0755 "$NEW_BIN" "$LIVE_BIN"
[ "$(sha256sum "$LIVE_BIN" | cut -d' ' -f1)" = "$NEW_HASH" ] || { echo "installed hash mismatch"; exit 1; }

say "6. start; the first start of the new build is what runs migration 22"
systemctl start "$UNIT"
if ! systemctl is-active --quiet "$UNIT"; then
  journalctl -u "$UNIT" -n 50 --no-pager
  exit 1
fi
for _ in $(seq 1 20); do
  curl -fsS http://127.0.0.1:8095/api/games/status >/dev/null 2>&1 && break
  sleep 1
done
curl -fsS http://127.0.0.1:8095/api/games/status | tee "$BK/games-status-after.json" >/dev/null
echo "readiness: 200"

say "7. prove the live database reached schema 22 (read-only; sqlite3 CLI is not assumed)"
python3 - <<'PY' | tee "$BK/schema-after.txt"
import sqlite3
con = sqlite3.connect("file:/var/lib/ultranet-games/games.db?mode=ro", uri=True)
print("schema_version:", con.execute("select value from meta where key='schema_version'").fetchone()[0])
print("integrity_check:", con.execute("pragma integrity_check").fetchone()[0])
print("wins columns:", [row[1] for row in con.execute("pragma table_info(wins)")])
PY
grep -qx "schema_version: 22" "$BK/schema-after.txt" || { echo "live schema is not 22"; exit 1; }
grep -qx "integrity_check: ok" "$BK/schema-after.txt" || { echo "live integrity check failed"; exit 1; }

say "done"
echo "rollback source: $BK"
echo "rollback:        /root/p1-rollback.sh $BK"
