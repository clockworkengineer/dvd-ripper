# Release, Packaging & Distribution Guide — `dvd-ripper`

> **Applies to**: `dvd-ripper` `v0.5.0+` (Rust Edition 2024, MSRV `1.88`)

This guide covers building optimized release binaries, packaging cross-platform installer bundles, generating SHA-256 checksums, and running the pre-release verification checklist.

---

## 1. Release Compiler Profile (`Cargo.toml`)

`[profile.release]` in [`Cargo.toml`](../Cargo.toml) is tuned for small, fast, memory-safe standalone binaries:

```toml
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
overflow-checks = true
```

- `lto = "fat"` + `codegen-units = 1` + `strip = "symbols"` minimizes binary size while maximizing throughput.
- `overflow-checks = true` remains enabled in release builds to protect binary IFO, sector, and buffer arithmetic against integer overflow.

### Build Variants
- **Full Desktop GUI + CLI + Daemon + Installer (Default)**:
  ```bash
  cargo build --release --bins
  ```
  Produces `target/release/dvd-ripper[.exe]` and `target/release/dvd-ripper-installer[.exe]`.
- **Headless Server / NAS / Docker (CLI + Daemon, No GUI/X11)**:
  ```bash
  cargo build --release --no-default-features --features cli --bin dvd-ripper
  ```
- **Minimal Library Core (29 crates total)**:
  ```bash
  cargo check --no-default-features --features core
  ```

---

## 2. Packaging Platform Installer Bundles

### 2.1 Windows (`x86_64-pc-windows-msvc`)
Matches [`.github/workflows/release.yml`](../.github/workflows/release.yml):

```powershell
cargo build --release --bins

$ver = "v0.5.0"
$distDir = "dist\dvd-ripper-$ver-windows-x64"
if (Test-Path $distDir) { Remove-Item -Recurse -Force $distDir }
New-Item -ItemType Directory -Path "$distDir\assets" -Force | Out-Null

Copy-Item target\release\dvd-ripper.exe "$distDir\"
Copy-Item target\release\dvd-ripper-installer.exe "$distDir\"
Copy-Item dvd-ripper.toml.example "$distDir\"
Copy-Item README.md "$distDir\"
Copy-Item LICENSE "$distDir\"
Copy-Item assets\icon.ico "$distDir\assets\"

$zipPath = "dist\dvd-ripper-$ver-windows-x64.zip"
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
Compress-Archive -Path $distDir -DestinationPath $zipPath
Get-FileHash $zipPath -Algorithm SHA256 | Out-File -FilePath "$zipPath.sha256" -Encoding utf8
```

### 2.2 Linux & macOS (`.tar.gz` + `.sha256`)
```bash
cargo build --release --bins

VER="v0.5.0"
DIST="dist/dvd-ripper-${VER}-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)"
mkdir -p "$DIST"
cp target/release/dvd-ripper target/release/dvd-ripper-installer dvd-ripper.toml.example README.md LICENSE "$DIST/"
cp -r contrib "$DIST/"
tar -czf "${DIST}.tar.gz" -C dist "$(basename "$DIST")"
shasum -a 256 "${DIST}.tar.gz" > "${DIST}.tar.gz.sha256"
```

### 2.3 Debian / Ubuntu Package (`.deb`)
[`Cargo.toml`](../Cargo.toml) includes `[package.metadata.deb]` bundling `dvd-ripper`, `contrib/dvd-ripper.service`, `contrib/99-dvd-ripper.rules`, and `README.md`:

```bash
cargo install cargo-deb
cargo deb --no-default-features --features cli
```

---

## 3. Automated GitHub Releases (`.github/workflows/release.yml`)

Pushing an annotated tag matching `v*` (e.g., `git tag -a v0.5.0 -m "v0.5.0" && git push origin v0.5.0`) triggers `.github/workflows/release.yml`, which builds and publishes:
- `x86_64-pc-windows-msvc` (`.zip` + `.sha256`)
- `x86_64-unknown-linux-gnu` (`.tar.gz` + `.sha256`)
- `x86_64-apple-darwin` & `aarch64-apple-darwin` (`.tar.gz` + `.sha256`)
- Consolidated `SHA256SUMS.txt` attached to the GitHub Release.

---

## 4. Pre-Release Verification & Version-Bump Checklist

1. **Code Quality & Tests**:
   ```bash
   cargo fmt -- --check
   cargo clippy --all-targets --all-features -- -D warnings
   cargo test --all-features
   RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
   ```
2. **Version Bump Targets**:
   - [`Cargo.toml`](../Cargo.toml) (`version = "X.Y.Z"`) and [`Cargo.lock`](../Cargo.lock) (via `cargo check`).
   - [`CHANGELOG.md`](../CHANGELOG.md) (promote `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD`).
   - Current-version badges/examples in [`docs/README.md`](README.md), [`docs/ARCHITECTURE.md`](ARCHITECTURE.md), [`docs/CARGO_FEATURES_AND_PACKAGING.md`](CARGO_FEATURES_AND_PACKAGING.md), [`docs/CONFIGURATION.md`](CONFIGURATION.md), [`docs/DEVELOPER_GUIDE.md`](DEVELOPER_GUIDE.md), [`docs/LIBRARY_GUIDE.md`](LIBRARY_GUIDE.md), [`docs/SOFTWARE_LIBRARY_ATTRIBUTES.md`](SOFTWARE_LIBRARY_ATTRIBUTES.md), [`docs/SOLID_ARCHITECTURE.md`](SOLID_ARCHITECTURE.md), and [`docs/TESTING_AND_COVERAGE.md`](TESTING_AND_COVERAGE.md).
3. **Smoke-Test Packaged Binaries**:
   - Verify `dvd-ripper-installer --version` prints the new version.
   - Verify `dvd-ripper --cli --version` and archive SHA-256 checksum match.

---

## See Also
- [Cargo Features & Packaging](CARGO_FEATURES_AND_PACKAGING.md)
- [Installer & Service Guide](INSTALLER_AND_SERVICE_GUIDE.md)
- [Docker & Container Deployment](DOCKER_DEPLOYMENT.md)
