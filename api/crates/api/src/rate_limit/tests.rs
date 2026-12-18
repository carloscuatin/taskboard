use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use governor::clock::FakeRelativeClock;
use serde_json::{Value, json};
use taskboard_application::RegisterUser;
use tower::ServiceExt;

use super::*;
use crate::router::router;
use crate::test_support::{FakeHasher, MemoryStore};

const CLIENT: &str = "192.0.2.10:40000";
const OTHER_CLIENT: &str = "192.0.2.20:40000";

fn key(address: &str) -> IpAddr {
    client_key(address.parse().expect("an address"))
}

#[test]
fn groups_ipv6_addresses_by_their_64_prefix() {
    assert_eq!(key("2001:db8:1:2::1"), key("2001:db8:1:2:ffff::9"));
    assert_ne!(key("2001:db8:1:2::1"), key("2001:db8:1:3::1"));
}

#[test]
fn counts_an_ipv4_mapped_address_as_ipv4() {
    assert_eq!(key("::ffff:192.0.2.10"), key("192.0.2.10"));
    assert_ne!(key("::ffff:192.0.2.10"), key("::ffff:192.0.2.11"));
}

fn app(hasher: &FakeHasher) -> Router {
    let register_user = RegisterUser::new(MemoryStore::default(), hasher.clone());
    let limiter = ClientLimiter::new(registration_quota(), DefaultClock::default());

    router(register_user, Arc::new(limiter))
}

/// A registration as it arrives from a connection of `peer`.
fn registration(peer: &str, email: &str) -> Request<Body> {
    let peer: SocketAddr = peer.parse().expect("an address");
    let body = json!({ "email": email, "password": "horse-battery-staple" });

    Request::post("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .extension(ConnectInfo(peer))
        .body(Body::from(body.to_string()))
        .expect("a valid request")
}

async fn status(app: &Router, request: Request<Body>) -> StatusCode {
    app.clone()
        .oneshot(request)
        .await
        .expect("a response")
        .status()
}

async fn use_up_the_burst(app: &Router, peer: &str) {
    for n in 0..5 {
        let request = registration(peer, &format!("user{n}@example.com"));
        assert_eq!(status(app, request).await, StatusCode::ACCEPTED);
    }
}

#[tokio::test]
async fn turns_away_the_sixth_request_in_a_burst() {
    let hasher = FakeHasher::default();
    let app = app(&hasher);
    use_up_the_burst(&app, CLIENT).await;

    let response = app
        .clone()
        .oneshot(registration(CLIENT, "sixth@example.com"))
        .await
        .expect("a response");

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let wait: u64 = response.headers()[header::RETRY_AFTER]
        .to_str()
        .expect("text")
        .parse()
        .expect("whole seconds");
    assert!((1..=720).contains(&wait), "{wait}");
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    let answered: Value = serde_json::from_slice(&body).expect("a JSON body");
    assert_eq!(answered["code"], "too_many_requests");
    assert_eq!(hasher.calls(), 5);
}

#[tokio::test]
async fn counts_rejected_requests() {
    let hasher = FakeHasher::default();
    let app = app(&hasher);

    for _ in 0..5 {
        let request = registration(CLIENT, "not-an-email");
        assert_eq!(
            status(&app, request).await,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let request = registration(CLIENT, "user@example.com");

    assert_eq!(status(&app, request).await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(hasher.calls(), 0);
}

#[tokio::test]
async fn keeps_a_budget_per_address() {
    let app = app(&FakeHasher::default());
    use_up_the_burst(&app, CLIENT).await;

    let request = registration(OTHER_CLIENT, "other@example.com");

    assert_eq!(status(&app, request).await, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn ignores_forwarded_for_headers() {
    let app = app(&FakeHasher::default());
    use_up_the_burst(&app, CLIENT).await;
    let mut request = registration(CLIENT, "sixth@example.com");
    for name in ["x-forwarded-for", "x-real-ip"] {
        let spoofed = "203.0.113.7".parse().expect("a header value");
        request.headers_mut().insert(name, spoofed);
    }

    assert_eq!(status(&app, request).await, StatusCode::TOO_MANY_REQUESTS);
}

#[test]
fn refills_the_budget_over_time() {
    let clock = FakeRelativeClock::default();
    let limiter = ClientLimiter::new(registration_quota(), clock.clone());
    let client = key("192.0.2.10");
    for _ in 0..5 {
        limiter.check(client).expect("within the burst");
    }
    assert_eq!(limiter.check(client), Err(Duration::from_secs(720)));

    clock.advance(Duration::from_secs(720));

    assert_eq!(limiter.check(client), Ok(()));
    assert!(limiter.check(client).is_err());
}

#[test]
fn forgets_idle_clients() {
    let clock = FakeRelativeClock::default();
    let limiter = ClientLimiter::new(registration_quota(), clock.clone());
    limiter.check(key("192.0.2.10")).expect("a first request");
    limiter.check(key("192.0.2.20")).expect("a first request");
    assert_eq!(limiter.tracked(), 2);

    clock.advance(Duration::from_secs(3600));
    limiter.forget_idle();

    assert_eq!(limiter.tracked(), 0);
}
