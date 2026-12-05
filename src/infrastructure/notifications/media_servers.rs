//! Plex, Jellyfin, and Emby library refresh URL builders and [`Notifier`] adapter.

use crate::domain::ports::notification::{NotificationEvent, Notifier};
#[cfg(feature = "http")]
use crate::infrastructure::system::http::{
    SsrfPolicy, shared_no_redirect_http_client, validate_resolved_http_url,
};
use crate::infrastructure::system::http::{redact_url_for_log, validate_safe_http_url};
use anyhow::{Result, anyhow};
use std::fmt;

/// Builds a media server library refresh URL for Plex, Jellyfin, or Emby.
///
/// Note: Runtime dispatch sends authentication tokens via HTTP headers (`X-Plex-Token`,
/// `X-Emby-Token`) instead of URL query strings to prevent credential leakage in access logs.
pub fn format_media_server_refresh_url(server_type: &str, base_url: &str, key: &str) -> String {
    let base = base_url.trim_end_matches('/');
    match server_type.to_ascii_lowercase().as_str() {
        "plex" => format!("{}/library/sections/all/refresh?X-Plex-Token={}", base, key),
        "jellyfin" => format!("{}/Items/Root/Refresh?api_key={}", base, key),
        _ => format!("{}/Library/Refresh?api_key={}", base, key),
    }
}

fn format_media_server_endpoint(server_type: &str, base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    match server_type.to_ascii_lowercase().as_str() {
        "plex" => format!("{}/library/sections/all/refresh", base),
        "jellyfin" => format!("{}/Items/Root/Refresh", base),
        _ => format!("{}/Library/Refresh", base),
    }
}

fn send_media_server_refresh_post(
    server_name: &str,
    base_url: &str,
    endpoint: &str,
    auth_header: (&str, &str),
) -> Result<()> {
    validate_safe_http_url(base_url)?;
    let safe_endpoint = validate_safe_http_url(endpoint)?;
    #[cfg(not(feature = "http"))]
    {
        let _ = (safe_endpoint, auth_header);
        Err(anyhow!(
            "Media server HTTP refresh for {} requires the `http` Cargo feature (target: {})",
            server_name,
            redact_url_for_log(base_url)
        ))
    }
    #[cfg(feature = "http")]
    {
        validate_resolved_http_url(safe_endpoint, SsrfPolicy::AllowPrivateLan)?;
        let client = shared_no_redirect_http_client();
        let mut last_err = String::new();
        for attempt in 1..=3 {
            match client
                .post(safe_endpoint)
                .header(auth_header.0, auth_header.1.trim())
                .send()
            {
                Ok(resp) if resp.status().is_success() => return Ok(()),
                Ok(resp) => {
                    last_err = format!("HTTP {}", resp.status());
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(300 * attempt));
            }
        }

        Err(anyhow!(
            "Failed to trigger {} library refresh at {} after 3 attempts ({})",
            server_name,
            redact_url_for_log(base_url),
            last_err
        ))
    }
}

/// Triggers a Plex library refresh scan (authenticating via `X-Plex-Token` header).
pub fn trigger_plex_library_scan(url: &str, token: &str) -> Result<()> {
    let endpoint = format_media_server_endpoint("plex", url);
    send_media_server_refresh_post("Plex", url, &endpoint, ("X-Plex-Token", token))
}

/// Triggers a Jellyfin library refresh scan (authenticating via `X-Emby-Token` header).
pub fn trigger_jellyfin_library_scan(url: &str, api_key: &str) -> Result<()> {
    let endpoint = format_media_server_endpoint("jellyfin", url);
    send_media_server_refresh_post("Jellyfin", url, &endpoint, ("X-Emby-Token", api_key))
}

/// Triggers an Emby library refresh scan (authenticating via `X-Emby-Token` header).
pub fn trigger_emby_library_scan(url: &str, api_key: &str) -> Result<()> {
    let endpoint = format_media_server_endpoint("emby", url);
    send_media_server_refresh_post("Emby", url, &endpoint, ("X-Emby-Token", api_key))
}

/// Triggers library refresh scans for any configured Plex, Jellyfin, and Emby instances.
pub fn trigger_media_servers(
    plex: Option<(&str, &str)>,
    jellyfin: Option<(&str, &str)>,
    emby: Option<(&str, &str)>,
) -> Result<()> {
    let mut errors = Vec::new();
    if let Some((url, token)) = plex
        && let Err(e) = trigger_plex_library_scan(url, token)
    {
        errors.push(e.to_string());
    }
    if let Some((url, key)) = jellyfin
        && let Err(e) = trigger_jellyfin_library_scan(url, key)
    {
        errors.push(e.to_string());
    }
    if let Some((url, key)) = emby
        && let Err(e) = trigger_emby_library_scan(url, key)
    {
        errors.push(e.to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(anyhow!(errors.join("; ")))
    }
}

/// Triggers library refresh scans for Plex, Jellyfin, and Emby upon rip success.
#[derive(Clone, Default)]
pub struct MediaServerNotifier {
    /// Base URL of the Plex Media Server instance, if enabled.
    pub plex_url: Option<String>,
    /// Authentication token (`X-Plex-Token`) for the Plex Media Server.
    pub plex_token: Option<String>,
    /// Base URL of the Jellyfin server instance, if enabled.
    pub jellyfin_url: Option<String>,
    /// API key for authenticating Jellyfin library scan requests.
    pub jellyfin_api_key: Option<String>,
    /// Base URL of the Emby server instance, if enabled.
    pub emby_url: Option<String>,
    /// API key for authenticating Emby library scan requests.
    pub emby_api_key: Option<String>,
}

impl fmt::Debug for MediaServerNotifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaServerNotifier")
            .field("plex_url", &self.plex_url)
            .field(
                "plex_token",
                &self.plex_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("jellyfin_url", &self.jellyfin_url)
            .field(
                "jellyfin_api_key",
                &self.jellyfin_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("emby_url", &self.emby_url)
            .field(
                "emby_api_key",
                &self.emby_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl MediaServerNotifier {
    /// Creates an empty `MediaServerNotifier` with no servers configured.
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
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "http")]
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
                    use std::io::{Read, Write};
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf);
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

    #[test]
    fn test_media_server_debug_redaction_and_error_aggregation() {
        let configured = MediaServerNotifier {
            plex_url: Some("http://plex.local:32400".to_string()),
            plex_token: Some("SUPER_SECRET_PLEX_TOK".to_string()),
            jellyfin_url: Some("http://jf.local:8096".to_string()),
            jellyfin_api_key: Some("SUPER_SECRET_JF_KEY".to_string()),
            emby_url: Some("http://emby.local:8096".to_string()),
            emby_api_key: Some("SUPER_SECRET_EMBY_KEY".to_string()),
        };
        let dbg = format!("{:?}", configured);
        assert!(!dbg.contains("SUPER_SECRET_PLEX_TOK"));
        assert!(!dbg.contains("SUPER_SECRET_JF_KEY"));
        assert!(!dbg.contains("SUPER_SECRET_EMBY_KEY"));
        assert!(dbg.contains("[REDACTED]"));

        // Invalid URLs fail fast without network retries and aggregate errors across all servers
        let err = trigger_media_servers(
            Some(("ftp://bad.plex", "tok")),
            Some(("javascript:alert(1)", "k1")),
            Some(("not-a-url", "k2")),
        )
        .unwrap_err();
        assert_eq!(err.to_string().matches(';').count(), 2);

        // No configured servers succeeds cleanly
        assert!(trigger_media_servers(None, None, None).is_ok());
    }
}
