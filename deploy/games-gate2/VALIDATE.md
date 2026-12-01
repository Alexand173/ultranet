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

# And an Authorization header buys nothing on these routes — the proxy strips it, and the service reads
# X-Wallet-Session, X-Games-Operator-Token and nothing else.
curl -si $BASE/api/games/catalog -H 'Authorization: Bearer anything' | head -1    # 200: it is an unauthenticated read
```

The last line is not a pass — it is finding 3, recorded in `SECURITY.md` §4.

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

## 10. What will be true and must not be called a fault

`GET /api/games/catalog` returns every registered game on a chain, including unpublished ones, to an
unauthenticated caller. That is the current service contract (`src/games/api.rs:873` →
`catalog.catalog_games`, no session, no owner check), it is exposed by this deployment exactly as it was
before, and it is recorded in `SECURITY.md` §4 with the impact and the decision it needs. Do not treat its
`200` here as a regression of this window, and do not treat it as fixed.
