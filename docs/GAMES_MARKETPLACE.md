# The game marketplace: hosting models, publication and ULTRA utility

This describes what exists in the tree today. Where something is specified but not built, it says so; the
live release gates in `docs/GAMES_LIVE_RELEASE_GATES.md` record the same facts as gates. The wire contract
for talking to an owner's server — authentication, probing, timeouts, availability states — is
`docs/GAMES_MARKETPLACE_CONTRACT.md`.

The marketplace is an extension of the **existing** AppChain-bound catalog (`src/games/catalog.rs`). No
parallel game identity, registry or result path was introduced.

## 1. Two hosting models

| | `ultranet_hosted` | `owner_hosted` |
|---|---|---|
| Where the game runs | infrastructure UltraNet operates | the owner's own server, cloud or provider |
| Endpoint | none; a non-empty endpoint is **refused** | required: an `https` URL on a public domain |
| Who administers it | the current L1 owner of its AppChain | the same |
| How results are judged | the approved deterministic module | the same module — hosting is not verification |

The hosting model is a location, not a privilege. It changes no verification rule, no reward rule and no
fee. `switching_hosting_model_does_not_change_how_results_are_judged` in `src/games/tests.rs` proves the
switch leaves `validation_scheme` and `publication` exactly as they were.

### Endpoint rules (`catalog::check_endpoint`)

Accepted: `https://` only, a fully qualified public domain, optional path, optional port.

Refused, each with its own message: plain `http`, a bare hostname, credentials in the URL, a query string,
a fragment, a port outside 1–65535, an **IP literal** (v4 or bracketed v6), `localhost`, `.local`,
`.internal`, `.localdomain`, `.home.arpa`, `.intranet`, and anything over 300 characters.

Rejecting every IP literal is deliberate: it removes the whole class of SSRF bypasses (decimal, octal,
IPv6-mapped) without enumerating private ranges that change.

## 2. Register, configure, publish

Three owner-signed operations. Authority is the ledger's current owner of the game's AppChain, read on
every action — not the registrant, not a wallet session, not the admin bearer token.

| Step | Route | Digest |
|---|---|---|
| Register | `POST /api/games/catalog` | `UltraNet/game-admin/v1` |
| Configure | `POST /api/games/catalog/{game_id}/deployment` | `UltraNet/game-admin/v2` |
| Publish / withdraw | `POST /api/games/catalog/{game_id}/publish` | `UltraNet/game-admin/v2` |

`v1` and `v2` are separate domains on purpose: the fields differ, and mixing them would let a signature for
one shape verify against the other.

```
v2 digest = SHA3-256("UltraNet/game-admin/v2"
                     || lp(action)            "configure" | "publish"
                     || u32le(chain_id)
                     || lp(game_id)
                     || lp(hosting_model)     the final values; "" where the action does not use a field
                     || lp(endpoint)
                     || lp(category)
                     || lp(token_model)
                     || lp(published)         "true" | "false" for publish
                     || lp(nonce)             16-64 lowercase hex, fresh
                     || u64le(timestamp))     within 300 s of the server
lp(x) = u32le(len) || bytes
```

A signed request works once: its digest is stored with a `UNIQUE` constraint in the same transaction as the
change. Category and token model are **required** fields rather than defaulted ones, so a signer always
knows exactly which bytes it signed.

## 3. Publication is the catalog

`published_at` is a column, not a fourth status. Status answers *may this game operate?*; publication
answers *is it in the catalog?* Both are checked on every public read.

An owner-hosted game has a third, separate question — *is the owner's server answering?* — and it is
answered by observation, not by configuration. `endpoint_status` is `unknown` until something asks the
endpoint, and publication does not depend on it: an unavailable game keeps its listing, and every public
page withholds the launch control rather than offering a link that goes nowhere. See
`docs/GAMES_MARKETPLACE_CONTRACT.md`.

Publishing is refused, naming the reason, when:

- the game is `disabled`;
- it is `owner_hosted` with no endpoint;
- its `token_model` is anything but `none` and its `validation_scheme` is not `verified_adapter`.

The last rule is the money rule: **a game that declares any ULTRA utility cannot be offered to players until
an approved deterministic module judges its results.** Nothing can currently satisfy it, because no adapter
approval route is open (`platform_approve_adapter` exists in the service layer only), so in practice only
free games can be published today. That is the intended fail-closed state, not an oversight.

A *published* game cannot be configured into a state it could not have been published in — the change is
refused with "unpublish it first". The check and the write share one transaction, so a concurrent
publication cannot slip between them.

## 4. The public surface

| Route | Returns |
|---|---|
| `GET /api/games/explore?category=&q=` | published **and active** games, newest first |
| `GET /api/games/explore/{game_id}` | one of them, wrapped with the deployment's economics |

The public view (`catalog::PublicGame`) is narrower than `CatalogGame`: no registrant address, no adapter
reference, no policy reference, no reason code. A catalog page needs none of them. It does carry
`endpoint_status`, `endpoint_checked_at` and `endpoint_source`, because a page that shows a launch button
without saying whether the server answered would be asserting something nobody checked.

The storefront at `/games` is built only from those fields: a featured hero and rail, four shelves that are
each one field (Recently added, Verified results, Owner-hosted, Free to play), a filter panel over genre,
hosting, ULTRA entry, ULTRA rewards, verification and recency, and the full catalog grid. There is no
"popular" ranking, because no play count, rating or price exists to rank by — a shelf that claimed one would
be the single thing this marketplace must not do.

**Covers are generated, not supplied.** The contract has no artwork URL, so each game's cover is drawn from
its id and genre: stable per game, distinct between games, and abstract rather than a fabricated screenshot.
Owner-supplied artwork is the obvious next field for the deployment digest, and the developer page says so.

### Deployment dependency: publishing the catalog

The storefront reads the catalog over HTTPS in the browser, through `NEXT_PUBLIC_API_BASE_URL`
(`src/lib/links.ts`). `NEXT_PUBLIC_GAMES_API_BASE_URL` is an optional override for a deployment that
publishes the games service under its own origin; it defaults to that API origin, so nothing is configured
twice and no second value has to be kept in step.

Three things must be true of a deployment before `/games` can show anything. As of 2026-11-28, **none of
them is true of production**, and the page correctly renders "Catalog unavailable":

1. **The service is installed and running.** `deploy/ultranet-games.service` plus
   `docs/runbooks/games-service.md`; it listens on `127.0.0.1:8095`.
2. **The reverse proxy publishes it.** A `/api/games/*` handler to `127.0.0.1:8095` in the edge
   configuration (`deploy/Caddyfile.example`). Without one, `/api/*` falls through to the node, which has no
   such route, and the browser gets `404`.
3. **The browser is allowed to read it.** If the site and the API share an origin, nothing is needed.
   If they do not, set `GAMES_CORS_ORIGINS=<the site's origin>` in `games.env`; the service then answers the
   preflight and adds `Access-Control-Allow-Origin` to the three public GET routes only. The allowlist is
   empty by default, refuses a wildcard at startup, and never sends `Access-Control-Allow-Credentials` —
   the owner view, the wallet, withdrawals and result submission are not cross-origin readable at all. See
   `docs/runbooks/games-service.md` §3.1.

Until then the page is not lying: an unavailable catalog is shown as unavailable, with the reason and a
retry, and no game is invented to fill it.

The ownership view — `GET /api/games/catalog`, `/{game_id}` and `/{game_id}/history` — lists unpublished and
disabled games, because an owner must be able to see their own drafts. It is **not public**, and it never was
meant to be: it carries the registrant's address and the internal adapter and policy references, so it requires
a wallet session (`X-Wallet-Session`) and answers only for the chains that wallet holds **now**, according to
the L1 ledger — the same authority a signed change is checked against.

| Request | Answer |
|---|---|
| no session, an expired session, a revoked session | `401 auth_required` |
| the wallet holds the chain | `200`, drafts and disabled games included |
| the wallet does not hold the chain | `200` with a shorter list; `404` for one game or its history, so a stranger is not told an id exists |
| the ledger cannot be read | `503 chain_unavailable`, never an empty catalog |

The wallet is resolved from the session and never from a request parameter, and `chain_id` filters rows
without proving anything about them. When a chain changes hands on L1, its owner view moves with it and the
former owner loses it on their next request.

### Economics travel with the data

Both responses carry:

```json
{ "economics": { "entry_payments_enabled": false, "rewards_enabled": false } }
```

Hard-coded false in this build (`api::catalog_economics`). The UI reads the flags instead of assuming them,
so the day the platform enables a flow the wording follows without a page change — and today no page can
claim a flow is live.

## 5. ULTRA utility models

| `token_model` | Meaning | Publishable today |
|---|---|---|
| `none` | free to play | yes |
| `entry` | ULTRA to enter a match or tournament | no, until a verifier is approved |
| `reward` | ULTRA for a verified win | no, until a verifier is approved |
| `entry_and_reward` | both | no, until a verifier is approved |

Declaring a model is configuration and moves no money. No entry payment exists in code: no charge, no
escrow, no prize pool, no refund path. The pool machinery (`pools.rs`, `pool_payouts.rs`) can fund and pay a
game's own pool and is exercised by tests, but it has no HTTP route and no caller outside tests, so a
catalog game cannot be paid today.

## 6. What is not built

Stated plainly, because each is a release gate rather than a detail:

1. **Owner-hosted results ingestion.** The platform now probes an owner-hosted endpoint and accepts a signed
   availability report (see `docs/GAMES_MARKETPLACE_CONTRACT.md`), so liveness is real. What does *not*
   exist is the reverse flow for results: a third-party codebase has no way to submit a match, so an
   owner-hosted game still cannot earn anything. Its availability is known; its results are not.
2. **UltraNet-hosted runtime.** No build publication, version pinning, isolation, resource limits or
   rollback. The catalog can describe such a game; the platform cannot run one.
3. **A hosted management surface.** There is now a browser portal — `/games/developers`, twelve steps from
   the wallet to publication — which signs every change with a key held in the page and sends only a public
   key and signature (`website/src/lib/games-admin.ts`). What does *not* exist is a deployment that serves it:
   `/api/games/*` answers 404 on the production origin, so the portal is exercised against a local service
   only. The owner-side CLI (`ultranet-game-dev catalog-register | deploy | publish`) remains the client that
   works today, and Android still exposes neither.
4. **Catalog results ingestion.** `reserve_reward*` has no production caller, so a catalog game's results
   cannot currently earn anything even if it were verified.
5. **Android.** The app's Games screen is unchanged; it does not read `/api/games/explore`.

## 7. Data and compatibility

Schema step 9 adds five columns and one index, additively; step 10 adds four more columns and one index for
what has been observed about an endpoint. Both are **idempotent**: SQLite has no `ADD COLUMN IF NOT EXISTS`,
so each column is added only when `PRAGMA table_info` does not list it. Table creation is guarded a
different way: the database carries a schema version, a step runs only when the stored version is below
it, and only the meta table itself uses `CREATE TABLE IF NOT EXISTS`. The migration tests simulate an
older database by migrating fully and then dropping later tables or columns, and a non-idempotent step
fails that reopen. One direction is not supported: an **older binary refuses a newer database** rather
than misreading it, so a rollback needs the database that matches the binary it rolls back to.

Existing rows keep `ultranet_hosted`, `other`, `none` and `published_at IS NULL`, which is exactly the
state of a game that was registered and never published — and step 10 gives every existing game
`endpoint_status = 'unknown'`, which is the truth: nobody had asked yet.
