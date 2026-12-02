# Step 2 — the four credentials and the environment file

**Status: prepared and approved 2026-12-02 for `[19:00Z, 20:00Z)`. Nothing in this file has been run. No host was
contacted while writing it.**

Step 1 put the unit on the host and reloaded the manager. The service cannot start: its `ExecStartPre` runs
`check-config`, and `check-config` needs four credentials that do not exist and an environment file that does not
exist. This step creates exactly those. It stops there.

**This step does not start, enable, restart or probe the service.** The first `ExecStart` is Step 3, with its own
approval, because it is the first moment the binary runs as `ultranet-games` and the first moment the database is
created. Nothing here can tell you whether the binary works.

## What this step creates

| Path | Owner : group | Mode | Source |
|---|---|---|---|
| `/etc/ultranet-games` | `root:ultranet-games` | `0750` | created only if absent — record whether it was |
| `/etc/ultranet-games/secrets` | `root:ultranet-games` | `0750` | created only if absent — record whether it was |
| `/etc/ultranet-games/games.env` | `root:ultranet-games` | `0640` | `deploy/games-gate2/games.env.proposed`, sha256 `d2fdb7844b6ac6ae422e7724b6ff47eadfacf9bec88c2fc1e999bcb8062524b6`, with two values filled at §5 |
| `/etc/ultranet-games/secrets/games-payout-signer.json.cred` | `root:ultranet-games` | `0640` | generated on the host, §3 |
| `/etc/ultranet-games/secrets/games-abuse.key.cred` | `root:ultranet-games` | `0640` | generated on the host, §4 |
| `/etc/ultranet-games/secrets/games-probe-master.key.cred` | `root:ultranet-games` | `0640` | generated on the host, §4 |
| `/etc/ultranet-games/secrets/games-records-peer.key.cred` | `root:ultranet-games` | `0640` | generated on the host, §4 |

Nothing else is created. `/opt/ultranet-games`, `/var/lib/ultranet-games`, the unit and the Caddy backups already
exist and are not touched.

`games.env` is listed in the unit as `ReadOnlyPaths=`, so the service can read it and cannot write it. The
credentials directory is in `InaccessiblePaths=` for the service: the service never reads `/etc/ultranet-games/
secrets` — systemd decrypts into the unit's private credential directory and `config.rs:credential_path()` looks
there via `CREDENTIALS_DIRECTORY`.

## 1. The four credentials, and where each value must come from

All four names are fixed by the unit (`LoadCredentialEncrypted=`), and all four are **required at start** — a
missing source is fatal, and there is no supported optional form (`VALIDATE.md` §2 settles that against systemd
itself). Two of them belong to features this deployment switches off; they are created anyway, and the service
never reads them.

| Credential id | Authoritative source | What it is | Why it is required even when unused |
|---|---|---|---|
| `games-payout-signer.json` | `ultranet-faucet keygen --output games-payout-signer.json`, run **on this host, from the same revision as the installed binary** (`INSTALL.md` §5.1). It prints the address; the file holds the key. | the payout wallet's own Dilithium key — **not** the faucet's signer, **not** any chain owner's key | `check-config` loads it and compares the derived address to `GAMES_PAYOUT_ADDRESS`; a mismatch stops the start by name |
| `games-abuse.key` | 48 random bytes from the host's `/dev/urandom`, base64 (`INSTALL.md` §5.2) | keys the privacy digests of client addresses | required at start; used whenever a result is recorded |
| `games-probe-master.key` | 48 random bytes, same way | the one master every per-game availability key is derived from | required at start; **nothing is published, so nothing is probed** |
| `games-records-peer.key` | 48 random bytes, same way | the secret shared with the Records Service | required at start; `GAMES_RECORDS_URL` is unset, so anchoring is off and `check-config` never reads it |

**Never** run `keygen` over `sovereign_keys.json`, the validator key, or the faucet's signer. This wallet's nonce
sequence is what every payout spends (`INSTALL.md` §5.1).

**Never** copy a credential from another UltraNet host. Each is generated here, and a copied key is a key with two
owners and no way to tell which one used it.

## 2. Secret handling — the rules this step is written to

1. **No plaintext is ever printed.** No `cat`, no `echo "$SECRET"`, no `set -x`, no `env` dump, no `sha256sum` of
   a plaintext key. The one value that is safe to print is the **address**, which is public by nature.
2. **No secret crosses the wire as an argument.** Every host-side block runs as `ssh "$HOST" 'bash -s' <<'REMOTE'`
   so a value never appears in an argument list, in `ps` on the host, or in the shell history of either machine.
3. **Generation writes straight to a file**, never through a variable:
   `head -c 48 /dev/urandom | base64 | tr -d '\n' > games-abuse.key`
4. **One staging directory, `0700`, root-owned**: `/root/games-staging`. It is created by this step, and every
   plaintext lives only there.
5. **Shred before the step ends**, with `shred --remove`, and verify the file is gone. A plaintext that outlives
   the window is a plaintext outside the approval.
6. **No plaintext leaves the host.** The offline copy of the payout signer (`INSTALL.md` §5.3) is the UltraNet
   platform authority's decision, not an automatic step — see §11.
7. **The journal is not a secret channel.** `check-config` prints configuration values and the rules in force, and
   reports credentials as *loaded* or *present* — never a value (`src/bin/ultranet-games.rs` `check_config`), which
   is what makes its output safe to paste into evidence. What it reads is **narrower than "all four"**: the payout
   signer (with the address comparison), the abuse key (for its minimum length), foreign-credential refusal, and —
   only when `GAMES_RECORDS_URL` is set — the peer secret. It never reads `games-probe-master.key`.

## 3. The payout wallet

```bash
sudo install -d -m 0700 /root/games-staging && cd /root/games-staging
sudo <the ultranet-faucet binary, per the decision below> keygen --output games-payout-signer.json   # prints the address
```

The generator must be `ultranet-faucet` **built from the same revision as the installed games binary**
(`INSTALL.md` §5.1); a key is only as trustworthy as the binary that made it, and this one signs money. There are
two ways to satisfy that, and the applicable path is determined by the host-side SHA-256 comparison during an
approved execution window; no branch is selected in advance (`STEP2-APPROVAL-REQUEST.md` §8.1):

* build it on the build host with `cargo build --release --locked --bin ultranet-faucet`, transfer **the binary**
  to this host, and record its sha256 — the binary is not a secret; the key it produces is;
* use a faucet binary already on this host **only after** confirming its revision matches. A faucet service does run
  on this host, but its binary's revision is **not verified here**, and `INSTALL.md` §1 builds on the build host —
  so this is a check to make, not an assumption to make.

**Not an option:** generating the key on another machine. That would put the payout key on a second host, and this
step's rule is that no plaintext leaves this one.

The printed address is the only value from this step that goes into `games.env`. Record it in the evidence file
and in `GAMES_PAYOUT_ADDRESS`. **Generate, do not fund:** `PAYOUT WALLET STATUS: DISABLED`
(`WINDOW-REQUEST.md` §9.3 C) — the service refuses to start without an address that matches its key, and no
balance is authorised or needed.

## 4. The three 48-byte secrets

```bash
sudo install -d -m 0700 /root/games-staging && cd /root/games-staging
sudo bash -c 'head -c 48 /dev/urandom | base64 | tr -d "\n" > games-abuse.key'
sudo bash -c 'head -c 48 /dev/urandom | base64 | tr -d "\n" > games-probe-master.key'
sudo bash -c 'head -c 48 /dev/urandom | base64 | tr -d "\n" > games-records-peer.key'
sudo chmod 0600 /root/games-staging/*
```

Each is independent; none is derived from another. Do not reuse one value for two names.

## 5. The environment file

Install the reviewed template, then fill exactly two values:

```bash
sudo install -o root -g ultranet-games -m 0640 \
     deploy/games-gate2/games.env.proposed /etc/ultranet-games/games.env
sudoedit /etc/ultranet-games/games.env
```

| Name | Value | Status |
|---|---|---|
| `GAMES_PAYOUT_ADDRESS` | the address printed by §3 | **required**, unknown until generated; empty now by design |
| `GAMES_CORS_ORIGINS` | `https://dashboard.ultranetwork.cc` | **confirmed by the UltraNet platform authority on 2026-12-02** — exactly this one origin, with no trailing slash and no wildcard. The apex still answers `200` (`VALIDATE.md` §6.2), so a visitor on it sees "Catalog unavailable" until the redirect lands; the decision is **not** to add the apex |
| `GAMES_CHESS_CHAIN_ID` | `3` | already set in the template; confirm it is not `2`, which is the Records Registry |

Everything else stays exactly as the template has it, including the deliberate absences:

* `GAMES_GRID_PAYS=false` and `GAMES_CHESS_PAYS=false` — both games record and do not pay;
* `GAMES_OPERATOR_TOKEN` **unset** — the operator routes answer `404`, which is the fail-closed state;
* `GAMES_RECORDS_URL` **unset** — anchoring is off, and the peer secret exists without being read;
* `ULTRANET_ADMIN_TOKEN` **never** — it is the node's token and this service must not hold it.

A trailing slash or a wildcard in `GAMES_CORS_ORIGINS` is a **refusal to start**, by name (`src/games/cors.rs`);
a missing `GAMES_PAYOUT_ADDRESS` is a refusal to start; `GAMES_CHESS_CHAIN_ID` has no default and is required.

## 6. Encrypt, install, verify, shred

```bash
cd /root/games-staging
sudo systemd-creds encrypt --with-key=host --name=games-payout-signer.json \
     games-payout-signer.json /etc/ultranet-games/secrets/games-payout-signer.json.cred
sudo systemd-creds encrypt --with-key=host --name=games-abuse.key \
     games-abuse.key /etc/ultranet-games/secrets/games-abuse.key.cred
sudo systemd-creds encrypt --with-key=host --name=games-probe-master.key \
     games-probe-master.key /etc/ultranet-games/secrets/games-probe-master.key.cred
sudo systemd-creds encrypt --with-key=host --name=games-records-peer.key \
     games-records-peer.key /etc/ultranet-games/secrets/games-records-peer.key.cred
sudo chown root:ultranet-games /etc/ultranet-games/secrets/*.cred
sudo chmod 0640 /etc/ultranet-games/secrets/*.cred
```

The `--name=` value must equal the credential id, because `LoadCredentialEncrypted=ID:PATH` verifies the embedded
name against the id and refuses a mismatch. That binding is a check, not decoration.

`--with-key=host` requires the host key that `systemd-creds setup` creates. **This step does not run `setup`.**
That key has been observed present, so its existence is no longer an open question — but enabling encryption at rest
is still not something this step does.

### 6.1 The host credential key — observed 2026-12-02

Verified **read-only** on `ubuntu-4gb-nbg1-2`, as `root`, using existence, file-type and readability tests plus one
metadata listing (`ls -ld`). **No contents were read, copied, hashed or changed**, and no `systemd-creds` command of
any kind was run — not `setup`, not `encrypt`, not `decrypt`.

| Field | Observed |
|---|---|
| Path | `/var/lib/systemd/credential.secret` |
| Exists | **yes** |
| Regular file | **yes** |
| Owner : group | `root:root` |
| Mode | **`0400`** (`-r--------`) |
| Size | **4112 bytes** |
| Readable by the operator (`root`) | yes — and by nobody else, which is the intended state |
| Observed on | `2026-12-02`, `ubuntu-4gb-nbg1-2` |

**What this satisfies, and what it does not.** It satisfies the *existence* precondition — preflight check 8 below and
the decision table in §11 — and nothing else. It is not an approval, it authorises nothing, and it executed nothing:
the change reference, operator, approver and window remain `NOT PROVIDED`. Mode `0400 root:root` is correct, because
systemd — not the service — is what decrypts with this key; a service-readable host key would be the defect.

## 7. Preflight — read-only, and it fails closed

Run before §3, all read-only:

| # | Check | Pass condition | If it fails |
|---|---|---|---|
| 1 | Host | `hostname` = `ubuntu-4gb-nbg1-2` | STOP 30 |
| 2 | Installed binary | `sha256sum /opt/ultranet-games/ultranet-games` = `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | STOP 32 |
| 3 | Unit present, loaded | `LoadState=loaded`, `UnitFileState=disabled` | STOP 34 |
| 4 | Service **not** running | `systemctl is-active` = `inactive` | STOP 35 — someone started it; that is a different state than this runbook assumes |
| 5 | `games.env` absent | `test ! -e /etc/ultranet-games/games.env` | STOP 36 — never overwrite an existing environment file |
| 6 | No credential installed | `/etc/ultranet-games/secrets/*.cred` matches nothing | STOP 37 — same rule |
| 7 | No foreign credential present | none of the chain owner's key or its passphrase appears in `/etc/ultranet-games/secrets` | STOP 38 — `check-config` refuses these by design (`src/games/config.rs:123`) |
| 8 | Host credential key present | `test -f /var/lib/systemd/credential.secret` | STOP 39 — `systemd-creds setup` has not run; ask, do not run it. **Observed present on 2026-12-02** (`root:root 0400`, 4112 bytes, §6.1) — re-read it in the window rather than relying on this row |
| 9 | Disk space | room under `/etc` for ~10 KB and under `/root` for the staging copy | STOP 40 |
| 10 | Staging path free | `/root/games-staging` does not exist, or is empty and root-owned `0700` | STOP 41 |

A STOP at any of these leaves the host exactly as it was: nothing has been created yet.

## 8. Validation, read-back, and what cannot be checked here

**Local, before the window (no host):**

* `node deploy/games-gate2/validate.mjs` → `72/72 passed`; every `GAMES_*` name in the template is read by
  `src/games/config.rs` (the harness asserts 35 of 35 against the example file), so a name nothing reads cannot
  hide in the installed file;
* `bash -n` on the installer script for this step, and a sandboxed dry run, exactly as Step 1 was tested.

**On the host, after install, without starting the service:**

| Check | Command | Pass condition |
|---|---|---|
| Metadata | `stat -c '%n owner=%U:%G mode=%a'` on the two directories, `games.env`, each `.cred` | exactly the table at the top of this file |
| Each credential decrypts and is bound to its id | `systemd-creds decrypt --with-key=host --name=<id> <file> /dev/null` | exit 0 for all four, and a wrong `--name` must fail (that is what proves the binding) |
| Environment file is complete | `grep -c` of the required names; `grep -E '^GAMES_PAYOUT_ADDRESS=[0-9a-f]{64}$'` | all present; the address is 64 lowercase hex |
| The inert switches | `grep -E '^GAMES_(GRID\|CHESS)_PAYS=' games.env` | both `false` |
| No wildcard, no trailing slash | `grep -E '^GAMES_CORS_ORIGINS=' games.env` | one origin, no `/` at the end, no `*` |
| No plaintext left behind | `ls /root/games-staging` | empty or absent |
| Hashes recorded | `sha256sum` of `games.env` and of each `.cred` | recorded in the evidence file; these are ciphertext, safe to print |
| State unchanged | `systemctl is-active`, `systemctl show -p UnitFileState` | `inactive`, `disabled` |

**Two checks this step cannot perform by itself.** `check-config` reads credentials from
`$CREDENTIALS_DIRECTORY`, which only the manager creates — so proving that the address matches the key, and that
`GAMES_CORS_ORIGINS` parses, needs the manager to materialise the credentials **without** starting the service.

**Option A was confirmed on 2026-12-02 by the UltraNet platform authority, and it is the chosen method.** The
decision is recorded; the named platform approver remains `NOT PROVIDED`, so this is not a signature:

* a **transient unit** carrying the same four `LoadCredentialEncrypted=` properties and the same
  `EnvironmentFile=`, running only `/opt/ultranet-games/ultranet-games check-config`;
* `systemd-run` creates that unit for the duration of one command: it starts no service, binds no socket, enables
  nothing, and leaves no unit behind afterwards;
* **what it proves:** that all four sources exist and decrypt — a unit whose `LoadCredentialEncrypted=` source
  cannot be read or decrypted fails *before* `check-config` runs — that the payout address matches the key, that
  the abuse key is at least 32 bytes, that no foreign credential is present, and that `GAMES_CORS_ORIGINS` parses;
* **what it does not prove:** that `games-probe-master.key` is well-formed (`check-config` never reads it), nor the
  peer secret (`GAMES_RECORDS_URL` is unset, so anchoring is off and that file is never opened). For those two,
  "systemd loaded it" is the whole of the evidence, and the form records it as such;
* **it has not been executed or validated yet.** It is unexercised on this host and this document does not claim it
  works. It must be run inside the approved window and one of two outcomes recorded: the output of `check-config`
  — which prints the rules in force and the CORS origin, and never a secret — or the failure and its reason.

**If A fails for a reason that belongs to the technique rather than to the configuration**, the fallback is
**option B**: defer both checks to the first start, where `ExecStartPre` runs them as designed and a failure stops
the start before any socket exists. Step 2 would then end with the files verified structurally and the semantic
checks explicitly deferred — recorded as such, not glossed. Moving to B inside the window is a decision for the
operator to write down, not one to take silently.

## 9. Cleanup and rollback

**Rollback removes only what this step created:**

```bash
sudo rm -f /etc/ultranet-games/secrets/games-payout-signer.json.cred \
           /etc/ultranet-games/secrets/games-abuse.key.cred \
           /etc/ultranet-games/secrets/games-probe-master.key.cred \
           /etc/ultranet-games/secrets/games-records-peer.key.cred
sudo rm -f /etc/ultranet-games/games.env
sudo shred --remove /root/games-staging/* ; sudo rmdir /root/games-staging
```

Only remove the two directories if this step created them **and** they are now empty — record which of the two
it created, or the rollback cannot tell.

**Never removed by this rollback:** the unit and its `daemon-reload` state (Step 1), `/opt/ultranet-games`, the
binary, `/var/lib/ultranet-games`, the Caddyfile backups, and any database — there is no database in this step.
A rollback here leaves the host at the end of Step 1: unit installed, `loaded` / `disabled` / `inactive`, no
credentials, no environment file.

After a rollback, `systemctl daemon-reload` is **not** needed: no unit file changed. Do not run it as a reflex.

## 10. Separation from startup

| Step | What it does | Approval |
|---|---|---|
| 1 (done 2026-12-02) | installs the unit, reloads the manager | granted |
| **2 (this file)** | four credentials + `games.env`; no start, no socket, no database | **not granted** |
| 3 | `systemctl start`, read the journal, `/api/games/status`, `ss -ltnp`, `TasksCurrent` | separate |
| 4 | the `/api/games/*` route in `/etc/caddy/Caddyfile` + reload | separate |
| 5 | `systemctl enable`, Cloudflare limits, first backup | separate |

Step 2 is deliberately inert: it creates files the service *would* read, and starts nothing. The evidence that
the service reads them correctly is the journal of Step 3, not this step's output.

## 11. Values and decisions that are not mine to make

| Item | Why it needs the UltraNet platform authority | Current state |
|---|---|---|
| `GAMES_PAYOUT_ADDRESS` | generated in the window by §3; it cannot be known in advance and must not be invented. The decision is that the wallet stays **unfunded** | **empty**, to be filled from `keygen` output |
| `GAMES_CORS_ORIGINS` | one canonical origin, and the apex still serves the app rather than redirecting it | **confirmed by the UltraNet platform authority on 2026-12-02: exactly `https://dashboard.ultranetwork.cc`** |
| `systemd-creds setup` | enabling encryption at rest is a host-level change outside this step | **not needed by this step** — the host key was observed present on 2026-12-02 (`root:root 0400`, 4112 bytes, §6.1); `setup` is still not run |
| The transient `check-config` unit | a technique not yet exercised on this host; it is the chosen way to prove the address/key match and the CORS parse before a start | **confirmed by the UltraNet platform authority on 2026-12-02 (option A) — still to be executed and validated** |
| Offline copy of the payout signer | it is the key to the wallet's balance; where an encrypted offline copy lives, and whether one is made, is the platform authority's decision | **YES — encrypted offline copy on an encrypted offline USB, access restricted to Vladan Jotov** (confirmed 2026-12-02). Not made by this step (§6) |
| `/etc/ultranet-games` existence | a host fact, read in preflight, never assumed | **unknown** |
| Operator, window start/end, change reference | the window itself; confirmed by the UltraNet platform authority on 2026-12-02 | **Vladan Jotov · `ULTRANET-GAMES-GATE2-STEP2-2026-12-02` · `[2026-12-02T19:00Z, 2026-12-02T20:00Z)`** — not before 19:01Z (host-clock precaution) |

The window is approved; §3–§6 run only inside it. `GAMES_PAYOUT_ADDRESS` is still filled from `keygen` output in the
window, never invented, and an approved window is not a signed-off execution record.
