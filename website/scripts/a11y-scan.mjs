#!/usr/bin/env node
/**
 * Repeatable full-rule accessibility scan.
 *
 * Runs axe-core with its complete default rule set against every route, and —
 * unlike a plain page scan — also descends into embedded frames. The whitepaper
 * reader at /docs/whitepaper renders the generated guide inside an iframe, and
 * axe on the parent document cannot see inside it.
 *
 * Three things this gate refuses to treat as a pass:
 *   1. a status the route did not declare — a 500 that renders an accessible error page is still a
 *      broken route, so every route declares its status in `routes.mjs`;
 *   2. a page that never finished loading — the scan waits for the network to settle and for the
 *      client-fetch placeholder copy to disappear, and fails if it is still there;
 *   3. a route the caller named that has no declared status — that is a configuration error.
 *
 * Every route is scanned at both a desktop and a mobile width, because a layout that passes at
 * 1440px says nothing about the one a phone renders.
 *
 * Usage:
 *   npm run a11y                       # scans http://localhost:3000, both viewports
 *   npm run a11y -- --base-url https://dashboard.ultranetwork.cc
 *   npm run a11y -- --routes /,/docs   # subset
 *   npm run a11y -- --width 390        # one custom width instead of the two defaults
 *   npm run a11y -- --json a11y.json   # machine-readable report
 *   npm run a11y -- --game-id <32 hex> # scan this Games detail page
 *   npm run a11y -- --api-base-url https://api.example.com
 *
 * `/games/:gameId` is a placeholder, not a route: before scanning, the runner
 * reads the public catalog and substitutes the id of a real published game, so
 * the detail page scanned is one a player can actually open. When that read
 * fails, or the catalog is empty, it says why and scans the route's not-found
 * state instead — a skip that is reported, never a pass that pretends. The
 * expected status follows: 200 for a real game, 404 for the not-found state.
 *
 * The browser binary is resolved from A11Y_CHROME_PATH, then the usual system
 * locations, then Playwright's own cache. No browser is downloaded by install.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import process from "node:process";
import { chromium } from "playwright-core";
import { resolveChrome } from "./browser.mjs";
import { EXPECTED_STATUS, NOT_FOUND_ROUTE, ROUTES } from "./routes.mjs";

const require = createRequire(import.meta.url);
const AXE_SOURCE = readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");

const GAME_DETAIL_PLACEHOLDER = "/games/:gameId";
const GAME_ID_PATTERN = /^[0-9a-f]{32}$/;
/** A syntactically valid id that is not a game: scanning this shows the detail route's not-found state. */
const ABSENT_GAME_ID = "0".repeat(32);
/** The origin the deployed site was built against, unless the caller says otherwise. */
const DEFAULT_API_BASE_URL = process.env.NEXT_PUBLIC_API_BASE_URL ?? "https://api.ultranetwork.cc";

/** A desktop and a phone width. Both are scanned; `--width` replaces the pair with one custom width. */
const VIEWPORTS = [
  { label: "desktop", width: 1440, height: 900 },
  { label: "mobile", width: 390, height: 844 },
];

/**
 * Copy that is on the page only while a client fetch is still in flight.
 *
 * Both strings are the real placeholders from the components — the catalog's status line
 * (`GamesCatalog.tsx`) and the portal's Suspense fallback (`app/games/developers/page.tsx`). A scan
 * that runs while either is still on the page has measured a skeleton, so it fails rather than
 * reporting the skeleton as accessible.
 */
const LOADING_COPY = ["reading catalog", "Loading the twelve steps."];

/** Everything asynchronous gets this long. Comfortably above the 45s navigation budget's siblings. */
const SETTLE_TIMEOUT_MS = 20000;
/**
 * How long the network is given to fall quiet before the scan stops insisting on it.
 *
 * Several pages poll on a timer — the landing command centre and pending approvals every 10s, the
 * autonomous-intelligence page every 30s, the catalog on its own refresh — so a strict `networkidle`
 * wait is a race against the next poll and would fail for reasons that have nothing to do with
 * accessibility. It stays a best-effort boundary; the hard requirements are below.
 */
const IDLE_TIMEOUT_MS = 8000;
/** Two consecutive content samples this far apart, with the same length, count as settled. */
const STABLE_SAMPLE_MS = 350;

function parseArgs(argv) {
  const options = {
    baseUrl: "http://localhost:3000",
    // The detail route is added here rather than in routes.mjs, because only this runner can resolve a
    // game id; the hydration and screen-reader checks walk that list literally.
    routes: [...ROUTES, NOT_FOUND_ROUTE, GAME_DETAIL_PLACEHOLDER],
    routesGiven: false,
    json: null,
    width: null,
    gameId: process.env.GAMES_A11Y_GAME_ID ?? null,
    apiBaseUrl: DEFAULT_API_BASE_URL.replace(/\/$/, ""),
  };
  for (let i = 0; i < argv.length; i += 1) {
    const [flag, inline] = argv[i].split("=");
    const value = inline ?? argv[i + 1];
    if (flag === "--base-url") { options.baseUrl = value.replace(/\/$/, ""); if (inline === undefined) i += 1; }
    else if (flag === "--routes") { options.routes = value.split(",").map((r) => r.trim()).filter(Boolean); options.routesGiven = true; if (inline === undefined) i += 1; }
    else if (flag === "--json") { options.json = value; if (inline === undefined) i += 1; }
    else if (flag === "--width") { options.width = Number(value); if (inline === undefined) i += 1; }
    else if (flag === "--game-id") { options.gameId = value.trim(); if (inline === undefined) i += 1; }
    else if (flag === "--api-base-url") { options.apiBaseUrl = value.replace(/\/$/, ""); if (inline === undefined) i += 1; }
  }
  return options;
}

/**
 * Pick the Games detail route to scan: the id the caller gave, else the first published game in the real
 * catalog. Returns the route plus why it was chosen, so the log never implies a populated page was
 * scanned when it was not.
 */
async function resolveDetailRoute(options) {
  const notFound = (reason) => ({
    route: `/games/${ABSENT_GAME_ID}`,
    populated: false,
    note: `${reason}; scanned the detail route's not-found state instead`,
  });

  if (options.gameId) {
    if (!GAME_ID_PATTERN.test(options.gameId)) {
      return notFound(`--game-id "${options.gameId}" is not 32 lowercase hex characters`);
    }
    return { route: `/games/${options.gameId}`, populated: true, note: "game id given by --game-id" };
  }

  const catalogUrl = `${options.apiBaseUrl}/api/games/explore`;
  try {
    const response = await fetch(catalogUrl, {
      headers: { Accept: "application/json" },
      signal: AbortSignal.timeout(10_000),
    });
    if (!response.ok) return notFound(`GET ${catalogUrl} returned HTTP ${response.status}`);
    const payload = await response.json();
    const rows = Array.isArray(payload?.games) ? payload.games : [];
    const gameId = rows.map((row) => row?.game_id).find((value) => typeof value === "string" && GAME_ID_PATTERN.test(value));
    if (!gameId) return notFound(`the catalog at ${catalogUrl} lists no published game`);
    return { route: `/games/${gameId}`, populated: true, note: `first published game in the catalog at ${catalogUrl}` };
  } catch (error) {
    return notFound(`the catalog at ${catalogUrl} could not be read (${String(error).slice(0, 120)})`);
  }
}

const AUDIT = async () => {
  const result = await window.axe.run(document, { resultTypes: ["violations", "incomplete"] });
  return {
    violations: result.violations.map((v) => ({
      id: v.id,
      impact: v.impact,
      help: v.help,
      nodes: v.nodes.slice(0, 5).map((n) => ({ target: n.target.join(" "), summary: (n.failureSummary ?? "").slice(0, 220) })),
      nodeCount: v.nodes.length,
    })),
    incomplete: result.incomplete.map((v) => ({ id: v.id, nodeCount: v.nodes.length })),
  };
};

async function scanDocument(frameLike, label) {
  await frameLike.addScriptTag({ content: AXE_SOURCE });
  const { violations, incomplete } = await frameLike.evaluate(AUDIT);
  return { frame: label, violations, incomplete };
}

/**
 * Wait until the page is worth measuring: the document and its network traffic are done, and none of
 * the client-fetch placeholders is still on the page. Throws when that never happens — a caller that
 * catches the throw must fail the route, not scan it anyway.
 */
async function waitForSettled(page) {
  await page.waitForLoadState("load", { timeout: SETTLE_TIMEOUT_MS });
  // Best effort: a page that polls on a timer is never idle for long, and that is not a defect.
  await page.waitForLoadState("networkidle", { timeout: IDLE_TIMEOUT_MS }).catch(() => {});

  const deadline = Date.now() + SETTLE_TIMEOUT_MS;
  let previousLength = null;
  let last = null;

  while (Date.now() < deadline) {
    last = await page.evaluate(
      (copy) => {
        const text = document.body?.innerText ?? "";
        return {
          ready: document.readyState === "complete",
          length: text.trim().length,
          stillShowing: copy.filter((phrase) => text.includes(phrase)),
          ariaBusy: document.querySelectorAll('[aria-busy="true"]').length,
        };
      },
      LOADING_COPY,
    );

    const usable = last.ready && last.length > 0 && last.stillShowing.length === 0;
    if (usable && previousLength !== null && last.length === previousLength) return last;
    previousLength = last.length;
    await page.waitForTimeout(STABLE_SAMPLE_MS);
  }

  const reason = !last
    ? "the page could not be read"
    : last.stillShowing.length > 0
      ? `still showing client-fetch placeholder copy: ${last.stillShowing.map((c) => JSON.stringify(c)).join(", ")}`
      : !last.ready
        ? "the document never reached readyState complete"
        : last.length === 0
          ? "the document rendered no text"
          : "the content never stopped changing";
  throw new Error(`not settled after ${SETTLE_TIMEOUT_MS}ms — ${reason}`);
}

/** The statuses a route declared, or null when the caller named a route that declared none. */
function expectedStatusesFor(route) {
  const declared = EXPECTED_STATUS[route];
  if (declared === undefined) return null;
  return Array.isArray(declared) ? declared : [declared];
}

const options = parseArgs(process.argv.slice(2));
// An explicit --game-id means that page is to be scanned, even when --routes named a subset.
if (options.gameId && !options.routes.includes(GAME_DETAIL_PLACEHOLDER)) {
  options.routes = [...options.routes, GAME_DETAIL_PLACEHOLDER];
}
const viewports = options.width
  ? [{ label: `width-${options.width}`, width: options.width, height: 900 }]
  : VIEWPORTS;

// Resolve every target before the browser opens, so a catalog that cannot be read, or a route with no
// declared status, is reported once and up front rather than as a mystery failure halfway through.
const targets = [];
for (const entry of options.routes) {
  if (entry === GAME_DETAIL_PLACEHOLDER) {
    const resolved = await resolveDetailRoute(options);
    console.log(`note ${entry} -> ${resolved.route}  (${resolved.note})`);
    targets.push({
      route: resolved.route,
      populated: resolved.populated,
      note: resolved.note,
      expected: resolved.populated ? [200] : [404],
    });
    continue;
  }
  const expected = expectedStatusesFor(entry);
  if (!expected) {
    console.error(
      `configuration error: ${entry} has no declared status in scripts/routes.mjs EXPECTED_STATUS.\n` +
        "Every scanned route must say which status it is expected to answer with; add an entry for it.",
    );
    process.exit(2);
  }
  targets.push({ route: entry, populated: true, note: null, expected });
}

const browser = await chromium.launch({ executablePath: resolveChrome(), args: ["--no-sandbox"] });
const report = [];
let failureCount = 0;

for (const viewport of viewports) {
  const context = await browser.newContext({
    viewport: { width: viewport.width, height: viewport.height },
    reducedMotion: "reduce",
  });

  for (const target of targets) {
    const route = target.route;
    const page = await context.newPage();
    const scanned = [];
    try {
      const response = await page.goto(options.baseUrl + route, { waitUntil: "domcontentloaded", timeout: 45000 });
      const status = response ? response.status() : null;

      let settled = true;
      let settleError = null;
      try {
        await waitForSettled(page);
      } catch (error) {
        settled = false;
        settleError = String(error).split("\n")[0].slice(0, 200);
      }

      // A status the route did not declare is a failure whichever way it went: a 200 where a 404 was
      // expected means the not-found page is not reachable, and a 5xx means the page is broken.
      const statusOk = target.expected.includes(status);

      if (settled) {
        scanned.push(await scanDocument(page, "document"));
        for (const frame of page.frames()) {
          if (frame === page.mainFrame()) continue;
          // Embedded documents (the reader's generated HTML) finish loading on their own schedule.
          await frame.waitForLoadState("load", { timeout: SETTLE_TIMEOUT_MS }).catch(() => {});
          scanned.push(await scanDocument(frame, frame.url() || "frame"));
        }
      }

      const violations = scanned.flatMap((s) => s.violations.map((v) => ({ ...v, frame: s.frame })));
      const incomplete = scanned.reduce((total, s) => total + s.incomplete.reduce((n, i) => n + i.nodeCount, 0), 0);

      if (!settled) failureCount += 1;
      if (!statusOk) failureCount += 1;
      failureCount += violations.length;

      report.push({
        viewport: viewport.label,
        route,
        status,
        expectedStatus: target.expected,
        statusOk,
        settled,
        settleError,
        frames: scanned.length,
        violations,
        incompleteContrast: incomplete,
        populated: target.populated,
        note: target.note,
      });

      const problems = [];
      if (!statusOk) problems.push(`status ${status}, expected ${target.expected.join(" or ")}`);
      if (!settled) problems.push(`never settled (${settleError})`);
      const marker = violations.length === 0 && problems.length === 0 ? "ok  " : "FAIL";
      const state = target.populated ? "" : "  [not-found state]";
      console.log(
        `${marker} [${viewport.label}] ${route}  status=${status} frames=${scanned.length} ` +
          `incomplete=${incomplete} violations=${violations.length}${state}`,
      );
      for (const problem of problems) console.log(`       ${problem}`);
      for (const v of violations) console.log(`       ${v.id} ×${v.nodeCount} — ${v.nodes[0]?.target ?? ""}`);
    } catch (error) {
      failureCount += 1;
      report.push({ viewport: viewport.label, route, error: String(error).slice(0, 300) });
      console.log(`ERR  [${viewport.label}] ${route}  ${String(error).slice(0, 160)}`);
    } finally {
      await page.close();
    }
  }

  await context.close();
}

await browser.close();

if (options.json) {
  writeFileSync(
    options.json,
    JSON.stringify({ baseUrl: options.baseUrl, viewports, targets: targets.map((t) => ({ route: t.route, expected: t.expected })), report }, null, 2),
  );
  console.log(`report written to ${options.json}`);
}

const unpopulated = report.filter((entry) => entry.populated === false).length;
const skipped = unpopulated === 0 ? "" : `\n${unpopulated} scan(s) ran in a fallback state, because the real catalog entry was unavailable — see the notes above.`;
const scans = report.length;
console.log(
  failureCount === 0
    ? `\n${scans} scan(s) across ${targets.length} routes × ${viewports.length} viewport(s), 0 violations.${skipped}`
    : `\n${failureCount} failure(s) across ${scans} scan(s) of ${targets.length} routes × ${viewports.length} viewport(s).${skipped}`,
);
process.exit(failureCount === 0 ? 0 : 1);
