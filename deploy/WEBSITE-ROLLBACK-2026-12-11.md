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

## 7. Post-merge verification checklist (for when the merge is approved)

- [ ] Deploy run for the merge commit reaches `success`, and its log shows `deployment succeeded:` for that SHA.
- [ ] `active build id:` in that log differs from `0bBy2FUEIqIDod9V3xVqZ`.
- [ ] `https://ultranetwork.cc/` returns `200` and contains `GTM-TVFS4JHT` exactly once.
- [ ] `https://www.googletagmanager.com/gtm.js?id=GTM-TVFS4JHT` is fetched by the page (browser network panel).
- [ ] The deployed site's a11y gate in the same run reports 0 violations.
- [ ] The rollback slot `previous` exists on the host and can be swapped back with §6a if any line above fails.
