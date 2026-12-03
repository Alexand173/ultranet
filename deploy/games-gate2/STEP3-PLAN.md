# Step 3 — start the service and verify it runs

**Status: EXECUTED — PASS (2026-12-03T09:20:51Z).** Approved 2026-12-03T08:57:18Z for
`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)` and executed inside it; all five stages passed. The service is
running on loopback and **not enabled**. Recorded in `STEP3-EVIDENCE.md`; Step 2 is in `STEP2-EVIDENCE.md`
(commit `1604714`).

Step 2 proved the files are correct; it could not prove the binary runs. This step is the first `ExecStart`, the
first socket, and the first write to the state directory — which is why it needs its own approval rather than
riding on Step 2's.

The operator's running order, with the tick-boxes and the stop gates in the sequence they are used, is
`STEP3-CHECKLIST.md`. This file is the scope and the rationale; that one is what gets filled in at the console.

## 0. Approval fields — all four recorded; approval given 2026-12-03T08:57:18Z

Recorded, approved, and executed: the statement and its time are in `STEP3-APPROVAL-REQUEST.md` §9.1 and §11, and
the run is in `STEP3-EVIDENCE.md` — started **2026-12-03T09:20:51Z**, all five stages passed.

| Field | Value |
|---|---|
| Change reference (Step 3's own) | `ULTRANET-GAMES-GATE2-STEP3-2026-12-03` |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)`** — local 10:00–11:00 Europe/Belgrade (CET) |

Step 2's reference (`ULTRANET-GAMES-GATE2-STEP2-2026-12-02`) **does not carry over**: it authorised files, and this
authorises a running process and a database.

## 1. Objective

Verify that the installed `ultranet-games` service:

* starts under its configured systemd identity (`ultranet-games:ultranet-games`);
* passes its configured `ExecStartPre` check;
* creates or opens its database in the designated state directory;
* serves `/api/games/status` over loopback;
* listens **only** on `127.0.0.1:8095`.

## 2. Preconditions

1. A change reference for Step 3 specifically.
2. Explicit approval from the UltraNet Platform Owner / approver — **given 2026-12-03T08:57:18Z**.
3. The named production operator.
4. A separate approved execution window.
5. Host is `ubuntu-4gb-nbg1-2`.
6. Host clock recorded, with its offset against the operator's workstation.
7. Service is `inactive`, `UnitFileState=disabled`.
8. Installed binary and unit hashes equal the recorded values.
9. Port 8095 is free.
10. The credentials and `games.env` are still present and still load.

Any unexpected state is a STOP. Do not repair or modify production configuration inside this procedure.

### 2.1 Recorded in Step 2 — re-read in the window, never assumed

| Fact | Step 2 value | Where |
|---|---|---|
| Service state | `inactive`, `UnitFileState=disabled` | `STEP2-EVIDENCE.md` §7 |
| Games binary | `sha256 3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | §2 row 2 |
| Unit | `sha256 4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` | §3 |
| Port 8095 | nothing listening | §7 |
| Credentials load | `check-config` exit 0 with all four `LoadCredentialEncrypted=` sources | §5 |
| Host clock vs workstation | host ≈23 s behind | §1 |

The service's bind address and database path are **not guesses**: `check-config` printed
`Bind address: 127.0.0.1:8095` and `Database: /var/lib/ultranet-games/games.db` on 2026-12-02. The defaults live in
`src/games/config.rs` (`GAMES_BIND`, `GAMES_DB_PATH`), and the unit declares `StateDirectory=ultranet-games`.

## 3. Execution procedure

### 3.0 The 20-second deadline, and the order that follows a failure

This applies to Stage 1 and is a hard stop condition, not a suggestion to wait longer.

* Start the 20-second clock **immediately before** invoking `systemctl start ultranet-games`, using the **host**
  clock. Record the exit status and the timestamp immediately.
* Reached `active (running)` **within 20 s** → proceed to Stage 2.
* Still `activating` at **T+20 s** → STOP. **Do not extend the timeout and do not issue another start.**
* Startup failed earlier than that → capture the failure state and the relevant journal immediately.
* Still activating close to the deadline → a short diagnostic snapshot may be taken **before** T+20 where
  practicable. **Collecting it must never extend the deadline.**
* At T+20 while still activating → stop the service with the documented reversal.
* Any other failure → capture the minimum relevant diagnostic evidence **before** stopping, provided that does not
  leave a scope violation or an unsafe process running.
* A bind on an unapproved interface such as `0.0.0.0` → capture the socket evidence and **stop immediately**. Do not
  leave it running for extended analysis.
* After stopping, verify `systemctl is-active ultranet-games` reports `inactive`.
* **Never** delete the database or other generated state as part of the rollback.
* **Do not retry the start in the same window** after a failed attempt.

Ordering after any failure, without exception:

1. Capture the timestamp and the immediate failure state.
2. Capture the relevant journal, and the socket evidence where applicable.
3. Stop the service.
4. Verify the `inactive` state.
5. Preserve the database and all evidence.

### Stage 1 — Service start

Record the host-clock timestamp immediately before the command, then run:

```
systemctl start ultranet-games
```

Expected: exit 0; the unit reaches `active (running)` within **20 s** of the timestamp.
STOP: non-zero exit; `failed`; or still `activating` at T+20 s — per §3.0, the deadline is not negotiable and the
reversal follows.

### Stage 2 — systemd state verification

```
systemctl is-active ultranet-games
systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p UnitFileState -p ExecMainStatus ultranet-games
```

Expected: `active`, `running`, `MainPID` non-zero, `NRestarts=0`, `UnitFileState=disabled` (unchanged — this stage
must not enable anything), `ExecMainStatus=0`.
STOP if any property differs.

### Stage 3 — Journal and database verification

```
journalctl -u ultranet-games --since "<recorded-start-time>" -o cat
```

Expected: the `ExecStartPre` `check-config` result (configuration valid), then startup lines from `serve`, then a
database created or opened under `/var/lib/ultranet-games`.
STOP on configuration failure, panic, fatal startup error, or unexpected termination.

### Stage 4 — HTTP status endpoint and JSON validation

`GET /api/games/status` is a real route (`src/games/api.rs:455`) and answers the rules in force.

```
curl -sS -o /tmp/ultranet-games-status.json -w '%{http_code}' http://127.0.0.1:8095/api/games/status
python3 -c 'import json;json.load(open("/tmp/ultranet-games-status.json"));print("JSON OK")'
```

Expected: HTTP **200**, and the body parses as JSON.
STOP on connection failure, any status other than 200, or a body that does not parse.
Do not paste credentials or anything sensitive out of the response — the endpoint reports rules, not secrets.

### Stage 5 — Listening socket verification

```
ss -ltnp | grep ':8095'
```

Expected: `LISTEN` on **`127.0.0.1:8095`**, owned by the `ultranet-games` process, PID equal to the `MainPID` from
Stage 2.
STOP if there is no listener, a different process owns the port, or the bind is `0.0.0.0` / any other interface.

## 4. Failure handling

1. Capture the timestamp and the immediate failure state.
2. Capture the relevant journal, and the socket evidence where applicable.
3. If the service is running, run the documented reversal: `systemctl stop ultranet-games`, recording its exit status.
4. Verify `systemctl is-active ultranet-games` reports `inactive`.
5. Preserve the database and all evidence.

Do not delete the database or any generated state, and do not attempt an improvised repair or a second start inside
the same window. A failed start that left a database behind is still the record of that attempt.

## 5. Explicit exclusions

This procedure does not authorise: `systemctl enable` or any persistence change; `daemon-reload` or a unit
modification; Caddy or Cloudflare changes; public exposure or proxy routing; wallet funding, payments, rewards,
payouts or transfers; AppChain, game registration, owner, fee, token or CORS changes; faucet binary replacement;
push, merge or deployment of any artifact.

## 6. Completion criteria

Step 3 succeeds only when all five stages pass. Record in `STEP3-EVIDENCE.md`:

* actual host timestamps, and the host clock offset;
* exact commands and exit statuses;
* systemd state, including `MainPID` and `NRestarts`;
* the relevant journal output, verbatim;
* HTTP status and the JSON validation result;
* listening address, port and PID;
* anything unexpected, including the database's creation timestamp and size — evidence the first `ExecStart` really
  happened.

Commit the evidence locally. Do not push or merge.

**The service started at 2026-12-03T09:20:51Z and remained up. It is not enabled: until Step 5 it does not survive a
reboot, and until Step 4 the edge does not serve it.**
