# Owner-hosted game contract — authentication, probing and availability

This is the wire contract for the one thing the marketplace can do to a game it does not host: **ask that
game whether it is up, and accept a signed answer**. It is implemented in `src/games/hosting.rs` (the probe
and the key), `src/games/api.rs` (the report route) and `src/games/service.rs` (the pass, the recording, the
worker). `docs/GAMES_MARKETPLACE.md` covers the catalog itself.

Everything here reuses the HMAC peer scheme already in `src/games/peer.rs` — the same canonical string, the
same four headers, the same 60-second window and the same nonce cache the Games Reward Service uses to
anchor through the Records Service. No second authentication system was introduced.

## 1. The per-game key

```text
key(game) = HMAC-SHA3-256(master, "UltraNet/game-probe/v1\n" || game_id)
```

- `master` is one operator credential, `GAMES_PROBE_KEY_CREDENTIAL` (default `games-probe-master.key`, read
  through systemd's `$CREDENTIALS_DIRECTORY`), at least 32 bytes, raw bytes not hex. The shipped unit loads
  it as one of its four credentials, so a standard install signs its probes.
- The key is **derived, never stored**. There is no column holding it, so a backup of the games database
  contains no shared secret, and there is nothing to rotate per game.
- The key is **per game**: one game's key cannot sign for another, and the peer id in the request is the
  game id itself, compared in constant time.
- An owner obtains its key with `ultranet-game-dev probe-key --master <file> --id <game id>`. It is printed
  to stdout and nowhere else; the service never logs it, never returns it and never puts it in an error
  message.

Without a master key the platform still probes, but unsigned, and the report route does not exist — because
neither side could prove itself. That state is logged at startup, not silent.

## 2. The probe (platform → game)

```http
POST {the registered endpoint, including its path}
X-Peer-Id: ultranet-games
X-Peer-Timestamp: 1764000000
X-Peer-Nonce: <32 hex characters, fresh per attempt>
X-Peer-Signature: <lowercase hex>
Content-Type: application/json

{"game_id":"0123456789abcdef0123456789abcdef"}
```

The signature covers, in this exact order (`peer::canonical`):

```text
"ultranet-games\nPOST\n<path>\n<timestamp>\n<nonce>\n" || hex(SHA3-256(body))
```

A server that implements this verifies it with `PeerVerifier::new(key, "ultranet-games")` and the same 60-second
window. A server that ignores the headers still answers the request; signing is additive, so an owner can
deploy verification after registration without a flag day.

### What the game must answer

```json
{"available": true}
```

`{"available": false}` is a truthful "I am down" and is recorded as `unavailable` with detail
`reported_unavailable`. Anything else is not this contract:

| Answer | Recorded as | Detail |
|---|---|---|
| any `2xx` with `{"available": true}` | `healthy` | — |
| any `2xx` with `{"available": false}` | `unavailable` | `reported_unavailable` |
| any `2xx` with any other body (HTML, `{"ok":true}`, extra fields) | `invalid_response` | `unacknowledged` |
| `3xx` | `invalid_response` | `redirect_<code>` |
| `4xx` / `5xx` | `unavailable` | `status_<code>` |
| body larger than 8 KiB | `invalid_response` | `body_too_large` |
| no answer within the request timeout | `timeout` | `timeout` |
| name does not resolve | `unavailable` | `dns` |
| the resolver does not answer within `connect_timeout` | `timeout` | `dns_timeout` |
| TLS handshake fails | `unavailable` | `tls` |
| connection refused / other connect failure | `unavailable` | `connection_refused` / `connect_failed` |
| resolves to a prohibited address | `unavailable` | `private_address` |
| endpoint is not https (or not http in a local test) | `invalid_response` | `scheme` |

### What the probe will not do

- **No redirects.** `Policy::none()`: a `3xx` is the answer, and the target is never contacted. A redirect
  is how a public endpoint becomes a request to somewhere the guard refused.
- **No proxy.** `.no_proxy()`: an environment proxy would make the connection instead of the platform, and
  then the address vetted is not the address reached. This was found by tests: without it every probe in
  this workstation's environment went through the configured proxy and timed out.
- **No private destinations.** The host is resolved first (never left to the client), and if **any** answer
  is loopback, private, link-local (which includes `169.254.169.254`), carrier-grade NAT, benchmarking,
  documentation, multicast, reserved, unspecified, IETF protocol assignments (`192.0.0.0/24`), the
  6to4 relay anycast (`192.88.99.0/24`), IPv6 unique-local, IPv6 link-local, NAT64, 6to4 (`2002::/16`),
  Teredo (`2001::/32`), discard-only (`100::/64`), or an IPv4-mapped or IPv4-compatible form (`::/96`) of
  any of those, nothing is contacted at all. The list is written out rather than reduced to "not a public
  address", because the ranges that carry an IPv4 destination inside them are the ones that matter.
- **No second DNS answer.** The client is pinned to the vetted address with `ClientBuilder::resolve`, so a
  resolver that changes its mind between the check and the connection cannot move it.
- **No unbounded wait.** `connect_timeout` also bounds name resolution, so a resolver that never answers
  is a `timeout` and not a stall; a whole-request `timeout` covers the body; at most `max_attempts`
  attempts; and the body read is bounded.

## 3. The report (game → platform)

```http
POST /internal/v1/game/{game_id}/availability
<the same four X-Peer-* headers, signed with the game's own key, peer id = game_id>

{"state":"available"}
```

`state` is `available` or `unavailable` and nothing else: a game may say it is up or down, and may not
assert a verdict only the platform can make (`timeout` is refused as invalid). The body is capped at 1024
bytes, and the signature is checked **before** a byte of it is parsed — the body is read raw because it is
part of the signed string.

| Outcome | Answer |
|---|---|
| valid, fresh, unused nonce | `200` `{"game_id", "endpoint_status", "endpoint_checked_at", "endpoint_source":"announcement"}` |
| missing / wrong / stale / replayed / other game's key | `401` `peer_unauthenticated` |
| unknown game, or a game that is not `owner_hosted` | `404` `not_found` — the same answer in both cases |
| no master key provisioned | `404` `not_found` |
| signed but malformed, unknown field, or `state` not in the set | `400` `invalid_request` |
| body over 1024 bytes | `400` `invalid_request` |

**Reachability.** The route lives on the Games Reward Service, which binds `127.0.0.1:8095` by default, and
the reverse proxy routes only `/api/games/*` to it. So today the route is reachable **only from the host**
— it is not exposed publicly, and this change does not change the proxy. An owner-hosted game on the public
internet therefore relies on the platform's probe (§2), which needs no inbound route; a public relay for
§3 is a production-configuration decision, not a code one.

## 4. What is recorded, and who wins

Four columns on `platform_games` (schema step 10, additive):

| Column | Meaning |
|---|---|
| `endpoint_status` | `unknown` / `healthy` / `unavailable` / `timeout` / `invalid_response` |
| `endpoint_checked_at` | when that was observed |
| `endpoint_source` | `probe` or `announcement` |
| `endpoint_detail` | the reason code above, for a non-healthy status (owner view only) |

**The last observation wins, and it says who made it.** A probe (every `GAMES_PROBE_INTERVAL_SECONDS`,
five minutes by default) does not overwrite an owner's fresh report any more than a report overrides a
probe: both write, both are labelled with `endpoint_source` and `endpoint_checked_at`, and a reader can
see whose word was last and when it was said. That is deliberate — an owner who fixes an outage
should not have to wait for the next pass to say so, and a game that lies about itself is corrected by the
next pass.

A game that has never been asked reads `unknown`. **A registered endpoint is never reported healthy because
its URL passed validation**: registration is a string check, and this is the first thing that ever contacts
the server.

Probing never publishes, never unpublishes, and never touches `updated_at` or the audit log: it is an
observation, not an action taken with anyone's key. `published_at`, `status` and ownership are unchanged by
anything in this document.

## 5. Timing and bounds

| Setting | Default | Bound enforced at startup |
|---|---|---|
| `GAMES_PROBE_ENABLED` | `true` | `false` stops the passes and removes the report route; each game keeps
the last status it was given, with the time it was observed |
| `GAMES_PROBE_CONNECT_TIMEOUT_SECONDS` | `5` | must be ≤ the request timeout |
| `GAMES_PROBE_TIMEOUT_SECONDS` | `10` | must be > 0; covers the whole exchange |
| `GAMES_PROBE_ATTEMPTS` | `2` | 1–5 |
| `GAMES_PROBE_INTERVAL_SECONDS` | `300` | ≥ 30 |
| `GAMES_PROBE_PER_PASS` | `25` | 1–500 |

A pass probes at most `GAMES_PROBE_PER_PASS` games, stalest first (never-checked before anything else), and
stops between probes when the service is shutting down.

**The bound for one probe is `attempts × (request_timeout + retry_delay)`, plus one `connect_timeout` for
name resolution.** At the defaults that is 2 × (10 s + 0.25 s) ≈ 20.5 s per probe, so a full pass of 25 can
run to about 510 s — **longer than the 300 s interval.** Passes are not queued, so an overrun means the next
one starts late rather than two running at once; there is no pile-up, but no promise that a pass fits inside
one interval either. The pass shares the worker loop with payouts and daily anchoring, so a long pass delays
those by up to that bound — it never delays a catalog read, which is served on its own path, and one dead
endpoint cannot stop the others in the pass (asserted by a test with a healthy stub and a stalled stub in
the same pass).

## 6. What this still does not do

1. **No results ingestion from the game.** A probe says "up"; nothing here says "this game's results are
   real". That remains gate 8/11/12 in `docs/GAMES_LIVE_RELEASE_GATES.md`.
2. **No automatic withdrawal.** An unavailable game keeps its listing, deliberately: a probe is evidence, not
   a policy, and an owner should not lose a listing to one failed check. The website withholds the launch
   button instead.
3. **No public reachability for §3** (see above).
4. **No rotation of a single game's key.** Change the master credential and every game's key changes:
   reissue each one with `probe-key`.
5. **No per-game timeout override.** One policy for the fleet; a game needing more than 10 s is a game whose
   probe should be a `timeout`.
6. **No live third-party endpoint was contacted from this workstation.** The probe is exercised against real
   local sockets in the tests; the path to a real owner's https host is the same code, unexercised.
