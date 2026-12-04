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

    // 1. /api/health is public and includes security headers (no wildcard CORS)
    let health = send_http(
        port,
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(health.starts_with("HTTP/1.1 200 OK"), "health={}", health);
    assert!(health.contains("X-Content-Type-Options: nosniff"));
    assert!(health.contains("Content-Security-Policy:"));
    assert!(!health.contains("Access-Control-Allow-Origin: *"));

    // 2. /api/status requires Bearer auth when API key is configured
    let unauth_status = send_http(
        port,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        unauth_status.starts_with("HTTP/1.1 401"),
        "expected 401, got: {}",
        unauth_status
    );

    let auth_status = send_http(
        port,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(
        auth_status.starts_with("HTTP/1.1 200 OK"),
        "expected 200, got: {}",
        auth_status
    );

    // 3. /metrics requires auth
    let unauth_metrics = send_http(
        port,
        "GET /metrics HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(unauth_metrics.starts_with("HTTP/1.1 401"));

    // 4. Cross-origin browser POST (with Origin != Host and no Authorization header) is blocked with 403
    let csrf_post = send_http(
        port,
        "POST /api/cancel?api_key=integration-secret-token HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    assert!(
        csrf_post.starts_with("HTTP/1.1 403"),
        "expected 403 CSRF block, got: {}",
        csrf_post
    );

    // 5. /docs serves self-contained local viewer without unpkg CDN script
    let docs = send_http(
        port,
        "GET /docs HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(docs.starts_with("HTTP/1.1 200 OK"), "docs={}", docs);
    assert!(!docs.contains("unpkg.com"));

    // 6. /api/ws returns 501 Not Implemented cleanly
    let ws = send_http(
        port,
        "GET /api/ws HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer integration-secret-token\r\nConnection: close\r\n\r\n",
    );
    assert!(ws.starts_with("HTTP/1.1 501"), "ws={}", ws);

    // Restore default unlocked key state for any other tests in the process
    dvd_ripper::api::set_api_key(String::new());
}
