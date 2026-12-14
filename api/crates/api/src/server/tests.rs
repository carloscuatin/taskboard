use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::timeout;

use super::*;

#[tokio::test]
async fn stops_when_asked() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Router::new(), async {
        let _ = stopped.await;
    }));

    stop.send(()).expect("the server is waiting");

    let result = timeout(Duration::from_secs(1), server)
        .await
        .expect("stops in time")
        .expect("the server does not panic");
    assert!(result.is_ok());
}
