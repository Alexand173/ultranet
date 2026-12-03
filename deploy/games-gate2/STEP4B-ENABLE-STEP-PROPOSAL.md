# Proposal — a separate step to enable `ultranet-games`

**PROPOSED — NOT APPROVED. Nothing here has been run, no window exists, and no host command is authorised.** This
document analyses why the service is `active` but `disabled`, and proposes one separate, narrowly scoped step to change
that. It is not part of Step 4B and it is not authorised by `ULTRANET-GAMES-GATE2-STEP4B-2026-12-03` or
`…-STAGE3-2026-12-03`.

## 1. Why the service is `active` but `disabled`

**This is the planned state, not a defect in Step 3.** The service was started deliberately and never enabled, because
the approvals said so, in this order:

| Record | What it says |
|---|---|
| `STEP2-EVIDENCE.md:43` | after install: `LoadState=loaded`, **`UnitFileState=disabled`** — installing the unit did not enable it |
| `STEP3-APPROVAL-REQUEST.md` | Step 3 approved **starting** the service |
| `STEP4-APPROVAL-REQUEST.md:265` | excluded: "`systemctl enable` or any persistence change (`UnitFileState` must still read `disabled`)" |
| `STEP4-APPROVAL-REQUEST.md:218` | post-check 9: still `active`; **`UnitFileState` still `disabled`** |
| `STEP4-APPROVAL-REQUEST.md:316` | "**It does not enable the service.** `UnitFileState` must still read `disabled`; a reboot takes the service down and the route would then answer `502` until Step 5." |
| `STEP4-APPROVAL-REQUEST.md:321` | "Step 5 (`systemctl enable`, Cloudflare limits, first backup)" |

So `disabled` is the **expected** result of starting without enabling. It is the one property that made every previous
window safe to abort: the service cannot come back on its own after a reboot, so an abandoned change leaves no
half-started daemon. A reboot today therefore leaves `:8095` with no listener and the edge answering `502` for
`/api/games/*` — which the Step 4 request already predicted in writing.

## 2. What enabling changes, precisely

`deploy/ultranet-games.service:95-96` ends with:

```
[Install]
WantedBy=multi-user.target
```

`systemctl enable ultranet-games` creates **one symlink**,
`/etc/systemd/system/multi-user.target.wants/ultranet-games.service`, pointing at
`/etc/systemd/system/ultranet-games.service`. It does not start, stop or restart anything, and it does not reload the
daemon when the unit file is unchanged and already loaded. That single symlink is the whole change.

What it then takes responsibility for is the boot path. The unit's own dependency and failure controls matter here:

| Directive | Value | Consequence after a reboot |
|---|---|---|
| `After=` | `network-online.target ultranet.service ultranet-records.service` | **ordering only** — it does not pull those units in; if the node or Records is slow, the Games check-config may still find what it needs, but nothing guarantees it |
| `Wants=` | `network-online.target` | pulls in the network-online target |
| `ExecStartPre=` | `/opt/ultranet-games/ultranet-games check-config` | **start is refused** if the environment, credentials or payout address are wrong |
| `LoadCredentialEncrypted=` | four, **all required at start** | a missing or unreadable credential file makes the unit fail before `serve` runs |
| `Restart=` | `on-failure`, `RestartSec=10s` | retries a failed start |
| `StartLimitIntervalSec` / `StartLimitBurst` | `5min` / `3` | the retry loop is **bounded** — after three failures in five minutes systemd stops trying and leaves the unit failed |

So enabling trades "cannot come back by itself" for "will try to come back and may land in `failed`". Both states leave
`/api/games/*` answering `502`; they differ in whether anything is logged and whether a restart is attempted. That is
the whole operational trade and it is why the step needs its own approval rather than riding on Step 4B.

## 3. Proposed step — scope, and only this

**One change:** `systemctl enable ultranet-games`. Nothing else.

| | |
|---|---|
| Does | creates the `multi-user.target.wants` symlink; `UnitFileState` becomes `enabled` |
| Does not | start, stop, restart or reload anything; the running process and its `MainPID` are untouched |
| Does not | modify the unit file, `games.env`, credentials, the binary, the database or the Caddyfile |
| Does not | require `daemon-reload` — **and if one would be required, that is a STOP**, because it is out of scope |
| Does not | touch Cloudflare, the node, Records or any other unit |

### 3.1 Preconditions — read inside the window, all mandatory

| # | Gate | Expected | On failure |
|---|---|---|---|
| 1 | Window | host time inside the approved window | stop |
| 2 | Unit present | `/etc/systemd/system/ultranet-games.service`, `root:root 0644`, 4 894 B | stop |
| 3 | Unit unchanged | sha256 **`4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a`** (`STEP3-EVIDENCE.md:67`) | stop; a changed unit needs its own review |
| 4 | Unit syntax | `systemd-analyze verify` completes without errors | stop |
| 5 | Not already enabled | `systemctl is-enabled ultranet-games` → `disabled`, and the symlink absent | stop; nothing to do |
| 6 | Running | `systemctl is-active` → `active`, `MainPID` recorded and non-zero | stop |
| 7 | `check-config` passes | `rc=0`, run **as the service's own transient unit** — `systemd-run` carrying the unit's `User=`, `Group=`, `WorkingDirectory=`, `EnvironmentFile=` and four `LoadCredentialEncrypted=` properties, as Option A defines it in `STEP2-CREDENTIALS.md`, and as it was executed in `STEP2-EVIDENCE.md` §5 and `STEP3-EVIDENCE.md` §B.2. That is the only documented way to reach `$CREDENTIALS_DIRECTORY`, which the manager creates | stop — enabling a unit whose start would be refused is worse than leaving it disabled |
| 8 | All four credential files | present, **`root:ultranet-games 0640`**, readable — the ownership and mode `STEP2-CREDENTIALS.md` installed and verifies | stop |
| 9 | `games.env` | present, **`root:ultranet-games 0640`**, readable, read-only per the unit | stop |
| 10 | Listener | `8095` owned by the recorded `MainPID` | record; a mismatch is a stop |
| 11 | Long-running | the service has been up long enough that its start was not a transient recovery | record |

`systemctl is-enabled` on a disabled unit exits non-zero by design; the gate reads its output, not its exit code alone.

**Gates 8 and 9 were corrected on 2026-12-03.** This table originally required `root:root 0600` for the credentials. That
was wrong: `STEP2-CREDENTIALS.md` installs and verifies them as `root:ultranet-games 0640` — group-readable by the
service's own group, which is what `LoadCredentialEncrypted=` needs — and the host matches Step 2 exactly. The wrong value
stopped the first window with no change made (`STEP4B-ENABLE-EVIDENCE.md`). The host was not altered to fit the document;
the document was corrected to fit the host and the authority that installed it.

### 3.2 Execution

1. capture the journal cursor;
2. `systemctl enable ultranet-games`;
3. read back, immediately:
   `systemctl is-enabled ultranet-games` → **`enabled`**;
   `readlink -f /etc/systemd/system/multi-user.target.wants/ultranet-games.service` → the unit path;
   `stat -c '%U:%G %a %N'` on the symlink;
   `systemctl show -p UnitFileState -p UnitFilePreset --value ultranet-games`;
4. confirm the running service is unchanged: `is-active` still `active`, `MainPID` **identical**, `NRestarts` **0**,
   `:8095` still owned by the same PID;
5. bounded journal read from the cursor.

No `start`, `stop`, `restart`, `reload` or `daemon-reload` appears anywhere in this step.

### 3.3 Rollback / undo

`systemctl disable ultranet-games` — removes the symlink and returns `UnitFileState` to `disabled`. It does **not**
stop the running service, which is the desired end state: exactly the configuration that exists today. Verify the
symlink is gone, `is-enabled` reads `disabled`, and `MainPID` is unchanged. Removing the symlink by hand is **not** the
rollback; if `disable` fails, stop and report.

### 3.4 STOP conditions

* window closed before step 1, or less than the reserved time remaining;
* any gate of §3.1 fails, including the unit hash;
* `is-enabled` does not go to `enabled`, or the symlink does not appear;
* `MainPID` changes, `NRestarts` increments, or `is-active` leaves `active` — enabling must not disturb the process;
* a `daemon-reload` would be required for `enable` to take effect: **stop**, it is out of scope;
* anything not named here.

### 3.5 Evidence to record

Every command with its output and the host's own timestamps: the unit hash before, the `is-enabled` value before and
after, the symlink path and target, `UnitFileState` and `UnitFilePreset`, `MainPID` and `NRestarts` before and after,
`ss -ltnp` for `:8095`, the journal cursor and its bounded read, and the wall-clock time inside the window. A row
without an observed value stays `NOT RUN`.

### 3.6 Window and approval

A **separate** window and a **separate** explicit approval, in a request of its own, naming the reference, the window,
the operator, the approver and the acceptance of an exclusion list built from §3. That request now exists as
`STEP4B-ENABLE-APPROVAL-REQUEST.md`, likewise `PROPOSED — NOT APPROVED` with every one of its ten fields
`NOT GIVEN`. This proposal authorises nothing.

## 4. What enabling does **not** do

* **It does not fix the Records routing defect.** `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` are
  answered by the node and return `404` at the edge while the Records service listens on `8096` and answers `200`.
  That is a separate change with its own design decision, and enabling a unit does not touch it.
* **It does not complete Gate 2.** Gate 2 needs the route live *and* durable *and* verified, and it needs the Records
  decision. Enabling is one precondition of durability, not a completion.
* **It does not cover the rest of the planned Step 5.** `STEP4-APPROVAL-REQUEST.md:321` lists `systemctl enable`,
  Cloudflare limits and the first backup together. This proposal covers the first only.
* **It does not make a reboot safe in every case.** A unit that fails `check-config` at boot lands in `failed` after
  three attempts, and the edge answers `502` until someone intervenes. Enabling makes the failure visible in the
  journal rather than silent, which is an improvement but not a guarantee.

## 5. Status

| Item | Value |
|---|---|
| State | **`PROPOSED — NOT APPROVED`** |
| Reference | none — to be named by the owner |
| Window | none — to be proposed with the approval |
| Change | `systemctl enable ultranet-games`, one symlink |
| Requires closing | unit hash, `check-config` transient run, credentials, `MainPID` stability |
| Rollback | `systemctl disable ultranet-games` |
| Prepared | 2026-12-03, after the Step 4B Stage 3–6 rollback |
