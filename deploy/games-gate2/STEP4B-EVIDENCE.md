# Step 4B — evidence form (Design A)

**Status: APPROVED — STAGE 1 EXECUTED AND PASSED 2026-12-03T11:03:39Z; STAGES 2–8 `NOT RUN`, §D `NOT RUN`.**
Approval: `ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`, Stage 1 window `[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`,
approver and operator Vladan Jotov. **Stage 2 is authorised for its own window,
`[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`, under the same reference** (`STEP4B-APPROVAL-REQUEST.md` §8.3). §A is design review evidence gathered on 2026-12-03 without modifying the host; §B is the
read-only host state as observed. Procedure: `plan-step4b-games-route-revised-20261203_101052.md`.

## A. Design record — Design A, locked by the owner 2026-12-03

| | |
|---|---|
| Design | **A** — Games route only, additions only |
| In scope | `POST /api/games/verifiers` → `8095` (cap `3145728`); `/api/games/*` minus the records paths → `8095` (cap `65536`); `/internal/*` → `404` |
| Excluded | `@records`; any route to `8096`; any change to `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`; the existing `reverse_proxy 127.0.0.1:8081` stays byte-identical and stays the catch-all |

### A.1 Where the Records paths actually belong

`src/games/api.rs` is the authority on which paths are the Games service's:

| Route (source) | Owner |
|---|---|
| `GET /api/games/status` (`:455`), `GET /api/games/grid/day` (`:456`), `GET /api/games/days/{game}/{date}` (`:457`) | Games |
| `/api/games/catalog*` (`:458`–`:465`), `/api/games/verifiers*` (`:468`–`:476`) | Games |
| `GET /api/games/explore`, `/explore/{game_id}` (`:477`–`:478`), `OPTIONS` variants (`:482`–`:484`) | Games |
| `/api/games/auth/*` (`:488`–`:490`), `POST /api/games/grid/answers` (`:491`), `POST /api/games/chess/results` (`:492`) | Games |
| `POST /api/games/events` (`:494`), `/api/games/matches*` (`:496`–`:497`), `/api/games/wallet/{address}` (`:498`), `POST /api/games/withdraw` (`:499`), `GET /api/games/payouts/{id}` (`:500`) | Games |
| `/api/games/g`, `/api/games/g/*` | **Records** — not in the table above; the records handler in the example owns them |
| `/api/games/registry/*` | **Records** — same |

`/api/games/grid/*` is therefore a Games route, and any exclusion phrased as `g*` would take it away.

### A.2 The matcher matrix — Caddy v2.6.2

Local binary: `v2.6.2 h1:wKoFIxpmOJLGl3QXoo6PNbYvGW4xLEgo32GPBEjWL8o=`
(sha256 `04f4755f82f0e8af8e0b388342ccd06b2a913f84722b6a60d24f3d6c6bb1daad`) — the official release for that version.
Three site blocks differing only in the matcher, in front of stub upstreams returning `UPSTREAM=<name>` and an
`X-Upstream` header.

**The production binary is not byte-identical to this one, and it need not be.** `caddy version` on the host prints a
bare **`2.6.2`** with no `h1:` build hash, so it is a build from source rather than the release artifact. Their
`http.*` module sets differ in exactly one entry, **`http.handlers.tracing`** (present in the release, absent on the
host): local 55, production 54. Every module Design A depends on is present in both — `http.handlers.request_body`,
`http.handlers.reverse_proxy`, `http.handlers.subroute`, `http.handlers.static_response`, `http.handlers.headers`,
`http.handlers.encode`, `http.matchers.path`, `http.matchers.not`, `http.matchers.method`, `http.matchers.host`,
`http.matchers.header` — **11 of 11**. That is parity of the relevant modules, not of the artifacts, which is why
Stage 2 validates with the host's own binary.

The matrix is **23 requests over 21 distinct paths** — `explore` is exercised as `GET`, `OPTIONS` and `HEAD`.

| Path | method | V1 `handle /api/games/*` | V2 `not path /api/games/g*` | **V3 Design A** | required |
|---|---|---|---|---|---|
| `/api/games/status` | GET | Games | Games | **Games** | Games |
| `/api/games/explore` | GET | Games | Games | **Games** | Games |
| `/api/games/explore/abc123` | GET | Games | Games | **Games** | Games |
| `/api/games/grid/day` | GET | Games | **node ✗** | **Games** | Games |
| `/api/games/grid/answers` | POST | Games | **node ✗** | **Games** | Games |
| `/api/games/catalog` | GET | Games | Games | **Games** | Games |
| `/api/games/days/grid/2026-12-03` | GET | Games | Games | **Games** | Games |
| `/api/games/wallet/ultra1xyz` | GET | Games | Games | **Games** | Games |
| `/api/games/verifiers` | POST | Games | Games | **Games** | Games |
| `/api/games/events` | POST | Games | Games | **Games** | Games |
| `/api/games/explore` | OPTIONS | Games | Games | **Games** | Games |
| `/api/games/explore` | HEAD | Games (200, `X-Upstream: games`) | Games | **Games** | Games |
| `/api/games/g` | GET | **Games ✗** | node | **node** | node |
| `/api/games/g/` | GET | **Games ✗** | node | **node** | node |
| `/api/games/g/abc` | GET | **Games ✗** | node | **node** | node |
| `/api/games/registry/x` | GET | **Games ✗** | **Games ✗** | **node** | node |
| `/api/games/registry/game/abc` | GET | **Games ✗** | **Games ✗** | **node** | node |
| `/api/records` | GET | node | node | **node** | node |
| `/api/apps` | GET | node | node | **node** | node |
| `/api/validate` | GET | node | node | **node** | node |
| `/` | GET | node | node | **node** | node |
| `/internal/secret` | GET | `404` | `404` | **`404`** | `404` |
| `/internal/items` | POST | `404` | `404` | **`404`** | `404` |

V1 fails on four paths, V2 on four, **V3 on none**. `/internal/*` was `404` at the edge in every variant and the node
stub logged **0** requests for it — the handler answers before the proxy.

The `HEAD` row is classified by the `X-Upstream` header because `HEAD` carries no body; the first matrix run could
only report `200` with an unidentifiable upstream, so the stub was changed to send that header and the row re-run.

### A.3 Compile-time on the real file

The production Caddyfile was read read-only (`cat`, no write) and hashed locally, so the copy under test is the
installed file.

| Check | Result |
|---|---|
| Fetched copy | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`, 3 214 B, 108 lines — equals the host's |
| Inserted after the site opening brace | 163 lines, `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` |
| `diff -u` original → inserted | 1 hunk, **+55 added, −0 removed** |
| The eleven existing lines | matched verbatim in the result, unmodified — no re-indent, no reorder |
| `grep -c '@records'` in the result | **0** |
| `grep -c '8096'` in the result | **0** |
| `caddy validate --config … --adapter caddyfile` (2.6.2) | `Valid configuration` |
| `caddy adapt` compiled order for `api.ultranetwork.cc` | 1. `path /api/games/verifiers` + `method POST` → handle<br>2. `path /api/games/*` + `NOT path /api/games/g, /api/games/g/*, /api/games/registry/*` → handle<br>3. `path /internal/*` → handle<br>4. unmatched → handle (the untouched bare `reverse_proxy 127.0.0.1:8081`) |

The fourth entry matters: the adapter compiles the existing bare `reverse_proxy` into the final unmatched handler by
itself, so the catch-all needs **no restructuring** and the additions-only property survives contact with the real
adapter.

### A.4 Rollback rehearsal, files only

| Step | Result |
|---|---|
| Backup copy of the fetched file | `52111a8c…7578bf` |
| Applied file | `e36983eb…3fb937`, 163 lines |
| Restored from backup | `52111a8c…7578bf` — `cmp` reports byte-identical to the original |
| `caddy validate` on the restored file | `Valid configuration` |

This proves the restore path returns the baseline bytes. It is a file rehearsal, not a host rehearsal: the host
procedure also reloads Caddy and re-checks the edge, and that is Stage 7's job.

### A.5 Body caps — the status depends on the framing, and on the version

Same configuration and path, both versions, both framings:

| Request | Caddy **2.6.2** (the host) | Caddy **2.8.4** (the harness) |
|---|---|---|
| `/api/games/events` 65 536 B, `Content-Length`, at cap | `200`; upstream `read=65536`, complete | `200`, `read=65536` |
| `/api/games/events` 65 537 B, **`Content-Length`**, 1 over | **`502`**; upstream `read=65536`, then the connection aborted | `413`, `read=65536` |
| `/api/games/events` 65 536 B, **chunked**, at cap | `200`; upstream logged `content_length=0` | `200`, same |
| `/api/games/events` 65 537 B, **chunked**, 1 over | **`413`**; upstream logged `content_length=0` — **byte count NOT VERIFIED** | `413` |
| `/api/games/verifiers` 3 145 728 B, `Content-Length`, at cap | `200`; `read=3145728`, complete | `200`, `read=3145728` |
| `/api/games/verifiers` 3 145 729 B, `Content-Length`, 1 over | **`502`**; `read=3145728`, then aborted | `413`, `read=3145728` |
| `/api/games/verifiers` 3 145 729 B, `Expect: 100-continue` sent **or** suppressed | **`502`** both ways | `413` both ways |
| `POST /api/records` 32 769 B | `200` from the **node** — Games logged `0` requests; Design A routes it to the catch-all and adds no cap | — |

What this changes in the record, stated without discrediting the earlier result:

* **`413` was not wrong; it does not transfer.** `VALIDATION-RESULTS.md` lines 46–47 and 123–124 measured `413` under
  Caddy **2.8.4**, and 2.8.4 answers `413` for both framings. On the host's **2.6.2** the same request returns `502`
  when it carries a `Content-Length` and `413` when it is chunked. The harness result holds for its own version and
  framing.
* **"Refused before the service saw them, leaving nothing in its journal" is too strong.** With a known length the
  upstream receives the request and exactly cap-many bytes before the abort.
* **The chunked byte count is unknown.** With no `Content-Length` there is nothing to compare against, so how many
  bytes reached the upstream is **NOT VERIFIED**; only the client status (`413`) is measured.

What holds in both cases, and is all that Stage 6 may claim: **the service never receives a complete over-cap body.**

## B. Host state, read-only, 2026-12-03T10:30:37Z

| Fact | Value | Status |
|---|---|---|
| `/etc/caddy/Caddyfile` sha256 | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | **re-verified** — identical to Stage 0 at 10:15:09Z |
| `stat` | `root:root 644`, 3 214 B, mtime `2026-10-31 13:38:53Z` | **re-verified** — unchanged |
| `grep -c '@records' /etc/caddy/Caddyfile` | **0** | **new** — the records handler has never been in this file |
| `caddy` | `active`, `MainPID=117984` | **re-verified** |
| `ultranet-games` | `active`, `UnitFileState=disabled`, `MainPID=1066538` | **re-verified** |
| `ultranet-records.service` | `active`, `MainPID=641137` | **new** — previously seen only as a listening process |
| Listeners | `8096 ultranet-record` · `8095 ultranet-games` · `8090 ultranet-faucet` · `8081 UltraNet` | **re-verified** |
| `/api/games/*` at the public edge | — | **NOT re-verified** — deliberately not measured; the last reading is Phase A, 2026-12-01 |
| Games binary and unit hashes | — | **NOT re-verified** — outside this step |
| Records loopback answers | `/api/games/g` → `200`; `/api/records`, `/api/apps`, `/api/games/registry/x` → `404` | measured 2026-12-03 earlier in the same review |

## C. Stages

| Stage | State |
|---|---|
| 0 — Preconditions in the new window | **`PASS`** at 2026-12-03T11:03:39Z — every gate below re-read from the host |
| 1 — Backup, two copies, canonical validated | **`PASS`** at 2026-12-03T11:03:39Z — see §C.1 |
| 2 — Rehearsal on a temporary copy | **`AUTHORISED — NOT RUN`** — window `[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`; record in §C.2 |
| 3 — Insert into the live file | `NOT RUN` |
| 4 — Validate the installed file | `NOT RUN` |
| 5 — Reload, cursor-bounded journal | `NOT RUN` |
| 6 — Verify, twelve checks | `NOT RUN` |
| 7 — Rollback (only if triggered) | `NOT RUN` |
| 8 — Record and commit | `NOT RUN` |

### C.1 Stage 1 executed — 2026-12-03T11:03:39Z

Precondition gate, read from the host immediately before the operation, **all met** — otherwise nothing is written:

| Gate | Value |
|---|---|
| Window | `[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`, **681 s remaining** at the start; still inside it at the end |
| `sha256sum /etc/caddy/Caddyfile` | `52111a8c…7578bf` — equals the baseline |
| `stat` | `root:root 644`, 3 214 B, mtime `2026-10-31 13:38:53Z` |
| `caddy` | `active`/`running`, `MainPID=117984`, started `2026-11-15 06:49:00Z` |
| `ultranet-games` | `active`, `UnitFileState=disabled` |
| Free space | 25 385 632 KiB on `/root` and `/etc/caddy` |
| `$STAMP` unused | yes |

The operation, and only this:

```
stamp=20261203T110339Z
install -d -m 0700 /root/gate2-backup                              rc=0   (drwx------ root:root)
cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.20261203T110339Z        rc=0
cp -a /etc/caddy/Caddyfile /etc/caddy/Caddyfile.pre-20261203T110339Z            rc=0
```

| Check | Result |
|---|---|
| canonical path | `/root/gate2-backup/Caddyfile.20261203T110339Z` |
| canonical `sha256` | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` |
| canonical `stat` | `root:root 644 3214 mtime=2026-10-31 13:38:53Z` |
| secondary path | `/etc/caddy/Caddyfile.pre-20261203T110339Z` |
| secondary `sha256` | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` |
| secondary `stat` | `root:root 644 3214 mtime=2026-10-31 13:38:53Z` |
| `cmp` source↔canonical | identical |
| `cmp` source↔secondary | identical |
| both hash to the baseline | yes |
| `caddy validate --config "$CANONICAL" --adapter caddyfile` | **`Valid configuration`**, `rc=0` — run on the **backup**, not the live file |

Post-state, re-read after the operation:

| Fact | Value |
|---|---|
| Live file `sha256` | `52111a8c…7578bf` — **unchanged**; mtime still `2026-10-31 13:38:53Z` |
| `caddy` | `active`/`running`, `MainPID=117984`, `ExecMainStartTimestamp` still `2026-11-15 06:49:00Z` |
| `NRestarts` / `Result` | `0` / `success` |
| Listeners | `*:443` fd=8 and `*:80` fd=7, both owned by pid 117984 |
| Admin API | `GET /config/` → `200`; `GET /config/apps/http/servers` → `200` |
| Handlers in force for `api.ultranetwork.cc` | **1 entry only** — the catch-all; no Games route is live, which is the expected state for a Stage 1 that changes no configuration |
| `ultranet-games` | `active`, `disabled` — untouched |
| `ultranet-records.service`, `ultranet-faucet` | `active` — untouched |
| Journal, Stage 1 interval `11:03:00Z`→`11:03:52Z` | **`captured_lines=0`** — recorded as zero, and it proves nothing on its own |
| Journal, whole window `10:15:00Z`→now | 0 lines |
| Reload-related lines in the window | **none** |

**`caddy adapt` output depends on the path it is given, and that is not a config difference.** Adapting the live file
and the backup yields JSON differing in exactly one field: `file_server` auto-hides the config file it was loaded
from, so the live run carries `"hide":["/etc/caddy/Caddyfile"]` and the backup run carries
`"hide":["/root/gate2-backup/Caddyfile.20261203T110339Z"]`. Three consecutive adapts of the **same** path are
byte-identical (`87c76cdc…5225`), so the adapter is deterministic and the difference is path-derived metadata only.
Any later comparison of adapted output must use the same path, or ignore that field.

**Stages 2–8 were not attempted.** No rehearsal, no insertion, no reload, no verification run in this window.

### C.2 Stage 2 — authorised window and checkpoints

**Authorised window `[2026-12-03T12:00:00Z, 2026-12-03T12:15:00Z)`**, same reference,
`STEP4B-APPROVAL-REQUEST.md` §8.3. Snapshots are written on the **workstation** under `/tmp/step4b-snapshots/`; no log,
temp file or process is created on the host, so the watch cannot cause the drift it looks for. A checkpoint counts only
as a saved file carrying both `snapshot_ok=1` and `admin_rc=ok`.

| Field | Baseline | **C0** `11:32:19Z` | C1 | C2 |
|---|---|---|---|---|
| `live_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | `PENDING` | `PENDING` |
| `live_inode` | `1422108` | `1422108` | `PENDING` | `PENDING` |
| `live_stat` | `root:root 644 3214 mtime=2026-10-31 13:38:53.027101005 +0000` | identical | `PENDING` | `PENDING` |
| `canonical_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | `PENDING` | `PENDING` |
| `canonical_inode` | `3251` | `3251` | `PENDING` | `PENDING` |
| `pre_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | `PENDING` | `PENDING` |
| `caddy_state` | `active` | `active` | `PENDING` | `PENDING` |
| `mainpid` | `117984` | `117984` | `PENDING` | `PENDING` |
| `nrestarts` | `0` | `0` | `PENDING` | `PENDING` |
| `started` | `Sun 2026-11-15 06:49:00 UTC` | identical | `PENDING` | `PENDING` |
| `rehearsal_files` | `0` | `0` | `PENDING` | `PENDING` |
| `admin_bytes` | `3 823` | `3 823` | `PENDING` | `PENDING` |
| `admin_config_sha` | `86e0a26d…074d9` | `86e0a26d…074d9` | `PENDING` | `PENDING` |
| `admin_rc` | `ok` | `ok` | `PENDING` | `PENDING` |

**C0 — `MATCH` at `2026-12-03T11:32:19Z`**: 14 of 14 fields reproduced exactly, `snapshot_ok=1`, `admin_rc=ok`,
capture `/tmp/step4b-snapshots/20261203T113242Z-c0.txt`. The window was still safe to use.

**Two baseline strings were corrected before this comparison ran, and the reason is recorded rather than hidden.** The
plan carried `live_stat` as `…027101005Z` and `started` as `2026-11-15 06:49:00Z`; `stat` and `systemctl` on the host
print `…027101005 +0000` and `Sun 2026-11-15 06:49:00 UTC`. Both pairs were confirmed to be the *same instant* by
epoch — `1793453933.027101005` and `1794725340` respectively — and `2026-11-15` is a Sunday. The baselines were
rewritten to the host's own rendering so C1 and C2 compare byte-for-byte with no normalisation step that could hide a
real difference. **This is a documentation correction, not drift.**

## D. Checks after the reload — NOT RUN

| # | Check | Expected | Observed |
|---|---|---|---|
| 1–5 | `/api/games/status`, `/explore`, body, unknown id, `HEAD` | `200`, `200`, `{"success":true,"games":[]}`, `404` from the service, `200` | `NOT RUN` |
| 6 | CORS, eight captures | as `STEP4B-APPROVAL-REQUEST.md` §4 | `NOT RUN` |
| 7 | `/internal/*` GET and POST | `404`, service untouched | `NOT RUN` |
| 8 | `/api/games/g`, `/g/*`, `/api/games/registry/*` | node, unchanged | `NOT RUN` |
| 9 | `/api/games/grid/day`, `/grid/answers` | Games | `NOT RUN` |
| 10 | `/api/records`, `/api/apps`, `/api/validate`, `/` | unchanged | `NOT RUN` |
| 11 | service state | `active`, `disabled` | `NOT RUN` |
| 12 | design integrity | additions only, `@records` count `0` | `NOT RUN` |
| caps A | 65 537 B and 3 145 729 B, `Content-Length` | **`502`**, never a complete over-cap body | `NOT RUN` |
| caps B | 65 537 B, chunked | **`413`**; upstream byte count not claimed | `NOT RUN` |

## E. Outcome

- [ ] `PASS` — checks 1–12 pass, caps behave as §A.5 says.
- [ ] `ROLLED BACK` — a check failed and the configuration was restored; the edge answers `404` again.
- [x] `NOT EXECUTED` — no window has run for Step 4B.
- [ ] `INCOMPLETE` — the window ran but ended before a verdict; name what is missing.

## F. Limitations, carried forward rather than hidden

* **The 2 162 688-byte acceptance is NOT VERIFIED in production.** It is not sent to a live service; it is supported
  only by the adapted `max_size 3145728` and by the harness evidence in `VALIDATION-RESULTS.md`.
* **Whether a truncated over-cap body reaches the service's parser before the abort is NOT VERIFIED.** The client
  status and the `Content-Length` byte counts are measured; the service's internal handling of that abort is not.
* **The chunked over-cap byte count is NOT VERIFIED.** A chunked body carries no length, so the stub could only record
  `content_length=0`; the client status (`413` on 2.6.2) is measured, the volume delivered upstream is not.
* **Module parity is 11 of 11, not artifact parity.** The host's binary is a source build reporting a bare `2.6.2`;
  the local test binary is the official release and carries one module the host lacks (`http.handlers.tracing`,
  unused here). Compile-time on the host is therefore re-established in Stage 2, not inherited from this review.
* **The path matrix is runtime on an equivalent structure**, not on the real file: the real file binds `:80`/`:443`
  for four sites and cannot be run on this workstation. Compile-time is on the real file; Stage 6 measures production.
* **The public edge was not re-measured.** `/api/games/*` is still expected to be `404` there, and that rests on the
  Phase A reading of 2026-12-01, not on a current measurement.
* **The Records routing defect stays open.** `/api/games/g` answers `200` on `8096` and `404` through the edge; Design
  A neither fixes nor worsens it, and it needs its own change.
