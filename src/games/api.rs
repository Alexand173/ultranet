//! The Games Reward Service's HTTP API, all under `/api/games`. (Third-party games and the generic
//! `/api/records` and `/api/apps` routes belong to the Records Service: see `records_api.rs`.)
//!
//! ```text
//! GET  /api/games/status                  the rules in force, and whether results and payouts are open
//! GET  /api/games/grid/day?date=          a Grid day: its seed inputs and the boards themselves
//! POST /api/games/auth/challenge          {address, purpose}  a one-time challenge for a wallet to sign
//! POST /api/games/auth/verify             {challenge_id, public_key, signature}  a session for that wallet
//! POST /api/games/auth/logout             (X-Wallet-Session)  end the session
//! GET  /api/games/days/{game}/{date}      a persisted day: state, roots and previous-anchor link (read-only)
//! POST /api/games/grid/answers            {address, date, level, answer:[{cell,turns}]}
//! POST /api/games/chess/start             {address}   this wallet's Random start for the UTC day
//! POST /api/games/chess/results           {address, game_id, mode, result, plies, app?}
//! GET  /api/games/wallet/{address}        the balance, today's counts and recent wins
//! POST /api/games/withdraw                {address}   queue the whole balance for withdrawal
//! GET  /api/games/payouts/{id}            where a withdrawal stands
//! GET  /api/games/catalog                 every game on every chain, including unpublished (owner view)
//! POST /api/games/catalog                {chain_id, name, description, ...proof}   register a game
//! GET  /api/games/catalog/{id}            one game, including unpublished (owner view)
//! POST /api/games/catalog/{id}/update     {name, description, ...proof}
//! POST /api/games/catalog/{id}/status     {status, ...proof}        active | disabled
//! GET  /api/games/catalog/{id}/history    the audit trail of owner actions
//! POST /api/games/catalog/{id}/deployment  {hosting_model, endpoint?, category, token_model, ...proof}
//! POST /api/games/catalog/{id}/publish     {published, ...proof}
//! GET  /api/games/pools/{game_id}         a game's reward pool: funded, reserved, paid, available
//! POST /api/games/pools/{game_id}/funding  {tx_hash, ...proof}      claim one confirmed transfer
//! POST /api/games/pools/{game_id}/policy   {terms, ...proof}        the owner's proposal, inert until decided
//! POST /api/games/pools/{game_id}/withdraw {amount_units, ...proof} unreserved funds only
//! POST /api/games/pools/{game_id}/policy/{version}/decision  {approve, note}   operator token
//! POST /api/games/catalog/{id}/adapter     {module_hash, adapter_version}      operator token
//! GET  /api/games/explore                 the public catalog: published and active, searchable
//! GET  /api/games/explore/{game_id}       one published game, for its page
//! POST /internal/v1/game/{id}/availability  {state}  signed by the game: "available" | "unavailable"
//! ```
//!
//! The `/internal` route is the one route here that is not for players. It is signed with the HMAC peer
//! scheme (`peer.rs`) using the per-game key described in `hosting.rs`, it changes exactly one fact — what
//! the platform last heard about that game's endpoint — and it can never publish, configure or move money.
//!
//! There is a wallet session (`/api/games/auth/*`), and it exists for one reason: an address in a request
//! is not proof that the player controls that wallet, so answers, results and withdrawals need a signed-in
//! session. It grants no authority over money beyond that wallet — funds only ever move **to the address
//! that was credited**, so submitting someone else's answer credits *them*, and a withdrawal pays the
//! address it names and no other. A stolen session therefore cannot drain anyone else. What none of this
//! does is stop abuse, which is the job of the caps, the chain-presence rule and the proxy's rate limits.

use super::service::{
    AdminProof,
    date_start, shift_date, ChessResultRequest, ChessStartRequest, GamesError, GamesService,
    GridAnswerRequest, MatchRequest, MatchStartRequest, MoveRequest, SignedEventRequest, StakeHoldRequest,
};
use super::cors;
use super::operator::OperatorIdentity;
use super::verifier;
use super::peer::{self, PeerError};
use crate::ultragrid;
use actix_web::{
    http::{Method, StatusCode},
    web, App, HttpRequest, HttpResponse, HttpServer,
};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::watch;

// A post-quantum public key and signature are about 7 KB each as hex; ownership proofs carry both.
pub(super) const MAX_JSON_BODY_BYTES: usize = 32 * 1024;

/// The JSON body rules shared by both services: a size limit, and a malformed body is our own 400.
///
/// The extractor runs before the handler, so a body it refuses never reaches the code that decorates a
/// response. Left undecorated, the browser would report it as a bare "Failed to fetch" instead of the reason
/// the service gave — the same blindness the CORS work exists to remove, on the shared body path.
pub(super) fn json_config() -> web::JsonConfig {
    web::JsonConfig::default()
        .limit(MAX_JSON_BODY_BYTES)
        .error_handler(|error, request| {
            let response = error_body(
                "invalid_request",
                &format!("the request body is not valid: {error}"),
                None,
            );
            actix_web::error::InternalError::from_response(error, cors::apply(request, response)).into()
        })
}

/// The room a verifier submission body needs beyond its vector bytes.
///
/// Counted rather than guessed: 64 vectors of a 64-character name, two 64-character hashes, 76 characters of
/// expected-output hex and their JSON keys is about 23 KB; the public key and signature are bounded at
/// `catalog::MAX_HEX_CHARS` (16 384) characters each by the decoder that actually reads them, `catalog::decode`
/// inside `catalog::verify_admin_signature`, which is 32 KB; every other field — ids, schemas, numbers, the nonce
/// and punctuation — is under 1 KB. That is roughly 56 KB, and 64 KiB leaves
/// headroom. `the_largest_submission_the_limit_accepts_fits_and_is_accepted` measures the real body instead
/// of trusting this arithmetic.
const VERIFIER_SUBMIT_OVERHEAD_BYTES: usize = 64 * 1024;

/// The largest verifier submission body this route accepts: 2 × 1 MiB + 64 KiB = 2 162 688 bytes.
///
/// Vector bytes cost two characters of JSON per byte, because they are hex, so the transferable maximum is
/// twice `verifier::MAX_VECTOR_BYTES` plus the overhead above. The figure comes from the largest submission the
/// registry will accept — 64 vectors within a one-megabyte byte budget — and not from the prepared Grid
/// payload, which is four vectors and a few kilobytes. It is this route's limit only: every other route keeps
/// [`MAX_JSON_BODY_BYTES`].
pub const MAX_VERIFIER_SUBMIT_BODY_BYTES: usize =
    VERIFIER_SUBMIT_OVERHEAD_BYTES + 2 * verifier::MAX_VECTOR_BYTES;

/// The largest approval body this route accepts: the module the runtime would load, hex-encoded, plus JSON.
///
/// The handler used to accept any body up to the shared 32 KiB and then claim a 4 MiB module ceiling that the
/// runtime would never honour — `RuntimeLimits::default().max_module_bytes` is what actually gets loaded. The
/// limit now follows the runtime, because that is the only ceiling that means anything: half a megabyte of
/// hex plus a little JSON.
pub(super) fn max_verifier_approve_body_bytes() -> usize {
    2 * super::adapter::RuntimeLimits::default().max_module_bytes + 4 * 1024
}

/// Read a JSON body under a limit the route declares, and say exactly which of three things happened.
///
/// A declared `Content-Length` above the limit is refused *before the body is read*, so an oversized request
/// costs a header parse rather than a buffer. A body that lies about its length is stopped as it arrives,
/// because the running size is checked before each chunk is kept. The outcomes are deliberately distinct — `413` for
/// too large, `400` for anything that is not the JSON this route accepts, the handler's own answer for a body
/// that parsed — so a client can tell "publish less" from "publish something valid".
async fn read_limited_json<T: serde::de::DeserializeOwned>(
    request: &HttpRequest,
    payload: web::Payload,
    limit: usize,
) -> Result<T, GamesError> {
    let declared = request
        .headers()
        .get(actix_web::http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok());
    if declared.is_some_and(|length| length > limit) {
        return Err(GamesError::PayloadTooLarge { limit });
    }
    // Read the stream itself rather than handing it to an extractor, so the ceiling is this route's and the
    // buffer is bounded as it arrives: a body that lies about its length cannot make this hold more than
    // `limit`, because the running size is checked before every chunk is appended.
    let mut body: Vec<u8> = Vec::with_capacity(declared.unwrap_or(0).min(limit));
    let mut stream = payload;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|_| GamesError::Invalid("the request body could not be read".into()))?;
        if body.len() + chunk.len() > limit {
            return Err(GamesError::PayloadTooLarge { limit });
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| {
        GamesError::Invalid("the request body is not the JSON this route accepts".into())
    })
}

/// The header an operator presents. Not `Authorization`: the reverse proxy strips that on the games routes,
/// so a token there could never arrive, and a route that cannot receive its credential is not protected.
pub const OPERATOR_HEADER: &str = "X-Games-Operator-Token";

/// The operator token as the app holds it. `None` — the default, and what every test app has — means the
/// operator surface does not exist at all.
#[derive(Clone)]
pub struct OperatorToken(pub Option<std::sync::Arc<str>>);

/// Who is operating, or why the request is refused.
///
/// The identity is derived from the configured secret and from nothing the caller sends, so no route can be
/// handed an operator name it made up. An unconfigured service answers `404`, because a deployment that has
/// not opted into operator actions should not be distinguishable from one without the route. A configured
/// service with a missing or wrong token answers `403`, and the two answers never reveal the token or its
/// length.
fn operator_identity(request: &HttpRequest) -> Result<OperatorIdentity, GamesError> {
    let Some(data) = request.app_data::<web::Data<OperatorToken>>() else {
        return Err(GamesError::NotFound("no such route".into()));
    };
    let configured = data.0.as_deref();
    let presented = request.headers().get(OPERATOR_HEADER).and_then(|value| value.to_str().ok());
    OperatorIdentity::authenticate(configured, presented)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifierVectorBody {
    name: String,
    input_hash: String,
    expected_output_hash: String,
    /// The bytes `input_hash` commits to, hex, exactly as the host writes them into the module. Required for
    /// a submission to be accepted: approval executes them, and a hash cannot be executed. Optional in the
    /// parser only so that a client written before this field existed gets a clear refusal instead of a body
    /// the extractor rejects.
    input: Option<String>,
    /// The 38 output bytes the module produced for that input, hex.
    expected_output: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifierSubmitBody {
    game_id: String,
    chain_id: u32,
    version: u32,
    module_hash: String,
    abi_version: u32,
    verifier_class: String,
    input_schema: String,
    output_schema: String,
    fuel: u64,
    memory_pages: u32,
    max_input_bytes: u32,
    max_run_ms: u64,
    test_vectors: Vec<VerifierVectorBody>,
    nonce: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

/// Optional hex bytes. `None` stays `None` so the store can refuse a vector that carries no bytes with a
/// message about the vector rather than about the JSON.
fn bytes(value: Option<&str>, what: &str) -> Result<Option<Vec<u8>>, GamesError> {
    match value {
        None => Ok(None),
        Some(text) => hex::decode(text.trim())
            .map(Some)
            .map_err(|_| GamesError::Invalid(format!("{what} must be hex"))),
    }
}

fn hash32(value: &str, what: &str) -> Result<[u8; 32], GamesError> {
    let bytes = hex::decode(value.trim())
        .map_err(|_| GamesError::Invalid(format!("{what} must be hex")))?;
    bytes
        .try_into()
        .map_err(|_| GamesError::Invalid(format!("{what} must be 32 bytes")))
}

impl VerifierSubmitBody {
    /// The submission, and the four fields the signature is checked against. `submitted_by` is deliberately
    /// absent: the service fills it from the address the signature proves.
    fn into_parts(
        self,
    ) -> Result<(verifier::Submission, String, u64, String, String), GamesError> {
        let vectors = self
            .test_vectors
            .into_iter()
            .map(|vector| {
                Ok(verifier::TestVector {
                    name: vector.name,
                    input_hash: hash32(&vector.input_hash, "input_hash")?,
                    expected_output_hash: hash32(&vector.expected_output_hash, "expected_output_hash")?,
                    input: bytes(vector.input.as_deref(), "input")?,
                    expected_output: bytes(vector.expected_output.as_deref(), "expected_output")?,
                })
            })
            .collect::<Result<Vec<_>, GamesError>>()?;
        let submission = verifier::Submission {
            game_id: self.game_id,
            chain_id: self.chain_id,
            version: self.version,
            module_hash: hash32(&self.module_hash, "module_hash")?,
            abi_version: self.abi_version,
            class: verifier::VerifierClass::parse(&self.verifier_class)
                .map_err(|error| GamesError::Invalid(error.to_string()))?,
            input_schema: self.input_schema,
            output_schema: self.output_schema,
            limits: verifier::Limits {
                fuel: self.fuel,
                memory_pages: self.memory_pages,
                max_input_bytes: self.max_input_bytes,
                max_run_ms: self.max_run_ms,
            },
            submitted_by: String::new(),
            vectors,
        };
        Ok((submission, self.nonce, self.timestamp, self.public_key, self.signature))
    }
}

/// The one identity link this service will make. The ids are still in the body so the signature covers them —
/// a proof over a request that did not name what it links would sign nothing.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityLinkBody {
    listing_id: String,
    runtime_id: String,
    chain_id: u32,
    nonce: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifierApproveBody {
    /// The module's exact bytes, hex. The store recomputes SHA3-256 over them and refuses a mismatch, so an
    /// approval always names a module the service can actually run.
    module: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifierRevokeBody {
    reason: String,
}

/// Link Ultra Chess's catalog listing to its built-in runtime. Owner-signed, and the only link there is.
async fn identity_link(
    service: web::Data<GamesService>,
    request: HttpRequest,
    payload: web::Payload,
) -> HttpResponse {
    let body = match read_limited_json::<IdentityLinkBody>(&request, payload, MAX_VERIFIER_SUBMIT_BODY_BYTES)
        .await
    {
        Ok(body) => body,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    let created = service
        .link_chess_identity(
            &body.listing_id,
            &body.runtime_id,
            body.chain_id,
            body.nonce,
            body.timestamp,
            body.public_key,
            body.signature,
        )
        .await;
    cors::apply(
        &request,
        respond(created.map(|created| serde_json::json!({ "success": true, "created": created }))),
    )
}

async fn verifier_submit(
    service: web::Data<GamesService>,
    request: HttpRequest,
    payload: web::Payload,
) -> HttpResponse {
    // A submission carries the bytes of every test vector, so its body is far larger than any other route's.
    // It reads under its own limit rather than widening the shared one.
    let body =
        match read_limited_json::<VerifierSubmitBody>(&request, payload, MAX_VERIFIER_SUBMIT_BODY_BYTES)
            .await
        {
            Ok(body) => body,
            Err(error) => return cors::apply(&request, error_response(&error)),
        };
    let (submission, nonce, timestamp, public_key, signature) = match body.into_parts() {
        Ok(parts) => parts,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    // Decorated on the refusal as well as on the success: a page that cannot read its own refusal cannot tell
    // "the proof was refused" from "the network is down".
    cors::apply(
        &request,
        respond(service.submit_verifier(submission, nonce, timestamp, public_key, signature).await),
    )
}

async fn verifier_approve(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    payload: web::Payload,
) -> HttpResponse {
    // Authorisation before the body: half a megabyte of hex is not read for a caller who has not proved that
    // they may approve anything.
    let operator = match operator_identity(&request) {
        Ok(operator) => operator,
        Err(error) => return error_response(&error),
    };
    let limit = max_verifier_approve_body_bytes();
    let body = match read_limited_json::<VerifierApproveBody>(&request, payload, limit).await {
        Ok(body) => body,
        Err(error) => return error_response(&error),
    };
    let module = match hex::decode(body.module.trim()) {
        Ok(module) if !module.is_empty() => module,
        Ok(_) => return error_response(&GamesError::Invalid("the module is empty".into())),
        Err(_) => return error_response(&GamesError::Invalid("module must be hex".into())),
    };
    // The runtime's own ceiling, so an oversized module is answered before it is hashed or compiled. Bodies
    // past the limit above are refused earlier still, so this catches only the sliver between the two.
    let module_limit = super::adapter::RuntimeLimits::default().max_module_bytes;
    if module.len() > module_limit {
        return error_response(&GamesError::Invalid(format!(
            "the module is larger than the {module_limit} bytes this host loads"
        )));
    }
    respond(service.approve_verifier(&id.into_inner(), &module, operator.as_str()))
}

async fn verifier_revoke(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Json<VerifierRevokeBody>,
) -> HttpResponse {
    // The token is required to revoke, and the reason is required to record why; who revoked is deliberately
    // not stored, because a revocation is a statement about the module rather than about the operator.
    if let Err(error) = operator_identity(&request) {
        return error_response(&error);
    }
    let reason = body.into_inner().reason;
    if reason.trim().is_empty() {
        return error_response(&GamesError::Invalid("a revocation needs a reason".into()));
    }
    respond(service.revoke_verifier(&id.into_inner(), &reason))
}

/// Every version submitted for one game. Public and deliberately narrow: a hash, a class, a status, the
/// versions, when it was decided and who submitted it — never module bytes, never a token, never the
/// operator's derived identity (a hash of the token is still a hash of a secret), never a private note.
/// The one public shape of a verifier version, used by both public reads so they cannot drift apart.
///
/// A hash, a class, a status, the versions and when it was decided. Never module bytes, never a token, and
/// never the operator's derived identity — a hash of a secret is still a hash of a secret.
fn verifier_view(verifier: &super::verifier::Verifier) -> serde_json::Value {
    serde_json::json!({
        "verifier_id": verifier.verifier_id,
        "game_id": verifier.game_id,
        "chain_id": verifier.chain_id,
        "version": verifier.version,
        "verifier_class": verifier.class.as_str(),
        "status": verifier.status.as_str(),
        "module_hash": hex::encode(verifier.module_hash),
        "test_vectors_hash": hex::encode(verifier.test_vectors_hash),
        "abi_version": verifier.abi_version,
        "input_schema": verifier.input_schema,
        "output_schema": verifier.output_schema,
        "submitted_by": verifier.submitted_by,
        "approved_at": verifier.approved_at,
        "revoked_at": verifier.revoked_at,
    })
}

async fn verifier_listing(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let game_id = id.into_inner();
    // Decorated because the Developer Portal reads these in a browser. A GET carrying only `accept` is a simple
    // request, so no preflight is asked for — but the response still has to name the origin, or the page sees
    // "Failed to fetch" instead of the versions it asked for.
    let response = match service.verifier_listing(&game_id) {
        Ok(versions) => {
            let payload: Vec<serde_json::Value> =
                versions.iter().map(verifier_view).collect();
            respond(Ok(serde_json::json!({ "success": true, "game_id": game_id, "verifiers": payload })))
        }
        Err(error) => error_response(&error),
    };
    cors::apply(&request, response)
}

/// One version by the id a submission returned, for a client that holds the id rather than the game.
async fn verifier_public(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let verifier_id = id.into_inner();
    let response = match service.verifier(&verifier_id) {
        Ok(Some(verifier)) => respond(Ok(serde_json::json!({
            "success": true,
            "verifier": verifier_view(&verifier),
        }))),
        Ok(None) => error_response(&GamesError::NotFound("no such verifier".into())),
        Err(error) => error_response(&error),
    };
    cors::apply(&request, response)
}

/// The published test vectors of one version: exactly what an approval executed.
///
/// These are the module's public expectations — an independent implementation is meant to reproduce them —
/// so the bytes are served. The module itself is not: a vector describes what a judge answers, and the
/// judge's bytes are the thing the registry exists to keep out of reach.
async fn verifier_vectors(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let verifier_id = id.into_inner();
    let response = match service.verifier_vectors(&verifier_id) {
        Ok(vectors) if vectors.is_empty() => {
            error_response(&GamesError::NotFound("that verifier published no test vectors".into()))
        }
        Ok(vectors) => respond(Ok(serde_json::json!({
            "success": true,
            "verifier_id": verifier_id,
            "vectors": vectors
                .iter()
                .map(|vector| serde_json::json!({
                    "name": vector.name,
                    "input_hash": hex::encode(vector.input_hash),
                    "expected_output_hash": hex::encode(vector.expected_output_hash),
                    "input": vector.input.as_deref().map(hex::encode),
                    "expected_output": vector.expected_output.as_deref().map(hex::encode),
                }))
                .collect::<Vec<_>>(),
        }))),
        Err(error) => error_response(&error),
    };
    cors::apply(&request, response)
}

pub fn configure_routes(config: &mut web::ServiceConfig) {
    config
        .app_data(json_config())
        .route("/api/games/status", web::get().to(status))
        .route("/api/games/grid/day", web::get().to(grid_day))
        .route("/api/games/days/{game}/{date}", web::get().to(day_view))
        .route("/api/games/catalog", web::post().to(catalog_register))
        .route("/api/games/catalog", web::get().to(catalog_list))
        .route("/api/games/catalog/{game_id}", web::get().to(catalog_game))
        .route("/api/games/catalog/{game_id}/update", web::post().to(catalog_update))
        .route("/api/games/catalog/{game_id}/status", web::post().to(catalog_status))
        .route("/api/games/catalog/{game_id}/deployment", web::post().to(catalog_configure))
        .route("/api/games/catalog/{game_id}/publish", web::post().to(catalog_publish))
        .route("/api/games/catalog/{game_id}/history", web::get().to(catalog_history))
        // A game's reward pool. The owner funds it, proposes what it pays, and takes back only what it has not
        // promised; every write is owner-signed. The two decisions that are neither the owner's nor a player's
        // — approving a policy and naming the adapter — are below, and both carry the operator token.
        .route("/api/games/pools/{game_id}", web::get().to(pool_status))
        .route("/api/games/pools/{game_id}/funding", web::post().to(pool_funding))
        .route("/api/games/pools/{game_id}/policy", web::post().to(pool_policy))
        .route("/api/games/pools/{game_id}/withdraw", web::post().to(pool_withdraw))
        .route(
            "/api/games/pools/{game_id}/policy/{version}/decision",
            web::post().to(pool_policy_decision),
        )
        .route(
            "/api/games/catalog/{game_id}/adapter",
            web::post().to(catalog_approve_adapter),
        )
        // The public surface, under its own prefix so it cannot be mistaken for a game id and so the
        // unpublished view above is never reachable from a player's request by a typo.
        .route("/api/games/identities", web::post().to(identity_link))
        .route("/api/games/verifiers", web::post().to(verifier_submit))
        .route("/api/games/verifiers/{game_id}", web::get().to(verifier_listing))
        .route("/api/games/verifiers/{verifier_id}/public", web::get().to(verifier_public))
        .route(
            "/api/games/verifiers/{verifier_id}/test-vectors",
            web::get().to(verifier_vectors),
        )
        .route("/api/games/verifiers/{game_id}/approve", web::post().to(verifier_approve))
        .route("/api/games/verifiers/{game_id}/revoke", web::post().to(verifier_revoke))
        .route("/api/games/explore", web::get().to(explore_list))
        .route("/api/games/explore/{game_id}", web::get().to(explore_game))
        // A browser on an allowlisted origin asks before it fetches, so the routes it may use answer its
        // preflight. The three public reads may be *read* cross-origin only; the session surface below may
        // be read and posted, because the platform's own pages (dashboard, site) are served from a different
        // origin than this API and a wallet sign-in is a POST with `content-type` and `x-wallet-session`.
        // Without these routes the browser never sends the POST at all and `fetch` rejects with a bare
        // "Failed to fetch", which names no cause — that is the bug this table fixes.
        .route("/api/games/status", web::method(Method::OPTIONS).to(cors::preflight))
        .route("/api/games/explore", web::method(Method::OPTIONS).to(cors::preflight))
        .route("/api/games/explore/{game_id}", web::method(Method::OPTIONS).to(cors::preflight))
        .route("/api/games/auth/challenge", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/auth/verify", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/auth/logout", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/wallet/{address}", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/payouts/{id}", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/grid/day", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/days/{game}/{date}", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/grid/answers", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/chess/results", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/chess/start", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/events", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/matches", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route(
            "/api/games/matches/{game_id}/{match_id}",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/matches/{game_id}/{match_id}/stake",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/matches/{game_id}/{match_id}/start",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/matches/{game_id}/{match_id}/move",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/matches/{game_id}/{match_id}/moves",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route("/api/games/withdraw", web::method(Method::OPTIONS).to(cors::preflight_session))
        // A verifier submission is written by an owner-signed page, not by an operator: the body carries the
        // owner's proof and the service stores it pending approval, which a browser cannot perform. It is a POST
        // with `content-type`, so the browser asks first, and without this route it never sends the body.
        .route("/api/games/identities", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/verifiers", web::method(Method::OPTIONS).to(cors::preflight_session))
        // The Developer Portal's surface: it signs a wallet in and then lists, registers, configures and
        // publishes the games its AppChain owns. Those are owner-*authenticated* (a signed proof in the
        // body) rather than operator-only, so the developer's browser is exactly who they are for.
        .route("/api/games/catalog", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route("/api/games/catalog/{game_id}", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route(
            "/api/games/catalog/{game_id}/update",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/catalog/{game_id}/status",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/catalog/{game_id}/deployment",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/catalog/{game_id}/publish",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/catalog/{game_id}/history",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        // The pool surface is an owner's browser writing with a signed proof, so it answers a preflight like the
        // catalog's own writes. Approval and anything operator-token-shaped stays absent on purpose.
        .route("/api/games/pools/{game_id}", web::method(Method::OPTIONS).to(cors::preflight_session))
        .route(
            "/api/games/pools/{game_id}/funding",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/pools/{game_id}/policy",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        .route(
            "/api/games/pools/{game_id}/withdraw",
            web::method(Method::OPTIONS).to(cors::preflight_session),
        )
        // Approval and revocation, the two platform decisions on a pool, and `/internal/*`, are deliberately
        // absent: they carry the operator token or a game host's HMAC key, and a preflight for them is refused
        // by having no route. A route that is not in this table cannot be reached from another origin. Verifier
        // *submission* is in the table above because it is a developer's owner-signed write, not an operator
        // action.
        // Internal, not public: reached on loopback only, and authenticated before a byte of the body is
        // parsed. The reverse proxy does not route `/internal/*` to this service.
        .route("/internal/v1/game/{game_id}/availability", web::post().to(internal_availability))
        .route("/api/games/auth/challenge", web::post().to(auth_challenge))
        .route("/api/games/auth/verify", web::post().to(auth_verify))
        .route("/api/games/auth/logout", web::post().to(auth_logout))
        .route("/api/games/grid/answers", web::post().to(grid_answer))
        .route("/api/games/chess/results", web::post().to(chess_result))
        .route("/api/games/chess/start", web::post().to(chess_start))
        // Generic: any game whose players want to record an authenticated resignation or agreed draw.
        .route("/api/games/events", web::post().to(signed_event))
        // And the match those events belong to: a signed declaration by its players, in two steps.
        .route("/api/games/matches", web::post().to(match_register))
        .route("/api/games/matches/{game_id}/{match_id}", web::get().to(match_read))
        // The stake a player signs before the game: stored, never sent. It is what pays the winner if this
        // side loses, so it belongs to the match rather than to a game id of its own.
        .route(
            "/api/games/matches/{game_id}/{match_id}/stake",
            web::post().to(match_stake),
        )
        // Both stakes held and one player says go: the only way into a playable PvP match.
        .route(
            "/api/games/matches/{game_id}/{match_id}/start",
            web::post().to(match_start),
        )
        // One signed ply, appended to the transcript. The transcript is public and proved by replay when read,
        // so the read is a plain GET with nothing to authenticate.
        .route(
            "/api/games/matches/{game_id}/{match_id}/move",
            web::post().to(match_move),
        )
        .route(
            "/api/games/matches/{game_id}/{match_id}/moves",
            web::get().to(match_moves),
        )
        .route("/api/games/wallet/{address}", web::get().to(wallet))
        .route("/api/games/withdraw", web::post().to(withdraw))
        .route("/api/games/payouts/{id}", web::get().to(payout));
}

pub async fn run_server(
    service: Arc<GamesService>,
    bind: std::net::SocketAddr,
    cors_origins: Vec<String>,
    operator_token: Option<String>,
    mut shutdown: watch::Receiver<bool>,
) -> std::io::Result<()> {
    // A pool refuses a game it cannot find, and the built-in games are catalogued in code rather than
    // registered. Writing their rows here is what lets a reward be reserved for them at all. Failing closed is
    // deliberate: a service that cannot describe its own games must not accept funding for them.
    service
        .ensure_builtin_games()
        .map_err(|error| std::io::Error::other(format!("the built-in game rows could not be written: {error}")))?;
    let data = web::Data::from(service);
    // Registered even when absent: `OperatorToken(None)` is the fail-closed state, and the handlers answer
    // 404 rather than treating a missing configuration as permission.
    let operator = web::Data::new(OperatorToken(operator_token.map(std::sync::Arc::from)));
    // Registered even when the list is empty: "no origin is allowed" is a decision, not a missing value.
    let allow_list = web::Data::new(cors::AllowList::new(cors_origins));
    let server = HttpServer::new(move || {
        App::new()
            .app_data(data.clone())
            .app_data(allow_list.clone())
            .app_data(operator.clone())
            .configure(configure_routes)
    })
    .bind(bind)?
    .shutdown_timeout(10)
    .run();
    let handle = server.handle();
    tokio::spawn(async move {
        let _ = shutdown.changed().await;
        handle.stop(true).await;
    });
    server.await
}

pub(super) fn error_body(code: &str, message: &str, extra: Option<Value>) -> HttpResponse {
    let mut body = json!({ "success": false, "code": code, "message": message });
    if let (Some(Value::Object(extra)), Value::Object(map)) = (extra, &mut body) {
        map.extend(extra);
    }
    HttpResponse::build(StatusCode::BAD_REQUEST)
        .insert_header(("Cache-Control", "no-store"))
        .json(body)
}

pub(super) fn error_response(error: &GamesError) -> HttpResponse {
    let status = StatusCode::from_u16(error.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let message = match error {
        // The detail of an internal failure is for the operator's log, not for a client.
        GamesError::Internal(detail) => {
            tracing::error!(detail = %detail, "games request failed internally");
            "something went wrong on the server".to_string()
        }
        other => other.to_string(),
    };
    let mut body = json!({ "success": false, "code": error.code(), "message": message });
    if let Value::Object(map) = &mut body {
        match error {
            GamesError::DateMismatch { server_date } => {
                map.insert("server_date".into(), json!(server_date));
            }
            GamesError::BelowMinimum { available, minimum } => {
                map.insert("available_units".into(), json!(available));
                map.insert("min_withdraw_units".into(), json!(minimum));
            }
            _ => {}
        }
    }
    HttpResponse::build(status)
        .insert_header(("Cache-Control", "no-store"))
        .json(body)
}

pub(super) fn respond<T: Serialize>(result: Result<T, GamesError>) -> HttpResponse {
    match result {
        Ok(value) => {
            let mut body = serde_json::to_value(value).unwrap_or(Value::Null);
            if let Value::Object(map) = &mut body {
                map.insert("success".into(), json!(true));
            }
            HttpResponse::Ok()
                .insert_header(("Cache-Control", "no-store"))
                .json(body)
        }
        Err(error) => error_response(&error),
    }
}

/// The caller's address as the reverse proxy reports it, trusted only from a loopback peer: anything
/// else could be forged, and a forged identity would let one client dodge, or pin, another's limit.
fn trusted_client_identity(request: &HttpRequest) -> Option<String> {
    let peer_is_loopback = request
        .peer_addr()
        .is_some_and(|peer| peer.ip().is_loopback());
    if !peer_is_loopback {
        return None;
    }
    request
        .headers()
        .get("X-Forwarded-For")
        .or_else(|| request.headers().get("X-Real-IP"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 64 && value.is_ascii())
        .map(ToOwned::to_owned)
}

async fn status(service: web::Data<GamesService>, request: HttpRequest) -> HttpResponse {
    cors::apply(&request, respond(service.status()))
}

#[derive(Deserialize)]
struct DayQuery {
    date: Option<String>,
    /// The player whose board is asked for. It may be omitted only when a session already names one.
    address: Option<String>,
}

/// The boards the day already generated, as JSON.
///
/// Nothing is decided here that the engine has not already decided: `k`/`o`/`p` are the tile as it stands, and
/// `a` is the engine's own `arms()` for each quarter turn, so a browser indexes an array instead of repeating the
/// rules. The reference route is deliberately absent: the seed is public and a player may derive it, but this
/// route does not hand out an answer.
fn grid_puzzles_json(puzzles: &[ultragrid::Puzzle]) -> Value {
    Value::Array(
        puzzles
            .iter()
            .map(|puzzle| {
                let cells: Vec<Value> = puzzle
                    .cells
                    .iter()
                    .map(|tile| {
                        // `period` is 1 for a tile that cannot be turned, so all four entries agree and a client
                        // can still index without special-casing it.
                        let period = tile.kind.period();
                        let arms: Vec<u8> = (0..4u8)
                            .map(|turn| {
                                ultragrid::Tile {
                                    kind: tile.kind,
                                    orientation: (tile.orientation + turn) % period,
                                }
                                .arms()
                            })
                            .collect();
                        json!({
                            "k": tile.kind as u8,
                            "o": tile.orientation,
                            "p": period,
                            "a": arms,
                        })
                    })
                    .collect();
                json!({
                    "level": puzzle.level,
                    "width": puzzle.width,
                    "height": puzzle.height,
                    "source": puzzle.source,
                    "target": puzzle.target,
                    "par": puzzle.par,
                    "cells": cells,
                })
            })
            .collect(),
    )
}

async fn grid_day(
    service: web::Data<GamesService>,
    request: HttpRequest,
    query: web::Query<DayQuery>,
) -> HttpResponse {
    let today = service.today();
    let date = query.date.clone().unwrap_or_else(|| today.clone());
    // Only today and yesterday: every other date would make the service read the ledger and write a
    // row for a day nobody is playing, which a client could repeat without end.
    let yesterday = shift_date(&today, -1).unwrap_or_default();
    if date != today && date != yesterday {
        return cors::apply(
            &request,
            error_response(&GamesError::Invalid(
                "puzzles are published for today and yesterday only".into(),
            )),
        );
    }
    // A board belongs to an address, so the route has to know which one. The session wins; the query may
    // only agree with it. See `GamesService::day_player` for the whole rule, which is the submission
    // route's own.
    let player = match service.day_player(session_token(&request).as_deref(), query.address.as_deref()) {
        Ok(player) => player,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    // Read outside the cached day: the boards for `(date, player)` never change, the wins do. A page that asks
    // again after a win has to be told, or it offers a level the service has already recorded.
    let solved = match service.solved_levels(&date, &player) {
        Ok(solved) => solved,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    // The day's own reward, if it was reserved — or the reason it paid nothing. Read with the wins, because a page
    // opened after the tenth board has to see the money that was already promised, not be offered a replay.
    let completion = match service.grid_completion(&date, &player) {
        Ok(completion) => completion,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(&request, respond(service.grid_day(&date, &player).await.map(|day| {
        let closes_at = date_start(&date).map(|start| start + 86_400);
        json!({
            "date": day.date,
            "player": hex::encode(day.player),
            "server_date": today,
            "chain_id": service.policy().grid.chain_id,
            "previous_anchor": day.prev_anchor_sequence.map(|sequence| json!({
                "sequence": sequence,
                "root": hex::encode(day.prev_root),
            })),
            "seed": hex::encode(day.seed),
            "commitment": hex::encode(day.commitment),
            // The boards themselves, so a browser can draw one. A phone keeps deriving its own copy from the
            // seed, which is why this key is additive: nothing a phone reads has changed.
            "puzzles": grid_puzzles_json(day.puzzles.as_slice()),
            // What this player has already won on this day. The boards say what to play; this says what is
            // done, so a page opened later shows the day as finished rather than inviting a second play.
            "solved": solved
                .iter()
                .map(|entry| json!({
                    "level": entry.level,
                    "moves": entry.moves,
                    "verified": entry.verified,
                    "outcome": entry.outcome,
                }))
                .collect::<Vec<_>>(),
            "levels": ultragrid::LEVELS_PER_DAY,
            // The day as a whole: every board has a win, and what that was worth. `completion` is null until the
            // tenth board is recorded, and carries `recorded` with a reason when the pool could not pay.
            "completed": solved.len() >= ultragrid::LEVELS_PER_DAY,
            "completion": completion,
            "closes_at": closes_at,
        })
    })))
}

/// One persisted day: its state and roots, exactly as stored, so an owner can inspect them before signing
/// the anchor. Read-only; an unknown day is a 404 and nothing is written.
async fn day_view(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
) -> HttpResponse {
    let (game, date) = path.into_inner();
    cors::apply(&request, respond(service.day_view(&game, &date)))
}

async fn grid_answer(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<GridAnswerRequest>,
) -> HttpResponse {
    let client = trusted_client_identity(&request);
    if let Err(error) = service.require_player(session_token(&request).as_deref(), &body.address) {
        return cors::apply(&request, error_response(&error));
    }
    cors::apply(
        &request,
        respond(
            service
                .submit_grid_answer(body.into_inner(), client.as_deref())
                .await,
        ),
    )
}

/// The largest stake body this route accepts.
///
/// A stake carries a whole signed transfer, hex-encoded: the transfer is a Dilithium-5 public key (2,592 bytes) and
/// signature (4,627 bytes) as JSON byte arrays, which the node itself caps at 32 KiB, so as hex it is about 60 KiB
/// before any JSON. The shared 32 KiB could never hold one — a real device's stake measured 59 KB — and widening it
/// for every route would let any client push that at the sign-in endpoints, so this route declares its own, the
/// same arrangement the event and verifier routes use. 128 KiB leaves room for the terms, the envelope hash and two
/// hex proofs over a 32 KiB envelope.
pub const MAX_STAKE_BODY_BYTES: usize = 128 * 1024;

/// The largest event body this route accepts.
///
/// A draw is two public keys and two signatures, hex (about 20 KB), plus the `result/v1` payload it is
/// bound to, hex (at most 8 KB), plus JSON. The shared 32 KiB is not enough for the worst case, and
/// widening it for every route would let any client push 48 KiB at the sign-in endpoints, so this route
/// declares its own — the same arrangement the verifier submission uses.
pub const MAX_EVENT_BODY_BYTES: usize = 48 * 1024;

async fn signed_event(
    service: web::Data<GamesService>,
    request: HttpRequest,
    payload: web::Payload,
) -> HttpResponse {
    // No session: the signatures are the authentication, and a session would only add a second way to be
    // wrong about who is asking.
    let body = match read_limited_json::<SignedEventRequest>(&request, payload, MAX_EVENT_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(&request, respond(service.submit_signed_event(body).await))
}

/// Register a match, or accept one that is waiting. Signed by a player, never by a session: the declaration is
/// the authentication, exactly as it is for an event.
async fn match_register(
    service: web::Data<GamesService>,
    request: HttpRequest,
    payload: web::Payload,
) -> HttpResponse {
    let body = match read_limited_json::<MatchRequest>(&request, payload, MAX_JSON_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(&request, respond(service.register_match(body).await))
}

/// Hold one side's pre-signed transfer against one active match.
///
/// The route stores the envelope and sends nothing: a stake is not a payment, it is the payment that will be
/// made if this side loses, and the worker submits it when the match is decided. Everything is authenticated by
/// the payer's signature over the terms plus the hash over the bytes, so no session is involved.
async fn match_stake(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
    payload: web::Payload,
) -> HttpResponse {
    let (game_id, match_id) = path.into_inner();
    let body =
        match read_limited_json::<StakeHoldRequest>(&request, payload, MAX_STAKE_BODY_BYTES).await {
            Ok(body) => body,
            Err(error) => return cors::apply(&request, error_response(&error)),
        };
    cors::apply(&request, respond(service.hold_stake(&game_id, &match_id, body)))
}

/// Begin a staked match.
///
/// No session, like every write on this surface: the signature over the start is what proves who is asking, and
/// the body is small — a chain id, a nonce, a timestamp and one proof — so the shared JSON limit is right for it.
async fn match_start(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
    payload: web::Payload,
) -> HttpResponse {
    let (game_id, match_id) = path.into_inner();
    let body =
        match read_limited_json::<MatchStartRequest>(&request, payload, MAX_JSON_BODY_BYTES).await {
            Ok(body) => body,
            Err(error) => return cors::apply(&request, error_response(&error)),
        };
    cors::apply(&request, respond(service.start_match(&game_id, &match_id, body)))
}

/// Append one signed ply to a playing match's transcript.
///
/// The body is small — a chain id, a ply, a move, a nonce, a timestamp and one proof — so the shared JSON limit is
/// right for it. A move is not a result: nothing is settled here, and an illegal move is discovered when the
/// transcript is read, not when it is written.
async fn match_move(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
    payload: web::Payload,
) -> HttpResponse {
    let (game_id, match_id) = path.into_inner();
    let body = match read_limited_json::<MoveRequest>(&request, payload, MAX_JSON_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(&request, respond(service.record_move(&game_id, &match_id, body)))
}

/// A match's transcript, with the board only when the referee has confirmed it.
async fn match_moves(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
) -> HttpResponse {
    let (game_id, match_id) = path.into_inner();
    cors::apply(&request, respond(service.match_moves(&game_id, &match_id)))
}

/// One registered match. A declaration is public: a client needs to know whether its opponent has accepted.
async fn match_read(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, String)>,
) -> HttpResponse {
    let (game_id, match_id) = path.into_inner();
    cors::apply(&request, respond(service.registered_match(&game_id, &match_id)))
}

/// This wallet's Random start for today, issued the first time it is asked for.
///
/// The session is checked against the address in the body before anything is generated: a start is a position a
/// game will be judged from, and handing one to a caller who cannot prove the wallet would file it under an address
/// somebody else plays as.
async fn chess_start(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<ChessStartRequest>,
) -> HttpResponse {
    if let Err(error) = service.require_player(session_token(&request).as_deref(), &body.address) {
        return cors::apply(&request, error_response(&error));
    }
    cors::apply(&request, respond(service.issue_chess_start(&body.address)))
}

async fn chess_result(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<ChessResultRequest>,
) -> HttpResponse {
    let client = trusted_client_identity(&request);
    if let Err(error) = service.require_player(session_token(&request).as_deref(), &body.address) {
        return cors::apply(&request, error_response(&error));
    }
    cors::apply(
        &request,
        respond(
            service
                .submit_chess_result(body.into_inner(), client.as_deref())
                .await,
        ),
    )
}

async fn wallet(
    service: web::Data<GamesService>,
    request: HttpRequest,
    address: web::Path<String>,
) -> HttpResponse {
    cors::apply(&request, respond(service.wallet(&address)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithdrawRequest {
    address: String,
}

async fn withdraw(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<WithdrawRequest>,
) -> HttpResponse {
    if let Err(error) = service.require_player(session_token(&request).as_deref(), &body.address) {
        return cors::apply(&request, error_response(&error));
    }
    cors::apply(&request, respond(service.withdraw(&body.address)))
}

// --- the game catalog ----------------------------------------------------------------------------
//
// Anyone may read. Every change carries a signed owner proof (never a session) and is checked against the
// ledger's current owner of the game's chain.

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterBody {
    nonce: String,
    chain_id: u32,
    name: String,
    #[serde(default)]
    description: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateBody {
    nonce: String,
    name: String,
    #[serde(default)]
    description: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusBody {
    nonce: String,
    status: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeploymentBody {
    nonce: String,
    hosting_model: String,
    /// Required for `owner_hosted`, refused for `ultranet_hosted`.
    #[serde(default)]
    endpoint: Option<String>,
    /// Explicit, both of them: a signer must know exactly which bytes it is signing, so nothing here is
    /// defaulted on the server's side and silently differs from what the wallet believed.
    category: String,
    token_model: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishBody {
    nonce: String,
    published: bool,
    timestamp: u64,
    public_key: String,
    signature: String,
}

/// An owner claiming one L1 transfer for one game's pool. The hash is the claim's subject, so it is part of the
/// signed digest (`pool-fund`) and not a value the server may take from anywhere else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolFundingBody {
    tx_hash: String,
    nonce: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

/// The owner's proposal. Every economic term is explicit, for the same reason the deployment body is: a signer
/// must know exactly which bytes it signed, and a defaulted field would make the server's reading differ from
/// the wallet's.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolPolicyBody {
    reward_units: u64,
    eligible_outcomes: String,
    per_player_per_day: u32,
    per_game_per_day: u64,
    effective_from: u64,
    nonce: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolWithdrawBody {
    amount_units: u64,
    nonce: String,
    timestamp: u64,
    public_key: String,
    signature: String,
}

/// The platform's decision on one proposed policy. Small on purpose: the terms were signed by the owner when
/// they were proposed, so an operator decides on that row rather than re-stating them here. Nothing in this
/// body names the operator — the token is the identity.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyDecisionBody {
    approve: bool,
    /// Why. Stored on the policy row and read back with it, so a rejection can be explained to the owner.
    #[serde(default)]
    note: String,
}

/// The platform naming the adapter whose verdicts may earn a game's rewards. The module bytes are not here:
/// this row records *which* module, and the bytes that were executed live in the verifier registry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdapterApprovalBody {
    module_hash: String,
    adapter_version: u32,
}

#[derive(Deserialize)]
struct CatalogQuery {
    chain_id: Option<u32>,
}

#[derive(Deserialize)]
struct ExploreQuery {
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    q: Option<String>,
}

/// A game's reward pool, as its owner and the platform both read it: funded, reserved, paid, withdrawn and what
/// is left. Public, because the books a player's reward rests on should not be a secret; nothing here moves.
async fn pool_status(service: web::Data<GamesService>, request: HttpRequest, path: web::Path<String>) -> HttpResponse {
    let game_id = path.into_inner();
    cors::apply(&request, respond(service.pool(&game_id)))
}

/// Claim one confirmed L1 transfer for one game's pool. Owner-signed; the ledger must agree, and the hash can
/// fund exactly one game once.
async fn pool_funding(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<String>,
    body: web::Json<PoolFundingBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let game_id = path.into_inner();
    let proof = proof(body.nonce, body.timestamp, body.public_key, body.signature);
    cors::apply(&request, respond(service.pool_fund(&game_id, &body.tx_hash, proof).await))
}

/// Register the owner's proposed reward policy. It is inert until the platform approves it, which is an operator
/// action and has no route here.
async fn pool_policy(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<String>,
    body: web::Json<PoolPolicyBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let game_id = path.into_inner();
    let terms = crate::games::pools::PolicyTerms {
        reward_units: body.reward_units,
        eligible_outcomes: body.eligible_outcomes,
        per_player_per_day: body.per_player_per_day,
        per_game_per_day: body.per_game_per_day,
        effective_from: body.effective_from,
    };
    let proof = proof(body.nonce, body.timestamp, body.public_key, body.signature);
    cors::apply(&request, respond(service.policy_propose(&game_id, terms, proof).await))
}

/// The owner takes back unreserved funds. The service refuses an amount the pool has already promised, so a
/// withdrawal can never strand a reward that was reserved before it.
async fn pool_withdraw(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<String>,
    body: web::Json<PoolWithdrawBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let game_id = path.into_inner();
    let proof = proof(body.nonce, body.timestamp, body.public_key, body.signature);
    cors::apply(&request, respond(service.pool_withdraw(&game_id, body.amount_units, proof).await))
}

/// The platform's decision on one proposed policy: approve it, or reject it with a note.
///
/// Operator-only, and the operator is the token holder and nobody else: the body cannot name them. Approval
/// re-checks the platform ceilings and that the pool can pay at least one reward at that level, so an approved
/// policy never promises what the pool cannot honour. Until this call, the proposal is `proposed` and pays
/// nothing — which is what the owner's own route can and cannot do.
///
/// Authorisation comes before the body, as it does for the verifier approval: a caller that has not proved it
/// may decide anything does not get to make the server read a body.
async fn pool_policy_decision(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<(String, u32)>,
    payload: web::Payload,
) -> HttpResponse {
    let operator = match operator_identity(&request) {
        Ok(operator) => operator,
        Err(error) => return error_response(&error),
    };
    let body = match read_limited_json::<PolicyDecisionBody>(&request, payload, MAX_JSON_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => return error_response(&error),
    };
    let (game_id, version) = path.into_inner();
    respond(service.platform_decide_policy(&game_id, version, body.approve, &operator, &body.note))
}

/// The platform names the one adapter whose verdicts may earn a game's rewards. Operator-only, for the same
/// reason approval of a policy is: it is what turns a game from `record_only` into one that can pay.
///
/// The hash is checked for shape here and for meaning in the service, which refuses a game nobody registered.
async fn catalog_approve_adapter(
    service: web::Data<GamesService>,
    request: HttpRequest,
    path: web::Path<String>,
    payload: web::Payload,
) -> HttpResponse {
    let operator = match operator_identity(&request) {
        Ok(operator) => operator,
        Err(error) => return error_response(&error),
    };
    let body = match read_limited_json::<AdapterApprovalBody>(&request, payload, MAX_JSON_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => return error_response(&error),
    };
    let module_hash: [u8; 32] = match hex::decode(body.module_hash.trim()) {
        Ok(bytes) if bytes.len() == 32 => {
            let mut hash = [0u8; 32];
            hash.copy_from_slice(&bytes);
            hash
        }
        Ok(_) => {
            return error_response(&GamesError::Invalid("module_hash must be 64 hexadecimal characters".into()))
        }
        Err(_) => return error_response(&GamesError::Invalid("module_hash must be hex".into())),
    };
    let game_id = path.into_inner();
    respond(service.platform_approve_adapter(&game_id, module_hash, body.adapter_version, &operator))
}

/// What this deployment does with ULTRA for **catalog** games it does not run itself. Both stay false: entry
/// payments and catalog rewards exist as architecture and are not enabled, so the flag travels with the data
/// rather than being assumed by a UI.
///
/// A built-in game is not described here, and must not be: its flag and its approved policy are per game, and
/// they travel in that game's `runtime` block. Reading this block for one of those would publish the platform's
/// default as the game's state, which is exactly the mistake that described a paying game as unable to pay.
fn catalog_economics() -> Value {
    json!({ "entry_payments_enabled": false, "rewards_enabled": false })
}

/// Attach a listing's runtime to its public payload.
///
/// Additive: every field the catalog already published stays where it was, so an existing consumer keeps working,
/// and a game this deployment does not run simply has no `runtime` key. The runtime is resolved from the compiled
/// identity table and the store — never from the request — so a page cannot ask for a runtime it did not get.
fn with_runtime(service: &GamesService, game: super::catalog::PublicGame) -> Value {
    let runtime = service.listing_runtime_status(&game.game_id);
    let mut value = serde_json::to_value(&game).unwrap_or(Value::Null);
    if let (Some(runtime), Some(object)) = (runtime, value.as_object_mut()) {
        object.insert("runtime".to_string(), serde_json::to_value(runtime).unwrap_or(Value::Null));
    }
    value
}

fn proof(nonce: String, timestamp: u64, public_key: String, signature: String) -> AdminProof {
    AdminProof { nonce, timestamp, public_key, signature }
}

/// A game id is 32 lowercase hex characters; anything else cannot name a game.
fn game_id_or_404(id: String) -> Result<String, GamesError> {
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        Ok(id)
    } else {
        Err(GamesError::NotFound("no such game".into()))
    }
}

async fn catalog_register(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<RegisterBody>,
) -> HttpResponse {
    let body = body.into_inner();
    cors::apply(
        &request,
        respond(
            service
                .catalog_register(body.chain_id, &body.name, &body.description, proof(body.nonce, body.timestamp, body.public_key, body.signature))
                .await,
        ),
    )
}

/// The owner a request is reading as: the wallet its session proves, or the refusal to send back.
///
/// There is no fallback and no parameter. A catalog read that took an address from the caller would be a read
/// anyone could perform for anyone, so the address comes from `require_session_address` and from nowhere else;
/// a `chain_id` in the query filters the rows and proves nothing about them.
fn owner_of(service: &GamesService, request: &HttpRequest) -> Result<String, GamesError> {
    service.require_session_address(session_token(request).as_deref())
}

/// The chain's games, for its current owner — unpublished ones included, strangers' chains excluded.
async fn catalog_list(
    service: web::Data<GamesService>,
    request: HttpRequest,
    query: web::Query<CatalogQuery>,
) -> HttpResponse {
    let owner = match owner_of(service.as_ref(), &request) {
        Ok(owner) => owner,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        respond(
            service
                .catalog_games_owned_by(&owner, query.chain_id)
                .await
                .map(|games| json!({ "games": games })),
        ),
    )
}

async fn catalog_game(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let owner = match owner_of(service.as_ref(), &request) {
        Ok(owner) => owner,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        match game_id_or_404(id.into_inner()) {
            Ok(id) => respond(service.catalog_game_owned_by(&owner, &id).await),
            Err(error) => error_response(&error),
        },
    )
}

async fn catalog_history(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let owner = match owner_of(service.as_ref(), &request) {
        Ok(owner) => owner,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        match game_id_or_404(id.into_inner()) {
            Ok(id) => respond(
                service
                    .catalog_history_owned_by(&owner, &id)
                    .await
                    .map(|entries| json!({ "history": entries })),
            ),
            Err(error) => error_response(&error),
        },
    )
}

async fn catalog_update(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Json<UpdateBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let id = match game_id_or_404(id.into_inner()) {
        Ok(id) => id,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        respond(
            service
                .catalog_update(&id, &body.name, &body.description, proof(body.nonce, body.timestamp, body.public_key, body.signature))
                .await,
        ),
    )
}

async fn catalog_status(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Json<StatusBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let id = match game_id_or_404(id.into_inner()) {
        Ok(id) => id,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        respond(
            service
                .catalog_set_status(&id, &body.status, proof(body.nonce, body.timestamp, body.public_key, body.signature))
                .await,
        ),
    )
}

async fn catalog_configure(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Json<DeploymentBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let id = match game_id_or_404(id.into_inner()) {
        Ok(id) => id,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        respond(
            service
                .catalog_configure(
                    &id,
                    &body.hosting_model,
                    body.endpoint.as_deref(),
                    &body.category,
                    &body.token_model,
                    proof(body.nonce, body.timestamp, body.public_key, body.signature),
                )
                .await,
        ),
    )
}

async fn catalog_publish(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Json<PublishBody>,
) -> HttpResponse {
    let body = body.into_inner();
    let id = match game_id_or_404(id.into_inner()) {
        Ok(id) => id,
        Err(error) => return cors::apply(&request, error_response(&error)),
    };
    cors::apply(
        &request,
        respond(
            service
                .catalog_set_published(&id, body.published, proof(body.nonce, body.timestamp, body.public_key, body.signature))
                .await,
        ),
    )
}

async fn explore_list(
    service: web::Data<GamesService>,
    query: web::Query<ExploreQuery>,
    request: HttpRequest,
) -> HttpResponse {
    let query = query.into_inner();
    // Filtering is the whole query surface: `category` and `q`. There is no paging, because the contract
    // has none and a page that invented `limit`/`offset` here would silently truncate a catalog.
    cors::apply(
        &request,
        respond(
            service
                .catalog_published(query.category.as_deref(), query.q.as_deref())
                .map(|games| {
                    let games: Vec<Value> = games
                        .into_iter()
                        .map(|game| with_runtime(service.as_ref(), game))
                        .collect();
                    json!({ "games": games, "economics": catalog_economics() })
                }),
        ),
    )
}

async fn explore_game(
    service: web::Data<GamesService>,
    id: web::Path<String>,
    request: HttpRequest,
) -> HttpResponse {
    // Wrapped, not bare: a game page must be able to answer "is this deployment's ULTRA usage real?"
    // with the same flags the catalog shows, instead of assuming them.
    // A refusal is decorated too: a page that cannot read its own 404 cannot tell "withdrawn" from
    // "unreachable".
    cors::apply(
        &request,
        respond(
            game_id_or_404(id.into_inner())
                .and_then(|id| service.catalog_published_game(&id))
                .map(|game| json!({ "game": with_runtime(service.as_ref(), game), "economics": catalog_economics() })),
        ),
    )
}

// --- owner-hosted availability -------------------------------------------------------------------
//
// The one signed route on this service. Everything about it is ordered so that nothing is learned by an
// unauthenticated caller: no route, no such game and no such key all answer the same way, the signature is
// checked before the body is parsed, and the reply carries a status rather than the game.

/// A report is one small object. The limit is enforced on the bytes received, because the size limit on
/// JSON extraction does not apply to a handler that reads the raw body (and must, since it is signed).
const MAX_ANNOUNCEMENT_BODY_BYTES: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AvailabilityBody {
    /// `available` or `unavailable`. Two values only: a game may say it is up or down, and may not assert
    /// a verdict only the platform can make.
    state: String,
}

async fn internal_availability(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
    body: web::Bytes,
) -> HttpResponse {
    let id = match game_id_or_404(id.into_inner()) {
        Ok(id) => id,
        Err(error) => return error_response(&error),
    };
    // No master key, no such game, or a game that is not owner-hosted: the route does not exist. Answering
    // differently would let a caller enumerate the catalog through an internal surface.
    let Some(verifier) = service.announcement_verifier(&id) else {
        return error_response(&GamesError::NotFound("no such route".into()));
    };
    if body.len() > MAX_ANNOUNCEMENT_BODY_BYTES {
        return error_response(&GamesError::Invalid("the request body is too large".into()));
    }
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let authenticated = verifier.verify(
        &header(peer::HEADER_PEER),
        &header(peer::HEADER_TIMESTAMP),
        &header(peer::HEADER_NONCE),
        &header(peer::HEADER_SIGNATURE),
        request.method().as_str(),
        request.path(),
        &body,
        service.now(),
    );
    if authenticated == Err(PeerError::Unauthenticated) {
        // One answer for a bad signature, a stale clock, a replayed nonce and a wrong game alike.
        return error_response(&GamesError::PeerUnauthenticated);
    }
    let report: AvailabilityBody = match serde_json::from_slice(&body) {
        Ok(report) => report,
        Err(error) => {
            return error_response(&GamesError::Invalid(format!("the request body is not valid: {error}")))
        }
    };
    respond(service.record_announced_availability(&id, &report.state))
}

/// The wallet session a request carries, if any. It travels in its own header because the reverse proxy
/// strips `Authorization` from the games routes.
fn session_token(request: &HttpRequest) -> Option<String> {
    request
        .headers()
        .get("X-Wallet-Session")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChallengeRequest {
    address: String,
    purpose: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyRequest {
    challenge_id: String,
    public_key: String,
    signature: String,
}

async fn auth_challenge(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<ChallengeRequest>,
) -> HttpResponse {
    // Decorated even when it refuses: a page that cannot read its own refusal cannot tell "this wallet is
    // rate limited" from "the network is down", which is the difference the dashboard shows the player.
    cors::apply(&request, respond(service.auth_challenge(&body.address, &body.purpose)))
}

async fn auth_verify(
    service: web::Data<GamesService>,
    request: HttpRequest,
    body: web::Json<VerifyRequest>,
) -> HttpResponse {
    cors::apply(
        &request,
        respond(service.auth_verify(&body.challenge_id, &body.public_key, &body.signature)),
    )
}

async fn auth_logout(service: web::Data<GamesService>, request: HttpRequest) -> HttpResponse {
    let Some(token) = session_token(&request) else {
        return cors::apply(&request, error_response(&GamesError::AuthRequired));
    };
    cors::apply(
        &request,
        respond(service.auth_logout(&token).map(|()| json!({ "signed_out": true }))),
    )
}

async fn payout(
    service: web::Data<GamesService>,
    request: HttpRequest,
    id: web::Path<String>,
) -> HttpResponse {
    let id = id.into_inner();
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return cors::apply(
            &request,
            error_response(&GamesError::Invalid(
                "a payout id is 32 lowercase hexadecimal characters".into(),
            )),
        );
    }
    cors::apply(
        &request,
        match service.payout_status(&id) {
            Ok(Some(view)) => respond(Ok(view)),
            Ok(None) => HttpResponse::NotFound()
                .insert_header(("Cache-Control", "no-store"))
                .json(json!({ "success": false, "code": "not_found", "message": "no such payout" })),
            Err(error) => error_response(&error),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{
        body::to_bytes,
        test::{call_service, init_service, TestRequest},
    };

    fn request_from(peer: &str, forwarded: Option<&str>) -> HttpRequest {
        let mut request = TestRequest::default().peer_addr(peer.parse().unwrap());
        if let Some(value) = forwarded {
            request = request.insert_header(("X-Forwarded-For", value));
        }
        request.to_http_request()
    }

    #[test]
    fn the_forwarded_address_is_trusted_only_from_the_local_proxy() {
        assert_eq!(
            trusted_client_identity(&request_from(
                "127.0.0.1:5000",
                Some("198.51.100.7, 10.0.0.1")
            ))
            .as_deref(),
            Some("198.51.100.7")
        );
        // A client talking to the service directly cannot choose its own identity.
        assert_eq!(
            trusted_client_identity(&request_from("203.0.113.5:5000", Some("198.51.100.7"))),
            None
        );
        assert_eq!(
            trusted_client_identity(&request_from("127.0.0.1:5000", None)),
            None
        );
        assert_eq!(
            trusted_client_identity(&request_from("127.0.0.1:5000", Some(&"9".repeat(65)))),
            None
        );
        assert_eq!(
            trusted_client_identity(&request_from("127.0.0.1:5000", Some(""))),
            None
        );
    }

    #[actix_web::test]
    async fn an_internal_failure_never_shows_its_detail_to_the_client() {
        let response = error_response(&GamesError::Internal(
            "database at /var/lib/ultranet-games exploded".into(),
        ));
        assert_eq!(response.status(), 500);
        let body =
            String::from_utf8(to_bytes(response.into_body()).await.unwrap().to_vec()).unwrap();
        assert!(!body.contains("/var/lib"), "{body}");
        assert!(body.contains("internal_error"));
    }

    #[actix_web::test]
    async fn the_error_codes_and_statuses_are_stable() {
        let cases = [
            (GamesError::Disabled, 503, "service_disabled"),
            (GamesError::PayoutsPaused, 503, "payouts_paused"),
            (GamesError::Invalid("x".into()), 400, "invalid_request"),
            (
                GamesError::DateMismatch {
                    server_date: "2026-11-16".into(),
                },
                400,
                "date_mismatch",
            ),
            (GamesError::AnswerRefused("x".into()), 400, "answer_refused"),
            (GamesError::ChainUnavailable, 503, "chain_unavailable"),
            (GamesError::Conflict, 409, "game_id_conflict"),
            (
                GamesError::BelowMinimum {
                    available: 1,
                    minimum: 100,
                },
                429,
                "below_minimum",
            ),
            (GamesError::PayoutDailyCap, 429, "payout_daily_cap"),
            (GamesError::InvalidKey, 401, "invalid_key"),
            (GamesError::GameSuspended, 403, "game_suspended"),
            (GamesError::ResultConflict, 409, "result_conflict"),
            (GamesError::GameLimit, 429, "game_daily_limit"),
            (GamesError::OwnerLimit, 429, "owner_game_limit"),
            (GamesError::RegistrationLimit, 429, "registration_limit"),
            (GamesError::PlayerLimit, 429, "player_daily_limit"),
            (GamesError::NotFound("x".into()), 404, "not_found"),
            (GamesError::VerifierNotApproved("x".into()), 409, "verifier_not_approved"),
            // A read the answer depends on failing is the service's problem, not the caller's: 503, not 400.
            (GamesError::ServiceUnavailable, 503, "service_unavailable"),
        ];
        for (error, status, code) in cases {
            assert_eq!(error.status(), status);
            assert_eq!(error.code(), code);
        }
    }

    // --- the cross-origin surface ---------------------------------------------------------------
    //
    // The dashboard (`dashboard.ultranetwork.cc`) and the site (`ultranetwork.cc`) are served from a
    // different origin than this API, which is why the first wallet request used to die in the browser with
    // a bare "Failed to fetch": the preflight had no route, so the POST was never sent. These tests pin
    // which routes answer a preflight and which refuse one by not existing.

    fn app_with_origins(
        origins: Vec<String>,
    ) -> App<
        impl actix_web::dev::ServiceFactory<
            actix_web::dev::ServiceRequest,
            Config = (),
            Response = actix_web::dev::ServiceResponse,
            Error = actix_web::Error,
            InitError = (),
        >,
    > {
        App::new()
            .app_data(web::Data::new(cors::AllowList::new(origins)))
            .configure(configure_routes)
    }

    fn preflight(origin: &str, path: &str, method: &str) -> TestRequest {
        TestRequest::default()
            .method(Method::OPTIONS)
            .uri(path)
            .insert_header(("Origin", origin))
            .insert_header(("Access-Control-Request-Method", method))
            .insert_header(("Access-Control-Request-Headers", "content-type,x-wallet-session"))
    }

    #[actix_web::test]
    async fn the_session_surface_answers_a_preflight_from_an_allowlisted_origin() {
        let service = init_service(app_with_origins(vec![
            "https://dashboard.ultranetwork.cc".into(),
        ]))
        .await;
        for path in [
            "/api/games/auth/challenge",
            "/api/games/auth/verify",
            "/api/games/auth/logout",
            "/api/games/wallet/00c645507c430f56dbade6619ce6d3796ea13ff91bf7c7b4ab9c05f20a7851",
            "/api/games/payouts/0123456789abcdef0123456789abcdef",
            "/api/games/grid/day",
            "/api/games/days/grid/2026-12-08",
            "/api/games/grid/answers",
            "/api/games/chess/results",
            "/api/games/events",
            "/api/games/matches",
            // Holding a stake is a player's own signed write, like a declaration: the payer's key and the hash
            // over the transfer are the whole authentication, so a browser is exactly who it is for.
            "/api/games/matches/530bc94d06453de7d659cf0c5ca53487/9a1c4f70-2b3d-4e6a-8c15-7f0e3d2b1a90/stake",
            "/api/games/withdraw",
            // Verifier submission, because it is a developer's owner-signed write and not an operator action:
            // the body carries the proof and what it creates waits for an operator to approve.
            "/api/games/verifiers",
            // The Developer Portal's own surface: pick a chain, prove ownership, register and publish.
            "/api/games/catalog",
            "/api/games/catalog/00000000000000000000000000000000",
            "/api/games/catalog/00000000000000000000000000000000/update",
            "/api/games/catalog/00000000000000000000000000000000/status",
            "/api/games/catalog/00000000000000000000000000000000/deployment",
            "/api/games/catalog/00000000000000000000000000000000/publish",
            "/api/games/catalog/00000000000000000000000000000000/history",
        ] {
            let response = call_service(
                &service,
                preflight("https://dashboard.ultranetwork.cc", path, "POST").to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::NO_CONTENT, "{path}");
            assert_eq!(
                response.headers().get("access-control-allow-origin").unwrap(),
                "https://dashboard.ultranetwork.cc",
                "{path}"
            );
            let headers = response
                .headers()
                .get("access-control-allow-headers")
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            assert!(headers.contains("content-type"), "{path}: {headers}");
            assert!(headers.contains("x-wallet-session"), "{path}: {headers}");
        }
    }

    /// The operator half of the verifier prefix, and `/internal/*`, stay same-origin: a developer's browser may
    /// submit a verifier (the test above) and may not approve or revoke one.
    #[actix_web::test]
    async fn the_approval_and_internal_routes_do_not_answer_a_preflight() {
        let service = init_service(app_with_origins(vec![
            "https://dashboard.ultranetwork.cc".into(),
        ]))
        .await;
        for path in [
            "/api/games/verifiers/00000000000000000000000000000000/approve",
            "/api/games/verifiers/00000000000000000000000000000000/revoke",
            "/api/games/pools/00000000000000000000000000000000/policy/1/decision",
            "/api/games/catalog/00000000000000000000000000000000/adapter",
            "/internal/v1/game/00000000000000000000000000000000/availability",
        ] {
            let response = call_service(
                &service,
                preflight("https://dashboard.ultranetwork.cc", path, "POST").to_request(),
            )
            .await;
            assert_ne!(response.status(), StatusCode::NO_CONTENT, "{path} must not be pre-approved");
            assert!(
                response.headers().get("access-control-allow-origin").is_none(),
                "{path} must not be told it may proceed"
            );
        }
    }

    /// A preflight is not authorization: it lets the portal's browser send the body, and the body's owner proof
    /// is what decides. So the same path is still refused to any other origin, and for any method but a read or
    /// a post — the route answers an ask, it does not grant the submission.
    #[actix_web::test]
    async fn a_verifier_submission_preflight_grants_nothing_by_itself() {
        let service = init_service(app_with_origins(vec![
            "https://dashboard.ultranetwork.cc".into(),
        ]))
        .await;
        for (origin, method) in [
            ("https://evil.example", "POST"),
            ("null", "POST"),
            ("https://dashboard.ultranetwork.cc", "PUT"),
            ("https://dashboard.ultranetwork.cc", "DELETE"),
        ] {
            let response = call_service(
                &service,
                preflight(origin, "/api/games/verifiers", method).to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin} {method}");
            assert!(
                response.headers().get("access-control-allow-origin").is_none(),
                "{origin} {method} must not be told it may proceed"
            );
        }
    }

    #[actix_web::test]
    async fn the_catalog_preflight_still_refuses_a_write() {
        let service = init_service(app_with_origins(vec!["https://ultranetwork.cc".into()])).await;
        let response = call_service(
            &service,
            preflight("https://ultranetwork.cc", "/api/games/status", "POST").to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response.headers().get("access-control-allow-origin").is_none());
    }

    /// The committed submission package is a body **this route** reads.
    ///
    /// `VerifierSubmitBody` refuses unknown fields, so a package generated from the vectors alone could still be
    /// refused at the door for a field named `class` instead of `verifier_class` — and the operator would find that
    /// out after signing it. This is the gap between the package and the route, closed here: the bytes an operator
    /// signs deserialise, the vectors decode, and the set hashes to the commitment the manifest publishes.
    #[test]
    fn the_committed_package_is_a_body_this_route_accepts() {
        let committed = include_str!("../../deploy/games-gate2/p3-2/submission-body.json");
        let body: VerifierSubmitBody =
            serde_json::from_str(committed).expect("the package is a body this route reads");

        let (submission, nonce, timestamp, public_key, signature) =
            body.into_parts().expect("every field decodes");
        assert_eq!(submission.version, 2, "the package is the second judge");
        assert_eq!(submission.input_schema, "result/v2");
        assert_eq!(submission.vectors.len(), 24);
        // As committed it is unsigned, which is why nothing here posts it: the four fields below are the wallet's.
        assert!(nonce.is_empty() && timestamp == 0 && public_key.is_empty() && signature.is_empty());

        // The bytes the route just decoded are the vectors the manifest commits to.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../deploy/games-gate2/p3-2/manifest.json"))
                .expect("the manifest is JSON");
        assert_eq!(
            hex::encode(verifier::vectors_hash(&submission.vectors)),
            manifest["submission"]["test_vectors_hash"]
                .as_str()
                .expect("the manifest publishes the commitment"),
        );
    }
}
