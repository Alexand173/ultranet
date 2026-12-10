# Games screen — on-device captures (2026-12-10)

Two screenshots of the Games screen, taken from the **installed** debug APK on an emulator, not from a preview or a
mock. They exist to answer one question: does the app on the device show the catalog card, or the old hardcoded
Chess/Grid list? These show the catalog card.

## 1. Which APK produced them

| | |
|---|---|
| SHA-256 | `45e7aaa99dd770310b930845359eb7d4852eea181e14699a8589c601b85127b3` |
| `versionCode` / `versionName` | `2` / `0.2.0` |
| Built | 2026-12-10 16:17:24 +0100 |
| Source | `main` at `19b87e1` (contains the PR #31 merge `cedf9c1`) plus this branch |
| Signing key | **debug** — the build printed `ANDROID_RELEASE_* is not set: the release variant is debug-signed and must not be distributed.` |
| Device | AVD `UltraVerse_API_36`, Android 36, x86_64, 2048 MB, software GPU |

This is **not a release APK** and says nothing about release signing. It proves the debug variant of this commit
behaves as described.

The build installed on the device was pulled back and compared:

```bash
adb shell pm path cc.ultranet.ultraverse      # /data/app/.../base.apk
adb pull <that path> /tmp/on-device.apk
sha256sum /tmp/on-device.apk                  # equals the SHA-256 above
```

The same hash on both sides is what rules out "the screenshot came from some older build" — the failure mode that
made the previous screen look unchanged.

## 2. What the captures show

| Claim | Light | Dark |
|---|---|---|
| `GAMES CATALOG` card with a `Connected` badge | yes | yes |
| `0 PUBLISHED` | yes | yes |
| `No published games available` plus "connected and responding, but no games have been published yet" | yes | yes |
| `2 GAMES`, `Ultra Chess`, `UltraGrid` as list entries | absent | absent |
| Rewards card still on top, with its explanation | yes | yes |

The only occurrence of the word "UltraGrid" on the screen is inside the rewards sentence (`UltraGrid answers are
checked by the server…`), which is existing, deliberate copy about test rewards — not a game row.

## 3. What this run does not prove

* **The rewards card with a real wallet is unconfirmed.** The AVD has no wallet, so the card shows `No wallet` and
  `Create a wallet to collect rewards.` The balance line, the withdraw button's disabled state against the 0.000100
  $ULTRA minimum, and the `Connected` rewards badge have been exercised against a fake service in
  `GamesRewardsTest` — not against the live service with a funded wallet on a device.
* **No published game has been rendered on a device**, because the production catalog is empty. The row rendering
  path is covered by the fake service in `GamesCatalogScreenTest`.
* **The catalog-unavailable state was not captured on the device.** It is covered by
  `anUnreachableCatalogIsNeverBadgedAsConnected`, which drives a 503 through the fake server.

## 4. How the captures were taken

The emulator was booted headless, the APK installed, and the app driven by `uiautomator` lookups rather than fixed
coordinates, so the run cannot be tuned into a nicer-looking result:

```bash
adb shell am start -n cc.ultranet.ultraverse/.MainActivity
# tap the Apps tab, scroll to and tap "Games. Supported path", wait for the catalog read
adb exec-out screencap -p > light.png
adb shell cmd uimode night yes      # same screen, dark palette
adb exec-out screencap -p > dark.png
```

The text assertions in the run were made on the UI hierarchy, not on the images: `0 PUBLISHED`,
`No published games available` and `GAMES CATALOG` present; `2 GAMES` and `Ultra Chess` absent.

## 5. Files

| File | What |
|---|---|
| `games-screen-light.png` | the Games screen under the system light theme, 1080 × 2400 |
| `games-screen-dark.png` | the same screen under the system dark theme |
