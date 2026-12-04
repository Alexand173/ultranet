# Approval request — Step 4B Stage 3 retry 4 (`caps A` with refusal, attribution and an unidentified layer)

**`PROPOSED — NOT APPROVED`.** Fields 1–5 of §8 are filled: a **reference**, two **named roles** and a **proposed window**.
Fields 6–10 are **`NOT GIVEN`**. **Nothing is authorised by this document:** no approval of the scope, no acceptance of the
criteria or exclusions, no pre-write copy and no rollback pre-authorisation. **No host command may be run under it**, and the
window is a proposal — a time on a page, not a grant. **No value is inherited from Retry 1, Retry 2 or Retry 3**; every earlier
window and pre-authorisation is spent and authorises nothing here.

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

* that the window will be run — fields 6–10 are `NOT GIVEN` and nothing is scheduled;
* that `A6` will land in a particular class — Class E, Class S and Class U are all outcomes, and each is a finding;
* that Caddy is the author of any `Class U` refusal — no run under this criterion would claim it;
* the ordering rule behind the `502`/`413` split inside `Class E`, which is characterised, not explained;
* that the Caddy verifier cap can be exercised from outside — `A10` remains `NOT TESTED`;
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Gate 2 completes — the route would become live, Records would stay unrouted.

## 8. Approval fields

**Administrative data — 1 to 5. Grants — 6 to 10, none given.**

| # | Field | Value |
|---|---|---|
| 1 | Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04`** — named, administrative |
| 2 | Platform Owner / Approver | **Vladan Jotov** — named; **grants nothing by being named** |
| 3 | Production Operator | **Vladan Jotov** — named |
| 4 | UTC execution window | **`2026-12-04 10:00–10:30 UTC`** — proposed, `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)`; open and closed by the **host's** clock |
| 5 | Europe/Belgrade execution window | **`2026-12-04 11:00–11:30 CET`** — the same interval, UTC+1 |
| 6 | Approval of exact scope and Design A | **`NOT GIVEN`** |
| 7 | Acceptance of criteria and exclusions | **`NOT GIVEN`** |
| 8 | Pre-write copy approval | **`NOT GIVEN`** |
| 9 | Rollback preauthorisation | **`NOT GIVEN`** |
| 10 | Final acceptance and execution authorization | **`NOT GIVEN`** |

**Fields 4 and 5 name an interval; they do not grant it.** Until field 10 is granted, nothing may be run in that interval, and a
later grant of fields 6–9 without field 10 still authorises no execution.

## 9. Status

| Item | Value |
|---|---|
| State | **`PROPOSED — NOT APPROVED`** |
| Fields 1–5 | **named** — reference, two roles, proposed window |
| Fields 6–10 | **`NOT GIVEN`** |
| Window | **proposed only; not in force** |
| Rollback | **not pre-authorised** — field 9 `NOT GIVEN` |
| Pre-write copy | **not approved** — field 8 `NOT GIVEN` |
| Bound proposal | blob `5ab17542…` / sha256 `c6e86e28…` / `324` lines |
| The change | the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload — **unchanged by this request** |
| Records | untouched; `PROPOSED — NOT APPROVED`; outside this request |
| Inherited from earlier attempts | **nothing** — no reference, no window, no grant |

**Nothing is approved. The reference, the two names and the interval are administrative data; the five grants are absent, and
the change is not authorised to run.**
