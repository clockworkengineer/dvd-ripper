# Optical Drive Acoustic & Thermal Management Guide - `dvd-ripper`

`dvd-ripper` includes an **Optical Drive Acoustic & Thermal Supervisor** ([`scsi_controller.rs`](../src/infrastructure/optical/scsi_controller.rs) and [`acoustic_supervisor.rs`](../src/domain/ports/acoustic_supervisor.rs)) to negotiate optical spindle speed via OS IOCTLs and provide a progressive laser focus-coil cool-down helper for read-error bursts.

---

## 1. The Optical Noise & Thermal Challenge

Optical DVD drives operating at maximum CAV/CLV speeds (16x+) can spin above 9,000 RPM, creating:
1. **Acoustic Noise**: Loud aerodynamic turbulence and chassis vibration unsuitable for living rooms, offices, or quiet homelab shelves.
2. **Mechanical Strain**: Slightly unbalanced or scratched discs suffer higher tracking jitter at maximum rotational speed; stepping down to 4x (`silent`) often improves readability on marginal media.
3. **Focus-Coil Thermal Load**: Repeated focus/tracking retries over severely scratched sectors heat the optical pickup unit (OPU) actuator coils.

---

## 2. Acoustic Profiles (`DriveAcousticProfile`)

Three acoustic profiles are defined in [`src/domain/ports/acoustic_supervisor.rs`](../src/domain/ports/acoustic_supervisor.rs):

| Profile | Accepted Aliases | Target Read Speed (`target_dvd_read_kbps`) | Display Label | Primary Use Case |
|---|---|---|---|---|
| **`silent`** | `quiet`, `4x` | `5,540 KB/s` (~4x DVD) | `Silent (4x Whisper-Quiet)` | Living rooms, quiet homelabs, overnight batch jobs, scratched discs |
| **`balanced`** *(Default)* | `standard`, `normal`, `8x` | `11,080 KB/s` (~8x DVD) | `Balanced (8x Standard)` | Standard day-to-day ripping |
| **`turbo`** | `max`, `fast`, `16x` | `0xFFFF` (max drive speed) | `Turbo (Maximum Speed)` | Server racks and fast archival ingest |

*(Reference: 1x DVD speed = 1,385 KB/s.)*

---

## 3. OS-Level Speed Negotiation (`ScsiSpeedController::apply_profile`)

### Windows Implementation (`IOCTL_CDROM_SET_SPEED`)
On Windows, `ScsiSpeedController` formats the raw volume device path (`\\.\<LETTER>:`) and opens it via `CreateFileW` with `GENERIC_READ | GENERIC_WRITE` (falling back to `GENERIC_READ` if write access is unavailable). It then issues `DeviceIoControl` with `IOCTL_CDROM_SET_SPEED` (`0x0002403E`):

```rust
#[repr(C)]
struct CdromSetSpeed {
    request_type: u32,      // 0 = CdromSetSpeed
    read_speed: u16,        // (kbps.min(0xFFFF)) as u16 (e.g., 5540 for 4x)
    write_speed: u16,       // 0xFFFF = default write speed
    rotation_control: u32,  // 0 = CdromDefaultRotation
}
```

- When `DeviceIoControl` succeeds, the supervisor logs `[Optical Supervisor] Applied acoustic profile '...' (Target: ... KB/s) to drive <X>:`.
- If opening the device or `DeviceIoControl` fails (for example on mounted `.iso` virtual drives or restricted permissions), errors are silently ignored and `apply_profile` returns `Ok(())` so ripping is never interrupted.

### Linux Implementation (`CDROM_SELECT_SPEED`)
On Linux, `ScsiSpeedController` opens the optical device node (e.g., `/dev/sr0`) with `O_RDONLY | O_NONBLOCK`, calculates `target_x = (kbps / 1385).max(1) as i32`, and invokes:

```rust
const CDROM_SELECT_SPEED: u64 = 0x5322;
libc::ioctl(file.as_raw_fd(), CDROM_SELECT_SPEED as _, target_x);
```

*(Speed negotiation on Linux uses `libc::ioctl` directly and does not spawn any external CLI utilities.)*

### macOS & Other Platforms
On non-Windows / non-Linux targets (including macOS), `apply_profile` is a safe no-op returning `Ok(())`.

---

## 4. Laser Focus-Coil Thermal Cool-Down (`handle_read_error_thermal_rest`)

[`ScsiSpeedController::handle_read_error_thermal_rest`](../src/infrastructure/optical/scsi_controller.rs) implements a progressive sleep interval based on the consecutive read error count:

```mermaid
flowchart TD
    ErrCount["consecutive_errors"] --> Check{"consecutive_errors >= 20?"}
    Check -- No --> Zero["Return 0 ms (no pause)"]
    Check -- Yes --> Formula["multiplier = (consecutive_errors / 20).min(5)<br/>pause_ms = multiplier * 200"]
    Formula --> Sleep["std::thread::sleep(pause_ms)<br/>(200ms, 400ms, 600ms, 800ms, or 1000ms cap)"]
```

Exact pause calculation:

$$\text{pause\_ms} = \begin{cases} 0 & \text{if } \text{errors} < 20 \\ \min\!\left(\left\lfloor\frac{\text{errors}}{20}\right\rfloor,\; 5\right) \times 200 & \text{if } \text{errors} \ge 20 \end{cases}$$

| Consecutive Errors | Cool-Down Pause |
|---|---|
| `0 – 19` | `0 ms` |
| `20 – 39` | `200 ms` |
| `40 – 59` | `400 ms` |
| `60 – 79` | `600 ms` |
| `80 – 99` | `800 ms` |
| `100+` | `1,000 ms` *(capped)* |

> **Current Wiring Status**: `handle_read_error_thermal_rest` is implemented on `ScsiSpeedController` (`AcousticSupervisor` port) and unit-tested for library callers, but is **not yet wired** into the built-in sector read loops of `native_cell_extractor.rs` or `iso_archiver.rs` (which currently use 2-sector short-circuit skipping, 8-block bailout, and multi-pass `--sector-retries`).

---

## 5. User Configuration & Remote Control

### CLI
```bash
# Whisper-quiet living-room rip (positional input)
dvd-ripper --cli D:\ --acoustic-profile silent

# Max-speed archival rip on Linux
dvd-ripper --cli /dev/sr0 --acoustic-profile turbo
```

### TOML Configuration (`dvd-ripper.toml`)
```toml
# Persistent default acoustic profile: "silent", "balanced", or "turbo"
acoustic_profile = "silent"
```

### Web Dashboard & REST API
In headless daemon/appliance mode (`--daemon`), acoustic profiles can be switched live without restarting via the **Web Dashboard** (**Drive Acoustic Profile** buttons: `Silent`, `Balanced`, `Turbo`) or directly via REST:

```http
POST /api/acoustic?profile=silent&drive=D:
```

**Response (`200 OK`)**:
```json
{
  "success": true,
  "profile": "silent",
  "drive": "D:",
  "message": "Drive acoustic profile set to silent"
}
```

*(Note: Acoustic profile selection is exposed via CLI, `dvd-ripper.toml`, the Web Dashboard, and `POST /api/acoustic`; it is not currently a widget in the Desktop GUI.)*
