# Step 4B — evidence form (Design A)

**Status: STAGE 1 `PASS` 11:03:39Z · STAGE 2 `PASS` 12:01:07Z · STAGE 3–6 EXECUTED AND ROLLED BACK 12:48:02Z ·
STAGE 8 RECORDED · §D `NOT RUN`.** The change went live for 3 min 19 s and was restored under the same approval;
the edge answers the baseline again.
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
| 2 — Rehearsal on a temporary copy | **`PASS`** at 2026-12-03T12:01:07Z — `e36983eb…3fb937`, `+55/−0`, `validate`/`adapt` `rc=0`, **15/15** assertions; see §C.3 |
| 3 — Insert into the live file | **`EXECUTED`** 12:44:43Z, then **reverted** at 12:48:02Z — see §C.5 and §C.6 |
| 4 — Validate the installed file | **`rc=0`** on the installed file (and again on the restored file) |
| 5 — Reload, cursor-bounded journal | **one reload**, `rc=0`, `MainPID` unchanged; journal bounded and clean |
| 6 — Verify, twelve checks | **27 pass, 4 documented expectations not met** — §C.5 |
| 7 — Rollback (only if triggered) | **`PASS`** — pre-authorised, executed 12:48:02Z, §C.6 |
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

| Field | Baseline | **C0** `11:32:19Z` | **C1** `12:01:02Z` | **C2** `12:01:36Z` |
|---|---|---|---|---|
| `live_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | same | same |
| `live_inode` | `1422108` | `1422108` | `1422108` | `1422108` |
| `live_stat` | `root:root 644 3214 mtime=2026-10-31 13:38:53.027101005 +0000` | identical | identical | identical |
| `canonical_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | same | same |
| `canonical_inode` | `3251` | `3251` | `3251` | `3251` |
| `pre_sha` | `52111a8c…7578bf` | `52111a8c…7578bf` | same | same |
| `caddy_state` | `active` | `active` | `active` | `active` |
| `mainpid` | `117984` | `117984` | `117984` | `117984` |
| `nrestarts` | `0` | `0` | `0` | `0` |
| `started` | `Sun 2026-11-15 06:49:00 UTC` | identical | identical | identical |
| `rehearsal_files` | `0` | `0` | `0` | **`1`** |
| `admin_bytes` | `3 823` | `3 823` | `3 823` | `3 823` |
| `admin_config_sha` | `86e0a26d…074d9` | `86e0a26d…074d9` | same | same |
| `admin_rc` | `ok` | `ok` | `ok` | `ok` |

**C0 — `MATCH` at `2026-12-03T11:32:19Z`**: 14 of 14 fields reproduced exactly, `snapshot_ok=1`, `admin_rc=ok`,
capture `/tmp/step4b-snapshots/20261203T113242Z-c0.txt`. The window was still safe to use.

**C1 — `PASS` at `2026-12-03T12:01:02Z`**: 14 of 14 fields identical to C0, `snapshot_ok=1`, `admin_rc=ok`,
capture `/tmp/step4b-snapshots/20261203T120125Z-c1b.txt`. Stage 2 was authorised on this result.

**A first C1 capture at host `11:59:41Z` was superseded, and the reason is a clock fact worth recording.** The wait was
driven by the workstation clock, which ran about 23 s **ahead** of the host: the capture fired at workstation `12:00:04Z`
while `date -u` on the host read `11:59:41Z`, nineteen seconds before the window opened. Its values were identical to
C0 and complete, so nothing was measured wrongly — but a checkpoint stamped before the window it gates is not a
checkpoint. It was re-taken at `12:01:02Z`, inside the window by the host's own clock, and that is the capture above.
The host clock, not the workstation clock, decides anything the host does.

**C2 — `PASS` at `2026-12-03T12:01:36Z`**, immediately after Stage 2: 13 of 13 fields unchanged from C0 —
`live_sha` `52111a8c…7578bf`, `live_inode` `1422108`, `live_stat` identical, both backup copies at the baseline,
Caddy `active` / `MainPID 117984` / `NRestarts 0`, in-force configuration still `3 823` bytes hashing to
`86e0a26d…074d9`. `rehearsal_files` moved `0` → `1`, which is the rehearsal this stage was authorised to create and the
only intended difference. Capture `/tmp/step4b-snapshots/20261203T120200Z-c2.txt`.

**Two baseline strings were corrected before this comparison ran, and the reason is recorded rather than hidden.** The
plan carried `live_stat` as `…027101005Z` and `started` as `2026-11-15 06:49:00Z`; `stat` and `systemctl` on the host
print `…027101005 +0000` and `Sun 2026-11-15 06:49:00 UTC`. Both pairs were confirmed to be the *same instant* by
epoch — `1793453933.027101005` and `1794725340` respectively — and `2026-11-15` is a Sunday. The baselines were
rewritten to the host's own rendering so C1 and C2 compare byte-for-byte with no normalisation step that could hide a
real difference. **This is a documentation correction, not drift.**

### C.3 Stage 2 executed — 2026-12-03T12:01:07Z

Started at host `12:01:07Z` with **833 s** of the window remaining, under
`ULTRANET-GAMES-GATE2-STEP4B-2026-12-03`. Procedure: `STEP4B-STAGE2-PROCEDURE.md`, including its §3 correction (D8).
The whole stage was piped into `bash -s` over stdin; no command was assembled on the host.

| # | Item | Result |
|---|---|---|
| 1 | C1 snapshot timestamp | **`2026-12-03T12:01:02Z`** (host clock) |
| 2 | C1 snapshot | **`PASS`** — 14/14, `snapshot_ok=1`, `admin_rc=ok` |
| 3 | C1 admin fingerprint | **`86e0a26d38acc6007136aea25e02a575bb38f6e87021833a2611961e877074d9`**, `3 823` B |
| 4 | Stage 2 rehearsal SHA-256 | **`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`** — the advisory hash **matched** the reviewed `Caddyfile.designA` |
| 5 | Diff canonical → rehearsal | **`hunks=1 added=55 removed=0`** — additions only |
| 6 | `caddy validate` | **`rc=0`**, `Valid configuration` |
| 7 | `caddy adapt` | **`rc=0`**, `5 851` B written |
| 8 | Structural assertions | **`15/15 PASS`**, `RESULT: PASS` |
| 9 | C2 snapshot timestamp | **`2026-12-03T12:01:36Z`** (host clock) |
| 10 | C2 live hash / inode | **`52111a8c…7578bf`** / **`1422108`** — unchanged |
| 11 | C2 MainPID / admin hash | **`117984`** / **`86e0a26d…074d9`** — unchanged |
| 12 | **Final status** | **`PASS`** for Stage 2; stages 3–8 **`NOT RUN`** |

Preconditions as read from the host at `12:01:07Z`, all met: live and canonical both at the baseline hash; Caddy
`active` with `MainPID 117984`; `ultranet-games` `active` and `disabled`; `python3` 3.12.3; `caddy` 2.6.2;
`/root/gate2-backup` `drwx------ root:root` with space free; none of the three target names existing.

The transformation, as reported by the run:

```
rehearsal before insert=52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf
inserted 55 lines after line 9; 109 -> 164 split-lines
rehearsal after insert=e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937
advisory hash: match
hunks=1 added=55 removed=0
upstream 8095 count=2 (expect 2)
upstream 8081 count=1 (expect 1)
Valid configuration            validate_rc=0
adapt_rc=0  bytes=5851
RESULT: PASS                   assertions_rc=0
```

The fifteen assertions, each `PASS`: one server carries `api.ultranetwork.cc`; exactly 4 handler entries; entry 1
matches `POST /api/games/verifiers`; entry 1 caps at `3145728`; entry 1 proxies to `127.0.0.1:8095`; entry 2 matches
`/api/games/*`; entry 2 excludes `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`; entry 2 caps at `65536`;
entry 2 proxies to `127.0.0.1:8095`; entry 3 matches `/internal/*`; entry 3 answers `static_response 404`; entry 4 is
the catch-all with no matcher; entry 4 proxies to `127.0.0.1:8081`; no `8096` anywhere; no `/api/records` matcher.

The three files this stage was authorised to write, and nothing else:

| File | Size | Mode |
|---|---|---|
| `/root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z` | `4 888` B | `-rw-------` |
| `/root/gate2-backup/step4b-rehearsal-adapt.20261203T110339Z.json` | `5 851` B | `-rw-r--r--` |
| `/root/gate2-backup/step4b-rehearsal.diff.20261203T110339Z` | `2 104` B | `-rw-r--r--` |

Post-state, re-read after the stage: `/etc/caddy/Caddyfile`, the canonical backup and the `.pre-` copy all still hash
to `52111a8c…7578bf`; `grep -c '@records'` and `grep -c '8096'` on the **live** file are both `0`; Caddy is `active`
with `MainPID 117984` and `NRestarts 0`; the admin API answers `200`. **No `systemctl` command that changes state was
run, nothing was reloaded, and the live file was not written.**

Full capture: `/tmp/step4b-snapshots/20261203T120131Z-stage2.txt`, exit `0`, `STAGE2_DONE` reached, no `STOP:` line.

### C.4 Read-only review of the three rehearsal artefacts — 2026-12-03

Fetched with `cat` only; nothing on the host was written, modified or deleted.

| Artefact | sha256 (fetched copy equals host) | Size |
|---|---|---|
| `Caddyfile.rehearsal.20261203T110339Z` | `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` | 4 888 B, mode `600` |
| `step4b-rehearsal-adapt.20261203T110339Z.json` | `bd4f0f24e383ce1d3beadd37ede91782bd9a28f45fcc8c149a19917af582534f` | 5 851 B, mode `644` |
| `step4b-rehearsal.diff.20261203T110339Z` | `9bfbfa19bee8a5703d67eeb231d35a3f2511d6176a54045ebcc809acf415eded` | 2 104 B, mode `644` |

**23 of 23 checks passed. No defect was found in any artefact.**

| Group | Checks |
|---|---|
| Identity | sha256 `e36983eb…3fb937`; **byte-identical to the reviewed `Caddyfile.designA`**; 163 lines, 4 888 B (3 214 + 1 674) |
| Additions only | removing the 55 inserted lines restores the baseline byte for byte; insert follows the `api.ultranetwork.cc` opener; the pre-existing catch-all still follows, untouched |
| Design A | no `@records`, no `8096`, no `/api/records`; exactly one `method POST`, in the verifier block; `method GET` count unchanged at 2 (both pre-existing, baseline lines 51 and 96); the three-path negation exact; caps `3145728` and `65536` as bare integers; `8095` × 2 and `8081` × 1; two imports and 14 `header_up` suppressions (7 each); two transports with both timeouts; `/internal/*` → `respond 404`; order verifier → games → internal |
| Diff artefact | body identical to a regeneration of the two files; one hunk `@@ -7,6 +7,61 @@`; names the canonical source and the rehearsal target, and never `/etc/caddy/Caddyfile` |
| Adapt artefact | the procedure's own §4.4 script re-run against the fetched file: `RESULT: PASS`, 15 `PASS` lines, `rc=0`; no `8096`, no `/api/records`; `hide[]` names the rehearsal only (D2); **equal to the workstation reference once `hide[]` is removed** (D3) |

**A first pass of this review reported six discrepancies, and none of them was in an artefact.** They were defects in
the checking: whole-file counts for `method POST`, `header_up`, `import` and `dial_timeout` that ignored the same
directives already present in the baseline (lines 46, 51, 58, 68, 76, 77, 87, 96); an assertion script path that had
never been written, so the call failed instead of asserting; and a diff comparison that treated GNU `diff`'s
`---`/`+++` mtime headers and the file's trailing newline as content. Each was re-derived with the check scoped to the
inserted region, and the artefacts then passed. Recorded because a review that reports six failures and then
twenty-three passes should show why the first six were wrong.

### C.5 Stage 3–6 executed — 2026-12-03T12:44:43Z

Approved under `ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03` for
`[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)`, approval recorded `12:19:17Z`. C3 at the host's `12:40:05Z` matched
C0 on all 13 compared fields (`rehearsal_files` `0` → `1`, the Stage 2 rehearsal), `snapshot_ok=1`, `admin_rc=ok`.
The run started at host `12:44:43Z` with **1 517 s** remaining.

| Step | Observed |
|---|---|
| Pre-write copy | `/root/gate2-backup/Caddyfile.pre-stage3.20261203T124443Z`, mode `600`, hash `52111a8c…7578bf` |
| Staged file | `/etc/caddy/.Caddyfile.stage3.20261203T124443Z.1077373`, `root:root 644`, `4 888` B, inode `1446105`, hash `e36983eb…3fb937` |
| Replacement | atomic rename over `/etc/caddy/Caddyfile`; **inode `1422108` → `1446105`**; staged path gone |
| Live file | `e36983eb…3fb937`, `root:root 644`, `4 888` B |
| Diff vs canonical | **`hunks=1 added=55 removed=0`** |
| `@records` / `8096` on the installed file | `0` / `0` |
| `caddy validate` on the installed file | **`rc=0`**, `Valid configuration` |
| Reload | **one** `systemctl reload caddy`, `reload_rc=0`, cursor `12:44:44` |
| Caddy after | `active`, `MainPID 117984` **unchanged**, `NRestarts 0` |
| Journal | `Reloading caddy.service` → `admin.api … /load` → `load complete` → `Reloaded caddy.service`; no error line |
| Configuration in force | `3 823` B `86e0a26d…074d9` → **`5 815` B `a6e96315…0541`** |
| `ultranet-games` | `active`, `disabled` — untouched |

**Stage 6, measured from the public edge: 27 checks pass, 4 do not match their documented expectation.** The four are
reported as mismatches, not as passes, and the isolation evidence is given rather than an opinion:

| # | Documented expectation | Observed | Isolation |
|---|---|---|---|
| 3 | explore body `{"success":true,"games":[]}` | `{"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[],"success":true}` | the recorded string is a **subset** of the live payload; `success=true` and `games=[]` both hold; the extra key comes from the service, which already returned it on loopback before the change |
| 5 | `HEAD /api/games/explore` → `200` | **`404`** | not the node: the response carries **no** `access-control-allow-credentials`; the service answers `404` to `HEAD` on loopback itself. The `200` in the matrix was measured against a stub upstream that answered every method |
| caps A | 65 537 B `Content-Length` → `502` | **`413`** | measured **directly against Caddy on the host**, bypassing Cloudflare (`--resolve …:443:127.0.0.1`): `413` for `Content-Length` **and** `413` for chunked. So the `502` belongs to the 2.6.2 **release** binary used in the local harness, not to the host's source build (D3) |
| caps A | 3 145 729 B `Content-Length` → `502` | **`413`** | same measurement and same cause |

The passing side of the same measurement is what matters for safety: the **service never receives a complete over-cap
body** — the Games journal records **0** lines mentioning `events` for the interval, so nothing was processed as a valid
submission. `413` for both framings is stricter than the documented `502`, not weaker.

Everything else matched: `status` `200`, `explore` `200`, unknown id `404`, all twelve CORS captures, `/internal/*`
`404` on GET and POST, the four records paths `404` **with the node's own `allow-credentials` header**, `grid/day`
`400` from the service with **no** node header, `grid/answers` with no node header, and `/api/records`, `/api/apps`,
`/api/validate`, `/` byte-comparable to their pre-change readings.

**No routing, matcher, cap, upstream or handler-order defect was found, and no rollback has been run.** §7 of the
request makes any §6 mismatch a rollback trigger; that decision is with the owner, because each of the four is a
documentation expectation contradicted by the component it describes, not an effect of this change.

### C.6 Rollback executed — 2026-12-03T12:48:02Z

Triggered by the owner under §7 after the four §6 mismatches in §C.5, inside the same window, using the pre-authorised
procedure and nothing beyond it.

| # | Step | Observed |
|---|---|---|
| 1 | Restore the canonical copy | staged `/etc/caddy/.Caddyfile.rollback.<STAMP>` from `Caddyfile.20261203T110339Z`, `root:root 644`, hash checked, renamed atomically over `/etc/caddy/Caddyfile` |
| 2 | Hash and inode | **`52111a8c…7578bf`**; inode **`1446105` → `1422108`** |
| 3 | `caddy validate` on the restored file | **`rc=0`**, `Valid configuration` |
| 4 | Reload | **one** `systemctl reload caddy`, `rollback_reload_rc=0`, cursor `12:48:02` |
| 5 | Caddy and routes | `active`, `MainPID 117984` unchanged, `NRestarts 0`; journal `Reloading caddy.service` → `/load` with `Content-Length 3823` → `load complete` → `Reloaded caddy.service`; `/api/games/status`, `/explore`, `/grid/day`, `/g`, `/registry/x`, `/internal/secret` all **`404`** again; `/api/records` `404`, `/api/apps` `404`, `/api/validate` `200`, `/` `200`; `/api/games/g` still carries the node's `allow-credentials` header |
| 6 | Configuration in force | back to **`3 823` B `86e0a26d…074d9`** — the baseline fingerprint |

The inode now reads `1422108`, the same **number** the file carried at C0. That is the filesystem reusing a freed inode
number after the two renames, **not** evidence that the original file survived: the restored path was written as new
bytes and renamed into place. Recorded so the number is not misread later.

Final state: live file `52111a8c…7578bf`, `root:root 644`, `3 214` B, inode `1422108`; `ultranet-games`,
`ultranet-records.service` and `ultranet-faucet` all `active`; **no `stage3` or `rollback` temporary file left in
`/etc/caddy`**; `/root/gate2-backup` still holds the canonical copy, the `.pre-` copy, the Stage 2 rehearsal, the
adapt JSON, both diffs and the in-window pre-write copy. **Nothing was re-attempted and nothing outside §7 was run.**

### C.7 Correction to §A.5 and to the §6 expectations — recorded 2026-12-03

**§A.5 above is left exactly as it was measured.** Its numbers belong to the Caddy **2.6.2 release** binary and to
**2.8.4**, and they are correct for those artifacts. This note records what the **host's own** binary does, because
Stage 6 measured it and it is not the same, and it is the reason the future expectations in
`STEP4B-STAGE3-APPROVAL-REQUEST.md` §6 were corrected rather than the measurements being bent to fit them.

| Request | 2.6.2 **release** (§A.5) | **Host source build** (Stage 6, 2026-12-03) |
|---|---|---|
| over cap, `Content-Length` | `502` | **`413`** |
| over cap, chunked | `413` | **`413`** |
| at cap | `200` | `200` |

The host figures were taken **directly against Caddy on the host** with `curl --resolve
api.ultranetwork.cc:443:127.0.0.1 -k`, so Cloudflare is not in the path and the status is Caddy's own. Two
consequences, stated because they change what a future window may expect:

* **`502` is a property of the release artifact, not of the version string.** The host prints a bare `2.6.2` with no
  build hash (D3), and its over-cap behaviour is `413` for both framings — which is the stricter answer, not the weaker
  one. A future check must assert `413`.
* **The safety property is unchanged and was observed, not assumed:** the service received no complete over-cap body in
  any case; the Games journal records **0** lines mentioning `events` for the interval.

Two further facts recorded by the same run, which the old expectations also got wrong:

| Observation | Measured | Why the old expectation was wrong |
|---|---|---|
| `HEAD /api/games/explore` | **`404`**, with no `access-control-allow-credentials` header, and the same `404` from the service on loopback | the `200` in the §A.2 matrix came from a stub upstream that answered every method; the real service implements no `HEAD` |
| `GET /api/games/explore` body | `{"economics":{…},"games":[],"success":true}` | the recorded string `{"success":true,"games":[]}` is a **subset**; the service adds `economics` |

None of this changes the matcher, the caps, the upstreams or the handler order. §C.5 keeps the original expectations
side by side with what was observed, so the record shows both.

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

- [ ] `PASS` — checks 1–12 pass, caps behave as §A.5 says. **Cannot be claimed:** §D has not run, because no reload has
  happened.
- [ ] `ROLLED BACK` — a check failed and the configuration was restored; the edge answers `404` again.
- [ ] `NOT EXECUTED` — no longer applies: two windows have run, §C.1 and §C.3.
- [x] `ROLLED BACK` — Stage 3–6 ran, four checks did not meet their documented expectation, and the configuration was
  restored from the canonical copy at 12:48:02Z; the edge answers the baseline again. §C.6.
- [ ] `INCOMPLETE` — does not apply: the window reached a verdict and the verdict is rollback.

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
