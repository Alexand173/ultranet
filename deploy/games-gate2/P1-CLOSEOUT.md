# P1 — production deployment closeout (2026-12-06)

**Status: `DEPLOYED — schema 22 — verified — service active`**

The Games Reward Service was replaced on the production host on 2026-12-06 inside the approved P1 window, and
the release that is running now is the integration branch `integration/p1-marketplace-schema22`. The database
migrated from schema 21 to schema 22 on the new build's first start, and the service answers on
`127.0.0.1:8095` and through the edge at `https://api.ultranetwork.cc/api/games/*`.

P2 implementation is included in this release. **P3 — verifier registration and approval — was not executed.**

## How to read this record

Three limits are stated up front, because a closeout that blurs them reads as more than it is:

1. **There is no consolidated deployment transcript.** The deployment's per-step artefacts are on the host and are
   listed below; the operator console output was not saved as a single file. A transcript is a **missing**
   artefact, not an archived one.
2. **The rehearsal copies are not retained.** The results of the migration rehearsal (production copy, populated
   schema-21 copy) are recorded here; the database bytes were working copies on a workstation and no longer exist.
   Test **results** are archived; the **artefacts** they came from are not.
3. **P3 is not part of P1's success.** Chess is `record-only` (`pays:false`), the verifier registry is empty, and
   no verifier was registered or approved. P1 succeeded with no verifier, and does not imply one.

One fact that matters for P3 and belongs here: the referee module did **not** change in this release. Its 40 597
bytes are identical in the previous and the current binary (SHA-256 `9ac5e69e…`, SHA3-256 `4d238586…`), so P1 moved
the schema and the result path, not the judge.

## Release identity

| What | Value |
|---|---|
| Deployed binary commit (branch HEAD) | `d8f12fc599bc872492c0dcdd6a9d6813e522aef0` |
| Deployment scripts commit | `93da7f4f720c9f87195dd06c4bc782ea614e4198` |
| New binary SHA-256 | `862fd470f463d2f5cb237f6b5000958cfc2ee221017cb1b659a339679d6428d8` |
| New binary size | 19 117 336 bytes |
| Previous binary SHA-256 (still the rollback copy) | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` |
| Previous binary size | 19 082 416 bytes |
| Production backup directory | `/root/gate2-backup/20261206T112617Z` |
| State archive | `games-state.tar.gz`, SHA-256 `f6568d249c650a591cd58b3372420c4dcb94871013870df833062378d6aa1fbe` |
| Archive contents at snapshot time | `games.db`, `games.db-shm`, `games.db-wal` |
| Rollback procedure | `/root/p1-rollback.sh /root/gate2-backup/20261206T112617Z` |

The backup directory is on the production host and is the only rollback source; it is not copied into the
repository (it is a database snapshot, and the repository is not a backup tier).

## What was executed

1. **Preflight, before the service was touched.** Main PID `1107588`; `readlink /proc/1107588/exe` =
   `/opt/ultranet-games/ultranet-games`; SHA-256 of `/proc/1107588/exe` and of the file on disk were both
   `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`. The deployment refuses to continue if
   those two differ, so "the program that was running" is established rather than assumed.
2. **Stop.** `systemctl stop ultranet-games`, then an explicit `if systemctl is-active --quiet …` that aborts if
   the unit is still up. The state directory was quiescent and contained `games.db`, `games.db-shm`,
   `games.db-wal` — the exact set that was archived, detected rather than assumed.
3. **Binary backup.** The live binary was copied to
   `…/ultranet-games.3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` and its hash compared
   with the preflight hash of the running process; it matched.
4. **State backup and proof, before anything was installed.** Archive made, `tar -tzf` read, extracted into a
   temporary directory, and opened with SQLite: archived copy **schema 21**, `integrity_check` **ok**.
5. **Install.** `install -o root -g root -m 0755`, then the installed file's SHA-256 compared with the built
   artefact: `862fd470…428d8`.
6. **Start, 2026-12-06T11:26:18Z.** The first start of the new build ran migration 22. Unit `active`, MainPID
   `1210249`, `NRestarts=0`.
7. **Readiness.** `GET http://127.0.0.1:8095/api/games/status` → **200**, body carrying `accepting:true`,
   `paying:true`, the two game rules and `withdraw_min_units:100`.
8. **Schema proof, read-only.** Python `sqlite3` on `file:…?mode=ro` (the host has no `sqlite3` CLI):
   `schema_version: 22`, `integrity_check: ok`; `wins` now carries `match_id` and `chain_id`.

## Post-deployment state

| Fact | Value |
|---|---|
| Migration | 21 → 22, applied by the new build's first start |
| `PRAGMA integrity_check` | `ok` (on the live database, read-only) |
| Rows before / after | `wins 0`, `signed_events 0`, `balances 0` in both — the production database held no player data, so no row was migrated or lost |
| Readiness | HTTP **200** locally and **200** through `https://api.ultranetwork.cc/api/games/status` |
| systemd | `active`, `enabled`, `NRestarts=0`, started `2026-12-06T11:26:18Z` |
| Chess | `record-only`, `pays:false` (returned by `/api/games/status`) |
| Grid | `pays:false` (returned by `/api/games/status`) |
| Automatic anchoring | **not enabled** — `GAMES_RECORDS_URL` is not set; the journal says "days will not be anchored automatically" |
| Verifier registry | **empty**: `verifier_registry 0` rows, `verifier_test_vectors 0` rows; no verifier registered or approved |
| Reward / payout regime | unchanged; no policy value, pool or payout setting was edited |
| AppChain | no transaction was signed or submitted |

## Evidence index

| Evidence | Value | Where it lives |
|---|---|---|
| Preflight SHA-256 of the running process | `35530588…103c1` | `…/20261206T112617Z/RUNNING-EXE-SHA256`, and §1 above |
| Backup binary SHA-256 | `35530588…103c1` (matched the running process) | `…/20261206T112617Z/OLD-BINARY-SHA256`, `…/ultranet-games.35530588…103c1` |
| New binary SHA-256 | `862fd470…428d8` | `/opt/ultranet-games/ultranet-games` on the host; also `/root/ultranet-games.862fd470` |
| Archive checksum and listing | `f6568d24…1fbe`; listing `games.db`, `games.db-shm`, `games.db-wal` | `…/games-state.tar.gz.sha256`, `…/games-state.list` |
| Extraction and integrity proof | archived copy `schema 21`, `integrity ok` | `…/20261206T112617Z/restore-proof.txt` |
| Migration to schema 22 | `schema_version: 22`, `integrity_check: ok`, `wins` columns include `match_id`, `chain_id` | `…/20261206T112617Z/schema-after.txt`, and §3 above |
| Readiness | 200 before/after body | `…/games-status-before.json`, `…/games-status-after.json` |
| systemd state | `status-before.txt`; final state read after the deployment | host `systemctl status`, §3 above |
| Deployment procedure | scripts | `deploy/games-gate2/deploy.sh`, `deploy/games-gate2/rollback.sh` at commit `93da7f4` |
| Migration rehearsal on a copy of the production database | schema 21 → 22, `integrity ok`, 36 tables before and after, 0 rows (the production copy holds none) | recorded in this document; the copy itself was a local working copy and is not retained |
| Migration rehearsal on a **populated** schema-21 copy | schema 21 → 22, `integrity ok`; 2 `wins` preserved (ids 1–2, still `match_id`/`chain_id` NULL), 1 `signed_events` preserved (id 1, `resign`), 1 `balances` (credited 100); the new `result` kind accepted and the event id continued at 2; duplicate `(game, chain_id, match_id)` and a second event per match both refused | recorded in this document; that copy was a local working copy and is not retained |

## Evidence read-back (2026-12-06, after the deployment)

Every file in the evidence index was read back from the host and is complete:

```
games-state.list            35 B    games.db, games.db-shm, games.db-wal
games-state.tar.gz      45 746 B
games-state.tar.gz.sha256  121 B    f6568d24…1fbe
RUNNING-EXE-SHA256          65 B    35530588…103c1
OLD-BINARY-SHA256           65 B    35530588…103c1
ultranet-games.35530588…103c1   19 082 416 B, mode 0755
restore-proof.txt           53 B    archived copy schema: 21 / integrity: ok
schema-after.txt           210 B    schema_version: 22 / integrity_check: ok / wins columns with match_id, chain_id
games-status-before.json   323 B
games-status-after.json    323 B
status-before.txt        2 231 B
```

The archive is 45 746 bytes because the database it snapshots is an empty schema-21 file: the 914 672-byte WAL is
mostly the schema-creation pages, which compress to almost nothing.

## Chat session evidence — P1 closeout

Session purpose: P1 production deployment, deployment backup identity verification, P1 closeout documentation and P3 readiness assessment.

Recorded decisions and evidence:
- P1 production deployment authorized and reported successful on 2026-12-06.
- Old running binary and backup SHA-256 matched.
- New binary SHA-256: 862fd470f463d2f5cb237f6b5000958cfc2ee221017cb1b659a339679d6428d8.
- Database migration completed: schema 21 → 22.
- Database integrity check: ok.
- Service readiness: HTTP 200; systemd active.
- Chess remains record-only; pays:false.
- No verifier registration or approval was performed.
- P3 readiness blockers and required preparation were documented.

Session status: P1 deployment closeout reported complete. P3 remains pending separate authorization.

Evidence limitation: This chat transcript is a supporting decision and review record. It does not replace host-generated deployment logs, backup files, checksums or database verification artifacts.

## Evidence that is missing or not persisted

Recorded as gaps rather than filled in:

1. **No single deployment log file on the host.** The deployment printed its steps and hashes to the operator's
   console; the per-step artefacts above were written into the backup directory, but the console transcript
   itself was not saved to a file. It is reproducible from those artefacts, not from a log.
2. **No rollback log**, because no rollback was executed. `ROLLBACK.md` and `rollback.sh` describe what it
   would do; neither has been run against this release.
3. **Local rehearsal copies are not archived.** The pre-deployment copy of the production database
   (`/tmp/p1-prod-copy`) and the populated schema-21 copy (`/tmp/p1-seeded`) were working copies on the
   workstation. Their results are recorded above; the bytes are not in the repository, and nothing depends on
   them.
4. **No image or manifest of the host's file set** was taken beyond the binary and the state archive. The
   environment file, credentials and unit were not changed by this deployment and were not re-archived.

## What P1 did not do

* **P3 was not executed.** No verifier was submitted, approved or revoked; the registry is empty.
* **Chess remains record-only** (`pays:false`). Nothing in this deployment can pay for a chess result.
* **No reward or payout change**: no `GAMES_*_PAYS`, reward unit, pool, cap or payout setting was edited.
* **No automatic anchoring** was enabled, and **no AppChain transaction** was signed.
* **No push and no merge**: the integration branch is local; the scripts commit and the release commit exist
  only on this workstation.
