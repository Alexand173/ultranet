# Approval request — public routing for the Records Service

**`PROPOSED — NOT APPROVED`.** Every field of §8 is `NOT GIVEN`. No reference, no window and no pre-authorisation exists,
and **no host command may be run under this document**. The technical source is `RECORDS-ROUTING-PROPOSAL.md`; this
request does not add to it, it asks for it.

**What is being requested.** One window in which a single `@records` handler is added inside `api.ultranetwork.cc` so
that the Records Service's own paths reach `127.0.0.1:8096` instead of falling to the node's catch-all, followed by one
`systemctl reload caddy`, the matcher tests of §4, and a record.

## 1. Five things this request states plainly, because they decide whether it is safe

| # | Statement |
|---|---|
| 1 | **It must not be executed before a successful Games Stage 3 retry.** Running it first would leave `/internal/v1/anchor` reaching the node for longer and would make the window's behaviour harder to attribute. The dependency is a STOP condition, not a preference — see §2 |
| 2 | **It requires a separate approval and a separate execution window** from the retry, and from every earlier step |
| 3 | **It does not change Games Design A.** The bytes `e36983eb…3fb937`, the matcher, the caps, the upstreams and the handler order are not touched |
| 4 | **It introduces no Records route into the Games matcher.** The three `/api/games/…` paths that belong to Records stay excluded from the Games matcher exactly as Design A wrote them |
| 5 | **It does not route `/internal/v1/anchor` publicly.** That route is the peer endpoint between services (`src/games/records_api.rs:14`, `:43`); it is never proxied, and the `/internal/*` → `respond 404` handler that keeps it unreachable is Design A's, not this change's |

## 2. Dependency on the retry — the STOP that comes first

**Precondition 0, before anything else in the window:** the Games Stage 3 retry has completed with a recorded **`PASS`**.

| Observation at the start of this window | Required |
|---|---|
| Retry verdict in `STEP4B-EVIDENCE.md` | **`PASS`**, with the corrected §3 checks and `+55/−0` recorded |
| Live file | the Design A result `e36983eb…3fb937`, `163` lines |
| `/api/games/*` at the edge | live — the Games route answers, so the two handlers can be told apart in the tests |
| `/internal/v1/anchor` | `404` at the edge — Design A's handler is in force |

**If the retry did not pass, this change does not run.** A rolled-back or stopped retry means the file is back at
`52111a8c…7578bf`; adding `@records` to that baseline is a different change against a different file, and it would have to
be proposed as one — not approved here, and not improvised in a window.

## 3. Exact scope — and nothing else

| | |
|---|---|
| File | `/etc/caddy/Caddyfile`, inside `api.ultranetwork.cc` |
| Added | one `@records` matcher and one `handle @records` block |
| Matcher | `path /api/games/g /api/games/g/* /api/games/registry/* /api/records /api/records/* /api/apps /api/apps/*` — the matcher already validated in `deploy/caddy/api.ultranetwork.cc.games.example:50` |
| Upstream | `127.0.0.1:8096` |
| Body cap | `max_size 32768` — the services' shared 32 KiB, written as a bare integer |
| `Authorization` | **preserved** — it carries a game's API key on result submission. The Games handler strips it; this one must not |
| Stripped | `Cookie`, `CF-Connecting-IP`, `Forwarded`, `X-Forwarded-Host`, `X-Forwarded-Proto`, `X-Real-IP` |
| Transport | `dial_timeout 2s`, `response_header_timeout 20s` |
| CORS | **no header at the edge** — the service owns that decision |
| Untouched | the Games handlers, the verifier handler, `/internal/*`, the catch-all, every other site block |
| Reloads | **one** `systemctl reload caddy`, inside the window |

The paths this handler routes are the ones the source defines, not the ones a guess would supply
(`src/games/records_api.rs:38–68`, `records_v1.rs:43`): `/api/records/status`, `/api/games/g` and its `{id}`,
`{id}/results`, `{id}/proof/{date}`, `{id}/rotate-key`, `/api/games/registry/days/{date}`, `/api/records`,
`/api/records/days/{date}`, `/api/records/v1/…`, `/api/apps`, `/api/apps/{id}`, `/api/apps/{id}/rotate-key`,
`/api/apps/{id}/proof/{date}`.

## 4. Tests this change must pass, and the probe that must precede approval

**Before approval is requested, one non-invasive probe of the deployed Records binary is recorded** — because the source
tree is not evidence of what the running build serves, and the recorded loopback `404`s prove less than they look like
(`RECORDS-ROUTING-PROPOSAL.md` §2.1, §6): `GET /api/records/status`, an unsigned `POST /api/records` and an unsigned
`POST /api/apps` on `8096` must answer something other than `404`, and `GET /api/records/v1/…` establishes whether the
versioned read API is in this build. **A path the service answers `404` is not routed**; the matcher is narrowed to what
the deployment actually serves, and that narrowing is recorded before the owner is asked to approve.

| # | Test | Expected |
|---|---|---|
| 1 | `GET /api/games/g` | answered by **Records**, with `Authorization` reaching it |
| 2 | `POST /api/games/g`, `…/{id}/results`, `…/rotate-key` | Records; `Authorization` **preserved** |
| 3 | `GET /api/games/g/{id}`, `…/{id}/proof/{date}`, `/api/games/registry/days/{date}` | Records |
| 4 | `POST /api/records`, `/api/apps`, `/api/apps/{id}/rotate-key` | Records |
| 5 | `GET /api/records/status`, `/api/records/days/{date}`, `/api/records/v1/…`, `/api/apps/{id}`, `/api/apps/{id}/proof/{date}` | Records |
| 6 | `/api/games/*` paths that are not Records' | unchanged — still answered by **Games** |
| 7 | `/api/recordsXYZ`, `/api/appsXYZ` — near misses | **not** claimed; they must reach the catch-all |
| 8 | `/internal/v1/anchor` | still `404`; Design A's handler untouched |
| 9 | `/api/records` with a body over `32 768` B | `413`, and the service receives no complete over-cap body |
| 10 | Adapted JSON | the records matcher exactly as §3; the **Games matcher unchanged**; catch-all last; **no path claimed twice** |

**STOP, with no change, if:** the retry did not pass; the live file is not `e36983eb…3fb937`; the probe shows a path the
matcher would advertise does not exist; the adapted JSON shows any path claimed by two handlers or the catch-all not last;
`grep -c '8096'` is not the expected count; the Games matcher changed at all; `caddy validate` fails; more than one reload
would be needed; or the step would require a command outside §3.

## 5. Backup and rollback — both requested as accepted procedures

**Backup (field 7).** The canonical copy taken in Stage 1 (`/root/gate2-backup/Caddyfile.20261203T110339Z`) remains the
far reference, and a fresh in-window copy `Caddyfile.pre-records.<STAMP>` is taken and hashed before anything is written.
The write itself is **stage-and-rename**: the new bytes are staged to `/etc/caddy/.Caddyfile.records.<STAMP>.<PID>` in the
same directory, given `root:root 0644`, hashed and echoed, and renamed atomically over the live path — the live file is
never opened for writing.

**Rollback (field 8, pre-authorised by field 9).** `ROLLBACK.md` §1.3 and `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7.1: stage
the post-retry bytes (`e36983eb…3fb937`, **not** the pre-retry baseline) to a temporary file, verify the hash, `mv`, verify
hash/owner/mode/inode, `caddy validate`, exactly one reload. **Rolling back this change must leave the retry in place** —
the correct end state is the file that existed before this window, which is Design A live and Records dark.

## 6. Exclusions — accepted as part of approving

No Games handler change; no `@records` or `8096` in the Games matcher; no `/internal/*` change; no other Caddy change; no
Cloudflare change including `/api/games/*` rate limits; no Records, Games, AppChain or Faucet code; no unit, `games.env`,
credential, binary or database change; no credential, key, fee, wallet or balance change; no `systemctl` other than the
single reload; no deletion of any Gate 2 artefact; no `git push` or merge.

## 7. What this request does not establish

* that Records' own limits, authentication, registry or anchoring behave correctly — they are the service's, unchanged;
* that Gate 2 passes — it does not move the gate row, and `/api/games/*` behaviour is the retry's business, not this
  change's;
* that the matcher is correct because it looks right — correctness is the compiled matcher list of §4 test 10;
* that the deployed binary serves every path in §3 — that is what the probe decides before approval.

## 8. Approval fields — all outstanding

| # | Field | State |
|---|---|---|
| 1 | Change reference for this change | **`NOT GIVEN`** |
| 2 | Platform Owner / approver | **`NOT GIVEN`** |
| 3 | Production operator | **`NOT GIVEN`** |
| 4 | Date, and execution window `[UTC start, UTC end)` with its Europe/Belgrade equivalent | **`NOT GIVEN`** |
| 5 | Explicit approval of the Records routing scope of §3 | **`NOT GIVEN`** |
| 6 | Acceptance of the exclusions of §6 | **`NOT GIVEN`** |
| 7 | Acceptance of the backup and atomic stage-and-rename procedure of §5 | **`NOT GIVEN`** |
| 8 | Rollback pre-authorised inside the window, restoring the post-retry file | **`NOT GIVEN`** |
| 9 | Approval timestamp (UTC) | **`NOT GIVEN`** — to be recorded as stated when given, never reconstructed |

## 9. Status

| Item | Value |
|---|---|
| State | **`PROPOSED — NOT APPROVED`** |
| Reference (field 1) | **`NOT GIVEN`** |
| Approver (field 2) | **`NOT GIVEN`** |
| Operator (field 3) | **`NOT GIVEN`** |
| Window (field 4) | **`NOT GIVEN`** |
| Rollback (fields 8) | **`NOT GIVEN`** |
| Dependency | Games Stage 3 retry **`PASS`** first — §2 |
| The change | one `@records` handler → `127.0.0.1:8096`, cap `32768`, `Authorization` preserved, one reload |

**Order: Games Stage 3 retry first, this change only after it passes.** Nothing here has run, and the host has not been
contacted in preparing it.
