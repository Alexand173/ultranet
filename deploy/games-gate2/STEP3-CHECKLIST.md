# Step 3 — operator checklist

**Status: PENDING APPROVAL — NOT EXECUTED.**
**Target host:** `ubuntu-4gb-nbg1-2`

| Field | Value |
|---|---|
| Change reference | **`NOT PROVIDED`** |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Execution window | **`NOT PROVIDED`** |

**Section A's own STOP fires today: two of the four fields are empty.** Nothing below may begin until the change
reference and the window are supplied and the approver has approved this scope. The scope and rationale are in
`STEP3-PLAN.md`; this file is the operator's running order.

Repository state, verified when this checklist was recorded: Step 2 evidence commit `1604714` and Step 3 plan commit
`4ba3d8c` are both present on `feat/games-marketplace`, and the service is `inactive`, `disabled`, with nothing on
8095.

## A. Approval and preparation

- [ ] Step 3 change reference recorded.
- [ ] Platform Owner / Approver explicitly approves this Step 3 scope.
- [ ] Named Production Operator confirmed.
- [ ] Separate execution window approved.
- [ ] Confirm that Step 2 evidence commit `1604714` is available.
- [ ] Confirm that Step 3 plan commit `4ba3d8c` is available.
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

### 1. Start

- [ ] Record exact host UTC timestamp immediately before the command.
- [ ] Run `systemctl start ultranet-games`.
- [ ] Record command exit status.
- [ ] Confirm the unit reaches `active (running)`.

**STOP on non-zero exit, failed state, or activation exceeding approximately 20 seconds.**

### 2. Verify systemd

- [ ] Run `systemctl is-active ultranet-games`.
- [ ] Run `systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p ExecMainStatus -p UnitFileState ultranet-games`.
- [ ] Confirm active/running.
- [ ] Confirm non-zero MainPID.
- [ ] Confirm `NRestarts=0`.
- [ ] Confirm `ExecMainStatus=0`.
- [ ] Confirm `UnitFileState=disabled` remains unchanged.

**STOP if any expected property fails.**

### 3. Inspect journal and database

- [ ] Capture `journalctl -u ultranet-games --since "<recorded-start-time>" -o cat`.
- [ ] Preserve the relevant output verbatim.
- [ ] Confirm successful `ExecStartPre` / `check-config`.
- [ ] Confirm application startup messages.
- [ ] Check for ERROR, panic, fatal error, or unexpected exit.
- [ ] Record whether `/var/lib/ultranet-games/games.db` was created.
- [ ] Record database creation timestamp and file size.

**STOP on startup failure, panic, fatal error, or unexpected service termination.**

### 4. Verify HTTP endpoint

- [ ] Request `http://127.0.0.1:8095/api/games/status`.
- [ ] Record HTTP status code.
- [ ] Confirm HTTP 200.
- [ ] Validate response as JSON using the available host validator (`jq` and `python3` are both installed).
- [ ] Record validation result without exposing sensitive response data.

**STOP on connection failure, non-200 response, or invalid JSON.**

### 5. Verify socket

- [ ] Capture `ss -ltnp`.
- [ ] Identify the listener on port `8095`.
- [ ] Confirm address is exactly `127.0.0.1:8095`.
- [ ] Confirm listener belongs to the verified `ultranet-games` MainPID.

**STOP if no listener exists, a different PID owns the port, or the listener is bound to `0.0.0.0` or another
unapproved interface.**

## D. Failure handling

If any execution check fails:

- [ ] Preserve the failure output and timestamp first.
- [ ] Capture the relevant journal before stopping, where possible.
- [ ] Execute the documented reversal: `systemctl stop ultranet-games`.
- [ ] Confirm `systemctl is-active ultranet-games` returns `inactive`.
- [ ] Preserve the database and all evidence.
- [ ] Do not delete the database.
- [ ] Do not improvise repairs or repeat the start attempt.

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

**Completion:** all five execution steps pass, or the failure is recorded and the service is stopped. **Step 3 does
not authorize any subsequent Gate 2 step.**
