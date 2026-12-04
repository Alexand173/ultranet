# Approval request V3 — public routing for the Records Service (`@records` → `127.0.0.1:8096`)

> ## `IN FORCE — NOT APPROVED. NO FIELD IS GRANTED. NO WINDOW EXISTS.`
>
> **This document authorises nothing.** Fields 1–10 of §9 are unfilled. It names no date, no window, and no grant, and it
> carries none forward from V2: **no grant is inherited, implied, or revived here.** It is the request in force — the only
> document any Records field may be granted against — and it was made so that the corrected criterion can be decided on, not
> so that anything can be run.

## 0. Why this version exists

V2 §4 `R9` required three near misses — `/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ` — to stay on the **node**,
"with its header". Two of them do. **The third does not, and did not before this change.**

`@games_routes` negates exactly `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*`. `/api/games/registryXYZ` has no
slash after `registry`, so it matches none of the three and falls to `/api/games/*` — **Games**, not the node. This is measured,
not reasoned:

| Evidence | What it shows |
|---|---|
| `artefacts/route-map.md` | `GET /api/games/registryXYZ` → `reverse_proxy 127.0.0.1:8095` in **both** the pre-image and the post-image |
| `records-gate.mjs --state pre` on the host | edge `404`, **without** `access-control-allow-credentials` — so not the node |
| `RECORDS-ROUTING-PREP-REPORT.md` §4 F1 | the full finding and its consequence |

Judged literally, `R9` fails a change that is correct, and a `PASS`-shaped run would have to be recorded as a failure. **That is
a defect in the criterion, not in the routing.** V3 corrects the criterion; the artefact, the scope and the change itself are
untouched.

**V2 stays byte-identical.** It is bound below, named as the document this one supersedes, and never edited. Both files remain.

| Anchor | Value |
|---|---|
| Superseded document | `RECORDS-ROUTING-APPROVAL-REQUEST-V2.md` |
| Git blob | `1b8fdd1a1ebfff49420b60127943afc884ae144d` |
| SHA-256 | `24ad9c14d9a7875ba23602246682b78c3f94dd3e66bea9f98c0e2f34cb0d635e` |
| Lines / bytes | `417` / `34 899` |
| Status of V2 | **`SUPERSEDED`** by this V3 — it stands as `APPROVED — NOT RUN` for a window that expired unused, and **no field may be granted against it** any more |

## 1. Where this sits

| | |
|---|---|
| Games routing | **live** since `2026-12-04T10:03:14Z` under Retry 4 (`EXECUTED — PASS`, `27/27`); `/api/games/*` is answered by the Games service |
| Records service | `active`, listening `127.0.0.1:8096`, **unrouted** — every Records path is answered by the node's catch-all `404` |
| The earlier Records window | `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` — **expired, and `NOT EXECUTED — STOP`** is its recorded outcome |
| This request | carries **nothing** from that window: not the interval, not a grant, not a partial approval |

## 2. Exact scope — and nothing else

**Unchanged from V2 §2.** The change is the artefact below and no other byte.

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside the `api.ultranetwork.cc` block |
| Pre-image | `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — `163` lines, `4 888` B |
| Post-image | **`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`** — `185` lines, `5 698` B |
| Block | `96f4eb312a0c01027f723a36089ebf3d826861620bb75b3702f2b8b36d2c1b53` — `22` lines, `657` B, byte-identical to V2 §2.1 |
| Diff | **`+22/−0`**, one hunk, at the anchor on line 9 |
| Method | pre-write copy, stage, `root:root 0644`, hash echoed, `caddy validate`, atomic `mv -f`, then the post-rename assertions |
| Reloads | **one** `systemctl reload caddy`, after the installed file validates |
| Rollback target | `e36983eb…3fb937` — the **live** file, so a rollback preserves Games routing; never `52111a8c…7578bf` |
| Not in scope | Cloudflare; any unit, `games.env`, credential, binary or database; the node; any application code; any Design A byte; any Games route |

The block is reproduced in V2 §2.1 and is **not** re-quoted here: there is one copy of those bytes, pinned at
`artefacts/records-block.caddyfile`, checked against V2 §2.1 byte for byte by `tools/check-block-matches-doc.py`. Re-quoting it
in V3 would create a second copy that can drift.

## 3. How a response is attributed to a process

**Carried unchanged from V2 §3.** A `404` carrying `access-control-allow-credentials` was answered by the node; a `404` without
it was not. Every edge request carries a fresh `?probe=<16 hex>`, requests are serial, and the loopback `:8096` column is the
comparison. Nothing in this section changes in V3.

## 4. Acceptance criteria — the matrix, with `R9` corrected and `R10` extended

Changes from V2 §4 are marked **▸**. Every other row is V2's, unchanged.

| Row | Request | Pass | Fail |
|---|---|---|---|
| `R1` | `GET /api/records/status` | edge = loopback = the §5.1 baseline JSON, **`200`** | a node `404`, or any disagreement |
| `R2` | `GET /api/games/g` | edge = loopback; the registry listing, not the node | node `404`, disagreement |
| `R3` | `GET /api/games/g/{id}` for one listed id | edge = loopback (`200`, or the service's own `404` shape) | node `404` |
| `R4` | `POST /api/games/g`, `{}`, no key | a service-authored rejection (`400`, `"code":"invalid_request"`), **not** the node | node `404`, or any `2xx` |
| `R5` | `POST /api/records`, `{}`, no key | the §5.1 baseline: `400`, `"code":"invalid_request"` | node `404`, a drifted code, or any `2xx` |
| `R6` | `POST /api/apps`, `{}`, no key | the §5.1 baseline: `400`, `"code":"invalid_request"` | node `404`, a drifted code, or any `2xx` |
| `R7` | `GET /api/games/registry/days/{date}` | edge = loopback | node `404` |
| `R8` | `GET /api/records/v1/status` | edge = loopback; present in this build | node `404`, or a loopback answer differing from `P6`'s recording |
| **▸ `R9`** | near misses **`/api/recordsXYZ`**, **`/api/appsXYZ`** | **still the node, with its header** | either answered by Records — a matcher that swallows it is a defect |
| **▸ `R10`** | `/api/games/*` paths that must not move: `status`, `explore`, `grid/day`, **and `/api/games/registryXYZ`** | **unchanged from their pre-window readings — still Games** | anything moved |
| `R11` | `/internal/v1/anchor`, `GET` and `POST` | **`404`** at the edge, Design A's handler untouched | any other answer |
| `R12` | `POST /api/records` at `32 768` B, then `32 769` B | at the cap: a **service-authored** answer carrying the service's `code`; one byte over: a **refusal** (`413` or `502`, either shape) with no complete over-cap body in the service journal | `2xx` on any over-cap body; an empty edge refusal at exactly the cap; an over-cap body read in full |
| `R13` | design integrity | `+22/−0`, `185` lines, `@records` `2`, `8096` `1`, Design A's `55` lines byte-identical | any other diff |
| `R14` | `caddy adapt` of the installed file | `@records` first, the verifier handler, `@games_routes` **with its three-path negation intact**, `/internal/*`, catch-all last; no path claimed twice | a duplicate claim, a lost negation, or the catch-all not last |

**Why `registryXYZ` moved.** It is not a routing requirement that the change must *achieve* — it is an existing behaviour the
change must **not disturb**, which is what `R10` is for. Putting it in `R9` asked for something that was never true and is not
becoming true. In `R10` it is a comparison against a pre-window reading, and the reading is available: it was measured before
and after during preparation, on both sides of the change.

**What the harness actually implements, stated exactly.** `records-gate.mjs` covers `R1`–`R11` as request rows — `R9`×2
(`/api/recordsXYZ`, `/api/appsXYZ`) and `R10`×4 (`status`, `explore`, `grid/day`, `registryXYZ`) — **plus `R12` as a separate
step, `runR12()`**. `R12` posts a body of exactly `32 768` B and then exactly `32 769` B; requires a **service-authored** answer
at the cap, a **refusal** (`413` or `502`, empty body) above it, and reads `journalctl -u ultranet-records` for both nonces. It
returns `PASS`, `FAIL` or `INCOMPLETE`, and an `INCOMPLETE` `R12` makes the whole run `INCOMPLETE`, never `PASS`. `R13` and `R14`
are static and are covered by `gen_records_artefact.py`, `git diff --numstat` and `route_map.py`, not by the harness.

**`R10` is a comparison against a frozen reading, not a memory.** `artefacts/r10-baseline.json` holds the pre-window values,
captured by `records-gate.mjs --capture` — which is `P7`'s job — and every later run compares against that same file. Each row
is `UNCHANGED`, `MOVED`, `UNAVAILABLE` or `NO-BASELINE`: `MOVED` fails the run, while an unreachable row or a missing baseline
leaves it `INCOMPLETE`. Comparison uses status, origin and content type; body length is recorded but not compared, because it
varies legitimately between requests.

**`grid/answers` is probed and recorded, but it is not a criterion in this request.** It is an extra observation, and an
unexpected answer there is a finding to investigate, not a failing row.

## 5. Preconditions and STOP

**The twelve gates `P0`–`P11` are carried unchanged from V2 §5.2**, with one substitution: **`P9`'s artefact hash is
`eb4f4448…c725b6`** as named in §2, not a hash produced in-window. All other gates keep V2's wording, including `P1`'s live-file
assertion, `P6`'s re-read of the §5.1 probe, `P7`'s frozen pre-window readings, and `P11`'s requirement that the **host's**
clock shows the window open with at least `900` s left.

**STOP, with no change, if** any gate fails; the live file has drifted from `e36983eb…3fb937`; `caddy validate` fails; the
`MainPID` changes; the window has too little time left; a step would need a command outside §2; or a reload beyond the
authorised one becomes necessary.

## 6. Pre-write copy, and the rollback

**Carried unchanged from V2 §6.** The pre-write copy is taken **inside** the window and **before** anything is written, is a
second rollback source, never replaces the canonical Stage 1 copy, and is never promoted to canon.

**The rollback target is `e36983eb…3fb937`** — the live file — because restoring the pre-Games baseline would silently revert
Games routing, which is a different change and is not authorised here.

## 7. Exclusions — accepted only by field 7

**Carried unchanged from V2 §7:** no Cloudflare change; no unit, `games.env`, credential, binary or database change; no
`systemctl enable`, `disable`, `start`, `stop` or `restart`; no `daemon-reload`; no second insertion attempt in the same window;
no deletion of any artefact in `/root/gate2-backup`; no `git push` or merge; no Records routing beyond the exact artefact of §2;
no change to any Games route, cap or matcher.

## 8. What this request does not establish

* that any field will be granted, or that a window will be chosen — **nothing here is scheduled**;
* that the artefact still applies to the host's file when a window opens — `P1` re-reads it, and a drift is a STOP;
* that `R12`'s status is stable — it is a refusal row precisely because `413` and `502` both occur on `2.6.2`;
* that `R9`'s two remaining paths were mis-stated — they were not; their measured behaviour matches V2;
* that Gate 2 completes — this change routes Records; it does not audit what Records returns.

## 9. Approval fields — all ten unfilled

**Every cell below is a slot, not an answer.** No value is carried from V2: the earlier window has expired, and a change of
criterion is a change of what would be granted.

| # | Field | Value |
|---|---|---|
| 1 | Change reference for **this** change | ⌷ — not named |
| 2 | Platform Owner / approver | ⌷ — no one named; naming grants nothing |
| 3 | Production operator | ⌷ — not named |
| 4 | Date and execution window `[UTC start, UTC end)` | ⌷ — **no window proposed** |
| 5 | The same window in Europe/Belgrade | ⌷ — follows field 4, and does not exist before it |
| 6 | Approval of the exact scope of §2, including the artefact | ⌷ — **not granted** |
| 7 | Acceptance of the matrix of §4 and the exclusions of §7 | ⌷ — **not granted; requires a fresh grant because the criterion changed** |
| 8 | Pre-write copy of §6 | ⌷ — **not granted** |
| 9 | Rollback pre-authorisation | ⌷ — **not granted** |
| 10 | Final acceptance and execution authorisation | ⌷ — **not granted**; one run would be required, and none is authorised |

**Fields 6–9 are not carried forward.** Their earlier grant was given for `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` and
expired with it, and **field 7 in particular described a criterion that was wrong** — re-granting it against V3 is a decision
about the corrected `R9`/`R10`, not a renewal of the old text. **Field 10 is not carried forward either**, and it was never
exercised.

A grant of 6–9 would authorise no execution. A window named in 4–5 would authorise nothing until 10 is granted for that exact
interval. **None of that has happened, and this request does not ask for it.**

## 10. Status

| Item | Value |
|---|---|
| State | **`PROPOSED — NOT APPROVED`** — the request in force; V2 superseded |
| Fields 1–3 | **unfilled** |
| Fields 4–5 | **unfilled** — no date, no window |
| Fields 6–10 | **unfilled** — nothing granted, nothing inherited |
| Executed | **no** — nothing has run, and nothing is authorised to |
| Supersedes | `RECORDS-ROUTING-APPROVAL-REQUEST-V2.md` (blob `1b8fdd1a…`, sha256 `24ad9c14…`), **which stays byte-identical** |
| Superseded by | — |
| Preparation behind it | `RECORDS-ROUTING-PREP-REPORT.md`; artefacts under `deploy/games-gate2/artefacts/` |
| Live file today | **`e36983eb…3fb937`**, `163` lines, `@records=0`, `8096=0` — unchanged by this request |

**A request in force is not an approval.** Reading it is not granting it, and naming a field's value here would be a claim on
someone's decision. Every field stays a slot until the owner fills it, and this document stops at the point where that decision
begins.
