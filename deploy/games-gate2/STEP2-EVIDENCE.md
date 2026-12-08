# Step 2 — evidence form (credentials and `games.env`)

**Status: EXECUTED 2026-12-02 inside the approved window `[19:00Z, 20:00Z)`, first action 19:01:11Z. Every value
below is what the host answered.** The service was not started and still is not running. `NOT PROVIDED` remains
only where a human signature belongs.

It records one thing: the execution of Step 2 under its own approved window — the four encrypted credentials and
`/etc/ultranet-games/games.env`. It is filled from what the host actually answers, never from what the runbook
expects. Blank is not a pass.

| Source of truth | Use |
|---|---|
| `deploy/games-gate2/STEP2-CREDENTIALS.md` | the procedure, the preflight checks and their stop codes, the file table, the rollback |
| `deploy/games-gate2/STEP2-APPROVAL-REQUEST.md` | what was approved: files, operations, exclusions, and the decisions that are still open |

**Step 2 never starts the service.** The first `ExecStart` is Step 3, separately approved. If any row below suggests
the service ran, that is a defect in the execution, not a success in this form.

## 1. Execution identity

| Field | Value |
|---|---|
| Change / ticket reference | `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` |
| Named operator (who ran it) | **Vladan Jotov** — approved operator. **See the execution-channel row: the commands were not issued from an interactive human login** |
| Execution channel | SSH from the build workstation to `root@production-faucet` (`167.233.161.115`), issued by the Kombai agent on the approved operator's instruction, inside the window. Recorded because "who ran it" and "whose approval it was" are not the same claim |
| Named approver (who authorised it) | Vladan Jotov — UltraNet Platform Owner |
| Approved window, UTC start | `2026-12-02T19:00Z` — execution began **`19:01:11Z`**, after the ≥1 minute precaution |
| Approved window, UTC end | `2026-12-02T20:00Z` — last host action **`19:04:44Z`** (host clock), well inside |
| Host identity (`hostname`) | `ubuntu-4gb-nbg1-2` |
| Actual execution start (UTC) | `2026-12-02T19:01:11Z` (workstation clock at first connection) |
| Actual execution end (UTC) | `2026-12-02T19:04:44Z` (host clock) / `19:05:08Z` (workstation clock at disconnect) |
| Operator's shell / session reference | Non-interactive `ssh … 'bash -s'` blocks over stdin; no `set -x`, no secret in an argument list. Host `root` shell, no TTY recorded |
| Host clock offset observed during the window | **host ≈23 s behind the workstation**: host said `19:00:48Z` when the workstation said `19:01:11Z`. Consistent with Step 1. Execution was held until the **host's own** clock passed `19:01:00Z` |

## 2. Preflight — read-only, and it fails closed

Ten checks, in this order, before anything was created. All ten passed.

| # | Check | Expected condition | Actual result | Result | Evidence reference |
|---|---|---|---|---|---|
| 1 | Host identity | `hostname` = `ubuntu-4gb-nbg1-2` | `ubuntu-4gb-nbg1-2` | **PASS** | `PREFLIGHT.txt` in the Step 2 transcript, 19:01:11Z |
| 2 | Installed binary hash | `sha256sum /opt/ultranet-games/ultranet-games` = `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | exactly that value | **PASS** | same |
| 3 | Unit present and loaded | `LoadState=loaded`, `UnitFileState=disabled` | `LoadState=loaded`, `UnitFileState=disabled`; `/etc/systemd/system/ultranet-games.service` `root:root 0644`, 4894 bytes, 16:31 | **PASS** | same |
| 4 | Service **not** running | `systemctl is-active ultranet-games` = `inactive` | `inactive` | **PASS** | same |
| 5 | `games.env` absent | `test ! -e /etc/ultranet-games/games.env` | absent | **PASS** | same |
| 6 | No credential installed | `/etc/ultranet-games/secrets/*.cred` matches nothing | directory did not exist; `cred files: 0` | **PASS** | same |
| 7 | No foreign credential | no chain-owner key or passphrase in `/etc/ultranet-games/secrets` | directory absent; nothing present. Filenames only, no contents read | **PASS** | same |
| 8 | Host credential key present | `test -f /var/lib/systemd/credential.secret` | `-r-------- root:root 4112`, dated Aug 30 20:33 | **PASS** | same |
| 9 | Disk space | room under `/etc` and `/root` | `/dev/sda1` 75G, 48G used, **25G available**, 67% | **PASS** | same |
| 10 | Staging path free | `/root/games-staging` absent, or empty and `root:root 0700` | absent | **PASS** | same |

**Stop codes, for recording which one fired:** 30 host · 32 binary hash · 34 unit state · 35 service active ·
36 `games.env` exists · 37 credential exists · 38 foreign credential · 39 host key absent · 40 disk space ·
41 staging occupied.

| Field | Value |
|---|---|
| First failed check, if any | none |
| Stop code and exit status | n/a — no stop |
| Was anything created before the stop? | n/a |

### 2.1 Faucet binary — the §8.1 comparison, decided by measurement

| Field | Value |
|---|---|
| Installed `/opt/ultranet-faucet/ultranet-faucet` | `sha256 = befd96478716f96fb8b601f0453388cfe4cc8e8b0e7ad9c2dc1e100d91dcf8ea`, `root:root 0755`, 14 356 472 bytes, dated Nov 15 12:46 |
| Reference `FAUCET_SHA256` | `c5b9d4abb0f18a94ba6704dc6943d3b3f79b68802b90545acb0c843d87274a62` |
| Comparison | **mismatch** — different size as well as different hash, so a genuinely different build |
| Branch taken | **§8.1 branch 2.** The installed binary was **not** used and was not touched |
| Staged copy | `target/release/ultranet-faucet` transferred to `/root/games-staging/ultranet-faucet`, hash re-computed **on the host** as `c5b9d4ab…74a62` = reference, mode `0500`, before execution |
| Generator actually used | the staged, verified copy |
| Removal | deleted with the staging directory at 19:04:44Z |

**The installed faucet binary's provenance is now known to differ from this repository's build at `7ce8b5b`.** That
is a finding about the host's faucet deployment, not about Step 2; nothing was changed there.

## 3. Credential installation

The four credential IDs, exactly as the unit declares them (`LoadCredentialEncrypted=<id>:<path>`). Names were read
from the installed unit, whose `sha256sum` was re-confirmed as
`4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a` at the end of the run.

**Contents are never recorded here.** No plaintext, no key material, no base64 body, no length-derived hint. The
ciphertext hash is the only value that belongs in this table.

| Credential ID | Destination | Authoritative source | Installation result | Owner : group | Mode | Ciphertext sha256 | Read-back result |
|---|---|---|---|---|---|---|---|
| `games-payout-signer.json` | `/etc/ultranet-games/secrets/games-payout-signer.json.cred` | `keygen --output` run on the host at 19:02:04Z with the staged, hash-verified reference binary | installed (20 420 bytes) | `root:ultranet-games` | `0640` | `c609d44427c7ce9547ae754747fde71494b579da17fa913d63293120a33f1cf0` | decrypt exit 0; **PASS** |
| `games-abuse.key` | `/etc/ultranet-games/secrets/games-abuse.key.cred` | 48 random bytes from the host's `/dev/urandom`, base64, written straight to file | installed (227 bytes) | `root:ultranet-games` | `0640` | `785ad7ee51a8d28475dc640cdcd24458531aae308864985cbc2cefd76519eff5` | decrypt exit 0; **PASS** |
| `games-probe-master.key` | `/etc/ultranet-games/secrets/games-probe-master.key.cred` | 48 random bytes, same way, independent value | installed (239 bytes) | `root:ultranet-games` | `0640` | `6fa8021592e75017bc7b8352d3bb12927039e67812a9da4f1fdd811ac753f3e0` | decrypt exit 0; **PASS** |
| `games-records-peer.key` | `/etc/ultranet-games/secrets/games-records-peer.key.cred` | 48 random bytes, same way, independent value | installed (239 bytes) | `root:ultranet-games` | `0640` | `2173ece6ec9bdcffc67f6abb6843765623a9919db40fca4a14920ba13f41b776` | decrypt exit 0; **PASS** |

Expected owner, group and mode for all four: `root:ultranet-games`, `0640` — met exactly.

Directories: `/etc/ultranet-games` **already existed** (so a rollback must not remove it);
`/etc/ultranet-games/secrets` was **created by this execution**. Both `root:ultranet-games 0750`.

### 3.1 Decryption and name-binding read-back

`systemd-creds decrypt --with-key=host --name=<id> <file> /dev/null` was run for each; a deliberately wrong `--name`
was then tried against one file.

| Credential ID | Decrypt exit status | Wrong-name attempt fails? | Evidence reference |
|---|---|---|---|
| `games-payout-signer.json` | `0` | **`1`** (refused) | 19:03:43Z |
| `games-abuse.key` | `0` | **`1`** (refused — this is the file tested) | 19:03:43Z |
| `games-probe-master.key` | `0` | not tested individually | 19:03:43Z |
| `games-records-peer.key` | `0` | not tested individually | 19:03:43Z |

The binding check read `games-abuse.key.cred` under the name `games-probe-master.key` and **failed**, which is what
proves the embedded name is bound to the ID rather than merely present.

| Field | Value |
|---|---|
| Address printed by `keygen` | `89f475f13b93b229af2054868b95f1b79242e0e875cd6313a6405893cf810828` |
| Wallet funded? | **no** — nothing was sent, and no balance is authorised |
| Any credential copied from another host? | **no** — all four generated on this host from the host's own randomness |
| `systemd-creds` observation | `encrypt` printed *"Credential secret file '/var/lib/systemd/credential.secret' is not located on encrypted media, using anyway"* on all four. That is the host's existing state (its disk is not encrypted at rest); it was **not** changed, and `systemd-creds setup` was not run |

## 4. Environment file

| Field | Value |
|---|---|
| Target path | `/etc/ultranet-games/games.env` |
| Source template | `deploy/games-gate2/games.env.proposed`, sha256 `d2fdb7844b6ac6ae422e7724b6ff47eadfacf9bec88c2fc1e999bcb8062524b6` — re-verified **on the host** after transfer before install |
| Owner : group | `root:ultranet-games` |
| Mode | `0640` |
| Installed file sha256 | `0d8520d1b94a3b82b729141333fb9c413b7fc01e818b982120625d74face53ff` (9489 bytes) |
| Installed file differs from the template in | **`GAMES_PAYOUT_ADDRESS` only** — proven by diffing the two with the address line masked on both sides (`DIFF_ONLY_ADDRESS=PASS`) |

### 4.1 The two values that matter, and the checks around them

| Check | Expected | Actual | Result |
|---|---|---|---|
| `GAMES_CORS_ORIGINS` equals the value confirmed by the UltraNet platform authority | exactly `https://dashboard.ultranetwork.cc`; one origin, no trailing slash, no wildcard | `GAMES_CORS_ORIGINS=https://dashboard.ultranetwork.cc` | **PASS** |
| `GAMES_PAYOUT_ADDRESS` supplied | non-empty, taken from `keygen` output, never invented | `89f475f1…cf810828`, exactly one such line | **PASS** |
| `GAMES_PAYOUT_ADDRESS` shape | 64 lowercase hex characters | 64 lowercase hex | **PASS** |
| `GAMES_PAYOUT_ADDRESS` matches the payout key | proven by `check-config` — §5 | `Payout signer: loaded, address matches` | **PASS** |
| `GAMES_CHESS_CHAIN_ID` | `3` (not `2`, which is the Records Registry) | `3` | **PASS** |
| `GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` | both `false` | both `false`; `check-config` printed **RECORD ONLY** for both | **PASS** |
| `GAMES_OPERATOR_TOKEN` | **absent** — its routes must answer 404 | 0 matching lines | **PASS** |
| `ULTRANET_ADMIN_TOKEN` | **absent** — never in this file | 0 matching lines | **PASS** |
| `GAMES_RECORDS_URL` | **absent** — anchoring stays off | 0 matching lines; `check-config` reports `Anchoring: DISABLED (GAMES_RECORDS_URL not set)` | **PASS** |

## 5. Option A — transient `check-config`

Run at 19:04:16Z as a `systemd-run` transient unit carrying the service's `User=`, `Group=`,
`WorkingDirectory=`, `EnvironmentFile=` and all four `LoadCredentialEncrypted=` properties, executing only
`/opt/ultranet-games/ultranet-games check-config`. `StateDirectory=` was deliberately **not** mirrored, so the
transient unit could not create `/var/lib/ultranet-games`.

```
UltraNet games configuration is valid.
Bind address:      127.0.0.1:8095
Database:          /var/lib/ultranet-games/games.db
Node API:          http://127.0.0.1:8081
Payout address:    89f475f13b93b229af2054868b95f1b79242e0e875cd6313a6405893cf810828
UltraGrid:         10 units per win, 3 per address per day, 2000 per day, RECORD ONLY, chain #1
Ultra Chess:       100 units per win, 3 per address per day, 200 per day, RECORD ONLY, chain #3
Withdraw minimum:  100 units (0.000100 $ULTRA), daily payout cap 200000 units
Chain presence:    required
Anchored games:    grid
Cross-origin read: https://dashboard.ultranetwork.cc
Grid shadow:       capable=false, requested=false (inactive: both keys must be on, and this binary still has no producer)
Payout signer:     loaded, address matches
Abuse key:         present
Owner key:         not held here (correct)
Anchoring:         DISABLED (GAMES_RECORDS_URL not set)
Finished with result: success
Main processes terminated with: code=exited/status=0
```

| Field | Value |
|---|---|
| Exact command used (verbatim) | as above, `systemd-run --unit=games-step2-checkconfig --wait --pipe --collect` with the six properties, then the `check-config` argument |
| Transient unit name | `games-step2-checkconfig.service`, invocation `03ed46d51c664f4a8d757d06f6bfbc30` |
| Exit status | **`0`** |
| Output reference | quoted above in full — it prints rules and the CORS origin, never a secret |
| Did it print the rules with **RECORD ONLY** next to both games? | **yes** — UltraGrid and Ultra Chess both |
| Did it name the CORS origin as `https://dashboard.ultranetwork.cc`? | **yes** |
| Did the games service start, restart or become active? | **no** — `is-active` = `inactive`, `UnitFileState=disabled` re-read after the run |
| Does any transient unit remain afterwards? | **no** — `games-step2-checkconfig*` matches nothing. The `run-credentials-*` mounts listed afterwards belong to the pre-existing faucet and records services and predate this window |
| Did all four credential sources exist and decrypt? | **yes** — a source that could not be read or decrypted fails before `check-config` runs, and it ran |
| Did it confirm no foreign credential is present, and the abuse key at least 32 bytes? | **yes** — `Owner key: not held here (correct)`, `Abuse key: present` |
| Was option B (defer to Step 3) used instead? | **no** — option A ran and passed |

**What option A could not prove, recorded rather than glossed:** `check-config` never reads `games-probe-master.key`,
and never reads `games-records-peer.key` while `GAMES_RECORDS_URL` is unset. For those two, "systemd loaded and
decrypted it" is the whole of the evidence.

## 6. Cleanup

| Temporary path | Created by this execution? | Removed? | Evidence |
|---|---|---|---|
| `/root/games-staging` | yes | **yes** — `rmdir` exit 0, path absent afterwards | 19:04:44Z |
| `games-payout-signer.json` (plaintext) | yes | **yes** — `shred --remove` exit 0 | 19:04:44Z |
| `games-abuse.key` (plaintext) | yes | **yes** — `shred --remove` exit 0 | 19:04:44Z |
| `games-probe-master.key` (plaintext) | yes | **yes** — `shred --remove` exit 0 | 19:04:44Z |
| `games-records-peer.key` (plaintext) | yes | **yes** — `shred --remove` exit 0 | 19:04:44Z |
| `games.env.proposed` (transferred copy) | yes | **yes** — `shred --remove` exit 0 | 19:04:44Z |
| `/root/games-staging/ultranet-faucet` (staged reference binary) | yes | **yes** — `rm -f` exit 0 | 19:04:44Z |
| `/etc/ultranet-games` (directory) | **no — already existed** | n/a — kept | 19:02:51Z |
| `/etc/ultranet-games/secrets` (directory) | **yes — created here** | n/a — kept | 19:02:51Z |

| Field | Value |
|---|---|
| Temporary files remaining after the window | **none** |
| Did this execution create `/etc/ultranet-games` or `…/secrets`? | `/etc/ultranet-games` **existed**; `/etc/ultranet-games/secrets` **was created by this run** |
| Rollback performed? | **no** — nothing failed |
| What the rollback removed | n/a |
| `daemon-reload` run? | **no** |

## 7. Final result

- [x] **PASS** — all ten preflight checks passed, all four credentials installed and read back, `games.env`
      installed and validated, option A ran and passed, no temporary file remains.
- [ ] **PARTIAL**
- [ ] **FAILED**
- [ ] **NOT EXECUTED**

| Field | Value |
|---|---|
| Unresolved issues | the installed faucet binary's provenance differs from this repository's reference build (§2.1); not changed, and not part of this step |
| Was the host left in the expected state? | **yes** — unit `loaded` / `disabled` / `inactive`, no service process, **nothing on 8095**, no temporary file, credentials and `games.env` present |
| Service state at the end (`is-active`, `UnitFileState`) | `inactive`, `disabled` |
| Anything on 8095? | **nothing** |
| First service start performed? | **no** — Step 3 is a separate approval |
| Installed binary and unit unchanged by this step | binary `35530588…0103c1`; unit `4bd47749…b0b779a` — both re-confirmed at 19:04:44Z |

### Sign-off

| Role | Name | Date (UTC) | Signature / reference |
|---|---|---|---|
| Operator | Vladan Jotov | 2026-12-02 | `NOT PROVIDED` — operator to sign |
| Approver | Vladan Jotov — UltraNet Platform Owner | 2026-12-02 | `NOT PROVIDED` — approver to sign |

## 8. What this form must never contain

- Any plaintext credential, key, base64 secret, or derived digest that could shorten a search for one.
- Any value invented to fill a gap — a timestamp, a hash, an address, an approval, a check result.
- Any claim that the service runs, answers on 8095, or is reachable through the proxy. **It has not started.**
- Any statement about Step 3. A `PASS` here means *files are installed and validated*; it says nothing about
  whether the binary works, and the first `ExecStart` is what proves that.

## 9. Separation from Step 3

| Step | What it does | Evidence it leaves |
|---|---|---|
| 1 (done 2026-12-02) | installs the unit, reloads the manager | `WINDOW-EVIDENCE.md` |
| **2 (this form, done 2026-12-02)** | four credentials + `games.env`; no start, no socket, no database | **this file** |
| 3 | `systemctl start`, `ExecStartPre` runs `check-config` as designed, journal read, `/api/games/status`, `ss -ltnp` | its own window and its own record |
| 4 | the `/api/games/*` route and a Caddy reload | separate |
| 5 | `systemctl enable`, Cloudflare limits, first backup | separate |

A `PASS` in this form moves nothing past Step 2, and it does not change the website Gate 2 status: that gate asks
whether `/api/games/*` reaches a running service, and this step starts nothing. The origin still answers `404`.
