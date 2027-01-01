# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2027-01-01

### Added
- Native Rust CCTV monitoring and management desktop app (`eframe` / `egui` + `wgpu` + `GStreamer`).
- **Live View workspace:** 1x1, 2x2, 3x3, 4x4, 1+5, 1+7, and custom NxM grids up to 16 simultaneous camera feeds, drag-and-drop assignment, individual camera maximization with optional auto Main Stream upgrade, digital zoom/pan, camera audio toggle, PNG/JPEG snapshots, zero-reencode MP4 passthrough recording, and configurable aspect ratio.
- **GPU Video Engine:** Planar YUV (`NV12`/`I420`/`RGBA`) upload with WGSL BT.601/BT.709/BT.2020 colorimetry selection, Contrast Adaptive Sharpening (CAS), hardware decode priority for VA-API / NVDEC with automatic software fallback, adaptive jitter buffering, and automatic exponential-backoff reconnection.
- **Discovery & Vendor Support:** ONVIF WS-Discovery, mDNS, rate-limited LAN subnet scan, multi-channel DVR/NVR enumeration (up to 64 channels), HTTP Digest auth (MD5 & SHA-256) and ONVIF WS-Security, plus adapters for Hikvision, HiLook, Dahua, CP Plus, Uniview, Axis, Reolink, Bosch, generic ONVIF, and generic RTSP.
- **Device Fleet & Remote Configuration:** Camera groups, favorites, channel renaming, JSON device import/export, session persistence, and capability-gated ONVIF Device/Media/Imaging/Network/NTP/Reboot management.
- **Desktop Integration & Cross-Platform Support:** Obsidian Dark & Studio Light themes with bundled Inter typography, system theme detection, Freedesktop desktop entry & SVG/PNG/ICO icons, Windows resource embedding (`assets/rc-vision.rc`), and bundled SQLite option for Windows MSVC builds.
