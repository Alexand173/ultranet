#!/usr/bin/env node
/**
 * Records routing — the R1..R14 matrix.
 *
 * Serial by construction: one request in flight, next one starts after the previous body is read.
 * Every request carries a fresh ?probe=<16 hex> so a row can be tied to its own journal line later.
 *
 * Two columns per row: the edge (--resolve api.ultranetwork.cc:443:127.0.0.1) and loopback 8096.
 * The node's `access-control-allow-credentials` header on a 404 is the discriminator: a 404 that
 * carries it was answered by the node, so the path is not routed.
 *
 * Modes:
 *   --state pre    the paths should be answered by the node; anything else is reported PRE-STATE-BROKEN
 *   --state post   the records paths should answer from 8096 and the rest must be unchanged
 *
 * Usage: node records-gate.mjs --state pre --out /tmp/records-run
 */

import { writeFileSync, readFileSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";

const HOST = "api.ultranetwork.cc";
const EDGE = "https://" + HOST;
const LOOPBACK = "http://127.0.0.1:8096";
const NODE_HDR = "access-control-allow-credentials";

const args = process.argv.slice(2);
const flag = (name, fallback) => {
  const i = args.indexOf(name);
  return i === -1 ? fallback : args[i + 1];
};
const state = flag("--state", "pre");
const out = flag("--out", "/tmp/records-run");
const only = flag("--rows", null);

// R10 is a comparison against a frozen reading, not a memory: --capture takes the reading (that is
// P7's job, before the window), and every later run compares against the same file. Without the
// file the rows are INCOMPLETE — "unchanged" cannot be asserted against nothing.
const baselinePath = flag("--baseline", "artefacts/r10-baseline.json");
const captureMode = args.includes("--capture");
let baseline = null;
if (!captureMode) {
  try {
    baseline = JSON.parse(readFileSync(baselinePath, "utf8"));
  } catch {
    baseline = null;
  }
}

/** Status, origin and content type — not body length, which legitimately varies between requests. */
const signature = (observation) =>
  `${observation.code}|${observation.node ? "node" : "not-node"}|${observation.contentType || "-"}`;

const nonce = () => randomBytes(8).toString("hex");

/** One request, edge or loopback, with its nonce, status, headers and body size. */
function request({ base, method = "GET", path, body = null, headers = {}, resolve = false }) {
  const probe = nonce();
  const url = `${base}${path}${path.includes("?") ? "&" : "?"}probe=${probe}`;
  const argv = [
    "-sS", "--max-time", "25",
    // an environment proxy swallows both the edge (127.0.0.1:443) and the loopback (127.0.0.1:8096)
    // and surfaces as a timeout, which reads like "not routed"; neither address may be proxied.
    "--noproxy", "*",
    "-X", method,
    "-o", "/tmp/records-gate.body",
    "-D", "/tmp/records-gate.hdr",
    "-w", "%{http_code}",
  ];
  if (resolve) argv.push("--resolve", `${HOST}:443:127.0.0.1`, "-k");
  for (const [k, v] of Object.entries(headers)) argv.push("-H", `${k}: ${v}`);
  if (body !== null) {
    writeFileSync("/tmp/records-gate.in", body);
    argv.push("--data-binary", "@/tmp/records-gate.in");
  }
  argv.push(url);

  let code = "000";
  try {
    code = execFileSync("curl", argv, { encoding: "utf8" }).trim();
  } catch (error) {
    code = "curl-failed";
  }

  const hdr = execFileSync("sh", ["-c", "cat /tmp/records-gate.hdr 2>/dev/null || true"], { encoding: "utf8" });
  const size = execFileSync("sh", ["-c", "wc -c < /tmp/records-gate.body 2>/dev/null || echo 0"], { encoding: "utf8" }).trim();
  const bodyText = execFileSync("sh", ["-c", "head -c 200 /tmp/records-gate.body 2>/dev/null || true"], { encoding: "utf8" });

  // An unreachable observation is not a negative result. A timeout, a closed port or a broken tunnel
  // says nothing about where a path is routed, so it is recorded as UNAVAILABLE and can never be
  // counted as a pass — a run containing one cannot end in PASS.
  const reachable = code !== "curl-failed" && code !== "000";

  return {
    probe,
    method,
    path,
    where: resolve ? "edge" : "loopback",
    reachable,
    code: reachable ? code : "UNAVAILABLE",
    bytes: Number(size),
    node: new RegExp(`^${NODE_HDR}:`, "im").test(hdr),
    contentType: (hdr.match(/^content-type:\s*(.+)$/im) || [])[1]?.trim() || null,
    body: bodyText.replace(/\s+/g, " ").trim(),
  };
}

const edgeGet = (path, options = {}) => request({ base: EDGE, path, resolve: true, ...options });
const edgeCall = (method, path, options = {}) => request({ base: EDGE, method, path, resolve: true, ...options });
const loop = (method, path, options = {}) => request({ base: LOOPBACK, method, path, ...options });

// R12: the edge cap is written as a bare 32768 in the block — `32KB` would be 32 000 on 2.6.2 and
// refuse a 32 768-byte body one byte early.
const AT_CAP = 32768;
const OVER_CAP = 32769;

/** A JSON body of exactly `size` bytes: `{"pad":"` is 8, the closing `"}` is 2. */
function exactBody(size) {
  return `{"pad":"${"a".repeat(size - 10)}"}`;
}

/**
 * The rows of R12 cannot be a pass/fail guess. `413` and `502` both occur on 2.6.2 for an over-cap
 * body, so the status alone proves only that something refused; the criterion is about *which*
 * layer refused and whether the body arrived whole. Three states, and only the first is a pass:
 *   PASS        — both halves classified, and the journal was readable and contradicted nothing
 *   FAIL        — a 2xx, a body on an over-cap refusal, a parse of an over-cap body, or an empty
 *                 refusal at exactly the cap
 *   INCOMPLETE  — something could not be observed; the row is not counted as passed
 */
function runR12() {
  const result = { id: "R12", atCap: null, overCap: null, journal: null, state: "INCOMPLETE", why: [] };

  const atCap = request({ base: EDGE, method: "POST", path: "/api/records", body: exactBody(AT_CAP),
    headers: { "Content-Type": "application/json" }, resolve: true });

  const overCap = request({ base: EDGE, method: "POST", path: "/api/records", body: exactBody(OVER_CAP),
    headers: { "Content-Type": "application/json" }, resolve: true });

  // the service's own journal: did either body arrive whole? A line naming the nonce and a parse or
  // an application-level code means the service read the body, whatever the edge said.
  let journalReadable = false;
  let journalLines = [];
  try {
    const raw = execFileSync("journalctl", ["-u", "ultranet-records", "--since", "-15min", "-o", "cat"],
      { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    journalReadable = true;
    journalLines = raw.split("\n").filter((line) => line.includes(atCap.probe) || line.includes(overCap.probe));
  } catch {
    journalReadable = false;
  }

  const overCapLines = journalLines.filter((line) => line.includes(overCap.probe));
  const parsedAnOverCapBody = overCapLines.some((line) => /invalid_request|parsed|\bjson\b|payload/i.test(line));

  result.atCap = { ...atCap, serviceAuthored: atCap.reachable && atCap.bytes > 0 && /"code"/.test(atCap.body) };
  result.overCap = {
    ...overCap,
    refused: overCap.reachable && (overCap.code === "413" || overCap.code === "502"),
    empty: overCap.reachable && overCap.bytes === 0,
    lines: overCapLines.length,
    parsedAnOverCapBody,
  };
  result.journal = { readable: journalReadable, linesTouchingEitherProbe: journalLines.length, linesTouchingOverCap: overCapLines.length };

  if (!atCap.reachable || !overCap.reachable) {
    result.why.push("a request did not reach a process — UNAVAILABLE, not a result");
  } else {
    if (atCap.code === "404" && atCap.node) {
      result.why.push("at-cap request answered by the node — the path is not routed yet, so the cap cannot be exercised");
    } else if (!result.atCap.serviceAuthored) {
      result.why.push(`at-cap: ${atCap.code}/${atCap.bytes}B is not a service-authored answer (an empty edge refusal at exactly the cap fails)`);
    }
    if (overCap.code === "404" && overCap.node) {
      result.why.push("over-cap request answered by the node — nothing capped it");
    } else {
      if (!result.overCap.refused) result.why.push(`over-cap: status ${overCap.code} is outside {413, 502}`);
      if (!result.overCap.empty) result.why.push(`over-cap: refusal carried ${overCap.bytes}B, expected empty`);
      if (parsedAnOverCapBody) result.why.push("over-cap: the service journal shows the body parsed — it arrived whole");
    }
    if (!journalReadable) result.why.push("the service journal was not readable, so 'no complete over-cap body' could not be shown");
  }

  const hardFailure = result.why.some((w) => w.startsWith("at-cap:") || w.startsWith("over-cap:"));
  result.state = hardFailure ? "FAIL" : result.why.length === 0 ? "PASS" : "INCOMPLETE";

  console.log(
    `${"R12".padEnd(4)} ${"POST".padEnd(5)} ${"/api/records cap".padEnd(40)} ` +
      `at ${atCap.code}/${atCap.bytes}B(${result.atCap.serviceAuthored ? "service" : "not service"})  ·  ` +
      `over ${overCap.code}/${overCap.bytes}B(${result.overCap.refused && result.overCap.empty ? "refused" : "as-is"})  ·  ` +
      `journal ${journalReadable ? `${overCapLines.length} line(s)` : "unreadable"}  ·  ${result.state}`,
  );
  for (const reason of result.why) console.log(`      ↳ ${reason}`);

  return result;
}

/** The Records paths and the paths that must not move, as R1..R14 word them. */
const ROWS = [
  { id: "R1", method: "GET", path: "/api/records/status", records: true },
  { id: "R2", method: "GET", path: "/api/games/g", records: true },
  { id: "R3", method: "GET", path: "/api/games/g/abc", records: true },
  { id: "R4", method: "POST", path: "/api/games/g", body: "{}", records: true },
  { id: "R5", method: "POST", path: "/api/records", body: "{}", records: true },
  { id: "R6", method: "POST", path: "/api/apps", body: "{}", records: true },
  { id: "R7", method: "GET", path: "/api/games/registry/days/2026-12-04", records: true },
  { id: "R8", method: "GET", path: "/api/records/v1/status", records: true },
  { id: "R9a", method: "GET", path: "/api/recordsXYZ", records: false },
  { id: "R9b", method: "GET", path: "/api/appsXYZ", records: false },
  // R10 is V3 §4's four must-not-move paths. `registryXYZ` used to be probed as `R9c`; after V3 it
  // belongs here — one path, one row, so it cannot be counted under two criteria.
  { id: "R10a", method: "GET", path: "/api/games/status", records: false },
  { id: "R10b", method: "GET", path: "/api/games/explore", records: false },
  { id: "R10c", method: "GET", path: "/api/games/grid/day", records: false },
  { id: "R10d", method: "GET", path: "/api/games/registryXYZ", records: false },
  { id: "R11", method: "GET", path: "/internal/v1/anchor", records: false },
];

mkdirSync(out, { recursive: true });
const rows = [];
for (const row of ROWS) {
  if (only && !only.split(",").includes(row.id)) continue;
  const options = { body: row.body ?? null };
  const atEdge = row.method === "GET" ? edgeGet(row.path, options) : edgeCall(row.method, row.path, options);
  const onLoop = row.method === "GET" ? loop("GET", row.path, options) : loop(row.method, row.path, options);
  // R10 rows are judged only against the frozen baseline. An unreachable observation stays
  // UNAVAILABLE, a missing baseline stays NO-BASELINE, and neither is ever reported as unchanged.
  let r10 = null;
  if (row.id.startsWith("R10")) {
    if (captureMode) {
      r10 = atEdge.reachable ? "CAPTURED" : "UNAVAILABLE";
    } else if (!atEdge.reachable || !onLoop.reachable) {
      r10 = "UNAVAILABLE";
    } else if (!baseline || !baseline.rows || !baseline.rows[row.id]) {
      r10 = "NO-BASELINE";
    } else {
      r10 = signature(atEdge) === signature(baseline.rows[row.id]) ? "UNCHANGED" : "MOVED";
    }
  }

  rows.push({ ...row, edge: atEdge, loopback: onLoop, r10 });
  const cell = (observation) =>
    observation.reachable
      ? `${observation.code}/${observation.bytes}B node=${observation.node ? "y" : "n"} ${observation.contentType || "-"}`
      : "UNAVAILABLE";
  console.log(
    `${row.id.padEnd(4)} ${row.method.padEnd(5)} ${row.path.padEnd(32)} edge ${cell(atEdge)}  ·  loop ${cell(onLoop)}` +
      (r10 ? `  ·  ${r10}` : ""),
  );
}

if (captureMode) {
  const captured = {};
  for (const row of rows.filter((candidate) => candidate.id.startsWith("R10"))) {
    if (!row.edge.reachable) continue;
    captured[row.id] = {
      path: row.path,
      code: row.edge.code,
      node: row.edge.node,
      contentType: row.edge.contentType,
      bytes: row.edge.bytes,
      loopCode: row.loopback.reachable ? row.loopback.code : "UNAVAILABLE",
    };
  }
  mkdirSync(baselinePath.slice(0, baselinePath.lastIndexOf("/")) || ".", { recursive: true });
  writeFileSync(baselinePath, JSON.stringify({ capturedAt: new Date().toISOString(), state, rows: captured }, null, 2) + "\n");
  console.log(`\nbaseline: wrote ${Object.keys(captured).length} R10 row(s) to ${baselinePath}`);
}

// R12 is not a GET row: it needs two bodies of an exact size and a journal read, so it runs after
// the loop rather than inside it.
const wantR12 = !only || only.split(",").includes("R12");
const r12 = wantR12 ? runR12() : null;
if (r12) writeFileSync(`${out}/r12.json`, JSON.stringify(r12, null, 2));

writeFileSync(`${out}/run.json`, JSON.stringify({ state, takenAt: new Date().toISOString(), r12, rows }, null, 2));

/**
 * The verdict this run can honestly give. A `pre` run that sees the node answering the records
 * paths is the proof that the harness can tell the two states apart; it is never a PASS.
 *
 * An unavailable observation outranks every other verdict: a run that could not reach a process
 * has not measured anything about the row, so it reports INCOMPLETE rather than a state.
 */
const unavailable = rows.filter((r) => !r.edge.reachable || !r.loopback.reachable);
const routed = rows.filter((r) => r.records && r.edge.reachable && !r.edge.node);
const expected = rows.filter((r) => r.records).length;

const r10Rows = rows.filter((r) => r.id.startsWith("R10"));
const r10Moved = r10Rows.filter((r) => r.r10 === "MOVED");
const r10NoBaseline = r10Rows.filter((r) => r.r10 === "NO-BASELINE");

const verdict = (() => {
  if (r12 && r12.state === "FAIL") {
    return `FAIL — R12: ${r12.why.join("; ")}`;
  }
  if (r10Moved.length > 0) {
    return `FAIL — R10 moved against the frozen baseline: ${r10Moved.map((r) => `${r.id} (${r.path})`).join(", ")}`;
  }
  if (captureMode) {
    return `BASELINE — ${r10Rows.filter((r) => r.r10 === "CAPTURED").length} R10 row(s) frozen to ${baselinePath}; ` +
      "this is a reading, not a verdict and not a pass";
  }
  if (r10NoBaseline.length > 0) {
    return `INCOMPLETE — no frozen baseline for ${r10NoBaseline.map((r) => r.id).join(", ")}; "unchanged" cannot be asserted against nothing`;
  }
  if (unavailable.length > 0) {
    return `INCOMPLETE — ${unavailable.length} row(s) UNAVAILABLE (${unavailable.map((r) => r.id).join(", ")}); ` +
      "an unreachable observation is not evidence of routing, and this run cannot end in PASS";
  }
  if (r12 && r12.state === "INCOMPLETE") {
    return `INCOMPLETE — R12 could not be shown: ${r12.why.join("; ")}`;
  }
  if (state === "pre") {
    return routed.length === 0
      ? "PRE-STATE — every records path still answered by the node, as it must be before the change"
      : `PRE-STATE-BROKEN — ${routed.length} records path(s) already not node-answered: ${routed.map((r) => r.id).join(", ")}`;
  }
  return routed.length === expected
    ? "CANDIDATE PASS — every records path answered away from the node; compare each against its loopback column"
    : `FAIL — ${rows.filter((r) => r.records && r.edge.reachable && r.edge.node).map((r) => r.id).join(", ") || "none"} still on the node`;
})();

console.log(`\nverdict: ${verdict}`);
writeFileSync(`${out}/summary.txt`, `${verdict}\n`);
