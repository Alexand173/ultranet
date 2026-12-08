# Proposal — public routing for the Records Service

**`PROPOSED — NOT APPROVED`.** No window, no reference, no approval and no host command exists for this change. It is not
part of Step 4B, and it is not authorised by `ULTRANET-GAMES-GATE2-STEP4-2026-12-03`,
`…-STEP4B-2026-12-03`, `…-STEP4B-STAGE3-2026-12-03` or `…-ENABLE-2026-12-03`. Each of those is spent or closed, and none
of them covers `8096`.

**Design A is untouched.** This proposal does not add `@records` or `8096` to the Games matcher, does not change the
negation of the three Records paths, and does not reopen anything locked on 2026-12-03. It is a **separate Caddy change**
on the same site block, with its own scope, its own tests, its own approval and its own rollback.

## 1. The defect, stated without interpretation

`ultranet-records.service` is `active` on `127.0.0.1:8096` (`STEP4B-EVIDENCE.md` §B). The live `api.ultranetwork.cc`
block contains **no `@records` handler and no `8096` upstream** — `grep -c '@records'` and `grep -c '8096'` on the installed
file both read `0` (`STEP4B-EVIDENCE.md` §C.5). Every Records path therefore falls to the untouched catch-all
`reverse_proxy 127.0.0.1:8081` and is answered by the node, which returns `404`:

| Path | On loopback (`8096`) | At the public edge |
|---|---|---|
| `GET /api/games/g` | `200` | **`404`**, carrying the node's own `access-control-allow-credentials` header |
| `GET /api/records` | `404` | **`404`**, node header |
| `GET /api/apps` | `404` | **`404`**, node header |
| `GET /api/games/registry/x` | `404` | **`404`**, node header |

Both columns are measured on 2026-12-03 (`STEP4B-EVIDENCE.md` §B for loopback, §C.5 for the edge). The loopback `404`s on
the three generic paths are **not** evidence that the routes are absent: `/api/records` and `/api/apps` are `POST`-only
routes (`records_api.rs:60`, `:62`), so a `GET` answering `404` is what a working route looks like when asked the wrong
method, and `/api/games/registry/x` does not match the registered `…/days/{date}` shape (`:54`). That ambiguity is exactly
why §6 probes with the right method and rejects nothing on a `404` alone.

This is a routing defect, not a service defect, and it is independent of the Games change: fixing it makes Records
reachable and does not make `/api/games/*` live.

## 2. The route set, taken from the source rather than assumed

`src/games/records_api.rs:38–68` is the authority. `src/games/api.rs:2` says the same in one line: "`/api/records` and
`/api/apps` routes belong to the Records Service".

| Public path | Method | Source |
|---|---|---|
| `/api/records/status` | `GET` | `records_api.rs:42` |
| `/api/games/g` | `GET`, `POST` | `:45`, `:46` |
| `/api/games/g/{id}` | `GET` | `:48` |
| `/api/games/g/{id}/results` | `POST` | `:49` |
| `/api/games/g/{id}/proof/{date}` | `GET` | `:50` |
| `/api/games/g/{id}/rotate-key` | `POST` | `:47` |
| `/api/games/registry/days/{date}` | `GET` | `:54` |
| `/api/records` | `POST` | `:60` |
| `/api/records/days/{date}` | `GET` | `:61` |
| `/api/records/v1/{tail:.*}` | any | `records_v1.rs:43` |
| `/api/apps` | `POST` | `:62` |
| `/api/apps/{id}` | `GET` | `:63` |
| `/api/apps/{id}/rotate-key` | `POST` | `:64` |
| `/api/apps/{id}/proof/{date}` | `GET` | `:65` |

**Never routed:** `/internal/v1/anchor` (`records_api.rs:43`) is the peer endpoint between services — the source says so at
`:14`: "between services (never routed by the reverse proxy; signed, see `peer.rs`)". It must stay unreachable from the
edge, which is what the `/internal/*` → `respond 404` handler does; that handler belongs to Design A and is **not** part of
this proposal.

### 2.1 One thing this proposal cannot yet assert

**Which of these paths the *deployed* binary actually serves is `NOT VERIFIED`.** The route table above is the source
tree's; the host runs `/opt/ultranet-records` or its equivalent, and no current measurement of `/api/records/status`,
`POST /api/records`, `/api/apps/{id}` or `/api/records/v1/…` on `8096` is recorded anywhere in this package. The only
measured records answers are `GET /api/games/g` → `200` and three `404`s that are consistent both with a route that does
not accept that method and with a route that is absent.

Deciding that from here would be guessing. **Precondition 6 below probes for it, without writing anything**, and the
matcher in §4 is not adopted until that probe is recorded.

## 3. The boundary, and why the two matchers are disjoint

Design A's matcher to `8095` is `/api/games/*` **minus** `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`. Those
three are exactly the Records paths under `/api/games/`, and they are excluded **because they belong to Records**
(`STEP4B-EVIDENCE.md` §A.1). The negation was not a workaround; it is the boundary.

This proposal adds the other side of that boundary:

| Matcher | Paths | Upstream |
|---|---|---|
| `@records` (this proposal) | `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`, `/api/records`, `/api/records/*`, `/api/apps`, `/api/apps/*` | `127.0.0.1:8096` |
| Games (Design A, unchanged) | `/api/games/*` minus those three `/api/games/…` paths | `127.0.0.1:8095` |
| Catch-all (unchanged) | everything else | `127.0.0.1:8081` |

No path is claimed twice, and the catch-all stays last and byte-identical. The matcher in the table is not invented here
either — it is the one already reviewed in `deploy/caddy/api.ultranetwork.cc.games.example:50`, which has been validated
and adapted against a real Caddy (`VALIDATION-RESULTS.md`, 72 assertions).

**Disjointness is proven in the adapted JSON, not by position in the file.** `STEP4B-EVIDENCE.md` §A.2 records a naive
handler that looked correct and took `/api/games/g` away from Records on four paths; the fix was the negation, and the
proof was the compiled matcher list. This change carries the same requirement (§6).

## 4. The change, exactly

| | |
|---|---|
| Where | inside `api.ultranetwork.cc`, beside the existing handlers |
| Added | one `@records` matcher, one `handle @records` block |
| Upstream | `127.0.0.1:8096` |
| Body cap | `max_size 32768` — the services' shared 32 KiB limit, written as a bare integer. `32KB` would be 32 000 and would refuse a body the service accepts (`VALIDATION-RESULTS.md`) |
| `Authorization` | **preserved** — it carries a game's API key on result submission. The Games handler strips it; this one must not |
| Stripped | `Cookie`, `CF-Connecting-IP`, `Forwarded`, `X-Forwarded-Host`, `X-Forwarded-Proto`, `X-Real-IP` — the same seven suppressions the reviewed example applies |
| Transport | `dial_timeout 2s`, `response_header_timeout 20s`, as in the example |
| CORS | **no header at the edge.** The service owns the decision; a blanket header would make a wildcard real |
| Not touched | the Games handlers, the verifier handler, `/internal/*`, the catch-all, every other site block |

## 5. Sequencing — decided: the Games retry runs first

**The order is settled: Games Stage 3 retry first, this change only after that retry records `PASS`.** The two orders were
not equivalent, and the one chosen is the one that keeps Design A's bytes untouched and needs no duplicate handler:

| # | Order | Effect |
|---|---|---|
| **A** | **Games retry first, then Records** — **chosen** | After the retry, Design A's `/internal/*` → `404` is in force and the three Records paths answer `404` from the node, which is their pre-change state. This change is then purely additive: it moves those three, plus `/api/records*` and `/api/apps*`, to `8096`, against a file whose Games half is already proven |
| B | Records first, then Games retry — **not chosen** | Records would go live against a baseline that has no Games handler and no `/internal/*` → `404`, so `/internal/v1/anchor` would keep reaching the node until Design A landed. Adding `/internal/*` here as well would duplicate a handler Design A already owns, and narrowing Design A to avoid that is not permitted |

### 5.1 The dependency, as a STOP

**This change does not run unless the Games Stage 3 retry has recorded `PASS`.** If the retry was stopped or rolled back,
the live file is back at `52111a8c…7578bf`, and applying `@records` to that baseline is a *different* change on a different
file — not this one, and not something to improvise inside a window.

The first check of this window is therefore not about `8096` at all: it reads the retry's recorded verdict, the live file's
hash (`e36983eb…3fb937`), that `/api/games/*` answers at the edge, and that `/internal/v1/anchor` is `404` there. Any of
those failing is a **STOP with no change**. The approval that authorises this change is
`RECORDS-ROUTING-APPROVAL-REQUEST.md`, and its §2 carries the same condition.

## 6. Preconditions, STOP criteria and the tests this change must pass

**Preconditions, read inside the window:** the canonical Caddyfile backup at the baseline hash and a fresh in-window
copy; `caddy` `active` with the expected `MainPID` and `NRestarts 0`; the admin-config fingerprint equal to the recorded
baseline; `ultranet-records` `active` with a recorded `MainPID`; `:8096` owned by it; free space for the staged file; and
the window open by the **host's** clock with the reserved time remaining.

**One additional precondition, and it is new: probe the deployed records binary without writing anything.**

| Probe | What it proves | Non-invasive because |
|---|---|---|
| `GET /api/records/status` on `8096` | the generic route family is present | `GET` on a status route creates nothing |
| unsigned `POST /api/records` on `8096` | the route exists and rejects an unauthorised body | it must answer `400`/`401`; a `404` means the route is absent and the matcher must not advertise it |
| unsigned `POST /api/apps` on `8096` | same, for the generic registry route | same |
| `GET /api/records/v1/…` on `8096` | whether the versioned read API is in the deployed build | `GET` only |

**A `404` on any probe is a STOP for that path**: it means the deployed binary does not serve it, and routing a path the
service will `404` would replace one wrong answer with another. The matcher is then narrowed to what the service actually
serves, and that narrowing is recorded before approval — not decided during the window.

**STOP if:** the adapted JSON shows any path claimed by two handlers; the catch-all is not last; `grep -c '8096'` is
anything other than the expected handler count; the Games matcher changed at all; a reload would be needed more than once;
or the change requires anything outside §4.

**Tests, in the rehearsal and again after the reload:**

| # | Check | Expected |
|---|---|---|
| 1 | `GET /api/games/g` | answered by **Records**, `Authorization` reaching it |
| 2 | `POST /api/games/g`, `…/{id}/results`, `…/rotate-key` | Records; `Authorization` preserved, not stripped |
| 3 | `GET /api/games/g/{id}`, `…/{id}/proof/{date}`, `/api/games/registry/days/{date}` | Records |
| 4 | `POST /api/records`, `/api/apps`, `/api/apps/{id}/rotate-key` | Records |
| 5 | `GET /api/records/status`, `/api/records/days/{date}`, `/api/records/v1/…`, `/api/apps/{id}`, `/api/apps/{id}/proof/{date}` | Records |
| 6 | `/api/games/*` paths that are **not** Records' | unchanged — node today, Games when Design A is live |
| 7 | `/api/recordsXYZ`, `/api/appsXYZ` — near-miss paths | **not** claimed: they must reach the catch-all. A prefix matcher that swallows them is a defect |
| 8 | `/internal/v1/anchor` | never routed; `404` once Design A is in force, node `404` before that |
| 9 | `/api/records` with a body over `32 768` B | `413`, and the service receives no complete over-cap body |
| 10 | Adapted JSON | the records matcher exactly as §3; the Games matcher unchanged; catch-all last; no duplicate claims |

## 7. Rollback

Unchanged from the runbook that now describes the mechanism that actually ran: `ROLLBACK.md` §1.3 — stage the canonical
bytes to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, echo and verify the SHA-256 against the
baseline, rename atomically with `mv`, verify hash/owner/mode/inode, `caddy validate`, exactly one reload inside the
window. `404` on every Records path is the correct end state of this rollback: it is where the origin started.

## 8. Exclusions

No Games handler change; no `@records` or `8096` anywhere near the Games matcher; no change to `/internal/*`; no Caddy
change outside this one handler; no Cloudflare change; no Records, Games, AppChain or Faucet code; no credential, key,
fee, wallet or balance change; no `systemctl` command of any kind; no removal of any Gate 2 artefact.

## 9. What this proposal does not establish

* that the deployed records binary serves the routes in §2 — that is what §6's probe decides;
* that Gate 2 passes, or that `/api/games/*` becomes live — it does not;
* that Records' own limits, authentication or anchoring behave correctly — they are the service's, unchanged;
* that the matcher is safe because it is written first — safety is the compiled matcher list, and §6 checks it there.

## 10. Approval fields — all outstanding

| # | Field | State |
|---|---|---|
| 1 | Change reference | **`NOT GIVEN`** |
| 2 | Named approver | **`NOT GIVEN`** |
| 3 | Named operator | **`NOT GIVEN`** |
| 4 | Execution window `[UTC start, UTC end)` | **`NOT GIVEN`** |
| 5 | Explicit approval of §4 and §8 | **`NOT GIVEN`** |
| 6 | Acceptance of the sequencing decision in §5 | **`NOT GIVEN`** |
| 7 | Rollback pre-authorised for the window | **`NOT GIVEN`** |
| 8 | Approval time (UTC) | **`NOT GIVEN`** |

**Nothing here is authorised. The host has not been contacted in preparing it.**
