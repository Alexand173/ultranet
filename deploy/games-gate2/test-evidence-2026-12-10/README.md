# Test evidence — 2026-12-10

Raw output of the Android test runs that PR #31 reports, kept so the numbers can be checked without trusting a
summary. Nothing here was produced for this evidence pack: these are the files the runs left behind, copied byte for
byte (`cp -p`, timestamps preserved).

**Nothing in this folder is committed or part of any branch.** It sits in `deploy/games-gate2/`, which is untracked in
this workspace, and neither PR references it.

## 1. What was run, and on what

| | |
|---|---|
| Branch | `fix/android-games-catalog-and-lock` |
| Commit | `bd7eba8668f6bd63d7454ac7706203b8a8407a08` (`bd7eba8`) |
| Commit time | `2026-12-10T15:03:50+01:00` = 14:03:50 UTC |
| Worktree when this pack was made | HEAD `bd7eba8`, `git status --porcelain` empty |
| Device | AVD `UltraVerse_API_36`, headless, 2048 MB, 2 cores, software GPU (from the run log) |

The two commands, both run from `android-app/`:

```bash
. ./env.sh
./gradlew --no-daemon :app:testDebugUnitTest --rerun-tasks     # the 13 JUnit XMLs
./run-instrumented-tests.sh                                    # all 33 classes, one `am instrument` call each
```

## 2. Results

| Suite | Where | Tests | Classes | Result | Produced (UTC) |
|---|---|---|---|---|---|
| JVM unit tests | `junit/TEST-*.xml` | **103** | 13 | 0 failures, 0 errors | `2026-12-10 13:48:47` |
| Instrumented tests | `instrumented/summary.txt` + 33 logs | **191** | 33 | all 33 classes passed | `2026-12-10 14:01:22` |

Where the numbers come from, so they can be recomputed:

```bash
# 103
python3 - <<'PY'
import glob, xml.etree.ElementTree as ET
t=f=e=0
for p in sorted(glob.glob('junit/TEST-*.xml')):
    r=ET.parse(p).getroot(); t+=int(r.get('tests',0)); f+=int(r.get('failures',0)); e+=int(r.get('errors',0))
print(t, f, e)
PY

# 191, and 33 PASS lines
awk '$2=="PASS"||$2=="FAIL" {s+=$3} END {print s}' instrumented/summary.txt
grep -c ' PASS ' instrumented/summary.txt
tail -1 instrumented/summary.txt        # all 33 classes passed
```

## 3. Provenance, stated rather than glossed

**The JUnit XMLs were written 15 minutes before the commit.** At `13:48:47 UTC` the working tree matched `bd7eba8`
except for one string: the Games screen's catalog retry label read `Try again`, which collided with the rewards card's
own `Try again` button on the same screen (it made one instrumented test ambiguous). It was changed to `Read it again`
and committed at `14:03:50 UTC`. No JVM test reads that string — the 13 classes cover the data layer, the parser and
the signers — so the 103 results stand as they are. The alternative was to re-run the suite to make the timestamps
line up, which would have replaced real output with fresher output for cosmetic reasons; this is the original.

**The instrumented run finished before the commit but after that change**, so its tree was identical to `bd7eba8`:
`summary.txt` is `14:01:22 UTC`, the commit is `14:03:50 UTC`, and nothing changed in between.

**One flake, and its log is not here.** The first full run at `13:53 UTC` had `AppChainsFlowTest` fail once:
`ComposeTimeoutException: Condition still not satisfied after 45000 ms` in
`transferOwnershipShowsTheReviewedChainAndRecipientBeforeSigning`, a flow that reads production AppChains over the
network. Run alone immediately afterwards it passed 5/5 in 19 s, and the final full run above passed 33/33. The
script writes one log per class and overwrites it, so the failing log was replaced by the passing one — there is no
copy of the failure in this folder, and none is fabricated. `summary.txt` is the final, all-green run.

## 4. What is in the folder

| Path | Files | What |
|---|---|---|
| `junit/` | 13 | `TEST-<class>.xml`, the JUnit report Gradle wrote for `testDebugUnitTest` |
| `instrumented/summary.txt` | 1 | one line per class: name, PASS/FAIL, test count, duration; last line is the verdict |
| `instrumented/<Class>.log` | 33 | the raw `am instrument` output for that class |
| `SHA256SUMS.txt` | — | SHA-256 of every file above, in `sha256sum` format |
| `README.md` | — | this file |

Every one of the 33 classes in `summary.txt` has a log in `instrumented/`; none is missing.

## 5. Secrets

The copied files were scanned for `BEGIN (RSA|EC|PRIVATE)`, `private_key`, `passphrase`, a literal
`X-Wallet-Session:` header value, and any run of 64 or more hex characters (keys, digests, signatures). **No match.**
The only pattern that hit in the source tree was a test *method name* containing the word `password`
(`passwordBytesAndWalletCryptoOperationsCanRunOffMainThread`), which is a label, not material. No token, key or
signature is in this folder.

## 6. Verify this copy

```bash
cd deploy/games-gate2/test-evidence-2026-12-10
sha256sum -c SHA256SUMS.txt
```

The review diffs that accompany these artefacts, unchanged by this pack:
`../REVIEW-DIFFS-2026-12-10.md`, sha256 `6a049da8b589c1fc577b222989e049b5ced773ca805254029522b837de8b92d3`.
