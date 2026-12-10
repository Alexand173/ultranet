# Games screen — on-device captures (2026-12-10)

Four screenshots of the Games screen. Two come from the installed debug APK, through the app's own shell. Two come
from an instrumented capture harness that drives the **same screen code** against the fake games service, because
production serves neither of those states today.

## 1. Which build produced all four

| | |
|---|---|
| SHA-256 | `2d7747fc3fcfc648346a7bb4f4a372c83cac2681ed817919ecaad710abd44065` |
| `versionCode` / `versionName` | `2` / `0.2.0` |
| Built | 2026-12-10 17:12:14 +0100 |
| Source | `main` at `19b87e1` (contains the PR #31 merge `cedf9c1`) plus this branch |
| Signing key | **debug** — the build printed `ANDROID_RELEASE_* is not set: the release variant is debug-signed and must not be distributed.` |
| Device | AVD `UltraVerse_API_36`, Android 36, x86_64, 2048 MB, software GPU |

This is **not a release APK**. It proves the debug variant of this commit behaves as described; it says nothing
about release signing.

The APK installed on the device was pulled back and compared, so "the screenshot came from an older build" — the
failure mode that made an earlier screen look unchanged — cannot happen here:

```bash
adb shell pm path cc.ultranet.ultraverse      # /data/app/.../base.apk
adb pull <that path> /tmp/on-device.apk
sha256sum /tmp/on-device.apk                  # equals the SHA-256 above
```

## 2. What each capture shows

| File | State | Produced by |
|---|---|---|
| `games-screen-light.png` | empty catalog, system light theme | the installed APK, Apps → Games |
| `games-screen-dark.png` | the same, system dark theme (`cmd uimode night yes`) | the installed APK |
| `games-screen-unavailable.png` | catalog unavailable: `Offline` badge, the service's own reason, `Read it again` | capture harness, 503 from the fake service |
| `games-screen-two-published.png` | `2 PUBLISHED` with two owner-hosted rows, `Connected` badge | capture harness, two rows from the fake service |

In the two installed-APK captures the UI hierarchy carried `0 PUBLISHED`, `No published games available`,
`GAMES CATALOG` and `Connected`, and carried neither `2 GAMES` nor `Ultra Chess`. The only occurrence of the word
"UltraGrid" on the screen is inside the rewards sentence about test rewards — not a game row.

## 3. The two states production cannot serve

`GAMES_API_BASE_URL` is a compile-time constant (`https://api.ultranetwork.cc/api/games`), and the production catalog
is empty with the service healthy. An unreachable catalog and a catalog with games therefore cannot be produced by
the installed app without either changing that constant or taking the service down — neither of which this change is
allowed to do.

They were captured by an instrumented harness that composes the real `GamesScreen` with the real theme and the real
`UltraNetGamesApi`, pointed at `FakeGamesServer` over `http://127.0.0.1`, and writes the rendered bitmap with
`captureToImage()`. `FakeGamesServer` is the same fake the test suite uses, so the rows are the shape the service
documents, not invented fields:

```text
unavailable    503  {"success":false,"code":"unavailable","message":"maintenance"}
two rows       200  two owner_hosted rows, endpoint_status healthy:
                    Signal Run    puzzle, reward,            published_at 1766000200
                    Night Circuit racing, entry_and_reward,  published_at 1766000100
```

The harness is a capture utility, not an assertion test: it is **not part of this change** and was removed from the
branch after the run. What it proves is that these composables render these states as shown; what it does not prove
is the app shell fetching them from production.

## 4. What these captures do not prove

* **The rewards card with a real wallet is unconfirmed.** Every capture shows `No wallet` and
  `Create a wallet to collect rewards.`, because the AVD has no wallet. The balance line, the withdraw button's
  disabled state against the 0.000100 $ULTRA minimum, the `Refused` badge and the `Connected` rewards badge are
  covered against the fake service in `GamesRewardsTest` — not against the live service with a funded wallet on a
  device.
* **The published rows are not from the production catalog**, which is empty. The row rendering path is real; the
  data is the fake service's.
* **The unavailable state is a fake 503**, not a production outage. Its layout is real; the incident is not.
* **No release signing**, no store listing, no distribution.

## 5. How the four captures were made

```bash
# the two states production cannot serve
adb install -r -t app-debug.apk app-debug-androidTest.apk
adb shell am instrument -w -e class cc.ultranet.ultraverse.GamesScreenCaptureTest \
  cc.ultranet.ultraverse.test/androidx.test.runner.AndroidJUnitRunner
adb pull /sdcard/Android/data/cc.ultranet.ultraverse/files/games-screen-unavailable.png
adb pull /sdcard/Android/data/cc.ultranet.ultraverse/files/games-screen-two-published.png

# the two from the app itself; taps come from uiautomator lookups, not fixed coordinates
adb shell am start -n cc.ultranet.ultraverse/.MainActivity
# Apps tab -> "Games. Supported path"
adb exec-out screencap -p > light.png
adb shell cmd uimode night yes && adb exec-out screencap -p > dark.png
```

## 6. Files

| File | What |
|---|---|
| `games-screen-light.png` | empty catalog, light theme, 1080 × 2400 |
| `games-screen-dark.png` | empty catalog, dark theme |
| `games-screen-unavailable.png` | catalog unavailable, `Offline` badge, retry |
| `games-screen-two-published.png` | two published rows under a `Connected` badge |
