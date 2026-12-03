# Cross-Platform Optical Device Control & I/O Architecture - `dvd-ripper`

> **Document Version**: 1.1.0  
> **Applies to**: `dvd-ripper` v0.4.0+  
> **Primary Modules**: [`scsi_controller.rs`](../src/infrastructure/optical/scsi_controller.rs), [`disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs), [`windows.rs`](../src/infrastructure/optical/windows.rs), [`platform/{windows,unix,macos}.rs`](../src/infrastructure/optical/platform/mod.rs)

---

## 1. Overview & Hardware Challenges

Optical drives (CD, DVD, Blu-ray) communicate over SATA, ATAPI, or USB mass-storage buses. Userspace ripping workflows contend with three recurring hardware issues:
1. **RipLock Firmware Speed Throttling**: Some drives cap read throughput on DVD-Video media (e.g., 2x–4x) unless read speed is explicitly requested.
2. **Spindle Acoustic Noise**: Spinning at full 16x+ generates significant aerodynamic turbulence (~50+ dBA), which is intrusive in living rooms or home offices.
3. **Optical Pickup Unit (OPU) Thermal Stress**: Prolonged laser focus-coil retries on severely scratched discs heat up the tracking actuator and slow down extraction.

`dvd-ripper` abstracts drive discovery, volume inspection, tray control, and acoustic speed management behind domain ports (`DriveDetector`, `DiscInspector`, `TrayController`, `OpticalDrive`, and `AcousticSupervisor`) implemented in `src/infrastructure/optical/`.

---

## 2. Multi-OS Platform Architecture

Platform-specific optical drive detection, tray control, spindown, and speed negotiation are split cleanly across [`src/infrastructure/optical/scsi_controller.rs`](../src/infrastructure/optical/scsi_controller.rs), [`src/infrastructure/optical/disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs), and [`src/infrastructure/optical/platform/`](../src/infrastructure/optical/platform/mod.rs):

```mermaid
graph TD
    Ports["Domain Optical Ports<br/>(DriveDetector / DiscInspector / TrayController / AcousticSupervisor)"]

    subgraph WinImpl["Windows (platform/windows.rs + scsi_controller.rs)"]
        WinDetect["GetLogicalDriveStringsW + GetDriveTypeW (DRIVE_CDROM=5)<br/>GetVolumeInformationW"]
        WinSpeed["CreateFileW('\\.\X:') -> DeviceIoControl(IOCTL_CDROM_SET_SPEED)"]
        WinTray["PowerShell COM Shell.Application InvokeVerb('Eject')"]
    end

    subgraph LinuxImpl["Linux / Unix (platform/unix.rs + scsi_controller.rs)"]
        LinDetect["/sys/block/sr* + /dev/sr0..sr2, /dev/cdrom, /dev/dvd<br/>ISO-9660 Sector 16 PVD (0x8000, 'CD001')"]
        LinSpeed["open(dev, O_RDONLY | O_NONBLOCK) -> ioctl(CDROM_SELECT_SPEED)"]
        LinTray["eject <dev> / eject -t <dev> / eject -i 1 <dev>"]
    end

    subgraph MacImpl["macOS (platform/macos.rs)"]
        MacDetect["/Volumes/*/VIDEO_TS + /dev/disk1..2, /dev/rdisk1..2<br/>ISO-9660 Sector 16 PVD"]
        MacSpeed["Speed ioctl: safe no-op Ok(())"]
        MacTray["drutil tray eject / drutil tray close / drutil poll"]
    end

    Ports -->|cfg(windows)| WinImpl
    Ports -->|cfg(target_os = 'linux')| LinuxImpl
    Ports -->|cfg(target_os = 'macos')| MacImpl
```

### Platform Operation Matrix

| Capability | Windows ([`platform/windows.rs`](../src/infrastructure/optical/platform/windows.rs)) | Linux / Unix ([`platform/unix.rs`](../src/infrastructure/optical/platform/unix.rs)) | macOS ([`platform/macos.rs`](../src/infrastructure/optical/platform/macos.rs)) |
|---|---|---|---|
| **Drive Discovery** | Win32 `GetLogicalDriveStringsW` + `GetDriveTypeW == 5` (fallback `D:\`) | `/sys/block/sr*`, `/dev/sr0..sr2`, `/dev/cdrom`, `/dev/dvd` | `/Volumes/*` (`VIDEO_TS`), `/dev/disk1..2`, `/dev/rdisk1..2` |
| **Volume Label** | Win32 `GetVolumeInformationW` (or `.iso`/`.img` file stem) | Direct read of ISO-9660 Sector 16 PVD at offset `0x8000` (`CD001`) | Direct read of ISO-9660 Sector 16 PVD at offset `0x8000` (`CD001`) |
| **Spindle Speed Control** | `DeviceIoControl` with `IOCTL_CDROM_SET_SPEED` (`0x0002403E`) | `libc::ioctl(fd, CDROM_SELECT_SPEED /* 0x5322 */, target_x)` | No-op returning `Ok(())` |
| **Tray Eject** | PowerShell COM `Shell.Application` `InvokeVerb('Eject')` | `eject <device>` | `drutil tray eject` |
| **Tray Close** | PowerShell COM `Shell.Application` `InvokeVerb('Eject')` | `eject -t <device>` | `drutil tray close` |
| **Drive Spindown** | No-op returning `true` | `eject -i 1 <device>` | `drutil poll` |

---

## 3. OS-Level Spindle Speed Negotiation (`ScsiSpeedController`)

[`ScsiSpeedController`](../src/infrastructure/optical/scsi_controller.rs) implements the [`AcousticSupervisor`](../src/domain/ports/acoustic_supervisor.rs) port:

### 3.1 Windows (`IOCTL_CDROM_SET_SPEED`)
- Opens the raw device path `\\.\<LETTER>:` via `CreateFileW` with `GENERIC_READ | GENERIC_WRITE` (falling back to `GENERIC_READ` if write access is denied).
- Sends `IOCTL_CDROM_SET_SPEED` (`0x0002403E`) with a C-ABI `CdromSetSpeed` payload:
  - `request_type = 0` (`CdromSetSpeed`)
  - `read_speed = (kbps.min(0xFFFF)) as u16` (e.g., `5540` for 4x Silent, `11080` for 8x Balanced, `0xFFFF` for Turbo)
  - `write_speed = 0xFFFF` (default write speed)
  - `rotation_control = 0` (`CdromDefaultRotation`)
- Closes the handle via `CloseHandle`. If opening or `DeviceIoControl` fails (for example on virtual ISO mounts or restricted permissions), errors are silently ignored and `apply_profile` returns `Ok(())`.

### 3.2 Linux (`CDROM_SELECT_SPEED`)
- Opens the optical block device (e.g., `/dev/sr0`) with `O_RDONLY | O_NONBLOCK`.
- Computes the DVD speed multiplier `target_x = (kbps / 1385).max(1) as i32` and calls `libc::ioctl(fd, 0x5322, target_x)`.
- Errors on unsupported drives or virtual files are silently ignored and `apply_profile` returns `Ok(())`.

---

## 4. Optical Drive Acoustic Profiles

Three profiles are defined in [`DriveAcousticProfile`](../src/domain/ports/acoustic_supervisor.rs) and configurable via CLI (`--acoustic-profile`), configuration (`dvd-ripper.toml`: `acoustic_profile`), or the Web Dashboard / REST API (`POST /api/acoustic`):

```mermaid
xychart-beta
    title "Target Optical Throughput by Acoustic Profile"
    x-axis ["Silent (4x)", "Balanced (8x)", "Turbo (Max)"]
    y-axis "Target Throughput (MB/s)" 0 --> 25
    bar [5.5, 11.1, 22.1]
```

| Profile | Accepted Aliases | Target Read Speed (`target_dvd_read_kbps`) | Typical Use Case |
|---|---|---|---|
| **`silent`** | `quiet`, `4x` | `5,540 KB/s` (~4x DVD) | Living rooms, bedrooms, overnight headless servers, marginal/vibrating discs |
| **`balanced`** *(Default)* | `standard`, `normal`, `8x` | `11,080 KB/s` (~8x DVD) | Standard daytime desktop and homelab ripping |
| **`turbo`** | `max`, `fast`, `16x` | `0xFFFF` (maximum drive capability) | Server racks and high-throughput archival ingestion |

*(Reference rate: 1x DVD = 1,385 KB/s.)*

---

## 5. Laser Pickup Unit (OPU) Thermal Cool-Down Guard

[`ScsiSpeedController::handle_read_error_thermal_rest`](../src/infrastructure/optical/scsi_controller.rs) provides a progressive cool-down sleep helper to protect optical focus coils during sustained read-error bursts:

- **Below threshold** (`consecutive_errors < 20`): returns `0` ms immediately (no pause).
- **At or above threshold** (`consecutive_errors >= 20`): sleeps for:

$$\Delta t_{\text{rest}} = \min\!\left(\left\lfloor\frac{\text{consecutive\_errors}}{20}\right\rfloor,\; 5\right) \times 200\text{ ms}$$

This steps cleanly from `200 ms` (20–39 errors) up to a hard cap of `1000 ms` (100+ errors).

> **Implementation Note**: `handle_read_error_thermal_rest` is implemented on `ScsiSpeedController` (`AcousticSupervisor`) and covered by unit tests, and is available to library consumers; the built-in `native_cell_extractor.rs` and `iso_archiver.rs` loops currently rely on short-circuit sector skipping, 8-block bailout, and multi-pass `--sector-retries` rather than invoking `handle_read_error_thermal_rest` directly.

For additional details on acoustic control and REST endpoints, see [`ACOUSTIC_AND_THERMAL_MANAGEMENT.md`](ACOUSTIC_AND_THERMAL_MANAGEMENT.md). For 1:1 raw ISO dumping and `ddrescue`-style sector recovery, see [`ISO_ARCHIVAL_AND_SECTOR_RESCUE.md`](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md).
