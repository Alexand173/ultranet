# Evidence — the enable step, window 1

**Status: `ENABLE — STOPPED / NOT EXECUTED`.** Window `[2026-12-03T14:00:00Z, 2026-12-03T15:00:00Z)` opened and was
read from the host; ten of eleven preconditions passed and **precondition 8 did not**, so the step stopped with no change.
`systemctl enable ultranet-games` was **never run**, no symlink exists, no rollback was required, and the service is in
exactly the state it was in before the window: `active`, `UnitFileState=disabled`, `MainPID 1066538`.

Every value below was read from the host with a read-only command and is quoted as it came back. The one command that
executed anything was the transient `check-config` of precondition 7, which is the procedure the document prescribes and
which changes no state.

| | |
|---|---|
| Change reference | `ULTRANET-GAMES-GATE2-ENABLE-2026-12-03` |
| Approver / operator | Vladan Jotov |
| Request | `STEP4B-ENABLE-APPROVAL-REQUEST.md`, fields 1–10 |
| Window | `[2026-12-03T14:00:00Z, 2026-12-03T15:00:00Z)` — 15:00–16:00 CET |
| Authorised production change | `systemctl enable ultranet-games` |
| Executed | **no** |
| Result | **`ENABLE — STOPPED / NOT EXECUTED`** |

## 1. The window, on the host's own clock

The first production contact was a read of the host's clock, made before any other command:

| Reading | Value |
|---|---|
| Workstation `date -u` | `2026-12-03T14:00:33Z` |
| **Host `date -u`** | **`2026-12-03T14:00:24Z`** |
| `IN_WINDOW` | **`yes`**, `remaining_s=3576` |

The window was therefore open **by the host's own clock** before anything else ran — the ten gates below were all read
inside it, and the workstation clock was used only to schedule the contact, never to decide the window.

## 2. The eleven preconditions, as read

Read at host `2026-12-03T14:00:29Z`, 3 571 s remaining.

| # | Gate | Observed | Verdict |
|---|---|---|---|
| 1 | Window | `host_now=14:00:29Z`, `remaining_s=3571` | **PASS** |
| 2 | Unit present | `/etc/systemd/system/ultranet-games.service`, `root:root 644`, `4 894` B | **PASS** |
| 3 | Unit unchanged | `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` — equals `STEP3-EVIDENCE.md:67` | **PASS** |
| 4 | Unit syntax | `systemd-analyze verify` → `verify_rc=0` | **PASS** |
| 5 | Not already enabled | `is-enabled=disabled` (`rc=1`, by design), `multi-user.target.wants/…` symlink absent | **PASS** |
| 6 | Running | `is-active=active`, `MainPID=1066538`, `NRestarts=0`, active since `Thu 2026-12-03 09:20:51 UTC` | **PASS** |
| 7 | Transient `check-config` | `games-enable-checkconfig.service`, `check_config_rc=0` — output in §2.1 | **PASS** |
| 8 | Four credentials, `root:ultranet-games 0640` | present `root:ultranet-games 640`; **the document at the time required `root:root 0600`** | **MISMATCH** |
| 9 | `games.env` | `root:ultranet-games 640`, `9 489` B, sha `0d8520d1b94a3b82b729141333fb9c413b7fc01e818b982120625d74face53ff` — equals `STEP2-EVIDENCE.md:128` | **PASS** |
| 10 | Listener | `127.0.0.1:8095` owned by `pid=1066538` — the same `MainPID` | **PASS** |
| 11 | Stability | `active_enter=Thu 2026-12-03 09:20:51 UTC`; `ultranet`, `ultranet-records`, `ultranet-faucet`, `caddy` all `active` | **recorded** |

### 2.1 Precondition 7 — the transient `check-config`, full output

Run with the unit's own `User=`, `Group=`, `WorkingDirectory=`, `EnvironmentFile=` and four `LoadCredentialEncrypted=`
properties, executing only `check-config`:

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
Finished with result: success
Main processes terminated with: code=exited/status=0
Service runtime: 34ms
```

The run left no transient unit behind (`games-enable-checkconfig*` matches `0`), and `UnitFileState` was re-read
afterwards and still read `disabled`.

## 3. The one mismatch, and what caused it

| | |
|---|---|
| Document required | `root:root 0600` for the four `.cred` files |
| Host has | `root:ultranet-games 0640` |
| Authoritative source | `STEP2-CREDENTIALS.md` — the table at the top of the file, and the install commands `chown root:ultranet-games` / `chmod 0640` in §4 |
| Which side was wrong | **the document**, not the host |

The four sources, as read:

| File | Owner | Mode | Size |
|---|---|---|---|
| `…/secrets/games-payout-signer.json.cred` | `root:ultranet-games` | `640` | `20 420` |
| `…/secrets/games-abuse.key.cred` | `root:ultranet-games` | `640` | `227` |
| `…/secrets/games-probe-master.key.cred` | `root:ultranet-games` | `640` | `239` |
| `…/secrets/games-records-peer.key.cred` | `root:ultranet-games` | `640` | `239` |

The value `root:root 0600` entered `STEP4B-ENABLE-STEP-PROPOSAL.md` §3.1 gate 8 without being checked against the Step 2
authority, and was carried into the approval request. It is the same class of error as the §6 expectations that Stage 6
contradicted: a documented expectation, not a host fact. The host was **not** altered to fit it — the credentials are
group-readable by the service's own group on purpose, because `LoadCredentialEncrypted=` is read by the manager and the
service never touches those files directly.

Both documents were corrected on 2026-12-03 to assert `root:ultranet-games 0640` for the four credentials and for
`games.env`, and the correction is dated in each, not silently applied.

## 4. The decision

Precondition 8 did not match the document as approved, and §4 of that document makes any gate failure a **stop with no
change**. The gate was not reinterpreted to let the step proceed: the substance was benign — gate 7 had already proved
all four credentials decrypt and load — but a reviewer cannot be asked later to accept a mismatch that was resolved by
argument at the time. **`systemctl enable ultranet-games` was not run.**

No rollback was required or executed. `systemctl disable` was not run either: there was nothing to undo.

## 5. Proof the host was left unchanged

Read at host `2026-12-03T14:01:05Z`, after the STOP:

| Fact | Value |
|---|---|
| `systemctl is-enabled ultranet-games` | **`disabled`** (`rc=1`, by design) |
| `multi-user.target.wants/ultranet-games.service` | **absent** |
| `systemctl is-active ultranet-games` | `active` |
| `MainPID` | **`1066538`** — the same process as before the window |
| `NRestarts` | `0` |
| Unit hash | `4bd47749…0b779a` — unchanged |
| Transient units left | `0` |
| `caddy` | `active`, `MainPID 117984` unchanged |
| Unit file, `games.env`, credentials, database, Caddyfile | **not written** — no command that writes was issued |

## 6. What was not done

No `systemctl enable`; no `start`, `stop` or `restart`; no `daemon-reload`; no unit, `games.env`, credential, binary or
database change; no Caddy, Caddyfile, Cloudflare, Records, Faucet or AppChain change; no fee, wallet, key or ownership
change; no permission change on the host. Nothing was written to the host at all: every command in this window read, and
the one transient unit was collected by its own `--collect`.

## 7. What this record does not establish

* **It does not establish that the unit starts at boot.** That is what the enable step is for, and it did not run.
* **It does not close Gate 2**, and it does not touch the Records routing defect: `/api/games/g`, `/api/games/g/*` and
  `/api/games/registry/*` are still answered by the node and still answer `404` at the edge.
* **It does not validate the document as a whole.** One gate was wrong; the other ten happened to be right on this host
  on this date. Gates 2, 3, 6, 9 and 10 are now backed by observed values rather than by inheritance.

## 8. Next

A **new window** is required and is requested in `STEP4B-ENABLE-APPROVAL-REQUEST.md` §12. It is `NOT GIVEN`: no window, no
confirmation and no approval exists for it. The scope is unchanged — `systemctl enable ultranet-games`, one symlink, with
`systemctl disable ultranet-games` as the undo — and the only thing that changed since this window is the corrected
precondition 8.
