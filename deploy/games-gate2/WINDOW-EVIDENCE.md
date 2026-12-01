# Gate 2 — production installation and validation evidence

**This is a blank form.** It is filled on the host, during an approved maintenance window, by the operator who
ran each check. Nothing in it is pre-filled, and no value may be copied from `VALIDATION-RESULTS.md`, from a
workstation run of `validate.mjs`, or from any other local pass — those prove the artifact, not the host.

Three rules govern every row:

1. **A check that was not performed is recorded as `NOT PERFORMED`, never as `PASS`.** An empty cell is a
   missing answer, not a passing one.
2. **Every `Actual result` needs evidence beside it** that a second person could re-read: a command and its
   output, a journal excerpt, an HTTP status and the body that came with it, a screenshot of the edge rule.
   "Confirmed" is not evidence.
3. **Gate 2 is not PASS on the strength of a successful start, a local test, or this package's documentation.**
   The decision is made from the host's answers below.

Execution status: ☐ NOT STARTED  ☑ **IN PROGRESS**  ☐ COMPLETED  — **Phase A (read-only host inspection) was
executed on 2026-12-01**, and **the build half of Phase B was executed the same day**: the release artifact
exists and is checksummed below. Nothing has been installed, changed or reloaded — the binary has never been on
the production host — and the window itself is not approved.

| Field | Value |
|---|---|
| Date and time | Phase A: **2026-12-01T18:14:59Z – 2026-12-01T18:18:31Z**; Phase B (build only): **2026-12-01T18:26:53Z – 2026-12-01T18:27:14Z** |
| Operator | `NOT PROVIDED` — no named human operator; Phase A was executed by the assistant session at the engineer's instruction (§9.1 A of `WINDOW-REQUEST.md` is still open) |
| Host | **`ubuntu-4gb-nbg1-2`**, root, reached over the `production-faucet` SSH alias — no secret material recorded |
| Approved maintenance window | `NOT PROVIDED` — Phase A is read-only and ran before any approval |

## The checks

| Check | Expected result | Actual result | Evidence |
|---|---|---|---|
| Pre-deployment snapshot | Existing services and configuration recorded | **PASS** — host `ubuntu-4gb-nbg1-2`; `ultranet`, `ultranet-records`, `ultranet-faucet` all `active`; Caddy unit and config identified; config sha256 recorded; current public responses recorded. A fresh rollback **copy was not taken** (that is a write) — three pre-existing copies exist | Phase A, rows 1–6 and 10 |
| Games binary | Correct version and SHA-256 | **PARTIAL — built and checksummed, not installed.** The artifact exists: `target/release/ultranet-games`, **19 082 416 bytes**, SHA-256 **`3553058842…0103c1`**, built from `45094dc` at `2026-12-01T18:27:14Z` (Phase B below). The row completes only when `sha256sum /opt/ultranet-games/ultranet-games` on the production host returns the same value — that read-back has **not** happened | Phase B, rows 1–8 |
| Dedicated system user | Correct ownership and permissions | **NOT PERFORMED** — Phase B; the account does not exist yet | — |
| Environment file | All required variables present; secrets not printed | **NOT PERFORMED** — Phase B | — |
| Four required credentials | All four exist and are readable by the service | **NOT PERFORMED** — Phase B | — |
| Payout wallet | `PAYOUT WALLET STATUS: DISABLED` — the printed address matches `GAMES_PAYOUT_ADDRESS`, and the balance is zero; nothing was funded | **NOT PERFORMED** — Phase B; the address is generated at install. The decision is recorded (`WINDOW-REQUEST.md` §9.3 C) | — |
| Ledger access | Service can read the production ledger before listening | **NOT PERFORMED** — Phase B/C; there is no service to start yet | — |
| AppChain ownership | Required owner/chain relationships verified | **NOT PERFORMED** — Phase C, from the ledger | — |
| Service startup | Active; no restart loop or StartLimitBurst exhaustion | **NOT PERFORMED** — Phase B | — |
| Loopback API | Expected Games endpoints respond | **NOT PERFORMED** — Phase B/C; nothing listens on 8095 | — |
| Caddy configuration | Actual production configuration validates | **PASS** — `caddy validate` exit 0, "Valid configuration", with the host's own binary; `caddy adapt` exit 0; the reviewed Games block also validates and compiles under it | Phase A, rows 7–9 |
| Reverse proxy | Public Games routes reach the service | **NOT PERFORMED** — Phase E; the adapted config contains **no** `/api/games` matcher (Phase A, row 14) | — |
| CORS | Exact approved storefront origin accepted; unapproved origin rejected | **NOT PERFORMED** — Phase E/F; no route and no allowlist yet | — |
| Authentication | Anonymous and invalid sessions rejected where required | **NOT PERFORMED** — Phase C/F | — |
| Public explore | Published/active visibility rules preserved | **NOT PERFORMED** — Phase F; the route answers `404` today (Phase A, rows 11–12) | — |
| Rate limiting | Required edge limits verified | **NOT PERFORMED** — Phase E; no `/api/games/*` rule exists | — |
| Logs | No credentials, tokens, or private keys exposed | **NOT PERFORMED** — Phase F | — |
| Rollback readiness | Documented rollback path available and verified | **NOT PERFORMED** — Phase D; the procedure exists and the host already keeps three dated copies, but the rehearsal has not run | — |

## Where each check is performed

This table says which procedure produces each answer. It is not a substitute for the procedure, and it is not
evidence by itself.

| Check | Procedure that produces it |
|---|---|
| Pre-deployment snapshot | `INSTALL.md` §6 (proxy configuration backed up before editing), `ROLLBACK.md` §1.1 |
| Games binary | `INSTALL.md` §1 — built on the build host; the SHA-256 recorded there is the one compared here. The build half is done (Phase B); the comparison is `sha256sum /opt/ultranet-games/ultranet-games` in `INSTALL.md` §3, after `install` copies exactly that `target/release/ultranet-games` |
| Dedicated system user | `INSTALL.md` §2, §3 |
| Environment file | `INSTALL.md` §4; the variable inventory is the one `validate.mjs` asserts |
| Four required credentials | `INSTALL.md` §5 to §5.3; `VALIDATE.md` §2 for why none of them is optional |
| Payout wallet | `INSTALL.md` §5.1; the funding position is `SECURITY.md` §3 |
| Ledger access | `INSTALL.md` §8, `VALIDATE.md` §4 — read the first start's journal, not the exit code |
| AppChain ownership | `docs/runbooks/games-go-live-checklist.md` §C; `SECURITY.md` §6 item 6 |
| Service startup | `VALIDATE.md` §4; the StartLimitBurst failure mode is `SECURITY.md` §6 item 5 |
| Loopback API | `VALIDATE.md` §5 (`ss -ltnp` and the local health calls) |
| Caddy configuration | `VALIDATE.md` §3.1–§3.3 — **the installed file on the host, not the example in this repo** |
| Reverse proxy | `VALIDATE.md` §3.4 then §6 |
| CORS | `VALIDATE.md` §6.1 — both halves: the approved origin works and an unapproved one does not — and §6.2, which is what makes a single-origin allowlist safe |
| Authentication | `VALIDATE.md` §7, and §10 for the owner catalog's three answers |
| Public explore | `VALIDATE.md` §6; the visibility rule is `SECURITY.md` §4's last paragraph |
| Rate limiting | `WINDOW-REQUEST.md` §8 (the proposal and its blank fields) and `VALIDATE.md` §11 (the test sequence). Nothing yet: no `/api/games/*` rule exists, and the runbook's suggestions cover an older surface than these three groups (`SECURITY.md` §6 item 8). This row is answered by a rule identifier plus both test outputs, never by a number chosen during the window |
| Logs | `VALIDATE.md` §4 and §5 journals; the exposure it is checking for is `SECURITY.md` §1 rows 6–7 |
| Rollback readiness | `ROLLBACK.md` §1.1–§1.4, rehearsed before the route is opened — not after |

Two rows deserve their own sentence, because they are the ones most easily answered too quickly:

* **Caddy configuration** is the *installed* file. `deploy/caddy/api.ultranetwork.cc.games.example` is a
  reviewed shape, not the host's config; and the production unit and config path are not in this repository
  (`SECURITY.md` §6 item 7). Record the path that was actually validated.
* **Authentication** must show the owner catalog's three answers from `VALIDATE.md` §10 — `401` anonymous,
  `200` for the holder, `404` for a stranger — because that is the behaviour Option C changed, and a `200`
  without a session would mean the deployed binary predates it.

## Phase A — executed 2026-12-01, read-only

Host `ubuntu-4gb-nbg1-2` (root, SSH alias `production-faucet`), 18:14:59Z–18:18:31Z. Every command below was
read-only: no `edit`, `reload`, `restart`, `start`, `stop`, no DNS, Cloudflare, wallet or config change.

**Disclosure.** Two shell redirections in the first pass wrote scratch files under `/tmp` on the host
(`/tmp/adapt.err`, `/tmp/val.out`); they were removed in the same command. Nothing outside `/tmp` was written,
and no later command used a file redirection.

| # | Check | Result | Command | Actual output |
|---|---|---|---|---|
| 1 | Active Caddy unit | **PASS** | `systemctl list-units --type=service --all \| grep -i caddy` | `caddy.service loaded active running` — the only Caddy unit; `caddy-staging` is `not-found` |
| 2 | Unit file, start and reload commands | **PASS** | `systemctl show caddy -p FragmentPath -p ExecStart -p ExecReload` | `FragmentPath=/usr/lib/systemd/system/caddy.service`; `ExecStart=/usr/bin/caddy run --environ --config /etc/caddy/Caddyfile`; `ExecReload=/usr/bin/caddy reload --config /etc/caddy/Caddyfile --force` |
| 3 | Caddy version | **PASS** (observation) | `caddy version` | **`2.6.2`** — *not* 2.8.4, which the package's harness used and which `VALIDATE.md` and `VALIDATION-RESULTS.md` described as "the version recorded on the host". Both corrected on 2026-12-01 |
| 4 | Configuration file | **PASS** | `ls -la /etc/caddy/`, `sha256sum Caddyfile` | `/etc/caddy/Caddyfile` — 3214 bytes, 108 lines, modified 2026-10-31 13:38; sha256 `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` |
| 5 | Included / imported files | **PASS** | `grep -nE '[[:space:]]*import[[:space:]]' Caddyfile` | none. One snippet `(cloudflare-trusted-proxy)` is *defined* in the same file (line 5) and `import`ed three times inside the api and faucet handlers. No `include`, and no second configuration file |
| 6 | Active site blocks | **PASS** | `grep -nE '… \{$' Caddyfile`; `awk` per block | `api.ultranetwork.cc` → `127.0.0.1:8081`; **`www.ultranetwork.cc, ultranetwork.cc` → `127.0.0.1:3000`**; `dashboard.ultranetwork.cc` → `127.0.0.1:3000`; `faucet.ultranetwork.cc` → `127.0.0.1:8090` + `file_server` on a three-path allowlist. **No `/api/games` handler exists** |
| 7 | Adaptation | **PASS** | `caddy adapt --config /etc/caddy/Caddyfile --adapter caddyfile` | exit 0. Compiled hostnames: `api`, `dashboard`, `faucet`, `ultranetwork.cc`, `www`. Occurrences of `/api/games`: **0** |
| 8 | Validation | **PASS** | `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` | exit 0, `Valid configuration`, plus a cosmetic `Caddyfile input is not formatted` warning at line 6 |
| 9 | The reviewed Games block, under the host's own binary | **PASS** | `ssh … 'caddy validate --config - …' < deploy/caddy/api.ultranetwork.cc.games.example`; then `caddy adapt --config /dev/stdin …` | validate exit 0, `Valid configuration`. Adapt compiled `/api/games/*`, `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`, `/api/games/verifiers`, with `"max_size":3145728`, `32768`, `65536`. Note: `--config -` is not a path (`open -: no such file or directory`); `/dev/stdin` is, and stdin can be consumed only once per connection |
| 10 | Existing rollback copies | **PASS** (observation) | `sha256sum Caddyfile.pre-*` | `Caddyfile.pre-faucet.20260831T074251Z` `be326816…6ecb`; `…T074702Z` `e1a6ad2e…1e25`; `Caddyfile.pre-origin-lockdown.20260831T101336Z` `0200e305…93ff`. **No new copy was taken** — that is a write, and it is the first step of the edit in Phase E |
| 11 | Origin behaviour, bypassing Cloudflare | **PASS** (observation) | `curl -sk --resolve <host>:443:127.0.0.1 https://<host>/` | `ultranetwork.cc` **200**, no `location`; `www.ultranetwork.cc` **200**; `dashboard.ultranetwork.cc` **200**; `ultranetwork.cc/games` **404**; `ultranetwork.cc/learn` **200**; `api.ultranetwork.cc/api/games/explore` **404** |
| 12 | Public behaviour | **PASS** (observation) | `curl -sI` from the workstation, 18:17:13Z | `https://ultranetwork.cc/` **200**, `/games` **404**, `/learn` **200**, `https://dashboard.ultranetwork.cc/` **200**; no `location` on any; `server: cloudflare`, `x-nextjs-prerender: 1`, `cf-ray` |
| 13 | **Apex permanent redirect** (required behaviour) | **FAIL** | the requests in rows 11–12 | Every apex URL answers **200** with an empty `Location`. Caddy serves the apex from `127.0.0.1:3000` exactly like the dashboard host, so the apex is a **second storefront origin**, not a redirect. Path preservation cannot be observed because there is no redirect |
| 14 | Games route at the edge (expected state today) | **FAIL** | row 7 | 0 `/api/games` matchers. The public `404` is the missing route, not a service fault |

### Effect on the remaining prerequisites

| Prerequisite | Effect |
|---|---|
| Production Caddy unit and configuration (`§9.2 B`) | **Identification done.** The file to change is `/etc/caddy/Caddyfile` (sha256 `52111a8c…`, 108 lines), reloaded by `systemctl reload caddy`; there are no included files. A dated copy must be taken immediately before the edit |
| Apex redirect dependency | **Still open, now proven not implemented.** The change belongs to the `www.ultranetwork.cc, ultranetwork.cc` block — a `redir … permanent` preserving `{uri}` — and it is the dashboard site's change, not the Games route. Until it lands, the canonical-only allowlist is correct but the apex is not a supported storefront |
| Maintenance-window readiness | Unchanged in substance: operator, window and reference are still not provided. The read-only blocker — not knowing which file would be changed — is now closed |
| Rollback preparation | The procedure applies unchanged, and the host already keeps three dated copies, so the pattern is proven. A fresh copy is required before the edit; no rehearsal has been run |
| Further host inspection? | Not for Caddy. Still required: binary, environment and credentials (Phase B), and the ledger (Phase C) |

## Phase B — build executed 2026-12-01. Nothing installed.

**Build host.** The workstation `DESKTOP-8261KCF` — WSL2, kernel `6.6.87.2-microsoft-standard-WSL2`, 24 vCPU,
Ubuntu 26.04 LTS, glibc 2.43. This is the "build host, not the production host" of `INSTALL.md` §1. The
production host was not contacted in this phase.

**Source.** `/home/valerian/UltraNet_Linux`, branch `feat/games-marketplace`, HEAD
`45094dc0ed85b7b6e8e012e203e7fc640fec4871`, working tree clean at build start (0 modified paths). The compiler
is the pinned one: `rust-toolchain.toml` channel `1.97.0`, `cargo 1.97.0 (c980f4866 2026-06-30)`,
`rustc 1.97.0 (2d8144b78 2026-07-07)`.

| # | Field | Value |
|---|---|---|
| 1 | Build command | `cargo build --release --locked --bin ultranet-games` — as written in `INSTALL.md` §1 and `docs/runbooks/games-service-deployment.md` §2 |
| 2 | Build host identifier | `DESKTOP-8261KCF` (WSL2, Ubuntu 26.04, x86-64, 24 vCPU), Rust 1.97.0 pinned |
| 3 | Build result | **exit 0**, `Finished \`release\` profile [optimized] target(s) in 21.01s`. Start `2026-12-01T18:26:53Z`, end `2026-12-01T18:27:14Z`. Log kept at `/tmp/kombai-1000/eb4d59/phase-b-build.log` (sha256 `2579918b…c7ca`, 413 bytes) |
| 4 | Binary path | `target/release/ultranet-games` — resolves to `/home/valerian/UltraNet_Linux/target/release/ultranet-games`; no symlink, and no `CARGO_TARGET_DIR` override or `.cargo/config.toml` `target-dir` — so the documented relative path is the file that exists |
| 5 | Binary size | **19 082 416 bytes** (18.2 MiB); `ELF 64-bit LSB pie executable, x86-64`, dynamically linked, not stripped, `BuildID[sha1]=b2c3790c7a375c553a327c6b7a7714199e7c756f` |
| 6 | SHA-256 | **`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`** — read twice, identical |
| 7 | Artifact mtime (UTC) | `2026-12-01T18:27:14Z` — the same second the build finished; nothing has touched it since |
| 8 | Self-identification | `./target/release/ultranet-games --help` answers `use serve, check-config, status, audit, disable, enable, payouts, payout-resolve, close-day, backup, verifier-list, verifier-approve, verifier-revoke, checkpoint-policy, checkpoint-list, checkpoint-build or checkpoint-resolve` — this is the Games service binary, not another `src/bin` target |

**Is this the file that would be installed?** `INSTALL.md` §3 runs
`install -o root -g root -m 0755 target/release/ultranet-games /opt/ultranet-games/ultranet-games`, and
`docs/runbooks/games-service-deployment.md` §2 copies the same path with `scp` and compares
`sha256sum /tmp/ultranet-games` against the hash recorded at build time. The path in row 4 is therefore the exact
input of the install step, byte for byte. Two things bound that claim, and both are stated rather than implied:

* **The build was incremental, not cold.** The target directory was warm from earlier runs, so cargo recompiled
  only the `UltraNet` crate (package version 3.0.0) and relinked (`21.01s`); the dependency graph was built by earlier invocations on this
  host. Re-running the same command immediately afterwards printed
  `Finished \`release\` profile [optimized] target(s) in 0.25s` with **no recompilation at all** — cargo's own
  statement that the artifact matches the current sources, the pinned compiler and `Cargo.lock`. The ~1 hour in
  `INSTALL.md` §1 is the cold figure; it was not paid here, and no clean build has been performed.
* **`--locked` was honoured.** `Cargo.lock` is unchanged (`git diff --quiet Cargo.lock`) and the tree is still
  clean after the build, so the artifact comes from committed sources at `45094dc`, not from a modified tree. The
  hardlink count of 2 is cargo's own link from `target/release/deps/ultranet_games-…`: same inode, same bytes.

**One precondition this build exposes, for the install step.** The artifact needs **`GLIBC_2.34`** at most
(`objdump -T` shows `GLIBC_2.32`, `2.33`, `2.34`; build host is on glibc 2.43, Ubuntu 26.04), and it links
`libssl.so.3`, `libcrypto.so.3`, `libgcc_s.so.1`, `libz.so.1`, `libzstd.so.1`. Nothing has been measured on the
production host about either, because that is a host read this phase did not perform. It belongs at the first
step of the install: `ldd --version` on the host must be **2.34 or later** (Ubuntu 22.04 or later) and the three
sonames must resolve, or the binary fails to start for a reason that looks nothing like its real cause. If the
host is older, the answer is to build on the host, not to force the artifact.

## Final gate decision

- [ ] **PASS** — all required production checks passed.
- [ ] **PARTIAL** — service installed, but one or more required checks remain.
- [ ] **FAIL** — a critical check failed; rollback or remediation required.

| Field | Value |
|---|---|
| Outstanding blockers (as of Phase B build, 2026-12-01) | named operator + window + change reference; **binary built but not installed** — no host read-back of `3553058842…0103c1` yet; four credentials not installed; Cloudflare values for the three groups; **apex permanent redirect not implemented (Phase A row 13)**; host glibc ≥ 2.34 unmeasured. The decision below is not taken until the later phases have run |
| Rollback performed | `YES / NO` |
| Production configuration changed | `YES / NO` |
| Final approval for public activation | `PENDING / APPROVED / NOT APPROVED` |

Once filled, the answers here are what `docs/GAMES_LIVE_RELEASE_GATES.md` gate 2 is updated from — in the
gate row's own words, with the host's numbers, not with this package's expectations.
