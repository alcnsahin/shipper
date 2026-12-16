use crate::config::{read_secret, Config, TelegramConfig};
use anyhow::{Context, Result};
use std::time::Duration;

pub struct DeployResult {
    pub app_name: String,
    pub platform: String,
    pub version: String,
    pub build_number: String,
    pub destination: String,
    pub success: bool,
    pub error: Option<String>,
}

pub async fn notify(config: &Config, result: &DeployResult) -> Result<()> {
    for channel in config.notify_channels() {
        match channel.as_str() {
            "telegram" => {
                if let Some(tg) = config.telegram_config() {
                    send_telegram(tg, &format_result(result)).await?;
                } else {
                    tracing::warn!("notify lists telegram but [notifications.telegram] is missing");
                }
            }
            other => {
                tracing::warn!("Unknown notification channel: {}", other);
            }
        }
    }
    Ok(())
}

fn format_result(result: &DeployResult) -> String {
    let icon = if result.success { "✅" } else { "❌" };
    if result.success {
        format!(
            "{} *{}* v{} \\({}\\) → {} {}",
            icon,
            escape_markdown(&result.app_name),
            escape_markdown(&result.version),
            escape_markdown(&result.build_number),
            escape_markdown(&result.destination),
            escape_markdown(&result.platform.to_uppercase()),
        )
    } else {
        format!(
            "{} *{}* {} deploy failed\n`{}`",
            icon,
            escape_markdown(&result.app_name),
            escape_markdown(&result.platform.to_uppercase()),
            escape_code(result.error.as_deref().unwrap_or("unknown error")),
        )
    }
}

/// Send a test message (used by the web UI's "send test notification").
pub async fn send_test(tg: &TelegramConfig, app_name: &str) -> Result<()> {
    let text = format!(
        "🔔 *shipper* test notification for *{}*",
        escape_markdown(app_name)
    );
    send_telegram(tg, &text).await
}

async fn send_telegram(config: &TelegramConfig, text: &str) -> Result<()> {
    let token = read_secret(&config.bot_token_path)?;

    let url = format!("https://api.telegram.org/bot{}/sendMessage", token.expose());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    // `without_url()` keeps the bot token (part of the URL) out of error
    // messages, which end up in logs and in the web UI.
    let res = client
        .post(&url)
        .json(&serde_json::json!({
            "chat_id": config.chat_id,
            "text": text,
            "parse_mode": "MarkdownV2",
        }))
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Telegram request failed")?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        anyhow::bail!("Telegram returned {status}: {body}");
    }

    Ok(())
}

/// Escape text for Telegram MarkdownV2 (outside code entities). The
/// backslash itself must be escaped too, which the old version missed.
fn escape_markdown(s: &str) -> String {
    const SPECIAL: &[char] = &[
        '\\', '_', '*', '[', ']', '(', ')', '~', '`', '>', '#', '+', '-', '=', '|', '{', '}', '.',
        '!',
    ];
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if SPECIAL.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Inside `code` entities only '`' and '\' may (and must) be escaped.
fn escape_code(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '`' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_escapes_backslash_and_specials() {
        assert_eq!(escape_markdown(r"a\b.c"), r"a\\b\.c");
        assert_eq!(escape_code("x.y`z\\"), "x.y\\`z\\\\");
    }

    #[test]
    fn success_message_escapes_parentheses() {
        let r = DeployResult {
            app_name: "My-App".into(),
            platform: "ios".into(),
            version: "1.2.3".into(),
            build_number: "42".into(),
            destination: "TestFlight".into(),
            success: true,
            error: None,
        };
        let text = format_result(&r);
        assert!(text.contains("My\\-App"));
        assert!(text.contains("\\(42\\)"));
        assert!(text.contains("v1\\.2\\.3"));
    }
}
