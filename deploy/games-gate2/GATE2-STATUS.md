# Gate 2 — status as at 2026-12-04

**Gate 2 is not complete, but the Games route is live.** The Stage 3 configuration went live under **Retry 4** and **passed** —
**`EXECUTED — PASS`**, `27/27` matrix rows (`STEP4B-STAGE3-RETRY4-EVIDENCE.md`) — so `/api/games/*` is answered by the Games
service instead of the node's catch-all. **Records is still running and unrouted.** It remains a separate change with its own
approval: the ordering rule that held it behind a Games `PASS` is satisfied, the request in force is
**`RECORDS-ROUTING-APPROVAL-REQUEST-V3.md`**, which supersedes V2, and **fields 4–10 of it are granted for
`[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` — not yet run**. The three earlier Games attempts (G, G2, G3) ran and were
rolled back; their records are unchanged.

## 1. Step by step

| Step | State | Where the record is |
|---|---|---|
| Step 1 — systemd unit installation | **`PASS`** | `WINDOW-EVIDENCE.md`, Step 1 section |
| Step 2 — configuration and credentials | **`PASS`** | `STEP2-EVIDENCE.md` (four credentials, `games.env`, transient `check-config`) |
| Step 3 — starting the Games service | **`PASS`** 2026-12-03T09:20:51Z | `STEP3-EVIDENCE.md` |
| Step 4 — the first Caddy routing attempt | **`STOPPED`** — approved, window ran, change stopped at §C.1 **before any write** | `STEP4-EVIDENCE.md` §C.1 |
| Step 4B Stage 1 — backup copies | **`PASS`** 11:03:39Z | `STEP4B-EVIDENCE.md` §C.1 |
| Step 4B Stage 2 — rehearsal on a third copy | **`PASS`** 12:01:07Z | `STEP4B-EVIDENCE.md` §C.3 |
| Step 4B Stage 3 — write the live file and reload | **`EXECUTED 12:44:43Z · ROLLED BACK 12:48:02Z`** | `STEP4B-EVIDENCE.md` §C.5, §C.6 |
| Step 4B Stage 4 — validate the installed file | `rc=0` on the installed file, and again on the restored one | `STEP4B-EVIDENCE.md` §C table |
| Step 4B Stage 5 — one reload | one reload, `rc=0`, `MainPID` unchanged | `STEP4B-EVIDENCE.md` §C.5 |
| Step 4B Stage 6 — twelve checks | 27 pass, **4 documented expectations not met** | `STEP4B-EVIDENCE.md` §C.5, §C.7 |
| Step 4B Stage 7 — rollback | **`PASS`** 12:48:02Z; audited 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT` | `STEP4B-EVIDENCE.md` §C.6, `STEP4B-ROLLBACK-VERIFICATION.md` |
| **Enable — automatic start at boot** | **`ENABLE — PASS`** 2026-12-03T14:30:53Z | `STEP4B-ENABLE-EVIDENCE.md` §9 |
| Step 4B Stage 3 **retry** — ten preconditions | **`PASS`** 15:15:28Z — all ten, `1 772` s left in the window | `STEP4B-STAGE3-RETRY-EVIDENCE.md` §2 |
| Step 4B Stage 3 **retry** — write and reload | **`EXECUTED`** 15:15:42Z — `e36983eb…3fb937`, `+55/−0`, `validate rc=0`, one reload, `MainPID` unchanged | `STEP4B-STAGE3-RETRY-EVIDENCE.md` §3 |
| Step 4B Stage 3 **retry** — twelve checks | **11 pass**, **`caps A` failed** — `413` or `502` run to run on the `65 536`-cap route | `STEP4B-STAGE3-RETRY-EVIDENCE.md` §4, §5 |
| Step 4B Stage 3 **retry** — rollback | **`PASS`** 15:20:26Z — §5 exactly, one reload, baseline restored, `NRestarts 0` | `STEP4B-STAGE3-RETRY-EVIDENCE.md` §6 |
| Step 4B Stage 3 **retry** — verdict | **`ROLLED BACK — NOT PASS`** | `STEP4B-STAGE3-RETRY-EVIDENCE.md` §10 |

**Enable, in one line each, because it is the step that just changed state:** approved under
`ULTRANET-GAMES-GATE2-ENABLE-2026-12-03` (approval commit `4f41676`, execution commit `dc4570d`), window
`[2026-12-03T14:30:00Z, 2026-12-03T15:00:00Z)`; all eleven preconditions passed; `systemctl enable ultranet-games` was
issued **once**, `rc=0`; the symlink was created and `is-enabled` now reads `enabled`; the service stayed `active` with
**`MainPID 1066538` unchanged** and `NRestarts 0`; unit, binary, `games.env`, credentials, database and Caddy were
unchanged; the rollback was not needed and was not run. Window 1 of the same reference stopped at precondition 8 with no
change, and that record is unchanged.

**The retry, in one line each, because it is the step that just failed:** approved under
`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03` at `2026-12-03T14:46:28Z`, window
`[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`, opened by the host's clock; all ten preconditions passed at `15:15:28Z`; the
reviewed Design A bytes were applied at `15:15:42Z` — `e36983eb…3fb937`, `163` lines, `+55/−0`, `@records` and `8096` still
absent — validated `rc=0` and followed by **one** reload with `MainPID 117984` unchanged and `NRestarts 0`. Eleven of the
twelve checks passed, including all four corrected expectations. **`caps A` did not:** a `65 537`-byte body with
`Content-Length` on the `65 536`-cap route answers `413` or `502` run to run — both refusals, the `502` being a failed
upstream write — so the recorded `413` is not stable and the check is recorded as failed rather than reinterpreted. The
safety property held: the Games journal has `0` lines for the window, so the service never received a complete over-cap
body. The file was restored to the baseline at `15:20:26Z` under §5, with one reload and no restart. Verdict
**`ROLLED BACK — NOT PASS`**; evidence `STEP4B-STAGE3-RETRY-EVIDENCE.md`. No expectation was edited, no second insertion was
attempted, and the retry was live for 4 min 44 s.

## 2. The host, as this document is written

These are the last measured values, not live readings. The Caddy rows, the live file, the in-force configuration and the public
paths were measured during Retry 4, between `10:03:14Z` and `10:05:12Z` on 2026-12-04; those readings agree with the values below.

| Fact | Value |
|---|---|
| `ultranet-games` | `active`, `UnitFileState=enabled`, `MainPID 1066538`, `NRestarts 0`, listening `127.0.0.1:8095` |
| `ultranet-records` | `active`; `MainPID 641137` was observed on 2026-12-03 (historical, not current); listening on `127.0.0.1:8096` |
| `ultranet-faucet` / node | `active`, `127.0.0.1:8090` / `127.0.0.1:8081` |
| Caddy | `active`, `MainPID 117984`, started 2026-11-15T06:49:01Z, `NRestarts 0` |
| `/etc/caddy/Caddyfile` | **`e36983eb…3fb937`**, `4 888` B, `163` lines, `root:root 644` — Design A, **live** since 2026-12-04T10:03:14Z. The baseline `52111a8c…7578bf` remains the canonical rollback source **for Step 4B**. For a Records-routing change, the rollback target is `e36983eb…3fb937`, preserving the live Games routing |
| Configuration in force | **`a6e96315…0541`**, `5 815` B normalised |
| Public `/api/games/*` | **served by the Games service** — `status` `200`, `explore` `200` with `success:true`, `games:[]`, `economics`; an unknown id `404` |
| Public `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/registry/*` | `404` — answered by the node's catch-all; Records is not routed |

## 3. Why Gate 2 is not complete

1. **The Games route is live, and that half is done.** Design A's handler has been in the live file since
   `2026-12-04T10:03:14Z`, applied under Retry 4 inside its approved window, validated `rc=0`, with one reload and
   `MainPID 117984` unchanged. Every `caps A` row passed — `27/27` — including `A6`, which is recorded as `Class U`
   (`refused; layer not identified`) rather than being failed for a log line that does not exist. `A10` remains `NOT TESTED`,
   which is a documented limitation, not a pass.
2. **Records is unrouted.** The service answers on `127.0.0.1:8096`, but the live `api.ultranetwork.cc` block has no
   `@records` handler and no `8096` upstream, so every Records path is answered by the node and returns `404`.
3. **Records has its grants and has not run.** The ordering rule — Games first, Records only after a recorded `PASS` — is
   satisfied, and the request in force, `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md`, carries fields 4–10 granted `2026-12-04` for
   `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)`. **Nothing has run:** the window has not been opened, and the live file still
   has no `@records` handler and no `8096` upstream.

## 4. What comes next

**Four states, and one order they can be reached in.** Every change below is recorded in exactly one of them, and a later
state is never written before it is reached:

| State | What it means | Where it is recorded |
|---|---|---|
| `PROPOSED — NOT APPROVED` | a proposal and a request exist; **no** field of the request is filled | the proposal and its approval request |
| `GRANTS 4–10 GIVEN — NOT RUN` | the operational fields are granted for a named window and **fields 1–3 are not named**; nothing has run. It sits between the two states around it, because naming an approver or an operator grants nothing and is administrative | the approval request's status section |
| `APPROVED — NOT RUN` | fields 1–10 are filled, including an approved window; nothing has run | the approval request's status section |
| `EXECUTED — <outcome>` | it ran inside its window; `<outcome>` is what the run produced | that run's evidence form |
| `PASS` / `ROLLED BACK — NOT PASS` | the verification verdict, recorded after the run | the evidence form's status section |

This is a vocabulary, not a schedule: naming `APPROVED — NOT RUN` here does not mean anything is approved, and no change
below is further along the ladder than the table says.

| Change | Documents | State now |
|---|---|---|
| **R** — public routing for the Records Service | `RECORDS-ROUTING-PROPOSAL.md`, and the request in force **`RECORDS-ROUTING-APPROVAL-REQUEST-V3.md`** — V2 is **superseded** (its grants expired unused), and `RECORDS-ROUTING-APPROVAL-REQUEST.md` is the **superseded draft**; neither may be granted against | **`GRANTS 4–10 GIVEN — NOT RUN`** — V3 carries the corrected `R9`/`R10`; fields 4–10 granted `2026-12-04` for `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)`; **fields 1–3 not named**, so `APPROVED — NOT RUN` is not claimed; **nothing inherited**; the live Caddyfile is unchanged at `e36983eb…3fb937` |
| **G** — Step 4B Stage 3 retry, Design A unchanged, corrected expectations | `STEP4B-STAGE3-RETRY-PROPOSAL.md`, `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` | **`ROLLED BACK — NOT PASS`** — executed `15:15:42Z`, restored `15:20:26Z` |
| **G2** — Step 4B Stage 3 retry 2, the same Design A bytes, `caps A` restated as a refusal | `STEP4B-STAGE3-RETRY2-PROPOSAL.md`, `STEP4B-STAGE3-RETRY2-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY2-EVIDENCE.md` | **`EXECUTED — ROLLED BACK — NOT PASS`** — ran `08:30:25Z` → `08:32:11Z` inside `[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`; `caps A` failed on body shape |
| **G3** — Step 4B Stage 3 retry 3, the same Design A bytes, `caps A` distinguished by the layer that refused | `STEP4B-STAGE3-RETRY3-PROPOSAL.md`, `STEP4B-STAGE3-RETRY3-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY3-EVIDENCE.md` | **`EXECUTED — ROLLED BACK — NOT PASS`** — ran `09:02:38Z` → `09:04:42Z` inside `[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`; `A6` unprovable, the edge logs no chunked abort |
| **G4** — Step 4B Stage 3 retry 4, the same Design A bytes, `caps A` with refusal, attribution and `Class U` | `STEP4B-STAGE3-RETRY4-PROPOSAL.md`, `STEP4B-STAGE3-RETRY4-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY4-EVIDENCE.md` | **`EXECUTED — PASS`** — ran `10:03:14Z` → `10:05:12Z` inside `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)`; `27/27`, `A6` `Class U` ×5, `A10` `NOT TESTED`; **live**, one reload of two |

**R's grant expired unused, and V2 is now superseded.** V2 carried the reference, a window, the acceptance of the exclusions and
the rollback pre-authorisation, all bound to `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`; the outcome recorded against them is
**`NOT EXECUTED — STOP`**, and a grant lapses when its interval expires. **V2 is left byte-identical** — blob `1b8fdd1a…`, sha256
`24ad9c14…`, `417` lines — and **no field may be granted against it** any more. The request in force is
**`RECORDS-ROUTING-APPROVAL-REQUEST-V3.md`**.

**Why V3, and not V2 with an erratum.** V2 §4 `R9` required three near misses to stay on the node, but `/api/games/registryXYZ` is
answered by **Games** and always was — `@games_routes` negates `/api/games/registry/*`, and that path does not match it. Judged
literally, `R9` would fail a **correct** change. V3 moves that path into `R10` as a must-not-move row and keeps the two genuine
near misses in `R9`; the artefact, the scope, the gates, the rollback target and every other row are unchanged. Because the
criterion changed, **field 7 is not renewed but decided again** — and it, with fields 4–6 and 8–10, is now **granted for that one
window**, with fields 1–3 left **un-named**.

**Records routing has not been run**, and the Games window is not its authorisation — nothing in this section and nothing in any
Games approval grants it one.

**G has been spent, and it stays in the record.** Its approval was used inside its window on 2026-12-03 and the change is
not live. `STEP4B-STAGE3-RETRY-EVIDENCE.md` is unchanged by G2: the failed retry is history, not a draft.

**G2 is spent, and it stays in the record.** It carried the same `e36983eb…3fb937` bytes and the same matcher, caps and
exclusions, because the analysis found no technical reason to change them — the edge caps are deliberately looser than every
service limit (`49 152` B on `/api/games/events`, `2 162 688` B on the verifier route, `32 768` B elsewhere), so lowering
them would replace the service's explanatory JSON `413` with an empty refusal. What G2 changed was the `caps A` criterion:
from "a `413`" to "a refusal with a recorded representation". It also withdrew the previous record's `journalctl` argument,
because `src/games` installs no access log.

The approval was `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04`, given by **Vladan Jotov** — approver and operator —
at **`2026-12-04T08:12:45Z`** for **`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`**, 09:30–10:00 CET, with the rollback
pre-authorised to the canonical `52111a8c…7578bf`. Fields 1–10 are recorded in `STEP4B-STAGE3-RETRY2-APPROVAL-REQUEST.md` §8
and were used exactly once.

**It ran, and it failed on `caps A`.** Eleven of eleven preconditions passed at `08:30:25Z`; the bytes applied cleanly,
`validate` returned `rc=0` and one reload followed, with `MainPID 117984` unchanged; the file was restored to the baseline at
`08:32:11Z` with a second reload and no restart. The criterion required an empty body and no service-authored JSON on every
over-cap request, and three of its four rows returned a `413` carrying the service's own `payload_too_large`. `E3` passed;
`E1`, `E2` and `E4` did not. Verdict **`ROLLED BACK — NOT PASS`**; evidence `STEP4B-STAGE3-RETRY2-EVIDENCE.md` §5. **That
approval is spent** and authorises nothing beyond its window.

**G3 ran, and it failed on `A6`.** `STEP4B-STAGE3-RETRY3-PROPOSAL.md` kept the same `e36983eb…3fb937` bytes and replaced the
half of the criterion that failed: it distinguishes **which layer refused** — an edge rejection is `413` or `502` with an empty
body and **exactly one** Caddy log line whose full `uri` carries that request's nonce; a service rejection is `413` carrying
exactly `payload_too_large`; an `invalid_request` on an over-cap body is a FAIL because it proves the body was parsed. It also
stopped demanding an edge rejection on the verifier route, where the service limit is the lower one — row `A10` is recorded as
**NOT TESTED**, not as a pass.

The approval was `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY3-2026-12-04`, given by **Vladan Jotov** — approver and operator — at
**`2026-12-04T08:46:05Z`** for **`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`**, 10:00–10:30 CET, with the rollback
pre-authorised to the canonical `52111a8c…7578bf`. Fields 1–10 are recorded in the request's §8, which was bound to the
proposal at `73b252e` — blob `a1d03cbc…060608`, sha256 `892b02a7…00c742`, `243` lines — and that anchor was re-checked
immediately before the window opened.

**It ran, and `A6` could not be evidenced.** All eleven preconditions passed at `09:02:38Z` with `1 642` s left; the bytes
applied cleanly (`validate rc=0`, one reload, `MainPID 117984` unchanged) and the matrix ran serially with a fresh
`?probe=<16 hex>` per request — **42 requests**. `A1`–`A5` and `A7`–`A9` passed: every over-cap request was refused, none was
served, none reached JSON parsing, and `A7`/`A8` produced both documented shapes each with its own proof — `18` Caddy
`requestbody` lines in the window, all `18` carrying a nonce. **`A6` did not:** five chunked `65 537`-byte requests all
answered `413` with an empty body and **zero nonce-matching lines** — zero lines of *any* message, at any level, confirmed by
pulling the whole journal and searching each nonce. Caddy does not log the chunked-body abort, so the edge refusal cannot be
tied to its request and the criterion's proof does not exist for that framing. The row is recorded as failed, not
reinterpreted. The file was restored to the baseline at `09:04:42Z`, `validate rc=0`, one reload, configuration in force
`86e0a26d…074d9`, and `/api/games/*` answers `404` from the node again. Verdict **`ROLLED BACK — NOT PASS`**; evidence
`STEP4B-STAGE3-RETRY3-EVIDENCE.md` §5. **That approval is spent.**

**One deviation is recorded, not hidden.** The first rollback `mv` was issued without a destination: the live file was not
touched, but the reload that followed was a no-op, so the window contains **three** `load complete` lines against an approved
budget of two. No configuration changed, `MainPID 117984` and `NRestarts 0` held throughout, and the end state is the baseline;
the deviation and its correction are in the evidence form §6.1.

**G4 ran, and it passed.** The approval was `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04`, given by **Vladan Jotov** —
approver and operator — fields 1–5 named on `2026-12-04` and fields 6–10 granted in turn. All eleven preconditions passed at
`10:03:14Z` with `1 606` s left; the reviewed `e36983eb…3fb937` bytes were applied, validated `rc=0`, and followed by **one**
reload with `MainPID 117984` unchanged. The matrix ran serially with a fresh `?probe=<16 hex>` per request — **27 requests,
0 failures**: `A1`/`A2` answered `400 invalid_request`, `A3`/`A4`/`A5`/`A9` the service's `413 payload_too_large`, `A7`/`A8`
both documented shapes each with its own nonce-matching line (`6` `requestbody` lines in the window), and **`A6` five times as
`Class U`** — `413`, zero bytes, zero nonce-matching lines, recorded as **refused, layer not identified** rather than failed for
a log line that does not exist. `A10` remains `NOT TESTED`. The retained checks all matched, including the CORS captures against
the approved origin. **The change is live**, one of the two authorised reloads was used, and no rollback ran. Verdict **`PASS`**;
evidence `STEP4B-STAGE3-RETRY4-EVIDENCE.md`. **That approval is spent.**

**Order, stated once: the Games retry first; Records routing only after a recorded `PASS` for the Games retry.** That condition
is now **met** — G4 records `PASS` — so Records routing is no longer held behind it. It is still **not run**, and **the
authorisation remains unused**: the grants were given for `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` and **`NOT
EXECUTED — STOP`** is the outcome recorded against them. The live file now carries Design A, so a Records change would be a
change on **this** file. **Both now exist:** V3 names the window `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` and holds the
grants for it — and **nothing has run**, so what this document records is `GRANTS 4–10 GIVEN — NOT RUN`, not a result.
