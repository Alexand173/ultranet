# Gate 2 — window plan: sequence, prerequisites and stop conditions

**Nothing here is executed yet.** This file is the order of work for the maintenance window that has not been
approved, and the conditions under which each step may begin. It does not repeat commands: the commands live in
`INSTALL.md`, `VALIDATE.md` and `ROLLBACK.md`, and this plan says which of them comes when, what proves the step
finished, and what makes us stop.

## Where the deployment stands

| | |
|---|---|
| Artifacts | Prepared and internally consistent; `validate.mjs` passes 72/72 against the harness Caddy 2.8.4. The reviewed Games block was **re-validated under the host's own 2.6.2** — `validate` exit 0, `adapt` compiling the three body caps |
| Binary | **Built cold 2026-12-01** from `41339e9` in an isolated empty target dir (619 crates, 137 s, no compiler cache): 19 082 416 bytes, sha256 `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` — the same hash a warm rebuild produced, so the earlier value is confirmed rather than replaced. Preserved at `~/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201`. **Not installed, never transferred** |
| Host compatibility | **COMPATIBLE, measured 2026-12-01**: host glibc **2.39** against the `GLIBC_2.34` the ELF needs (213 `GLIBC_2.34` symbols exported), and `libssl.so.3`, `libcrypto.so.3`, `libz.so.1`, `libzstd.so.1` all resolve through the loader; `x86_64`. Static result only — the first `ExecStart` is still the dynamic proof |
| Production host | Identified read-only in Phase A: unit **`caddy.service`**, configuration **`/etc/caddy/Caddyfile`** (3 214 B, 108 lines, sha256 `52111a8c…`, no includes), reload `systemctl reload caddy` |
| Apex | **Serves the application, does not redirect** — measured 2026-12-01: `200`, no `location`, same upstream as the dashboard host |
| Approval | requested in `WINDOW-REQUEST.md` — **DRAFT**, operator, window and reference unassigned |
| Security posture | Owner catalog closed (Option C); verifier listing recorded as accepted residual (`SECURITY.md` §5.1) |
| Production origin | `https://api.ultranetwork.cc/api/games/*` answers **404** — no unit, nothing on 8095, no proxy route, and **0 `/api/games` matchers** in the adapted production config (Phase A row 7) |
| Service account | **Does not exist yet** — `INSTALL.md` §2 has never run. Created and verified inside the window, before the binary is installed (`TRANSFER.md` steps 1–5) |
| Phases | **A complete** (read-only); **B build complete**; B install, C, D, E, F **not started** |
| Gate 2 row | **PARTIAL / NOT EXECUTED**, and it stays PARTIAL until a host fills `WINDOW-EVIDENCE.md` |

What the local pass proves: that the artifacts are what we think they are — route order, header stripping and
preservation, body caps, that every env variable is read, that the four credential names match. What it cannot
prove, and therefore what the window is for: that this binary starts and listens as that unit, on that host,
against that ledger, behind that proxy.

## Sequence

Each step's "may begin when" is a real gate; skipping one is how a window turns into two.

| # | Step | May begin when | Finished when |
|---|---|---|---|
| 0 | Snapshot | Window approved, operator named | Services, versions and the proxy file are recorded (`INSTALL.md` §6, `ROLLBACK.md` §1.1). **The read-only half was done in Phase A on 2026-12-01**; the fresh `Caddyfile` copy is still owed, because taking it is a write |
| 0a | **Loader check** | Step 0 recorded | **Met read-only on 2026-12-01**: host `ldd --version` answers **2.39**, `GLIBC_2.34` is exported (213 symbols), and `libssl.so.3`, `libcrypto.so.3`, `libz.so.1`, `libzstd.so.1` all resolve — **COMPATIBLE** against an ELF that needs 2.34. Re-run it in the window anyway: the first `ExecStart` is what actually proves the loader accepts this binary, and a below-2.34 answer still means **build on the host** rather than installing a library |
| 1 | Account, directories, binary, proxy backup | Steps 0 and 0a recorded | The eleven steps of `TRANSFER.md` complete: account and `/opt/ultranet-games` exist and verified, staged hash matches, installed binary hashes to `3553058842…0103c1` and `cmp` agrees, Caddyfile backed up twice from the verified baseline. **The service is still not started and the proxy is still untouched** |
| 1b | Install the unit and start the service | Step 1 complete | Binary in place, unit loaded, loopback answering (`INSTALL.md` §7–§8, `VALIDATE.md` §4–§5) |
| 2 | Rollback rehearsal | Service running on loopback | A full rollback has been performed once and the origin is back to `404` (`ROLLBACK.md` §1) |
| 3 | Edge: CORS and route | Rollback rehearsed | Approved origin works, an unapproved one does not, public routes reach the service (`VALIDATE.md` §3, §6) |
| 4 | Auth, catalog and safety checks | Public routes answering | `VALIDATE.md` §7, §8, §10 pass; rate limits applied |
| 5 | Record the evidence | Everything above answered | `WINDOW-EVIDENCE.md` filled with host evidence, every row with its evidence beside it |
| 6 | Decide | Evidence recorded | Gate row updated; PASS, PARTIAL or FAIL chosen from the host's answers |

Step 2 is deliberately before step 3. A rollback rehearsed while nothing is public is a procedure; a rollback
first attempted while the route is live is an incident.

## The five areas, and what can go wrong in each

### 1. Installing the Games service

Dedicated user, directories, binary, environment, four credentials, unit, first start. The failure modes that
have already bitten elsewhere on this host, and what to do about each:

* **A loader failure is the one fault that looks like nothing.** It needs `GLIBC_2.34` at most and four sonames
  (`libssl.so.3`, `libcrypto.so.3`, `libz.so.1`, `libzstd.so.1`), and it is built on a glibc 2.43 host. Measured
  2026-12-01 the production host answers 2.39 and resolves all four, so this is expected to be a non-event — but
  if the first start ever answers `status=127`, read it as a loader mismatch (step 0a) before reading it as a
  configuration fault, and rebuild on the host rather than installing libraries.
* `serve` reads the ledger before it listens. If `/api/appchain/ledger/1` or `/3` does not answer, the service
  retries for about 30 s and then refuses to start; on a cold boot that can exhaust `StartLimitBurst=3`
  (`SECURITY.md` §6 item 5). Start the node first, wait for it, then start the service — and if it has already
  tripped, `systemctl reset-failed` rather than editing the unit in the window.
* All four credentials must exist before the first start. Two belong to features that are switched off; that
  does not make them optional (`VALIDATE.md` §2).
* `check-config` runs before `start`. If it refuses, read why instead of working around it — it is the only
  thing standing between this unit and a process that holds the wrong key.

### 2. CORS

The site and the API are on different origins, so `GAMES_CORS_ORIGINS` is part of this deployment: without the
entry the API answers `200` and the browser discards the body, which reads as a broken storefront and not as a
missing configuration. Set the **exact approved origin and nothing else**, verify the preflight and a real
browser request, and verify that an unapproved origin is refused (`VALIDATE.md` §6.1).

The value is not this window's to choose, and it no longer is: the owner decided on 2026-12-01 that
`https://dashboard.ultranetwork.cc` is canonical and the apex redirects to it permanently, so the allowlist
carries one origin. What the window must not do is treat that as done — the **redirect is not implemented**
(measured 2026-12-01: the apex answers `200` with the application), and it belongs to the dashboard site's
block, not to `/api/games/*`. Run `VALIDATE.md` §6.2 for it; until it passes, the apex is not a supported
storefront and Gate 2 keeps the storefront row partial.

### 3. Credentials and the payout wallet

Verify the four exist and that systemd — not root, not the operator's shell — can read them, without printing
secret material: names and status only. The payout wallet is **`DISABLED`** and stays at **zero balance** —
decided, not a cautious default (`WINDOW-REQUEST.md` §9.3 C). Funding it, or turning payouts on, is a separate
approval this window does not contain. With `GAMES_GRID_PAYS=false` and `GAMES_CHESS_PAYS=false` no payout is
queued, and the zero balance is a second brake (`SECURITY.md` §3). `DISABLED` blocks none of the technical
work: the address is generated, the service starts, and every non-financial check still runs.

### 4. Ledger access and AppChain dependencies

Confirm the ledger is readable before the service listens, and that the chain ids it is configured for are the
ones the ledger actually has. Two things are explicitly **not** this window's business:

* **Do not have the Records Service's owner key sign for AppChains #1 or #3.** A chain's owner must sign its
  own L1 transactions; substituting another key is not an installation step, it is a change of ownership
  (`SECURITY.md` §6 item 6).
* **Do not change chain ownership to make anchoring work.** Anchoring is off in this proposal. If it is not
  ready at the window, record the limitation and open the service without it.

### 5. Caddy, Cloudflare and the public API

The unit and the file are no longer questions: Phase A identified **`caddy.service`** and
**`/etc/caddy/Caddyfile`** (3 214 B, 108 lines, sha256 `52111a8c…`, no includes) and confirmed the host runs
**Caddy 2.6.2**. Copy that file, add the reviewed diff, `validate` and `adapt` with the host's own binary, then
`systemctl reload caddy` — validate **the installed file**, never the example in this repo. The real limits:

* **The edge rate limits are not a fill-in.** The runbook's numbers are legacy: `6 / minute` on `withdraw` and a
  `120 / minute` read group still name routes that exist, but `30 / minute` on writes names
  `/api/games/grid/answers` and `/api/games/chess/results`, **neither of which is in the current API**
  (`SECURITY.md` §6 item 8). So `/explore*`, `/events` and `/catalog*` have no verified precedent at all, and
  `CLOUDFLARE_RULES.md` has no `/api/games/*` rule. Approve values before the window or record this row as not
  verified; a limit invented in the window is a limit nobody reviewed.
* **The apex is a separate change in a separate block.** It answers `200` with the application and no
  `location`, from the origin and through Cloudflare alike, because its Caddy block proxies to the dashboard's
  own upstream. A permanent redirect belongs there, not in `/api/games/*`, and until it exists the
  single-origin allowlist is the whole of the protection — the apex must not be added to `GAMES_CORS_ORIGINS` to
  compensate. Then test the public surface: routes, authentication, CORS, error bodies, and the two
reads whose behaviour is now specific — the owner catalog (§10) and the verifier listing (§10.1, expected to
answer and not to be reported as a finding).

## Rules that do not bend in the window

1. **No PASS without host evidence.** A row filled from expectation is a wrong row (`WINDOW-EVIDENCE.md`).
2. **No funding decision smuggled into the window.** The wallet stays at zero unless approved separately.
3. **No ownership change to make a feature work.** Anchoring waits; chains are not reassigned to unblock it.
4. **No configuration written from memory.** Validate the host's file; the reviewed example is a shape.
5. **Rollback rehearsed before the route is public**, and the kill switch (`ROLLBACK.md` §3) is known to the
   operator before it is needed.

## Exit criteria

The window is complete when `WINDOW-EVIDENCE.md` carries an answer and its evidence for every row, the rollback
has been rehearsed, and the gate row has been updated from those answers. If any critical row is unanswered, the
honest outcome is **PARTIAL** with the remaining check named — not PASS with a gap, and not FAIL for a step that
was simply not reached.

## If it goes wrong

`ROLLBACK.md` in order: §1.1 record what was happening, §1.2 stop the service and keep what it owns, §1.3
restore the proxy file, §1.4 prove the origin answers `404` again. §2 closes the route and leaves the service
running; §3 is the kill switch, which needs no key. A rollback that keeps the database is not a failed window —
it is the window working.
