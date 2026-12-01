# Maintenance window request — Games service, production

**Status: DRAFT — awaiting approval.** Nothing in this request has been executed. The window may not begin
until the decision block in §10 is filled and the preconditions in §3 hold.

| | |
|---|---|
| Environment | Production |
| Service | `ultranet-games` |
| API host | `api.ultranetwork.cc` |
| Canonical storefront | `https://dashboard.ultranetwork.cc` — **decided 2026-12-01** |
| Apex | `https://ultranetwork.cc` → permanent redirect to the canonical storefront — **decided, not implemented** |
| Approval | **PENDING** — operator, window and reference not provided (§10) |
| Final production decision | PENDING |

## 1. Purpose

Request an approved production maintenance window to install and validate the UltraNet Games service and
expose its API through the production reverse proxy.

The repository implementation and deployment preparation are complete. Production installation and public
activation have not occurred.

## 2. Scope

1. Pre-deployment snapshot and verification.
2. Installation of the Games binary and systemd unit.
3. Configuration and credential availability checks.
4. Ledger connectivity and service startup.
5. Loopback API validation.
6. Rollback rehearsal before public exposure.
7. Production Caddy configuration and Games API routing.
8. Canonical storefront CORS validation.
9. Cloudflare rate-limit configuration — **only once the values are approved** (§8, and the note in the
   review at the end of this document).
10. Public endpoint and authentication validation.
11. Completion of `WINDOW-EVIDENCE.md`.
12. Final Gate 2 decision.

## 3. Preconditions

The window must not begin until each of these holds. Status is the reviewer's, as of 2026-12-01.

| Precondition | Status |
|---|---|
| Operator and maintenance window approved | **open** — §9.1 A |
| Production host and actual Caddy unit/configuration paths identified | **met 2026-12-01** — §9.2 B, collected read-only in Phase A: `caddy.service`, `/etc/caddy/Caddyfile`, sha256 `52111a8c…`, no includes |
| Production binary and checksum verified | **half-met 2026-12-01** — §9.5 E; the artifact is built and checksummed on the build host (`WINDOW-EVIDENCE.md`, Phase B), the host read-back has not happened |
| All four credentials available through the documented systemd mechanism | **open** — mechanism verified from the unit; the files are host-side, and this is satisfied inside Phase B rather than before it |
| Dedicated service account and `/opt/ultranet-games` verified | **open** — neither exists yet; both are created and verified inside the window by `TRANSFER.md` steps 1–5, **before** the binary is installed, because `install -o ultranet-games` has no owner to write as until then |
| Payout wallet configuration has an explicit owner decision | **met** — `PAYOUT WALLET STATUS: DISABLED` (§9.3 C): unfunded, payouts off |
| Canonical storefront origin confirmed as `https://dashboard.ultranetwork.cc` | **confirmed 2026-12-01** |
| Apex redirect: approved implementation and verification procedure | **procedure ready** (`VALIDATE.md` §6.2); **implementation absent** — measured 2026-12-01, the apex answers `200` with the application and no `location` header |
| Cloudflare rate-limit values and scope approved | **open** — §9.4 D; no `/api/games/*` rule exists, and the runbook's suggestions cover an older surface than these three groups (`SECURITY.md` §6 item 8) |
| Ledger availability and startup prerequisites understood | **yes** — `VALIDATE.md` §4, `SECURITY.md` §6 item 5 |
| Rollback access and instructions available | **yes** — `ROLLBACK.md` §1.1–§1.4, rehearsed in Phase D |

Eleven preconditions: **five met** (canonical origin, payout wallet, ledger, rollback, Caddy unit and
configuration identified), **two half-met** (the apex redirect has a check and no implementation; the binary is
built and checksummed but has never been on the host), **four open** (operator and window, credential
availability, service account and install directory, Cloudflare limits).

§9 sets out each precondition that needed an owner or a host: B is now satisfied by Phase A's read-only facts, C
is **decided** (`DISABLED`), and A, D and E remain — E's build half is done, and what is missing there is the
host read-back. The third open item, credential availability, is not in §9 because it is satisfied inside Phase B
rather than before the window.

No production secret may be printed or copied into this request.

## 4. Execution sequence

### Phase A — Pre-deployment snapshot

Record host, time, operator and approved window. Record current service versions and states, the actual Caddy
configuration path and active unit (§9.2 B lists the exact read-only facts), and current public API responses.
Preserve the existing configuration for rollback.

### Phase B — Install Games service

**The account and directories come first, and they are the part that has bitten a draft of this procedure.**
`TRANSFER.md` is the ordered runbook: check whether `ultranet-games` and `/opt/ultranet-games` exist, create them,
verify ownership and mode, transfer to a staging path, verify the staged SHA-256, install `root:root 0755`, then
read the installed hash back and `cmp` it against the staged copy — and back up `/etc/caddy/Caddyfile` only after
confirming it still hashes to the Phase A baseline. It stops there.

What remains, in this order: install the unit, install the approved environment configuration, verify all four
credentials without displaying their contents, start the service, confirm loopback binding on the configured
port, and confirm ledger access before public exposure.

### Phase C — Local service validation

Start the service. Verify systemd status and startup logs, and the loopback `/api/games/status`,
`/api/games/explore`. Check owner catalog authentication: anonymous requests receive `401`, the owner can read
their own catalog, a non-owner receives the restricted response, and a ledger failure is reported as
`503 chain_unavailable` rather than as an empty catalog.

### Phase D — Rollback rehearsal

**Before exposing public routes.** Follow `ROLLBACK.md`, revert the service and the proxy to the previous
state, confirm the public Games endpoints return their previous `404`, and record the actual result. Restore
the prepared deployment state only after the rollback has been verified.

If the rollback fails, stop the window. Do not proceed to public exposure.

### Phase E — Public routing and edge configuration

Apply the approved Games route to the actual production Caddy configuration, validate it, and reload using the
approved procedure. Configure only the Cloudflare rate-limit rules that were approved before the window (§8).
Verify that the canonical dashboard origin is accepted and that unapproved origins are rejected, and verify the
apex-to-dashboard permanent redirect (`VALIDATE.md` §6.2). No wildcard CORS, under any circumstance.

### Phase F — Production validation

Execute the applicable checks in `VALIDATE.md`: service and loopback health, public API routing, CORS
preflight and browser behaviour, anonymous/owner/non-owner catalog behaviour, public explore behaviour, error
handling, rate limiting, logs and secret exposure, rollback readiness. Record every actual result and its
supporting evidence in `WINDOW-EVIDENCE.md`.

## 5. Rollback triggers

Stop and roll back if: the service cannot read the ledger; required credentials are unavailable; the service
enters a restart loop; Caddy validation fails; public routes reach the wrong upstream; CORS allows an
unapproved origin; authentication behaviour differs from the documented contract; rate limits cannot be
verified; sensitive information appears in logs; or any critical validation fails.

## 6. Approval boundaries

This request does not authorize: AppChain ownership changes; Records-owner signing for another AppChain; wallet
funding or money movement; reward-payout activation; entry-payment activation; changes to token economics; or
unapproved Cloudflare or Caddy changes outside the window. Wallet funding requires a separate explicit
decision (§9.3 C), and none is being sought.

It also preserves, and does not reopen, the decisions already recorded in this package:

* `GAMES_OPERATOR_TOKEN` stays **unset**, so the operator routes remain fail-closed (`SECURITY.md` §5.2);
* anchoring stays off — `GAMES_RECORDS_URL` unset, chains #1 and #3 are not reassigned (`SECURITY.md` §6);
* `GET /api/games/verifiers/{game_id}` stays an **accepted residual risk**, unmodified (`SECURITY.md` §5.1);
* Option C owner-catalog authorization stays exactly as implemented;
* the CORS allowlist stays **single-origin** — `https://dashboard.ultranetwork.cc` only. The apex is never
  added to it, whatever the redirect does or fails to do (`VALIDATE.md` §6.2).

## 7. Completion criteria

Gate 2 may be marked PASS only after: the service is installed and stable; production routing is verified;
CORS and authentication validations pass; the required edge controls are verified; the rollback rehearsal
succeeded; `WINDOW-EVIDENCE.md` contains actual host results; and no critical blocker remains.

**Not PASS while any precondition in §3 is open**, however successful the parts that did run.

## 8. Cloudflare rate-limit proposal

This is a **proposal with no numbers in it**. Nothing here is configured, and nothing here is approved. The
numbers are the owner's to set, because a limit chosen while writing a document is a limit nobody reviewed.

### 8.1 What is being limited, and what must not be

| API path | Purpose | Proposed policy |
|---|---|---|
| `GET /api/games/explore*` | Public game discovery and catalog browsing | Rate limit public reads |
| `POST /api/games/events` | Game event submission | Separate, stricter write limit |
| `POST /api/games/catalog*` | Catalog-related write operations | Separate write limit; preserve authentication and owner authorization |

Rate limits are an **addition at the edge**. They never replace, relax or compensate for the service's own
controls: the 32 KiB shared / 48 KiB events / 2 MiB verifier body caps, the per-player, per-day, per-owner and
registration limits inside the service, session authentication, and Option C's ledger-owner authorization all
stay exactly as they are. A limit that causes any check to be skipped is a defect, not a configuration.

Two facts about the service shape these rules and must not be discovered during the window:

* **The service already answers `429`** for its own limits, with a machine-readable code in the body
  (`player_daily_limit`, `owner_game_limit`, `registration_limit`, `game_daily_limit`, `payout_daily_cap`,
  `auth_rate_limited`, `CatalogFull`). An edge `429` is a *different* answer: it never reaches the service, so
  there is no journal line for it, and its body is Cloudflare's. Verification must tell the two apart by body
  and by the service's absence from the journal — not by the status code, which they share.
* **`POST /api/games/events` is called by game clients, not pages.** A managed challenge is a page a browser
  solves; a game SDK and the CLI cannot solve one, so a challenge there would look like an outage to every
  non-browser caller. That is why the action is a per-group decision and not one global choice.

### 8.2 The four states, and why the distinction matters

| State | Meaning |
|---|---|
| **Proposed** | written in this document, awaiting owner approval. Cannot be counted as a control |
| **Approved** | the owner has named the numbers, period, key and action. Not yet configured |
| **Configured** | present in the Cloudflare zone, with a recorded rule identifier. Not yet verified |
| **Verified** | tested against production, positive and negative, evidence in `WINDOW-EVIDENCE.md` |

Gate 2's rate-limiting evidence stays **PARTIAL** unless the row reaches *Verified*. Proposed, approved and
configured are all honest intermediate states; only verified is evidence.

### 8.3 The proposal, field by field

Each value below is `NOT PROVIDED` on purpose. Fill the approved ones; leave the rest visible.

**Group 1 — `GET /api/games/explore*` (public reads)**

| Field | Value |
|---|---|
| Requests allowed per period | `NOT PROVIDED — owner` |
| Period / window duration | `NOT PROVIDED — owner` |
| Counting characteristic | `PENDING` — see 8.4 before choosing |
| Action when exceeded | `PENDING` — challenge or block, see 8.4 |
| Response status and expected behaviour | `PENDING` — an edge `429` with a Cloudflare body, no journal line in the service |
| Approved exemptions / trusted traffic | `NOT PROVIDED` |
| Cloudflare rule identifier | `NOT PROVIDED — set only when configured` |
| Verification procedure and evidence location | `VALIDATE.md` §11 + `WINDOW-EVIDENCE.md` row "Rate limiting"; positive under-limit run, negative over-limit run |

**Group 2 — `POST /api/games/events` (game event submission)**

| Field | Value |
|---|---|
| Requests allowed per period | `NOT PROVIDED — owner` |
| Period / window duration | `NOT PROVIDED — owner` |
| Counting characteristic | `PENDING` — see 8.4 |
| Action when exceeded | `PENDING` — a challenge is unusable for a game client (8.1) |
| Response status and expected behaviour | `PENDING` |
| Approved exemptions / trusted traffic | `NOT PROVIDED` |
| Cloudflare rule identifier | `NOT PROVIDED` |
| Verification procedure and evidence location | `WINDOW-EVIDENCE.md` row "Rate limiting"; the negative test must show the submission refused at the edge and absent from the service journal |

**Group 3 — `POST /api/games/catalog*` (catalog writes)**

| Field | Value |
|---|---|
| Requests allowed per period | `NOT PROVIDED — owner` |
| Period / window duration | `NOT PROVIDED — owner` |
| Counting characteristic | `PENDING` — see 8.4; a rate limit must never become the thing that distinguishes owners |
| Action when exceeded | `PENDING` |
| Response status and expected behaviour | `PENDING` — and authentication must answer `401` before any limit is reached, in every test |
| Approved exemptions / trusted traffic | `NOT PROVIDED` |
| Cloudflare rule identifier | `NOT PROVIDED` |
| Verification procedure and evidence location | `VALIDATE.md` §7 and §10 with the rule configured: anonymous `401`, owner `200`, stranger `404` must all still be observable |

### 8.4 Two choices that are not numbers, and must be decided on purpose

**Counting characteristic.** Cloudflare counts what it can see. Behind this origin, a browser and a game client
both arrive from an IP; the wallet session travels in `X-Wallet-Session`, but counting on a credential is a
different proposition from counting on a client and needs an explicit decision plus confirmation that the
zone's plan supports the chosen characteristic at all. Per-IP counting is the default candidate and is coarse:
shared NAT, mobile carriers and campus networks will hit a per-IP limit before the individuals behind it do.
Register it as `PENDING` rather than assuming either answer.

**Action.** A *managed challenge* is appropriate only where the caller is a browser — the storefront reading
`/explore`. A *block* (edge `429`/`403`) is the honest action for machine callers, because a challenge they
cannot solve is indistinguishable from an outage. Do not set one global action for all three groups.

### 8.5 What completion of this item requires

1. Approved numeric thresholds and periods, per group.
2. Approved counting keys and actions, per group.
3. Rules configured in the correct Cloudflare zone — named, with the zone recorded.
4. Rule identifiers recorded here and in `WINDOW-EVIDENCE.md`.
5. Positive and negative tests: under the limit the request succeeds; over it the configured action happens,
   and the service behaves as documented either way.
6. Evidence captured, with the test time and the rule identifier it exercised.

**Nothing in this section authorizes a Cloudflare change.** Configuring these rules is Phase E work under an
approved window, and only for the values the owner has already approved.

## 9. The preconditions that needed an owner or a host

Each of these is either a named owner's decision or a host fact that could not be read from this repository.
Two of the five are now satisfied by evidence — B by Phase A's read-only inspection, C by a decision — and A, D
and E are still open.

| # | Item | Owner | Required evidence | Completion criteria | Current |
|---|---|---|---|---|---|
| A | Operator, window, reference | change manager + approving manager | a named operator and a dated authorization | a written approval naming operator, start and end (UTC), and a change reference | **open** |
| B | Caddy unit and configuration | infrastructure / proxy owner | read-only host facts (§9.2) | the actual configuration file to be changed is identified, checksummed, and its site block shown | **met — Phase A, 2026-12-01** |
| C | Payout wallet | treasury / owner | a written decision and, if funded, a separate approval | the decision is recorded as `DISABLED`; funding would need a separate approval and none is requested here | **decided — `DISABLED`** |
| D | Cloudflare limits | security / network owner | approved values; configured rules; tests | §8.5 items 1–6 | **open** |
| E | Binary checksum | release builder | a build record and a host read-back | the approved artifact's SHA-256 equals the installed binary's | **open — build record done 2026-12-01, host read-back pending** |

### 9.1 A — operator, window and reference

**What is missing, exactly:** a named operator, a dated window with a start and an end in UTC, and a change
reference. Nothing in this repository supplies any of the three. The only maintenance window recorded anywhere
is the 2026-11-15 chain reset (`docs/runbooks/chain-reset-2026-11-15.md`, 02:00–03:00 UTC), which is a
different operation and must not be reused here; the "operator identity" preserved in that runbook's
attestation is a validator address, not a person. **No approval for this window exists**, so this document does
not describe one as approved.

| Field | Value |
|---|---|
| Named operator | `NOT PROVIDED` |
| Approved maintenance date | `NOT PROVIDED` |
| Start time (UTC) | `NOT PROVIDED` |
| End time (UTC) | `NOT PROVIDED` |
| Timezone | UTC |
| Change / ticket / reference ID | `NOT PROVIDED` |
| Explicit approval status | `PENDING` |

### 9.2 B — the read-only facts to collect in Phase A

Repository examples are **not** proof of the host configuration. `deploy/caddy/api.ultranetwork.cc.games.example`
is a reviewed shape, and the production unit name and config path are explicitly not in this repository
(`SECURITY.md` §6 item 7). Collect, read-only, before changing anything:

| Fact | How (read-only) | Recorded |
|---|---|---|
| Actual systemd unit name and status | `systemctl list-units --type=service \| grep -i caddy`, `systemctl status <unit> --no-pager` | **`caddy.service`**, `loaded active running`; `caddy-staging` is `not-found`; fragment `/usr/lib/systemd/system/caddy.service` |
| `ExecStart` and the configuration path it names | `systemctl show <unit> -p ExecStart -p FragmentPath` | `/usr/bin/caddy run --environ --config /etc/caddy/Caddyfile`; reload `/usr/bin/caddy reload --config /etc/caddy/Caddyfile --force` |
| Included / imported Caddy files | read the file named above; list every `import` and any `include` | **none.** One snippet `(cloudflare-trusted-proxy)` defined at line 5 and imported three times inside the api and faucet handlers |
| Active configuration and the relevant site block | `caddy adapt --config <path> --adapter caddyfile` (reads, does not apply — `VALIDATE.md` §3.3) | adapt exit 0; `api.ultranetwork.cc` → `127.0.0.1:8081`, `www.ultranetwork.cc, ultranetwork.cc` → `127.0.0.1:3000`, `dashboard.ultranetwork.cc` → `127.0.0.1:3000`, `faucet.ultranetwork.cc` → `127.0.0.1:8090`; **zero `/api/games` matchers** |
| Current configuration checksum | `sha256sum <path>` | `/etc/caddy/Caddyfile`, 3214 bytes, 108 lines, sha256 **`52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`** |
| Existing apex and dashboard host behaviour | `curl -sI https://ultranetwork.cc/ \| head -1`, same for the dashboard host (`VALIDATE.md` §6.2) | measured 2026-12-01: apex `200`, no `location` |

Completion requires host evidence naming the file that will be changed. **Collected 2026-12-01 (Phase A,
`WINDOW-EVIDENCE.md` rows 1–10)**: the file to change is **`/etc/caddy/Caddyfile`**, and the host runs **Caddy
2.6.2**, not the 2.8.4 the harness used. The reviewed Games block was piped through the host's own binary —
`validate` exit 0 and `adapt` compiling the three body caps — so the file can be validated before it is edited.
**Do not edit or reload Caddy in this phase**, and do not treat the example in this repository as the file you are
about to change.

### 9.3 C — the payout wallet: DISABLED

**PAYOUT WALLET STATUS: DISABLED** — decided, and recorded with the same wording in §10.

* The payout wallet remains **unfunded**; no balance is to be sent to it.
* **No funding and no transfer is authorized**, by this request or by this decision.
* Game reward payouts remain **disabled**.
* Entry payments and reward activation remain **disabled**.
* `GAMES_GRID_PAYS=false` and `GAMES_CHESS_PAYS=false` stay unchanged.
* Re-enabling the wallet, funding it, or activating payouts requires a **separate explicit approval**, which
  this request does not contain and does not ask for.

**What `DISABLED` does not do:** it does not prevent installation, service startup, ledger reads, loopback or
public API validation, CORS checks, authentication checks, or the rollback rehearsal. The wallet's *address* is
required for the service to start — `GAMES_PAYOUT_ADDRESS` must match the key (`INSTALL.md` §5.1) — and an
address is generated at install. A *balance* is required for none of it, and none is authorized.

| Field | Value |
|---|---|
| Payout wallet status | **`DISABLED`** |
| Wallet address | `NOT PROVIDED` — generated at install into `GAMES_PAYOUT_ADDRESS`; deliberately not copied here |
| Balance | zero — no funding authorized |
| Funding approval reference | `NOT PROVIDED` — none exists, and none is requested |
| Funding transaction evidence | `NOT PROVIDED` — nothing was executed |

`GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false` (`SECURITY.md` §3).

### 9.4 D — Cloudflare limits

The path-specific proposal in §8 requires owner approval before any rule can be configured. Completion requires
approved numeric thresholds and periods, approved counting keys and actions, rules configured in the correct
zone, rule identifiers recorded, positive and negative tests, and evidence captured (§8.5). **No Cloudflare
changes are authorized by this task.**

The runbook already suggests limits (`docs/runbooks/games-service.md` §3), and they are a starting point for part
of this and no point at all for the rest: `POST /api/games/withdraw` at `6 / minute` and a read group at
`120 / minute` cover routes that still exist, while the `30 / minute` write suggestion names
`/api/games/grid/answers` and `/api/games/chess/results` — neither of which is in the current API. So the owner
is choosing values for `/explore*`, `/events` and `/catalog*` with one orphaned precedent, not filling in a
blank form.

### 9.5 E — binary checksum

The build record now exists; what is still missing is the **host** half of this precondition. The build is roughly
an hour when cold and the C++ phase logs nothing (`INSTALL.md` §1), which is why it was run as a scheduled step
before the window rather than inside it.

| Field | Value |
|---|---|
| Build identifier / commit | `45094dc0ed85b7b6e8e012e203e7fc640fec4871` — branch `feat/games-marketplace`, working tree clean at build start |
| Artifact filename and path | `target/release/ultranet-games` → `/home/valerian/UltraNet_Linux/target/release/ultranet-games`; **19 082 416 bytes**, built `2026-12-01T18:27:14Z` |
| SHA-256 | **`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`** — `sha256sum` at build time, read twice |
| Build environment | build host `DESKTOP-8261KCF` (WSL2, Ubuntu 26.04, x86-64, 24 vCPU); `cargo 1.97.0` / `rustc 1.97.0` pinned by `rust-toolchain.toml`; `cargo build --release --locked --bin ultranet-games`, exit 0, `Cargo.lock` unchanged |
| Host-installed binary path | `/opt/ultranet-games/ultranet-games` — repo-known (`INSTALL.md` §3) |
| Host-observed SHA-256 | `NOT PROVIDED` |
| Match result and evidence | `PENDING` |

Completion requires a checksum match between the approved artifact and the installed binary, recorded from the
host. No checksum may be written from expectation.

## 10. Owner decision block

Nothing here may be inferred from an empty field. Each line is `PENDING` until an owner writes it down.

| Decision | Value |
|---|---|
| Approved operator | `NOT PROVIDED` |
| Maintenance window (start / end, UTC) | `NOT PROVIDED` |
| Change reference | `NOT PROVIDED` |
| Payout wallet decision | **`PAYOUT WALLET STATUS: DISABLED`** — unfunded, payouts off, no transfer authorized |
| Wallet address and amount (if funded) | `NOT APPLICABLE` — no funding is authorized; the address is generated at install |
| Cloudflare limits approved | `PENDING` — §8 awaits values, keys and actions |
| Requested decision on this request | `PENDING` — **APPROVE / REJECT / REQUEST CHANGES** |
| Final production decision | PENDING |

**Still missing from this block, and needed before the window can be granted:** a named operator, the window's
start and end in UTC, and a change reference (§9.1 A). Everything else here is either decided — the wallet is
`DISABLED` — or waiting on an approval that is not this one (the Cloudflare values, §8).

## 11. Operator request template — fill it in, do not infer it

**An unfilled field is not an approval.** A blank line here means "no answer yet", never "agreed". Nor is a chat
message, a verbal go-ahead, an approval of a different document, or the existence of this package. Nothing on the
production host may be touched while any field below reads `NOT PROVIDED` — no SSH, no `scp`, no `useradd`, no
`install`, no backup, no service action, no Caddy change.

### 11.1 The approval itself

| Field | Value |
|---|---|
| Change / ticket reference | `NOT PROVIDED` |
| Named operator (the person who will run the commands) | `NOT PROVIDED` |
| Approving owner (the person authorizing the change) | `NOT PROVIDED` |
| Maintenance window start (UTC, `YYYY-MM-DDThh:mm:ssZ`) | `NOT PROVIDED` |
| Maintenance window end (UTC, `YYYY-MM-DDThh:mm:ssZ`) | `NOT PROVIDED` |
| Window explicitly approved — `YES` / `NO` | `NOT PROVIDED` |
| Approval recorded where (ticket, mail, signed note) | `NOT PROVIDED` |

Only a `YES` in the sixth row, with the other six filled and the window current, permits §11.2 to run.

### 11.2 What the window will act on

| Field | Value |
|---|---|
| Production host | `ubuntu-4gb-nbg1-2`, reached as `production-faucet` |
| Target service / unit | `ultranet-games` — **not installed yet** |
| Artifact on the build host | `/home/valerian/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201` |
| Source revision of the artifact | `41339e9` (cold build; `WINDOW-EVIDENCE.md`, Phase B) |
| Expected SHA-256 | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` |
| Artifact size | 19 082 416 bytes, x86-64 ELF, needs `GLIBC_2.34` (host has 2.39 — COMPATIBLE) |
| Service account | `ultranet-games` — **does not exist yet**; created and verified in `TRANSFER.md` steps 1–2, and `id` recorded |
| Install directory | `/opt/ultranet-games` — **existence and ownership not yet verified on the host** (`TRANSFER.md` step 3) |
| Caddyfile | `/etc/caddy/Caddyfile`; **baseline hash `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`** (Phase A, 2026-12-01) |
| Canonical rollback backup | `/root/gate2-backup/Caddyfile.<stamp>` — created in the window, **the authoritative rollback source** |
| Secondary operational copy | `/etc/caddy/Caddyfile.pre-<stamp>` — **not** an equal authority; never restored from, never a fallback |

Two rows are deliberately marked *not yet verified*: they are host facts, and filling them from expectation is the
mistake this template exists to prevent.

### 11.3 Verification to be recorded before the window continues

| Check | Command that produces it | Result |
|---|---|---|
| Staged copy matches the artifact | `sha256sum /tmp/ultranet-games-41339e9-cold-20261201` on the host | `NOT PROVIDED` |
| Installed binary matches the staged copy | `sudo sha256sum /opt/ultranet-games/ultranet-games`, then `sudo cmp -s` against the staged file | `NOT PROVIDED` |
| Caddyfile still at the baseline | `sha256sum /etc/caddy/Caddyfile` before any backup | `NOT PROVIDED` |
| Canonical backup verified | `cmp` vs source, `sha256sum` vs baseline, `stat` owner/group/mode | `NOT PROVIDED` |
| Secondary copy verified | the same three, plus `cmp` against the canonical copy | `NOT PROVIDED` |

A mismatch in any row stops the window. It is not a prompt to install the file that is already there.

### 11.4 What this approval covers

| In scope, once §11.1 is `YES` | Order |
|---|---|
| Check, create and verify the service account and `/opt/ultranet-games` | `TRANSFER.md` 1–5 |
| Transfer the binary to `/tmp` and verify the staged hash | `TRANSFER.md` 6–7 |
| Install `root:root 0755` and verify the installed hash and bytes | `TRANSFER.md` 8–9 |
| Create and verify the canonical and secondary Caddyfile backups | `TRANSFER.md` 10–11 |
| Record the results in `WINDOW-EVIDENCE.md` | `TRANSFER.md` 12 |

### 11.5 What this approval does **not** authorize, under any circumstance

Approving the transfer, the installation, or the backups **does not** authorize any of the following. Each needs
its own explicit approval, recorded separately, and none is implied by this one:

* starting, stopping or restarting `ultranet-games`, or loading/enabling the unit;
* editing `/etc/caddy/Caddyfile` in any way;
* `caddy validate`, `caddy adapt`, `systemctl reload caddy`, or any Caddy restart;
* any Cloudflare rule, rate limit or DNS change;
* payments, payouts, wallet funding, entry payments, or any ledger or database operation;
* credential creation, `systemd-creds encrypt`, or `shred` of any plaintext key;
* exposing any public route.

`GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false`, `GAMES_OPERATOR_TOKEN` stays unset, and the payout wallet
stays `DISABLED` and unfunded (§9.3 C).

### 11.6 Before the window: rollback readiness

| Check | State |
|---|---|
| Canonical backup path understood and writable (`/root/gate2-backup`, `0700`) | `NOT PROVIDED` — created in the window itself |
| `ROLLBACK.md` §1.3 procedure read by the operator | `NOT PROVIDED` |
| Rule understood: a missing or mismatched canonical backup stops the rollback for operator review; the secondary copy is never a silent fallback | `NOT PROVIDED` |
| Known rollback target state: `/api/games/*` answers `404`, and every other origin behaves as before | `ROLLBACK.md` §1.4 |
| Database, credentials and journals preserved through any rollback | `ROLLBACK.md`, opening section |

### 11.7 Stop conditions, escalation and sign-off

| Field | Value |
|---|---|
| Stop conditions | Every STOP in `TRANSFER.md` (§0 gates, steps 2, 5, 7, 9, 10), plus: hash mismatch anywhere, an unexpected owner/mode on an existing directory, a Caddyfile that is not at the baseline, an account that exists when it should not, or any request to proceed past a failed check |
| Escalation contact (who is woken, and how) | `NOT PROVIDED` — **a name and a reachable channel are required before the window opens** |
| Operator declaration | `NOT PROVIDED` — "I ran these steps in this window and recorded the results as written" |
| Operator signature / name | `NOT PROVIDED` |
| Sign-off timestamp (UTC) | `NOT PROVIDED` |

Nothing in §11 is filled by this document. It is a form, not a decision.

## Repository review of this request (2026-12-01)

Five corrections to the draft as received. Each is a contradiction between two sentences of the same document,
or between the document and what the repository can show.

1. **Cloudflare: scope item 9 vs precondition and completion criteria.** Item 9 read "once separately
   approved", which suggested the window might proceed without it, while §3 requires the values approved
   before the window and §7 requires the edge controls verified before PASS. Resolved towards the stricter
   reading: values are approved before the window, or the window runs with the rate-limiting row recorded as
   not verified and Gate 2 stays PARTIAL. Neither a limit invented in the window nor a silent omission is
   acceptable.
2. **The apex redirect is a precondition the package cannot satisfy.** The verification procedure exists
   (`VALIDATE.md` §6.2); the implementation does not, and it is not in this repository: the apex is served by
   the dashboard site's block, not by `/api/games/*`. Until it redirects, the canonical-only allowlist is
   correct but the apex is not a supported storefront. It must not be "fixed" by adding the apex to
   `GAMES_CORS_ORIGINS`.
3. **Approval boundaries did not name the decisions they must preserve.** §6 now lists them: operator token
   unset, anchoring off, verifier listing accepted, Option C in place, single-origin allowlist.
4. **The rate-limit proposal carries no numbers, deliberately.** Writing plausible thresholds into a request
   is how an unreviewed number becomes a control. §8 names the fields and the two choices that are not
   numbers — counting characteristic and action — because those decide whether the limit protects anything or
   just breaks game clients.
5. **The counts were recounted when the wallet decision landed.** The window now has four met preconditions
   (canonical origin, wallet, ledger, rollback), one half-met (the apex redirect) and five open. §9 documents
   the five that needed an owner or a host: C is decided, four remain. Credential availability is the fifth
   open item and is satisfied inside Phase B, not before it. The §3 table and this section count the same ten
   items. **Superseded on 2026-12-01 by measurement and by one item this review missed:** §3 now counts eleven
   — B is met by Phase A, E is half-met by the cold build, and the dedicated service account together with
   `/opt/ultranet-games` is an open item of its own, because the binary cannot be installed as a user that does
   not exist yet (`TRANSFER.md`).

Requested decision: **APPROVE / REJECT / REQUEST CHANGES**
