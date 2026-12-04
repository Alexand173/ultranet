# Gate 2 — status as at 2026-12-03

**Gate 2 is not complete.** The service is installed, running and enabled, but the public Games route is **not live**: the
edge answers `404` for `/api/games/*` because the Stage 3 configuration was rolled back, and its retry ran on 2026-12-03 and
was rolled back as well — **`ROLLED BACK — NOT PASS`** (`STEP4B-STAGE3-RETRY-EVIDENCE.md`). Records is running and unrouted.
Both are separate changes with their own approvals, and neither is authorised today. A second Games attempt, G2, ran in its
window on 2026-12-04 and was rolled back — **`ROLLED BACK — NOT PASS`** (§4); a third, G3, ran in its window later the same day
and was rolled back as well — **`ROLLED BACK — NOT PASS`** (§4).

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

These are the last measured values, not live readings. Nothing in this document was verified by contacting the host **except**
the Caddy rows, the live file and the in-force configuration, re-read after the retry rollback at `2026-12-03T15:20:57Z`; those
readings agree with the values below.

| Fact | Value |
|---|---|
| `ultranet-games` | `active`, `UnitFileState=enabled`, `MainPID 1066538`, `NRestarts 0`, listening `127.0.0.1:8095` |
| `ultranet-records` | `active`, `MainPID 641137`, listening `127.0.0.1:8096` |
| `ultranet-faucet` / node | `active`, `127.0.0.1:8090` / `127.0.0.1:8081` |
| Caddy | `active`, `MainPID 117984`, started 2026-11-15T06:49:01Z, `NRestarts 0` |
| `/etc/caddy/Caddyfile` | `52111a8c…7578bf`, `3 214` B, `root:root 644` — the baseline |
| Configuration in force | `86e0a26d…074d9`, `3 823` B. A raw admin capture is `3 824` B hashing `1e98d09e…67e6`, because Caddy ends the JSON with a newline; same bytes |
| Public `/api/games/*` | `404` — no Games route is live |
| Public `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/registry/*` | `404` — answered by the node's catch-all, not by Records |

## 3. Why Gate 2 is not complete

1. **The Games route is not live.** The `/api/games/*` handler that Design A adds is not in the live file. It was rolled
   back on 2026-12-03T12:48:02Z after four Stage 6 checks disagreed with the expectations written at the time, and the retry
   was rolled back on 2026-12-03T15:20:26Z because `caps A` did not answer one stable status. `enabled` does not change
   that: a unit that starts at boot still has nothing routed to it.
2. **Records is unrouted.** The service answers on `127.0.0.1:8096`, but the live `api.ultranetwork.cc` block has no
   `@records` handler and no `8096` upstream, so every Records path is answered by the node and returns `404`.
3. **Both need their own approval.** No approval exists for either, and neither can ride on the enable step or on the
   spent Stage 3 window.

## 4. What comes next

**Four states, and one order they can be reached in.** Every change below is recorded in exactly one of them, and a later
state is never written before it is reached:

| State | What it means | Where it is recorded |
|---|---|---|
| `PROPOSED — NOT APPROVED` | a proposal and a request exist; **no** field of the request is filled | the proposal and its approval request |
| `APPROVED — NOT RUN` | fields 1–10 are filled, including an approved window; nothing has run | the approval request's status section |
| `EXECUTED — <outcome>` | it ran inside its window; `<outcome>` is what the run produced | that run's evidence form |
| `PASS` / `ROLLED BACK — NOT PASS` | the verification verdict, recorded after the run | the evidence form's status section |

This is a vocabulary, not a schedule: naming `APPROVED — NOT RUN` here does not mean anything is approved, and no change
below is further along the ladder than the table says.

| Change | Documents | State now |
|---|---|---|
| **R** — public routing for the Records Service | `RECORDS-ROUTING-PROPOSAL.md`, `RECORDS-ROUTING-APPROVAL-REQUEST.md` | **`PROPOSED — NOT APPROVED`** — every field of its request is `NOT GIVEN` |
| **G** — Step 4B Stage 3 retry, Design A unchanged, corrected expectations | `STEP4B-STAGE3-RETRY-PROPOSAL.md`, `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` | **`ROLLED BACK — NOT PASS`** — executed `15:15:42Z`, restored `15:20:26Z` |
| **G2** — Step 4B Stage 3 retry 2, the same Design A bytes, `caps A` restated as a refusal | `STEP4B-STAGE3-RETRY2-PROPOSAL.md`, `STEP4B-STAGE3-RETRY2-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY2-EVIDENCE.md` | **`EXECUTED — ROLLED BACK — NOT PASS`** — ran `08:30:25Z` → `08:32:11Z` inside `[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`; `caps A` failed on body shape |
| **G3** — Step 4B Stage 3 retry 3, the same Design A bytes, `caps A` distinguished by the layer that refused | `STEP4B-STAGE3-RETRY3-PROPOSAL.md`, `STEP4B-STAGE3-RETRY3-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY3-EVIDENCE.md` | **`EXECUTED — ROLLED BACK — NOT PASS`** — ran `09:02:38Z` → `09:04:42Z` inside `[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`; `A6` unprovable, the edge logs no chunked abort |

**R is untouched and remains `PROPOSED — NOT APPROVED`.** It needs its own reference, window, acceptance of exclusions and
rollback pre-authorisation; its request is `RECORDS-ROUTING-APPROVAL-REQUEST.md`. **Records routing has not been run**, and
the Games window is not its authorisation — nothing in this section and nothing in any Games approval grants it one.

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

**Order, stated once: the Games retry first; Records routing only after a recorded `PASS` for the Games retry.** None of G,
G2 or G3 has recorded `PASS`, the live file is at the baseline, and the Records change may not be run against it — that would
be a different change on a different file. No other ordering is authorised anywhere in this package.
