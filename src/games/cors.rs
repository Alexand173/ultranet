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
//! What is *not* cross-origin readable: the owner view (`/api/games/catalog`), the wallet and withdrawal
//! routes, result submission, and `/internal/*`. Only `status`, `explore` and `explore/{id}` decorate their
//! responses. A browser on an allowlisted origin can read the catalog; it cannot post a result, read a
//! wallet or withdraw, because those handlers never add the header. That is deliberate: the catalog is
//! public, the rest of the surface is not.

use actix_web::{
    http::{
        header::{
            HeaderValue, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
            ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_MAX_AGE, VARY,
        },
        Method,
    },
    web, HttpRequest, HttpResponse,
};

/// The methods a browser on an allowlisted origin may use. `OPTIONS` is the preflight itself.
pub const ALLOWED_METHODS: &str = "GET, OPTIONS";

/// The only request header the catalog reads. Sending a broader list would widen the preflight without
/// giving the page anything it uses.
pub const ALLOWED_HEADERS: &str = "Accept";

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

/// Answer `OPTIONS` for a public GET route: a preflight, or a refusal.
///
/// A preflight is not an invitation to try the request: it is the browser asking whether it may. It is
/// answered only for an allowlisted origin and only for `GET`; anything else gets `403` with no
/// `Access-Control-*` header, so the browser stops before the real request is sent.
pub async fn preflight(request: HttpRequest) -> HttpResponse {
    let origin = configured(&request).and_then(|allow| allow.allows(request_origin(&request)));
    let Some(origin) = origin.map(str::to_string) else {
        return HttpResponse::Forbidden().json(serde_json::json!({
            "success": false,
            "code": "cors_origin_not_allowed",
            "message": "this origin may not read the games catalog"
        }));
    };
    let asked = request
        .headers()
        .get("Access-Control-Request-Method")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .map(str::to_ascii_uppercase);
    if let Some(asked) = asked {
        if asked != Method::GET.as_str() && asked != Method::OPTIONS.as_str() {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "success": false,
                "code": "cors_method_not_allowed",
                "message": "the games catalog is readable cross-origin, and only readable"
            }));
        }
    }
    match HeaderValue::from_str(&origin) {
        Ok(value) => HttpResponse::NoContent()
            .insert_header((ACCESS_CONTROL_ALLOW_ORIGIN, value))
            .insert_header((ACCESS_CONTROL_ALLOW_METHODS, ALLOWED_METHODS))
            .insert_header((ACCESS_CONTROL_ALLOW_HEADERS, ALLOWED_HEADERS))
            .insert_header((ACCESS_CONTROL_MAX_AGE, PREFLIGHT_MAX_AGE))
            .insert_header((VARY, "Origin"))
            .finish(),
        // Unreachable for a parsed origin, which contains only ASCII letters, digits and punctuation that
        // is valid in a header. Answering without the header is the fail-closed outcome anyway.
        Err(_) => HttpResponse::Forbidden().finish(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{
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
}
