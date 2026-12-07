# Security Architecture & Path Traversal Safeguards - `dvd-ripper`

> **Document Version**: 1.2.0  
> **Applies to**: `dvd-ripper` v0.5.0+  
> **Auditing Standard**: OWASP ASVS v4.0.3 (File & Path Security) & CWE-22 Mitigation  
> **Companion Guide**: [Security Hardening & Threat Model](SECURITY_HARDENING_AND_THREAT_MODEL.md)

---

## 1. Threat Model & Overview

`dvd-ripper` frequently processes untrusted external strings originating from:
1. **Optical Disc Volume Labels**: Burned ISO-9660 or UDF headers that can be crafted with traversal segments (e.g., `../../../../etc/passwd` or `C:\Windows\System32\evil.dll`).
2. **Online Metadata APIs (TMDB, OMDb, IMDb, TVMaze)**: Remote payloads containing untrusted titles, punctuation, or control characters.
3. **HTTP REST API Endpoints**: Drive paths, queries, and parameters submitted to the embedded appliance server ([`src/api/mod.rs`](../src/api/mod.rs)).
4. **Symlink Redirections**: Filesystem targets manipulated to escape designated media output roots.

To protect the host operating system against arbitrary file overwrite, directory climbing, injection, and timing side-channels, `dvd-ripper` enforces defense-in-depth safeguards anchored in [`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs) (`ensure_path_contained`, `is_safe_filename`) and [`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs).

---

## 2. Clean Separation: Domain Formatting vs. Infrastructure Containment

Path construction follows Clean Architecture boundaries:

| Layer | Module | Responsibility |
| :--- | :--- | :--- |
| **Pure Domain** | [`src/domain/value_objects/sanitized_name.rs`](../src/domain/value_objects/sanitized_name.rs) | Pure `sanitize_filename` and `SanitizedName` stripping illegal filesystem characters (`:`, `\`, `/`, `*`, `?`, `"`, `<`, `>`, `|`), control characters, and collapsing whitespace. |
| **Pure Domain** | [`src/domain/naming.rs`](../src/domain/naming.rs) | Pure Plex/Jellyfin/Emby folder formatting (`format_media_stem`, `format_title_folder_name`, `format_episode_name_with_title`, `resolve_films_root_with_tv`, `resolve_tv_root_with_films`, `resolve_tv_batch_destination_dir`) with zero filesystem I/O. |
| **Infrastructure** | [`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs) | Impure filesystem resolution (`resolve_output_path`, `resolve_tv_output_path_with_title`, `resolve_tv_output_path`, `ensure_absolute_parent_dir`): applies `--no-overwrite` numeric suffixes, creates parent directories, and enforces `ensure_path_contained` against the resolved library root (`films_root` / `tv_root`). |
| **Infrastructure** | [`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs) | 4-stage `ensure_path_contained`, `is_safe_filename`, and atomic file persistence (`atomic_write_file`). |

---

## 3. The 4-Stage Containment Pipeline (`ensure_path_contained`)

Every destination path returned by `resolve_output_path` and `resolve_tv_output_path_with_title` must pass through the 4-stage validation pipeline in [`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs#L144-L206):

```mermaid
flowchart TD
    RawPath["Raw Candidate Output Path"]

    Stage1["Stage 1: Component Inspection<br/>Reject Component::ParentDir ('..')"]
    Stage2["Stage 2: Control Character Check<br/>Reject c.is_control() (0x00..0x1F, 0x7F)"]
    Stage3["Stage 3: Substring Traversal Tokens<br/>Reject '/..', '\\..', '../', '..\\'"]
    Stage4["Stage 4: Canonical Ancestor Verification<br/>Verify norm_ancestor.starts_with(norm_base)"]

    ValidPath["Safe Normalized Absolute Path"]
    ErrorAbort["Security Abort: Anyhow Error<br/>(File write blocked)"]

    RawPath --> Stage1
    Stage1 -->|Contains '..'| ErrorAbort
    Stage1 -->|Pass| Stage2
    Stage2 -->|Has Control Chars| ErrorAbort
    Stage2 -->|Pass| Stage3
    Stage3 -->|Has Traversal Token| ErrorAbort
    Stage3 -->|Pass| Stage4
    Stage4 -->|Escapes Base| ErrorAbort
    Stage4 -->|Pass| ValidPath
```

### Stage 1: Component-Level Parent Directory Check
Using `std::path::Path::components()`, any `std::path::Component::ParentDir` (`..`) segment aborts immediately:

```rust
for component in target.components() {
    if matches!(component, std::path::Component::ParentDir) {
        return Err(anyhow!(
            "Path Traversal Safeguard Triggered: Target path '{}' contains '..' traversal segment.",
            target.display()
        ));
    }
}
```

### Stage 2: Control Character Sanitization
Rejects non-printable ASCII/Unicode control characters (such as null bytes `\0`, `\r`, `\n`, or escape codes `\x1B`):

```rust
let target_str = target.to_string_lossy();
if target_str.chars().any(|c| c.is_control()) {
    return Err(anyhow!(
        "Path Security Safeguard Triggered: Target path '{}' contains non-printable control characters.",
        target.display()
    ));
}
```

### Stage 3: String Traversal, Device Paths & NTFS ADS Scanning
Rejects mixed-separator traversal substrings (`/..`, `\..`, `../`, `..\`), Windows device namespace prefixes (`\\.\`), and NTFS Alternate Data Stream (`:`) suffixes outside a valid Windows drive-letter prefix.

### Additional v0.5.0 Filesystem Hardening
- **Capped File Reads (`read_file_capped` / `read_to_string_capped`)**: Enforces regular-file checks and strict byte limits across TOML config, JSON state, IFO tables (`4 MiB`), and thumbnails.
- **Symlink-Safe Logging (`O_NOFOLLOW`)**: Persistent log appends refuse symlink targets on Unix.
- **Safe OS File Opening (`is_safe_openable_file_path`)**: Allowlists safe media/log extensions and rejects executable scripts/binaries and URI schemes.
- **Exclusive Temp Staging (`TempResource::create_exclusive`)**: Creates staging directories/files with `0o700` / `0o600` permissions on Unix.

For network SSRF, DNS rebinding, HMAC-SHA256 webhooks, REST API hardening, and subprocess sandboxing, see [Security Hardening & Threat Model](SECURITY_HARDENING_AND_THREAT_MODEL.md).

### Stage 4: Canonical Ancestor Prefix Verification
Even without explicit `..` segments, absolute paths or symlinks could redirect writes outside the configured media library root:
1. `base` is canonicalized if it exists on disk.
2. `full_target` is walked upward to its deepest existing filesystem ancestor.
3. That ancestor is canonicalized and normalized with `strip_verbatim_prefix`.
4. `norm_ancestor.starts_with(&norm_base)` must hold; otherwise an error is returned before any media file is written.

---

## 4. Windows Verbatim Path Normalization (`\\?\`)

On Microsoft Windows, `std::fs::canonicalize()` prefixes absolute drive paths with the Win32 verbatim prefix:
```text
C:\Media\Films  -->  \\?\C:\Media\Films
```
If one path carries `\\?\` while another uses a standard DOS path, naive `starts_with()` checks trigger false-positive rejections. `strip_verbatim_prefix` normalizes both sides consistently across Windows, Linux, and macOS:

```rust
fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}
```

---

## 5. Additional Security Controls & Defense-in-Depth

Beyond directory containment, `dvd-ripper` enforces complementary safeguards across storage, network, and API boundaries:

1. **Filename Validation (`is_safe_filename`)** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs)):
   - Rejects empty names, `..`, `/` or `\` separators, `:`, leading/trailing `.`, control characters, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, including extensions such as `CON.txt`).
2. **Atomic Writes, Capped Reads & Symlink Refusal** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs)):
   - Configuration, history, queue, box-set, and cache JSON files are written atomically via sibling temp files (`atomic_write_file`), loaded through size-capped regular-file readers (`read_file_capped` / `read_to_string_capped`), and log appends refuse symbolic links (`O_NOFOLLOW` on Unix).
3. **Fail-Closed Disk Space Guard (`check_disk_space_guard`)** ([`src/infrastructure/storage/disk_guard.rs`](../src/infrastructure/storage/disk_guard.rs)):
   - Queries actual partition free capacity via Win32 `GetDiskFreeSpaceExW` on Windows and `libc::statvfs` on Unix, failing closed when the destination volume is unreachable rather than masking errors with synthetic defaults.
   - When free space falls below `--min-free-gb` (default `10` GB), `check_disk_space_guard_with_fallback` attempts `--fallback-out-dir` if configured, or aborts before extraction begins.
4. **Overwrite Safeguard (`--no-overwrite`)** ([`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs)):
   - When enabled, `ensure_absolute_parent_dir` checks for existing files and appends incremental numeric suffixes (`Movie_1.mkv`, `Movie_2.mkv`, ...) rather than overwriting existing media.
5. **SSRF, DNS Rebinding & Webhook Signing** ([`src/infrastructure/system/http.rs`](../src/infrastructure/system/http.rs), [`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs)):
   - `validate_safe_http_url` and `validate_resolved_http_url` validate URLs and DNS-resolved IP addresses against `SsrfPolicy::{AllowPrivateLan, PublicInternetOnly}`, blocking cloud metadata endpoints (`169.254.169.254`, `fd00:ec2::254`, `100.100.100.200`, `metadata.google.internal`), non-standard IPv4 encodings (integer/hex/octal/short-form), WHATWG backslash bypasses, and IPv6 zone-IDs.
   - Webhooks sign JSON payloads using RFC 2104 HMAC-SHA256 on `X-Hub-Signature-256: sha256=<hex>` instead of transmitting plaintext secrets.
6. **Hardened Embedded REST API** ([`src/api/mod.rs`](../src/api/mod.rs)):
   - Binds to `127.0.0.1:8080` by default, validates API tokens in constant time via `Authorization: Bearer` or `X-API-Key` headers (`?api_key=` is restricted to SSE `GET /api/events`), enforces per-IP failed-auth rate limiting (`429`), rejects HTTP smuggling (`Transfer-Encoding` -> `501`, duplicate `Content-Length` -> `400`) and Slowloris hangs (`408`), blocks cross-site POSTs (`Origin`/`Referer`/`Sec-Fetch-Site`), caps concurrent connections/SSE/thumbnails/benchmarks, minimizes `/api/health`, and redacts internal `500` errors.
7. **Secret Zeroization & Cryptographic Integrity** ([`src/domain/value_objects/secret.rs`](../src/domain/value_objects/secret.rs), [`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs)):
   - `SecretString` redacts `Debug`/`Display` output and wipes its heap buffer on `Drop` using volatile writes + a `SeqCst` compiler fence.
   - Streaming FIPS 180-4 `Sha256` and RFC 2104 `hmac_sha256` (zero external crypto dependencies) power `--checksum` sidecars and webhook signatures.
8. **Subprocess Timeouts, Argument Guards & Safe File Openers**:
   - External tools (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`, `tesseract`, `--post-script` hooks, ISO archivers) are spawned directly via `Command::arg` arrays with `validate_local_media_input_path` (blocking FFmpeg protocol URIs like `http://`, `concat:`, `pipe:`), `sanitize_cli_path_arg`, bounded `run_command_with_timeout`, and 64 KiB line-buffer caps.
   - `open_file_in_default_app` restricts OS shell launching to an allowlist of safe document, config, log, and media extensions, refusing executables, scripts, URIs, and symlinks.
