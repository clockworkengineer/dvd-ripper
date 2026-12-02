//! HTTP JSON Webhook notification sender (Discord, Slack, Ntfy, Telegram, Gotify).

use crate::domain::ports::notification::{NotificationEvent, Notifier};
use crate::infrastructure::notifications::rich_webhooks::build_discord_rich_embed;
use crate::infrastructure::system::http::{shared_http_client, validate_safe_http_url};
use anyhow::Result;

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

    let mut req = shared_http_client()
        .post(safe_url)
        .header("Content-Type", "application/json");

    if let Some(secret) = webhook_secret
        && !secret.trim().is_empty()
    {
        let clean = secret.trim();
        req = req
            .header("Authorization", format!("Bearer {}", clean))
            .header("X-Webhook-Secret", clean);
    }

    let resp = req.body(payload).send()?;
    println!(
        "[Webhook Telemetry] Sent notification to {} (HTTP {})",
        webhook_url,
        resp.status()
    );
    Ok(())
}

/// Dispatches JSON notifications via HTTP webhook (Discord, Slack, Ntfy, generic POST).
#[derive(Debug, Clone)]
pub struct WebhookNotifier {
    pub webhook_url: String,
    pub webhook_secret: Option<String>,
}

impl WebhookNotifier {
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

    #[test]
    fn test_webhook_notifier_all_events() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{}/webhook", port);

        let handle = thread::spawn(move || {
            for _ in 0..5 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf);
                    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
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
        let cloned = notifier.clone();
        assert_eq!(format!("{:?}", notifier), format!("{:?}", cloned));
    }
}
