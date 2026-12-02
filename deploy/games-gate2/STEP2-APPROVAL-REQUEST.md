# Approval request — Gate 2, Step 2: credentials and the environment file

**DRAFT. Nothing here has been executed. An unfilled field is not an approval.**

Step 1 was executed on 2026-12-02 under `ULTRANET-GAMES-GATE2-2026-12-02` and is recorded in
`WINDOW-EVIDENCE.md`: the unit is installed, `systemd-analyze verify` is silent, `daemon-reload` succeeded, and
the manager holds it as `LoadState=loaded`, `UnitFileState=disabled`, `ActiveState=inactive`. The service has
never started.

This request covers the next step only: **the four credentials and `/etc/ultranet-games/games.env`**. It does not
start, enable or restart anything.

## 1. Identification

| Field | Value |
|---|---|
| Change / ticket reference | `<NOT PROVIDED — required>` |
| Named production operator | `<NOT PROVIDED — required>` |
| Proposed window (UTC) | `<NOT PROVIDED — required>` — 30 minutes is enough for the work; record actual start and end |
| Host | `ubuntu-4gb-nbg1-2` |
| Procedure | `deploy/games-gate2/STEP2-CREDENTIALS.md` |
| Scope class | **files-only.** No service start, no socket, no database, no proxy change |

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
3. `ultranet-faucet keygen --output games-payout-signer.json` — built from the same revision as the installed
   binary; it prints the **address**, which is the only value that leaves this step into a config file.
4. Generate `games-abuse.key`, `games-probe-master.key`, `games-records-peer.key` — 48 random bytes each, straight
   to a file.
5. Create the two directories if absent; record whether it did.
6. `systemd-creds encrypt --with-key=host --name=<id>` for all four, into `/etc/ultranet-games/secrets/`; then
   `chown root:ultranet-games` and `chmod 0640`.
7. Install `games.env` from `deploy/games-gate2/games.env.proposed`, then set `GAMES_PAYOUT_ADDRESS` to the address
   from 3 and confirm `GAMES_CORS_ORIGINS` and `GAMES_CHESS_CHAIN_ID`.
8. Verify — §4 below.
9. `shred --remove` the four plaintexts and remove `/root/games-staging`.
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

The **address ↔ key** match and the **`GAMES_CORS_ORIGINS` parse** cannot be proven without the manager
materialising credentials. **The owner selected option A on 2026-12-02.**

* **A — transient unit (SELECTED).** A `systemd-run` unit carrying the same four `LoadCredentialEncrypted=`
  properties and the same `EnvironmentFile=`, running only `/opt/ultranet-games/ultranet-games check-config`. It
  starts no service, binds no socket, enables nothing and leaves no unit behind. **It has not been executed or
  validated yet**: this request records it as the chosen method, not as a proven one, and the window must run it
  and record either `check-config`'s output or the failure that stopped it.
* **B — defer to Step 3 (fallback only).** If A fails for a reason that belongs to the technique rather than to
  the configuration, the checks happen in `ExecStartPre` at the first start; a failure there stops the start before
  a socket exists. Step 2 then ends structurally verified only, and the evidence says so. Switching to B inside
  the window is a decision the operator writes down, not one taken silently.

## 5. Rollback

Triggered by any failed check after a file is created. Removes **only** the seven paths in §2 (the two directories
only if this step created them and they are empty), shreds any staging plaintext that still exists, and leaves the
host exactly at the end of Step 1: unit installed, `loaded` / `disabled` / `inactive`, no credentials, no
environment file.

**Never removed by this rollback:** the unit or its reload state, `/opt/ultranet-games`, the binary,
`/var/lib/ultranet-games`, the Caddyfile backups, any Caddy or Cloudflare change. No `daemon-reload` is run — no
unit file changes in this step.

## 6. Excluded, explicitly

* Starting, restarting, stopping, enabling or disabling `ultranet-games` — that is Step 3.
* Any request to `http://127.0.0.1:8095` — there is nothing listening until Step 3.
* `/etc/caddy/Caddyfile`, `caddy validate`, `caddy adapt`, `systemctl reload caddy`, Cloudflare — Step 4 and later.
* `systemd-creds setup` — if the host credential key is missing, the run stops and asks; turning on encryption at
  rest is its own change.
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

## 8. Decisions this request needs from the owner

1. Change reference, operator name, and window start/end (UTC) — **owner decision 2026-12-02: these remain
   pending.** They stay empty above and no value is to be invented or inferred.
2. ~~**`GAMES_CORS_ORIGINS`**~~ — **CONFIRMED 2026-12-02:** exactly `https://dashboard.ultranetwork.cc` as the
   single allowed origin, with no trailing slash and no wildcard. The apex still answers `200` rather than
   redirecting (`VALIDATE.md` §6.2), so a visitor on it will see "Catalog unavailable" until the redirect lands;
   adding the apex to this list would reopen the decision, and is not authorised.
3. ~~**Verification option A or B**~~ — **SELECTED 2026-12-02: option A**, the transient `systemd-run`
   `check-config`, without starting the production service. **It still requires execution and validation** in the
   window; option B remains the recorded fallback.
4. **The payout wallet stays unfunded** — confirm; no balance is required to start and none is authorised.
5. **Whether an offline encrypted copy of the payout signer is made**, and where it lives. It is the key to the
   wallet's balance, and it is not created by this step.
6. **`/etc/ultranet-games` may not exist** — a host fact, read in preflight, never assumed. There is no approval
   needed to create it, only to record that this step did.

## 9. Sign-off

| Item | Value |
|---|---|
| Approved by | `<NOT PROVIDED>` |
| Change reference | `<NOT PROVIDED>` |
| Window (UTC) | `<NOT PROVIDED>` |
| Verification option (A transient unit / B defer to Step 3) | **A — selected 2026-12-02; still to be executed and validated in the window** |
| `GAMES_CORS_ORIGINS` confirmed as one origin | **yes — exactly `https://dashboard.ultranetwork.cc`, confirmed 2026-12-02** |
| Wallet remains unfunded | `<NOT PROVIDED>` |
| Exclusions of §6 accepted | `<NOT PROVIDED>` |

Until every row is written down, Step 2 does not run — not as a check, not "just to look", and not with a
different value substituted for a missing one.
