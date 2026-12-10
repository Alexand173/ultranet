# Rollback — put the origin back the way it was, keep the data

Three different situations, three different actions. Pick the one that matches; do not run all of them.

| Situation | Action |
|---|---|
| Something is wrong and you want the origin exactly as it was | **§1 full rollback** — route out, service stopped and disabled |
| Only the public route must close, the service may keep running | **§2 partial** — restore the proxy file only |
| The service is paying and must stop paying, now | **§3 kill switch** — not a rollback, and the only one that keeps the books |
| A binary upgrade went wrong | **§4 upgrade rollback** — with the schema caveat |

In every case: **the database, the credentials and the journals are preserved.** A rollback that deletes
`/var/lib/ultranet-games/games.db` destroys every recorded win and every balance owed to a player, and no
backup taken after the fact can restore them from anywhere else — the day anchors on the ledger record what
was accepted, not who was owed what. There is no destructive database reset in this document, on purpose.

## 1. Full rollback

### 1.1 Record what was happening first

```bash
systemctl status ultranet-games --no-pager          > /root/gate2-backup/status-final.txt
journalctl -u ultranet-games -n 500 --no-pager      > /root/gate2-backup/journal-final.txt
curl -s http://127.0.0.1:8095/api/games/status      > /root/gate2-backup/games-status-final.json
```

A rollback destroys the evidence that would explain it. Take it before touching anything.

### 1.2 Stop the service, keep everything it owns

```bash
sudo systemctl disable --now ultranet-games
systemctl is-active ultranet-games          # inactive
```

`disable` first, so a reboot during the window cannot bring it back. `TimeoutStopSec=30s` gives an in-flight
payout the chance to finish between signing and saving; do not interrupt it with `kill -9` — an interrupted
payout can be in doubt on the chain.

The database stays at `/var/lib/ultranet-games/games.db` (owner `ultranet-games`, `0700`). The credentials
stay in `/etc/ultranet-games/secrets`. Neither is removed by a rollback, and re-installing later picks both up
exactly where they were.

### 1.3 Restore the proxy file

**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z`
(`5 698` B, sha256 `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`), which is the baseline as of
**2026-12-10**. It is the only copy that carries **both** routes: the Games handler and the Records handler added on
2026-12-04. The `/etc/caddy/Caddyfile.pre-<timestamp>` copies are secondary convenience copies, not equal authority —
they are not restored from, and they are not promoted to canon.

**Why this line changed, dated rather than back-dated.** Until 2026-12-10 this paragraph named the 2026-12-03 baseline
(`Caddyfile.20261203T110339Z`, `3 214` B, `52111a8c…7578bf`), which predates Records routing. Restoring it would have
removed the Records handler along with the Games route — a wider rollback than §1 describes. The fresh copy was taken
on 2026-12-10 under `PHASE6-CLOSURE-2026-12-10.md` §1: one `cp -p`, no reload, `caddy` `MainPID` unchanged before and
after, no configuration edit. The earlier baseline copies stay where they are; nothing was deleted.

**This restore step was realigned on 2026-12-03, and the alignment is dated rather than back-dated.** Until then this
section prescribed `cp -a "$CANONICAL" /etc/caddy/Caddyfile` — a copy straight onto the live path. The rollback that
executed on 2026-12-03 at `12:48:02Z` staged the canonical bytes to a temporary file and renamed them into place;
`STEP4B-ROLLBACK-VERIFICATION.md` §2 records that as a deviation from the text in force at the time. What follows is
the mechanism that ran, matching `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7.1. It does not retroactively authorise the
earlier difference, and it changes no recorded result.

```bash
CANONICAL=/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z   # the 2026-12-10 baseline, §1.3
LIVE=/etc/caddy/Caddyfile
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
STAGED="/etc/caddy/.Caddyfile.rollback.${STAMP}.$$"

sudo test -f "$CANONICAL"
sudo sha256sum "$CANONICAL" "$LIVE"    # canonical must equal the pre-change baseline in WINDOW-EVIDENCE.md
```

If the canonical copy is missing, unreadable, or hashes to something else, **stop**. That is an operator-review
situation, not a reason to reach for the secondary copy: a rollback from an unverified file is a second change
made under pressure. Record what was found before doing anything else.

**Stage, do not copy onto the live path.** The staged file is a separate temporary file in the same directory, so the
later rename cannot cross a filesystem boundary, and `/etc/caddy/Caddyfile` is not opened for writing at any point:

```bash
sudo cp -a "$CANONICAL" "$STAGED"
sudo chown root:root "$STAGED"
sudo chmod 0644 "$STAGED"
sudo sha256sum "$STAGED"                       # printed, not merely compared
sudo stat -c '%U:%G %a %s' "$STAGED"           # root:root 644, same byte count as the canonical copy
```

The hash must equal the canonical baseline — for the 2026-12-10 baseline that value is
`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`, and for the retired 2026-12-03 baseline it is
`52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` — and the values are echoed into the capture. A
check whose result is never written down leaves nothing to review later
(`STEP4B-ROLLBACK-VERIFICATION.md` row 2). **If the staged hash differs, delete the staged file and stop; nothing is
renamed.**

**Replace atomically, then verify the result rather than the intention.**

```bash
sudo mv -f "$STAGED" "$LIVE"                   # the inode must change; $STAGED must not survive
sudo sha256sum "$LIVE"                         # back to the baseline
sudo stat -c '%U:%G %a %s %i' "$LIVE"          # root:root 644, canonical byte count, new inode
sudo grep -c '@records' "$LIVE"                # 0
```

Record the new inode as read. Do not assert a particular number: the filesystem may reuse a freed one, and
`STEP4B-EVIDENCE.md` §C.6 records exactly that having happened.

**Validate before any reload.**

```bash
sudo caddy validate --config "$LIVE" --adapter caddyfile    # must be rc=0
```

A malformed restore leaves Caddy running the previous configuration with an error in the journal, so it is better to
know before asking it to reload. A validation failure is a **stop**: do not reload, leave the restored file on disk,
report. `caddy validate` never needs the daemon to be reloaded first.

**Exactly one reload — and only inside a separately approved window and scope.** A rollback is an approved operation
like any other: the window names it, and the reload is part of that scope. Outside such a window, stop with the
restored file on disk and Caddy still running the previous configuration. That state is recoverable; an unapproved
reload is not a smaller act than an unapproved write.

```bash
journalctl -u caddy -n 0 --show-cursor         # capture the cursor first
sudo systemctl reload caddy                    # once
journalctl -u caddy --since "<captured cursor>"
systemctl show -p MainPID -p NRestarts caddy   # MainPID unchanged, NRestarts 0
```

A reload must not change `MainPID`, and a second reload in the same window is a **stop**, not a retry. Prove the origin
is back in §1.4. No `daemon-reload`, no `restart`, no `stop` belongs in this step.

### 1.3.1 What stops the restore, and what to do about it

| Check | If it fails |
|---|---|
| canonical copy missing, unreadable, or hashing to something else | **STOP** before anything is written; operator review. Do not use the `.pre-<timestamp>` copy |
| staged file's hash, owner or mode | delete the staged file, **STOP**; nothing renamed |
| hash, owner, mode or inode after the rename | **STOP**, do not reload. Re-staging from the canonical copy is a further change: it needs the operator's decision, and both attempts are recorded |
| `caddy validate` ≠ `rc=0` | **STOP**, do not reload; the restored bytes stay on disk and the failure is reported, not retried |
| no approved window covering the reload | do not reload; hand the window back with the file restored |
| `MainPID` changed or `NRestarts` ≠ `0` | **STOP**: a restart is not a rollback, and something other than the reload acted |
| edge not back to baseline after the reload | **STOP** and escalate. No second restore in the same window without a fresh approval |

Nothing in this step deletes the database, the credentials or the journals, and nothing here re-attempts the change
that was rolled back.

### 1.4 Prove the origin is back

```bash
curl -si https://api.ultranetwork.cc/api/games/explore | head -1     # 404 again — the route is gone
curl -fsS https://api.ultranetwork.cc/api/validate | head -c 120; echo   # the node answers
curl -si https://api.ultranetwork.cc/api/records | head -1               # the Records routing is untouched
curl -si https://api.ultranetwork.cc/api/stats | head -1                 # the node catch-all is untouched
curl -fsS https://faucet.ultranetwork.cc/api/faucet/status | head -c 120; echo
systemctl is-active ultranet ultranet-records caddy 2>/dev/null
```

`404` on `/api/games/*` is the correct end state of a rollback: it is where the origin started. Everything
else must answer as it did before the window.

## 2. Partial rollback — close the route, leave the service running

The restore is §1.3 with nothing done to the service: same canonical source, same staging, same verification, same
single reload. It is reproduced here so this section can be followed without reading the other one.

```bash
CANONICAL=/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z   # the 2026-12-10 baseline, §1.3
LIVE=/etc/caddy/Caddyfile
STAGED="/etc/caddy/.Caddyfile.rollback.$(date -u +%Y%m%dT%H%M%SZ).$$"

sudo test -f "$CANONICAL"
sudo sha256sum "$CANONICAL"                    # the baseline in WINDOW-EVIDENCE.md
sudo cp -a "$CANONICAL" "$STAGED"
sudo chown root:root "$STAGED"
sudo chmod 0644 "$STAGED"
sudo sha256sum "$STAGED"                       # printed; a mismatch stops here, nothing renamed
sudo mv -f "$STAGED" "$LIVE"
sudo sha256sum "$LIVE"
sudo stat -c '%U:%G %a %s %i' "$LIVE"          # root:root 644, canonical size, new inode
sudo caddy validate --config "$LIVE" --adapter caddyfile
sudo systemctl reload caddy                    # only inside an approved window, and once
```

Same rule as §1.3: the canonical `/root/gate2-backup` copy is the only source, and a missing or mismatched one is
a stop for operator review rather than a reason to use `/etc/caddy/Caddyfile.pre-<timestamp>`. The STOP table of
§1.3.1 applies unchanged — including the one that matters most here: the service is never stopped, restarted or
disabled by a partial rollback, and `MainPID` must be the same one that was running before.

The service keeps running on `127.0.0.1:8095`, unreachable from outside, still recording and still closing
days. This is the right move when the proxy route is suspect but the service is healthy: it keeps the day
continuity and makes the symptom narrow (one file, one reload) instead of wide.

## 3. Kill switch — the payout path, without a rollback

If the reason for concern is money rather than availability, stop paying and keep recording:

```bash
sudo -u ultranet-games /opt/ultranet-games/ultranet-games disable \
     --accepting --paying --reason "paid out after 2026-12-01 window review"
sudo -u ultranet-games /opt/ultranet-games/ultranet-games status
```

`--accepting` stops new results; `--paying` stops every payout, queued or not. Players keep their balances and
nothing is lost. A reason is mandatory, so the next person to read `status` knows why. This is the correct
response to a payout-doubt line in the journal too — read `docs/runbooks/games-service.md` §6 before resolving
anything by hand.

## 4. Rolling back a binary upgrade

Only if the schema version is unchanged. The database records its version, and a binary refuses to open a
database newer than it understands, so:

```bash
sudo -u ultranet-games /opt/ultranet-games/ultranet-games status | head -3   # note the schema version
sudo systemctl stop ultranet-games
sudo install -o root -g root -m 0755 <the previous binary> /opt/ultranet-games/ultranet-games
sudo systemctl start ultranet-games
```

If the service refuses to open the database, the schema moved forward: restoring the pre-upgrade backup is the
only way back, and everything recorded after that backup is gone from this service. That is why
`docs/runbooks/games-service.md` §7 says to `backup` and `audit` **before** upgrading.

## 5. If the unit will not start after a rollback

```bash
systemctl status ultranet-games --no-pager
journalctl -u ultranet-games -n 40 --no-pager
```

Two known causes, both with a one-command fix that changes nothing about the deployment:

* `start request repeated too quickly` — the unit exhausted `StartLimitBurst=3` in five minutes (usually
  because the node was not yet answering the ledger). `sudo systemctl reset-failed ultranet-games`, then start
  it once the node answers `/api/appchain/ledger/1`.
* `check-config` refusing a credential — the message names the credential. Do not regenerate the payout key
  to "fix" it: the address derives from the key, and a new key cannot pay the balance held by the old address.
  Restore the encrypted credential from its offline copy.
