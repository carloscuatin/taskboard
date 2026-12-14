use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, Request, header};
use serde_json::{Value, json};
use taskboard_application::RegisterUser;
use tower::ServiceExt;

use super::*;
use crate::router::router;
use crate::test_support::{FakeHasher, Logs, MemoryStore};

const EMAIL: &str = "user@example.com";
const PASSWORD: &str = "horse-battery-staple";

type Answer = (StatusCode, HeaderMap, Bytes);

fn app(store: &MemoryStore) -> Router {
    router(RegisterUser::new(store.clone(), FakeHasher))
}

async fn post(app: &Router, email: &str, password: &str) -> Answer {
    let request = Request::post("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "email": email, "password": password }).to_string(),
        ))
        .expect("a valid request");

    let response = app.clone().oneshot(request).await.expect("a response");
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");

    (status, headers, body)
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
