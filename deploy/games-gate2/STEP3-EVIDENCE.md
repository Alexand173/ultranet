# Step 3 — evidence form

**Status: EXECUTED — PASS.** Approved 2026-12-03T08:57:18Z for
`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)`; started 2026-12-03T09:20:51Z; all five stages passed. This file is
the record of that run, filled from what the host answered.

The scope is `STEP3-PLAN.md`; the running order is `STEP3-CHECKLIST.md`; this is the record they produce.

## A. Approval and execution identity

| Field | Value |
|---|---|
| Change reference (Step 3's own) | `ULTRANET-GAMES-GATE2-STEP3-2026-12-03` |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)`** — local 10:00–11:00 Europe/Belgrade (CET) |
| Approval recorded (UTC) | `2026-12-03T08:57:18Z` — `STEP3-APPROVAL-REQUEST.md` §9.1 |
| Target host | `ubuntu-4gb-nbg1-2` |
| Execution status | **`EXECUTED — PASS`** |

**Step 2 approval did not authorise Step 3.** `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` authorised writing four
credentials and `games.env` and starting nothing; its execution is recorded in `STEP2-EVIDENCE.md` (commit
`1604714`). This run used its own reference, its own approval and its own window, and the rows below are what the
host answered inside that window.

## B. Pre-execution baseline

Recorded during the documentation work of **2026-12-02**. The report that supplied them **did not record a
per-fact observation timestamp**, so none is claimed here: these are the last known values, not a measurement taken
in the window.

**These are not a substitute for the in-window preflight.** A baseline that is trusted is not a check. The operator
re-read every row in §B.1 inside the approved window, and the in-window column is the value that counts.

Four rows below describe state that this run changed **by design**: the service state (now `active`), `MainPID` (now
`1066538`), port 8095 (now listening) and the database (now present). They are kept as the pre-run record, and §B.1
holds what was read before the start.

| Item | Recorded baseline |
|---|---|
| Service state | `inactive` |
| UnitFileState | `disabled` |
| MainPID | `0` |
| State directory | `/var/lib/ultranet-games` exists |
| State directory permissions | `drwx------` |
| State directory owner | `ultranet-games:ultranet-games` |
| State directory creation time | `2026-11-21 19:20` |
| Database | `/var/lib/ultranet-games/games.db` absent |
| Port 8095 | Nothing listening |
| Step 2 evidence commit | `1604714` |
| Step 3 documentation revision | **`87e49ba`** — the current one: the normalization commit, which holds the Step 3 plan, checklist and this evidence form as they now read. It is **not** the commit that created those files — `4ba3d8c` (plan) and `f8e7f38` (checklist) are historical, recording creation and not the text in force. The approval request was added after it, in `68a21fb` |

### B.1 In-window preflight — read this, do not trust §B

The operator read these from the host before Stage 1 and reported the values. **Per-row timestamps and exit codes
were not captured in that pass**, so they are recorded as not captured rather than reconstructed. Row 2 was
likewise not quantified. None of that affects compliance: the start at `2026-12-03T09:20:51Z` was 20 m 51 s inside
the window, beyond any plausible clock skew.

| # | Item | Command | In-window value (host UTC) | Timestamp | Exit | Re-read result |
|---|---|---|---|---|---|---|
| 1 | Host identity | `hostname` | `ubuntu-4gb-nbg1-2` | not captured | not captured | **MATCH** |
| 2 | Host vs workstation clock | `date -u` on both, compute offset | offset not quantified | not captured | not captured | **not captured** |
| 3 | Service state | `systemctl is-active ultranet-games` | `inactive` | not captured | not captured | **MATCH** |
| 4 | Unit file state | `systemctl show -p UnitFileState ultranet-games` | `disabled` | not captured | not captured | **MATCH** |
| 5 | Games binary hash | `sha256sum /opt/ultranet-games/ultranet-games` | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` — equals the Step 2 value | not captured | not captured | **MATCH** |
| 6 | Unit hash | `sha256sum /etc/systemd/system/ultranet-games.service` | `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` — equals the Step 1 value | not captured | not captured | **MATCH** |
| 7 | Port 8095 free | `ss -ltnp \| grep ':8095'` | nothing listening | not captured | not captured | **MATCH** |
| 8 | `games.env` present | `ls -l /etc/ultranet-games/games.env` | present, `root:ultranet-games`, expected mode | not captured | not captured | **MATCH** |
| 9 | Four credentials present | `ls -l /etc/ultranet-games/secrets/*.cred` | four present, expected ownership and permissions | not captured | not captured | **MATCH** |
| 10 | State directory unchanged | `ls -ld /var/lib/ultranet-games` | unchanged (`drwx------`, `ultranet-games:ultranet-games`) | not captured | not captured | **MATCH** |
| 11 | Database still absent | `ls -l /var/lib/ultranet-games/games.db` | absent | not captured | not captured | **MATCH** |

Two further read-only preflight facts, reported by the operator:

| Check | Command | Result |
|---|---|---|
| Unit syntax | `systemd-analyze verify /etc/systemd/system/ultranet-games.service` | completed without errors |
| `GAMES_CHESS_CHAIN_ID` present and well-formed | `grep -n GAMES_CHESS_CHAIN_ID /etc/ultranet-games/games.env`; `grep -c $'\r' <file>` | `48:GAMES_CHESS_CHAIN_ID=3`; CRLF count `0` |
| `games.env` unchanged since Step 2 | `sha256sum /etc/ultranet-games/games.env` | `0d8520d1b94a3b82b729141333fb9c413b7fc01e818b982120625d74face53ff` — equals `STEP2-EVIDENCE.md:128` |

**Any row that does not match §B is a STOP.** No row failed.

### B.2 The environment and credentials load — Option A transient unit

| Field | Value |
|---|---|
| Timestamp (host UTC) | `2026-12-03T09:20:38Z` |
| Exact command | the Option A command of `STEP2-EVIDENCE.md` §5, unit renamed `games-step3-checkconfig`, properties unchanged: `User=`, `Group=`, `WorkingDirectory=`, `EnvironmentFile=/etc/ultranet-games/games.env` and all four `LoadCredentialEncrypted=` |
| Transient unit | `games-step3-checkconfig.service` — `--wait --pipe --collect` |
| Exit status | **`0`** |
| Service state after the run | `inactive` / `disabled` — unchanged by it |
| Transient unit left behind | none (`games-step3-checkconfig*` matches nothing) |
| Result | **PASS** |

Output, in full — it prints rules and the CORS origin, never a secret:

```
UltraNet games configuration is valid.
Bind address:      127.0.0.1:8095
Database:          /var/lib/ultranet-games/games.db
Node API:          http://127.0.0.1:8081
Payout address:    89f475f13b93b229af2054868b95f1b79242e0e875cd6313a6405893cf810828
UltraGrid:         10 units per win, 3 per address per day, 2000 per day, RECORD ONLY, chain #1
Ultra Chess:       100 units per win, 3 per address per day, 200 per day, RECORD ONLY, chain #3
Withdraw minimum:  100 units (0.000100 $ULTRA), daily payout cap 200000 units
Chain presence:    required
Anchored games:    grid
Cross-origin read: https://dashboard.ultranetwork.cc
Grid shadow:       capable=false, requested=false (inactive: both keys must be on, and this binary still has no producer)
Payout signer:     loaded, address matches
Abuse key:         present
Owner key:         not held here (correct)
Anchoring:         DISABLED (GAMES_RECORDS_URL not set)
```

**A failed invocation was ruled out, not assumed away.** Earlier the same binary, run directly from a root shell as
`/opt/ultranet-games/ultranet-games check-config`, exited with `GAMES_CHESS_CHAIN_ID is required and has no
default`. That is an invocation artifact, and the evidence is:

* `check-config` reads only the **process** environment (`GamesConfig::from_env`); the binary never parses
  `/etc/ultranet-games/games.env`. Only systemd does, through `EnvironmentFile=` (`deploy/ultranet-games.service:15`).
* `GAMES_CHESS_CHAIN_ID` is the **first** required lookup in the parse (`src/games/config.rs:196`), so an empty
  environment always fails there first.
* A blank value would produce a different error — "must be an unsigned integer" (`config.rs:206`) — so the message
  meant the name was **absent from the environment**, not blank in the file.
* The file is byte-identical to the Step 2-verified copy, has `GAMES_CHESS_CHAIN_ID=3` at line 48, and no CRLF.

Under the manager, the same binary printed `chain #3` and exited `0`. **No configuration defect existed, and no
configuration was changed.**

## C. Execution evidence

Each stage records the timestamp, the exact command issued, its exit status, what was observed and a verdict.

### Stage 1 — Service start

| Field | Value |
|---|---|
| Start-clock timestamp (host UTC), taken immediately **before** invoking the command | **`2026-12-03T09:20:51Z`** |
| Planned command | `systemctl start ultranet-games` |
| Exact command issued | `systemctl start ultranet-games` |
| Exit status | **`0`** |
| Observed result | returned at `09:20:51Z`; `is-active` = `active` at the first check, `09:20:52Z`; elapsed **`0.2 s`** (the two timestamps are second-resolution; the elapsed figure comes from `date +%s.%N`, which is why they appear a second apart) |
| Reached `active (running)` within 20 s? | **yes** — 0.2 s against a 20 s deadline |
| Result | **PASS** |
| Operator notes | no timeout extension and no second start were needed |

**The 20-second rule was not approached.** The unit executed `ExecStartPre` (`check-config`), started `serve`, and
reported `active` in a fifth of a second.

### Stage 2 — systemd state verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `2026-12-03T09:21:00Z` |
| Planned commands | `systemctl is-active ultranet-games`; `systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p ExecMainStatus -p UnitFileState ultranet-games` |
| Exact commands issued | as planned |
| Exit status | `0` |
| `ActiveState` / `SubState` | `active` / `running` |
| `MainPID` | **`1066538`** |
| `NRestarts` | `0` |
| `ExecMainStatus` | `0` |
| `UnitFileState` (must still be `disabled`) | **`disabled`** — unchanged; nothing was enabled |
| Observed result | every expected property held, including the one that matters most: the unit is not enabled |
| Result | **PASS** |
| Operator notes | none |

### Stage 3 — Journal and database verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `2026-12-03T09:21:00Z` |
| Planned command | `journalctl -u ultranet-games --since "<recorded start timestamp>" -o cat` |
| Exact command issued | `journalctl -u ultranet-games --since "2026-12-03 09:20:45" -o cat` |
| Exit status | `0` |
| `ExecStartPre` / `check-config` outcome, quoted verbatim | `UltraNet games configuration is valid.` followed by the fifteen configuration lines, identical to §B.2 |
| Application startup messages, quoted verbatim | `2026-12-03T09:20:52.293854Z  WARN chess is configured as record-only: wins are recorded and anchored but not paid` · `2026-12-03T09:20:52.293900Z  WARN GAMES_RECORDS_URL is not set: days will not be anchored automatically` · `2026-12-03T09:20:52.293963Z  INFO ultranet-games listening; the public catalog is readable from these origins, and only these bind=127.0.0.1:8095 origins=https://dashboard.ultranetwork.cc` · `2026-12-03T09:20:52.294467Z  INFO starting 4 workers` · `2026-12-03T09:20:52.294538Z  INFO starting service: "actix-web-service-127.0.0.1:8095", workers: 4, listening on: 127.0.0.1:8095` |
| Any ERROR, panic, fatal error or unexpected exit | **none** — two deliberate `WARN` lines, both expected for a record-only, anchor-disabled deployment |
| `/var/lib/ultranet-games/games.db` created? | **yes** — first `ExecStart` created it |
| Database creation timestamp (host UTC) | `2026-12-03 09:20:52.084588452 +0000` (ctime = mtime) |
| Database size (bytes) | `4096` |
| Result | **PASS** |
| Operator notes | the database is the proof that the first `ExecStart` really happened; it is preserved, not deleted |

### Stage 4 — HTTP status endpoint and JSON validation

| Field | Value |
|---|---|
| Timestamp (host UTC) | `2026-12-03T09:21:00Z` |
| Planned command | `curl -sS -o /tmp/ultranet-games-status.json -w '%{http_code}' http://127.0.0.1:8095/api/games/status` |
| Exact command issued | as planned, then `python3 -c 'import json;json.load(open(...))'` |
| Exit status | curl `0`; JSON validation `0` |
| HTTP status code | **`200`** |
| JSON validation (`jq` or `python3`), command and result | `python3` — `json.load` succeeded, `S4_JSON=OK` |
| Observed result | `{"accepting": true, "date": "2026-12-03", "games": [{"chain_id": 1, "game": "grid", "pays": false, "reward_units": 10, "rewarded_per_address_per_day": 3, "verified": true}, {"chain_id": 3, "game": "chess", "pays": false, "reward_units": 100, "rewarded_per_address_per_day": 3, "verified": false}], "paying": true, "success": true, "withdraw_min_units": 100}` |
| Result | **PASS** |
| Operator notes | both games are `pays: false` as approved, and chess carries `chain_id: 3`, not the Registry's `2`. `"paying": true` is the **service-level** payout switch (`store.rs:240`, `service.rs:2507` — `payouts_paused: !state.paying`), not a per-game setting: payouts are not globally paused, while neither game pays |

### Stage 5 — Listening socket verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `2026-12-03T09:21:01Z` |
| Planned command | `ss -ltnp \| grep ':8095'` |
| Exact command issued | `ss -ltnp > /tmp/ss-step3.txt`; `grep ':8095' /tmp/ss-step3.txt` |
| Exit status | `ss` `0`; `grep` `0` (a match, not the no-match case) |
| Listening address and port | **`127.0.0.1:8095`** |
| Owning process and PID | `ultranet-games`, `pid=1066538`, `fd=14` |
| PID equals the `MainPID` from Stage 2? | **yes** — `1066538` |
| Result | **PASS** |
| Operator notes | loopback only; thirteen listeners exist on the host and this is the only one on 8095 |

## D. Failure handling and reversal

**Not used.** No check failed, no reversal was run, and no second start was issued. §E holds the verdict.

## E. Final outcome and sign-off

Marked:

- [x] **`PASS`** — all five stages passed.
- [ ] **`FAIL — SERVICE STOPPED`** — a stage failed, the failure is recorded above, and the service was stopped.
- [ ] **`NOT EXECUTED`** — the window did not run.
- [ ] **`INCOMPLETE`** — the window ran but ended before a verdict could be recorded; name what is missing.

| Field | Value |
|---|---|
| Final service state (`is-active`, `UnitFileState`) | **`active`**, **`disabled`** — running, and still not enabled; a reboot brings it down, by design |
| Anything listening on 8095? | **yes** — `127.0.0.1:8095`, PID `1066538`; nothing on any other interface |
| Database present at the end? | **yes** — `/var/lib/ultranet-games/games.db`, 4096 bytes, created `09:20:52Z` |
| Unresolved issues | none blocking. Three facts for the next step: the service is **running and not enabled**; there is **no proxy route**, so `/api/games/*` still answers `404` at the edge and Gate 2 stays **PARTIAL**; anchoring remains **disabled** because `GAMES_RECORDS_URL` is unset |

### Sign-off

| Role | Name | Date (UTC) | Signature / reference |
|---|---|---|---|
| Operator | Vladan Jotov | | |
| Approver | Vladan Jotov | | |

Both signature fields are deliberately blank. An approval to run is not a signature after the fact; they are for the
operator and the approver to complete.

## F. Scope confirmation

Step 3 did not authorise, and this form must not be used to record: `systemctl enable` or any persistence change;
`daemon-reload` or a unit modification; Caddy, Cloudflare or proxy changes; public exposure; Faucet binary changes;
wallet funding, payments, rewards, payouts or transfers; AppChain, game registration, owner, fee, token or CORS
changes; `git push` or merge. Step 3 also did not authorise any later Gate 2 step: Step 4 (the `/api/games/*` route
and a Caddy reload) and Step 5 (`systemctl enable`, Cloudflare limits, first backup) each need their own.

What the run touched, and nothing else:

| Confirmation | Observed after the run |
|---|---|
| Service started | yes — `systemctl start`, once, exit `0` |
| Service enabled | **no** — `UnitFileState=disabled` before and after |
| `daemon-reload` run | **no** |
| Unit file, binary, `games.env`, credentials modified | **no** — `games.env` hash equals its Step 2 value |
| Caddy or Cloudflare changed | **no** |
| Wallet, payout, reward, AppChain transaction | **none** — both games `pays: false` |

**This document records an executed run.** It is no longer a template: the service was started once, at
`2026-12-03T09:20:51Z`, and the rows above are what the host answered.
