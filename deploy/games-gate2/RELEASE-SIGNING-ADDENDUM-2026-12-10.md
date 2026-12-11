# Release signing addendum

Adds to `android-app/docs/release-signing-procedure.md` (`sha256 59a181b9…`, 140 lines, the version that ships with
this document). The procedure came in with PR #30 and was corrected in `52ce987`; the part of it that described the
fallback was rewritten alongside this addendum, because the build no longer behaves that way. That document stays the
procedure; this one carries the four things it does not say, and the two configuration gaps found while reading it.

Nothing here has been executed: no keystore was created or used, no `ANDROID_RELEASE_*` variable was set, and no APK
was built. A signature that exists is not an authorization to distribute it.

## 1. Pre-build checklist

§0 of the procedure lists the decisions that must exist first, and §2 lists the rules. Neither is a gate. Run these in
order and stop at the first failure; each one is cheap, and each one has already caught something.

| # | Check | How | Status on 2026-12-10 |
|---|---|---|---|
| 1 | The checkout is the approved `main` commit | `git rev-parse HEAD` against the SHA named in the approval | `fe39b89` |
| 2 | The working tree is clean | `git status --porcelain` prints nothing | passes — checked rather than assumed: a build from a dirty tree cannot be tied to a commit |
| 3 | The release signing configuration is the expected one | `grep -n 'ANDROID_RELEASE_' android-app/app/build.gradle.kts` shows four reads, and `grep -c 'enableV[1-4]Signing'` returns 4 | passes — four `ANDROID_RELEASE_*` reads and four v-signing flags |
| 4 | The keystore exists at the approved location | `test -f "$ANDROID_RELEASE_STORE_FILE"` | **fails** — no keystore outside the toolchain |
| 5 | All four variables are set, without printing them | `grep -c '^ANDROID_RELEASE_' <(env)` returns 4; never `echo` a value | **fails** — none set |
| 6 | No password file is under the working tree | the build reads the environment, not a file; if one is introduced it is `0600` and outside the tree | passes by construction |
| 7 | `keystore.properties` cannot be committed | `git check-ignore -q android-app/keystore.properties` exits 0 | passes — gap G1 is closed |
| 8 | The expected certificate fingerprint is at hand | read from the owner's trusted record, written down before the build | **fails** — no fingerprint is recorded in this repository |
| 9 | A build that did not fail is not treated as proof either | `grep -n 'taskGraph.whenReady' android-app/app/build.gradle.kts` finds the guard | passes — gap G2 is closed; the debug key needs the opt-in, and §4 of the procedure is still what decides |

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

## 5. The two configuration gaps, and how they were closed

Both were build-configuration changes. They were recorded here first, and they are fixed now: this section keeps what
the build did, because a reader of a procedure should know what used to be silently possible.

| | Gap | What the build did | Closed by |
|---|---|---|---|
| G1 | `keystore.properties` was not ignored by Git | `git check-ignore android-app/keystore.properties` found no matching rule; `android-app/.gitignore` ignored `*.jks` and `*.keystore` only, so a password file placed there would have been committed. The build never read that file anyway — it reads the four environment variables — so the file would have been both unprotected and useless | `keystore.properties` is now in `android-app/.gitignore` |
| G2 | The release variant fell back to the debug signing key | With any of the four variables missing, the release build type took `signingConfigs.getByName("debug")` and only logged a warning, so nothing in the build refused a debug-signed release | Without the four variables the release variant is unsigned and `assembleRelease`, `packageRelease` and `bundleRelease` fail before packaging, naming what to set. The debug key is used only with `ANDROID_RELEASE_ALLOW_DEBUG_SIGNING=1`, and `android-app/README.md` names that switch in the command it documents |

Both gaps are closed by what the Closed by column names; nothing in this section remains a proposal.

Neither closure changes the rule: the certificate digest compared against the fingerprint recorded before the build is
still what decides which key signed an artefact (§4 of the procedure).

One property worth knowing: the guard runs in `gradle.taskGraph.whenReady`, which is incompatible with Gradle's
configuration cache. That cache is not enabled in this project; if it is turned on, the check has to move into a task
that packaging depends on.
