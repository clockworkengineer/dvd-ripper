//! HTTP JSON Webhook notification sender (Discord, Slack, Ntfy, Telegram, Gotify).

use crate::domain::ports::notification::{NotificationEvent, Notifier};
use crate::infrastructure::notifications::rich_webhooks::build_discord_rich_embed;
#[cfg(feature = "http")]
use crate::infrastructure::system::http::{
    SsrfPolicy, shared_no_redirect_http_client, validate_resolved_http_url,
};
use crate::infrastructure::system::http::{redact_url_for_log, validate_safe_http_url};
use anyhow::{Result, anyhow};
use std::fmt;

/// Builds a unified JSON webhook payload compatible with Discord, Slack, Ntfy, Telegram, and Gotify.
pub fn build_webhook_payload(disc_name: &str, status: &str, message: &str) -> String {
    let text_message = format!("📀 DVD Ripper [{}] - {}: {}", disc_name, status, message);
    serde_json::json!({
        "appliance": "dvd-ripper",
        "status": status,
        "disc": disc_name,
        "message": message,
        "content": text_message,
        "text": text_message,
        "title": "DVD Ripper Alert",
        "timestamp": crate::domain::naming::now_timestamp_str()
    })
    .to_string()
}

/// Sends an HTTP POST JSON webhook notification with optional Bearer / `X-Webhook-Secret` header.
pub fn send_webhook_notification(
    webhook_url: &str,
    disc_name: &str,
    status: &str,
    message: &str,
    webhook_secret: Option<&str>,
) -> Result<()> {
    let safe_url = validate_safe_http_url(webhook_url)?;
    let lower_url = safe_url.to_ascii_lowercase();
    let payload = if lower_url.contains("discord.com/api/webhooks/")
        || lower_url.contains("discordapp.com/api/webhooks/")
    {
        build_discord_rich_embed(disc_name, status, message, None, None, None, None)
    } else {
        build_webhook_payload(disc_name, status, message)
    };

    #[cfg(not(feature = "http"))]
    {
        let _ = (payload, webhook_secret);
        Err(anyhow!(
            "HTTP webhook dispatch requires the `http` Cargo feature (target: {})",
            redact_url_for_log(safe_url)
        ))
    }
    #[cfg(feature = "http")]
    {
        validate_resolved_http_url(safe_url, SsrfPolicy::AllowPrivateLan)?;
        // Use no-redirect client so auth/signature headers never leak across cross-origin 30x redirects.
        let mut req = shared_no_redirect_http_client()
            .post(safe_url)
            .header("Content-Type", "application/json");

        if let Some(secret) = webhook_secret
            && !secret.trim().is_empty()
        {
            let clean = secret.trim();
            let sig = crate::infrastructure::storage::hash::hmac_sha256_hex(
                clean.as_bytes(),
                payload.as_bytes(),
            );
            req = req.header("X-Hub-Signature-256", format!("sha256={}", sig));
        }

        let resp = req.body(payload).send()?;
        let status_code = resp.status();
        if !status_code.is_success() {
            return Err(anyhow!(
                "Webhook endpoint {} returned HTTP {}",
                redact_url_for_log(safe_url),
                status_code
            ));
        }
        Ok(())
    }
}

/// Dispatches JSON notifications via HTTP webhook (Discord, Slack, Ntfy, generic POST).
#[derive(Clone)]
pub struct WebhookNotifier {
    /// Destination HTTP/HTTPS webhook endpoint URL.
    pub webhook_url: String,
    /// Optional shared HMAC-SHA256 signing secret for the `X-Hub-Signature-256` header.
    pub webhook_secret: Option<String>,
}

impl fmt::Debug for WebhookNotifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookNotifier")
            .field("webhook_url", &redact_url_for_log(&self.webhook_url))
            .field(
                "webhook_secret",
                &self.webhook_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl WebhookNotifier {
    /// Creates a new `WebhookNotifier` for the specified URL and optional HMAC signing secret.
    pub fn new(webhook_url: impl Into<String>, webhook_secret: Option<String>) -> Self {
        Self {
            webhook_url: webhook_url.into(),
            webhook_secret,
        }
    }
}

impl Notifier for WebhookNotifier {
    fn send(&self, event: &NotificationEvent) -> Result<()> {
        let (title, status, message) = match event {
            NotificationEvent::RipStarted { title, drive } => (
                *title,
                "Started",
                format!("Began ripping '{}' from drive {}", title, drive),
            ),
            NotificationEvent::RipProgress { title, percent } => {
                (*title, "Progress", format!("{:.1}% complete", percent))
            }
            NotificationEvent::RipSuccess {
                title,
                output_file,
                duration_secs,
            } => (
                *title,
                "Success",
                format!(
                    "Successfully ripped to '{}' ({:.1}s)",
                    output_file, duration_secs
                ),
            ),
            NotificationEvent::RipFailed {
                title,
                error_message,
            } => (*title, "Failed", format!("Rip failed: {}", error_message)),
            NotificationEvent::RipCancelled { title } => (
                *title,
                "Cancelled",
                "Rip job was cancelled by user".to_string(),
            ),
            NotificationEvent::DiscDetected { label, drive } => (
                *label,
                "Detected",
                format!(
                    "New DVD disc inserted into drive {}. Awaiting movie search & selection.",
                    drive
                ),
            ),
        };

        send_webhook_notification(
            &self.webhook_url,
            title,
            status,
            &message,
            self.webhook_secret.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn test_build_webhook_payload() {
        let payload = build_webhook_payload("ALIENS", "Success", "Completed rip");
        assert!(payload.contains("\"appliance\":\"dvd-ripper\""));
        assert!(payload.contains("\"disc\":\"ALIENS\""));
    }

    #[cfg(feature = "http")]
    #[test]
    fn test_webhook_notifier_all_events() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{}/webhook", port);

        let captured_headers = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured_clone = std::sync::Arc::clone(&captured_headers);
        let handle = thread::spawn(move || {
            for _ in 0..5 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 2048];
                    if let Ok(n) = stream.read(&mut buf) {
                        captured_clone
                            .lock()
                            .unwrap()
                            .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                    }
                    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });

        let notifier = WebhookNotifier::new(&url, Some("secret123".to_string()));
        assert_eq!(notifier.webhook_url, url);
        assert_eq!(notifier.webhook_secret.as_deref(), Some("secret123"));

        let events = [
            NotificationEvent::RipStarted {
                title: "Movie 1",
                drive: "D:\\",
            },
            NotificationEvent::RipProgress {
                title: "Movie 1",
                percent: 50.0,
            },
            NotificationEvent::RipSuccess {
                title: "Movie 1",
                output_file: "out.mp4",
                duration_secs: 120.0,
            },
            NotificationEvent::RipFailed {
                title: "Movie 1",
                error_message: "Transcode failed",
            },
            NotificationEvent::RipCancelled { title: "Movie 1" },
        ];

        for ev in &events {
            assert!(notifier.send(ev).is_ok());
        }

        let _ = handle.join();
        let captured = captured_headers.lock().unwrap();
        assert_eq!(captured.len(), 5);
        for req_text in captured.iter() {
            let lower = req_text.to_ascii_lowercase();
            assert!(
                lower.contains("x-hub-signature-256: sha256="),
                "Expected HMAC-SHA256 signature header, got: {}",
                req_text
            );
            assert!(
                !req_text.contains("secret123"),
                "Plaintext webhook secret must not be transmitted verbatim"
            );
        }
        let cloned = notifier.clone();
        assert_eq!(format!("{:?}", notifier), format!("{:?}", cloned));
    }

    #[cfg(feature = "http")]
    #[test]
    fn test_webhook_non_200_error_disc_detected_and_debug_redaction() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{}/hook?token=LEAKED_TOK", port);

        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });

        let notifier = WebhookNotifier::new(&url, Some("MY_WEBHOOK_SECRET".to_string()));
        let dbg = format!("{:?}", notifier);
        assert!(!dbg.contains("MY_WEBHOOK_SECRET"));
        assert!(!dbg.contains("LEAKED_TOK"));
        assert!(dbg.contains("[REDACTED]"));

        let err = notifier
            .send(&NotificationEvent::DiscDetected {
                label: "ALIENS",
                drive: "D:\\",
            })
            .unwrap_err();
        assert!(err.to_string().contains("500"));
        assert!(!err.to_string().contains("LEAKED_TOK"));
        let _ = handle.join();
    }
}
