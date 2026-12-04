# Step 4B Stage 3 retry 2 — evidence form

**Status: `EXECUTED — ROLLED BACK — NOT PASS`.** Design A went live at `2026-12-04T08:30:25Z` and was restored to the
baseline at `2026-12-04T08:32:11Z` — **1 min 46 s** live, inside the approved window, under one approval. Eleven of eleven
preconditions passed, the bytes applied cleanly, `caddy validate` returned `rc=0` and one reload followed. **`caps A` then
failed the criterion this run was approved under**, because three of its four rows returned a `413` carrying the service's
own `payload_too_large` JSON where the approved criterion required an empty body and no service-authored JSON. The rollback
was executed under §5 and verified.

| | |
|---|---|
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04`** |
| Approval | `2026-12-04T08:12:45Z`, fields 1–10, `STEP4B-STAGE3-RETRY2-APPROVAL-REQUEST.md` §8 |
| Window | **`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`** — 09:30–10:00 CET; opened and closed by the **host's** clock |
| Approver / operator | Vladan Jotov |
| Change applied | `e36983eb…3fb937`, `163` lines, `+55/−0` |
| Change restored | `52111a8c…7578bf`, `3 214` B, `108` lines |
| Live for | **1 min 46 s**, `08:30:25Z` → `08:32:11Z` |
| Reloads in the window | **2** — one for the write (`08:30:25`), one for the rollback (`08:32:11`); neither a restart |
| Caddy process | `active`, `MainPID 117984` throughout, `NRestarts 0` |
| Verdict | **`ROLLED BACK — NOT PASS`** |

All times are the host's own clock, which lags the workstation by ~23 s. Every number below was printed by the run that
produced it.

## 1. What ran, in order

| # | Step | Host time | Outcome |
|---|---|---|---|
| 0 | Read-only precondition read, before the window, so a bad state would cost nothing | `08:18:27Z` | ten of eleven satisfied; gate 1 not yet due |
| 1 | The eleven preconditions, re-read **inside** the window | `08:30:25Z` | **11/11 PASS**, `1 775` s left |
| 2 | Pre-write copy `Caddyfile.pre-retry2.20261204T083025Z` | `08:30:25Z` | `52111a8c…7578bf`, `cmp` clean |
| 3 | Stage the reviewed bytes, `root:root 0644`, atomic `mv -f` | `08:30:25Z` | `e36983eb…3fb937`, `4 888` B, inode `1422108 → 1425758` |
| 4 | `caddy validate` on the installed file | `08:30:25Z` | **`rc=0`**, `Valid configuration` |
| 5 | Reload | `08:30:25Z` | `rc=0`, `MainPID 117984`, `NRestarts 0`, one `load complete` |
| 6 | The `caps A` matrix and the `D` rows | `08:31:28Z` | **`caps A` FAILED** — §4, §5 |
| 7 | Rollback, stage-and-rename from the canonical copy | `08:32:11Z` | `52111a8c…7578bf`, `3 214` B, inode `1425758 → 1422108` |
| 8 | `caddy validate` on the restored file | `08:32:11Z` | **`rc=0`**, `Valid configuration` |
| 9 | Rollback reload | `08:32:11Z` | `rc=0`, `MainPID 117984`, `NRestarts 0` |
| 10 | Public read-back | `08:33:03Z` | Games paths answered by the node again |

**Not run, and this record does not claim otherwise:** the other eleven verification checks of the retry's set — `status`
`200`, `explore` `200` and its body, unknown id, `HEAD`, the eight CORS captures, `/internal/*`, the three Records paths,
`grid/*`, and the unchanged-path rows — were **not measured** in this run. The run stopped at `caps A`, which the approval
made the gating check, and the rollback followed immediately. Those checks passed on 2026-12-03 against the same bytes
(`STEP4B-STAGE3-RETRY-EVIDENCE.md` §4); that is their last measurement, not this run's.

## 2. The eleven preconditions, as read inside the window

| # | Gate | Expected | Observed | |
|---|---|---|---|---|
| 1 | Window | open by the host's clock, ≥ `900` s left | `open=yes`, `remaining_s=1775` | **PASS** |
| 2 | Drift | live, canonical and rehearsal at their recorded hashes | `52111a8c…`, `52111a8c…`, `e36983eb…` | **PASS** |
| 3 | Live file | `52111a8c…7578bf`, `root:root 644`, `3 214` B | exactly that, `inode=1422108` | **PASS** |
| 4 | Canonical backup | `52111a8c…7578bf` | `root:root 644 3214` | **PASS** |
| 5 | Rehearsal artefact | `e36983eb…3fb937`, `4 888` B | `root:root 600 4888` | **PASS** |
| 6 | Caddy | `active`, `NRestarts 0`, `MainPID` recorded | `active`, `MainPID 117984`, `NRestarts 0` | **PASS** |
| 7 | `ultranet-games` | `active` **and** `enabled` | `active`, `enabled`, `MainPID 1107588`, `NRestarts 0` | **PASS** |
| 8 | Admin API | `200`, `3 823` B normalised, `86e0a26d…074d9` | `200`, raw `3 824`, normalised `3 823`, `86e0a26d…074d9` | **PASS** |
| 9 | Free space | ≥ `1 MiB` | `25 379 696` KiB | **PASS** |
| 10 | Pre-write copy absent | absent | `0` files | **PASS** |
| 11 | Leftover staging absent | absent | `0` files | **PASS** |

One measurement in this run was wrong before it was right, and it is recorded rather than hidden: gate 8 was first read
through a shell command substitution, which strips the trailing newline and then dropped one more byte, producing
`3 822` B / `2c695589…`. Re-measured from a file, the admin body is `3 824` B raw with a final `\n`, `3 823` B normalised,
`86e0a26d…074d9` — the baseline. There was no configuration drift.

`ultranet-games` reported `MainPID 1107588`, not the `1066538` recorded on 2026-12-03: the service has been cleanly
restarted since (an enable-time or deploy-time start, `NRestarts 0`). Gate 7 does not pin the PID, so this is a recorded
change, not a failure.

## 3. The write, as it happened

| Item | Evidence |
|---|---|
| Second rollback source | `Caddyfile.pre-retry2.20261204T083025Z`, `pre_write_sha=52111a8c…7578bf`, `cmp` clean |
| Staged file | `e36983eb…3fb937`, `root:root 644 4888`, verified **before** the rename |
| Live path never opened for writing | `mv -f` of the staged file only; the staged path did not survive |
| Result | `live_sha=e36983eb…3fb937`, `root:root 644 4888`, `inode_after=1425758` |
| Structure | `163` lines, `@records=0`, `8096=0` |
| `+55/−0` | `diff -u` reports `added=56 removed=1`, one hunk — the two extra lines are the `+++`/`---` headers |
| Validate | `validate_rc=0`, `Valid configuration` |
| Reload | exactly one, `08:30:25`, `rc=0`; journal shows a single `load complete` |
| Process | `MainPID 117984` unchanged, `NRestarts 0` |
| Configuration in force | raw `5 816` B, normalised `5 815` B, `a6e96315…0541` |

## 4. The matrix as it ran

Format: **status | response body bytes | service code**. Every request was issued **directly against Caddy on the host**
with `--resolve api.ultranetwork.cc:443:127.0.0.1 -k`, so Cloudflare is not in the path. Bodies are `a`-filled, not JSON.

### 4.1 `ASSERT` rows — a single expected answer

| ID | Request | Limit under test | Expected | Observed | |
|---|---|---|---|---|---|
| `S1` | `POST /api/games/events`, `49 152` B, `Content-Length` | service `MAX_EVENT_BODY_BYTES` (`49 152`) | `400` + `invalid_request` | `400`, `106` B, `invalid_request` | **PASS** |
| `S2` | `POST /api/games/events`, `49 153` B, `Content-Length` | same, one byte over | `413` + `payload_too_large` | `413`, `123` B, `payload_too_large` | **PASS** |
| `S3` | `POST /api/games/verifiers`, `2 162 689` B, `Content-Length` | service `MAX_VERIFIER_SUBMIT_BODY_BYTES` (`2 162 688`) | `413` + `payload_too_large` | `413`, `125` B, `payload_too_large` | **PASS** |
| `S4` | `POST /api/games/events`, `65 536` B, `Content-Length` | exactly the edge cap — Caddy must pass it | `413` + `payload_too_large` (the **service** refuses) | `413`, `123` B, `payload_too_large` | **PASS** |
| `E5a` | `POST /api/games/events`, `32 769` B | edge cap must not swallow bodies the service parses | `400` + `invalid_request` | `400`, `106` B, `invalid_request` | **PASS** |
| `E5b` | `POST /api/games/events`, `49 152` B | as above, at the service limit | `400` + `invalid_request` | `400`, `106` B, `invalid_request` | **PASS** |

`S4` is the row that proves the ordering: `65 536` is exactly Caddy's `max_size`, so the edge passes it, and the `413` is
the service's own answer because `65 536 > 49 152`. The body is JSON, and that is correct for this row.

### 4.2 `REFUSAL` rows — five repeats each, as the criterion required

| ID | Request | Repeat 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| `E1` | `POST /api/games/events`, `65 537` B, `Content-Length` | `502` / `0` B / no body | `502` / `0` / no body | `502` / `0` / no body | `413` / `123` B / `payload_too_large` | `413` / `123` B / `payload_too_large` |
| `E2` | `POST /api/games/events`, `131 072` B, `Content-Length` | `413` / `123` B / `payload_too_large` | `413` / `123` B / `payload_too_large` | `502` / `0` / no body | `502` / `0` / no body | `502` / `0` / no body |
| `E3` | `POST /api/games/events`, `65 537` B, `chunked` | `413` / `0` / no body | `413` / `0` / no body | `413` / `0` / no body | `413` / `0` / no body | `413` / `0` / no body |
| `E4` | `POST /api/games/verifiers`, `3 145 729` B, `Content-Length` | `413` / `125` B / `payload_too_large` | same | same | same | same |

### 4.3 `RECORD` rows — measured, never a gate

| ID | Observation |
|---|---|
| `D1` | `E1` repeated over HTTP/1.1: `502 413 502` — the mix is not a property of HTTP/2 |
| `D2` | `65 538` B: `502 502 502`; `66 000` B: `413 502 502`; `70 000` B: `413 502 502`; `100 000` B: `413 502 502` — no clean size threshold |
| `D3` | **17** Caddy `requestbody` error lines in the window; each of the form `readfrom tcp 127.0.0.1:…→127.0.0.1:8095: {id=…} requestbody.errorWrapper.Read (requestbody.go:63): HTTP 413: http: request body too large`, `proto` `HTTP/2.0`, `uri` `/api/games/events` |
| `D4` | `journalctl -u ultranet-games` since `08:30:00` contains **0** lines — **recorded and explicitly not used as evidence**: `src/games` installs no access log (no `.wrap(`, and the only request-path line is `api.rs:549` for an internal failure), so a zero-line journal is consistent with any traffic, including traffic that was served |

## 5. Why `caps A` failed

The approved criterion is `STEP4B-STAGE3-RETRY2-APPROVAL-REQUEST.md` §3, and it has two halves:

* the criterion row: *status ∈ `{413, 502}`, **empty response body**, **no service-authored JSON**, not `2xx`/`3xx`*;
* the fail list, which explicitly includes *“a response body with a `"code"` field”* and *“a `413` or `502` carrying a
  service body”*.

Measured against that:

| Row | Observed | Against the criterion |
|---|---|---|
| `E1` | 3 refusals empty, **2 refusals carrying `payload_too_large`** | **FAIL** — service JSON on 2 of 5 |
| `E2` | 3 refusals empty, **2 refusals carrying `payload_too_large`** | **FAIL** — service JSON on 2 of 5 |
| `E3` | `413`, empty body, all five | **PASS** |
| `E4` | **`413` carrying `payload_too_large`, all five** | **FAIL** — service JSON on 5 of 5 |

No `2xx` or `3xx` occurred, no `invalid_request` occurred on an over-cap request, and no `400` occurred on one. The failing
element is the **body shape**, exactly and only.

**This is not a claim that the old criterion passed, and it is not a claim that `413` and `502` are the same result.** They
are different results and both appeared; the record keeps them apart.

## 6. Why the bodies differ — established facts, then explanation, then hypothesis

**Established, and each point is measured or read from the source:**

1. The Games service refuses a body whose **declared** `Content-Length` exceeds its own limit, **before reading it**
   (`src/games/api.rs:118–125`), and answers `413` with `{"code":"payload_too_large"}` (`service.rs:235`, `:270–272`).
2. The service limits are lower than the edge caps on both routes: `49 152` vs `65 536` for the Games routes, and
   `2 162 688` vs `3 145 728` for verifier submit (`api.rs:60`, `:688`, `:93–94`).
3. Every over-cap request that produced a body carried **exactly** `payload_too_large`, never `invalid_request`.
4. Caddy's own refusals are accompanied by a `requestbody.errorWrapper.Read … HTTP 413: http: request body too large`
   line, and 17 such lines exist for this window.

**Explanation, which the facts support but do not prove:** two components can refuse the same request, and which one
answers first depends on timing. When Caddy's cap aborts while it is streaming to `127.0.0.1:8095` the failure surfaces as
`502` with an empty body; when the service answers first — which it always can, because it decides on the declared length —
the client receives the service's `413` JSON and Caddy relays it, aborting its own upstream write behind the response. That
is consistent with `E4` being 5/5 service answers (the verifier edge cap is *above* the service limit, so it is never
reached) and with `E1`/`E2` mixing both.

**Hypothesis, explicitly not established:** the precise ordering rule that decides which layer answers on the Games route
above `65 536`. `D1`, `D2` and `D3` characterise it but do not explain it, and no controlled experiment — for example
against a stub upstream — was run. The cause is labelled a hypothesis wherever it is repeated.

## 7. The rollback, against §5

| # | Requirement | Evidence | |
|---|---|---|---|
| 1 | Restore source is the **canonical copy** | `staged_sha=52111a8c…7578bf` from `/root/gate2-backup/Caddyfile.20261203T110339Z` | **VERIFIED** |
| 2 | Staged hash and mode echoed before use | `staged_stat=root:root 644 3214` | **VERIFIED** |
| 3 | Atomic rename, live path never written | `mv -f`; `leftover_staged=0` afterwards | **VERIFIED** |
| 4 | Inode changed | `1425758 → 1422108` | **VERIFIED** |
| 5 | SHA-256 is the baseline | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | **VERIFIED** |
| 6 | Ownership and mode | `root:root 644 3214` | **VERIFIED** |
| 7 | `caddy validate` → `rc=0` | `Valid configuration` | **VERIFIED** |
| 8 | Exactly one rollback reload | `rc=0` at `08:32:11`; window total **2** | **VERIFIED** |
| 9 | Caddy active, `MainPID` unchanged, no restart | `active`, `117984`, `NRestarts 0` | **VERIFIED** |
| 10 | Configuration in force back to baseline | raw `3 824`, normalised `3 823`, `86e0a26d…074d9` | **VERIFIED** |
| 11 | File is the baseline, not merely similar | `108` lines, `@records=0`, `8096=0`, `8095=0` | **VERIFIED** |
| 12 | No artefact deleted | `9` files in `/root/gate2-backup`, including `pre-retry2` | **VERIFIED** |

## 8. Public state after the rollback

Measured from the workstation at `08:33:03Z`. Every Games path is answered by the node again, carrying the node's own
`access-control-allow-credentials` header, which is what the baseline does:

| Path | Status | Node header |
|---|---|---|
| `/api/games/status`, `/explore`, `/events`, `/grid/day`, `/verifiers`, `/g` | `404` | present on each |
| `OPTIONS /api/games/explore` with an approved origin | `200` | the node's answer, not the Games layer's `204` |
| `/internal/secret` | `404` | — |
| `/api/records`, `/api/apps` | `404`, `404` | — |
| `/api/validate`, `/` | `200`, `200` | — |

## 9. What this record does not establish

* that the other eleven checks pass **on this run** — they were not measured here (§1); their last measurement is
  2026-12-03;
* that the service never received a complete over-cap body — the journal cannot show that (§4.3 `D4`), and the claim rests
  on what the responses prove: no `2xx`, no `invalid_request`, and `payload_too_large` only, which the service emits before
  parsing;
* the ordering rule behind the `502`/`413` mix (§6, hypothesis);
* that the Caddy verifier cap (`3 145 728`) can be exercised from outside at all — measured five times, the service answered
  first every time, because its limit is the lower one.

## 10. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — ROLLED BACK — NOT PASS`** |
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04`** |
| Window | **`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`**, used `08:30:25Z` → `08:32:11Z` |
| Preconditions | **11/11 PASS** |
| Checks | `caps A` **FAILED** on body shape (`E1`, `E2`, `E4`); `E3` and all `ASSERT` rows passed |
| Live file now | **`52111a8c…7578bf`** — the baseline, identical to the canonical copy |
| Caddy | `active`, `MainPID 117984`, `NRestarts 0`; two reloads in the window, no restart |
| Approval | **spent** — it authorised this window and nothing else |
| Records routing | **not run**, and not permitted |
| Repository | this form only; no commit, push or merge |

**The change is not live. `caps A` did not pass the criterion it was approved under, the file is back at the baseline, and
the next attempt needs a new reference, a new window, a new approval and a criterion that distinguishes which layer refused
rather than assuming one body shape fits both.**
