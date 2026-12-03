# Post-Processing Pipeline, SHA-256 Checksums, Audit Logs & Script Hooks

When a rip finishes, `dvd-ripper` runs a pluggable, fault-isolated **8-stage post-processing pipeline** modeled on the Open/Closed Principle (`PostProcessor` trait in [`src/domain/ports/post_processor.rs`](../src/domain/ports/post_processor.rs) and `PostProcessingPipeline` in [`src/infrastructure/post_processors/pipeline.rs`](../src/infrastructure/post_processors/pipeline.rs)).

---

## 1. Pipeline Architecture & Execution Order

`PostProcessingPipeline::build_production(tray_controller)` wires **8 concrete processors** in deterministic order. Each stage receives an immutable `&PostProcessContext`. If any individual processor returns `Err`, the pipeline logs a warning to stderr (`Warning: Post-processor execution error: ...`) and **continues executing all remaining stages** so a failing hook or unreachable media server never blocks tray ejection or audit logging.

```mermaid
flowchart LR
    RipDone["Rip Complete"] --> S1["1. ArtworkPostProcessor"]
    S1 --> S2["2. NfoPostProcessor"]
    S2 --> S3["3. ChecksumPostProcessor"]
    S3 --> S4["4. AuditLogPostProcessor"]
    S4 --> S5["5. HistoryPurgePostProcessor"]
    S5 --> S6["6. ScriptHookPostProcessor"]
    S6 --> S7["7. MediaServerScanPostProcessor"]
    S7 --> S8["8. TrayEjectPostProcessor"]
```

### Stage Summary Table

| # | Processor Struct | Source File | Activation Condition (`PostProcessContext`) | CLI Flag / TOML Key |
| :-: | :--- | :--- | :--- | :--- |
| 1 | `ArtworkPostProcessor` | [`artwork.rs`](../src/infrastructure/post_processors/artwork.rs) | `poster_bytes.is_some()` & `output_file.is_some()` | Automatic when poster artwork was fetched |
| 2 | `NfoPostProcessor` | [`nfo.rs`](../src/infrastructure/post_processors/nfo.rs) | `nfo_enabled == true` & `output_file.is_some()` | `--nfo`, `--tags` / `tags` |
| 3 | `ChecksumPostProcessor` | [`checksum.rs`](../src/infrastructure/post_processors/checksum.rs) | `checksum_enabled == true` & `output_file.is_some()` | `--checksum` / `checksum` |
| 4 | `AuditLogPostProcessor` | [`audit_log.rs`](../src/infrastructure/post_processors/audit_log.rs) | `audit_log_path.is_some()` | `--audit-log <PATH>` / `audit_log` |
| 5 | `HistoryPurgePostProcessor` | [`history_purge.rs`](../src/infrastructure/post_processors/history_purge.rs) | `auto_cleanup_days.is_some()` | `--auto-cleanup-days <N>` / `auto_cleanup_days` |
| 6 | `ScriptHookPostProcessor` | [`script_hook.rs`](../src/infrastructure/post_processors/script_hook.rs) | `post_script.is_some()` & `output_file.is_some()` | `--post-script <CMD>` / `post_script` |
| 7 | `MediaServerScanPostProcessor` | [`media_server.rs`](../src/infrastructure/post_processors/media_server.rs) | `media_servers_enabled == true` + URL/token pair | `--plex-url`/`--plex-token`, `--jellyfin-url`/`--jellyfin-key`, `--emby-url`/`--emby-key` |
| 8 | `TrayEjectPostProcessor` | [`tray_eject.rs`](../src/infrastructure/post_processors/tray_eject.rs) | `!no_eject` (eject + optional autoclose) or `no_eject && spindown` | `--no-eject`, `--eject-autoclose <SECS>`, `--spindown` |

---

## 2. Detailed Stage Reference

### Stage 1: Cover Artwork (`ArtworkPostProcessor`)

Calls `save_cover_artworks(output_file, poster_bytes)`. When `poster_bytes` is non-empty, it ensures the video's parent directory exists and writes both **`cover.jpg`** and **`folder.jpg`** alongside the output media file—skipping either file if it already exists on disk so existing custom artwork is never overwritten.

### Stage 2: Media Server XML Sidecar (`NfoPostProcessor`)

When `nfo_enabled` is `true`, calls `infrastructure::storage::generate_nfo_file_detailed` to write a sibling `<stem>.nfo` XML sidecar file (e.g., `Aliens (1986).nfo`) populated with `title`, `year`, `media_type`, and optional comma-separated `nfo_tags` (`--tags`).

### Stage 3: FIPS 180-4 SHA-256 Checksum (`ChecksumPostProcessor`)

Computes a cryptographic **FIPS 180-4 SHA-256** digest using the crate's zero-dependency streaming `Sha256` hasher in [`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs) (`64 KiB` read buffer — constant memory regardless of multi-gigabyte MKV/ISO file size).

- **Sidecar naming**: Preserves the media file's original extension and appends `.sha256` (`video_path.with_extension(format!("{}.sha256", ext))`), producing e.g. `Movie (2024).mkv.sha256` or `Movie (2024).mp4.sha256`.
- **File format**:
  ```text
  <64-char lowercase hex SHA-256>  <filename> (<total_bytes> bytes)
  ```
  Example:
  ```text
  ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  sample.mp4 (3 bytes)
  ```
- **Verification**: Standard `sha256sum` / `Get-FileHash` tools match the leading 64-character hex digest directly against NIST FIPS 180-4 vectors.

> `src/infrastructure/storage/hash.rs` also centralizes `fnv1a_64` / `fnv1a_64_update` (64-bit FNV-1a for disc fingerprinting) and `fnv1a_128_interleaved_hex` (128-bit interleaved FNV-1a for the Rosetta Stone registry).

### Stage 4: JSON-Lines Audit Log (`AuditLogPostProcessor`)

Calls `append_audit_log_entry(audit_path, "RipCompleted", &details)` using `infrastructure::storage::fs_util::append_file_content`. Each rip appends one newline-delimited JSON object (`.jsonl`):

```json
{"timestamp":"2026-12-03 21:45:10","event_type":"RipCompleted","details":{"dvd_path":"D:\\","output_file":"Films\\The Matrix (1999)\\The Matrix (1999).mkv","title":"The Matrix","year":1999}}
```

### Stage 5: Automated History Retention (`HistoryPurgePostProcessor`)

When `auto_cleanup_days` is configured (`--auto-cleanup-days <DAYS>` or `auto_cleanup_days = 90` in TOML), invokes `infrastructure::storage::purge_expired_rip_records(days, None)` to prune rip history entries older than the retention window.

### Stage 6: External Post-Processing Script Hook (`ScriptHookPostProcessor`)

Invokes `run_post_processing_hook(script_path, output_path, title, media_type, year)` via `std::process::Command::new(script_path)` (with silent window configuration on Windows via `configure_silent_command`). If `script_path` is empty/whitespace, the hook is a no-op.

#### Environment Variables Passed to `--post-script`

| Environment Variable | Source Field (`PostProcessContext`) | Example Value |
| :--- | :--- | :--- |
| `DVD_OUTPUT_PATH` | `output_file` (`to_string_lossy()`) | `/output/Films/Aliens (1986)/Aliens (1986).mkv` |
| `DVD_TITLE` | `title` | `Aliens` |
| `DVD_MEDIA_TYPE` | `media_type` | `Movie` or `TV Series` |
| `DVD_YEAR` | `year` (empty string `""` if `None`) | `1986` |

#### Example Linux/macOS Post-Script (`notify_and_sync.sh`)

```bash
#!/usr/bin/env bash
set -euo pipefail

echo "Finished ripping: ${DVD_TITLE} (${DVD_YEAR}) [${DVD_MEDIA_TYPE}]"
echo "File: ${DVD_OUTPUT_PATH}"

# Example: trigger an rclone sync to NAS
# rclone copy "${DVD_OUTPUT_PATH}" nas:media/incoming/
```

#### Example CLI & TOML Invocation

```bash
dvd-ripper --cli /dev/sr0 --mkv --nfo --checksum \
  --audit-log /var/log/dvd-ripper/audit.jsonl \
  --auto-cleanup-days 90 \
  --post-script /usr/local/bin/notify_and_sync.sh
```

```toml
# dvd-ripper.toml
checksum = true
audit_log = "/var/log/dvd-ripper/audit.jsonl"
auto_cleanup_days = 90
post_script = "/usr/local/bin/notify_and_sync.sh"
tags = "DVD-Rip,Archival"
```

### Stage 7: Media Server Library Refresh (`MediaServerScanPostProcessor`)

When `media_servers_enabled` is `true`, invokes `infrastructure::notifications::media_servers::trigger_media_servers` for every configured `(url, token/key)` pair among **Plex**, **Jellyfin**, and **Emby**. Missing pairs are skipped silently. See [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md) and [Media Server Integration](MEDIA_SERVER_INTEGRATION.md) for exact HTTP endpoints and retry behavior.

### Stage 8: Optical Tray Ejection, Auto-Close & Spindown (`TrayEjectPostProcessor`)

Backed by an injectable `Arc<dyn TrayController>` (defaulting to `SystemTrayController` when constructed with `None`):

1. **Default (`no_eject == false`)**: Calls `tray_controller.eject_tray(&ctx.dvd_path)`. If `eject_autoclose_secs` is `Some(secs)`, sleeps `secs` seconds and then calls `tray_controller.close_tray(&ctx.dvd_path)`.
2. **Keep Disc Loaded (`no_eject == true`)**: Skips ejection. If `spindown == true`, calls `tray_controller.spindown(&ctx.dvd_path)` to park and spin down the drive motor quietly.

---

## 3. Extending the Pipeline Programmatically

Library consumers can build a custom `PostProcessingPipeline` (using `PostProcessingPipeline::empty()` + `add_processor(...)`) and inject it via `AppContainer::builder("ffmpeg").with_post_processor(...)`:

```rust
use std::path::PathBuf;
use std::sync::Arc;
use anyhow::Result;
use dvd_ripper::AppContainer;
use dvd_ripper::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use dvd_ripper::infrastructure::post_processors::{
    ChecksumPostProcessor, PostProcessingPipeline,
};

struct CustomTagProcessor;

impl PostProcessor for CustomTagProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if let Some(ref file) = ctx.output_file {
            println!("Post-processed {} -> {}", ctx.title, file.display());
        }
        Ok(())
    }
}

let mut pipeline = PostProcessingPipeline::empty();
pipeline.add_processor(Box::new(ChecksumPostProcessor));
pipeline.add_processor(Box::new(CustomTagProcessor));

let container = AppContainer::builder("ffmpeg")
    .with_post_processor(Arc::new(pipeline))
    .build();

let ctx = PostProcessContext::new(
    Some(PathBuf::from("Movie.mkv")),
    "Example Movie",
    PathBuf::from("D:\\"),
)
.with_year(Some(2024))
.with_checksum(true)
.with_eject_options(false, false, Some(15));

container.post_processor.process(&ctx)?;
```

---

## Related Documentation

- [Media Server Integration](MEDIA_SERVER_INTEGRATION.md)
- [Media Organization](MEDIA_ORGANIZATION.md)
- [Ripping History & Logging](RIPPING_HISTORY_AND_LOGGING.md)
- [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md)
- [Configuration Guide](CONFIGURATION.md)
- [Documentation Index](README.md)
