# Step 2 — evidence form (credentials and `games.env`)

**Status: NOT EXECUTED. This is a blank form, prepared 2026-12-02 and approved for `[19:00Z, 20:00Z)` the same day.
No host was contacted while writing it.**

It records one thing: the execution of Step 2 under its own approved window — the four encrypted credentials and
`/etc/ultranet-games/games.env`. It is filled from what the host actually answers, never from what the runbook
expects. Blank is not a pass: **`NOT RUN` and `NOT PROVIDED` are failures to record, not results.**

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
| Named operator (who ran it) | Vladan Jotov — the approved operator; confirm this row against who actually ran it |
| Named approver (who authorised it) | Vladan Jotov — UltraNet Platform Owner |
| Approved window, UTC start | `2026-12-02T19:00Z` — execution must not begin before **`19:01Z`** (host-clock precaution) |
| Approved window, UTC end | `2026-12-02T20:00Z` — local 20:00–21:00 Europe/Belgrade |
| Host identity (`hostname`) | `NOT PROVIDED` — expected `ubuntu-4gb-nbg1-2` |
| Actual execution start (UTC) | `NOT PROVIDED` |
| Actual execution end (UTC) | `NOT PROVIDED` |
| Operator's shell / session reference | `NOT PROVIDED` |
| Host clock offset observed during the window | `NOT PROVIDED` — Step 1 measured ≈23 s behind the workstation; re-measure rather than reuse |

## 2. Preflight — read-only, and it fails closed

Ten checks, in this order, before anything is created. A failure at check *n* stops the run with the code in the
last column and leaves the host exactly as it was.

| # | Check | Expected condition | Actual result | Result | Evidence reference |
|---|---|---|---|---|---|
| 1 | Host identity | `hostname` = `ubuntu-4gb-nbg1-2` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 2 | Installed binary hash | `sha256sum /opt/ultranet-games/ultranet-games` = `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 3 | Unit present and loaded | `LoadState=loaded`, `UnitFileState=disabled` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 4 | Service **not** running | `systemctl is-active ultranet-games` = `inactive` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 5 | `games.env` absent | `test ! -e /etc/ultranet-games/games.env` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 6 | No credential installed | `/etc/ultranet-games/secrets/*.cred` matches nothing | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 7 | No foreign credential | no chain-owner key or passphrase in `/etc/ultranet-games/secrets` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 8 | Host credential key present | `test -f /var/lib/systemd/credential.secret` | exists; regular file; `root:root`, mode `0400`, 4112 bytes — observed read-only on `ubuntu-4gb-nbg1-2`, 2026-12-02 | **PASS — read-only observation** | metadata only (`test -e`, `test -f`, `test -r`, `ls -ld`); no contents read, copied, hashed or changed; no `systemd-creds` command run |
| 9 | Disk space | room under `/etc` (~10 KB) and `/root` (staging copy) | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| 10 | Staging path free | `/root/games-staging` absent, or empty and `root:root 0700` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |

**On row 8, and on nothing else.** That row carries a `PASS` from a **read-only observation made before the window**
(2026-12-02). It is preflight *evidence*, not execution: it does not approve Step 2, does not authorise anything, and
the window must still re-read the file rather than trust this form. Every other row stays `NOT RUN` until the window
runs it, and no other row may be marked `PASS` on the strength of this note.

**Stop codes, for recording which one fired:** 30 host · 32 binary hash · 34 unit state · 35 service active ·
36 `games.env` exists · 37 credential exists · 38 foreign credential · 39 host key absent · 40 disk space ·
41 staging occupied.

| Field | Value |
|---|---|
| First failed check, if any | `NOT RUN` |
| Stop code and exit status | `NOT PROVIDED` |
| Was anything created before the stop? | `NOT RUN` — a preflight stop creates nothing |

## 3. Credential installation

The four credential IDs, exactly as the unit declares them (`LoadCredentialEncrypted=<id>:<path>`). Names are
copied from the installed unit, not from memory: `sha256sum` of the unit is
`4bd477496fc68be5dcc1de5c981616dd0e0d8f406f6032118d98d9702b0b779a`.

**Contents are never recorded here.** No plaintext, no key material, no base64 body, no length-derived hint. The
ciphertext hash is the only value that belongs in this table.

| Credential ID | Destination | Authoritative source | Installation result | Owner : group | Mode | Ciphertext sha256 | Read-back result |
|---|---|---|---|---|---|---|---|
| `games-payout-signer.json` | `/etc/ultranet-games/secrets/games-payout-signer.json.cred` | `ultranet-faucet keygen --output`, run on the host from the installed binary's revision | `NOT RUN` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT VERIFIED` |
| `games-abuse.key` | `/etc/ultranet-games/secrets/games-abuse.key.cred` | 48 random bytes from the host's `/dev/urandom`, base64 | `NOT RUN` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT VERIFIED` |
| `games-probe-master.key` | `/etc/ultranet-games/secrets/games-probe-master.key.cred` | 48 random bytes, same way | `NOT RUN` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT VERIFIED` |
| `games-records-peer.key` | `/etc/ultranet-games/secrets/games-records-peer.key.cred` | 48 random bytes, same way | `NOT RUN` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` | `NOT VERIFIED` |

Expected owner, group and mode for all four: `root:ultranet-games`, `0640`.

### 3.1 Decryption and name-binding read-back

`systemd-creds decrypt --with-key=host --name=<id> <file> /dev/null` must exit 0 for each; a deliberately wrong
`--name` must **fail**, which is what proves the embedded name is bound to the ID rather than merely present.

| Credential ID | Decrypt exit status | Wrong-name attempt fails? | Evidence reference |
|---|---|---|---|
| `games-payout-signer.json` | `NOT RUN` | `NOT VERIFIED` | `NOT PROVIDED` |
| `games-abuse.key` | `NOT RUN` | `NOT VERIFIED` | `NOT PROVIDED` |
| `games-probe-master.key` | `NOT RUN` | `NOT VERIFIED` | `NOT PROVIDED` |
| `games-records-peer.key` | `NOT RUN` | `NOT VERIFIED` | `NOT PROVIDED` |

| Field | Value |
|---|---|
| Address printed by `keygen` | `NOT PROVIDED` — the address is public and belongs here; the key does not |
| Wallet funded? | `NOT PROVIDED` — expected **no**; nothing is sent to it |
| Any credential copied from another host? | `NOT RUN` — must be **no** |

## 4. Environment file

| Field | Value |
|---|---|
| Target path | `/etc/ultranet-games/games.env` |
| Source template | `deploy/games-gate2/games.env.proposed`, sha256 `d2fdb7844b6ac6ae422e7724b6ff47eadfacf9bec88c2fc1e999bcb8062524b6` |
| Owner : group | `NOT PROVIDED` — expected `root:ultranet-games` |
| Mode | `NOT PROVIDED` — expected `0640` |
| Installed file sha256 | `NOT PROVIDED` — the ciphertext-equivalent value: the env file is not secret, but its hash is what proves what was installed |
| Installed file differs from the template in | `NOT PROVIDED` — expected: `GAMES_PAYOUT_ADDRESS` only |

### 4.1 The two values that matter, and the checks around them

| Check | Expected | Actual | Result |
|---|---|---|---|
| `GAMES_CORS_ORIGINS` equals the value confirmed by the UltraNet platform authority | exactly `https://dashboard.ultranetwork.cc`; one origin, no trailing slash, no wildcard | `NOT RUN` | `NOT RUN` |
| `GAMES_PAYOUT_ADDRESS` supplied | non-empty, taken from `keygen` output, never invented | `NOT RUN` | `NOT RUN` |
| `GAMES_PAYOUT_ADDRESS` shape | 64 lowercase hex characters | `NOT RUN` | `NOT RUN` |
| `GAMES_PAYOUT_ADDRESS` matches the payout key | proven by `check-config` — §5 if option A ran, otherwise `NOT VERIFIED` | `NOT RUN` | `NOT VERIFIED` |
| `GAMES_CHESS_CHAIN_ID` | `3` (not `2`, which is the Records Registry) | `NOT RUN` | `NOT RUN` |
| `GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` | both `false` | `NOT RUN` | `NOT RUN` |
| `GAMES_OPERATOR_TOKEN` | **absent** — its routes must answer 404 | `NOT RUN` | `NOT RUN` |
| `ULTRANET_ADMIN_TOKEN` | **absent** — never in this file | `NOT RUN` | `NOT RUN` |
| `GAMES_RECORDS_URL` | **absent** — anchoring stays off | `NOT RUN` | `NOT RUN` |

**A missing value is recorded as missing.** If `GAMES_PAYOUT_ADDRESS` is empty at the end of the window, that is a
`FAILED` execution, not a row to fill in later with 64 hex characters from somewhere.

## 5. Option A — transient `check-config`

Confirmed on 2026-12-02 by the UltraNet platform authority: a `systemd-run` transient unit carrying the same four
`LoadCredentialEncrypted=` properties and the same `EnvironmentFile=`, running only `check-config`. The decision is
recorded; the named platform approver remains `NOT PROVIDED` in §1, so this line is not a signature.

**Until it has actually run, every row in this section is `NOT RUN`.**

| Field | Value |
|---|---|
| Exact command used (verbatim) | `NOT RUN` |
| Transient unit name | `NOT PROVIDED` |
| Exit status | `NOT RUN` |
| Output reference (paste the rules, never a secret) | `NOT PROVIDED` |
| Did it print the rules with **RECORD ONLY** next to both games? | `NOT RUN` |
| Did it name the CORS origin as `https://dashboard.ultranetwork.cc`? | `NOT RUN` |
| Did the games service start, restart or become active? | `NOT RUN` — must be **no**; re-read `systemctl is-active` and record it |
| Does any transient unit remain afterwards? | `NOT RUN` — check with `systemctl list-units --all 'run-*'` and `systemctl show <unit>`; a failed oneshot can linger and, if it does, record how it was removed |
| Did all four credential sources exist and decrypt? (a unit whose source cannot be read or decrypted fails *before* `check-config` runs) | `NOT RUN` |
| Did it confirm no foreign credential is present, and the abuse key at least 32 bytes? | `NOT RUN` |
| Was option B (defer to Step 3) used instead? | `NOT RUN` — if yes, record the reason and leave §5 marked deferred, not passed |

`check-config` prints configuration values and the rules in force, and reports credentials as *loaded* or *present* —
never a value. What it reads is **narrower than "all four"**: the payout signer (with the address comparison), the
abuse key (for its minimum length), foreign-credential refusal, and the peer secret **only** when
`GAMES_RECORDS_URL` is set — which this deployment does not set. It never reads `games-probe-master.key`. Record the
two kinds of proof separately: what systemd established by loading all four sources (they exist and decrypt), and
what `check-config` established on top of that.

If anything in the output looks like key material, **stop and redact before recording it** — the paste is the risk,
not the command.

## 6. Cleanup

| Temporary path | Created by this execution? | Removed? | Evidence |
|---|---|---|---|
| `/root/games-staging` | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| `games-payout-signer.json` (plaintext) | `NOT RUN` | `NOT RUN` — `shred --remove` | `NOT PROVIDED` |
| `games-abuse.key` (plaintext) | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| `games-probe-master.key` (plaintext) | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| `games-records-peer.key` (plaintext) | `NOT RUN` | `NOT RUN` | `NOT PROVIDED` |
| `/etc/ultranet-games` (directory) | `NOT RUN` | n/a — kept | `NOT PROVIDED` |
| `/etc/ultranet-games/secrets` (directory) | `NOT RUN` | n/a — kept | `NOT PROVIDED` |

| Field | Value |
|---|---|
| Temporary files remaining after the window | `NOT RUN` — must be **none** |
| Did this execution create `/etc/ultranet-games` or `…/secrets`? | `NOT PROVIDED` — needed, because a rollback may only remove what this run created |
| Rollback performed? | `NOT RUN` — `YES` only if §7 says `FAILED` or a check forced it |
| What the rollback removed | `NOT PROVIDED` — only the paths in §2 of the approval request; never the unit, the binary, the state directory or the Caddy backups |
| `daemon-reload` run? | `NOT RUN` — expected **no**; no unit file changes in Step 2 |

## 7. Final result

Mark one. A form with any `NOT RUN` in §2 or §3 is not `PASS`.

- [ ] **PASS** — all ten preflight checks passed, all four credentials installed and read back, `games.env`
      installed and validated, option A ran and passed, no temporary file remains.
- [ ] **PARTIAL** — files installed, but a check is unverified or a cleanup step did not finalise. Name it in
      the table below.
- [ ] **FAILED** — a mandatory gate failed and the rollback removed what this run created.
- [ ] **NOT EXECUTED** — the window did not run.

| Field | Value |
|---|---|
| Unresolved issues | `NOT PROVIDED` |
| Was the host left in the expected state? | `NOT VERIFIED` — expected: unit `loaded` / `disabled` / `inactive`, no service process, no socket on 8095, no temporary file, credentials and `games.env` present only if `PASS` |
| Service state at the end (`is-active`, `UnitFileState`) | `NOT RUN` |
| Anything on 8095? | `NOT RUN` — expected: nothing |
| First service start performed? | `NOT RUN` — must be **no**; Step 3 is a separate approval |

### Sign-off

| Role | Name | Date (UTC) | Signature / reference |
|---|---|---|---|
| Operator | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` |
| Approver | `NOT PROVIDED` | `NOT PROVIDED` | `NOT PROVIDED` |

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
| **2 (this form)** | four credentials + `games.env`; no start, no socket, no database | **this file** |
| 3 | `systemctl start`, `ExecStartPre` runs `check-config` as designed, journal read, `/api/games/status`, `ss -ltnp` | its own window and its own record |
| 4 | the `/api/games/*` route and a Caddy reload | separate |
| 5 | `systemctl enable`, Cloudflare limits, first backup | separate |

A `PASS` in this form moves nothing past Step 2, and it does not change the website Gate 2 status: that gate asks
whether `/api/games/*` reaches a running service, and this step starts nothing.
