# A PvP match between two wallets, played

What a match between two real wallets does, on a local games service, and what it found. The point of playing it
rather than reasoning about it: three of the four defects below were invisible to a type check, a unit test and a
screenshot, and each of them stopped the feature dead.

## The harness

Two wallets have to be two browser origins, because a wallet is an IndexedDB database and IndexedDB is per origin —
the same trick the site relies on already (`the wallet is per origin, no cookies`). No second browser profile is
needed.

| piece | what it is |
| --- | --- |
| games service | `target/release/ultranet-games` on `127.0.0.1:8099`, empty database, chess record-only |
| node reads | a local proxy on `127.0.0.1:8098` in front of `api.ultranetwork.cc`, because the public API does not accept a `127.0.0.1` origin and a stake needs the node's own `nonce` and fee |
| site | `next dev` on `:3009` with `NEXT_PUBLIC_GAMES_API_BASE_URL=http://127.0.0.1:8099` and `NEXT_PUBLIC_API_BASE_URL=http://127.0.0.1:8098` |
| player A | `http://127.0.0.1:3009`, throwaway wallet, 0 base units |
| player B | `http://localhost:3009`, throwaway wallet, 0 base units |

Both wallets hold **nothing**, which is what makes the result below honest rather than convenient: a stake is verified
and held on its signature and its terms, never on a balance, so the whole protocol runs. Only the transfer itself
cannot clear — and it says so.

## What was played

Scholar's mate in seven plies, reported by White: `e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7`.

The rows the service ended with, read from the database after the event:

| table | row | meaning |
| --- | --- | --- |
| `matches` | `settled`, `white_wins` | the match is over and the outcome is the board's, not the reporter's |
| `signed_events` | `kind=result`, `board_outcome=1`, payload 36 bytes | one event, one position, the `result/v1` bytes the referee replayed |
| `wins` | `moves=7`, `verified=0` | a receipt exists and is **unverified**: no approved referee names this build's module |
| `match_stakes` | loser `charged`, winner `released` (after the fix below) | the loser's transfer is the payout; the winner's own units go back |
| `match_charges` | `state=failed`, `attempts=0`, `detail="the node rejected the transfer the payer signed"` | the collection ran, and the ledger refused a transfer from a wallet with no balance |

Every ply was also confirmed by the referee before it was drawn: the transcript route answered `verified: true` at 1
ply, and the board on both tabs was the referee's, not the client's.

## What the match found

**1. The acceptance was never signed.** A declaration names both wallets, so the wallet about to accept is
already `black` in the row it reads. The lobby read that as "this wallet is already in the match" and returned without
signing — every match stayed `pending` for ever, with both players looking at "waiting for the other wallet to
accept". Fixed by asking the question that matters (`needsAcceptance`: `pending`, and this wallet is Black), pinned by
five cases in `chess-pvp.test.ts`.

**2. Start and move sent fields their routes refuse.** `MatchStartRequest` and `MoveRequest` both take the game and
the match from the path and both say `deny_unknown_fields`, and the client repeated them in the body. The answer was
`400 the request body is not the JSON this route accepts` — which names no field, so it reads like a serialisation
mystery rather than an extra key. Fixed in `matches.ts`, with two tests that assert the body is *exactly* the route's
fields.

**3. The winner's own stake stayed `held`.** The loser's row went to `charged` and the winner's stayed `held` until
the expiry worker reached it — up to a day of "you are staking a game that is over", in the page, in the audit and in
anything an operator reads. Fixed in the transaction that settles the match (`store.rs`), pinned by
`a_win_charges_the_loser_and_returns_the_winners_own_stake`.

**4. Nothing about a PvP result depends on an approved referee to move money.** The charge is created by the same
transaction that settles the match, so the stake moves even while the receipt is unverified. What the approval buys
is the **pool** reward and the `verified` flag on the receipt — which is why a PvP win is not silently unpaid while
the referee stands unapproved, and why "the money moved" is not evidence that the referee works.

## What it could not show

The collection reached the node and was refused, because neither wallet holds units. Proving the last step — a
confirmed transfer, and the winner's balance rising by exactly 100 — needs two funded wallets. The expected numbers
are exact: the winner's balance rises by 100 and by nothing else. A rise of 200 would mean the pool paid as well as
the loser, which is a different bug and is the reason that assertion is worth making.
