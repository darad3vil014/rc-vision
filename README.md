# RCVision

A native, high-performance CCTV surveillance and IP camera management desktop application built in Rust using **eframe** (`egui` + `wgpu`) and **GStreamer**.

Designed primarily for modern Linux desktops (**Pop!_OS / COSMIC Desktop**, GNOME, KDE Plasma over Wayland and X11) with cross-platform support prepared for **Windows x86-64**.

---

## Key Features

### Live View Workspace
- **Flexible Layouts (up to 16 feeds):** `1x1`, `2x2`, `3x3`, `4x4`, `1+5`, `1+7`, and custom `Rows x Cols` grids.
- **Drag-and-Drop Camera Matrix:** Drag channels from the collapsible sidebar directly into viewing tiles or swap slots live.
- **Focus & Stream Switching:** Double-click or toggle maximize on any camera tile with optional automatic upgrade from Sub Stream to Main Stream.
- **Digital Zoom & Pan:** Hardware shader UV cropping for smooth digital zoom and drag panning inside any tile.
- **Snapshots & Local Recording:** Export PNG/JPEG snapshots and record H.264/H.265/AAC RTSP streams to MP4 without transcoding.
- **Audio & Aspect Ratio:** Toggle camera audio monitoring and switch aspect ratio handling per workspace.

### High-Efficiency Video Engine
- **GPU YUV-to-RGB Shader:** Uploads planar `NV12`, `I420`, or `RGBA` frames straight to `wgpu` textures with BT.601, BT.709, and BT.2020 colorimetry selection—zero CPU colorspace conversion.
- **Contrast Adaptive Sharpening (CAS):** Noise-gated GPU luma sharpening improves plate, face, and text clarity on compressed CCTV feeds without amplifying low-light grain.
- **Hardware Decode Priority:** Supports **VA-API** (Intel / AMD) and **NVIDIA NVDEC** (`vah264dec`, `vaapih264dec`, `nvh264dec`, HEVC equivalents) with automatic software fallback (`avdec_h264`, `openh264dec`, `avdec_h265`, `jpegdec`).
- **Adaptive Buffering & Reconnect:** Configurable jitter buffer, RTSP transport (`Auto`, `TCP`, `UDP`), connection timeout, and exponential backoff recovery.

### Automatic Discovery & Multi-Vendor DVR/NVR Support
- **Zero-Touch Discovery:** ONVIF **WS-Discovery**, **mDNS**, and rate-limited local subnet probing across detected network interfaces, plus manual IP/hostname/RTSP addition.
- **Multi-Channel Enumeration:** Properly enumerates all active channels on DVRs and NVRs (not just channel 1).
- **Vendor Adapters:** Supports **Dahua**, **CP Plus**, **Hikvision**, **HiLook**, **Uniview**, **Axis**, **Reolink**, **Bosch**, **Generic ONVIF**, and **Generic RTSP**.
- **Safe Authentication:** Supports RFC 2617/7616 HTTP Digest (`MD5` and `SHA-256`) and ONVIF WS-Security without password guessing or authentication bypasses.

### Device Fleet & Remote ONVIF Configuration
- **Device & Group Organization:** Favorite cameras, custom groups, channel renaming, JSON device import/export, and automatic session persistence.
- **Capability-Gated Inspector:** Configure supported device identity, network interface (IP/gateway/DNS), video stream resolution/FPS/bitrate/codec, imaging (brightness/contrast/saturation), NTP time sync, and reboot with confirmation.

### Native Desktop & Security
- **Typography & Themes:** Bundled **Inter** fonts with **Obsidian Dark**, **Studio Light**, and automatic **System** theme detection.
- **Credential Vault:** Uses Linux **Secret Service** (D-Bus) with an AES-256-GCM encrypted fallback vault (`credentials.enc`). Passwords are never logged or stored in plaintext.

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `1` – `4` | Switch Live View layout (`1x1`, `2x2`, `3x3`, `4x4`) |
| `Ctrl+D` | Open Network & Manual Discovery modal |
| `F11` | Toggle application fullscreen |
| `Esc` | Exit maximized camera slot, or exit fullscreen |

---

## Building from Source

### 1. System Prerequisites (Linux — Pop!_OS / Ubuntu / Debian)

Install Rust **1.95+** alongside GStreamer and desktop integration development libraries:

```bash
sudo apt-get update
sudo apt-get install -y \
  pkg-config \
  libsqlite3-dev \
  libdbus-1-dev \
  libssl-dev \
  libwayland-dev \
  libxkbcommon-dev \
  libvulkan1 \
  libgl1 \
  libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev \
  libgstreamer-plugins-good1.0-dev \
  libgstreamer-plugins-bad1.0-dev \
  gstreamer1.0-plugins-base \
  gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad \
  gstreamer1.0-libav \
  gstreamer1.0-vaapi
```

### 2. Run & Verify Locally

```bash
# Run in release mode
cargo run --release

# Verify code formatting, lints, and tests
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --tests
```

### 3. Linux Desktop Installation (Optional)

When using the packaged bundle (`dist/rc-vision-linux-x86_64/`), run:

```bash
./install.sh
```

This installs `rc-vision-app` to `~/.local/bin`, application icons (`256x256` PNG and scalable SVG) to `~/.local/share/icons/hicolor`, and the `.desktop` entry to `~/.local/share/applications`.

---

## Building on Windows (MSVC x86_64)

1. Install **Visual Studio Build Tools** with the Windows 10/11 SDK (`rc.exe` is invoked automatically by `crates/rc-vision-app/build.rs` to embed `assets/rc-vision.rc` and `assets/rc-vision.ico`).
2. Install Rust (`x86_64-pc-windows-msvc`).
3. Install **GStreamer MSVC x86_64** (both Runtime and Development installers) and `pkg-config`, exposing `bin`, `lib`, `include`, and `PKG_CONFIG_PATH`.
4. Build with:

```powershell
cargo build --release --bin rc-vision-app
```

When distributing a portable Windows folder containing `rc-vision-app.exe` alongside GStreamer DLLs and `lib/gstreamer-1.0/*.dll`, RCVision automatically scans the adjacent `lib/gstreamer-1.0` directory at startup.

Pre-built Linux (`rc-vision-linux-x86_64.tar.gz`) and Windows (`rc-vision-windows-x86_64.zip`) release archives are also published on [GitHub Releases](https://github.com/darad3vil014/rc-vision/releases) via `.github/workflows/ci-release.yml`.

---

## Troubleshooting

- **Vulkan / Compositor Issues on Older GPUs:** Force the OpenGL backend with:
  ```bash
  WGPU_BACKEND=gl cargo run --release
  ```
- **GStreamer Decoder Missing:** Inspect available elements using:
  ```bash
  gst-inspect-1.0 | grep -E "va|nv|openh264|avdec_h26"
  ```
- **Self-Signed Camera HTTPS Certificates:** Check **Allow self-signed / untrusted TLS certificate** inside the Discovery or Credentials prompt for local LAN devices.

---

## Architecture

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the workspace crate layout, rendering pipeline, and vendor protocol summary.

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
