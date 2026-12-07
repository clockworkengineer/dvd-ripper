# Cargo Feature Flags & Packaging Architecture - `dvd-ripper`

`dvd-ripper` (`v0.5.0`, Rust Edition 2024, MSRV `1.88`) is packaged as a dual-mode Rust crate:
1. **A reusable, ultra-lean headless library crate** (`dvd_ripper` in [`src/lib.rs`](../src/lib.rs)) exposing domain entities, ports, heuristics, application use cases, and infrastructure adapters.
2. **A native desktop application & CLI/Daemon binary** (`dvd-ripper` in [`src/main.rs`](../src/main.rs)) alongside a standalone cross-platform installer binary (`dvd-ripper-installer` in [`src/bin/installer.rs`](../src/bin/installer.rs)).

This document explains the granular Cargo feature graph, headless library/server builds, graphical desktop builds, Debian packaging metadata, and Windows PE subsystem handling.

---

## 1. Feature Flag Taxonomy

In [`Cargo.toml`](../Cargo.toml), optional third-party crates (`clap`, `reqwest`, `toml`, `eframe`, `image`, `rfd`) are gated behind dedicated features so library and server consumers pay only for what they use:

```mermaid
graph TD
    subgraph Feature_Hierarchy ["Cargo Feature Graph (Cargo.toml)"]
        CORE["core = [] (29 crates total; pure std + serde + anyhow)"]
        CFG["config = ['dep:toml']"]
        HTTP["http = ['dep:reqwest']"]
        META["online-metadata = ['http']"] --> HTTP
        NOTIF["http-notifications = ['http']"] --> HTTP
        API["api = ['config']"] --> CFG
        DAEMON["daemon = ['api', 'config']"] --> API
        CLI["cli = ['dep:clap', 'config', 'online-metadata', 'http-notifications', 'daemon']"] --> META
        CLI --> NOTIF
        CLI --> DAEMON
        GUI["gui = ['cli', 'dep:eframe', 'dep:image', 'dep:rfd']"] --> CLI
        DEF["default = ['cli', 'gui']"] --> CLI
        DEF --> GUI
        TEST["test-utils = [] (in-memory mocks)"]
        FULL["full = ['cli', 'gui', 'api', 'daemon', 'online-metadata', 'http-notifications']"] --> GUI
    end
```

### Feature Flag Matrix

| Feature | Default? | Optional Crates / Sub-features Enabled | Role & Description |
| :--- | :---: | :--- | :--- |
| **`core`** | No | None (`[]`) | Minimal headless library core: domain, heuristics, application use cases, binary IFO parser, ISO sector rescue, FFmpeg/engine adapters, local JSON storage. **Zero** `reqwest`/`tokio`/`hyper`/`clap`/`toml`/`chrono`/`eframe`/`rfd`/`image` (~29 crates total). |
| **`config`** | via `cli` | `dep:toml` | Persistent TOML configuration file loader/saver (`dvd_ripper::config`, `AppInitializer`). |
| **`http`** | via `cli` | `dep:reqwest` | Pooled TLS >= 1.2 blocking HTTP client with SSRF guards and response byte caps. |
| **`online-metadata`** | via `cli` | `http` | OMDb, TMDB, IMDb Suggest, and TVMaze metadata providers. |
| **`http-notifications`** | via `cli` | `http` | Webhook (Discord/Slack/Ntfy/Telegram) and Plex/Jellyfin/Emby library refresh notifiers. |
| **`api`** | via `cli` | `config` | Embedded pure-`std` HTTP REST API, dashboard, OpenAPI v3, SSE (`/api/events`), and Prometheus `/metrics`. |
| **`daemon`** | via `cli` | `api`, `config` | Autonomous multi-drive appliance daemon (`dvd_ripper::daemon`). |
| **`cli`** | **Yes** (in `default`) | `dep:clap`, `config`, `online-metadata`, `http-notifications`, `daemon` | Full CLI argument parsing and headless appliance binaries (`dvd-ripper`, `dvd-ripper-installer`). |
| **`gui`** | **Yes** (in `default`) | `cli`, `dep:eframe`, `dep:image`, `dep:rfd` | Native immediate-mode desktop GUI (`dvd_ripper::gui`), poster decoding, and OS file dialogs. |
| **`test-utils`** | No | None (`[]`) | Exports deterministic in-memory test doubles (`dvd_ripper::domain::ports::testing` and `prelude::*`) for downstream integration tests. |
| **`full`** | No | `cli`, `gui`, `api`, `daemon`, `online-metadata`, `http-notifications` | Convenience bundle enabling all runtime features. |

> [!NOTE]
> `dvd-ripper` has **zero** dependency on `chrono`, `subtle`, or `sha2`. UTC calendar formatting (`domain::time`), constant-time API key comparison (`api::constant_time_eq`), MQTT 3.1.1 serialization, binary DVD IFO parsing, and FIPS 180-4 SHA-256 (`infrastructure::storage::hash::Sha256`) are implemented directly in pure Rust `std`.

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
When a user invokes `dvd-ripper --cli` or `dvd-ripper --help` from PowerShell or Command Prompt, `main()` detects that CLI arguments were passed and attaches to the parent terminal console via `AttachConsole(ATTACH_PARENT_PROCESS)`.

> [!IMPORTANT]
> Because `#![windows_subsystem = "windows"]` suppresses automatic console allocation, `default` in `Cargo.toml` includes `"gui"`. On Windows headless builds without `gui`, always invoke `dvd-ripper` from a terminal or service manager with explicit flags (e.g., `--cli` or `--daemon`).

---

## 3. Building & Packaging for Different Environments

### 3.1 Minimal Headless Library Core (Fastest Compile, 29 Crates)
```bash
cargo check --lib --no-default-features --features core
cargo test --no-default-features --features "core,test-utils" --lib --test library_api_tests
```

### 3.2 Headless Server / Container Daemon Build (No GUI)
For headless Linux servers, Docker containers, or NAS appliances without X11/Wayland/OpenGL libraries:

```bash
cargo build --release --no-default-features --features cli
```

- Completely drops `eframe`, `image`, and `rfd` along with all desktop windowing dependencies.
- Retains full CLI parsing, TOML config, REST API, Prometheus metrics, daemon mode, online metadata, and HTTP notifications.

### 3.3 Standard Desktop Build (GUI + CLI) & Installer
```bash
# Default build (cli + gui)
cargo build --release

# Enable all runtime features
cargo build --release --features full

# Build standalone cross-platform installer binary
cargo build --release --bin dvd-ripper-installer
```

Release profile settings in [`Cargo.toml`](../Cargo.toml) enable `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, and `strip = "symbols"`. `[package.metadata.deb]` configures `cargo-deb` packaging with `ffmpeg`, `contrib/dvd-ripper.service`, `contrib/99-dvd-ripper.rules`, and `README.md`.

---

## 4. Consuming `dvd-ripper` as a Library

External Rust applications can depend on `dvd-ripper` in ultra-lean headless mode:

```toml
[dependencies]
dvd-ripper = { version = "0.5.0", default-features = false, features = ["core"] }

[dev-dependencies]
dvd-ripper = { version = "0.5.0", default-features = false, features = ["core", "test-utils"] }
```

Enable optional capabilities incrementally as needed:

```toml
[dependencies]
dvd-ripper = { version = "0.5.0", default-features = false, features = ["core", "config", "online-metadata", "api"] }
```
