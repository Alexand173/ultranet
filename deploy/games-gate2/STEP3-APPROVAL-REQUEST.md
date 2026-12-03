# Approval request — Gate 2, Step 3: the first start and its verification

**PENDING APPROVAL — NOT EXECUTED. This document is a request for approval. It is not an approval, it authorises
nothing, and filing it executed nothing: no host was contacted, no command was run, and the service has never
started. The change reference in field 1 is a proposal, the window is empty by design, and neither a proposal nor an
empty field is a signature.**

**What this request is for.** One authorised window in which the installed `ultranet-games` service is started once,
verified by the four read-only stages that follow it, and left running. It is the first `ExecStart`, the first socket
and the first write to the state directory. Nothing else.

**The scope is not written here.** It already exists, and this document does not restate it with variations:

| Document | What it is | Role in this request |
|---|---|---|
| `STEP3-PLAN.md` | the scope and the rationale: preconditions, the five stages with their expected results, the 20-second deadline, failure handling, exclusions | **the authority for what may run** |
| `STEP3-CHECKLIST.md` | the operator's running order, with the tick-boxes and stop gates in the sequence they are used | **the authority for the order it runs in** |
| `STEP3-EVIDENCE.md` | the blank form the host's answers are recorded into | **the authority for what must be recorded** |

If this request ever appears to add to, narrow or relax them, these three win and this document is wrong. It
contributes two things they do not have: the approval fields, and the statement of what an approval would and would
not cover. Where it restates the scope in §3–§7, it restates it without changing it.

## 1. What Step 3 is, and what it is not

Step 2 installed four encrypted credentials and `/etc/ultranet-games/games.env` and started nothing. It proved the
files are correct; it could not prove the binary runs. This step is the first moment the binary runs as
`ultranet-games`, so it is a different act from Step 2 and needs its own approval rather than riding on Step 2's.

**It is:** one `systemctl start`, four verification stages that only read (2–5), and a reversal path that runs if any
of them fails.

**It is not:**

* not `systemctl enable` — `UnitFileState` must still read `disabled` after the start (Stage 2), and persistence is
  Step 5's decision, not this one;
* not a proxy or edge change — the `/api/games/*` route is Step 4, Cloudflare limits and the first backup are
  Step 5; the public origin still answers `404` for `/api/games/*` when this window ends;
* not Gate 2 PASS — closing the website gate needs a route, a reload and an edge check that this window does not
  perform;
* not a game deployment — the `ultranet-games` **platform service** is one process, one database, one catalog and
  results API serving every game. Which games appear, their tournaments and their payout settings are game-level
  decisions taken elsewhere by that game's owner, and none of them is made, changed or approved here. Both
  `GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false`, as Step 2 installed them;
* not any financial operation — the payout wallet stays unfunded and nothing is paid, rewarded, transferred or
  sent.

## 2. Identification

| Field | Value |
|---|---|
| Service | `ultranet-games` — the shared UltraNet Games **platform service**, one instance serving every game |
| Approving authority | **UltraNet platform / production infrastructure** — **Vladan Jotov**, acting in the platform capacity; **not** a game owner |
| Change / ticket reference (Step 3's own) | **`ULTRANET-GAMES-GATE2-STEP3-2026-12-03`** — *proposed 2026-12-03; not confirmed, and not an approval* |
| Named production operator | **Vladan Jotov** |
| Approved execution window `[UTC start, UTC end)` | **`NOT PROVIDED`** |
| Target host | `ubuntu-4gb-nbg1-2` — and no other host |
| Procedure | `STEP3-PLAN.md` §3 (the five stages) with `STEP3-CHECKLIST.md` as the running order |
| Evidence | `STEP3-EVIDENCE.md` |
| Scope class | **start-and-verify.** One start. No unit change, no enable, no proxy, no database deletion |
| Not in scope | enabling the unit; any Caddy, Cloudflare or proxy change; game deployment or activation; wallet funding or any payout; any later Gate 2 step |

**One person holds both roles.** The approver and the operator are the same individual, exactly as Step 2 recorded.
The separation this document otherwise assumes between whoever authorises and whoever executes is therefore **not
present** in this window, and nobody independent checks the operator's work while it runs. The compensating control
is the same as in Step 2: every verdict in `STEP3-EVIDENCE.md` is a command output from the host, and the gate row
does not move on anything this window says about itself.

## 3. The five stages — unchanged from `STEP3-PLAN.md` §3

Reproduced here so the approver can see what is being signed without opening a second file. **This table is a
summary; the plan's §3 is the definition, and the checklist is the order.** Nothing below differs from either.

| Stage | The command | Pass condition | Stop condition |
|---|---|---|---|
| **Stage 1 — Service start** | `systemctl start ultranet-games`, with the host-clock timestamp taken immediately **before** it | exit 0, and `active (running)` **within 20 s** of that timestamp | non-zero exit; `failed`; or still `activating` at **T+20 s** |
| **Stage 2 — systemd state verification** | `systemctl is-active`; `systemctl show -p ActiveState -p SubState -p MainPID -p NRestarts -p UnitFileState -p ExecMainStatus` | `active`, `running`, `MainPID` non-zero, `NRestarts=0`, `UnitFileState=disabled` (**unchanged** — this stage must not enable anything), `ExecMainStatus=0` | any property differs |
| **Stage 3 — Journal and database verification** | `journalctl -u ultranet-games --since "<recorded start timestamp>" -o cat` | the `ExecStartPre` `check-config` result (configuration valid), then startup lines from `serve`, then a database created or opened under `/var/lib/ultranet-games` | configuration failure, panic, fatal startup error, or unexpected termination |
| **Stage 4 — HTTP status endpoint and JSON validation** | `curl` `http://127.0.0.1:8095/api/games/status`, then parse the body as JSON | HTTP **200** and a body that parses | connection failure, any status other than 200, or a body that does not parse |
| **Stage 5 — Listening socket verification** | `ss -ltnp \| grep ':8095'` | `LISTEN` on **`127.0.0.1:8095`**, owned by the `ultranet-games` process, PID equal to the Stage 2 `MainPID` | no listener, a different process owning the port, or a bind on `0.0.0.0` / any other interface |

`GET /api/games/status` is a real route (`src/games/api.rs:455`) and reports the rules in force; it reports rules,
not secrets, and the operator does not paste credentials out of the response.

### 3.1 The 20-second deadline — unchanged, and not negotiable in the window

This is `STEP3-PLAN.md` §3.0, restated because it is the one condition that a request for approval could
accidentally soften. It applies to **Stage 1**.

* The clock starts on the **host**, immediately before `systemctl start ultranet-games`, and the exit status and
  timestamp are recorded immediately.
* `active (running)` **within 20 s** → proceed to Stage 2.
* **Still `activating` at T+20 s** → **STOP. The deadline is not extended, and a second start is not issued.**
* Startup fails earlier → capture the failure state and the relevant journal immediately.
* Still activating close to the deadline → a short diagnostic snapshot may be taken **before** T+20 where
  practicable; **collecting it must never extend the deadline.**
* At T+20 while still activating → stop the service with the documented reversal (§6).
* Any other failure → capture the minimum relevant diagnostic evidence **before** stopping, provided that does not
  leave a scope violation or an unsafe process running.
* A bind on an unapproved interface such as `0.0.0.0` → capture the socket evidence and **stop immediately**; it is
  not analysed in place.

Approving this window is approving that deadline as written. It is not a timeout to tune at the console.

## 4. Preconditions — ten in the plan, eleven rows in the evidence form

`STEP3-PLAN.md` §2 lists them; `STEP3-EVIDENCE.md` §B.1 is the same set as rows to fill. They are re-read **inside
the window**, from the host, and the in-window value is the one that counts.

**Any unexpected state is a STOP.** This procedure does not repair or modify production configuration, and it does
not start on a host that has drifted from the baseline.

### 4.1 Recorded in Step 2 — a baseline to re-read, never a check to trust

| Fact | Step 2 value |
|---|---|
| Service state | `inactive`; `UnitFileState=disabled`; `MainPID=0` |
| Games binary | `sha256 3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` (`/opt/ultranet-games/ultranet-games`) |
| Unit | `sha256 4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` (`/etc/systemd/system/ultranet-games.service`) |
| Port 8095 | nothing listening |
| Credentials load | `check-config` exit 0, all four `LoadCredentialEncrypted=` sources, run as a transient unit on 2026-12-02 |
| `games.env` | present, installed 2026-12-02 |
| State directory | `/var/lib/ultranet-games` exists, `drwx------`, `ultranet-games:ultranet-games` |
| Database | `/var/lib/ultranet-games/games.db` **absent** |
| Bind address and database path | printed by `check-config`: `127.0.0.1:8095` and `/var/lib/ultranet-games/games.db` |
| Host clock vs workstation | host ≈23 s **behind**, as recorded in `STEP2-EVIDENCE.md` |

Two notes on how the operator must use that table.

* **The clock offset is re-measured, not carried forward.** The ≈23 s figure is why the offset is a precondition at
  all; the first usable minute of the window is whatever the in-window measurement makes it, and the operator writes
  that down rather than assuming Step 2's number still holds.
* **A re-read that differs from this table is a STOP**, not a correction to it. The row that matters is the one the
  host answers during the window.

## 5. What the window must record

Every row of `STEP3-EVIDENCE.md` §B.1 and §C, filled from the host: actual host timestamps and the clock offset;
the exact command issued and its exit status; systemd state including `MainPID` and `NRestarts`; the relevant
journal quoted verbatim; the HTTP status and the JSON validation result; the listening address, port and owning
PID; and — evidence that the first `ExecStart` really happened — the database's creation timestamp and size.

If a stage fails, §D is filled in instead: the trigger and the stage it fired in, the timestamp, what was captured
**before** stopping, the reversal command and its exit status, the `inactive` state after it, and the two answers
that must be **no** — generated state deleted, and a second start attempted.

An empty §D is not a pass — the verdict is §E's, and a `NOT RUN` row in it is not a pass either, by omission or
otherwise.

## 6. Reversal — the documented stop, and what it never does

The reversal for any failure is `systemctl stop ultranet-games`, recording its exit status, then verifying
`systemctl is-active ultranet-games` reports `inactive`.

Ordering after any failure, without exception:

1. capture the timestamp and the immediate failure state;
2. capture the relevant journal, and the socket evidence where applicable;
3. stop the service;
4. verify the `inactive` state;
5. preserve the database and all evidence.

**Never, in this procedure:** delete the database or any generated state; make an improvised repair; retry the start
in the same window; run `daemon-reload` as a reflex — this window changes no unit file, so there is nothing to
reload; or remove a credential, edit `games.env`, or touch the unit.

A failed start that left a database behind is still the record of that attempt. The end state of a reversal is
"started, stopped, database preserved" — not "as if nothing happened", and the evidence says which.

## 7. Explicit exclusions

This window does not authorise:

* `systemctl enable`, `disable`, `restart` or any persistence change — the start is one start;
* `daemon-reload`, or any modification to the unit file;
* Caddy, Cloudflare or proxy changes of any kind — `/etc/caddy/Caddyfile`, `caddy validate`, `caddy adapt`,
  `systemctl reload caddy`;
* public exposure or proxy routing of `/api/games/*`;
* faucet binary installation or replacement;
* wallet funding, payments, rewards, payouts or transfers of any kind;
* AppChain, game registration, owner, fee, token or CORS changes — `games.env` is read, never written;
* modifying production configuration — an unexpected state stops the window instead;
* any other production change on the host during the window;
* `git push`, merge or deployment of any artifact.

Accepting these exclusions is part of approving this window.

## 8. The Step 2 approval and window do not carry over

This is stated separately because it is the assumption most likely to be made wrongly.

**Step 2's approval authorised files, not a running process.** `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` approved the
four credentials and `games.env`, executed on 2026-12-02 between 19:01:11Z and 19:04:44Z, result **PASS**, recorded
in `STEP2-EVIDENCE.md` (commit `1604714`). It authorised writing files that a service *would* read, and starting
nothing. Its §6 excluded the start explicitly.

**That reference does not authorise this window**, for three separate reasons:

1. **It is a different act.** Installed files are not a running process and a created database. Step 2 could not
   prove the binary runs; this is the step that finds out.
2. **Its window is closed.** `[2026-12-02T19:00Z, 2026-12-02T20:00Z)` ended before this request was written. There
   is no step to run now "inside the old window", and no leftover minutes to spend.
3. **Step 3 needs its own reference, operator confirmation and window, and its own explicit approval of this scope.**
   Field 1 of §9 is a **proposal** and field 4 is empty for exactly this reason; nothing may begin until both are
   settled — the reference by confirmation, the window by being supplied.

The same applies upwards: Step 1's reference (`ULTRANET-GAMES-GATE2-2026-12-02`) installed the unit and is closed;
neither it nor Step 2's covers a start. **An approval given for one step's scope does not extend to the next**, and
completing Step 2 is not evidence for Step 3.

## 9. Approvals required before this window

**No field below is confirmed.** Field 1 carries a **proposed** reference and fields 2 and 3 name the roles; the
window, the approval act and its date are empty. No value has been inferred from a neighbouring document or from
Step 2, and a proposal is not a confirmation.

| # | Field | State | Note |
|---|---|---|---|
| 1 | Change reference (Step 3's own) | **`ULTRANET-GAMES-GATE2-STEP3-2026-12-03`** — *proposed 2026-12-03* | **proposed, not confirmed.** Step 3-specific by construction: it is not Step 2's reference and inherits nothing from it (§8). It becomes the reference of record only when the approver confirms it |
| 2 | Named platform approver | **Vladan Jotov** | named; the platform / production capacity, not the game-owner role. Naming him is not his approval |
| 3 | Named production operator | **Vladan Jotov** | named; the person who runs the console |
| 4 | Approved execution window `[UTC start, UTC end)` | **`NOT PROVIDED`** | **required, and deliberately not proposed.** Start and end as UTC timestamps in `[start, end)`, with the offset against the workstation measured in preflight (§4.1). Nothing is substituted for it here, and no date or time is invented |
| 5 | Explicit approval of this scope | **`NOT PROVIDED`** | required. Until a statement of the form below is recorded, §2–§7 are a proposal |
| 6 | Approval date/time (UTC) | **`NOT PROVIDED`** | required. The approval is dated when it is given, not when the window runs |

**Why six fields and not the plan's four.** `STEP3-PLAN.md` §0 and `STEP3-CHECKLIST.md` track four — reference,
approver, operator, window — and in those tables the reference and the window both still read `NOT PROVIDED`,
because neither is confirmed. This request **proposes** the reference and leaves the window unanswered. Fields 5 and
6 are not new facts about the window; they are the **approval act itself**, which the checklist requires ("Platform
Owner / Approver explicitly approves this Step 3 scope", §A) and which the four-field table has no slot to record. A
name in field 2 is a name, not an approval.

**The proposal has not been written into the other documents, on purpose.** The plan, the checklist and the evidence
form keep `NOT PROVIDED` until this reference is confirmed. Writing a proposal into the operator's documents would
make it look like a decision, and the three are updated together — after confirmation — in one change.

### 9.1 The approval statement to be recorded

Field 1's proposal must be confirmed and field 4 filled before an approval can be stated. Then, and only then, it is
recorded as a statement naming the reference, the window and the scope — for example:

> I approve Gate 2 Step 3 for the shared `ultranet-games` platform service, under change reference `<field 1>`, for
> the window `<field 4>`, with the scope, stages, 20-second deadline, reversal and exclusions of
> `STEP3-APPROVAL-REQUEST.md` §2–§7 as they stand at that time. Recorded `<date and time, UTC>`.

**A bare "approved" is not this statement.** It approves the plan document as a plan, which leaves the window, the
approval act and its date unrecorded. So does an approval that names a window but not the reference, or accepts the
proposed reference but supplies no window. Recorded verbatim in the field, with its time, is what makes it an
approval.

### 9.2 Why these are the only open items

Everything else is already decided and is not asked again: the procedure (the plan), the order (the checklist), the
record (the evidence form), the target host, the approver's role and the operator's identity are all settled above
and were settled before this document. The five stages and the 20-second deadline are fixed by the plan and are not
open to variation in this window. What remains is the window, and a decision on the proposed reference and the
scope.

## 10. What this request does not establish

* **It does not establish Gate 2 PASS.** The website gate asks whether `/api/games/*` reaches a running games
  service. After this window there is a running service on loopback and still no proxy route — Step 4 adds the
  route and reloads Caddy, Step 5 enables the unit and sets the edge. The gate stays **PARTIAL** until then.
* **It does not enable the unit.** `UnitFileState` must still read `disabled` after Stage 2; a machine that reboots
  after this window comes up with the service down, exactly as before.
* **It does not prove the service is reachable from the internet.** Stage 4 is loopback only.
* **It does not authorise anything after the window.** Whatever the outcome, Step 4 and Step 5 each need their own
  approval, and a PASS here is not one.
* **It does not fund the payout wallet.** The unfunded decision stands and is not reopened: the address installed in
  Step 2 stays unfunded, the service refuses to start without one that matches its key, and no balance is authorised
  or needed.
* **It does not delete anything.** The database created in this window stays, and the evidence records its creation.

## 11. Sign-off

| Item | Value |
|---|---|
| Approving authority | **UltraNet platform / production infrastructure** — not a game owner |
| Approved by (named platform approver) | **Vladan Jotov** — *named; approval `NOT PROVIDED`* |
| Named production operator | **Vladan Jotov** |
| Change reference | **`ULTRANET-GAMES-GATE2-STEP3-2026-12-03`** — *proposed 2026-12-03; not confirmed* |
| Window (UTC start / end) | **`NOT PROVIDED`** — `[start, end)`, required before anything may run |
| Approval statement recorded | **`NOT PROVIDED`** |
| Approval date and time (UTC) | **`NOT PROVIDED`** |
| Scope this request covers | Gate 2 Step 3 only: one start, five stages, one reversal path, as fixed by `STEP3-PLAN.md` §3 and `STEP3-CHECKLIST.md` |
| Execution status | **`NOT EXECUTED`** — the service has never started |
| Exclusions of §7 accepted | **`NOT PROVIDED`** — part of the approval, not separate from it |

**Prepared 2026-12-03 for review. Nothing here has run, no host has been contacted, and no production configuration
has been modified.** The service starts only after field 1's proposal is confirmed, field 4 is supplied, the
statement in §9.1 is recorded, and that window is open — not before the boundary, not "just to look", and not with a
value substituted for a missing one.
