# Approval request — Gate 2, Step 4B Stage 3: the live insertion and one reload

**APPROVED — NOT RUN.** Fields 1–10 of §9 are complete. Vladan Jotov, as platform approver and as the named
production operator, approved the full Stage 3 scope at **`2026-12-03T12:19:17Z`**, accepted every exclusion of §8,
approved the pre-write copy and pre-authorised the §7 rollback. The window is
`[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)` — local 2026-12-03, 13:40–14:10 Europe/Belgrade (CET).
**Nothing has executed yet:** no host write, no reload, no configuration change. Execution begins only inside the
window, and only after the C3 checkpoint and all ten preconditions of §4 pass.

## 1. What has already passed, and what is still open

| Step | State |
|---|---|
| Step 4B Stage 1 — two backup copies | **PASS** 2026-12-03T11:03:39Z, `STEP4B-EVIDENCE.md` §C.1 |
| Step 4B Stage 2 — rehearsal on a third copy | **PASS** 2026-12-03T12:01:07Z, §C.3: `e36983eb…3fb937`, one hunk `+55/−0`, `validate` and `adapt` `rc=0`, 15/15 assertions |
| C2 post-check | **PASS** 12:01:36Z: live file, its inode, `MainPID` and the in-force configuration unchanged |
| Read-only review of the three rehearsal artefacts | **23/23 checks PASS**, §C.4 — the rehearsal is byte-identical to the reviewed `Caddyfile.designA` |
| **Step 4B Stage 3 — write the live file and reload** | **NOT AUTHORISED, NOT RUN** |

The live file is still `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, 3 214 B, inode `1422108`,
mtime `2026-10-31 13:38:53Z`. Caddy has not been reloaded or restarted: `MainPID 117984`, `NRestarts 0`.

## 2. What this request is for — and exactly how much it covers

One window — once authorised — in which four things happen, in this order, and nothing else: **Stage 3** writes the live file,
**Stage 4** validates the installed file, **Stage 5** reloads Caddy exactly once with a bounded journal, **Stage 6**
runs the twelve verification checks plus the CORS and body-cap measurements. **Stage 7 is the rollback**, and it is
pre-authorised here so that it needs no second approval if it is triggered. **Stage 8** records the result.

Approving this request therefore authorises a **production change to the public edge of `api.ultranetwork.cc`**, and
one `systemctl reload caddy`. It authorises nothing else; §8 is exhaustive and is part of the approval.

## 3. What changes, exactly

The inserted content is **not re-derived**. It is the byte-verified rehearsal
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, which the §C.4 review proved identical to the
reviewed `Caddyfile.designA`, and which is the same 55 lines as `STEP4B-STAGE2-PROCEDURE.md` §3.

| | |
|---|---|
| Inserted | `POST /api/games/verifiers` → `8095` (cap `3145728`); `/api/games/*` **minus** `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*` → `8095` (cap `65536`); `/internal/*` → `respond 404` |
| Position | immediately after the `api.ultranetwork.cc {` opening brace; the existing eleven lines untouched |
| Result | **163 lines**, sha256 `e36983eb…3fb937` — the identical byte sequence already validated and adapted on the host |
| Untouched | the existing `reverse_proxy 127.0.0.1:8081` — byte-identical, still the catch-all |
| Not inserted | **no `@records` handler; nothing routed to `8096`** |

Because the target bytes are already fixed by the rehearsal, Stage 3 has a hard hash gate: if the file written to
`/etc/caddy/Caddyfile` does not hash to `e36983eb…3fb937`, the write did not produce the reviewed target and §7 runs
immediately.

## 4. Preconditions — all read inside the window, all mandatory

**C3 checkpoint first.** The drift watch from Stage 2 is repeated: `live_sha`, `live_inode`, `live_stat`,
`canonical_sha`, `canonical_inode`, `pre_sha`, `caddy_state`, `mainpid`, `nrestarts`, `started`, `admin_config_sha`
against the C0 reference in `STEP4B-EVIDENCE.md` §C.2. The host's own clock decides every window question.

| # | Gate | Expected | On failure |
|---|---|---|---|
| 1 | Window | host time inside the approved window with **≥ 1 200 s** left | stop, write nothing |
| 2 | C3 checkpoint | `snapshot_ok=1`, `admin_rc=ok`, all fields equal to C0 | stop; drift cancels the window |
| 3 | Live file | `52111a8c…7578bf`, inode `1422108`, `root:root 644`, 3 214 B | stop |
| 4 | Canonical backup | `/root/gate2-backup/Caddyfile.20261203T110339Z` at `52111a8c…7578bf` | stop |
| 5 | Rehearsal artefact | `/root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z` at `e36983eb…3fb937` | stop |
| 6 | Caddy | `active`, `MainPID 117984`, `NRestarts 0` | stop |
| 7 | `ultranet-games` | `active`, `UnitFileState=disabled` | stop |
| 8 | Admin API | `GET /config/` → `200`, in-force config `3 823` B → `86e0a26d…074d9` | stop |
| 9 | Free space | ≥ 1 MiB under `/etc/caddy` and `/root/gate2-backup` | stop |
| 10 | Pre-write copy | `Caddyfile.pre-stage3.<STAMP>` absent | stop |

A C3 that differs from C0 is drift: **stop, cancel the window, and require a fresh Stage 1** (new copies, new stamp).
Do not repair this file, do not restore it from the backup, do not reload anything.

## 5. The execution, in order

1. **Pre-write copy.** `cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-stage3.<STAMP>`, then `cmp` it with
   the source and hash it. This is a second rollback source taken inside the window; it does not replace the canonical
   backup and does not modify it.
2. **Stage 3 — write.** The same deterministic `python3` insert as the rehearsal, with the same 55 lines from the
   same source, but written to a **new file** in the same directory — `/etc/caddy/.Caddyfile.stage3.<STAMP>` — given
   `root:root` and mode `0644` before it is used, and then **renamed over `/etc/caddy/Caddyfile` atomically**, so the
   inode changes and no half-written file is ever visible at the live path. Before the rename the staged file must
   hash to `e36983eb…3fb937`, differ from the live file, and carry `root:root 644`; after it, the live inode must
   differ from the one recorded before the write, `sha256sum` must equal `e36983eb…3fb937`, `stat` must show
   `root:root 644`, and a `diff -u` against the canonical backup must be **one hunk, +55, −0**. The staged path must
   not survive. The inode change §5 predicts is therefore produced by construction, and a write that leaves the
   inode unchanged is a STOP, not an acceptable variance.
3. **Stage 4 — validate the installed file.** `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` →
   `rc=0`. `grep -c '@records'` and `grep -c '8096'` on the installed file → `0` and `0`. If validate fails, §7
   restores at once.
4. **Stage 5 — one reload.** Journal cursor captured immediately before; then `systemctl reload caddy` **once**, then
   `journalctl -u caddy --since <cursor>` read bounded. `active`, `MainPID 117984` unchanged (a reload must not change
   the PID), `NRestarts 0`. A second reload in the same window is a STOP, not a retry.
5. **Stage 6 — verify**, per §6 below.
6. **Stage 8 — record** every observed value in `STEP4B-EVIDENCE.md`, including failures.

No `systemctl restart`, no `stop`, no `start`, no `enable`, no `daemon-reload` anywhere in this request.

## 6. Verification after the reload

| # | Check | Expected |
|---|---|---|
| 1–5 | `/api/games/status`, `/explore`, response body, unknown id, `HEAD` | `200`, `200`, `{"success":true,"games":[]}`, `404` from the Games service, `200` |
| 6 | CORS, eight captures | as `STEP4B-APPROVAL-REQUEST.md` §4: approved origin echoed with `vary: Origin`; no credentials; never `*`; unapproved origin granted nothing; `204` preflight `GET, OPTIONS` / `Accept` / `max-age: 600`; `403 cors_origin_not_allowed`; `403 cors_method_not_allowed` |
| 7 | `/internal/*`, `GET` and `POST` | `404` at the edge, service sees no such request |
| 8 | `/api/games/g`, `/g/*`, `/api/games/registry/*` | answered by the **node**, unchanged — this is what proves the negation in production |
| 9 | `/api/games/grid/day`, `/api/games/grid/answers` | answered by **Games** — proves the negation did not over-reach |
| 10 | `/api/records`, `/api/apps`, `/api/validate`, `/` | unchanged from their pre-change readings |
| 11 | Service state | `ultranet-games` still `active`, still `disabled`; `ultranet-records`, `ultranet-faucet` untouched |
| 12 | Design integrity | `+55/−0` against the canonical backup, and `grep -c '@records'` on the live file still `0` |
| caps A | `65 537` B and `3 145 729` B with `Content-Length` | **`502`** on Caddy 2.6.2, never a complete over-cap body |
| caps B | `65 537` B, chunked | **`413`**; the upstream byte count is **not** claimed |
| admin | `GET /config/` after the reload | `200`, and the newly in-force configuration is captured and recorded as the new reference |

The cap statuses are measured, not assumed: on **2.6.2** a `Content-Length` over-cap body answers `502` and a chunked
one answers `413` (`STEP4B-EVIDENCE.md` §A.5). Recording `413` for a `Content-Length` request would be recording
something this host does not produce.

## 7. Rollback — pre-authorised, and only this

Triggered by any STOP in §6, by a failed validate, by a changed `MainPID`, or by the file not hashing to
`e36983eb…3fb937`. In this order:

1. `cp -a /root/gate2-backup/Caddyfile.20261203T110339Z /etc/caddy/Caddyfile` — the canonical copy, byte-identical to
   the pre-change file;
2. `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` → must be `rc=0`;
3. `systemctl reload caddy` **once** — the second and last reload permitted in the window;
4. hash must be `52111a8c…7578bf`; `/api/games/*` must answer `404` again; `/api/records`, `/api/apps` and `/` must
   answer as they did before;
5. record the rollback in §C of the evidence with the reload count and the journal.

**Do not** stop or restart any service, do not `daemon-reload`, do not re-attempt the insertion in the same window,
and do not reuse the pre-write copy as a new canonical backup. Rollback returns the baseline; it does not repair it.

## 8. Exclusions — exhaustive, and accepted as part of approving

No `systemctl enable` or persistence change; no `daemon-reload`; no unit edits; no restart, stop or start of any
service; no second reload; no Cloudflare change including `/api/games/*` rate limits; no apex redirect; no `games.env`,
credential or binary change; **no Records routing of any kind — no `@records`, no `8096`, and no change to
`/api/records`, `/api/apps`, `/api/games/g`, `/api/games/g/*` or `/api/games/registry/*`**; no AppChain registration,
ownership, fees, tokens or anchoring; no wallet, payout, reward or transfer activity; no `git push` or merge; no
deletion of the Stage 1 and Stage 2 artefacts, which are the rollback source and the evidence.

**Design A stays locked.** This request does not reopen the matcher, the caps, the upstreams, the handler order or the
exclusions.

## 9. Approvals — recorded, with the four activation fields outstanding

| # | Field | State |
|---|---|---|
| 1 | Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03`** — recorded; the reference used in every field, table and statement of this document |
| 2 | Named platform approver | **Vladan Jotov** — named and approving, 2026-12-03T12:19:17Z |
| 3 | Named production operator | **Vladan Jotov** |
| 4 | Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)`** — local 2026-12-03, 13:40–14:10 Europe/Belgrade (CET). The window is fixed and field 5 is **`APPROVED`**; it opens at its start, and execution still waits on §4 |
| 5 | Explicit approval of this scope | **`APPROVED`** — the complete Stage 3 scope, 2026-12-03 |
| 6 | Approval date/time (UTC) | **`2026-12-03T12:19:17Z`** — the recorded time the approval instruction arrived, not a reconstructed one |
| 7 | Acceptance of the §8 exclusions | **`ACCEPTED`** — all of §8, 2026-12-03 |
| 8 | Approved design | **Design A — locked 2026-12-03**, unchanged |
| 9 | Pre-write copy under `/root/gate2-backup` approved | **`APPROVED`** — `Caddyfile.pre-stage3.<STAMP>`, 2026-12-03 |
| 10 | Stage 7 rollback pre-authorised inside the window | **`PRE-AUTHORISED`** — §7 exactly as written, 2026-12-03 |

### 9.1 The approval statement — recorded 2026-12-03T12:19:17Z

> I approve Gate 2 Step 4B Stage 3 for the shared `ultranet-games` platform service, under change reference
> `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03`, for the window `[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)`, to
> write the reviewed Design A bytes — the rehearsal hashing
> `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, additions only, no `@records` handler and nothing
> routed to `8096` — into `/etc/caddy/Caddyfile`, to validate the installed file, to reload Caddy once, and to run the
> verification of §6, with the rollback of §7 pre-authorised and the exclusions of §8 accepted.
> Recorded `2026-12-03T12:19:17Z`.

**This statement is now given**, for the reference, the window and this scope, by the approver of field 2, who is also
the operator of field 3. Fields 5, 7, 9 and 10 carry their own states above; the window opens at its start and closes
at its end, and no part of the change may run outside it.

## 10. What this request does not establish

It does not make Gate 2 pass: `ultranet-games` stays `disabled`, so a reboot after this change leaves the route pointing
at a service that does not start — that is Step 5, and this request does not touch it. It does not fix the Records
routing defect, which stays open and separate. It does not enable anything, does not touch Cloudflare, does not fund
the payout wallet, and does not extend to any later step. It does not prove the service handles an over-cap body
correctly, only that the edge refuses to deliver a complete one.

## 11. Sign-off

| Item | Value |
|---|---|
| Approving authority | UltraNet platform / production infrastructure — not a game owner |
| Approved by | **Vladan Jotov** — 2026-12-03T12:19:17Z |
| Named production operator | **Vladan Jotov** |
| Change reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03`** |
| Window (UTC start / end) | **`[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)`** — local 13:40–14:10 CET |
| Explicit scope approval (field 5) | **`APPROVED`** — full Stage 3 scope |
| §8 exclusions accepted (field 7) | **`ACCEPTED`** |
| Pre-write copy approved (field 9) | **`APPROVED`** |
| Stage 7 rollback pre-authorised (field 10) | **`PRE-AUTHORISED`** |
| Approved design | **Design A (locked 2026-12-03)** |
| Approval statement recorded | **yes — §9.1, 2026-12-03T12:19:17Z** |
| Execution status | **`APPROVED — NOT RUN`**; stages 3–8 `NOT RUN` |
| Basis | Stage 2 `PASS` (§C.3) and the artefact review 23/23 (§C.4) |

**Prepared 2026-12-03. Nothing here has run. The host was read read-only and was not modified.**
