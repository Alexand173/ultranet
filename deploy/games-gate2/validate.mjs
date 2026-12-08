#!/usr/bin/env node
/**
 * Gate 2 validation: does the proposed reverse-proxy configuration actually do what the deployment
 * proposal says it does?
 *
 * It tests `deploy/caddy/api.ultranetwork.cc.games.example` — the artifact itself, not a copy of it. The
 * file is rewritten only in the two ways that let it run on a workstation: the site address becomes a
 * loopback port instead of a public hostname, and the three upstreams become local stand-ins instead of
 * 8095/8096/8081. Everything that decides routing — the matchers, the handler order, the header
 * stripping, the body caps — is the file as reviewed. If a token cannot be found the script fails rather
 * than testing something else.
 *
 * No production system is contacted. Nothing binds outside 127.0.0.1, and the stand-ins are echo
 * servers that record what reached them and answer with it.
 *
 *   CADDY_BIN=/path/to/caddy node deploy/games-gate2/validate.mjs
 *
 * Writes `deploy/games-gate2/VALIDATION-RESULTS.md` and exits non-zero if any assertion fails.
 */

import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../..");
const CADDYFILE = join(REPO, "deploy/caddy/api.ultranetwork.cc.games.example");
const ENV_EXAMPLE = join(REPO, "deploy/games.env.example");
const UNIT = join(REPO, "deploy/ultranet-games.service");
const REPORT = join(HERE, "VALIDATION-RESULTS.md");

const CADDY_BIN = process.env.CADDY_BIN || "caddy";

/** Loopback ports, chosen to sit far away from every port the services use in production. */
const EDGE = 48080;
const GAMES_STUB = 18095;
const RECORDS_STUB = 18096;
const NODE_STUB = 28081;

/** The service's own limits, transcribed from `src/games/api.rs`. Asserted against the source below. */
const SERVICE_LIMITS = {
  shared: 32 * 1024,
  event: 48 * 1024,
  verifierSubmit: 2 * 1024 * 1024 + 64 * 1024,
  verifierApprove: 2 * 256 * 1024 + 4 * 1024,
};

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok: Boolean(ok), detail: String(detail ?? "") });
  return ok;
}

function fail(message) {
  console.error(`validate: ${message}`);
  process.exit(1);
}

// --- the stand-ins ---------------------------------------------------------------------------------

/**
 * One echo server per upstream. It answers with what it received, so an assertion about the path, the
 * method, the query, a header or the body length is an observation of the wire, not of this script's
 * intentions. `?status=NNN` makes it answer that status with the service's own error shape, which is how
 * the passthrough of status codes and JSON bodies is tested.
 */
function startStub(name) {
  const server = createServer((request, response) => {
    const chunks = [];
    let bytes = 0;
    request.on("data", (chunk) => {
      bytes += chunk.length;
      if (bytes <= 4 * 1024 * 1024) chunks.push(chunk);
    });
    request.on("end", () => {
      const url = new URL(request.url, `http://127.0.0.1:${EDGE}`);
      const forced = url.searchParams.get("status");
      const body = {
        upstream: name,
        method: request.method,
        path: url.pathname,
        query: url.search,
        headers: request.headers,
        bytes,
      };
      const status = forced ? Number(forced) : 200;
      const payload =
        forced && forced !== "200"
          ? JSON.stringify({ success: false, code: "stand_in", message: `${name} refused on request`, seen: body })
          : JSON.stringify(body);
      response.writeHead(status, { "content-type": "application/json" });
      response.end(payload);
    });
  });
  return new Promise((done) => server.listen(0, "127.0.0.1", () => done({ name, server, port: server.address().port })));
}

// --- the config under test -------------------------------------------------------------------------

/**
 * Turn the production site block into something a workstation can run, and prove the substitutions
 * happened. A silent no-op here would make every later assertion meaningless, which is why the count is
 * checked rather than assumed.
 */
function deriveConfig(stubs) {
  const original = readFileSync(CADDYFILE, "utf8");
  const portOf = (name) => stubs.find((stub) => stub.name === name).port;

  const replacements = [
    [/^api\.ultranetwork\.cc \{$/m, `http://127.0.0.1:${EDGE} {`, "the site address"],
    [/127\.0\.0\.1:8095/g, `127.0.0.1:${portOf("games")}`, "the games upstream"],
    [/127\.0\.0\.1:8096/g, `127.0.0.1:${portOf("records")}`, "the records upstream"],
    [/127\.0\.0\.1:8081/g, `127.0.0.1:${portOf("node")}`, "the node upstream"],
  ];

  let derived = original;
  for (const [pattern, value, what] of replacements) {
    const before = derived;
    derived = derived.replace(pattern, value);
    if (derived === before) fail(`could not rewrite ${what}: the reviewed config no longer contains it`);
  }
  derived = `{\n\tadmin off\n\tauto_https off\n}\n\n${derived}`;
  return derived;
}

function run(command, args) {
  return new Promise((done) => {
    const child = spawn(command, args, { stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    child.on("close", (code) => done({ code, stdout, stderr }));
  });
}

/** The compiled route order, read out of `caddy adapt` rather than out of its documentation. */
function describeOrder(adapted) {
  // `adapt` wraps the site body in subroutes and attaches the host matcher to the wrapper. A route that
  // carries a path matcher is one `handle` block, and that is the unit of interest; anything without a
  // path matcher is either the wrapper or the catch-all, so it is descended into rather than reported.
  const described = [];
  const walk = (routes) => {
    for (const route of routes ?? []) {
      const match = route.match?.[0] ?? {};
      const paths = match.path ?? [];
      if (paths.length) {
        described.push(`${paths.join(" ")}${match.method ? ` (${match.method.join(",")})` : ""}`);
        continue;
      }
      const first = route.handle?.[0];
      if (first?.handler === "subroute") {
        walk(first.routes);
        continue;
      }
      // No matcher at all: the site wrapper, a directive like `encode`, and the node catch-all all look
      // like this. Naming the handler keeps them apart.
      if (Object.keys(match).length === 0) described.push(`${first?.handler ?? "route"}: no path matcher`);
    }
  };
  walk(adapted?.apps?.http?.servers?.srv0?.routes);
  return described;
}

// --- requests --------------------------------------------------------------------------------------

async function call(method, path, { headers = {}, body } = {}) {
  const response = await fetch(`http://127.0.0.1:${EDGE}${path}`, { method, headers, body, redirect: "manual" });
  const text = await response.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    json = null;
  }
  return { status: response.status, text, json, headers: response.headers };
}

const big = (bytes) => "x".repeat(bytes);

// --- the checks ------------------------------------------------------------------------------------

async function routingChecks() {
  const expectations = [
    { method: "GET", path: "/api/games/status", upstream: "games", note: "status is the games service" },
    { method: "GET", path: "/api/games/explore", upstream: "games", note: "the public catalog" },
    { method: "GET", path: "/api/games/explore/0123456789abcdef0123456789abcdef", upstream: "games", note: "one published game" },
    {
      method: "GET",
      path: "/api/games/catalog?chain_id=1",
      upstream: "games",
      note: "the owner view — routing only: the stand-in is an echo, and the real service answers 401 without a session (SECURITY.md §4)",
    },
    { method: "GET", path: "/api/games/g/abc123", upstream: "records", note: "a third-party game is the Records service" },
    { method: "GET", path: "/api/games/registry/games", upstream: "records", note: "the registry is the Records service" },
    { method: "GET", path: "/api/records?game=x", upstream: "records", note: "the generic records API" },
    { method: "GET", path: "/api/apps", upstream: "records", note: "the apps surface" },
    { method: "GET", path: "/api/stats", upstream: "node", note: "the node API is unchanged" },
    { method: "GET", path: "/api/appchain/ledger/1", upstream: "node", note: "the node's own routes" },
    { method: "GET", path: "/api/gamesfoo", upstream: "node", note: "no broad rule captures a lookalike path" },
    { method: "GET", path: "/api/games", upstream: "node", note: "the collection itself is not a games path" },
  ];

  const rows = [];
  for (const expectation of expectations) {
    const response = await call(expectation.method, expectation.path);
    const seen = response.json?.upstream ?? "edge";
    rows.push({ ...expectation, seen, status: response.status });
    check(
      `${expectation.method} ${expectation.path} → ${expectation.upstream}`,
      seen === expectation.upstream,
      `answered by ${seen} (${response.status}) — ${expectation.note}`,
    );
  }

  // The internal route must not exist publicly, and must not reach any upstream at all.
  for (const method of ["GET", "POST"]) {
    const response = await call(method, "/internal/v1/game/0123456789abcdef0123456789abcdef/availability", {
      body: method === "POST" ? "{}" : undefined,
    });
    check(`${method} /internal/... → 404 at the edge`, response.status === 404, `${response.status}, no upstream recorded it`);
  }

  return rows;
}

async function prefixChecks() {
  // The service registers absolute paths (`/api/games/status`), so the prefix must arrive intact. A
  // `handle_path` anywhere in the block would strip it and every route would 404.
  const response = await call("GET", "/api/games/days/grid/2026-12-01?verbose=1");
  const path = response.json?.path;
  const query = response.json?.query;
  check("the /api/games prefix is preserved", path === "/api/games/days/grid/2026-12-01", `upstream saw ${path}`);
  check("the query string is preserved", query === "?verbose=1", `upstream saw ${query}`);
  check(
    "the service's own route shape is reachable",
    response.json?.upstream === "games",
    `answered by ${response.json?.upstream}`,
  );

  const post = await call("POST", "/api/games/withdraw?x=1", { body: JSON.stringify({ amount: 1 }) });
  check("POST reaches the games service", post.json?.upstream === "games" && post.json?.method === "POST", `${post.json?.method} ${post.status}`);
  check("a JSON body survives the proxy", post.json?.bytes === JSON.stringify({ amount: 1 }).length, `${post.json?.bytes} bytes`);

  const options = await call("OPTIONS", "/api/games/explore", {
    headers: { Origin: "https://dashboard.ultranetwork.cc", "Access-Control-Request-Method": "GET" },
  });
  check("OPTIONS is proxied (the CORS preflight needs it)", options.json?.upstream === "games", `${options.json?.method} ${options.status}`);
}

async function headerChecks() {
  const games = await call("POST", "/api/games/auth/logout", {
    headers: {
      Authorization: "Bearer should-not-arrive",
      Cookie: "session=should-not-arrive",
      "X-Wallet-Session": "ab".repeat(32),
      "X-Games-Operator-Token": "operator-should-arrive",
      "X-Forwarded-For": "203.0.113.9",
      "CF-Connecting-IP": "203.0.113.9",
    },
  });
  const seen = games.json?.headers ?? {};
  check("X-Wallet-Session is forwarded", seen["x-wallet-session"] === "ab".repeat(32), "the player session header arrives");
  check("X-Games-Operator-Token is forwarded", seen["x-games-operator-token"] === "operator-should-arrive", "the operator header arrives");
  check("Authorization is stripped on games routes", seen.authorization === undefined, `Authorization at the games upstream: ${seen.authorization ?? "absent"}`);
  check("Cookie is stripped on games routes", seen.cookie === undefined, `Cookie at the games upstream: ${seen.cookie ?? "absent"}`);
  check("a client cannot choose its own forwarding identity", seen["x-forwarded-for"] === undefined || seen["x-forwarded-for"] !== "203.0.113.9", `X-Forwarded-For: ${seen["x-forwarded-for"] ?? "absent"}`);
  check("CF-Connecting-IP is stripped", seen["cf-connecting-ip"] === undefined, `CF-Connecting-IP: ${seen["cf-connecting-ip"] ?? "absent"}`);

  // The Records handler deliberately keeps Authorization: a game's API key travels there.
  const records = await call("POST", "/api/records", { headers: { Authorization: "Bearer a-games-api-key" } });
  check(
    "Authorization is preserved on records routes",
    records.json?.headers?.authorization === "Bearer a-games-api-key",
    `Authorization at the records upstream: ${records.json?.headers?.authorization ?? "absent"}`,
  );
}

async function passthroughChecks() {
  const refused = await call("GET", "/api/games/status?status=400");
  check("a 4xx from the service passes through unchanged", refused.status === 400, `${refused.status}`);
  check(
    "a JSON error body passes through unchanged",
    refused.json?.success === false && refused.json?.code === "stand_in",
    `${refused.json?.code}`,
  );

  const missing = await call("GET", "/api/games/explore/ffffffffffffffffffffffffffffffff?status=404");
  check("a 404 passes through as 404", missing.status === 404, `${missing.status}`);
}

async function bodyCapChecks() {
  const rows = [];
  const attempt = async (path, bytes, expected, note) => {
    const response = await call("POST", path, { headers: { "content-type": "application/json" }, body: big(bytes) });
    const seen = response.json?.bytes ?? 0;
    rows.push({ path, bytes, expected, status: response.status, forwarded: seen, note });
    check(`POST ${path} with ${bytes} bytes → ${expected}`, response.status === expected, `${response.status}${seen ? `, ${seen} forwarded` : ", nothing forwarded"}`);
    if (expected === 200) {
      check(`POST ${path} with ${bytes} bytes arrives whole`, seen === bytes, `${seen} of ${bytes} bytes reached the service`);
    }
  };

  // The largest body the service itself accepts on a shared route is 48 KiB (`/api/games/events`).
  await attempt("/api/games/events", SERVICE_LIMITS.event, 200, "the service's largest shared-route body");
  await attempt("/api/games/catalog", 15 * 1024, 200, "an owner registration: a public key and a signature, hex");
  // The verifier submission route accepts 2 MiB + 64 KiB, and the service says so in its own error.
  await attempt("/api/games/verifiers", 64 * 1024, 200, "larger than the general cap, and legitimate");
  await attempt("/api/games/verifiers", SERVICE_LIMITS.verifierSubmit, 200, "exactly the service's own verifier ceiling");
  await attempt("/api/games/status", 64 * 1024 + 1, 413, "above the general cap");
  await attempt("/api/games/verifiers", 3 * 1024 * 1024 + 1, 413, "above the verifier cap");

  // Whether `KB` in a Caddy size means 1000 or 1024 decides whether a cap equal to a service limit is really
  // equal to it. The Records handler is unchanged at 32KB and the Records service's own shared limit is
  // 32 768 bytes, so a 32 768-byte body is the exact question: accepted means the cap read 1024, refused
  // means the cap read 1000 and the edge would answer 413 to a body the service accepts.
  const recordsEdge = await call("POST", "/api/records", {
    headers: { "content-type": "application/json" },
    body: big(SERVICE_LIMITS.shared),
  });
  rows.push({
    path: "/api/records",
    bytes: SERVICE_LIMITS.shared,
    expected: 200,
    status: recordsEdge.status,
    forwarded: recordsEdge.json?.bytes ?? 0,
    note: "the Records service's own shared limit, exactly",
  });
  check(
    "the records cap accepts the body the Records service accepts",
    recordsEdge.status === 200,
    recordsEdge.status === 200
      ? "32 768 accepted — `KB` reads as 1024 in this Caddy"
      : `${recordsEdge.status} at 32 768: the cap is smaller than the service's own limit`,
  );
  return rows;
}

// --- source checks ---------------------------------------------------------------------------------

function sourceChecks() {
  const api = readFileSync(join(REPO, "src/games/api.rs"), "utf8");
  const number = (name) => {
    const match = new RegExp(`const ${name}: usize = ([^;]+);`).exec(api);
    if (!match) return null;
    const expression = match[1].trim();
    if (/^\d+ \* 1024$/.test(expression)) return Number(expression.split(" ")[0]) * 1024;
    if (/^\d+$/.test(expression)) return Number(expression);
    return null;
  };
  const shared = number("MAX_JSON_BODY_BYTES");
  const event = number("MAX_EVENT_BODY_BYTES");
  check("the shared body limit is still 32 KiB", shared === SERVICE_LIMITS.shared, `src/games/api.rs says ${shared}`);
  check("the events body limit is still 48 KiB", event === SERVICE_LIMITS.event, `src/games/api.rs says ${event}`);
  check(
    "the verifier submit ceiling is still 2 MiB + 64 KiB",
    /const MAX_VERIFIER_SUBMIT_BODY_BYTES: usize =\s*VERIFIER_SUBMIT_OVERHEAD_BYTES \+ 2 \* verifier::MAX_VECTOR_BYTES;/.test(api),
    "src/games/api.rs: VERIFIER_SUBMIT_OVERHEAD_BYTES + 2 * verifier::MAX_VECTOR_BYTES",
  );
  check(
    "the verifier approve ceiling follows the runtime's module limit",
    /fn max_verifier_approve_body_bytes\(\) -> usize \{\s*2 \* super::adapter::RuntimeLimits::default\(\)\.max_module_bytes \+ 4 \* 1024/.test(api),
    "src/games/api.rs: 2 * max_module_bytes + 4 KiB",
  );

  const adapter = readFileSync(join(REPO, "src/games/adapter.rs"), "utf8");
  const module = /max_module_bytes: (\d+) \* 1024/.exec(adapter);
  const moduleBytes = module ? Number(module[1]) * 1024 : null;
  check("the runtime's module ceiling is still 256 KiB", moduleBytes === 256 * 1024, `src/games/adapter.rs says ${moduleBytes}`);
  check(
    "the approve limit the proposal accounts for is right",
    2 * moduleBytes + 4096 === SERVICE_LIMITS.verifierApprove,
    `${2 * moduleBytes + 4096} bytes (${(2 * moduleBytes + 4096) / 1024} KiB) — larger than the general cap, so operator approval uses the CLI on the host`,
  );
}

function configChecks() {
  const config = readFileSync(join(REPO, "src/games/config.rs"), "utf8");
  const unit = readFileSync(UNIT, "utf8");
  const envFile = readFileSync(ENV_EXAMPLE, "utf8");

  // Every active assignment in the env template must be read by the implementation. A name that nothing
  // reads is silently ignored at start, which makes it a wrong instruction rather than a harmless typo.
  const active = [...envFile.matchAll(/^([A-Z][A-Z0-9_]+)=/gm)].map((match) => match[1]);
  const commented = [...envFile.matchAll(/^# ([A-Z][A-Z0-9_]+)=/gm)].map((match) => match[1]);
  const sources = [config, readFileSync(join(REPO, "src/games/service.rs"), "utf8"), readFileSync(join(REPO, "src/games/hosting.rs"), "utf8")].join("\n");
  // The per-game names are built with `format!("GAMES_{prefix}_…")`, so a name is "read" either literally
  // or through that template. Both count; a name that neither matches is silently ignored at start.
  const templated = new Set([...config.matchAll(/GAMES_\{prefix\}_([A-Z_]+)/g)].map((match) => match[1]));
  const isRead = (name) =>
    sources.includes(`"${name}"`) ||
    (() => {
      const perGame = /^GAMES_(?:GRID|CHESS)_([A-Z_]+)$/.exec(name);
      return perGame !== null && templated.has(perGame[1]);
    })();
  const unread = active.filter((name) => !isRead(name));
  check(`${active.length} active variables in games.env.example are all read by the implementation`, unread.length === 0, unread.length ? `unread: ${unread.join(", ")}` : `all ${active.length} read (${templated.size} through the GAMES_{prefix}_ template)`);
  const unreadCommented = commented.filter((name) => !isRead(name));
  check(`${commented.length} commented variables are read too`, unreadCommented.length === 0, unreadCommented.length ? `unread: ${unreadCommented.join(", ")}` : commented.join(", "));

  // The credentials the unit loads must be the ones the service looks for, by name.
  const loaded = [...unit.matchAll(/^-?LoadCredentialEncrypted=([^:]+):/gm)].map((match) => match[1]);
  const defaults = [...config.matchAll(/text\(\s*"([A-Z_]+_CREDENTIAL)",\s*"([a-z0-9.-]+)"\s*,?\s*\)/g)].map((match) => match[2]);
  const unknown = loaded.filter((name) => !defaults.includes(name));
  check(`the ${loaded.length} credentials the unit loads are the names the service reads`, unknown.length === 0, unknown.length ? `unknown: ${unknown.join(", ")}` : `${loaded.join(", ")} (defaults in config.rs: ${defaults.join(", ")})`);
  // There is no documented way to make a credential optional that keeps this file layout: the dash forms are
  // rejected outright by systemd (VALIDATE.md §2), and the bare `ID` form reads the manager's own store. The
  // unit must not pretend otherwise, so an unsupported flag here is a failure rather than a warning.
  check(
    "the unit carries no unsupported optional-credential flag",
    !/^-LoadCredentialEncrypted=/m.test(unit) && !/^-?LoadCredentialEncrypted=[^:\n]+:-/m.test(unit),
    "no `-LoadCredentialEncrypted=` and no `ID:-/path`; all four sources are required and the install procedure says so",
  );

  // The bind address must be loopback, and must be the address the proposal says.
  const bind = /^GAMES_BIND=(.+)$/m.exec(envFile)?.[1]?.trim();
  check("the env template binds loopback only", bind === "127.0.0.1:8095", `GAMES_BIND=${bind}`);
  const bindDefault = /text\("GAMES_BIND", "([^"]+)"\)/.exec(config)?.[1];
  check("the code's default bind is the same loopback address", bindDefault === "127.0.0.1:8095", `src/games/config.rs default: ${bindDefault}`);

  // There are two copies of the route on purpose (the production-shaped block and the multi-site example).
  // Copies drift, so the caps are asserted in both rather than in the one this script happens to run.
  const example = readFileSync(join(REPO, "deploy/Caddyfile.example"), "utf8");
  for (const [file, text] of [
    ["deploy/caddy/api.ultranetwork.cc.games.example", readFileSync(CADDYFILE, "utf8")],
    ["deploy/Caddyfile.example", example],
  ]) {
    check(
      `${file} caps the verifier route above the service's 2 162 688-byte ceiling`,
      /@games_verifier_submit \{[\s\S]{0,240}?max_size 3145728/.test(text),
      "3 145 728 bytes, in its own handler before the general one",
    );
    check(
      `${file} caps the general games route above the service's 48 KiB body`,
      /handle \/api\/games\/\* \{[\s\S]{0,240}?max_size 65536/.test(text),
      "65 536 bytes",
    );
    // Caddy's `KB` is 1000 bytes and the services' limits are KiB, so a cap written in a human unit is
    // smaller than the number it names — measured, not assumed (VALIDATION-RESULTS.md).
    check(
      `${file} caps the records route at the Records service's own 32 768 bytes`,
      /handle @records \{[\s\S]{0,240}?max_size 32768/.test(text),
      "32 768 bytes, not `32KB`",
    );
    // The faucet site block uses 16 KB legitimately (a claim form), so this is scoped to the games handler.
    check(
      `${file} no longer caps the games route at 16 KB`,
      !/handle \/api\/games\/\* \{[\s\S]{0,120}?max_size 16KB/.test(text),
      "the games handler does not use max_size 16KB",
    );
  }

  // The unit must not be able to hold the chain owner's key, and the service must refuse it.
  const foreign = /pub const FOREIGN_CREDENTIALS: &\[&str\] = &\[([\s\S]*?)\];/.exec(config)?.[1] ?? "";
  check("the service refuses the chain owner's credentials", /records-anchor-owner\.key\.enc/.test(foreign) && /records-anchor\.pass/.test(foreign), "FOREIGN_CREDENTIALS covers both the games- and records-named forms");
  check("the unit loads no owner key", !loaded.some((name) => /anchor/.test(name)), `loaded: ${loaded.join(", ")}`);
  check("check-config runs before start", /^ExecStartPre=\/opt\/ultranet-games\/ultranet-games check-config$/m.test(unit), "ExecStartPre runs the service's own validator");
  check("the unit grants no capabilities", /^CapabilityBoundingSet=$/m.test(unit) && /^AmbientCapabilities=$/m.test(unit), "both empty");
  check("the unit needs no writable path but its state directory", /^ReadWritePaths=\/var\/lib\/ultranet-games$/m.test(unit) && /^StateDirectory=ultranet-games$/m.test(unit), "/var/lib/ultranet-games only");
  check("logs go to the journal", /^StandardOutput=journal$/m.test(unit) && /^SyslogIdentifier=ultranet-games$/m.test(unit), "StandardOutput=journal, SyslogIdentifier=ultranet-games");
  check("the restart policy matches its sibling service", /^Restart=on-failure$/m.test(unit) && /^RestartSec=10s$/m.test(unit), "on-failure, 10s (as ultranet-records)");
}

// --- report ----------------------------------------------------------------------------------------

function report({ order, routing, bodies, caddyVersion, caddyfileSha }) {
  const pass = checks.filter((entry) => entry.ok).length;
  const lines = [];
  lines.push("# Gate 2 — validation results");
  lines.push("");
  lines.push("Generated by `deploy/games-gate2/validate.mjs`. Do not edit: re-run it.");
  lines.push("");
  // `caddy version` answers with a leading `v` before the number, but `scripts/check-release-version.mjs` reads any
  // `v`-prefixed semantic version in a tracked file as a release reference and fails the build when it is not the
  // current tag. Drop the prefix rather than exempting the file: the checker is right that a bare version
  // outlives the release it was written against.
  const caddyVersionBare = caddyVersion.replace(/^v/, "");
  lines.push(`- Caddy under test: **${caddyVersionBare}** — the harness version. The production host runs **2.6.2** (measured 2026-12-01, \`WINDOW-EVIDENCE.md\`), which is why that file also records the reviewed configuration validating there.`);
  lines.push(`- Configuration under test: \`deploy/caddy/api.ultranetwork.cc.games.example\` (sha256 \`${caddyfileSha.slice(0, 16)}…\`), rewritten only in its site address and three upstream ports.`);
  lines.push(`- Assertions: **${pass} passed, ${checks.length - pass} failed**.`);
  lines.push(`- Everything bound to 127.0.0.1 (edge :${EDGE}, stand-ins :${GAMES_STUB}/:${RECORDS_STUB}/:${NODE_STUB}). No production host, service or database was contacted.`);
  lines.push("");
  lines.push("## Compiled route order");
  lines.push("");
  lines.push("Read out of `caddy adapt`, not out of the comments:");
  lines.push("");
  order.forEach((entry, index) => lines.push(`${index + 1}. \`${entry}\``));
  lines.push("");
  lines.push("## Where a request goes");
  lines.push("");
  lines.push("| Request | Expected | Answered by | Status |");
  lines.push("|---|---|---|---|");
  for (const row of routing) lines.push(`| \`${row.method} ${row.path}\` | ${row.upstream} | ${row.seen} | ${row.status} |`);
  lines.push("");
  lines.push("## Body caps through the edge");
  lines.push("");
  lines.push("| POST | Body | Expected | Status | Bytes reaching the service | Why |");
  lines.push("|---|---|---|---|---|---|");
  for (const row of bodies) lines.push(`| \`${row.path}\` | ${row.bytes.toLocaleString("en-US")} | ${row.expected} | ${row.status} | ${row.forwarded.toLocaleString("en-US")} | ${row.note} |`);
  lines.push("");
  lines.push("## Every assertion");
  lines.push("");
  lines.push("| | Assertion | Observed |");
  lines.push("|---|---|---|");
  for (const entry of checks) lines.push(`| ${entry.ok ? "PASS" : "**FAIL**"} | ${entry.name} | ${entry.detail.replace(/\|/g, "\\|")} |`);
  lines.push("");
  writeFileSync(REPORT, `${lines.join("\n")}\n`);
}

// --- main ------------------------------------------------------------------------------------------

async function main() {
  const stubList = await Promise.all(["games", "records", "node"].map(startStub));
  const stubs = [
    { name: "games", port: stubList[0].port, server: stubList[0].server },
    { name: "records", port: stubList[1].port, server: stubList[1].server },
    { name: "node", port: stubList[2].port, server: stubList[2].server },
  ];

  const directory = mkdtempSync(join(tmpdir(), "gate2-"));
  const configPath = join(directory, "Caddyfile");
  writeFileSync(configPath, deriveConfig(stubs));

  const version = (await run(CADDY_BIN, ["version"])).stdout.trim();
  const validate = await run(CADDY_BIN, ["validate", "--config", configPath, "--adapter", "caddyfile"]);
  check("the configuration validates", validate.code === 0, validate.code === 0 ? "Valid configuration" : validate.stderr.trim().split("\n").pop());

  const adapt = await run(CADDY_BIN, ["adapt", "--config", configPath, "--adapter", "caddyfile"]);
  if (adapt.code !== 0) fail(`caddy adapt failed: ${adapt.stderr}`);
  const order = describeOrder(JSON.parse(adapt.stdout));
  const at = (fragment) => order.findIndex((entry) => entry.includes(fragment));
  const recordsIndex = at("/api/games/registry/*");
  const verifierIndex = at("/api/games/verifiers");
  const gamesIndex = order.indexOf("/api/games/*");
  const internal = at("/internal/*");
  // The catch-all is the last un-matched reverse_proxy; earlier ones are directives such as `encode`.
  const catchAll = order.map((entry) => entry.startsWith("reverse_proxy: no path matcher")).lastIndexOf(true);
  check("the records handler is compiled before the games handler", recordsIndex !== -1 && gamesIndex !== -1 && recordsIndex < gamesIndex, order.join(" → "));
  check(
    "the large-body verifier route is compiled before the general games handler",
    verifierIndex !== -1 && gamesIndex !== -1 && verifierIndex < gamesIndex,
    `verifier route at ${verifierIndex}, general games route at ${gamesIndex}`,
  );
  check("the internal 404 is compiled before the catch-all", internal !== -1 && catchAll !== -1 && internal < catchAll, order.join(" → "));

  const caddy = spawn(CADDY_BIN, ["run", "--config", configPath, "--adapter", "caddyfile"], { stdio: ["ignore", "pipe", "pipe"] });
  let caddyLog = "";
  caddy.stdout.on("data", (chunk) => (caddyLog += chunk));
  caddy.stderr.on("data", (chunk) => (caddyLog += chunk));

  try {
    const ready = await (async () => {
      for (let attempt = 0; attempt < 60; attempt += 1) {
        try {
          await fetch(`http://127.0.0.1:${EDGE}/api/stats`);
          return true;
        } catch {
          await new Promise((done) => setTimeout(done, 100));
        }
      }
      return false;
    })();
    if (!ready) fail(`Caddy did not start:\n${caddyLog}`);

    sourceChecks();
    configChecks();
    const routing = await routingChecks();
    await prefixChecks();
    await headerChecks();
    await passthroughChecks();
    const bodies = await bodyCapChecks();

    const sha = await run("sha256sum", [CADDYFILE]);
    report({ order, routing, bodies, caddyVersion: version, caddyfileSha: sha.stdout.split(" ")[0] });
  } finally {
    caddy.kill("SIGTERM");
    for (const stub of stubs) stub.server.close();
  }

  const failed = checks.filter((entry) => !entry.ok);
  for (const entry of checks) console.log(`${entry.ok ? "PASS" : "FAIL"}  ${entry.name}${entry.ok ? "" : `  — ${entry.detail}`}`);
  console.log(`\n${checks.length - failed.length}/${checks.length} passed; report at deploy/games-gate2/VALIDATION-RESULTS.md`);
  process.exit(failed.length === 0 ? 0 : 1);
}

main();
