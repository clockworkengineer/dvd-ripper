# Cross-Platform Installer & Service Guide

`dvd-ripper` provides two installation mechanisms:
1. **`dvd-ripper-installer`** ([`src/bin/installer.rs`](../src/bin/installer.rs)): Standalone Rust installer supporting Windows, Linux, and macOS (User & System-wide installation, `PATH` updates, desktop/Start Menu shortcuts, FFmpeg `PATH` auditing, Linux `systemd`/`udev` installation, and uninstallation).
2. **`scripts/install.sh`** ([`scripts/install.sh`](../scripts/install.sh)): One-command Unix quick installer for Linux and macOS that downloads the prebuilt GitHub Release tarball into `~/.local/bin`.

---

## 1. Dual Installation Modes (`dvd-ripper-installer`)

1. **User Mode (`--user`, Default)**:
   - Installs without Administrator or root privileges.
   - **Windows**: `%LOCALAPPDATA%\dvd-ripper\bin`
   - **Linux / macOS**: `~/.local/bin`
   - Updates User `PATH` and registers user application shortcuts.

2. **System-Wide Mode (`--system`)**:
   - Requires Administrator (Windows) or `sudo`/root (Linux/macOS).
   - **Windows**: `%ProgramFiles%\DVD Ripper`
   - **Linux / macOS**: `/usr/local/bin`
   - Updates Machine `PATH` (Windows) or shell profiles (Unix) and optionally installs Linux `systemd` + `udev` units.

---

## 2. Installer Command-Line Syntax & Options

```bash
dvd-ripper-installer [OPTIONS]
```

| Flag / Option | Short | Default | Description |
|---|---|---|---|
| `--user` | | `true` | Install binary for the current user. |
| `--system` | | `false` | Install binary system-wide (requires Administrator / root). |
| `--dir <DIR>` | `-d` | *Auto* | Custom destination installation directory override. |
| `--service` | | `false` | Install Linux `systemd` service (`dvd-ripper.service`) and `udev` rules (`99-dvd-ripper.rules`). |
| `--uninstall` | `-u` | `false` | Uninstall binary, shortcuts, and (on Linux `--system`) systemd/udev files. |
| `--yes` | `-y` | `false` | Non-interactive mode (automatically confirm prompts). |

---

## 3. Step-by-Step Installation Workflows

### 3.1 Build & Install from Source (Windows / Linux / macOS)
```bash
# 1. Build release binaries (dvd-ripper + dvd-ripper-installer)
cargo build --release

# 2. Run user-level installer
cargo run --release --bin dvd-ripper-installer
```

### 3.2 System-Wide Linux Appliance Install (systemd + udev)
```bash
sudo target/release/dvd-ripper-installer --system --service -y
```

### 3.3 Quick Unix Prebuilt Installer (`scripts/install.sh`)
On Linux (`x86_64`, `aarch64`) and macOS (`x86_64`, `arm64`), [`scripts/install.sh`](../scripts/install.sh) fetches `dvd-ripper-<target>.tar.gz` from the latest GitHub Release using `curl` or `wget`, installs `dvd-ripper` (and `dvd-ripper-installer` if bundled) into `~/.local/bin` with `0755` permissions, and checks whether `~/.local/bin` is on `PATH`:

```bash
curl -fsSL https://raw.githubusercontent.com/clockworkengineer/dvd-ripper/main/scripts/install.sh | bash
```

---

## 4. What `dvd-ripper-installer` Does Step by Step

1. **FFmpeg `PATH` Audit (`audit_ffmpeg`)**:
   - Executes `ffmpeg -version` to check whether `ffmpeg` is accessible on `PATH` and prints the detected version banner or OS-specific installation hints if missing.
   - *(Note: `audit_ffmpeg` checks `ffmpeg` availability only; verify `dvdvideo` demuxer support separately with `ffmpeg -demuxers | grep dvdvideo` — see [Dependencies Installation](DEPENDENCIES_INSTALLATION.md).)*
2. **`[1/4]` Copy Binary & Atomic Staged Upgrade**:
   - Resolves `dvd-ripper` / `dvd-ripper.exe` starting from the installer executable's own directory (then `target/release/` and `target/debug/`), intentionally avoiding untrusted CWD binary hijacking.
   - Enforces symlink guards on target paths and performs atomic staged upgrades so a partial copy never corrupts an existing installation.
   - On **Windows**, if an existing `dvd-ripper.exe` at the target path is locked by a running process, the installer stops it cleanly and completes the upgrade.
   - On **Unix**, sets executable permissions (`0755`) and uses absolute system admin paths for `systemd`/`udev` installation.
3. **`[2/5]` Configure `PATH`**:
   - **Windows**: Updates User or Machine `Path` via `[Environment]::SetEnvironmentVariable` in PowerShell.
   - **Linux / macOS**: If the install directory is not yet in `PATH`, appends `export PATH="<target_dir>:$PATH"` to any existing `~/.bashrc`, `~/.zshrc`, and `~/.profile` files.
4. **`[3/5]` Register Application Shortcuts**:
   - **Windows**: Creates `DVD Ripper.lnk` shortcuts in both the **Start Menu (`Programs`)** and **Desktop** via `WScript.Shell`.
   - **Linux / macOS**: Writes `~/.local/share/applications/dvd-ripper.desktop`.
5. **`[4/5]` Linux `systemd` & `udev` Integration**:
   - When `--system` or `--service` is passed on Linux, copies `contrib/dvd-ripper.service` → `/etc/systemd/system/dvd-ripper.service` (`systemctl daemon-reload`) and `contrib/99-dvd-ripper.rules` → `/etc/udev/rules.d/99-dvd-ripper.rules` (`udevadm control --reload-rules`).
6. **`[5/5]` Final Verification Summary**: Prints the installed executable path and quick launch commands.

---

## 5. Linux `systemd` Service & `udev` Rules

### 5.1 Systemd Unit (`contrib/dvd-ripper.service`)
Installed to `/etc/systemd/system/dvd-ripper.service` (using positional `/dev/sr0` for the optical drive argument):

```ini
[Unit]
Description=DVD Ripper Embedded Appliance Daemon
After=network.target local-fs.target

[Service]
Type=simple
User=root
ExecStart=/usr/local/bin/dvd-ripper --daemon /dev/sr0 --out-dir /media/storage
Restart=always
RestartSec=5
ProtectSystem=full
ProtectHome=no

[Install]
WantedBy=multi-user.target
```

Enable and monitor the service:
```bash
sudo systemctl enable --now dvd-ripper.service
sudo systemctl status dvd-ripper.service
journalctl -u dvd-ripper.service -f
```

### 5.2 Udev Disc Insertion Rule (`contrib/99-dvd-ripper.rules`)
Installed to `/etc/udev/rules.d/99-dvd-ripper.rules`:

```udev
# Automatically trigger DVD Ripper daemon on optical disc insertion (/dev/sr0)
SUBSYSTEM=="block", KERNEL=="sr[0-9]*", ACTION=="change", ENV{DISK_MEDIA_CHANGE}=="1", RUN+="/bin/systemctl restart dvd-ripper.service"
```

> [!WARNING]
> **Single-Drive vs. Multi-Drive Pool Caveat**: Restarting `dvd-ripper.service` on `DISK_MEDIA_CHANGE` is suited for single-drive setups. If you run a concurrent multi-drive pool (`--drive-pool "/dev/sr0,/dev/sr1"`), disable or omit this udev restart rule—otherwise inserting a disc in `/dev/sr1` will restart the daemon and abort an active rip on `/dev/sr0`. The built-in daemon drive watcher already polls all drives in the pool without requiring a service restart.

---

## 6. Uninstallation Procedure

```bash
# User installation
dvd-ripper-installer --uninstall -y

# System-wide installation (Linux/macOS with sudo; Windows as Administrator)
sudo dvd-ripper-installer --system --uninstall -y
```

What `--uninstall` removes:
- Deletes the installed `dvd-ripper` binary and removes the target directory if it is now empty.
- Removes Start Menu & Desktop shortcuts on Windows, or `~/.local/share/applications/dvd-ripper.desktop` on Unix.
- On Linux with `--system`, stops and disables `dvd-ripper.service`, removes `/etc/systemd/system/dvd-ripper.service` and `/etc/udev/rules.d/99-dvd-ripper.rules`, and runs `systemctl daemon-reload`.
- **Preserves `PATH` and User Data**: `--uninstall` does **not** strip existing `PATH` entries and preserves `~/.dvd-ripper/` (`config.toml`, `ripping_history.json`, `disc_cache.json`, `boxsets.json`).

---

## 7. Related Guides

- [Dependencies Installation](DEPENDENCIES_INSTALLATION.md)
- [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md)
- [Docker Deployment Guide](DOCKER_DEPLOYMENT.md)
- [Documentation Index](README.md)
