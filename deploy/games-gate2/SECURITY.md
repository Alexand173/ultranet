# Security review — what this deployment changes, and what it must not

**Verdict.** The deployment adds one loopback process behind an existing TLS origin. It introduces no new
signing, no new secret on the internet, no new authorization path and no change to any AppChain.

Two **pre-existing** reads become reachable from the internet for the first time, and they are not the same
kind of thing:

* `GET /api/games/catalog`, `/{game_id}` and `/{game_id}/history` — **closed before activation.** They
  returned unpublished games, registrant addresses and the entire edit history to an anonymous caller; since
  2026-12-01 they require a wallet session and answer only for the chains that session's wallet holds (§4).
* `GET /api/games/verifiers/{game_id}` — **open, and accepted as a recorded residual.** It returns verifier
  submission metadata for a game whose 32-hex id the caller already knows. It is **not protected**, nothing in
  this package removes it, and it is accepted for this review (§5.1).

Everything else here was verified and passes.

Nothing in this package was executed against production.

## 1. The ten required verifications

| # | Requirement | Evidence | Status |
|---|---|---|---|
| 1 | No server-side developer private keys | The portal signs in the browser (gate 7, local browser E2E); the service's only keys are its own four (§2). `config.rs:124` lists the owner key under every name it might arrive as, and `check-config` **refuses to start** if one is present. No route accepts a secret and no body field can carry one. | PASS |
| 2 | No server-side wallet custody | A session is a token whose hash is stored; the wallet's key never leaves the player's device. A withdrawal pays the address the session proved, never one from the body. | PASS |
| 3 | No production signing, no funds moved | The only transaction this service can sign is a payout from the payout wallet. With `GAMES_GRID_PAYS=false` and `GAMES_CHESS_PAYS=false` no reward is credited, so no payout is ever queued; a withdrawal of a zero balance is refused before signing. | PASS **for this configuration** — see §3 |
| 4 | No new authorization bypass | No route was added and no check was weakened. Owner authority is the ledger's current owner, re-read on every action (`catalog.rs`), not a stored flag. The proxy cannot introduce a bypass: it removes `Authorization` and `Cookie`, which this service never reads, and preserves `X-Wallet-Session` and `X-Games-Operator-Token`, which it does. Verified live, `VALIDATION-RESULTS.md`. **Three read routes did change on 2026-12-01 (Option C, §4), and only to make access narrower:** `GET /api/games/catalog`, `/{game_id}` and `/{game_id}/history` now require a session and the chain's current owner where they previously required nothing; six tests cover it, including the transfer that moves the view with the chain | PASS |
| 5 | No public access to internal endpoints | `handle /internal/* { respond 404 }` sits before the node catch-all. The service's only internal route is `POST /internal/v1/game/{id}/availability` (`api.rs:487`). Measured: `GET` and `POST` both `404` at the edge, and no stand-in recorded a single `/internal` request | PASS |
| 6 | No accidental exposure of database files | `games.db` lives in `/var/lib/ultranet-games`: `StateDirectory` with `0700`, `UMask=0077`, the only `ReadWritePaths` entry. No web server serves `/var`, and the example Caddyfile's only `file_server` serves a fixed three-path allowlist on the faucet host | PASS |
| 7 | No accidental exposure of environment files | `/etc/ultranet-games/games.env` is `root:ultranet-games 0640`, `ReadOnlyPaths`. `/etc/ultranet-games/secrets` is in the unit's `InaccessiblePaths`, so the **service process itself cannot read the encrypted credentials** — systemd decrypts them and bind-mounts the plaintext into `$CREDENTIALS_DIRECTORY` under `/run`, which dies with the unit | PASS |
| 8 | No unrestricted service binding | `GAMES_BIND=127.0.0.1:8095`, and the code's own default is the same address (`config.rs:332`). The proxy targets loopback only. The service parses whatever address it is given, so the control is the check in `VALIDATE.md` §5 (`ss -ltnp`), not the line in the file | PASS |
| 9 | No weakening of authentication or owner-signature verification | Digests, domains, byte order and the nonce/digest uniqueness constraint are untouched (`games-admin.ts` transcribes `catalog.rs` and `verifier.rs` byte for byte). An owner signature is verified by deriving the address from the public key and comparing it with the ledger's owner at that moment; a replay is refused by a UNIQUE constraint on the digest | PASS |
| 10 | No change to AppChain ownership, IDs, fees or economics | The deployment creates no transaction, writes no chain state, and reads the ledger only. Anchoring is off (§`games.env.proposed`), payouts are off. Chain IDs `1` (Grid) and `3` (Chess) are configured, not chosen here | PASS |

## 2. The four credentials, and what each one can actually do

| Credential | What it is | What a holder can do | Held by this unit |
|---|---|---|---|
| `games-payout-signer.json` | The payout wallet's Dilithium key, its own address | Pay out what the service's books say it owes. With payouts off, nothing is queued. It cannot anchor, mint or move another wallet's funds | yes |
| `games-abuse.key` | 32+ random bytes | Key the privacy digests of client addresses. No chain power, no funds | yes |
| `games-probe-master.key` | Master for per-game availability keys | Sign availability reports for a game whose id it knows. No funds, no chain power | yes |
| `games-records-peer.key` | Shared secret with the Records Service | Ask that service to anchor, within **its** allowance; that service still enforces chains, per-day caps and a distinct-roots limit, and the anchor is its owner key's transaction | yes (unused here) |

**The chain owner's key is not among them, and the service refuses to start if it appears.** That is what
keeps payouts and anchoring separate: this process can pay, and cannot anchor.

## 3. What could move value, and what is holding it shut

Two switches, both `false` in `games.env.proposed`, and the payout wallet's balance.

* `GAMES_GRID_PAYS=false` — Grid rewards are recorded and not paid. Flipping it to `true` and restarting makes
  the service pay 10 base units per rewarded Grid win, at most 3 per address per day, from the payout wallet.
  That is a deliberate one-line change with its own approval, not part of installing the service.
* `GAMES_CHESS_PAYS=false` — and this one is the reviewed position, not a cautious default: chess results are
  reported by the phone and nothing on the server proves one (P1). Wins are still recorded and anchored.
* The payout wallet is **`DISABLED`** and stays at **zero balance** — decided, not a default
  (`WINDOW-REQUEST.md` §9.3 C). Then even a mistaken `true` pays nothing until someone funds it, and funding is
  a separate approval that the window does not contain.

The kill switch exists and needs no key: `ultranet-games disable --accepting --paying --reason "…"`
(`ROLLBACK.md` §3).

## 4. `GET /api/games/catalog` — closed on 2026-12-01 by Option C

**Resolved.** The three owner routes now require a wallet session and answer only for the chains that session's
wallet holds on the L1 ledger at the moment of the request: `401` without a live session, `404` for another
wallet's game or its history, `503` when the ledger cannot be read. The wallet comes from the session and never
from a parameter. The public catalog is `/api/games/explore`, unchanged. Tests:
`the_owner_catalog_refuses_an_anonymous_caller`, `the_owner_sees_the_unpublished_games_of_a_chain_they_hold`,
`another_wallet_cannot_list_read_or_audit_a_draft_and_is_not_told_it_exists`,
`the_owner_catalog_refuses_a_session_that_expired_or_was_signed_out`,
`an_unreadable_ledger_is_reported_rather_than_an_empty_catalog`,
`a_chain_handed_to_another_wallet_takes_the_owner_catalog_with_it`.
**What remains true:** a session proves a wallet, not an intention — the ledger decides which chains that wallet
may see, so a chain handed over takes its owner view with it; and the draft view is exactly as private as the
session that reaches it.

The assessment below is kept because it is why the fix has this shape.

**What the service did until 2026-12-01.** `catalog_list` (`src/games/api.rs:873` as it was before the fix)
called `service.catalog_games(chain_id)` and returned the rows. There was no session check, no owner check and
no rate limit in the service. The same was true of `catalog_game` (`:877`) and `catalog_history` (`:881`).

**What that returns for a game that was never published.** The `CatalogGame` struct (`catalog.rs:204`) carries
`published_at: None`, but also the registrant's address (`created_by`), the owner's registered `endpoint`, the
operator-facing `endpoint_detail` reason code, `adapter_ref`, `reward_policy_ref`, `status`, and both
timestamps. The history route additionally returns every audit entry for that id: the actor, the action, and
the `chain_owner` the ledger showed at that moment.

The narrower `PublicGame` type (`catalog.rs:245`) exists precisely so the public surface does not carry the
registrant, the adapter reference or the policy reference — and `/api/games/explore` uses it. The catalog
routes contradict the intent that type encodes.

**Would this deployment have exposed it?** Yes, and *newly*: before this deployment `/api/games/*` returns
`404` at the origin, so nobody outside could reach it however permissive the handler was. Publishing the route
publishes the handler — which is why the handler was changed first.

**Impact.** A developer who registered a game and had not published it had its draft name, description,
endpoint URL and their own wallet address enumerable by anyone, and by id its whole edit history. That is
information disclosure: no keys, no balances, no session, and nothing that moves money. It matters most to an
owner whose registered endpoint is a staging host they assumed nobody knew about — the platform already probes
that endpoint, but it does not publish it for unpublished games.

**Options, and what each costs.**

| | Option | Consequence |
|---|---|---|
| A | **Accept it for the first deployment**, with this section as the record. Recommended for the window, because it moves no money and the portal is public anyway | The exposure is permanent only until the service contract changes; it must be re-decided, not forgotten |
| B | 404 the list at the edge: `@catalog_list { method GET; path /api/games/catalog }` → `respond 404` | **Breaks the Developer Portal's owner view** (step 3 lists the chain's games) that gate 7 verified, and any catalog tooling. Hides only the *list*: `/catalog/{id}` and `/history` stay open |
| C | **Service change:** require a wallet session for the catalog routes, or move the draft view to an authenticated `/api/games/catalog/mine` | The durable fix, and the one that keeps the portal working. It is a contract change and belongs in its own task — this task is explicitly barred from unrelated API changes |
| D | A Cloudflare rate limit or WAF rule on `GET /api/games/catalog` | Reduces enumeration speed. Does not remove the exposure, and must not be mistaken for a fix |

**Decision taken:** C, implemented on 2026-12-01 (commit recorded in the gate row). A and D were rejected
because neither removes the exposure, and B would have taken the portal's owner view away to hide a fault in it.
The alternatives stay here so that a future reader does not re-open them as if they were new.

## 5. What is open on purpose

Nothing in this section is a fix. Each item is either an exposure this package knowingly leaves open or a
switch it knowingly leaves closed, recorded so that a later reader inherits the decision instead of
rediscovering it.

### 5.1 `GET /api/games/verifiers/{game_id}` — accepted residual risk, recorded 2026-12-01

**Accepted for this Gate 2 review. Not fixed, not gated, and not to be described as protected.**

**What it does today** (`api.rs:398` → `service.verifier_listing` → `verifier.rs:893`):

* **No authentication of any kind.** No wallet session, no operator token, no ownership check. The handler
  does not read `X-Wallet-Session` and does not ask the ledger anything.
* **It answers for any game whose 32-hex id the caller supplies**, published or still a draft, and returns
  every verifier version submitted for it: `verifier_id`, `game_id`, `chain_id`, `version`,
  `verifier_class`, `status`, `module_hash`, `test_vectors_hash`, `abi_version`, `input_schema`,
  `output_schema`, **`submitted_by`** (the submitting owner's wallet address), `approved_at` and
  `revoked_at`.
* **An unknown or malformed id returns an empty list**, `200 {"success":true,"game_id":"…","verifiers":[]}`
  — `verifier.rs:894` answers `Ok(Vec::new())` before it reads the database, and an id that matches no row
  returns no row. The route therefore does not confirm that an id exists; it discloses only what it finds
  under an id the caller already had.
* **The id is not an authorization mechanism**, and must not be treated as one. It is 32 hex characters with
  no secret in it — it appears in the owner's own portal URLs and in audit rows. A route whose only gate is
  "you already knew the id" is unauthenticated, whatever the id looks like.
* **What it does not return:** the module bytes (an operator approves those from disk), the fuel, memory and
  input limits, the run-time ceiling, or the test vectors themselves (those are read by `verifier_id`, one
  route further on).

**Why this is not §4.** §4 was an *authorization* defect: the owner catalog answered for chains the caller did
not hold, so anyone could enumerate every draft on every chain and read its history. This is *metadata
exposure under an id the caller must already know*: it reveals that a game has a verifier submission, and what
that submission hashes, to somebody who already knew which game to ask about. There is no enumeration here, no
history, no registered endpoint and no list of anybody's games.

**What is accepted, precisely.** The exposure above, for the current Gate 2 review, on this configuration. The
route stays reachable through `/api/games/*`: `deploy/caddy/api.ultranetwork.cc.games.example` has no method
or path exclusion for it, so publishing the games route publishes this one with it. It is accepted because it
discloses hashes, schema names and a submitter address rather than keys, balances or sessions; because a
catalog game's id is 16 bytes from `OsRng` at registration (`service.rs:1063`) and cannot be derived from an
owner's address or a game's name; and because gating it is a contract change that belongs with the resubmission
flow that reads it, not in a deployment window.

Two exceptions to that id argument, recorded so nobody relies on it more broadly: the built-in games have
**fixed ids in the source** (`GRID_REGISTRY_ID` at `identity.rs:54`, `CHESS_REGISTRY_ID` at `:68`), so this route
is simply readable for them — and it discloses nothing there that a player cannot already see on the public
pages. The unguessability argument is about catalog drafts, and it holds only as long as the id is not
published anywhere else.

**What is not accepted, and must not be inferred from this entry.** That the route is protected, that the risk
has been eliminated, or that §4's closure covered it. It is still open. If the contract changes, or if a game
id becomes enumerable through some other route, this decision has to be made again rather than inherited.

### 5.2 The operator token — recommended unset, and why

`GAMES_OPERATOR_TOKEN` gates approving and revoking a verifier. When it is **unset**, the handlers answer `404`
and the routes effectively do not exist (`api.rs:511`; `OperatorToken(None)` is the fail-closed state). The
proposal leaves it unset.

If it were set, `/api/games/verifiers/{game_id}/approve` would be reachable from the internet through
`/api/games/*`, with that token as the only gate — an operator credential in front of the public, rather than
on the host. It is also the wrong tool for the job: an approval carries a module of up to 516 KiB, above the
general body cap, and `ultranet-games verifier-approve --module <path>` on the host does it by reading the
bytes from disk and recording the operator's address. The CLI refuses an approver who is also the submitter.

## 6. Unresolved prerequisites and risks

Ordered by what would bite first. Each is something this package cannot settle by writing files.

1. ~~The catalog enumeration decision (§4).~~ **Closed** by Option C on 2026-12-01; the deployment may now be
   called reviewed once the window's checks in `VALIDATE.md` §7 and §10 pass on the host.
2. **The CORS origin — decided 2026-12-01, with one dependency still open.** A wrong or missing value is
   silent: the API answers `200`, the browser discards it, and the storefront says "Catalog unavailable". The
   canonical storefront is `https://dashboard.ultranetwork.cc` and the apex `https://ultranetwork.cc` is to
   redirect to it permanently, which is why the allowlist carries one origin and not two. **The redirect does
   not exist yet** — measured 2026-12-01, the apex answers `200` with the application and no `location` header —
   so until it lands, the apex is not a supported storefront. `VALIDATE.md` §6.1 is the allowlist check and
   §6.2 is the redirect check; adding the apex to `GAMES_CORS_ORIGINS` instead would reopen the decision rather
   than satisfy it.
3. **The payout wallet.** Generated, address matching the key, an offline encrypted copy taken before the
   plaintext is shredded — and, per §3, left unfunded during the first window.
4. **All four credentials must exist before the first start.** There is no supported way to mark one optional
   while keeping this file layout (`VALIDATE.md` §2). Two of them are for features that are off.
5. **`serve` reads the ledger before it listens.** If `/api/appchain/ledger/1` or `/3` does not answer, the
   service retries for ~30 s and then refuses to start. On a cold boot where the node needs longer, it can
   burn `StartLimitBurst=3` in five minutes and enter `failed`; the fix is `systemctl reset-failed` and a start
   once the node is ready. If this proves annoying in practice, widen `StartLimitIntervalSec` on this unit
   rather than removing the check — the check is what stops the service running against chains it cannot
   serve.
6. **Anchoring cannot work yet.** An anchor is the owner key's L1 transaction, and on the live ledger AppChains
   #1 and #3 belong to an address that is not the Records Service's owner key (`records.env`). Pointing
   `GAMES_RECORDS_URL` at it today would retry a refusal every ten minutes. Days are still closed and recorded;
   this is the handover item in `docs/runbooks/games-go-live-checklist.md`, not a fault of this deployment.
7. **The production Caddy unit and config path are not in the repository.** Only a staging unit is
   (`deploy/caddy-staging.service`). Read the real ones from the host (`INSTALL.md` preconditions) — do not
   assume `caddy.service` or `/etc/caddy/Caddyfile`.
8. **Edge rate limits — written for an older surface, and not for these routes.** The service has caps, not a
   login. `docs/runbooks/games-service.md` §3 *does* carry suggested per-client limits, and an earlier revision
   of this item was wrong to say otherwise (it read only the CORS subsection below the table). What the table
   actually offers, checked against `src/games/api.rs` on 2026-12-01: `POST` results at `30 / minute` naming
   `/api/games/grid/answers` and `/api/games/chess/results` — **neither of which exists in the current API**,
   the write route is now `POST /api/games/events`; `POST /api/games/withdraw` at `6 / minute`; and a read
   group at `120 / minute` covering `status`, `grid/day`, `days/*`, `wallet/*` and `payouts/*`, all of which
   still exist. `deploy/CLOUDFLARE_RULES.md` has no `/api/games/*` section at all, so none of those values has
   ever been configured.

   The three groups this window proposes — `/explore*`, `/events`, `/catalog*` — have **no** value anywhere:
   `/explore` is not in the read group, and `/events` inherited a route whose suggestion is now orphaned.
   Choosing those is the owner's, writing them into the edge is the window's, and a limit invented in this
   package would be a number nobody reviewed. The blank proposal is `WINDOW-REQUEST.md` §8 and the test
   sequence is `VALIDATE.md` §11.
9. **Egress.** Probing owner-hosted endpoints is the only outbound traffic this service originates. If the
   host's egress policy blocks it, probes record `unavailable` and nothing else breaks — but a published game
   would be shown as unreachable, which is a false statement about someone's game.
10. **`TasksMax=64`.** In line with its sibling, and `actix` starts one worker per core. 24 workers on the
    build host were well inside it; check `TasksCurrent` after the first start (`VALIDATE.md` §5) before
    trusting it on a host with more cores.
11. **No independent security review.** Platform gate 10 remains open; this document is the author's review of
    their own work, which is exactly the shortcoming that gate exists for.
12. **`/api/games` without a trailing slash** does not match `/api/games/*` and falls through to the node,
    which answers `404`. No client uses it. Recorded so it is not later mistaken for a broken route — and so
    that nobody "fixes" it with `/api/games*`, which would capture `/api/gamesfoo` and every lookalike path.
13. **One read stays open by decision** (§5.1): `GET /api/games/verifiers/{game_id}` is unauthenticated and
    returns verifier submission metadata for a game whose 32-hex id is already known. It is not a prerequisite
    and it does not block the window; it is listed here so that closing §4 is not read as "every read is now
    closed".
