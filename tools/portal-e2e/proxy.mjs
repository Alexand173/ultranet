#!/usr/bin/env node
/**
 * The same-origin front the developer portal is deployed behind.
 *
 * In production one origin serves the site and `/api/games/*`: the reverse proxy routes `/api/games/*` to the
 * games service and everything else to the website. That shape is not cosmetic — the games service has no CORS
 * layer for its POST routes (owner actions, the wallet session), because no browser is ever supposed to reach it
 * cross-origin. A rehearsal that opened the site on one port and the API on another would be testing a
 * deployment nobody ships, and would fail on a preflight that production never sends.
 *
 * So this listens on one port and does exactly what the production proxy does:
 *
 *   /api/games/*  -> the games service
 *   /api/*        -> the node (the catch-all a production edge falls through to)
 *   everything/   -> the website
 *
 *   node tools/portal-e2e/proxy.mjs --port 4000 --website 127.0.0.1:3100 \
 *        --games 127.0.0.1:8095 --node 127.0.0.1:18081
 */
import { createServer, request as httpRequest } from "node:http";

function flag(name, fallback) {
  const index = process.argv.indexOf(name);
  return index === -1 ? fallback : process.argv[index + 1];
}

function parseTarget(text) {
  const [host, port] = text.split(":");
  return { host, port: Number(port) };
}

const port = Number(flag("--port", "4000"));
const website = parseTarget(flag("--website", "127.0.0.1:3100"));
const games = parseTarget(flag("--games", "127.0.0.1:8095"));
const node = parseTarget(flag("--node", "127.0.0.1:18081"));

const server = createServer((incoming, response) => {
  const path = incoming.url ?? "/";
  // `/api/games` must win over the `/api` catch-all, exactly as the production edge orders these.
  const target = path.startsWith("/api/games") ? games : path.startsWith("/api/") ? node : website;
  const headers = { ...incoming.headers, host: `${target.host}:${target.port}` };

  const targetName = target === games ? "the games service" : target === node ? "the node" : "the website";

  const upstream = httpRequest(
    { host: target.host, port: target.port, method: incoming.method, path, headers },
    (reply) => {
      response.writeHead(reply.statusCode ?? 502, reply.headers);
      reply.pipe(response);
    },
  );

  upstream.on("error", (error) => {
    // A downstream that is not up yet is reported as such, never hidden behind an empty 200.
    response.writeHead(502, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(
      JSON.stringify({
        success: false,
        code: "upstream_unreachable",
        message: `${targetName} did not answer: ${error.message}`,
      }),
    );
  });

  incoming.pipe(upstream);
});

server.listen(port, "127.0.0.1", () => {
  console.log(
    JSON.stringify({
      listening: `http://127.0.0.1:${port}`,
      website: `${website.host}:${website.port}`,
      games: `${games.host}:${games.port}`,
      node: `${node.host}:${node.port}`,
    }),
  );
});
