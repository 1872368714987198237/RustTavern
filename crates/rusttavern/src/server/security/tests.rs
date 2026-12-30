use std::net::SocketAddr;

use axum::body::Body;
use axum::http::header;
use axum::http::{HeaderMap, HeaderValue, Request};
use tower::ServiceExt;

use super::*;

fn test_router(security: Arc<SecurityState>) -> axum::Router {
    axum::Router::new()
        .route("/api/v1/ping", axum::routing::post(|| async { "pong" }))
        .route("/api/v1/health", axum::routing::get(|| async { "ok" }))
        .route("/api/v1/characters", axum::routing::get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(
            security,
            auth_middleware,
        ))
}

fn request_with_peer(method: &str, uri: &str, peer: SocketAddr) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("request builds");
    request
        .extensions_mut()
        .insert(ConnectInfo(peer));
    request
}

fn security_state(auth_mode: &str, whitelist: Vec<&str>) -> Arc<SecurityState> {
    let config = SecurityConfig {
        auth_mode: auth_mode.to_string(),
        username: Some("admin".to_string()),
        password: Some("secret".to_string()),
        whitelist: whitelist.into_iter().map(str::to_string).collect(),
    };
    let policy = SecurityPolicy::from_config(&config).expect("policy builds");
    Arc::new(SecurityState {
        policy,
        sessions: SessionStore::new(),
    })
}

#[test]
fn cidr_parse_and_match_ipv4() {
    let cidr = IpCidr::parse("192.168.1.0/24").unwrap();
    assert!(cidr.contains("192.168.1.5".parse().unwrap()));
    assert!(!cidr.contains("192.168.2.5".parse().unwrap()));

    let exact = IpCidr::parse("10.0.0.7").unwrap();
    assert!(exact.contains("10.0.0.7".parse().unwrap()));
    assert!(!exact.contains("10.0.0.8".parse().unwrap()));

    let all = IpCidr::parse("0.0.0.0/0").unwrap();
    assert!(all.contains("8.8.8.8".parse().unwrap()));
}

#[test]
fn cidr_parse_and_match_ipv6() {
    let cidr = IpCidr::parse("fd00::/8").unwrap();
    assert!(cidr.contains("fd12:3456::1".parse().unwrap()));
    assert!(!cidr.contains("fe80::1".parse().unwrap()));

    let loopback = IpCidr::parse("::1/128").unwrap();
    assert!(loopback.contains("::1".parse().unwrap()));
    assert!(!loopback.contains("::2".parse().unwrap()));
}

#[test]
fn ipv4_mapped_address_matches_ipv4_cidr() {
    let cidr = IpCidr::parse("127.0.0.0/8").unwrap();
    let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
    assert!(cidr.contains(mapped));
}

#[test]
fn invalid_cidr_is_rejected() {
    assert!(IpCidr::parse("not-an-ip").is_err());
    assert!(IpCidr::parse("1.2.3.4/33").is_err());
    assert!(IpCidr::parse("::1/129").is_err());
}

#[test]
fn wildcard_entry_matches_its_subnet() {
    let cidr = IpCidr::parse("192.168.1.*").unwrap();
    assert_eq!(cidr, IpCidr::parse("192.168.1.0/24").unwrap());
    assert!(cidr.contains("192.168.1.1".parse().unwrap()));
    assert!(cidr.contains("192.168.1.254".parse().unwrap()));
    assert!(!cidr.contains("192.168.102.1".parse().unwrap()));

    let wider = IpCidr::parse("192.168.*").unwrap();
    assert_eq!(wider, IpCidr::parse("192.168.0.0/16").unwrap());
    assert!(wider.contains("192.168.102.1".parse().unwrap()));
    assert!(!wider.contains("192.169.0.1".parse().unwrap()));

    // Trailing wildcards may also be written out in full.
    assert_eq!(
        IpCidr::parse("10.*.*.*").unwrap(),
        IpCidr::parse("10.0.0.0/8").unwrap()
    );

    // A wildcard-only entry allows everything, like `0.0.0.0/0`.
    assert_eq!(
        IpCidr::parse("*").unwrap(),
        IpCidr::parse("0.0.0.0/0").unwrap()
    );
}

#[test]
fn invalid_wildcard_entry_is_rejected() {
    // A wildcard in the middle has no CIDR equivalent.
    assert!(IpCidr::parse("192.168.*.1").is_err());
    assert!(IpCidr::parse("*.168.101.5").is_err());
    assert!(IpCidr::parse("192.999.*").is_err());
    assert!(IpCidr::parse("192.168.1.2.*").is_err());
}

#[test]
fn wildcard_whitelist_is_enforced_by_the_policy() {
    let config = SecurityConfig {
        auth_mode: "none".to_string(),
        whitelist: vec!["192.168.1.*".to_string()],
        ..SecurityConfig::default()
    };
    let policy = SecurityPolicy::from_config(&config).expect("policy builds");
    assert!(policy.is_ip_allowed("192.168.1.42".parse().unwrap()));
    assert!(!policy.is_ip_allowed("192.168.2.42".parse().unwrap()));
}

#[test]
fn policy_rejects_unknown_auth_mode() {
    let config = SecurityConfig {
        auth_mode: "token".to_string(),
        ..SecurityConfig::default()
    };
    assert!(SecurityPolicy::from_config(&config).is_err());
}

#[test]
fn policy_requires_credentials_for_basic() {
    let config = SecurityConfig {
        auth_mode: "basic".to_string(),
        username: None,
        password: None,
        ..SecurityConfig::default()
    };
    assert!(SecurityPolicy::from_config(&config).is_err());
}

#[test]
fn validate_bind_security_rejects_open_bind() {
    let config = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "none".to_string(),
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    assert!(validate_bind_security(&config).is_err());

    let basic = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "basic".to_string(),
            username: Some("admin".to_string()),
            password: Some("secret".to_string()),
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    // Authenticated: allowed, and nothing to warn about.
    assert_eq!(validate_bind_security(&basic), Ok(None));

    let loopback = ServerConfig {
        host: "127.0.0.1".to_string(),
        ..dummy_server_config()
    };
    assert_eq!(validate_bind_security(&loopback), Ok(None));
}

#[test]
fn restricting_whitelist_authorizes_an_open_bind() {
    // A LAN deployment that pins the allowed subnet does not additionally
    // need a password prompt on every device, but the operator is warned
    // that there is no password.
    let lan = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "none".to_string(),
            whitelist: vec!["192.168.1.0/24".to_string(), "127.0.0.1".to_string()],
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    let warning = validate_bind_security(&lan).expect("allowed").expect("warns");
    assert!(warning.contains("security.whitelist"), "{warning}");

    // The wildcard form people usually write for their own subnet.
    let wildcard = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "none".to_string(),
            whitelist: vec!["192.168.1.*".to_string()],
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    assert!(validate_bind_security(&wildcard).expect("allowed").is_some());
}

#[test]
fn all_addresses_whitelist_is_not_an_access_control() {
    for entry in ["0.0.0.0/0", "::/0", "*", "*.*.*.*"] {
        let config = ServerConfig {
            host: "0.0.0.0".to_string(),
            security: SecurityConfig {
                auth_mode: "none".to_string(),
                whitelist: vec![entry.to_string()],
                ..SecurityConfig::default()
            },
            ..dummy_server_config()
        };
        assert!(
            validate_bind_security(&config).is_err(),
            "{entry} must not authorize an open bind"
        );
    }

    // A `/0` entry alongside real entries still opens everything up.
    let mixed = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "none".to_string(),
            whitelist: vec!["192.168.1.0/24".to_string(), "0.0.0.0/0".to_string()],
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    assert!(validate_bind_security(&mixed).is_err());
}

#[test]
fn invalid_whitelist_entry_fails_the_bind_check() {
    let config = ServerConfig {
        host: "0.0.0.0".to_string(),
        security: SecurityConfig {
            auth_mode: "none".to_string(),
            whitelist: vec!["not-an-ip".to_string()],
            ..SecurityConfig::default()
        },
        ..dummy_server_config()
    };
    assert!(validate_bind_security(&config).is_err());
}

fn dummy_server_config() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 8000,
        data_root: std::path::PathBuf::from("data"),
        auto_open_browser: false,
        resources_root: std::path::PathBuf::from("resources"),
        web_root: std::path::PathBuf::from("web"),
        security: SecurityConfig::default(),
    }
}

#[test]
fn basic_credentials_parse() {
    let mut headers = HeaderMap::new();
    let encoded = base64::engine::general_purpose::STANDARD.encode("admin:secret");
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Basic {encoded}")).unwrap(),
    );
    let (user, pass) = parse_basic_credentials(&headers).expect("credentials parse");
    assert_eq!(user, "admin");
    assert_eq!(pass, "secret");
}

#[test]
fn session_store_create_and_validate() {
    let store = SessionStore::new();
    let token = store.create();
    assert!(store.validate(&token));
    assert!(!store.validate("bogus"));
}

#[tokio::test]
async fn whitelist_rejects_foreign_peer() {
    let security = security_state("none", vec!["127.0.0.1"]);
    let response = test_router(security)
        .oneshot(request_with_peer(
            "GET",
            "/api/v1/health",
            ([192, 168, 1, 5], 9999).into(),
        ))
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn health_is_exempt_from_auth() {
    let security = security_state("basic", vec![]);
    let response = test_router(security)
        .oneshot(request_with_peer(
            "GET",
            "/api/v1/health",
            ([127, 0, 0, 1], 1234).into(),
        ))
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn unauthenticated_request_gets_401_with_challenge() {
    let security = security_state("basic", vec![]);
    let response = test_router(security)
        .oneshot(request_with_peer(
            "GET",
            "/api/v1/characters",
            ([127, 0, 0, 1], 1234).into(),
        ))
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .expect("challenge present")
        .to_str()
        .unwrap()
        .starts_with("Basic "));
}

#[tokio::test]
async fn basic_login_issues_session_cookie() {
    let security = security_state("basic", vec![]);
    let mut headers = HeaderMap::new();
    let encoded = base64::engine::general_purpose::STANDARD.encode("admin:secret");
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Basic {encoded}")).unwrap(),
    );
    let mut request = request_with_peer("GET", "/api/v1/characters", ([127, 0, 0, 1], 1234).into());
    *request.headers_mut() = headers;

    let response = test_router(security)
        .oneshot(request)
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .expect("cookie issued")
        .to_str()
        .unwrap()
        .to_string();
    assert!(cookie.starts_with("tt_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
}

#[tokio::test]
async fn wrong_basic_credentials_rejected() {
    let security = security_state("basic", vec![]);
    let mut headers = HeaderMap::new();
    let encoded = base64::engine::general_purpose::STANDARD.encode("admin:wrong");
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Basic {encoded}")).unwrap(),
    );
    let mut request = request_with_peer("GET", "/api/v1/characters", ([127, 0, 0, 1], 1234).into());
    *request.headers_mut() = headers;

    let response = test_router(security)
        .oneshot(request)
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn session_cookie_authenticates() {
    let security = security_state("basic", vec![]);
    let token = security.sessions.create();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("tt_session={token}")).unwrap(),
    );
    let mut request = request_with_peer("GET", "/api/v1/characters", ([127, 0, 0, 1], 1234).into());
    *request.headers_mut() = headers;

    let response = test_router(security.clone())
        .oneshot(request)
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn csrf_header_required_for_invoke() {
    let security = security_state("none", vec![]);
    let response = test_router(security.clone())
        .oneshot(request_with_peer(
            "POST",
            "/api/v1/ping",
            ([127, 0, 0, 1], 1234).into(),
        ))
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let mut headers = HeaderMap::new();
    headers.insert(CSRF_HEADER, HeaderValue::from_static("1"));
    let mut request =
        request_with_peer("POST", "/api/v1/ping", ([127, 0, 0, 1], 1234).into());
    *request.headers_mut() = headers;
    let response = test_router(security.clone())
        .oneshot(request)
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn file_and_health_do_not_require_csrf_header() {
    let security = security_state("none", vec![]);
    let response = test_router(security)
        .oneshot(request_with_peer(
            "GET",
            "/api/v1/characters",
            ([127, 0, 0, 1], 1234).into(),
        ))
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
}

#[test]
fn session_store_bounded_by_max_sessions() {
    let store = SessionStore::new();
    for _ in 0..(MAX_SESSIONS + 16) {
        store.create();
    }
    let count = store.sessions.lock().expect("session store poisoned").len();
    assert!(
        count <= MAX_SESSIONS,
        "session table exceeded its bound: {count}"
    );
}

#[tokio::test]
async fn valid_cookie_does_not_issue_new_session() {
    let security = security_state("basic", vec![]);
    let token = security.sessions.create();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("tt_session={token}")).unwrap(),
    );
    let mut request = request_with_peer("GET", "/api/v1/characters", ([127, 0, 0, 1], 1234).into());
    *request.headers_mut() = headers;

    let response = test_router(security.clone())
        .oneshot(request)
        .await
        .expect("request completes");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers().get(header::SET_COOKIE).is_none(),
        "a valid cookie must not mint a new session token"
    );
    let count = security
        .sessions
        .sessions
        .lock()
        .expect("session store poisoned")
        .len();
    assert_eq!(count, 1, "a valid cookie must not mint a new session token");
}

// `/api/v1`: reads are open, writes and stream subscriptions need the header.
#[test]
fn api_v1_reads_are_open_and_writes_are_protected() {
    assert!(!is_csrf_protected(&Method::GET, "/api/v1/characters"));
    assert!(!is_csrf_protected(&Method::HEAD, "/api/v1/characters"));
    assert!(is_csrf_protected(&Method::POST, "/api/v1/characters"));
    assert!(is_csrf_protected(
        &Method::DELETE,
        "/api/v1/characters/Alice"
    ));
    assert!(is_csrf_protected(&Method::PATCH, "/api/v1/settings"));
    assert!(is_csrf_protected(&Method::GET, "/api/v1/stream/abc"));
    assert!(!is_csrf_protected(&Method::GET, "/api/v1/events"));
}

#[test]
fn paths_outside_the_facade_are_not_affected() {
    assert!(!is_csrf_protected(&Method::POST, "/api/characters"));
    assert!(!is_csrf_protected(&Method::POST, "/api/v1"));
    assert!(!is_csrf_protected(&Method::POST, "/favicon.ico"));
}
