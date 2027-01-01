# RCVision Architecture & Stack Overview

## 1. GUI & Video Rendering Stack

RCVision targets native Linux desktop environments (**Pop!_OS / COSMIC Desktop**, GNOME, KDE Plasma) over Wayland and X11, and shares the same Rust codebase for **Windows x86-64 (MSVC)** builds.

### Selected Stack: `eframe` (`egui` + `wgpu`) + `GStreamer`

1. **GUI & Compositor (`eframe` + `wgpu`):**
   - Vulkan primary backend with OpenGL (`WGPU_BACKEND=gl`) fallback and X11/Wayland native surface support.
   - Surface error recovery handles compositor `Outdated`, `Lost`, and `Validation` states with `SurfaceConfig::LOW_LATENCY`.
   - Bundled **Inter** (`Regular`, `Medium`, `SemiBold`) font families with **Obsidian Dark** and **Studio Light** palettes.
2. **Media Engine (`GStreamer`):**
   - Non-blocking GStreamer pipelines execute outside the GUI thread.
   - Hardware decoder rank preference supports **VA-API** (`vah264dec`, `vah265dec`, `vaapih264dec`, `vaapih265dec`) and **NVIDIA NVDEC** (`nvh264dec`, `nvh265dec`) with automatic software fallback (`avdec_h264`, `openh264dec`, `avdec_h265`, `jpegdec`).
   - Supports portable plugin auto-discovery from `<exe_dir>/lib/gstreamer-1.0` for standalone bundles.
3. **Zero-CPU-Conversion GPU Shader Path (`video_renderer.rs`):**
   - `appsink` delivers planar `NV12`, `I420`, or `RGBA` frames into lock-free latest-frame slots.
   - Custom WGSL shader (`egui_wgpu::Callback`) uploads planar textures (`R8` + `Rg8`/`R8`) directly to GPU, performs `BT.601`, `BT.709`, or `BT.2020` YUV->RGB conversion (preserving full/limited range), applies digital zoom/pan UV cropping, and applies noise-gated **Contrast Adaptive Sharpening (CAS)**.

---

## 2. Modular Rust Workspace

```text
crates/
├── rc-vision-app        Desktop GUI (Live View, Devices Fleet & ONVIF Inspector, Settings)
├── rc-vision-core       Domain models (Device, Channel, LayoutPreset, AppSettings), Digest & redaction
├── rc-vision-platform   Cross-platform XDG/AppDirs paths, Secret Service (Linux) + AES-256-GCM vault, system theme
├── rc-vision-storage    SQLite persistence (with bundled SQLite on Windows) & JSON config import/export
├── rc-vision-discovery  Interface detection, WS-Discovery, mDNS, rate-limited LAN probe & test simulator
├── rc-vision-onvif      WS-Security UsernameToken & SOAP Device/Media/Imaging/Network/NTP client
├── rc-vision-vendors    Vendor HTTP API adapters + RFC 2617/7616 HTTP Digest auth
└── rc-vision-media      GStreamer probe, RTSP TCP/UDP/Auto pipeline, passthrough MP4 tee & snapshots
```

### Design Invariants

- **Non-blocking GUI:** Discovery scans, ONVIF/vendor HTTP requests, credential vault operations, and SQLite persistence run asynchronously off the UI thread.
- **No Unnecessary Decoder Instances:** Stream slots map directly to active GStreamer pipelines; maximizing a tile optionally upgrades from Sub Stream to Main Stream cleanly.
- **Zero-Reencode Local Recording:** Local recording tees parsed H.264/H.265/AAC RTP payloads directly to MP4 without software re-encoding.
- **Security by Default:** On Linux, passwords are stored in the OS Secret Service with an AES-256-GCM encrypted local vault fallback (`credentials.enc`). On Windows and macOS, the encrypted fallback vault stores credentials without plaintext leakage.
- **Cross-Platform Platform Crate:** D-Bus crates (`secret-service`, `ashpd`) are strictly `#[cfg(target_os = "linux")]`-gated in `rc-vision-platform`, enabling clean Windows MSVC compilation alongside native resource embedding (`assets/rc-vision.rc` via `crates/rc-vision-app/build.rs`).

---

## 3. Supported Protocols & Vendors

| Vendor / Standard | Protocols | Notes |
| --- | --- | --- |
| **Generic ONVIF** | ONVIF SOAP (WS-Security) + RTSP | Device info, profiles, stream URIs, imaging, network/NTP, reboot |
| **Dahua / CP Plus** | ONVIF + RTSP + HTTP CGI | Multi-channel DVR/NVR enumeration & Digest auth |
| **Hikvision / HiLook** | ONVIF + RTSP + ISAPI | Multi-channel NVR/DVR enumeration & Digest auth |
| **Uniview (UNV)** | ONVIF + RTSP + LAPI | Channel enumeration & device metadata |
| **Axis** | ONVIF + RTSP + VAPIX | Camera discovery & streaming |
| **Reolink** | ONVIF + RTSP + HTTP JSON API | Channel discovery & device info |
| **Bosch** | ONVIF + RTSP + RCP+ | Device metadata & streaming |
| **Generic RTSP** | RTSP/RTP (TCP / UDP / Auto) | Direct URL live monitoring, snapshots, local MP4 recording |
