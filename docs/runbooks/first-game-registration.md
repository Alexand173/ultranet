# Publishing the first real game

How an AppChain owner gets a game into the public catalog, using their own key on their own machine. Every
step is signed locally; the platform never holds an owner key and cannot sign on anyone's behalf.

Read `docs/GAMES_MARKETPLACE.md` §1–§3 first for what a catalog entry is, and
`docs/GAMES_MARKETPLACE_CONTRACT.md` for the wire format.

## Who can do this, and what they need

| Requirement | Why |
|---|---|
| The **owner key of the AppChain** the game belongs to | every admin action is verified against the ledger's *current* owner of that chain |
| That chain **registered on L1** | the service refuses to configure a game on a chain the ledger does not know |
| The owner's key file, `{"public_key":"…","secret_key":"…"}` | the same format `ultranet-faucet keygen --output owner.json` writes |
| A name and a genre | `name` is the listing; `category` is one of the nine closed genres |
| For an owner-hosted game, an **https endpoint** that answers the availability protocol | a registered URL is not evidence that anything answers there |

**No server-side impersonation.** There is no route that creates a catalog entry without the owner's
signature, and no operator may ask for the key file to "do it for you". If someone offers to publish your
game for you, they are asking for your chain.

## The three commands

They are in `src/bin/ultranet-game-dev.rs`; the same binary as `address`, `register`, `rotate-key` and
`probe-key`. `--api` defaults to `https://api.ultranetwork.cc`.

### 1. Register the record

```sh
ultranet-game-dev catalog-register \
  --key owner.json --chain 1 \
  --name "Skyline" --description "Race a paper plane through a canyon of neon."
```

Prints the new **game id** (32 lowercase hex characters) and the record with `catalog: not published`.
Registration alone changes nothing for players: the public catalog lists only published games.

Signed digest: the **v1** admin digest (`UltraNet/game-admin/v1`, action `register`, chain id, name,
description, nonce, timestamp). Fields the action does not carry are hashed as empty strings, so the byte
string has a fixed shape; the tool prints it, and it is the only thing the service verifies. The id is
derived by the service, not chosen by the caller, and **the name is not unique**: registering a second game
with an existing name succeeds and gets a new id.

### 2. Say where it runs and what it costs

```sh
# a game on your own server
ultranet-game-dev deploy --key owner.json --chain 1 --id <game id> \
  --hosting owner_hosted --endpoint https://play.example.com \
  --category racing --token none

# or a game UltraNet runs (only describable today: there is no host runtime yet)
ultranet-game-dev deploy --key owner.json --chain 1 --id <game id> \
  --hosting ultranet_hosted --category puzzle --token none
```

Refusals happen **before** signing: a non-`https` endpoint, an owner-hosted game with no endpoint, an
endpoint on a game we host, or a value outside the genre/ULTRA sets. The server refuses the same things
again with its own message, so a mismatch cannot slip through.

`--token none` is the only ULTRA model that can be published today. `entry`, `reward` and
`entry_and_reward` are recorded, and publication is refused until an approved deterministic verifier judges
the game's results — that approval route does not exist yet (`GAMES_MARKETPLACE.md` §6).

### 3. Publish

```sh
ultranet-game-dev publish --key owner.json --chain 1 --id <game id>
```

The game is now in `GET /api/games/explore`. Withdrawing it is the same command with `--withdraw`; the
record is kept, so it can be published again.

Signed digest: the **v2** admin digest (`UltraNet/game-admin/v2`, action `publish`, chain id, game id,
`published` as `"true"`/`"false"`, nonce, timestamp). Publishing and withdrawing signatures are not
interchangeable, and a v1 signature does not verify against a v2 body.

## Verifying it yourself

```sh
curl -s https://api.ultranetwork.cc/api/games/explore | python3 -m json.tool | head -40
curl -s https://api.ultranetwork.cc/api/games/explore/<game id> | python3 -m json.tool
```

What the public view must and must not contain:

| Present | Absent (by design) |
|---|---|
| `game_id`, `chain_id`, `name`, `description`, `category` | your address (`created_by`) |
| `hosting_model`, `endpoint`, `endpoint_status`, `endpoint_checked_at`, `endpoint_source` | the adapter reference and its version |
| `token_model`, `results_verified`, `published_at` | policy, reason codes, the internal `status` |

Then open `https://ultranetwork.cc/games` and the game's page. The page and the API agree because the page
renders only these fields.

## Owner-hosted games: the availability protocol

The platform asks your server whether it is up, and your server may say so itself. Both use one per-game
key, derived rather than stored:

```sh
ultranet-game-dev probe-key --master <the service's games-probe-master.key> --id <game id>
```

That prints a secret. It goes into a credential on **your** server, never into a repository, a log or an app
bundle. The contract (headers, canonical string, timeout, accepted states) is
`docs/GAMES_MARKETPLACE_CONTRACT.md`; the one body the probe accepts is `{"available":true}` or
`{"available":false}` and nothing else.

Until a probe has run, `endpoint_status` is `unknown`, and the page says "Not checked yet" rather than
claiming the server is healthy. A failed probe never withdraws the game: it changes one field.

## Failures and what they mean

| Response | Meaning | What to do |
|---|---|---|
| `403 forbidden` — "only the current owner of AppChain #N may do that" | the key is not the ledger's owner of that chain (sold, transferred, or the wrong chain id) | check `GET /api/appchain/overview`; use the owner key that matches |
| `401 proof_invalid` — "the owner proof did not verify" | the digest and the signature disagree: a field was changed after signing, or the wrong digest version | build the body with the tool, do not hand-edit it |
| `400` with a publication blocker | the game cannot honestly be offered: disabled, owner-hosted with no endpoint, or declares ULTRA without a verified scheme | fix the deployment, or use `--token none` |
| `404 not_found` | no such game id on this service — or, on a **public** route, a game that is not published | on the owner routes an unpublished game is found; confirm the id and that you are calling the owner route |
| `429 chain_full` on `catalog-register` | the chain already holds the maximum number of games | register on another chain, or remove one you own |

## Rehearsal evidence (local, not production)

The whole flow was exercised on 2026-11-28 against a locally running service with a **throwaway key** and a
**fake ledger** that reported that key as the owner of chains #1 and #3, and a throwaway database. It is a
rehearsal: nothing below exists on production, and the database was discarded.

| Step | Result |
|---|---|
| `catalog-register --chain 1 --name "Rehearsal Skyline"` | game id `bbafc98475b6521d9a52e6938302191e`, `catalog: not published` |
| `deploy --hosting owner_hosted --endpoint https://play.example.com --category racing --token none` | `hosting owner_hosted at https://play.example.com`, `catalog: not published` |
| `publish` | `catalog: published (unix 1795865404)` |
| `GET /api/games/explore` through the proxy | one game, `endpoint_status: unknown`, `results_verified: false` |
| `GET /api/games/explore/<id>` | the same game, with `economics` flags alongside |
| a **different** key trying `publish --withdraw` and `deploy` | `403 forbidden: only the current owner of AppChain #1 may do that`, game untouched |
| a valid public key with a tampered body | `401 proof_invalid: the owner proof did not verify` |
| `publish --withdraw` by the owner | catalog empty, detail `404 not_found`, owner view keeps the record (`published_at: None`) |
| the storefront against that service | "1 PUBLISHED", hero + shelves, detail page with "Not checked yet" and a launch link (0 axe violations) |

What that rehearsal does **not** prove: anything about production's ledger, because the ledger was a stub.
The production run is the same commands with the real `--api` and the real owner key, and is a separate
approval.

## What this procedure must never do

* Never send `secret_key` anywhere. Only `public_key` and `signature` travel.
* Never hand-edit a signed body: any change to a field after signing is a `proof_invalid`.
* Never publish a game that declares ULTRA while the deployment cannot pay it.
* Never re-use a game id for a different game, and never delete a record to "start over" — withdraw it.
* Never ask an operator to sign on an owner's behalf, and never put an owner key on the games host.
