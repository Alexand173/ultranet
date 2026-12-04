# Approval material — publishing the Games storefront and Developer Portal

**`PREPARED — NOT APPROVED`.** This document prepares a decision. It authorises nothing, schedules nothing, and no
production state changed while it was written. It describes the local branch `tmp/games-publish-candidate` at **`b95fd0e`**,
which is `origin/main` (`f9ff4ba`) plus the three commits of §1.2, and it is itself the only file in this set that does not
ship: every path in §1.1 is part of the deployed site.

**Why a website change at all.** `main` has never carried the Games code, and `deploy-website.yml` builds `main`. That is
why `https://dashboard.ultranetwork.cc/games` answers the site's own `404` while every other route answers `200`.

## 1. Scope

### 1.1 The exact file set — 38 files, every one under `website/`

`git diff --name-only f9ff4ba..b95fd0e` returns **38** paths and **0** outside `website/`. The list below is the mechanical
output of that command, not a summary of it. `A` = added, `M` = modified.

**`website/` — 2**

| File | | What it does |
|---|---|---|
| `website/.env.example` | M | Documents the two empty public bases and `GAMES_API_ORIGIN` that make the portal same-origin. No secrets, no local values. |
| `website/next.config.mjs` | M | Two rewrites to `GAMES_API_ORIGIN`: `/api/games/:path*` and, alone, `/api/appchain/overview`. No other API path is proxied. |

**`website/scripts/` — 2**

| File | | What it does |
|---|---|---|
| `website/scripts/a11y-scan.mjs` | M | Resolves a real catalogue id for the detail route instead of guessing, and reports the not-found fallback explicitly rather than passing silently. |
| `website/scripts/routes.mjs` | M | Adds `/games` and `/games/developers` to the scanned route list. |

**`website/src/app/games/` — 3**

| File | | What it does |
|---|---|---|
| `website/src/app/games/page.tsx` | A | The storefront: hero, shelves, catalogue grid, all derived from `/api/games/explore`. |
| `website/src/app/games/[gameId]/page.tsx` | A | The game detail route, dynamic, including its not-found state. |
| `website/src/app/games/developers/page.tsx` | A | The Developer Portal route; renders `DevelopersPortal` with its metadata. |

**`website/src/components/games/` — 4**

| File | | What it does |
|---|---|---|
| `website/src/components/games/GameCard.tsx` | A | One catalogue card: hosting model, verification, ULTRA model wording from the API's own flags. |
| `website/src/components/games/GameCover.tsx` | A | Generated deterministic cover art per game, no remote images. |
| `website/src/components/games/GameDetail.tsx` | A | The detail page: description, hosting endpoint, launch rules, observation state. |
| `website/src/components/games/GamesCatalog.tsx` | A | The catalogue surface: search, genre chips, shelves, empty and unavailable states, retry. |

**`website/src/components/games/portal/` — 3**

| File | | What it does |
|---|---|---|
| `website/src/components/games/portal/DevelopersPortal.tsx` | A | The portal shell: twelve steps, progress, gating, and the wallet-held-key flow. |
| `website/src/components/games/portal/portal-context.tsx` | A | Portal state: the AppChain overview read, wallet session, catalogue reads keyed by session, chain ownership verdict. |
| `website/src/components/games/portal/PortalUi.tsx` | A | The portal's own primitives: step frame, callouts, field problems, copy actions. |

**`website/src/components/games/portal/steps/` — 5**

| File | | What it does |
|---|---|---|
| `website/src/components/games/portal/steps/CatalogSteps.tsx` | A | Steps 03–06: register the listing, hosting, SDK, events. |
| `website/src/components/games/portal/steps/IdentitySteps.tsx` | A | Steps 01–02: create or restore the wallet, then choose the AppChain the wallet owns. |
| `website/src/components/games/portal/steps/MonitorStep.tsx` | A | Step 12: read the catalogue, the audit trail and the public route together. |
| `website/src/components/games/portal/steps/ReferenceSteps.tsx` | A | Step 07: the token model declaration. |
| `website/src/components/games/portal/steps/VerifierSteps.tsx` | A | Steps 08–11: verifier submission, published vectors, anchoring notice, publish and withdraw. |

**`website/src/components/ui/` and `website/src/components/wallet/` — 2**

| File | | What it does |
|---|---|---|
| `website/src/components/ui/Navbar.tsx` | M | Adds `GAMES` to the site navigation. |
| `website/src/components/wallet/WalletSessionProvider.tsx` | M | Exposes the wallet session the portal signs in with. |

**`website/src/lib/` — 17**

| File | | What it does |
|---|---|---|
| `website/src/lib/appchains.ts` | M | Reads the overview through `APPCHAIN_API_BASE_URL` instead of `API_BASE_URL`. |
| `website/src/lib/links.ts` | M | Adds `APPCHAIN_API_BASE_URL`; `GAMES_API_BASE_URL` already existed. `API_BASE_URL` is untouched. |
| `website/src/lib/ultra-wallet.ts` | M | The browser-held key: encrypt/decrypt, session unlock, idle lock. |
| `website/src/lib/games.ts` | A | The public catalogue read and normalisation (`explore`, `explore/{id}`). |
| `website/src/lib/games.types.ts` | A | Types for the catalogue payloads. |
| `website/src/lib/games-transport.ts` | A | The one transport: `gamesGet`/`gamesPost`, timeouts, error shapes, session header. |
| `website/src/lib/games-session.ts` | A | Owner session: challenge, verify, logout, expiry, sign-out. |
| `website/src/lib/games-portal.ts` | A | Owner reads (catalogue by chain, game, audit) and the two writes (catalogue, verifier). |
| `website/src/lib/games-portal.types.ts` | A | Types for the owner reads. |
| `website/src/lib/games-admin.ts` | A | Field validation, digests, nonce and timestamp helpers for signed writes. |
| `website/src/lib/games-admin-signing.ts` | A | The signing contract per operation: what is signed, in what order, as what. |
| `website/src/lib/games.test.ts` | A | 30 tests: catalogue normalisation and the empty/unavailable states. |
| `website/src/lib/games-session.test.ts` | A | 12 tests: challenge, verify, expiry, logout. |
| `website/src/lib/games-portal.test.ts` | A | 30 tests: owner reads and the two writes, including refusal shapes. |
| `website/src/lib/games-owner-reads.test.ts` | A | 6 tests: the session-bearing reads and their URLs. |
| `website/src/lib/games-admin.test.ts` | A | 25 tests: validation and digests. |
| `website/src/lib/games-admin-signing.test.ts` | A | 15 tests: the signing contract. |

**Count check:** 2 + 2 + 3 + 4 + 3 + 5 + 2 + 17 = **38**.

### 1.2 The three commits, in order

| # | Commit | What it is |
|---|---|---|
| 1 | **`1f7b513`** | The Games website tree taken from the local `feat/games-marketplace` (`3fd4091`) and applied on top of `origin/main`. Not the two pushed commits `c0b8bcb`/`119d073`: at that revision `/games/developers` was a static page, and the interactive portal arrived later. |
| 2 | **`748080b`** | The same-origin rewrite for `/api/games/*` — the portal's reads, session and writes. Measured: no preflight, and a 2 162 688-byte body arrives whole. |
| 3 | **`b95fd0e`** | The same-origin read of `/api/appchain/overview`, which the portal needs to choose a chain. |

### 1.3 Explicitly not in scope

* the other **144** commits of `feat/games-marketplace` — no Rust, no `src/games`, no `src/bin`, no deploy runbooks, no `docs/`;
* any Grid or Chess change outside this candidate — none is touched by it;
* any API service change: the Games and Records binaries are untouched, and **`src/games/cors.rs` is not modified**;
* `/etc/caddy/Caddyfile` — the routing that makes `/api/games/*` reach the service went live under Retry 4 and is unchanged;
* production configuration of any service, unit, credential or database;
* any push, merge or deployment. This document describes a candidate, not an act.

## 2. The Cloudflare rule this deployment depends on

**Why it is required.** `src/games/api.rs:38` states that the service does **not** stop abuse — "which is the job of the caps,
the chain-presence rule and **the proxy's rate limits**". Once the portal's writes go through the Next server, the API origin
sees one address for all of them. Without a rule on the site hostname, the edge stops distinguishing clients, and that is a
weakening, not a deployment detail.

| Item | Value |
|---|---|
| Zone | `ultranetwork.cc` |
| Scope expression | `http.host eq "dashboard.ultranetwork.cc" and starts_with(http.request.uri.path, "/api/games/")` |
| Counting characteristic | **Source IP** — Cloudflare sees the real client before the Next proxy |
| Request method | `POST` — the service registers 9 POST and 8 GET handlers and no PUT/DELETE/PATCH (`src/games/api.rs`), so every write is counted and none bypasses the rule. Reads are deliberately outside it. |
| Requests per period | **`60`** |
| Period | **`60 seconds`** |
| Action | Block |
| Mitigation duration | **`60 seconds`** |
| Rate Limiting rules on `api.ultranetwork.cc` | **none**: the zone carries no Rate Limiting rule, so direct API clients are left exactly as they are — this rule adds a guard on the site hostname only |
| CORS | **not changed** by this rule or by this deployment |

**How the numbers were chosen.** There is nothing to mirror: the zone carries no Rate Limiting rule for
`api.ultranetwork.cc`, and `deploy/CLOUDFLARE_RULES.md` documents only a cache-bypass rule for that host. The faucet's
values stay reference-only:

| Faucet precedent — reference only, not a decision | Value |
|---|---|
| Faucet claim write | `3` requests / `10` minutes, source IP, block, `30`-minute mitigation |
| Faucet polling read | `60` requests / minute, source IP, block, `10`-minute mitigation |

The Games portal is a multi-step, signed, session-bearing flow: too tight a limit breaks a legitimate publish, too loose a one
does nothing. The three numbers therefore come from the portal's own write surface, measured in this repository:

| Measured input | Value |
|---|---|
| POST routes the portal uses | 8 — challenge, verify, logout, register, update, deployment, publish, verifier submission |
| POSTs one sign-in costs | 2; the session token lasts one hour and has no refresh |
| Realistic ceiling for one active developer | about 5 POSTs per minute, nearly all of them `deployment` iterations |
| What the rule exists to stop | a script or a runaway loop — 10 or more POSTs per second |
| Largest body the service accepts | 32 KB (`MAX_JSON_BODY_BYTES`), so the rule bounds request count, not bandwidth |

60 per 60 seconds sits twelve times above the realistic ceiling and ten times below loop behaviour. Counting is by Source IP,
so the budget is shared by developers behind one NAT; the figure still leaves room for five to ten of them. Mitigation is 60
seconds: long enough that a loop makes no progress, short enough that a developer who trips it is not locked out of the flow.
Raising any of the three is a single cell.

**Decision.** Taken on 2026-12-04: 60 requests / 60 seconds, Source IP, POST only, `auth/*` stays inside the scope because the
challenge is the only unauthenticated POST and signing in costs two requests. **Applying the rule remains separately gated
and is not done by this document.**

**How the rule is tested, once applied.** From two different client addresses, `POST /api/games/catalog` with a deliberately
invalid body: the first must pass until its allowance is spent and then receive `429`, while the second keeps working. Then the
same request directly against `https://api.ultranetwork.cc/api/games/catalog`, to record the baseline for direct clients — no
rate-limit rule exists on that host today, so the run documents what the edge does without one. **No test creates a
registration or a transaction**: every request is a body the service refuses at deserialization.

## 3. Production environment

| Variable | Value | Read by |
|---|---|---|
| `NEXT_PUBLIC_GAMES_API_BASE_URL` | **empty** | browser bundle, via `website/src/lib/links.ts` |
| `NEXT_PUBLIC_APPCHAIN_API_BASE_URL` | **empty** | browser bundle, via `website/src/lib/links.ts` |
| `GAMES_API_ORIGIN` | `https://api.ultranetwork.cc` | `website/next.config.mjs`, at build time |

**All three are build-time configuration.** `NEXT_PUBLIC_*` values are inlined into the client bundle at `next build`; setting
them on the server afterwards changes nothing. An empty value is meaningful, not absent: it makes the browser request
`/api/games/...` on its own origin.

**The gap is closed in the working tree, not yet in a commit.** `deploy-website.yml` used to run `npm ci --include=dev` and
`npm run build` with **no `NEXT_PUBLIC_*` injection**, and `website/.env.local` is not in the repository: a CI build then left
both bases unset, `links.ts` fell back to `API_BASE_URL`, and the bundle pointed the browser at `https://api.ultranetwork.cc`
again — cross-origin, with the portal's writes failing exactly as before. The three values are now in the `env:` block of the
**Build website** step (option B), the smaller and safer of the two:

| Choice | Why |
|---|---|
| **B — `env:` on the build step** | **adopted**: three lines in a step that already exists; `process.env` outranks every env file, so a stray `.env.local` on a runner cannot silently override it, and an env file that fails to load cannot silently drop the values |
| A — tracked `website/.env.production` | **rejected**: needs a `.gitignore` exception, and a file that fails to load degrades silently to the cross-origin fallback |

The edit is in the working tree on `tmp/games-publish-candidate` and **is not committed**. Until it is committed and built, a CI
build still leaves both bases unset.

## 4. Post-deploy procedure — in this order, recording each result

Nothing below is run by this document.

1. **New `BUILD_ID`.** `cat /opt/ultranet/website/.next/BUILD_ID` on the host. It must differ from **`DY6exNjF0kuE8myPiZJRm`**
   (the build live since 2026-11-23).
2. **Manifests carry the routes.** In `/opt/ultranet/website/.next/server/app-paths-manifest.json` the entry count must go
   **21 → 24**, and `/games/page`, `/games/developers/page` and `/games/[gameId]/page` must be among the entries.
   `routes-manifest.json` is **not** the file to read: on Next 15.5.21 it carries no page list at all (measured on a local
   build with the same env: no `pages` key, 24 entries in the app-paths manifest instead). `.next/server/app/games/` must exist.
3. `GET https://dashboard.ultranetwork.cc/games` → **`200`**.
4. `GET https://dashboard.ultranetwork.cc/games/developers` → **`200`**, and the page renders the twelve-step portal, not the
   old static "Publish a game" page.
5. **`GET /games/<a real published id>`** → the detail page renders that game. **`/api/games/explore` returns `"games":[]`
   today**, so no real id exists yet: until a game is published this row is recorded **`NOT TESTED`**, and a made-up id must
   not be cited as evidence that details work — it proves only the not-found state.
6. `GET https://api.ultranetwork.cc/api/games/explore` with `Origin: https://dashboard.ultranetwork.cc` → `200` **with**
   `access-control-allow-origin: https://dashboard.ultranetwork.cc`, unchanged by this deployment.
7. `GET https://dashboard.ultranetwork.cc/api/appchain/overview` → **`200`**, and in the browser's Network panel the request
   goes to the dashboard origin with no cross-origin call and no failed request.
8. **Portal flows**, with a real wallet session: sign in (challenge → verify), read the catalogue for a chain, submit a
   catalogue write, submit a verifier, then confirm the expected refusals — `401` without a session and `429` at the limit.
   Any write that creates real state needs its own approval; a refusal shape does not.
9. **No preflight.** In the Network panel, the portal's `/api/games/*` and `/api/appchain/overview` requests must show **zero**
   `OPTIONS` entries.
10. **The limit distinguishes clients.** Repeat the two-address test of §2 against the deployed site, and re-check that direct
    `api.ultranetwork.cc` traffic still meets the pre-existing rule.
11. `GET https://api.ultranetwork.cc/api/records/status` → `200`; the Records route from the V3 run is unaffected.
12. **Record** every result above with its timestamp and the new `BUILD_ID`, in one place, before any of it is called passed.

## 5. What this document does not establish

* that publishing makes a game appear — the catalogue is empty, and an empty catalogue is data, not a defect;
* that the portal's writes are exercised end to end in production — step 8 needs a wallet, and a state-changing write needs its
  own approval;
* that the Cloudflare rule is correct — its numbers are unconfirmed by construction;
* that the CI build will produce same-origin bundles — §3's gap is open until one of its two options is approved;
* that Gate 2 completes — this closes the storefront and portal half; the routing half is already live.

## 6. Gates that must pass before this is approved

| Gate | Result on the candidate |
|---|---|
| `npm ci && npm run build` | passed; local `BUILD_ID HE0ARfWwtHBDvt_1fo1Ga` |
| `npm test` — 263 tests | passed, 22 files |
| `npm run lint` | passed, no findings |
| `npm run a11y` against a local server | 21 routes, 0 violations |
| `npm run hydration` in **dev** mode | 20 routes, 0 messages; a production build proves nothing here |
| Same-origin proof: no `OPTIONS`, 2 162 688-byte body whole, `x-wallet-session` intact, `401`/`429` intact | passed locally |
| `git diff --check` | clean |
| Untouched by the candidate | `src/games/cors.rs`, Caddy, Cloudflare, every unit and credential |
