# Test evidence — addendum, 2026-12-10

The run that closes the one test gap left by the review: `endSessionOnLock()` dropping the session token when the
**service cannot be reached**. It is kept apart from `../test-evidence-2026-12-10/` on purpose — that pack is a
snapshot of commit `bd7eba8` and stays byte-identical, manifest included. This folder is the delta after it.

Nothing here is committed or part of any branch.

## 1. What was run

| | |
|---|---|
| Branch | `fix/android-games-catalog-and-lock` |
| Commit | `75338a368f63fd45ece59c98928ab2b98a0c63ca` (`75338a3`) |
| Commit time | `2026-12-10T15:34:16+01:00` = 14:34:16 UTC |
| Command | `./run-instrumented-tests.sh GamesSessionLockTest` |
| Device | AVD `UltraVerse_API_36`, headless, 2048 MB, 2 cores, software GPU |
| Result | **PASS 3**, 4 s, `all 1 classes passed` |
| Log written | `2026-12-10 14:33:47 UTC` |

Run alone, not as part of the full suite: the only change in this commit is the new test file, so re-running the
32 other classes would have produced no new evidence — only a newer timestamp for results already established at
`bd7eba8`.

## 2. What the three tests prove

| Test | The branch it closes |
|---|---|
| `lockingWithAnUnreachableServerStillDropsTheToken` | Nothing listens on loopback port 1, so the logout cannot succeed. The token must still be gone afterwards — this is the case the review asked for. |
| `aServerThatCannotAnswerTheLogoutStillLosesTheToken` | The server answers `500` with HTML. The token is dropped, and the attempt is asserted to have carried it — "best effort" is not silently a no-op. |
| `aLockedWalletWithNoSessionSpendsNoRequest` | A cold start with a locked wallet has nothing to end, and spends no request finding that out. |

The other session branches were already covered and are not duplicated here: `GamesRewardsTest` proves a refused or
expired token is dropped on the next call; `ScreenOffLockTest` and `LockedWalletSubmissionTest` cover the screen lock
and locked-wallet submission paths.

## 3. Files

| Path | What |
|---|---|
| `GamesSessionLockTest.log` | raw `am instrument` output for the class |
| `summary-after-single-class-run.txt` | the script's summary for that run (one class, so one PASS line) |
| `SHA256SUMS.txt` | SHA-256 of both, and of this README |
| `README.md` | this file |

Secrets scan (`BEGIN (RSA|EC|PRIVATE)`, `private_key`, `passphrase`, runs of 64+ hex characters): **0 hits**.

```bash
cd deploy/games-gate2/test-evidence-addendum-2026-12-10
sha256sum -c SHA256SUMS.txt
```
