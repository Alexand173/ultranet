# Workflows

What runs, on what, and what can reach production.

| Workflow | Runs on | Can it change production? |
|---|---|---|
| `website-ci.yml` | push to `main` and every pull request touching `website/**`, `deploy/README.md`, `deploy/website.env.example` or `ULTRA_NET_TECHNICAL_GUIDE.md` | No. Lint, type-check, test, build, whitepaper asset check. No deploy secret, no environment. |
| `deploy-website.yml` | `workflow_dispatch` only | Yes, and only when a person starts it. |
| `windows-tests.yml` | pushes and pull requests touching `src/**` or `tests/**` | No. |
| `adapter-reproducibility.yml` | pushes and pull requests touching adapter paths | No. |
| `version-consistency.yml` | every pull request and push to `main` | No. |
| `release.yml` | release tags | No. |

## Publishing the website

Merging to `main` does **not** publish. To publish:

1. Actions → **Deploy UltraNet website** → *Run workflow*.
2. `commit_sha`: the full 40-character SHA **of a commit on `main`**. A branch tip is refused — the run asks
   GitHub whether the commit is contained in `main` and stops if it is not.
3. `confirm`: the word `deploy`. Anything else fails in the first step, before a checkout.

The run then builds, runs the accessibility gate against the build it is about to publish, and only then
uploads and deploys.

## The one setting that is not in this repository

`deploy-website.yml` names the `production` environment, but that environment currently has **no protection
rules**: GitHub will not ask anyone before a run proceeds. Configure it once, in
Settings → Environments → `production`:

- **Required reviewers** — the people whose approval a deploy needs;
- optionally a **wait timer** and a **deployment branch rule** limited to `main`.

Until reviewers are set, the only barrier is that somebody has to start the run and type the confirmation
word — which is a deliberate act, but not a second person's approval.

## Why it is this way

Before 2026-12-10 the deploy workflow ran on every push to `main` that touched `website/**`. Merging a pull
request therefore published the site with no separate decision: four merges on 2026-12-09 deployed four
releases, each individually approved as a merge and none approved as a deployment. The verification now runs
on merges under its own name, and publication needs a person, a landed commit, and a confirmation.
