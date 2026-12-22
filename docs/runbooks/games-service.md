# The Games Reward Service — installing and running it

**Service:** `ultranet-games` (UltraGrid and Ultra Chess: checks answers, records wins, pays rewards) ·
**Port:** `127.0.0.1:8095`, published as `/api/games/*` (except the registry paths) on the API host
**Its sibling:** the Records Service (`ultranet-records`, [`records-service.md`](./records-service.md)) holds
the chain owner's key, serves third-party games and the generic records API, and **anchors this service's
days when it asks**. The two are separate processes with separate users, credentials, configuration and
databases. Nothing is shared but one secret that lets this service ask for an anchor; read §0.
**Rules and the reasoning behind every number:** [`../GAMES_RULES_AND_PAYOUTS.md`](../GAMES_RULES_AND_PAYOUTS.md)
**State of this runbook:** written and its commands exercised against a local build and the live public
API (read-only). **It has not been run on the production host, and no live payout has been made.**

## 0. The boundary between the two services

| | Games Reward Service (this) | Records Service |
|---|---|---|
| Holds | the **payout key**, the abuse key, the peer secret | the **chain owner's key** and passphrase, the peer secret |
| Never holds | any chain owner's key | any payout key |
| Database | `/var/lib/ultranet-games/games.db` | `/var/lib/ultranet-records/records.db` |
| Unix user | `ultranet-games` | `ultranet-records` |
| Serves | `/api/games/status`, `grid/*`, `chess/*`, `wallet/*`, `withdraw`, `payouts/*` | the registry (`/api/games/g…`, `/api/games/registry/…`), `/api/records…`, `/api/apps…`, and the signed `/internal/v1/anchor` |
| Anchoring | asks the Records Service (a signed request over loopback) | signs, with `appchain-cli` |

`check-config` and `serve` **refuse to start** if the owner key or its passphrase is in this unit's
credentials directory (`games-anchor-owner.key.enc`, `games-anchor.pass`, or their `records-` names). That
turns "this service does not hold the owner key" from a convention into a check. If the Records Service is
down, this service goes on recording wins and paying: the day's anchor fails, the error is recorded, and
the next pass anchors it once the Records Service is back. A day is never anchored twice (§5).

The shape is the faucet's: a loopback service, its own user, secrets as systemd credentials, a SQLite
file, a kill switch. It runs as a *separate* service from both the faucet and the node, and it must never
share a key with either.

---

## 1. What lives where

| Thing | Path | Notes |
|---|---|---|
| Binary | `/opt/ultranet-games/ultranet-games` | built from the **same source revision** as the Records Service |
| Unit | `/etc/systemd/system/ultranet-games.service` | from `deploy/ultranet-games.service` |
| Policy | `/etc/ultranet-games/games.env` | `root:ultranet-games`, `0640`; policy and endpoints only, **no secrets** |
| Secrets | `/etc/ultranet-games/secrets/*.cred` | systemd encrypted credentials |
| Database | `/var/lib/ultranet-games/games.db` | `0700` directory; WAL mode |
| Backups | `/var/backups/ultranet-games/` | GPG-encrypted and kept away from the signer credentials; see `games-service-deployment.md` §12 for the encryption step |

| Credential | What it is | Made with |
|---|---|---|
| `games-payout-signer.json` | the **payout wallet's** key: pays players. Its own key | `ultranet-faucet keygen --output …` |
| `games-abuse.key` | 32+ random bytes keying the privacy digests of client addresses | `openssl rand -base64 48` |
| `games-records-peer.key` | the secret shared with the Records Service (the same bytes as its `records-peer-games.key`) | `head -c 48 /dev/urandom \| base64 \| tr -d '\n'` |
| `games-probe-master.key` | the master every owner-hosted game's availability key is derived from (HMAC only; no per-game secret is stored) | `head -c 48 /dev/urandom \| base64 \| tr -d '\n'` |

**Three keys, three jobs, never mixed:** the payout wallet pays players (this service); the owner key anchors
chains (the Records Service); the faucet key funds newcomers. A compromise of one must not be a compromise of the others, so each is its
own file, its own address and its own balance.

---

## 2. Install

```bash
# Build from one revision.
cargo build --release --bin ultranet-games --bin ultranet-faucet

sudo useradd --system --home-dir /var/lib/ultranet-games --shell /usr/sbin/nologin ultranet-games
sudo install -d -o ultranet-games -g ultranet-games -m 0700 /var/lib/ultranet-games
sudo install -d -o root -g ultranet-games -m 0750 /etc/ultranet-games /etc/ultranet-games/secrets
sudo install -d -o root -g root -m 0750 /opt/ultranet-games
sudo install -o root -g root -m 0755 target/release/ultranet-games /opt/ultranet-games/
sudo install -o root -g ultranet-games -m 0640 deploy/games.env.example /etc/ultranet-games/games.env
sudo install -o root -g root -m 0644 deploy/ultranet-games.service /etc/systemd/system/ultranet-games.service
```

### 2.1 The payout wallet

```bash
sudo mkdir -m 0700 /root/games-staging && cd /root/games-staging
# run from the build tree, using the binary built in §2 (the faucet's key generator makes this key too)
/path/to/ultranet/target/release/ultranet-faucet keygen --output games-payout-signer.json   # prints the address
```

Put that address in `GAMES_PAYOUT_ADDRESS`. Never run `keygen` over `sovereign_keys.json`, a validator
key or the faucet's signer. **Do not use this wallet for anything else:** every payout uses its nonce
sequence, and a transfer from elsewhere would break it.

### 2.2 The peer secret (only if days are to be anchored)

This service holds **no** owner key. To have a day anchored it asks the Records Service, and proves who
it is with a shared secret:

```bash
head -c 48 /dev/urandom | base64 | tr -d '\n' > games-records-peer.key && chmod 600 games-records-peer.key
```

Give the *same bytes* to the Records Service as its `records-peer-games.key` (see `records-service.md`
§2.2), then forget them here. The owner key, its generation and the hand-over of chain #1 are the Records
Service's: [`appchain-owner-key.md`](./appchain-owner-key.md).

### 2.3 Encrypt every credential, then destroy the plaintext

```bash
head -c 48 /dev/urandom | base64 > games-abuse.key
sudo systemd-creds setup
for name in games-payout-signer.json games-abuse.key games-records-peer.key; do
  sudo systemd-creds encrypt --with-key=host --name="$name" "$name" "/etc/ultranet-games/secrets/$name.cred"
done
sudo shred --remove games-payout-signer.json games-abuse.key games-records-peer.key
```

**Make an offline, encrypted copy of `games-payout-signer.json` before you shred anything**: it is the key to
the payout wallet and its balance. The owner key is not here; its offline copies are the Records Service's
duty (`records-service.md` §2.3).

### 2.4 Configure and verify, before anything is started

```bash
sudoedit /etc/ultranet-games/games.env      # set GAMES_PAYOUT_ADDRESS and GAMES_CHESS_CHAIN_ID (both required; chess is AppChain #3, never the Registry's #2); GAMES_RECORDS_URL and GAMES_ANCHOR_GAMES to have days anchored
sudo systemctl daemon-reload
sudo systemctl start ultranet-games
journalctl -u ultranet-games -n 40 --no-pager
```

The unit runs `ultranet-games check-config` before every start (`ExecStartPre`), under the same user and
the same credentials as the service itself. A bad value, a loosened rule, a payout key that does not match
`GAMES_PAYOUT_ADDRESS`, or a missing credential stops the start with a clear message in the journal
instead of starting it half-configured. When it passes, the journal shows the rules in force: read them.
(`check-config` can also be run on a development machine with `CREDENTIALS_DIRECTORY` pointing at a folder
of *throwaway* plaintext credentials; never do that with real keys.)

**Read the two game lines and check they say what you meant.** `Ultra Chess: … RECORD ONLY` is the
correct line today: chess pays nothing unless the environment says `GAMES_CHESS_PAYS=true`, because the
server cannot verify a chess result (`../GAMES_RULES_AND_PAYOUTS.md` §2.2, §6 P1). Wins are still
recorded and anchored, so leaving it alone loses nothing but the prizes. If that line says `paying` and
you did not mean it, stop and remove the line.

### 2.5 Time

Days are UTC days by this host's clock. Run time synchronisation and check it: a wrong clock moves the
day boundary and nothing else in the system will tell you.

```bash
timedatectl show -p NTPSynchronized      # NTPSynchronized=yes
```

---

## 3. The reverse proxy and the rate limits

`deploy/Caddyfile.example` routes `/api/games/*` to `127.0.0.1:8095` on the same API host, except the registry paths
(`/api/games/g…`, `/api/games/registry/…`) and `/api/records*` / `/api/apps*`, which go to the Records Service at
`127.0.0.1:8096`, and `/internal/*`, which is not routed at all. The app needs
no new name or certificate, and strips the headers a client could forge. The service has **caps, not a
login**, so put these limits at the edge (the Records Service's own limits are in `records-service.md` §3) (Cloudflare, per `deploy/CLOUDFLARE_RULES.md`) before opening it:

| Path | Method | Suggested limit per client |
|---|---|---|
| `/api/games/grid/answers`, `/api/games/chess/results` | POST | 30 / minute |
| `/api/games/withdraw` | POST | 6 / minute |
| `/api/games/wallet/*`, `/api/games/payouts/*`, `/api/games/status`, `/api/games/grid/day`, `/api/games/days/*` | GET | 120 / minute |

Both files were validated with `caddy validate --adapter caddyfile` (Caddy 2.8.4) on 2026-11-28, and the
compiled route order was read out of `caddy adapt`. Run the same validation on the host before reloading:
the installed Caddy version is what decides how the site block is read. **The host runs 2.6.2**, not 2.8.4
(measured 2026-12-01, `deploy/games-gate2/WINDOW-EVIDENCE.md`); the reviewed games configuration validates and
compiles under it, with the three body caps intact — so the version difference is recorded, not outstanding.

**The body caps were wrong until 2026-12-01**, and that validation would not have caught it: it exercised
`GET` and `OPTIONS`, not the large `POST`s. The `/api/games/*` handler capped bodies at 16 KB, while the
service accepts 32 KiB on shared routes, 48 KiB on `POST /api/games/events` and 2 162 688 bytes on
`POST /api/games/verifiers` — so the edge would have answered `413` to a registration or a verifier submission
that the service would have accepted, without the service ever seeing the request. The general handler now
caps 65 536 bytes and `POST /api/games/verifiers` has its own 3 145 728-byte handler above it. Every cap is
written as a byte count on purpose: Caddy reads `KB` as 1000 bytes and these limits are KiB, so `max_size 32KB`
on the Records handler sat one byte below that service's own limit instead of at it. Re-validate with
`deploy/games-gate2/validate.mjs`, which measures every cap through a running Caddy instead of reasoning about
it, and read `deploy/games-gate2/README.md` before the install: it also records that `GAMES_CORS_ORIGINS` is
required when the site and the API are on different origins, and that the owner's catalog GETs need a wallet
session since Option C closed the unauthenticated read of unpublished games (2026-12-01).

### 3.1 The website and cross-origin reads

The catalog page (`/games`) is a browser client, so how it reaches `/api/games/explore` decides whether it
works at all. **Prefer the same-origin arrangement**, which needs no CORS and no second origin:

* the site is served at `https://ultranetwork.cc` (or `dashboard.…`);
* the proxy also publishes `/api/games/*` there, beside the site;
* `website/.env.example`'s `NEXT_PUBLIC_API_BASE_URL` points at that origin;
* `GAMES_CORS_ORIGINS` stays **unset**.

If the API stays on its own host (`https://api.ultranetwork.cc`) while the site is on another, the browser
is making a cross-origin request and the service must be told which origin may read it:

```sh
# /etc/ultranet-games/games.env — the site's origin exactly, no path, no trailing slash
GAMES_CORS_ORIGINS=https://ultranetwork.cc
```

What that grants, and what it does not:

| | Cross-origin readable |
|---|---|
| `GET /api/games/status`, `GET /api/games/explore`, `GET /api/games/explore/{id}` | yes, from a listed origin |
| preflight (`OPTIONS`) for those three, `GET` only | yes — `204` with `GET, OPTIONS` and `Accept` |
| `/api/games/catalog*` (owner view), wallet, withdraw, results, `/internal/*` | **no** — those handlers never add the header |

Deliberate limits: a wildcard is refused at startup, credentials are never allowed (there is no cookie
session to carry — money only ever moves to the address credited), and `null` (a sandboxed frame) never
matches. An origin that is not listed still gets a `200`/`404` body from the server, but the browser will
not hand it to the page, which is the same thing as far as a site is concerned.

Check it from the host once the route is live; a same-origin deployment must show nothing for the first
request and the allowlisted origin for the second:

```sh
curl -si https://api.example.com/api/games/explore | grep -i access-control   # expect no output
curl -si -H 'Origin: https://ultranetwork.cc' https://api.example.com/api/games/explore | grep -i access-control
# access-control-allow-origin: https://ultranetwork.cc
curl -si -X OPTIONS -H 'Origin: https://ultranetwork.cc' \
  -H 'Access-Control-Request-Method: GET' https://api.example.com/api/games/explore | head -1
# HTTP/2 204
```

---

## 4. Going live — in this order

1. [ ] Credentials created, encrypted, offline copies made, plaintext shredded (§2).
2. [ ] `check-config` is clean; the rules printed are the ones you ratified.
3. [ ] Owner key funded; chain #1 handed over and **verified on the ledger** (anchoring only).
4. [ ] Chess chain registered (0.01 `$ULTRA`); `GAMES_ANCHOR_GAMES=grid,chess` (anchoring only —
   registering the chain does **not** turn chess's prizes on; `GAMES_CHESS_PAYS` does, and P1 says leave
   it false).
5. [ ] Payout wallet funded: 0.1 `$ULTRA` from the faucet's one claim per chain (V2 F-2).
6. [ ] Service started (§2.4). It listens on loopback only, so nothing outside can reach it yet.
7. [ ] Reverse proxy route and Cloudflare limits in place; `curl https://<api>/api/games/status` answers.
8. [ ] `ultranet-games backup --to …` works, and a copy was restored somewhere and passed `audit`.
9. [ ] Monitoring is wired for the signals in `GAMES_RULES_AND_PAYOUTS.md` §7.
10. [ ] `enable`, then **one real round trip with your own address**. Watch the arithmetic first: the
    withdrawal minimum is 100 units, Grid pays 10 units for each of 3 rewarded wins a day, and chess
    pays nothing while it is record-only — so at the shipped numbers one address needs **four days of
    play** to reach a first withdrawal. To test the payout path today instead of in four days, run a
    throwaway database (`GAMES_DB_PATH` at a scratch file) with `GAMES_GRID_REWARD_UNITS=100` — inside
    the ceiling — and discard it afterwards; never point a test at the production database. Then
    withdraw your own address, watch it go `queued → submitted → confirmed`, and compare the amount that
    arrived with the amount owed.
11. [ ] Only then ship the app build that shows the rewards screens.

---

## 5. Everyday operation

```bash
ultranet-games status                         # the switches, the totals, the open payouts
ultranet-games audit                          # re-derives every balance; exits 1 on any disagreement
ultranet-games payouts                        # unfinished payouts, with attempts and the last error
ultranet-games backup --to /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db
```

`status`, `audit`, `payouts`, `backup`, `disable`, `enable` and `payout-resolve` open the database and
nothing else: they need no key and make no network call, so they are safe to run on a misbehaving
service. Run `audit` and a backup daily. A backup is only a backup once it has been opened and audited;
`backup` does that itself and says so.

**Top-ups.** `status` shows what is still owed. Fees take about 1 % of everything paid, so the wallet
drifts below the balance it is promised against. When `owed + the 1,000-unit reserve` nears the wallet's
balance, rewards stop (safely: wins are recorded as `pool_low`), so top the wallet up before then.

**The game catalog (any AppChain owner registers games on their chain).** Nothing here knows a game by name: a
game is a row with a platform-generated, immutable `game_id` (32 hex), the real L1 `chain_id`, and a label that
is never an identity and need not be unique. One chain may hold many games (at most
`ServiceConfig::catalog_max_games_per_chain`, 20, a spam limit and not a price). A newly registered game is
`record_only`: it moves no money until a verified scheme, an approved reward policy and its own funded pool exist.

```text
POST /api/games/catalog                       {chain_id, name, description?, nonce, timestamp, public_key, signature}
GET  /api/games/catalog[?chain_id=N]          GET /api/games/catalog/{game_id}      GET .../{game_id}/history
POST /api/games/catalog/{game_id}/update      {name, description?, nonce, timestamp, public_key, signature}
POST /api/games/catalog/{game_id}/status      {status: "active"|"disabled", nonce, timestamp, public_key, signature}
```

**The three GETs are the owner's view, not a public one.** They carry unpublished and disabled games, the
registrant's address and the internal adapter and policy references, so each needs a live wallet session in
`X-Wallet-Session` and answers only for the chains that wallet holds *now* on the ledger: `401` without a
session, `200` with the caller's own games, `404` for another wallet's game or its history (so a stranger is
not told an id exists), and `503 chain_unavailable` when the ledger cannot be read — never an empty list,
which would read as "your games are gone". The wallet is taken from the session and never from a parameter.
Handing a chain to another wallet on L1 moves this view with it. Players read `/api/games/explore`, which is
published-only and unchanged.

**Who may change a game: the chain's current L1 owner, read from the ledger on every action.** The owner signs a
digest (layout in the header of `src/games/catalog.rs`) with the wallet key; the service derives the address from
the public key and refuses unless it is the owner the ledger names *now*. A chain handed to a new owner moves
control of its games with it; the game's id, records and audit history stay. A player's wallet session is not an
owner proof and is not accepted. Each accepted request is stored by digest with a UNIQUE constraint in the same
transaction as the change, so a replay creates nothing; the nonce lets two separate requests with the same fields
both succeed. Every change is in `.../history` with the signer and the owner the ledger showed at that moment.
Edge limits: POST on these routes 5 / hour per client (each is a signature check), GET 120 / minute. The schema
step to version 6 is additive and transactional; to go back, restore the backup taken before the upgrade (an older
binary refuses a newer database rather than misreading it).

**Reward pools and reward policies (catalog games).** Each catalog game has its own pool, funded only by the owner
of its AppChain; UltraNet funds no game. Accounting is in `src/games/pools.rs` and payouts in
`src/games/pool_payouts.rs`. **There are still no HTTP routes and no operator CLI for it, and no game has a verified
adapter, so nothing here moves money today.**

- **Deposit model.** The owner makes an ordinary L1 transfer to the payout address and sends an owner-signed
  claim naming the transaction and the game. The ledger must show a confirmed transfer from that owner to the
  payout address; the pool is credited with exactly that amount. The transaction hash is a primary key, so a
  transfer funds one game once, never twice and never two games.
- **Isolation.** The on-chain funds sit under the one payout key; separation is the pool ledger
  (`funded`, `reserved`, `paid`, `withdrawn`, with `reserved + paid + withdrawn <= funded` enforced by the
  database). Because one wallet holds every pool, solvency is enforced automatically, not by convention:
  owed = the older Grid/Chess balances plus every pool's unspent money (funded minus paid, minus paid
  withdrawals and confirmed fees; queued withdrawals and fees in flight still count); held = the wallet's
  balance plus what signed or submitted payouts may already have taken out of it. Enforcement points: (1) the
  pool worker checks this at the start of every cycle and freezes all pool payouts if held < owed; (2) the older
  path (`pool_units` and `sign_and_submit`) only spends the balance above what the pools are owed; (3) a pool
  payout is signed only if the wallet covers its amount, fee and the reserve. Pool *reservation* itself does not
  read the wallet; it is caught at (1) and (3) before any money moves. Pool payouts stay disabled in production:
  there are no HTTP routes or operator CLI for them, and no game is yet approved to earn.
  guarantee is the ledger, not a separate key per game.
- **What may earn.** Only a result verified by the game's approved adapter (a platform decision; every game starts
  `record_only`) with an outcome the active policy pays for, within its limits and the pool's unreserved balance.
  One result id is credited once, however often or however concurrently it is submitted.
- **Reward policy.** The owner proposes (signed); it is checked against the platform ceilings (the existing `MAX_*`
  limits) and stored as an immutable, hashed version that does nothing until a platform operator approves it. The
  approver and time are recorded; a new version supersedes the old; each credit keeps the version and hash it was
  priced under. A policy is refused approval if the pool cannot pay even one reward, and no reward is promised
  (`promised_reward`) unless one is active and covered.
- **Withdrawal.** The owner may take back unreserved funds; the amount leaves the pool's accounting at once and one
  transfer to the chain's *current* owner is queued for the payout worker (not yet built).
- **Paying (the pool payout worker).** A credit and its payout are created together in one transaction, with the
  network fee held from the same pool; if the pool cannot hold both, neither exists. The worker signs a transfer
  that pays the winner the full reward, stores the exact signed bytes *before* sending them, and after a lost reply
  or a restart sends those same bytes again; a payout is never signed twice. The pool's `reserved` becomes `paid`
  only when the node reports the transfer confirmed. The network fee is the game's, not the platform's. A queued
  owner withdrawal is paid, net of its own fee, to whoever the ledger names as the chain's owner at signing time.
  A pool problem (a node that rejects a signed payout or answers about another transaction, a wallet holding less
  than a payout needs, a reward no longer matching its policy) **freezes the pool path only**: the older Grid and
  Chess payouts are not paused, and the worker and new reservations stop until an operator clears it
  (`pools_set_frozen(false)`). The two paths share the payout key and take turns under one lock.
- **Not built:** operator resolution of a payout that stays in doubt (it stays frozen), routes and an operator CLI,
  and Grid and Chess still use their own older path.
- **Reward money is not AppChain fees.** Registration, anchor and transfer fees are not read or changed here.

**Wallet sign-in.** `GAMES_REQUIRE_PLAYER_AUTH` (default `true`) makes the routes that act for a player
(`/grid/answers`, `/chess/results`, `/withdraw`) require a session proving the player controls the wallet whose
address is in the body; a mismatching session is refused even when the setting is off. The flow, with the
exact digest the wallet signs, is in the header of `src/games/auth.rs`:

```text
POST /api/games/auth/challenge {"address":"<64 hex>","purpose":"play"}      -> challenge_id, expires_at, digest
POST /api/games/auth/verify    {"challenge_id","public_key","signature"}    -> token, address, expires_at
POST /api/games/auth/logout    (header X-Wallet-Session: <token>)           -> signed_out
```

A challenge lives 120 s, can be used once and tolerates 5 failed tries; a session lasts 1 hour, a wallet keeps at
most 5, and only the token's hash is stored. Every failure of `verify` is the same `auth_failed`. A session proves
one wallet and grants no ownership of any chain or game. Edge limits to add beside the service's own: POST
`/api/games/auth/challenge` 10 / minute and POST `/api/games/auth/verify` 20 / minute per client.

**Inspecting a day before its owner signs the anchor.** `GET /api/games/days/{game}/{date}` (`grid` or `chess`,
`YYYY-MM-DD`) returns what is persisted for that day and nothing else: `state` (`open`, `closed`, `anchored`,
`confirmed`), `anchor_failed` (an attempt failed and no anchor has been seen; the message stays in the journal),
`anchor_tx`, `day_root`, `results_root`, `commitment`, and `prev_root` / `prev_anchor_seq` (the anchor that
seeded the day; 32 zero bytes and no sequence if there was none). It is read-only: an unknown day is a 404 and
nothing is written. A damaged row is a 500 rather than a partial answer. `ultranet-games serve` also refuses to
start if the ledger does not list the Grid and chess chains.

**Chain days.** The service closes yesterday and asks the Records Service to anchor it, every ten minutes
until it is on the ledger, so normally you watch rather than run anything: `journalctl -u ultranet-games -f` and
`GET /api/appchain/ledger/1/anchors`. The request cannot succeed for a chain the anchor signer does
**not** own: L1 refuses an anchor whose `sender` is not the chain's owner, and the day stays retried.
The signer is the Registry owner, and chain #1 still belongs to another address, so Grid's days are
refused until the handover in [`games-go-live-checklist.md`](./games-go-live-checklist.md) is done. A
refusal here is the authorisation working, not a fault to work around.
`close-day --game grid --date <yesterday>` does it by hand, but it
loads the full configuration and the credentials the unit holds, so it is not a plain-shell command —
`status`, `audit`, `payouts`, `backup`, `disable`, `enable` and `payout-resolve` are the seven that only
open the database. `close-day` is safe to
repeat: a day closes once, and the ledger is checked before anything is submitted, by this service and again by
the Records Service, so an anchor is never paid for twice. If the Records Service is down the command says so
in `last error` and nothing is lost: run it again when it is back.

### 5.1 Third-party games

Not here. The registry, self-service registration, `game-register` and its siblings, and the generic records
API belong to the Records Service: [`records-service.md`](./records-service.md). This binary has no registry
commands.

### 5.2 The verifier modules the platform ships

A game is judged by a WebAssembly module whose identity is the SHA3-256 of its exact bytes. The bytes are
committed in `src/games/adapters/`; nothing about a module is taken from its filename, its version or what it
says about itself. Installing one on a host is an operator action of the games service — what this change
establishes is narrower and stronger: the module can be rebuilt to exactly those bytes on another machine, and
the runtime accepts it.

| Module | UltraGrid universal verifier |
|---|---|
| File | `src/games/adapters/grid-verifier.wasm` |
| Source | `adapters/grid-verifier` — it includes `src/ultragrid/mod.rs`, the same generator the node and the phone use |
| ABI / adapter version | 1 |
| Payload version | 2 — `SHA3-256("UltraGrid/day-seed/v2" ‖ u32le(chain_id) ‖ date ‖ prev_root ‖ player)`, the player read from the ABI frame, never the payload |
| Size | 29,428 bytes |
| SHA3-256 | `049712d00a2db8d5a4c33888f7fae8aa74dbe9fa821d665c051bf5726c3dabe8` |
| Rebuilt by | `./scripts/build-adapters.sh` (add `--verify` to prove the runtime accepts it) |
| Reproduced on another machine by | `.github/workflows/adapter-reproducibility.yml` |
| Pinned by | `src/games/tests.rs::the_shipped_grid_verifier_is_a_module_the_runtime_accepts` |

**A `version = 1` payload is refused** by this module: `payload[0]` must be 2, and anything else is
`OUTCOME_INVALID` (0) with a refusal digest. v1 named a board that belonged to no address, and paying
against one is the defect v2 closes. A day already anchored under v1 stays recomputable — the engine's
`daily_seed`, `set_commitment` and the `day-root/v1` layout are unchanged — but no new v1 submission is
judged.

**The four published vectors** are produced by `tools/ultragrid_reference.py --vectors`, an independent
Python implementation of the rules, and replayed through this exact module by
`src/games/tests.rs::the_vectors_the_independent_oracle_publishes_are_what_the_module_returns`:

| Vector | Verdict |
|---|---|
| `the-grid-v1-payload-is-refused` | `01 00 00000000` — outcome 0, a refusal digest over the frame |
| `the-grid-v2-empty-answer-is-a-loss` | `01 02 00000000` — outcome 2, board not joined |
| `the-grid-v2-level-out-of-range-is-refused` | `01 00 00000000` — outcome 0, level 10 does not exist |
| `the-grid-v2-reference-answer-is-a-win` | `01 01 03000000` — outcome 1, three turns |

Their commitment is `b3a9fd2557e4ce51a1c532b2bae8e7470bcb4804652d6849954572c2a9eb4c5b`, which is what a
submission signs as `test_vectors_hash`. The digests an owner signs for this module are reproduced by
`tools/ultragrid_reference.py --digests --module <hash>`; do not take them from an assertion's output.

**A copy registered on a host must match that hash.** A host holding a different digest is running different
bytes, and no game should be allowed to pay out against it.

### The Chess referee

Ultra Chess's referee is the same kind of module over a different engine, and it is the only thing that ever judges
a chess result:

| Module | UltraChess deterministic referee |
|---|---|
| File | `src/games/adapters/chess-referee.wasm` |
| Source | `adapters/chess-referee` — it reads the payload and replays the game from it |
| Payload | `result/v1` (`docs/ULTRACHESS_REFEREE_SPEC_V1.md`) and `result/v2` (`docs/ULTRACHESS_REFEREE_SPEC_V2.md`). v1 and v2 Classic/Random are adjudicated; v2 Anti is **parsed and refused** until its rules land, so it is never judged by the standard rules |
| Input schema | `result/v1` (declared in `src/games/adapters.rs`; the registry row a v2 verifier will need is a separate submission) |
| Size | 40,835 bytes |
| SHA3-256 | `c6c0bf5ad86019864f9a03676143d8afa350d5353e0d36b032c33da47ce3951a` (its SHA-256 is `21eceb374e2b6235e41bb71827a4f7c6c1e8e5c8b8751694ff41bae86491b79b`) |
| Rebuilt by | `ADAPTERS=chess-referee ./scripts/build-adapters.sh` — one adapter at a time, so working on Chess cannot move UltraGrid's bytes; `--verify` then runs its vectors |
| Proved by | `src/games/adapters.rs`: the vectors are replayed through the module, two runs agree in output and fuel, a tampered payload is never a win, and a payload over the host ceiling is refused before it runs |

**The node's binary does not judge chess.** `src/chess` is compiled only as an oracle — `#[cfg(any(test, feature =
"chess-oracle"))]` — so the referee in the shipped binary is not what decides a result. A chess result is judged by
this module, and only once the module is **registered and approved** through the verifier registry
(`ultranet-games verifier-list`, `verifier-approve`). A verifier cannot approve its own submission, and one cannot be
approved before its test vectors are published.

**Consequence that is easy to state and hard to remember:** until that approval exists in production, a chess result
is recorded, its receipt says `verified = false`, and it earns nothing. That is not a bug in the module; it is the
service declining to pay against an artefact nobody has approved. UltraGrid is unaffected — its module above is
already pinned and approved.

**Why the module is built the way it is.** The host validates a module before running it and refuses anything
outside a narrow instruction set. `memory.copy` and `memory.fill` are allowed — every Rust-built module needs
them, because `memcpy` and `memset` ship precompiled in the wasm standard library with bulk memory enabled, so
no build flag removes them; `adapters/grid-verifier/.cargo/config.toml` turns off everything else the validator
would refuse. They are safe to admit because they reach only the module's own linear memory — capped at
**16 pages (1 MiB)**, unchanged — and because the runtime charges fuel **per byte** copied or filled (one fuel
per 64 bytes, measured), so a bulk operation cannot buy work the equivalent loop would have paid for. The
module also declares its own memory: 10 pages at start and 16 at most, with a 512 KiB stack.

**Paths are normalised at build time.** A panic location embeds the absolute path of the file it came from, and
some come from crates.io sources under `$CARGO_HOME`, so the same source built on two machines produced two
different modules (49de66d6… here against 4436023d… on the runner, 2026-11-26). `scripts/rustc-remap-paths.sh`
maps the builder's `$CARGO_HOME` and checkout onto `/cargo` and `/workspace`; `scripts/build-adapters.sh`
refuses the build if any builder path survives in the output; and the reproducibility workflow rebuilds from
source on a runner and fails unless the result is byte-identical to the pin above.

**What is not pinned here.** The behavioural Grid tests — that a play belongs to this chain and this day, that
the module regenerates the puzzle and refuses a malformed payload — stay with the play pipeline, which this
change does not carry. What is proved here is the identity of the bytes and the validator's admission of bulk
memory, including `bulk_memory_did_not_bring_any_other_extension_with_it` and the per-byte fuel metering in
`src/games/adapter.rs`.

---

## 6. When something goes wrong

| What you see | What it means | What to do |
|---|---|---|
| `ERROR … payouts paused` in the journal, `status` shows `paying out: false` | A human is needed. The reason is in the log and in `status` | Read it, fix the cause, then `ultranet-games enable --paying` |
| …reason: the payout wallet balance is below what the next payout needs | The wallet is short | Top it up. The payout is still queued and the player's balance is intact; enable and it goes out |
| …reason: a payout was not confirmed in time / not found on the node | A payout was sent and the chain has not confirmed it | `ultranet-games payouts` for the hash. **Look it up on the chain.** On it: `payout-resolve --id … --confirmed --note "…"`. Not on it: `--failed` (the balance returns to the player). Never guess |
| …reason: the node returned a different hash / answered about a different transaction | Something between the service and the node is wrong | Do not resolve anything yet. Check the node, the proxy and the payout hash by hand |
| …reason: the node rejected a signed payout | The node refused a request this service signed | Check the node's logs. Not on the chain: `--failed`. Then investigate before enabling |
| `audit` prints `PROBLEM:` | The books disagree | `disable --paying`. Keep the database. Do not restore over it: copy it away, then compare with the last audited backup |
| A day stays `closing` or `anchored` for hours | The anchor is not landing | `close-day` for the day shows `last error`. Common: the Records Service is down or its peer secret differs from this one's (`peer_unauthenticated`); owner key not yet the chain's owner; owner wallet empty; node unreachable (check `journalctl -u ultranet-records`) |
| Players report `pool_low` | Owed + reserve exceeds the wallet | Top up |
| Players report a date error | The phone's clock or the server's differs | Check `timedatectl` on the host first |
| **The payout key is leaked** | Whoever holds it can drain the wallet | `disable --paying` at once; move the remaining balance out with the key while you still control it; generate a new key; point `GAMES_PAYOUT_ADDRESS` at it |
| **The owner key or its passphrase is leaked** | Whoever holds both can anchor *and hand the chain to themselves* | Transfer the chain to a newly generated key **from the leaked key**, immediately (`appchain-owner-key.md` §5), then destroy the old one |
| **The owner key file is lost** | Nobody can ever anchor that chain again | Restore the offline copy. If there is none, this is final: the chain stays readable and its anchors stay verifiable |
| The database is lost | Wins and balances are gone | Restore the latest backup. Players' balances after that backup are lost to this service; the day anchors on the ledger remain the record of what was accepted |

**The kill switch.** `ultranet-games disable --accepting --paying --reason "…"` stops new results and all
payouts; every command that disables needs a reason, so the next person reading `status` knows why.
Players keep their balances.

---

## 7. Upgrading

The database records its schema version, and a build refuses to open a database whose version it does not
understand, so an old binary cannot damage a newer database or the reverse.

1. `backup` and `audit` first.
2. Stop the service (`TimeoutStopSec=30s` lets an in-flight payout step finish between signing and saving).
3. Install the new binary and start it. `ExecStartPre` re-checks the configuration.
4. `status` and `audit` again.

Rolling back is installing the old binary **only if the schema version is unchanged**; otherwise restore
the pre-upgrade backup.
