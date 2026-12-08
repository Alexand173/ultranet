#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SEMVER_TAG = /^v\d+\.\d+\.\d+$/;
const RELEASE_LITERAL = /\bv\d+\.\d+\.\d+\b/g;
const RELEASE_URL_LITERAL = /releases\/(?:tag|download)\/v\d+\.\d+\.\d+/g;
const REQUIRED_RELEASE_FILES = [
  "README.md",
  "VALIDATOR_GUIDE.md",
  "docs/VALIDATOR_WINDOWS_TUTORIAL.md",
  "website/src/lib/releases.ts",
];

/**
 * Versions of other software, quoted in a record of what was run. "The Caddy build that refused the body was version
 * 2.6.2" is a fact about an artefact, and rewriting it to the current UltraNet release would falsify the record —
 * exactly what the Gate 2 evidence documents must not do. Each entry is narrow on purpose: one bare version, one tool,
 * one directory, so the check keeps failing everywhere else and a real release reference cannot hide behind this list.
 *
 * The version is stored **without its leading `v`** so that this file does not contain a release-shaped literal and
 * fail its own scan; the comparison puts the `v` back. That is not a trick to dodge the check — the string being
 * allowed is assembled here, and the allowance is still one exact version in one directory.
 */
const PINNED_TOOL_VERSIONS = [
  { version: "2.6.2", tool: "Caddy", pathPrefix: "deploy/games-gate2/" },
];

function fail(message) {
  console.error(`::error::${message}`);
  process.exitCode = 1;
}

const expectedTag = process.argv[2] ?? process.env.RELEASE_TAG ?? process.env.GITHUB_REF_NAME ?? "";
if (!SEMVER_TAG.test(expectedTag)) {
  fail(`Expected a release tag in vMAJOR.MINOR.PATCH format; received ${expectedTag || "<empty>"}`);
  process.exit();
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const releaseSourcePath = resolve(root, "website/src/lib/releases.ts");
const releaseSource = readFileSync(releaseSourcePath, "utf8");
const releaseTagMatch = releaseSource.match(
  /export const RELEASE_TAG\s*=\s*["'](v\d+\.\d+\.\d+)["']/,
);

if (!releaseTagMatch) {
  fail("website/src/lib/releases.ts does not declare a parseable RELEASE_TAG constant");
} else if (releaseTagMatch[1] !== expectedTag) {
  fail(
    `Release tag mismatch: CI expects ${expectedTag}, but website/src/lib/releases.ts defines ${releaseTagMatch[1]}`,
  );
}

let trackedFiles;
try {
  trackedFiles = execFileSync("git", ["ls-files", "-z"], {
    cwd: root,
    encoding: "utf8",
  })
    .split("\0")
    .filter(Boolean);
} catch (error) {
  fail(`Unable to enumerate tracked files: ${error.message}`);
  process.exit();
}

const releaseReferences = [];
for (const relativePath of trackedFiles) {
  const absolutePath = resolve(root, relativePath);
  let contents;
  try {
    contents = readFileSync(absolutePath);
  } catch (error) {
    fail(`Unable to read tracked file ${relativePath}: ${error.message}`);
    continue;
  }

  if (contents.includes(0)) {
    continue;
  }

  const text = contents.toString("utf8");
  for (const match of text.matchAll(RELEASE_LITERAL)) {
    releaseReferences.push({ path: relativePath, value: match[0], index: match.index });
  }

  for (const match of text.matchAll(RELEASE_URL_LITERAL)) {
    const value = match[0].match(SEMVER_TAG)?.[0];
    if (value) {
      releaseReferences.push({ path: relativePath, value, index: match.index, url: true });
    }
  }
}

for (const requiredPath of REQUIRED_RELEASE_FILES) {
  const hasExpectedReference = releaseReferences.some(
    (reference) => reference.path === requiredPath && reference.value === expectedTag,
  );
  if (!hasExpectedReference) {
    fail(`${requiredPath} does not contain the expected release tag ${expectedTag}`);
  }
}

const allowed = [];
const mismatches = [];
for (const reference of releaseReferences) {
  if (reference.value === expectedTag) {
    continue;
  }
  const allowance = PINNED_TOOL_VERSIONS.find(
    (entry) => `v${entry.version}` === reference.value && reference.path.startsWith(entry.pathPrefix),
  );
  if (allowance) {
    allowed.push({ ...reference, tool: allowance.tool });
  } else {
    mismatches.push(reference);
  }
}

for (const mismatch of mismatches) {
  fail(
    `${mismatch.path} contains ${mismatch.value} instead of ${expectedTag}${mismatch.url ? " in a release URL" : ""}`,
  );
}

if (process.exitCode) {
  process.exit();
}

console.log(`Release version consistency check passed for ${expectedTag}.`);
console.log(`Checked ${trackedFiles.length} tracked files and ${releaseReferences.length} release references.`);
// Printed rather than swallowed: an allowance that stops being used is a stale rule, and one that grows quietly is
// how a release check loses its meaning.
for (const entry of allowed) {
  console.log(`Allowed ${entry.value} in ${entry.path} as the ${entry.tool} version, not a release reference.`);
}
if (allowed.length > 0) {
  console.log(`${allowed.length} reference(s) are pinned tool versions, not release references.`);
}
