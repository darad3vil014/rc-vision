# Contributing to RCVision

Thank you for helping improve RCVision!

## Development Prerequisites

### Linux (Ubuntu / Pop!_OS)

- Rust toolchain (`1.95` or newer) with `rustfmt` and `clippy`
- GStreamer development and plugin packages (`gstreamer1.0`, `base`, `good`, `bad`, `libav`, plus `vaapi` for Intel/AMD hardware decode)
- System libraries: `pkg-config`, `libsqlite3-dev`, `libdbus-1-dev`, `libssl-dev`, `libwayland-dev`, `libxkbcommon-dev`, `libvulkan1`, `libgl1`

### Windows (MSVC)

- Visual Studio Build Tools with Windows 10/11 SDK (`rc.exe` for embedding `assets/rc-vision.rc` and `assets/rc-vision.ico`)
- Rust `x86_64-pc-windows-msvc` toolchain
- GStreamer MSVC x86-64 Runtime & Development installers with `PATH` and `PKG_CONFIG_PATH` / `GSTREAMER_1_0_ROOT_MSVC_X86_64` configured

## Local Quality Checks

Run these before opening a pull request:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --tests
```

If you only need to run the GUI locally in release mode:

```bash
cargo run --release
```

## Architecture & Pull Request Guidelines

- Keep platform-specific APIs isolated inside `crates/rc-vision-platform`.
- Never log, persist in plaintext, or hardcode device passwords or credentials.
- Never implement credential guessing or authentication bypass logic.
- Validate untrusted XML, JSON, SDP, and RTSP payloads cleanly without panicking.
- Keep video decoding, network I/O, and SQLite persistence off the GUI thread.
- Prefer unit tests using `rc-vision-discovery::simulator` or synthetic fixtures rather than depending on physical hardware in CI.

## License

Unless explicitly stated otherwise, any contribution intentionally submitted for inclusion in RCVision is dual-licensed under **MIT OR Apache-2.0**, without additional terms or conditions.
