//! Loopback HTTP integration tests for the embedded REST API server (`feature = "api"`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

fn pick_free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn send_http(port: u16, raw_request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to api server");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(raw_request.as_bytes()).unwrap();
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    String::from_utf8_lossy(&resp).into_owned()
}

#[test]
fn test_embedded_api_server_auth_security_headers_csrf_and_routes() {
    let port = pick_free_port();
    dvd_ripper::api::set_api_key("integration-secret-token".to_string());
    dvd_ripper::api::start_embedded_api_server_on(
        &format!("127.0.0.1:{}", port),
        "Z:\\MockDrive".to_string(),
    )
    .expect("start api server on loopback");

    // 1. /api/health is public, minimal (no appliance_state leak), and includes security headers
    let health = send_http(
        port,
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(health.starts_with("HTTP/1.1 200 OK"), "health={}", health);
    assert!(health.contains("X-Content-Type-Options: nosniff"));
    assert!(health.contains("Content-Security-Policy:"));
    assert!(!health.contains("Access-Control-Allow-Origin: *"));
    assert!(!health.contains("appliance_state"));

    // 2. HTTP smuggling defenses: Transfer-Encoding -> 501, duplicate Content-Length -> 400
    let te = send_http(
        port,
        "POST /api/cancel HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n",
    );
    assert!(te.starts_with("HTTP/1.1 501"), "te={}", te);

    let dup_cl = send_http(
        port,
        "POST /api/cancel HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
    );
    assert!(dup_cl.starts_with("HTTP/1.1 400"), "dup_cl={}", dup_cl);

    // 3. /api/status & /api/openapi.json require header auth (query ?api_key= rejected on non-SSE)
    let unauth_status = send_http(
        port,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(unauth_status.starts_with("HTTP/1.1 401"));

    let query_key_status = send_http(
        port,
        "GET /api/status?api_key=integration-secret-token HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        query_key_status.starts_with("HTTP/1.1 401"),
        "query param key must be rejected on non-SSE routes: {}",
        query_key_status
    );

    let unauth_openapi = send_http(
        port,
        "GET /api/openapi.json HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(unauth_openapi.starts_with("HTTP/1.1 401"));

    let auth_status = send_http(
        port,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(auth_status.starts_with("HTTP/1.1 200 OK"));

    let x_api_key_status = send_http(
        port,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nX-API-Key: integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(x_api_key_status.starts_with("HTTP/1.1 200 OK"));

    // 4. /metrics requires auth
    let unauth_metrics = send_http(
        port,
        "GET /metrics HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(unauth_metrics.starts_with("HTTP/1.1 401"));

    // 5. CSRF Sec-Fetch-Site: cross-site is blocked with 403 even with header auth
    let csrf_sfs = send_http(
        port,
        "POST /api/cancel HTTP/1.1\r\nHost: 127.0.0.1\r\nSec-Fetch-Site: cross-site\r\nAuthorization: Bearer integration-secret-token\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    assert!(
        csrf_sfs.starts_with("HTTP/1.1 403"),
        "expected 403 Sec-Fetch-Site block, got: {}",
        csrf_sfs
    );

    // 6. Input validation: unsafe drive on /api/rip, NaN time on /api/thumbnail, oversized /api/queue/batch
    let bad_drive = send_http(
        port,
        "POST /api/rip?drive=--evil-flag HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    assert!(
        bad_drive.starts_with("HTTP/1.1 400"),
        "bad_drive={}",
        bad_drive
    );

    let nan_thumb = send_http(
        port,
        "GET /api/thumbnail?time=NaN HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(
        nan_thumb.starts_with("HTTP/1.1 400"),
        "nan_thumb={}",
        nan_thumb
    );

    let big_batch = format!("[{}]", vec!["{}"; 70].join(","));
    let batch_req = format!(
        "POST /api/queue/batch HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        big_batch.len(),
        big_batch
    );
    let batch_resp = send_http(port, &batch_req);
    assert!(
        batch_resp.starts_with("HTTP/1.1 400"),
        "batch_resp={}",
        batch_resp
    );

    // 7. /docs serves self-contained local viewer without unpkg CDN script
    let docs = send_http(
        port,
        "GET /docs HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(docs.starts_with("HTTP/1.1 200 OK"), "docs={}", docs);
    assert!(!docs.contains("unpkg.com"));

    // 8. /api/ws returns 501 Not Implemented cleanly
    let ws = send_http(
        port,
        "GET /api/ws HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(ws.starts_with("HTTP/1.1 501"), "ws={}", ws);

    // 9. Auth brute-force rate limiter triggers 429 Too Many Requests after repeated failures
    let mut saw_429 = false;
    for _ in 0..12 {
        let r = send_http(
            port,
            "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer wrong-key\r\nConnection: close\r\n\r\n",
        );
        if r.starts_with("HTTP/1.1 429") {
            saw_429 = true;
            break;
        }
    }
    assert!(
        saw_429,
        "Expected 429 Too Many Requests after repeated auth failures"
    );

    // Restore default unlocked key state
    dvd_ripper::api::set_api_key(String::new());
}
