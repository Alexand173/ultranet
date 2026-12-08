# Approval request — Gate 2, Step 2: credentials and the environment file

**EXECUTED 2026-12-02 inside `[19:00Z, 20:00Z)` — first host action 19:01:11Z, last 19:04:44Z (host clock).
Result PASS, recorded in `STEP2-EVIDENCE.md` (commit `1604714`). Approval was not execution: the window ran the
scope below, and nothing outside it. An unfilled field is still not an approval.**

**What Gate 2 deploys.** The `ultranet-games` **platform service**: one process, one database, one catalog and
results API serving **every** game. It is not a game. Deploying it does not deploy, activate, launch or enable any
individual game, and it does not settle which games appear, their tournaments or their payout settings — those are
game-level decisions taken elsewhere by that game's owner, and none of them is made by this request.

**Whose approval this needs.** The **UltraNet platform / production infrastructure authority** — whoever holds
`ubuntu-4gb-nbg1-2` and authorises changes to it. That authority is **Vladan Jotov, UltraNet Platform Owner**
(§8, §10: confirmed 2026-12-02). He is identified here in the **platform** capacity and **not** as a game owner;
no row below attributes platform ownership or infrastructure authority to a game owner. In particular:

* an approval by a **game owner** is **not** an approval for this window. A game owner's authority is over that
  game's catalog, tournament and payout configuration — not over the host, the service account, the credentials,
  the unit or the proxy;
* an approval given for one step's scope does not extend to the next. Step 1 ran under
  `ULTRANET-GAMES-GATE2-2026-12-02` and is recorded in `WINDOW-EVIDENCE.md` — unit installed, manager holds it
  `loaded` / `disabled` / `inactive`, service never started. **That reference is not carried forward here.** §1
  requires its own, because a set of files signed off once has not been signed off for a different set of
  irreversible operations.

**Why the bare word "owner" is avoided below.** In this product "owner" already means something specific and
unrelated: the **owner-scoped game catalog**, gated per session (`deploy/games-gate2/README.md`, the Option C note;
`deploy/games-gate2/VALIDATE.md` §7 and §10). Used bare in an approval document, it makes a **game owner** look
like the authority for a production host. So where this means the authority it says **platform authority**; where it
means the catalog role it says **game owner**.

This request covers the next step only: **the four credentials and `/etc/ultranet-games/games.env`**. It does not
start, enable or restart anything.

## 1. Identification

| Field | Value |
|---|---|
| Service | `ultranet-games` — the shared UltraNet Games **platform service**, one instance serving every game |
| Approving authority | **UltraNet platform / production infrastructure** — **Vladan Jotov, UltraNet Platform Owner**, confirmed 2026-12-02. Named in the platform capacity; not a game owner |
| Change / ticket reference | `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` |
| Named production operator | **Vladan Jotov** |
| Approved window (UTC) | **`[2026-12-02T19:00Z, 2026-12-02T20:00Z)`** — local 20:00–21:00 Europe/Belgrade. **Do not begin before 19:01Z**: the host clock ran ≈23 s behind the workstation in Step 1, so the first minute is written off by design. Record actual start and end |
| Host | `ubuntu-4gb-nbg1-2` |
| Procedure | `deploy/games-gate2/STEP2-CREDENTIALS.md` |
| Scope class | **files-only.** No service start, no socket, no database, no proxy change |
| Not in scope | deploying, activating, launching or enabling any individual game; any game's catalog entry, tournament schedule or payout settings |

## 2. Exactly what will be created

Nothing is overwritten. Preflight checks 5 and 6 stop the run if any of these paths already exists.

| Path | Owner : group | Mode | Bytes |
|---|---|---|---|
| `/etc/ultranet-games` (only if absent) | `root:ultranet-games` | `0750` | dir |
| `/etc/ultranet-games/secrets` (only if absent) | `root:ultranet-games` | `0750` | dir |
| `/etc/ultranet-games/games.env` | `root:ultranet-games` | `0640` | ~6 KB, values from the reviewed template |
| `/etc/ultranet-games/secrets/games-payout-signer.json.cred` | `root:ultranet-games` | `0640` | ciphertext |
| `/etc/ultranet-games/secrets/games-abuse.key.cred` | `root:ultranet-games` | `0640` | ciphertext |
| `/etc/ultranet-games/secrets/games-probe-master.key.cred` | `root:ultranet-games` | `0640` | ciphertext |
| `/etc/ultranet-games/secrets/games-records-peer.key.cred` | `root:ultranet-games` | `0640` | ciphertext |
| `/root/games-staging` | `root:root` | `0700` | **temporary, removed before the window closes** |

The four plaintext secrets exist only inside `/root/games-staging`, only between generation and encryption, and are
shredded (`shred --remove`) before the step ends. No plaintext is written to `/tmp`, none is printed, and none
leaves the host.

## 3. Operations, in order

1. **Preflight, read-only** — the ten checks of `STEP2-CREDENTIALS.md` §7. Any failure stops the run with its own
   exit code and nothing is created.
2. `install -d -m 0700 /root/games-staging`.
3. `keygen --output games-payout-signer.json`, run with a faucet binary whose provenance is verified first (§8.1).
   If the binary already installed at `/opt/ultranet-faucet/ultranet-faucet` hashes to our own build at the approved
   revision, it is used as it stands; otherwise our build is staged at a disposable path, verified on the host and
   removed in §5. `keygen` prints the **address**, which is the only value from this step that reaches a config file.
4. Generate `games-abuse.key`, `games-probe-master.key`, `games-records-peer.key` — 48 random bytes each, straight
   to a file.
5. Create the two directories if absent; record whether it did.
6. `systemd-creds encrypt --with-key=host --name=<id>` for all four, into `/etc/ultranet-games/secrets/`; then
   `chown root:ultranet-games` and `chmod 0640`.
7. Install `games.env` from `deploy/games-gate2/games.env.proposed`, then set `GAMES_PAYOUT_ADDRESS` to the address
   from 3 and confirm `GAMES_CORS_ORIGINS` and `GAMES_CHESS_CHAIN_ID`.
8. Verify — §4 below.
9. `shred --remove` the four plaintexts, remove `/root/games-staging`, and remove any staged `ultranet-faucet`
   binary that §8.1's staged-build branch required.
10. Record the evidence and stop.

## 4. Verification that must be recorded

| Check | Pass condition |
|---|---|
| Metadata | the table in §2, read by `stat`, path by path |
| Each credential decrypts, and is bound to its id | `systemd-creds decrypt --with-key=host --name=<id> <file> /dev/null` exits 0 for all four; a deliberately wrong `--name` fails |
| `games.env` completeness | required names present; `GAMES_PAYOUT_ADDRESS` is 64 lowercase hex; both `_PAYS` are `false`; `GAMES_CORS_ORIGINS` has no trailing slash and no `*` |
| Ciphertext hashes | `sha256sum` of `games.env` and each `.cred`, recorded (these are safe to print; the plaintexts are not) |
| Nothing left behind | `/root/games-staging` absent or empty |
| State untouched | `systemctl is-active` = `inactive`; `UnitFileState` = `disabled`; no new socket on 8095 |
| What option A proves, and what it cannot | record the two separately: systemd establishes that all four sources exist and decrypt; `check-config` adds the address↔key match, the abuse key's minimum length and the CORS parse — but it **never reads `games-probe-master.key`**, and reads the peer secret only when `GAMES_RECORDS_URL` is set, which it is not |

The **address ↔ key** match and the **`GAMES_CORS_ORIGINS` parse** cannot be proven without the manager
materialising credentials. **Option A was confirmed on 2026-12-02** by the UltraNet platform authority; §8.2 records
what that row establishes and what it deliberately does not — a name.

* **A — transient unit (CONFIRMED 2026-12-02).** A `systemd-run` unit carrying the same four `LoadCredentialEncrypted=`
  properties and the same `EnvironmentFile=`, running only `/opt/ultranet-games/ultranet-games check-config`. It
  starts no service, binds no socket, enables nothing and leaves no unit behind. **It has not been executed or
  validated yet**: this request records it as the chosen method, not as a proven one, and the window must run it
  and record either `check-config`'s output or the failure that stopped it.
* **B — defer to Step 3 (fallback only).** If A fails for a reason that belongs to the technique rather than to
  the configuration, the checks happen in `ExecStartPre` at the first start; a failure there stops the start before
  a socket exists. Step 2 then ends structurally verified only, and the evidence says so. Switching to B inside
  the window is a decision the operator writes down, not one taken silently.

### 4.1 Already observed, read-only — recorded once, not re-run as a substitute for the window

| Fact | Value | When and where |
|---|---|---|
| Host credential key | `/var/lib/systemd/credential.secret` — exists, regular file, `root:root`, mode `0400`, 4112 bytes | observed 2026-12-02 on `ubuntu-4gb-nbg1-2` |

Verified with existence, type and readability tests plus one metadata listing. **No contents were read, copied,
hashed or changed**, and no `systemd-creds` command was run. This settles preflight check 8's *existence*
precondition and nothing else: the window still re-reads the file, because a window that trusts an earlier
observation is not a check. Detail in `STEP2-CREDENTIALS.md` §6.1 and `STEP2-EVIDENCE.md` §2.

## 5. Rollback

Triggered by any failed check after a file is created. Removes **only** what this execution created: the seven
paths under `/etc` in §2 (the two directories only if this step created them and they are empty), the staging
directory `/root/games-staging` with any plaintext still in it, and — if §8.1's staged-build branch was used — the
staged `ultranet-faucet` binary. It leaves the host exactly at the end of Step 1: unit installed, `loaded` / `disabled` /
`inactive`, no credentials, no environment file, no staged binary.

**Never removed by this rollback:** the unit or its reload state, `/opt/ultranet-games`, the games binary,
`/opt/ultranet-faucet/ultranet-faucet`, `/var/lib/ultranet-faucet`, `/var/lib/ultranet-games`, the Caddyfile backups,
any Caddy or Cloudflare change. No `daemon-reload` is run — no unit file changes in this step.

## 6. Excluded, explicitly

* Starting, restarting, stopping, enabling or disabling `ultranet-games` — that is Step 3.
* Any request to `http://127.0.0.1:8095` — there is nothing listening until Step 3.
* `/etc/caddy/Caddyfile`, `caddy validate`, `caddy adapt`, `systemctl reload caddy`, Cloudflare — Step 4 and later.
* `systemd-creds setup` — not run in any case. The host key already exists (§4.1), and enabling encryption at rest
  is its own change; if it were absent, the run would stop rather than run `setup`.
* `systemctl daemon-reload` — Step 2 changes no unit file, so there is nothing to reload.
* Installing `ultranet-faucet` under `/opt/…` or into any systemd path — a staged binary, if one is needed at all,
  is disposable and removed before the window closes (§8.1).
* Any wallet, ledger, AppChain, payment, reward or payout operation. The wallet is generated **unfunded**
  (`PAYOUT WALLET STATUS: DISABLED`, `WINDOW-REQUEST.md` §9.3 C) and nothing is sent to it.
* Any `GAMES_OPERATOR_TOKEN` or `ULTRANET_ADMIN_TOKEN` in `games.env`.
* Any change to application code, the unit, the binary or the reviewed template.
* `git push`, merge or deploy.

## 7. Inputs, with hashes where a hash is meaningful

| Input | SHA-256 | Note |
|---|---|---|
| Installed binary (host, verified in Step 1) | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | unchanged; this step does not touch it |
| Unit (installed in Step 1) | `4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` | unchanged |
| `deploy/games-gate2/games.env.proposed` | `d2fdb7844b6ac6ae422e7724b6ff47eadfacf9bec88c2fc1e999bcb8062524b6` | the reviewed template; the installed file differs only in `GAMES_PAYOUT_ADDRESS` and the confirmation of `GAMES_CORS_ORIGINS` |
| The four `.cred` files | **not knowable in advance** | generated in the window; their ciphertext hashes are recorded after creation |
| `GAMES_PAYOUT_ADDRESS` | **not knowable in advance** | produced by `keygen` in the window; it must never be invented or copied |
| `ultranet-faucet` reference build (§7.1) | `c5b9d4abb0f18a94ba6704dc6943d3b3f79b68802b90545acb0c843d87274a62` | built from `7ce8b5b` on `feat/games-marketplace` with rustc/cargo 1.97.0, `--locked`, exit 0, 14,622,256 bytes. **The production binary has not been checked against it**; the host is measured in the window and never assumed (§8.1) |
| Host credential key | **observed 2026-12-02** — `root:root 0400`, 4112 bytes | metadata only; not a hash of a secret (§4.1) |

### 7.1 The `ultranet-faucet` reference build — recorded 2026-12-02

Built locally from this repository, for the host-side comparison inside the window.

| Field | Value |
|---|---|
| Binary | `ultranet-faucet` |
| Local artifact | `target/release/ultranet-faucet` — kept in place; not copied, installed or transferred |
| `FAUCET_SHA256` | `c5b9d4abb0f18a94ba6704dc6943d3b3f79b68802b90545acb0c843d87274a62` |
| Source revision | `7ce8b5b410db25deed3e25488689a365f3b6dfbf` |
| Branch | `feat/games-marketplace` |
| Rust | `rustc 1.97.0 (2d8144b78 2026-07-07)` |
| Cargo | `cargo 1.97.0 (c980f4866 2026-06-30)` |
| Build command | `cargo build --release --locked --bin ultranet-faucet` |
| Build result | successful, exit code 0 |
| Artifact size | `14,622,256` bytes |

**Disclosed limits of this record.**

* **The production-installed binary has not been checked.** Nothing here says the copy at
  `/opt/ultranet-faucet/ultranet-faucet` matches this hash or has been looked at at all: no host contact is
  authorised outside the window. This hash is a reference to compare *against*, not a finding.
* The build used an **existing warm `target/` directory** — the dependency artifacts were already present, so only
  the `UltraNet` crate was compiled and linked. It is a legitimate `--locked` build from the revision above, but it
  is not a cold build.
* **Reproducible faucet builds have not been demonstrated.** Reproducibility was shown only for `ultranet-games`.
* A host hash that **does not match** is therefore possible with nothing wrong on the host, and on its own does not
  establish that the installed binary is incorrect.

**How this is used.** Inside the approved execution window, `sha256sum /opt/ultranet-faucet/ultranet-faucet`
compared against `FAUCET_SHA256` determines which §8.1 path applies. No branch is selected in advance.

## 8. Approvals required before this window

**Four fields, all four answered on 2026-12-02.** They are answered together and this approval is that answer; it
authorises preparation and execution inside the window, and executes nothing by itself. Nothing was filled in on
anyone's behalf, and no value was inferred from a neighbouring document. The authority whose approval counts is
defined at the top of this file — the UltraNet platform / production infrastructure authority, here **Vladan
Jotov**. A **game owner** is a different role, does not hold this host, and **its approval is not an approval for
this window**.

| # | Field | State | Note |
|---|---|---|---|
| 1 | Change reference | **`ULTRANET-GAMES-GATE2-STEP2-2026-12-02`** | confirmed 2026-12-02; distinct from Step 1's reference, which does not carry over |
| 2 | Named production operator | **Vladan Jotov** | confirmed 2026-12-02; the person who runs it |
| 3 | Named platform approver | **Vladan Jotov — UltraNet Platform Owner** | confirmed 2026-12-02; the platform / production capacity above, not the game-owner role. The same person as field 2 — see the note below |
| 4 | Approved execution window | **`[2026-12-02T19:00Z, 2026-12-02T20:00Z)`** — local 20:00–21:00 Europe/Belgrade | confirmed 2026-12-02. **Do not begin before 19:01Z**: the host clock ran ≈23 s behind the workstation in Step 1, so the extra minute is deliberate, not slack. Finish before 20:00Z |

**One person holds both roles.** Fields 2 and 3 are the same individual: the approver is also the operator. That is
recorded rather than glossed — the separation this document otherwise assumes between whoever authorises and whoever
executes is **not present** in this window, so nobody independent checks the operator's work during it. The
compensating control is the record: every answer in `STEP2-EVIDENCE.md` comes from the host, and the gate row does
not move on anything this window reports about itself.

Two things are deliberately **not** on this list. The confirmed decisions are in §8.2 and are not asked again. The
`ultranet-faucet` branch is not a field either: §8.1's procedure is fixed, and the hash measured on the host inside
the window decides which branch runs — choosing one now would be choosing without the measurement.

### 8.1 The `ultranet-faucet` binary — established facts, and the fixed procedure

`keygen` is the only thing this step needs from that binary, and it needs nothing else from it: it takes
`--output <path>`, generates a Dilithium keypair, refuses a file named `sovereign_keys.json`, and refuses to
overwrite an existing path (`keygen()` in `src/bin/ultranet-faucet.rs`). **It reads no environment, no `games.env`
and no credential** — so it can be run by a binary that has never been configured.

| Question | Answer | Where it comes from |
|---|---|---|
| Authoritative source | `src/bin/ultranet-faucet.rs` in this repository — same crate as the installed games binary | the file, and `Cargo.toml` |
| Build procedure | `cargo build --release --locked --bin ultranet-faucet` | `deploy/README.md`, `deploy/games-gate2/INSTALL.md` §5.1, `deploy/faucet-staging-install-preflight.md` |
| Toolchain | pinned **1.97.0**, `--locked` against `Cargo.lock` | `rust-toolchain.toml`; `cargo --version` measured 1.97.0 |
| Installed path on the host | `/opt/ultranet-faucet/ultranet-faucet`, `root:root 0755` | `deploy/README.md`, `docs/FAUCET_OPERATIONS.md` |
| The documented way to run `keygen` on the host | `/opt/ultranet-faucet/ultranet-faucet keygen --output …` | `docs/FAUCET_OPERATIONS.md` |
| Can it be built here and transferred? | **Yes** — the pattern is already written down: verify the revision, build `--locked`, record the checksum, copy to a **disposable** path, compare the checksum on the host, and never install it under `/opt/…` for that purpose | `deploy/faucet-only-smoke-test.md`, "From the approved clean checkout", and its closing sentence on the disposable copy |
| How can its revision be verified? | **Only by hash.** The binary embeds no revision and has no `--version`: `main()` accepts `serve`, `check-config`, `preview` and `keygen`, nothing else, and there is no `build.rs` | `src/bin/ultranet-faucet.rs`; absence of `build.rs` at the repository root |
| Evidence required before it may be used | the full commit, a clean tree, the pinned toolchain, `sha256sum` of the build (64 hex), and **on the host**: a matching hash of either the installed binary or the staged copy, read back before execution | the two rows above |

**Procedure — measure first; the measurement, not a preference, decides which of the two branches runs:**

1. **Build the reference artifact** on the build host at the revision that produced the installed games binary:
   `test "$(git rev-parse HEAD)" = "<approved revision>"`, `test -z "$(git status --porcelain --untracked-files=all)"`,
   `cargo build --release --locked --bin ultranet-faucet`, then `sha256sum target/release/ultranet-faucet` →
   `FAUCET_SHA256`. Record the commit and the hash together.
2. **Measure the host's installed binary, read-only**: `sha256sum /opt/ultranet-faucet/ultranet-faucet`.
   * **Equal to `FAUCET_SHA256`** → **the preferred branch.** It is the same binary from the same revision. Run
     `keygen` with it. No new file reaches the host, so this branch has the smallest blast radius.
   * **Not equal** → do **not** use it. Use only a verified reference build of our own, staged at a **disposable**
     path, its hash checked **on the host** before execution, `keygen` run from there, and the copy deleted in the
     cleanup of §5. It is never installed under `/opt`, never placed in a systemd path, and never left behind.
3. Either way, `GAMES_PAYOUT_ADDRESS` is exactly what `keygen` printed, and the key never leaves the host.

**No branch is chosen in advance.** Both are authorised as part of this procedure and neither is selected ahead of
time; which one runs is an *outcome* of the hash comparison, read on the host, inside an authorised window. Nothing
here is executed now: no `keygen`, no `ultranet-faucet`, no build, and no host contact.

**Why not generate it somewhere else.** That would put the payout key on a second machine. The runbook's rule is
that no plaintext leaves the host, and this is the one key that signs money.

**Gaps that remain open, stated rather than assumed:**

| Gap | Consequence |
|---|---|
| The host's current faucet binary has **never been measured by this session** — no host contact is authorised outside the window. A hash was recorded once: `docs/runbooks/chain-reset-2026-11-15-attestation.md` row 17, `befd96478716f96fb8b601f0453388cfe4cc8e8b0e7ad9c2dc1e100d91dcf8ea` | That value is **historical**. Step 2 re-measures it; comparing against a document instead of the host would be comparing against the past |
| `ultranet-faucet` has **not** been shown to build reproducibly. Reproducibility was demonstrated only for `ultranet-games` (isolated-target rebuild, byte-identical) | A rebuild may legitimately differ from the installed binary, in which case the staged-build branch applies and the disposable copy is used |
| Whether the installed faucet binary is at the approved revision | Unknown until measured. The faucet has its own deployment history, so "it is installed, therefore it is current" is exactly the assumption to avoid |

**If none of this can be satisfied in the window**, the decision is `NOT RESOLVED`: do not substitute an arbitrary
binary, do not generate the key on another machine, and stop — the missing information is the measured hash of the
host's binary and a reproducible build of our own.

### 8.2 Confirmed decisions — preserved, and not asked again

Recorded as decisions taken on 2026-12-02 by the UltraNet platform authority for this change — **Vladan Jotov,
UltraNet Platform Owner**, named in §8 and §10. They are **not** questions for the approver to answer again, and
they record the decision on its date rather than a signature applied to this document.

| Decision | State |
|---|---|
| `GAMES_CORS_ORIGINS` | **CONFIRMED 2026-12-02** — exactly `https://dashboard.ultranetwork.cc`, no trailing slash, no wildcard. The apex is deliberately not added |
| Verification method | **CONFIRMED 2026-12-02: option A**, the transient `systemd-run` `check-config`. Still to be executed and validated (§4); option B remains the recorded fallback |
| Payout wallet and financial operations | **CONFIRMED: the wallet stays unfunded for the whole of Step 2**, and no payout, reward, transfer or other financial operation runs in it. The step generates a key and writes its **address** into `games.env`; it funds nothing, sends nothing, and both `GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false` |
| `ultranet-faucet` branch | **Not a decision.** The procedure in §8.1 is authorised as written; which branch runs is decided by the hash measured on the host inside the window, never in advance |
| Offline encrypted copy of the payout signer | **YES — confirmed 2026-12-02.** A copy is made to an **encrypted offline USB** device, access restricted to **Vladan Jotov**. This is the storage decision: it is **not** evidence that a copy exists, no copy is made here, and §6 keeps the making of it outside this window |
| `/etc/ultranet-games` existence | **`NOT PROVIDED`** — a host fact read in preflight; creating it is in scope, and whether this step created it is recorded |
| Scope exclusions of §6 | **unchanged**, and accepting them is part of approving this window |

## 9. What this request does not establish

* **It does not establish Gate 2 PASS.** The website gate asks whether `/api/games/*` reaches a running games
  service. Step 2 installs files; it starts nothing, binds no socket and adds no proxy route, so the origin still
  answers `404` afterwards and `docs/GAMES_LIVE_RELEASE_GATES.md` Gate 2 stays **PARTIAL**.
* **It does not start the service.** The first `ExecStart` — the first time the binary runs as `ultranet-games`,
  creates its database and proves its configuration through `ExecStartPre` — is **Step 3**, with its own approval.
  This request does not authorise it, and completing Step 2 is not evidence for it.
* **It does not prove the binary runs.** Nothing here executes `serve`.
* **It does not change the unit, the binary, the proxy or Cloudflare** — and it triggers no `daemon-reload`, because
  no unit file changes.
* **It does not deploy, activate, launch or enable any individual game.** Gate 2 prepares the shared `ultranet-games`
  service: one process, one database, one catalog and results API that serves every game. Which games appear,
  whether a catalog entry is published, a tournament's schedule, a game's pricing and its payout settings are
  game-level decisions belonging to that game's **owner**, taken elsewhere, and none of them is made, changed or
  approved here — which is exactly why `GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false`.

## 10. Sign-off

| Item | Value |
|---|---|
| Approving authority | **UltraNet platform / production infrastructure** — not a game owner |
| Approved by (named platform approver) | **Vladan Jotov — UltraNet Platform Owner**, confirmed 2026-12-02 |
| Named production operator | **Vladan Jotov** |
| Change reference | `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` |
| Window (UTC start / end) | **`[2026-12-02T19:00Z, 2026-12-02T20:00Z)`** — local 20:00–21:00 Europe/Belgrade; not before **19:01Z** (host-clock precaution) |
| Scope approved | the shared `ultranet-games` service; **no individual game is deployed, activated or enabled** |
| Verification option (A transient unit / B defer to Step 3) | **A — confirmed 2026-12-02; still to be executed and validated in the window** |
| `GAMES_CORS_ORIGINS` confirmed as one origin | **yes — exactly `https://dashboard.ultranetwork.cc`, confirmed 2026-12-02** |
| Wallet unfunded; no payout, reward or transfer during Step 2 | **confirmed** |
| `ultranet-faucet` branch | **determined by the hash measured in the window — not chosen in advance** |
| Offline encrypted payout-signer copy | **YES — encrypted offline USB, access restricted to Vladan Jotov**; decided 2026-12-02, **not yet created** |
| Exclusions of §6 accepted | **YES — confirmed 2026-12-02** |

Every row above is now written down, and that is the whole of what this document grants: preparation up to the
window, and execution inside it under §2–§6. **Nothing has run.** Step 2 begins only after `19:01Z` on 2026-12-02
and only within the approved scope — not before the boundary, not "just to look", and not with a value substituted
for a missing one.
