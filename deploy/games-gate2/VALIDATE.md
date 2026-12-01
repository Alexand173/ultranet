# Validate — the exact checks and what each must say

Split in two: what was already checked on a workstation (§1–§2, reproducible, no host), and what only the
host can answer (§3–§9, for the maintenance window). Nothing here reloads or restarts a production service
except §3.4 and §9, which are the two deliberate steps of the window.

## 1. Without a host: the proxy contract, measured

```bash
cd ~/UltraNet_Linux
# Caddy 2.8.4 — the harness version. The host runs 2.6.2 (measured 2026-12-01, WINDOW-EVIDENCE.md),
# and the reviewed configuration validates and compiles under it too.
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
* `the public catalog is readable from these origins` naming exactly the origin decided in the
  `GAMES_CORS_ORIGINS` block of `games.env.proposed` — or, if the line says `same-origin deployment`, the CORS
  value was lost and the storefront will not work.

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

`ORIGIN` is the approved storefront origin, read back from the **host's** environment file rather than copied
from this document — the two are the same only if the window installed it that way (`systemctl show
ultranet-games -p Environment`, or `games.env`). `OTHER` is any origin that is not in that list.

The apex `https://ultranetwork.cc` is deliberately **not** in that list: the storefront decision is that
`https://dashboard.ultranetwork.cc` is canonical and the apex redirects to it. §6.2 is what makes that safe,
and it must pass before §6.1 means anything for a visitor who typed the apex.

```bash
ORIGIN=https://dashboard.ultranetwork.cc        # the value GAMES_CORS_ORIGINS actually holds on the host
OTHER=https://not-approved.example              # not in the list; must never be granted anything
BASE=https://api.ultranetwork.cc
```

**1. A request with no `Origin` gets no CORS header at all** — the same-origin behaviour must survive the
allowlist:

```bash
curl -si $BASE/api/games/explore | grep -i '^access-control'        # no output
```

**2. The approved origin is echoed back exactly, with `Vary: Origin`, and nothing else.** An echo, not a
wildcard; `https://api.ultranetwork.cc` is never itself an allowed origin:

```bash
curl -si -H "Origin: $ORIGIN" $BASE/api/games/explore | grep -i '^access-control\|^vary'
#   access-control-allow-origin: https://dashboard.ultranetwork.cc
#   vary: Origin
curl -si -H "Origin: $ORIGIN" $BASE/api/games/explore | grep -ci 'access-control-allow-credentials'
#   0 — this service has no cookie session, so credentials are never allowed and must not be offered
curl -si -H "Origin: $ORIGIN" $BASE/api/games/explore | grep -c 'access-control-allow-origin: \*'
#   0 — never a wildcard, in any header, on any route
```

**3. An origin that is not on the list gets no header.** The body still comes back `200`; the browser is what
refuses to hand it over, which is why this must be checked at the header and not at the status:

```bash
curl -si -H "Origin: $OTHER" $BASE/api/games/explore | head -1                        # 200
curl -si -H "Origin: $OTHER" $BASE/api/games/explore | grep -i '^access-control'      # no output
```

**4. The preflight answers with the narrow policy, or refuses by name.** `204`, `GET, OPTIONS` only,
`Accept` only, ten minutes:

```bash
curl -si -X OPTIONS -H "Origin: $ORIGIN" -H 'Access-Control-Request-Method: GET' $BASE/api/games/explore \
  | grep -i '^HTTP/\|^access-control\|^vary'
#   HTTP/2 204
#   access-control-allow-origin: https://dashboard.ultranetwork.cc
#   access-control-allow-methods: GET, OPTIONS
#   access-control-allow-headers: Accept
#   access-control-max-age: 600
#   vary: Origin

curl -si -X OPTIONS -H "Origin: $OTHER" -H 'Access-Control-Request-Method: GET' $BASE/api/games/explore | head -1
#   403, body code "cors_origin_not_allowed"

curl -si -X OPTIONS -H "Origin: $ORIGIN" -H 'Access-Control-Request-Method: POST' $BASE/api/games/explore | head -1
#   403, body code "cors_method_not_allowed" — the catalog is readable cross-origin, and only readable
```

**A wildcard is not a configuration this service can run.** `GAMES_CORS_ORIGINS=*` stops it at startup:
`cors::parse_origins` refuses the value by name, and `everything_that_would_widen_the_allowlist_is_refused_by_name`
in `src/games/cors.rs` is the test that says so (all nine CORS tests pass locally). So a wildcard seen in a
response header never came from this service — it came from a header someone added at the edge, which is the
thing the note at the end of this section is asking you not to do.

**5. Only the three public reads carry the header.** The owner view is not cross-origin readable, and adding
the allowlist must not have made it so:

```bash
curl -si -H "Origin: $ORIGIN" "$BASE/api/games/catalog?chain_id=1" | head -1                  # 401
curl -si -H "Origin: $ORIGIN" "$BASE/api/games/catalog?chain_id=1" | grep -i '^access-control' # no output
curl -si -H "Origin: $ORIGIN" -X POST $BASE/api/games/withdraw -H 'content-type: application/json' \
  -d '{"amount":1}' | head -1                                                                   # 401, no CORS header
```

**6. A real browser request.** The five checks above are headers; this one is the product: open
`$ORIGIN/games` in a browser, and in the network panel confirm `GET $BASE/api/games/explore` returns `200`
**with** `access-control-allow-origin: $ORIGIN`, the page renders a catalog or an explicit empty state, and
the console shows no CORS error.

If check 2 prints nothing, `GAMES_CORS_ORIGINS` is unset or names a different origin, and the storefront will
show "Catalog unavailable" while every server-side check above passes. Fix the environment file,
`systemctl restart ultranet-games`, and re-run. Do not "fix" it with a blanket
`header Access-Control-Allow-Origin` at the edge: the service owns that decision, and a header here would make
a wildcard real.

**Until these six have been run against the installed production configuration, CORS is not known to work in
production** — not from this document, not from `validate.mjs` (which tests the harness's stand-ins), and not
from a local browser run. The evidence that counts is the output above, from the host, recorded in
`WINDOW-EVIDENCE.md`.

### 6.2 The apex redirects, and is therefore not a CORS origin

The storefront decision is one canonical origin with the other redirected permanently. That is what allows
§6.1 to list a single origin: without the redirect, a visitor on the apex is a visitor on an origin the service
was never told about.

```bash
APEX=https://ultranetwork.cc
CANONICAL=https://dashboard.ultranetwork.cc
for path in / /games /learn; do curl -sI "$APEX$path" | head -1; done
#   308 on every path (301 if the site block chose it); never 200
curl -sI $APEX/games | grep -i '^location'
#   location: https://dashboard.ultranetwork.cc/games — the path is preserved, not dropped to the root
curl -sI $APEX/games/developers | grep -i '^location'
#   location: https://dashboard.ultranetwork.cc/games/developers
curl -si -H "Origin: $APEX" $BASE/api/games/explore | grep -i '^access-control'
#   no output — the apex is not an allowed origin, and after the redirect no browser should be on it
```

**Measured 2026-12-01, this check does not pass:** `https://ultranetwork.cc/` answers `200` with the
application and no `location` header, so the redirect is not deployed yet. It is a change to the site block on
the dashboard host — not to `/api/games/*` and not to the environment file — so it needs its own approval like
any other public routing change.

Two ways to read that failure, and only one of them is open:

* **redirect absent (today)** — the window can still install and validate the service and the API route; the
  storefront stays reachable on the canonical origin only, and the apex is not a supported storefront until
  the redirect lands;
* **"fixing" it by adding the apex to `GAMES_CORS_ORIGINS`** — that contradicts the decision the owner just
  took and reopens the question it closed. Do not.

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

## 11. Edge rate limits — only after the values are approved

`WINDOW-REQUEST.md` §8 proposes the three path groups and deliberately carries no numbers. Until the owner
approves thresholds, periods, counting keys and actions, there is nothing here worth running: a test against
guessed values proves nothing about the rules that will exist.

With approved values in hand, in this order:

1. **Record the rule before testing it.** Zone, rule identifier, the expression it matches and the approved
   values, into `WINDOW-EVIDENCE.md`. A test whose rule identifier is unknown is an anecdote.
2. **Positive test, under the limit.** The approved count minus one, inside the approved period, from one
   client: each succeeds with the status the API documents.
3. **Negative test, over it.** The next request in the same period: the approved action happens — challenge or
   block — and the response comes from the edge, not from the service.
4. **Tell the two `429`s apart.** The service already answers `429` for its own limits
   (`player_daily_limit`, `owner_game_limit`, `registration_limit`, `game_daily_limit`, `payout_daily_cap`,
   `auth_rate_limited`, `CatalogFull`) with `{"success":false,"code":"…"}`. An edge refusal carries no such code
   and leaves **no journal line** in `ultranet-games`. Read the body and `journalctl -u ultranet-games` together;
   the status code alone cannot distinguish them.
5. **Authentication still answers first.** With the rule in place, §7 and §10 must still hold — anonymous `401`,
   owner `200`, stranger `404`. A limit that changes any of those is a defect, not a configuration.
6. **Each rule stays in its group.** An `/explore` or `/events` limit must not apply to `/api/games/catalog*`,
   and the reverse.

Evidence: the rule identifier, the approved values, and both test outputs.

A rate limit is an addition at the edge. The body caps (32 KiB shared, 48 KiB events, 2 MiB + 64 KiB
verifiers), the service's own per-player and per-owner limits, session authentication and Option C's
ledger-owner authorization all stay exactly as they are.
