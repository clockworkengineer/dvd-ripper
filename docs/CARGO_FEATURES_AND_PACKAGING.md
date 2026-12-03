# Cargo Feature Flags & Packaging Architecture - `dvd-ripper`

`dvd-ripper` (`v0.4.0`, Rust Edition 2024) is packaged as a dual-mode Rust crate:
1. **A reusable, modular library crate** (`dvd_ripper` in [`src/lib.rs`](../src/lib.rs)) exposing domain entities, ports, heuristics, application use cases, and infrastructure adapters.
2. **A native desktop application & CLI/Daemon binary** (`dvd-ripper` in [`src/main.rs`](../src/main.rs)) alongside a standalone cross-platform installer binary (`dvd-ripper-installer` in [`src/bin/installer.rs`](../src/bin/installer.rs)).

This document explains crate feature flags, headless server builds, graphical desktop builds, Debian packaging metadata, and Windows PE subsystem handling.

---

## 1. Feature Flag Taxonomy

In [`Cargo.toml`](../Cargo.toml), optional crate dependencies are gated specifically behind the `gui` feature so headless server and library consumers can exclude OpenGL/windowing/image crates completely:

```mermaid
graph TD
    subgraph Feature_Hierarchy ["Cargo Feature Definitions (Cargo.toml)"]
        DEF["default = ['cli', 'gui']"] --> CLI["cli = []"]
        DEF --> GUI["gui = ['dep:eframe', 'dep:image', 'dep:rfd']"]
        FULL["full = ['cli', 'gui', 'api']"] --> CLI
        FULL --> GUI
        FULL --> API["api = []"]
        CORE["core = [] (headless marker)"]
    end
```

### Feature Flag Matrix

| Feature | Default? | Optional Crates Enabled | Role & Description |
| :--- | :---: | :--- | :--- |
| **`default`** | **Yes** | `["cli", "gui"]` | Standard out-of-the-box desktop + CLI build. |
| **`gui`** | In `default` | `eframe`, `image`, `rfd` | **Only feature gating optional dependencies.** Compiles `src/gui/` (`#[cfg(feature = "gui")]`) for the native desktop window, poster image decoding, and OS file dialogs. |
| **`core`** | No | None (`[]`) | Logical feature marker used with `--no-default-features` for headless library integration without GUI crates. |
| **`cli`** | In `default` | None (`[]`) | Logical feature marker for CLI invocation (`clap`, `serde`, `serde_json`, `toml`, `anyhow`, `reqwest`, `chrono` are compiled as core crate dependencies). |
| **`api`** | No | None (`[]`) | Logical feature marker for the embedded zero-dependency HTTP REST server (`std::net::TcpListener`), SSE broadcast engine (`/api/events`), zero-dependency length-hiding `api::constant_time_eq` authentication, and Prometheus `/metrics` exporter. |
| **`full`** | No | `["cli", "gui", "api"]` | Convenience bundle enabling all crate features. |

> [!NOTE]
> `dvd-ripper` does **not** depend on external cryptography crates such as `subtle` or `sha2`. Constant-time API key comparison (`api::constant_time_eq`) and streaming FIPS 180-4 SHA-256 (`infrastructure::storage::hash::Sha256`) are implemented directly in zero-dependency Rust.

---

## 2. Windows PE Subsystem & Process Attachment

A common challenge in hybrid GUI/CLI applications on Microsoft Windows is preventing an empty black command prompt console window from appearing when the user double-clicks the executable.

### 2.1 The Windows Subsystem Directive
In [`src/main.rs`](../src/main.rs#L1), the Windows Portable Executable (PE) header subsystem is explicitly set:

```rust
#![windows_subsystem = "windows"]
```

- When compiled with `gui` enabled and launched with no arguments, Windows starts the process in GUI mode (`IMAGE_SUBSYSTEM_WINDOWS_GUI`) with **no console window**, rendering the `eframe`/`egui` window directly.

### 2.2 Parent Console Attachment in CLI Mode
When a user invokes `dvd-ripper --cli` or `dvd-ripper --help` from PowerShell or Command Prompt, `main()` detects that CLI arguments were passed and attaches to the parent terminal console:

```rust
#[cfg(target_os = "windows")]
unsafe {
    unsafe extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    AttachConsole(0xFFFFFFFF); // ATTACH_PARENT_PROCESS
}
```

This delivers seamless dual behavior:
- **Double-clicking the executable**: Launches the native desktop GUI with zero console popup.
- **Invoking from a terminal with arguments**: Binds stdout/stderr back to the parent console for interactive CLI output and scripting.

> [!IMPORTANT]
> Because `#![windows_subsystem = "windows"]` suppresses automatic console allocation, `default` in `Cargo.toml` includes `"gui"`. On Windows headless builds without `gui`, always invoke `dvd-ripper` from a terminal or service manager with explicit flags (e.g., `--cli` or `--daemon`).

---

## 3. Building & Packaging for Different Environments

### 3.1 Standard Desktop Build (GUI + CLI)
Includes both the native graphical window and full command-line execution (default):

```bash
cargo build --release
```

Release profile settings in [`Cargo.toml`](../Cargo.toml#L63-L68) enable `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, and `strip = "symbols"`.

### 3.2 Headless Server / Container Daemon Build
For headless Linux servers, Docker containers, or NAS appliances without X11/Wayland/OpenGL libraries:

```bash
cargo build --release --no-default-features --features "cli,api"
```

- Completely drops `eframe`, `image`, and `rfd` along with all desktop windowing dependencies.
- Significantly reduces compile times and container image size.

### 3.3 Full Appliance Build & Debian Package
```bash
# Enable all features (cli + gui + api)
cargo build --release --features full

# Build standalone cross-platform installer binary
cargo build --release --bin dvd-ripper-installer
```

`[package.metadata.deb]` in [`Cargo.toml`](../Cargo.toml#L70-L86) configures `cargo-deb` packaging with `ffmpeg` as a dependency and installs `dvd-ripper`, `contrib/dvd-ripper.service`, `contrib/99-dvd-ripper.rules`, and `README.md`.

---

## 4. Consuming `dvd-ripper` as a Library

External Rust applications can depend on `dvd-ripper` in headless mode without pulling in GUI dependencies:

```toml
[dependencies]
dvd-ripper = { version = "0.4.0", default-features = false, features = ["core"] }
```

### Example Library Usage

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    // 1. Build composition container
    let container = AppContainer::build_production("ffmpeg");

    // 2. Wrap physical optical drive and inspect disc
    let probe_uc = container.probe_disc_use_case();
    let drive = PhysicalOpticalDrive::new("/dev/sr0", "ffmpeg");
    let result = probe_uc.execute(&drive)?;

    println!(
        "Detected Disc: {}",
        result
            .disc_info
            .volume_label
            .as_deref()
            .unwrap_or("UNKNOWN_DISC")
    );
    for title in &result.disc_info.titles {
        println!(
            " - Title #{}: {:.1} mins",
            title.title_num,
            title.duration_secs / 60.0
        );
    }

    Ok(())
}
```

For more programmatic examples covering `RipSingleTitleUseCase`, `RipTvBatchUseCase`, `DumpIsoUseCase`, `ExecuteRipPlanUseCase`, and `DualOutputRipUseCase`, see [Rust Library Crate Developer Guide](LIBRARY_GUIDE.md).
