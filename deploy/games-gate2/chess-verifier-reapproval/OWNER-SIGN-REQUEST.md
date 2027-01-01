# Owner signature request — UltraChess verifier, submission under `530bc94d…`

**Status: PREPARED. NOT SIGNED. NOT POSTED.** Nothing has been sent to the service: the digest below exists only to be
signed by the chain-1/3 owner (`7d2cd1cc…`), and the row it would create authorises nothing until an operator approves
it with the module's bytes.

Companion: [`PROCEDURE.md`](./PROCEDURE.md) for the whole sequence, including the revoke before this and the catalog
re-declaration after it.

## 1. What is being signed

| field | value |
| --- | --- |
| `game_id` | `530bc94d06453de7d659cf0c5ca53487` — the **runtime** id, not `3ad5f038…` |
| `chain_id` | 3 |
| `version` | 2 |
| `module_hash` | `3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c` |
| module | `src/games/adapters/chess-referee.wasm`, 41,785 bytes, sha3 above — **the blob inside the deployed binary** |
| `verifier_class` | `replay` |
| `input_schema` / `output_schema` | `result/v2` / `judgement/v1` |
| `abi_version` | 1 |
| test vectors | 24, commitment `791eac811380dcead6316a9d12d330d887a37f669dba5b4968a1e1fb2b0abec7` |
| package body | 27,918 bytes, sha256 `001948184006a00c855d7017357cff903d6be3a9db76f434cd0d557c8c2afee2` |

The package is the generator's own output for that artefact and nothing else — `python3 scripts/p32-chess-package.py
--check` prints *the committed package matches the generator*. The module hash is the one the approval will compare,
so the old `4d238586…` (referee at `fe4b8af`) cannot appear anywhere in this request.

## 2. The digest to sign

```
nonce      dcc9724fc37407a94e535087212bbddc
timestamp  1798805321
digest     0595d96f13bdff015559495e671259e6debc6cc1fc7223ea41a6813cb2e76710
```

Provenance, so the numbers are not taken on trust:

* the digest is what `python3 scripts/p32-chess-package.py --digest dcc9724f…bbddc 1798805321` printed;
* `scripts/p32-chess-submit.py` recomputed the digest from the body and reported it equal to "the one that was
  signed", with `package version 2, 24 vectors, module 3ab9b9de…`, and wrote a 27,918-byte body. That run used a
  zero-filled key and signature, wrote nothing to the service, and its output file was deleted;
* the timestamp is the **service's own clock** (the `Date` header of `api.ultranetwork.cc`), not this workstation's:
  the host runs behind, and the proof window of 300 seconds is measured on the service's clock.

**Validity: 300 seconds.** If signing happens later than five minutes after that timestamp, discard this pair and
regenerate both numbers:

```bash
nonce=$(python3 -c "import secrets;print(secrets.token_hex(16))")
ts=$(curl -sSI -m 15 https://api.ultranetwork.cc/api/games/status | awk 'tolower($1)=="date:"{print $0}' \
      | python3 -c "import sys,email.utils,calendar; print(int(calendar.timegm(email.utils.parsedate(sys.stdin.read().split(': ',1)[1].strip()))))")
python3 scripts/p32-chess-package.py --digest "$nonce" "$ts"      # prints the digest to sign
```

## 3. Signing, on the machine that holds the owner key

The key never leaves that machine; this repository holds no seed and needs none.

```python
from pqc.sign import dilithium5
digest = bytes.fromhex("0595d96f13bdff015559495e671259e6debc6cc1fc7223ea41a6813cb2e76710")
public_key, secret_key = dilithium5.keypair(seed)          # the chain-1/3 owner seed, from its own store
print(public_key.hex())                                     # 2,592 bytes
print(dilithium5.sign(digest, secret_key).hex())            # 4,627 bytes
```

Record beside the signature: the nonce, the timestamp, the digest, the verifier id the submission returns, and who
ran it.

## 4. Submit, then approve — in this order, with these exact values

```bash
python3 scripts/p32-chess-submit.py \
  --digest 0595d96f13bdff015559495e671259e6debc6cc1fc7223ea41a6813cb2e76710 \
  --nonce dcc9724fc37407a94e535087212bbddc \
  --timestamp 1798805321 \
  --public-key <file with the 2,592-byte key, hex> \
  --signature  <file with the 4,627-byte signature, hex> \
  --post https://api.ultranetwork.cc/api/games/verifiers
```

Then approve **with the module's bytes**, which is what makes the service execute all 24 vectors against them before
accepting:

```bash
curl -sS -m 30 -X POST \
  "https://api.ultranetwork.cc/api/games/verifiers/<verifier_id>/approve" \
  -H "authorization: Bearer $GAMES_OPERATOR_TOKEN" -H "content-type: application/json" \
  -H "origin: https://ultranetwork.cc" \
  -d "{\"module\":\"$(xxd -p -c 100000 src/games/adapters/chess-referee.wasm)\"}"
```

Refusals that mean the request is wrong, not the service: `a catalog listing id` (a submission filed under
`3ad5f038…`) and `this build runs referee 3ab9b9de…` (any other hash). Both are answered before a row is written.

## 5. What this does not do

It does not change `GAMES_CHESS_PAYS`, the policy, a limit or the pool. It does not touch the two 2027-01-01 receipts,
which stay claims. It does not make chess `verified` on its own: until the approval in §4 runs, `verifier_matches_runtime`
stays `false`, and `python3 scripts/chess-verifier-check.py` will keep reporting the same three failures it reports
today.
