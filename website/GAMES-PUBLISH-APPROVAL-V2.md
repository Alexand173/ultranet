# Approval material V2 — publishing the Games storefront and Developer Portal

**`PREPARED — NOT APPROVED`.** This document prepares a decision. It authorises nothing, schedules nothing, and no
production state changed while it was written. It describes the local branch `tmp/games-publish-candidate` at
**`b4a7f21`**, and it **supersedes** `website/GAMES-PUBLISH-APPROVAL.md` (V1), which stays byte-identical
(blob `2af1ee4d…beaf665`) and must not be granted against: V1 describes `b95fd0e`, two commits behind, and five of its
statements are no longer true.

## 0. What V2 corrects, and where each fact comes from

| V1 said | What is true at `b4a7f21` | Evidence |
|---|---|---|
| "38 files, every one under `website/` … 0 outside `website/`" | **43** files: the 38 of V1 §1.1, plus **5** — of which **1 is outside `website/`** | `git diff --name-only f9ff4ba..b4a7f21` → 43 |
| "describes … at `b95fd0e`", "the three commits of §1.2" | **5** commits, head **`b4a7f21`** | `git log --oneline f9ff4ba..b4a7f21` |
| §3: "the edit is in the working tree … and is not committed. Until it is committed and built, a CI build still leaves both bases unset." | **committed as `572339c`**; a CI build now inlines the three values | `git show 572339c -- .github/workflows/deploy-website.yml` |
| §2: "the zone carries no Rate Limiting rule"; "Rate Limiting rules on `api.ultranetwork.cc`: **none**" | a **temporary** rule is **live, and is not the designed one** — §2.1 | verified 2026-12-05 with `tools/verify/test-cf-rules.mjs`, `pair` / `spend` / `recover` |
| §2: "How the rule is tested … **From two different client addresses**" | one egress address is available; per-client isolation **cannot be shown from here** — §2.3 | §2.3 |
| §6: `npm run a11y` "**21** routes, 0 violations" | **27** routes × **2** viewports = **54** scans, 0 violations | commit `b4a7f21` |

## 1. Scope

### 1.1 The exact file set — 43 files, one outside `website/`

V1 §1.1's 38 paths are unchanged and still describe the storefront, the portal and their tests. Five paths are added:

| File | Commit | What it does |
|---|---|---|
| `.github/workflows/deploy-website.yml` | `572339c` | `env:` on the **Build website** step: the two public bases set to the empty string and `GAMES_API_ORIGIN`. Without it the bundle falls back to `API_BASE_URL` and the portal is cross-origin again. |
| `website/GAMES-PUBLISH-APPROVAL.md` | `572339c` | V1 of this document. Documentation; it is not served. |
| `website/scripts/generate-whitepaper.mjs` | `b4a7f21` | Numbers each generated table so it can carry a keyboard-reachable region: sixteen whitepaper tables scrolled without being focusable on mobile (`scrollable-region-focusable`). |
| `website/src/app/docs/trusted-execution/page.tsx` | `b4a7f21` | The same fix for the TFHE command strip, which had the same violation. |
| `website/src/app/not-found.tsx` | `b4a7f21` | The default `404` rendered no `<main>`: `landmark-one-main`, three `region` failures and a skip link pointing nowhere. |

The single path outside `website/` is the workflow. Nothing else outside `website/` is in the change: no Rust, no
`src/games`, no `src/bin`, no `deploy/`, no `docs/`.

### 1.2 The commits, in order

| # | Commit | What it is |
|---|---|---|
| 1 | **`1f7b513`** | The Games website tree from the local `feat/games-marketplace` applied on `origin/main` (`f9ff4ba`). |
| 2 | **`748080b`** | The same-origin rewrite for `/api/games/*`. |
| 3 | **`b95fd0e`** | The same-origin read of `/api/appchain/overview`. |
| 4 | **`572339c`** | The CI env injection of §3, and V1 of this document. |
| 5 | **`b4a7f21`** | The accessibility gate: 27 routes, both viewports, and the four defects it found fixed. |

### 1.3 Explicitly not in scope

* any API change: `src/games/cors.rs` is untouched, and the Games and Records binaries are not rebuilt;
* `/etc/caddy/Caddyfile` — the Games (Retry 4) and Records (V3) routing is live, passing, and unchanged by this deploy;
* any Cloudflare change — §2 describes the rule as it is, not as this document would have it;
* any production configuration, unit, credential, database, owner, fee, reward or payout;
* any push, merge or deployment committed by this document.

## 2. Cloudflare, as it actually is on 2026-12-05

### 2.1 A temporary rule is live, and it is not the designed rule

| | **In force now — temporary** | Designed, **not applied** |
|---|---|---|
| Expression | `starts_with(http.request.uri.path, "/api/games/")` | `http.host eq "dashboard.ultranetwork.cc"` **and** the path **and** `POST` |
| Host scope | **every host in the zone** matching the prefix, `api.ultranetwork.cc` included | the site hostname only |
| Method scope | **every method**, `GET` included | `POST` only |
| Threshold | **10 requests / 10 seconds** | 60 / 60 s |
| Characteristic | Source IP (`ip.src`) | Source IP |
| Action / mitigation | Block / **10 s** | Block / 60 s |

Consequences today: a page load on the portal is a `GET /api/games/explore` **and counts**; several tabs, or a QA run
against the production host, consume the same 10; and direct API clients share a limit that the design deliberately
left them without. The rule in the left column was in force on 2026-12-05, when it was exercised; the decision of
2026-12-04 is the right-hand column, and it remains unapplied.

### 2.2 What has been verified about it

`tools/verify/test-cf-rules.mjs` — **local, not committed** — sends `POST /api/games/catalog` with the body `{}`, which
the service refuses at deserialization, so no run can create a registration.

| Mode | Result on 2026-12-05 |
|---|---|
| `pair` — 2 requests | passed: both reached the service (`404`), neither refused |
| `spend` — 20 requests in one window | passed: the first **10** reached the service, the next **10** were refused `429` / error `1015` |
| `recover` — 2 requests, 12 s later | passed: the block lifted on its own |

### 2.3 What that verification does not establish

* **not the designed rule.** `60 / 60 / POST-only / site hostname` is unexercised, because it is not applied. A pass
  above must never be cited for it;
* **not per-client isolation.** Proving that one address can be blocked while another keeps working needs a second
  egress address. Only one is available, so V1 §2's two-address test is **not runnable from here**, and the check stays
  open;
* **not the threshold as a value.** Requests are fast enough to straddle the 10 s window; the script reports the first
  refusal and refuses to assert an exact count;
* **not a registration.** `pair` passing means the edge did not refuse two writes. Nothing more.

### 2.4 What it means for this deployment

The site hostname is already covered, so the portal's writes are behind a rate limit on the day it is published —
cruder than designed (all methods, 10 per 10 s) and **not the rule the approval was written for**. Applying the
designed rule remains a separate, ungranted change; nothing in this document grants it, and deploying must not be read
as approving it.

## 3. Production environment

| Variable | Value | Read by |
|---|---|---|
| `NEXT_PUBLIC_GAMES_API_BASE_URL` | **empty** | browser bundle, via `website/src/lib/links.ts` |
| `NEXT_PUBLIC_APPCHAIN_API_BASE_URL` | **empty** | browser bundle, via `website/src/lib/links.ts` |
| `GAMES_API_ORIGIN` | `https://api.ultranetwork.cc` | `website/next.config.mjs`, at build time |

All three are build-time. They are **committed** in `572339c`, in the `env:` block of the **Build website** step;
`website/.env.example` documents the same three values, and `process.env` outranks any env file a runner might carry.
An empty value is meaningful: it makes the browser call this site's own origin, and the rewrite carries the request
server-side.

## 4. Post-deploy procedure — in this order, recording each result

Nothing below is run by this document.

1. **New `BUILD_ID`** — `cat /opt/ultranet/website/.next/BUILD_ID`; it must differ from the last recorded
   `DY6exNjF0kuE8myPiZJRm`.
2. **The routes are in the build** — `.next/server/app-paths-manifest.json`: entry count **21 → 24**, with
   `/games/page`, `/games/developers/page` and `/games/[gameId]/page` among them, and `.next/server/app/games/`
   present. `routes-manifest.json` is not the file to read: on Next 15.5.21 it carries no page list.
3. `GET https://dashboard.ultranetwork.cc/games` → **`200`**.
4. `GET …/games/developers` → **`200`**, and the page renders the twelve-step portal, not the old static page.
5. `GET …/games/<a real published id>` → the detail page. **`/api/games/explore` returns `"games":[]` today**, so no
   real id exists: record this row **`NOT TESTED`**. A made-up id proves only the not-found state.
6. `GET https://api.ultranetwork.cc/api/games/explore` with `Origin: https://dashboard.ultranetwork.cc` → `200` **with**
   the allow-origin header, unchanged by this deployment.
7. `GET …/api/appchain/overview` → **`200`**, same-origin in the Network panel, no cross-origin call.
8. **Portal flows**, with a wallet session: sign in, read the catalogue for a chain, then confirm the refusals —
   `401` without a session. A write that creates state needs its own approval; a refusal shape does not.
9. **No preflight** — zero `OPTIONS` for `/api/games/*` and `/api/appchain/overview`.
10. **The limit refuses, from this egress** — run `node tools/verify/test-cf-rules.mjs --mode pair` against the deployed
    site (no budget spent) and, if the IP is quiet, `--mode spend --acknowledge-shared-ip`. Record the refusal and the
    recovery. **Per-client isolation stays `NOT PROVEN`** (§2.3): one egress address cannot demonstrate it, and the row
    must say so rather than claim the designed rule.
11. `GET https://api.ultranetwork.cc/api/records/status` → **`200`**; the Records route is unaffected.
12. **Record** every row with its timestamp and the new `BUILD_ID`, in one place, before any of it is called passed.

## 5. What this document does not establish

* that publishing makes a game appear — the catalogue is empty, and that is data, not a defect;
* that the portal's writes work end to end in production — step 8 needs a wallet and, for state, its own approval;
* that the designed Cloudflare rule is correct or applied — §2.1; the temporary rule is neither;
* that the deployment is same-origin for real until step 7 is measured on the deployed build — the env is committed and
  CI builds with it (`572339c`), but only the build that ships proves the bundle;
* that Gate 2 is complete — routing is live and passing; an **audit of what the two services return** is not part of it
  (`deploy/games-gate2/GATE2-STATUS.md` §3);
* **that UltraNet is LIVE.** UltraGrid is replayed and verified by the server; **Ultra Chess is report-only**
  (`src/games/rules.rs`: results come from the phone, the server cannot replay them, and a recorded chess win is
  `verified: false`; paying for chess is off by default behind `GAMES_CHESS_PAYS`). An approved deterministic
  verification for Chess does not exist, so the LIVE criterion that requires one for both games is **not met** by
  publishing the storefront.

## 6. Gates, as measured on this branch

| Gate | Result | When |
|---|---|---|
| `npm ci && npm run build` | passed; local `BUILD_ID HE0ARfWwtHBDvt_1fo1Ga` | at `b95fd0e` |
| `npm test` | **263** tests, 22 files, passed | at `b95fd0e` |
| `npm run lint` | passed, no findings | CI, `b4a7f21` |
| `npm run a11y` (also a CI step, `deploy-website.yml`) | **27** routes × **2** viewports = **54** scans, **0** violations | at `b4a7f21` |
| `npm run hydration` in dev mode | 20 routes, 0 messages (a production build proves nothing here) | at `b95fd0e` |
| Same-origin proof: no `OPTIONS`, 2 162 688-byte body whole, `x-wallet-session` intact, `401`/`429` intact | passed locally | at `b95fd0e` |
| `git diff --check` | clean | at `b4a7f21` |
| CI for the PR head `b4a7f21` | Linux check `pass` 53 s · release version `pass` 3 s · Windows x64 Rust tests `pass` 2 h 11 m 33 s | 2026-12-05 |
| Cloudflare, temporary rule | `pair` / `spend` / `recover` passed; designed rule **not applied**; verifier **uncommitted** | 2026-12-05 |
| Untouched by the candidate | `src/games/cors.rs`, Caddy, every unit, credential and database | — |

## 7. The decision this document asks for

| Field | Value |
|---|---|
| Reference | `NOT GIVEN` |
| Approver | `NOT GIVEN` |
| Operator | `NOT GIVEN` |
| Merge of PR #17 | **`NOT APPROVED`** — decided 2026-12-05; the PR stays open at `b4a7f21` |
| Deploy | **`NOT APPROVED`** — decided 2026-12-05; merge and deploy are separate acts, and neither is granted |
| Cloudflare — the designed `60 / 60 s` rule | **`NOT APPROVED`** — decided 2026-12-05; the temporary rule of §2.1 is unchanged, and this document grants no change to it |
| Window | `NOT GIVEN` |
| Rollback | Merge: revert on `main`. Deploy: `gh workflow run deploy-website.yml -f commit_sha=7368b23`, which is an ancestor of `origin/main` and the last state the site served before this change |
| Exclusions accepted | `NOT GIVEN` — §1.3, and the designed Cloudflare rule, which this deploy does not apply |
| Post-deploy record | §4's twelve rows, with the `BUILD_ID` and timestamps, before anything is called passed |
| LIVE | **not claimed** — §5, Ultra Chess verification |

An unfilled field is not an approval. Merge and deploy are separate: this document covers both, and granting one does
not grant the other.
