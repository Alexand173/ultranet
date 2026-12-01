# Validate — the exact checks and what each must say

Split in two: what was already checked on a workstation (§1–§2, reproducible, no host), and what only the
host can answer (§3–§9, for the maintenance window). Nothing here reloads or restarts a production service
except §3.4 and §9, which are the two deliberate steps of the window.

## 1. Without a host: the proxy contract, measured

```bash
cd ~/UltraNet_Linux
# Caddy 2.8.4 — the version recorded on the host in docs/runbooks/games-service.md §3
CADDY_BIN=/path/to/caddy node deploy/games-gate2/validate.mjs
```

Exit `0` and `72/72 passed`. It rewrites only the site address and the three upstream ports of
`deploy/caddy/api.ultranetwork.cc.games.example`, runs that file in a real Caddy in front of three echo
stand-ins, and asserts 72 things — the route matrix, the prefix, the headers, the status/body passthrough and
the body caps. `VALIDATION-RESULTS.md` is its output and is the evidence to quote; re-run it rather than
editing it.

If the file changes in a way the script depends on (a renamed matcher, a moved port), the script **fails**
instead of silently testing something else. That property is the point: a validator that quietly tests a copy
is worse than none.

## 2. Without a host: the credential-optionality question, settled

The unit needs four credentials. Two of them are for features this deployment switches off, so the question
"can systemd be told they are optional?" was actually tested rather than assumed. The four candidate forms,
against systemd 259:

| Form | `systemd-analyze verify` |
|---|---|
| `LoadCredentialEncrypted=-name:/etc/…` (dash on the key) | `Unknown key '-LoadCredentialEncrypted' in section [Service], ignoring.` — the line is **dropped**, so the credential silently disappears |
| `LoadCredentialEncrypted=name:-/etc/…` (dash on the path) | `Credential source "-/etc/…" not valid, ignoring.` |
| `LoadCredentialEncrypted=-name:/etc/…` as the value | parses, but the character is not a documented control marker; the documented non-fatal form is a bare `LoadCredentialEncrypted=ID`, which reads the **manager's own** credential store rather than a file under `/etc` |
| `LoadCredentialEncrypted=name:/etc/…` (as shipped) | parses; a missing source is fatal at start |

Conclusion, recorded in the unit and in `INSTALL.md` §5.2: there is no supported way to make one of these
files optional while keeping the file layout the other UltraNet units use. The unit therefore requires all
four, and the installer creates all four. **The first row is the reason this check exists**: writing
`-LoadCredentialEncrypted=` would have looked like a fix, passed a visual review, and removed the payout key
from the unit's credentials at runtime — `check-config` would then fail at every start with a message about a
missing signer, on a host where the file is present.

Reproduce any row:

```bash
printf '[Unit]\nDescription=t\n[Service]\nType=simple\n%s\nExecStart=/bin/true\n' \
  'LoadCredentialEncrypted=-name:/etc/x/y.cred' > /tmp/t.service && systemd-analyze verify /tmp/t.service
```

## 3. On the host: configuration syntax

### 3.1 The unit

```bash
sudo systemd-analyze verify /etc/systemd/system/ultranet-games.service
```

Silence is the pass. Any `Unknown key`, `Unknown lvalue` or `not executable` here is a real error on this
host; the `not executable` line appears on a workstation only because the binary lives at `/opt` there.

### 3.2 The schema the database will be opened with

```bash
sudo -u ultranet-games /opt/ultranet-games/ultranet-games status
```

Before the service has ever started, this creates the database and applies its migrations — the service does
not run a separate migration step, and there is nothing to run against production by hand. If a database
already exists from an earlier revision, this prints its state and refuses to open a schema it does not
understand rather than misreading it.

### 3.3 The proxy file — read, do not apply

```bash
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo caddy adapt   --config /etc/caddy/Caddyfile --adapter caddyfile | head -c 2000
```

`Valid configuration`, then check the **compiled order** in the adapted JSON: the records paths first, then
`/api/games/verifiers` (POST), then `/api/games/*`, then `/internal/*`, then the node catch-all. The order is
the security property — a games handler placed above the records handler would take `/api/games/g/*` away from
the Records Service, and nothing else in the file would say so.

### 3.4 Apply it

```bash
sudo systemctl reload caddy
systemctl is-active caddy
journalctl -u caddy -n 20 --no-pager | grep -i -E "error|warn" || echo "no errors in the last 20 lines"
```

A reload is not a restart: open connections survive, and a config that fails to adapt leaves the old one
running with an error in the journal. Read the journal anyway.

## 4. The service

```bash
systemctl status ultranet-games --no-pager
journalctl -u ultranet-games -n 80 --no-pager
```

Expect, and accept only with these lines present:

* the rules printed by `check-config`, with **RECORD ONLY** next to both games;
* `chess is configured as record-only`;
* `GAMES_RECORDS_URL is not set: days will not be anchored automatically`;
* `the public catalog is readable from these origins` naming exactly the origin decided in
  `games.env.proposed` §4 — or, if the line says `same-origin deployment`, the CORS value was lost and the
  storefront will not work.

## 5. Local health and binding

```bash
curl -fsS http://127.0.0.1:8095/api/games/status | head -c 400; echo        # 200: the rules and switches
ss -ltnp | grep 8095                                                        # 127.0.0.1:8095 — no 0.0.0.0
systemctl show -p TasksCurrent ultranet-games                               # well under TasksMax=64
```

There is **no `/health` route**, deliberately: a service that answered `ok` while its database was unwritable
would be worse than one that answers with the state it is in. `/api/games/status` is the readiness probe.

The `ss` line is not decoration. The service parses whatever socket address `GAMES_BIND` holds; only this
check proves it is loopback.

## 6. Public `GET`/`HEAD` through the edge

```bash
BASE=https://api.ultranetwork.cc
curl -si  $BASE/api/games/status                        | head -1     # 200
curl -si  $BASE/api/games/explore                       | head -1     # 200
curl -s   $BASE/api/games/explore                       | head -c 200  # {"success":true,"games":[]} until one is published
curl -si  $BASE/api/games/explore/0123456789abcdef0123456789abcdef | head -1   # 404
curl -sI  $BASE/api/games/explore                       | head -1     # 200 for HEAD too
```

### 6.1 The CORS read — the check that catches finding 2

```bash
curl -si $BASE/api/games/explore | grep -i access-control        # no output: nothing sent to a plain request
curl -si -H 'Origin: https://dashboard.ultranetwork.cc' $BASE/api/games/explore | grep -i access-control
#   access-control-allow-origin: https://dashboard.ultranetwork.cc
curl -si -X OPTIONS -H 'Origin: https://dashboard.ultranetwork.cc' \
     -H 'Access-Control-Request-Method: GET' $BASE/api/games/explore | head -1     # HTTP/2 204
```

If the second command prints nothing, `GAMES_CORS_ORIGINS` is unset or names a different origin, and the
storefront will show "Catalog unavailable" while every server-side check above passes. Fix the env file,
`systemctl restart ultranet-games`, and re-run. Do not "fix" it with a blanket
`header Access-Control-Allow-Origin` at the edge: the service owns that decision, and a header here would make
a wildcard real.

## 7. Authentication is still required, and unchanged

```bash
# A player action with no session is refused, not defaulted.
curl -si -X POST $BASE/api/games/withdraw -H 'content-type: application/json' -d '{"amount":1}' | head -1
#   401, body code "auth_required"

# A wallet session still works through the proxy, header and all.
curl -s -X POST $BASE/api/games/auth/challenge -H 'content-type: application/json' \
     -d '{"address":"<a real 64-hex address>","purpose":"play"}' | head -c 200
#   challenge_id, expires_at, digest

# The owner's catalog is a session read. Nothing else opens it, and Authorization is not a session.
curl -si $BASE/api/games/catalog | head -1                                      # 401, code "auth_required"
curl -si $BASE/api/games/catalog -H 'Authorization: Bearer anything' | head -1  # 401: the proxy strips it anyway
curl -si "$BASE/api/games/catalog?chain_id=1" -H "X-Wallet-Session: $TOKEN" | head -1
#   200, and only the games of chains that wallet holds now; 503 chain_unavailable if the ledger cannot be read
curl -si "$BASE/api/games/catalog?chain_id=1&owner=<another owner's address>" -H "X-Wallet-Session: $TOKEN" | head -1
#   200 and unchanged: an owner parameter is not read, because the wallet comes from the session alone
```

Where `$TOKEN` is the session from the challenge/verify above.

## 8. Internal endpoints stay inaccessible

```bash
curl -si       $BASE/internal/v1/game/0123456789abcdef0123456789abcdef/availability | head -1   # 404
curl -si -X POST $BASE/internal/v1/game/0123456789abcdef0123456789abcdef/availability | head -1 # 404
curl -si       $BASE/internal/anchor                                            | head -1        # 404
```

All three are answered at the edge by `respond 404`, before any upstream. Confirm on the host that the games
service logged nothing for them:

```bash
journalctl -u ultranet-games --since "5 min ago" | grep -c internal     # 0
```

## 9. The rest of the system is untouched

```bash
curl -fsS https://api.ultranetwork.cc/api/validate | head -c 120; echo        # the node still answers
curl -si  https://api.ultranetwork.cc/api/records | head -1                   # the Records routing is unchanged
curl -si  https://api.ultranetwork.cc/api/stats | head -1                     # the node catch-all is unchanged
curl -fsS https://faucet.ultranetwork.cc/api/faucet/status | head -c 120; echo
```

The Records path deserves one more: `GET /api/games/g/<something>` must still reach `127.0.0.1:8096`, not
`8095`. The compiled order in §3.3 is the proof; this is the observation.

## 10. The owner's catalog is closed, and this is what closed looks like

Until 2026-12-01 `GET /api/games/catalog` returned every registered game on a chain, unpublished ones
included, to an unauthenticated caller. It no longer does. The three owner routes now require a wallet session
and answer only for the chains that session's wallet holds **now** on the L1 ledger:

| Request | Answer | Checked by |
|---|---|---|
| no session, an expired one, or a revoked one | `401 auth_required` | `the_owner_catalog_refuses_an_anonymous_caller`, `..._a_session_that_expired_or_was_signed_out` |
| the wallet holds the chain | `200`, drafts included | `the_owner_sees_the_unpublished_games_of_a_chain_they_hold` |
| the wallet does not hold the chain | `200` with a shorter list; `404` for one game or its history | `another_wallet_cannot_list_read_or_audit_a_draft_and_is_not_told_it_exists` |
| an `owner`/`address` parameter naming someone else | no effect at all | the same test |
| the ledger cannot be read | `503 chain_unavailable`, never an empty list | `an_unreadable_ledger_is_reported_rather_than_an_empty_catalog` |
| the chain changed hands on L1 | the new owner reads it, the former owner does not | `a_chain_handed_to_another_wallet_takes_the_owner_catalog_with_it` |

The public catalog is `/api/games/explore`, unchanged: published and active only, `PublicGame`, no registrant.
A `200` with an empty `games` array from `/catalog` now means "this wallet holds no game on that chain" — which
is only ever said to a signed-in caller.

### 10.1 One verifier read is knowingly open, and it is not a finding

`GET /api/games/verifiers/{game_id}` is unauthenticated by decision (`SECURITY.md` §5.1). Expect it to answer
as below; do not record either answer as a regression of this window, as something §10 closed, or as something
this checklist failed to catch.

```bash
# An id nobody registered: 200 and an empty list. The route does not confirm that an id exists.
curl -si $BASE/api/games/verifiers/00000000000000000000000000000000 | head -1
#   200 {"success":true,"game_id":"0000…","verifiers":[]}

# A game that has a verifier submission: 200, and its versions — module hash, schemas, submitter address.
curl -si $BASE/api/games/verifiers/<a real 32-hex game id> | head -1
#   200 {"success":true,"game_id":"…","verifiers":[{"verifier_id":"…","submitted_by":"…"}]}
```

Both answers are the accepted state on this deployment. The route is reachable because the games handler has
no method or path exclusion for it, so publishing `/api/games/*` publishes this one too. Changing that is a
contract change that belongs with the resubmission flow, not a line in this checklist.
