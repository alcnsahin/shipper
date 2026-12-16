use anyhow::{Context, Result};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

use crate::config::{expand_path, GoogleCredentials};
use crate::error::ShipperError;
use crate::stores::http::{map_status_to_error, map_upload_failure, send_with_retry};
use crate::utils::progress;

const PLAY_BASE: &str = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications";

// ─── Service Account JWT → OAuth2 token ──────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ServiceAccount {
    private_key: String,
    client_email: String,
    token_uri: String,
}

#[derive(Debug, Serialize)]
struct GoogleClaims {
    iss: String,
    scope: String,
    aud: String,
    iat: i64,
    exp: i64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

async fn get_access_token(creds: &GoogleCredentials) -> Result<String> {
    let sa_path = expand_path(&creds.service_account);
    let sa_json = std::fs::read_to_string(&sa_path)
        .with_context(|| format!("Failed to read service account: {}", sa_path.display()))?;
    let sa: ServiceAccount =
        serde_json::from_str(&sa_json).context("Failed to parse service account JSON")?;

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = GoogleClaims {
        iss: sa.client_email.clone(),
        scope: "https://www.googleapis.com/auth/androidpublisher".to_string(),
        aud: sa.token_uri.clone(),
        iat: now,
        exp: now + 3600,
    };

    let mut header = Header::new(Algorithm::RS256);
    header.typ = Some("JWT".to_string());

    let key = EncodingKey::from_rsa_pem(sa.private_key.as_bytes())
        .context("Failed to load RSA private key from service account")?;

    let jwt = encode(&header, &claims, &key)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;

    let form = [
        ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
        ("assertion", jwt.as_str()),
    ];

    let res = send_with_retry(
        || client.post(&sa.token_uri).form(&form),
        "Google OAuth token exchange",
    )
    .await
    .map_err(|e| match e.downcast::<ShipperError>() {
        // Terminal 4xx at the token endpoint is almost always a
        // credential/scope/clock-skew problem — promote it to AuthError
        // so the CLI can surface a credential-focused remediation hint.
        Ok(ShipperError::ApiError { status, message }) if (400..500).contains(&status) => {
            ShipperError::AuthError(format!("{message} (status {status})")).into()
        }
        Ok(other) => other.into(),
        Err(e) => e,
    })?;

    let token: TokenResponse = res.json().await?;
    Ok(token.access_token)
}

fn play_client(token: &str) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::AUTHORIZATION,
        format!("Bearer {}", token).parse().unwrap(),
    );
    reqwest::Client::builder()
        .default_headers(headers)
        .timeout(Duration::from_secs(300)) // uploads can be slow
        .build()
        .unwrap()
}

// ─── Edit lifecycle ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct EditResponse {
    id: String,
}

async fn create_edit(client: &reqwest::Client, package: &str) -> Result<String> {
    // Retrying is safe: Play Store auto-expires uncommitted edits, so
    // the worst case is a handful of orphan edits that never get
    // committed.
    let url = format!("{}/{}/edits", PLAY_BASE, package);
    let res = send_with_retry(
        || client.post(&url).json(&serde_json::json!({})),
        "create Play Store edit",
    )
    .await?;

    let edit: EditResponse = res.json().await?;
    Ok(edit.id)
}

async fn commit_edit(client: &reqwest::Client, package: &str, edit_id: &str) -> Result<()> {
    // NOT retried: committing is the state-changing step. A transient
    // failure after the server accepted the commit would double-submit
    // on retry. Caller re-runs the full pipeline if needed.
    let url = format!("{}/{}/edits/{}:commit", PLAY_BASE, package, edit_id);
    // The commit request has no body. reqwest does not emit a
    // `Content-Length` header for body-less POSTs, but Google's frontend
    // rejects such requests with `411 Length Required`. Set it explicitly.
    let res = client
        .post(&url)
        .header(reqwest::header::CONTENT_LENGTH, 0)
        .send()
        .await?;

    if !res.status().is_success() {
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        return Err(map_status_to_error(status, body, "commit Play Store edit").into());
    }

    Ok(())
}

/// A brand-new app with no published release is a "draft app". The Play
/// Store rejects any non-draft track release on such an app with HTTP 400
/// ("Only releases with status draft may be created on draft app"). We
/// detect that specific case to transparently retry as a draft release.
fn is_draft_app_error(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<ShipperError>(),
        Some(ShipperError::ApiError { status: 400, message }) if message.contains("draft app")
    )
}

// ─── Bundle upload ────────────────────────────────────────────────────────────

async fn upload_bundle(
    client: &reqwest::Client,
    package: &str,
    edit_id: &str,
    aab_path: &Path,
) -> Result<u32> {
    let file_size = std::fs::metadata(aab_path)?.len();
    let file_bytes = std::fs::read(aab_path)
        .with_context(|| format!("Failed to read artifact: {}", aab_path.display()))?;

    // `build_type = "apk"` produces an APK, which must go to the `apks`
    // endpoint — it used to be posted to `bundles`, which Play rejects.
    let is_apk = aab_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("apk"));
    let (collection, content_type, label) = if is_apk {
        (
            "apks",
            "application/vnd.android.package-archive",
            "upload APK",
        )
    } else {
        ("bundles", "application/octet-stream", "upload AAB")
    };

    let url = format!(
        "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/{}/edits/{}/{}?uploadType=media",
        package, edit_id, collection
    );

    // NOT retried: the AAB body is large and not an idempotent upload
    // session. First-shot failures surface as `UploadFailed`; operator
    // re-runs the deploy.
    let res = client
        .post(&url)
        .header(reqwest::header::CONTENT_TYPE, content_type)
        .header(reqwest::header::CONTENT_LENGTH, file_size)
        // The client-wide 5-minute timeout is too short for large bundles on
        // slow links; scale with the file size (at least 10 min, +1 min/10 MB).
        .timeout(Duration::from_secs(
            600 + file_size / (10 * 1024 * 1024) * 60,
        ))
        .body(file_bytes)
        .send()
        .await?;

    if !res.status().is_success() {
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        return Err(map_upload_failure(status, body, label).into());
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct BundleResponse {
        version_code: u32,
    }

    let bundle: BundleResponse = res.json().await?;
    Ok(bundle.version_code)
}

// ─── Track assignment ─────────────────────────────────────────────────────────

async fn assign_to_track(
    client: &reqwest::Client,
    package: &str,
    edit_id: &str,
    track: &str,
    version_code: u32,
    rollout_fraction: Option<f64>,
    draft: bool,
) -> Result<()> {
    let url = format!(
        "{}/{}/edits/{}/tracks/{}",
        PLAY_BASE, package, edit_id, track
    );

    // Release status precedence:
    // 1. `draft`     → status `draft`; the bundle is staged but not rolled
    //    out. Required for a "draft app" (no published release yet), which
    //    rejects any non-draft release with HTTP 400.
    // 2. staged      → fraction < 1.0 on production → status `inProgress`
    //    with `userFraction`.
    // 3. otherwise   → status `completed` (full 100% rollout).
    let use_staged = matches!(rollout_fraction, Some(f) if f < 1.0) && track == "production";

    let release = if draft {
        serde_json::json!({
            "status": "draft",
            "versionCodes": [version_code]
        })
    } else if use_staged {
        serde_json::json!({
            "status": "inProgress",
            "userFraction": rollout_fraction.unwrap(),
            "versionCodes": [version_code]
        })
    } else {
        serde_json::json!({
            "status": "completed",
            "versionCodes": [version_code]
        })
    };

    let body = serde_json::json!({
        "track": track,
        "releases": [release]
    });

    // PUT is idempotent — retrying replaces the track release with the
    // same payload. `send_with_retry` maps non-2xx to typed errors.
    send_with_retry(
        || client.put(&url).json(&body),
        "assign bundle to Play Store track",
    )
    .await?;

    Ok(())
}

// ─── Public API ───────────────────────────────────────────────────────────────

pub(crate) async fn upload_aab(
    google_creds: &GoogleCredentials,
    package_name: &str,
    track: &str,
    aab_path: &Path,
    rollout_fraction: Option<f64>,
    draft: bool,
) -> Result<u32> {
    let token = get_access_token(google_creds).await?;
    let client = play_client(&token);

    let edit_id = create_edit(&client, package_name).await?;
    tracing::debug!("Created Play Store edit: {}", edit_id);

    let version_code = upload_bundle(&client, package_name, &edit_id, aab_path).await?;
    tracing::debug!("Uploaded bundle, version code: {}", version_code);

    assign_to_track(
        &client,
        package_name,
        &edit_id,
        track,
        version_code,
        rollout_fraction,
        draft,
    )
    .await?;
    tracing::debug!("Assigned to track: {}", track);

    match commit_edit(&client, package_name, &edit_id).await {
        Ok(()) => {
            tracing::debug!("Committed edit");
        }
        // Auto-fallback: a brand-new app with no published release rejects
        // non-draft releases. Rather than make the operator toggle a config
        // flag for the first release (and remember to remove it afterwards),
        // transparently re-assign the same edit as a draft release and
        // commit again. Once the first release is published this branch is
        // never taken — the normal `completed` commit succeeds. If the
        // caller already requested `draft`, there is nothing to fall back to.
        Err(e) if !draft && is_draft_app_error(&e) => {
            tracing::warn!("App has no published release yet — retrying as a draft release");
            progress::info(
                "App has no published release yet — uploading as a draft release. \
                 Publish the first rollout in the Play Console to go live.",
            );
            assign_to_track(
                &client,
                package_name,
                &edit_id,
                track,
                version_code,
                rollout_fraction,
                true,
            )
            .await?;
            commit_edit(&client, package_name, &edit_id).await?;
            tracing::debug!("Committed edit (draft fallback)");
        }
        Err(e) => return Err(e),
    }

    Ok(version_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_draft_app_commit_error() {
        let err: anyhow::Error = ShipperError::ApiError {
            status: 400,
            message: "Only releases with status draft may be created on draft app.".to_string(),
        }
        .into();
        assert!(is_draft_app_error(&err));
    }

    #[test]
    fn ignores_other_400_errors() {
        let err: anyhow::Error = ShipperError::ApiError {
            status: 400,
            message: "Version code 5 has already been used.".to_string(),
        }
        .into();
        assert!(!is_draft_app_error(&err));
    }

    #[test]
    fn ignores_non_400_draft_app_text() {
        let err: anyhow::Error = ShipperError::ApiError {
            status: 403,
            message: "draft app".to_string(),
        }
        .into();
        assert!(!is_draft_app_error(&err));
    }
}
