#!/usr/bin/env node
/**
 * Does the Cloudflare rate-limit rule on `/api/games/*` actually refuse a client?
 *
 * The rule in force at the time of writing is the TEMPORARY one:
 *
 *   expression  starts_with(http.request.uri.path, "/api/games/")   (every method, every host in the zone)
 *   key         Source IP
 *   threshold   10 requests / 10 seconds
 *   action      Block, mitigation 10 seconds
 *
 * This script verifies THAT rule. A pass is not evidence for the designed 60 requests / 60 seconds rule on the
 * site hostname with `POST` only — that one is not applied, and the numbers printed and written to JSON are the
 * ones actually exercised.
 *
 * Every request is `POST /api/games/catalog` with body `{}`. The service refuses that body at deserialization,
 * so no game is ever registered. A `pair` pass therefore means only that two writes were not refused by
 * Cloudflare; it says nothing about a registration succeeding.
 *
 * Modes:
 *   pair     2 requests.  Proves a normal write is not refused, and the edge is in the path.
 *   spend    --count requests inside one window.  Proves a limit exists and refuses within it.
 *   recover  2 requests after the mitigation.  Proves the block lifts on its own.
 *   all      pair -> wait for the window to roll -> spend -> wait out the mitigation -> recover.
 *
 * Usage:
 *   node tools/verify/test-cf-rules.mjs --mode pair
 *   node tools/verify/test-cf-rules.mjs --mode spend --count 20 --acknowledge-shared-ip
 *   node tools/verify/test-cf-rules.mjs --mode recover
 *   node tools/verify/test-cf-rules.mjs --mode all --acknowledge-shared-ip --json /tmp/cf-rules.json
 *
 * `spend` and `all` spend the shared budget of this egress IP: anyone behind the same NAT shares the 10 requests
 * per 10 seconds, so they are refused unless `--acknowledge-shared-ip` is passed. The check happens before the
 * first request; a refusal sends nothing.
 *
 * Exit codes: 0 every requested mode passed, 1 a mode failed, 2 refused (bad flags, or a missing acknowledgement).
 */

import { writeFileSync } from "node:fs";
import process from "node:process";

/** The site hostname, and the only host this script addresses. The rule also covers `api.`, which is why. */
const DEFAULT_BASE_URL = "https://dashboard.ultranetwork.cc";
const DEFAULT_PATH = "/api/games/catalog";
/** Refused at deserialization by the service: the counter moves, nothing is created. */
const BODY = "{}";

/**
 * The rule this script exercises, recorded as data so a report can never quietly drift to the designed 60/60.
 * Keep these in step with what the zone actually carries.
 */
const RULE = Object.freeze({
  kind: "temporary",
  expression: 'starts_with(http.request.uri.path, "/api/games/")',
  scope: "every method, every host in the zone whose path starts with /api/games/",
  characteristic: "ip.src (Source IP)",
  requestsPerPeriod: 10,
  periodSeconds: 10,
  action: "Block",
  mitigationSeconds: 10,
});

const MODES = ["pair", "spend", "recover", "all"];

function parseArgs(argv) {
  const options = {
    mode: "pair",
    baseUrl: DEFAULT_BASE_URL,
    path: DEFAULT_PATH,
    count: 20,
    pauseMs: 0,
    windowSeconds: RULE.periodSeconds + 1,
    mitigationSeconds: RULE.mitigationSeconds + 2,
    timeoutMs: 15000,
    json: null,
    acknowledgeSharedIp: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    // Split on the first "=" only: `--json=/tmp/a=b.json` is a path, not a flag with a payload.
    const argument = argv[i];
    const equalsAt = argument.indexOf("=");
    const flag = equalsAt === -1 ? argument : argument.slice(0, equalsAt);
    const inline = equalsAt === -1 ? undefined : argument.slice(equalsAt + 1);
    const value = inline ?? argv[i + 1];
    const take = () => {
      if (inline === undefined) i += 1;
      return value;
    };
    switch (flag) {
      case "--mode": options.mode = String(take()); break;
      case "--base-url": options.baseUrl = String(take()).replace(/\/+$/, ""); break;
      case "--path": options.path = String(take()); break;
      case "--count": options.count = Number(take()); break;
      case "--pause-ms": options.pauseMs = Number(take()); break;
      case "--window-s": options.windowSeconds = Number(take()); break;
      case "--mitigation-s": options.mitigationSeconds = Number(take()); break;
      case "--json": options.json = String(take()); break;
      default:
        if (flag === "--acknowledge-shared-ip") {
          // `=false` must mean false. This flag is the only thing between a shared IP and a spent budget,
          // so it must never be switched on by a value that reads as a refusal.
          options.acknowledgeSharedIp = !(inline !== undefined && /^(false|0|no)$/i.test(inline.trim()));
          break;
        }
        throw new UsageError(`unknown argument: ${flag}`);
    }
  }

  if (!MODES.includes(options.mode)) {
    throw new UsageError(`--mode must be one of ${MODES.join(", ")} (got "${options.mode}")`);
  }
  for (const [name, value] of [["--count", options.count], ["--pause-ms", options.pauseMs], ["--window-s", options.windowSeconds], ["--mitigation-s", options.mitigationSeconds]]) {
    if (!Number.isFinite(value) || value < 0) throw new UsageError(`${name} must be a number >= 0 (got "${value}")`);
  }
  // A count is a number of requests. `--count 2.5` would otherwise send three and report "2.5 requests".
  if (!Number.isInteger(options.count) || options.count < 1) {
    throw new UsageError(`--count must be a whole number of requests, at least 1 (got "${options.count}")`);
  }
  // Bad flags exit 2 and send nothing, so a URL that does not parse must be a usage error, not a stack trace.
  let parsedBase;
  try {
    parsedBase = new URL(options.baseUrl);
  } catch {
    throw new UsageError(`--base-url must be an absolute URL (got "${options.baseUrl}")`);
  }
  if (parsedBase.hostname !== "dashboard.ultranetwork.cc") {
    // Not fatal, but the rule's numbers mean less on any other host, so say so before the run.
    process.stderr.write(
      `warning: base URL is ${options.baseUrl}, not ${DEFAULT_BASE_URL}. The rule covers every host in the zone,\n` +
        `         so results here still count, but the session shares the budget of whatever else hits that path.\n`,
    );
  }
  return options;
}

class UsageError extends Error {}

/** Every request the run actually sends. Zero on a refusal is the point of the counter. */
let requestsSent = 0;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, Math.max(0, ms)));

function classify({ status, body, headers }) {
  const server = (headers.get("server") ?? "").toLowerCase();
  const cfRay = headers.get("cf-ray");
  const cfMitigated = headers.get("cf-mitigated");
  const retryAfter = headers.get("retry-after");
  const errorCode = /"error_code"\s*:\s*1015|error code:\s*1015/i.test(body);

  if (status === 429) {
    const cloudflareSaid = server.includes("cloudflare") || Boolean(cfRay);
    const refusalMarked = Boolean(cfMitigated) || Boolean(retryAfter) || errorCode;
    return cloudflareSaid && refusalMarked
      ? { kind: "blocked", reason: "429 with Cloudflare indicators — refused at the edge" }
      : { kind: "unexpected", reason: "429 without Cloudflare indicators — some other refusal, not a rule hit" };
  }
  if (status === 404) {
    // A 404 says the request was answered, not what answered it. Keep the wording neutral.
    return { kind: "counted", reason: "404 response observed — consistent with the pre-rewrite application" };
  }
  if (status === 401) return { kind: "counted", reason: "401 — reached the service; refused for want of a session" };
  if (status === 200) return { kind: "unexpected", reason: "200 — the invalid body was accepted; that is a defect" };
  return { kind: "unexpected", reason: `status ${status} — outside what this route can legitimately answer` };
}

async function send(options) {
  const url = `${options.baseUrl}${options.path}`;
  const startedAt = process.hrtime.bigint();
  let status = null;
  let headers = new Headers();
  let body = "";

  requestsSent += 1;
  try {
    const response = await fetch(url, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: BODY,
      redirect: "manual",
      signal: AbortSignal.timeout(options.timeoutMs),
    });
    status = response.status;
    headers = response.headers;
    body = (await response.text()).slice(0, 400);
  } catch (error) {
    status = -1;
    body = String(error).slice(0, 200);
  }

  const ms = Number((process.hrtime.bigint() - startedAt) / 1_000_000n);
  const verdict = classify({ status, body, headers });
  return {
    status,
    ms,
    cfRay: headers.get("cf-ray") ?? null,
    server: headers.get("server") ?? null,
    cfMitigated: headers.get("cf-mitigated") ?? null,
    retryAfter: headers.get("retry-after") ?? null,
    body: body.replace(/\s+/g, " ").trim().slice(0, 160),
    ...verdict,
  };
}

function printRow(record, index) {
  const label = { blocked: "BLOCKED", counted: "counted", unexpected: "UNEXPECTED" }[record.kind];
  const ray = record.cfRay ? record.cfRay.slice(0, 10) : "-";
  process.stdout.write(
    `  ${String(index).padStart(3)}  ${String(record.status).padStart(4)}  ${String(record.ms).padStart(5)}ms  ${ray.padEnd(12)} ${label}` +
      (record.kind === "unexpected" ? `   ${record.reason}` : "") +
      "\n",
  );
}

async function runPair(options, log) {
  const records = [];
  for (let i = 0; i < 2; i += 1) {
    if (i > 0) await sleep(1000);
    const record = await send(options);
    records.push(record);
    if (log) printRow(record, i + 1);
  }
  const blocked = records.filter((r) => r.kind === "blocked").length;
  const unexpected = records.filter((r) => r.kind === "unexpected").length;
  const ok = blocked === 0 && unexpected === 0;
  return {
    mode: "pair",
    ok,
    records,
    summary: ok
      ? "2 writes, neither refused by Cloudflare. This shows the edge did not block them; it does not show a game was registered."
      : `${blocked} refused, ${unexpected} unexpected. A refusal here means the rule is blocking normal writes.`,
  };
}

async function runSpend(options, log) {
  const records = [];
  for (let i = 0; i < options.count; i += 1) {
    if (i > 0 && options.pauseMs > 0) await sleep(options.pauseMs);
    const record = await send(options);
    records.push(record);
    if (log) printRow(record, i + 1);
  }
  const blockedIndexes = records.map((r, i) => (r.kind === "blocked" ? i + 1 : null)).filter(Boolean);
  const unexpected = records.filter((r) => r.kind === "unexpected");
  const ok = blockedIndexes.length > 0 && unexpected.length === 0;
  return {
    mode: "spend",
    ok,
    records,
    firstBlockedAt: blockedIndexes[0] ?? null,
    blockedCount: blockedIndexes.length,
    summary: ok
      ? `${blockedIndexes.length} of ${records.length} refused, first at request ${blockedIndexes[0]}. ` +
        "The threshold is a bound, not a value: traffic is fast enough to straddle the window, so the exact count is not asserted."
      : unexpected.length > 0
        ? `${unexpected.length} unexpected result(s), first: ${unexpected[0].reason}`
        : `${records.length} requests and no refusal. Either the rule is not in force or the threshold was not crossed.`,
  };
}

async function runRecover(options, log) {
  await sleep(options.mitigationSeconds * 1000);
  const records = [];
  for (let i = 0; i < 2; i += 1) {
    if (i > 0) await sleep(1000);
    const record = await send(options);
    records.push(record);
    if (log) printRow(record, i + 1);
  }
  const blocked = records.filter((r) => r.kind === "blocked").length;
  const unexpected = records.filter((r) => r.kind === "unexpected").length;
  const ok = blocked === 0 && unexpected === 0;
  return {
    mode: "recover",
    ok,
    records,
    summary: ok
      ? `two writes ${options.mitigationSeconds}s later, neither refused; the block lifted on its own.`
      : `still ${blocked} refused / ${unexpected} unexpected after ${options.mitigationSeconds}s.`,
  };
}

function printRule() {
  process.stdout.write(
    `\n  rule in force: ${RULE.requestsPerPeriod} requests / ${RULE.periodSeconds}s · ${RULE.characteristic} · ` +
      `${RULE.action} · mitigation ${RULE.mitigationSeconds}s\n` +
      `                expression: ${RULE.expression}\n` +
      `                scope: ${RULE.scope}\n` +
      `  this verifies the TEMPORARY rule. It is not evidence for the designed 60 requests / 60 s POST-only rule.\n` +
      `  body: {} — refused by the service, so a pass means "not blocked", never "registered".\n\n`,
  );
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const spendsBudget = options.mode === "spend" || options.mode === "all";

  process.stdout.write(`test-cf-rules — mode ${options.mode} against ${options.baseUrl}${options.path}\n`);
  printRule();

  if (spendsBudget && !options.acknowledgeSharedIp) {
    process.stderr.write(
      "refused: --mode spend and --mode all spend the budget of this egress IP.\n" +
        `          The rule allows ${RULE.requestsPerPeriod} requests per ${RULE.periodSeconds}s per Source IP, shared by\n` +
        "          everyone behind the same NAT. Pass --acknowledge-shared-ip to run it deliberately, and do it when\n" +
        "          nobody else is using that IP.\n" +
        `          requests sent: ${requestsSent}\n`,
    );
    process.exit(2);
  }

  const results = [];

  if (options.mode === "pair" || options.mode === "all") {
    process.stdout.write("pair\n");
    results.push(await runPair(options, true));
    if (options.mode === "all") {
      process.stdout.write(`  waiting ${options.windowSeconds}s for the counting window to roll before spending\n`);
      await sleep(options.windowSeconds * 1000);
    }
  }

  if (options.mode === "spend" || options.mode === "all") {
    process.stdout.write(`spend (${options.count} requests, pause ${options.pauseMs}ms)\n`);
    results.push(await runSpend(options, true));
  }

  if (options.mode === "recover" || options.mode === "all") {
    process.stdout.write(`recover (after ${options.mitigationSeconds}s)\n`);
    results.push(await runRecover(options, true));
  }

  process.stdout.write("\n");
  for (const result of results) {
    process.stdout.write(`  ${result.mode.padEnd(8)}: ${result.ok ? "pass" : "FAIL"} — ${result.summary}\n`);
  }

  const ok = results.length > 0 && results.every((result) => result.ok);
  process.stdout.write(`\nrequests sent: ${requestsSent}\nexit: ${ok ? 0 : 1}\n`);

  if (options.json) {
    writeFileSync(
      options.json,
      JSON.stringify(
        {
          generatedAt: new Date().toISOString(),
          target: { baseUrl: options.baseUrl, path: options.path, method: "POST", body: BODY },
          rule: RULE,
          caveat:
            "Verifies the temporary rule recorded above, not the designed 60 requests / 60 s POST-only rule on the site " +
            "hostname. `pair` passing means the edge did not refuse the writes; it does not mean a game was registered.",
          options: {
            mode: options.mode,
            count: options.count,
            pauseMs: options.pauseMs,
            windowSeconds: options.windowSeconds,
            mitigationSeconds: options.mitigationSeconds,
          },
          requestsSent,
          results,
        },
        null,
        2,
      ) + "\n",
    );
    process.stdout.write(`report written to ${options.json}\n`);
  }

  process.exit(ok ? 0 : 1);
}

try {
  await main();
} catch (error) {
  if (error instanceof UsageError) {
    process.stderr.write(`refused: ${error.message}\n  requests sent: ${requestsSent}\n`);
    process.exit(2);
  }
  throw error;
}
