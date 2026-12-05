//! Binary MQTT 3.1.1 Home Assistant telemetry publisher and [`Notifier`] adapter.

use crate::domain::ports::notification::{NotificationEvent, Notifier};
use anyhow::{Result, anyhow};
use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

/// Maximum MQTT 3.1.1 Remaining Length value (`268_435_455` bytes, 4-byte varint).
const MAX_MQTT_REMAINING_LENGTH: usize = 268_435_455;
/// Maximum MQTT publish payload size emitted by this client (64 KiB).
const MAX_MQTT_PAYLOAD_BYTES: usize = 64 * 1024;

/// Validates and normalizes network host and port addresses, supporting bracketed IPv6 literals.
pub fn sanitize_network_address(host: &str, default_port: u16) -> String {
    let trimmed = host
        .trim()
        .strip_prefix("mqtt://")
        .or_else(|| host.trim().strip_prefix("tcp://"))
        .unwrap_or(host.trim());
    let clean_all: String = trimmed
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();

    if let Some(after_open) = clean_all.strip_prefix('[')
        && let Some(close) = after_open.find(']')
    {
        let ipv6_host = &after_open[..close];
        let rem = &after_open[close + 1..];
        if let Some(p) = rem.strip_prefix(':')
            && let Ok(port) = p.parse::<u16>()
            && port >= 1
        {
            return format!("[{}]:{}", ipv6_host, port);
        }
        return format!("[{}]:{}", ipv6_host, default_port);
    }

    if let Some((h, p)) = clean_all.rsplit_once(':')
        && !h.contains(':')
    {
        if let Ok(port) = p.parse::<u16>()
            && port >= 1
        {
            return format!("{}:{}", h, port);
        }
        return format!("{}:{}", h, default_port);
    }
    format!("{}:{}", clean_all, default_port)
}

fn format_broker_address(broker: &str) -> String {
    sanitize_network_address(broker, 1883)
}

/// Normalizes an MQTT topic prefix string by trimming slashes and stripping wildcards/control chars.
pub fn normalize_mqtt_prefix(prefix: &str) -> String {
    prefix
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '+' | '#'))
        .collect::<String>()
        .trim_matches('/')
        .to_string()
}

/// Formats a clean MQTT publish topic string (e.g. `"dvd-ripper/state"`), disallowing wildcards.
pub fn format_mqtt_topic(prefix: &str, subtopic: &str) -> String {
    let clean_prefix = normalize_mqtt_prefix(prefix);
    let clean_sub = normalize_mqtt_prefix(subtopic);
    if clean_prefix.is_empty() {
        clean_sub
    } else if clean_sub.is_empty() {
        clean_prefix
    } else {
        format!("{}/{}", clean_prefix, clean_sub)
    }
}

/// Encodes a string into an MQTT 3.1.1 length-prefixed UTF-8 byte array (clamped to `u16::MAX` bytes).
pub fn encode_mqtt_string(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let clamped_len = bytes.len().min(u16::MAX as usize);
    let len = clamped_len as u16;
    let mut buf = Vec::with_capacity(2 + clamped_len);
    buf.push((len >> 8) as u8);
    buf.push((len & 0xFF) as u8);
    buf.extend_from_slice(&bytes[..clamped_len]);
    buf
}

/// Encodes MQTT variable remaining length bytes (clamped to the MQTT 3.1.1 4-byte maximum).
pub fn encode_mqtt_remaining_length(len: usize) -> Vec<u8> {
    let mut rem = len.min(MAX_MQTT_REMAINING_LENGTH);
    let mut buf = Vec::with_capacity(4);
    loop {
        let mut byte = (rem % 128) as u8;
        rem /= 128;
        if rem > 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if rem == 0 {
            break;
        }
    }
    buf
}

/// Builds a binary MQTT 3.1.1 CONNECT control frame.
pub fn build_mqtt_connect_packet(client_id: &str) -> Vec<u8> {
    let mut var_header_payload = Vec::new();
    var_header_payload.extend_from_slice(&encode_mqtt_string("MQTT"));
    var_header_payload.push(0x04); // v3.1.1
    var_header_payload.push(0x02); // Clean Session
    var_header_payload.extend_from_slice(&[0x00, 0x3C]); // Keep Alive 60s
    var_header_payload.extend_from_slice(&encode_mqtt_string(client_id));

    let mut frame = Vec::new();
    frame.push(0x10);
    frame.extend_from_slice(&encode_mqtt_remaining_length(var_header_payload.len()));
    frame.extend_from_slice(&var_header_payload);
    frame
}

/// Builds a binary MQTT 3.1.1 PUBLISH control frame (QoS 0), sanitizing topic wildcards and capping payload size.
pub fn build_mqtt_publish_packet(topic: &str, payload: &str) -> Vec<u8> {
    let safe_topic: String = topic
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '+' | '#'))
        .collect();
    let payload_bytes = payload.as_bytes();
    let capped_payload = &payload_bytes[..payload_bytes.len().min(MAX_MQTT_PAYLOAD_BYTES)];

    let mut var_header_payload = Vec::with_capacity(2 + safe_topic.len() + capped_payload.len());
    var_header_payload.extend_from_slice(&encode_mqtt_string(&safe_topic));
    var_header_payload.extend_from_slice(capped_payload);

    let mut frame = Vec::with_capacity(5 + var_header_payload.len());
    frame.push(0x30);
    frame.extend_from_slice(&encode_mqtt_remaining_length(var_header_payload.len()));
    frame.extend_from_slice(&var_header_payload);
    frame
}

/// Sends Home Assistant MQTT Auto-Discovery configuration payloads using the given topic prefix.
pub fn publish_ha_discovery(socket: &mut TcpStream, topic_prefix: &str) -> Result<()> {
    let state_topic = format_mqtt_topic(topic_prefix, "state");
    let progress_topic = format_mqtt_topic(topic_prefix, "progress");

    let status_config = serde_json::json!({
        "name": "DVD Ripper Status",
        "unique_id": "dvd_ripper_status",
        "state_topic": state_topic,
        "value_template": "{{ value_json.status }}"
    })
    .to_string();
    let progress_config = serde_json::json!({
        "name": "DVD Ripper Progress",
        "unique_id": "dvd_ripper_progress",
        "state_topic": progress_topic,
        "unit_of_measurement": "%",
        "value_template": "{{ value_json.progress }}"
    })
    .to_string();

    socket.write_all(&build_mqtt_publish_packet(
        "homeassistant/sensor/dvd_ripper_status/config",
        &status_config,
    ))?;
    socket.write_all(&build_mqtt_publish_packet(
        "homeassistant/sensor/dvd_ripper_progress/config",
        &progress_config,
    ))?;
    Ok(())
}

/// Formats and publishes binary MQTT status telemetry and Home Assistant discovery payloads.
///
/// Resolves both IP literals and DNS hostnames via `ToSocketAddrs`, enforces connect & write
/// timeouts, sends a clean MQTT 3.1.1 `DISCONNECT` packet, and propagates connection/write errors.
pub fn publish_mqtt_status_with_prefix(
    broker: &str,
    topic_prefix: &str,
    disc_name: &str,
    status: &str,
    progress: f64,
) -> Result<()> {
    use std::net::ToSocketAddrs;

    let effective_prefix = if normalize_mqtt_prefix(topic_prefix).is_empty() {
        "dvd_ripper"
    } else {
        topic_prefix
    };
    let host_port = format_broker_address(broker);
    let mut addrs = host_port.to_socket_addrs().map_err(|e| {
        anyhow!(
            "Failed to resolve MQTT broker address '{}': {}",
            host_port,
            e
        )
    })?;
    let addr = addrs.next().ok_or_else(|| {
        anyhow!(
            "No socket addresses resolved for MQTT broker '{}'",
            host_port
        )
    })?;
    if crate::infrastructure::system::http::is_always_blocked_ip(addr.ip()) {
        return Err(anyhow!(
            "MQTT broker '{}' resolved to a blocked link-local or metadata IP ({})",
            host_port,
            addr.ip()
        ));
    }

    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| anyhow!("Failed to connect to MQTT broker '{}': {}", host_port, e))?;
    let _ = socket.set_write_timeout(Some(Duration::from_secs(3)));

    let rounded_progress = (progress * 10.0).round() / 10.0;
    let state_payload = serde_json::json!({
        "appliance": "dvd-ripper",
        "status": status,
        "disc": disc_name,
        "progress": rounded_progress,
        "timestamp": crate::domain::naming::now_timestamp_str()
    })
    .to_string();
    let progress_payload = serde_json::json!({ "progress": rounded_progress }).to_string();

    socket.write_all(&build_mqtt_connect_packet("dvd-ripper-appliance"))?;
    publish_ha_discovery(&mut socket, effective_prefix)?;
    socket.write_all(&build_mqtt_publish_packet(
        &format_mqtt_topic(effective_prefix, "state"),
        &state_payload,
    ))?;
    socket.write_all(&build_mqtt_publish_packet(
        &format_mqtt_topic(effective_prefix, "progress"),
        &progress_payload,
    ))?;
    // MQTT 3.1.1 DISCONNECT packet (0xE0, remaining length 0)
    let _ = socket.write_all(&[0xE0, 0x00]);
    Ok(())
}

/// Publishes MQTT status using the default `"dvd_ripper"` topic prefix.
pub fn publish_mqtt_status(
    broker: &str,
    disc_name: &str,
    status: &str,
    progress: f64,
) -> Result<()> {
    publish_mqtt_status_with_prefix(broker, "dvd_ripper", disc_name, status, progress)
}

/// Dispatches notifications over MQTT 3.1.1 byte packets.
#[derive(Debug, Clone)]
pub struct MqttNotifier {
    /// MQTT broker address (`host:port` or `mqtt://host:port`).
    pub broker: String,
    /// Leading topic prefix prepended to published status topics.
    pub topic_prefix: String,
}

impl MqttNotifier {
    /// Creates a new `MqttNotifier` targeting the given broker and topic prefix.
    pub fn new(broker: impl Into<String>, topic_prefix: impl Into<String>) -> Self {
        Self {
            broker: broker.into(),
            topic_prefix: topic_prefix.into(),
        }
    }
}

impl Notifier for MqttNotifier {
    fn send(&self, event: &NotificationEvent) -> Result<()> {
        let (title, status, progress) = match event {
            NotificationEvent::RipStarted { title, .. } => (*title, "ripping", 0.0),
            NotificationEvent::RipProgress { title, percent } => (*title, "ripping", *percent),
            NotificationEvent::RipSuccess { title, .. } => (*title, "completed", 100.0),
            NotificationEvent::RipFailed { title, .. } => (*title, "failed", 0.0),
            NotificationEvent::RipCancelled { title } => (*title, "idle", 0.0),
            NotificationEvent::DiscDetected { label, .. } => {
                (*label, "Detected - Search Required", 0.0)
            }
        };

        publish_mqtt_status_with_prefix(&self.broker, &self.topic_prefix, title, status, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn test_mqtt_encoding_and_address_helpers() {
        assert_eq!(format_broker_address("192.168.1.50"), "192.168.1.50:1883");
        assert_eq!(
            format_broker_address("192.168.1.50:18833"),
            "192.168.1.50:18833"
        );
        assert_eq!(
            sanitize_network_address("192.168.1.1:999999", 8080),
            "192.168.1.1:8080"
        );
        assert_eq!(
            format_mqtt_topic("/dvd-ripper/", "/status/"),
            "dvd-ripper/status"
        );
        assert_eq!(
            encode_mqtt_string("MQTT"),
            vec![0x00, 0x04, b'M', b'Q', b'T', b'T']
        );
        assert_eq!(build_mqtt_connect_packet("test-client")[0], 0x10);
        assert_eq!(
            build_mqtt_publish_packet("dvd_ripper/state", "{\"status\":\"Idle\"}")[0],
            0x30
        );
    }

    #[test]
    fn test_mqtt_notifier_send_all_events_and_honors_prefix() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let broker = format!("127.0.0.1:{}", port);

        let handle = thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..5 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 2048];
                    if let Ok(n) = stream.read(&mut buf) {
                        captured.extend_from_slice(&buf[..n]);
                    }
                }
            }
            captured
        });

        let notifier = MqttNotifier::new(&broker, "test/dvd");
        assert_eq!(notifier.broker, broker);
        assert_eq!(notifier.topic_prefix, "test/dvd");

        let events = [
            NotificationEvent::RipStarted {
                title: "Movie 1",
                drive: "D:\\",
            },
            NotificationEvent::RipProgress {
                title: "Movie 1",
                percent: 45.0,
            },
            NotificationEvent::RipSuccess {
                title: "Movie 1",
                output_file: "out.mp4",
                duration_secs: 100.0,
            },
            NotificationEvent::RipFailed {
                title: "Movie 1",
                error_message: "Error",
            },
            NotificationEvent::RipCancelled { title: "Movie 1" },
        ];

        for ev in &events {
            let _ = notifier.send(ev);
        }

        let captured = handle.join().unwrap();
        let captured_str = String::from_utf8_lossy(&captured);
        assert!(captured_str.contains("test/dvd/state"));
        let cloned = notifier.clone();
        assert_eq!(format!("{:?}", notifier), format!("{:?}", cloned));
    }

    #[test]
    fn test_mqtt_ipv6_varint_wildcards_and_ssrf_link_local_block() {
        // IPv6 literals, scheme prefixes, and port clamping
        assert_eq!(
            sanitize_network_address("mqtt://[::1]:1884", 1883),
            "[::1]:1884"
        );
        assert_eq!(sanitize_network_address("tcp://[::1]", 1883), "[::1]:1883");
        assert_eq!(sanitize_network_address("[::1]:0", 1883), "[::1]:1883");
        assert_eq!(
            sanitize_network_address("broker.local:0", 1883),
            "broker.local:1883"
        );

        // Topic wildcard and empty-segment handling
        assert_eq!(format_mqtt_topic("", "state"), "state");
        assert_eq!(format_mqtt_topic("dvd_ripper", ""), "dvd_ripper");
        assert_eq!(
            format_mqtt_topic("home/+/dvd/#", "state\n#"),
            "home//dvd/state"
        );

        // Multi-byte MQTT 3.1.1 remaining length encoding (0, 127, 128, 16384, clamp)
        assert_eq!(encode_mqtt_remaining_length(0), vec![0x00]);
        assert_eq!(encode_mqtt_remaining_length(127), vec![0x7F]);
        assert_eq!(encode_mqtt_remaining_length(128), vec![0x80, 0x01]);
        assert_eq!(encode_mqtt_remaining_length(16_384), vec![0x80, 0x80, 0x01]);
        assert_eq!(
            encode_mqtt_remaining_length(usize::MAX),
            vec![0xFF, 0xFF, 0xFF, 0x7F]
        );

        // Cloud metadata / link-local IP is blocked by SSRF guard before TCP connect
        let blocked = publish_mqtt_status("169.254.169.254:1883", "DISC", "idle", 0.0).unwrap_err();
        assert!(
            blocked
                .to_string()
                .contains("blocked link-local or metadata IP")
        );

        // Publish DiscDetected event with blank prefix defaults to "dvd_ripper"
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut captured = Vec::new();
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                if let Ok(n) = stream.read(&mut buf) {
                    captured.extend_from_slice(&buf[..n]);
                }
            }
            captured
        });
        let notifier = MqttNotifier::new(format!("127.0.0.1:{}", port), "///");
        notifier
            .send(&NotificationEvent::DiscDetected {
                label: "ALIENS",
                drive: "D:\\",
            })
            .unwrap();
        let captured = String::from_utf8_lossy(&server.join().unwrap()).into_owned();
        assert!(captured.contains("dvd_ripper/state"));
        assert!(captured.contains("Detected - Search Required"));
    }
}
