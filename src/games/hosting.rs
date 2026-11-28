//! Owner-hosted games: the signed probe, its verdict, and the per-game key that both halves share.
//!
//! An owner-hosted game is reached at the https endpoint its owner registered. Registering a name is not
//! evidence that anything answers there, so the platform asks, on a schedule, and records what it saw.
//! Three things decide whether that is safe to do at all:
//!
//! 1. **The caller is proven.** Every probe is signed with the HMAC scheme in `peer.rs` — the same one the
//!    Games Reward Service already uses to anchor through the Records Service. A game that verifies the
//!    signature knows the request came from this platform and not from anyone who found its URL, and the
//!    timestamp and nonce in the signature stop a captured probe being replayed at it.
//! 2. **The key is the game's own.** It is derived from one platform credential and the game id:
//!    `HMAC(master, "UltraNet/game-probe/v1\n" || game_id)`. Nothing per game is stored, so there is no
//!    secret at rest to leak from a backup, and one game's key cannot sign for another game.
//! 3. **The destination is checked, not trusted.** The endpoint passed a string check when it was
//!    registered, but a name can resolve anywhere. Every probe resolves the host first, refuses to
//!    connect if *any* address is loopback, private, link-local or otherwise not a public unicast address,
//!    pins the client to the address it vetted (so a second DNS answer cannot redirect it), and never
//!    follows a redirect.
//!
//! What this is not: a plugin runtime, a liveness gate for publication, or a way for an owner to make a
//! game appear healthy. The probe answers "did the owner's server reply, and did it acknowledge the
//! request?" and nothing else. Publication is not withdrawn when a probe fails — see
//! `docs/GAMES_MARKETPLACE_CONTRACT.md`.
//!
//! ```text
//! POST https://owner.example/health          (the endpoint's own path)
//! X-Peer-Id: ultranet-games
//! X-Peer-Timestamp: 1764000000
//! X-Peer-Nonce: 32 hex characters
//! X-Peer-Signature: HMAC-SHA3-256(per-game key, "ultranet-games\nPOST\n/health\n<ts>\n<nonce>\n" || hex(SHA3-256(body)))
//!
//! {"game_id":"0123456789abcdef0123456789abcdef"}
//! ```
//!
//! A server that verifies the signature answers `{"available":true}`. A server that answers anything else
//! is not called unhealthy — it is called `invalid_response`, because "it said something we do not read"
//! and "it said it is down" are different facts and a marketplace should not blur them.

use super::service::Clock;
use crate::games::peer;
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    pin::Pin,
    sync::Arc,
    time::Duration,
};
use zeroize::Zeroizing;

/// The identity this platform presents when it probes: the receiver builds `PeerVerifier::new(key, this)`.
pub const PROBE_CALLER: &str = "ultranet-games";

/// Domain separator for the per-game key. Changing it invalidates every key an owner has been given.
pub const PROBE_KEY_DOMAIN: &str = "UltraNet/game-probe/v1";

/// The most of a probe response that is read before it is called too big to be an acknowledgement.
pub const MAX_ACK_BODY_BYTES: usize = 8 * 1024;

/// Who produced the status on record. Both are observations; neither is a promise.
pub const SOURCE_PROBE: &str = "probe";
pub const SOURCE_ANNOUNCEMENT: &str = "announcement";

/// What the platform knows about an owner-hosted endpoint right now.
///
/// `unknown` is the honest default: a game whose endpoint was just registered has not been contacted yet,
/// and saying "healthy" because a URL parsed would be exactly the assumption this enum exists to prevent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointStatus {
    /// Never checked, or checked so long ago that nothing is known.
    Unknown,
    /// The server answered, and acknowledged the request.
    Healthy,
    /// The name did not resolve, the connection was refused, TLS failed, or the server reported itself down.
    Unavailable,
    /// No answer within the policy's timeouts.
    Timeout,
    /// It answered, but not in a way the contract allows: a redirect, a non-2xx status, or an unreadable body.
    InvalidResponse,
}

impl EndpointStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            EndpointStatus::Unknown => "unknown",
            EndpointStatus::Healthy => "healthy",
            EndpointStatus::Unavailable => "unavailable",
            EndpointStatus::Timeout => "timeout",
            EndpointStatus::InvalidResponse => "invalid_response",
        }
    }

    /// Whatever is stored in the column, never fails: an unrecognised value is `unknown` rather than a
    /// panic or a claim. A row written by a future build is not evidence of health.
    pub fn from_stored(value: &str) -> EndpointStatus {
        match value {
            "healthy" => EndpointStatus::Healthy,
            "unavailable" => EndpointStatus::Unavailable,
            "timeout" => EndpointStatus::Timeout,
            "invalid_response" => EndpointStatus::InvalidResponse,
            _ => EndpointStatus::Unknown,
        }
    }

    /// A status an owner's own server may assert about itself. Deliberately two values: an owner can say
    /// "up" or "down"; it cannot assert that the platform timed out.
    pub fn from_report(value: &str) -> Option<EndpointStatus> {
        match value.trim() {
            "available" => Some(EndpointStatus::Healthy),
            "unavailable" => Some(EndpointStatus::Unavailable),
            _ => None,
        }
    }
}

/// One probe's verdict. `detail` is a short machine-safe reason code, never a response body and never
/// anything derived from a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub status: EndpointStatus,
    pub detail: Option<String>,
}

impl Observation {
    pub fn healthy() -> Observation {
        Observation { status: EndpointStatus::Healthy, detail: None }
    }

    pub fn unavailable(detail: impl Into<String>) -> Observation {
        Observation { status: EndpointStatus::Unavailable, detail: Some(detail.into()) }
    }

    pub fn timeout(detail: impl Into<String>) -> Observation {
        Observation { status: EndpointStatus::Timeout, detail: Some(detail.into()) }
    }

    pub fn invalid(detail: impl Into<String>) -> Observation {
        Observation { status: EndpointStatus::InvalidResponse, detail: Some(detail.into()) }
    }
}

/// The per-game key both directions use: the platform signs probes with it, the game signs availability
/// announcements with it. Derived, not stored — see the module comment.
pub fn probe_key(master: &[u8], game_id: &str) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(peer::hmac_sha3_256(
        master,
        format!("{PROBE_KEY_DOMAIN}\n{game_id}").as_bytes(),
    ))
}

/// The same key as lowercase hex, for handing to an owner out of band. Never logged by this service.
pub fn probe_key_hex(master: &[u8], game_id: &str) -> String {
    hex::encode(*probe_key(master, game_id))
}

/// Where a probe may go, and how long it may take.
#[derive(Clone, Debug)]
pub struct ProbePolicy {
    pub connect_timeout: Duration,
    /// Covers the whole exchange, body included: a server that sends its headers and then stalls is timed
    /// out exactly like one that never answers.
    pub request_timeout: Duration,
    pub max_attempts: u32,
    pub retry_delay: Duration,
    pub max_body_bytes: usize,
    /// Production requires https. Turned off only by the test constructor, so a plain local stub can be
    /// probed without weakening what the service accepts in production.
    pub require_https: bool,
    /// Production refuses private destinations. Turned off only by the test constructor.
    pub guard_private_addresses: bool,
    /// How often the worker starts a probe pass.
    pub interval_seconds: u64,
    /// The most games one pass probes, so a large catalog cannot turn one tick into a long one.
    pub per_tick: usize,
}

impl Default for ProbePolicy {
    fn default() -> ProbePolicy {
        ProbePolicy {
            connect_timeout: Duration::from_secs(5),
            request_timeout: Duration::from_secs(10),
            max_attempts: 2,
            retry_delay: Duration::from_millis(250),
            max_body_bytes: MAX_ACK_BODY_BYTES,
            require_https: true,
            guard_private_addresses: true,
            interval_seconds: 300,
            per_tick: 25,
        }
    }
}

impl ProbePolicy {
    /// Everything production needs, with the knobs an operator may set. Refuses settings that would make
    /// a probe unbounded or pointless.
    pub fn checked(
        connect_timeout: Duration,
        request_timeout: Duration,
        max_attempts: u32,
        interval_seconds: u64,
        per_tick: usize,
    ) -> Result<ProbePolicy, String> {
        if connect_timeout.is_zero() || request_timeout.is_zero() {
            return Err("probe timeouts must be greater than zero".into());
        }
        if connect_timeout > request_timeout {
            return Err("the probe connect timeout must not exceed the whole-request timeout".into());
        }
        if !(1..=5).contains(&max_attempts) {
            return Err("a probe may be attempted 1 to 5 times".into());
        }
        if interval_seconds < 30 {
            return Err("the probe interval may not be shorter than 30 seconds".into());
        }
        if !(1..=500).contains(&per_tick) {
            return Err("one probe pass may cover 1 to 500 games".into());
        }
        Ok(ProbePolicy {
            connect_timeout,
            request_timeout,
            max_attempts,
            interval_seconds,
            per_tick,
            ..ProbePolicy::default()
        })
    }

    /// A policy that reaches a plain local stub without the SSRF guard, for tests only. It is deliberately
    /// not reachable from configuration: production cannot be talked into probing a private address.
    #[doc(hidden)]
    pub fn for_local_tests(per_tick: usize) -> ProbePolicy {
        ProbePolicy {
            connect_timeout: Duration::from_millis(400),
            request_timeout: Duration::from_millis(600),
            max_attempts: 1,
            retry_delay: Duration::from_millis(10),
            max_body_bytes: 512,
            require_https: false,
            guard_private_addresses: false,
            interval_seconds: 300,
            per_tick,
        }
    }
}

/// Is this address one a probe must never connect to?
///
/// Deliberately conservative and written out rather than delegated to a single helper: the address that
/// matters most here is 169.254.169.254 (instance metadata), and a rule that only refused "private
/// ranges" would let it through. Anything not a public unicast address is refused.
pub fn prohibited(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => prohibited_v4(v4),
        IpAddr::V6(v6) => {
            // An address that *is* an IPv4 address in IPv6 clothing — `::ffff:127.0.0.1` (mapped) and
            // `::7f00:1` (the deprecated compatible form) — reaches the IPv4 network, so it is judged as one.
            if let Some(mapped) = v6.to_ipv4() {
                return prohibited_v4(mapped);
            }
            let segments = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // fc00::/7 unique local
                || (segments[0] & 0xfe00) == 0xfc00
                // fe80::/10 link local
                || (segments[0] & 0xffc0) == 0xfe80
                // fec0::/10 deprecated site local
                || (segments[0] & 0xffc0) == 0xfec0
                // 2001:db8::/32 documentation
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                // 64:ff9b::/96 NAT64, which forwards to an IPv4 address we cannot see
                || (segments[0] == 0x0064 && segments[1] == 0xff9b)
                // 2002::/16 6to4: the second and third groups are an IPv4 address a relay would route to
                || segments[0] == 0x2002
                // 2001::/32 Teredo: the tunnel endpoint embeds an IPv4 address
                || (segments[0] == 0x2001 && segments[1] == 0x0000)
                // 100::/64 discard-only
                || (segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0)
        }
    }
}

fn prohibited_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        // 0.0.0.0/8 "this network"
        || octets[0] == 0
        // 100.64.0.0/10 carrier-grade NAT
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        // 198.18.0.0/15 benchmarking
        || (octets[0] == 198 && (18..=19).contains(&octets[1]))
        // 192.0.0.0/24 IETF protocol assignments, which is where the metadata-style services live
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        // 192.88.99.0/24 the deprecated 6to4 relay anycast, which forwards to an IPv4 address
        || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
        // 240.0.0.0/4 reserved, and 255.255.255.255 is inside it
        || octets[0] >= 240
}

/// A resolver can be replaced so a test is offline and deterministic. The default is the system's.
pub type Resolver = Arc<
    dyn Fn(String, u16) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<SocketAddr>>> + Send>>
        + Send
        + Sync,
>;

fn system_resolver() -> Resolver {
    Arc::new(|host: String, port: u16| {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((host.as_str(), port)).await?;
            Ok(addresses.collect())
        })
    })
}

/// Asks one registered endpoint whether it is up.
pub struct Prober {
    policy: ProbePolicy,
    resolve: Resolver,
    clock: Clock,
}

impl Prober {
    pub fn new(policy: ProbePolicy, clock: Clock) -> Prober {
        Prober { policy, resolve: system_resolver(), clock }
    }

    /// Replace name resolution. Only tests use this: names must be resolved by the system in production,
    /// and the guard must see what the system says.
    #[doc(hidden)]
    pub fn with_resolver(mut self, resolve: Resolver) -> Prober {
        self.resolve = resolve;
        self
    }

    pub fn policy(&self) -> &ProbePolicy {
        &self.policy
    }

    /// Probe one endpoint and say what happened. Never returns an error: a probe that cannot run has an
    /// outcome too, and the caller must record something rather than leave a stale "healthy" standing.
    pub async fn probe(&self, game_id: &str, endpoint: &str, key: Option<&[u8]>) -> Observation {
        let url = match reqwest::Url::parse(endpoint) {
            Ok(url) => url,
            Err(_) => return Observation::invalid("unparsable_url"),
        };
        let scheme = url.scheme();
        if scheme != "https" && !(scheme == "http" && !self.policy.require_https) {
            return Observation::invalid("scheme");
        }
        let Some(host) = url.host_str().map(str::to_string) else {
            return Observation::invalid("no_host");
        };
        let Some(port) = url.port_or_known_default() else {
            return Observation::invalid("no_port");
        };
        let addresses = match self.resolve_endpoint(&host, port).await {
            Ok(addresses) => addresses,
            Err(observation) => return observation,
        };
        let Some(address) = addresses.first().copied() else {
            return Observation::unavailable("dns");
        };
        let body = format!("{{\"game_id\":\"{game_id}\"}}");
        let path = url.path().to_string();

        // One attempt at a time, bounded, with a fresh nonce each time: a retry is a new signed request,
        // not a replayed one, so the receiver's replay window stays meaningful.
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let client = match reqwest::Client::builder()
                .connect_timeout(self.policy.connect_timeout)
                .timeout(self.policy.request_timeout)
                // Never follow one. A redirect is how a public endpoint becomes a request to somewhere the
                // guard would have refused, and no health check needs to chase a moved page.
                .redirect(reqwest::redirect::Policy::none())
                // Never through a proxy. An environment proxy would make the connection instead of us, and
                // then the address that was vetted is not the address that was reached — which is the whole
                // guard undone, and a private destination reachable by a name we refused.
                .no_proxy()
                .https_only(self.policy.require_https)
                // Pin the name to the address that was just vetted, so a second, different DNS answer
                // cannot move the connection after the check.
                .resolve(&host, address)
                .user_agent("UltraNet-games-probe/1")
                .build()
            {
                Ok(client) => client,
                Err(_) => return Observation::invalid("client"),
            };

            let mut request = client.post(url.clone()).header("Content-Type", "application/json");
            if let Some(key) = key {
                let signed = peer::sign_request(key, PROBE_CALLER, "POST", &path, body.as_bytes(), (self.clock)());
                request = request
                    .header(peer::HEADER_PEER, &signed.peer)
                    .header(peer::HEADER_TIMESTAMP, signed.timestamp.to_string())
                    .header(peer::HEADER_NONCE, &signed.nonce)
                    .header(peer::HEADER_SIGNATURE, &signed.signature);
            }

            let (observation, retryable) = match request.body(body.clone()).send().await {
                Ok(response) => (self.judge(response).await, false),
                Err(error) => {
                    let transport = transport_failure(&error);
                    // A refused connection or a TLS failure is a fact about the server, not a hiccup; a
                    // timeout may be one. Both are retried, bounded, because a single dropped packet should
                    // not make a game look down for a whole interval.
                    let retryable = matches!(transport.status, EndpointStatus::Timeout | EndpointStatus::Unavailable);
                    (transport, retryable)
                }
            };
            if retryable && attempt < self.policy.max_attempts {
                tokio::time::sleep(self.policy.retry_delay).await;
                continue;
            }
            return observation;
        }
    }

    /// Resolve, then refuse anything that is not a public unicast address. Fail closed: if any answer is
    /// prohibited, nothing is contacted at all, because which answer the client would have used is the
    /// attacker's choice, not ours.
    ///
    /// Resolution itself is bounded by `connect_timeout`. A resolver is a remote service too, and one that
    /// never answers would otherwise stall the worker pass — the probe's "no unbounded wait" promise would
    /// hold for every step except the first one.
    async fn resolve_endpoint(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, Observation> {
        let addresses: Vec<SocketAddr> = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => {
                let resolved = tokio::time::timeout(
                    self.policy.connect_timeout,
                    (self.resolve)(host.to_string(), port),
                )
                .await;
                match resolved {
                    Ok(Ok(addresses)) => addresses,
                    // A host that does not resolve is unavailable, not invalid: the owner's DNS is the
                    // problem, and it says nothing about whether their game is well formed.
                    Ok(Err(_)) => return Err(Observation::unavailable("dns")),
                    // The resolver did not answer in time. That is a timeout like any other, and it is
                    // named separately so an operator can tell a slow resolver from a slow game.
                    Err(_) => return Err(Observation::timeout("dns_timeout")),
                }
            }
        };
        if addresses.is_empty() {
            return Err(Observation::unavailable("dns"));
        }
        if self.policy.guard_private_addresses && addresses.iter().any(|address| prohibited(address.ip())) {
            return Err(Observation::unavailable("private_address"));
        }
        Ok(addresses)
    }

    /// Turn a received response into an observation. Nothing here is trusted: the status line is read for
    /// "did it succeed", and the body must be the acknowledgement the contract describes.
    async fn judge(&self, response: reqwest::Response) -> Observation {
        let status = response.status();
        if status.is_redirection() {
            return Observation::invalid(format!("redirect_{}", status.as_u16()));
        }
        if !status.is_success() {
            return Observation::unavailable(format!("status_{}", status.as_u16()));
        }
        let body = match read_bounded(response, self.policy.max_body_bytes).await {
            Ok(body) => body,
            Err(observation) => return observation,
        };
        match serde_json::from_slice::<Acknowledgement>(&body) {
            // An owner may report itself down through the same field it reports itself up with. Saying
            // "available": false is a truthful answer, not a failure to answer.
            Ok(ack) if ack.available => Observation::healthy(),
            Ok(_) => Observation::unavailable("reported_unavailable"),
            Err(_) => Observation::invalid("unacknowledged"),
        }
    }
}

/// The only body a probe accepts. `deny_unknown_fields` because a server that answers `{"ok":true}` has
/// not implemented this contract, and calling that healthy would make the status meaningless.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Acknowledgement {
    available: bool,
}

async fn read_bounded(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, Observation> {
    let mut body: Vec<u8> = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > limit {
                    return Err(Observation::invalid("body_too_large"));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            // Includes a timeout that expires while the body is still arriving.
            Err(error) => return Err(transport_failure(&error)),
        }
    }
}

/// Name the failure without quoting anything the remote server said. `detail` is a reason code, and the
/// error chain is only inspected for the words that classify it.
fn transport_failure(error: &reqwest::Error) -> Observation {
    if error.is_timeout() {
        return Observation::timeout("timeout");
    }
    let mut text = String::new();
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = cause {
        text.push_str(&current.to_string());
        text.push(' ');
        cause = current.source();
    }
    Observation::unavailable(transport_reason(&text))
}

/// Which transport failure this is, from the error chain's own words. Split out from `transport_failure` so
/// the classification can be tested on the messages a real resolver and TLS stack produce: whether a closed
/// port *refuses* or *drops* is the host's firewall's decision, and a test cannot ask for the first.
fn transport_reason(text: &str) -> &'static str {
    let text = text.to_lowercase();
    if text.contains("certificate") || text.contains("tls") || text.contains("handshake") {
        "tls"
    } else if text.contains("dns") || text.contains("name or service not known") || text.contains("failed to lookup") {
        "dns"
    } else if text.contains("refused") {
        "connection_refused"
    } else {
        "connect_failed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    const GAME: &str = "0123456789abcdef0123456789abcdef";
    const MASTER: &[u8] = b"a-master-probe-key-longer-than-32-bytes";

    fn clock_at(now: u64) -> Clock {
        Arc::new(move || now)
    }

    // --- the key ---------------------------------------------------------------------------------

    #[test]
    fn the_probe_key_is_the_games_own_and_is_not_the_master() {
        let first = probe_key(MASTER, GAME);
        let second = probe_key(MASTER, "fedcba9876543210fedcba9876543210");
        assert_eq!(first.len(), 32);
        assert_ne!(*first, *second, "two games must not share a key");
        assert_ne!(&first[..], &MASTER[..32]);
        // Stable: the platform derives it on every use, so it must not vary between calls.
        assert_eq!(*first, *probe_key(MASTER, GAME));
        // And it is a key of its own: a different master gives a different key.
        assert_ne!(*first, *probe_key(b"another-master-key-longer-than-32-bytes", GAME));
    }

    #[test]
    fn a_probe_signed_with_a_derived_key_verifies_with_the_peer_rule() {
        // The reason this reuses `peer.rs`: a game verifies a probe with exactly the code the platform
        // already ships, given the key it was handed. If that ever stops being true, this test says so.
        let master = MASTER;
        let key = probe_key(master, GAME);
        let now = 1_764_000_000u64;
        let body = br#"{"game_id":"0123456789abcdef0123456789abcdef"}"#;
        let signed = peer::sign_request(&*key, PROBE_CALLER, "POST", "/health", body, now);
        let verifier = peer::PeerVerifier::new(key.to_vec(), PROBE_CALLER).unwrap();
        assert_eq!(
            verifier.verify(&signed.peer, &signed.timestamp.to_string(), &signed.nonce, &signed.signature, "POST", "/health", body, now),
            Ok(())
        );
        // The same signature does not authenticate a different game: the key, not just the header, is the
        // identity.
        let other = probe_key(master, "fedcba9876543210fedcba9876543210");
        let other_verifier = peer::PeerVerifier::new(other.to_vec(), GAME).unwrap();
        assert!(other_verifier
            .verify(&signed.peer, &signed.timestamp.to_string(), &signed.nonce, &signed.signature, "POST", "/health", body, now)
            .is_err());
    }

    #[test]
    fn a_status_round_trips_through_its_column_value() {
        for status in [
            EndpointStatus::Unknown,
            EndpointStatus::Healthy,
            EndpointStatus::Unavailable,
            EndpointStatus::Timeout,
            EndpointStatus::InvalidResponse,
        ] {
            assert_eq!(EndpointStatus::from_stored(status.as_str()), status);
        }
        // A value written by a future build is not evidence of anything.
        assert_eq!(EndpointStatus::from_stored("something_else"), EndpointStatus::Unknown);
        assert_eq!(EndpointStatus::from_report("available"), Some(EndpointStatus::Healthy));
        assert_eq!(EndpointStatus::from_report("unavailable"), Some(EndpointStatus::Unavailable));
        // An owner may not assert a platform-only verdict.
        assert_eq!(EndpointStatus::from_report("timeout"), None);
        assert_eq!(EndpointStatus::from_report("healthy"), None);
    }

    // --- the destination guard -------------------------------------------------------------------

    #[test]
    fn a_probe_refuses_every_address_that_is_not_public_unicast() {
        let refused = [
            "127.0.0.1", "127.10.20.30", "10.0.0.5", "172.16.9.9", "172.31.255.255", "192.168.1.1",
            // The instance metadata address: the one that matters most, and the one a naive
            // "private ranges only" check lets through.
            "169.254.169.254", "0.0.0.0", "0.1.2.3", "100.64.0.1", "198.18.0.1", "224.0.0.1",
            "255.255.255.255", "240.0.0.1", "192.0.2.5", "198.51.100.7", "203.0.113.9",
            // IPv6, including the forms that tunnel to IPv4.
            "::1", "::", "fe80::1", "fc00::1", "fd12:3456::1", "fec0::1", "2001:db8::1", "64:ff9b::7f00:1",
            "::ffff:127.0.0.1", "::ffff:10.0.0.5", "::ffff:169.254.169.254", "ff02::1",
            // The remaining ranges that are not public unicast and were not refused before: IETF protocol
            // assignments, the 6to4 relay anycast, 6to4 and Teredo (both embed an IPv4 destination),
            // discard-only, and the deprecated IPv4-compatible form of loopback.
            "192.0.0.1", "192.0.0.9", "192.88.99.1", "2002:7f00:1::", "2002:0a00:1::", "2001:0:1::1",
            "100::1", "::7f00:1", "::a00:5",
        ];
        for value in refused {
            let ip: IpAddr = value.parse().unwrap();
            assert!(prohibited(ip), "{value} must not be reachable by a probe");
        }
        for value in ["8.8.8.8", "1.1.1.1", "93.184.216.34", "2606:4700:4700::1111"] {
            let ip: IpAddr = value.parse().unwrap();
            assert!(!prohibited(ip), "{value} is a public address and must be allowed");
        }
    }

    #[test]
    fn a_policy_that_would_probe_without_a_bound_is_refused() {
        assert!(ProbePolicy::checked(Duration::ZERO, Duration::from_secs(1), 1, 300, 10).is_err());
        assert!(ProbePolicy::checked(Duration::from_secs(5), Duration::from_secs(4), 1, 300, 10).is_err());
        assert!(ProbePolicy::checked(Duration::from_secs(1), Duration::from_secs(2), 0, 300, 10).is_err());
        assert!(ProbePolicy::checked(Duration::from_secs(1), Duration::from_secs(2), 1, 5, 10).is_err());
        assert!(ProbePolicy::checked(Duration::from_secs(1), Duration::from_secs(2), 1, 300, 0).is_err());
        let checked = ProbePolicy::checked(Duration::from_secs(2), Duration::from_secs(8), 2, 300, 10).unwrap();
        // The guard and https are not knobs: whatever an operator sets, production stays guarded.
        assert!(checked.guard_private_addresses);
        assert!(checked.require_https);
    }

    // --- the probe itself, against local stubs ---------------------------------------------------

    #[derive(Clone, Copy)]
    enum Stub {
        Ack,
        ReportsDown,
        Html,
        Status(u16),
        Redirect(u16),
        /// Send headers, then stop talking until the client gives up.
        Stall,
        /// Send headers and half a body, then stall.
        Trickle,
        /// A body larger than any acknowledgement could be.
        Huge,
    }

    /// A hand-written HTTP/1.1 server: one connection, one response, then closed. Written out rather than
    /// pulled from a framework so the stall and trickle cases are exact.
    async fn stub(behaviour: Stub) -> (SocketAddr, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                counter.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut reader = BufReader::new(read);
                    // Consume the request line and headers so the client is not writing into a closed pipe.
                    let mut line = String::new();
                    loops_drain(&mut reader, &mut line).await;
                    match behaviour {
                        Stub::Ack => respond(&mut write, 200, "OK", br#"{"available":true}"#).await,
                        Stub::ReportsDown => respond(&mut write, 200, "OK", br#"{"available":false}"#).await,
                        Stub::Html => respond(&mut write, 200, "OK", b"<html>we are up</html>").await,
                        Stub::Status(code) => respond(&mut write, code, "Nope", b"{}").await,
                        Stub::Redirect(code) => {
                            let head = format!(
                                "HTTP/1.1 {code} Moved\r\nLocation: http://127.0.0.1:9/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            let _ = write.write_all(head.as_bytes()).await;
                            let _ = write.flush().await;
                        }
                        Stub::Stall => {
                            // Never answer at all.
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                        Stub::Trickle => {
                            let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 40\r\n\r\n{\"avail";
                            let _ = write.write_all(head.as_bytes()).await;
                            let _ = write.flush().await;
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                        Stub::Huge => {
                            let body = vec![b'a'; 4096];
                            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                            let _ = write.write_all(head.as_bytes()).await;
                            let _ = write.write_all(&body).await;
                            let _ = write.flush().await;
                        }
                    }
                });
            }
        });
        (address, hits)
    }

    async fn loops_drain(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>, line: &mut String) {
        loop {
            line.clear();
            match reader.read_line(line).await {
                Ok(0) => return,
                Ok(_) if line == "\r\n" => return,
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    async fn respond(
        write: &mut tokio::net::tcp::OwnedWriteHalf,
        code: u16,
        reason: &str,
        body: &[u8],
    ) {
        let head = format!(
            "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = write.write_all(head.as_bytes()).await;
        let _ = write.write_all(body).await;
        let _ = write.flush().await;
    }

    /// A prober whose name resolution always answers `address`, so no test depends on DNS.
    fn prober_for(address: SocketAddr, policy: ProbePolicy) -> Prober {
        let resolver: Resolver = Arc::new(move |_host: String, _port: u16| {
            Box::pin(async move { Ok(vec![address]) })
        });
        Prober::new(policy, clock_at(1_764_000_000)).with_resolver(resolver)
    }

    /// The endpoint a probe would be given, naming the stub's own port. Reqwest matches a DNS override
    /// against the URL's port as well as its host, so a test that names a port the stub is not on would
    /// fall through to real DNS — which is exactly what these tests must not do.
    fn endpoint_at(address: SocketAddr, scheme: &str) -> String {
        format!("{scheme}://game.example:{}/health", address.port())
    }

    #[tokio::test]
    async fn a_server_that_acknowledges_is_healthy() {
        let (address, hits) = stub(Stub::Ack).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober
            .probe(GAME, &endpoint_at(address, "http"), Some(&*probe_key(MASTER, GAME)))
            .await;
        assert_eq!(observation, Observation::healthy());
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_server_that_reports_itself_down_is_unavailable_rather_than_invalid() {
        let (address, _) = stub(Stub::ReportsDown).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::Unavailable);
        assert_eq!(observation.detail.as_deref(), Some("reported_unavailable"));
    }

    #[tokio::test]
    async fn an_answer_this_contract_does_not_define_is_an_invalid_response() {
        // A 200 that says something else entirely must not read as healthy: that is the whole difference
        // between "the endpoint is up" and "the endpoint does not speak this protocol".
        let (address, _) = stub(Stub::Html).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::InvalidResponse);
        assert_eq!(observation.detail.as_deref(), Some("unacknowledged"));
    }

    #[tokio::test]
    async fn an_error_status_is_unavailable_and_a_redirect_is_invalid() {
        let (address, _) = stub(Stub::Status(503)).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::Unavailable);
        assert_eq!(observation.detail.as_deref(), Some("status_503"));

        let (address, _) = stub(Stub::Status(404)).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        assert_eq!(
            prober.probe(GAME, &endpoint_at(address, "http"), None).await.detail.as_deref(),
            Some("status_404")
        );

        // A redirect is never followed, so a public endpoint cannot move the probe somewhere the guard
        // refused. The 3xx itself is the answer, and it is not an acknowledgement.
        let (address, hits) = stub(Stub::Redirect(302)).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::InvalidResponse);
        assert_eq!(observation.detail.as_deref(), Some("redirect_302"));
        assert_eq!(hits.load(Ordering::SeqCst), 1, "the redirect target must never be contacted");
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer_in_time_is_a_timeout() {
        let (address, _) = stub(Stub::Stall).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let started = std::time::Instant::now();
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::Timeout);
        // Bounded, not merely quick in this case: the policy says 600 ms and the probe must respect it.
        assert!(started.elapsed() < Duration::from_secs(3), "the probe blocked for {:?}", started.elapsed());
    }

    #[tokio::test]
    async fn a_body_that_never_finishes_is_a_timeout_and_an_oversized_one_is_invalid() {
        let (address, _) = stub(Stub::Trickle).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        assert_eq!(
            prober.probe(GAME, &endpoint_at(address, "http"), None).await.status,
            EndpointStatus::Timeout
        );

        let (address, _) = stub(Stub::Huge).await;
        let prober = prober_for(address, ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, &endpoint_at(address, "http"), None).await;
        assert_eq!(observation.status, EndpointStatus::InvalidResponse);
        assert_eq!(observation.detail.as_deref(), Some("body_too_large"));
    }

    #[test]
    fn each_transport_failure_is_named_by_what_went_wrong() {
        // The message shapes a real resolver, connector and TLS stack produce. This is the only way to test
        // refusal on a host whose firewall drops the packet instead of rejecting it (this one does), and it
        // tests the classification directly rather than through whatever the kernel decided today.
        for (message, expected) in [
            ("error sending request: tcp connect error: Connection refused (os error 111)", "connection_refused"),
            ("error sending request: tcp connect error: No route to host (os error 113)", "connect_failed"),
            ("error sending request: error trying to connect: dns error: failed to lookup address information", "dns"),
            ("error sending request: error trying to connect: invalid peer certificate: UnknownIssuer", "tls"),
            ("error sending request: error trying to connect: tls handshake eof", "tls"),
        ] {
            assert_eq!(transport_reason(message), expected, "{message}");
        }
    }

    #[tokio::test]
    async fn a_connection_that_never_establishes_is_bounded_and_never_reads_as_healthy() {
        // A closed port either refuses or drops, depending on the host's firewall. Both are transport
        // failures and neither may be called healthy, and neither may outlast the policy.
        let started = std::time::Instant::now();
        let prober = prober_for("127.0.0.1:1".parse().unwrap(), ProbePolicy::for_local_tests(10));
        let observation = prober.probe(GAME, "http://game.example:1/health", None).await;
        assert!(
            matches!(observation.status, EndpointStatus::Unavailable | EndpointStatus::Timeout),
            "a connection that never arrives is not healthy, got {:?}",
            observation
        );
        assert!(started.elapsed() < Duration::from_secs(3), "bounded: {:?}", started.elapsed());
    }

    #[tokio::test]
    async fn a_failed_handshake_is_unavailable_and_named_as_tls() {
        // https to a server that speaks plain HTTP: the guard is on, https is required, and only the
        // destination exception is lifted so the local stub is reachable.
        let (address, _) = stub(Stub::Ack).await;
        let mut policy = ProbePolicy::for_local_tests(10);
        policy.require_https = true;
        let resolver: Resolver = Arc::new(move |_host: String, _port: u16| {
            Box::pin(async move { Ok(vec![address]) })
        });
        let prober = Prober::new(policy, clock_at(1_764_000_000)).with_resolver(resolver);
        let observation = prober.probe(GAME, &endpoint_at(address, "https"), None).await;
        assert_eq!(observation.status, EndpointStatus::Unavailable);
        assert!(
            matches!(observation.detail.as_deref(), Some("tls") | Some("connect_failed")),
            "unexpected detail {:?}",
            observation.detail
        );
    }

    #[tokio::test]
    async fn a_name_that_does_not_resolve_is_unavailable_without_connecting() {
        let resolver: Resolver = Arc::new(|_host: String, _port: u16| {
            Box::pin(async move { Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such host")) })
        });
        let prober = Prober::new(ProbePolicy::for_local_tests(10), clock_at(1_764_000_000)).with_resolver(resolver);
        let observation = prober.probe(GAME, "https://nowhere.invalid/health", None).await;
        assert_eq!(observation.status, EndpointStatus::Unavailable);
        assert_eq!(observation.detail.as_deref(), Some("dns"));
    }

    #[tokio::test]
    async fn a_resolver_that_never_answers_is_bounded_and_reads_as_a_timeout() {
        // Name resolution is a network call too. Without a bound on it, the first step of a probe could hang
        // for as long as the resolver felt like, which would stall the pass that payouts share.
        let resolver: Resolver = Arc::new(|_host: String, _port: u16| {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(vec!["93.184.216.34:443".parse().unwrap()])
            })
        });
        let prober = Prober::new(ProbePolicy::for_local_tests(10), clock_at(1_764_000_000)).with_resolver(resolver);
        let started = std::time::Instant::now();
        let observation = prober.probe(GAME, "https://game.example/health", None).await;
        assert_eq!(observation.status, EndpointStatus::Timeout);
        assert_eq!(observation.detail.as_deref(), Some("dns_timeout"));
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "resolution must be bounded by connect_timeout, took {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn a_private_or_loopback_destination_is_refused_before_any_connection() {
        // The guard is on (production policy), the endpoint is an address literal, and the stub is real —
        // so if the guard were bypassed the probe would succeed and the test would see "healthy".
        let (address, hits) = stub(Stub::Ack).await;
        let mut policy = ProbePolicy::for_local_tests(10);
        policy.require_https = false;
        policy.guard_private_addresses = true;
        let prober = Prober::new(policy, clock_at(1_764_000_000));
        let endpoint = format!("http://{address}/health");
        let observation = prober.probe(GAME, &endpoint, None).await;
        assert_eq!(observation.status, EndpointStatus::Unavailable);
        assert_eq!(observation.detail.as_deref(), Some("private_address"));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "nothing may be sent to a prohibited destination");

        // A name that resolves to a mixed public/private answer is refused entirely, because which answer
        // the client would have used is not ours to choose.
        let resolver: Resolver = Arc::new(|_host: String, port: u16| {
            Box::pin(async move {
                Ok(vec![
                    "93.184.216.34:443".parse().unwrap(),
                    SocketAddr::new("10.0.0.5".parse().unwrap(), port),
                ])
            })
        });
        let mut policy = ProbePolicy::for_local_tests(10);
        policy.guard_private_addresses = true;
        let prober = Prober::new(policy, clock_at(1_764_000_000)).with_resolver(resolver);
        let observation = prober.probe(GAME, "https://game.example/health", None).await;
        assert_eq!(observation.detail.as_deref(), Some("private_address"));
    }

    #[tokio::test]
    async fn a_plain_http_endpoint_is_refused_when_https_is_required() {
        let prober = prober_for("93.184.216.34:443".parse().unwrap(), ProbePolicy::default());
        let observation = prober.probe(GAME, "http://game.example/health", None).await;
        assert_eq!(observation.status, EndpointStatus::InvalidResponse);
        assert_eq!(observation.detail.as_deref(), Some("scheme"));
    }
}
