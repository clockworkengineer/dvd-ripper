# Notifications, Webhooks & Smart Home (MQTT / Home Assistant)

`dvd-ripper` unifies outbound rip telemetry across HTTP JSON webhooks (**Discord**, **Slack**, **Ntfy**, **Telegram**, **Gotify**, generic endpoints), zero-dependency **MQTT 3.1.1** with **Home Assistant Auto-Discovery**, and **Plex / Jellyfin / Emby** library refresh triggers under a single domain `Notifier` port.

---

## 1. Notification Architecture & Domain Events

All notification adapters implement `Notifier` ([`src/domain/ports/notification.rs`](../src/domain/ports/notification.rs)) and fan out through `CompositeNotifier` ([`src/infrastructure/notifications/composite.rs`](../src/infrastructure/notifications/composite.rs)):

```mermaid
flowchart LR
    UC["Use Cases & Daemon"] --> Comp["CompositeNotifier\n(fault-isolated fan-out)"]
    Comp --> WH["WebhookNotifier\n(Discord Rich Embed / Generic JSON)"]
    Comp --> MQTT["MqttNotifier\n(MQTT 3.1.1 TCP + HA Discovery)"]
    Comp --> MS["MediaServerNotifier\n(Plex / Jellyfin / Emby)"]
```

- **Fault isolation**: If any registered notifier returns an error, `CompositeNotifier::send` prints `[CompositeNotifier Warning] Failed to dispatch notification: ...` to stderr and continues notifying all remaining channels.
- **CLI / Daemon wiring (`AppContainer::build_from_args` in [`src/lib.rs`](../src/lib.rs))**:
  - When `--webhook-url` (`webhook_url` in TOML) is non-empty, registers `WebhookNotifier::new(url, args.webhook_secret.clone())`.
  - When `--mqtt-broker` (`mqtt_broker` in TOML) is non-empty, registers `MqttNotifier::new(broker, "dvd-ripper")`.
  - Media server library scans are triggered via `MediaServerScanPostProcessor` in the post-processing pipeline (or programmatically via `MediaServerNotifier`).

### Canonical `NotificationEvent` Variants

| Event Variant | Fields | Webhook `status` | MQTT `status` (`progress`) |
| :--- | :--- | :--- | :--- |
| `RipStarted` | `title`, `drive` | `"Started"` | `"ripping"` (`0.0`) |
| `RipProgress` | `title`, `percent` | `"Progress"` | `"ripping"` (`percent`) |
| `RipSuccess` | `title`, `output_file`, `duration_secs` | `"Success"` | `"completed"` (`100.0`) |
| `RipFailed` | `title`, `error_message` | `"Failed"` | `"failed"` (`0.0`) |
| `RipCancelled` | `title` | `"Cancelled"` | `"idle"` (`0.0`) |
| `DiscDetected` | `label`, `drive` | `"Detected"` | `"Detected - Search Required"` (`0.0`) |

---

## 2. HTTP Webhooks (Discord, Slack, Ntfy, Telegram, Gotify)

Implemented in [`src/infrastructure/notifications/webhook.rs`](../src/infrastructure/notifications/webhook.rs) and [`src/infrastructure/notifications/rich_webhooks.rs`](../src/infrastructure/notifications/rich_webhooks.rs).

### Authentication & URL Validation

- Every outbound URL is validated with `validate_safe_http_url` / `validate_resolved_http_url` (`SsrfPolicy::AllowPrivateLan`), requiring `http://` or `https://` scheme, blocking CRLF/backslash injection, cloud metadata endpoints, and DNS rebinding while allowing homelab LAN targets.
- `Content-Type: application/json` is always sent.
- When `--webhook-secret <TOKEN>` is set (stored in a zeroizing `SecretString`), every POST request is signed using pure-Rust RFC 2104 **HMAC-SHA256** ([`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs)) rather than transmitting the shared secret in plaintext:
  ```http
  X-Hub-Signature-256: sha256=<64-char-lowercase-hex-hmac>
  ```
- **MQTT Security Hardening** ([`src/infrastructure/notifications/mqtt.rs`](../src/infrastructure/notifications/mqtt.rs)): Validates broker addresses (including IPv6 brackets and cloud-metadata IP rejection), strips MQTT topic wildcards (`+`, `#`) from prefixes, and enforces payload size caps.

### Generic JSON Payload (`build_webhook_payload`)

Sent to Slack, Ntfy, Gotify, and custom webhook endpoints (designed so multiple receivers find their preferred field — `content`, `text`, `message`, `title`):

```json
{
  "appliance": "dvd-ripper",
  "status": "Success",
  "disc": "The Matrix",
  "message": "Successfully ripped to '/output/Films/The Matrix (1999)/The Matrix (1999).mkv' (142.3s)",
  "content": "📀 DVD Ripper [The Matrix] - Success: Successfully ripped to '/output/Films/The Matrix (1999)/The Matrix (1999).mkv' (142.3s)",
  "text": "📀 DVD Ripper [The Matrix] - Success: Successfully ripped to '/output/Films/The Matrix (1999)/The Matrix (1999).mkv' (142.3s)",
  "title": "DVD Ripper Alert",
  "timestamp": "2026-12-03 21:50:12"
}
```

### Automatic Discord Rich Embeds (`build_discord_rich_embed`)

When `--webhook-url` contains `discord.com/api/webhooks/` or `discordapp.com/api/webhooks/` (case-insensitive), `send_webhook_notification` automatically switches from the generic JSON format to a Discord rich embed card:

| Status | Embed Color (Hex / Dec) | Status Icon |
| :--- | :--- | :-: |
| `success`, `completed` | `0x2ecc71` (`3066993`) | `✅` |
| `started`, `running` | `0x3498db` (`3447003`) | `⏳` |
| `failed`, `error` | `0xe74c3c` (`15158332`) | `❌` |
| `cancelled` | `0x95a5a6` (`9807270`) | `🛑` |
| *(other / detected)* | `0x9b59b6` (`10181046`) | `📀` |

```json
{
  "username": "DVD Ripper",
  "avatar_url": "https://raw.githubusercontent.com/clockworkengineer/dvd-ripper/master/assets/icon.png",
  "embeds": [
    {
      "title": "📀 The Matrix (1999)",
      "description": "Transcoded with HEVC 10-bit",
      "color": 3066993,
      "fields": [
        { "name": "Status", "value": "✅ Success", "inline": true },
        { "name": "Duration", "value": "2h 16m", "inline": true },
        { "name": "File Size", "value": "4.5 GB", "inline": true },
        { "name": "Codec", "value": "hevc", "inline": true }
      ],
      "thumbnail": { "url": "https://example.com/poster.jpg" },
      "footer": { "text": "DVD Ripper Homelab Appliance" },
      "timestamp": "2026-12-03 21:50:12"
    }
  ]
}
```

> `send_webhook_notification` populates `title`, `status`, and `message`; library callers can invoke `build_discord_rich_embed` directly with optional `poster_url`, `duration_str`, `file_size_str`, and `codec` fields.

### Telegram HTML Builder (`build_telegram_html_payload`)

For Rust library consumers integrating with Telegram Bot API `sendMessage`, [`rich_webhooks.rs`](../src/infrastructure/notifications/rich_webhooks.rs) exports `build_telegram_html_payload(chat_id, title, status, message, duration_str)`:

```json
{
  "chat_id": "123456789",
  "parse_mode": "HTML",
  "text": "<b>⏳ DVD Ripper</b>\n<b>Title:</b> <code>Pulp Fiction</code>\n<b>Status:</b> Started\n<b>Message:</b> Beginning rip from drive D:\n<b>Duration:</b> 2h 34m",
  "disable_web_page_preview": false
}
```

### CLI & TOML Examples

```bash
# Discord webhook (automatically uses rich embed card)
dvd-ripper --cli /dev/sr0 --mkv \
  --webhook-url "https://discord.com/api/webhooks/123456/abcdef"

# Authenticated custom / Ntfy / Gotify webhook
dvd-ripper --cli /dev/sr0 --daemon --auto-rip \
  --webhook-url "https://ntfy.homelab.local/dvd-ripper" \
  --webhook-secret "my-shared-bearer-token"
```

```toml
# dvd-ripper.toml
webhook_url = "https://discord.com/api/webhooks/123456/abcdef"
```

> Note: `--webhook-secret` is currently passed via CLI (`Args.webhook_secret`); `AppConfig` stores `webhook_url` and `mqtt_broker`.

---

## 3. MQTT 3.1.1 & Home Assistant Auto-Discovery

Implemented with zero external MQTT crate dependencies in [`src/infrastructure/notifications/mqtt.rs`](../src/infrastructure/notifications/mqtt.rs) using raw TCP sockets (`TcpStream::connect_timeout` with a `3s` timeout) and binary MQTT 3.1.1 framing (`CONNECT` packet `0x10`, protocol level `0x04`, clean session `0x02`, keep-alive `60s`, client ID `"dvd-ripper-appliance"`, and QoS-0 `PUBLISH` packet `0x30`).

### Broker Address Format

Pass `--mqtt-broker` (or TOML `mqtt_broker`) as **`<IP>:<PORT>`** or **`<IP>`** (default port `1883` via `sanitize_network_address`). Do **not** include an `mqtt://` URI scheme, because the broker address is parsed directly into a TCP `SocketAddr`:

```bash
# Correct
dvd-ripper /dev/sr0 --daemon --mqtt-broker 192.168.1.50:1883

# Also valid (port defaults to 1883)
dvd-ripper /dev/sr0 --daemon --mqtt-broker 192.168.1.50
```

### Published Topics & JSON Payloads

When constructed by `AppContainer::build_from_args`, `MqttNotifier` uses the topic prefix **`dvd-ripper`**, publishing to two telemetry topics (note: calling the standalone `publish_mqtt_status` helper directly defaults to `"dvd_ripper"`):

#### 1. `dvd-ripper/state`

```json
{
  "appliance": "dvd-ripper",
  "status": "ripping",
  "disc": "The Matrix",
  "progress": 42.5,
  "timestamp": "2026-12-03 21:50:12"
}
```

#### 2. `dvd-ripper/progress`

```json
{
  "progress": 42.5
}
```

Progress values are rounded to one decimal place (`(progress * 10.0).round() / 10.0`).

### Home Assistant Auto-Discovery Sensors (2 Entities)

On each telemetry publish, `publish_ha_discovery` emits two Home Assistant MQTT Discovery configuration topics so sensors register automatically without manual YAML:

| Discovery Topic | Sensor Name | `unique_id` | `state_topic` | Value Template | Unit |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `homeassistant/sensor/dvd_ripper_status/config` | `DVD Ripper Status` | `dvd_ripper_status` | `dvd-ripper/state` | `{{ value_json.status }}` | *(none)* |
| `homeassistant/sensor/dvd_ripper_progress/config` | `DVD Ripper Progress` | `dvd_ripper_progress` | `dvd-ripper/progress` | `{{ value_json.progress }}` | `%` |

### Example Home Assistant Automation

```yaml
alias: Notify when DVD Ripper completes
trigger:
  - platform: state
    entity_id: sensor.dvd_ripper_status
    to: "completed"
action:
  - service: notify.mobile_app_phone
    data:
      title: "DVD Rip Finished"
      message: "Disc rip completed — ready to swap the next disc."
```

---

## 4. Media Server Library Triggers (Plex, Jellyfin & Emby)

Implemented in [`src/infrastructure/notifications/media_servers.rs`](../src/infrastructure/notifications/media_servers.rs) (`MediaServerNotifier` and `trigger_media_servers`):

- Uses HTTP **`POST`** with **3 retry attempts** (`300 ms`, `600 ms`, `900 ms` linear backoff).
- Validates URLs via `validate_safe_http_url` before sending.
- `MediaServerNotifier::send` triggers only on `NotificationEvent::RipSuccess`.

| Server | Exact Refresh URL (`format_media_server_refresh_url`) | CLI Flags | TOML Keys |
| :--- | :--- | :--- | :--- |
| **Plex** | `POST <base>/library/sections/all/refresh?X-Plex-Token=<token>` | `--plex-url`, `--plex-token` | `plex_url`, `plex_token` |
| **Jellyfin** | `POST <base>/Items/Root/Refresh?api_key=<key>` | `--jellyfin-url`, `--jellyfin-key` | `jellyfin_url`, `jellyfin_key` |
| **Emby** | `POST <base>/Library/Refresh?api_key=<key>` | `--emby-url`, `--emby-key` | `emby_url`, `emby_key` |

---

## Related Documentation

- [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md)
- [Media Server Integration](MEDIA_SERVER_INTEGRATION.md)
- [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md)
- [Telemetry & Event Streams](TELEMETRY_AND_EVENT_STREAMS.md)
- [Documentation Index](README.md)
