//! Access token for the web UI.
//!
//! A random 256-bit token is created on first start and kept in
//! `~/.shipper/web/token` (mode 0600). The browser receives it once through
//! the URL fragment (`/#token=...`), stores it in `localStorage` and sends it
//! as `Authorization: Bearer <token>` on every API call. Because the token
//! travels in a header — never in a cookie — other websites cannot make
//! authenticated requests to the local server (no CSRF / DNS-rebinding
//! exposure), and processes of other users cannot read the token file.

use anyhow::{Context, Result};
use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};

use super::SharedState;

pub fn token_path() -> std::path::PathBuf {
    crate::store::web_dir().join("token")
}

fn generate_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| anyhow::anyhow!("no secure random source available: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Read the token, creating it if missing or malformed.
pub fn load_or_create_token() -> Result<String> {
    let path = token_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let t = text.trim();
        if t.len() >= 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(t.to_string());
        }
    }
    rotate_token()
}

/// Replace the token; existing browser sessions must log in again.
pub fn rotate_token() -> Result<String> {
    let token = generate_token()?;
    crate::utils::secret::write_owner_only(&token_path(), token.as_bytes())
        .context("Failed to save the web access token")?;
    Ok(token)
}

/// Constant-time comparison so response timing does not leak the token.
fn tokens_match(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub async fn require_token(State(state): State<SharedState>, req: Request, next: Next) -> Response {
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    match presented {
        Some(t) if tokens_match(t, &state.token) => next.run(req).await,
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized" })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_created_once_and_private() {
        let _home = crate::store::test_support::temp_home();
        let a = load_or_create_token().unwrap();
        let b = load_or_create_token().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        #[cfg(unix)]
        assert_eq!(crate::utils::secret::file_mode(&token_path()), Some(0o600));
        let c = rotate_token().unwrap();
        assert_ne!(a, c);
    }

    #[test]
    fn compare() {
        assert!(tokens_match("abc", "abc"));
        assert!(!tokens_match("abc", "abd"));
        assert!(!tokens_match("abc", "abcd"));
    }
}
