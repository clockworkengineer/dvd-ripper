# Security Hardening & Threat Model — `dvd-ripper`

> **Applies to**: `dvd-ripper` `v0.5.0+` (Rust Edition 2024, MSRV `1.88`)  
> **Companion Guide**: [Security & Path Traversal Prevention](SECURITY_AND_PATH_TRAVERSAL.md)

`dvd-ripper` processes untrusted inputs from physical optical media (ISO-9660/UDF volume labels, IFO tables, damaged sectors), remote metadata APIs (TMDB, OMDb, IMDb, TVMaze), user-supplied configuration/CLI arguments, and HTTP/SSE requests on the embedded appliance server. This document summarizes the defense-in-depth controls implemented across the codebase.

---

## 1. Outbound Network, SSRF & DNS Rebinding Protection

Implemented in [`src/infrastructure/system/http.rs`](../src/infrastructure/system/http.rs):

- **Two-Policy Authority Validator (`SsrfPolicy`)**:
  - `SsrfPolicy::PublicInternetOnly` — used for public metadata APIs; rejects loopback (`127.0.0.0/8`, `::1`), RFC 1918 private LAN ranges, link-local (`169.254.0.0/16`, `fe80::/10`), and unique-local IPv6 (`fc00::/7`).
  - `SsrfPolicy::AllowPrivateLan` — used for self-hosted webhooks, MQTT brokers, and Plex/Jellyfin/Emby servers on a homelab LAN while still blocking cloud metadata endpoints and injection vectors.
- **Parser-Mismatch & Bypass Defenses (`validate_safe_http_url`)**:
  - Enforces `http://` or `https://` schemes only and rejects CRLF (`\r`, `\n`), NUL, and control characters.
  - Rejects WHATWG backslash authority bypasses (`http://allowed\@evil.com`), IPv6 zone-IDs (`%eth0`), trailing-dot cloud metadata hostnames (`metadata.google.internal.`, `169.254.169.254`, AWS IPv6 `fd00:ec2::254`, Alibaba `100.100.100.200`), and non-standard IPv4 encodings (integer, hex, octal, short-form).
- **DNS Rebinding Mitigation (`validate_resolved_http_url`)**:
  - Resolves hostnames prior to connecting and validates every resolved IP address against the active `SsrfPolicy`.
- **Hardened HTTP Client**:
  - Enforces TLS 1.2+ minimum, disables automatic HTTP redirects (`redirect::Policy::none()`), enforces request timeouts, and caps response body reads to prevent memory exhaustion.

---

## 2. Cryptographic Webhook Signing & Secret Hygiene

- **RFC 2104 HMAC-SHA256 Signatures** ([`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs), [`src/infrastructure/notifications/webhook.rs`](../src/infrastructure/notifications/webhook.rs)):
  - When `--webhook-secret` / `webhook_secret` is configured, outbound webhook POSTs include `X-Hub-Signature-256: sha256=<hex>` computed with pure-Rust FIPS 180-4 SHA-256 / RFC 2104 HMAC instead of transmitting the shared secret in plaintext.
- **In-Memory Secret Zeroization** ([`src/domain/value_objects/secret.rs`](../src/domain/value_objects/secret.rs)):
  - Sensitive credentials (`api_key`, `webhook_secret`, `plex_token`, `jellyfin_api_key`, `emby_api_key`, `tmdb_api_key`, `omdb_api_key`) are wrapped in `SecretString`, which redacts output in `Debug`/`Display` (`"[REDACTED]"`) and performs pure-`std` volatile `Drop` zeroization of the backing buffer on deallocation.
- **Constant-Time Token Comparison** ([`src/api/mod.rs`](../src/api/mod.rs)):
  - API keys are compared with `constant_time_eq`, mitigating timing side-channels.
- **Header-Based Media Server Auth**:
  - Plex (`X-Plex-Token`) and Jellyfin/Emby (`X-Emby-Token`) credentials are passed in HTTP headers rather than query strings so they do not leak into server access logs.

---

## 3. Embedded REST API & Appliance Hardening

Implemented in [`src/api/mod.rs`](../src/api/mod.rs) and [`src/api/dashboard.rs`](../src/api/dashboard.rs):

| Threat | Mitigation |
|---|---|
| **Unintended LAN exposure** | Defaults to loopback-only bind (`127.0.0.1:8080`). Non-loopback binds (`--api-bind 0.0.0.0:8080`) require `--api-key` unless `--allow-unauthenticated-lan` is explicitly passed. |
| **HTTP request smuggling** | Rejects `Transfer-Encoding` (`501 Not Implemented`), duplicate/invalid `Content-Length` (`400 Bad Request`), and NUL bytes in headers. |
| **Slowloris & body flooding** | 10-second wall-clock read/write deadlines (`408 Request Timeout`), `64 KiB` header cap (`431`), `1 MiB` body cap (`413`). |
| **Brute-force API key guessing** | Per-IP failed-authentication rate limiter returning `429 Too Many Requests`. |
| **Concurrency exhaustion** | Global cap (`32` concurrent connections → `503`), plus dedicated slots for SSE (`8`), thumbnails (`2`), and benchmarks (`1`). |
| **CSRF & XSS** | `Sec-Fetch-Site: cross-site` and `Referer` checks on state-mutating `POST` routes; `Content-Security-Policy`, `Referrer-Policy`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`; HTML-escaped dashboard (`escapeHtml`); zero external CDN scripts on `/` and `/docs`. |
| **Credential leakage in logs** | `?api_key=` query auth is restricted strictly to SSE `/api/events` (where `EventSource` cannot send custom headers); all other endpoints accept `Authorization: Bearer` or `X-API-Key`. `/api/openapi.json` requires auth when an API key is set. `/api/health` returns minimal `{"status":"healthy"}`. |

---

## 4. Subprocess Sandboxing & Media Input Safety

Implemented in [`src/infrastructure/system/process.rs`](../src/infrastructure/system/process.rs) and [`src/infrastructure/system/file_dialog.rs`](../src/infrastructure/system/file_dialog.rs):

- **Bounded Subprocess Execution (`run_command_with_timeout`)**:
  - Enforces explicit execution timeouts, kills hung child processes cleanly, caps captured stdout/stderr pipes to `4 MiB`, and caps streaming line buffers to `64 KiB` across FFmpeg probing, `cropdetect`, Auto-CRF, thumbnails, preview clips, IVTC, benchmarks, Tesseract OCR, subtitle extraction, script hooks, and ISO archiving.
- **FFmpeg Protocol & Flag Injection Prevention**:
  - `validate_local_media_input_path` rejects FFmpeg URI schemes (`http://`, `https://`, `concat:`, `pipe:`, `crypto:`, `subfile:`, etc.) and control characters.
  - `sanitize_cli_path_arg` prefixes leading `-` paths with `./` so filenames cannot be parsed as CLI flags by external tools.
- **Safe OS File Opening (`is_safe_openable_file_path`)**:
  - Allowlists safe media/text/log extensions and blocks launching executables (`.exe`, `.bat`, `.cmd`, `.ps1`, `.sh`, `.msi`, etc.) or arbitrary URIs via `open_file_in_default_app`.

---

## 5. Filesystem Safety, Bounded State & Deployment Isolation

- **Path Containment & Symlink Guards** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs)):
  - 4-stage `ensure_path_contained` blocks `..` traversal, control characters, `\\.\` Windows device paths, NTFS Alternate Data Streams (`:`), and symlink escapes.
  - `read_file_capped` / `read_to_string_capped` cap reads on TOML config, JSON state, IFO tables (`4 MiB`), and thumbnails.
  - Persistent log appends refuse symlinks (`O_NOFOLLOW` on Unix); MakeMKV/temp staging directories use exclusive `0o700` / `0o600` creation (`TempResource::create_exclusive`).
  - Unix config loader warns when `~/.dvd-ripper/config.toml` has group/world permissions (`mode & 0o077 != 0`).
- **Bounded In-Memory & On-Disk Collections**:

| Store / Cache | Module | Hard Cap |
|---|---|---|
| `DrivePool` | `src/application/drive_pool.rs` | `64` drives |
| `SessionDiscCache` | `src/application/probe_disc.rs` | `128` entries |
| `JsonHistoryRepository` | `src/infrastructure/storage/json_history.rs` | `5,000` records |
| `JobQueue` | `src/infrastructure/storage/job_queue.rs` | `500` jobs |
| `DiskFingerprintCache` | `src/infrastructure/metadata/cache.rs` | `10,000` entries |
| GUI Title Thumbnails | `src/gui/state.rs` | `32` thumbnails |
| GUI Console Log Buffer | `src/gui/state.rs` | `500` lines |

- **Container & Service Isolation**:
  - [`Dockerfile`](../Dockerfile) runs as unprivileged `dvdripper` (UID 1000) with `HEALTHCHECK`.
  - [`docker-compose.yml`](../docker-compose.yml) enforces `read_only: true`, `cap_drop: [ALL]`, `no-new-privileges:true`, `pids_limit: 256`, `mem_limit: 2g`, and `127.0.0.1:8080:8080` loopback port binding.
  - [`contrib/dvd-ripper.service`](../contrib/dvd-ripper.service) applies systemd sandboxing (`NoNewPrivileges`, `ProtectSystem=strict`, `PrivateTmp`).
  - `[profile.release]` enables `overflow-checks = true` for arithmetic safety in binary IFO/sector parsers.

---

## See Also
- [Security & Path Traversal Prevention](SECURITY_AND_PATH_TRAVERSAL.md)
- [REST API & Telemetry Reference](API_REFERENCE.md)
- [Docker & Container Deployment](DOCKER_DEPLOYMENT.md)
- [Installer & Service Guide](INSTALLER_AND_SERVICE_GUIDE.md)
