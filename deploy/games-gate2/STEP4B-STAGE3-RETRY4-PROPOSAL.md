# Proposal — Step 4B Stage 3 retry 4, Design A unchanged, refusal separated from attribution

**`PROPOSED — NOT APPROVED`.** A reference, a proposed window and two named roles now exist as **administrative data** (§11), and
an approval request exists (`STEP4B-STAGE3-RETRY4-APPROVAL-REQUEST.md`) with fields 1–5 filled and fields 6–10 `NOT GIVEN`.
**No approval, no acceptance and no pre-authorisation exists**, and **no host command may be run under this document**. The
records of the three earlier attempts (`STEP4B-STAGE3-RETRY-PROPOSAL.md`, `STEP4B-STAGE3-RETRY-EVIDENCE.md`,
`STEP4B-STAGE3-RETRY2-PROPOSAL.md`, `STEP4B-STAGE3-RETRY2-EVIDENCE.md`, `STEP4B-STAGE3-RETRY3-PROPOSAL.md`,
`STEP4B-STAGE3-RETRY3-APPROVAL-REQUEST.md`, `STEP4B-STAGE3-RETRY3-EVIDENCE.md`) stay exactly as they are.

**The change is not re-designed.** The bytes to be applied are the same byte-verified Design A file,
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — additions only, `+55/−0`, no `@records`, nothing routed to
`8096`, the existing catch-all untouched. §3 records why. What changes is **the `caps A` criterion** (§4), because Retry 3 proved
that the half of it covering chunked framing demanded evidence that does not exist.

## 1. Where this sits

| | |
|---|---|
| Attempt 1 | `…-STEP4B-2026-12-03` — executed `12:44:43Z`, rolled back `12:48:02Z`, four checks disagreed with the expectations recorded at the time |
| Attempt 2 | `…-STEP4B-STAGE3-RETRY-2026-12-03` — executed `15:15:42Z`, rolled back `15:20:26Z`, `caps A` answered `413`/`502` where `413` alone was recorded |
| Attempt 3 | `…-STEP4B-STAGE3-RETRY2-2026-12-04` — executed `08:30:25Z`, rolled back `08:32:11Z`, `caps A` failed on body shape |
| Attempt 4 | `…-STEP4B-STAGE3-RETRY3-2026-12-04` — executed `09:02:38Z`, rolled back `09:04:42Z`, **`A6` failed on attribution**: the edge refused, and logged nothing |
| Why attempt 4 is the informative one | every other row passed, the proof mechanism worked on `18` of `18` declared-length refusals, and the one failing row fails for a reason no rerun can change |
| Live state today | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B, `root:root 644`; Caddy `active`, `MainPID 117984`, `NRestarts 0`; `/api/games/*` answers `404` from the node |
| Records routing | `PROPOSED — NOT APPROVED`, untouched, waiting on a Games `PASS` |

Each earlier window and its pre-authorisation is spent. Nothing in this document can be inferred from them.

## 2. What Retry 3 established, and what it did not

Every claim below was printed by the run and is recorded in `STEP4B-STAGE3-RETRY3-EVIDENCE.md`; the section is cited beside it.

### 2.1 Established

| # | Finding | Where |
|---|---|---|
| 1 | **Chunked over-cap requests are refused, consistently, and the layer that refused them is unknown.** Five `POST /api/games/events` at `65 537` bytes with `Transfer-Encoding: chunked` each answered `413` with a **zero-byte** body; nothing in the answer or the log names the responder. | §4.1, §5 |
| 2 | **That refusal leaves no log record at all.** The journal from `09:02:00Z` was pulled whole and searched for each of the five nonces: **zero lines of any message, at any level** — not a different message, no line. | §5 |
| 3 | **Declared-length refusals do log, and the nonce correlation works.** `18` `requestbody.errorWrapper.Read` lines existed in the window and **all `18` carried their request's `probe=` uri**, e.g. `uri":"/api/games/events?probe=e2c207d9d278a843"`, `"status":502`, `err_trace "reverseproxy.statusError (reverseproxy.go:1272)"`. | §4.2 `D3` |
| 4 | **Both documented shapes occur on the declared-length rows, each with its own proof.** `A7`: one Class S (`413` + `payload_too_large`), four Class E (`502`, empty, exactly one nonce line). `A8`: three Class S, two Class E. | §4.1 |
| 5 | **The counter-check holds.** `A5` at exactly `65 536` B answered `413` + `payload_too_large` twice, with **zero** nonce-matching lines — the edge passed a body at its own limit. | §4.1 `A5` |
| 6 | **The service limits and the edge caps are ordered as recorded.** `A1`/`A2` (`32 769`, `49 152` B) reach parsing and answer `400 invalid_request`; `A3` (`49 153`) and `A4` (`2 162 689`) answer the service's own `413`. | §4.1 |
| 7 | **No over-cap request was served.** Across `42` requests there was no `2xx`, no `3xx`, no `invalid_request` and no `400` on any over-cap body, and no body other than empty or exactly `payload_too_large`. | §4.1 |
| 8 | **The verifier edge cap remains unreachable.** `A9` at `3 145 729` B answered the service's `413` twice; the edge's own cap was never the refusing layer. | §4.1 `A9`, §8 |
| 9 | **The change applies and reverts cleanly.** `validate rc=0`, one reload, `MainPID 117984` unchanged, `NRestarts 0`; baseline restored with the same signature. | §3, §6 |

### 2.2 Not established

| # | What remains open | Why it matters here |
|---|---|---|
| 1 | **Which layer refused the chunked requests.** Retry 3 established the *shape* of the answer — `413`, zero bytes — and no more. The journal is silent for all five nonces, and an empty body identifies no layer. | This is the whole of §4: a refusal and its attribution are separate claims |
| 2 | That the service never received bytes | Unprovable without an access log, and `D4` is not evidence |
| 3 | The rule behind the `502`/`413` split inside Class E | Characterised by `D1`–`D3`, not explained |
| 4 | That chunked aborts are unlogged generally, rather than on this build | One run, five repeats, no controlled experiment |
| 5 | That the verifier edge cap does anything | `A10` remains `NOT TESTED` |
| 6 | That the checks retained in §5.4 pass on any recent run | Retry 3 stopped at `caps A`; their last measurement is 2026-12-03 |
| 7 | That Cloudflare behaves like the origin | Which is why every row is measured directly against Caddy |

## 3. Why the Design A bytes are not changed here

The ordering is deliberate, not a defect: every edge cap is looser than the service limit beneath it, so a body between the two
reaches the service and receives an explanatory JSON `413` rather than a blank refusal. Changing either number would rewrite
bytes the owner locked, duplicate a limit the service already enforces, and address nothing that failed — Retry 3 did not fail on
a status, a body shape or a cap; it failed on the availability of a log line.

**No matcher, cap, upstream, handler order, service code, unit, environment, credential or database is touched by this
proposal.**

## 4. The criterion: refusal and attribution are two claims

`caps A` asked one question and was answered by evidence of two different kinds. Retry 4 separates them, and a row passes on the
**refusal** claim with the **attribution** claim made as strong as the record supports — never stronger.

| Claim | Question | What proves it | What it does not prove |
|---|---|---|---|
| **R — refusal** | was the request refused? | status ∈ `{413, 502}`; body either **empty** or **exactly** `payload_too_large`; no `2xx`/`3xx`; no `invalid_request`; no `400` | which layer refused |
| **A — attribution** | which layer refused? | **exactly one** Caddy `requestbody.errorWrapper.Read` line whose full `uri` equals this request's URI, nonce included. **Required** on declared-length rows; on a chunked row it is claimed **only** where such a line exists (§4.3) | any claim the log does not name — including “Caddy refused” on a silent row |
| **A-unavailable** | the layer is unidentifiable | recorded as **`layer not identified`**, with the journal evidence for the absence | that Caddy refused |

**Refusal is not attribution.** An empty body is a **shape**, not a signature: it says the response carried no `"code"` field,
and nothing more. It does not name the component that produced it, and on its own it excludes none. A layer is identified only by
evidence that names it — here, a Caddy log line carrying that request's nonce. Three outcomes are possible on any over-cap
request, and they are recorded as three different results:

| Outcome | Body | Nonce-matching Caddy lines | Class | What the record says |
|---|---|---|---|---|
| attributed | empty | **exactly one** | **E** | Caddy refused |
| unattributed | empty | **none**, of any message | **U** | refused; **layer not identified** |
| ambiguous | empty | **more than one** | — | **FAIL** — the correlation is ambiguous and is not decided by inspection |

**Why more than one layer can refuse a chunked body.** Removing `Content-Length` removes the *pre-read* refusal the service makes
on a declared length (`src/games/api.rs:118–125`). It does **not** remove the service's ability to limit the body: a service that
reads as it parses can stop at its own cap **mid-stream** and answer from there. Caddy can also stop mid-stream at its cap. Both
layers are configured to refuse, either may answer, and **the framing does not decide which** — this proposal does not claim it
does.

**Why Class U exists at all.** On a chunked row the log evidence behind Class E is not present for every refusal — Retry 3
measured five chunked refusals and zero lines of any kind. A criterion that failed such a row would be failing the absence of a
record, not the absence of a refusal. The row therefore records what is true: the request was refused, and the responsible layer
is unknown. It is **never** written as “Caddy refused”.

### 4.1 Class E — an empty-bodied refusal with **exactly one** nonce-matching line

| | |
|---|---|
| Status | `413` or `502` |
| Body | **empty** — zero bytes |
| Proof required | **exactly one** Caddy journal line `requestbody.errorWrapper.Read … HTTP 413: http: request body too large` whose full `uri` equals this request's URI, nonce included (§5.0) |
| Report | **Class E** — the edge refused, attributed |
| `502` | admitted only in this class, only with an empty body and exactly one nonce-matching line; **not** a `413` under another name |
| Where it is required | on every **declared-length** row that answers with an empty body (§4.4). On a **chunked** row it is the attributed case; Class U is the unattributed one |

### 4.2 Class S — the service refused

| | |
|---|---|
| Status | **`413` and nothing else** |
| Body | a JSON body whose `code` is **exactly** `payload_too_large` |
| Proof required | the body itself; no Caddy line is required, and one may be absent |
| Report | **Class S** — the service refused, at its own limit |
| Reach | on a declared length, before reading; on a chunked stream, **while reading**. Both are the same class and the same code |

### 4.3 Class U — an empty-bodied refusal with **no** nonce-matching line, on a **chunked** request

| | |
|---|---|
| Status | `413` or `502` |
| Body | **empty** — zero bytes, and therefore no `"code"` field |
| Proof recorded | the empty body, **and** the search of the **whole** window for this request's nonce returning **zero** lines of any message — the count is written into the evidence form |
| Proof of attribution | **none is claimed.** The row is reported as `Class U · layer not identified`, and no sentence about it says which layer answered |
| Journal handling | any line carrying the nonce is recorded verbatim; **zero** lines is the outcome this class records; **more than one** is an ambiguous correlation and the row **fails as ambiguous** |
| Scope | **chunked rows only.** On a declared-length row an empty body with zero lines remains a **FAIL** (§4.4) — there the proof exists, and its absence leaves the refusal unproven |

**What Class U does not assert.** It does not assert that Caddy refused, and it does not assert that the service did not. The
empty body proves the *shape* of the response and nothing about its author. The service's own refusals carry a JSON body, but an
empty body is not proof that the service was not the one that answered — a refusal raised mid-stream can surface through the edge
as an empty response. The layer stays unidentified, and the record says exactly that.

### 4.4 What fails the run — unchanged in force

| Failure | Why |
|---|---|
| any `2xx` or `3xx` on an over-cap request | it was served |
| `invalid_request` on an over-cap request | the body **reached parsing** — the one outcome that must never happen |
| `400` on an over-cap request | same reason, by another code |
| `payload_too_large` with a status other than `413` | undocumented shape |
| an empty body on a **declared-length** row with **no** matching Caddy log line | authorship unproven — the rule Retry 3 applied to every row, kept exactly where the proof exists |
| a `502` carrying any body | not a documented shape |
| any status outside `{413, 502}` | not a documented shape |
| any body that is neither empty nor exactly `payload_too_large` | not a documented shape |
| more than one nonce-matching line on any row | ambiguous correlation |
| a line carrying the nonce of `A5` | the edge refused a body at its own limit |
| the words “the edge refused” against a `Class U` row | attribution is not claimed |

**The safety claim this run makes, and the only one:** no over-cap request was served, none reached JSON parsing, and no event was
accepted. The record does **not** claim that the service never received bytes — a journal with no access log cannot show that.

## 5. The matrix

Every row is issued **directly against Caddy on the host** (`--resolve api.ultranetwork.cc:443:127.0.0.1 -k`), so Cloudflare is
never in the path. Bodies are `a`-filled, never valid JSON — which is what makes `invalid_request` a meaningful signal.

### 5.0 How a refusal is tied to its own request

| Rule | |
|---|---|
| **Serial execution** | one request in flight at a time — no parallelism, no retries, no background traffic from the same harness; the next request starts only after the previous response has been read in full |
| **A nonce in the URI** | every gate and record request carries a unique token, `?probe=<16 hex>`, freshly generated per request and recorded beside its status and body. The **path is unchanged**, so the matcher routes exactly as it would without the token |
| **Correlation by equality** | the full `uri` in Caddy's log — path **and** query — must **equal** the request's URI. The journal slice is filtered by the nonce, so a neighbouring request to the same path cannot satisfy it |
| **A unique nonce, judged on its own** | each request's token is generated fresh and never reused; every repeat is classified **individually** against its own nonce, and a row's verdict is the set of its repeat verdicts — never an aggregate that hides one ambiguous repeat among four clean ones |
| **Empty body + exactly one line → Class E** | the edge refused, attributed to Caddy (§4.1). This is the required outcome on a **declared-length** row that answers with an empty body |
| **Empty body + zero lines → Class U, chunked only** | refused, **layer not identified** (§4.3). On a **declared-length** row the same observation is a **FAIL**, because there the proof exists and its absence leaves the refusal unproven |
| **Empty body + more than one line → FAIL** | on any row, more than one matching line is an ambiguous correlation; the row **FAILS as ambiguous** and is not resolved by inspection |
| **The counter-check** | the row that requires the edge **not** to have refused (`A5`) is proven by the **absence** of any line carrying its nonce |
| **The time window** | used only to bound the journal slice to the row's execution, never to identify a request |
| **Recording** | the nonce, status, body size, code and journal line count are written into the evidence form for **every** row, so each result can be re-checked after the window closes without relying on ordering or timing |

### 5.1 Gate rows

| ID | Limit under test | Refusing layer as recorded | Allowed status | Allowed body | Required proof | Repeats | PASS / FAIL |
|---|---|---|---|---|---|---|---|
| `A1` | edge cap must **not** intercept a body the service parses — `events` `32 769` B | service, into parsing | `400` | `invalid_request` | the code itself: proof that parsing is *detectable* | 2 | **PASS** on `400` + `invalid_request`. **FAIL** on any `413`/`502` |
| `A2` | service event limit, at the limit — `events` `49 152` B | service, parsing | `400` | `invalid_request` | as `A1` | 2 | as `A1` |
| `A3` | service event limit, one byte over — `events` `49 153` B | service | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **FAIL** on empty body, another code, or any `2xx` |
| `A4` | service verifier limit, one byte over — `verifiers` `2 162 689` B | service | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **FAIL** on empty body or another code |
| `A5` | exactly the edge cap — `events` `65 536` B | service | `413` | exactly `payload_too_large` | body code exact, **and no** Caddy line carrying this request's nonce | 2 | **PASS** on `413` + `payload_too_large` + no nonce-matching line. **FAIL** on an empty body, a `502`, or any line carrying the nonce |
| `A6` | **the edge cap, with the declared length removed** — `events` `65 537` B, `Transfer-Encoding: chunked` | **whichever answers**: `E` if exactly one line, `U` if none, `S` if the service stops the stream | `413` or `502` | **empty** (E or U) **or** exactly `payload_too_large` (`S`) | per repeat and per nonce: one line → **E**; zero lines of any message → **U**, recorded as `layer not identified`; exact code → **S**. Every line carrying the nonce is recorded verbatim | 5 | **PASS** if each of the five is classified **E**, **U** or **S** on its **own** nonce and the evidence form states that class. **FAIL** on any other status or body shape, or if any repeat has **more than one** nonce-matching line |
| `A7` | edge cap exceeded, declared length — `events` `65 537` B, `Content-Length` | either — the service may answer first | `413` or `502` | **empty** (Class E, with proof) **or** exactly `payload_too_large` (Class S) | Class E: exactly one nonce-matching line; Class S: the exact code | 5 | **PASS** if every repeat is one of the two documented shapes **with its own proof**. **FAIL** on `invalid_request`, any `2xx`/`3xx`, a third body shape, an empty body with zero nonce-matching lines, or an ambiguous match |
| `A8` | edge cap exceeded by more — `events` `131 072` B, `Content-Length` | either | `413` or `502` | as `A7` | as `A7` | 5 | as `A7` |
| `A9` | the Caddy verifier cap — `verifiers` `3 145 729` B | service, documented | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **This row does not test the edge cap** |
| `A10` | Caddy verifier cap as an **edge** rejection | — | — | — | — | **0** | **NOT TESTED**, by design — §8. Recorded as a limitation, not as a pass |

**The only change to this table against Retry 3 is `A6`'s proof column and its PASS condition.** Every other status, body rule,
repeat count and fail condition is carried over unchanged.

**What `A6` measures now.** It no longer presumes which layer answers a chunked over-cap request. It establishes that the
request is refused, classifies each repeat by the evidence actually available, and names a layer only where a line names it. A
repeat that lands in `S` or `U` is recorded as such and is not discounted — the row's value is that the refusal is proven for a
framing with **no declared length**, where the service's pre-read check cannot fire.

### 5.2 Why there is still no edge-rejection test for the verifier route

Any declared length above `3 145 728` is also above `2 162 688`, so the service answers first and its JSON body reaches the
client — measured five times out of five in Retry 2, twice in Retry 3. Chunked framing removes the declared length, but then the
service stops the stream at its own `2 162 689` while Caddy's much higher cap is never reached. **No construction available from
outside is known to make Caddy refute a verifier submission first**, so this proposal does not pretend to test it and records the
edge cap as an unexercised guard.

If that guard is to be proven, it needs a controlled experiment — a stub upstream that reads slowly while Caddy's cap is lowered
on a copy — and that is a different proposal on a different artifact, not this one.

### 5.3 `RECORD` rows — measured, never a gate

| ID | What is measured | Why it is not a gate |
|---|---|---|
| `D1` | `A7` repeated over HTTP/1.1 | separates framing from cap behaviour; Retry 2 and Retry 3 both saw the mix in both protocols |
| `D2` | `A7` at `65 538`, `66 000`, `70 000`, `100 000` B ×3 | characterises the `502`/`413` split; neither run found a size threshold |
| `D3` | the **full** Caddy error line for every edge refusal — `id`, `ts`, `uri` **including the nonce**, `proto` — captured untruncated, so the correlation of §5.0 can be re-checked afterwards | evidence for Class E |
| `D4` | `journalctl -u ultranet-games` for the window | **not evidence**: the service has no access log |
| `D5` **(new)** | for each `A6` nonce, the **total** journal line count of any message, over the whole window, recorded verbatim | it documents the absence rather than assuming it; it is a record, and `A6` passes or fails on §4.3 alone |

### 5.4 The checks retained from the previous attempts

Measured after the edge rows, unchanged: `GET /api/games/status` `200`; `GET /api/games/explore` `200` with a body containing
`"success":true`, `"games":[]` and the `economics` object; unknown id `404`; `HEAD /api/games/explore` `404`; the **eight CORS
captures** (approved origin echoed with `vary: Origin`, no credentials, never `*`, an unapproved origin granted nothing, `204`
preflight with `GET, OPTIONS` / `Accept` / `max-age: 600`, and the two `403` refusals); `/internal/*` `404` on `GET` and `POST`;
`/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` still answered by the node; `grid/day` and `grid/answers` answered
by Games; `/api/records`, `/api/apps`, `/api/validate` and `/` unchanged; `+55/−0`; `grep -c '@records'` on the live file `0`.

## 6. Preconditions

Same eleven as `STEP4B-STAGE3-RETRY3-PROPOSAL.md` §6, read from the host **inside the window** by the host's own clock, with
`MainPID` values recorded rather than asserted: window open with ≥ `900` s left; no drift in the three files or the in-force
configuration; the live file at `52111a8c…7578bf`, `root:root 644`, `3 214` B; the canonical copy at the same hash; the rehearsal
at `e36983eb…3fb937`; Caddy `active` and `NRestarts 0`; `ultranet-games` `active` **and** `enabled`; the admin API `200` with
`3 823` B normalised hashing `86e0a26d…074d9`; at least `1 MiB` free; no `Caddyfile.pre-retry4.*`; and no `/etc/caddy/.Caddyfile.*`
left by an earlier run.

**STOP, with no change, if:** any gate fails; the live file has drifted; the canonical copy or the rehearsal is missing or hashes
to something else; the staged file would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the step would
need a command outside §7; or a reload beyond the budget of §8 becomes necessary.

## 7. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the reviewed `e36983eb…3fb937` bytes — `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Method | pre-write copy, stage the reviewed bytes in `/etc/caddy`, `root:root 0644`, hash and mode echoed, atomic `mv -f` **to the live path**, then the restore assertion of §8.2 |
| Reloads | **one** `systemctl reload caddy` for the write, inside the window, after the installed file validates |
| Not in scope | any matcher, cap, upstream or handler-order change; removing or lowering the Caddy verifier cap; `@records`; `8096`; Cloudflare; the unit; `games.env`; credentials; the binary; the database; any service or application code |

## 8. Rollback, and the guard Retry 3 lacked

### 8.1 The procedure, unchanged

`STEP4B-STAGE3-APPROVAL-REQUEST.md` §5: stage the **canonical** bytes to
`/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`, echo and verify the SHA-256 **before** the replacement,
rename atomically with `mv -f` **naming both source and destination**, verify hash/owner/mode/inode, run `caddy validate`, and
perform **exactly one** reload.

| | |
|---|---|
| Pre-write copy | `/root/gate2-backup/Caddyfile.pre-retry4.<STAMP>` — `cp -a`, `cmp`, hashed, taken before anything is written |
| Restore source | `/root/gate2-backup/Caddyfile.20261203T110339Z`, `52111a8c…7578bf`, `3 214` B |
| Reload budget for the window | **two** in total — one for the write, one for the rollback; neither is a restart |
| Correct end state | `/api/games/*` answers `404` from the node, and the in-force configuration is `86e0a26d…074d9`, `3 823` B |

### 8.2 The guard Retry 3 did not have

Retry 3's first rollback `mv` was issued without a destination. The live file was not touched, but the script went on to validate
and reload the unchanged file, so the window recorded **three** `load complete` lines against a budget of two
(`STEP4B-STAGE3-RETRY3-EVIDENCE.md` §6.1). This proposal adds three mechanical rules so that the same slip cannot consume a
reload:

| # | Rule |
|---|---|
| 1 | `mv` is written with **both** operands; a shell that fails the move must abort the step (`set -e` on the rename, or an explicit `&&`) |
| 2 | immediately after the rename, the live hash **must equal** the expected hash, and owner, mode and inode are printed; if it does not match, the run **stops without reloading** |
| 3 | a reload is issued only after a validate `rc=0` **and** a hash assertion that the file on disk is the intended one; a reload is never issued to “see what happens” |

## 9. Ordering, unchanged

This retry goes first. Records routing runs only after it records `PASS`; its documents are not touched here and remain
`PROPOSED — NOT APPROVED`.

## 10. What this proposal does not establish

* that `A6` will land in any particular class — a repeat may be `E`, `U` or `S`, and the class is a finding, not a prediction;
  a chunked repeat answered with a `413` carrying exactly `payload_too_large` is the service stopping the stream and is recorded
  as `S`, not as a failure; any body that is neither empty nor exactly that code **does** fail the row;
* that Caddy is the author of any chunked refusal — no run under this criterion would claim it;
* that the `502`/`413` split inside Class E is explained — it is characterised (`D1`–`D3`), not explained;
* that a nonce is ever ambiguous in practice — if two lines carried the same nonce the run would fail as ambiguous rather than pick
  one, and that outcome is recorded, not resolved by inspection;
* that the Caddy verifier cap does anything at all — it cannot be exercised from outside;
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Cloudflare behaves like the origin — which is why every row is measured directly against Caddy;
* that Gate 2 completes — the route would become live, but Records stays unrouted.

## 11. Administrative fields — named, not granted

These are **administrative data** and a **proposed** window. They identify the change, the people and the interval this proposal
would run in. **They are not an approval of production execution**, they grant nothing, and they authorise no host command.

| Field | Value |
|---|---|
| Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY4-2026-12-04`** |
| Platform Owner / Approver | **Vladan Jotov** |
| Production Operator | **Vladan Jotov** |
| Proposed execution window (UTC) | **`2026-12-04 10:00–10:30 UTC`** — `[2026-12-04T10:00:00Z, 2026-12-04T10:30:00Z)` |
| Same window, local | **`2026-12-04 11:00–11:30 CET`** — Europe/Belgrade, UTC+1 |

`STEP4B-STAGE3-RETRY4-APPROVAL-REQUEST.md` carries the same five values as fields 1–5 and leaves fields 6–10 `NOT GIVEN`.
**Nothing is approved by the naming of a reference, a role or a time.** The approval request is the document that would grant the
window, and it grants nothing today.

**Still outstanding, and not implied by anything above:** explicit approval of **§4 as rewritten**, acceptance of §7's
exclusions, the pre-write copy of §8.1, the rollback pre-authorisation, and acceptance of the matrix in §5 **including the fact
that `A10` is not tested and that an `A6` repeat may pass with the refusing layer unidentified**. No value from Retry 1, Retry 2
or Retry 3 is carried forward.

**Nothing here is authorised. The host has not been contacted in preparing this document.**
