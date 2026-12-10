# Install order — account, directories, binary, proxy backup

**Status: prepared locally on 2026-12-01. Nothing in this file has been run against the production host.** It
exists because the order in `INSTALL.md` assumes an account and directories that do not exist yet, and because
two of the values it needs were stated differently in two places. Both are corrected here rather than discovered
in the window.

This runbook stops at an installed, read-back, byte-identical binary and a verified proxy backup. **It does not
start the service, does not touch `/etc/caddy/Caddyfile`, and does not reload Caddy** — those are later steps
with their own preconditions.

## 0. STOP gates — none of this runs until all three are recorded

| Approval | Where it is recorded | State today |
|---|---|---|
| Named production operator | `WINDOW-REQUEST.md` §9.1 A, §10 | `NOT PROVIDED` |
| Maintenance window with UTC start and end | same | `NOT PROVIDED` |
| Change / ticket reference | same | `NOT PROVIDED` |

**An empty approval field is not approval**, and neither is a request to "go ahead". Until all three are
written down, none of the following happens — not as a check, not "just to look":

* no SSH connection and no remote command;
* no production host contact or inspection of any kind;
* no `scp`, `rsync` or any other transfer;
* no `useradd`, `groupadd`, `adduser` or any other account creation on production;
* no `mkdir`, `install -d`, `install`, `cp`, `chown` or `chmod` on production;
* no Caddyfile backup, copy or modification;
* no systemd unit installation or modification;
* no `systemctl start`, `stop`, `restart`, `enable`, `disable`;
* no Caddy reload or restart;
* no Cloudflare change;
* no wallet, ledger, database or transaction operation.

The binary has been verified locally and is ready. That is not the same as being authorized.

## The values this runbook uses, and where each comes from

Nothing below is a choice made here; each value is read from the unit or from `INSTALL.md`. A value that exists
in neither is listed as unresolved at the end rather than invented.

| Value | Setting | Source |
|---|---|---|
| Service user | `ultranet-games` | `deploy/ultranet-games.service` `User=`; `INSTALL.md` §2 |
| Service group | `ultranet-games` | unit `Group=`; `INSTALL.md` §2 |
| Account type | system account, no shell, no password, home `/var/lib/ultranet-games` | `INSTALL.md` §2 (`--system --home-dir … --shell /usr/sbin/nologin`) |
| Install directory | `/opt/ultranet-games` | unit `WorkingDirectory=`; `INSTALL.md` §3 |
| Install directory owner/mode | `root:root 0755` | `INSTALL.md` §3 `install -d -o root -g root -m 0755` |
| **Installed binary owner/mode** | **`root:root 0755`** | `INSTALL.md` §3 `install -o root -g root -m 0755`; `ROLLBACK.md` §4 uses the same |
| State directory | `/var/lib/ultranet-games`, `0700`, owned by the service user | unit `StateDirectory=` / `StateDirectoryMode=0700`; `INSTALL.md` §3 |
| Configuration directory | `/etc/ultranet-games` and `/etc/ultranet-games/secrets`, `root:ultranet-games 0750` | `INSTALL.md` §3 |
| Caddyfile | `/etc/caddy/Caddyfile` | Phase A, measured 2026-12-01 |
| Caddyfile baseline hash | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | Phase A, `WINDOW-EVIDENCE.md` row 4 |
| **Canonical** rollback backup | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` — the only source `ROLLBACK.md` restores from | `PHASE6-CLOSURE-2026-12-10.md` §1; `ROLLBACK.md` §1.3, §2 |
| **Secondary** operational copy | `/etc/caddy/Caddyfile.pre-<timestamp>` — a convenience copy, **not** an equal authority | the host's existing `Caddyfile.pre-*` convention |

**Correction 1 — the binary is not owned by the service user.** A draft of this transfer installed it with
`-o ultranet-games -g ultranet-games`. Both `INSTALL.md` §3 and `ROLLBACK.md` §4 install it `root:root 0755`, and
that is what this runbook uses: the service runs as `ultranet-games` and only *executes* the file, so there is no
reason for it to own it, and a service-owned binary is one that the service's own process could replace.

**Correction 2 — one canonical backup, one secondary copy, and no silent fallback.** `INSTALL.md` §6 writes
`/root/gate2-backup/Caddyfile.<timestamp>`, and `ROLLBACK.md` restores from exactly that path. A draft of this
transfer wrote only `/etc/caddy/Caddyfile.pre-<timestamp>`, which is the convention the host already follows
(three copies: `Caddyfile.pre-faucet.*`, `Caddyfile.pre-origin-lockdown.*`) — leaving the rollback procedure
pointing at a file that would not exist. The policy adopted here, and applied across `INSTALL.md`,
`TRANSFER.md` and `ROLLBACK.md`:

| Copy | Path | Authority |
|---|---|---|
| **Canonical** | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` | **the authoritative rollback source**; `ROLLBACK.md` restores only from this |
| **Secondary** | `/etc/caddy/Caddyfile.pre-<timestamp>` | a convenience copy next to the file it copies. It is **not** an equal authority |

**Which file that path resolves to changed on 2026-12-10.** The canonical copy is now
`Caddyfile.pre-backuprefresh.20261210T110155Z` (`5 698` B, `eb4f4448…c725b6`) — the first one that carries both the
Games route and the Records route added on 2026-12-04. Its predecessor, `Caddyfile.20261203T110339Z` (`3 214` B,
`52111a8c…7578bf`, the hash still recorded in the row above as the Gate 2 starting point), stays on disk and is no
longer restored from: restoring it would remove Records routing as well. `PHASE6-CLOSURE-2026-12-10.md` §1 records the
copy and why it was taken; `ROLLBACK.md` §1.3 dates the change inside the procedure.

Both are created from the same verified pre-change source, in the same step, and both must be byte-identical to
it and to each other (`cmp`), hash-identical (`sha256sum`), and carry the same owner, group and mode as the
source. If the canonical copy is missing, unreadable or fails its check, the rollback is **stopped for operator
review** — the secondary copy is never silently promoted to canon. It exists so a person looking at
`/etc/caddy` can see what the file was, not so a procedure can continue without its evidence.

## The order

Each step names what makes it stop. A step that stops is not retried with a different value.

### 1. Does the service account exist? (read-only)

```bash
ssh "$HOST" 'getent passwd ultranet-games; getent group ultranet-games; id ultranet-games'
```

Expected today: **nothing** — `INSTALL.md` §2 has never run, and `WINDOW-EVIDENCE.md` records the account as
`NOT PERFORMED`. That is not a failure; it is the reason step 2 exists. Record the output either way.

### 2. Create the account — production write, approved window only

```bash
ssh "$HOST" 'sudo useradd --system --home-dir /var/lib/ultranet-games \
             --shell /usr/sbin/nologin ultranet-games'
ssh "$HOST" 'id ultranet-games; getent group ultranet-games'
```

`--system` also means `useradd` does not create the home directory; `/var/lib/ultranet-games` comes from
`StateDirectory=` and from step 4, not from this command. **The group must exist after this step** because the
unit names `Group=ultranet-games`: if `getent group` is empty, the group is created with
`groupadd --system ultranet-games` and then `usermod -g ultranet-games ultranet-games`. That is the only
account-shape repair this runbook allows, and it is recorded.

The UID and GID are assigned by `useradd` and are **not pinned anywhere** in this package. Record them from
`id` — a later restore that recreates the account with different numbers must reset ownership explicitly.

### 3. Does `/opt` and `/opt/ultranet-games` exist? (read-only)

```bash
ssh "$HOST" 'ls -ld /opt; ls -ld /opt/ultranet-games; df -h /opt'
```

`/opt` must exist. If `/opt/ultranet-games` exists, record its owner and mode and compare with the expected
`root:root 0755` — do not silently accept a different one. A 2026-11-28 note recorded the directory as empty,
which implies it existed then; that is five days old and is **not** evidence for this window. Also record free
space: the binary is 19 082 416 bytes, so a full `/opt` fails the install with a truncated file, not an error.

### 4. Create the install directory — production write, approved window only

```bash
ssh "$HOST" 'sudo install -d -o root -g root -m 0755 /opt/ultranet-games'
```

Idempotent when the directory already exists, and still a write: it normalizes owner and mode. If step 3 found
an unexpected owner or mode on an existing directory, stop and ask before this runs.

### 5. Verify directory ownership and permissions

```bash
ssh "$HOST" 'stat -c "%n owner=%U:%G mode=%a" /opt /opt/ultranet-games'
```

Continue only on `root:root 0755` for `/opt/ultranet-games`.

### 6. Transfer the binary to staging

```bash
ARTIFACT="/home/valerian/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201"
STAGED="/tmp/ultranet-games-41339e9-cold-20261201"
HOST="production-faucet"
scp -p "$ARTIFACT" "$HOST:$STAGED"
```

`scp -p` preserves the mode the artifact has locally (`0644`) — deliberately not executable; step 8 sets `0755`.
The staging name carries the revision and the build kind, so a file left over from another attempt cannot be
mistaken for this one.

### 7. Verify the staged copy

```bash
EXPECTED="3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1"
REMOTE_HASH="$(ssh "$HOST" "sha256sum $STAGED | awk '{print \$1}'")"
printf 'expected=%s\nstaged=%s\n' "$EXPECTED" "$REMOTE_HASH"
test "$REMOTE_HASH" = "$EXPECTED"
```

**STOP** on any mismatch. A transfer that arrived wrong is not repaired by installing it and re-hashing the
result — that would make the damaged file the definition of correct.

### 8. Install with the derived owner, group and mode

```bash
ssh "$HOST" "sudo install -o root -g root -m 0755 $STAGED /opt/ultranet-games/ultranet-games"
```

`root:root 0755`, per Correction 1. `install` copies rather than moves, so the staged file still exists for the
comparison in step 9.

### 9. Read back and verify the installed bytes

```bash
INSTALLED_HASH="$(ssh "$HOST" 'sudo sha256sum /opt/ultranet-games/ultranet-games | awk "{print \$1}"')"
printf 'expected=%s\ninstalled=%s\n' "$EXPECTED" "$INSTALLED_HASH"
test "$INSTALLED_HASH" = "$EXPECTED"

ssh "$HOST" "sudo cmp -s $STAGED /opt/ultranet-games/ultranet-games"   # byte-for-byte

ssh "$HOST" 'sudo stat -c "path=%n size=%s owner=%U:%G mode=%a" /opt/ultranet-games/ultranet-games;
             sudo file /opt/ultranet-games/ultranet-games;
             sudo sha256sum /opt/ultranet-games/ultranet-games'
```

**STOP** if either the hash or `cmp` disagrees, and do not start the service. The hash match is what moves the
`Games binary` row in `WINDOW-EVIDENCE.md`; it does not move on a successful `install` alone.

### 10. Dated Caddyfile backup — only after the baseline hash is confirmed

Production write, **inside the approved window only**, run **before** any future edit to
`/etc/caddy/Caddyfile` and never after. The canonical copy is created and fully verified *before* the secondary
one exists, so a failure at the canonical step leaves no second copy to be mistaken for it.

```bash
ssh "$HOST" 'sudo bash -s' <<'REMOTE'
set -euo pipefail
CADDY="/etc/caddy/Caddyfile"
BASELINE="52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
CANONICAL="/root/gate2-backup/Caddyfile.${STAMP}"
SECONDARY="${CADDY}.pre-${STAMP}"

# 1. The file must be the file Phase A measured. Fatal, and first.
test -f "$CADDY"
CURRENT="$(sha256sum "$CADDY" | awk '{print $1}')"
printf 'current=%s\nexpected_baseline=%s\n' "$CURRENT" "$BASELINE"
test "$CURRENT" = "$BASELINE"

# 2. Canonical copy, verified on its own before the secondary is created.
install -d -m 0700 /root/gate2-backup
test ! -e "$CANONICAL"
cp -a "$CADDY" "$CANONICAL"
cmp -s "$CADDY" "$CANONICAL"
test "$(sha256sum "$CANONICAL" | awk '{print $1}')" = "$BASELINE"

# 3. Secondary copy, same source, verified against both the source and the canonical copy.
test ! -e "$SECONDARY"
cp -a "$CADDY" "$SECONDARY"
cmp -s "$CADDY" "$SECONDARY"
cmp -s "$CANONICAL" "$SECONDARY"
test "$(sha256sum "$SECONDARY" | awk '{print $1}')" = "$BASELINE"

sha256sum "$CADDY" "$CANONICAL" "$SECONDARY"
stat -c 'path=%n owner=%U:%G mode=%a size=%s' "$CADDY" "$CANONICAL" "$SECONDARY"
printf 'CADDY_BACKUP_CANONICAL=%s\nCADDY_BACKUP_SECONDARY=%s\n' "$CANONICAL" "$SECONDARY"
REMOTE
```

The baseline check is first and it is fatal: if the file on the host is not the file Phase A measured, the window
is looking at a configuration someone changed outside this process, and a backup of *that* would preserve the
wrong thing. **STOP** and reconcile rather than copying.

If a `cmp` fails after a copy, the state is "backup written but unverified" — the file exists and is harmless, but
it must not be relied on. Record it as such rather than deleting it, so the next person can see what happened. A
failed canonical verification is a **stop**, not a prompt to continue with the secondary.

### 11. Verify the backup and record it

| Copy | What must hold |
|---|---|
| **Canonical** — `/root/gate2-backup/Caddyfile.<stamp>` | `cmp` against the source passes, `sha256sum` equals the baseline, and `stat` shows the source's owner, group and mode |
| **Secondary** — `/etc/caddy/Caddyfile.pre-<stamp>` | the same three checks, plus `cmp` against the canonical copy |

Record in `WINDOW-EVIDENCE.md`: both paths, the timestamp, the metadata, and the baseline hash both match. The
canonical path is what `ROLLBACK.md` §1.3 and §2 restore from; if it is missing or invalid at rollback time, the
rollback stops for operator review and does **not** fall back to the secondary copy.

### 12. STOP here

After step 11 the window has: an account, a directory, an installed binary that hashes to the expected value, and
a verified proxy backup. It has **no running service and no changed proxy**. The following are separate steps
with their own approvals and are explicitly not part of this runbook:

* `systemctl start ultranet-games`, `enable`, `daemon-reload`, `reset-failed`;
* any edit to `/etc/caddy/Caddyfile`, `caddy validate`, `caddy adapt`, `systemctl reload caddy`;
* credential creation, `systemd-creds encrypt`, `shred` of plaintext keys;
* `GAMES_PAYOUT_ADDRESS`, any wallet, ledger or database operation;
* Cloudflare rules or any public exposure.

## What this runbook cannot prove

It proves bytes and permissions on the host. It does not prove the binary **runs**: that is the first
`ExecStart`, and it is why the `Games binary` row in `WINDOW-EVIDENCE.md` stays `PARTIAL` after step 9 and only
moves on the host read-back it records there.

## Unresolved — needs a decision or a host fact, not a guess

| Item | Why it cannot be settled here |
|---|---|
| UID and GID of `ultranet-games` | Assigned by `useradd`; the package never pins them. Capture from `id` and record |
| Whether `/opt/ultranet-games` exists today | A host fact. The 2026-11-28 note that it was empty is too old to be evidence |
| Whether the operator connects as `root` or as a sudo user | Phase A used root. If a non-root operator runs this, `sudo` policy and `install -d` under `/opt` are host-specific |
| Can `sshd` accept the transfer into `/tmp` | A host policy fact; step 6 discovers it |
| Retention for the two backup copies | No policy is documented. `ROLLBACK.md` depends on `/root/gate2-backup`; the `.pre-` copy follows the host's own habit. Keeping both costs ~3 KB; dropping one requires editing `ROLLBACK.md` or `INSTALL.md` §6 to say which |
| Free space needed under `/opt` and `/tmp` | Measured in step 3, not assumed |
