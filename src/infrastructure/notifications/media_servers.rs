//! Plex, Jellyfin, and Emby library refresh URL builders and [`Notifier`] adapter.

use crate::domain::ports::notification::{NotificationEvent, Notifier};
use crate::infrastructure::system::http::{shared_http_client, validate_safe_http_url};
use anyhow::Result;

/// Builds a media server library refresh URL for Plex, Jellyfin, or Emby.
pub fn format_media_server_refresh_url(server_type: &str, base_url: &str, key: &str) -> String {
    let base = base_url.trim_end_matches('/');
    match server_type.to_ascii_lowercase().as_str() {
        "plex" => format!("{}/library/sections/all/refresh?X-Plex-Token={}", base, key),
        "jellyfin" => format!("{}/Items/Root/Refresh?api_key={}", base, key),
        _ => format!("{}/Library/Refresh?api_key={}", base, key),
    }
}

fn send_media_server_refresh_post(
    server_name: &str,
    base_url: &str,
    endpoint: &str,
) -> Result<()> {
    validate_safe_http_url(base_url)?;
    let safe_endpoint = validate_safe_http_url(endpoint)?;
    println!(
        "[Media Server] Requesting {} library refresh: {}",
        server_name, base_url
    );
    let client = shared_http_client();
    let mut success = false;
    for attempt in 1..=3 {
        if client.post(safe_endpoint).send().is_ok() {
            success = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300 * attempt));
    }

    if success {
        println!(
            "[Media Server] Successfully triggered {} scan.",
            server_name
        );
    } else {
        println!(
            "[Media Server Warning] Could not reach {} at {}",
            server_name, base_url
        );
    }
    Ok(())
}

/// Triggers a Plex library refresh scan.
pub fn trigger_plex_library_scan(url: &str, token: &str) -> Result<()> {
    let endpoint = format_media_server_refresh_url("plex", url, token);
    send_media_server_refresh_post("Plex", url, &endpoint)
}

/// Triggers a Jellyfin library refresh scan.
pub fn trigger_jellyfin_library_scan(url: &str, api_key: &str) -> Result<()> {
    let endpoint = format_media_server_refresh_url("jellyfin", url, api_key);
    send_media_server_refresh_post("Jellyfin", url, &endpoint)
}

/// Triggers an Emby library refresh scan.
pub fn trigger_emby_library_scan(url: &str, api_key: &str) -> Result<()> {
    let endpoint = format_media_server_refresh_url("emby", url, api_key);
    send_media_server_refresh_post("Emby", url, &endpoint)
}

/// Triggers library refresh scans for any configured Plex, Jellyfin, and Emby instances.
pub fn trigger_media_servers(
    plex: Option<(&str, &str)>,
    jellyfin: Option<(&str, &str)>,
    emby: Option<(&str, &str)>,
) {
    if let Some((url, token)) = plex {
        let _ = trigger_plex_library_scan(url, token);
    }
    if let Some((url, key)) = jellyfin {
        let _ = trigger_jellyfin_library_scan(url, key);
    }
    if let Some((url, key)) = emby {
        let _ = trigger_emby_library_scan(url, key);
    }
}

/// Triggers library refresh scans for Plex, Jellyfin, and Emby upon rip success.
#[derive(Debug, Clone, Default)]
pub struct MediaServerNotifier {
    pub plex_url: Option<String>,
    pub plex_token: Option<String>,
    pub jellyfin_url: Option<String>,
    pub jellyfin_api_key: Option<String>,
    pub emby_url: Option<String>,
    pub emby_api_key: Option<String>,
}

impl MediaServerNotifier {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Notifier for MediaServerNotifier {
    fn send(&self, event: &NotificationEvent) -> Result<()> {
        if let NotificationEvent::RipSuccess { .. } = event {
            trigger_media_servers(
                self.plex_url.as_deref().zip(self.plex_token.as_deref()),
                self.jellyfin_url
                    .as_deref()
                    .zip(self.jellyfin_api_key.as_deref()),
                self.emby_url.as_deref().zip(self.emby_api_key.as_deref()),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_media_server_url_builders_and_notifier() {
        assert_eq!(
            format_media_server_refresh_url("plex", "http://localhost:32400/", "tok"),
            "http://localhost:32400/library/sections/all/refresh?X-Plex-Token=tok"
        );
        assert_eq!(
            format_media_server_refresh_url("jellyfin", "http://localhost:8096/", "key"),
            "http://localhost:8096/Items/Root/Refresh?api_key=key"
        );
        assert_eq!(
            format_media_server_refresh_url("emby", "http://localhost:8096/", "key"),
            "http://localhost:8096/Library/Refresh?api_key=key"
        );

        let notifier = MediaServerNotifier::new();
        let event = NotificationEvent::RipStarted {
            title: "Test",
            drive: "D:\\",
        };
        assert!(notifier.send(&event).is_ok());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for _ in 0..3 {
                if let Ok((mut s, _)) = listener.accept() {
                    use std::io::Write;
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                }
            }
        });
        let base = format!("http://127.0.0.1:{}", port);
        let configured = MediaServerNotifier {
            plex_url: Some(base.clone()),
            plex_token: Some("tok".to_string()),
            jellyfin_url: Some(base.clone()),
            jellyfin_api_key: Some("k1".to_string()),
            emby_url: Some(base),
            emby_api_key: Some("k2".to_string()),
        };
        assert!(
            configured
                .send(&NotificationEvent::RipSuccess {
                    title: "Movie",
                    output_file: "out.mp4",
                    duration_secs: 10.0,
                })
                .is_ok()
        );
        let _ = handle.join();
    }
}
