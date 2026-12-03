# Proposal — Step 4B Stage 3 retry, Design A unchanged, corrected expectations

**`PROPOSED — NOT APPROVED`.** This is not a re-run of a spent approval. The window of
`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03` is used and closed, and its rollback pre-authorisation went with it. **A
retry needs a new reference, a new explicit approval and a new execution window**, and this document authorises none of
them.

**The change is not re-designed.** The bytes to be inserted are the same byte-verified rehearsal,
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — Design A, additions only, no `@records` handler,
nothing routed to `8096`, the existing `reverse_proxy 127.0.0.1:8081` untouched and still the catch-all. Design A stays
locked; this proposal changes what the run **expects to observe**, not what it writes.

## 1. Why a retry is legitimate rather than a second attempt at the same thing

Stage 3–6 ran on 2026-12-03 and were rolled back after four checks did not match the expectations written at the time.
None of the four was a routing, matcher, cap, upstream or handler-order defect: each was a documented expectation
contradicted by the component it described (`STEP4B-EVIDENCE.md` §C.5, §C.7). The configuration itself passed every
structural check, and 27 of the checks passed against it.

So the retry is the same change with a record that no longer asks it to produce answers the host does not produce. That
distinction is the whole basis for retrying, and it is recorded rather than assumed.

## 2. Corrected expectations — the four that changed

| # | Check | Old expectation | **Retry expects** | Why |
|---|---|---|---|---|
| 3 | `GET /api/games/explore` body | exact `{"success":true,"games":[]}` | a body **containing** `"success":true` and `"games":[]`; the extra `economics` object is expected and accepted | the service adds `economics`; the recorded string is a subset of the live payload |
| 5 | `HEAD /api/games/explore` | `200` | **`404`** | the service implements no `HEAD`; the `404` was proved to be the service's own answer on loopback, not the edge's |
| caps A | `65 537` B and `3 145 729` B with `Content-Length` | `502` | **`413`** | measured **directly against Caddy on the host** with `--resolve …:443:127.0.0.1 -k`: the host is a source build reporting a bare `2.6.2`, and it answers `413` where the official 2.6.2 **release** answers `502` |
| caps B | `65 537` B, chunked | `413` | `413` — but the upstream byte count is **not claimed** | a chunked body carries no length, so nothing can be compared |

The full history of the correction is in `STEP4B-STAGE3-APPROVAL-REQUEST.md` §6.1 and `STEP4B-EVIDENCE.md` §C.7. The
original expectations are still visible in §C.5's first column; nothing was rewritten to fit.

## 3. Checks that stay exactly as they were

All of the following are retained without change, because they passed on measured behaviour rather than on a guess:

* the twelve verification checks of §6 in everything except rows 3, 5 and the two cap rows;
* the **eight CORS captures** — approved origin echoed with `vary: Origin`, no credentials, never `*`, an unapproved
  origin granted nothing, `204` preflight with `GET, OPTIONS` / `Accept` / `max-age: 600`, and the two `403` refusals;
* `/internal/*` → `404` on `GET` and `POST`, with the service seeing no such request;
* `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*` still answered by the **node** — the negation, proved in
  production rather than in a rehearsal;
* `/api/games/grid/day` and `/api/games/grid/answers` answered by **Games** — the negation did not over-reach;
* `/api/records`, `/api/apps`, `/api/validate` and `/` unchanged from their pre-change readings;
* **the safety property, restated as the only cap claim that matters:** the service never receives a complete over-cap
  body. On the host this was observed, not assumed — the Games journal recorded **0** lines mentioning `events` for the
  interval;
* `+55/−0` against the canonical backup, and `grep -c '@records'` on the live file still `0`.

## 4. Preconditions — one of them has genuinely changed

The ten gates of `STEP4B-STAGE3-APPROVAL-REQUEST.md` §4 stand, with one amendment forced by events:

| Gate | Was | **Now** |
|---|---|---|
| 7 | `ultranet-games` `active`, `UnitFileState=disabled` | `active`, **`UnitFileState=enabled`** — the enable step ran on 2026-12-03T14:30:53Z. `enabled` is now the correct state and **must not be changed by this run**; a window that finds it `disabled` has been preceded by something unexplained, and that is a STOP |

That inversion is worth stating plainly: before the enable step, a reboot during a change left the service down, which
made an abandoned window safe. A reboot now brings it back — and if the route is live and the service is unhealthy, the
edge answers `502` rather than `404`. That is a change in the risk profile of the window, not in its procedure.

Everything else is re-read from the host inside the new window: the live file at `52111a8c…7578bf`, the canonical backup,
the rehearsal artefact at `e36983eb…3fb937`, Caddy `active` with an unchanged `MainPID` and `NRestarts 0`, the admin
fingerprint at `86e0a26d…074d9` (`3 823` B normalised; a raw capture is one byte longer because of Caddy's trailing
newline), free space, and the pre-write copy absent.

## 5. How the retry runs, and what has to happen before it may

**Local first, production later.** The steps, in order, each a separate authorisation:

1. **A fresh rehearsal on a copy — no host write.** Repeat the Stage 2 shape: fetch the live file read-only, apply the
   same 55 lines, and assert the result hashes to `e36983eb…3fb937`, differs by `+55/−0`, and validates and adapts with
   the host's own binary. If the live file is no longer `52111a8c…7578bf`, the rehearsal is against a different baseline
   and the retry waits: **drift is not something to work around**.
2. **Evidence review.** §2's corrected expectations and the rehearsal artefacts reviewed and recorded before approval is
   requested, not after.
3. **A new approval request** naming the reference, the window, the operator, the acceptance of the exclusions and the
   rollback pre-authorisation — a document of its own, not an amendment to the spent one.
4. **The window**, in which Stage 3–8 run as before: stage the new file and rename over the live path, validate the
   installed file, one reload, the corrected §6 checks, rollback if triggered, and the record.

**Rollback is unchanged in mechanism and stricter in wording.** `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7.1 now prescribes
stage-and-rename: canonical bytes to a separate temporary file in the same directory, `root:root 0644`, the SHA-256 echoed
and checked before the replacement, an atomic `mv`, the result verified, `caddy validate`, and exactly one reload inside
the window. That procedure was written after the 2026-12-03 rollback and describes what actually ran; it does not
retroactively authorise the difference, which `STEP4B-ROLLBACK-VERIFICATION.md` §2 still records.

## 6. This retry goes first — and the Records change waits on its verdict

**Agreed order: this retry runs first; the Records routing change runs only after this one records `PASS`.**

| | |
|---|---|
| Why this one first | its own change is independent of Records, and Design A already excludes the three Records paths; it adds the `/internal/*` → `404` handler that keeps `/internal/v1/anchor` unreachable, which the Records change deliberately does not duplicate |
| What the other change waits for | this retry's recorded `PASS` — its approval request (`RECORDS-ROUTING-APPROVAL-REQUEST.md` §2) makes that the first check of its window |
| If this retry is stopped or rolled back | the live file returns to `52111a8c…7578bf`; the Records change is then **not** run, because applying it to that baseline is a different change needing its own proposal |

Nothing in this retry depends on Records, and nothing here is a prerequisite for anything other than the change listed
above. The Records work is not a reason to widen this scope.

## 7. What this retry must not do

No change to Design A's bytes, matcher, caps, upstreams or handler order; no `@records`; nothing to `8096`; no Records
routing of any kind; no Cloudflare change; no `games.env`, credential, unit or binary change; no `systemctl enable`,
`disable`, `start`, `stop` or `restart`; no `daemon-reload`; no second reload; no second insertion attempt in the same
window; no deletion of the Stage 1 copies, the Stage 2 rehearsal or the Stage 3 in-window pre-write copy.

**Records routing is a different change** (`RECORDS-ROUTING-PROPOSAL.md`) and is not a prerequisite for this one. The
two are independent, and §5 of that proposal records the sequencing decision as the owner's.

## 8. What this proposal does not establish

* that the change is safe because it passed before — it is safe because the checks are measured on the host, which is
  what the corrected expectations now require;
* that Gate 2 completes — the route becomes live, but Records stays unrouted and the gate row moves only on recorded host
  answers;
* that the public edge behaves as the origin does — Cloudflare is in front of it, which is exactly why cap checks are
  measured **directly** against Caddy on the host rather than through the CDN.

## 9. Approval fields — all outstanding

| # | Field | State |
|---|---|---|
| 1 | Change reference for the retry | **`NOT GIVEN`** |
| 2 | Named approver | **`NOT GIVEN`** |
| 3 | Named operator | **`NOT GIVEN`** |
| 4 | Execution window `[UTC start, UTC end)` | **`NOT GIVEN`** |
| 5 | Explicit approval of the retry scope | **`NOT GIVEN`** |
| 6 | Acceptance of the corrected expectations of §2 | **`NOT GIVEN`** |
| 7 | Acceptance of the exclusions of §7 | **`NOT GIVEN`** |
| 8 | Rollback pre-authorised inside the window | **`NOT GIVEN`** |
| 9 | Approval time (UTC) | **`NOT GIVEN`** |

**Nothing here is authorised. A new reference, a new window and a new approval are required, and the host has not been
contacted in preparing this document.**
