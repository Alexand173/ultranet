# Approval request — Step 4B Stage 3 retry (Design A, corrected expectations)

**`EXECUTED — ROLLED BACK — NOT PASS`.** Fields 1–10 of §7 are filled; the owner approved the exact scope of §2, the exclusions
of §6, the pre-write copy and the rollback of §5, and pre-authorised the rollback, at **`2026-12-03T14:46:28Z`** — the time the
confirmation was received, recorded as received and not reconstructed. The window was
`[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`, local 16:15–16:45 Europe/Belgrade (CET), and the host's own clock decided when it
opened. **It ran:** the ten preconditions passed at `15:15:28Z`, Design A was applied at `15:15:42Z`, one reload followed,
eleven of the twelve checks passed, **`caps A` did not**, and the file was restored to the baseline at `15:20:26Z`. The approval
of §7 is unchanged by that outcome, and the execution is recorded in `STEP4B-STAGE3-RETRY-EVIDENCE.md`. The technical source is
`STEP4B-STAGE3-RETRY-PROPOSAL.md`; this request does not add to it.

**What is being requested.** One window in which the reviewed Design A bytes —
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, additions only, `+55/−0`, no `@records`, nothing
routed to `8096` — are inserted into `/etc/caddy/Caddyfile` inside the existing `api.ultranetwork.cc` block, validated
from disk, applied with **one** `systemctl reload caddy`, and verified against the corrected expectation set in §3.

**What this is not.** Not a new design, not a re-run of a spent approval, and not a prerequisite for anything else going
first. It does not enable or disable any service, does not touch Cloudflare, Records, the node's routes, the unit, the
environment, the credentials or the database.

## 1. Where this sits

| | |
|---|---|
| Previous attempt | `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03` — executed 2026-12-03T12:44:43Z, **rolled back** 12:48:02Z |
| Why it was rolled back | four §6 checks did not match the expectations recorded at the time; none was a matcher, cap, upstream or handler-order defect (`STEP4B-EVIDENCE.md` §C.5, §C.7) |
| What is different now | only the expectations — the bytes, the matcher, the caps and the exclusions are unchanged |
| Current live state | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B; Caddy `active`, `MainPID 117984`, `NRestarts 0`; `/api/games/*` answers `404` at the edge |
| Service state | `ultranet-games` `active`, **`UnitFileState=enabled`** since 2026-12-03T14:30:53Z |

The previous window and its rollback pre-authorisation are **spent**. This request asks for a new reference, a new
window and a new pre-authorisation, and none of them can be inferred from the earlier approval.

## 2. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Inserted | the 55 reviewed lines: `POST /api/games/verifiers` → `8095` (cap `3145728`); `/api/games/*` **minus** `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*` → `8095` (cap `65536`); `/internal/*` → `respond 404` |
| Resulting file | `163` lines, sha256 `e36983eb…3fb937` — the byte-verified rehearsal, not a re-derivation |
| Untouched | the existing eleven lines, and the bare `reverse_proxy 127.0.0.1:8081`, which stays the catch-all and stays **last** |
| Not inserted | no `@records`; nothing routed to `8096`; no Records path is claimed |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Verification | the corrected set in §3, measured after the reload |
| Rollback | §5, pre-authorised only if field 9 is granted |

**No `systemctl start`, `stop`, `restart` or `enable`, and no `daemon-reload`, appears anywhere in this request.** A step
that would need one is out of scope, not an extension of it.

## 3. Corrected expectations — the same checks, four answers fixed

| # | Check | Expected in this retry |
|---|---|---|
| 3 | `GET /api/games/explore` body | a body **containing** `"success":true` and `"games":[]`; the service's extra `economics` object is expected and accepted — an exact-string match is wrong |
| 5 | `HEAD /api/games/explore` | **`404`** — the service implements no `HEAD`; measured on loopback |
| caps A | `65 537` B and `3 145 729` B with `Content-Length` | **`413`** for both, on the host's own source build — **not** the `502` a 2.6.2 release artifact produces |
| caps B | `65 537` B, chunked | `413`; the upstream byte count is **not claimed**, because a chunked body carries no length |

Everything else is retained unchanged: the twelve checks, the **eight CORS captures**, `/internal/*` `404` on `GET` and
`POST`, the three Records paths still answered by the **node**, `grid/day` and `grid/answers` answered by **Games**,
`/api/records` `/api/apps` `/api/validate` `/` unchanged, `+55/−0` against the canonical copy, and `grep -c '@records'` on
the live file still `0`.

**The safety claim is unchanged and remains the only cap claim:** the service never receives a complete over-cap body.

## 4. Preconditions and STOP criteria

The ten gates of `STEP4B-STAGE3-APPROVAL-REQUEST.md` §4 apply, with **gate 7 inverted by events**:

| Gate | Expected in this retry |
|---|---|
| 7 | `ultranet-games` `active`, **`UnitFileState=enabled`**. `disabled` is now a **STOP** — something unexplained would have changed it |

All ten are re-read from the host inside the window; no value is carried over from 2026-12-03. The host's own clock
decides the window.

**STOP, with no change, if:** any gate fails; the live file is no longer `52111a8c…7578bf`; the canonical backup or the
rehearsal artefact is missing or hashes to something else; the window has less time left than the recording requires; the
insert would produce anything other than `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the step would need
a command outside §2; or a second reload becomes necessary.

## 5. Pre-write copy, and the rollback — both requested as accepted procedures

**Pre-write copy (field 7).** Taken inside the window, before anything is written: `cp -a /etc/caddy/Caddyfile
/root/gate2-backup/Caddyfile.pre-retry.<STAMP>`, `cmp` against the source, and its SHA-256 recorded. It is a second
rollback source; it does not replace the canonical copy and is never promoted to canon.

**Rollback (field 8, pre-authorised by field 9).** `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7.1, exactly as written — stage
the canonical bytes to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`, echo and verify the SHA-256
before the replacement, rename atomically with `mv -f`, verify hash/owner/mode/inode, `caddy validate`, and exactly one
reload. That procedure was written after the 2026-12-03 rollback and describes what actually ran; the earlier deviation is
recorded in `STEP4B-ROLLBACK-VERIFICATION.md` §2 and is not retroactively authorised here.

## 6. Exclusions — accepted as part of approving

No `@records`; nothing routed to `8096`; no Records routing of any kind; no change to the matcher, the caps, the
upstreams or the handler order; no Cloudflare change including `/api/games/*` rate limits; no unit, `games.env`,
credential, binary or database change; no `systemctl enable`, `disable`, `start`, `stop` or `restart`; no `daemon-reload`;
no second reload; no second insertion attempt in the same window; no deletion of the Stage 1 copies, the Stage 2 rehearsal
or the Stage 3 in-window pre-write copy; no `git push` or merge.

Records routing is a separate change with its own approval (`RECORDS-ROUTING-APPROVAL-REQUEST.md`) and is **not** part of
this request.

## 7. Approval fields — recorded

| # | Field | State |
|---|---|---|
| 1 | Change reference for this retry | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03`** — the reference this approval is recorded under |
| 2 | Platform Owner / approver | **Vladan Jotov** — approving; fields 5 and 6 carry the approval |
| 3 | Production operator | **Vladan Jotov** — named; the operator is named here, and the operator's presence in the window is a precondition of §4, not something this line asserts |
| 4 | Date, and execution window `[UTC start, UTC end)` with its Europe/Belgrade equivalent | **2026-12-03**, approved window **`[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`** — local **16:15–16:45 Europe/Belgrade (CET)**. The host's own clock decides when it opens |
| 5 | Explicit approval of the exact scope of §2 | **`APPROVED`** — the reviewed `e36983eb…3fb937` bytes, `+55/−0`, no `@records`, nothing to `8096`, one reload |
| 6 | Acceptance of the exclusions of §6 | **`ACCEPTED`** — all of §6 |
| 7 | Acceptance of the pre-write backup procedure of §5 | **`ACCEPTED`** — `Caddyfile.pre-retry.<STAMP>` under `/root/gate2-backup`, hashed and compared before anything is written |
| 8 | Acceptance of the rollback procedure of §5 | **`ACCEPTED`** — stage-and-rename from the canonical copy, verify, `caddy validate`, one reload |
| 9 | Rollback pre-authorised inside the window | **`PRE-AUTHORISED`** — inside `[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`, per §5 |
| 10 | Approval timestamp (UTC) | **`2026-12-03T14:46:28Z`** — the time the confirmation was received; not reconstructed |

## 8. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — ROLLED BACK — NOT PASS`** |
| Reference (field 1) | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03`** |
| Approver (field 2) | **Vladan Jotov** — approving, field 5 `APPROVED` |
| Operator (field 3) | **Vladan Jotov** |
| Window (field 4) | **`[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`** — 16:15–16:45 CET |
| Rollback (fields 8–9) | **`ACCEPTED`** / **`PRE-AUTHORISED`** inside the window |
| The change | the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload |
| Executed (host clock) | ten gates **`PASS`** `15:15:28Z`; applied `15:15:42Z`; one reload `15:15:43Z`; restored `15:20:26Z` — live for **4 min 44 s** |
| Applied state | `e36983eb…3fb937`, `163` lines, `+55/−0`, `@records=0`, `8096=0`, `validate rc=0`, `MainPID 117984` unchanged, in force `a6e96315…0541` |
| Verification | **11 of 12 checks pass**; **`caps A` fails** — `65 537` B with `Content-Length` answers `413` or `502` run to run on the `65 536`-cap route |
| Safety property | **held** — `journalctl -u ultranet-games` has `0` lines for the window; the service never received a complete over-cap body |
| Rollback executed | **`2026-12-03T15:20:26Z`**, §5 exactly — stage-and-rename from the canonical copy, hash and mode echoed, one reload |
| Final state | `/etc/caddy/Caddyfile` `52111a8c…7578bf`, `3 214` B, `root:root 644`; in force `86e0a26d…074d9`, `3 823` B; `/api/games/*` `404` again |
| Evidence | `STEP4B-STAGE3-RETRY-EVIDENCE.md` |
| Verdict | **`ROLLED BACK — NOT PASS`** |

**Approved at `2026-12-03T14:46:28Z` for `[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`, executed inside that window at
`2026-12-03T15:15:42Z`, and rolled back at `2026-12-03T15:20:26Z` as `ROLLED BACK — NOT PASS`.** The approval authorised this scope
in this window and nothing else; a run outside the window, or a scope wider than §2, was not covered by it, and none was made.
The fields and timestamps of §7 are untouched by the outcome — the execution and its measurements are recorded in
`STEP4B-STAGE3-RETRY-EVIDENCE.md`, separately from the approval.
