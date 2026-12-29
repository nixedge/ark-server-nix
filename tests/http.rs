#![cfg(feature = "web")]
use arkctl::{
    control::protocol::{
        Envelope, REQUEST_LIMIT, RESPONSE_LIMIT, Reply, Request as BrokerRequest, read_frame,
        write_frame,
    },
    web::{Config, router},
};
use axum::{body::Body, http::Request};
use serde_json::json;
use std::{os::unix::net::UnixListener, thread};
use tower::ServiceExt;

fn config(socket: std::path::PathBuf) -> Config {
    Config {
        origins: vec!["http://ark.test:8080".into()],
        socket,
        assets: "/nonexistent".into(),
    }
}
fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", "ark.test:8080")
}
#[tokio::test]
async fn rejects_foreign_origins_before_contacting_broker() {
    let app = router(config("/missing".into())).unwrap();
    for origin in ["http://evil.test", "null", ""] {
        let response = app
            .clone()
            .oneshot(
                request("POST", "/api/v1/operations")
                    .header("origin", origin)
                    .header("x-ark-control", "1")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 403);
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    let denied = app
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "evil.test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);
}
#[tokio::test]
async fn requires_json_bounds_bodies_and_never_mutates_on_get() {
    let app = router(config("/missing".into())).unwrap();
    let post = || {
        request("POST", "/api/v1/operations")
            .header("origin", "http://ark.test:8080")
            .header("x-ark-control", "1")
    };
    assert_eq!(
        app.clone()
            .oneshot(post().body(Body::from("{}")).unwrap())
            .await
            .unwrap()
            .status(),
        415
    );
    assert_eq!(
        app.clone()
            .oneshot(
                post()
                    .header("content-type", "application/json")
                    .body(Body::from("x".repeat(17000)))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        413
    );
    assert_eq!(
        app.oneshot(
            request("GET", "/api/v1/operations")
                .body(Body::empty())
                .unwrap()
        )
        .await
        .unwrap()
        .status(),
        404
    );
}
#[tokio::test]
async fn snapshot_cursor_is_decoded_and_only_typed_requests_cross_socket() {
    let dir = std::env::temp_dir().join(format!("ark-http-{}", arkctl::control::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("control.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let envelope: Envelope = read_frame(&mut stream, REQUEST_LIMIT).unwrap();
        assert_eq!(envelope.version, 1);
        match envelope.request {
            BrokerRequest::Snapshots { map, cursor, limit } => {
                assert_eq!(map, "island");
                assert_eq!(cursor.as_deref(), Some("autosnap_12:00"));
                assert_eq!(limit, 10);
            }
            _ => panic!("wrong request"),
        }
        write_frame(
            &mut stream,
            &Reply {
                status: 200,
                data: json!({"entries":[]}),
            },
            RESPONSE_LIMIT,
        )
        .unwrap();
    });
    let response = router(config(path))
        .unwrap()
        .oneshot(
            request(
                "GET",
                "/api/v1/maps/island/snapshots?cursor=autosnap_12%3A00&limit=10",
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    server.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
