# Security Architecture & Path Traversal Safeguards - `dvd-ripper`

> **Document Version**: 1.1.0  
> **Applies to**: `dvd-ripper` v0.4.0+  
> **Auditing Standard**: OWASP ASVS v4.0.3 (File & Path Security) & CWE-22 Mitigation  

---

## 1. Threat Model & Overview

`dvd-ripper` frequently processes untrusted external strings originating from:
1. **Optical Disc Volume Labels**: Burned ISO-9660 or UDF headers that can be crafted with traversal segments (e.g., `../../../../etc/passwd` or `C:\Windows\System32\evil.dll`).
2. **Online Metadata APIs (TMDB, OMDb, IMDb, TVMaze)**: Remote payloads containing untrusted titles, punctuation, or control characters.
3. **HTTP REST API Endpoints**: Drive paths, queries, and parameters submitted to the embedded appliance server (`src/api.rs`).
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

### Stage 3: String Traversal Token Scanning
Rejects mixed-separator traversal substrings (`/..`, `\..`, `../`, `..\`) that can evade platform-specific component parsers.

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

1. **Filename Validation (`is_safe_filename`)** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs#L114-L132)):
   - Rejects empty names, `..`, `/` or `\` separators, leading `.` (hidden dotfiles), control characters, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, including extensions such as `CON.txt`).
2. **Atomic File Writes (`atomic_write_file`)** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs#L68-L78)):
   - Configuration, history, queue, box-set, and cache JSON files are written to a sibling temporary file (`<path>.tmp_{pid}` using `std::process::id()`) on the same filesystem and atomically swapped via `std::fs::rename()`.
3. **Minimum Free Disk Space Guard (`check_disk_space_guard`)** ([`src/infrastructure/storage/disk_guard.rs`](../src/infrastructure/storage/disk_guard.rs)):
   - On **Windows**, queries actual partition free capacity via Win32 `GetDiskFreeSpaceExW` (with a `500 GiB` fallback only if both target and default volume queries fail).
   - On **non-Windows** platforms (Linux/macOS), `get_free_disk_space_bytes` currently returns a conservative `100 GiB` fallback constant (`100 * 1024 * 1024 * 1024`) rather than calling `statvfs`.
   - When free space falls below `--min-free-gb` (default `10` GB), `check_disk_space_guard_with_fallback` automatically attempts `--fallback-out-dir` if configured, or aborts before extraction begins.
4. **Overwrite Safeguard (`--no-overwrite`)** ([`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs#L27-L69)):
   - When enabled, `ensure_absolute_parent_dir` checks for existing files and appends incremental numeric suffixes (`Movie_1.mkv`, `Movie_2.mkv`, ...) rather than overwriting existing media.
5. **Outbound URL Sanitization (`validate_safe_http_url`)** ([`src/infrastructure/system/http.rs`](../src/infrastructure/system/http.rs#L27-L49)):
   - Validates all webhook and media server URLs before HTTP dispatch: requires `http://` or `https://` scheme, a non-empty valid host authority, and rejects ASCII control/CRLF injection bytes (`< 0x20` or `0x7F`). Local/LAN addresses remain allowed for self-hosted homelab servers.
6. **Constant-Time API Key Comparison (`api::constant_time_eq`)** ([`src/api.rs`](../src/api.rs#L787-L802)):
   - Zero-dependency length-hiding bitwise XOR loop preventing timing side-channels when validating `--api-key` tokens on the REST API server (alongside `MAX_CONCURRENT_API_CONNECTIONS = 32`, `10s` socket timeouts, and `64 KB` / `1 MB` payload limits).
7. **Cryptographic File Integrity (`Sha256`)** ([`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs#L43-L169)):
   - Zero-dependency streaming FIPS 180-4 SHA-256 implementation (verified against NIST test vectors) powering `--checksum` sidecar generation (`<file>.<ext>.sha256`). See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md).
8. **Zero Shell Interpolation**:
   - External tools (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`, `tesseract`, and `--post-script` hooks) are spawned directly via `std::process::Command::arg` arrays rather than `sh -c` / `cmd /C` string interpolation, mitigating OS command injection.
