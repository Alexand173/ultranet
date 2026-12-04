# Approval request — Step 4B Stage 3 retry 2 (`caps A` as a refusal)

**`EXECUTED — ROLLED BACK — NOT PASS`.** Fields 1–10 of §8 were filled by the owner at **`2026-12-04T08:12:45Z`** — the time
the confirmation was received, recorded as received and not reconstructed — for the window
**`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`**, local **09:30–10:00 Europe/Belgrade (CET)**, and they are preserved
unchanged in §8. **The change ran once, inside that window:** the eleven preconditions passed at `08:30:25Z`, the reviewed
bytes were applied and validated, one reload followed, and **`caps A` failed** on body shape; the file was restored to the
baseline at `08:32:11Z`. The verdict is **`ROLLED BACK — NOT PASS`**, recorded in `STEP4B-STAGE3-RETRY2-EVIDENCE.md`.
**This approval is spent** and is not transferable to any later attempt. The technical source is
`STEP4B-STAGE3-RETRY2-PROPOSAL.md`; this request does not add to it, it asks for it.

**What is being requested.** One window in which the reviewed Design A bytes —
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, additions only, `+55/−0`, no `@records`, nothing
routed to `8096` — are applied inside the existing `api.ultranetwork.cc` block, validated from disk, applied with **one**
`systemctl reload caddy`, and verified against the matrix of §3, whose `caps A` criterion **differs from the previous
retry's** and is set out in full below.

**What this is not.** Not a re-run of a spent approval — three are spent and none of them covers this. Not a new design.
Not a prerequisite for anything else going first. It does not enable or disable any service, does not touch Cloudflare,
Records, the node's routes, the unit, the environment, the credentials or the database.

## 1. Where this sits

| | |
|---|---|
| First attempt | `…-STEP4B-2026-12-03` — Stage 3–6 executed `12:44:43Z`, rolled back `12:48:02Z` |
| Second attempt | `…-STEP4B-STAGE3-RETRY-2026-12-03` — executed `15:15:42Z`, rolled back `15:20:26Z`, **`ROLLED BACK — NOT PASS`** |
| Why the second failed | 11 of 12 checks matched; `caps A` did not — `65 537` B with `Content-Length` answered `502 502 413 413 502` against a recorded expectation of `413` |
| What is different now | the `caps A` criterion, and the evidence chain for "not processed"; the bytes, matcher, caps, upstreams and exclusions are unchanged |
| Live state today | `/etc/caddy/Caddyfile` at `52111a8c…7578bf`, `3 214` B, `root:root 644`; Caddy `active`, `MainPID 117984`, `NRestarts 0`; `/api/games/*` answers `404` |
| Service state | `ultranet-games` `active`, `UnitFileState=enabled`; `/api/games/events` refuses above `49 152` B itself; `/api/games/verifiers` above `2 162 688` B |

Both earlier windows and their pre-authorisations are **spent**. This request asks for a new reference, a new window and a
new pre-authorisation, and none can be inferred from the earlier approvals.

## 2. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the 55 reviewed lines: `POST /api/games/verifiers` → `8095` (cap `3145728`); `/api/games/*` **minus** `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*` → `8095` (cap `65536`); `/internal/*` → `respond 404` |
| Resulting file | `163` lines, sha256 `e36983eb…3fb937` — the byte-verified rehearsal, not a re-derivation |
| Method | pre-write copy, stage-and-rename with the hash and mode echoed before the replacement |
| Untouched | the existing eleven lines, and the bare `reverse_proxy 127.0.0.1:8081`, which stays the catch-all and stays **last** |
| Not inserted | no `@records`; nothing routed to `8096`; no Records path is claimed |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Rollback | §5, pre-authorised only if field 8 is granted |

**No `systemctl start`, `stop`, `restart` or `enable`, and no `daemon-reload`, appears anywhere in this request.** A step
that would need one is out of scope.

## 3. `caps A` — the criterion that changed, and why approving field 5 approves it

The previous request recorded `caps A` as **`413` for both** over-cap bodies and failed on it. This request does not
restate that criterion with a softer word; it replaces it, and says so.

| | |
|---|---|
| **Old criterion** (spent) | `65 537` B and `3 145 729` B with `Content-Length` both answer **`413`** |
| **New criterion** (this request) | every over-cap request is **refused**: status ∈ `{413, 502}`, **empty response body**, **no service-authored JSON**, **not `2xx`/`3xx`**; five repeats per row; the observed status set is **recorded, never collapsed into one code** |

**Three claims are kept apart, and only the first is the security property.**

1. **Refusal** — the request is not served, no `2xx`/`3xx`, no Games handler answers. This held on 2026-12-03 under every
   size and framing tried.
2. **Representation** — `413` and `502` are **different HTTP results**: "body too large" against "the gateway could not
   complete the upstream exchange". They are **not** equal, not aliases, and this request does not claim the old criterion
   passed.
3. **Non-processing** — evidenced at the response, not at the journal: a below-limit control body (`49 152` B) is answered
   by the service with its own JSON `400 invalid_request`, which proves a service answer is detectable; no over-cap request
   ever receives a service-authored body or a `2xx`, so none was accepted.

**Why the previous evidence chain is replaced.** The second attempt's record used `journalctl -u ultranet-games` containing
`0` lines as proof that the body was not processed. That argument is withdrawn: `src/games` installs no middleware and no
access log — there is no `.wrap(` anywhere under `src/games`, and the only request-path log line is `api.rs:549`'s internal
failure message. A zero-line journal is consistent with any traffic. The new chain depends only on what the response says.

**Why `502` is admitted, and on what conditions.** A `502` is admitted **only** when the body was not served, the response
body is empty, no service JSON is present, and Caddy's journal for the window carries the matching
`requestbody.errorWritingRequestBody` line. The cause of that write abort is **a hypothesis, not a finding** — the proposal's
`D1`–`D3` rows exist to test it.

**What fails the run — the property is not relaxed:**

* any `2xx`/`3xx` on an over-cap request;
* a response body with a `"code"` field;
* a `400` on an over-cap request — it would prove the service parsed the body;
* a `413` or `502` carrying a service body;
* any status outside `{413, 502}`;
* a `502` with no matching Caddy `requestbody.errorWritingRequestBody` line.

The full matrix — `ASSERT` rows fixed by `src/games/api.rs:60`, `:93–94`, `:688`, `:697`, `:308`; `REFUSAL` rows judged by
this section; `RECORD` rows that are never a gate — is `STEP4B-STAGE3-RETRY2-PROPOSAL.md` §5. The twelve checks of the
previous retry are otherwise retained unchanged.

## 4. Preconditions and STOP criteria

The ten gates of `STEP4B-STAGE3-APPROVAL-REQUEST.md` §4 apply, with **gate 7 inverted by events** (`active` **and**
`UnitFileState=enabled`; `disabled` is a STOP), plus **gate 11**: `ls /etc/caddy/.Caddyfile.*` is empty, so a previous run's
staging cannot be mistaken for this one's.

All eleven are re-read from the host **inside the window**, and the host's own clock decides when it opens.

**STOP, with no change, if:** any gate fails; the live file is no longer `52111a8c…7578bf`; the canonical backup or the
rehearsal artefact is missing or hashes to something else; the window has less time left than the recording requires; the
staged file would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the request would need a command
outside §2; or a second reload becomes necessary.

## 5. Pre-write copy, and the rollback

**Pre-write copy (field 7).** Taken inside the window, before anything is written:
`cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-retry2.<STAMP>`, `cmp` against the source, and its SHA-256
recorded. A second rollback source; it does not replace the canonical copy and is never promoted to canon.

**Rollback (field 8, pre-authorised by field 8's grant).** `STEP4B-STAGE3-APPROVAL-REQUEST.md` §5, exactly as written and as
it ran on 2026-12-03: stage the canonical bytes to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`,
echo and verify the SHA-256 before the replacement, rename atomically with `mv -f`, verify hash/owner/mode/inode,
`caddy validate`, and exactly one reload. The correct end state is `/api/games/*` answering `404` from the node and the
in-force configuration back at `86e0a26d…074d9`, `3 823` B.

The window's **reload budget is two** in total: one for the write, one for the rollback. Neither is a restart.

## 6. Exclusions — accepted as part of approving

No change to Design A's bytes, matcher, caps, upstreams or handler order; no `@records`; nothing routed to `8096`; no
Records routing of any kind; no Cloudflare change including `/api/games/*` rate limits; no unit, `games.env`, credential,
binary or database change; no `systemctl enable`, `disable`, `start`, `stop` or `restart`; no `daemon-reload`; no second
reload; no second insertion attempt in the same window; no deletion of the Stage 1 copies, the Stage 2 rehearsal, the
first retry's pre-write copy or this run's pre-write copy; no `git push` or merge.

Records routing is a separate change with its own approval (`RECORDS-ROUTING-APPROVAL-REQUEST.md`), it remains
`PROPOSED — NOT APPROVED`, and it is **not** part of this request.

## 7. What this request does not establish

* that the `502` will not appear on the `verifiers` row — it did not in five repeats, and §3 admits it as a refusal if it
  does;
* that the cause of the `502` is settled — one log line supports it, no controlled experiment has separated the two possible
  causes;
* that Gate 2 completes — the route becomes live, Records stays unrouted, and the gate row moves only on recorded answers;
* that the public edge behaves as the origin — which is why the cap rows are measured directly against Caddy.

## 8. Approval fields — recorded

| # | Field | State |
|---|---|---|
| 1 | Change reference for this retry | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04`** — the reference this approval is recorded under |
| 2 | Platform Owner / approver | **Vladan Jotov** — approving; fields 5–9 carry the grant |
| 3 | Production operator | **Vladan Jotov** — named. The operator's presence in the window is a precondition of §4, not something this line asserts |
| 4 | Date, and execution window `[UTC start, UTC end)` with its Europe/Belgrade equivalent | **2026-12-04**, window **`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`** — local **09:30–10:00 Europe/Belgrade (CET)**. The host's own clock decides when it opens |
| 5 | Explicit approval of §2 **and of the changed `caps A` criterion of §3** | **`APPROVED`** — `413` or `502` accepted **only** under the proposal's conditions; `502` is **not** `413` and is acceptable only with an empty body, no service-authored JSON, and the matching Caddy log line. The criterion is not changed |
| 6 | Acceptance of the exclusions of §6 | **`ACCEPTED`** — all of §6 |
| 7 | Acceptance of the pre-write copy of §5 | **`ACCEPTED`** — `Caddyfile.pre-retry2.<STAMP>`, `cp -a`, `cmp` and hash before anything is written |
| 8 | Rollback pre-authorised inside the window | **`PRE-AUTHORISED`** — to the canonical baseline `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, by §5, with one reload |
| 9 | Acceptance of the matrix of the proposal's §5, including the `RECORD` rows | **`ACCEPTED`** — `ASSERT`, `REFUSAL` and `RECORD` as defined; the `RECORD` rows are not a gate |
| 10 | Approval timestamp (UTC) | **`2026-12-04T08:12:45Z`** — the time the confirmation was received; not reconstructed |

**What field 5 granted, in one line.** It approved a criterion that differs from the one the previous retry was judged by:
`caps A` passes on a **refusal** — status ∈ `{413, 502}`, empty body, no service-authored JSON, not `2xx`/`3xx` — with the
observed status set recorded and never collapsed into one code. `502` is admitted on those conditions and is **not** a `413`
under another name. Approving §2 alone would not have been enough, and the criterion itself was not altered to fit a result.

## 9. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — ROLLED BACK — NOT PASS`** |
| Reference (field 1) | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04`** |
| Approver (field 2) | **Vladan Jotov** — approving, field 5 `APPROVED` |
| Operator (field 3) | **Vladan Jotov** |
| Window (field 4) | **`[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`** — 09:30–10:00 CET |
| Rollback (field 8) | **`PRE-AUTHORISED`** inside the window, to `52111a8c…7578bf` — and **exercised** at `08:32:11Z` |
| Approved (field 10) | **`2026-12-04T08:12:45Z`** — as received, not reconstructed |
| Executed | applied `2026-12-04T08:30:25Z`: `e36983eb…3fb937`, `163` lines, `+55/−0`, `@records=0`, `8096=0`, `validate rc=0`, one reload, `MainPID 117984` unchanged, in force `a6e96315…0541`; live for **1 min 46 s** |
| Preconditions | **11 of 11 passed** at `08:30:25Z` |
| Verification | **`caps A` FAILED** — `E1`, `E2` and `E4` returned `413` carrying the service's `payload_too_large` where the criterion required an empty body; `E3` and every `ASSERT` row passed. The other eleven checks were not measured in this run — it stopped at `caps A` |
| Rollback executed | `2026-12-04T08:32:11Z`: `52111a8c…7578bf`, `root:root 644 3214`, `108` lines, `validate rc=0`, one reload, `MainPID` unchanged, `NRestarts 0`; **two** reloads in the window, neither a restart |
| Final state | baseline `52111a8c…7578bf`; in force `86e0a26d…074d9`, `3 823` B; `/api/games/*` answers `404` from the node again |
| Evidence | `STEP4B-STAGE3-RETRY2-EVIDENCE.md` |
| The change | the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload |
| The criterion | refusal with a recorded representation — §3, as approved — **and it did not pass** |
| Dependency | none; Records waited on a `PASS` that did not happen, and remains unrun |

**Approved at `2026-12-04T08:12:45Z` for `[2026-12-04T08:30:00Z, 2026-12-04T09:00:00Z)`, executed inside that window at
`2026-12-04T08:30:25Z`, and rolled back at `2026-12-04T08:32:11Z` as `ROLLED BACK — NOT PASS`.** The approval covered this
scope in that window and nothing else, and it is **now spent**: a later attempt needs a new reference, a new window, a new
approval and — as `STEP4B-STAGE3-RETRY3-PROPOSAL.md` sets out — a criterion that distinguishes which layer refused. The
fields and timestamps of §8 are untouched by the outcome; what ran, and what it measured, is in the evidence form.
