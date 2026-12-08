# Step 4B Stage 3 retry 4 — evidence form

**Status: `EXECUTED — PASS`.** The reviewed Design A bytes went live at `2026-12-04T10:03:14Z` and **remain live**. All eleven
preconditions passed with `1 606` s left in the window, `caddy validate` returned `rc=0`, **one** reload followed, and the
`caps A` matrix passed every row — `27` requests, `0` failures. `A6`, the row that failed Retry 3, passed five times out of five
as **`Class U`**: refused, layer not identified, which is exactly what this criterion allows. The change was not rolled back
because nothing required it; **one** of the window's two authorised reloads was used.

| | |
|---|---|
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04`** |
| Approval | fields 1–10 of `STEP4B-STAGE3-RETRY4-APPROVAL-REQUEST.md` §8, field 10 granted `2026-12-04` |
| Window | **`[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)`** — opened by the **host's** clock at `10:03:14Z` with `1 606` s left |
| Approver / operator | Vladan Jotov |
| Change applied | `e36983eb…3fb937`, `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Live since | **`10:03:14Z`**, and still live |
| Reloads in the window | **1** of the **2** authorised — the write; none for a rollback |
| Caddy process | `active`, `MainPID 117984` unchanged, `NRestarts 0` |
| Verdict | **`PASS`** — `27/27` matrix rows, `A10` `NOT TESTED` by design |

All times are the host's own clock. The workstation ran ~23 s ahead throughout, as recorded in every earlier attempt.

## 1. What ran, in order

| # | Step | Host time | Outcome |
|---|---|---|---|
| 1 | The eleven preconditions, read **inside** the window | `10:03:14Z` | **11/11 PASS**, `1 606` s left |
| 2 | Pre-write copy `Caddyfile.pre-retry4.20261204T100314Z` | `10:03:14Z` | `52111a8c…7578bf`, `cmp` clean — field 8 |
| 3 | Stage the reviewed bytes, `root:root 0644`, atomic `mv -f` **with both operands** | `10:03:14Z` | `e36983eb…3fb937`, `4 888` B, inode `1422108 → 1425758` — field 6 |
| 4 | `caddy validate` on the installed file | `10:03:14Z` | **`rc=0`**, `Valid configuration` |
| 5 | **One** reload | `10:03:14Z` | `rc=0`, `MainPID 117984`, `NRestarts 0`, one `load complete` |
| 6 | The `caps A` matrix, serial, nonce per request | `10:03:49Z` → `10:04:00Z` | **27/27**, `0` failures — §3 |
| 7 | The retained checks of §5.4 | `10:04:25Z` → `10:05:02Z` | all match — §4 |
| 8 | Diff accounting against the canonical baseline | `10:05:12Z` | **1 hunk, `+55/−0`**, `108 → 163` lines |

**No rollback ran.** The post-rename assertion of §8.2 held on the first attempt: `mv -f` named both operands, the installed hash
was asserted before `validate`, and the reload was issued only after `rc=0` and that assertion.

## 2. The eleven preconditions, as read inside the window

| # | Gate | Observed | |
|---|---|---|---|
| 1 | Window | `open=yes`, `remaining_s=1606` | **PASS** |
| 2 | Drift | live `52111a8c…`, canon `52111a8c…`, rehearsal `e36983eb…` | **PASS** |
| 3 | Live file | `root:root 644 3214`, `inode=1422108` | **PASS** |
| 4 | Canonical backup | `root:root 644 3214` | **PASS** |
| 5 | Rehearsal | `root:root 600 4888` | **PASS** |
| 6 | Caddy | `active`, `MainPID 117984`, `NRestarts 0` | **PASS** |
| 7 | `ultranet-games` | `active`, `enabled`, `MainPID 1107588` | **PASS** |
| 8 | Admin API | `200`, normalised `3 823`, `86e0a26d…074d9` | **PASS** |
| 9 | Free space | `25 378 896` KiB | **PASS** |
| 10 | `Caddyfile.pre-retry4.*` | absent before the copy | **PASS** |
| 11 | Leftover staging | `0` files | **PASS** |

## 3. The matrix as it ran

Issued directly against Caddy (`--resolve api.ultranetwork.cc:443:127.0.0.1 -k`), serial, one in flight, a fresh
`?probe=<16 hex>` per request. `lines` = nonce-matching error-log lines.

| ID | Request | Repeats | Observed | Nonces | Class |
|---|---|---|---|---|---|
| `A1` | `events` `32 769` B, `Content-Length` | 2 | `400` / `106` B / `invalid_request` | `c5ae064e8a8e15b2`, `31dd6e3c066bc2e5` | **PASS** |
| `A2` | `events` `49 152` B | 2 | `400` / `106` B / `invalid_request` | `be565b511398d1d7`, `ceefd62aafb8ac21` | **PASS** |
| `A3` | `events` `49 153` B | 2 | `413` / `123` B / `payload_too_large` | `4f22ce74c3516d52`, `8decf0163ed109c2` | **PASS** |
| `A4` | `verifiers` `2 162 689` B | 2 | `413` / `125` B / `payload_too_large` | `154e16abef8ea9ee`, `ff786d5be02de51e` | **PASS** |
| `A5` | `events` `65 536` B | 2 | `413` / `123` B / `payload_too_large`, **`0` lines** | `eca8d2514f42b26a`, `e4aced45a9fdd6cb` | **PASS** |
| `A6` | `events` `65 537` B, **chunked, HTTP/1.1** | 5 | `413` / **`0` B** / no code, **`0` lines** ×5 | `fb1de6bfd8e95d35`, `dbbce64a9146c9f7`, `e31cd93bde9e2ee0`, `bc8d3af023b3beae`, `08fca5a4e10992e7` | **`U` ×5** |
| `A7` | `events` `65 537` B, `Content-Length` | 5 | 2 × `413`+`payload_too_large` (`S`), 3 × `502`/`0` B/`1` line (`E`) | `e19b596f290bc261` S, `5d705d2727f6bfb9` E, `6c3b87705fffa7e9` S, `b928553a4ac757d2` E, `19a62bc4804652dd` E | **PASS** |
| `A8` | `events` `131 072` B | 5 | 3 × `502`/`0` B/`1` line (`E`), 2 × `413`+`payload_too_large` (`S`) | `e98e8c24727e16d3` E, `45123805763b4e5e` E, `a21a213597cacba2` E, `9db71f929764fe09` S, `58e0b92a77361ac7` S | **PASS** |
| `A9` | `verifiers` `3 145 729` B | 2 | `413` / `125` B / `payload_too_large` | `040931b8f898b26d`, `19ff5037bddfc0a7` | **PASS** |
| `A10` | Caddy verifier cap as an **edge** rejection | 0 | **NOT TESTED** — by design | — | — |

**Total 27 requests, 0 failures.** No `2xx`/`3xx` on an over-cap request, no `invalid_request` or `400` on one, no undocumented
status, no undocumented body, no ambiguous correlation.

### 3.1 One deliberate protocol choice, recorded

`A6` was issued over **HTTP/1.1** (`--http1.1`), because **HTTP/2 has no chunked transfer coding** — over h2 curl sends a
`Content-Length` and the row would silently stop being a chunked test. The local experiment measured exactly that substitution
(`STEP4B-STAGE3-U3-RESULTS.md` §4.3 and the earlier run's `O5`). Every other row ran over the default (HTTP/2), as in Retry 3.

### 3.2 `A6` is `Class U`, and that is the outcome this criterion was written for

Five chunked requests of `65 537` bytes answered `413` with a zero-byte body and **no** log line. Retry 3 failed on precisely
this shape, because its criterion demanded a nonce-matching line; Retry 4's criterion records it as `refused; layer not
identified`. **The row passes without naming a layer, and the record does not name one.**

## 4. `RECORD` rows and the retained checks

| Row | Observation |
|---|---|
| `D3` | **6** `requestbody.errorWrapper.Read` lines in the window, each carrying its nonce, each `proto HTTP/2.0`, each `status 502` — one per `E` repeat of `A7`/`A8`, none for any `A6` nonce |
| `D4` | `journalctl -u ultranet-games` for the window contains **1** line — recorded, and explicitly **not** used as evidence |
| `D5` | per-`A6`-nonce journal line count: **`0`** for all five, and `0` for both `A5` nonces — the counter-check held |

| Check | Result | Expected |
|---|---|---|
| `GET /api/games/status` | `200`, `{"accepting":true,"date":"2026-12-04",…}` | `200` |
| `GET /api/games/explore` | `200`, `{"economics":{…},"games":[],"success":true}` | `200` with `success`, `games:[]`, `economics` |
| `GET /api/games/explore/no-such-game` | `404` | `404` |
| `HEAD /api/games/explore` | `404` | `404` |
| `GET` / `POST /internal/secret` | `404` / `404` | `404` |
| `/api/games/g`, `/api/games/registry/x` | `404`, `404` — node | answered by the node |
| `/api/records`, `/api/apps` | `404`, `404` | answered by the node |
| `/api/validate`, `/` | `200`, `200` | unchanged |
| approved origin `https://dashboard.ultranetwork.cc` | `200`, `access-control-allow-origin` echoed, `vary: Origin` | echoed, `vary: Origin` |
| `OPTIONS` preflight, approved origin | `204`, `allow-methods: GET, OPTIONS`, `allow-headers: Accept` | `204` with those values |
| `OPTIONS` preflight, unapproved origin | `403`, **no** `access-control-allow-origin` | granted nothing |
| live file | `e36983eb…3fb937`, `root:root 644 4888`, `163` lines, `@records=0`, `8096=0` | the approved artefact |
| diff vs canonical baseline | **1 hunk, `+55/−0`**, `108 → 163` lines | `+55/−0` |

**One measurement was wrong before it was right, and it is recorded rather than hidden.** The first CORS attempt used
`https://ultranetwork.cc` as the origin; it returned `403` on preflight and no `access-control-allow-origin` on the `GET`. That
was **my** mistake, not the route's: the approved origin, taken from `validate.mjs`, is `https://dashboard.ultranetwork.cc`, and
the Games service owns that decision (`GAMES_CORS_ORIGINS`). Re-run with the approved origin, every CORS check matched. The wrong
origin was never a failing check — it was an unapproved one, which is what it should have been.

## 5. Artefacts

| Item | Value |
|---|---|
| Pre-write copy (field 8) | `/root/gate2-backup/Caddyfile.pre-retry4.20261204T100314Z`, `52111a8c…7578bf`, `root:root 644 3214`, `cmp` clean |
| Canonical baseline | `/root/gate2-backup/Caddyfile.20261203T110339Z`, unchanged |
| Rehearsal source | `/root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z`, `e36983eb…3fb937`, `4 888` B |
| Directory | **11** files in `/root/gate2-backup` — nothing deleted |
| Staging leftovers | `0` |
| Configuration in force | normalised `5 815` B, `a6e96315…0541` |

## 6. What this record does not establish

* that `A6` would behave the same over HTTP/2 — **the framing does not exist there**, which is why the row ran over HTTP/1.1;
* that Caddy authored the `A6` refusal — `Class U` names no layer, and the local experiment showed an empty `413` can also follow
  an upstream that refused first (`STEP4B-STAGE3-U3-RESULTS.md` §4, `C11h`);
* that the `502`/`413` split inside `Class E` is explained — characterised, not explained;
* that the Caddy verifier cap does anything — `A10` remains `NOT TESTED`;
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Cloudflare behaves like the origin — every row was measured directly against Caddy;
* that Records routing works — it is unrouted and outside this change.

## 7. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — PASS`** |
| Reference | `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04` |
| Window | `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)`, used `10:03:14Z` → `10:05:12Z` |
| Preconditions | **11/11 PASS** |
| Matrix | **27/27**, `0` failures; `A6` `U` ×5; `A10` `NOT TESTED` |
| Retained checks | all match §5.4 |
| Live file | **`e36983eb…3fb937`** — live, `163` lines, `@records=0`, `8096=0` |
| Caddy | `active`, `MainPID 117984`, `NRestarts 0`; **1** reload of 2, no restart |
| Rollback | **not required, not run** |
| Records routing | **untouched** — `PROPOSED — NOT APPROVED` |
| Repository | this form only; no commit, push or merge |

**The change is live and the gate row moved on recorded answers, not on expectation.** `/api/games/*` is served by the Games
service; Records remains unrouted; the `A6` refusal is recorded as refused with no layer named.
