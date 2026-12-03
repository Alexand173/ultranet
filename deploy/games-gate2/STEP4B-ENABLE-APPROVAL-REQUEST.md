# Approval request — a separate step to enable `ultranet-games`

**`APPROVED — NOT RUN`.** Fields 1–7, 9 and 10 of §9 carry the values the owner supplied; field 8 states the scope in
one sentence. The approval covers compiling and maintaining this document, the single production command
`systemctl enable ultranet-games`, and the rollback `systemctl disable ultranet-games` if the approved procedure
requires it. **Nothing has executed**: no host command has been run, and nothing here records an execution.

The approval was given in conversation on 2026-12-03 and **no exact time was stated, so none is recorded** (field 6).
The window opens only when the host's own clock reaches its start; the preconditions of §4 are read from the host inside
it, and any failure there is a STOP with no change.

Companion analysis: `STEP4B-ENABLE-STEP-PROPOSAL.md` — why the service is `active` but `disabled`, what the unit's
`[Install]` section and its boot-path directives do, and the operational trade enabling makes. This document does not
extend that proposal's scope; it converts it into an approvable request.

It is **not** part of Step 4B, and it is authorised by neither `ULTRANET-GAMES-GATE2-STEP4B-2026-12-03` nor
`ULTRANET-GAMES-GATE2-STEP4B-STAGE3-2026-12-03`.

## 1. Where the platform stands, and the one gap this request addresses

| Item | State |
|---|---|
| Step 2 — unit installed | **PASS**, and **not** enabled: `UnitFileState=disabled` (`STEP2-EVIDENCE.md:43`) |
| Step 3 — service started | **PASS**, `active` |
| Step 4B Stage 1 — two backup copies | **PASS** 2026-12-03T11:03:39Z |
| Step 4B Stage 2 — rehearsal | **PASS** 2026-12-03T12:01:07Z |
| Step 4B Stage 3–6 | **EXECUTED 12:44:43Z, ROLLED BACK 12:48:02Z**; the live Caddyfile is the baseline `52111a8c…7578bf` again |
| `ultranet-games.service` today | `active`, `UnitFileState=disabled` |
| Automatic start at boot | **absent** — this request is the only thing that would add it |

`disabled` is not a defect and not a leftover. It is the documented result of starting a unit without enabling it, and
three earlier records required it to stay that way: `STEP4-APPROVAL-REQUEST.md:265` excludes "`systemctl enable` or any
persistence change", `:316` states "it does not enable the service … a reboot takes the service down", and `:321` lists
`systemctl enable` among the work of the planned Step 5. A reboot today leaves `:8095` with no listener; that consequence
is already on the record and is the reason this step exists.

## 2. What this request is for — and exactly how much it covers

One window — once authorised — in which **one command runs**: `systemctl enable ultranet-games`. A read-back and the
verification of §6 follow it. Nothing else happens. §8 is exhaustive and is part of the approval.

It authorises a change to the **boot path of one unit**, not a change to the running system, and it triggers no
configuration reload anywhere.

## 3. What changes, exactly

| | |
|---|---|
| The single production command | `systemctl enable ultranet-games` |
| It creates | `/etc/systemd/system/multi-user.target.wants/ultranet-games.service` → `/etc/systemd/system/ultranet-games.service` |
| It changes | `UnitFileState`: `disabled` → `enabled` |
| The `[Install]` source | `WantedBy=multi-user.target` (`deploy/ultranet-games.service:95-96`) — one target, therefore one symlink |
| It does **not** | start, stop or restart the service; the running process and its `MainPID` are untouched |
| It does **not** | write the unit file, `games.env`, any credential file, the binary or the database |
| It does **not** | touch any Caddyfile, Caddy, Cloudflare, the node, Records or Faucet |
| `daemon-reload` | **not required** — the unit is already loaded and unchanged. **If one would be required, that is a STOP**: it is outside §8 |

The change is one symlink. Nothing else in `/etc/systemd/system` is written.

## 4. Preconditions — all read inside the window, all mandatory

| # | Gate | Expected | On failure |
|---|---|---|---|
| 1 | Window | host time inside the approved window, with the reserved time remaining before step 1 | stop, change nothing |
| 2 | Unit present | `/etc/systemd/system/ultranet-games.service`, `root:root 0644`, `4 894` B | stop |
| 3 | Unit unchanged | sha256 `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` as recorded at `STEP3-EVIDENCE.md:67` — **re-read in the window, not inherited from that line** | stop; a changed unit needs its own review |
| 4 | Unit syntax | `systemd-analyze verify` reports no error | stop |
| 5 | Not already enabled | `systemctl is-enabled ultranet-games` reads `disabled` **and** the symlink is absent | stop; there is nothing to do |
| 6 | Running | `systemctl is-active` reads `active`; `MainPID` recorded and non-zero | stop |
| 7 | `check-config` passes | run as the service's own transient unit, exactly as `STEP3-EVIDENCE.md` Option A does → `rc=0` | stop — enabling a unit whose start would be refused is worse than leaving it disabled |
| 8 | Credentials | all four `LoadCredentialEncrypted` files present, `root:root 0600`, readable | stop |
| 9 | Environment | `games.env` present and readable | stop |
| 10 | Listener | `:8095` owned by the recorded `MainPID` | stop on mismatch; record on match |
| 11 | Stability | the service has been up long enough that its present start was not a transient recovery | record the value |

`systemctl is-enabled` on a disabled unit exits non-zero by design, so gate 5 reads its **output**, not its exit code
alone. Every gate is read from the host inside the window; none is carried over from an earlier document.

## 5. The execution, in order

1. **Capture the journal cursor** immediately before the command.
2. **Run `systemctl enable ultranet-games` — once.** A second invocation in the same window is a STOP, not a retry.
3. **Read back immediately**, recording each value rather than asserting success in prose:
   `systemctl is-enabled ultranet-games` → `enabled`;
   `readlink -f /etc/systemd/system/multi-user.target.wants/ultranet-games.service` → the unit path;
   `stat -c '%U:%G %a %N'` on the symlink;
   `systemctl show -p UnitFileState -p UnitFilePreset --value ultranet-games`.
4. **Confirm the running service was not disturbed:** `is-active` still `active`, `MainPID` **identical** to gate 6,
   `NRestarts` **0**, `:8095` still owned by that same PID.
5. **Bounded journal read** from the cursor of step 1.
6. **Record** every value in the evidence file of §9 field 9, with the host's own timestamps.

No `start`, `stop`, `restart`, `reload` or `daemon-reload` appears anywhere in this request.

## 6. Verification after the command

| # | Check | Expected |
|---|---|---|
| 1 | `systemctl is-enabled ultranet-games` | **`enabled`** |
| 2 | Symlink | `/etc/systemd/system/multi-user.target.wants/ultranet-games.service` exists and resolves to `/etc/systemd/system/ultranet-games.service` |
| 3 | `UnitFileState` / `UnitFilePreset` | `enabled` / recorded as read |
| 4 | Service state | still `active`; `MainPID` unchanged; `NRestarts` `0`; `ExecMainStartTimestamp` unchanged |
| 5 | Listener | `:8095` still owned by the same `MainPID` |
| 6 | Unit file and its hash | unchanged: `4bd47749…0b779a`, `root:root 0644`, `4 894` B |
| 7 | `games.env`, credentials, binary, database | untouched — hashes and modes read, not assumed |
| 8 | Caddy and its configuration | untouched: `MainPID 117984`, `NRestarts 0`, in-force configuration still `3 823` B `86e0a26d…074d9` |
| 9 | `/api/games/*` at the public edge | **unchanged — still `404`**, because enabling adds no route and no listener state |
| 10 | Other units | `ultranet-records.service`, `ultranet-faucet`, `ultranet.service` all still `active` |
| 11 | Journal for the interval | bounded read; no start, stop, failure or restart line attributable to this command |

Check 9 is stated as a **negative expectation on purpose**: a reader must not conclude from `enabled` that the route is
live. It is not, and enabling cannot make it so.

## 7. Rollback — `systemctl disable`, pre-authorised only if field 10 is granted

1. `systemctl disable ultranet-games` — removes the symlink and returns `UnitFileState` to `disabled`;
2. verify the symlink is gone, `is-enabled` reads `disabled`, `MainPID` is unchanged, `NRestarts` is `0`;
3. record the undo in the same evidence file.

It does **not** stop the running service, and that is the required end state: exactly the configuration that exists
today. **Deleting the symlink by hand is not the rollback.** If `disable` fails, stop and report; do not substitute a
manual removal and do not reach for `daemon-reload`.

## 8. Exclusions — exhaustive, and accepted as part of approving

No `systemctl start`, `stop`, `restart` or `reload` of any unit; no `daemon-reload`; no unit-file edit and no unit
drop-in; no `games.env`, credential, binary or database change; no Caddy or Caddyfile change; no Cloudflare change
including `/api/games/*` rate limits; no Records routing of any kind — no `@records`, no `8096`, no change to
`/api/records`, `/api/apps`, `/api/games/g`, `/api/games/g/*` or `/api/games/registry/*`; no Faucet, AppChain,
ownership, fee, token or anchoring change; no wallet, payout, reward or transfer activity; no key material; no Grid,
Chess or Records code; no reopening of Design A or of the Stage 3–6 rollback; no `git push` or merge; no deletion of
any Gate 2 artefact, including the two Stage 1 copies, the Stage 2 rehearsal and the Stage 3 in-window pre-write copy.

## 9. Approvals — recorded

| # | Field | State |
|---|---|---|
| 1 | Change reference | **`ULTRANET-GAMES-GATE2-ENABLE-2026-12-03`** — the reference used in every field, table and statement of this document |
| 2 | Named platform approver | **Vladan Jotov** — platform owner, approving |
| 3 | Named production operator | **Vladan Jotov** |
| 4 | Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T14:00:00Z, 2026-12-03T15:00:00Z)`** — local 2026-12-03, 15:00–16:00 Europe/Belgrade (CET). The host's own clock decides every window question |
| 5 | Explicit approval of this scope | **`APPROVED`** — given in conversation on 2026-12-03, covering this document's preparation and upkeep, the enable command and the rollback |
| 6 | Approval date/time (UTC) | **`2026-12-03` — date only; no exact time was stated, so none is recorded.** The approval was given in conversation and is not reconstructed to a timestamp |
| 7 | Acceptance of the §8 exclusions | **`ACCEPTED`** — all of §8, 2026-12-03 |
| 8 | Approved scope statement | **`systemctl enable ultranet-games`, and its rollback `systemctl disable ultranet-games`.** One symlink in `multi-user.target.wants`. Nothing else, and §8 is part of the approval |
| 9 | Destination approved for the pre-change capture and the post-change evidence (on-host reads, recorded in the repository) | **`APPROVED`** — read-only host output captured on the workstation and recorded in `deploy/games-gate2/STEP4B-ENABLE-EVIDENCE.md`. **No file is created on the host** |
| 10 | Rollback (`systemctl disable`) pre-authorised inside the window | **`PRE-AUTHORISED`** — §7 exactly as written, inside `[2026-12-03T14:00:00Z, 2026-12-03T15:00:00Z)` |

### 9.1 The approval, as recorded — 2026-12-03, no exact time

The approval was given in conversation on 2026-12-03 and covered three things, each of which is a field or a section of
this document rather than a separate permission:

| # | Approved | Where it lands |
|---|---|---|
| a | Compiling and maintaining this approval documentation | fields 1, 5 and this section |
| b | The production command `systemctl enable ultranet-games`, inside the window of field 4 | field 8, §3, §5 |
| c | The rollback `systemctl disable ultranet-games`, if the approved procedure requires it before the window closes | field 10, §7 |

**No UTC timestamp for the approval is recorded, because none was stated.** Field 6 therefore carries the date and says
so. A timestamp reconstructed after the fact would be indistinguishable from a measured one in the record later, which
is worse than a stated absence — the same reasoning that keeps `NOT VERIFIED` values as `NOT VERIFIED` throughout the
Gate 2 evidence.

What the approval does **not** cover is §8, and §8 is exhaustive: no start, stop, restart or `daemon-reload`; no unit,
`games.env`, credential, Caddy, Cloudflare, Records, Faucet, AppChain or financial change; no key, ownership, fee or
balance change. It also does not cover anything after the window, and it does not make Gate 2 pass.

## 10. What this request does not establish

* **It does not start the service now.** `enable` writes a symlink; it does not start, stop or restart anything. The
  service is already running and stays running, or stays down if it is down — this request does not change that.
* **It does not fix the Records routing defect.** `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` are
  answered by the node and return `404` at the edge while the Records service answers `200` on `8096`. That is a
  separate change with its own design decision.
* **It does not complete Gate 2.** Gate 2 needs the route live, durable **and** verified, and it needs the Records
  decision closed. Enabling is one precondition of durability, not a completion.
* **It does not cover the rest of the planned Step 5.** `STEP4-APPROVAL-REQUEST.md:321` groups `systemctl enable`,
  Cloudflare limits and the first backup together; this request covers the first only.
* **It does not make a reboot safe in every case.** The unit's `ExecStartPre` refuses to start on a failed
  `check-config`, and `StartLimitIntervalSec` / `StartLimitBurst` (`5min` / `3`) bound the retries, after which the unit
  sits in `failed`. Enabling makes that visible in the journal rather than silent; it does not prevent it.
* **It does not put the Games route live.** Enabling without Step 4B leaves `/api/games/*` answering `404` at the edge
  exactly as it does today, and Step 4B has been rolled back.

## 11. Status

| Item | Value |
|---|---|
| State | **`APPROVED — NOT RUN`** |
| Reference (field 1) | **`ULTRANET-GAMES-GATE2-ENABLE-2026-12-03`** |
| Approver (field 2) | **Vladan Jotov** |
| Operator (field 3) | **Vladan Jotov** |
| Window (field 4) | **`[2026-12-03T14:00:00Z, 2026-12-03T15:00:00Z)`** — local 15:00–16:00 CET |
| Approval time (field 6) | **date only, 2026-12-03 — exact time not stated, not reconstructed** |
| Change | `systemctl enable ultranet-games` — one symlink in `multi-user.target.wants` |
| Rollback | `systemctl disable ultranet-games` — field 10 `PRE-AUTHORISED` |
| Preconditions | eleven gates, §4, all read from the host inside the window |
| Evidence destination | `deploy/games-gate2/STEP4B-ENABLE-EVIDENCE.md` — no file is written on the host |
| Prepared | 2026-12-03 |

**Approved, not executed. Nothing in this document has run, and the host was not contacted in preparing it.**
