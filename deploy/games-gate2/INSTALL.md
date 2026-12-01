# Install — the exact commands

Nothing here has been run on the production host. This is the sequence for an authorized operator, in a
maintenance window, after `README.md` and `SECURITY.md` have been reviewed and accepted.

`$REV` is the revision being deployed. Use one revision for the binary and the unit: the unit asserts
behaviour (`check-config`, `serve`, the `serve` ledger check) that only exists at this revision or later.

```bash
REV=3298a91                     # or the revision reviewed with this package
cd ~/UltraNet_Linux && git fetch --tags && git checkout --detach "$REV"
```

## Preconditions — check these before touching anything

```bash
# The node is up and answering its API on loopback. This service refuses to start without it.
curl -fsS http://127.0.0.1:8081/api/validate | head -c 200; echo

# AppChains #1 (UltraGrid) and #3 (Ultra Chess) exist on the live ledger. `serve` reads the ledger at
# startup, retries for ~30 s and then refuses to start if either is missing.
curl -fsS http://127.0.0.1:8081/api/appchain/ledger/1 | head -c 200; echo
curl -fsS http://127.0.0.1:8081/api/appchain/ledger/3 | head -c 200; echo

# What the host actually runs. The repository has no production Caddy unit (only a staging one), so read the
# installed name, the config path and the systemd version here rather than assuming them.
systemctl list-units --type=service --all | grep -i caddy
systemctl cat caddy 2>/dev/null | head -20
systemd --version | head -1
```

Record the answers. If the Caddy unit is not `caddy.service` or its config is not `/etc/caddy/Caddyfile`,
substitute the real ones in every command below.

## 1. Build the binary (on the build host, not the production host)

```bash
cargo build --release --locked --bin ultranet-games
sha256sum target/release/ultranet-games        # record it; compare after the copy
```

The build takes roughly an hour on the current build host and the C++ phase logs nothing — that is expected,
not a hang.

## 2. Service account

```bash
sudo useradd --system --home-dir /var/lib/ultranet-games --shell /usr/sbin/nologin ultranet-games
id ultranet-games
```

No shell, no password, no groups beyond its own. It owns no key that can move value except the payout wallet,
which can only pay what the service's own books say it owes.

## 3. Directories and binary

```bash
sudo install -d -o ultranet-games -g ultranet-games -m 0700 /var/lib/ultranet-games
sudo install -d -o root -g ultranet-games -m 0750 /etc/ultranet-games /etc/ultranet-games/secrets
sudo install -d -o root -g root -m 0755 /opt/ultranet-games
sudo install -o root -g root -m 0755 target/release/ultranet-games /opt/ultranet-games/ultranet-games
sha256sum /opt/ultranet-games/ultranet-games    # must equal the build-host hash
```

`/opt/ultranet-games` holds the binary and nothing else. The database and everything writable live in
`/var/lib/ultranet-games`; the unit makes the rest of the filesystem read-only.

## 4. Configuration

```bash
sudo install -o root -g ultranet-games -m 0640 deploy/games-gate2/games.env.proposed \
     /etc/ultranet-games/games.env
sudoedit /etc/ultranet-games/games.env
```

Fill in, and only these:

* `GAMES_PAYOUT_ADDRESS` — from §5.1. Required; the service stops at start if it does not match the key.
* `GAMES_CORS_ORIGINS` — the approved storefront origin, taken from the block of that name in
  `games.env.proposed` once the owner has decided it (one canonical origin with the other redirected, or both
  listed). This is the one value whose absence produces no error anywhere: the service answers `200` and the
  browser discards it. A trailing slash or a wildcard is a refusal to start, not a near miss.
* `GAMES_CHESS_CHAIN_ID` — `3`. Already set; confirm it is not `2` (that is the Records Registry).

Everything else is a decided value with its reasoning in the file. Both `_PAYS` lines stay `false`.

## 5. Credentials — all four, including the two a switched-off feature does not use

`systemd-creds setup` enables encryption at rest. The plaintext must not survive the step.

```bash
sudo systemd-creds setup
sudo mkdir -m 0700 /root/games-staging && cd /root/games-staging
```

### 5.1 The payout wallet

```bash
/opt/ultranet-games/ultranet-games --help >/dev/null 2>&1 || true
# The faucet binary carries the key generator; build it from the same revision:
cargo build --release --locked --bin ultranet-faucet
./target/release/ultranet-faucet keygen --output games-payout-signer.json   # prints the address
```

**Generate, do not fund.** `PAYOUT WALLET STATUS: DISABLED` (`WINDOW-REQUEST.md` §9.3 C): the address is
required for the service to start, a balance is not, and none is authorized. Both `_PAYS` switches stay `false`.

Put the printed address in `GAMES_PAYOUT_ADDRESS`. **Never** run `keygen` over `sovereign_keys.json`, the
validator key or the faucet's signer: this wallet's nonce sequence is what every payout spends, so a transfer
from anywhere else breaks it.

### 5.2 The other three

```bash
head -c 48 /dev/urandom | base64 | tr -d '\n' > games-abuse.key            && chmod 600 games-abuse.key
head -c 48 /dev/urandom | base64 | tr -d '\n' > games-probe-master.key     && chmod 600 games-probe-master.key
head -c 48 /dev/urandom | base64 | tr -d '\n' > games-records-peer.key     && chmod 600 games-records-peer.key
```

`games-probe-master.key` and `games-records-peer.key` are **not used** by this deployment — probing has
nothing published to probe, and anchoring is off. They are created anyway because the unit's
`LoadCredentialEncrypted=` sources are fatal when absent, and there is no supported way to mark one optional
(`VALIDATE.md` §2). Do not invent a workaround; the service simply never reads them.

### 5.3 Encrypt, verify, then destroy the plaintext

```bash
for name in games-payout-signer.json games-abuse.key games-probe-master.key games-records-peer.key; do
  sudo systemd-creds encrypt --with-key=host --name="$name" "$name" \
       "/etc/ultranet-games/secrets/$name.cred"
done
sudo chown root:ultranet-games /etc/ultranet-games/secrets/*.cred
sudo chmod 0640 /etc/ultranet-games/secrets/*.cred
ls -l /etc/ultranet-games/secrets
```

**Before shredding, take an offline encrypted copy of `games-payout-signer.json`.** It is the key to the
payout wallet and its balance. Then:

```bash
sudo shred --remove games-payout-signer.json games-abuse.key games-probe-master.key games-records-peer.key
```

## 6. Back up the proxy configuration before editing it

```bash
sudo install -d -m 0700 /root/gate2-backup
sudo cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.$(date -u +%Y%m%dT%H%M%SZ)
ls -l /root/gate2-backup/
```

`ROLLBACK.md` restores exactly this file. Without it there is no rollback, only a rewrite.

## 7. The unit

```bash
sudo install -o root -g root -m 0644 deploy/ultranet-games.service /etc/systemd/system/ultranet-games.service
sudo systemd-analyze verify /etc/systemd/system/ultranet-games.service
sudo systemctl daemon-reload
```

`systemd-analyze verify` should print nothing. On a workstation it complains that
`/opt/ultranet-games/ultranet-games` does not exist, which is expected there and must **not** appear here.

## 8. First start, and read what it says

```bash
sudo systemctl start ultranet-games
systemctl status ultranet-games --no-pager
journalctl -u ultranet-games -n 60 --no-pager
```

`ExecStartPre` runs `ultranet-games check-config` first, as the same user with the same credentials. A bad
value, a loosened rule, a payout address that does not match its key, or a missing credential stops the start
with a sentence naming it — that is the design, not a fault. **Read the rules it prints**: `UltraGrid: … RECORD
ONLY` and `Ultra Chess: … RECORD ONLY` are the correct lines for this deployment.

Two warnings are expected and correct: `chess is configured as record-only` and `GAMES_RECORDS_URL is not set:
days will not be anchored automatically`.

```bash
curl -fsS http://127.0.0.1:8095/api/games/status | head -c 300; echo    # 200, and the switches off
ss -ltnp | grep 8095                                                   # 127.0.0.1:8095 only
systemctl show -p TasksCurrent ultranet-games                           # comfortably under TasksMax=64
```

If `check-config` failed because the node was slow, the unit may have used its three allowed starts within
five minutes and entered `failed`: `sudo systemctl reset-failed ultranet-games` and start it once the node
answers `/api/appchain/ledger/1`.

## 9. The proxy route

Insert into `/etc/caddy/Caddyfile`, inside the `api.ultranetwork.cc` site block:

1. the `@games_verifier_submit` handler, **before** the general one;
2. the `handle /api/games/*` handler;
3. keep `handle /internal/* { respond 404 }` after both;
4. keep the existing `handle { … 127.0.0.1:8081 }` catch-all **last**, and leave the Records handler where it
   is.

Copy them from `deploy/caddy/api.ultranetwork.cc.games.example`, which is the whole site in the intended
order with the reasoning in its header. Do not retype `max_size` — copy the handler. If you write it by hand,
the values are **bare byte counts**: `3145728` on the verifier route, `65536` on the general one, `32768` on
the Records route. Writing them as `3MB` or `64KB` is the defect this package fixed, because Caddy reads those
units as 1000: `32KB` is 32 000 bytes and refused a 32 768-byte body the Records service accepts. A 16 KB cap
here answers `413` to registrations and verifier submissions the service would have accepted.

```bash
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile      # reads, does not apply
sudo caddy adapt   --config /etc/caddy/Caddyfile --adapter caddyfile \
  | python3 -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps(d)[:1])' >/dev/null && echo "adapts"
```

Then reload, using the unit name confirmed in the preconditions:

```bash
sudo systemctl reload caddy            # or: systemctl reload <the caddy unit>
systemctl status caddy --no-pager | head -5
```

## 10. Make it survive a reboot

```bash
sudo systemctl enable ultranet-games
```

Do this only after §9 has answered correctly: an enabled service whose proxy route is wrong is a 502 on every
`/api/games/*` request after every reboot, with no one watching.

## 11. First backup

```bash
sudo -u ultranet-games /opt/ultranet-games/ultranet-games backup \
     --to /var/backups/ultranet-games/games-$(date -u +%Y%m%d).db
```

`backup` opens and audits the copy before reporting success, so a backup that exists is a backup that was
read. Create `/var/backups/ultranet-games` (root-owned, `0700`) first, and keep copies off the host.

## After the window

Update the website gate 2 row in `docs/GAMES_LIVE_RELEASE_GATES.md` with **what the host answered**, quoting
`VALIDATE.md` §6–§7 output. The gate moves to PASS on that evidence, not on this document existing.
