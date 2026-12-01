# Gate 2 — window plan: sequence, prerequisites and stop conditions

**Nothing here is executed yet.** This file is the order of work for the maintenance window that has not been
approved, and the conditions under which each step may begin. It does not repeat commands: the commands live in
`INSTALL.md`, `VALIDATE.md` and `ROLLBACK.md`, and this plan says which of them comes when, what proves the step
finished, and what makes us stop.

## Where the deployment stands

| | |
|---|---|
| Artifacts | Prepared and internally consistent; `validate.mjs` passes 72/72 against Caddy 2.8.4 |
| Approval | requested in `WINDOW-REQUEST.md` — **DRAFT**, operator, window and reference unassigned |
| Security posture | Owner catalog closed (Option C); verifier listing recorded as accepted residual (`SECURITY.md` §5.1) |
| Production origin | `https://api.ultranetwork.cc/api/games/*` answers **404** — no unit, nothing on 8095, no proxy route |
| Gate 2 row | **PARTIAL**, and it stays PARTIAL until a host fills `WINDOW-EVIDENCE.md` |

What the local pass proves: that the artifacts are what we think they are — route order, header stripping and
preservation, body caps, that every env variable is read, that the four credential names match. What it cannot
prove, and therefore what the window is for: that this binary starts and listens as that unit, on that host,
against that ledger, behind that proxy.

## Sequence

Each step's "may begin when" is a real gate; skipping one is how a window turns into two.

| # | Step | May begin when | Finished when |
|---|---|---|---|
| 0 | Snapshot | Window approved, operator named | Services, versions and the proxy file are recorded (`INSTALL.md` §6, `ROLLBACK.md` §1.1) |
| 1 | Install the service | Step 0 recorded | Binary in place, unit loaded, loopback answering (`INSTALL.md` §1–§8, `VALIDATE.md` §4–§5) |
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

Determine the production Caddy unit and the real config path on the host — they are not in this repository, and
assuming `caddy.service` or `/etc/caddy/Caddyfile` is how a fragment lands in the wrong place
(`SECURITY.md` §6 item 7). Validate **the installed file**, not the example from this repo, then add the games
routes as the reviewed diff. The edge rate limits are policy, not code, and the values for these three groups
have not been chosen: `CLOUDFLARE_RULES.md` has no `/api/games/*` rule, and the runbook's suggestions cover an
older surface (`SECURITY.md` §6 item 8). Decide them before the window; a limit set during the window is a limit
nobody reviewed. Then test the public surface: routes, authentication, CORS, error bodies, and the two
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
