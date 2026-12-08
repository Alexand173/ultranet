# Evidence — Records routing V3, `@records` → `127.0.0.1:8096`

**`EXECUTED — PASS`.** One run, inside `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` by the host's clock, applying
`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6` to `/etc/caddy/Caddyfile`. Fourteen of fourteen matrix rows
passed, `R12` returned `PASS` and no row was `UNAVAILABLE`. One reload of the authorised two was used; the second is unspent and
the rollback did not run. **The change is live.**

## 1. Identity

| | |
|---|---|
| Change reference | `ULTRANET-RECORDS-GATE2-ROUTING-V3-2026-12-04` — V3 field 1 |
| Request executed | `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md` — sha256 `fd236a6e1b5f2ed80a8effefdc708d5cda9e095512af7c163f90a12b1aee4dad`, `198` lines, blob `167ca3a59c9e5bd0dfee7c1babd77a481339d43b` |
| Fields in force | **4–10 granted** `2026-12-04`; fields 2–3 un-named, as V3 records them |
| Window | `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` — `14:30–15:00 CET`, host clock |
| Artefact | `eb4f4448…c725b6` — `5 698` B, `185` lines; block `96f4eb31…` |
| Pre-image | `e36983eb…3fb937` — `163` lines, `4 888` B |
| Caddy | `2.6.2`, `active`, `MainPID 117984`, `NRestarts 0` throughout |

The anchor above is the file as it stands; the evidence template of `677c875` carried an earlier one and that is recorded as
deviation `D1`, not corrected in the template.

## 2. Timeline, host clock

| Time (UTC) | Event |
|---|---|
| `13:30:46` | gates `P0`–`P11` read; `1 753` s left in the window |
| `13:31:5x` | first `P4` reading, mis-measured by the operator's own command — deviation `D2` |
| `13:31:47` | `P0`, `P4`, `P6`, `P8`, `P10` re-measured; all pass |
| `13:32:2x` | artefact staged to `/etc/caddy/.Caddyfile.stage.20261204T133300Z`, verified, validated `rc=0` |
| `13:32:2x` | pre-write copy `Caddyfile.pre-records.20261204T133300Z` taken, `cmp` identical |
| `13:32:34` | `mv -f` executed; post-rename hash asserted before any reload |
| `13:32:36` | `caddy validate` on the installed file, `rc=0` |
| `13:32:37` | **one** `systemctl reload caddy`, `rc=0`, `MainPID` unchanged |
| `13:33:24` | matrix `R1`–`R12` run serially by `records-gate.mjs --state post`; `R13`/`R14` checked separately |
| `13:34:45` | end state confirmed; `1 514` s left in the window |

## 3. Gates — eleven of eleven passed

| Gate | Measured | Result |
|---|---|---|
| `P0` | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` records `PASS`; edge `/api/games/status` `200` | `PASS` |
| `P1` | `e36983eb…3fb937`, `163` lines, `4 888` B, `root:root 644`, `@records=0`, `8096=0` | `PASS` |
| `P2` | `/root/gate2-backup/Caddyfile.20261203T110339Z` present, `52111a8c…7578bf`, unconsumed | `PASS` |
| `P3` | `active`, `MainPID 117984`, `NRestarts 0` | `PASS` |
| `P4` | `5 815` B normalised, `a6e96315…0541` (raw body is `5 816` B, one trailing newline) | `PASS` |
| `P5` | `active`, `MainPID 1107576`, `:8096` owned by `1107576` | `PASS` |
| `P6` | loopback `200 / 200 / 400 / 400`, agreeing with the `10:21:14Z` recording | `PASS` |
| `P7` | `artefacts/r10-baseline.json`, captured `2026-12-04T12:11:31Z`, four `R10` rows | `PASS` |
| `P8` | `access-control-allow-credentials` present on `/api/validate`, `200` | `PASS` |
| `P9` | staged `eb4f4448…`, `5 698` B, `185` lines, `root:root 644`, `+22/−0` one hunk `@@ -7,6 +7,28 @@`, `@records` `2`, `8096` `1`, `validate rc=0` | `PASS` |
| `P10` | `25 985 576 960` B free, `0` stray `/etc/caddy/.Caddyfile.*`, `0` earlier pre-records copies | `PASS` |
| `P11` | window open, `1 753` s remaining | `PASS` |

## 4. Pre-write copy and the write

| | |
|---|---|
| Copy (field 8) | `/root/gate2-backup/Caddyfile.pre-records.20261204T133300Z` — `e36983eb…3fb937`, `163` lines, `root:root 644`, `cmp -s` identical to the live file |
| Staged (field 6) | `/etc/caddy/.Caddyfile.stage.20261204T133300Z`, `root:root 0644`; consumed by `mv -f`, `0` stray staging files remain |
| `mv -f` | both operands named: `mv -f /etc/caddy/.Caddyfile.stage.20261204T133300Z /etc/caddy/Caddyfile`, `rc=0` |
| Post-rename assertion, before any reload | `eb4f4448…c725b6`, `5 698` B, `185` lines, `root:root 644`, inode `1422108` |
| `caddy validate` on the installed file | `rc=0`, `Valid configuration` |
| Reload | **one** `systemctl reload caddy`, `rc=0`; `1` `load complete` line in the window; `MainPID 117984` before and after; `NRestarts 0` |
| Configuration in force | was `a6e96315…0541` / `5 815` B; after the reload `ec18a1e3…f07b3` / `6 762` B |

## 5. The matrix — fourteen rows, fourteen passed

Every edge request carried a fresh `?probe=<16 hex>`, requests ran serially, and the loopback `:8096` column is the comparison.

| Row | Edge | Loopback | Result |
|---|---|---|---|
| `R1` `GET /api/records/status` | `200`, `105` B | `200`, `105` B | `PASS` — edge = loopback |
| `R2` `GET /api/games/g` | `200`, `27` B | `200`, `27` B | `PASS` |
| `R3` `GET /api/games/g/abc` | `404`, `61` B, not the node | `404`, `61` B | `PASS` — the service's own shape |
| `R4` `POST /api/games/g` `{}` | `400`, `104` B | `400`, `104` B | `PASS` — service-authored |
| `R5` `POST /api/records` `{}` | `400`, `104` B | `400`, `104` B | `PASS` |
| `R6` `POST /api/apps` `{}` | `400`, `104` B | `400`, `104` B | `PASS` |
| `R7` `GET /api/games/registry/days/2026-12-04` | `404`, `81` B | `404`, `81` B | `PASS` |
| `R8` `GET /api/records/v1/status` | `200`, `214` B | `200`, `214` B | `PASS` |
| `R9a` `GET /api/recordsXYZ` | `404`, node header **present** | — | `PASS` — still the node |
| `R9b` `GET /api/appsXYZ` | `404`, node header **present** | — | `PASS` — still the node |
| `R10a` `/api/games/status` | `200`, `323` B | — | `PASS` — `UNCHANGED` |
| `R10b` `/api/games/explore` | `200`, `96` B | — | `PASS` — `UNCHANGED` |
| `R10c` `/api/games/grid/day` | `400`, `118` B | — | `PASS` — `UNCHANGED` |
| `R10d` `/api/games/registryXYZ` | `404`, Games | — | `PASS` — `UNCHANGED` |
| `R11` `GET /internal/v1/anchor` | `404`, `0` B | `404`, `0` B | `PASS` — Design A's handler untouched |
| `R12` `POST /api/records` at `32 768` B / `32 769` B | at cap `400`, `220` B **service-authored**; over cap `502`, `0` B, refused | — | `PASS` — journal shows `0` lines for the over-cap nonce, so no complete over-cap body was read |
| `R13` design integrity | `eb4f4448…`, `185` lines, `@records` `2`, `8096` `1`, `22` added / `0` removed against the pre-image | — | `PASS` |
| `R14` `caddy adapt` of the installed file | `@records` first, then `/api/games/verifiers`, then `@games_routes` with its three-path negation intact, then `/internal/*` → `404`, catch-all → `127.0.0.1:8081` last, **no path claimed twice** | — | `PASS` |

**No row was `UNAVAILABLE` and no row was `Class U`.** Every observation reached a process, and `R12` completed rather than
returning `INCOMPLETE`, so the run is not capped at `INCOMPLETE`.

**The `404`s corroborate the matrix.** After the change, `GET` on `/api/records`, `/api/apps` and `/api/games/registry/x` answer
`404` **without** the node's `access-control-allow-credentials`, while `/api/validate` — a node route this change does not touch —
still carries it. The discriminator still discriminates, and those `404`s are the service's, not the node's.

## 6. Verdict

**`PASS`** — every row passed and `R12` returned `PASS`, which are V3's conditions and no others. One reload of the authorised
two was used; the rollback was not triggered and did not run.

## 7. State after

| | |
|---|---|
| `/etc/caddy/Caddyfile` | **`eb4f4448…c725b6`**, `5 698` B, `185` lines, `root:root 644` — **live** |
| `@records` / `8096` in the live file | `2` / `1` |
| Caddy | `active`, `MainPID 117984`, `NRestarts 0`, one reload in the window |
| `/api/records/status`, `/api/records/v1/status` | `200` from the service |
| `/api/games/g`, `/api/games/status`, `/api/games/explore` | unchanged — still Games |
| `/internal/v1/anchor` | `404` at the edge |
| `/api/recordsXYZ`, `/api/appsXYZ` | still the node, with its header |
| Rollback source this run | `Caddyfile.pre-records.20261204T133300Z` — `e36983eb…3fb937`, preserved |
| Rollback source **not** to be used | `52111a8c…7578bf` — restoring it would revert Games routing |
| Reload budget | `1` of `2` used; the remaining reload is unspent |
| Second run, rerun after rollback | **not authorised** — V3 field 10 covers one run inside the window only |

## 8. Deviations — recorded, not hidden

**`D1` — the evidence template carried a stale request anchor.** `RECORDS-ROUTING-EVIDENCE-TEMPLATE-V3.md` (`677c875`) states the
request's anchor as blob `2685d182…`, sha256 `e9fbdd1b…`, `197` lines. That is V3 as it stood at `705ef28`. Commit `59f1119`
named the change reference, and V3 is now blob `167ca3a5…`, sha256 `fd236a6e…`, `198` lines — the values in §1 of this form. The
template was not edited during the run; the correct values are recorded here, and the template's row is stale.

**`D2` — the first `P4` reading was mis-measured, and was corrected before any write.** Two faults in the operator's own command,
neither on the host: an unquoted `--noproxy *` expanded to the local filenames in the working directory, so `curl` received extra
arguments and printed one further line per file, and the config body was hashed raw at `5 816` B rather than normalised to
`5 815` B. Re-measured correctly, `P4` matched the recorded `a6e96315…0541` / `5 815` B, which is the same normalisation used to
record it. **No host drift occurred**, and the correction was made before the artefact was staged. The initial `FAIL` printed by
that command is an artefact of the command, not a reading of the host.

**No other deviation.** The `mv` named both operands; no reload was issued before the post-rename hash assertion; the reload
budget was not exceeded; no command outside V3 §2 was needed; and no `systemctl` other than the single `reload` was run.
