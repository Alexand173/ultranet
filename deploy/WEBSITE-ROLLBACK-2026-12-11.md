# Website production state and rollback record — 2026-12-11

Written before merging PR #37 (Google Tag Manager). **Nothing was deployed, merged or changed in production while
this was recorded.** Every command below is a read.

## 1. What is deployed right now

| Field | Value | Where it comes from |
|---|---|---|
Live URL | `https://ultranetwork.cc` | `GET /`, `/docs/whitepaper`, `/download` all `HTTP 200` |
Deployed commit | `dd41dde1b8249cd1715bb2e732e8f18ad787c0d8` | deploy run [48408197989](https://github.com/Alexand173/ultranet/actions/runs/48408197989), step *Run guarded VPS deployment* |
Deploy finished | 2026-12-09T21:21:34Z | same run |
Build id | `0bBy2FUEIqIDod9V3xVqZ` | helper log line `active build id:` in that run, and `cat /opt/ultranet/website/.next/BUILD_ID` on the host — the two agree, so nothing has been deployed since |
Active tree mtime | `Dec 9 21:24` | `ls -ld /opt/ultranet/website` |
Dashboard service | `active` | `systemctl is-active ultranet-dashboard.service` |
Draft status of the site | `draft` (it touches gating-sensitive indicators and records surfaces); no release tag names it | repo |
Published node release | `v7.1.7` (2026-08-31) — a node binary release, **not** a website release | `releases/latest` |

Command and output, verbatim:

```
$ ssh production-faucet 'hostname; cat /opt/ultranet/website/.next/BUILD_ID; ls -1dt /opt/ultranet/releases/*; ls -ld /opt/ultranet/releases/previous /opt/ultranet/website; systemctl is-active ultranet-dashboard.service'
ubuntu-4gb-nbg1-2
0bBy2FUEIqIDod9V3xVqZ
/opt/ultranet/releases/dd41dde1b8249cd1715bb2e732e8f18ad787c0d8
/opt/ultranet/releases/484e611372d52fc6cd80a628c16421697b07140c
/opt/ultranet/releases/previous
/opt/ultranet/releases/1142645bd42f191486517ede24433e2e2adfd135
/opt/ultranet/releases/previous-20261209T212404Z
/opt/ultranet/releases/previous-20261209T204923Z
drwxr-xr-x 8 ultranet ultranet 4096 Dec  9 20:49 /opt/ultranet/releases/previous
drwxr-xr-x 8 ultranet ultranet 4096 Dec  9 21:24 /opt/ultranet/website
active
```

## 2. The rollback artefact

`/opt/ultranet/releases/previous` is the live rollback slot. Its mtime, `Dec 9 20:49`, is the moment the previous
release finished building and became active, which is deploy run 48401448872 for commit
`484e611372d52fc6cd80a628c16421697b07140c` (started 20:46:12Z, the run before `dd41dde`). So:

**Rollback target = the site as served by `484e611372d52fc6cd80a628c16421697b07140c`.**

`/opt/ultranet/releases/dd41dde…` and `/opt/ultranet/releases/484e611…` are the pruned-to-three commit snapshots
retention keeps (`KEEP_COMMIT_RELEASES=3`); `previous-20261209T212404Z` and `previous-20261209T204923Z` are the
timestamped rollback slots (`KEEP_PREVIOUS=2`). The helper prunes after a successful deploy only, so a failed deploy
leaves its `failed-<sha>-<timestamp>` directory in place as evidence.

## 3. What merging PR #37 triggers

| Workflow | Triggered by PR #37? | Why |
|---|---|---|
`Deploy UltraNet website` | **yes** | pushes to `main` whose paths include `website/**` (+ `deploy/README.md`, `deploy/website.env.example`, `ULTRA_NET_TECHNICAL_GUIDE.md`) |
`Verify release version consistency` | yes | every push to `main`, no path filter |
`Windows test suite` | no | paths are `src/**`, `tests/**`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, the workflow file |
`Adapter reproducibility` | no | Rust adapter paths only |
`Publish UltraNet node release` | no | tags `v*.*.*` only |

PR #37 changes one file, `website/src/app/layout.tsx`, so exactly the first two run. The deploy job's own steps
include `npm run lint`, `npx tsc --noEmit`, `npm test`, `npm run build`, an **accessibility gate**
(`npm run a11y -- --base-url http://127.0.0.1:3000`), and a public-HTTP verification of the whitepaper routes after
the swap. The `production` environment has no reviewers, so the deploy does not pause for approval.

## 4. Accessibility scan of PR #37 (branch `feat/website-gtm`, head `be0a4e4`)

Run against the dev server on `:3000`, axe-core full rule set, 1440 px wide, embedded frames included.

| Measure | Result |
|---|---|
Routes | 21 |
Frames scanned | 22 |
Violations | **0** |
Errors (`ERR`, route did not load) | 0 |
`incomplete` nodes (axe "needs review", mostly contrast over gradients) | 1100 |
Routes in fallback state | 1 — `/games/00000000000000000000000000000000`, because the catalog at `https://api.ultranetwork.cc/api/games/explore` publishes no game yet |
Exit code | **0** |

```
21 routes scanned, 0 violations.
1 route(s) scanned in a fallback state, because the real catalog entry was unavailable
```

The full JSON report is at `/tmp/kombai-1000/eb4d59/a11y-pr37.json` and the console log at
`/tmp/kombai-1000/eb4d59/a11y-pr37.log`; both are scratch copies, so the numbers above are the record.

## 5. Google Tag Manager, checked three ways

| Check | Result |
|---|---|
Container exists at Google | `GET https://www.googletagmanager.com/gtm.js?id=GTM-TVFS4JHT` → `HTTP 200`, 557,798 B, the id appears in the body |
Container in the branch's server-rendered HTML | `GTM-TVFS4JHT` appears **once** in `GET http://localhost:3000/` |
Container in **production** today | appears **0** times in `GET https://ultranetwork.cc/` |

So a deploy of #37 has an observable, binary before/after: the id goes from 0 occurrences to 1 on the live home page.
Home page `sha256` today: `2745b22ec488b50e5d2874e77293675d2bf210ce8a580ce64fd43b160f478d6e` (it will change, because the
snippet is added to the document body).

## 6. Rollback procedure — prepared, NOT executed

Two routes, in the order to prefer them.

### 6a. Immediate restoration: swap the rollback slot back (no build, ~1 minute)

```bash
TS="$(date -u +%Y%m%dT%H%M%SZ)"
sudo mv /opt/ultranet/website "/opt/ultranet/releases/failed-$(tr -d '\n' < /opt/ultranet/website/.next/BUILD_ID)-${TS}"
sudo mv /opt/ultranet/releases/previous /opt/ultranet/website
sudo chown -R ultranet:ultranet /opt/ultranet/website
sudo systemctl restart ultranet-dashboard.service
systemctl is-active ultranet-dashboard.service
curl --fail --silent --max-time 20 http://127.0.0.1:3000/docs/whitepaper | grep -Fq "UltraNet Technical Whitepaper"
```

Then check the public site and that `GTM-TVFS4JHT` is gone from `https://ultranetwork.cc/`.

Once the slot is consumed there is no second swap available: `previous` is now empty, and the next swap would need
a fresh deploy.

### 6b. Forward fix: revert the merge and let it deploy

```bash
git revert -m 1 <merge commit of #37>   # then push to main
```

That deploys a **new** commit, so it goes through the same gates as any deploy. It is the route to prefer once the
first minutes have passed, because it leaves the history and the host in a state a future reader can follow.

### 6c. What must NOT be used as the rollback

Re-dispatching the old commit through the workflow:

```bash
gh workflow run deploy-website.yml -f commit_sha=484e611372d52fc6cd80a628c16421697b07140c   # does NOT roll back
```

`/opt/ultranet/releases/484e611…` already exists, and the helper refuses a duplicate at
`[[ ! -e "$RELEASE_ROOT" ]] || fail "commit release already exists: …"` before it touches the active tree. The run
fails and leaves a staged archive behind. Re-dispatch is the right tool only for a commit whose release directory
retention has already pruned.

## 7. Post-merge verification checklist (executed 2026-12-11 — evidence in §8.1)

- [x] Deploy run for the merge commit reaches `success`, and its log shows `deployment succeeded:` for that SHA.
- [x] `active build id:` in that log differs from `0bBy2FUEIqIDod9V3xVqZ`.
- [x] `https://ultranetwork.cc/` returns `200` and contains `GTM-TVFS4JHT` exactly once.
- [x] `https://www.googletagmanager.com/gtm.js?id=GTM-TVFS4JHT` is fetched by the page (browser network panel).
- [x] The deployed site's a11y gate in the same run reports 0 violations.
- [x] The rollback slot `previous` exists on the host and can be swapped back with §6a if any line above fails.

## 8. Post-merge record — PR #37 deployed, consent gap OPEN

The deploy is complete and verified. **This does not close the integration.** The same deploy put analytics on the
live site with no consent gate: GA4 receives a `page_view` and writes its cookies before the visitor decides
anything. §8.1 records what worked, §8.2 what it opened, §8.3 where the fix is tracked, §8.4 the decision that
cannot be made in code.

### 8.1 What succeeded

| Field | Value |
|---|---|
PR | [#37](https://github.com/Alexand173/ultranet/pull/37), 2 files, `+161/−0` |
Approved and merged | 2026-12-11T10:18:25Z |
Merge commit | `082fd0e8c506454db606f7e66228ebe9e3142711` |
Deploy run | [48762378494](https://github.com/Alexand173/ultranet/actions/runs/48762378494) — `success`, all 24 steps |
Deployed commit | `082fd0e8c506454db606f7e66228ebe9e3142711` (helper log: `deployment succeeded:`) |
Build id | `fWQ8HIn0ozNNxfFlDbP7j`, from the run log and `cat /opt/ultranet/website/.next/BUILD_ID` |
Previous build id | `0bBy2FUEIqIDod9V3xVqZ` |
Accessibility gate in that run | 21 routes, 0 violations |
Dashboard / validator | `active` / `active` |

| Live check | Before | After |
|---|---|---|
`GTM-TVFS4JHT` occurrences in `/` HTML | 0 | 1 |
Home page `sha256` | `2745b22e…` | `5d8b5a68…` |
`/`, `/download`, `/docs/whitepaper`, whitepaper `.html` and `.pdf`, `/games` | 200 | 200 |

In a browser: `dataLayer` holds `gtm.js`, `gtm.dom`, `gtm.load`; `window.google_tag_manager` contains
`GTM-TVFS4JHT`; the network shows `gtm.js?id=GTM-TVFS4JHT` and a GA4 `collect` hit; no console errors, no failed
requests. The container executes — it is not merely embedded.

**The rollback slot has moved.** `/opt/ultranet/releases/previous` now holds the `dd41dde` tree (mtime
`Dec 9 21:24`), the site before GTM. Releases on the host: `082fd0e8…` (live), `dd41dde…`, `484e611…`, plus
`previous-20261211T102213Z` and `previous-20261209T212404Z`. §6a is unchanged and restores the GTM-less site.

### 8.2 What this deploy opened: analytics runs before consent

Measured on the live site, fresh profile, no interaction, immediately after the deploy:

| Observation | Value |
|---|---|
`_ga` on `.ultranetwork.cc` | set, `GA1.1.2027387726.1796985305` |
`_ga_273SCHNZY2` on `.ultranetwork.cc` | set |
GA4 `collect` request | sent before any choice, `en=page_view`, `cid=2027387726.1796985305` |
`consent` default in the document | absent |
`window.gtag` | not defined |
`consent` entry in `dataLayer` | absent |
consent, cookie or privacy code under `website/src` | none — zero matches |
Consent calls inside the container itself | 0 `default`, 0 `update` |

The container audit (fetched `gtm.js`, 557,798 B) found one measurement id, `G-273SCHNZY2`, no `AW-`, `UA-` or
`DC-` identifiers, and no consent commands. Strings for `doubleclick`, `googleadservices` and `googlesyndication`
plus the template tokens `"img"`, `"html"`, `"cl"` are part of GTM's standard library, so they neither prove nor
exclude further tags: the authoritative audit is the Tags list in the GTM UI.

Three consequences that code alone does not fix:

- **Consent Mode does not block tags.** It changes what a consent-aware tag does with storage. Only a per-tag
  *Require additional consent* check stops a tag from firing, and this container declares none.
- **Withdrawal is a state transition, not an unmount.** `gtm.js` is already in the page; removing a React
  component stops future injection and nothing else. A real withdrawal needs `consent update` with
  `analytics_storage: 'denied'`, the GA4 client-side kill switch (`ga-disable-G-273SCHNZY2`), cookie removal, and a
  reload to drop the runtime.
- **Deleting `_ga` does not retract what already reached Google.** That is a separate action inside the GA4
  property — see §8.4.

### 8.3 Where the fix is tracked

Branch `feat/website-consent-gate`, cut from `082fd0e8`. Order, with each commit leaving the site correct:

1. `chore(website): stop loading GTM until a consent gate exists` — the only change is `layout.tsx`.
2. `feat(website): add consent store and an accept/reject banner` — equal weight, both reachable, non-modal so the
   skip link stays the first focusable element in the document.
3. `feat(website): load GTM only behind granted consent` — consent default and the container loader in **one**
   inline script, so ordering is guaranteed by execution, not by JSX order.
4. `feat(website): withdraw consent, purge GA cookies, allow changing the choice` — persistent "Cookie settings"
   entry point, `consent update`, `ga-disable-…`, cookie purge, reload.
5. `test(website): repeatable consent check` — fresh context, accept, reject, reload, withdrawal, modelled on
   `scripts/a11y-scan.mjs` and exiting non-zero on the first violation.

Nothing merges until the a11y gate and the consent check both pass on a production build.

### 8.4 GA4 data deletion — a decision, not a code change

Everything GA4 received between this deploy (2026-12-11T10:22Z) and the moment the kill switch or the consent gate
is deployed has **no basis under ePrivacy Art. 5(3)** for visitors in the EU/EEA/UK, because the cookies were
written before any consent existed. A banner added afterwards does not retroactively legitimise that window.

What has to be decided before analytics is turned back on:

| Question | Why it blocks |
|---|---|
Is any EU/EEA/UK visitor plausibly in scope? | if the answer is "no", the deletion request is unnecessary and the record explains why |
Which date range exactly? | from the first `collect` after the 10:22Z deploy to the deploy that removes the script, inclusive |
Property and data streams | `G-273SCHNZY2`, its web stream and any linked destinations (Ads, BigQuery export) |
Who executes it | GA4 Admin → Data deletion requests, irreversible, requires the property's administrator |
What is recorded afterwards | the request id, the date submitted, and the range, in this document — the request is the artefact |

Deletion is irreversible and also removes the aggregate reporting for that range, so it is not something to run on
a hunch. The honest default, while that decision is open: keep analytics off, which is what step 1 of §8.3 does.

### 8.5 Consent withdrawal: legacy analytics cookies (2026-12-11)

PR #39 was merged into `main` as merge commit `65c25582f811e0e0a853a350f78213e1927a6097`.

The production deployment completed successfully:

| Field | Value |
|---|---|
PR | [#39](https://github.com/Alexand173/ultranet/pull/39), 2 files, `+18/−0` |
Merge commit | `65c25582f811e0e0a853a350f78213e1927a6097` |
Deploy run | [48806923679](https://github.com/Alexand173/ultranet/actions/runs/48806923679) — `success` |
Deployed commit | `65c25582f811e0e0a853a350f78213e1927a6097` (helper log: `deployment succeeded:`) |
Active build id | `Dn5Lqzn9ZDGDTjtPe0uau` |

Why the change: the gate added in §8.3 purges the cookies the **current** build writes, but a visitor who loaded the
site between the §8.1 deploy and the gate carries the pre-gate identifiers for two years, and neither name is derived
from the current ids. Measured on the live site before this merge: after a grant and then a withdrawal, `_ga` was gone
and `_ga_273SCHNZY2` was still there.

The consent withdrawal purge list explicitly includes the legacy cookies:

- `_ga_273SCHNZY2` — property `G-273SCHNZY2` (§8.1, §8.2, §8.4)
- `_dc_gtm_GTM-TVFS4JHT` — container `GTM-TVFS4JHT` (§8.1)

They sit in `GA_COOKIE_NAMES` as explicit `LEGACY` entries, pinned by a unit test, and are not to be removed as
"unrelated to the current property" while a pre-gate visitor can still hold them.

Self-review on `https://ultranetwork.cc/` confirmed that all 7 configured cookie names, tested in both host-only and
`Domain=ultranetwork.cc` scopes (14 cookies total), were removed after consent withdrawal. Both legacy names are also
present in the deployed client chunk `/_next/static/chunks/app/layout-1943ba8370039cbf.js`, so the purge is in what
Cloudflare serves, not only in the repository.

Because GA4 is paused, an unseeded test would pass vacuously; the names were written to `document.cookie` first and
14 were visible before the grant.

After withdrawal:

- `document.cookie` was empty.
- Consent choice was `denied`.
- `window.dataLayer` was `undefined` after reload.
- No new Google analytics requests were observed.

GA4 remains paused until a GA4 tag is configured in `GTM-PWLB4BJW`. Flipping `ANALYTICS_PAUSED` in
`website/scripts/consent-check.mjs` to `false` is what turns the two skipped assertions in that script into real
`_ga` checks; doing it before the tag exists makes them fail for the wrong reason.

### 8.6 Edge: `www` answers 301 to the apex (activated 2026-12-11, Caddy only)

The first production change outside the website build in this record. It is an **edge** change: the deployed site is
untouched, only the Caddy site block moved. The reason is CORS and wallet scope, not SEO — the Games service allows
one origin, `https://ultranetwork.cc`, and a browser on `www` is refused at preflight before its POST is ever sent.

| Field | Value |
|---|---|
| Host | `production-faucet` (`ubuntu-4gb-nbg1-2`, `167.233.161.115`), Caddy `2.6.2` (`/usr/bin/caddy`) |
| Activated (host clock) | 2026-12-11T19:24:22Z — the host clock runs behind the workstation, so gates are read from host time |
| Config file | `/etc/caddy/Caddyfile`, written `tmp + mv` so the swap is atomic |
| SHA-256 before | `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6` (5,698 B) |
| SHA-256 after | `5f4dde1c400cbff66805cee1e49082ec835578a88f7bdbff4d871465368bc67c` (5,880 B) |
| Validation | `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` → `Valid configuration`, before the reload |
| Reload | `systemctl reload caddy` → exit `0`, service `active`. A reload does not restart the process: `ActiveEnterTimestamp` stayed `2026-12-11 06:03:49 UTC` |
| Staged input | `/root/gate2-backup/Caddyfile.staged-www-redirect.20261211T190304Z` — identical to the file now active |
| Repo copy of the same block | `deploy/caddy/site-www-to-apex.example` |

Backups taken on the host, both byte-identical to the pre-change file:

```
/root/gate2-backup/Caddyfile.pre-www-redirect.20261211T190304Z     eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6
/root/gate2-backup/Caddyfile.pre-activate-www-redirect.20261211T192422Z   eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6
```

The change replaces one block with two. The old block was `www.ultranetwork.cc, ultranetwork.cc { reverse_proxy
127.0.0.1:3000 }`; the apex now has its own block with that same proxy, and `www` keeps `/move-wallet` and
`/move-wallet/*` and answers every other path `301` to `https://ultranetwork.cc{uri}`. `{uri}` carries the path
**and** the query string. `api.`, `faucet.` and `dashboard.` blocks were not edited; the diff touches lines 100–102
only.

Verified against the live edge after the reload:

| Request | Result |
|---|---|
| `https://www.ultranetwork.cc/` | `301` → `https://ultranetwork.cc/` |
| `https://www.ultranetwork.cc/games` | `301` → `https://ultranetwork.cc/games` |
| `https://www.ultranetwork.cc/games/chess?tab=reviews&mode=2` | `301` → `https://ultranetwork.cc/games/chess?tab=reviews&mode=2` (query kept) |
| `https://www.ultranetwork.cc/move-wallet` and `?from=www` | `200` — the carve-out, so a wallet created on `www` can still be taken off it |
| `https://ultranetwork.cc/games`, `/move-wallet` | `200` |
| `https://dashboard.ultranetwork.cc/`, `https://api.ultranetwork.cc/`, `https://faucet.ultranetwork.cc/api/faucet/status` | `200`, `200`, `200` |
| `curl -L https://www.ultranetwork.cc/games` | 1 redirect, final `https://ultranetwork.cc/games`, `200` |
| Running config (`http://127.0.0.1:2019/config/`) | contains the `www.ultranetwork.cc` host and `301` with `Location: https://ultranetwork.cc{http.request.uri}` |
| Preflight, `Origin: https://ultranetwork.cc` | `204`, `access-control-allow-origin: https://ultranetwork.cc`, `allow-methods: GET, POST, OPTIONS` |
| Challenge `POST` with the apex Origin | `200`, `"success":true` |

Browser check, and what it does and does not cover: a Chromium navigation entered on `https://www.ultranetwork.cc/games`
landed on `https://ultranetwork.cc/games`, origin `https://ultranetwork.cc`, and a preflighted cross-origin `fetch` to
`/api/games/auth/challenge` from that page answered `200` with `success: true` and a 64-character digest, with no
console errors. **No physical phone was used**; the redirect is decided at the edge, so the origin a mobile browser
ends on is the same one, but that has not been observed on a device.

Rollback, restoring the file that served before this change:

```
cp -a /root/gate2-backup/Caddyfile.pre-activate-www-redirect.20261211T192422Z /etc/caddy/Caddyfile
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
systemctl reload caddy
```

Then confirm `https://www.ultranetwork.cc/` answers `200` with no `Location` and the apex still answers `200`. Both
backups above hold the same bytes, so either restores the same state.

Two things this deliberately does not do:

- **The website build is unchanged.** The site was already on `69434c5ce01bfbbccba297babb24444163dca880` (deploy run
  [48849343435](https://github.com/Alexand173/ultranet/actions/runs/48849343435), build id `hf1olCz4krxJhPi_PP7Ud`)
  before the reload, and still is. §1 records the 2026-12-09 release and is superseded for the website build by the
  §8 records.
- **The `/move-wallet` carve-out stays** until the migration has run its course; removing it is a separate decision,
  and while it is absent from the edge the page must keep existing in the deployed build or `www/move-wallet` would
  answer `404`.
