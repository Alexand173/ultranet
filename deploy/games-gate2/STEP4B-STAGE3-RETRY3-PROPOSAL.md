# Proposal — Step 4B Stage 3 retry 3, Design A unchanged, `caps A` decided by the layer that refused

**`PROPOSED — NOT APPROVED`.** No reference, window, approval or pre-authorisation exists for this change, **no host command
may be run under this document**, and **no approval request has been created** — one is written only after this proposal is
reviewed. The proposal and the records of the first two attempts (`STEP4B-STAGE3-RETRY-PROPOSAL.md`,
`STEP4B-STAGE3-RETRY-EVIDENCE.md`, `STEP4B-STAGE3-RETRY2-PROPOSAL.md`, `STEP4B-STAGE3-RETRY2-EVIDENCE.md`) stay exactly as
they are.

**The change is not re-designed.** The bytes to be applied are the same byte-verified Design A file,
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — additions only, `+55/−0`, no `@records`, nothing
routed to `8096`, the existing catch-all untouched. §3 records why. What changes is the **`caps A` criterion** (§4), because
the one Retry 2 was judged by was self-contradictory — and that contradiction, not the configuration, is what failed.

## 1. Where this sits

| | |
|---|---|
| Attempt 1 | `…-STEP4B-2026-12-03` — executed `12:44:43Z`, rolled back `12:48:02Z`, four checks disagreed with the expectations recorded at the time |
| Attempt 2 | `…-STEP4B-STAGE3-RETRY-2026-12-03` — executed `15:15:42Z`, rolled back `15:20:26Z`, `caps A` answered `413`/`502` where `413` alone was recorded |
| Attempt 3 | `…-STEP4B-STAGE3-RETRY2-2026-12-04` — executed `08:30:25Z`, rolled back `08:32:11Z`, **`caps A` failed on body shape** |
| Why attempt 3 is the informative one | eleven of eleven preconditions passed, the bytes applied cleanly and validated, and the criterion still could not be met — by construction, not by accident (§2) |
| Live state today | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B; `/api/games/*` answers `404` from the node |
| Records routing | `PROPOSED — NOT APPROVED`, untouched, waiting on a Games `PASS` |

Each earlier window and its pre-authorisation is spent. Nothing in this document can be inferred from them.

## 2. What actually failed in Retry 2, stated exactly

Retry 2's criterion had two halves that contradicted each other. The criterion row demanded, for **every** over-cap request,
`status ∈ {413, 502}`, an **empty body**, and **no service-authored JSON**. Its fail list named *“a response body with a
`"code"` field”* and *“a `413` or `502` carrying a service body”*.

But the same request's own `ASSERT` rows expected the **service's** `413` with `payload_too_large` for `49 153` B and
`2 162 689` B, and the proposal explained that a body between the service limit and the edge cap *is* refused by the service
with that JSON. The two classes were treated as one, and the run measured the difference:

| Row | Measured in Retry 2 (`08:31:28Z`, five repeats unless noted) |
|---|---|
| `E1` events `65 537` B, `Content-Length` | `502`/empty, `502`/empty, `502`/empty, `413`+`payload_too_large`, `413`+`payload_too_large` |
| `E2` events `131 072` B, `Content-Length` | `413`+`payload_too_large`, `413`+`payload_too_large`, `502`/empty, `502`/empty, `502`/empty |
| `E3` events `65 537` B, chunked | `413`/empty ×5 |
| `E4` verifiers `3 145 729` B, `Content-Length` | `413`+`payload_too_large` ×5 |

`E3` met the criterion. `E1`, `E2` and `E4` did not — **only** because their bodies were the service's JSON. No `2xx`, no
`3xx`, no `invalid_request` and no `400` appeared on any over-cap request, and no event was accepted.

**Which layer refused is not a detail; it is the whole result.** Two components refuse these requests, and which one answers
depends on who gets there first:

* the **Games service** refuses on the *declared* `Content-Length` **before reading the body** (`src/games/api.rs:118–125`)
  and answers `413` with `{"code":"payload_too_large"}` (`service.rs:235`, `:270–272`);
* **Caddy** refuses when its own `max_size` is exceeded, answers with an **empty body**, and logs
  `requestbody.errorWrapper.Read … HTTP 413: http: request body too large`.

The service's limits are the lower ones on both routes — `49 152` against `65 536` on the Games routes, `2 162 688` against
`3 145 728` on verifier submit — so the service can always answer first when a length is declared. This proposal stops
pretending there is one answer to what “refused” looks like.

## 3. Why the Design A bytes are not changed here

The ordering above is deliberate and is not a defect: the edge cap is looser than every service limit, so a body between the
two reaches the service and receives an explanatory JSON `413` instead of a blank refusal. Lowering the edge caps to the
service values would eliminate that explanation, duplicate a limit the service already enforces, and change bytes the owner
locked.

**One consequence is recorded rather than fixed: the Caddy verifier cap (`3 145 728`) is not reachable from outside.** Any
declared length that exceeds it also exceeds the service limit, and the service answers first — five out of five in Retry 2.
It is a latent guard, not a tested control. §5.2 explains why this proposal does not claim to test it.

Removing that guard, or lowering it, would change Design A's bytes and is **out of scope**: it needs its own reasoning and its
own approval, neither of which is offered here.

## 4. The criterion, rewritten around the refusing layer

`caps A` passes when **every** over-cap request is refused **before JSON parsing**, and each repeat matches one of exactly
two documented shapes, with its proof. The two shapes are **not interchangeable** and are never reported as the same result.

### 4.1 Class E — the edge refused

| | |
|---|---|
| Status | `413` or `502` |
| Body | **empty** — zero bytes |
| Proof required | a Caddy journal line `requestbody.errorWrapper.Read … HTTP 413: http: request body too large` whose **`uri` equals this request's full URI, nonce included**, with **exactly one** such line for that nonce (§5.0). A timestamp window is a bound on the journal slice, never the identity of the request |
| Why an empty body proves the edge | every service-authored response for these routes carries a JSON body with a `code`; an empty body cannot be the service's. The nonce-matched log line confirms it is Caddy's |
| `502` specifically | admitted **only** in this class, **only** with an empty body and exactly one nonce-matching log line. `502` is a gateway failure — *not* a `413` under another name, and not reported as one |

### 4.2 Class S — the service refused

| | |
|---|---|
| Status | `413` |
| Body | a JSON body whose `code` is **exactly** `payload_too_large` |
| Proof required | the body itself; no Caddy `requestbody` line is required, and one may be absent |
| Why this is still a refusal before parsing | the service returns `PayloadTooLarge` on the declared length before it deserialises anything (`api.rs:118–125`); the code is exactly the one that means “send less”, never “what you sent was invalid” |

### 4.3 What fails the run — unchanged in force, sharper in wording

| Failure | Why |
|---|---|
| any `2xx` or `3xx` on an over-cap request | it was served |
| `invalid_request` on an over-cap request | the body **reached parsing** — the one outcome that must never happen |
| `400` on an over-cap request | same reason, by another code |
| `payload_too_large` with a status other than `413` | undocumented shape |
| an empty body with **no** matching Caddy log line | authorship unproven — it would be an unexplained refusal |
| a `502` carrying any body | not a documented shape |
| any status outside `{413, 502}` | not a documented shape |
| any body that is neither empty nor exactly `payload_too_large` | not a documented shape |

**The safety claim this run makes, and the only one:** no over-cap request was served, none reached JSON parsing, and no event
was accepted. The record does **not** claim that the service never received bytes — a journal with no access log cannot show
that (`src/games` installs none), and `D4` below is recorded for completeness only.

## 5. The matrix

Every row is issued **directly against Caddy on the host** (`--resolve api.ultranetwork.cc:443:127.0.0.1 -k`), so Cloudflare
is never in the path. Bodies are `a`-filled, never valid JSON — which is what makes `invalid_request` a meaningful signal.

### 5.0 How an edge refusal is tied to its own request

A `uri` plus a ±2-second window is **not** an identity: two requests to the same route can fall inside one window, and the
window would then prove nothing. The correlation is carried by the request itself.

| Rule | |
|---|---|
| **Serial execution** | one request in flight at a time — no parallelism, no retries, no background traffic from the same harness; the next request starts only after the previous response has been read in full |
| **A nonce in the URI** | every gate and record request carries a unique token in the query string, `?probe=<16 hex>`, freshly generated per request and recorded beside its status and body. The **path is unchanged**, so the path matcher routes exactly as it would without the token |
| **Correlation by equality** | the full `uri` in Caddy's log — path **and** query — must **equal** the request's URI. The journal slice is filtered by the nonce, so a neighbouring request to the same path cannot satisfy it |
| **Exactly one line** | **one** matching line is required. Zero means the edge refusal is unproven and the row **FAILS**; more than one is an ambiguous correlation and the row **FAILS as ambiguous** rather than being decided by inspection |
| **The counter-check** | the row that requires the edge **not** to have refused (`A5`) is proven the same way, by the **absence** of any line carrying its nonce |
| **The time window** | used only to bound the journal slice to the row's execution, never to identify a request |

The nonce is written into the evidence form for every row, so each recorded status can be re-checked against the journal
after the window closes without relying on ordering or timing.

### 5.1 Gate rows

| ID | Limit under test | Expected refusing layer | Allowed status | Allowed body | Required proof | Repeats | PASS / FAIL |
|---|---|---|---|---|---|---|---|
| `A1` | edge cap must **not** intercept a body the service parses — `events` `32 769` B | **service, past the cap, into parsing** | `400` | `invalid_request` | the code itself: proof that parsing is *detectable* | 2 | **PASS** on `400` + `invalid_request`. **FAIL** on any `413`/`502` (the edge intercepted a body it should have passed) |
| `A2` | service event limit, at the limit — `events` `49 152` B | service, parsing | `400` | `invalid_request` | as `A1` | 2 | as `A1` |
| `A3` | service event limit, one byte over — `events` `49 153` B | **service** | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **FAIL** on empty body, another code, or any `2xx` |
| `A4` | service verifier limit, one byte over — `verifiers` `2 162 689` B | **service** | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **FAIL** on empty body or another code |
| `A5` | exactly the edge cap — `events` `65 536` B: the edge must pass it | **service** (`65 536 > 49 152`) | `413` | exactly `payload_too_large` | body code exact, and **no** Caddy `requestbody` line carrying this request's nonce (§5.0) | 2 | **PASS** on `413` + `payload_too_large` + no nonce-matching edge line. **FAIL** on an empty body or a `502` — either would mean the edge refused a body at its own limit |
| `A6` | **the edge cap, with a framing the service cannot pre-refuse** — `events` `65 537` B, `Transfer-Encoding: chunked` | **Caddy (edge)** | `413` or `502` | **empty** | empty body **plus exactly one** Caddy `requestbody` line whose `uri` carries this request's nonce | 5 | **PASS** if all five are empty-bodied, each with exactly one nonce-matching line. **FAIL** on any body, or an empty body with zero matching lines, or more than one |
| `A7` | edge cap exceeded, declared length — `events` `65 537` B, `Content-Length` | **either** — the service may answer first | `413` or `502` | **empty** (Class E) **or** exactly `payload_too_large` (Class S) | Class E needs exactly one nonce-matching Caddy line; Class S needs the exact code | 5 | **PASS** if every repeat is one of the two documented shapes **with its own proof**. **FAIL** on `invalid_request`, any `2xx`/`3xx`, any third body shape, an empty body with zero nonce-matching lines, or an ambiguous match |
| `A8` | edge cap exceeded by more — `events` `131 072` B, `Content-Length` | **either** | `413` or `502` | as `A7` | as `A7` | 5 | as `A7` |
| `A9` | **the Caddy verifier cap — `verifiers` `3 145 729` B** | **service, documented** | `413` | exactly `payload_too_large` | body code exact | 2 | **PASS** on `413` + `payload_too_large`. **This row does not test the edge cap** — see §5.2 |
| `A10` | Caddy verifier cap as an **edge** rejection | — | — | — | — | **0** | **NOT TESTED**, by design — §5.2. Recorded as a limitation, not as a pass |

### 5.2 Why there is no edge-rejection test for the verifier route

A larger `Content-Length` does **not** prove Caddy refused. To claim the edge rejected a verifier submission, three things
would have to hold at once: the status is `413` or `502`; the body is **empty**; and **exactly one** Caddy
`requestbody.errorWrapper.Read` line carries that request's nonce (§5.0). The middle condition is the blocker: any declared
length above `3 145 728` is also
above `2 162 688`, so the service answers first and its JSON body reaches the client — measured five times out of five in
Retry 2. Chunked framing removes the declared length, but then the service stops the stream at its own `2 162 689` while
Caddy's much higher cap is never reached. **No construction available from outside is known to make Caddy refute a verifier
submission first**, so this proposal does not pretend to test it, does not accept “a bigger body” as proof, and records the
edge cap as an unexercised guard.

If that guard is to be proven, it needs a controlled experiment — a stub upstream that reads slowly while Caddy's cap is
lowered on a copy — and that is a different proposal on a different artifact, not this one.

### 5.3 `RECORD` rows — measured, never a gate

| ID | What is measured | Why it is not a gate |
|---|---|---|
| `D1` | `A7` repeated over HTTP/1.1 | separates framing from cap behaviour; Retry 2 saw the mix in both |
| `D2` | `A7` at `65 538`, `66 000`, `70 000`, `100 000` B ×3 | characterises the `502`/`413` split; Retry 2 found no size threshold |
| `D3` | the **full** Caddy error line for every edge refusal — `id`, `ts`, `uri` **including the nonce**, `proto` — captured untruncated, so the correlation of §5.0 can be re-checked afterwards | evidence for Class E |
| `D4` | `journalctl -u ultranet-games` for the window | **not evidence**: the service has no access log |

### 5.4 The checks retained from the previous attempts

Measured after the edge rows, unchanged: `GET /api/games/status` `200`; `GET /api/games/explore` `200` with a body
containing `"success":true`, `"games":[]` and the `economics` object; unknown id `404`; `HEAD /api/games/explore` `404`; the
**eight CORS captures** (approved origin echoed with `vary: Origin`, no credentials, never `*`, an unapproved origin granted
nothing, `204` preflight with `GET, OPTIONS` / `Accept` / `max-age: 600`, and the two `403` refusals); `/internal/*` `404` on
`GET` and `POST`; `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` still answered by the node; `grid/day` and
`grid/answers` answered by Games; `/api/records`, `/api/apps`, `/api/validate` and `/` unchanged; `+55/−0`; `grep -c
'@records'` on the live file `0`.

## 6. Preconditions

Same eleven as `STEP4B-STAGE3-RETRY2-PROPOSAL.md` §6, read from the host **inside the window** by the host's own clock, with
`MainPID` values recorded rather than asserted: window open with ≥ `900` s left; no drift in the three files or the in-force
configuration; the live file at `52111a8c…7578bf`, `root:root 644`, `3 214` B; the canonical copy at the same hash; the
rehearsal at `e36983eb…3fb937`; Caddy `active` and `NRestarts 0`; `ultranet-games` `active` **and** `enabled`; the admin API
`200` with `3 823` B normalised hashing `86e0a26d…074d9`; at least `1 MiB` free; no `Caddyfile.pre-retry3.*`; and no
`/etc/caddy/.Caddyfile.*` left by an earlier run.

**STOP, with no change, if:** any gate fails; the live file has drifted; the canonical copy or the rehearsal is missing or
hashes to something else; the staged file would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the
step would need a command outside §7; or a second reload becomes necessary.

## 7. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the reviewed `e36983eb…3fb937` bytes — `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Method | pre-write copy, stage the reviewed bytes in `/etc/caddy`, `root:root 0644`, hash and mode echoed, atomic `mv -f` |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Not in scope | any matcher, cap, upstream or handler-order change; removing or lowering the Caddy verifier cap; `@records`; `8096`; Cloudflare; the unit; `games.env`; credentials; the binary; the database; any service or application code |

## 8. Rollback — the same procedure, unchanged

`STEP4B-STAGE3-APPROVAL-REQUEST.md` §5: stage the **canonical** bytes to
`/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`, echo and verify the SHA-256 **before** the replacement,
rename atomically with `mv -f`, verify hash/owner/mode/inode, run `caddy validate`, and perform **exactly one** reload.

| | |
|---|---|
| Pre-write copy | `/root/gate2-backup/Caddyfile.pre-retry3.<STAMP>` — `cp -a`, `cmp`, hashed, taken before anything is written |
| Restore source | `/root/gate2-backup/Caddyfile.20261203T110339Z`, `52111a8c…7578bf`, `3 214` B |
| Reload budget for the window | **two** in total — one for the write, one for the rollback; neither is a restart |
| Correct end state | `/api/games/*` answers `404` from the node, and the in-force configuration is `86e0a26d…074d9`, `3 823` B |

## 9. Ordering, unchanged

This retry goes first. Records routing runs only after it records `PASS`; its documents are not touched here and remain
`PROPOSED — NOT APPROVED`.

## 10. What this proposal does not establish

* that the `502`/`413` split inside Class E is explained — it is characterised (`D1`–`D3`), not explained;
* that a nonce is ever ambiguous in practice — if two lines carried the same nonce the run would fail as ambiguous rather
  than pick one (§5.0), and that outcome is recorded, not resolved by inspection;
* that the Caddy verifier cap does anything at all — it cannot be exercised from outside (§5.2);
* that the service never received bytes — unprovable without an access log, and not claimed;
* that Cloudflare behaves like the origin — which is why every row is measured directly against Caddy;
* that Gate 2 completes — the route would become live, but Records stays unrouted.

## 11. Approval fields — none exist

No approval request has been created for this proposal, and no field is filled. When one is written, it needs a new
reference, a new window, a named approver and operator, explicit approval of **§4 as rewritten**, acceptance of §7's
exclusions, the pre-write copy of §8, the rollback pre-authorisation, and acceptance of the matrix in §5 **including the fact
that `A10` is not tested**.

**Nothing here is authorised. The host has not been contacted in preparing this document.**
