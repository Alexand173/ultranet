# Gate 2 — deploying the Games Reward Service behind the reverse proxy

**Status: EXECUTED — the unit is installed, `enabled` and `active`, and the P1 release is deployed on schema 22.**
**Step 2 ran on 2026-12-02 inside `[19:00Z, 20:00Z)`** — first host action 19:01:11Z, last 19:04:44Z — under
`ULTRANET-GAMES-GATE2-STEP2-2026-12-02`, approved by Vladan Jotov (UltraNet Platform Owner) and using
`STEP2-CREDENTIALS.md` as the procedure: the four credentials and `/etc/ultranet-games/games.env` are installed and
verified, and the result — **PASS** — is recorded in `STEP2-EVIDENCE.md` (commit `1604714`). **Step 3 executed and
passed** on 2026-12-03: approved 08:57:18Z for `[09:00:00Z, 10:00:00Z)`, started 09:20:51Z, all five stages verified
and recorded in `STEP3-EVIDENCE.md`. The unit has since been enabled, and the release that runs now was deployed on
**2026-12-06** (binary `d8f12fc`, SHA-256 `862fd470…428d8`, database migrated 21 → 22) — see
[`P1-CLOSEOUT.md`](./P1-CLOSEOUT.md), which is the authoritative record of that deployment. P3 (verifier
registration and approval) has not been executed; see [`P3-READINESS.md`](./P3-READINESS.md). Its first step, the
P3.2 submission package, is **prepared and unsigned** — the module identity, all 16 vectors and the commitment a
wallet would sign are in [`p3-2/`](./p3-2/P3-2-EVIDENCE.md), with one independent oracle behind the expectations
and two vectors behind none.

Website gate 2 asks only one question: does `https://api.ultranetwork.cc/api/games/*` reach a running games
service? **Measured 2026-12-06: yes — `GET /api/games/status` and `GET /api/games/explore` both answer `200` at the
edge.** That supersedes the `404` this paragraph carried while the proxy had no `/api/games/*` handler; the routing
itself was executed after Step 3 (the Games handlers are in the installed `Caddyfile`). What remains for the
website gate is the storefront reading those routes, not reaching them.

## What already existed, and what this task changed

The unit, the environment template and the proxy handlers were already in `deploy/` from earlier work. This
task did not rewrite them; it **tested them against the implementation** and fixed what was wrong. Three
things were wrong, and one was a defect that would have broken the portal on the first real registration.

| # | Finding | Where | Severity |
|---|---|---|---|
| 1 | **The games handler capped request bodies at 16 KB.** The service accepts 32 KiB on shared routes, **48 KiB** on `POST /api/games/events`, and **2 162 688 bytes** on `POST /api/games/verifiers`. A 16 KB edge cap answers `413` to requests the service would have accepted — and it answers them *before the service sees them*, so there is no log line where a developer would look. | `deploy/caddy/api.ultranetwork.cc.games.example`, `deploy/Caddyfile.example` | **Deployment-blocking.** Portal steps 3 (registration, ~15 KB of public key and signature), the events route and steps 8–9 (verifier submission) would fail. |
| 2 | **The storefront's catalog read is cross-origin, and `GAMES_CORS_ORIGINS` was not part of the deployment.** The site is published at `https://dashboard.ultranetwork.cc` (`deploy/README.md`) and reads the API at `https://api.ultranetwork.cc` (`deploy/website.env.example`, `website/src/lib/links.ts`). The apex `https://ultranetwork.cc` answers the same application — measured 2026-12-01: same title, and `/learn`, `/validator`, `/docs/whitepaper` and `/operator` all `200` on both hosts — so a browser could reach the games pages from either origin. The owner decided on 2026-12-01 that the dashboard origin is canonical and the apex redirects to it permanently; that redirect does not exist yet (the apex answers `200`), which is why `VALIDATE.md` §6.2 checks it rather than assuming it. Without the allowlist entry the server answers `200` and the **browser** discards it: the storefront keeps saying "Catalog unavailable" after the deployment, and nothing on the host looks wrong. | the `GAMES_CORS_ORIGINS` block of `games.env.proposed` | **Blocking for the storefront**, not for the API. |
| 3 | **The unit required four credentials and the service treats two as optional.** The two optional ones are now documented as required-at-start instead, after checking what systemd actually supports (it supports no such thing — see `VALIDATE.md` §2). | `deploy/ultranet-games.service` comment | Operational: an installer must create two extra files. |
| 4 | **Caddy reads `KB` as 1000 bytes, so every cap written in round units was smaller than the number it named.** The Records handler's `max_size 32KB` refused a 32 768-byte body that the Records service accepts — a 768-byte dead zone on every Records route, found by sending exactly the service's limit through the edge on 2026-12-01. All caps are byte counts now. | `deploy/caddy/api.ultranetwork.cc.games.example`, `deploy/Caddyfile.example` | Small, and it would have surfaced as an unexplained `413` on a borderline body with nothing in the service's log. |

Finding 1 is why this package exists. Findings 2–4 are the kind of gap that survives a review of the files
because nothing in the files contradicts them — a wrong number, a hidden origin requirement, and a directive
that is not the one it looks like.

## Files

| File | What it is |
|---|---|
| `README.md` | this |
| `P1-CLOSEOUT.md` | the authoritative record of the 2026-12-06 release: release identity and hashes, what was executed, post-deployment state, evidence index, what evidence is not persisted, and what P1 did not do |
| `P3-READINESS.md` | read-only assessment for verifier registration and approval: module identity, ABI, limits, vectors, live registry state, the exact commands this branch implements, how the approved module is proved, why an unapproved verification cannot pay, and the blockers that precede P3 |
| [`p3-2/P3-2-EVIDENCE.md`](./p3-2/P3-2-EVIDENCE.md) | the P3.2 package report: what is submitted, the module and ABI, the 16 vectors with their SHA-256, the commitment and its encoding, what the expectations rest on and what they do not, the determinism proof, how a wallet signs it, and the approved versus unapproved result flows |
| [`p3-2/submission-body.json`](./p3-2/submission-body.json) | the request body for `POST /api/games/verifiers`: every fixed field and all 16 vectors in ascending name order, with `nonce`, `timestamp`, `public_key` and `signature` empty for the signer |
| [`p3-2/manifest.json`](./p3-2/manifest.json) | the audit view of the same package: module digests, ABI, limits, the commitment, and per vector its bytes, SHA-256, SHA3-256 and provenance class |
| `../ultranet-games.service` | the unit to install (one source of truth; the changed comment is the review diff) |
| `../caddy/api.ultranetwork.cc.games.example` | the production-shaped site block, corrected and validated |
| `games.env.proposed` | the values to install, with the decision points called out — the `GAMES_CORS_ORIGINS` block is the one still open |
| `INSTALL.md` | exact commands: account, directories, binary, config, credentials, unit, proxy route |
| `TRANSFER.md` | the ordered runbook for the first eleven steps — account, `/opt`, transfer, staged and installed hashes, proxy backup — with the STOP gates, and a stop before anything starts |
| `VALIDATE.md` | exact commands and the expected output for each check, including the two that must never pass silently |
| `ROLLBACK.md` | disable, restore the proxy, keep the database, prove the other services still work |
| `WINDOW-REQUEST.md` | the approval request itself: purpose, scope, preconditions with their current status, phases, rollback triggers, boundaries — **DRAFT, unapproved**. §11 is the operator-ready template: approval, what the window acts on, the verification to record, in-scope and excluded work, rollback readiness, escalation and sign-off — **an unfilled field is not an approval** |
| `WINDOW-PLAN.md` | the sequence for the window: what may begin when, what proves a step finished, what makes us stop |
| `WINDOW-EVIDENCE.md` | the evidence record the host's answers go into — Phase A, Phase B, the account correction and **Step 1**, each dated and quoted — with the remaining form fields still blank; the gate row is updated from it, not from this package |
| `STEP2-CREDENTIALS.md` | the Step 2 runbook: the four required credentials and `games.env` — authoritative sources, secret handling that never prints, owner/group/mode, preflight that fails closed, verification, rollback limited to what it creates, and the explicit stop before any start — **executed 2026-12-02 inside `[19:00Z, 20:00Z)`** |
| `STEP2-APPROVAL-REQUEST.md` | the approval request for Step 2: exact files, operations, verification, rollback, exclusions, and the decisions that were open. **Approved 2026-12-02 by Vladan Jotov (UltraNet Platform Owner) under `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` for `[19:00Z, 20:00Z)`; executed 19:01:11Z–19:04:44Z** |
| `STEP2-EVIDENCE.md` | the execution evidence form for the separately approved Step 2 window: identity, the ten preflight checks, the four credentials (ciphertext hashes only, never contents), the environment file with its CORS and payout checks, the option-A transient `check-config`, cleanup, and the final result with both signatures — **filled from the host on 2026-12-02, result PASS; `NOT RUN` would not have been a pass** |
| `STEP3-PLAN.md` | the Step 3 scope: starting the service and verifying it — preconditions, the five stages with their expected results and stop conditions, failure handling, exclusions, and its own approval fields — **APPROVED 2026-12-03T08:57:18Z; EXECUTED 09:20:51Z — PASS** |
| `STEP3-APPROVAL-REQUEST.md` | the approval request for the Step 3 window: what was approved and what it did not cover, the five stages and the 20-second deadline as fixed by the plan, the baseline re-read, the evidence required, the reversal, the exclusions, the statement that Step 2's approval and window did not carry over, and the six approval fields — **approved 2026-12-03T08:57:18Z for `[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)` with the §7 exclusions accepted; executed inside it, PASS** |
| `STEP3-CHECKLIST.md` | the operator's running order for Step 3: approval and preparation, read-only preflight, the five stages with their stop gates, failure handling, evidence list and exclusions — **EXECUTED — PASS; all five stages cleared their gates** |
| `STEP3-EVIDENCE.md` | the Step 3 evidence form: approval identity, the preflight with the option-A `check-config`, all five stages with timestamps, commands, exit statuses and verdicts, and the scope confirmation — **filled from the host on 2026-12-03, result PASS; service `active`, `UnitFileState=disabled`, database created** |
| `STEP4-APPROVAL-REQUEST.md` | the approval request for Step 4: the three handlers inserted into `/etc/caddy/Caddyfile` with the position that makes the order a security property, the validation before reload, the reload, the ten post-reload checks, the route-only rollback, and the gap that no edge rate limit exists yet — **PENDING APPROVAL — NOT EXECUTED; every approval field `NOT PROVIDED`** |
| `STEP4-EVIDENCE.md` | the evidence form for the Step 4 window: approval identity, the pre-change baseline, every stage from the rehearsal through the reload and the ten edge checks, the CORS captures, the three `413` body-cap tests, the large-body limitation, and the rollback record — **`NOT EXECUTED`: Stage 0 passed at 10:15:09Z and the change stopped at §C.1, with the installed block quoted and the unrouted Records service recorded** |
| `STEP4B-APPROVAL-REQUEST.md` | the re-planned Step 4 under **Design A** (locked 2026-12-03): the three handlers aimed at the installed 12-line `api.ultranetwork.cc` block, with `not path /api/games/g /api/games/g/* /api/games/registry/*` on the Games matcher, no `@records` and nothing routed to `8096` — **pending approval; fields 1–7 `NOT PROVIDED`, field 8 is Design A** |
| `STEP4B-EVIDENCE.md` | Design A's design record: which paths belong to Games and which to Records, the 21-path matcher matrix measured on Caddy 2.6.2 (the naive handler and the `g*` glob both fail), `validate`/`adapt` on a read-only copy of the real file, the additions-only diff, the rollback rehearsal, and the measured cap behaviour (on 2.6.2 `502` for a `Content-Length` body, `413` for a chunked one; `413` either way on 2.8.4) — **Stage 1 `PASS` 11:03:39Z, Stage 2 `PASS` 12:01:07Z, Stage 3–6 `EXECUTED` 12:44:43Z and `ROLLED BACK` 12:48:02Z, Stage 8 recorded; §C.7 records that the host's own build answers `413` where the release answers `502`** |
| `STEP4B-STAGE2-PROCEDURE.md` | the operator's recipe for the Stage 2 rehearsal: preflight gates that abort before any write, the deterministic insert into a third copy, an additions-only diff, `validate`/`adapt` with the host's own binary, fifteen structural assertions (matcher with the three-path negation, caps, upstreams, `/internal/*` 404, catch-all last, no `@records`/`8096`), post-state checks, STOP criteria, a deletion-only rollback, and seven stated limitations — **prepared; not executed, no window approved** |
| `STEP4B-STAGE3-APPROVAL-REQUEST.md` | the approval request for the Stage 3 window: the four stages in order, the ten preconditions, the twelve verification checks plus the CORS and cap measurements, the pre-authorised rollback, the exclusions, and the approval as recorded — **APPROVED 2026-12-03T12:19:17Z for `[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)`; Stage 3–6 executed `12:44:43Z` and rolled back `12:48:02Z`; §6.1 corrects three expectations against the measured host, and §7.1 is stage-and-rename** |
| `STEP4B-ROLLBACK-VERIFICATION.md` | the audit of the executed rollback against §7: eighteen requirements judged from the run's own output, the host reads and the edge measurements, each marked verified, missing or inconsistent, with the one deviation, the two unwritten values and the absent window gate stated rather than smoothed — **audit only; 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT`; §2 carries the dated disposition and the table is unchanged** |
| `STEP4B-ENABLE-STEP-PROPOSAL.md` | the analysis behind a separate step to enable the service: why `active` plus `disabled` is the planned state and not a defect, the one symlink `systemctl enable` creates, the unit's boot-path directives and its bounded retry, preconditions, execution, undo and STOP conditions — **`PROPOSED — NOT APPROVED`; authorises nothing** |
| `STEP4B-ENABLE-APPROVAL-REQUEST.md` | the approvable form of that step: the single command, the one symlink, eleven preconditions, execution and read-back, the verification table including the negative expectation that `/api/games/*` stays `404`, `systemctl disable` as the undo, the exhaustive exclusions and the ten approval fields — **`PROPOSED — NOT APPROVED`; every field `NOT GIVEN`, no window and no reference** |
| `STEP4B-ENABLE-EVIDENCE.md` | the record of the first enable window: the host-clock check that opened it, all eleven preconditions with their observed values, the transient `check-config` output, the one gate that disagreed with its document (`root:root 0600` against the `root:ultranet-games 0640` Step 2 installs), the STOP that followed, and the post-state proving nothing changed — **window 1 `ENABLE — STOPPED / NOT EXECUTED` (gate 8 disagreed with the document, no change); window 2 `ENABLE — PASS` at `2026-12-03T14:30:53Z` — `UnitFileState=enabled`, `MainPID` unchanged** |
| `GATE2-STATUS.md` | Gate 2 in one page: every step from 1 to the enable step with its state and where the record is, the host facts as last measured, why the gate is not complete, and the two changes that remain — **Gate 2 not complete; `/api/games/*` is still `404` at the edge and Records is unrouted** |
| `RECORDS-ROUTING-PROPOSAL.md` | the public routing the Records Service needs: the route set taken from `src/games/records_api.rs` rather than assumed, the boundary that keeps it out of the Games matcher, the reviewed `@records` matcher and cap, the sequencing decision, a non-invasive probe of the deployed binary before any matcher is adopted, ten tests including near-miss paths, and the stage-and-rename rollback — **`PROPOSED — NOT APPROVED`; every approval field `NOT GIVEN`** |
| `RECORDS-ROUTING-APPROVAL-REQUEST.md` | the approvable form of the Records change: the five statements that decide its safety, the dependency that comes first (the Games retry must record `PASS`), one `@records` handler to `8096` with the `32768` cap and `Authorization` preserved, the probe that must precede approval, ten matcher tests, and a rollback that restores the post-retry file — **`PROPOSED — NOT APPROVED`; every field `NOT GIVEN`** |
| `STEP4B-STAGE3-RETRY-PROPOSAL.md` | the retry of Stage 3 with Design A's bytes unchanged: the four expectations that were wrong and what replaces them (`413` on the host's build, `HEAD` `404`, the `economics` field), every check retained, and the precondition that genuinely changed because the unit is now `enabled` — **`PROPOSED — NOT APPROVED`; a new reference, window and approval are required** |
| `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` | the approvable form of the retry: exact scope (the reviewed `e36983eb…3fb937` bytes, `+55/−0`, one reload), the four corrected expectations, the inverted precondition 7, the pre-write copy and the stage-and-rename rollback as accepted procedures, ten fields to fill and the statement that it runs only in its own approved window — **`PROPOSED — NOT APPROVED`; every field `NOT GIVEN`, no reference and no window** |
| `SECURITY.md` | the ten required verifications, the catalog closure, the accepted verifier-listing residual (§5.1), and the operator-token decision (§5.2) |
| `VALIDATION-RESULTS.md` | **generated** by `validate.mjs`; 72 assertions against a live Caddy 2.8.4 |
| `validate.mjs` | the harness. Tests the artifact itself, not a copy of it |

## How the validation was done

`node deploy/games-gate2/validate.mjs` (with `CADDY_BIN` pointing at a Caddy binary — 2.8.4 was used, while the
host runs **2.6.2**, measured 2026-12-01; the reviewed configuration validates and compiles under it as well,
`WINDOW-EVIDENCE.md`) rewrites only the site address and the three upstream ports of
`deploy/caddy/api.ultranetwork.cc.games.example`, then runs a real Caddy in front of three echo stand-ins and
makes real requests. It fails rather than tests something else if a token it needs to rewrite has gone.

What that proved, on 2026-12-01, Caddy 2.8.4:

* the compiled order is `@records → verifier submission → /api/games/* → /internal/* → node catch-all`
  (read out of `caddy adapt`, not out of the comments);
* `/api/games/*` keeps its prefix, its query string, its method and its body, and `OPTIONS` reaches the
  service (the CORS preflight needs that);
* `X-Wallet-Session` and `X-Games-Operator-Token` arrive; `Authorization`, `Cookie` and `CF-Connecting-IP` do
  not; `Authorization` **is** preserved on the Records routes, where a game's API key travels;
* `4xx` statuses and the JSON error bodies pass through unchanged;
* `/internal/*` is `404` at the edge for both `GET` and `POST`, and no stand-in recorded a single request;
* the body caps hold exactly where the service's own limits say they should — 49 152 bytes to `/events`
  accepted, 2 162 688 to `/verifiers` accepted whole, 65 537 to `/status` refused with `413`, 3 145 729 to
  `/verifiers` refused, and 32 768 to the Records service accepted — which `max_size 32KB` used to refuse;
* all 35 variables in `games.env.example` are read by the implementation (two of them through
  `format!("GAMES_{prefix}_…")`), and the four credential names the unit loads are the four names the code
  looks for.

**What it did not prove, and cannot:** that the binary runs as this unit on that host. That is what the
maintenance window is for. `VALIDATE.md` says how.

## Before Gate 2 can be PASS

**Before anything below: the window has to be granted.** `WINDOW-REQUEST.md` is the request; its operator,
window and approval-reference fields are still empty, and of its ten preconditions four are met, one is
half-met (the apex redirect has a check and no implementation) and five are open.

1. ~~Review and accept `SECURITY.md` §4~~ — **closed** by Option C on 2026-12-01: the owner catalog is
   session-gated and owner-scoped, and `VALIDATE.md` §7 and §10 now check the closed behaviour.
2. ~~Decide the storefront origin~~ — **decided 2026-12-01:** `https://dashboard.ultranetwork.cc` is canonical
   and the apex `https://ultranetwork.cc` is to redirect to it permanently, so `GAMES_CORS_ORIGINS` carries one
   origin. **The redirect is not implemented** (measured 2026-12-01: the apex answers `200`, no `location`), and
   it belongs to the dashboard site's block, not to this service — `VALIDATE.md` §6.2 is its check. Until it
   lands, the apex is not a supported storefront; adding it to the allowlist instead would reopen the decision.
3. ~~Decide the payout wallet~~ — **decided: `PAYOUT WALLET STATUS: DISABLED`** (`WINDOW-REQUEST.md` §9.3 C).
   Generate the address (§5.1 of `INSTALL.md`) because the service will not start without one that matches its
   key — and send nothing to it. Unfunded, payouts off, no transfer authorized.
4. Decide the edge rate limits for `/api/games/*` and write them into the Cloudflare policy. `CLOUDFLARE_RULES.md`
   has no `/api/games/*` rule, and the runbook's suggestions (`docs/runbooks/games-service.md` §3) are for an
   older surface — the write pair it names no longer exists, and neither `/explore` nor `/catalog*` is in its
   read group (`SECURITY.md` §6 item 8). The blank proposal is `WINDOW-REQUEST.md` §8; the test sequence is
   `VALIDATE.md` §11. The service has caps, not a login, and opening the route without a limit is a choice that
   should be made out loud rather than by omission.
5. Run the maintenance window in the order `WINDOW-PLAN.md` sets — `INSTALL.md`, a rollback rehearsal, the
   edge, then `VALIDATE.md` — recording every answer and its evidence in `WINDOW-EVIDENCE.md`. Then update the
   gate row with what the host actually answered, not with what this package expects.

Until step 5 has happened and its output is in the gate table, Gate 2 stays **NOT PASS**.
