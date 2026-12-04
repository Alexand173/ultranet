# Approval request — Step 4B Stage 3 retry 3 (`caps A` decided by the layer that refused)

**`EXECUTED — ROLLED BACK — NOT PASS`.** Fields 1–10 of §8 were approved by the owner at **`2026-12-04T08:46:05Z`** — the
time the confirmation was received, recorded as received and not reconstructed — for the window
**`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`**, local **10:00–10:30 Europe/Belgrade (CET)**, and they are preserved
unchanged in §8. **The change ran once, inside that window:** the eleven preconditions passed at `09:02:38Z`, the reviewed
bytes were applied and validated, one reload followed, and **`A6` failed** — five chunked over-cap requests were refused with
an empty body but left **no Caddy log line of any kind**, so the edge refusal could not be tied to its request; the file was
restored to the baseline at `09:04:42Z`. The verdict is **`ROLLED BACK — NOT PASS`**, recorded in
`STEP4B-STAGE3-RETRY3-EVIDENCE.md`. **This approval is spent** and is not transferable to any later attempt.

**Bound to one exact version of the proposal.** This request is written against `STEP4B-STAGE3-RETRY3-PROPOSAL.md` as it
exists at commit **`73b252e2df1956538097dfcb4219bbaeac8deeb4`**:

| Anchor | Value |
|---|---|
| Commit | `73b252e2df1956538097dfcb4219bbaeac8deeb4` |
| Path | `deploy/games-gate2/STEP4B-STAGE3-RETRY3-PROPOSAL.md` |
| Git blob at that commit | `a1d03cbc9a6b42dec28fa77c088195b752060608` |
| SHA-256 of the file | `892b02a789bd8e158840845e4e7204b8af39569554c761d4764ea7407600c742` |
| Lines | `243` |

All five values were re-checked immediately before this request was written and matched. **If any of them changes before an
execution, this request does not cover the changed proposal** and must be reviewed again — the approval is to the bytes of a
document, not to a filename.

**What would be requested.** One window in which the reviewed Design A bytes —
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, additions only, `+55/−0`, no `@records`, nothing routed
to `8096` — are applied inside `api.ultranetwork.cc`, validated from disk, reloaded **once**, and verified against the matrix
of `STEP4B-STAGE3-RETRY3-PROPOSAL.md` §5, whose `caps A` criterion distinguishes **which layer refused**.

## 1. Where this sits

| | |
|---|---|
| Attempt 1 | `…-STEP4B-2026-12-03` — executed `12:44:43Z`, rolled back `12:48:02Z` |
| Attempt 2 | `…-STEP4B-STAGE3-RETRY-2026-12-03` — executed `15:15:42Z`, rolled back `15:20:26Z` |
| Attempt 3 | `…-STEP4B-STAGE3-RETRY2-2026-12-04` — executed `08:30:25Z`, rolled back `08:32:11Z`, **`ROLLED BACK — NOT PASS`**, `caps A` failed on body shape (`STEP4B-STAGE3-RETRY2-EVIDENCE.md` §5) |
| What this attempt changes | only the criterion: from one body shape for every over-cap request to **two documented classes**, each with its own proof |
| What it does not change | the Design A bytes, the matcher, the two caps, the upstreams, the handler order, the exclusions, the rollback procedure, the Records position |
| Live state today | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B; `/api/games/*` answers `404` from the node |
| Records routing | `PROPOSED — NOT APPROVED`, untouched, waiting on a Games `PASS` |

## 2. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the reviewed `e36983eb…3fb937` bytes — `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Method | pre-write copy, stage the reviewed bytes in `/etc/caddy`, `root:root 0644`, hash and mode echoed, atomic `mv -f` |
| Untouched | the existing eleven lines and the bare `reverse_proxy 127.0.0.1:8081`, which stays the catch-all and stays **last** |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Not in scope | any matcher, cap, upstream or handler-order change; removing or lowering the Caddy verifier cap; `@records`; `8096`; Cloudflare; the unit; `games.env`; credentials; the binary; the database; any service or application code |

**No `systemctl start`, `stop`, `restart` or `enable`, and no `daemon-reload`, appears anywhere in this request.**

## 3. The criterion this request is judged by

Retry 2 failed because it asked one body shape of every over-cap request. This request asks for the **refusing layer** to be
identified, and it is not a re-reading of the old criterion — it is a different criterion, and approving it means approving
the wording below.

### 3.1 Two classes, never interchangeable

| Class | Layer | Status | Body | Proof |
|---|---|---|---|---|
| **E** | Caddy, at the edge | `413` or `502` | **empty** | **exactly one** Caddy line `requestbody.errorWrapper.Read … HTTP 413: http: request body too large` whose `uri` — path **and** query — **equals** this request's URI, nonce included |
| **S** | the Games service | `413` | JSON whose `code` is **exactly** `payload_too_large` | the body itself; no Caddy line is required, and one may be absent |

Both are refusals **before JSON parsing** — the service decides on the declared length before deserialising
(`src/games/api.rs:118–125`). They are **different HTTP results and different responses**, are not reported as equivalent,
and `502` in particular is a gateway failure, **not** a `413` under another name.

### 3.2 How an edge refusal is tied to its own request

A `uri` plus a time window is not an identity — two requests to the same route can fall inside one window. The run therefore
correlates by construction, as `STEP4B-STAGE3-RETRY3-PROPOSAL.md` §5.0 requires:

* **serial execution** — one request in flight at a time, no parallelism, no retries, no background traffic from the same
  harness, the next request starting only after the previous response has been read in full;
* a **unique `?probe=<16 hex>` nonce** in every request's URI, freshly generated and recorded beside its status and body; the
  path is unchanged, so routing is unaffected;
* **correlation by equality** of the full `uri`, journal filtered by that nonce;
* **exactly one** matching line is required — **zero fails** the row as unproven, **more than one fails it as ambiguous**, and
  ambiguity is never resolved by inspection;
* the counter-check for `A5` is the **absence** of a line carrying its nonce;
* the **time window bounds the journal slice** and is never the identity of a request.

### 3.3 What fails the run

Any `2xx`/`3xx` on an over-cap request; `invalid_request` or `400` on an over-cap request (it proves the body **reached
parsing**); `payload_too_large` with a status other than `413`; an empty body with **no** nonce-matching Caddy line; a `502`
carrying any body; any status outside `{413, 502}`; any body that is neither empty nor exactly `payload_too_large`.

### 3.4 `A10` is not tested, and approving this request says so

The Caddy verifier cap (`3 145 728`) **cannot be exercised from outside**: any declared length above it also exceeds the
service limit (`2 162 688`), so the service answers first — five times out of five in Retry 2. Row `A9` therefore tests the
**service** limit and accepts `payload_too_large`; row `A10` is recorded as **NOT TESTED, by design**. Approving this request
accepts that limitation explicitly: it is **not** a pass, and no result may be read as one.

## 4. Preconditions and STOP criteria

The eleven gates of `STEP4B-STAGE3-RETRY2-PROPOSAL.md` §6, read from the host **inside the window** by the host's own clock:
window open with ≥ `900` s left; no drift in the three files or the in-force configuration; the live file at
`52111a8c…7578bf`, `root:root 644`, `3 214` B; the canonical copy at the same hash; the rehearsal at `e36983eb…3fb937`;
Caddy `active` and `NRestarts 0`; `ultranet-games` `active` **and** `enabled`; the admin API `200` with `3 823` B normalised
hashing `86e0a26d…074d9`; at least `1 MiB` free; no `Caddyfile.pre-retry3.*`; no `/etc/caddy/.Caddyfile.*`. `MainPID` values
are recorded, not asserted.

**STOP, with no change, if:** any gate fails; the live file has drifted; the canonical copy or the rehearsal is missing or
hashes to something else; the staged file would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the
step would need a command outside §2; or a second reload becomes necessary.

## 5. Pre-write copy, and the rollback

**Pre-write copy (field 7).** Taken inside the window, before anything is written:
`cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-retry3.<STAMP>`, `cmp` against the source, SHA-256 recorded. A
second rollback source; it never replaces the canonical copy.

**Rollback (field 8).** `STEP4B-STAGE3-APPROVAL-REQUEST.md` §5: stage the **canonical** bytes to
`/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`, echo and verify the SHA-256 **before** the replacement,
rename atomically with `mv -f`, verify hash/owner/mode/inode, `caddy validate`, exactly **one** reload.

| | |
|---|---|
| Restore source | `/root/gate2-backup/Caddyfile.20261203T110339Z` |
| Restore hash | **`52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`**, `3 214` B |
| Reload budget | **two** in total — one for the write, one for the rollback; neither a restart |
| Correct end state | `/api/games/*` answers `404` from the node; in force `86e0a26d…074d9`, `3 823` B |

## 6. Exclusions

No change to Design A's bytes, matcher, caps, upstreams or handler order; no removal or lowering of the Caddy verifier cap; no
`@records`; nothing routed to `8096`; no Records routing of any kind; no Cloudflare change; no unit, `games.env`, credential,
binary or database change; no `systemctl enable`, `disable`, `start`, `stop` or `restart`; no `daemon-reload`; no second
reload; no second insertion attempt in the same window; no deletion of any Gate 2 artefact; no `git push` or merge.

Records routing is a separate change with its own approval (`RECORDS-ROUTING-APPROVAL-REQUEST.md`), remains
`PROPOSED — NOT APPROVED`, and is **not** part of this request.

## 7. What this request does not establish

* that the `502`/`413` split inside Class E is explained — it is characterised, not explained;
* that the Caddy verifier cap does anything at all — untestable from outside (§3.4);
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Cloudflare behaves like the origin — every row is measured directly against Caddy;
* that Gate 2 completes — the route would become live, Records would stay unrouted.

## 8. Approval fields — approved

**These are the values the owner approved**, preserved exactly as given. They put this request in force for the window of
field 4 and for nothing else.

| # | Field | Recorded value |
|---|---|---|
| 1 | Change reference for this retry | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY3-2026-12-04`** — bound to `73b252e`, blob `a1d03cbc…060608`, sha256 `892b02a7…00c742`, `243` lines |
| 2 | Platform Owner / approver | **Vladan Jotov** |
| 3 | Production operator | **Vladan Jotov** — named; presence in the window is a precondition of §4, not something this line asserts |
| 4 | Date, and execution window `[UTC start, UTC end)` with its Europe/Belgrade equivalent | **2026-12-04**, window **`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`** — local **10:00–10:30 Europe/Belgrade (CET)**. The host's own clock decides when it opens |
| 5 | Explicit approval of §2 **and of the criterion of §3** — both classes, the correlation rules, the fail list | **`APPROVED`** — Class E as an edge refusal (`413`/`502`, empty body, exactly one nonce-matching line) and Class S as a service refusal (`413` + exactly `payload_too_large`) are **distinct**; `invalid_request`/`400` on an over-cap request and any `2xx`/`3xx` **fail**; `502` is not a `413` |
| 6 | Acceptance of the exclusions of §6 | **`ACCEPTED`** — all of §6 |
| 7 | Acceptance of the pre-write copy of §5 | **`ACCEPTED`** — `Caddyfile.pre-retry3.<STAMP>`, `cp -a`, `cmp` and hash before anything is written |
| 8 | Rollback pre-authorised inside the window | **`PRE-AUTHORISED`** — to the canonical baseline `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, by §5, with one reload |
| 9 | Acceptance of the matrix of the proposal's §5, including `A10` and the `RECORD` rows | **`ACCEPTED`** — `A1`–`A10` and `D1`–`D4` as defined; **`A10` is NOT TESTED and is not a pass**; the `RECORD` rows are not a gate; serial execution and the nonce correlation of §3.2 are part of the run |
| 10 | Approval timestamp (UTC) | **`2026-12-04T08:46:05Z`** — the time the confirmation was received; recorded as received, never reconstructed |

## 9. Status

| Item | Value |
|---|---|
| **State** | **`EXECUTED — ROLLED BACK — NOT PASS`** |
| In force | **no** — the window was used `09:02:38Z` → `09:04:42Z` and the approval is spent |
| Fields 1–10 | **approved** at `2026-12-04T08:46:05Z`, preserved unchanged |
| Reference (field 1) | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY3-2026-12-04`** |
| Approver (field 2) | **Vladan Jotov** |
| Operator (field 3) | **Vladan Jotov** |
| Window (field 4) | **`[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`** — 10:00–10:30 CET; in force in that interval |
| Rollback (field 8) | **`PRE-AUTHORISED`** inside that window, to `52111a8c…7578bf` — and **exercised** at `09:04:42Z` |
| Approval timestamp (field 10) | **`2026-12-04T08:46:05Z`** — as received |
| Bound proposal | `73b252e` / blob `a1d03cbc…060608` / sha256 `892b02a7…00c742` / `243` lines — re-checked before the window |
| The change | the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload |
| Executed | applied `2026-12-04T09:02:38Z`: `e36983eb…3fb937`, `163` lines, `+55/−0`, `@records=0`, `8096=0`, `validate rc=0`, one reload, `MainPID 117984` unchanged, in force `a6e96315…0541`; live for **2 min 4 s** |
| Preconditions | **11 of 11 passed** at `09:02:38Z`, `1 642` s left |
| Verification | **`A6` FAILED** — five chunked `65 537`-byte requests answered `413` with an empty body and **zero** nonce-matching Caddy lines (zero lines of any message); `A1`–`A5` and `A7`–`A9` passed, `18` of `18` edge lines carrying their nonce; `A10` `NOT TESTED`. The `§5.4` checks were not measured — the run stopped at `caps A` |
| Rollback executed | `2026-12-04T09:04:42Z`: `52111a8c…7578bf`, `root:root 644 3214`, `108` lines, `validate rc=0`, one reload, `MainPID` unchanged, `NRestarts 0`; **three** `load complete` lines in the window — one was a no-op (§6.1 of the evidence) |
| Final state | baseline `52111a8c…7578bf`; in force `86e0a26d…074d9`, `3 823` B; `/api/games/*` answers `404` from the node again |
| Evidence | `STEP4B-STAGE3-RETRY3-EVIDENCE.md` |
| Records | untouched; `PROPOSED — NOT APPROVED`; still waits on a Games `PASS` |

**Approved at `2026-12-04T08:46:05Z` for `[2026-12-04T09:00:00Z, 2026-12-04T09:30:00Z)`, executed inside that window at
`09:02:38Z`, and rolled back at `09:04:42Z` as `ROLLED BACK — NOT PASS`.** `A6` failed because the proof the criterion requires
does not exist for chunked framing: the edge refused, five times, and logged nothing at all — so the refusal cannot be
attributed. The fields and timestamps of §8 are untouched by the outcome; what ran, and what it measured, is in the evidence
form. **The approval is spent**: a fourth attempt needs a new reference, a new window, a new approval, and first a decision on
how a chunked edge refusal can be evidenced.
