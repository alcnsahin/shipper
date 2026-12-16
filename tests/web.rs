//! Starts the real `shipper web` server and checks the HTTP surface that does
//! not need any project: health, the UI assets, and that the API requires the
//! access token.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
    home: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Minimal HTTP/1.1 client: returns (status, headers + body text).
fn request(port: u16, method: &str, path: &str, token: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, response)
}

fn start() -> Server {
    let home = tempfile::tempdir().unwrap();
    let port = free_port();
    let child = Command::new(env!("CARGO_BIN_EXE_shipper"))
        .args(["web", "--no-open", "--port", &port.to_string()])
        .env("SHIPPER_HOME", home.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let server = Server { child, port, home };
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return server;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("shipper web did not start on port {port}");
}

#[test]
fn web_server_serves_ui_and_protects_api() {
    let server = start();
    let port = server.port;

    let (status, body) = request(port, "GET", "/api/health", None);
    assert_eq!(status, 200);
    assert!(body.contains("\"ok\":true"));

    let (status, body) = request(port, "GET", "/", None);
    assert_eq!(status, 200);
    assert!(body.contains("/app.js"));
    assert!(body.to_lowercase().contains("content-security-policy"));

    let (status, _) = request(port, "GET", "/app.js", None);
    assert_eq!(status, 200);

    let (status, _) = request(port, "GET", "/api/projects", None);
    assert_eq!(status, 401);
    let (status, _) = request(port, "GET", "/api/projects", Some("wrong"));
    assert_eq!(status, 401);

    let token = std::fs::read_to_string(server.home.path().join("web/token")).unwrap();
    let token = token.trim();
    let (status, body) = request(port, "GET", "/api/projects", Some(token));
    assert_eq!(status, 200, "{body}");
    assert!(body.ends_with("[]"));

    let (status, body) = request(port, "GET", "/api/runs", Some(token));
    assert_eq!(status, 200, "{body}");
}
