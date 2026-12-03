# Cadence-Aware 3:2 Pulldown (IVTC) Guide - `dvd-ripper`

`dvd-ripper` provides a **Cadence-Aware 3:2 Pulldown Inverse Telecine (IVTC)** domain heuristic ([`src/domain/heuristics/telecine.rs`](../src/domain/heuristics/telecine.rs)), an FFmpeg `idet` probe adapter ([`src/infrastructure/ffmpeg/ivtc_detector.rs`](../src/infrastructure/ffmpeg/ivtc_detector.rs)), and an encoding pipeline IVTC filter stage ([`src/infrastructure/ffmpeg/pipeline.rs`](../src/infrastructure/ffmpeg/pipeline.rs)).

---

## 1. Background: The 24p vs. 29.97i Dilemma

Theatrical films are mastered at **23.976 / 24 fps**, while NTSC DVD-Video broadcasts at **29.97 fps (59.94 fields/s)**. To bridge the two rates, studios apply **3:2 Pulldown**:

```text
Film Frames (24 fps):      |    A    |    B    |    C    |    D    |
NTSC Fields (60 fields/s): | A_t A_b | B_t B_b | B_t C_b | C_t D_b | D_t D_b |
Fields per Film Frame:     |    2    |    3    |    2    |    3    |
```

Four film frames are distributed across five video frames (10 fields). Two of every five frames (~40%) combine fields from different moments in time, producing horizontal combing artifacts on motion.

---

## 2. Five `VideoCadence` Classifications

[`CadenceAnalyzer::classify`](../src/domain/heuristics/telecine.rs) inspects [`TelecineMetrics`](../src/domain/heuristics/telecine.rs) and classifies video into **five** variants of `VideoCadence`:

| Priority | `VideoCadence` Variant | Classification Rule (`CadenceAnalyzer::classify`) | `CadenceAnalyzer::recommend_filter` Output | Target FPS |
|---|---|---|---|---|
| 1 | **`SoftTelecine { rff_ratio }`** | `rff_ratio >= 0.30` (`>= 30%` Repeat First Field flags) | `fps=24000/1001` | `24000/1001` |
| 2 | **`Progressive`** | `(sequence_progressive && combed_ratio < 0.08)` or `combed_ratio < 0.04` | `None` *(bypass filters)* | `None` |
| 3 | **`HardTelecine { field_order, confidence }`** | NTSC rate (`29.97` or `30.0 ± 0.1` fps) and `0.25 <= combed_ratio < 0.65` | `fieldmatch=order=<tff\|bff>:mode=pc:combmatch=full,decimate=cycle=5` | `24000/1001` |
| 4 | **`Interlaced { field_order }`** | `combed_ratio >= 0.65` | `bwdif=mode=send_frame:parity=<tff\|bff\|auto>:deint=all` *(or `yadif` / `w3fdif=filter=complex`)* | `None` |
| 5 | **`MixedCadence { interlaced_ratio }`** | All remaining hybrid streams (e.g., 24p film with 60i credits or hybrid anime) | `fieldmatch=mode=pc:combmatch=full:combpel=80,decimate=cycle=5` | `24000/1001` |

### `TelecineMetrics` Fields
```rust
pub struct TelecineMetrics {
    pub total_frames: u64,
    pub rff_frames: u64,
    pub combed_frames: u64,
    pub reported_field_order: FieldOrder, // TopFieldFirst | BottomFieldFirst | Progressive | Unknown
    pub frame_rate: f64,
    pub sequence_progressive: bool,
}
```
Helper methods: `frame_ratio(count)`, `rff_ratio()`, and `combed_ratio()`.

---

## 3. Cadence Detection vs. Encoding Pipeline Filter Chain

It is important to distinguish the two ways IVTC is exposed in `dvd-ripper`:

### 3.1 Programmatic Cadence Analysis (`IvtcDetector` + `CadenceAnalyzer`)
[`IvtcDetector::probe_cadence`](../src/infrastructure/ffmpeg/ivtc_detector.rs) runs a short FFmpeg `-vf idet` probe (skipping the first 30 seconds via `-ss 30`), parses stderr lines (`Repeated fields:` and `Multi frame detection:`) via `parse_idet_output`, classifies the cadence, and calls `CadenceAnalyzer::recommend_filter`:

```mermaid
graph TD
    Src[Video Source] --> Probe["IvtcDetector::probe_cadence() (ffmpeg -vf idet)"]
    Probe --> Parser["parse_idet_output()"]
    Parser --> Metrics["TelecineMetrics<br/>(total_frames, rff_frames, combed_frames,<br/>reported_field_order, frame_rate, sequence_progressive)"]
    Metrics --> Classify["CadenceAnalyzer::classify()"]
    Classify --> Cadence{"VideoCadence (5 variants)"}
    Cadence -->|SoftTelecine| Soft["fps=24000/1001"]
    Cadence -->|HardTelecine| Hard["fieldmatch=order=<tff|bff>:mode=pc:combmatch=full,decimate=cycle=5"]
    Cadence -->|Interlaced| Inter["bwdif / yadif (parity=<tff|bff|auto>) or w3fdif"]
    Cadence -->|MixedCadence| Mixed["fieldmatch=mode=pc:combmatch=full:combpel=80,decimate=cycle=5"]
    Cadence -->|Progressive| Prog["None (bypass filters)"]
```

Notice that `CadenceAnalyzer::recommend_filter` emits explicit field order (`order=tff` or `order=bff`) for `HardTelecine` and explicit parity (`parity=tff`, `parity=bff`, or `parity=auto`) for `Interlaced`.

### 3.2 CLI / GUI `--detelecine` (`--ivtc`) Encoding Pipeline Filter
When `--detelecine` (or its alias `--ivtc`) is enabled on a rip job, [`VideoFilterContributor`](../src/infrastructure/ffmpeg/pipeline.rs) inserts a universal static IVTC filter graph with automatic field-order detection and combed-frame post-deinterlacing:

```text
fieldmatch=order=auto:mode=pc:combmatch=full,yadif=deint=interlaced,decimate=cycle=5
```

- `fieldmatch=order=auto:mode=pc:combmatch=full`: Pairs fields automatically without requiring a pre-pass probe.
- `yadif=deint=interlaced`: Cleans up any residual combed frames (such as mixed-cadence edits or interlaced credits) while leaving matched progressive frames untouched.
- `decimate=cycle=5`: Drops the 1 duplicate frame in every 5-frame cycle to restore smooth 23.976 fps playback.
- When `detelecine` is enabled, it takes precedence over the standard `--deinterlace` filter in `VideoFilterContributor`.

See [`PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md`](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md) for how `detelecine` combines with `--auto-crop`, `--denoise`, and `--tonemap`.

---

## 4. Usage & Configuration

### CLI
```bash
# Enable Inverse Telecine (positional input)
dvd-ripper --cli D:\ --detelecine --transcode --codec hevc

# Equivalent using the --ivtc alias
dvd-ripper --cli D:\ --ivtc --transcode --codec h264
```

### TOML Configuration (`dvd-ripper.toml`)
```toml
# Enable IVTC detelecine
detelecine = true
```

### Desktop GUI
On the **🎬 Rip Disc** tab (in **Advanced** mode under the Pro Video Pipeline controls in [`rip_tab.rs`](../src/gui/tabs/rip_tab.rs)), check **`🎞 Inverse Telecine (IVTC)`**.
