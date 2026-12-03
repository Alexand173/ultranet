# Approval request — Gate 2, Step 4B: the `/api/games/*` route, re-planned for the installed block

**PENDING APPROVAL — NOT EXECUTED. This document is a request. It authorises nothing and it executed nothing: no host
was contacted while writing it. Every approval-dependent field is `NOT PROVIDED`, and an empty field is not a
signature.** The procedure is `plan-step4b-games-route-revised-20261203_101052.md`.

**Why there is a 4B.** Step 4 was approved under `ULTRANET-GAMES-GATE2-STEP4-2026-12-03` for
`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)` and stopped at Stage 0 at `10:15:09Z` before any write. Every
precondition passed, but the installed `api.ultranetwork.cc` block is 12 lines with a single `reverse_proxy` and no
`@records` handler, so the approved insertion had no position to insert at. The evidence is `STEP4-EVIDENCE.md` §C.1;
that reference is closed and its remaining window deliberately unused.

## 1. What this request is for

One authorised window in which three handler blocks are inserted into `api.ultranetwork.cc` in the installed
Caddyfile, the result is validated, Caddy is reloaded once, and the route is verified through the public edge — so
that `https://api.ultranetwork.cc/api/games/*` reaches the running `ultranet-games` service on `127.0.0.1:8095`.

Nothing else on the host changes. Not the unit, not the service, not `games.env`, not Cloudflare, not the node.

## 2. The decision this approval has to make

The installed file has no records handler, and `127.0.0.1:8096` (`ultranet-records.service`) answers
`GET /api/games/g` with `200` while the edge never routes it. There are two possible changes, and they are not the
same change:

| | **Design A — additions only** *(recommended)* | **Design B — also restore `@records` → `8096`** |
|---|---|---|
| What is inserted | verifier POST, `/api/games/*` → `8095`, `/internal/*` → `404` | the same three, **plus** `@records` → `8096` |
| Existing lines | untouched, byte-identical | the catch-all `reverse_proxy` must be wrapped in `handle { }` — **modified** |
| `/api/games/status`, `/explore` | `200` | `200` |
| `/api/games/g` through the edge | `404` from Games — unchanged status, still unreachable | `200` from Records — fixes a live defect |
| `/api/records`, `/api/apps` | unchanged | routed to Records for the first time |
| Blast radius | the `/api/games/*` and `/internal/*` prefixes | those **plus** every Records path, and `8096` at the edge for the first time |
| Fits this step's approved purpose | yes — the Games route and one reload | no — it is a second change |

**Design A is recommended because Step 4's purpose is the Games route.** Design B is a genuine fix and should be its
own step, with its own window and edge verification: bundling it makes a one-handler change carry an unapproved
routing change, and makes a failure ambiguous about which half caused it.

**Field 8 below records which design is approved.** If B is chosen, the statement must say so explicitly and
acknowledge that the diff will contain a modification, not only additions.

## 3. The change under Design A — exactly

Inserted into `api.ultranetwork.cc` after the opening brace, before the existing `reverse_proxy 127.0.0.1:8081`:

| Block | Contents | Source |
|---|---|---|
| `@games_verifier_submit` + `handle` | `method POST`, `path /api/games/verifiers`, `request_body { max_size 3145728 }`, `reverse_proxy 127.0.0.1:8095` with the snippet import and `header_up` suppressions | `deploy/caddy/api.ultranetwork.cc.games.example` lines 78–100 |
| `handle /api/games/*` | `request_body { max_size 65536 }`, `reverse_proxy 127.0.0.1:8095`, same suppressions, **no method matcher** so `OPTIONS` reaches the service for preflight | same file, lines 109–127 |
| `handle /internal/*` | `respond 404` | same file, lines 130–132 |

The existing eleven lines stay where they are and are not re-indented. The diff against the canonical backup must be
**additions only** — that is check 11 of the plan and the property this request rests on.

**The one risk, settled before the live file is touched.** Caddy 2.6.2 must accept a `handle` group alongside a bare
`reverse_proxy` with the group evaluated first. Stage 2's rehearsal proves it by `validate` and `adapt` on a temporary
copy and by reading the compiled order out of the adapted JSON. If the order is wrong, the window stops; the
fallback — wrapping the catch-all in `handle { }` — is a modification and needs this approval to say so in advance.

## 4. Verification, after one reload

| # | Check | Expected |
|---|---|---|
| 1–5 | `/api/games/status`, `/explore`, body, unknown id, `HEAD` | `200`, `200`, `{"success":true,"games":[]}`, `404` from the service, `200` |
| 6 | CORS, eight captures | approved origin `https://dashboard.ultranetwork.cc` echoed with `vary: Origin`; no credentials header; never `*`; unapproved origin granted nothing; `204` preflight with `GET, OPTIONS` / `Accept` / `max-age: 600`; `403` + `cors_origin_not_allowed`; `403` + `cors_method_not_allowed` |
| 7 | `/internal/*`, `GET` and `POST` | `404` at the edge |
| 8 | `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/registry/*` | unchanged from the pre-change reading; the Records gap is recorded, not introduced |
| 9 | `VALIDATE.md` §9 routes | unchanged |
| 10 | service state | still `active`, still `disabled` |
| 11 | design integrity | the final diff against the canonical backup is additions only |

Body caps: `65 537` B on `/api/games/events`, `3 145 729` B on `/api/games/verifiers`, `32 769` B on `/api/records`
— all `413` at the edge. **The 2 162 688-byte submission is not sent to the live service**; its acceptance stays
unverified in production and is recorded as a limitation.

## 5. Rollback

Restore `/etc/caddy/Caddyfile` from `/root/gate2-backup/Caddyfile.$STAMP`, validate, `systemctl reload caddy`, confirm
`/api/games/*` answers `404` again, and confirm every other route and `ultranet-games` are untouched. **Do not** stop,
restart or disable any service as part of this rollback. **Do not** re-attempt the insertion in the same window.

## 6. Exclusions

This window does not authorise: `systemctl enable` or any persistence change; `daemon-reload`; unit edits; restarting
or stopping any service; any Cloudflare change including `/api/games/*` rate limits; the apex redirect; `games.env`,
credential or binary changes; **Records routing (`@records`, `8096`) unless Design B is the approved design**;
AppChain registration, ownership, fees, tokens or anchoring; wallet, payout, reward or transfer activity; `git push`
or merge.

Accepting these is part of approving the window, and the acceptance is recorded in §8.

## 7. Evidence

A new form, `STEP4B-EVIDENCE.md`, created at execution: approval identity, the pre-change baseline, each stage with
the host's own timestamps, the diff, the adapted order, the bounded journal, the eleven checks, the eight CORS
captures, the three `413` tests, the two limitations, and the rollback record if it is used. A row without evidence
stays `NOT RUN`; an empty rollback section is not a pass — the verdict is the final outcome section.

## 8. Approvals — to be filled

| # | Field | State |
|---|---|---|
| 1 | Change reference (Step 4B's own) | **`NOT PROVIDED`** |
| 2 | Named platform approver | **`NOT PROVIDED`** |
| 3 | Named production operator | **`NOT PROVIDED`** |
| 4 | Approved execution window `[UTC start, UTC end)` | **`NOT PROVIDED`** |
| 5 | Explicit approval of this scope | **`NOT PROVIDED`** |
| 6 | Approval date/time (UTC) | **`NOT PROVIDED`** |
| 7 | Acceptance of the §6 exclusions | **`NOT PROVIDED`** |
| 8 | **Approved design: A (additions only) or B (with `@records`)** | **`NOT PROVIDED`** |

The statement to record, once fields 1–4 and 8 are known:

> I approve Gate 2 Step 4B for the shared `ultranet-games` platform service, under change reference `<field 1>`, for
> the window `<field 4>`, with the scope and the three handler insertions of `STEP4B-APPROVAL-REQUEST.md` §3 as they
> stand at that time, **design `<A|B>`**, the verification of §4, the rollback of §5 and the exclusions of §6.
> Recorded `<date and time, UTC>`.

A bare "approved" approves the document as a document and leaves the window unauthorised.

## 9. What this request does not establish

Gate 2 PASS: the service stays `disabled`, so a reboot leaves the route pointing at a dead upstream until Step 5. It
does not fix the Records routing gap, which stays open as a recorded defect unless Design B is chosen. It does not
enable anything, does not touch Cloudflare, does not fund the payout wallet, and does not extend to any later step.

## 10. Sign-off

| Item | Value |
|---|---|
| Approving authority | UltraNet platform / production infrastructure — not a game owner |
| Approved by | **`NOT PROVIDED`** |
| Named production operator | **`NOT PROVIDED`** |
| Change reference | **`NOT PROVIDED`** |
| Window (UTC start / end) | **`NOT PROVIDED`** |
| Approved design | **`NOT PROVIDED`** |
| Approval statement recorded | **`NOT PROVIDED`** |
| Execution status | **`NOT EXECUTED`** |
| Prepared | 2026-12-03, after the Step 4 STOP at Stage 0 |

**Prepared 2026-12-03. Nothing here has run and no host was contacted while writing it.** The file changes only after
§8 is filled, the statement is recorded, and the window in field 4 is open.
