# Gate 2 — status as at 2026-12-03

**Gate 2 is not complete.** The service is installed, running and now enabled, but the public Games route is **not live**:
the edge answers `404` for `/api/games/*` because the Stage 3 configuration was rolled back. Records is running and
unrouted. Both are separate changes with their own approvals, and neither is authorised today.

## 1. Step by step

| Step | State | Where the record is |
|---|---|---|
| Step 1 — systemd unit installation | **`PASS`** | `WINDOW-EVIDENCE.md`, Step 1 section |
| Step 2 — configuration and credentials | **`PASS`** | `STEP2-EVIDENCE.md` (four credentials, `games.env`, transient `check-config`) |
| Step 3 — starting the Games service | **`PASS`** 2026-12-03T09:20:51Z | `STEP3-EVIDENCE.md` |
| Step 4 — the first Caddy routing attempt | **`STOPPED`** — approved, window ran, change stopped at §C.1 **before any write** | `STEP4-EVIDENCE.md` §C.1 |
| Step 4B Stage 1 — backup copies | **`PASS`** 11:03:39Z | `STEP4B-EVIDENCE.md` §C.1 |
| Step 4B Stage 2 — rehearsal on a third copy | **`PASS`** 12:01:07Z | `STEP4B-EVIDENCE.md` §C.3 |
| Step 4B Stage 3 — write the live file and reload | **`EXECUTED 12:44:43Z · ROLLED BACK 12:48:02Z`** | `STEP4B-EVIDENCE.md` §C.5, §C.6 |
| Step 4B Stage 4 — validate the installed file | `rc=0` on the installed file, and again on the restored one | `STEP4B-EVIDENCE.md` §C table |
| Step 4B Stage 5 — one reload | one reload, `rc=0`, `MainPID` unchanged | `STEP4B-EVIDENCE.md` §C.5 |
| Step 4B Stage 6 — twelve checks | 27 pass, **4 documented expectations not met** | `STEP4B-EVIDENCE.md` §C.5, §C.7 |
| Step 4B Stage 7 — rollback | **`PASS`** 12:48:02Z; audited 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT` | `STEP4B-EVIDENCE.md` §C.6, `STEP4B-ROLLBACK-VERIFICATION.md` |
| **Enable — automatic start at boot** | **`ENABLE — PASS`** 2026-12-03T14:30:53Z | `STEP4B-ENABLE-EVIDENCE.md` §9 |

**Enable, in one line each, because it is the step that just changed state:** approved under
`ULTRANET-GAMES-GATE2-ENABLE-2026-12-03` (approval commit `4f41676`, execution commit `dc4570d`), window
`[2026-12-03T14:30:00Z, 2026-12-03T15:00:00Z)`; all eleven preconditions passed; `systemctl enable ultranet-games` was
issued **once**, `rc=0`; the symlink was created and `is-enabled` now reads `enabled`; the service stayed `active` with
**`MainPID 1066538` unchanged** and `NRestarts 0`; unit, binary, `games.env`, credentials, database and Caddy were
unchanged; the rollback was not needed and was not run. Window 1 of the same reference stopped at precondition 8 with no
change, and that record is unchanged.

## 2. The host, as this document is written

These are the last measured values, not live readings. Nothing in this document was verified by contacting the host.

| Fact | Value |
|---|---|
| `ultranet-games` | `active`, `UnitFileState=enabled`, `MainPID 1066538`, `NRestarts 0`, listening `127.0.0.1:8095` |
| `ultranet-records` | `active`, `MainPID 641137`, listening `127.0.0.1:8096` |
| `ultranet-faucet` / node | `active`, `127.0.0.1:8090` / `127.0.0.1:8081` |
| Caddy | `active`, `MainPID 117984`, started 2026-11-15T06:49:01Z, `NRestarts 0` |
| `/etc/caddy/Caddyfile` | `52111a8c…7578bf`, `3 214` B, `root:root 644` — the baseline |
| Configuration in force | `86e0a26d…074d9`, `3 823` B. A raw admin capture is `3 824` B hashing `1e98d09e…67e6`, because Caddy ends the JSON with a newline; same bytes |
| Public `/api/games/*` | `404` — no Games route is live |
| Public `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/registry/*` | `404` — answered by the node's catch-all, not by Records |

## 3. Why Gate 2 is not complete

1. **The Games route is not live.** The `/api/games/*` handler that Design A adds is not in the live file; it was rolled
   back after four Stage 6 checks disagreed with the expectations written at the time. `enabled` does not change that: a
   unit that starts at boot still has nothing routed to it.
2. **Records is unrouted.** The service answers on `127.0.0.1:8096`, but the live `api.ultranetwork.cc` block has no
   `@records` handler and no `8096` upstream, so every Records path is answered by the node and returns `404`.
3. **Both need their own approval.** No approval exists for either, and neither can ride on the enable step or on the
   spent Stage 3 window.

## 4. What comes next, in two separate changes

| Change | Document | State |
|---|---|---|
| **R** — public routing for the Records Service | `RECORDS-ROUTING-PROPOSAL.md` | **`PROPOSED — NOT APPROVED`** |
| **G** — Step 4B Stage 3 retry, Design A unchanged, corrected expectations | `STEP4B-STAGE3-RETRY-PROPOSAL.md` | **`PROPOSED — NOT APPROVED`** |

Each needs its own reference, window, acceptance of exclusions and rollback pre-authorisation, and each now has an
approval request to be filled: `STEP4B-STAGE3-RETRY-APPROVAL-REQUEST.md` and `RECORDS-ROUTING-APPROVAL-REQUEST.md`, both
`PROPOSED — NOT APPROVED`.

**Agreed order: G first, R only after G records `PASS`.** A rolled-back or stopped retry leaves the file at the baseline,
and the Records change is not run against it — that would be a different change on a different file.
