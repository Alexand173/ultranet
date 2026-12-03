# Step 3 — operator checklist

**Status: EXECUTED — PASS.** Approved 2026-12-03T08:57:18Z, executed 2026-12-03T09:20:51Z; all five stages passed.
**Target host:** `ubuntu-4gb-nbg1-2`

| Field | Value |
|---|---|
| Change reference | **`ULTRANET-GAMES-GATE2-STEP3-2026-12-03`** |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Approved execution window | **`[2026-12-03T09:00:00Z, 2026-12-03T10:00:00Z)`** — local 10:00–11:00 Europe/Belgrade (CET) |

**Section A's STOP no longer fires: the four fields, the approval statement and its time are all recorded.** Nothing
below may begin before the window opens at `2026-12-03T09:00:00Z` and the §B preflight passes — an approval makes the
window available, it does not make the host ready. The scope and rationale are in `STEP3-PLAN.md`; this file is the
operator's running order.

Repository state, verified when this checklist was recorded: Step 2 evidence commit `1604714` is present, and the
Step 3 documentation stands at **`87e49ba`** — the current normalized revision, in which the plan, checklist and
evidence read as they do now. It is **not** the commit that created the plan: `4ba3d8c` did that, and is recorded as
historical in `STEP3-EVIDENCE.md` §B. The service is `inactive`, `disabled`, with nothing on 8095.

## A. Approval and preparation

- [ ] Step 3 change reference recorded.
- [ ] Platform Owner / Approver explicitly approves this Step 3 scope.
- [ ] Named Production Operator confirmed.
- [ ] Approved execution window recorded (start and end, UTC).
- [ ] Confirm that Step 2 evidence commit `1604714` is available.
- [ ] Confirm that the current Step 3 documentation revision `87e49ba` is available.
- [ ] Confirm no other production change is scheduled to conflict with the window.
- [ ] Confirm the operator has the approved rollback command and evidence destination.

**STOP if approval, operator, change reference, or window is missing.**

## B. Host preflight — read-only

- [ ] Connect only to `ubuntu-4gb-nbg1-2`.
- [ ] Record host UTC time and workstation UTC time.
- [ ] Calculate and record clock offset.
- [ ] Confirm `ultranet-games` is `inactive`.
- [ ] Confirm `UnitFileState=disabled`.
- [ ] Confirm installed Games binary hash matches the recorded value.
- [ ] Confirm systemd unit hash matches the recorded value.
- [ ] Confirm port `8095` is not occupied.
- [ ] Confirm the expected environment file and credentials are present.
- [ ] Confirm no unexpected configuration or service state changes.

**STOP on any unexpected state. Do not repair or modify production configuration.**

## C. Execute Step 3

### Stage 1 — Service start

- [ ] Start the 20-second clock: record the exact host UTC timestamp **immediately before** the command.
- [ ] Run `systemctl start ultranet-games`.
- [ ] Record the exit status and the completion timestamp immediately.
- [ ] Confirm the unit reaches `active (running)` **within 20 s of the start timestamp**.
- [ ] If still `activating` close to the deadline, take a short diagnostic snapshot before T+20 — without letting it
      move the deadline.

**STOP on non-zero exit, `failed`, or still `activating` at T+20 s.** The deadline is hard: do not extend it, and do
not issue another start. Reversal per §D.

**Unapproved interface:** if the socket evidence shows a bind on `0.0.0.0` or any interface other than
`127.0.0.1`, capture that evidence and stop immediately — do not leave it running for analysis.

### Stage 2 — systemd state verification

- [ ] Run `systemctl is-active ultranet-games`.
- [ ] Run `systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p ExecMainStatus -p UnitFileState ultranet-games`.
- [ ] Confirm active/running.
- [ ] Confirm non-zero MainPID.
- [ ] Confirm `NRestarts=0`.
- [ ] Confirm `ExecMainStatus=0`.
- [ ] Confirm `UnitFileState=disabled` remains unchanged.

**STOP if any expected property fails.**

### Stage 3 — Journal and database verification

- [ ] Capture `journalctl -u ultranet-games --since "<recorded-start-time>" -o cat`.
- [ ] Preserve the relevant output verbatim.
- [ ] Confirm successful `ExecStartPre` / `check-config`.
- [ ] Confirm application startup messages.
- [ ] Check for ERROR, panic, fatal error, or unexpected exit.
- [ ] Record whether `/var/lib/ultranet-games/games.db` was created.
- [ ] Record database creation timestamp and file size.

**STOP on startup failure, panic, fatal error, or unexpected service termination.**

### Stage 4 — HTTP status endpoint and JSON validation

- [ ] Request `http://127.0.0.1:8095/api/games/status`.
- [ ] Record HTTP status code.
- [ ] Confirm HTTP 200.
- [ ] Validate response as JSON using the available host validator (`jq` and `python3` are both installed).
- [ ] Record validation result without exposing sensitive response data.

**STOP on connection failure, non-200 response, or invalid JSON.**

### Stage 5 — Listening socket verification

- [ ] Capture `ss -ltnp`.
- [ ] Identify the listener on port `8095`.
- [ ] Confirm address is exactly `127.0.0.1:8095`.
- [ ] Confirm listener belongs to the verified `ultranet-games` MainPID.

**STOP if no listener exists, a different PID owns the port, or the listener is bound to `0.0.0.0` or another
unapproved interface.**

## D. Failure handling

If any execution check fails, do these **in this order**:

1. - [ ] Capture the timestamp and the immediate failure state.
2. - [ ] Capture the relevant journal, and the socket evidence where applicable.
3. - [ ] Run the documented reversal: `systemctl stop ultranet-games`, recording its exit status.
4. - [ ] Confirm `systemctl is-active ultranet-games` returns `inactive`.
5. - [ ] Preserve the database and all evidence.

Rules that do not bend under time pressure:

- [ ] Diagnostic capture must not extend the 20-second deadline of Stage 1.
- [ ] Do not delete the database or any generated state.
- [ ] Do not improvise repairs, and do not retry the start in the same window.
- [ ] A bind on an unapproved interface is stopped immediately, not analysed in place.

## E. Final evidence

- [ ] Record all actual host timestamps.
- [ ] Record all commands and exit codes.
- [ ] Include systemd state and MainPID.
- [ ] Include relevant journal output verbatim.
- [ ] Record database creation timestamp and size.
- [ ] Record HTTP status and JSON validation result.
- [ ] Record socket address and owning PID.
- [ ] Record final service state.
- [ ] Update the dedicated Step 3 evidence document.
- [ ] Run `git diff --check`.
- [ ] Commit only the authorized evidence/documentation changes locally.
- [ ] Do not push or merge.

## F. Explicit exclusions

- No `systemctl enable`.
- No daemon-reload or unit modification.
- No Caddy, Cloudflare, or proxy changes.
- No public exposure.
- No Faucet binary changes.
- No wallet funding, payments, rewards, payouts, or transfers.
- No AppChain, game registration, owner, fee, token, or CORS changes.
- No unrelated production configuration changes.

**Completion:** all five stages pass, or the failure is recorded and the service is stopped. **Step 3 does
not authorize any subsequent Gate 2 step.**
