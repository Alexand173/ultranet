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
executed on 2026-12-01**; the **build half of Phase B** ran the same day, twice, and the second (cold) build
reproduced the first byte for byte. **The installation half of Phase B ran on 2026-12-02** inside an
owner-approved window: account, directory verification, transfer, install, read-back and both Caddyfile backups.
What has **not** happened, by design: no unit installed, no credentials created, no service start, no Caddy edit
or reload. Gate 2 is **PARTIAL** — installed and backed up, unvalidated.

| Field | Value |
|---|---|
| Date and time | Phase A: **2026-12-01T18:14:59Z – 18:18:31Z**; Phase B builds: **18:26:53Z – 18:27:14Z** and **18:39:47Z – 18:42:04Z**; host compatibility read: **2026-12-01T18:40:26Z – 18:42:50Z**; **Phase B installation: 2026-12-02T14:03:18Z – 14:24:46Z** |
| Operator | Phase A: not a named human. **Phase B installation: executed by the assistant session under the owner's explicit authorization (change `ULTRANET-GAMES-GATE2-2026-12-02`)** |
| Host | **`ubuntu-4gb-nbg1-2`**, root, reached over the `production-faucet` SSH alias — no secret material recorded |
| Approved maintenance window | **`2026-12-02T14:00:00Z – 2026-12-02T16:00:00Z`** (change `ULTRANET-GAMES-GATE2-2026-12-02`); every command re-checked `date -u +%s` against it on the host and the script exited `40` outside it |

## The checks

| Check | Expected result | Actual result | Evidence |
|---|---|---|---|
| Pre-deployment snapshot | Existing services and configuration recorded | **PASS** — host `ubuntu-4gb-nbg1-2`; `ultranet`, `ultranet-records`, `ultranet-faucet` all `active`; Caddy unit and config identified; config sha256 recorded; current public responses recorded. A fresh rollback **copy was not taken** (that is a write) — three pre-existing copies exist | Phase A, rows 1–6 and 10 |
| Games binary | Correct version and SHA-256 | **PASS — installed and read back on the host.** `/opt/ultranet-games/ultranet-games`, **19 082 416 bytes**, `root:root`, mode `0755`, SHA-256 **`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`** — identical to the cold-build artifact, to the staged copy, and to the local file. `cmp -s` staged-vs-installed **exit 0**. Staged copy removed afterwards (14:24:46Z); the installed file still hashed to the same value then | Phase B installation, rows 4–9 and 11 |
| Dedicated system user | Correct ownership and permissions | **PASS** — `ultranet-games` created 14:07:06Z; **UID 993, GID 984**, shell `/usr/sbin/nologin`, home field `/home/ultranet-games` (see the deviation note). `/opt/ultranet-games` is `root:root 0755` — and **already existed** before the window, so the directory step created nothing | Phase B installation, rows 1–3 |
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
| Rollback readiness | Documented rollback path available and verified | **PARTIAL** — the **canonical and secondary Caddyfile backups exist and are verified** against the baseline (Phase B installation, rows 10–13), which is the part this window authorized. The rehearsal itself has **not** run, and nothing is public yet, so there is nothing to roll back | Phase B installation, rows 10–13 |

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

* **This run was incremental, not cold.** The target directory was warm from earlier runs, so cargo recompiled
  only the `UltraNet` crate (package version 3.0.0) and relinked (`21.01s`). That is why a **cold rebuild was then
  run separately** — see "Phase B cold rebuild" below — and why the provenance of the artifact rests on *that*
  run, not on this one.
* **`--locked` was honoured.** `Cargo.lock` is unchanged (`git diff --quiet Cargo.lock`) and the tree is still
  clean after the build, so the artifact comes from committed sources, not from a modified tree. The hardlink
  count of 2 is cargo's own link from `target/release/deps/ultranet_games-…`: same inode, same bytes.

## Phase B cold rebuild — 2026-12-01, isolated target dir. Nothing installed.

The requirement was a build that could not have reused anything: an empty `CARGO_TARGET_DIR`, not another run
against the warm one. Every row below was read from that run.

| # | Field | Value |
|---|---|---|
| 1 | Command | `CARGO_TARGET_DIR=/home/valerian/.kombai/builds/games-gate2/cold-target-20261201_183841 cargo build --release --locked --bin ultranet-games` |
| 2 | Isolation | the directory **did not exist** before the run (`test ! -e`), was created empty, reported `PRE_EXISTING_ENTRIES=0`, and grew to **2.0 GB** during it |
| 3 | Not a cache replay | **619 `Compiling` lines**; `RUSTC_WRAPPER` empty, `SCCACHE_DIR` empty, no `sccache` and no `ccache` in `PATH`, no `~/.cargo/config.toml` and no `.cargo/config.toml` in the repo — so every crate was compiled from source here |
| 4 | Source | HEAD `41339e94c483cf88e114197854f57d5d83775da7`, branch `feat/games-marketplace`, `TREE_MODIFIED=0` at start; `--locked`, `Cargo.lock` unchanged |
| 5 | Toolchain and build host | `DESKTOP-8261KCF`, WSL2, Ubuntu 26.04 LTS, kernel `6.6.87.2-microsoft-standard-WSL2`, 24 vCPU, glibc 2.43; `cargo 1.97.0 (c980f4866 2026-06-30)`, `rustc 1.97.0 (2d8144b78 2026-07-07)` |
| 6 | Start / end (UTC) | `2026-12-01T18:39:47Z` → `2026-12-01T18:42:04Z` |
| 7 | Duration | **137 s** (2m 17s) wall clock at default parallelism. The ~1 hour in `INSTALL.md` §1 is a `-j 1` build on a 4 GB host; it is not this machine, and the two figures are not comparable |
| 8 | Exit status | **0** — `Finished \`release\` profile [optimized] target(s) in 2m 17s` |
| 9 | Artifact path | `/home/valerian/.kombai/builds/games-gate2/cold-target-20261201_183841/release/ultranet-games`, mtime `18:42:04Z` |
| 10 | Preserved copy | `/home/valerian/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201` — mode 0644, copied with `cp -p`, **not** inside the repo |
| 11 | Size | **19 082 416 bytes** (18.2 MiB) |
| 12 | Type / architecture | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2, for GNU/Linux 3.2.0, not stripped`; `BuildID[sha1]=b2c3790c7a375c553a327c6b7a7714199e7c756f` |
| 13 | SHA-256 | **`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`** — read twice, identical; the preserved copy hashes the same |
| 14 | Direct `DT_NEEDED` | `libssl.so.3`, `libcrypto.so.3`, `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2` (`readelf -d`). `libz.so.1` and `libzstd.so.1` appear in `ldd` as transitive dependencies |
| 15 | Highest required GLIBC version | **`GLIBC_2.34`** — `objdump -T` sorted, last versioned symbol; the tail is `2.29, 2.30, 2.32, 2.33, 2.34` |
| 16 | Build log | `/home/valerian/.kombai/builds/games-gate2/cold-build-20261201_183841.log`, 22 126 bytes, sha256 `fb2b49abb38d44614a136232abc164077d6b2d1fa8647ac785ce4c3883e08bdf` |

**The cold build reproduced the warm hash byte for byte** — same SHA-256, same `BuildID`, same 19 082 416 bytes.
So the earlier hash is **not superseded: it is confirmed.** The only claim that changes is provenance, which no
longer rests on a warm target directory. Had the two differed, the cold build's hash would have replaced the
earlier one everywhere and the earlier artifact would have been withdrawn; they did not, so nothing in the package
needs its hash rewritten.

## Production host — GLIBC and library compatibility, read-only

`ubuntu-4gb-nbg1-2` over the `production-faucet` alias, **2026-12-01T18:40:26Z** and re-read at **18:42:50Z**.
Read-only: no package installed, no file written, no service or config touched.

| # | Check | Command | Result |
|---|---|---|---|
| 1 | Timestamp | `date -u` | `2026-12-01T18:40:26Z` (first read), `2026-12-01T18:42:50Z` (confirmation) |
| 2 | Hostname | `hostname` | `ubuntu-4gb-nbg1-2` |
| 3 | OS / kernel | `/etc/os-release`, `uname -r` | Ubuntu 24.04.4 LTS, `6.8.0-147-generic` |
| 4 | Architecture | `uname -m`, `dpkg --print-architecture` | `x86_64`, `amd64` — matches the ELF's `x86-64` |
| 5 | GLIBC installed | `ldd --version` — **exit 0** | `ldd (Ubuntu GLIBC 2.39-0ubuntu8.12) 2.39`; `getconf GNU_LIBC_VERSION` → `glibc 2.39`, exit 0 |
| 6 | The required symbol version is exported | `objdump -T /lib/x86_64-linux-gnu/libc.so.6 \| grep -c GLIBC_2.34` | **213** `GLIBC_2.34` symbols (76 `GLIBC_2.39`), so the version is present, not merely a larger number |
| 7 | Loader the ELF names | `ls -l /lib64/ld-linux-x86-64.so.2` | present → `../lib/x86_64-linux-gnu/ld-linux-x86-64.so.2` |
| 8 | `libssl.so.3` | `ldconfig -p`, then `ctypes.CDLL("libssl.so.3")` | **RESOLVED** — `/lib/x86_64-linux-gnu/libssl.so.3`, 696 512 B, 2026-09-16 |
| 9 | `libcrypto.so.3` | same | **RESOLVED** — 5 309 400 B |
| 10 | `libz.so.1` | same | **RESOLVED** → `libz.so.1.3` |
| 11 | `libzstd.so.1` | same | **RESOLVED** → `libzstd.so.1.5.5` |
| 12 | `libgcc_s.so.1`, `libm.so.6` | `ls -l` | present (both are direct `DT_NEEDED` of the ELF) |

**Correction, recorded because it nearly became a false finding.** The first sweep piped `ldconfig -p` through
`grep " $s "`, which needs a space *before* the name — and `ldconfig` lines begin with a tab, so all four sonames
reported `NOT FOUND` on a host that has all four. The on-disk listing and the loader-level `ctypes.CDLL`
resolution are the corrected evidence, and rows 8–11 are those. A grep pattern is not a test; it was reported as
one when it should not have been.

### Compatibility assessment — **COMPATIBLE**

| Requirement, from the ELF | Host provides | Verdict |
|---|---|---|
| `GLIBC_2.34` — highest versioned symbol needed | glibc **2.39**, exporting 213 `GLIBC_2.34` symbols | **satisfied** |
| `libssl.so.3`, `libcrypto.so.3` — direct `DT_NEEDED` | both resolve through the loader | **satisfied** |
| `libz.so.1`, `libzstd.so.1` — transitive | both resolve | **satisfied** |
| `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2` | all present | **satisfied** |
| x86-64 dynamically-linked PIE | `x86_64` / `amd64` | **satisfied** |

**No rebuild is needed, on the host or anywhere else**: the ELF needs 2.34, the host has 2.39. Had `ldd --version`
answered below 2.34, the recommendation would have been the opposite — build on the host — and no library would
have been installed to force this artifact to work.

**What COMPATIBLE does not mean.** It is a static statement about symbols, sonames and architecture. It does not
prove the process starts, binds `127.0.0.1:8095`, reads the ledger, or accepts the credentials — those are the
first `ExecStart` and Phase C. That is why the `Games binary` row above stays **PARTIAL**: it moves only when the
host's own `sha256sum /opt/ultranet-games/ultranet-games` returns
`3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`.

## Phase B installation — executed 2026-12-02, window 14:00Z–16:00Z

Change `ULTRANET-GAMES-GATE2-2026-12-02`, owner-approved, scope limited to eight items. Every command re-checked
the window on the host (`date -u +%s` against `1796220000..1796227200`) and the hostname, and each script exited
non-zero rather than proceeding when a guard failed.

| # | UTC | Action | Result |
|---|---|---|---|
| 1 | 14:03:18 | `getent passwd` / `getent group` / `id` | neither existed — `passwd_exit=2`, `group_exit=2`, `id: no such user` |
| 2 | 14:07:06 | `sudo -n useradd --system --user-group --no-create-home --shell /usr/sbin/nologin ultranet-games` | `useradd_exit=0`; `ultranet-games:x:993:984::/home/ultranet-games:/usr/sbin/nologin`; `ultranet-games:x:984:`; `id` → `uid=993 gid=984` |
| 3 | 14:15:30 | `/opt` and `/opt/ultranet-games` checked, then `install -d -o root -g root -m 0755` | **the directory already existed** — `root:root 0755`, dated Nov 21, `entry_count=0`; `install_d_exit=0` was a no-op |
| 3b | 14:15:52 | destination and staging path pre-check | `destination free: /opt/ultranet-games/ultranet-games does not exist`; `staging free: /tmp/ultranet-games-41339e9-cold-20261201 does not exist` |
| 4 | 14:17:42 | local artifact preflight | hash match, `size=19082416 bytes`, ELF x86-64, `BuildID b2c3790c…` |
| 5 | 14:21:14 | `scp -p` to `/tmp/ultranet-games-41339e9-cold-20261201` | `scp_exit=0`; staged `sha256sum` = `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1`; `size=19082416 owner=root:root mode=644` |
| 6 | 14:21:34 | `sudo -n install -o root -g root -m 0755` staged → `/opt/ultranet-games/ultranet-games` | `install_exit=0`; installed hash identical; `cmp_exit=0`; `path=/opt/ultranet-games/ultranet-games size=19082416 owner=root:root mode=755`; `elf_magic=7f454c46` |
| 7 | 14:21:59 | Caddyfile baseline check, then the **canonical** backup | `current=52111a8c…` = `baseline=52111a8c…`; `mkdir_exit=0`; `cp_canon_exit=0`; `cmp_canon_vs_source=0`; canonical hash = baseline — **verified before the secondary existed** |
| 8 | 14:21:59 | **secondary** copy, verified against source **and** canonical | `cp_sec_exit=0`; `cmp_sec_vs_source=0`; `cmp_sec_vs_canon=0`; secondary hash = baseline |
| 9 | 14:22:24 | final sweep | account, directory, installed binary, `cmp`, backups, and the negative checks below |
| 10 | 14:24:46 | staged copy removed after five preconditions | `rm_exit=0`; `staged file no longer exists`; installed hash re-read and unchanged |

**Backups, as recorded:**

```
52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf  /etc/caddy/Caddyfile
52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf  /root/gate2-backup/Caddyfile.20261202T142159Z
52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf  /etc/caddy/Caddyfile.pre-20261202T142159Z
path=/etc/caddy/Caddyfile               owner=root:root mode=644 size=3214
path=/root/gate2-backup/…142159Z        owner=root:root mode=644 size=3214
path=/etc/caddy/Caddyfile.pre-…142159Z  owner=root:root mode=644 size=3214
dir=/root/gate2-backup owner=root:root mode=700
```

**Negative checks — the things this window was not allowed to do, confirmed not done at 14:22:24Z:**

| Check | Observed |
|---|---|
| Service started? | `systemctl is-active ultranet-games` → `inactive` (`exit 4`); **no unit file** at `/etc/systemd/system/ultranet-games.service` |
| Anything listening? | `ss -ltnp \| grep -c 8095` → **0** |
| Caddy touched? | `systemctl is-active caddy` → `active`, `NRestarts=0`, `ActiveEnterTimestamp 2026-11-15 06:49:01 UTC` — not reloaded; `Caddyfile` mtime still `2026-10-31 13:38:53` |
| Credentials or env created? | `/etc/ultranet-games` exists (dated Nov 21) but `/etc/ultranet-games/games.env` → **No such file or directory** |
| Cloudflare, wallet, ledger, database | not touched — no command in this window addressed any of them |

**One deviation, recorded rather than smoothed over.** The authorized `useradd` command used
`--user-group --no-create-home` and omitted `--home-dir`, so the passwd home field is `/home/ultranet-games` while
`INSTALL.md` §2 documents `--home-dir /var/lib/ultranet-games`. No home directory was created either way, and the
unit uses `WorkingDirectory=/opt/ultranet-games`, `StateDirectory=` and `ProtectHome=true`, so this is a cosmetic
difference between a doc and a host field — but it is a difference, and reconciling it (a `usermod -d`, or a docs
change) is a separate approval this window did not include. **It was reconciled afterwards, by the operator, in a
separate act: see "Post-installation corrective action" below, which records both the verified result and the
fact that the correction itself fell outside the eight authorized items.**

**Evidence that does not exist.** The host has no `file` binary (`bash: file: command not found`), so the ELF type
was evidenced by `od -An -tx1 -N4` returning `7f454c46` plus byte-identity with the locally inspected artifact —
not by `file`. No `file` output is claimed.

## Post-installation corrective action — the account's home field

**This is a separate act, recorded after the window's eight authorized items, and it does not rewrite them.**
It was performed by the operator in their own session, not by this session; the Phase B rows above stand exactly
as they were written, including row 2's raw `getent` output showing `/home/ultranet-games`.

`WINDOW-EVIDENCE.md` has no `NOT PROVIDED` here on purpose — every value below was re-read from the host at
**2026-12-02T14:37:05Z**, after the change.

| Field | Verified value | How |
|---|---|---|
| Host | `ubuntu-4gb-nbg1-2` | `hostname` |
| Account | `ultranet-games` | `getent passwd` |
| UID / GID | **993 : 984** — unchanged by the correction | `id -u`, `id -g` |
| Original home field | `/home/ultranet-games` | Phase B installation row 2, 14:07:06Z |
| `/home/ultranet-games` | **does not exist** | `ls -ld` → `No such file or directory`, exit 2 |
| `/var/lib/ultranet-games` | **exists**; `root:root`, mode **0755**, mtime `2026-11-21 19:20:30Z` — predates the window and has never been chowned | `ls -ld`, `stat` |
| Command executed | `usermod --home /var/lib/ultranet-games ultranet-games` | as reported by the operator; **not executed by this session** |
| Home field after | **`/var/lib/ultranet-games`** | `getent passwd ultranet-games` |
| Shell after | **`/usr/sbin/nologin`** — unchanged | `getent passwd` field 7 |
| systemd unit | **not installed**; `is-active` → `inactive` (exit 4) | `ls /etc/systemd/system/ultranet-games.service`, `systemctl is-active` |
| Execution timestamp | **not captured directly.** The OS keeps no per-field history for `/etc/passwd` | see below |

**On the timestamp.** No command log, journal line or shell history was read, so the moment `usermod` ran is not
recorded as an event. What exists is a file-level bound: **`/etc/passwd` mtime `2026-12-02 14:35:01.062233930Z`**
— the last write to the account file, which is consistent with the reported correction and could not have been
written by anything else in this work; `/etc/shadow` mtime stayed at `14:07:07Z`, the second the account was
created. That is evidence of *when the record changed*, not of a logged command, and it is recorded as such
rather than presented as a captured time.

**Two things this entry does not claim.**

1. **The correction was outside the window's authorized scope.** The approval covered eight items and changing an
   existing account's home field was not one of them. It happened inside the approved window, it changed no
   access (the field was never used: no home directory existed, and the unit sets `WorkingDirectory=`), and it
   moved the host *towards* `INSTALL.md` §2 rather than away from it — but it is an unapproved write and belongs
   in the change record as one.
2. **The state directory still does not match the documentation — and it has not been corrected.** Observed
   state (read-only, `2026-12-02T14:37:05Z`): `/var/lib/ultranet-games` **exists**, owner/group **`root:root`**,
   mode **`0755`**, mtime `2026-11-21 19:20:30Z`. `INSTALL.md` §3 requires
   **`ultranet-games:ultranet-games`, mode `0700`**. The games database will live in that directory.

   **Status: unresolved. No `chown` and no `chmod` has been run against it**, by this session or (as far as the
   record shows) by anyone else; the mode predates the account entirely. It is a **pre-start blocker**: a
   world-readable database of player addresses and balances is not what the package describes.

   **A recursive `chown` is not authorized, and is not what is needed.** The fix is that one directory —
   `sudo install -d -o ultranet-games -g ultranet-games -m 0700 /var/lib/ultranet-games` (which sets owner, group
   and mode in one step), or `chown ultranet-games:ultranet-games` plus `chmod 0700` on the same path. **No
   `-R`**: at this moment the directory is empty, so recursion would prove nothing and would become dangerous the
   moment the database exists. This needs its own owner approval and is not part of any approval granted so far.

## Step 1 — the systemd unit installed, 2026-12-02, window [16:30Z, 17:30Z)

**`STEP1_RESULT=PASS`, installer exit 0.** This section records one step and nothing beyond it: the unit file was
installed, verified and loaded by the manager. The service was **not** enabled, **not** started and **not**
restarted; no credential was installed, no `games.env` created, no Caddy or Cloudflare change made, no wallet,
ledger, AppChain, payment, reward or payout operation performed.

| Field | Value | How |
|---|---|---|
| Change | `ULTRANET-GAMES-GATE2-2026-12-02` — **Step 1 only** | the approval for this step |
| Window | `[2026-12-02T16:30:00Z, 2026-12-02T17:30:00Z)` — half-open | the installer's own constants, checked locally and again on the host |
| Installer | `step1-install-unit.sh`, SHA-256 `c07205d48f71c9f3898b91be1178782ddb41e6cca1269bc481bddc43beb5ac92` | hashed locally before launch; the invoking shell refused to run on any other value |
| Unit source | `deploy/ultranet-games.service`, SHA-256 `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` | local source, transferred copy and installed file all hashed to this value |
| Start / end, workstation clock | `2026-12-02T16:32:11Z` / `2026-12-02T16:32:14Z` | `date -u` in the invoking shell |
| Start / end, host clock | `2026-12-02T16:31:47Z` / `2026-12-02T16:31:50Z` | `date -u` inside the remote blocks — see the clock note below |

### The installed file

| Field | Value |
|---|---|
| Path | `/etc/systemd/system/ultranet-games.service` |
| Size | 4 894 bytes |
| Owner / group | `root:root` — not owned by the service user, as `INSTALL.md` §3 requires |
| Mode | `0644` |
| `dev:inode` | `2049:129875` — recorded **before** publication and re-read after it |
| SHA-256 | `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` |

Publication was `ln` into the destination, so the name either did not exist or the run refused: the pre-flight and
Gate 6 both observed the destination free, and the link itself was atomic. The bytes were prepared beside the
destination at mode `0600`, hashed against the approved value, then set to `root:root 0644` before the link; the
recorded identity is what the rollback path would have used to prove ownership had it been needed.

### Gates that ran, and what each answered

| Gate | Result |
|---|---|
| 1 — window, local | `window_open at 2026-12-02T16:32:11Z` |
| 2 — remote window and hostname | `remote_window_ok`, `remote_hostname_ok`, `ubuntu-4gb-nbg1-2` |
| 2 — staging path free | `remote_staging_free` |
| 3 — systemd version | `systemd 255 (255.4-1ubuntu8.18)` |
| 4 — installed binary | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` — matched the approved artifact |
| 5 — state directory | `ultranet-games:ultranet-games 700` — matched, and was **read only** |
| 6 — destination free | `destination_free` |
| 7 — staged hash | `4bd4774…` — matched |
| 8 — prepared and published | `temp_final_meta=root:root 644`, `publish_ok identity=2049:129875` |
| 9 — installed bytes | `installed_identity=2049:129875`, `installed_hash=4bd4774…`, `installed_file_ok` |
| 10 — static verification | **`verify: silent`** — `systemd-analyze verify` printed nothing |
| 11 — manager reload | **`daemon_reload_ok`** |
| 12 — manager state | `LoadState=loaded`, `UnitFileState=disabled`, `is-active=inactive`, `manager_state_ok` |
| 14 — staging cleanup | `staging_cleanup_ok`, `staging_state=removed` — no `TEMP_REMAINS` line was printed |

Final manager state, as read by the run: **`LoadState=loaded`**, **`UnitFileState=disabled`**, **`ActiveState=inactive`**.

### Attempt 1 — refused at the remote pre-flight, before any transfer

The installer was launched at `2026-12-02T16:30:00Z` by the workstation clock. The host answered:

```
UTC 2026-12-02T16:29:37Z  HOST ubuntu-4gb-nbg1-2
STOP: the host clock is outside [2026-12-02T16:30:00Z, 2026-12-02T17:30:00Z); refusing the staging file
STOP: remote pre-flight failed (exit 40); nothing was transferred or written
RESULT=FAILED_BEFORE_TRANSFER — the destination unit was not touched
```

**Nothing was transferred and nothing was written**, so there was no rollback to perform and the staging path was
never occupied. The refusal is the gate working: the window is decided by the host clock, and the host clock had
not yet reached the start instant.

### Attempt 2 — inside the window, and it completed

The identical command was re-run once at `2026-12-02T16:32:11Z` local (`16:31:47Z` host), with the installer hash
re-verified first. It passed every gate above and exited 0. There were no further attempts.

### Operational note — the host clock runs about 23 seconds behind this workstation

Measured, not assumed, at the same instant: the workstation sent its pre-flight at `16:30:00Z` and the host
reported `16:29:37Z`; the second attempt was sent at `16:32:11Z` and the host reported `16:31:47Z`. The offset is
consistent at **≈ 23 s** across both observations.

Consequences for any future window:

* A launch at the *local* start instant is **always** marginally before the host's start instant, and will be
  refused with exit 40 exactly as attempt 1 was — even when the authorisation is correct.
* Start at least a minute after the nominal boundary, or fix time synchronisation on the host first.
* The same skew applies at the tail: the installer's own checks stop writing at the **host's** `17:30:00Z`, which
  is about 23 s after the workstation reaches it. Do not plan an operation to finish within a minute of the end.

### Gate 5 and the state directory

Gate 5 read `/var/lib/ultranet-games` as **`ultranet-games:ultranet-games 700`** and did not modify it — the run has
no write to that path at all. This resolves, without rewriting it, item 2 of "Post-installation corrective action"
above: the directory that was observed there as `root:root 0755` now matches `INSTALL.md` §3. The change was made
outside this session and outside this step; this run only observed the result.

### What this step does not claim

It does not claim the binary runs, that the unit starts, or that any request reaches the service. Those are later
steps with their own approvals. It claims exactly this: the approved unit file is installed at the documented path
with the documented owner, group and mode, it verifies silently, the manager has reloaded it, and the manager
currently holds it as `loaded` / `disabled` / `inactive`.

## Final gate decision

- [ ] **PASS** — all required production checks passed.
- [ ] **PARTIAL** — service installed, but one or more required checks remain.
- [ ] **FAIL** — a critical check failed; rollback or remediation required.

| Field | Value |
|---|---|
| Outstanding blockers (as of the installation window, 2026-12-02) | `/var/lib/ultranet-games` now reads **`ultranet-games:ultranet-games 0700`** (Gate 5, read-only, `2026-12-02T16:31:49Z`); the `root:root 0755` recorded above was corrected **outside this session**, and this run did not modify that path; **the systemd unit is installed, verified and loaded — `LoadState=loaded`, `UnitFileState=disabled`, `ActiveState=inactive` — but the service has never been started**; **no `games.env` and no credentials** — `check-config` needs all four before any start; **no Caddy route** for `/api/games/*`, and the Caddyfile is deliberately at the baseline; Cloudflare values for the three groups still unapproved; **apex permanent redirect not implemented (Phase A row 13)**. Closed by this window: operator/window/reference, the binary's presence and hash on the host (`Games binary` is now **PASS**), the account (home field corrected afterwards, outside the authorized scope), and the verified rollback backups. Nothing has been started, so nothing has been validated |
| Rollback performed | `YES / NO` |
| Production configuration changed | `YES / NO` |
| Final approval for public activation | `PENDING / APPROVED / NOT APPROVED` |

Once filled, the answers here are what `docs/GAMES_LIVE_RELEASE_GATES.md` gate 2 is updated from — in the
gate row's own words, with the host's numbers, not with this package's expectations.
