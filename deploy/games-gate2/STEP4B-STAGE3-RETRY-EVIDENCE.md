# Step 4B Stage 3 retry — evidence form

**Status: `ROLLED BACK — NOT PASS`.** The reviewed Design A bytes went live at `2026-12-03T15:15:42Z` and were restored to
the baseline at `2026-12-03T15:20:26Z` — **4 min 44 s** live, under one approval and inside one window. Eleven of the
twelve verification checks matched the corrected expectations of `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` §3. **Check
`caps A` did not:** the `65 537`-byte body with `Content-Length` on the `65 536`-cap route answers `413` or `502`
non-deterministically. Both are refusals and the service never received a complete over-cap body, but the recorded
expectation was `413` for both cap rows, and this record does not rewrite it to fit.

| | |
|---|---|
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03`** |
| Approval | `2026-12-03T14:46:28Z`, fields 1–10, `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` §7 |
| Window | **`[2026-12-03T15:15:00Z, 2026-12-03T15:45:00Z)`** — 16:15–16:45 CET; opened and closed by the **host's** clock |
| Approver / operator | Vladan Jotov |
| Change applied | `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, `163` lines, `+55/−0` |
| Change restored | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, `108` lines, `3 214` B |
| Reloads in the window | **2** — one for the write (`15:15:43`), one for the rollback (`15:20:26`); neither a restart |
| Caddy process | `active`, `MainPID 117984` throughout, `NRestarts 0`, `ExecMainStartTimestamp` `2026-11-15 06:49:00 UTC` |
| Verdict | **`ROLLED BACK — NOT PASS`** |

All times are the host's own clock, which lags the workstation by ~23 s. No value in this form was reconstructed; every
number below was printed by the run that produced it or read back afterwards.

## 1. What ran, in order

| # | Step | Host time | Outcome |
|---|---|---|---|
| 1 | Ten preconditions (read-only) | `15:15:28Z` | **PASS** — `1 772` s left in the window |
| 2 | Pre-write copy `Caddyfile.pre-retry.20261203T151542Z` | `15:15:42Z` | `52111a8c…7578bf`, `cmp` clean |
| 3 | Stage the reviewed bytes, `root:root 0644`, atomic `mv -f` | `15:15:42Z` | `e36983eb…3fb937`, `4 888` B, inode `1422108 → 1446105` |
| 4 | `caddy validate` on the installed file | `15:15:42Z` | **`rc=0`**, `Valid configuration` |
| 5 | Reload | `15:15:43Z` | `rc=0`, `MainPID 117984`, `NRestarts 0` |
| 6 | Twelve checks, host-side and edge-side | `15:16:08Z`–`15:19:30Z` | **11 pass, 1 fail** (`caps A`, §5) |
| 7 | Rollback: stage-and-rename from the canonical copy | `15:20:26Z` | `52111a8c…7578bf`, `3 214` B, inode `1446105 → 1422108` |
| 8 | `caddy validate` on the restored file | `15:20:26Z` | **`rc=0`**, `Valid configuration` |
| 9 | Rollback reload | `15:20:26Z` | `rc=0`, `MainPID 117984`, `NRestarts 0` |
| 10 | Read-back of the restored state | `15:20:57Z` | baseline, identical to the canonical copy |
| 11 | Edge read-back | `15:21:47Z` | Games paths answered by the node again |

## 2. The ten preconditions, as read inside the window

| Gate | Expected | Observed | |
|---|---|---|---|
| 1 Window | open by the host's clock, ≥ 900 s left | `host_now=2026-12-03T15:15:28Z`, `remaining_s=1772` | **PASS** |
| 2 Drift | none against the recorded baseline | live, canonical and rehearsal all at their recorded hashes | **PASS** |
| 3 Live file | `52111a8c…7578bf`, `root:root 644`, `3 214` B | `52111a8c…7578bf root:root 644 3214 inode=1422108` | **PASS** |
| 4 Canonical backup | `52111a8c…7578bf` | `52111a8c…7578bf root:root 644 3214` | **PASS** |
| 5 Rehearsal artefact | `e36983eb…3fb937` | `e36983eb…3fb937 root:root 600 4888` | **PASS** |
| 6 Caddy | `active`, `NRestarts 0` | `active mainpid=117984 nrestarts=0` | **PASS** |
| 7 `ultranet-games` | `active` **and `enabled`** (inverted) | `active`, `enabled`, `mainpid=1066538` | **PASS** |
| 8 Admin API | `200`, `3 823` B normalised, `86e0a26d…074d9` | `200`, raw `3 824`, normalised `3 823`, `86e0a26d…074d9` | **PASS** |
| 9 Free space | available | `25 382 644` KiB free, 67 % used | **PASS** |
| 10 Pre-write copy absent | absent | absent | **PASS** |

The window gate behaved as designed in the negative direction too: an identical preflight at `15:04:44Z` printed
`STOP: window not open by the host clock` and changed nothing. That run is the reason the gate is trusted here.

## 3. The write, as it happened

| Item | Evidence |
|---|---|
| Second rollback source | `Caddyfile.pre-retry.20261203T151542Z`, `pre_sha=52111a8c…7578bf`, `cmp` clean |
| Staged file | `e36983eb…3fb937`, `root:root 644 4888` — verified **before** the rename |
| Live path never opened for writing | `mv -f` of the staged file only |
| Result | `live_sha_after=e36983eb…3fb937`, `root:root 644 4888`, `inode_after=1446105` |
| Structure | `163` lines, `@records=0`, `8096=0`, one diff hunk against the canonical copy |
| `+55/−0` | `diff -u` reports `added=56 removed=1`; the two extra lines are the `+++`/`---` headers of a single hunk — **55 added, 0 removed** |
| Validate | `validate_rc=0`, `Valid configuration` |
| Reload | exactly one, `15:15:43`, `rc=0`; journal shows `Reloading` → `admin.api … "/load"` → `load complete` → `Reloaded`, no error line |
| Process | `MainPID 117984` unchanged across the reload, `NRestarts 0` |
| Configuration in force | raw `5 816` B, normalised `5 815` B, `a6e96315bd03896665ae1cc3c28e62aea2e13b94b98d0326a9796c08d5280541` |

## 4. The twelve checks

| # | Check | Corrected expectation | Observed | |
|---|---|---|---|---|
| 1 | `GET /api/games/status` | `200` | `200` | **PASS** |
| 2 | `GET /api/games/explore` | `200` | `200` | **PASS** |
| 3 | explore body | contains `"success":true` and `"games":[]`; `economics` accepted | `{"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[],"success":true}` | **PASS** |
| 4 | `GET /api/games/explore/{unknown}` | `404` | `404` | **PASS** |
| 5 | `HEAD /api/games/explore` | `404` | `404` | **PASS** |
| 6 | CORS, eight captures | see below | all eight as recorded | **PASS** |
| 7 | `/internal/*` | `404` on `GET` and `POST` | `404`, `404` | **PASS** |
| 8 | Records paths stay with the node | `404` with the node's header | `/api/games/g`, `/g/`, `/g/abc`, `/registry/x` — `404`, `allow-credentials` present on all four | **PASS** |
| 9 | Grid paths answered by Games | `400`, no node header | `400`, no node header | **PASS** |
| 10 | Unchanged paths | `404` `404` `200` `200` | `/api/records` `404`, `/api/apps` `404`, `/api/validate` `200`, `/` `200` | **PASS** |
| 11 | Service state | Games `active`/`enabled`; records, faucet, node, Caddy `active` | exactly that, `NRestarts 0` on Games and Caddy | **PASS** |
| 12 | Design integrity | `+55/−0`, `grep -c '@records'` = `0` | `e36983eb`, `163` lines, one hunk, `@records=0`, `8096=0` | **PASS** |
| caps A | `65 537` B and `3 145 729` B with `Content-Length` | **`413` for both** | `413` and `502` in a **non-deterministic** pattern | **FAIL** |
| caps B | `65 537` B, chunked | `413` | `413` on every repeat | **PASS** |

### 4.1 The eight CORS captures

| Capture | Observed |
|---|---|
| Approved origin echoed on `GET` | yes, with `vary: Origin` |
| `access-control-allow-credentials` | absent (`0`) |
| `access-control-allow-origin: *` | never (`0`) |
| Unapproved origin granted nothing | `0` header lines |
| Preflight `204` | `204`, `GET, OPTIONS`, `Accept`, `max-age: 600` |
| Unapproved-origin preflight | `403` `cors_origin_not_allowed` |
| Disallowed method | `403` `cors_method_not_allowed` (`OPTIONS` with `access-control-request-method: POST`) |
| Approved origin `GET` body | the catalog body of check 3 |

### 4.2 The safety property, as measured rather than argued

`journalctl -u ultranet-games --since '2026-12-03 15:15:00'` contains **0** lines for the whole window, and the unit
stayed `active` with `NRestarts 0`. The safety claim of §3 — *the service never receives a complete over-cap body* — is
therefore observed, not assumed, and the cap row failure does not weaken it: a `502` here is a refusal that arrives by
a different path, not an acceptance.

## 5. The failure, stated plainly

`STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` §3 records `caps A` as **`413` for both** over-cap bodies with
`Content-Length`. Measured directly against Caddy on the host, five and three repeats:

```
events     65537 B  Content-Length   502 502 413 413 502
verifiers 3145729 B Content-Length   413 413 413 413 413
events     65537 B  chunked          413 413 413 413 413
events    131072 B  Content-Length   502 413 502
```

**The cause is in Caddy's own log, not in the matcher.** For the `502`s:

```
{"level":"error","logger":"http.log.error","msg":"readfrom tcp 127.0.0.1:51356->127.0.0.1:8095:
 {id=stwcxg6ki} requestbody.errorWritingRequestBody …"}
```

When the overage is one or two bytes, Caddy has already begun writing the body to the upstream when the limit is hit,
so the refusal surfaces as `502` from a failed upstream write; at a larger overage, and for a chunked body, it refuses
before streaming and returns `413`. **Both are refusals; neither is an acceptance.**

Two further measurements bound the behaviour, and neither is a claim about what should happen:

* a body **below** the cap reaches the service — `1 000`, `8 000`, `16 000`, `17 000` and `32 768` B are answered `400`
  by the service through Caddy, and `400` by `8095` directly;
* at `65 530` B, **`8095` answers `413` by itself** — the service has its own limit below `65 536`, and Caddy merely
  relays that answer. The exact service-side threshold was not pinned, because pinning it is a different measurement
  from the one this window authorised.

No expectation was adjusted to fit this, and no second insertion was attempted. The failure is recorded as a failure.

## 6. The rollback, against §5

| # | Requirement | Evidence | |
|---|---|---|---|
| 1 | Restore source is the **canonical copy** | `staged_sha=52111a8c…7578bf` from `/root/gate2-backup/Caddyfile.20261203T110339Z` | **VERIFIED** |
| 2 | Staged file's hash and mode **echoed before use** | `staged_sha=52111a8c…7578bf`, `staged_stat=root:root 644 3214` | **VERIFIED** |
| 3 | Atomic rename, live path never opened for writing | `mv -f` of the staged file; `leftover_staged=0` afterwards | **VERIFIED** |
| 4 | **Inode changed** | `inode_before=1446105` → `inode_after=1422108` | **VERIFIED** |
| 5 | SHA-256 is the baseline | `live_sha=52111a8c…7578bf`; independent re-read at `15:20:57Z` agrees | **VERIFIED** |
| 6 | Ownership and mode | `stat=root:root 644 3214`; `mtime=2026-10-31 13:38:53` preserved by `cp -a` | **VERIFIED** |
| 7 | `caddy validate` → `rc=0` | `validate_rc=0`, `Valid configuration` | **VERIFIED** |
| 8 | **Exactly one** rollback reload | `reload_rc=0` at `15:20:26`; journal pair `Reloading`/`Reloaded`, `load complete`, no error line | **VERIFIED** |
| 9 | Caddy `active`, `MainPID` unchanged, no restart | `active mainpid=117984 nrestarts=0`, `ExecMainStartTimestamp` still `2026-11-15 06:49:00 UTC` | **VERIFIED** |
| 10 | **Total reload count for the window** | **two** — `15:15:43` (write) and `15:20:26` (rollback); §5 permits exactly these two | **VERIFIED** |
| 11 | Configuration in force back to the baseline | raw `3 824` B, normalised `3 823` B, `86e0a26d…074d9` | **VERIFIED** |
| 12 | File identical to the canonical copy | `diff -q` reports identical; `108` lines, `@records=0`, `8096=0`, `8095=0` | **VERIFIED** |
| 13 | No artefact deleted | canonical, `pre-stage3`, `pre-retry`, rehearsal, the two diffs and the adapted JSON all still present | **VERIFIED** |
| 14 | No temporary file left | `leftover_staged=0` under `/etc/caddy` | **VERIFIED** |

The inode returned to `1422108`, the value it held before the write. That is consistent with the freed inode being
reused immediately; it is recorded as observed, and the reuse is an interpretation, not a measurement.

## 7. Public state after the rollback

Measured from the workstation at `15:21:47Z`. Every Games path is answered by the node again, carrying the node's own
`access-control-allow-credentials` header, which is what the baseline does:

| Path | Status | Node header |
|---|---|---|
| `/api/games/status` | `404` | present |
| `/api/games/explore` | `404` | present |
| `/api/games/explore/abc` | `404` | present |
| `/api/games/events` | `404` | present |
| `/api/games/grid/day` | `404` | present |
| `/api/games/verifiers` | `404` | present |
| `HEAD /api/games/explore` | `404` | present |
| `POST /api/games/events` | `404` | present |
| `/internal/secret` | `404` | present |
| `/api/records`, `/api/apps` | `404`, `404` | — |
| `/api/validate`, `/` | `200`, `200` | — |

The Games CORS layer is out of the path: a preflight that answered `204` with `GET, OPTIONS` / `Accept` /
`max-age: 600` under Design A answers `200` again, and the origin is echoed by the node's own CORS handling rather than
by the Games service. That difference is the clearest single indicator that Design A is no longer in force.

## 8. State summary

| | Before the write | After the write | After the rollback |
|---|---|---|---|
| Live file | `52111a8c…7578bf` | `e36983eb…3fb937` | `52111a8c…7578bf` |
| Size / lines | `3 214` B / `108` | `4 888` B / `163` | `3 214` B / `108` |
| Inode | `1422108` | `1446105` | `1422108` |
| In-force configuration | `3 823` B `86e0a26d…` | `5 815` B `a6e96315…` | `3 823` B `86e0a26d…` |
| `/api/games/*` at the edge | node `404` | Games `200` | node `404` |

## 9. What this record does not establish

* that the `502` cannot occur at a larger overage under different timing — it was observed at `131 072` B as well, so
  the split is a property of how the refusal surfaces, and **any future record should expect a refusal, not a code**;
* that the service-side limit is `65 536` — the only measured bound is that `65 530` B is refused by `8095` itself and
  `32 768` B is accepted, so the threshold lies between them and was not pinned;
* that Cloudflare behaves like the origin — the cap checks were made **directly against Caddy** with
  `--resolve …:443:127.0.0.1 -k` precisely because the CDN is in front of the edge;
* that Records routing is any closer — it waits on a `PASS` that did not happen, and its own approval request remains
  `PROPOSED — NOT APPROVED`.

## 10. Status

| Item | Value |
|---|---|
| State | **`ROLLED BACK — NOT PASS`** |
| Reference | **`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-RETRY-2026-12-03`** |
| Live file | **`52111a8c…7578bf`** — the baseline, identical to the canonical copy |
| Live for | **4 min 44 s**, `15:15:42Z` → `15:20:26Z` |
| Checks | **11 of 12 pass**; `caps A` fails on a non-deterministic `413`/`502` |
| Safety property | **held** — the service journal has `0` lines for the window |
| Rollback | **§5 exactly**, one reload, `MainPID` unchanged, `NRestarts 0` |
| Records routing | **not run**, and not permitted to be |
| Repository | this form only; no commit, push or merge |

**The change is not live. The window closed with the baseline in place, and the next attempt needs a new reference, a
new window and its own approval — with `caps A` recorded as a refusal that may answer `413` or `502`.**
