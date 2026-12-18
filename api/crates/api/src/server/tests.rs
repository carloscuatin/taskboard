use std::time::Duration;

use taskboard_application::RegisterUser;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};

use super::*;
use crate::test_support::{FakeHasher, GatedHasher, MemoryStore, test_router};

/// Longer than any test waits, so that only the request decides when the server stops.
const LONG_DRAIN: Duration = Duration::from_secs(60);

#[tokio::test]
async fn stops_when_asked() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(
        listener,
        Router::new(),
        async {
            let _ = stopped.await;
        },
        LONG_DRAIN,
    ));

    stop.send(()).expect("the server is waiting");

    let result = timeout(Duration::from_secs(1), server)
        .await
        .expect("stops in time")
        .expect("the server does not panic");
    assert!(result.is_ok());
}

#[tokio::test]
async fn answers_a_request_in_flight_before_stopping() {
    let hasher = GatedHasher::default();
    let app = test_router(RegisterUser::new(MemoryStore::default(), hasher.clone()));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("an address");
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(
        listener,
        app,
        async {
            let _ = stopped.await;
        },
        LONG_DRAIN,
    ));

    // The request as it travels: a request line, headers, an empty line and the body.
    let body = r#"{"email":"user@example.com","password":"horse-battery-staple"}"#;
    let request = format!(
        "POST /auth/register HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.write_all(request.as_bytes()).await.expect("send");
    hasher.started.notified().await;

    stop.send(()).expect("the server is waiting");
    sleep(Duration::from_millis(100)).await;
    assert!(!server.is_finished(), "stopped with a request in flight");
    hasher.release.notify_one();

    let mut response = String::new();
    timeout(Duration::from_secs(1), stream.read_to_string(&mut response))
        .await
        .expect("answers in time")
        .expect("read");
    assert!(response.starts_with("HTTP/1.1 202"), "{response}");
    timeout(Duration::from_secs(1), server)
        .await
        .expect("stops in time")
        .expect("the server does not panic")
        .expect("stops cleanly");
}

#[tokio::test]
async fn gives_up_on_a_half_sent_request_after_the_drain_limit() {
    let drain_limit = Duration::from_millis(200);
    let app = test_router(RegisterUser::new(
        MemoryStore::default(),
        FakeHasher::default(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("an address");
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(
        listener,
        app,
        async {
            let _ = stopped.await;
        },
        drain_limit,
    ));

    // Announces 60 bytes of body and never sends the rest of them.
    let request = format!(
        "POST /auth/register HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
         Content-Length: 60\r\n\r\n{{\"email\":"
    );
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.write_all(request.as_bytes()).await.expect("send");
    sleep(Duration::from_millis(100)).await;

    let asked = Instant::now();
    stop.send(()).expect("the server is waiting");

    timeout(Duration::from_secs(1), server)
        .await
        .expect("stops in time")
        .expect("the server does not panic")
        .expect("stops cleanly");
    // It waited for the request, so the request was in flight.
    assert!(asked.elapsed() >= drain_limit);
}
