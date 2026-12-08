# Public LIVE release gates — open gaming platform

Status as of 2026-11-28, on branch `feat/games-marketplace` (built on `main` at `f9ff4ba`), after the
owner-hosted availability protocol (`docs/GAMES_MARKETPLACE_CONTRACT.md`).

**Public LIVE is not ready. 13 of the 27 gates are met, 7 are partial and 7 are blocked.** The owner-hosted
model is now real — the platform probes those endpoints and accepts a signed report — but nothing can be
earned on either hosting model yet, Android reads none of it, and the Chess referee exists without being
approved or registered. No production system was touched, no token flow was enabled, nothing was pushed or
deployed.

Legend: **MET** = implemented and covered by a test named below. **PARTIAL** = some of it exists, with the
missing part named. **BLOCKED** = not built.

## Platform gates

| # | Gate | Status | Evidence / what is missing |
|---|---|---|---|
| 1 | UltraNet-hosted game model implemented and verified | **BLOCKED** | The catalog can *describe* an `ultranet_hosted` game (schema, validation, publication rules). There is no deployment runtime: no build publication, version pinning, isolation, resource limits or rollback. |
| 2 | Owner-hosted game model implemented and verified | **MET** | Registration, endpoint validation, owner-only repointing, plus the full protocol: a signed probe (`hosting.rs`), a signed availability report at `POST /internal/v1/game/{id}/availability`, the 60-second window and nonce cache from `peer.rs`, bounded timeouts and retries, SSRF refusal, and `endpoint_status` on the public payload. Tests: `a_probe_pass_asks_every_owner_hosted_endpoint_and_publishes_nothing`, `the_route_accepts_only_a_fresh_report_signed_with_that_games_own_key`, `one_owner_cannot_report_on_another_owners_game`, `a_private_or_loopback_destination_is_refused_before_any_connection`, `an_error_status_is_unavailable_and_a_redirect_is_invalid`, plus 12 more in `games::hosting`. **Caveat, stated rather than hidden:** no live third-party https endpoint was contacted from this workstation (the probe is exercised against real local sockets), and the report route is loopback-only because the reverse proxy routes only `/api/games/*` to this service — exposing it publicly is a production-configuration decision. |
| 3 | External developer registration documented and tested | **MET** | The contract is documented (`docs/GAMES_MARKETPLACE.md`) and served at `/games/developers`; the owner-side client is `ultranet-game-dev catalog-register / deploy / publish`, which signs the v1 registration digest and the v2 configure/publish digests locally and sends only a public key and signature. Five tests in the binary pin those digests to the service's own verifier, and the whole flow was rehearsed over HTTP against a locally running service (register → deploy → publish → catalog → withdraw). Procedure: `docs/runbooks/first-game-registration.md`. The management surface now exists as `/games/developers` (gate 7); Android exposes neither. |
| 4 | Unified Games API works with both hosting models | **MET** | Both models share `catalog.rs`, the same routes and the same public view: `the_public_catalog_has_its_own_routes_and_shows_only_what_is_offered`, `an_owner_hosted_game_needs_its_own_public_endpoint_and_nobody_else_can_repoint_it`. |
| 5 | Android supports both hosting models | **BLOCKED** | `android-app` is unchanged; its Games screen reads neither `/api/games/explore` nor the catalog. |
| 6 | Web supports both hosting models | **MET** | `/games` and `/games/[gameId]` render hosting, endpoint, launch and ULTRA state from the API: `normalizeGame` tests, `npm run build`, `npm run a11y` (0 violations on `/games`, `/games/developers` and the detail route). The detail route's a11y coverage is real: the scanner reads the catalog for a published id, and when it cannot it scans the route's not-found state and says so. |
| 7 | ULTRA entry-payment architecture implemented and tested (non-production) | **BLOCKED** | No charge, escrow, refund or duplicate-charge path exists. Only the declaration (`token_model = entry`) and its publication block. |
| 8 | ULTRA reward architecture implemented and tested | **PARTIAL** | Pool funding, reserve, payout and settlement exist and are tested at service level (`reward_pools`), but have **no HTTP route and no production caller**; a catalog game cannot be paid. |
| 9 | Combined entry + reward model tested | **BLOCKED** | Depends on 7. The combined model can be declared and is refused at publication. |
| 10 | Payment and reward security independently verified | **BLOCKED** | No external review. |
| 11 | UltraGrid migration and deterministic verification complete | **PARTIAL** | The verifier module is shipped and pinned (`shipped_grid_verifier`); the play path still verifies in native Rust, and the public-reference-solution weakness is unchanged. |
| 12 | Ultra Chess migration and deterministic referee complete | **PARTIAL** | The referee exists (`adapters/chess-referee`), replays a `result/v1` move list, refuses an illegal or malformed move, and reads the result off the final position — mate, stalemate, dead material, repetition, the fifty- and seventy-five-move rules, an agreed draw. It is deterministic and pinned: every canonical vector reproduces byte for byte through the production runner against an independent reference (`python-chess 1.11.2`, `the_canonical_chess_vectors_match_the_module_byte_for_byte`), and the payload the phone builds is replayed on the referee (`the_payload_the_phone_builds_for_a_win_is_a_win_the_referee_reads`). It is now reachable from the live path: `POST /api/games/chess/results` runs it whenever a payload travels with the win (`Service::board_verdict`), and the app sends one for Classic and Random. **What is missing:** Anti-Chess — `result/v1` carries no variant byte, so a referee reading an anti game would apply the standard rules and refuse a real win; those wins are still reported and recorded, unproven. And the module is neither submitted nor approved, so a chess receipt stays `verified: false` and chess stays `record_only` (pays nothing) until an operator approves it. |
| 13 | Existing AppChain, wallet, Records and other functionality preserved | **MET** | Full library suite green (see below); no Records file touched; AppChain fees, ownership and IDs untouched; the schema step is additive, and an older binary refuses a newer database rather than misreading it — so a rollback needs the matching database. |
| 14 | Required CI checks and regression tests pass | **MET (locally)** | `cargo test --lib -- --test-threads=1` green, **682 passed, 0 failed, 1 ignored (770.24 s)** — 37 more than the 645 baseline, none removed; the `games::` subset alone is **500 passed, 0 failed (32.24 s)**; `ultranet-game-dev` **5 passed**; website `tsc` 0, `eslint` 0, `vitest` **175/175**, `next build` exit 0, `a11y` 0 violations on `/games`, `/games/developers` and the detail route. Not yet exercised by CI on a branch. |
| 15 | No unresolved critical security or correctness issue remains | **BLOCKED** | The missing liveness check of the previous revision now exists, and the probe's attack surface is covered by tests. Still open: no Android client (gate 5), no referee for Anti-Chess and no approved chess verifier (gate 12), no playback or results ingestion for a third-party codebase, and no independent security review (gate 10). |

## Website gates

| # | Gate | Status | Evidence |
|---|---|---|---|
| 1 | Dedicated Games page reachable from main navigation | **MET** | `/games`, `GAMES` in `Navbar.tsx`; nav measured at 1280/1366/1536/1920 px with zero row overflow and nothing clipped. |
| 2 | Catalog connected to the real universal Games API | **PARTIAL** | The client is real and reads `GET /api/games/explore` and `/{game_id}` over HTTPS through `NEXT_PUBLIC_API_BASE_URL`, with no mock data anywhere in the page. **The deployed origin does not answer those routes**: on 2026-11-28 `GET https://api.ultranetwork.cc/api/games/explore` and `/api/games/explore/{id}` both returned **HTTP 404**; the host has no `ultranet-games` unit, `/opt/ultranet-games` is empty, nothing listens on 8095, and the reverse proxy has no `/api/games/*` handler, so `/api/*` falls through to the node. Blocked on that deployment, not on the storefront. `src/lib/games.ts` reads `GET /api/games/explore` and `/{game_id}`; no mock data anywhere in the page. The storefront (hero, featured rail, four shelves, catalog grid) renders only fields from that response — there is no play count, rating, price or review anywhere in the system, so none is shown. **"Popular" is deliberately absent**: ranking games by popularity would need a public activity metric the API does not expose, and inventing one is excluded by the brief. It is replaced by four field-derived shelves (Recently added, Verified results, Owner-hosted, Free to play) and a stated featured rule ("one newest per genre, then newest remaining"). **Deployment prepared 2026-12-01, gate still NOT PASS** — the origin answers 404 until a window installs it, and only that window changes this row. `deploy/games-gate2/` is the review package: unit, corrected route, env values, install/validate/rollback procedures, and 72 machine-checked assertions against a live Caddy 2.8.4 (`VALIDATION-RESULTS.md`). **Two defects were found in the artifacts that already existed, and one of them would have broken the portal on its first real use:** the `/api/games/*` handler capped request bodies at **16 KB**, while the service accepts 32 KiB on shared routes, 48 KiB on `POST /api/games/events` and **2 162 688 bytes** on `POST /api/games/verifiers` — so an edge limit would have refused the portal's own registration (~15 KB of public key and signature) and every verifier submission before the service could process them. **Corrected 2026-12-03:** the status depends on the framing and on the version. On the host's **Caddy 2.6.2** an over-cap request carrying a `Content-Length` returns **`502`**, while a **chunked** one returns **`413`**; under Caddy **2.8.4** both return `413`. `Expect: 100-continue` changes nothing. And the service is not kept ignorant: with a known length the upstream receives the request plus exactly cap-many bytes before the abort, so "before the service saw them, leaving nothing in its journal" was wrong. What holds in every case is that **no complete over-cap body is ever delivered**, so an oversized submission cannot be processed as valid. The **chunked byte count is NOT VERIFIED** — there is no length to compare against — and whether a truncated body reaches the service's parser first is **NOT VERIFIED** (`deploy/games-gate2/STEP4B-EVIDENCE.md` §A.5). The handler now caps 65 536 bytes with a dedicated 3 145 728-byte verifier route — written as byte counts because Caddy reads `KB` as 1000, which had left the Records handler one byte below the Records service's own limit rather than at it (measured and fixed 2026-12-01) — and the harness measures 49 152 bytes accepted, 2 162 688 accepted whole, 65 537 refused, 32 768 accepted on the Records route. **The second finding is that the storefront's read is cross-origin** (`https://dashboard.ultranetwork.cc`, and the apex `https://ultranetwork.cc` which serves the same application — measured 2026-12-01 — both read `https://api.ultranetwork.cc`), so `GAMES_CORS_ORIGINS` is part of this deployment: without it the API answers `200` and the browser discards the body, which looks like a broken storefront and not like a missing configuration. The harness also proves the route order from `caddy adapt` (records → verifier submission → `/api/games/*` → `/internal/*` 404 → node catch-all), prefix/query/method/body preservation, `X-Wallet-Session` and `X-Games-Operator-Token` forwarded, and `Authorization` stripped on the games routes but preserved on the Records routes. **Closed 2026-12-01 (Option C):** `GET /api/games/catalog`, `/{id}` and `/{id}/history` used to return unpublished games, registrant addresses, registered endpoints and the full edit history to unauthenticated callers. They now require a wallet session and answer only for the chains that session's wallet holds **now** on the L1 ledger — `401` without a live session, `404` for another wallet's game or its history, `503` when the ledger cannot be read, and the wallet resolved from the session rather than from any parameter. Seven tests: `the_owner_catalog_refuses_an_anonymous_caller`, `the_owner_sees_the_unpublished_games_of_a_chain_they_hold`, `another_wallet_cannot_list_read_or_audit_a_draft_and_is_not_told_it_exists`, `the_owner_catalog_refuses_a_session_that_expired_or_was_signed_out`, `an_unreadable_ledger_is_reported_rather_than_an_empty_catalog`, `a_chain_handed_to_another_wallet_takes_the_owner_catalog_with_it`, plus `a_game_is_registered_listed_renamed_disabled_and_audited_over_http` updated to carry a session. `/api/games/explore` is unchanged and still published-only. Rationale and the alternatives that were rejected: `deploy/games-gate2/SECURITY.md` §4. **One read remains open and is accepted, not fixed:** `GET /api/games/verifiers/{game_id}` is unauthenticated and returns a game's verifier submission metadata — `module_hash`, `test_vectors_hash`, schemas, `status` and the submitting owner's address — to a caller who already knows its 32-hex id, with an empty list for an id that matches nothing; the id is not an authorization mechanism, and this is metadata exposure rather than the catalog's authorization defect. Recorded as accepted residual risk for this review in `SECURITY.md` §5.1, and deliberately not gated in this task. **Phase A read-only host inspection executed 2026-12-01** (`deploy/games-gate2/WINDOW-EVIDENCE.md`): host runs **Caddy 2.6.2** (not the 2.8.4 the harness used), the file to change is `/etc/caddy/Caddyfile` (sha256 `52111a8c…`, 108 lines, no includes), it validates and adapts under its own binary, it contains **no `/api/games` route**, and the apex `ultranetwork.cc` **serves the app rather than redirecting** — so the storefront's canonical-origin decision remains unmet. Two pre-existing documentation claims were corrected against that evidence: the host's Caddy version, and the runbook's rate-limit suggestions, which cover an older API surface. **Phase B build executed 2026-12-01, nothing installed:** `cargo build --release --locked --bin ultranet-games` at `45094dc`, exit 0, producing `target/release/ultranet-games` — **19 082 416 bytes**, **sha256 `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`** — and that path is exactly what `INSTALL.md` §3 installs to `/opt/ultranet-games/ultranet-games`, so this hash is the value the host read-back must equal. The build was **incremental, and that is recorded rather than glossed**: cargo recompiled only the `UltraNet` crate and relinked in 21.01 s (the ~1 hour in `INSTALL.md` §1 is the cold figure), while a re-run of the identical command printed `Finished in 0.25s` with no recompilation — cargo's own statement that the artifact matches these sources, the pinned compiler and `Cargo.lock`, which is unchanged. **Not done, and not claimed:** the binary has never been on the host, no host read-back exists, and the artifact needs glibc 2.34 while the host's glibc is unmeasured — so the `Games binary` row in `WINDOW-EVIDENCE.md` is **PARTIAL**, not PASS, and gate 2 does not move on a build. **Cold rebuild and host compatibility, 2026-12-01:** rebuilt with an isolated empty `CARGO_TARGET_DIR` (619 crates compiled from source, 137 s, no `sccache`/`ccache`, 2.0 GB of new artifacts) and the output was **byte-identical** to the warm build — same SHA-256, same ELF `BuildID` — so the hash is confirmed rather than superseded, and the artifact is preserved outside the repo at `~/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201`. The production host was then read read-only and assessed **COMPATIBLE**: `ldd --version` answers **2.39** against the **`GLIBC_2.34`** the ELF requires (213 `GLIBC_2.34` symbols actually exported), `libssl.so.3`, `libcrypto.so.3`, `libz.so.1` and `libzstd.so.1` all resolve through the loader, and the architecture matches. That closes the loader question statically and leaves it open dynamically: nothing is installed, no host read-back of the hash exists, and the first `ExecStart` in the window is what proves the binary runs. **Step 1 executed 2026-12-02 — the unit is installed and loaded; the service is still not started and nothing is reachable.** `/etc/systemd/system/ultranet-games.service` (sha256 `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a`, `root:root 0644`, `dev:inode 2049:129875`) is installed, `systemd-analyze verify` is silent, `systemctl daemon-reload` succeeded, and the manager holds it as `LoadState=loaded`, `UnitFileState=disabled`, `ActiveState=inactive`, with the staging copy removed. **That does not make this gate PASS:** there is no `games.env`, no credential, no `/api/games/*` route and no running process, so the origin still answers 404 for every `/api/games/*` request — and nothing here is evidence that the binary runs. **Step 2 approved 2026-12-02, not executed.** Vladan Jotov (UltraNet Platform Owner) approved change reference `ULTRANET-GAMES-GATE2-STEP2-2026-12-02`, himself as both approver and operator, and the window `[2026-12-02T19:00Z, 2026-12-02T20:00Z)`, with execution not beginning before `19:01Z` because the host clock ran ≈23 s behind the workstation in Step 1. The four credentials and `games.env` exist only once that window runs, and Step 2 has not run. **An approval does not move this row** — it changes when the origin stops answering `404`, and only an executed window does that. The verified values, the measured host clock offset and what remains missing are tabulated under "Gate 2 — verified host state after Step 1" below. |
| 3 | Search, categories and game details work | **MET** | `filterGames` / `normalizeGame` unit tests; category chips and search are live controls. |
| 4 | Both hosting models supported | **MET** | Per-model copy, endpoint and launch handling in `GameDetail`; the storefront shelves filter on `hosting_model` and every card states where the game runs. |
| 5 | Game launch works for approved games | **PARTIAL** | Owner-hosted: opens the registered https endpoint with `rel="noopener noreferrer nofollow"`, **and the button is withheld** when the last observation is `unavailable`, `timeout` or `invalid_response`, with the reason and the check time shown instead (verified in the browser against a mocked timeout: zero launch links, note rendered). UltraNet-hosted: no launch, because no runtime exists — the page says so instead of offering a button that fails. |
| 6 | ULTRA entry and reward information displayed correctly | **MET** | Wording is derived from the API's `economics` flags; `tokenLabel` tests prove a declared model is never shown as enabled. |
| 7 | Developer Portal entry and game-management flows work | **MET (local browser E2E)** | Twelve steps driven through the real browser UI against the real `ultranet-games` binary and a real local ledger — no stub, no mocked handler. **The key was real and throwaway:** the browser restored a 12-word phrase derived by the site's own crypto, and the address it derived (`6da870cd…`) is the address the node's ledger records as the owner of AppChain #1 (registered by an owner-signed `AppChainRegister`). Every signed change was made by that key in the page, and the service derived the signer from the signature: the catalog shows `registered by 6da870cd…`, which the page never sent. Per step: session obtained (challenge 200 → verify 200 → live), chain chosen with the ledger's verdict both ways (`This wallet owns it` / `A different address owns it`), registration, hosting (`http://` refused client-side, `https://` accepted and recorded), the served contract and its copy action (clipboard read back), the events contract, the token model declared (`none` → `entry` → `none`), a verifier submitted with the commitment shown before signing, the published vectors and `submitted` status, anchoring reported unavailable with a reason and no control, publication and withdrawal (public route 200 → 404), and the monitor reading catalog + audit trail + public route. **Adversarial, in the browser:** a stranger wallet restored and aimed at the owner's chain gets `A different key owns this chain` — step blocked, form absent, zero enabled buttons, and the service refuses a signature from anyone but the ledger's owner (403, API-level test). Sign-out revoked the session server-side (200 `signed_out`); a full reload locks the wallet and re-derives all completion (7 → 4 of 7), and signing then refuses honestly; with the games service stopped the monitor says the catalog could not be read and that the visible data may be out of date, and re-reads correctly once it returns. **Four defects were found here and fixed with regression tests:** a verifier's class read as `unknown` right after submission (the reply and the listing use different field names), the selected chain dropped from the URL so a reload lost it, a stranger offered an enabled register form on a chain they do not own, and a failed read reported as `No game to monitor`. Harness and cleanup: `tools/portal-e2e/README.md`. **Still true, and separate (gate 2):** the deployed origin answers 404 for `/api/games/*`, so no developer can reach this in production until that unit exists. |
| 8 | Owner authorization and publication controls tested | **MET** | `nothing_is_offered_after_it_is_disabled_and_a_stranger_can_do_none_of_it`, `a_published_game_cannot_be_configured_out_of_what_it_was_published_as`, `the_new_routes_refuse_a_borrowed_proof_a_wrong_body_and_an_unverified_ultra_game`. |
| 9 | Website and Android use the same game identities and catalog | **BLOCKED** | True by construction (one catalog, one API), but Android reads none of it, so the claim cannot be tested. |
| 10 | Responsive mobile and desktop behaviour tested | **PARTIAL** | Measured at 1440 and 390 px: no horizontal overflow (`documentElement.scrollWidth` 1440/1440 and 375/390), card grids fluid via `auto-fill`, toolbar stacks, genre row wraps, filter panel bounded to 75vh. A real device pass is still outstanding. |
| 11 | Security and error handling verified | **PARTIAL** | Endpoint validation (13 refusal cases), owner authorization, probe SSRF refusal (every private/loopback/link-local/metadata/mapped form), no redirect, no proxy, DNS pinning, replay rejection, stale-timestamp rejection, cross-game key rejection and fail-closed error states are all tested; `endpointStatusLabel` tests prove an unrecognised status is never shown as healthy. Not independently reviewed. |
| 12 | No static mock data presented as real published games | **MET** | Empty catalog renders an explicit empty state; a failed read renders "Catalog unavailable", lists nothing and offers a retry. Verified in the browser against the **live** origin on 2026-11-28: the page issued `GET https://api.ultranetwork.cc/api/games/explore`, received 404, and rendered the unavailable state; Retry re-issued the same request. The populated states were verified by intercepting the API in the browser only, never by shipping fixture rows. The a11y scanner resolves a detail route from the real catalog and, when there is none, reports the fallback to the not-found state explicitly instead of passing silently. |

### Gate 2 — verified host state after Step 1 (2026-12-02)

**What this records, and what it does not.** Step 1 installed one file and reloaded the manager. It did not start
the service, did not create `games.env`, installed no credential and changed no proxy configuration — so the
gate's own question, "does `https://api.ultranetwork.cc/api/games/*` reach a running games service?", is still
answered **no**, and the gate stays **PARTIAL**. Every value below came from the host during that run; the run
itself is recorded in `deploy/games-gate2/WINDOW-EVIDENCE.md`.

| Item | Verified value | How it was observed |
|---|---|---|
| Production host | `ubuntu-4gb-nbg1-2` | `hostname`, checked by the installer's host gate |
| Service account / group | `ultranet-games` / `ultranet-games` | ownership of the state directory, read by gate 5 |
| Installed binary | `/opt/ultranet-games/ultranet-games`, sha256 `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | hashed **on the host** and compared to the approved artifact |
| State directory | `/var/lib/ultranet-games`, owner `ultranet-games:ultranet-games`, mode `0700` | `stat`, **read only** — gate 5 writes nothing to it |
| Installed unit | `/etc/systemd/system/ultranet-games.service` | installed by this step |
| Unit sha256 | `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` | prepared temp, staged copy and installed file all hashed to it |
| Unit owner / mode | `root:root`, `0644` | `stat` after publication |
| Publication identity | `dev:inode 2049:129875` | recorded **before** `link(2)`, re-read after |
| `systemd-analyze verify` | **silent success** — no output | gate 10 |
| `systemctl daemon-reload` | **succeeded** | gate 11 |
| `LoadState` | `loaded` | gate 12 |
| `UnitFileState` | `disabled` | gate 12 |
| `ActiveState` | `inactive` | gate 12 |
| Staging | **removed**; no temporary file left beside the unit | gate 14 |

**Not installed, and not claimed:** no `games.env`, no credential of any kind, no service start, no `enable`, no
`/api/games/*` handler in `/etc/caddy/Caddyfile`, no Cloudflare rule. **The service has never run** — so nothing
about its runtime behaviour, its database, its binding or its readiness is evidenced anywhere in this document.

**Operational note — the host clock runs roughly 23 seconds behind the workstation.** Measured twice in the same
window: the workstation sent its pre-flight at `16:30:00Z` and the host reported `16:29:37Z`; at `16:32:11Z` the
host reported `16:31:47Z`. A first attempt was refused on that basis alone (`RESULT=FAILED_BEFORE_TRANSFER`,
exit 40) and transferred and wrote nothing; the retry, once the host clock was inside the window, passed every
gate. Every future window should therefore **start at least a minute after the nominal boundary and finish at
least a minute before the end**, or the host's time synchronisation should be fixed first — the same offset
applies at the closing edge, where the installer stops writing at the *host's* end instant.

**Historical entries in this row are kept exactly as written.** They record what was true on 2026-11-28, on
2026-12-01 and on 2026-12-02 in sequence; where a later measurement supersedes an earlier one, the table above is
the current state and the earlier sentence stands as the history of how it was established.

## What this branch actually adds

- `src/games/hosting.rs`: the per-game derived key, the signed probe, the destination guard and the
  `EndpointStatus` vocabulary.
- `src/games/catalog.rs`: hosting model, endpoint validation, category, token model, publication, public
  view, v2 digest, idempotent schema steps 9 and 10, `catalog_probe_targets` and
  `catalog_record_endpoint_status`.
- `src/games/service.rs`: `authorize_digest`, `catalog_configure`, `catalog_set_published`,
  `catalog_published`, `catalog_published_game`.
- `src/games/api.rs`: `POST …/deployment`, `POST …/publish`, `GET /api/games/explore`,
  `GET /api/games/explore/{id}`, the `economics` flags, and `POST /internal/v1/game/{id}/availability`.
- `src/games/service.rs`: the probe pass in the worker, the per-game verifier cache, the announcement
  recording, and `AvailabilityView`.
- `src/bin/ultranet-game-dev.rs`: `probe-key`, which prints a game's derived key for its owner. The value it
  prints matches an independent Python `hmac.new(master, b"UltraNet/game-probe/v1\n" + id, "sha3_256")`.
- `docs/GAMES_MARKETPLACE_CONTRACT.md`: the wire contract — headers, canonical string, states, reason
  codes, timeouts and what is still not built.
- `website`: `lib/games*.ts` (discovery model: collections, filters, featured rule, cover seed),
  `components/games/*` (storefront with hero, featured rail, shelves, filter panel; `GameCover` — a
  deterministic SVG cover per game id and genre, because the catalog carries no artwork file),
  `app/games/{page,[gameId],developers}`, nav entry, a11y route list.
- `website/src/lib/links.ts`: `GAMES_API_BASE_URL`, the catalog's origin — `NEXT_PUBLIC_API_BASE_URL`
  unless `NEXT_PUBLIC_GAMES_API_BASE_URL` overrides it, so no deployment can point the catalog at a second
  value by accident.
- `website/scripts/a11y-scan.mjs`: `/games/:gameId` is resolved against the real catalog before the run
  (`--game-id`, `--api-base-url`), and an unreadable or empty catalog is reported as a fallback scan of the
  not-found state rather than a silent pass.
- Tests: 3 catalog unit, 8 marketplace service, 2 catalog HTTP, 8 owner-hosted availability (service and
  HTTP), 17 probe unit, 1 schema-10 migration, 24 website unit. Rust 645 → 671; website 156 → 169.

### The proxy, machine-checked — 2026-11-28

`deploy/caddy/api.ultranetwork.cc.games.example` is the **target** site block. **Corrected 2026-12-03:** it was
described here as "the exact production-shaped site block", and that is not true of the installed file — the host's
`api.ultranetwork.cc` block is **12 lines with a single `reverse_proxy 127.0.0.1:8081` and no `@records` handler at
all** (`grep -c '@records'` returns `0`; `deploy/games-gate2/STEP4-EVIDENCE.md` §C.1, `STEP4B-EVIDENCE.md` §B). The
example describes the intended end state, not production.
`deploy/Caddyfile.example` was corrected in one respect: `/internal/*` had no handler, so the catch-all
would have forwarded it to the node — it now answers `404` at the edge. Both files pass
`caddy validate --adapter caddyfile` (Caddy 2.8.4), and `caddy adapt` shows the compiled order
`@records → /api/games/* → /internal/* 404 → node catch-all`.

A live Caddy instance on 127.0.0.1:8443, in front of the real games service on 8095 and stub stand-ins for
the node (18081) and Records (18096), was then exercised with real requests:

| Request | Result |
|---|---|
| `GET /api/games/status`, `/explore`, `/explore/{id}` | `200`, `200`, `404` — from the games service |
| `OPTIONS /api/games/explore` with the allowlisted origin | `204` with `Access-Control-Allow-Origin` — OPTIONS is proxied |
| `GET /api/records`, `/api/games/g/abc123`, `/api/apps` | the Records stand-in — `/api/games/g/*` still wins over `/api/games/*`. **Harness only, corrected 2026-12-03:** production has no `@records` handler, so these paths reach the node and answer `404` today |
| `GET /api/stats`, `/api/appchain/ledger/1`, `/api/gamesfoo` | the node stand-in — no broad rule captures unrelated paths |
| `GET`/`POST /internal/v1/game/{id}/availability` | `404` at the edge; neither stand-in logged a single `/internal` request |

### The owner flow, rehearsed over HTTP — 2026-11-28

With a throwaway key and a **fake ledger** reporting that key as owner of chains #1 and #3 (local database,
discarded afterwards), `ultranet-game-dev` drove the whole catalog lifecycle through a running service:
`catalog-register` → `deploy` (owner-hosted, https endpoint, racing, `token none`) → `publish` → one game in
the public catalog with `endpoint_status: unknown` → `publish --withdraw` → catalog empty and detail `404`,
with the record retained. A different key was refused `403 only the current owner of AppChain #1 may do
that`, and a tampered body `401 proof_invalid`. The storefront then rendered that one game (hero, shelves,
detail with "Not checked yet" and a launch link) with 0 axe violations.

This is rehearsal, not production: no production ledger, key, database or service was touched.

## What must happen before LIVE

1. The Android catalog client — gates 5 and 9.
2. An adapter-approval route plus a results route that calls `reserve_reward`, so gate 8 becomes reachable
   and publication of an ULTRA game becomes possible at all — gates 7, 8, 9.
3. A results path for a third-party codebase, so an owner-hosted game can do more than prove it is up.
4. A production decision on exposing `POST /internal/v1/game/{id}/availability` through the reverse proxy
   (today it is loopback-only), or an operator-run relay.
5. An operator decision on the Chess referee — submit and approve it, or leave chess record-only. The
   referee itself is built and now judges every reported win that carries a game; what is not built is a
   way for the format to describe Anti-Chess, so that mode stays unproven. Gate 12.
6. Independent security review — gate 10.

Until then the catalog is honest by construction: only free games can be published, and no page claims a
payment or a reward is live.

## Local service verification — 2026-11-28

The service itself has now been run for real, on this workstation, against a throwaway database and
throwaway credentials, reading the production node's **public ledger read-only** to confirm its chains
(#1 and #3 both answered `200`). Nothing was installed or started on a production host, no transaction was
signed or sent, and both games were configured record-only (`GAMES_GRID_PAYS=false`, `GAMES_CHESS_PAYS=false`).

| Evidence | Result |
|---|---|
| `ultranet-games check-config` | valid; bind `127.0.0.1:8095`, both games RECORD ONLY, owner key not held, wildcard allowlist refused with exit 1 |
| startup | `listening … origins=http://localhost:3000`, 24 workers, on 8095 |
| `GET /api/games/status` | `200`, `accepting`/`paying`, both game rules, `withdraw_min_units: 100` |
| `GET /api/games/explore` | `200`, `{"games":[],"economics":{…false}}` — the catalog is honest, nothing invented |
| `GET /api/games/explore/{unknown}` and `{malformed}` | `404 {"code":"not_found","message":"no such game"}` — identical, so an id cannot be probed |
| `OPTIONS /api/games/explore` (allowlisted origin) | `204`, `GET, OPTIONS`, `Accept`, `max-age 600`, no credentials |
| `OPTIONS` asking for `POST`, or from an unlisted origin | `403`, no `Access-Control-Allow-Origin` |
| graceful shutdown | `SIGINT → accept thread stopped → workers shut down`, in order |
| storefront against it (no interception) | `200` + empty state, `404` + "no such game", malformed id handled with **no request**, service stopped → unavailable with retry, service back → recovered without a reload |

What this does **not** prove: a populated catalog over a socket. Registering a game requires an AppChain
owner's signature, and no owner key was used. Populated responses are covered by the in-process HTTP tests
above, which run the real handlers against a fake chain rather than against production data.

The one remaining deployment dependency is unchanged and is *not* code: **the route is missing.** **Corrected
2026-12-03:** "the service is not installed on the host" was true when written and is not true now — the unit is
installed (Step 1), `/opt/ultranet-games/ultranet-games` is in place, and the service has been running on
`127.0.0.1:8095` since `2026-12-03T09:20:51Z` (`deploy/games-gate2/STEP3-EVIDENCE.md`). `/api/games/*` reaches the
node and answers `404` only because the proxy has no handler for it. See `docs/GAMES_MARKETPLACE.md` §4, the Design A
request in `deploy/games-gate2/STEP4B-APPROVAL-REQUEST.md`, and `deploy/Caddyfile.example` for the route.

### Corrections, 2026-12-03 — the Games route and the Records routing defect are two different things

Reading the installed `/etc/caddy/Caddyfile` read-only, and running Caddy **2.6.2** — the host's own version — locally
against a read-only copy of that file, established four things this document previously conflated.

**1. The Games route is missing.** `api.ultranetwork.cc` is a 12-line block:

```
api.ultranetwork.cc {
    reverse_proxy 127.0.0.1:8081 {
        import cloudflare-trusted-proxy
        header_up -CF-Connecting-IP  …
    }
}
```

No `@records`, no `/api/games/*` handler, no `/internal/*` handler, no `encode`. Everything falls through to the node,
which is why `/api/games/*` answers `404`. This is what Step 4 tried to change and stopped on, and what Step 4B
(Design A) is for.

**2. A Records routing defect exists and is separate.** `ultranet-records.service` is **active** on
`127.0.0.1:8096` (`MainPID=641137`) and answers `GET /api/games/g` with **`200`** — but no handler in the installed
Caddyfile routes `8096`, so those paths are proxied to the node:

| Path | node `:8081` | games `:8095` | records `:8096` |
|---|---|---|---|
| `/api/games/g` | `404` | `404` | **`200`** |
| `/api/games/registry/x` | `404` | `404` | `404` |
| `/api/records`, `/api/apps` | `404` | — | `404` |

Design A neither fixes nor worsens this: it excludes `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` from
the Games matcher with an explicit `not path`, so those paths keep reaching the node exactly as they do today. Restoring
`@records` → `8096` is a **second change**, with its own approval, its own window and its own edge verification.

**3. The obvious matcher is wrong in two directions, measured.** `handle /api/games/*` takes `/api/games/g` and
`/api/games/registry/*` away from the catch-all; a `not path /api/games/g*` glob takes `/api/games/grid/day` and
`/api/games/grid/answers` — real Games routes (`src/games/api.rs:456`, `:491`) — away from Games. Design A uses the
three exact records patterns and is correct on all 23 requests over 21 distinct paths (`STEP4B-EVIDENCE.md` §A.2).

**4. The cap status depends on the framing and the version — `413` is not wrong, it does not transfer.**
`VALIDATION-RESULTS.md` measured `413` under a **2.8.4** harness, and 2.8.4 answers `413` both for a `Content-Length`
body and for a chunked one. The host's **2.6.2** answers **`502`** for a `Content-Length` body and **`413`** for a
chunked one, with `Expect: 100-continue` making no difference. With a known length the upstream receives the request
plus exactly cap-many bytes before the abort; for a chunked body the byte count is **NOT VERIFIED**. Measured, both
versions, both framings: `deploy/games-gate2/STEP4B-EVIDENCE.md` §A.5.

### P1 release, 2026-12-06 — the deployed binary, the schema and the edge

**The service now runs the P1 release, and the edge reaches it.** Deployed inside the approved window on
2026-12-06: binary commit `d8f12fc599bc872492c0dcdd6a9d6813e522aef0`, SHA-256
`862fd470f463d2f5cb237f6b5000958cfc2ee221017cb1b659a339679d6428d8`, installed over
`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` (kept as the rollback copy under
`/root/gate2-backup/20261206T112617Z`). The new build's first start migrated the database **21 → 22**;
`PRAGMA integrity_check` answers `ok` on the live file, and the unit is `active`, `enabled`, `NRestarts=0`.

**Corrected against the host, 2026-12-06:** the Gate 2 website row above still carries two sentences that are no
longer true — that the origin answers `404` for `/api/games/*`, and that the host has no `ultranet-games` unit.
Measured from outside on 2026-12-06: `GET https://api.ultranetwork.cc/api/games/status` → **200** with the rules in
force, and `GET /api/games/explore` → **200**. The unit has been enabled since the enable step, so a reboot keeps
the service up. What the website gate still waits for is the storefront reading those routes, not the routes
existing.

**What the release does and does not change.** It carries the P2 implementation: signed `result` events,
`EventKind::Result`, schema 22's `wins.match_id`/`chain_id`, and the single transaction that writes a receipt, its
`evidence` binding and its reward together. Chess remains **record-only** — `/api/games/status` reports
`"pays": false` for it, the verifier registry holds **0** rows, and no reward or payout setting was edited. P3
(verifier registration and approval) has not been executed; `deploy/games-gate2/P3-READINESS.md` records what it
would need.

The full record, including every hash, the evidence index and the evidence that is deliberately not persisted, is
`deploy/games-gate2/P1-CLOSEOUT.md`.
