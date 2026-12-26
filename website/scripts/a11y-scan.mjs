#!/usr/bin/env node
/**
 * Repeatable full-rule accessibility scan.
 *
 * Runs axe-core with its complete default rule set against every route, and —
 * unlike a plain page scan — also descends into embedded frames. The whitepaper
 * reader at /docs/whitepaper renders the generated guide inside an iframe, and
 * axe on the parent document cannot see inside it.
 *
 * Usage:
 *   npm run a11y                       # scans http://localhost:3000 at two widths
 *   npm run a11y -- --base-url https://dashboard.ultranetwork.cc
 *   npm run a11y -- --routes /,/docs   # subset
 *   npm run a11y -- --json a11y.json   # machine-readable report
 *   npm run a11y -- --game-id <32 hex> # scan this Games detail page and its play page
 *   npm run a11y -- --width 1024       # one viewport instead of the default pair
 *   npm run a11y -- --api-base-url https://api.example.com
 *
 * `/games/:gameId` and `/games/:gameId/play` are placeholders, not routes:
 * before scanning, the runner reads the public catalog and substitutes the id
 * of a real published game, so the pages scanned are ones a player can actually
 * open. When that read fails, or the catalog is empty, it says why and scans the
 * route's not-found state instead — a skip that is reported, never a pass that
 * pretends.
 *
 * Two viewports are scanned by default (1440 and 390) because a table, a rail
 * and a board rearrange rather than shrink, and a layout that passes at desktop
 * width can overflow a phone. `--width` narrows the run to one.
 *
 * `GAMES_A11Y_SESSION_TOKEN` (or `--session-token`) is accepted for runs that
 * want a signed-in state. The play route does not need it: its board is public
 * and the wallet is only asked for when a result is reported, which is a state a
 * scanner cannot reach without the key that signs in. The value is never printed,
 * never written into the report and never placed in a URL.
 *
 * The browser binary is resolved from A11Y_CHROME_PATH, then the usual system
 * locations, then Playwright's own cache. No browser is downloaded by install.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import process from "node:process";
import { chromium } from "playwright-core";
import { resolveChrome } from "./browser.mjs";
import { ROUTES } from "./routes.mjs";

const require = createRequire(import.meta.url);
const AXE_SOURCE = readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");

const GAME_DETAIL_PLACEHOLDER = "/games/:gameId";
const GAME_PLAY_PLACEHOLDER = "/games/:gameId/play";
const GAME_ID_PATTERN = /^[0-9a-f]{32}$/;
/** A syntactically valid id that is not a game: scanning this shows the detail route's not-found state. */
const ABSENT_GAME_ID = "0".repeat(32);
/** The origin the deployed site was built against, unless the caller says otherwise. */
const DEFAULT_API_BASE_URL = process.env.NEXT_PUBLIC_API_BASE_URL ?? "https://api.ultranetwork.cc";
/** The widths a route is scanned at: desktop and a phone. A layout that passes one can fail the other. */
const DEFAULT_WIDTHS = [1440, 390];

function parseArgs(argv) {
  const options = {
    baseUrl: "http://localhost:3000",
    // The two game routes are added here rather than in routes.mjs, because only this runner can resolve a
    // game id; the hydration and screen-reader checks walk that list literally.
    routes: [...ROUTES, GAME_DETAIL_PLACEHOLDER, GAME_PLAY_PLACEHOLDER],
    routesGiven: false,
    json: null,
    widths: DEFAULT_WIDTHS,
    gameId: process.env.GAMES_A11Y_GAME_ID ?? null,
    apiBaseUrl: DEFAULT_API_BASE_URL.replace(/\/$/, ""),
    // Accepted for signed-in runs; not required by the play route and never logged. See the header.
    sessionToken: process.env.GAMES_A11Y_SESSION_TOKEN ?? null,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const [flag, inline] = argv[i].split("=");
    const value = inline ?? argv[i + 1];
    if (flag === "--base-url") { options.baseUrl = value.replace(/\/$/, ""); if (inline === undefined) i += 1; }
    else if (flag === "--routes") { options.routes = value.split(",").map((r) => r.trim()).filter(Boolean); options.routesGiven = true; if (inline === undefined) i += 1; }
    else if (flag === "--json") { options.json = value; if (inline === undefined) i += 1; }
    else if (flag === "--width") { options.widths = [Number(value)]; if (inline === undefined) i += 1; }
    else if (flag === "--game-id") { options.gameId = value.trim(); if (inline === undefined) i += 1; }
    else if (flag === "--api-base-url") { options.apiBaseUrl = value.replace(/\/$/, ""); if (inline === undefined) i += 1; }
    else if (flag === "--session-token") { options.sessionToken = value; if (inline === undefined) i += 1; }
  }
  return options;
}

/**
 * The id of a game a player can open: the one the caller gave, else the first published game in the real
 * catalog. Returns the id and why it was chosen, so the log never implies a populated page was scanned when
 * it was not.
 */
async function resolveGameId(options) {
  if (options.gameId) {
    if (!GAME_ID_PATTERN.test(options.gameId)) {
      return { gameId: null, reason: `--game-id "${options.gameId}" is not 32 lowercase hex characters` };
    }
    return { gameId: options.gameId, reason: "game id given by --game-id" };
  }

  const catalogUrl = `${options.apiBaseUrl}/api/games/explore`;
  try {
    const response = await fetch(catalogUrl, {
      headers: { Accept: "application/json" },
      signal: AbortSignal.timeout(10_000),
    });
    if (!response.ok) return { gameId: null, reason: `GET ${catalogUrl} returned HTTP ${response.status}` };
    const payload = await response.json();
    const rows = Array.isArray(payload?.games) ? payload.games : [];
    const gameId = rows.map((row) => row?.game_id).find((value) => typeof value === "string" && GAME_ID_PATTERN.test(value));
    if (!gameId) return { gameId: null, reason: `the catalog at ${catalogUrl} lists no published game` };
    return { gameId, reason: `first published game in the catalog at ${catalogUrl}` };
  } catch (error) {
    return { gameId: null, reason: `the catalog at ${catalogUrl} could not be read (${String(error).slice(0, 120)})` };
  }
}

/**
 * Turn both placeholders into routes for the same game. A game that could not be resolved gives the detail
 * route's not-found state and the play route's not-found state, each reported as a fallback.
 */
function resolveGameRoutes(resolved) {
  if (resolved.gameId === null) {
    return [
      {
        route: `/games/${ABSENT_GAME_ID}`,
        populated: false,
        note: `${resolved.reason}; scanned the detail route's not-found state instead`,
      },
      {
        route: `/games/${ABSENT_GAME_ID}/play`,
        populated: false,
        note: `${resolved.reason}; scanned the play route's not-found state instead`,
      },
    ];
  }
  return [
    { route: `/games/${resolved.gameId}`, populated: true, note: resolved.reason },
    { route: `/games/${resolved.gameId}/play`, populated: true, note: resolved.reason },
  ];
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

const options = parseArgs(process.argv.slice(2));
// An explicit --game-id means those pages are to be scanned, even when --routes named a subset.
for (const placeholder of [GAME_DETAIL_PLACEHOLDER, GAME_PLAY_PLACEHOLDER]) {
  if (options.gameId && !options.routes.includes(placeholder)) options.routes = [...options.routes, placeholder];
}
const browser = await chromium.launch({ executablePath: resolveChrome(), args: ["--no-sandbox"] });
const context = await browser.newContext({ viewport: { width: options.widths[0], height: 900 }, reducedMotion: "reduce" });
const report = [];
let failureCount = 0;

// Resolve the placeholders before the browser opens, so a catalog that cannot be read is reported once, up
// front, rather than as a mystery failure halfway through the run.
const targets = [];
for (const entry of options.routes) {
  if (entry === GAME_DETAIL_PLACEHOLDER || entry === GAME_PLAY_PLACEHOLDER) {
    const resolved = await resolveGameId(options);
    const [detail, play] = resolveGameRoutes(resolved);
    const chosen = entry === GAME_DETAIL_PLACEHOLDER ? detail : play;
    console.log(`note ${entry} -> ${chosen.route}  (${chosen.note})`);
    targets.push(chosen);
  } else {
    targets.push({ route: entry, populated: true, note: null });
  }
}

for (const target of targets) {
  for (const width of options.widths) {
    const route = target.route;
    const page = await context.newPage();
    await page.setViewportSize({ width, height: 900 });
    const scanned = [];
    try {
      const response = await page.goto(options.baseUrl + route, { waitUntil: "domcontentloaded", timeout: 45000 });
      await page.waitForTimeout(2200);

      scanned.push(await scanDocument(page, "document"));
      for (const frame of page.frames()) {
        if (frame === page.mainFrame()) continue;
        // Give embedded documents (the reader's generated HTML) their own settle.
        await frame.waitForTimeout(600).catch(() => {});
        scanned.push(await scanDocument(frame, frame.url() || "frame"));
      }

      const violations = scanned.flatMap((s) => s.violations.map((v) => ({ ...v, frame: s.frame })));
      const incomplete = scanned.reduce((total, s) => total + s.incomplete.reduce((n, i) => n + i.nodeCount, 0), 0);
      failureCount += violations.length;
      report.push({
        route,
        width,
        status: response ? response.status() : null,
        frames: scanned.length,
        violations,
        incompleteContrast: incomplete,
        populated: target.populated,
        note: target.note,
      });
      const marker = violations.length === 0 ? "ok  " : "FAIL";
      const state = target.populated ? "" : "  [not-found state]";
      console.log(`${marker} ${route} @${width}  frames=${scanned.length} incomplete=${incomplete} violations=${violations.length}${state}`);
      for (const v of violations) console.log(`       ${v.id} ×${v.nodeCount} — ${v.nodes[0]?.target ?? ""}`);
    } catch (error) {
      failureCount += 1;
      report.push({ route, width, error: String(error).slice(0, 300) });
      console.log(`ERR  ${route} @${width}  ${String(error).slice(0, 160)}`);
    } finally {
      await page.close();
    }
  }
}

await browser.close();

if (options.json) {
  writeFileSync(options.json, JSON.stringify({ baseUrl: options.baseUrl, widths: options.widths, report }, null, 2));
  console.log(`report written to ${options.json}`);
}

const unpopulated = report.filter((entry) => entry.populated === false).length;
const skipped = unpopulated === 0 ? "" : `\n${unpopulated} route scan(s) ran in a fallback state, because the real catalog entry was unavailable — see the notes above.`;
console.log(
  failureCount === 0
    ? `\n${report.length} route scans, 0 violations.${skipped}`
    : `\n${failureCount} violation group(s) across ${report.length} route scans.${skipped}`,
);
process.exit(failureCount === 0 ? 0 : 1);
