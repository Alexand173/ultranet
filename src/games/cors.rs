//! Cross-origin access to the public catalog, and nothing else.
//!
//! The Games Reward Service is designed to be published **same-origin** with the site: the reverse proxy
//! serves `/api/games/*` from `api.example.com` and the site's server-side reads need no CORS at all. When
//! a deployment instead publishes the catalog on a different origin from the site, a browser refuses to
//! hand the response to the page unless this service says which origins may read it.
//!
//! So the allowlist is explicit and empty by default:
//!
//! * empty → no `Access-Control-*` header is ever sent, which is exactly the same-origin deployment;
//! * `GAMES_CORS_ORIGINS=https://ultranetwork.cc` → that one origin, and only that one, may read the three
//!   public GET routes from a browser;
//! * a wildcard is refused at startup, not silently narrowed: `*` turns every page on the internet into a
//!   reader of this API, and an operator who wrote it meant something else;
//! * credentials are never allowed. This service has no cookie session — money only ever moves to the
//!   address that was credited — so `Access-Control-Allow-Credentials` has no business here, and sending
//!   it would be the one thing that makes a wildcard dangerous.
//!
//! Two profiles, and the difference between them is what a page may *do*, not who it is:
//!
//! * **read** — `status`, `explore`, `explore/{id}`. `GET` only, and the only header a preflight may ask
//!   for is `accept`. This is the catalog, and a page that may read it may not post anything.
//! * **session** — the wallet surface: `/auth/*`, the wallet and payout reads, and the player's own writes
//!   (answers, results, events, matches, withdrawal), plus the Developer Portal's own writes described
//!   below. `GET` and `POST`, with `content-type` and `x-wallet-session`, because a signed-in page sends a
//!   JSON body and a bearer token in that header.
//!
//! The second profile exists because the platform's own pages are served from a different origin than this
//! API (`dashboard.ultranetwork.cc` and `ultranetwork.cc` against `api.ultranetwork.cc`). Without it, signing
//! a wallet in from the dashboard fails in the browser before the request is ever sent: the preflight has no
//! route, so `fetch` rejects with a bare "Failed to fetch" that says nothing about the cause.
//!
//! The session profile exists for the **Developer Portal** at `/games/developers`, which is a page on the
//! site: it signs a wallet in, lists the games the wallet's AppChain owns, and registers, configures and
//! publishes one. Those are the `/catalog` reads and writes, and they belong here because the developer is a
//! wallet-authenticated owner acting in a browser. It does not change what the public catalog shows: the
//! portal is a different surface that reads the same rows.
//!
//! What stays same-origin and is deliberately **not** cross-origin usable: verifier approval and revocation,
//! and `/internal/*`. Those carry the operator token or a game host's HMAC key, and an operator surface
//! reachable from a page is an operator surface reachable from any page that origin is ever made to load. A
//! developer is not an operator, so a developer's browser has no business approving a verifier.
//!
//! Verifier *submission* is the one verifier route that is cross-origin usable, and only because it is the
//! developer's own write: the body carries an owner proof over the submission's `chain_id`, which the service
//! checks against that chain's current owner, and what the submission creates waits for an operator to
//! approve. The preflight only lets the browser send the request; it grants nothing, and the proof — not the
//! origin — is what decides.
//!
//! `Access-Control-Allow-Credentials` is still never sent: the session is a header the page sets, not a
//! cookie the browser attaches, so there is nothing to credential and nothing a wildcard could combine with.

use actix_web::{
    http::{
        header::{
            HeaderValue, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
            ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_MAX_AGE, VARY,
        },
    },
    web, HttpRequest, HttpResponse,
};

/// The methods a browser on an allowlisted origin may use. `OPTIONS` is the preflight itself.
pub const ALLOWED_METHODS: &str = "GET, OPTIONS";

/// The only request header the catalog reads. Sending a broader list would widen the preflight without
/// giving the page anything it uses.
pub const ALLOWED_HEADERS: &str = "Accept";

/// The methods the session profile offers: a signed-in page reads its wallet and posts its own games.
pub const SESSION_METHODS: &str = "GET, POST, OPTIONS";

/// The headers the session profile offers. `content-type` because every write is JSON, and
/// `x-wallet-session` because that is where the sign-in puts the token — the reverse proxy strips
/// `Authorization` on these routes, so a browser cannot use it.
pub const SESSION_HEADERS: &str = "accept, content-type, x-wallet-session";

/// How long a browser may cache the preflight result, in seconds.
pub const PREFLIGHT_MAX_AGE: u32 = 600;

/// The most origins one deployment may list, and the longest origin accepted. Bounded so a bad value is a
/// startup error rather than an unbounded compare on every request.
pub const MAX_ORIGINS: usize = 16;
pub const MAX_ORIGIN_CHARS: usize = 253;

/// The origins a deployment has allowed. Immutable after startup.
#[derive(Clone, Debug, Default)]
pub struct AllowList {
    origins: Vec<String>,
}

impl AllowList {
    /// No cross-origin reader. The same-origin deployment.
    pub fn none() -> AllowList {
        AllowList { origins: Vec::new() }
    }

    pub fn new(origins: Vec<String>) -> AllowList {
        AllowList { origins }
    }

    pub fn is_empty(&self) -> bool {
        self.origins.is_empty()
    }

    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// The canonical origin when this request may be read cross-origin, otherwise `None`.
    ///
    /// An opaque `null` origin (a sandboxed frame, a `file://` page) is never a match, whatever the list
    /// says, because it identifies no site: allowing it would allow every such page.
    pub fn allows(&self, origin: Option<&str>) -> Option<&str> {
        let origin = origin?.trim();
        if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
            return None;
        }
        self.origins
            .iter()
            .find(|allowed| allowed.eq_ignore_ascii_case(origin))
            .map(String::as_str)
    }
}

/// `GAMES_CORS_ORIGINS` → the list a request is matched against.
///
/// Values are bare `http(s)` origins: scheme, host and optional port. A wildcard, a path, a query, a
/// trailing slash or a missing scheme is an error, because each of them means the operator expected
/// something this service cannot safely do.
pub fn parse_origins(raw: &str) -> Result<Vec<String>, String> {
    let mut origins: Vec<String> = Vec::new();
    for entry in raw.split(',') {
        let origin = entry.trim();
        if origin.is_empty() {
            continue;
        }
        if origin == "*" {
            return Err(
                "GAMES_CORS_ORIGINS does not allow a wildcard origin: list each site origin exactly, or leave it unset for a same-origin deployment"
                    .into(),
            );
        }
        if origin.eq_ignore_ascii_case("null") {
            return Err("GAMES_CORS_ORIGINS must not contain 'null': it names no site".into());
        }
        let lowered = origin.to_ascii_lowercase();
        let rest = match lowered
            .strip_prefix("https://")
            .or_else(|| lowered.strip_prefix("http://"))
        {
            Some(rest) => rest,
            None => {
                return Err(format!(
                    "invalid CORS origin '{origin}': use an http:// or https:// origin"
                ))
            }
        };
        if rest.is_empty() {
            return Err(format!("invalid CORS origin '{origin}': it has no host"));
        }
        if rest.contains('/') || rest.contains('?') || rest.contains('#') {
            return Err(format!(
                "invalid CORS origin '{origin}': an origin has no path, query or fragment"
            ));
        }
        if lowered.chars().count() > MAX_ORIGIN_CHARS {
            return Err(format!(
                "invalid CORS origin '{origin}': longer than {MAX_ORIGIN_CHARS} characters"
            ));
        }
        if !origins.contains(&lowered) {
            origins.push(lowered);
        }
    }
    if origins.len() > MAX_ORIGINS {
        return Err(format!(
            "GAMES_CORS_ORIGINS lists {} origins; at most {MAX_ORIGINS} are accepted",
            origins.len()
        ));
    }
    Ok(origins)
}

/// The allowlist this request's app was started with, if it has one.
///
/// A test app built without one behaves exactly like a deployment with no `GAMES_CORS_ORIGINS`: no
/// `Access-Control-*` header is added, and no route becomes readable from another origin by accident.
fn configured(request: &HttpRequest) -> Option<&AllowList> {
    request.app_data::<web::Data<AllowList>>().map(|data| data.as_ref())
}

fn request_origin(request: &HttpRequest) -> Option<&str> {
    request.headers().get("Origin").and_then(|value| value.to_str().ok())
}

/// Add the header that makes this response readable by an allowlisted origin. Every other response is
/// returned untouched.
pub fn apply(request: &HttpRequest, mut response: HttpResponse) -> HttpResponse {
    let allowed = configured(request)
        .and_then(|allow| allow.allows(request_origin(request)))
        .map(str::to_string);
    if let Some(origin) = allowed {
        if let Ok(value) = HeaderValue::from_str(&origin) {
            let headers = response.headers_mut();
            headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, value);
            headers.append(VARY, HeaderValue::from_static("Origin"));
        }
    }
    response
}

/// One cross-origin profile: what a page may ask for, and what to say when it asks for more.
struct Profile {
    /// The value of `Access-Control-Allow-Methods`, as sent.
    methods: &'static str,
    /// The value of `Access-Control-Allow-Headers`, as sent.
    headers: &'static str,
    /// The same methods, lower-case, for comparing against a preflight.
    allowed_methods: &'static [&'static str],
    /// The same headers, lower-case, for comparing against a preflight.
    allowed_headers: &'static [&'static str],
    origin_refusal: &'static str,
    method_refusal: &'static str,
    header_refusal: &'static str,
}

/// Reading the catalog: `GET`, and `Accept` is the only header that is needed for it.
const READ: Profile = Profile {
    methods: ALLOWED_METHODS,
    headers: ALLOWED_HEADERS,
    allowed_methods: &["get", "options"],
    allowed_headers: &["accept"],
    origin_refusal: "this origin may not read the games catalog",
    method_refusal: "the games catalog is readable cross-origin, and only readable",
    header_refusal: "the games catalog is read with `accept` and nothing else",
};

/// A signed-in page: read its wallet, post its own answers and results.
///
/// A preflight that asks for a header outside this list is refused rather than answered generously — the
/// browser compares what it asked for with what came back, and a match that includes headers the route never
/// reads would only widen the surface for nothing.
const SESSION: Profile = Profile {
    methods: SESSION_METHODS,
    headers: SESSION_HEADERS,
    allowed_methods: &["get", "post", "options"],
    allowed_headers: &["accept", "content-type", "x-wallet-session"],
    origin_refusal: "this origin may not use the games API from a browser",
    method_refusal: "a signed-in page may read and post, and nothing else",
    header_refusal: "a signed-in page may send `accept`, `content-type` and `x-wallet-session`",
};

/// A refusal: `403`, no `Access-Control-*` header, and a code a client can read.
///
/// A preflight is not an invitation to try the request — it is the browser asking whether it may — so the
/// answer that stops it has to be the absence of the header, not a message inside a permitted response.
fn refusal(code: &str, message: &str) -> HttpResponse {
    HttpResponse::Forbidden().json(serde_json::json!({
        "success": false,
        "code": code,
        "message": message,
    }))
}

/// Answer one preflight against one profile.
fn answer_preflight(request: &HttpRequest, profile: &Profile) -> HttpResponse {
    let Some(origin) = configured(request)
        .and_then(|allow| allow.allows(request_origin(request)))
        .map(str::to_string)
    else {
        return refusal("cors_origin_not_allowed", profile.origin_refusal);
    };
    let asked = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase)
    };
    if let Some(method) = asked("Access-Control-Request-Method") {
        if !profile.allowed_methods.contains(&method.as_str()) {
            return refusal("cors_method_not_allowed", profile.method_refusal);
        }
    }
    if let Some(headers) = asked("Access-Control-Request-Headers") {
        for header in headers.split(',').map(str::trim).filter(|name| !name.is_empty()) {
            if !profile.allowed_headers.contains(&header) {
                return refusal("cors_header_not_allowed", profile.header_refusal);
            }
        }
    }
    match HeaderValue::from_str(&origin) {
        Ok(value) => HttpResponse::NoContent()
            .insert_header((ACCESS_CONTROL_ALLOW_ORIGIN, value))
            .insert_header((ACCESS_CONTROL_ALLOW_METHODS, profile.methods))
            .insert_header((ACCESS_CONTROL_ALLOW_HEADERS, profile.headers))
            .insert_header((ACCESS_CONTROL_MAX_AGE, PREFLIGHT_MAX_AGE))
            .insert_header((VARY, "Origin"))
            .finish(),
        // Unreachable for a parsed origin, which contains only ASCII letters, digits and punctuation that
        // is valid in a header. Answering without the header is the fail-closed outcome anyway.
        Err(_) => HttpResponse::Forbidden().finish(),
    }
}

/// Answer `OPTIONS` for a public GET route: a preflight, or a refusal.
pub async fn preflight(request: HttpRequest) -> HttpResponse {
    answer_preflight(&request, &READ)
}

/// Answer `OPTIONS` for a route a signed-in page uses: a preflight, or a refusal.
pub async fn preflight_session(request: HttpRequest) -> HttpResponse {
    answer_preflight(&request, &SESSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{
        // Only the preflight tests name a method directly; the module itself sends the answer as a string.
        http::Method,
        test::{call_service, init_service, TestRequest},
        App,
    };
    use serde_json::json;

    // --- the list -------------------------------------------------------------------------------

    #[test]
    fn an_exact_origin_is_accepted_and_normalised() {
        assert_eq!(
            parse_origins(" HTTPS://UltraNetWork.cc ").unwrap(),
            vec!["https://ultranetwork.cc"]
        );
        assert_eq!(
            parse_origins("https://ultranetwork.cc,http://localhost:3000").unwrap(),
            vec!["https://ultranetwork.cc", "http://localhost:3000"]
        );
        // Duplicates and blank entries are not an error, just noise.
        assert_eq!(
            parse_origins("https://a.example, https://A.example ,, ").unwrap(),
            vec!["https://a.example"]
        );
        // Unset is the same-origin deployment: no reader, no header.
        assert!(parse_origins("").unwrap().is_empty());
        assert!(parse_origins("   ").unwrap().is_empty());
    }

    #[test]
    fn everything_that_would_widen_the_allowlist_is_refused_by_name() {
        for (value, expected) in [
            ("*", "wildcard"),
            ("https://a.example,*", "wildcard"),
            ("null", "'null'"),
            ("a.example", "http:// or https://"),
            ("ftp://a.example", "http:// or https://"),
            ("https://a.example/", "no path"),
            ("https://a.example/app", "no path"),
            ("https://a.example?x=1", "no path"),
            ("https://a.example#top", "no path"),
            ("https://", "no host"),
        ] {
            let error = parse_origins(value).expect_err(value);
            assert!(
                error.contains(expected),
                "{value} should be refused mentioning {expected:?}, got {error:?}"
            );
        }
        // And the count is bounded, so the list cannot become an unbounded compare.
        let many = (0..=MAX_ORIGINS)
            .map(|i| format!("https://s{i}.example"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_origins(&many).unwrap_err().contains("at most"));
    }

    #[test]
    fn matching_is_exact_and_never_includes_an_opaque_origin() {
        let allow = AllowList::new(vec!["https://ultranetwork.cc".into()]);
        assert_eq!(allow.allows(Some("https://ultranetwork.cc")), Some("https://ultranetwork.cc"));
        // Case differs only because a browser may lower-case the scheme; nothing else is a match.
        assert_eq!(allow.allows(Some("https://UltraNetWork.cc")), Some("https://ultranetwork.cc"));
        assert_eq!(allow.allows(Some("http://ultranetwork.cc")), None);
        assert_eq!(allow.allows(Some("https://evil.example")), None);
        assert_eq!(allow.allows(Some("https://ultranetwork.cc.evil.example")), None);
        assert_eq!(allow.allows(Some("https://sub.ultranetwork.cc")), None);
        assert_eq!(allow.allows(Some("null")), None);
        assert_eq!(allow.allows(Some("")), None);
        assert_eq!(allow.allows(None), None);
        // An empty list allows nothing, which is the default every deployment starts from.
        assert_eq!(AllowList::none().allows(Some("https://ultranetwork.cc")), None);
    }

    // --- the header -----------------------------------------------------------------------------

    async fn ok(request: HttpRequest) -> HttpResponse {
        apply(&request, HttpResponse::Ok().json(json!({ "success": true })))
    }

    fn app(allow: AllowList) -> App<
        impl actix_web::dev::ServiceFactory<
            actix_web::dev::ServiceRequest,
            Config = (),
            Response = actix_web::dev::ServiceResponse,
            Error = actix_web::Error,
            InitError = (),
        >,
    > {
        App::new()
            .app_data(web::Data::new(allow))
            .route("/x", web::get().to(ok))
            .route("/x", web::method(Method::OPTIONS).to(preflight))
    }

    #[actix_web::test]
    async fn an_allowed_origin_is_echoed_and_nothing_more_is_sent() {
        let service = init_service(app(AllowList::new(vec!["https://site.example".into()]))).await;
        let response = call_service(
            &service,
            TestRequest::get().uri("/x").insert_header(("Origin", "https://site.example")).to_request(),
        )
        .await;
        assert_eq!(response.status(), actix_web::http::StatusCode::OK);
        let headers = response.headers();
        assert_eq!(
            headers.get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap().to_str().unwrap(),
            "https://site.example"
        );
        assert!(headers.get("Vary").is_some());
        // The one header that would make a wildcard dangerous is never sent, not even here.
        assert!(headers.get("Access-Control-Allow-Credentials").is_none());
    }

    #[actix_web::test]
    async fn an_unlisted_or_absent_origin_gets_no_cors_header_at_all() {
        let service = init_service(app(AllowList::new(vec!["https://site.example".into()]))).await;
        for origin in [Some("https://evil.example"), Some("null"), None] {
            let mut request = TestRequest::get().uri("/x");
            if let Some(origin) = origin {
                request = request.insert_header(("Origin", origin));
            }
            let response = call_service(&service, request.to_request()).await;
            assert!(
                response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none(),
                "origin {origin:?} must not be readable"
            );
        }
    }

    #[actix_web::test]
    async fn a_deployment_with_no_allowlist_sends_no_cors_header() {
        let service = init_service(app(AllowList::none())).await;
        let response = call_service(
            &service,
            TestRequest::get().uri("/x").insert_header(("Origin", "https://site.example")).to_request(),
        )
        .await;
        assert!(response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
        let preflight_response = call_service(
            &service,
            TestRequest::default()
                .method(Method::OPTIONS)
                .uri("/x")
                .insert_header(("Origin", "https://site.example"))
                .insert_header(("Access-Control-Request-Method", "GET"))
                .to_request(),
        )
        .await;
        assert_eq!(preflight_response.status(), actix_web::http::StatusCode::FORBIDDEN);
    }

    #[actix_web::test]
    async fn a_preflight_answers_with_the_narrow_policy() {
        let service = init_service(app(AllowList::new(vec!["https://site.example".into()]))).await;
        let response = call_service(
            &service,
            TestRequest::default()
                .method(Method::OPTIONS)
                .uri("/x")
                .insert_header(("Origin", "https://site.example"))
                .insert_header(("Access-Control-Request-Method", "GET"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), actix_web::http::StatusCode::NO_CONTENT);
        let headers = response.headers();
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(), "https://site.example");
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_METHODS).unwrap(), ALLOWED_METHODS);
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_HEADERS).unwrap(), ALLOWED_HEADERS);
        assert_eq!(
            headers.get(ACCESS_CONTROL_MAX_AGE).unwrap().to_str().unwrap(),
            PREFLIGHT_MAX_AGE.to_string()
        );
        assert!(headers.get("Access-Control-Allow-Credentials").is_none());
        // Only reading is offered, so a page cannot be told that a write is pre-approved.
        assert!(!ALLOWED_METHODS.contains("POST"));
    }

    #[actix_web::test]
    async fn a_preflight_for_anything_but_a_read_is_refused() {
        let service = init_service(app(AllowList::new(vec!["https://site.example".into()]))).await;
        for (origin, method) in [
            ("https://site.example", "POST"),
            ("https://site.example", "DELETE"),
            ("https://evil.example", "GET"),
        ] {
            let response = call_service(
                &service,
                TestRequest::default()
                    .method(Method::OPTIONS)
                    .uri("/x")
                    .insert_header(("Origin", origin))
                    .insert_header(("Access-Control-Request-Method", method))
                    .to_request(),
            )
            .await;
            assert_eq!(
                response.status(),
                actix_web::http::StatusCode::FORBIDDEN,
                "{origin} asking for {method} must be refused"
            );
            assert!(response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
        }
    }

    #[test]
    fn the_allowed_header_list_is_the_one_the_catalog_uses() {
        // A preflight that omits Accept would fail at the real request instead, which is harder to read.
        assert!(ALLOWED_HEADERS.contains("Accept"));
        assert!(!ALLOWED_HEADERS.contains('*'));
    }

    // --- the session profile --------------------------------------------------------------------

    async fn created(request: HttpRequest) -> HttpResponse {
        apply(&request, HttpResponse::Ok().json(json!({ "success": true })))
    }

    fn session_app(
        allow: AllowList,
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
            .app_data(web::Data::new(allow))
            .route("/s", web::post().to(created))
            .route("/s", web::method(Method::OPTIONS).to(preflight_session))
    }

    fn session_preflight(origin: &str, method: &str, headers: Option<&str>) -> actix_web::test::TestRequest {
        let mut request = actix_web::test::TestRequest::default()
            .method(Method::OPTIONS)
            .uri("/s")
            .insert_header(("Origin", origin))
            .insert_header(("Access-Control-Request-Method", method));
        if let Some(headers) = headers {
            request = request.insert_header(("Access-Control-Request-Headers", headers));
        }
        request
    }

    #[actix_web::test]
    async fn a_session_preflight_offers_the_headers_a_signed_in_page_sends() {
        let service = init_service(session_app(AllowList::new(vec![
            "https://dashboard.ultranetwork.cc".into(),
        ])))
        .await;
        let response = call_service(
            &service,
            session_preflight(
                "https://dashboard.ultranetwork.cc",
                "POST",
                Some("content-type, x-wallet-session"),
            )
            .to_request(),
        )
        .await;
        assert_eq!(response.status(), actix_web::http::StatusCode::NO_CONTENT);
        let headers = response.headers();
        assert_eq!(
            headers.get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
            "https://dashboard.ultranetwork.cc"
        );
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_METHODS).unwrap(), SESSION_METHODS);
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_HEADERS).unwrap(), SESSION_HEADERS);
        // The two headers the browser refuses to send without are both offered, by name.
        for required in ["content-type", "x-wallet-session"] {
            assert!(SESSION_HEADERS.contains(required), "{required} must be offered");
        }
        // Still no credentials: the session is a header the page sets, not a cookie the browser attaches.
        assert!(headers.get("Access-Control-Allow-Credentials").is_none());
    }

    #[actix_web::test]
    async fn a_session_preflight_refuses_what_the_profile_does_not_offer() {
        let service = init_service(session_app(AllowList::new(vec![
            "https://dashboard.ultranetwork.cc".into(),
        ])))
        .await;
        for (origin, method, headers, code) in [
            ("https://dashboard.ultranetwork.cc", "PUT", None, "cors_method_not_allowed"),
            ("https://dashboard.ultranetwork.cc", "POST", Some("authorization"), "cors_header_not_allowed"),
            ("https://dashboard.ultranetwork.cc", "POST", Some("content-type, cookie"), "cors_header_not_allowed"),
            ("https://evil.example", "POST", None, "cors_origin_not_allowed"),
            ("null", "POST", None, "cors_origin_not_allowed"),
        ] {
            let response = call_service(&service, session_preflight(origin, method, headers).to_request()).await;
            assert_eq!(
                response.status(),
                actix_web::http::StatusCode::FORBIDDEN,
                "{origin} {method} {headers:?} must be refused"
            );
            assert!(
                response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none(),
                "{origin} {method} {headers:?} must not be told it may proceed"
            );
            let body = actix_web::body::to_bytes(response.into_body()).await.unwrap();
            let body = String::from_utf8(body.to_vec()).unwrap();
            assert!(body.contains(code), "{body} should carry {code}");
        }
    }

    #[actix_web::test]
    async fn a_refusal_is_decorated_as_well_as_a_success() {
        // A page that cannot read its own 401 cannot tell "not signed in" from "the network is down", which is
        // the difference the dashboard shows the player. So the header goes on the error too.
        async fn refuses(request: HttpRequest) -> HttpResponse {
            apply(
                &request,
                HttpResponse::Unauthorized().json(json!({ "success": false, "code": "auth_required" })),
            )
        }
        let service = init_service(
            App::new()
                .app_data(web::Data::new(AllowList::new(vec!["https://ultranetwork.cc".into()])))
                .route("/r", web::post().to(refuses)),
        )
        .await;
        let response = call_service(
            &service,
            TestRequest::post()
                .uri("/r")
                .insert_header(("Origin", "https://ultranetwork.cc"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), actix_web::http::StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
            "https://ultranetwork.cc"
        );
    }

    #[actix_web::test]
    async fn a_session_response_carries_the_origin_and_nothing_else() {
        let service = init_service(session_app(AllowList::new(vec!["https://ultranetwork.cc".into()]))).await;
        let response = call_service(
            &service,
            actix_web::test::TestRequest::post()
                .uri("/s")
                .insert_header(("Origin", "https://ultranetwork.cc"))
                .to_request(),
        )
        .await;
        let headers = response.headers();
        assert_eq!(headers.get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(), "https://ultranetwork.cc");
        assert!(headers.get("Vary").is_some());
        assert!(headers.get("Access-Control-Allow-Credentials").is_none());
        // A write does not re-advertise the methods: only the preflight does that.
        assert!(headers.get(ACCESS_CONTROL_ALLOW_METHODS).is_none());
    }
}
