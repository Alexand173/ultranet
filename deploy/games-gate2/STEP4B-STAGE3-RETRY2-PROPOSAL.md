# Proposal — Step 4B Stage 3 retry 2, Design A unchanged, `caps A` restated as a refusal

**`PROPOSED — NOT APPROVED`.** No reference, window, approval or pre-authorisation exists for this change, and **no host
command may be run under this document.** This is a new document, not an amendment: the proposal and the record of the
first retry (`STEP4B-STAGE3-RETRY-PROPOSAL.md`, `STEP4B-STAGE3-RETRY-EVIDENCE.md`) stay exactly as they are.

**The change itself is not re-designed.** The bytes to be applied are the same byte-verified Design A file,
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — additions only, `+55/−0`, no `@records`, nothing
routed to `8096`, the existing catch-all untouched. §2 records why the analysis found **no** technical reason to change
them. What changes is the **acceptance criterion for `caps A`** (§4), and that change is named as a change.

## 1. Where this sits

| | |
|---|---|
| Previous attempt | `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03` — executed `2026-12-03T15:15:42Z`, rolled back `15:20:26Z`, **`ROLLED BACK — NOT PASS`** |
| Why it failed | 11 of 12 checks matched; `caps A` did not — `65 537` B with `Content-Length` answered `502 502 413 413 502` over five repeats where the record expected `413` |
| What this proposal changes | the `caps A` criterion, from *a status code* to *a refusal with a recorded representation*; and the evidence chain for "the body was not processed" |
| What it does not change | the Design A bytes, the matcher, the two caps, the upstreams, the handler order, the exclusions, the rollback procedure, the Records position |
| Live state today | `/etc/caddy/Caddyfile` at the baseline `52111a8c…7578bf`, `3 214` B; `/api/games/*` answers `404` at the edge |
| Records routing | `PROPOSED — NOT APPROVED`, untouched, and still waiting on a Games `PASS` |

The previous window and its pre-authorisation are spent. Nothing in this document can be inferred from them.

## 2. Why Design A's bytes are not changed — the cap ordering, read from the source

The retry's failure looked like a cap defect. It is not: the three service limits and the two edge caps form an ordering
that is deliberate, and the confusing statuses come from **which** component refused.

| Limit | Value | Where | Applies to |
|---|---|---|---|
| `MAX_JSON_BODY_BYTES` | `32 768` | `src/games/api.rs:60` | every Games route that does not declare its own |
| `MAX_EVENT_BODY_BYTES` | `49 152` | `src/games/api.rs:688`, used at `:697` | `POST /api/games/events` |
| `MAX_VERIFIER_SUBMIT_BODY_BYTES` | `2 162 688` | `src/games/api.rs:93–94`, used at `:308` | `POST /api/games/verifiers` |
| Caddy `max_size` on `@games_routes` | `65 536` | installed file line 43 | `/api/games/*` minus the three Records paths |
| Caddy `max_size` on `@games_verifier_submit` | `3 145 728` | installed file line 16 | `POST /api/games/verifiers` |

**The edge cap is looser than every service limit, on purpose, and that ordering is the defect-free part.** The consequence
is measurable in both directions:

* a body between the service limit and the edge cap reaches the service, which refuses it with a **JSON** `413`
  carrying `"code":"payload_too_large"` (`src/games/service.rs:235`, `:270–272`) — the client is told to send less;
* a body above the edge cap is refused by Caddy, which sends **no body** at all.

Measured on 2026-12-03 and consistent with the limits above: `65 530` B on `/api/games/events` answered `413` **by
`127.0.0.1:8095` itself** when called directly, and `32 768` B answered `400` both directly and through Caddy. The
`65 530` figure is above the `49 152` event limit, so that `413` was the service's, not Caddy's — which is precisely the
ambiguity §3.2 addresses.

**Lowering the edge caps to the service values would make things worse, not better.** It would replace the explanatory
JSON `413` with an empty refusal for `49 153`–`65 536` B on events, duplicate a limit the service already enforces, and
change bytes the owner locked. **No technical reason to change Design A was found**, and that finding is recorded rather
than assumed.

## 3. `caps A`, restated as three separate claims

The retry conflated three things. They are separated here, and only the first is the security property.

### 3.1 Refusal — the property

The request is refused: it is not served, no `2xx` or `3xx` is returned, and no Games handler produces a response. This is
what protects the service, and it held on 2026-12-03 under every framing and size that was tried.

### 3.2 Representation — the status code

`413` and `502` are **different HTTP results** and are not aliases of each other. `413` is "the request body is too large";
`502` is "the gateway could not complete the exchange with the upstream". On the `65 536`-cap route, with a body one byte
over, this build produced both, run to run:

```
events     65 537 B  Content-Length   502 502 413 413 502
events    131 072 B  Content-Length   502 413 502
events     65 537 B  chunked          413 413 413 413 413
verifiers 3 145 729 B Content-Length  413 413 413 413 413
```

So the previous expectation — "`413` for both `caps A` rows" — **was not met, and this proposal does not claim it was.**

### 3.3 Non-processing — the evidence chain, corrected

**One argument from the previous record is withdrawn.** It held that `journalctl -u ultranet-games` containing `0` lines
for the window proved the service had not processed the over-cap body. It does not: `src/games` installs no middleware and
no access log — there is no `.wrap(` anywhere under `src/games`, and the only request-path log line is
`api.rs:549`'s `games request failed internally` for an internal failure. A zero-line journal is consistent with **any**
traffic, including traffic that was served. The previous record's conclusion may still be true; that particular argument
does not support it.

**The replacement chain is observable at the response, and it needs a control:**

1. **Control.** A body just under the service's own limit — `49 152` B on events — is parsed and answered by the service
   with its own JSON `400 {"code":"invalid_request", …}`. This proves that "the service answered" is *detectable*; without
   it, the absence of a service answer would prove nothing.
2. **Treatment.** Every over-cap request receives either the service's JSON `413 payload_too_large` (when only the service
   limit is exceeded) or **no body at all** (when the Caddy cap is exceeded). It never receives a `2xx`, and never a
   service-authored JSON body.
3. **Conclusion.** An event that was accepted would have to be answered by the service. No over-cap request received any
   service-authored response, so none was accepted — and the check fails outright if any `2xx` ever appears.

**What is not established.** The `502` is *consistent with* the recorded Caddy error — `readfrom tcp …→127.0.0.1:8095 …
requestbody.errorWritingRequestBody`, i.e. Caddy had begun writing the body upstream and the write aborted — but **no
controlled experiment has yet separated "cap abort" from "upstream reset".** §5's `D` rows exist to make that distinction
without changing anything. Until they run, the cause is a hypothesis and is labelled as one.

## 4. The changed acceptance criterion — stated as a change

| | |
|---|---|
| **Old criterion** (spent) | `caps A` passes when `65 537` B and `3 145 729` B with `Content-Length` both answer **`413`** |
| **New criterion** (this proposal) | `caps A` passes when every over-cap request is **refused**, where *refused* means: status ∈ `{413, 502}`, **empty response body**, **no service-authored JSON**, and **not `2xx`/`3xx`**; five repeats per row, with the observed status set **recorded and never collapsed into one code** |

**Why it is a change and not a re-reading.** The old criterion asserted a code; the new one asserts a property and records
the code. Approving field 5 of the approval request means approving *this* wording, including the admission of `502` — not
the old wording with a footnote.

**Why `502` is admitted without being called a `413`.** A `502` here is a refusal that arrives by the upstream-write path:
the body was not served, and Caddy logged the aborted write. It is admitted **only** on the conditions in the row below.
It is not "a 413 by another name", and the record keeps the two apart everywhere it reports them.

**What still fails the run — no relaxation of the property:**

* any `2xx` or `3xx` on an over-cap request;
* a response body carrying a `"code"` field, i.e. a service-authored answer;
* a `400` on an over-cap request, because that would mean the service read and parsed the body;
* a `413` or `502` **carrying** a service body;
* any status outside `{413, 502}`;
* a `502` with no matching Caddy `requestbody.errorWritingRequestBody` line in the window's journal slice.

## 5. Test matrix — exact where the source fixes the answer, refusal-criterion where it does not

`ASSERT` rows have one expected answer, taken from the source path named beside them. `REFUSAL` rows are judged by §4.
`RECORD` rows are measured and reported, never used as a pass/fail gate.

| ID | Request (against the host, direct to Caddy with `--resolve …:443:127.0.0.1 -k`) | Expected | Kind | Source of the expectation |
|---|---|---|---|---|
| `S1` | `POST /api/games/events`, `49 152` B, `Content-Length`, invalid JSON | `400` + service JSON `invalid_request` | **ASSERT** | `api.rs:697` — declared length is not `> 49 152`, so the body is read and parsed |
| `S2` | `POST /api/games/events`, `49 153` B, `Content-Length` | `413` + service JSON `payload_too_large` | **ASSERT** | `api.rs:697`, `:118–125` declared-length refusal before the body is read |
| `S3` | `POST /api/games/verifiers`, `2 162 689` B, `Content-Length` | `413` + service JSON `payload_too_large` | **ASSERT** | `api.rs:308`, `:93–94` |
| `S4` | `POST /api/games/events`, `65 536` B, `Content-Length` — exactly at the edge cap | `413` + service JSON `payload_too_large` (**not** a Caddy refusal) | **ASSERT** | `65 536` is not `> 65 536`, so Caddy passes it; `65 536 > 49 152`, so the service refuses |
| `E1` | `POST /api/games/events`, `65 537` B, `Content-Length` ×5 | refused; status set recorded (expected mixed) | **REFUSAL** | §4; measured `502 502 413 413 502` |
| `E2` | `POST /api/games/events`, `131 072` B, `Content-Length` ×5 | refused; status set recorded | **REFUSAL** | §4; measured `502 413 502` |
| `E3` | `POST /api/games/events`, `65 537` B, `Transfer-Encoding: chunked` ×5 | refused; `413` expected | **REFUSAL** | §4; measured `413`×5 |
| `E4` | `POST /api/games/verifiers`, `3 145 729` B, `Content-Length` ×5 | refused; `413` expected | **REFUSAL** | §4; measured `413`×5 |
| `E5` | `POST /api/games/events`, `32 769` B … `49 152` B | **not** refused here: the service answers `400` | **ASSERT** | proves the edge cap is not swallowing bodies the service would parse |
| `D1` | `E1` repeated with `--http1.1` | recorded, compared with the HTTP/2 set | **RECORD** | separates framing effects from cap effects |
| `D2` | `E1` at `65 538`, `66 000`, `70 000`, `100 000` B ×3 | recorded; is the `502` window bounded near the cap? | **RECORD** | characterises the split without asserting a cause |
| `D3` | the **full** Caddy error line for each refusal | `requestbody.errorWritingRequestBody`, plus any `read=` byte count | **RECORD** | the previous capture truncated the line at 200 characters |
| `D4` | `journalctl -u ultranet-games` for the window | recorded, and explicitly **not** used as evidence | **RECORD** | §3.3: the service has no access log |

The twelve checks of the previous retry are retained unchanged apart from `caps A`: `status` `200`, `explore` `200` with a
body containing `"success":true` and `"games":[]` and the `economics` object, unknown id `404`, `HEAD` `404`, the eight
CORS captures, `/internal/*` `404` on `GET` and `POST`, the three Records paths still answered by the node, `grid/day` and
`grid/answers` answered by Games, `/api/records` `/api/apps` `/api/validate` `/` unchanged, `+55/−0`, and
`grep -c '@records'` on the live file still `0`.

## 6. Preconditions

All eleven are read from the host **inside the window**, by the host's own clock. No value is carried over from
2026-12-03. `MainPID` values are **recorded** rather than asserted: they are stable only within a run, and a gate that
pinned one across days would fail for a reason that has nothing to do with the change.

| # | Gate | Expected at the start of the window | How it is read |
|---|---|---|---|
| 1 | Window | open by the **host's** clock, with at least `900` s of the window left | `date -u` on the host, against the approved interval |
| 2 | Drift | nothing has moved since the baseline: the live file, the canonical copy and the rehearsal each hash to their recorded value, and the in-force configuration matches gate 8 | `sha256sum`, `stat`, admin API |
| 3 | Live file | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, `root:root 644`, `3 214` B | `sha256sum`, `stat -c '%U:%G %a %s'` |
| 4 | Canonical backup | `/root/gate2-backup/Caddyfile.20261203T110339Z` at `52111a8c…7578bf`, `root:root 644`, `3 214` B | `sha256sum`, `stat` |
| 5 | Rehearsal artefact | `/root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z` at `e36983eb…3fb937`, `4 888` B | `sha256sum`, `stat` |
| 6 | Caddy | `active`, `NRestarts 0`; the `MainPID` in force is recorded and must be unchanged at every later step of the run | `systemctl is-active`, `systemctl show -p MainPID -p NRestarts` |
| 7 | `ultranet-games` | `active` **and** `UnitFileState=enabled` — the historical gate 7 is **inverted**; `disabled` is a STOP, because something unexplained would have changed it | `systemctl is-active`, `systemctl is-enabled` |
| 8 | Admin API | `200`, `3 823` B normalised, `86e0a26d38acc6007136aea25e02a575bb38f6e87021833a2611961e877074d9`; a raw capture is one byte longer because of Caddy's trailing newline | `curl http://127.0.0.1:2019/config/`, hashed with that newline removed |
| 9 | Free space | room for one staged copy (`4 888` B) and one pre-write copy — at least `1 MiB` free on `/etc/caddy` and `/root/gate2-backup` | `df -k` |
| 10 | Pre-write copy | **absent**: `Caddyfile.pre-retry2.<STAMP>` does not yet exist | `ls /root/gate2-backup/Caddyfile.pre-retry2.*` |
| 11 | Leftover staging | **absent**: no `/etc/caddy/.Caddyfile.*` from an earlier run, so its staging cannot be mistaken for this one's | `ls /etc/caddy/.Caddyfile.*` |

**STOP, with no change, if:** any gate fails; the live file is no longer `52111a8c…7578bf`; the canonical copy or the
rehearsal artefact is missing or hashes to something else; the window has less time left than the recording requires; the
staged file would not hash to `e36983eb…3fb937`; `caddy validate` fails; `MainPID` changes; the change would need a command
outside §7; or a second reload becomes necessary.

## 7. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Applied | the reviewed `e36983eb…3fb937` bytes — `163` lines, `+55/−0`, `@records=0`, `8096=0` |
| Method | pre-write copy, stage the reviewed bytes to a temporary file in `/etc/caddy`, `root:root 0644`, hash and mode echoed, atomic `mv -f` over the live path |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Not in scope | any matcher, cap, upstream or handler-order change; `@records`; `8096`; Cloudflare; the unit; `games.env`; credentials; the binary; the database; `systemctl` anything other than the one reload |

## 8. Rollback — the same procedure, unchanged

`STEP4B-STAGE3-APPROVAL-REQUEST.md` §5, exactly as it ran on 2026-12-03 and as it is now written: stage the **canonical**
bytes to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, set `root:root 0644`, echo and verify the SHA-256 **before** the
replacement, rename atomically with `mv -f`, verify hash/owner/mode/inode, run `caddy validate`, and perform **exactly one**
reload. The canonical copy is the restore source and is never promoted or rewritten.

| | |
|---|---|
| Pre-write copy | `/root/gate2-backup/Caddyfile.pre-retry2.<STAMP>` — `cp -a`, compared with `cmp`, hashed, taken before anything is written |
| Restore source | `/root/gate2-backup/Caddyfile.20261203T110339Z`, `52111a8c…7578bf`, `3 214` B |
| Reload budget for the window | **two** in total — one for the write, one for the rollback; neither is a restart |
| Definition of a correct end state | `/api/games/*` answers `404` from the node again, and the in-force configuration is `86e0a26d…074d9`, `3 823` B |

## 9. This retry goes first — the Records change still waits

**Order unchanged: this retry runs first; Records routing runs only after it records `PASS`.** `RECORDS-ROUTING-PROPOSAL.md`
and its approval request are not touched by this document, remain `PROPOSED — NOT APPROVED`, and must not be run against the
baseline if this retry is stopped or rolled back.

## 10. What this proposal does not establish

* that the `502` cannot appear on the `verifiers` row — it did not in five repeats, and §4 admits it if it does, as a
  refusal, while §5 `D1`–`D3` try to explain it;
* that the cause of the `502` is settled — it is a hypothesis supported by one log line, and §3.3 says so;
* that the service has any access log — it does not, which is why the previous journal argument is withdrawn;
* that Cloudflare behaves like the origin — cap checks are made **directly** against Caddy for exactly that reason;
* that Gate 2 completes — the route becomes live, but Records stays unrouted and the gate row moves only on recorded host
  answers.

## 11. Approval fields — all outstanding

| # | Field | State |
|---|---|---|
| 1 | Change reference for this retry | **`NOT GIVEN`** — proposed: `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY2-2026-12-04` |
| 2 | Named approver | **`NOT GIVEN`** |
| 3 | Named operator | **`NOT GIVEN`** |
| 4 | Execution window `[UTC start, UTC end)` | **`NOT GIVEN`** — a suggestion only, not a window in force: `[2026-12-04T09:15:00Z, 2026-12-04T09:45:00Z)` |
| 5 | Approval of §2, §3, §4 and the changed `caps A` criterion | **`NOT GIVEN`** |
| 6 | Acceptance of the exclusions of §7 | **`NOT GIVEN`** |
| 7 | Acceptance of the pre-write copy and rollback of §8 | **`NOT GIVEN`** |
| 8 | Rollback pre-authorised inside the window | **`NOT GIVEN`** |
| 9 | Acceptance of the matrix of §5, including the `RECORD` rows | **`NOT GIVEN`** |
| 10 | Approval timestamp (UTC) | **`NOT GIVEN`** — to be recorded as stated when given, never reconstructed |

**Nothing here is authorised. A reference, a window and an approval are required, and the host has not been contacted in
preparing this document.**
