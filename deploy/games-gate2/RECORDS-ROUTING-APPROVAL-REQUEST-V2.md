# Approval request — public routing for the Records Service (`@records` → `127.0.0.1:8096`)

**`APPROVED — NOT RUN`.** All ten fields of §9 were given by the owner on **2026-12-04**, bound to the interval recorded in
fields 4–5: 6–9 as grants, 10 as the separate, single-use execution authorisation. **The run did not happen — `NOT EXECUTED —
STOP`**: `P9` had no staged, validated artefact and `P7` had no frozen pre-window readings, so the gates of §5.2 could not pass
and no host write was made. Field 10 is therefore **`GRANTED — UNUSED`**. Every authorisation here **lapses when the interval
expires**. The technical source is `RECORDS-ROUTING-PROPOSAL.md`; this request does not extend it, it asks for it.

**This file is the effective request.** `RECORDS-ROUTING-APPROVAL-REQUEST.md` — blob
`3d0b9a6b50321ffa0a365b543cf5b7c71eec057d`, sha256 `303132b4f2128283e633ce5b1468a9d31f56e62470f1316f173f9c7c133c6005`,
`141` lines, unchanged since `b425234` — is the **superseded draft**: a nine-field approval written for a host on which no
Games route existed yet. It stays in the tree as history and **is not approvable**; this `-V2` file is what a field may be
granted against. It uses the ten-field structure of the request that governed Retry 4, and describes the host as it stands
*after* that run. Nothing was carried across unre-read: every claim below was re-checked against the live file's recorded
state, not against the draft.

**Bound to one exact version of the proposal.**

| Anchor | Value |
|---|---|
| File | `deploy/games-gate2/RECORDS-ROUTING-PROPOSAL.md` |
| Git blob | `00a27a8e3b7cb2a1e31f96e894df2af3cd881cce` |
| SHA-256 | `62aefa7992190af5d0baef0d84290a77569d713ff5df6a112d52a0b2d33181ad` |
| Lines | `202` |

The anchor covers the proposal's technical content — the route set of its §2, the boundary of §3, the handler of §4, the
tests of §6, the rollback of §7 and the exclusions of §8. It does **not** cover its environment description: §1 and
§5.1 of the proposal record the host as measured on 2026-12-03, before the Games route was live. §1 of this request
states the state this change actually meets, and the proposal is **not** edited to match. If the proposal changes, this
request no longer describes it and must be re-anchored before any field is granted.

**What is being requested.** One window in which a single `@records` matcher and one `handle @records` block are added
inside `api.ultranetwork.cc` so that the Records Service's own paths reach `127.0.0.1:8096` instead of falling to the
node's catch-all, followed by one `systemctl reload caddy`, the matrix of §4, and a record.

## 1. Where this sits

Measured state, as at the close of Retry 4 on **2026-12-04T10:05:12Z** — the last verified readings, not live ones.

| | |
|---|---|
| Games route | **`EXECUTED — PASS`** under `…-STEP4B-STAGE3-RETRY4-2026-12-04`; `/api/games/*` is answered by the Games service |
| Live file | `/etc/caddy/Caddyfile` — **`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`**, `4 888` B, `163` lines, `root:root 644`, `@records=0`, `8096=0` |
| Configuration in force | **`a6e96315…0541`**, `5 815` B normalised |
| Caddy | `active`, `MainPID 117984`, `NRestarts 0`, one reload in Retry 4's window |
| `ultranet-records` | `active`, `127.0.0.1:8096`, binary version **`3.0.0`**. `MainPID` is **recorded in the window, never asserted**: `641137` in `GATE2-STATUS.md` §2 is a 2026-12-03 reading, and at `10:21:14Z` the unit was `1107576` with `NRestarts 0` |
| Public Records paths today | **`404` from the node's catch-all**; re-measured unchanged in Retry 4's retained checks, and the node's own `access-control-allow-credentials` header recorded on 2026-12-03 |
| Records documents | **this request** — **`APPROVED — NOT RUN`**; the proposal anchored above |
| Inherited from any Games approval | **nothing** — no reference, no window, no grant, no pre-authorisation |

**The ordering rule is satisfied, and that is all it does.** Records routing was held behind a recorded Games `PASS`;
Retry 4 recorded one. That condition unblocks this change; it does not authorise it, and no byte, field or interval of
any Games approval applies here.

**This change is additive on a file that now carries Design A.** It is not the change the proposal's §5.1 warned about:
that change would have applied `@records` to the pre-retry baseline. This one applies it to `e36983eb…3fb937`, whose
Games half is proven by `27/27` matrix rows. That difference is the whole reason this request waits on `P0` in §5.

## 2. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Insertion point | immediately after the `api.ultranetwork.cc {` opening brace, ahead of the verifier and Games handlers — the order `deploy/caddy/api.ultranetwork.cc.games.example` documents |
| Added | one `@records` matcher and one `handle @records` block, `22` lines, §2.1 |
| Matcher | `path /api/games/g /api/games/g/* /api/games/registry/* /api/records /api/records/* /api/apps /api/apps/*` |
| Upstream | `127.0.0.1:8096` |
| Body cap | `max_size 32768` — the services' shared 32 KiB, written as a bare integer; `32KB` would be 32 000 and would refuse a body the service accepts |
| `Authorization` | **preserved** — no `header_up -Authorization`. It carries a game's API key on result submission, and stripping it makes every submission a `401` (`docs/runbooks/records-service.md` §3) |
| Stripped | `Cookie`, `CF-Connecting-IP`, `Forwarded`, `X-Forwarded-Host`, `X-Forwarded-Proto`, `X-Real-IP` |
| Transport | `import cloudflare-trusted-proxy`, `dial_timeout 2s`, `response_header_timeout 20s` |
| CORS | **no header at the edge.** The service owns that decision |
| Reloads | **one** `systemctl reload caddy`, inside the window, after the installed file validates |
| Untouched | every byte of Design A — matcher, `not path` negation, caps, upstreams, handler order; the `/internal/* → 404` handler; the node catch-all; every other site block |

The paths this handler routes are the ones the source defines, not the ones a guess would supply
(`src/games/records_api.rs:38–68`, `records_v1.rs:43`): `/api/records/status`, `/api/games/g` and its `{id}`,
`{id}/results`, `{id}/proof/{date}`, `{id}/rotate-key`, `/api/games/registry/days/{date}`, `/api/records`,
`/api/records/days/{date}`, `/api/records/v1/…`, `/api/apps`, `/api/apps/{id}`, `/api/apps/{id}/rotate-key`,
`/api/apps/{id}/proof/{date}`. **`/internal/v1/anchor` is not among them** — it is the signed peer route
(`records_api.rs:14`, `:43`), and it stays `404` at the edge under Design A's handler.

### 2.1 The block, verbatim

Whitespace follows the surrounding file (tab-indented, as `deploy/caddy/api.ultranetwork.cc.games.example` writes it).
The artefact is generated from this text, not transcribed by hand; a block that differs by one character is not this
block.

```caddyfile
	# Records service: the registry, the generic record/app routes. /internal/v1/anchor is
	# deliberately absent — it is the signed peer route and stays loopback-only.
	@records path /api/games/g /api/games/g/* /api/games/registry/* /api/records /api/records/* /api/apps /api/apps/*
	handle @records {
		request_body {
			max_size 32768
		}
		reverse_proxy 127.0.0.1:8096 {
			import cloudflare-trusted-proxy
			header_up -Cookie
			header_up -CF-Connecting-IP
			header_up -Forwarded
			header_up -X-Forwarded-Host
			header_up -X-Forwarded-Proto
			header_up -X-Real-IP
			transport http {
				dial_timeout 2s
				response_header_timeout 20s
			}
		}
	}

```

### 2.2 What the result is expected to be — and what is not asserted here

**No post-change hash is stated in this document, and none can be.** The pre-image is the live file, whose bytes are not
held outside the host; the post-image is therefore generated **inside the window** from §2.1 and the live file, and its
SHA-256 is recorded in the evidence form. Publishing a hash computed against a copy this document does not have would be
inventing one.

What **is** fixed, and is checked before any reload:

| Expected | Value |
|---|---|
| Pre-image | `e36983eb…3fb937`, `163` lines, `4 888` B, `root:root 644` |
| `diff -u` | **one hunk, `+22/−0`** — additions only, and the rest of the file verbatim |
| Resulting line count | **`185`** |
| `grep -c '@records'` | `0` → **`2`** — the matcher's name and its use in `handle @records`; not one, and not three |
| `grep -c '8096'` | `0` → **`1`** — the single upstream line |
| Design A's 55 lines | byte-identical, in the same order |

If the generated file does not show `+22/−0` and `185` lines, the artefact is not §2.1 and the run **stops before the
rename**. A different count is not adjusted to; it is reported.

`/internal` appears in the block **only inside a comment** — the word is there to stop a future reader from adding the
peer route, not to route it. The file already carries `/internal/*` from Design A, so neither `internal` count is an
integrity check for this change. The two tokens that are checked, `@records` and `8096`, are checked because nothing else
in the file contains them today.

## 3. How a response is attributed to a process

Routing is the only claim this change makes, so attribution is the criterion. **A `404` on its own proves nothing:**
`/api/records` and `/api/apps` are `POST`-only routes (`records_api.rs:60`, `:62`), so a `GET` answering `404` is what a
working route looks like when asked the wrong method, and `/api/games/registry/x` does not match the registered
`…/days/{date}` shape (`:54`). Nothing in §4 is judged on a `404` alone.

| Observation at the edge | What it proves | What it does not prove |
|---|---|---|
| a `2xx`, or a service-shaped JSON error | the request reached `8096` | — |
| **`502`** | Caddy tried `127.0.0.1:8096` and the connection failed — **the route exists**, the service did not answer | that Records works |
| `404` **carrying the node's `access-control-allow-credentials`** | answered by the **node** — **not routed** | — |
| `404` **without** that header | answered by something that is not the node | which process |
| any status, judged alone | nothing | the layer that produced it |

**The discriminator is the node's header.** The `404`s on these paths carry `access-control-allow-credentials`
(recorded 2026-12-03, `RECORDS-ROUTING-PROPOSAL.md` §1). It is re-confirmed **inside the window** on `/api/validate`, a
node route this change does not touch, before it is used to judge any row; if it is absent there, the rows that depend
on it are `NOT TESTED` rather than passed.

**The service's shapes are measured, not assumed.** §5.1 recorded two of them on loopback: a `200` carrying
`{"success":true,…}` with `cache-control: no-store`, and a `400` carrying
`{"code":"invalid_request","message":…,"success":false}`. A response of either shape came from Records; a bare `404`
carrying the node's header came from the node. Neither is inferred from the other.

**The two-column rule.** Every routed path is requested **twice in the same window** — once at the edge
(`--resolve api.ultranetwork.cc:443:127.0.0.1 -k`) and once on loopback `127.0.0.1:8096` — and the row passes only if the
edge answer **equals** the loopback answer and **differs** from the node's. Equality against a known-good reference is
the proof; a status that merely looks plausible is not.

**`Authorization` is proven differentially, not asserted.** Three captures on `POST /api/games/g/{id}/results`: the edge
with `Authorization: Bearer <invalid>`, loopback **with** the same header, loopback **without** it. The edge answer must
**equal** the loopback-with capture and **differ** from the loopback-without capture. If all three are identical, the
header's arrival is `NOT TESTED` — the service answers a missing key the same way it answers a wrong one
(`records_api.rs:154–167`), so identical captures prove nothing about the header.

## 4. Acceptance criteria — the matrix

| ID | Request | PASS requires | FAIL on |
|---|---|---|---|
| `R1` | `GET /api/records/status` | edge = loopback = the §5.1 baseline JSON, **`200`** | a node `404`, or any disagreement |
| `R2` | `GET /api/games/g` | edge = loopback; the registry listing, not the node | node `404`, disagreement |
| `R3` | `GET /api/games/g/{id}` for one listed id | edge = loopback (`200`, or the service's own `404` shape) | node `404` |
| `R4` | `POST /api/games/g`, body `{}`, no key | a service-authored rejection (`400` with `"code":"invalid_request"`), **not** the node | node `404`, or any `2xx` |
| `R5` | `POST /api/records`, body `{}`, no key | the §5.1 baseline: `400`, `"code":"invalid_request"` | node `404`, a drifted code, or any `2xx` |
| `R6` | `POST /api/apps`, body `{}`, no key | the §5.1 baseline: `400`, `"code":"invalid_request"` | node `404`, a drifted code, or any `2xx` |
| `R7` | `GET /api/games/registry/days/{date}` | edge = loopback | node `404` |
| `R8` | `GET /api/records/v1/status` | edge = loopback; **present in this build** (§5.1) | node `404`, or a loopback answer that differs from the `10:21:14Z` recording at `P6` |
| `R9` | near misses: `/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ` | still the **node**, with its header | any of them answered by Records — a matcher that swallows them is a defect |
| `R10` | `/api/games/*` paths that are not Records': `status`, `explore`, `grid/day` | unchanged from their pre-window readings — still **Games** | anything moved |
| `R11` | `/internal/v1/anchor`, `GET` and `POST` | **`404`** at the edge, Design A's handler untouched | any other answer |
| `R12` | `POST /api/records` at `32 768` B, then at `32 769` B | at the cap: a **service-authored** answer — JSON carrying the service's `code`, not an empty edge refusal, which is the proof the edge passed a body at its own limit; one byte over: a **refusal** (`413` or `502`, either shape — the status is not stable on 2.6.2) and `journalctl -u ultranet-records` shows no complete over-cap body | `2xx` on any over-cap body; an empty edge refusal at exactly the cap; or the service logging an over-cap body read in full |
| `R13` | design integrity | `+22/−0`, `185` lines, `@records` `2`, `8096` `1`, Design A's 55 lines byte-identical | any other diff, including a `+22/−0` that carries a different count of either token |
| `R14` | `caddy adapt` of the installed file | `@records` first, the verifier handler, `@games_routes` **with its three-path negation intact**, `/internal/*`, catch-all last; **no path claimed by two handlers** | a duplicate claim, a lost negation, or the catch-all not last |

`R1`, `R2` and `R10` together are the whole point: Records answers its own paths, and Games answers what it answered
five minutes earlier. A run where Records works and Games regressed is a **FAIL**, not a partial pass.

## 5. Preconditions and STOP

### 5.1 The read-only probe — run, and recorded

The proposal's §2.1 required it before the matcher is adopted: the route table is the **source tree's**, and what the
deployed binary serves had never been measured. It was run on **2026-12-04T10:21:14Z**, on loopback, with **no
`Authorization`** header on any request and a body that cannot be accepted. **Nothing was written:** both `POST`s were
refused at deserialization, before any key comparison or database write.

| Probe on `127.0.0.1:8096` | Status | Answer, as recorded | Decision |
|---|---|---|---|
| `GET /api/records/status` | **`200`** | `{"accepting":true,"anchoring":true,"date":"2026-12-04","held":false,"registry_chain_id":2,"success":true}` | the generic route family exists — `R1` is a live row |
| `POST /api/records`, body `{}` | **`400`** | `{"code":"invalid_request","message":"the request body is not valid: … missing field \`app_id\` …","success":false}` | the generic submit route exists — `R5` is a live row |
| `POST /api/apps`, body `{}` | **`400`** | the same shape, the same `code` | the generic registration route exists — `R6` is a live row |
| `GET /api/records/v1/status` | **`200`** | `{"as_of":"2026-12-04T10:21:15Z","request_id":…,"schema_version":1,"served_chain_ids":[2],"service":{"accepting":true,"anchoring":true,"held":false,"version":"3.0.0"},"success":true}` | the versioned read API **is in this build** — `R8` is a live row |

**No path is narrowed, and the matcher of §2 stands exactly as written.** All four families answer something other than
`404`, so there is nothing to drop from the scope and nothing to decide inside a window.

**What the probe establishes beyond routing.** The deployed binary is **`3.0.0`** and reports itself `accepting`,
`anchoring`, `held:false`, serving registry chain **`2`**. That is the service's own statement at `10:21:14Z`; it does not
establish that any day's root was submitted, included or confirmed — that is the service's business, not this change's.

**What the probe deliberately does not claim.** Validation precedes authentication on both `POST` routes: `{}` is refused
at deserialization with `invalid_request` before any key is compared. So the `400` proves the **route**, not that a wrong
key is refused. `R4`–`R6` judge routing only; whether a well-shaped body without a key is refused is not tested here, and
the §3 differential is what stands behind the `Authorization` claim.

**A stale value this probe corrected.** `GATE2-STATUS.md` §2 carries `MainPID 641137` for `ultranet-records`. At
`10:21:14Z` the unit was `active` with **`MainPID 1107576`**, `NRestarts 0`, one listener on `127.0.0.1:8096`. The `641137`
reading is from 2026-12-03 and is **not** evidence for any window; `P5` records the PID it reads and compares nothing to
that number. It is recorded here rather than corrected there: this request does not edit the status document.

### 5.2 Inside the window — the gates

| # | Gate |
|---|---|
| `P0` | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` records **`PASS`**, and `/api/games/status` answers `200` at the edge |
| `P1` | live file **`e36983eb…3fb937`**, `163` lines, `4 888` B, `root:root 644`, `@records=0`, `8096=0` |
| `P2` | the canonical Stage 1 copy `/root/gate2-backup/Caddyfile.20261203T110339Z` is **present** and hashes `52111a8c…7578bf` — it is **not** this change's rollback source (§6); its presence is the proof that it was never consumed as one |
| `P3` | Caddy `active`, `MainPID 117984`, `NRestarts 0` |
| `P4` | configuration in force `a6e96315…0541`, `5 815` B normalised, admin API `200` |
| `P5` | `ultranet-records` `active`, `MainPID` **recorded in-window** (`1107576` at `10:21:14Z`; the `641137` in older records is stale), `:8096` owned by that PID |
| `P6` | the §5.1 probe re-read in-window, agreeing with the `10:21:14Z` recording — a route that changed its answer, or a `404` that was not one, is a STOP |
| `P7` | the frozen pre-window readings for `R9`, `R10` and `R11` captured, so "unchanged" is a comparison and not a memory |
| `P8` | the node-header discriminator confirmed on `/api/validate` (§3) |
| `P9` | the generated artefact hashes where §2.2 says, `+22/−0`, `185` lines, and `caddy validate` returns `rc=0` |
| `P10` | at least `1 MiB` free; no `/etc/caddy/.Caddyfile.*` left by an earlier run; no `Caddyfile.pre-records.*` already present |
| `P11` | the window is open by the **host's** clock with at least `900` s remaining |

**STOP, with no change, if:** `P0` is not `PASS`; any gate fails; the live file has drifted from `e36983eb…3fb937`;
the artefact is not `+22/−0`/`185` lines; `caddy validate` fails; `MainPID` changes; a reload beyond the budget of §6
becomes necessary; a matcher would be narrowed inside the window rather than before approval; or a step would need a
command outside §2.

## 6. Pre-write copy, and the rollback

**Pre-write copy (field 8).** Taken inside the window, before anything is written:
`cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-records.<STAMP>`, `cmp` against the source, SHA-256
recorded. It must hash **`e36983eb…3fb937`** — a copy that does not is a `P1` failure and stops the run.

**Rollback (field 9) restores `e36983eb…3fb937`, never the baseline.** This is the one place where copying the Games
procedure verbatim would be wrong:

| | |
|---|---|
| Rollback source | the in-window copy, `Caddyfile.pre-records.<STAMP>`, `e36983eb…3fb937`, `163` lines |
| **Not** a rollback source | `/root/gate2-backup/Caddyfile.20261203T110339Z`, `52111a8c…7578bf` — restoring it would **undo Design A** and take `/api/games/*` down as well |
| Procedure | stage to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, hash echoed and verified **before** the replacement, `mv -f` naming **both** operands, post-rename hash assertion **before** any reload, `caddy validate`, then **exactly one** reload |
| Reload budget | **two** in total — one for the write, one for the rollback; neither is a restart |
| Correct end state | `e36983eb…3fb937` live, `@records=0`, `8096=0`, `/api/records` **`404` from the node with its header again**, and `/api/games/*` still answered by Games |

**The three guard rules from Retry 4 §8.2 apply unchanged**, because Retry 3 lost a reload to a `mv` written without a
destination: `mv` names both operands; the live hash is asserted immediately after the rename, before anything else, with
owner, mode and inode printed; and a reload is issued only after validate `rc=0` **and** that assertion passes.

## 7. Exclusions — accepted only by field 7

No change to any Design A byte — matcher, `three-path negation`, caps, upstreams, handler order; no `@records` entry
inside the Games matcher; no `8096` anywhere near it; no change to `/internal/*`; no other Caddy change; no Cloudflare
change, including the rate limits `docs/runbooks/records-service.md` §3 *suggests* — none of those are installed rules
today and this request installs none; no Records, Games, AppChain or Faucet code; no unit, `records.env`, credential,
binary or database change; no credential, key, fee, wallet or balance change; no `systemctl` other than the single
reload — no `enable`, `disable`, `start`, `stop`, `restart` or `daemon-reload`; no removal of any gate 2 artefact; no
`git push` or merge. **No CORS header is added at the edge**; if the service does not emit one, browser clients stay
unable to use these routes, and that is the service's decision, not this change's to make.

## 8. What this request does not establish

* that the deployed binary serves every path in §2 — the §5.1 probe decides, and that narrowing is recorded before approval;
* that Records' own limits, authentication, registry ladder or anchoring behave correctly — they are the service's,
  unchanged by routing;
* that anything is **anchored**: the service reports `anchoring:true` and `registry_chain_id:2` (§5.1), which is its own
  statement about its configuration — not evidence that a day's root was submitted, included or confirmed, and not a
  subject this change alters either way;
* that the origin is reachable only through Cloudflare — this change is measured **directly against Caddy**, so Cloudflare
  is never in the path and nothing is claimed about it;
* that `R12`'s over-cap refusal has a stable status — on Caddy 2.6.2 it is `502` for a declared length and `413` for a
  chunked one, so the row accepts **a refusal**, not a code;
* that Gate 2 completes — this closes the routing half; the service, its limits and its anchoring are a separate subject.

## 9. Approval fields — 1–5 named, 6–10 outstanding

**All ten fields are filled as of `2026-12-04`:** 1–5 named, 6–9 granted, and 10 granted as the separate, single-use
authorisation for one run. Every grant binds to the interval recorded in fields 4–5, **expires with it**, and does not travel to
a new one (§9.1, third rule). **Field 10 was given and not used:** the run stopped at the gates, so the authorisation is
`GRANTED — UNUSED` rather than spent.

| # | Field | State |
|---|---|---|
| 1 | Change reference for **this** change | **`ULTRANET-RECORDS-GATE2-ROUTING-2026-12-04`** — administrative; the date is the **execution day**, never the approval day; Records-specific, not derived from `ULTRANET-GAMES-GATE2-…` |
| 2 | Platform Owner / approver | **Vladan Jotov** — named; **grants nothing by being named** |
| 3 | Production operator | **Vladan Jotov** — named; the same person as field 2, recorded rather than assumed |
| 4 | Date, and execution window `[UTC start, UTC end)` | **`2026-12-04 11:15–11:45 UTC`** — `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`, **30 minutes**, opened and closed by the **host's** clock; **administrative only** — nothing may run in it while fields 6–10 are `NOT GIVEN`; not derived from any Games window |
| 5 | The same window in Europe/Belgrade | **`2026-12-04 12:15–12:45 CET`** — the same interval, Europe/Belgrade (UTC+1), not a second interval |
| 6 | Approval of the exact scope of §2, including the artefact of §2.1 | **`GRANTED`** **2026-12-04** — exactly the text of §9.1 (field 6), bound to `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`; expires with that interval |
| 7 | Acceptance of the matrix of §4 and the exclusions of §7 | **`GRANTED`** **2026-12-04** — exactly the text of §9.1 (field 7), including the gates `P0`–`P11` of §5.2 as mandatory preconditions; bound to the same interval |
| 8 | Pre-write copy of §6 | **`GRANTED`** **2026-12-04** — exactly the text of §9.1 (field 8), `Caddyfile.pre-records.<STAMP>`, required to hash `e36983eb…3fb937`; bound to the same interval |
| 9 | Rollback pre-authorisation | **`GRANTED`** **2026-12-04** — exactly the text of §9.1 (field 9), restoring `e36983eb…3fb937` **from the in-window copy**, never `52111a8c…7578bf`; bound to the same interval, one reload of a budget of two |
| 10 | Final acceptance and execution authorisation | **`GRANTED`** **2026-12-04** — one run, inside `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` only; no Games change and no other production change. **`UNUSED — NOT EXECUTED`**; lapses with the interval |

### 9.1 The granted text of fields 6–9

The four texts below were **granted by the owner on 2026-12-04** — the real date of the grant, given **before** the interval of
fields 4–5 opened — and they are the operative content of §9 rows 6–9. **They are not an execution authorisation:** field 10 is
the separate grant, was given on the same date, and was **not used** (§10). They bind to
`[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` and **lapse when that interval expires**, or if fields 4–5 change (third rule
below), at which point reconfirmation is required.

**Field 6 — granted `2026-12-04`:**

> **`GRANTED`** `2026-12-04` — the exact scope of §2: one `@records` matcher and one `handle @records` block of **`22`
> lines exactly as §2.1**, inserted immediately after the `api.ultranetwork.cc {` opening brace, routing `/api/games/g`,
> `/api/games/g/*`, `/api/games/registry/*`, `/api/records`, `/api/records/*`, `/api/apps` and `/api/apps/*` to
> `127.0.0.1:8096`, with `request_body { max_size 32768 }`, `Authorization` **preserved**, the six listed suppressions, and
> `import cloudflare-trusted-proxy`; staged in `/etc/caddy`, `root:root 0644`, hash and mode echoed **before** an atomic `mv -f`
> naming **both** operands, validated from disk, and committed with **one** `systemctl reload caddy`. The result must show
> **`+22/−0`**, **`185` lines**, `@records` **`2`**, `8096` **`1`**, and Design A's `55` inserted lines **byte-identical**.
> **No post-change hash is approved** — none exists until the file is generated — and the artefact's SHA-256 is recorded in the
> evidence form. Nothing outside §2 is included.

**Field 7 — granted `2026-12-04`:**

> **`ACCEPTED`** `2026-12-04` — the matrix `R1`–`R14` of §4 exactly as written; the attribution rules of §3, including
> that **a `404` alone proves nothing**, that the node's `access-control-allow-credentials` is the discriminator, that every
> routed path is judged against a same-window loopback reading, and that the `Authorization` claim is proven by the three
> captures rather than asserted; the exclusions of §7; and the following four points, which are the ones a reader might
> otherwise take as negotiable: `R12` accepts a **refusal** rather than a status — `413` or `502`, because the status is not
> stable on Caddy 2.6.2 — provided the cap itself passes at `32 768` with a **service-authored** answer; `R9`'s near misses
> (`/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ`) must stay on the **node**, and one of them answered by Records
> fails the run; `R8` may be recorded `NOT TESTED` **only** on probe evidence, never to avoid a failure; **the gates
> `P0`–`P11` of §5.2 as explicit, mandatory preconditions of the run — each read inside the window by the host's clock, with
> `MainPID` recorded rather than asserted, none waivable inside the window, and any failure a STOP with no change**; and **no
> result is re-judged after the run**.

**Field 8 — granted `2026-12-04`:**

> **`GRANTED`** `2026-12-04` — the pre-write copy `/root/gate2-backup/Caddyfile.pre-records.<STAMP>`, taken **inside** the
> window and **before** anything is written, with `cp -a /etc/caddy/Caddyfile`, verified by `cmp -s` against the source, with
> its SHA-256 recorded in the evidence form and **required to equal**
> `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`. A copy that hashes to anything else **stops the run
> before a byte is written**. It is this change's **rollback source** and is preserved after the run; it never replaces the
> canonical `/root/gate2-backup/Caddyfile.20261203T110339Z`, is never promoted to canon, and is never deleted.

**Field 9 — granted `2026-12-04`:**

> **`PRE-AUTHORISED`** `2026-12-04` — rollback to
> `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` **from the in-window copy**
> `Caddyfile.pre-records.<STAMP>`, inside the same window, triggered by **any** of: `caddy validate` returning non-zero; the
> installed file failing §2.2's assertions (`+22/−0`, `185` lines, `@records` `2`, `8096` `1`); `MainPID` changing; `NRestarts`
> rising; any `R` row failing; the window expiring before the run completes; or a step requiring a command outside §2.
> Procedure: stage to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, hash echoed and verified **before** the
> replacement, `mv -f` naming **both** operands, a post-rename hash assertion **before** any reload, `caddy validate`, and
> **exactly one** reload. The window's reload budget is **two** — one for the write, one for the rollback — and neither is a
> restart. **Restoring `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` is explicitly not authorised:** it
> would undo Design A and take `/api/games/*` down with it. Correct end state: `e36983eb…3fb937` live, `@records=0`, `8096=0`,
> `/api/records` `404` from the node **with its header again**, and `/api/games/*` still served by Games.

**Three rules bind any grant made against these texts.**

> Grants for fields 6–9 apply only to the execution interval recorded in fields 4–5 at the moment those grants are given.
> Any subsequent change to either field 4 or field 5 requires explicit reconfirmation of grants 6–9; the grants do not
> transfer automatically to the new interval.

The second rule: **the date of a grant must precede the interval's opening**, because a grant dated after the start of the
window would authorise a period that had already begun. The grants above carry `2026-12-04`, entered while the interval was
still in the future.

**The third rule: expiry ends the authorisations.** Expiry of the interval ends, automatically, every authorisation bound to
it — the grants of fields 6–9 and the single-run authorisation of field 10 alike. **Expiry is treated exactly as a change to
fields 4–5:** a new interval requires a new date and **explicit reconfirmation of any grant given earlier**. Nothing carries
over — there is no retroactive effect, and no authorisation transfers to a later interval. Where no grant has been given there
is nothing to reconfirm, and a new interval may be recorded on its own. **That is no longer this request's position:** grants
6–9 were given on `2026-12-04`, so if this interval expires or changes, those four grants **must be reconfirmed** with a new
date before anything runs.

**The four grants above are the value of §9 rows 6–9** — entered on the owner's instruction, with the real date of the grant.
**Field 10 is not among them:** it is the separate, single-use authorisation for one run, granted on the same date and **left
unused** — granting 6–9 did not imply it, and using it required the gates of §5.2 to pass.

## 10. Status

| Item | Value |
|---|---|
| State | **`APPROVED — NOT RUN`** — all ten fields given `2026-12-04`; **nothing has run**, and every authorisation lapses when the interval expires |
| Reference (field 1) | **`ULTRANET-RECORDS-GATE2-ROUTING-2026-12-04`** — named |
| Approver (field 2) | **Vladan Jotov** — named |
| Operator (field 3) | **Vladan Jotov** — named |
| Window (fields 4, 5) | **named, and the grants are bound to it** — `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`, 30 min, host clock; **nothing ran in it**, and every authorisation lapses when it expires |
| Scope, criteria, pre-write copy, rollback (fields 6–9) | **`GRANTED`** **2026-12-04**, bound to `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` — text of §9.1 |
| Execution authorisation (field 10) | **`GRANTED`** **2026-12-04** — **`UNUSED`**; one run authorised, none made |
| Execution | **`NOT EXECUTED — STOP`** — the run did not begin: `P9` had no staged, validated artefact and `P7` had no frozen pre-window readings; field 8's copy and the `R1`–`R14` harness were not in place. **No host write, no reload, no restart**, and the live file is unchanged at `e36983eb…3fb937` |
| Blocker before approval | **cleared** — the §5.1 probe ran `2026-12-04T10:21:14Z`; all four families present, `0` paths narrowed |
| Dependency | Games `PASS` — **satisfied** by Retry 4; it unblocks, it does not authorise |
| The change | one `@records` handler → `127.0.0.1:8096`, cap `32768`, `Authorization` preserved, `+22/−0`, one reload |
| Rollback target | `e36983eb…3fb937` — the **post-retry** file |
| Bound proposal | blob `00a27a8e…` / sha256 `62aefa79…` / `202` lines |
| Supersedes | the draft at `b425234` — blob `3d0b9a6b…`, not approvable |

**Nothing here is authorised, nothing is scheduled, and the host has not been contacted in preparing it.**
