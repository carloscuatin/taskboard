use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, Request, header};
use serde_json::{Value, json};
use taskboard_application::RegisterUser;
use tower::ServiceExt;

use super::*;
use crate::test_support::{FakeHasher, Logs, MemoryStore, test_router};

const EMAIL: &str = "user@example.com";
const PASSWORD: &str = "horse-battery-staple";

type Answer = (StatusCode, HeaderMap, Bytes);

fn app(store: &MemoryStore) -> Router {
    test_router(RegisterUser::new(store.clone(), FakeHasher::default()))
}

async fn post(app: &Router, email: &str, password: &str) -> Answer {
    let body = json!({ "email": email, "password": password }).to_string();

    send(app, Some("application/json"), body).await
}

async fn send(app: &Router, content_type: Option<&str>, body: String) -> Answer {
    let mut request = Request::post("/auth/register");
    if let Some(content_type) = content_type {
        request = request.header(header::CONTENT_TYPE, content_type);
    }
    let request = request.body(Body::from(body)).expect("a valid request");

    let response = app.clone().oneshot(request).await.expect("a response");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");

    (status, headers, body)
}

/// The status and the `code` of an error answer, which has to be JSON.
fn rejection((status, headers, body): &Answer) -> (StatusCode, String) {
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    let answered: Value = serde_json::from_slice(body).expect("a JSON body");

    (
        *status,
        answered["code"].as_str().expect("a code").to_owned(),
    )
}

fn app_with_hasher(store: &MemoryStore) -> (Router, FakeHasher) {
    let hasher = FakeHasher::default();

    (
        test_router(RegisterUser::new(store.clone(), hasher.clone())),
        hasher,
    )
}

#[tokio::test]
async fn accepts_a_new_email_and_stores_its_hash() {
    let store = MemoryStore::default();

    let (status, _, body) = post(&app(&store), EMAIL, PASSWORD).await;

    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(body.is_empty());
    let users = store.users();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].0.as_str(), EMAIL);
    assert_ne!(users[0].1.as_str(), PASSWORD);
}

#[tokio::test]
async fn answers_a_taken_email_like_a_new_one() {
    let store = MemoryStore::default();
    let app = app(&store);
    let first = post(&app, EMAIL, PASSWORD).await;
    let stored = store.users();
    assert_eq!(first.0, StatusCode::ACCEPTED);
    assert!(first.2.is_empty());

    let second = post(&app, EMAIL, "correct-horse-battery").await;

    assert_eq!(second, first);
    assert_eq!(store.users(), stored);
}

#[tokio::test]
async fn answers_a_differently_written_taken_email_like_a_new_one() {
    let store = MemoryStore::default();
    let app = app(&store);
    let first = post(&app, EMAIL, PASSWORD).await;

    let second = post(&app, " User@Example.COM ", PASSWORD).await;

    assert_eq!(second, first);
    assert_eq!(store.users().len(), 1);
}

#[tokio::test]
async fn logs_nothing_about_a_taken_email() {
    let logs = Logs::capture();
    let app = app(&MemoryStore::default());

    post(&app, EMAIL, PASSWORD).await;
    post(&app, EMAIL, PASSWORD).await;

    assert!(!logs.text().contains(EMAIL));
}

#[tokio::test]
async fn answers_a_store_failure_with_a_generic_error() {
    let app = app(&MemoryStore::failing_with("connection refused"));

    let (status, _, body) = post(&app, EMAIL, PASSWORD).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let answered: Value = serde_json::from_slice(&body).expect("a JSON body");
    assert_eq!(answered["code"], "internal");
    let text = String::from_utf8_lossy(&body);
    for secret in ["connection refused", EMAIL, PASSWORD] {
        assert!(!text.contains(secret), "the body repeats {secret}");
    }
}

#[tokio::test]
async fn logs_a_failure_with_its_cause_and_without_credentials() {
    let logs = Logs::capture();
    let app = app(&MemoryStore::failing_with("connection refused"));

    post(&app, EMAIL, PASSWORD).await;

    let text = logs.text();
    let errors: Vec<&str> = text.lines().filter(|line| line.contains("ERROR")).collect();
    assert_eq!(errors.len(), 1, "{text}");
    assert!(errors[0].contains("connection refused"));
    assert!(!text.contains(EMAIL));
    assert!(!text.contains(PASSWORD));
}

#[tokio::test]
async fn rejects_an_invalid_email_before_hashing() {
    let store = MemoryStore::default();
    let (app, hasher) = app_with_hasher(&store);

    let answer = post(&app, "not-an-email", PASSWORD).await;

    let expected = (StatusCode::UNPROCESSABLE_ENTITY, "invalid_email".to_owned());
    assert_eq!(rejection(&answer), expected);
    assert_eq!(hasher.calls(), 0);
    assert!(store.users().is_empty());
}

#[tokio::test]
async fn rejects_a_password_outside_the_policy_before_hashing() {
    let (app, hasher) = app_with_hasher(&MemoryStore::default());

    let short = post(&app, EMAIL, &"a".repeat(14)).await;
    let long = post(&app, EMAIL, &"a".repeat(129)).await;

    let status = StatusCode::UNPROCESSABLE_ENTITY;
    assert_eq!(rejection(&short), (status, "password_too_short".to_owned()));
    assert_eq!(rejection(&long), (status, "password_too_long".to_owned()));
    assert_eq!(hasher.calls(), 0);
}

#[tokio::test]
async fn rejects_a_body_that_is_not_json() {
    let (app, hasher) = app_with_hasher(&MemoryStore::default());
    let valid = json!({ "email": EMAIL, "password": PASSWORD }).to_string();

    let untyped = send(&app, None, valid).await;
    let broken = send(&app, Some("application/json"), r#"{"email":"#.to_owned()).await;

    let code = "invalid_body".to_owned();
    assert_eq!(
        rejection(&untyped),
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, code.clone())
    );
    assert_eq!(rejection(&broken), (StatusCode::BAD_REQUEST, code));
    assert_eq!(hasher.calls(), 0);
}

#[tokio::test]
async fn rejects_a_body_without_exactly_the_expected_fields() {
    let store = MemoryStore::default();
    let app = app(&store);
    let bodies = [
        json!({ "email": EMAIL }),
        json!({ "email": EMAIL, "password": PASSWORD, "role": "admin" }),
        json!({ "email": EMAIL, "password": 123456789012345_u64 }),
    ];

    for body in bodies {
        let answer = send(&app, Some("application/json"), body.to_string()).await;

        let expected = (StatusCode::UNPROCESSABLE_ENTITY, "invalid_body".to_owned());
        assert_eq!(rejection(&answer), expected, "{body}");
    }
    assert!(store.users().is_empty());
}

#[tokio::test]
async fn never_echoes_a_rejected_body() {
    let app = app(&MemoryStore::default());
    let number = r#"{"email":"probe@example.com","password":12345678901234567890}"#;

    let answers = [
        send(&app, Some("application/json"), number.to_owned()).await,
        post(&app, "probe-value@@example.com", PASSWORD).await,
    ];

    for (_, headers, body) in answers {
        let answered = format!("{headers:?} {}", String::from_utf8_lossy(&body));
        for sent in ["12345678901234567890", "probe@example.com", "probe-value"] {
            assert!(!answered.contains(sent), "the answer repeats {sent}");
        }
    }
}

#[tokio::test]
async fn rejects_a_body_over_four_kib_before_hashing() {
    let (app, hasher) = app_with_hasher(&MemoryStore::default());
    let body = json!({ "email": EMAIL, "password": PASSWORD }).to_string();

    // Trailing spaces leave the JSON valid, so only its size differs.
    let over = send(&app, Some("application/json"), format!("{body:<4097}")).await;

    let expected = (StatusCode::PAYLOAD_TOO_LARGE, "body_too_large".to_owned());
    assert_eq!(rejection(&over), expected);
    assert_eq!(hasher.calls(), 0);

    let (status, _, _) = send(&app, Some("application/json"), format!("{body:<4096}")).await;

    assert_eq!(status, StatusCode::ACCEPTED);
}
