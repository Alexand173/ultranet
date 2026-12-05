/**
 * The routes the quality scripts walk.
 *
 * Kept in one place so the accessibility scan and the hydration check cannot
 * silently cover different surfaces — a route added to one but not the other
 * would be a blind spot that looks like a pass.
 *
 * The list holds concrete paths only. A dynamic route cannot be walked by a
 * script that has no way to resolve it, so `/learn/[slug]` is spelled out as the
 * five articles that actually build, and the Games detail route is added by the
 * accessibility scan itself, from the real catalog.
 */
export const ROUTES = [
  "/",
  "/docs",
  "/docs/whitepaper",
  "/docs/layer-0-foundation",
  "/docs/unified-scalability",
  "/docs/trusted-execution",
  "/docs/real-time-finality",
  "/docs/autonomous-intelligence",
  "/login",
  "/operator",
  "/appchains",
  "/validator",
  "/download",
  "/legislation",
  "/transact",
  "/ultraverse",
  "/learn",
  "/learn/what-is-ultranet",
  "/learn/how-it-works",
  "/learn/network",
  "/learn/use-cases",
  "/learn/validators",
  "/send-ultra",
  "/games",
  "/games/developers",
];

/**
 * A path that exists in no build: it is the only way to reach the app's 404 page, and that page is
 * as much a route as any other — it is where every broken link and every mistyped address lands.
 */
export const NOT_FOUND_ROUTE = "/this-route-does-not-exist";

/**
 * The status each route must answer with.
 *
 * Declared rather than assumed. A scan that accepts any status cannot tell a page that works from a
 * page that fails, so a route missing from this map is a configuration error, not a silent pass. Add
 * an entry whenever a route is added; use an array for a route that may legitimately answer more
 * than one way, and say why in a comment next to it.
 */
export const EXPECTED_STATUS = Object.freeze({
  ...Object.fromEntries(ROUTES.map((route) => [route, 200])),
  [NOT_FOUND_ROUTE]: 404,
});
