# Deploying the Games Reward Service to production

This is the executable procedure for putting `ultranet-games` behind
`https://api.ultranetwork.cc/api/games/*` and making the storefront read it. It assumes the service has
already been built and verified locally (`docs/runbooks/games-service.md`), and that a reviewer has approved
this specific change.

**Every step marked `[PRODUCTION CHANGE]` alters the production host.** Nothing in this document has been
executed against production: the local rehearsal used a throwaway database, a throwaway key and a fake
ledger, and touched no production service.

Facts this procedure depends on, verified on 2026-11-28:

| Thing | Value |
|---|---|
| Node API | `127.0.0.1:8081`, unit `ultranet.service` |
| Records Service | `127.0.0.1:8096`, unit `ultranet-records` |
| Games service | `127.0.0.1:8095`, unit `ultranet-games` (**not installed**) |
| Edge configuration | `/etc/caddy/Caddyfile`; **no `/api/games` handler today** |
| Storefront | `https://ultranetwork.cc`, same origin as the API host's `/api/games/*` after activation |
| Service database | `/var/lib/ultranet-games/games.db` (WAL) |

Order matters. The service is installed and proven on loopback **before** the proxy route exists, so a
mistake is invisible to players instead of being a public 502.

---

## 1. Pre-deployment backup and state capture `[PRODUCTION CHANGE: reads only]`

```sh
# The things that would be painful to lose, none of which this change edits.
sudo install -d -m 0700 /root/games-deploy-$(date -u +%Y%m%d)
sudo cp -a /etc/caddy/Caddyfile /root/games-deploy-$(date -u +%Y%m%d)/Caddyfile.before
sudo sha256sum /etc/caddy/Caddyfile | tee /root/games-deploy-$(date -u +%Y%m%d)/Caddyfile.sha256
sudo systemctl show -p ActiveEnterTimestamp ultranet.service > /root/games-deploy-$(date -u +%Y%m%d)/node-active.txt
sudo ss -lntp > /root/games-deploy-$(date -u +%Y%m%d)/listeners.before
sudo systemctl list-unit-files 'ultranet*' --no-pager > /root/games-deploy-$(date -u +%Y%m%d)/units.before
curl -s -o /dev/null -w '%{http_code}\n' https://api.ultranetwork.cc/api/stats   # expect 200
```

Record the `Caddyfile` hash. It is what step 11 compares against if you roll back.

## 2. Binary and configuration installation `[PRODUCTION CHANGE: writes /opt and /etc]`

Build on the build host, not the VPS (`docs/build-and-toolchain.md`; a release build is long):

```sh
cargo build --locked --release --bin ultranet-games
sha256sum target/release/ultranet-games | tee /tmp/ultranet-games.sha256
```

Copy the binary and compare the hash on both sides before installing:

```sh
scp target/release/ultranet-games root@<api-host>:/tmp/ultranet-games
ssh root@<api-host> 'sha256sum /tmp/ultranet-games'     # must equal /tmp/ultranet-games.sha256

sudo install -d -o root -g root -m 0750 /opt/ultranet-games
sudo install -o root -g root -m 0755 /tmp/ultranet-games /opt/ultranet-games/ultranet-games
sudo install -o root -g root -m 0644 deploy/ultranet-games.service /etc/systemd/system/ultranet-games.service
sudo install -o root -g ultranet-games -m 0640 deploy/games.env.example /etc/ultranet-games/games.env
sudo rm -f /tmp/ultranet-games
```

## 3. Environment preparation `[PRODUCTION CHANGE: writes /etc/ultranet-games]`

Edit `/etc/ultranet-games/games.env` with `sudoedit`. The values that matter for a first deployment:

```sh
GAMES_BIND=127.0.0.1:8095
GAMES_DB_PATH=/var/lib/ultranet-games/games.db
GAMES_NODE_API_BASE_URL=http://127.0.0.1:8081
GAMES_PAYOUT_ADDRESS=<the address derived from games-payout-signer.json>
GAMES_CHESS_CHAIN_ID=3
GAMES_GRID_PAYS=false
GAMES_CHESS_PAYS=false
GAMES_PROBE_ENABLED=true
GAMES_CORS_ORIGINS=https://ultranetwork.cc
# GAMES_RECORDS_URL is left unset for the first deployment: no automatic anchoring.
```

* `GAMES_GRID_PAYS` / `GAMES_CHESS_PAYS` stay **false**. Turning either on is a separate approval and needs
  its own verifier decision.
* `GAMES_GRID_REWARD_UNITS` is the per-level figure and is **0**: a level pays nothing and the finished day pays
  once. `GAMES_GRID_COMPLETION_REWARD_UNITS` (default 30) is a **ceiling** on what Grid's approved policy may
  promise for one finished day; it is not the amount.
* Grid pays from **its own pool**, so a deployment that turns `GAMES_GRID_PAYS=true` on without a funded pool and an
  approved policy will record every finished day and pay nothing. Step 7a is that work, and it is not part of a
  rewards switch.
* `GAMES_CORS_ORIGINS` is only needed because the site and the API are different origins. It grants the
  three public GET routes and nothing else; a wildcard is refused at startup.
* No secret goes in this file. The four credentials are systemd credentials (step 4).

## 4. Service user, permissions and credentials `[PRODUCTION CHANGE: creates a user and encrypted files]`

```sh
sudo useradd --system --home-dir /var/lib/ultranet-games --shell /usr/sbin/nologin ultranet-games
sudo install -d -o ultranet-games -g ultranet-games -m 0700 /var/lib/ultranet-games
sudo install -d -o root -g ultranet-games -m 0750 /etc/ultranet-games /etc/ultranet-games/secrets
```

Create each credential once, encrypt it with the host key, and shred the plaintext
(`systemd-creds`, as in `games-service.md` §2.3):

```sh
sudo systemd-creds setup                                   # once per host
cd /root/games-deploy-$(date -u +%Y%m%d)
# a) the payout signer: its OWN key, never the faucet's
sudo -E <build-tree>/target/release/ultranet-faucet keygen --output games-payout-signer.json
#    put the printed address in GAMES_PAYOUT_ADDRESS (step 3) before continuing
# b) the abuse key
sudo head -c 48 /dev/urandom | base64 | tr -d '\n' | sudo tee games-abuse.key >/dev/null
# c) the probe master key (owner-hosted availability)
sudo head -c 48 /dev/urandom | base64 | tr -d '\n' | sudo tee games-probe-master.key >/dev/null
for name in games-payout-signer.json games-abuse.key games-probe-master.key games-records-peer.key; do
  sudo systemd-creds encrypt --with-key=host --name="$name" "$name" "/etc/ultranet-games/secrets/$name.cred"
  sudo shred --remove "$name"
done
sudo chown root:ultranet-games /etc/ultranet-games/secrets/*.cred
sudo chmod 0640 /etc/ultranet-games/secrets/*.cred
```

The unit loads exactly those four names: `games-payout-signer.json`, `games-abuse.key`,
`games-probe-master.key` (the key every per-game availability key is derived from) and
`games-records-peer.key` (created in `games-service.md` §2.3, the same bytes as the Records Service's
`records-peer-games.key`). `check-config` refuses to start if a chain owner's key is present in that
directory — that key belongs to `ultranet-records`, not here. To run without automatic anchoring, drop the
`games-records-peer.key` line from the unit as well as leaving `GAMES_RECORDS_URL` unset.

## 5. Database path and persistence

`/var/lib/ultranet-games` is declared `StateDirectory=` in the unit, so systemd creates it with the right
owner at `0700`. Nothing to do by hand; if the directory exists with the wrong owner the service exits at
`ExecStartPre` with a message that names the path.

## 6. Systemd installation and startup `[PRODUCTION CHANGE: starts a new service]`

```sh
sudo systemctl daemon-reload
# check-config reads the process environment and $CREDENTIALS_DIRECTORY, so run it the way the unit does.
# (Starting the unit runs the same check as ExecStartPre; a failure stops the start and lands in the journal.)
sudo systemd-run --wait --pipe --collect --uid=ultranet-games \
  --property=EnvironmentFile=/etc/ultranet-games/games.env \
  --property=LoadCredentialEncrypted=games-payout-signer.json:/etc/ultranet-games/secrets/games-payout-signer.json.cred \
  --property=LoadCredentialEncrypted=games-abuse.key:/etc/ultranet-games/secrets/games-abuse.key.cred \
  --property=LoadCredentialEncrypted=games-probe-master.key:/etc/ultranet-games/secrets/games-probe-master.key.cred \
  --property=LoadCredentialEncrypted=games-records-peer.key:/etc/ultranet-games/secrets/games-records-peer.key.cred \
  /opt/ultranet-games/ultranet-games check-config
# a bare `sudo …/ultranet-games check-config` fails: it would see no environment and no credentials
# expect: "UltraNet games configuration is valid." ... "Owner key: not held here (correct)"
#         "Cross-origin read: https://ultranetwork.cc"
#         "UltraGrid/Ultra Chess: ... RECORD ONLY"
sudo systemctl enable ultranet-games
sudo systemctl start ultranet-games
sudo systemctl is-active ultranet-games                       # expect: active
sudo journalctl -u ultranet-games -n 40 --no-pager            # expect: "listening", "24 workers", no error
```

The service listens on loopback only. **At this point nothing public has changed.**

## 7. Caddy configuration validation `[PRODUCTION CHANGE: writes the Caddyfile, does not reload]`

The configuration to insert is `deploy/caddy/api.ultranetwork.cc.games.example`: the whole `api.ultranetwork.cc`
site, in the order `@records` → `/api/games/*` → `/internal/*` 404 → node catch-all. It has been
machine-validated locally with `caddy validate` and its compiled route order checked with `caddy adapt`.

```sh
sudo cp -a /etc/caddy/Caddyfile /root/games-deploy-$(date -u +%Y%m%d)/Caddyfile.after
sudoedit /etc/caddy/Caddyfile     # insert the two handlers marked NEW; leave the node catch-all last
sudo caddy fmt --overwrite /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile   # expect: "Valid configuration"
```

Validation failures stop here. Nothing is reloaded yet.

## 7a. Grid's reward pool and policy `[PRODUCTION CHANGE: writes pool rows; not part of enabling rewards]`

A finished Grid day pays from **Grid's own pool**, and only against an **approved policy**. Both are writes, both are
audited, and neither is implied by `GAMES_GRID_PAYS`. Do this only when the owner has decided Grid pays at all.

1. **Fund the pool.** The owner of AppChain #1 sends an ordinary L1 transfer to `GAMES_PAYOUT_ADDRESS`, then claims
   it for Grid. The claim is signed by that owner over the transfer hash:

   ```http
   POST /api/games/pools/7a358592d71c98b2d4682f4fda79ebbe/funding
   { "tx_hash": "<64 lowercase hex>", "nonce": "<32 hex>", "timestamp": <unix seconds>,
     "public_key": "<hex>", "signature": "<hex over admin_digest('pool-fund', 1, game_id, tx_hash, '', '', nonce, ts)>" }
   ```

   One transfer funds one game once; the ledger and the pool totals are readable at
   `GET /api/games/pools/{game_id}`.

2. **Propose the policy, as the owner.** The signed summary is exactly
   `<reward_units>|<eligible_outcomes>|<per_player_per_day>|<per_game_per_day>|<effective_from>`, and the digest is
   `admin_digest('policy-propose', 1, game_id, summary, '', '', nonce, ts)`:

   ```http
   POST /api/games/pools/7a358592d71c98b2d4682f4fda79ebbe/policy
   { "reward_units": 30, "eligible_outcomes": "win", "per_player_per_day": 1,
     "per_game_per_day": 2000, "effective_from": 0,
     "nonce": "<32 hex>", "timestamp": <unix seconds>, "public_key": "<hex>", "signature": "<hex>" }
   ```

   `reward_units` above `GAMES_GRID_COMPLETION_REWARD_UNITS` (default 30) is refused at this step, so the ceiling is
   enforced before anything is stored.

3. **Approve it, as the operator.** This is the only call in this section that needs the token:

   ```http
   POST /api/games/pools/7a358592d71c98b2d4682f4fda79ebbe/policy/1/decision
   X-Games-Operator-Token: <GAMES_OPERATOR_TOKEN>
   { "approve": true, "note": "Grid pays 30 units for a finished day" }
   ```

   Until this call the policy is `proposed` and promises nothing. Approval also re-checks the ceiling and that the
   pool can pay at least one reward at that amount.

What each failure looks like afterwards, so nobody debugs it as a bug:

| State | A finished day returns |
|---|---|
| no approved policy | `outcome: "recorded"`, `reason: "not_paying"`, nothing reserved |
| pool below `reward_units` | `outcome: "recorded"`, `reason: "pool_low"`, nothing reserved, and topping up later does not reopen the day |
| policy approved and pool funded | `outcome: "rewarded"`, `units` equal to the **policy's** amount |

## 8. Controlled proxy activation `[PRODUCTION CHANGE: public surface changes]`

```sh
sudo systemctl reload caddy
sudo journalctl -u caddy -n 20 --no-pager        # expect: "config reloaded" (or "serving initial configuration")
```

## 9. Health checks

```sh
# on the host, direct to the service
curl -fsS http://127.0.0.1:8095/api/games/status >/dev/null && echo "loopback ok"
# through the proxy
curl -s -o /dev/null -w 'status %{http_code}\n' https://api.ultranetwork.cc/api/games/status
# expect: status 200  and a body carrying "success":true, "accepting", "paying", the two game rules,
#         "withdraw_min_units":100
```

## 10. Catalog and detail API checks

```sh
curl -s https://api.ultranetwork.cc/api/games/explore | head -c 300
# expect: {"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[],"success":true}
#         (an empty array is the correct answer until an owner publishes something)

# a well-formed id that is not a game
curl -s -o /dev/null -w '%{http_code}\n' \
  https://api.ultranetwork.cc/api/games/explore/00000000000000000000000000000000
# expect: 404

# the browser preflight
curl -si -X OPTIONS -H 'Origin: https://ultranetwork.cc' \
  -H 'Access-Control-Request-Method: GET' https://api.ultranetwork.cc/api/games/explore | head -1
# expect: HTTP/2 204

# the node is untouched, and internal routes do not exist publicly
curl -s -o /dev/null -w 'stats %{http_code}\n' https://api.ultranetwork.cc/api/stats        # expect: 200
curl -s -o /dev/null -w 'records %{http_code}\n' https://api.ultranetwork.cc/api/records    # expect: 200
curl -s -o /dev/null -w 'internal %{http_code}\n' \
  https://api.ultranetwork.cc/internal/v1/game/00000000000000000000000000000000/availability
# expect: 404 at the edge, and nothing in the games journal for that request

# the storefront, which should now say "connected" and be empty rather than unavailable
curl -s https://ultranetwork.cc/games | grep -o 'NO GAMES ARE PUBLISHED YET' | head -1
```

## 11. Rollback

The change is reversible without touching data. In order:

```sh
# 1. withdraw the public route first: players then see the previous behaviour (a 404 from the node)
sudo cp -a /root/games-deploy-<date>/Caddyfile.before /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo systemctl reload caddy

# 2. stop the service; the database is untouched and can be restarted later
sudo systemctl stop ultranet-games
sudo systemctl disable ultranet-games      # only if the deployment is being abandoned

# 3. verify the node surface is exactly what it was
curl -s -o /dev/null -w '%{http_code}\n' https://api.ultranetwork.cc/api/stats             # 200
curl -s -o /dev/null -w '%{http_code}\n' https://api.ultranetwork.cc/api/games/status      # 404 again
```

Nothing in this deployment writes to the chain, the node database or the Records Service. If later work has
published games, roll back the proxy first and leave the database alone: a withdrawn catalog costs nothing,
a lost `/var/lib/ultranet-games/games.db` costs every recorded win.

One thing a binary rollback does change: if the binary being restored carries a different
`GRID_ENGINE_REVISION` than the one running now, its start (§6) moves Grid's judge identity back to that
build's and records the move. That is a change to who decides Grid's results, not just to which file is
installed — read §13 before treating it as a plain revert.

## 12. Post-deployment monitoring

| Signal | Where | What is wrong |
|---|---|---|
| `systemctl is-active ultranet-games` | host | the unit stopped; `Restart=on-failure` already tried 3 times in 5 minutes |
| `curl -fsS 127.0.0.1:8095/api/games/status` | host | the process answers but the service is unhealthy |
| journal `SyslogIdentifier=ultranet-games` | `journalctl -u ultranet-games` | refused payouts and anchoring errors, at the default `info` level; per-probe outcomes are logged at `debug`, so add `RUST_LOG=ultranet_games=debug` (or `debug`) to the unit to see them |
| 502 on `/api/games/*` | edge | the service is down while the proxy route is live |
| 404 on `/api/games/*` | edge | the proxy route disappeared (a reload from an older Caddyfile) |
| a `native-engine-refreshed` entry dated outside a deploy window | Grid's catalog history (§13.3) | Grid's judge identity moved without a release that changed `GRID_ENGINE_REVISION`, or a second build opened the database |

Backups: `ultranet-games backup --to /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db` runs its own
audit on the copy. **Encrypt the copy** before it leaves the host, as the faucet runbooks do — the plain
`.db` contains every wallet balance:

```sh
sudo gpg --encrypt --recipient <operator-key> --output \
  /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db.gpg \
  /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db
sudo shred --remove /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db
```

Restore is: stop the service, put the `.db` back at `GAMES_DB_PATH`, run `ultranet-games audit`, start.

## 13. Grid's judge identity: `GRID_ENGINE_REVISION`

A finished Grid day is paid from Grid's own pool, and every reservation names the judge that decided it. Grid's
judge is the engine compiled into the binary, so its identity is a constant in the code:
`native_engine_ref("UltraGrid/native-engine/v1", GRID_ENGINE_REVISION)` in `src/games/adapters.rs`. The value is
stored in `platform_games.adapter_ref` on Grid's built-in row `7a358592d71c98b2d4682f4fda79ebbe`, and
`reserve_in` compares it with the running engine's identity inside the transaction that reserves money.

Nothing in this section installs, restarts or pays anything. It describes a **code change** and the check that
follows the start after it.

### 13.1 When to raise it

Only when `src/ultragrid` changes what the engine accepts or refuses: a new rule, a different tie-break, a
changed par. Not for a packaging, dependency or release-notes change. The identity is deliberately not derived
from the crate version — a version bump would move the identity for a change that did not happen, and a rules
change shipped under a version that had already been used would leave two different judges holding one identity
in the pool ledger.

### 13.2 What a start does

At every open the service compares the stored identity with the one this binary carries:

| Stored vs carried | What happens |
|---|---|
| equal | nothing is written; any number of restarts, reinstalls and reboots leave the row and the history alone |
| different | `adapter_ref` is updated and **one** audit entry `native-engine-refreshed` is appended, `detail` = `{"from":"<stored>","to":"<carried>"}` |

There is no other supported way to move it: no flag, no request, and `catalog/{id}/adapter` refuses a native
game outright. The move therefore requires a restart, which is the point — it happens where someone is watching
the start of the service, and it is written down.

### 13.3 What an operator checks after a start

The audit table is read on the host, with the binary that is already installed:

```sh
sudo -u ultranet-games \
  GAMES_DB_PATH=/var/lib/ultranet-games/games.db \
  /opt/ultranet-games/ultranet-games catalog-history --game grid
```

It opens the database and reads: no session, no operator token, no network, and no write. `--action
native-engine-refreshed --limit 5` narrows it to the entries this section is about; `--game chess` reads the
other game, `--game <32-character id>` any catalog game. For Grid the command ends with the identity **this
binary** would present and whether the stored row already says it — the two values an operator would otherwise
compare by hand:

```text
this binary: GRID_ENGINE_REVISION=1 ref=<64 hex>
stored row:  ref=<64 hex> (MATCH | DIFFERS | none)
```

`DIFFERS` means the running service has not started this binary, or started a different one; reservations compare
against the stored value either way. `none` means Grid's row has not been written at all.

The same history is readable over HTTP as `GET /api/games/catalog/{id}/history`, and that route answers the
**chain's owner** only (`X-Wallet-Session`): **401** without a session, **404** `no such game` for a session that
is not the owner, deliberately indistinguishable from a game that is not there. The body is
`{"history":[{seq, game_id, at, actor, action, chain_owner, detail}, …]}`, ascending by `seq` and append-only.
Use it when you are signed in as the owner; use the command when you are on the host.

For a `native-engine-refreshed` entry, `actor` is the built-in creator
`hex(SHA3-256("UltraNet/builtin-game/v1"))` and `chain_owner` is sixty-four zeros: the platform's start wrote
it, no chain owner signed it. Read the last such entry:

| Start | Expected |
|---|---|
| `GRID_ENGINE_REVISION` unchanged — any number of restarts | **no new** `native-engine-refreshed` entry |
| revision raised | exactly **one** entry; `detail.to` is the identity the new binary carries, `detail.from` the one it replaced |
| rollback to a binary carrying an older revision | exactly one entry, `from` the newer identity and `to` the older one — §6's start moved it back |
| entries alternating between two identities with no deploy between them | more than one build has opened this database; investigate before trusting the day's numbers |

Investigate rather than accept when any of these is true:

* a `native-engine-refreshed` entry falls outside a deploy window;
* one deploy produced more than one entry;
* `to` is not the identity of the binary named in the release that was installed;
* `actor` is anything other than the built-in creator — that is a write path which is not the platform's own
  start.

`ultranet-games audit` is a different question: it re-derives balances and does not read `platform_game_audit`.
If neither the command nor a session is at hand, take the backup of §12 and read the table from the copy with
python3's `sqlite3` module — the host has no `sqlite3` command.

### 13.4 What a mismatch looks like to a player

Fail-closed, and not dressed up as a recorded day. A tenth answer submitted against a binary whose identity does
not match the stored row is refused by the pool as `not_verified` and surfaces as a conflict — an error on the
submission, not `outcome: "recorded"` — because a mismatch means the deployment is wrong, not that the player's
day was worth nothing. Nothing is reserved and nothing is credited.

## What this document does not authorize

Deploying it, running any command in it against production, changing `games.env` on the host, and reloading
Caddy are all separate approvals. So is turning on `GAMES_GRID_PAYS` or `GAMES_CHESS_PAYS`, which is a
product decision about money and not part of a deployment. So is raising `GRID_ENGINE_REVISION`: it changes what
decides UltraGrid's results, is reviewed like any other change to the rules, and §13 exists to check it rather
than to authorize it.
