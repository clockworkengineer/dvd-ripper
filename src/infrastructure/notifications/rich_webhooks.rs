//! Rich Notification Webhook Builders for Discord, Telegram, and Homelab Dashboards.
//!
//! Generates structured JSON payloads with visual embed cards, poster thumbnails,
//! duration, bitrate, and media server badges.

use serde_json::json;

/// Maps a status string to its canonical `(embed_color, status_icon)` pair.
fn status_visuals(status: &str) -> (u32, &'static str) {
    match status.to_lowercase().as_str() {
        "success" | "completed" => (0x2ecc71, "✅"),
        "started" | "running" => (0x3498db, "⏳"),
        "failed" | "error" => (0xe74c3c, "❌"),
        "cancelled" => (0x95a5a6, "🛑"),
        _ => (0x9b59b6, "📀"),
    }
}

/// Formats a Discord-specific Webhook payload with a colored rich embed card.
#[must_use]
pub fn build_discord_rich_embed(
    title: &str,
    status: &str,
    message: &str,
    poster_url: Option<&str>,
    duration_str: Option<&str>,
    file_size_str: Option<&str>,
    codec: Option<&str>,
) -> String {
    let (color, status_icon) = status_visuals(status);

    let mut fields = vec![json!({
        "name": "Status",
        "value": format!("{} {}", status_icon, status),
        "inline": true
    })];

    if let Some(dur) = duration_str {
        fields.push(json!({
            "name": "Duration",
            "value": dur,
            "inline": true
        }));
    }

    if let Some(sz) = file_size_str {
        fields.push(json!({
            "name": "File Size",
            "value": sz,
            "inline": true
        }));
    }

    if let Some(c) = codec {
        fields.push(json!({
            "name": "Codec",
            "value": c,
            "inline": true
        }));
    }

    let mut embed = json!({
        "title": format!("📀 {}", title),
        "description": message,
        "color": color,
        "fields": fields,
        "footer": {
            "text": "DVD Ripper Homelab Appliance"
        },
        "timestamp": crate::domain::naming::now_timestamp_str()
    });

    if let Some(poster) = poster_url
        && !poster.trim().is_empty()
    {
        embed["thumbnail"] = json!({ "url": poster });
    }

    let payload = json!({
        "username": "DVD Ripper",
        "avatar_url": "https://raw.githubusercontent.com/clockworkengineer/dvd-ripper/master/assets/icon.png",
        "embeds": [embed]
    });

    serde_json::to_string(&payload).unwrap_or_default()
}

fn escape_telegram_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Formats a Telegram Bot API HTML payload (`sendMessage`) with HTML-escaped user content.
#[must_use]
pub fn build_telegram_html_payload(
    chat_id: &str,
    title: &str,
    status: &str,
    message: &str,
    duration_str: Option<&str>,
) -> String {
    let (_, status_icon) = status_visuals(status);

    let mut text = format!(
        "<b>{} DVD Ripper</b>\n<b>Title:</b> <code>{}</code>\n<b>Status:</b> {}\n<b>Message:</b> {}",
        status_icon,
        escape_telegram_html(title),
        escape_telegram_html(status),
        escape_telegram_html(message)
    );

    if let Some(dur) = duration_str {
        text.push_str(&format!("\n<b>Duration:</b> {}", escape_telegram_html(dur)));
    }

    let payload = json!({
        "chat_id": chat_id,
        "parse_mode": "HTML",
        "text": text,
        "disable_web_page_preview": false
    });

    serde_json::to_string(&payload).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_discord_rich_embed_success() {
        let payload = build_discord_rich_embed(
            "The Matrix (1999)",
            "Success",
            "Transcoded with HEVC 10-bit",
            Some("https://example.com/poster.jpg"),
            Some("2h 16m"),
            Some("4.5 GB"),
            Some("hevc"),
        );

        assert!(payload.contains("The Matrix (1999)"));
        assert!(payload.contains("https://example.com/poster.jpg"));
        assert!(payload.contains("4.5 GB"));
        assert!(payload.contains("3066993")); // 0x2ecc71 in decimal
    }

    #[test]
    fn test_build_telegram_html_payload() {
        let payload = build_telegram_html_payload(
            "123456789",
            "Pulp Fiction",
            "Started",
            "Beginning rip from drive D:",
            Some("2h 34m"),
        );

        assert!(payload.contains("123456789"));
        assert!(payload.contains("Pulp Fiction"));
        assert!(payload.contains("<b>Status:</b> Started"));
    }

    #[test]
    fn test_rich_webhooks_all_status_visuals_minimal_fields_and_html_escaping() {
        // Discord embed across failed/cancelled/unknown statuses and without optional fields
        for (status, expected_color, expected_icon) in [
            ("Failed", 0xe74c3c, "❌"),
            ("Cancelled", 0x95a5a6, "🛑"),
            ("Detected", 0x9b59b6, "📀"),
        ] {
            let raw = build_discord_rich_embed("Disc", status, "Msg", Some("  "), None, None, None);
            let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
            let embed = &parsed["embeds"][0];
            assert_eq!(embed["color"].as_u64(), Some(expected_color as u64));
            assert!(
                embed["fields"][0]["value"]
                    .as_str()
                    .unwrap()
                    .contains(expected_icon)
            );
            assert_eq!(embed["fields"].as_array().unwrap().len(), 1);
            assert!(embed.get("thumbnail").is_none());
        }

        // Telegram escapes HTML special characters in title, status, message, and duration
        let tg_raw = build_telegram_html_payload(
            "999",
            "Tom & Jerry <Special>",
            "Error",
            "Bad <tag> & >",
            None,
        );
        let tg: serde_json::Value = serde_json::from_str(&tg_raw).unwrap();
        let text = tg["text"].as_str().unwrap();
        assert!(text.contains("Tom &amp; Jerry &lt;Special&gt;"));
        assert!(text.contains("Bad &lt;tag&gt; &amp; &gt;"));
        assert!(!text.contains("<b>Duration:</b>"));
    }
}
