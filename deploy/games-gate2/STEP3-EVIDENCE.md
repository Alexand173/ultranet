# Step 3 — evidence form

**Status: APPROVED — NOT EXECUTED. This is a blank evidence template.** Approved 2026-12-03T08:57:18Z for the window
in §A. Every row below is `NOT RUN` until an operator fills it from what the host actually answers inside that window.
**Nothing here is proof that Step 3 executed** — as it stands, the file is evidence of preparation, not of a start.

The scope is `STEP3-PLAN.md`; the running order is `STEP3-CHECKLIST.md`; this is the record they produce.

## A. Approval and execution identity

| Field | Value |
|---|---|
| Change reference (Step 3's own) | `ULTRANET-GAMES-GATE2-STEP3-2026-12-03` |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)`** — local 10:00–11:00 Europe/Belgrade (CET) |
| Target host | `ubuntu-4gb-nbg1-2` |
| Execution status | `NOT EXECUTED` |

**Step 2 approval does not authorise Step 3.** `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` authorised writing four
credentials and `games.env` and starting nothing; its execution is recorded in `STEP2-EVIDENCE.md` (commit
`1604714`). Starting a process and creating a database is a different act and needs its own reference, its own
approval and its own window. The reference, the window and the approval (`2026-12-03T08:57:18Z`) are recorded; none
of the execution rows below is, so this form stays blank.

## B. Pre-execution baseline

Recorded during the documentation work of **2026-12-02**. The report that supplied them **did not record a
per-fact observation timestamp**, so none is claimed here: these are the last known values, not a measurement taken
in the window.

**These are not a substitute for the in-window preflight.** A baseline that is trusted is not a check. The operator
re-reads every row in §B.1 inside the approved window, and the in-window column is the value that counts.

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

| # | Item | Command | In-window value (host UTC) | Timestamp | Exit | Re-read result |
|---|---|---|---|---|---|---|
| 1 | Host identity | `hostname` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 2 | Host vs workstation clock | `date -u` on both, compute offset | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 3 | Service state | `systemctl is-active ultranet-games` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 4 | Unit file state | `systemctl show -p UnitFileState ultranet-games` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 5 | Games binary hash | `sha256sum /opt/ultranet-games/ultranet-games` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 6 | Unit hash | `sha256sum /etc/systemd/system/ultranet-games.service` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 7 | Port 8095 free | `ss -ltnp \| grep ':8095'` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 8 | `games.env` present | `ls -l /etc/ultranet-games/games.env` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 9 | Four credentials present | `ls -l /etc/ultranet-games/secrets/*.cred` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 10 | State directory unchanged | `ls -ld /var/lib/ultranet-games` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 11 | Database still absent | `ls -l /var/lib/ultranet-games/games.db` | `NOT RUN` | `NOT RUN` | `NOT RUN` | `NOT RUN` |

Expected values for 5 and 6: binary `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`, unit
`4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a`.

**Any row that does not match §B is a STOP.** Do not repair it inside this procedure.

## C. Execution evidence

Each stage records the timestamp, the exact command issued, its exit status, what was observed, a verdict, and the
operator's notes. **All fields are `NOT RUN`.** The planned command is shown for convenience; the column that counts
is the one recording what was actually issued.

### Stage 1 — Service start

| Field | Value |
|---|---|
| Start-clock timestamp (host UTC), taken immediately **before** invoking the command | `NOT RUN` |
| Planned command | `systemctl start ultranet-games` |
| Exact command issued | `NOT RUN` |
| Exit status | `NOT RUN` |
| Observed result | `NOT RUN` |
| Reached `active (running)` within 20 s? | `NOT RUN` |
| Result | `NOT RUN` |
| Operator notes | |

**The 20-second rule.** The clock starts on the host the moment before the command is issued. Reaching
`active (running)` inside 20 s proceeds to Stage 2. Still `activating` at **T+20 s** is a hard STOP: do not extend it, do
not issue another start. A failure earlier than that is a STOP too — capture the immediate state and journal first.
If the unit is still activating close to the deadline, a short diagnostic snapshot may be taken **before** T+20 where
practicable, but collecting it must never move the deadline. At T+20 the reversal runs.

### Stage 2 — systemd state verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| Planned commands | `systemctl is-active ultranet-games`; `systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p ExecMainStatus -p UnitFileState ultranet-games` |
| Exact commands issued | `NOT RUN` |
| Exit status | `NOT RUN` |
| `ActiveState` / `SubState` | `NOT RUN` |
| `MainPID` | `NOT RUN` |
| `NRestarts` | `NOT RUN` |
| `ExecMainStatus` | `NOT RUN` |
| `UnitFileState` (must still be `disabled`) | `NOT RUN` |
| Observed result | `NOT RUN` |
| Result | `NOT RUN` |
| Operator notes | |

### Stage 3 — Journal and database verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| Planned command | `journalctl -u ultranet-games --since "<recorded start timestamp>" -o cat` |
| Exact command issued | `NOT RUN` |
| Exit status | `NOT RUN` |
| `ExecStartPre` / `check-config` outcome, quoted verbatim | `NOT RUN` |
| Application startup messages, quoted verbatim | `NOT RUN` |
| Any ERROR, panic, fatal error or unexpected exit | `NOT RUN` |
| `/var/lib/ultranet-games/games.db` created? | `NOT RUN` |
| Database creation timestamp (host UTC) | `NOT RUN` |
| Database size (bytes) | `NOT RUN` |
| Result | `NOT RUN` |
| Operator notes | |

Paste the journal verbatim. Do not summarise it, and do not paste anything that looks like key material.

### Stage 4 — HTTP status endpoint and JSON validation

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| Planned command | `curl -sS -o /tmp/ultranet-games-status.json -w '%{http_code}' http://127.0.0.1:8095/api/games/status` |
| Exact command issued | `NOT RUN` |
| Exit status | `NOT RUN` |
| HTTP status code | `NOT RUN` |
| JSON validation (`jq` or `python3`), command and result | `NOT RUN` |
| Result | `NOT RUN` |
| Operator notes | |

Expected: HTTP `200` and a body that parses. `GET /api/games/status` is a real route (`src/games/api.rs:455`) and
reports the rules in force. Do not paste credentials or anything sensitive from the response.

### Stage 5 — Listening socket verification

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| Planned command | `ss -ltnp \| grep ':8095'` |
| Exact command issued | `NOT RUN` |
| Exit status | `NOT RUN` |
| Listening address and port | `NOT RUN` |
| Owning process and PID | `NOT RUN` |
| PID equals the `MainPID` from Stage 2? | `NOT RUN` |
| Result | `NOT RUN` |
| Operator notes | |

Expected: `127.0.0.1:8095`, owned by `ultranet-games`, PID equal to Stage 2's `MainPID`. A bind on `0.0.0.0` or any
other interface is a scope violation: capture the socket evidence and **stop immediately** — do not leave it running
for extended analysis.

## D. Failure handling and reversal

Fill this section only if a check failed. An empty section is not a pass.

| Field | Value |
|---|---|
| Failure trigger, and the stage it fired in | `NOT RUN` |
| Failure timestamp (host UTC) | `NOT RUN` |
| Diagnostic evidence captured **before** stopping | `NOT RUN` |
| Journal captured before stopping? | `NOT RUN` |
| Socket evidence captured (required if the bind was on an unapproved interface)? | `NOT RUN` |
| Reversal command | `systemctl stop ultranet-games` |
| Reversal exact command issued | `NOT RUN` |
| Reversal exit status | `NOT RUN` |
| `systemctl is-active ultranet-games` after the stop | `NOT RUN` |
| Database preserved (not deleted)? | `NOT RUN` |
| Any generated state deleted? | `NOT RUN` — must be **no** |
| Second start attempted in the same window? | `NOT RUN` — must be **no** |
| Unresolved issues | `NOT RUN` |

**Order of operations after a failure:** (1) capture the timestamp and the immediate failure state; (2) capture the
relevant journal and, where applicable, socket evidence; (3) stop the service; (4) verify it is `inactive`;
(5) preserve the database and all evidence. Never delete the database or any generated state as part of a rollback,
and never retry the start inside the same window.

## E. Final outcome and sign-off

Mark exactly one:

- [ ] **`PASS`** — all five stages passed.
- [ ] **`FAIL — SERVICE STOPPED`** — a stage failed, the failure is recorded above, and the service was stopped.
- [ ] **`NOT EXECUTED`** — the window did not run.
- [ ] **`INCOMPLETE`** — the window ran but ended before a verdict could be recorded; name what is missing.

| Field | Value |
|---|---|
| Final service state (`is-active`, `UnitFileState`) | `NOT RUN` |
| Anything listening on 8095? | `NOT RUN` |
| Database present at the end? | `NOT RUN` |
| Unresolved issues | `NOT RUN` |

### Sign-off

| Role | Name | Date (UTC) | Signature / reference |
|---|---|---|---|
| Operator | Vladan Jotov | | |
| Approver | Vladan Jotov | | |

Both signature fields are deliberately blank. An approval to run is not a signature after the fact.

## F. Scope confirmation

Step 3 does not authorise, and this form must not be used to record: `systemctl enable` or any persistence change;
`daemon-reload` or a unit modification; Caddy, Cloudflare or proxy changes; public exposure; Faucet binary changes;
wallet funding, payments, rewards, payouts or transfers; AppChain, game registration, owner, fee, token or CORS
changes; `git push` or merge. Step 3 also does not authorise any later Gate 2 step: Step 4 (the `/api/games/*` route
and a Caddy reload) and Step 5 (`systemctl enable`, Cloudflare limits, first backup) each need their own.

**This document is a blank evidence template.** No stage has run, no check has been ticked, and nothing here proves
that the service was ever started.
