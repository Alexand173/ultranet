# Developer Portal — local end-to-end rehearsal

Everything here exists to answer one question the unit and API tests cannot: **does the portal work in a browser,
against the real games service, verifying real signatures against a real ledger?**

It runs the repository's own binaries. Nothing is mocked, no handler is replaced, and no key is held on a server.

```
browser ──► one origin :4000 ──┬── /api/games/*  ──► ultranet-games   :8095 ──┐
                               ├── /api/*        ──► rehearsal node   :18081 ──┘ (ledger: who owns which chain)
                               └── everything    ──► next start       :3100
```

One origin matters. In production the site and `/api/games/*` share an origin because the reverse proxy routes
them there; the games service has no CORS layer for its POST routes (owner actions, the wallet session) because no
browser is meant to reach it cross-origin. Splitting the ports would test a deployment nobody ships.

## 1. A throwaway owner wallet

```bash
node tools/portal-e2e/derive-wallet.mjs --out /tmp/portal-e2e/wallet.json
```

Prints the **address** only. It derives a 12-word phrase, then reproduces the site's own derivation
(`website/src/lib/wallet-crypto.ts`) with the site's own WASM, so the browser can later **restore** that phrase
and reach the same key. The phrase and the secret key live in the `0600` file and nowhere else.

## 2. A disposable ledger with a chain owned by that key

```bash
./target/debug/records-rehearsal-node --disposable \
  --db /tmp/portal-e2e/node-db --control /tmp/portal-e2e/control --port 18081 \
  --fund <address>:1000000000000 --fund <stranger address>:500000

cargo build --example appchain-register-raw
./target/debug/examples/appchain-register-raw \
  --wallet /tmp/portal-e2e/wallet.json --name "Portal Rehearsal" --node http://127.0.0.1:18081
touch /tmp/portal-e2e/control/mine-now
```

`--disposable` refuses a production-shaped path, a non-temp database, port 8081 and any peer. AppChain creation
through the node is retired (410), so the chain is created the only way it can be: an owner-signed
`AppChainRegister` posted to `/api/appchain/tx`. `appchain-cli register` does that for a key file; a browser key has
no key file, so `examples/appchain-register-raw.rs` signs the same transaction from the hex halves and posts it.
The node verifies it like any other.

Register a second chain for a *different* key to exercise the ownership refusal.

## 3. The real games service

```bash
./target/debug/ultranet-faucet keygen --output /tmp/portal-e2e/payout-signer.json
openssl rand -out /tmp/portal-e2e/games-abuse.key 32

GAMES_PAYOUT_ADDRESS=<address of that payout key> \
GAMES_PAYOUT_SIGNER_CREDENTIAL=/tmp/portal-e2e/payout-signer.json \
GAMES_ABUSE_KEY_CREDENTIAL=/tmp/portal-e2e/games-abuse.key \
GAMES_BIND=127.0.0.1:8095 \
GAMES_DB_PATH=/tmp/portal-e2e/games.db \
GAMES_NODE_API_BASE_URL=http://127.0.0.1:18081 \
GAMES_CORS_ORIGINS=http://127.0.0.1:4000 \
GAMES_GRID_CHAIN_ID=1 GAMES_CHESS_CHAIN_ID=2 \
./target/debug/ultranet-games serve
```

`check-config` first if anything looks wrong: it validates the same environment without a listener. The payout key
is **not** the owner key — the games service holds a payout key and no chain owner's key, which is the property
being preserved.

## 4. The site and the origin in front of it

```bash
cd website
NEXT_PUBLIC_GAMES_API_BASE_URL=http://127.0.0.1:4000 \
NEXT_PUBLIC_API_BASE_URL=http://127.0.0.1:4000 npm run build
npx next start -p 3100

node tools/portal-e2e/proxy.mjs --port 4000 --website 127.0.0.1:3100 --games 127.0.0.1:8095 --node 127.0.0.1:18081
```

Both origins are build-time values, so a build made for the rehearsal must not be the one deployed. The committed
defaults in `website/src/lib/links.ts` are untouched.

## 5. Driving it

Open `http://127.0.0.1:4000/games/developers`, choose **Restore wallet**, paste the phrase from
`/tmp/portal-e2e/wallet.json`, and pick a password. The address shown must equal the one the ledger lists as the
chain's owner — that equality is the whole point.

A full reload locks the wallet again: the key material lives in memory only and is wiped when the provider
unmounts. That is intended, and it is why a reload cannot leave a signed-in state behind that the service never
granted.

## Cleanup

```bash
pkill -f "ultranet-games serve"; pkill -f "next-server"; pkill -f "portal-e2e/proxy.mjs"
pkill -f "records-rehearsal-node"
rm -rf /tmp/portal-e2e          # keys, databases, control directory
```

Nothing outside `/tmp/portal-e2e` is written, and no production system is contacted: every address here is
`127.0.0.1`, and every key is generated for this run.
