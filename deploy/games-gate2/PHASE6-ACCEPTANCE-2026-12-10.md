# Deployment Gate 2 — Phase 6 acceptance record (2026-12-10)

**Scope of this record: verification only.** No production change was executed: no write to
`/etc/caddy/Caddyfile`, no service start/stop/restart, no restart of any unit, no Cloudflare change, no
deployment, no commit, no push, no merge, no payment, no payout, no transaction, no APK release. Every
production read was either an HTTP request any visitor could make or a read-only host query (`systemctl show`,
`sha256sum`, `ls`, `stat`, and a copy of the state directory into `/tmp` which was deleted after reading).

Three conventions, used the same way throughout:

* **PASS** — an executed check whose evidence is written down here or in a named document.
* **WARNING** — a real, recorded gap that does not by itself forbid LIVE, with what would close it.
* **BLOCKER** — a real gap that forbids the LIVE verdict until it is resolved.

Phases 0–5 are **not re-run**. Their evidence is cited, because re-running an executed gate produces a second
result rather than a confirmation of the first.

## 1. Phase status

| Phase | State in this record | Evidence |
|---|---|---|
| 0 — Preparation | **PASS** | `GATE2-STATUS.md` Step 1; `WINDOW-EVIDENCE.md` |
| 1 — Installation | **PASS** | `STEP2-EVIDENCE.md` (credentials, `games.env`, transient `check-config`); unit sha256 `4bd47749…0b779a` |
| 2 — Routing | **PASS** | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` — `EXECUTED — PASS`, `27/27`, window `[10:00:00Z, 10:30:00Z)`, live `10:03:14Z` |
| 3 — CORS | **PASS** | measured today, §3; origin decision recorded in `games.env` (apex since 2026-12-09) |
| 4 — Edge / Caddy | **PASS** | live `/etc/caddy/Caddyfile` `eb4f4448…c725b6`, `5 698` B; `caddy` `active`, `MainPID 1328682`, `NRestarts 0` |
| 5 — Enable | **PASS** | `STEP4B-ENABLE-EVIDENCE.md` — `ENABLE — PASS` 2026-12-03T14:30:53Z; unit now `active`+`enabled`, started `2026-12-09T19:42:28Z` |
| 6 — Rollback / Acceptance | **PARTIAL — WARNING** (§4, §5) | rollback assets verified present and restorable today; the procedure has never been executed against this release |

Phase 2's routing also includes the Records change executed separately on 2026-12-04:
`RECORDS-ROUTING-EVIDENCE-V3.md`, `EXECUTED — PASS`, 14/14, file `eb4f4448…c725b6`, `5 698` B, `185` lines.

## 2. Rate limit — 10/10 confirmed active, unchanged

The rule was **not** touched. Measured from outside, 2026-12-10, against `https://api.ultranetwork.cc/api/games/*`:

| Method | Sequence | Reading |
|---|---|---|
| `GET /api/games/status`, 12 in a burst | `200 200 200 200 429 429 429 429 429 429 429 429` | 4 accepted because earlier probes in the same window had already spent 5 of the 10 |
| `GET`, isolation retry | `200 200 200 200 200 200 200 200 200 429 429 429` | exactly 10 accepted, then refused |
| `POST /api/games/auth/challenge` (empty body), 12 in a burst | `400 400 400 429 …` | **POST counts in the same bucket**; `400` is the service refusing an empty body |
| Recovery after refusal | first `200` after ~10–12 s | consistent with a 10-second window |

State: **PASS — the rule is active, applies to GET and POST alike, and is unchanged.** The POST-only 60/60
proposal was not applied and is not referenced anywhere as pending.

**WARNING, accepted risk, not a defect of this phase:** ten requests per ten seconds is a ceiling an interactive
session can reach. A Developer Portal walkthrough spends several requests per step, so a real user can see `429`
inside a working minute. This is recorded, not changed, because the threshold is an owner decision.

## 3. LIVE verification

| Check | Result | Evidence |
|---|---|---|
| `https://ultranetwork.cc/games` | **PASS** | `200`, 21 747 B; rendered state verified in a browser: "NO GAMES ARE PUBLISHED YET — the catalog is connected and answering — it is simply empty" |
| `https://ultranetwork.cc/games/developers` | **PASS** | `200`, 20 172 B, contract/registration copy present |
| `https://ultranetwork.cc/docs/whitepaper` | **PASS** | `200`, 26 141 B |
| `GET /api/games/status` | **PASS** | `200 {"accepting":true,"date":"2026-12-10",…}`, both games `pays:false` |
| `GET /api/games/explore` | **PASS** | `200 {"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[],"success":true}` — the real state, not mock data |
| `GET /api/games/explore/1` | **PASS** | `404` — an id that names no published game |
| `GET /api/records/status` | **PASS** | `200`, records routing intact |
| `GET /api/appchain/overview` | **PASS** | `200`, AppChains 1/2/3 |
| CORS, approved origin `https://ultranetwork.cc` | **PASS** | `OPTIONS /api/games/auth/challenge` → `204`, `access-control-allow-origin: https://ultranetwork.cc` |
| CORS, `https://dashboard.ultranetwork.cc` | **PASS** | `403`, no ACAO — refused, as decided on 2026-12-09 |
| CORS, `https://evil.example` | **PASS** | `403`, no ACAO |
| No mock data presented as real | **PASS** | empty catalog renders an explicit empty state; `explore` returns `games:[]` |
| Service health | **PASS** | `ultranet-games` `active`/`running`, `NRestarts 0`, started `2026-12-09T19:42:28Z`; binary sha256 `a1525b54…b19364` |
| Proxy health | **PASS** | `caddy active`, `MainPID 1328682`, `NRestarts 0` (unchanged across the checks) |
| Payments / rewards / payouts off | **PASS** | `pays:false` for grid and chess; `entry_payments_enabled:false`, `rewards_enabled:false`; no payout, withdraw or transaction was issued |

## 4. Caps — refusal is the accepted behaviour

The existing result stands and was re-read: `STEP4B-STAGE3-RETRY4-EVIDENCE.md` §3, **27/27 requests, 0 failures**,
`A10` `NOT TESTED` by design. The over-cap rows are refusals with no complete body delivered.

One confirmation repeat today, issued on the host against Caddy itself (the same path Retry 4 used), `65 537` B
to `/api/games/events`, twice:

```
attempt 1: 413, 123 B body
attempt 2: 413, 123 B body
```

State: **PASS — accepted refusal.** Nothing was implemented, widened or "fixed". The record keeps the original
characterisation, including that the status varies between `413` and `502` run to run and that `A6`'s chunked
refusal names no layer.

## 5. Rollback — assets verified, procedure never executed on this release

What is present on the host today, read-only:

| Asset | Value |
|---|---|
| Live binary | `/opt/ultranet-games/ultranet-games`, `19 151 320` B, sha256 `a1525b5439873d87…b19364`, dated `Dec 9 17:45` |
| Rollback binary | `ultranet-games.bak-20261209T174228Z`, `19 117 336` B, dated `Dec 6 11:26` |
| Database backup | `/var/backups/ultranet-games/games-20261209T174228Z.db`, `516 096` B, mode `0600` |
| Backup restorability | opened from a copy in `/tmp`: **36 tables**, `integrity_check ok`, `wins 0`, `signed_events 0`, `balances 0`, `verifier_registry 0`, `platform_games 0` |
| Rollback script | `/root/p1-rollback.sh` (2 978 B) and the repository copy `deploy/games-gate2/rollback.sh` |
| Canonical Caddy copies | 11 files in `/root/gate2-backup`, nothing deleted |
| Procedure | `ROLLBACK.md` §1 full, §2 partial (route only), §3 kill switch, §4 binary upgrade, §5 stuck unit |

Two honest limits, both recorded rather than smoothed over:

**WARNING — the procedure has never been run against this release.** `P1-CLOSEOUT.md` says it plainly: "No
rollback log, because no rollback was executed. `ROLLBACK.md` and `rollback.sh` describe what it would do; neither
has been run against this release." The only rollback ever executed was the proxy file on `2026-12-03T12:48:02Z`
(`STEP4B-ROLLBACK-VERIFICATION.md`: 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT`, all three then closed in the
procedure). Closing this needs a rehearsal window, which is a production intervention and therefore an owner
decision, not something this record can assert.

**WARNING — the full-rollback source predates the current baseline.** `ROLLBACK.md` §1.3 makes
`/root/gate2-backup/Caddyfile.<timestamp>` the only restore source, and the canonical baseline there is
`Caddyfile.20261203T110339Z`, `3 214` B — the file *before* the games route and before the Records route. The
live file today is `eb4f4448…c725b6`, `5 698` B. Restoring the recorded canonical copy would therefore also
remove Records routing, which is more than a Games rollback should do. Closing this is one read-only copy of the
current file into `/root/gate2-backup/Caddyfile.pre-<stamp>` before any future change — a write, so it is listed
in §7 rather than performed.

## 6. Exit criteria

| Criterion | State |
|---|---|
| Binary installed and hashed on the host | met — `a1525b54…`, matches the build from `0501e20` |
| Unit loaded, enabled, no restart loop | met — `active`, `enabled`, `NRestarts 0` |
| Service answers on loopback and through the edge | met — `/api/games/status` `200` both paths |
| Routing in force | met — live file `eb4f4448…`, games and records both routed |
| CORS: approved origin allowed, others refused | met |
| Rate limiting | met as decided — 10/10 active on GET and POST |
| Caps refusal | met — accepted behaviour, 27/27 on record |
| Database integrity | met — `integrity_check ok`, 36 tables |
| Rollback documented and assets present | met |
| Rollback rehearsed on this release | **not met** — WARNING |
| Payments, rewards, payouts off | met |
