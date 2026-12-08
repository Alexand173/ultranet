# Approval request — Gate 2, Step 4B: the `/api/games/*` route, Design A

**APPROVED — STAGE 1 PASSED 2026-12-03T11:03:39Z; STAGE 2 PASSED 2026-12-03T12:01:07Z; STAGES 3–8 NOT RUN.**
Approved under
`ULTRANET-GAMES-GATE2-STEP4B-2026-12-03` for `[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)` by Vladan Jotov, who is
also the operator. The procedure is `plan-step4b-games-route-revised-20261203_101052.md`; the executed record is
`STEP4B-EVIDENCE.md` §C.1. **Stage 1 wrote two backup copies and nothing else** — the live configuration is unchanged
and Caddy was not reloaded. **Stage 2 has its own window, `[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`, authorised
under the same reference — §8.3.** The Stage 1 window is closed and does not carry over.

**Design A is locked by the owner, 2026-12-03.** Field 8 records it. Design B — restoring `@records` → `8096` — is
**not** part of this request and is a separate change; see §2.

**Why there is a 4B.** Step 4 was approved under `ULTRANET-GAMES-GATE2-STEP4-2026-12-03` for
`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)` and stopped at Stage 0 at `10:15:09Z` before any write. Every
precondition passed, but the installed `api.ultranetwork.cc` block is 12 lines with a single `reverse_proxy` and no
`@records` handler, so the approved insertion had no position to insert at. `STEP4-EVIDENCE.md` §C.1 is the record;
that reference is closed and its remaining window deliberately unused.

## 1. What this request is for

One authorised window in which three handler blocks are inserted into `api.ultranetwork.cc`, the result is validated,
Caddy is reloaded once, and the route is verified through the public edge — so that
`https://api.ultranetwork.cc/api/games/*` reaches `ultranet-games` on `127.0.0.1:8095`.

Nothing else on the host changes: not the unit, not the service, not `games.env`, not Cloudflare, not the node, and
**nothing about Records**.

## 2. What Design A is, and what it deliberately leaves alone

| | |
|---|---|
| Inserted | `POST /api/games/verifiers` → `8095` (cap `3145728`); `/api/games/*` **minus the records paths** → `8095` (cap `65536`); `/internal/*` → `404` |
| Untouched | the existing `reverse_proxy 127.0.0.1:8081` — byte-identical, and it stays the catch-all |
| Not inserted | **no `@records` handler, nothing routed to `8096`** |
| Not changed | `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`, and all Grid and Registry routing |

The Records service is deployed and listening on `127.0.0.1:8096` and answers `GET /api/games/g` with `200`, but the
edge never routes it, so those paths are answered by the node and return `404` today. **That is a pre-existing defect,
separate from this change.** Design A neither fixes it nor makes it worse, and this request does not authorise
touching it.

## 3. The change, exactly — and why the matcher is the whole change

Inserted after the `api.ultranetwork.cc {` opening brace; the existing eleven lines are untouched.

| Block | Matcher | Cap | Upstream |
|---|---|---|---|
| `@games_verifier_submit` → `handle` | `method POST`, `path /api/games/verifiers` | `max_size 3145728` | `127.0.0.1:8095` |
| `@games_routes` → `handle` | `path /api/games/*`, **`not path /api/games/g /api/games/g/* /api/games/registry/*`** | `max_size 65536` | `127.0.0.1:8095` |
| `handle /internal/*` | `path /internal/*` | — | `respond 404` |

**The negative matcher is not decoration.** Three variants were run against a real Caddy **v2.6.2** — the host's
version number, taken as the official release and run locally with stub upstreams. The host's own binary reports a
bare `2.6.2` with no build hash, so it is a build from source; the two differ in one `http.*` module,
`http.handlers.tracing`, which this configuration does not use, and all eleven modules it does use are present in
both:

| Path | `handle /api/games/*` | `not path /api/games/g*` | **Design A (three exact paths)** |
|---|---|---|---|
| `/api/games/grid/day`, `/grid/answers` | Games | **node — Grid broken** | **Games** |
| `/api/games/g`, `/g/abc`, `/registry/x` | **Games — records paths stolen** | node | **node** |

So the obvious handler takes `/api/games/g` and `/api/games/registry/*`, and the obvious glob negation takes the Grid
game's own routes. Design A uses the records paths' exact three patterns — the same set the records handler in
`api.ultranetwork.cc.games.example` defines — and is correct on all **23 requests over 21 distinct paths**
(`explore` is exercised as `GET`, `OPTIONS` and `HEAD`).

Proxy options are quoted from that example: the `cloudflare-trusted-proxy` import, `header_up` suppressions for
`-Authorization -Cookie -CF-Connecting-IP -Forwarded -X-Forwarded-Host -X-Forwarded-Proto -X-Real-IP`, and
`transport http { dial_timeout 2s; response_header_timeout 20s }`. No method matcher on the general handler, so
`OPTIONS` reaches the service for preflight.

### Verified locally, on a read-only copy of the real file

| Check | Result |
|---|---|
| Production file fetched read-only | sha256 `52111a8c…7578bf`, 3 214 B, 108 lines — the copy under test **is** the installed file |
| Inserted result | 163 lines, sha256 `e36983eb…3fb937` |
| `diff -u` | **1 hunk, +55, −0** — additions only; the eleven existing lines matched verbatim |
| `@records` / `8096` in the result | **0 / 0** |
| `caddy validate` (2.6.2) | `Valid configuration` |
| `caddy adapt` order | verifier → Games with the three-path negation → `/internal/*` → unmatched catch-all; the adapter compiles the untouched bare `reverse_proxy` into that final handler, so **no line is restructured** |
| Rollback rehearsal | restore from the byte-identical copy → baseline hash, validates |

The path matrix is runtime on an equivalent structure with remapped upstreams; the real file binds `:80`/`:443`, so it
cannot run locally. Compile-time is on the real file, runtime on its shape; Stage 6 measures production itself.

## 4. Verification, after one reload

| # | Check | Expected |
|---|---|---|
| 1–5 | `/api/games/status`, `/explore`, body, unknown id, `HEAD` | `200`, `200`, `{"success":true,"games":[]}`, `404` from the service, `200` |
| 6 | CORS, eight captures | approved origin `https://dashboard.ultranetwork.cc` echoed with `vary: Origin`; no credentials; never `*`; unapproved origin granted nothing; `204` preflight `GET, OPTIONS` / `Accept` / `max-age: 600`; `403` `cors_origin_not_allowed`; `403` `cors_method_not_allowed` |
| 7 | `/internal/*`, `GET` and `POST` | `404` at the edge, service sees no such request |
| 8 | `/api/games/g`, `/g/*`, `/api/games/registry/*` | answered by the **node**, unchanged — this is what proves the negation in production |
| 9 | `/api/games/grid/day`, `/api/games/grid/answers` | answered by **Games** — proves the negation did not over-reach |
| 10 | `/api/records`, `/api/apps`, `/api/validate`, `/` | unchanged from their pre-change readings |
| 11 | service state | still `active`, still `disabled` |
| 12 | design integrity | additions only, and `grep -c '@records'` still `0` |

### Body caps — the status depends on the framing, and on the version

Measured on the same configuration and path, on both versions:

| Request | Caddy **2.6.2** (the host) | Caddy **2.8.4** (the harness) |
|---|---|---|
| `/api/games/events` 65 536 B, `Content-Length`, at cap | `200`, upstream `read=65536` | `200`, `read=65536` |
| `/api/games/events` 65 537 B, **`Content-Length`**, 1 over | **`502`**, `read=65536`, then abort | `413`, `read=65536` |
| `/api/games/events` 65 536 B, **chunked**, at cap | `200` | `200` |
| `/api/games/events` 65 537 B, **chunked**, 1 over | **`413`** | `413` |
| `/api/games/verifiers` 3 145 729 B, `Content-Length`, 1 over | **`502`**, `read=3145728`, then abort | `413`, `read=3145728` |
| `/api/games/verifiers` 3 145 729 B, `Expect: 100-continue` sent **or** suppressed | **`502`** both ways | `413` both ways |
| `/api/records` 32 769 B | `200` from the node — no cap here | — |

* **On 2.6.2 the status is `502` for a `Content-Length` body and `413` for a chunked one.** `Expect: 100-continue`
  changes nothing. The checks in §4 send bodies of known length, so they expect **`502`** and must not record a `413`
  that path will never produce.
* **`413` is not wrong — it does not transfer.** `VALIDATION-RESULTS.md` measured `413` on **2.8.4**, and 2.8.4
  answers `413` for both framings. Its result stands for the version and framing it ran.
* **The byte counts are known only for `Content-Length`.** With a known length the upstream receives the request and
  exactly cap-many bytes before the abort. With a chunked body there is no length to compare against, so **how many
  bytes the upstream received is NOT VERIFIED** — only the client status is measured.

Both cases support the claim that matters: **the service never receives a complete over-cap body**, so it cannot
process an oversized submission as valid. Whether a truncated body reaches the service's parser before the abort is
**NOT VERIFIED**, and the `2 162 688`-byte acceptance is not sent to the live service and stays **NOT VERIFIED** in
production.

## 5. Rollback

Restore `/etc/caddy/Caddyfile` from `/root/gate2-backup/Caddyfile.$STAMP`, validate, `systemctl reload caddy`, confirm
`/api/games/*` answers `404` again, and confirm every other route and `ultranet-games` are untouched. **Do not** stop,
restart or disable any service. **Do not** re-attempt the insertion in the same window.

## 6. Exclusions

No `systemctl enable` or persistence change; no `daemon-reload`; no unit edits; no restart or stop of any service; no
Cloudflare change including `/api/games/*` rate limits; no apex redirect; no `games.env`, credential or binary
changes; **no Records routing of any kind — no `@records`, no `8096`, and no change to `/api/records`, `/api/apps`,
`/api/games/g`, `/api/games/g/*` or `/api/games/registry/*`**; no AppChain registration, ownership, fees, tokens or anchoring; no
wallet, payout, reward or transfer activity; no `git push` or merge.

Accepting these is part of approving the window, recorded in §8.

## 7. Evidence

`STEP4B-EVIDENCE.md`, created for this step. Its §A already records the Design A selection, the matcher matrix and the
local verification above. At execution it gains the approval identity, the pre-change baseline, each stage with the
host's own timestamps, the diff, the adapted order, the bounded journal, the twelve checks, the eight CORS captures,
the three cap results, the limitations, and the rollback record if used. A row without evidence stays `NOT RUN`; an
empty rollback section is not a pass.

## 8. Approvals — to be filled

| # | Field | State |
|---|---|---|
| 1 | Change reference (Step 4B's own) | **`ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`** |
| 2 | Named platform approver | **Vladan Jotov** |
| 3 | Named production operator | **Vladan Jotov** |
| 4 | Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — local 11:15–12:15 Europe/Belgrade (CET) |
| 5 | Explicit approval of this scope | **GIVEN — 2026-12-03**, quoted in §8.1 |
| 6 | Approval date/time (UTC) | **`2026-12-03`**, on the record cited in §8.1 |
| 7 | Acceptance of the §6 exclusions | **YES — 2026-12-03** |
| 8 | Approved design | **Design A — locked by the owner, 2026-12-03.** Additions only; no `@records`; no `8096` |
| 9 | Stage 2 window — separate, same reference | **`[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`**, C0 read-only baseline at `11:30:00Z`; §8.3 |

### 8.1 The approval statement — recorded 2026-12-03

Given for the reference and window of fields 1 and 4, with the approver and operator of fields 2 and 3: Design A is
authorised as §3 fixes it, the procedure is the revised plan, and Stage 1 was scoped to the backup alone. **Stage 1
executed at `2026-12-03T11:03:39Z` and passed; no later stage ran.**

The statement as recorded:

> I approve Gate 2 Step 4B for the shared `ultranet-games` platform service, under change reference
> `ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`, for the window `[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`, with
> **Design A** and the three handler blocks of `STEP4B-APPROVAL-REQUEST.md` §3 — the additions-only diff, the `not
> path` exclusion of `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*`, no `@records` handler and nothing
> routed to `8096` — the verification of §4, the rollback of §5 and the exclusions of §6. Recorded 2026-12-03.

### 8.2 What was executed under it

Stage 1 only: `install -d -m 0700 /root/gate2-backup`, then two `cp -a` copies of the live Caddyfile —
`/root/gate2-backup/Caddyfile.20261203T110339Z` and `/etc/caddy/Caddyfile.pre-20261203T110339Z` — each `cmp`-identical
to the source and hashing to the baseline, with `caddy validate` on the canonical copy returning `Valid
configuration`. The live file was not written and Caddy was not reloaded. Full capture: `STEP4B-EVIDENCE.md` §C.1.

The statement to record, once fields 1–4 are known:

> I approve Gate 2 Step 4B for the shared `ultranet-games` platform service, under change reference `<field 1>`, for
> the window `<field 4>`, with **Design A** and the three handler blocks of `STEP4B-APPROVAL-REQUEST.md` §3 as they
> stand at that time — the additions-only diff, the `not path` exclusion of `/api/games/g`, `/api/games/g/*` and
> `/api/games/registry/*`, no `@records` handler and nothing routed to `8096` — the verification of §4, the rollback
> of §5 and the exclusions of §6. Recorded `<date and time, UTC>`.

A bare "approved" approves the document as a document and leaves the window unauthorised.

### 8.3 Stage 2 authorisation — recorded 2026-12-03

Stage 2 is authorised for its **own** window under the same reference. It is the rehearsal only: a third copy under
`/root/gate2-backup`, the insert, the additions-only diff, `validate` and `adapt` with the host's own binary, and the
fifteen structural assertions — two files created under `/root/gate2-backup`, **nothing written to
`/etc/caddy/Caddyfile`, no `systemctl` command, no reload, no restore, no repair.** Procedure:
`STEP4B-STAGE2-PROCEDURE.md`; plan: `plan-step4b-stage2-window-and-driftwatch-20261203_111220.md`.

| Field | Value |
|---|---|
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`** — confirmed by the approver to cover Stage 2 |
| Window | **`[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`** — local 13:00–13:15 Europe/Belgrade (CET) |
| C0 baseline | **`2026-12-03T11:30:00Z`**, read-only, no host write |
| Design | **Design A**, unchanged and locked |
| Exclusions | §6 applies in full to Stage 2 |
| Approval given | **2026-12-03** |

Three read-only checkpoints decide it: **C0** establishes the `admin_config_sha` reference, **C1** at window open
decides whether Stage 2 may run, **C2** after the assertions proves the live file, its inode, `MainPID` and the
configuration in force are unchanged. A checkpoint counts only as a saved file carrying both `snapshot_ok=1` and
`admin_rc=ok`; an inconclusive one is re-run once, then the window is cancelled without a host write.

**Drift means stop.** Owner's protocol: capture, report the differing field with both values and the time, stop
everything, then request a fresh Stage 1 — no rehearsal file, no repair, no restore, no reload, and `STAMP` is never
reused.

## 9. What this request does not establish

Gate 2 PASS: the service stays `disabled`, so a reboot leaves the route pointing at a dead upstream until Step 5. It
does not fix the Records routing defect, which remains open and separate. It does not enable anything, does not touch
Cloudflare, does not fund the payout wallet, and does not extend to any later step.

## 10. Sign-off

| Item | Value |
|---|---|
| Approving authority | UltraNet platform / production infrastructure — not a game owner |
| Approved by | **Vladan Jotov** — 2026-12-03 |
| Named production operator | **Vladan Jotov** |
| Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`** |
| Window (UTC start / end) | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — Stage 1 only, closed |
| Stage 2 window | **`[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`** — §8.3 |
| Approved design | **Design A (locked 2026-12-03)** |
| Approval statement recorded | **yes — §8.1, Stage 2 in §8.3** |
| Execution status | **`STAGE 1 PASS`** 11:03:39Z · **`STAGE 2 PASS`** 12:01:07Z, 15/15 assertions; stages 3–8 `NOT RUN` |
| Design review | 2026-12-03 — matcher matrix, local validate/adapt on the real file, rollback rehearsal (`STEP4B-EVIDENCE.md` §A) |

**Prepared 2026-12-03. Nothing here has run; the host was read read-only and not modified.** The file changes only
after §8 fields 1–7 are filled, the statement is recorded, and the window in field 4 is open.
