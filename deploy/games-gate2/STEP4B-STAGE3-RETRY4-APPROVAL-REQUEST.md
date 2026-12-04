# Approval request — Step 4B Stage 3 retry 4 (`caps A` with refusal, attribution and an unidentified layer)

**`EXECUTED — PASS`.** All ten fields of §8 were granted and the run happened inside the authorised window: the eleven
preconditions passed at `10:03:14Z` with `1 606` s left, the reviewed `e36983eb…3fb937` bytes were applied and validated
(`rc=0`), **one** reload followed with `MainPID 117984` unchanged, and the `caps A` matrix passed **27/27** — `A6` five times as
`Class U`, `A10` `NOT TESTED`. The change is **live** and was not rolled back; **one** of the two authorised reloads was used.
**This approval is spent** and authorises nothing further — no second run, no Records change. **No value was inherited from
Retry 1, Retry 2 or Retry 3.**

**Bound to one exact version of the proposal.** This request is written against `STEP4B-STAGE3-RETRY4-PROPOSAL.md` as it stands:

| Anchor | Value |
|---|---|
| File | `deploy/games-gate2/STEP4B-STAGE3-RETRY4-PROPOSAL.md` |
| Git blob | `5ab175426520d2416b8714dfd93e4ab543da173a` |
| SHA-256 | `c6e86e287ef97fe6fbaa793a943bfa4770b11f390f4a84337bf5746177488290` |
| Lines | `324` |

If the proposal changes, this request no longer describes it and must be re-anchored before any field is granted.

## 1. Where this sits

| | |
|---|---|
| Attempt 1 | `…-STEP4B-2026-12-03` — executed `12:44:43Z`, rolled back `12:48:02Z`, four checks disagreed with the expectations recorded at the time |
| Attempt 2 | `…-STEP4B-STAGE3-RETRY-2026-12-03` — executed `15:15:42Z`, rolled back `15:20:26Z`, `caps A` answered `413`/`502` where `413` alone was recorded |
| Attempt 3 | `…-STEP4B-STAGE3-RETRY2-2026-12-04` — executed `08:30:25Z`, rolled back `08:32:11Z`, `caps A` failed on body shape |
| Attempt 4 | `…-STEP4B-STAGE3-RETRY3-2026-12-04` — executed `09:02:38Z`, rolled back `09:04:42Z`, `A6` failed on attribution: the request was refused and the journal named no layer |
| Live state today | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B, `root:root 644`; Caddy `active`, `MainPID 117984`, `NRestarts 0`; `/api/games/*` answers `404` from the node |
| Service state | `ultranet-games` `active`, `UnitFileState=enabled`; `/api/games/events` refuses above `49 152` B, `/api/games/verifiers` above `2 162 688` B |
| Records routing | `PROPOSED — NOT APPROVED`, **outside this request**, waiting on a Games `PASS` |

## 2. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the reviewed `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` bytes — `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Method | pre-write copy, stage the reviewed bytes in `/etc/caddy`, `root:root 0644`, hash and mode echoed, atomic `mv -f` **to the live path**, then the post-rename assertions of the proposal's §8.2 |
| Reloads | **one** `systemctl reload caddy` for the write, inside the window, after the installed file validates |
| Rollback | the proposal's §8.1, pre-authorised **only if field 9 is granted** |
| Untouched | the existing catch-all and every matcher, cap, upstream and handler order; no `@records`; nothing routed to `8096` |
| Not in scope | Cloudflare; the unit; `games.env`; credentials; the binary; the database; any service or application code; any Design A byte |

**No `systemctl start`, `stop`, `restart` or `enable`, and no `daemon-reload`, appears anywhere in this request.** A step that
would need one is out of scope.

## 3. The classification this request asks to be judged by

`caps A` separates two claims: that the request was **refused**, and which **layer** refused it. Approving this request means
approving that separation, not a relaxation of the refusal rule.

| Class | Status | Body | Proof |
|---|---|---|---|
| **Class E** | `413` or `502` | **empty** | **exactly one** Caddy `requestbody.errorWrapper.Read` journal line whose full `uri` equals the request's URI, nonce included — the edge refused, attributed |
| **Class S** | **`413` and nothing else** | JSON whose `code` is **exactly** `payload_too_large` | the body itself; **both** the exact status **and** the exact code must be observed before this class is recorded |
| **Class U** | `413` or `502` | **empty** | **zero** nonce-matching journal lines of any message, over the whole window. Recorded as **`refused; layer not identified`** — attributed to **neither** Caddy **nor** the service |

**Fails the run:** more than one nonce-matching line on any row; any `2xx`/`3xx` on an over-cap request; `invalid_request` or
`400` on an over-cap request; `payload_too_large` with a status other than `413`; a `502` carrying any body; any status outside
`{413, 502}`; any body that is neither empty nor exactly `payload_too_large`; a line carrying the nonce of `A5`.

**On chunked framing, nothing is categorical.** Removing `Content-Length` removes the service's *pre-read* refusal on a declared
length; it does **not** prevent the service from limiting the body **while reading the stream**. Both layers can refuse a chunked
request, either may answer first, and this request does not claim which. That is why `A6` admits all three classes, classified
**separately for each of its five repeats**.

**Matrix, in one line each:** `A1`, `A2` `400`; `A3`, `A4`, `A9` service `413`; `A5` service `413` with **no** nonce line; `A6`
chunked, each of the five repeats classified on its own as **Class E**, **Class S** or **Class U**; `A7`, `A8` Class E or Class S
with its own proof. `D5` records the journal line count for each `A6` nonce as **RECORD ONLY — never a gate**. **`A10` is
`NOT TESTED`** and is not reported as a pass.

## 4. Preconditions and STOP

The eleven gates of the proposal's §6, re-read from the host **inside the window**, by the host's own clock, with `MainPID`
values recorded rather than asserted.

**STOP, with no change, if:** any gate fails; the live file has drifted from `52111a8c…7578bf`; the canonical copy or the
rehearsal is missing or hashes to something else; the window has less time left than the recording requires; the staged file
would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the request would need a command outside §2; or a
reload beyond the two of §5 becomes necessary.

## 5. Pre-write copy, and the rollback

**Pre-write copy (field 8).** Taken inside the window, before anything is written:
`cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-retry4.<STAMP>`, `cmp` against the source, SHA-256 recorded. It is a
second rollback source; it never replaces the canonical copy and is never promoted to canon.

**Rollback (field 9).** The proposal's §8.1, with the §8.2 guard added after Retry 3: `mv` **names both operands**; immediately
after the rename the live hash must equal the expected hash, with owner, mode and inode printed; a reload is issued only after
`caddy validate` returns `rc=0` **and** that hash assertion passes. The window's **reload budget is two** — one for the write,
one for the rollback. Neither is a restart. The correct end state is `/api/games/*` answering `404` from the node and the in-force
configuration back at `86e0a26d…074d9`, `3 823` B.

## 6. Exclusions — accepted only by field 7

No change to Design A's bytes, matcher, caps, upstreams or handler order; no `@records`; nothing routed to `8096`; no Records
routing of any kind; no Cloudflare change; no unit, `games.env`, credential, binary or database change; no `systemctl enable`,
`disable`, `start`, `stop` or `restart`; no `daemon-reload`; no second insertion attempt in the same window; no deletion of any
artefact in `/root/gate2-backup`; no `git push` or merge.

Records routing is a separate change with its own approval, it remains `PROPOSED — NOT APPROVED`, and it is **not** part of this
request. Nothing here makes its documents part of the approved scope.

## 7. What this request does not establish

* that the window will be run — **field 10 is `NOT GIVEN`** and nothing is scheduled; a grant of 6–9 does not schedule it;
* that `A6` will land in a particular class — Class E, Class S and Class U are all outcomes, and each is a finding;
* that Caddy is the author of any `Class U` refusal — no run under this criterion would claim it;
* the ordering rule behind the `502`/`413` split inside `Class E`, which is characterised, not explained;
* that the Caddy verifier cap can be exercised from outside — `A10` remains `NOT TESTED`;
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Gate 2 completes — the route would become live, Records would stay unrouted.

## 8. Approval fields

**Administrative data — 1 to 5. Grants — all ten fields given; the window is in force for one run.**

| # | Field | Value |
|---|---|---|
| 1 | Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04`** — named, administrative |
| 2 | Platform Owner / Approver | **Vladan Jotov** — named; **grants nothing by being named** |
| 3 | Production Operator | **Vladan Jotov** — named |
| 4 | UTC execution window | **`2026-12-04 10:00–10:30 UTC`** — proposed, `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)`; open and closed by the **host's** clock |
| 5 | Europe/Belgrade execution window | **`2026-12-04 11:00–11:30 CET`** — the same interval, UTC+1 |
| 6 | Approval of exact scope and Design A | **`GRANTED`** `2026-12-04` — the exact scope of §2: the artefact `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` (`163` lines, `+55/−0`, `@records=0`, `8096=0`), applied to `/etc/caddy/Caddyfile` inside the `api.ultranetwork.cc` block, staged in `/etc/caddy`, `root:root 0644`, hash and mode echoed before the atomic `mv -f`, validated from disk, and committed with **one** `systemctl reload caddy`. **No byte of Design A changes**, and nothing outside §2 is included |
| 7 | Acceptance of criteria and exclusions | **`GRANTED`** `2026-12-04` — the `Class E`, `Class S` and `Class U` criteria of §3 exactly as written; the exclusions of §6; `D5` as **`RECORD ONLY`**, never a gate; and `A10` as **`NOT TESTED`**, never reported as a pass. Acceptance includes that a `Class U` result is recorded as **`refused; layer not identified`** and attributes the refusal to neither Caddy nor the service; that `Class S` is recognised only on `413` with `code` exactly `payload_too_large`; that more than one nonce-matching line fails the row as ambiguous; and that **no result is re-judged after the run** |
| 8 | Pre-write copy approval | **`GRANTED`** `2026-12-04` — the pre-write copy `/root/gate2-backup/Caddyfile.pre-retry4.<STAMP>`, taken **inside** the window and **before** anything is written, with `cp -a /etc/caddy/Caddyfile`, verified by `cmp -s` against the source and with its SHA-256 recorded in the evidence form. It is a **second** rollback source: it never replaces the canonical `/root/gate2-backup/Caddyfile.20261203T110339Z`, is never promoted to canon, and is preserved after the run |
| 9 | Rollback preauthorisation | **`GRANTED`** `2026-12-04` — rollback to the baseline `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` from `/root/gate2-backup/Caddyfile.20261203T110339Z`, inside the same window, triggered by **any** of: `caddy validate` returning non-zero; the installed file hashing to anything other than `e36983eb…3fb937`; `MainPID` changing; `NRestarts` rising above `0`; any matrix row failing, including an ambiguous nonce correlation; the window expiring before the run completes; or a step requiring a command outside §2. Procedure: stage to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, hash echoed and verified **before** the replacement, `mv -f` naming **both** operands, post-rename hash assertion **before** any reload, `caddy validate`, and **exactly one** reload. The window's reload budget is **two** in total — one for the write, one for the rollback — and neither is a restart |
| 10 | Final acceptance and execution authorization | **`GRANTED`** `2026-12-04` — **one run** of Retry 4, inside `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)` only, applying the artefact of field 6 under the criteria of field 7, with the pre-write copy of field 8 and the rollback of field 9. **No Records change and no other production change** is authorised. A run outside the interval, or a second run, is not covered |

**Fields 4 and 5 name an interval; they do not grant it. Fields 6–9 are granted; field 10 is not.** Until field 10 is granted,
nothing may be run in that interval, and the grant of 6–9 authorises no execution by itself — running inside the window without
field 10 would be a run nobody authorised.

## 9. Status

| Item | Value |
|---|---|
| State | **`EXECUTED — PASS`** |
| Fields 1–5 | **named** — reference, two roles, window |
| Fields 6–9 | **`GRANTED`** `2026-12-04` and **exercised** |
| Field 10 | **`GRANTED`** `2026-12-04`, **exercised once** — one run, no more |
| Window | **used** `10:03:14Z` → `10:05:12Z`, inside `[10:00:00Z, 10:30:00Z)` |
| Rollback | **pre-authorised** (field 9), **not required and not run** |
| Pre-write copy | **taken** — `/root/gate2-backup/Caddyfile.pre-retry4.20261204T100314Z`, `cmp` clean |
| Executed | `27/27` matrix rows, `0` failures; `A6` `U` ×5; `A10` `NOT TESTED`; **1** reload of 2; `MainPID 117984` unchanged |
| Live file now | **`e36983eb…3fb937`**, `163` lines, `@records=0`, `8096=0` — **live** |
| Evidence | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` |
| Bound proposal | blob `5ab17542…` / sha256 `c6e86e28…` / `324` lines |
| The change | the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload — **unchanged by this request** |
| Records | untouched; `PROPOSED — NOT APPROVED`; outside this request |
| Inherited from earlier attempts | **nothing** — no reference, no window, no grant |

**Approved in full, executed once, and passed.** The run happened inside the granted window, used one of the two authorised
reloads, required no rollback, and the change is live. **This approval is spent**: it authorised that one run and nothing else —
no second run, no rerun inside the remainder of the window, no Records change. What the run measured is in
`STEP4B-STAGE3-RETRY4-EVIDENCE.md`, not here.
