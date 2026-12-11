# Release signing addendum

Adds to `android-app/docs/release-signing-procedure.md` (138 lines, `sha256 c0cc01d7…`, as merged in PR #30 and
corrected in `52ce987`). That document stays the procedure; this one carries the four things it does not say, and two
configuration gaps found while reading it.

Nothing here has been executed: no keystore was created or used, no `ANDROID_RELEASE_*` variable was set, and no APK
was built. A signature that exists is not an authorization to distribute it.

## 1. Pre-build checklist

§0 of the procedure lists the decisions that must exist first, and §2 lists the rules. Neither is a gate. Run these in
order and stop at the first failure; each one is cheap, and each one has already caught something.

| # | Check | How | Status on 2026-12-10 |
|---|---|---|---|
| 1 | The checkout is the approved `main` commit | `git rev-parse HEAD` against the SHA named in the approval | `fe39b89` |
| 2 | The working tree is clean | `git status --porcelain` prints nothing | passes — checked rather than assumed: a build from a dirty tree cannot be tied to a commit |
| 3 | The release signing configuration is the expected one | `sed -n '45,64p' android-app/app/build.gradle.kts` | passes — reads four `ANDROID_RELEASE_*` variables, enables v1–v4 signing |
| 4 | The keystore exists at the approved location | `test -f "$ANDROID_RELEASE_STORE_FILE"` | **fails** — no keystore outside the toolchain |
| 5 | All four variables are set, without printing them | `grep -c '^ANDROID_RELEASE_' <(env)` returns 4; never `echo` a value | **fails** — none set |
| 6 | No password file is under the working tree | the build reads the environment, not a file; if one is introduced it is `0600` and outside the tree | passes by construction |
| 7 | `keystore.properties` cannot be committed | `git check-ignore -q android-app/keystore.properties` exits 0 | **fails** — see gap G1 |
| 8 | The expected certificate fingerprint is at hand | read from the owner's trusted record, written down before the build | **fails** — no fingerprint is recorded in this repository |
| 9 | The absence of the fallback warning is not treated as proof | `sed -n '66,79p' android-app/app/build.gradle.kts` | gap G2 — the build warns and falls back to the debug key; §4 of the procedure is what decides |

A pre-existing file at `app/build/outputs/apk/release/app-release.apk` proves nothing about the key: `assembleRelease`
writes over that path, so the file that was already there and the file that comes out are different artefacts under
the same name. Verify the signer of the file this build produced, not the one that was sitting there.

## 2. The signature is the identity; the filename is not

§4 of the procedure explains that `apksigner verify` proves the bytes are signed and intact but says nothing about
*whose* key signed them. Three consequences it does not spell out:

- **Renaming is not signing.** `app-debug.apk` copied to `app-release.apk` is a debug-signed artefact with a release
  file name, and every check in §4 still reports a valid signature over unmodified bytes. The file name, the version
  name and the presence of a `release` directory carry no information about the signer.
- **Never overwrite or relabel an artefact to make it look finished.** If the build that produced it cannot show the
  recorded certificate digest, it is not a release candidate, whatever it is called.
- **An install blocks the upgrade it would need.** Android refuses `adb install -r` across a different signer
  (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`): same application id, different certificate. A debug-signed install left on a
  device or an emulator therefore blocks the later release build on that device until it is uninstalled. This is not a
  packaging mistake to work around at install time — it is the platform doing exactly what §7 relies on.

`aapt2 dump badging` reporting `application-debuggable` is a separate property: it describes the debuggable flag, not
the key, and cannot stand in for the digest comparison.

## 3. What a signed APK does not authorize

Producing a correctly signed APK is one step. It authorizes none of the following, each of which needs its own
explicit approval:

- Publishing the APK to users, by direct download or through a store listing.
- Uploading it to any app store, including as a staging or internal track release.
- Deploying backend, games service or website changes that the APK depends on.
- Changing production configuration, services or data.
- Funding wallets, enabling rewards, or enabling payouts.

This repository is public, so the keystore and its passwords cannot live in a CI secret either. GitHub withholds
secrets from a workflow run started by a fork's pull request, but anyone may open a pull request that edits a
workflow, and a leaked release key cannot be replaced without publishing under a new identity. The key is exported on
the signing machine for the length of the build and lives nowhere else.

## 4. Completion criteria

The signing procedure is complete only when every line below is true. A single missing line leaves the artefact
unproven, not "mostly done".

- [ ] The release build succeeded from a clean tree at the approved commit.
- [ ] `apksigner verify` succeeded on the artefact this build produced.
- [ ] The signer certificate SHA-256 digest equals the fingerprint recorded before the build.
- [ ] The APK SHA-256 and byte size are recorded.
- [ ] The `versionCode` and `versionName` of the built commit were recorded with the artefact.
- [ ] The artefact is named and stored so nothing can mistake it for a debug build.
- [ ] No keystore, password, `.jks`, `.keystore` or password file entered the repository, a commit, a log or a
      message.

## 5. Configuration gaps, recorded and not fixed

Both are build-configuration changes and neither was made here: this addendum documents the procedure, it does not
change the build.

| | Gap | Evidence | Effect |
|---|---|---|---|
| G1 | `keystore.properties` is not ignored by Git | `git check-ignore android-app/keystore.properties` finds no matching rule; `android-app/.gitignore` ignores `*.jks` and `*.keystore` only | a password file placed there would be committed. The build never reads that file (`android-app/app/build.gradle.kts:45–63` reads the four environment variables), so it would be both unprotected and useless |
| G2 | The release variant falls back to the debug signing key | `android-app/app/build.gradle.kts:69–77`: when the variables are missing the build type takes `signingConfigs.getByName("debug")` and only logs a warning | nothing in the build refuses a debug-signed release. The only gate is the digest comparison in §4 of the procedure, which is why that step is mandatory rather than advisory |

A future change could close G2 by failing the release task when the variables are absent, with an explicit switch for
the local UI-walk build that depends on the current fallback. That is a code change with its own approval, not part of
this document.
