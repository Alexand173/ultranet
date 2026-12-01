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

**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.<the timestamp taken in
INSTALL.md §6>`. The `/etc/caddy/Caddyfile.pre-<timestamp>` copy taken in the same step is a secondary
convenience copy, not an equal authority — it is not restored from, and it is not promoted to canon.

```bash
CANONICAL=/root/gate2-backup/Caddyfile.<timestamp>
sudo test -f "$CANONICAL"
sudo sha256sum "$CANONICAL"        # must equal the pre-change baseline recorded in WINDOW-EVIDENCE.md
```

If the canonical copy is missing, unreadable, or hashes to something else, **stop**. That is an operator-review
situation, not a reason to reach for the secondary copy: a rollback from an unverified file is a second change
made under pressure. Record what was found before doing anything else.

```bash
sudo cp -a "$CANONICAL" /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo systemctl reload caddy
```

Validation before reload: a malformed restore leaves Caddy running the previous configuration with an error in
the journal, but it is better to know before asking it to reload.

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

```bash
sudo cp -a /root/gate2-backup/Caddyfile.<timestamp> /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo systemctl reload caddy
```

Same rule as §1.3: the canonical `/root/gate2-backup` copy is the only source, and a missing or mismatched one is
a stop for operator review rather than a reason to use `/etc/caddy/Caddyfile.pre-<timestamp>`.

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
