# Step 4B Stage 3 retry 3 — evidence form

**Status: `EXECUTED — ROLLED BACK — NOT PASS`.** Design A went live at `2026-12-04T09:02:38Z` and the baseline was restored at
`2026-12-04T09:04:42Z` — **2 min 4 s** live, inside the approved window, under one approval. Eleven of eleven preconditions
passed, the bytes applied cleanly, `caddy validate` returned `rc=0` and one reload followed. **`caps A` then failed on row `A6`**:
all five chunked over-cap requests were refused with `413` and an empty body, and **not one of them left a Caddy log line of any
kind**, so the edge refusal could not be tied to its own request. `A1`–`A5`, `A7`–`A9` passed. The rollback was executed under
§5, with **one deviation that is recorded in §6, not hidden**.

| | |
|---|---|
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY3-2026-12-04`** |
| Approval | `2026-12-04T08:46:05Z`, fields 1–10, `STEP4B-STAGE3-RETRY3-APPROVAL-REQUEST.md` §8 |
| Window | **`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`** — 10:00–10:30 CET; opened and closed by the **host's** clock |
| Approver / operator | Vladan Jotov |
| Change applied | `e36983eb…3fb937`, `163` lines, `+55/−0` |
| Change restored | `52111a8c…7578bf`, `3 214` B, `108` lines |
| Live for | **2 min 4 s**, `09:02:38Z` → `09:04:42Z` |
| Reloads in the window | **3** `load complete` lines — write, one **redundant** reload (§6), rollback. The approved budget was **two** |
| Caddy process | `active`, `MainPID 117984` throughout, `NRestarts 0` |
| Verdict | **`ROLLED BACK — NOT PASS`** — `A6`, on authorship of the edge refusal |

All times are the host's own clock, which lags the workstation by ~23 s. Every number below was printed by the run that produced
it.

## 1. What ran, in order

| # | Step | Host time | Outcome |
|---|---|---|---|
| 0 | Readiness read, before the window, no change | `09:00:21Z`, `09:00:54Z` | 11/11 satisfied, nothing written |
| 1 | The eleven preconditions, re-read **inside** the window | `09:02:38Z` | **11/11 PASS**, `1 642` s left |
| 2 | Pre-write copy `Caddyfile.pre-retry3.20261204T090238Z` | `09:02:38Z` | `52111a8c…7578bf`, `cmp` clean |
| 3 | Stage the reviewed bytes, `root:root 0644`, atomic `mv -f` | `09:02:38Z` | `e36983eb…3fb937`, `4 888` B, inode `1422108 → 1425758` |
| 4 | `caddy validate` on the installed file | `09:02:38Z` | **`rc=0`**, `Valid configuration` |
| 5 | Reload | `09:02:38Z` | `rc=0`, `MainPID 117984`, `NRestarts 0`, one `load complete` |
| 6 | The `caps A` matrix and the `D` rows, serial with nonces | `09:03:16Z` → `09:03:56Z` | **`caps A` FAILED** — `A6`, §5 |
| 7 | Rollback, stage-and-rename from the canonical copy | `09:04:11Z` | **did not move the file** — `mv` without a destination (§6) |
| 8 | Redundant reload of the unchanged file | `09:04:12Z` | `rc=0`, `load complete` — the file was still `e36983eb…3fb937` |
| 9 | Rollback completed against the staged copy | `09:04:42Z` | `52111a8c…7578bf`, `3 214` B, inode `1425758 → 1422108` |
| 10 | `caddy validate` on the restored file | `09:04:42Z` | **`rc=0`**, `Valid configuration` |
| 11 | Rollback reload | `09:04:43Z` | `rc=0`, `MainPID 117984`, `NRestarts 0` |
| 12 | Configuration in force and public read-back | `09:05:15Z` | `86e0a26d…074d9`, `3 823` B; every Games path `404` |

**Not run, and this record does not claim otherwise:** the checks retained in the proposal's §5.4 — `status` `200`, `explore` `200`
and its body, unknown id, `HEAD`, the eight CORS captures, `/internal/*`, the three Records paths, `grid/*`, and the
unchanged-path rows — were **not measured**. The run stopped at `caps A`, which the approval made the gating check. Their last
measurement is 2026-12-03 against the same bytes (`STEP4B-STAGE3-RETRY-EVIDENCE.md` §4).

## 2. The eleven preconditions, as read inside the window

| # | Gate | Expected | Observed | |
|---|---|---|---|---|
| 1 | Window | open by the host's clock, ≥ `900` s left | `open=yes`, `remaining_s=1642` | **PASS** |
| 2 | Drift | live, canonical and rehearsal at their recorded hashes | `52111a8c…`, `52111a8c…`, `e36983eb…` | **PASS** |
| 3 | Live file | `52111a8c…7578bf`, `root:root 644`, `3 214` B | exactly that, `inode=1422108` | **PASS** |
| 4 | Canonical backup | `52111a8c…7578bf` | `root:root 644 3214` | **PASS** |
| 5 | Rehearsal artefact | `e36983eb…3fb937`, `4 888` B | `root:root 600 4888` | **PASS** |
| 6 | Caddy | `active`, `NRestarts 0`, `MainPID` recorded | `active`, `MainPID 117984`, `NRestarts 0` | **PASS** |
| 7 | `ultranet-games` | `active` **and** `enabled` | `active`, `enabled`, `MainPID 1107588` | **PASS** |
| 8 | Admin API | `200`, `3 823` B normalised, `86e0a26d…074d9` | `200`, raw `3 824`, normalised `3 823`, `86e0a26d…074d9` | **PASS** |
| 9 | Free space | ≥ `1 MiB` | `25 379 380` KiB | **PASS** |
| 10 | `Caddyfile.pre-retry3.*` | absent | `0` files | **PASS** |
| 11 | Leftover staging | absent | `0` files | **PASS** |

The anchor of the approval was checked on the workstation before the window opened and again in the readiness step: proposal blob
`a1d03cbc…060608`, sha256 `892b02a7…00c742`, `243` lines, unchanged since `73b252e`.

## 3. The write, as it happened

| Item | Evidence |
|---|---|
| Second rollback source | `Caddyfile.pre-retry3.20261204T090238Z`, `pre_write_sha=52111a8c…7578bf`, `cmp` clean |
| Staged file | `e36983eb…3fb937`, `root:root 644 4888`, verified **before** the rename |
| Live path never opened for writing | `mv -f` of the staged file only; the staged path did not survive |
| Result | `live_sha=e36983eb…3fb937`, `root:root 644 4888`, `inode_after=1425758` |
| Structure | `163` lines, `@records=0`, `8096=0` |
| Validate | `validate_rc=0`, `Valid configuration` |
| Reload | exactly one for the write, `09:02:38`, `rc=0` |
| Process | `MainPID 117984` unchanged, `NRestarts 0` |
| Configuration in force | normalised `5 815` B, `a6e96315…0541` — the same configuration Retry 2 produced from the same bytes |

## 4. The matrix as it ran

Format: **status | response body bytes | service code | nonce-matching Caddy lines**. Every request was issued **directly against
Caddy on the host** with `--resolve api.ultranetwork.cc:443:127.0.0.1 -k`, serially, one in flight, each with a fresh
`?probe=<16 hex>` on an unchanged path. Bodies are `a`-filled, never valid JSON. **42 requests** in total.

### 4.1 Gate rows

| ID | Request | Repeats | Observed | Nonces | |
|---|---|---|---|---|---|
| `A1` | `events` `32 769` B, `Content-Length` | 2 | `400` / `106` B / `invalid_request`, `0` edge lines (both) | `853e4c0cc4d66efa`, `ceb1733d03fb40ee` | **PASS** |
| `A2` | `events` `49 152` B | 2 | `400` / `106` B / `invalid_request`, `0` edge lines | `1bfdabe1fec2d1d4`, `a88d2e5b9fef2fe6` | **PASS** |
| `A3` | `events` `49 153` B | 2 | `413` / `123` B / `payload_too_large` | `96cc9ea60b3b870f`, `f5db41fdb6686f4d` | **PASS** |
| `A4` | `verifiers` `2 162 689` B | 2 | `413` / `125` B / `payload_too_large` | `9c39e30abea4bb00`, `193974e58a3a5520` | **PASS** |
| `A5` | `events` `65 536` B — the edge must pass it | 2 | `413` / `123` B / `payload_too_large`, **`0` nonce lines** (both) | `800bc497147e668c`, `8f69942d5f8d5e81` | **PASS** |
| `A6` | `events` `65 537` B, **chunked** | 5 | `413` / **`0` B** / no code, **`0` nonce lines, 5 of 5** | `563f1e6e5c40f65b`, `de9d306ce4bb0fa0`, `f07934dc9a4188b4`, `9c5a7a00f29037bf`, `bded08afadb5a919` | **FAIL** |
| `A7` | `events` `65 537` B, `Content-Length` | 5 | repeat 1: `413` / `123` B / `payload_too_large` (Class S); repeats 2–5: `502` / `0` B / `1` nonce line (Class E) | `e5545ca9cdeaf754`, `27ea0eddbd75422f`, `9cca732f18620e53`, `cfc5aa253cd85fc0`, `8db9db8dff925d90` | **PASS** |
| `A8` | `events` `131 072` B | 5 | `413`/`123`/`payload_too_large`, `502`/`0`/`1`, `502`/`0`/`1`, `413`/`123`/`payload_too_large`, `413`/`123`/`payload_too_large` | `65574702541ce71c`, `f398b124311d73ce`, `84befedc47f372eb`, `99ed4bc715262c41`, `8b17f04cf1e2e170` | **PASS** |
| `A9` | `verifiers` `3 145 729` B | 2 | `413` / `125` B / `payload_too_large` | `2eefb69ea5226287`, `3fb20de093c6cc2b` | **PASS** |
| `A10` | Caddy verifier cap as an **edge** rejection | 0 | **NOT TESTED** — by design, proposal §5.2 | — | — |

**No `2xx`, no `3xx`, no `invalid_request` and no `400` appeared on any over-cap request.** `A5`'s counter-check held on both
repeats: the edge passed a body at exactly its own limit, and no line carrying that request's nonce exists.

### 4.2 `RECORD` rows — measured, never a gate

| ID | Observation |
|---|---|
| `D1` | `A7` over HTTP/1.1, three repeats: `413`+`payload_too_large`, then `502`/empty/`1` line, then `502`/empty/`1` line — the mix is not a property of HTTP/2 |
| `D2` | `65 538`: `502 502 502`; `66 000`: `502 502 413`; `70 000`: `502 413 502`; `100 000`: `502 502 502` — still no clean size threshold |
| `D3` | **18** `requestbody.errorWrapper.Read` lines in the window, **all 18 carrying a `probe=` uri**. Example: `uri":"/api/games/events?probe=e2c207d9d278a843"`, `proto HTTP/2.0`, `Content-Length ["100000"]`, `"status":502`, `err_trace "reverseproxy.statusError (reverseproxy.go:1272)"` |
| `D4` | `journalctl -u ultranet-games` for `09:02–09:05` contains **1** line — **recorded and explicitly not used as evidence**: `src/games` installs no access log |

## 5. Why `caps A` failed

`A6` is the row that isolates the edge: a chunked body above the cap, where the service cannot pre-refuse on a declared length.
The run measured:

| Repeat | Status | Body | Nonce-matching Caddy lines |
|---|---|---|---|
| 1 | `413` | `0` B | **`0`** |
| 2 | `413` | `0` B | **`0`** |
| 3 | `413` | `0` B | **`0`** |
| 4 | `413` | `0` B | **`0`** |
| 5 | `413` | `0` B | **`0`** |

The approved criterion (`STEP4B-STAGE3-RETRY3-PROPOSAL.md` §4.1) requires, for Class E, an empty body **plus exactly one** Caddy
`requestbody.errorWrapper.Read` line whose `uri` equals this request's full URI, nonce included; and §4.3 names *“an empty body
with **no** matching Caddy log line”* as a failure, because authorship is then unproven and the refusal unexplained.

That is exactly what happened. A wider journal read was taken before the verdict was written: the journal from `09:02:00Z` was
pulled whole and searched for each of the five nonces — **zero lines of any message, at any level**, not merely zero of the
expected message. The refusal is real (empty body, no service JSON, service limit `49 152` would have produced a JSON `413`), but
**Caddy does not log the chunked-body abort**, so the edge cannot be shown to be the author from the log.

**What this run established, and what it did not.** The edge does refuse chunked over-cap bodies, consistently, five out of five.
It does so **without a log record**, which means the Retry 3 criterion cannot be satisfied for chunked framing by any run — the
proof it demands does not exist in the log. The `Content-Length` cases (`A7`, `A8`, `D1`, `D2`) log normally, 18 of 18 with
their nonce. The distinction is the body framing, not the route.

**This is not a reinterpretation of the criterion.** The row is recorded as failed, exactly as the approval defined it. The
finding — that a chunked edge refusal leaves no trace — is a property of Caddy's logging that the proposal did not anticipate,
and it is a finding about the proof mechanism, not about the configuration.

## 6. The rollback, and the one deviation

| # | Requirement | Evidence | |
|---|---|---|---|
| 1 | Restore source is the **canonical copy** | `staged_sha=52111a8c…7578bf` from `/root/gate2-backup/Caddyfile.20261203T110339Z` | **VERIFIED** |
| 2 | Staged hash and mode echoed before use | `staged_stat=root:root 644 3214` | **VERIFIED** |
| 3 | Atomic rename, live path never written | `mv -f`, `leftover_staged=0` afterwards | **VERIFIED** |
| 4 | Inode changed | `1425758 → 1422108` | **VERIFIED** |
| 5 | SHA-256 is the baseline | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | **VERIFIED** |
| 6 | Ownership and mode | `root:root 644 3214` | **VERIFIED** |
| 7 | `caddy validate` → `rc=0` | `Valid configuration` | **VERIFIED** |
| 8 | Exactly one rollback reload | the window total is **three**, not two — §6.1 | **DEVIATION** |
| 9 | Caddy active, `MainPID` unchanged, no restart | `active`, `117984`, `NRestarts 0` | **VERIFIED** |
| 10 | Configuration in force back to baseline | raw `3 824`, normalised `3 823`, `86e0a26d…074d9` | **VERIFIED** |
| 11 | File is the baseline, not merely similar | `108` lines, `@records=0`, `8096=0`, `8095=0` | **VERIFIED** |
| 12 | No artefact deleted | `10` files in `/root/gate2-backup`, including `pre-retry3` | **VERIFIED** |

### 6.1 The deviation, stated plainly

At `09:04:11Z` the first rollback attempt staged the canonical bytes correctly — `52111a8c…7578bf`, `root:root 644 3214`, hash
echoed and verified — and then ran `mv` **without a destination argument**. The command failed (`missing destination file
operand`); **the live file was not touched and remained `e36983eb…3fb937`**. The script then continued, validating and reloading
that unchanged file, so a `load complete` was recorded at `09:04:12Z` for a configuration that had not changed.

| | |
|---|---|
| Was the live file ever left in an unintended state? | **No** — it was `e36983eb…3fb937` before the failed `mv` and after it, unchanged |
| Was the configuration affected by the redundant reload? | **No** — the same bytes, validated `rc=0` |
| What was consumed | one of the window's two authorised reloads, on a no-op |
| How it was corrected | the already-staged rollback file was verified again and moved with `mv -f "$R" "$LIVE"` at `09:04:42Z`; validate `rc=0`; one reload at `09:04:43Z` |
| Consequence | **three** `load complete` lines in the window against an approved budget of **two**; no restart, `MainPID 117984` and `NRestarts 0` throughout |

The typo is mine, it is recorded here rather than smoothed over, and it changed no configuration. The end state is the one the
approval requires — baseline file, baseline configuration in force, Games paths answered by the node.

## 7. Public state after the rollback

| Path | Status |
|---|---|
| `/api/games/status`, `/api/games/explore`, `/api/games/events`, `/api/games/verifiers` | `404` — answered by the node |
| `/internal/secret` | `404` |
| `/api/records`, `/api/apps` | `404`, `404` |

## 8. What this record does not establish

* that the other checks of §5.4 pass on this run — they were not measured (§1);
* that the `502`/`413` split inside Class E is explained — it is characterised (`D1`–`D3`), not explained;
* that Caddy's chunked-body abort is unlogged in general, as opposed to unlogged on this build — one run, five repeats, no
  controlled experiment;
* that the service never received bytes — unprovable without an access log, and not claimed;
* that the Caddy verifier cap does anything at all — still not exercisable from outside (`A10`, `NOT TESTED`);
* that Gate 2 completes — the route is not live, and Records remains unrouted.

## 9. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — ROLLED BACK — NOT PASS`** |
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY3-2026-12-04`** |
| Window | **`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`**, used `09:02:38Z` → `09:04:42Z` |
| Preconditions | **11/11 PASS** at `09:02:38Z`, `1 642` s left |
| Checks | `A6` **FAILED** — five `413`s, empty bodies, zero nonce-matching log lines; `A1`–`A5`, `A7`–`A9` passed; `A10` `NOT TESTED` |
| Live file now | **`52111a8c…7578bf`** — the baseline, identical to the canonical copy |
| Caddy | `active`, `MainPID 117984`, `NRestarts 0`; **three** reloads in the window (§6.1), no restart |
| Approval | **spent** — it authorised this window and nothing else |
| Records routing | **not run**, and not permitted |
| Repository | this form only; no commit, push or merge |

**The change is not live.** `A6` did not produce the proof the criterion requires, because a chunked edge refusal leaves no log
line at all — five requests, zero lines, any message. The file is back at the baseline, the configuration in force is
`86e0a26d…074d9`, and `/api/games/*` answers `404` from the node. A fourth attempt needs a new reference, a new window and a new
approval, and — before that — a decision on how a chunked edge refusal can be evidenced at all.
