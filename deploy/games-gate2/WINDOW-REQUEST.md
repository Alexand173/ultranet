# Maintenance window request — Games service, production

**Status: DRAFT — awaiting approval.** Nothing in this request has been executed. The window may not begin
until the fields at the bottom are filled and the preconditions in §3 hold.

| | |
|---|---|
| Environment | Production |
| Service | `ultranet-games` |
| API host | `api.ultranetwork.cc` |
| Canonical storefront | `https://dashboard.ultranetwork.cc` — **decided 2026-12-01** |
| Apex | `https://ultranetwork.cc` → permanent redirect to the canonical storefront — **decided, not implemented** |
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
9. Cloudflare rate-limit configuration — **only once the values are approved** (§3 and the note below).
10. Public endpoint and authentication validation.
11. Completion of `WINDOW-EVIDENCE.md`.
12. Final Gate 2 decision.

## 3. Preconditions

The window must not begin until each of these holds. Status is the reviewer's, as of 2026-12-01.

| Precondition | Status |
|---|---|
| Operator and maintenance window approved | **open** — the fields at the bottom are empty |
| Production host and actual Caddy unit/configuration paths identified | **open** — neither is in the repository (`SECURITY.md` §6 item 7) |
| Production binary and checksum verified | **open** — produced at build time, `INSTALL.md` §1 |
| All four credentials available through the documented systemd mechanism | **open** — mechanism verified from the unit; the files are host-side |
| Payout wallet configuration has an explicit owner decision | **open** — zero balance is the proposal, not a decision (`SECURITY.md` §3) |
| Canonical storefront origin confirmed as `https://dashboard.ultranetwork.cc` | **confirmed 2026-12-01** |
| Apex redirect: approved implementation and verification procedure | **procedure ready** (`VALIDATE.md` §6.2); **implementation absent** — measured 2026-12-01, the apex answers `200` with the application and no `location` header |
| Cloudflare rate-limit values and scope approved | **open** — no `/api/games/*` rule exists and no values are written down (`SECURITY.md` §6 item 8) |
| Ledger availability and startup prerequisites understood | **yes** — `VALIDATE.md` §4, `SECURITY.md` §6 item 5 |
| Rollback access and instructions available | **yes** — `ROLLBACK.md` §1.1–§1.4, rehearsed in Phase D |

No production secret may be printed or copied into this request.

## 4. Execution sequence

### Phase A — Pre-deployment snapshot

Record host, time, operator and approved window. Record current service versions and states, the actual Caddy
configuration path and active unit, and current public API responses. Preserve the existing configuration for
rollback.

### Phase B — Install Games service

Install the verified binary and the dedicated systemd unit. Verify service user, permissions and state
directory. Install the approved environment configuration. Verify all four credentials without displaying
their contents. Confirm loopback binding on the configured port. Confirm ledger access before public exposure.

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
approved procedure. Configure only the Cloudflare rate-limit rules that were approved before the window.
Verify that the canonical dashboard origin is accepted and that unapproved origins are rejected, and verify
the apex-to-dashboard permanent redirect (`VALIDATE.md` §6.2). No wildcard CORS, under any circumstance.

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
decision.

It also preserves, and does not reopen, the decisions already recorded in this package:

* `GAMES_OPERATOR_TOKEN` stays **unset**, so the operator routes remain fail-closed (`SECURITY.md` §5.2);
* anchoring stays off — `GAMES_RECORDS_URL` unset, chains #1 and #3 are not reassigned (`SECURITY.md` §6);
* `GET /api/games/verifiers/{game_id}` stays an **accepted residual risk**, unmodified (`SECURITY.md` §5.1);
* Option C owner-catalog authorization stays exactly as implemented.

## 7. Completion criteria

Gate 2 may be marked PASS only after: the service is installed and stable; production routing is verified;
CORS and authentication validations pass; the required edge controls are verified; the rollback rehearsal
succeeded; `WINDOW-EVIDENCE.md` contains actual host results; and no critical blocker remains.

**Not PASS while any precondition in §3 is open**, however successful the parts that did run.

## Repository review of this request (2026-12-01)

Three corrections to the draft as received. Each is a contradiction between two sentences of the same
document, or between the document and what the repository can show.

1. **Cloudflare: scope item 9 vs precondition and completion criteria.** Item 9 reads "once separately
   approved", which suggests the window may proceed without it, while §3 requires the values approved before
   the window and §7 requires the edge controls verified before PASS. Resolved here in favour of the
   stricter reading: values are approved before the window, or the window runs with the rate-limiting row
   recorded as not verified and Gate 2 stays PARTIAL. Neither a limit invented in the window nor a silent
   omission is acceptable.
2. **The apex redirect is a precondition the package cannot satisfy.** The verification procedure now exists
   (`VALIDATE.md` §6.2); the implementation does not, and it is not in this repository: the apex is served by
   the dashboard site's block, not by `/api/games/*`. Until it redirects, the canonical-only allowlist is
   correct but the apex is not a supported storefront. This is an external dependency with an owner, not a
   step of this window — and it must not be "fixed" by adding the apex to `GAMES_CORS_ORIGINS`.
3. **Approval boundaries did not name the decisions they must preserve.** §6 now lists them: operator token
   unset, anchoring off, verifier listing accepted, Option C in place. A window that silently changed one of
   those would be out of scope without saying so.

Requested decision: **APPROVE / REJECT / REQUEST CHANGES**

| Field | Value |
|---|---|
| Approved operator | `[name]` |
| Approved window (UTC) | `[date and time]` |
| Approval reference | `[reference]` |
| Final production decision | PENDING |
