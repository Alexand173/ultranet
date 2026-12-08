#!/usr/bin/env bash
# P1 rollback: put back the pre-P1 binary AND the whole pre-P1 state set, in that order, then start.
#
# Run as root ON the production host with the backup directory printed by deploy.sh. This is the only
# procedure that repairs a deployment that stopped after the new build migrated the database: the old binary
# refuses schema 22, so restoring the binary alone leaves a service that cannot start.
set -Eeuo pipefail
trap 'rc=$?; echo "STOP: line $LINENO failed (rc=$rc); the service is stopped. Escalate." >&2; exit "$rc"' ERR

BK=${1:?usage: rollback.sh /root/gate2-backup/<STAMP>}
LIVE_BIN=/opt/ultranet-games/ultranet-games
STATE=/var/lib/ultranet-games
UNIT=ultranet-games

say() { printf '\n== %s\n' "$*"; }

say "0. the rollback source must be present and complete"
[ -s "$BK/games-state.tar.gz" ] || { echo "no state archive in $BK"; exit 1; }
OLD_HASH=$(cat "$BK/OLD-BINARY-SHA256")
[ -f "$BK/ultranet-games.$OLD_HASH" ] || { echo "no binary backup in $BK"; exit 1; }
[ "$(sha256sum "$BK/ultranet-games.$OLD_HASH" | cut -d' ' -f1)" = "$OLD_HASH" ] \
  || { echo "backup binary does not match its recorded hash"; exit 1; }
tar -tzf "$BK/games-state.tar.gz" >/dev/null || { echo "state archive unreadable"; exit 1; }

say "1. stop the service first"
systemctl stop "$UNIT"
if systemctl is-active --quiet "$UNIT"; then
  echo "service is still active after stop"
  exit 1
fi

say "2. restore the old binary and prove it"
install -o root -g root -m 0755 "$BK/ultranet-games.$OLD_HASH" "$LIVE_BIN"
[ "$(sha256sum "$LIVE_BIN" | cut -d' ' -f1)" = "$OLD_HASH" ] || { echo "restored binary mismatch"; exit 1; }
echo "restored binary: $OLD_HASH"

say "3. restore the whole state set (db, -wal, -shm, .fence) as one consistent older copy"
rm -f "$STATE"/games.db "$STATE"/games.db-wal "$STATE"/games.db-shm "$STATE"/games.db.fence
tar -C "$STATE" -xzf "$BK/games-state.tar.gz" --same-owner
chown ultranet-games:ultranet-games "$STATE"/games.db*
chmod 0600 "$STATE"/games.db*
ls -l "$STATE"

say "4. prove the restored database before starting the service"
# Read-write on purpose: the service is stopped, this is our copy, and replaying the restored -wal is exactly
# what the service does at start. A read-only open can fail when the -shm is absent.
python3 - <<'PY'
import sqlite3
con = sqlite3.connect("/var/lib/ultranet-games/games.db")
print("restored schema:", con.execute("select value from meta where key='schema_version'").fetchone()[0])
print("restored integrity:", con.execute("pragma integrity_check").fetchone()[0])
con.close()
PY

say "5. start and prove the service answers"
systemctl start "$UNIT"
if ! systemctl is-active --quiet "$UNIT"; then
  journalctl -u "$UNIT" -n 50 --no-pager
  exit 1
fi
for _ in $(seq 1 20); do
  curl -fsS http://127.0.0.1:8095/api/games/status >/dev/null 2>&1 && break
  sleep 1
done
curl -fsS http://127.0.0.1:8095/api/games/status >/dev/null
echo "rollback complete: old binary, old state, service answering"
