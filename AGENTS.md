# AGENTS.md — Hez (formerly Hezflix)

Guide for coding agents working in `E:\Documents\hezflix`.

## Project Overview

**Hez** is a lightweight native desktop app-of-apps shell written in Rust (`tao` + `wry`) with a C++17 hostname ad-filter engine (`native/hezfilter`) and a single self-contained HTML/CSS/JS shell UI (`ui/shell.html`).

On Windows, the **Music** app embeds the native Rust YouTube Music client **Aeri** (`ytm-rs.exe`, from `https://github.com/grapedjuice/ytm-rs`) located at `resources/music/ytm-rs.exe` directly inside Hez's content area via Win32 `SetParent`.

## Toolchain Paths (Windows — Use `E:\`, NOT `C:\`)

Drive `C:\` has limited free space. Rust, Cargo, and MinGW-w64 live on `E:\`. Always set these environment variables in PowerShell before running `cargo` or `rustc`:

```powershell
$env:RUSTUP_HOME = "E:\rustup-home"
$env:CARGO_HOME  = "E:\cargo-home"
$env:PATH        = "E:\cargo-home\bin;E:\w64devkit\bin;$env:PATH"
```

- `RUSTUP_HOME`: `E:\rustup-home`
- `CARGO_HOME`: `E:\cargo-home`
- `w64devkit` (`g++`, `windres`): `E:\w64devkit\bin`
- Repo root: `E:\Documents\hezflix`

## Common Commands

```powershell
# Run tests (includes real C++17 filter engine tests)
cargo test -p hez-core

# Development build & run (console + devtools enabled)
cargo run -p hezflix-windows

# Release build & portable Windows package -> dist\windows\hez.exe
.\scripts\package-windows.ps1

# Debug logs
$env:HEZFLIX_DEBUG = "1"
.\dist\windows\hez.exe
```

## Directory Layout

- `core/` — shared Rust crate (`hez-core`): catalog, settings, paths, C++ filter FFI, scripts, host window/IPC, Windows native app embedding (`core/src/host/native_win.rs`).
- `windows/` — thin Windows binary crate (`hezflix-windows`, outputs `hez.exe`), `build.rs` embeds `assets/icons/hezflix.ico` + `hezflix.manifest` (PerMonitorV2 DPI awareness) via `windres`.
- `apple/`, `linux/` — thin macOS / Linux crates (excluded from default workspace build).
- `native/hezfilter/` — C++17 hostname filter engine compiled by `core/build.rs`.
- `ui/shell.html` — single-file Aeri-inspired glassmorphic animated shell UI (Home, Settings, Command Palette, quick audio controls, native Music notices).
- `apps/` — bundled `catalog.json`, `bundled-filters.txt`, and SVG icons (`youtube.svg`, `nflix.svg`, `tim-streams.svg`, `music.svg`).
- `assets/icons/` — Hez app icons (`hezflix.ico` multi-size, `hezflix-256.png`, `hezflix-64.rgba` raw window icon, `hezflix-animated.svg`).
- `resources/music/` — portable native Aeri (`ytm-rs.exe`) + `portable.txt` + `data/` (settings/cache stored on `E:\`, not `C:\`).
- `resources/extensions/` — optional unpacked Chromium MV3 extensions (e.g. uBlock Origin Lite). **Only** extension folders containing `manifest.json` may live inside `resources/extensions/`.
- `scripts/` — PowerShell helpers (`setup.ps1`, `dev.ps1`, `package-windows.ps1`, `fetch-ublock-lite.ps1`).

## Key Architecture Rules

1. **No URLs in the UI**: Show app names and status labels only — never display raw URLs or hostnames in the titlebar, Home cards, Settings, or Command Palette.
2. **Overlay rule**: Native child webviews and embedded native HWNDs always draw above the shell HTML. Any shell modal/overlay (Command Palette, Settings, titlebar volume popover) **must** send `{ type: "overlay", open: true }` when opening and `false` when closing.
3. **DPI & resolution**: `core/src/host/mod.rs` converts CSS logical pixels from `ui/shell.html` into physical pixels using `window.scale_factor()` clamped to `window.inner_size()`, matching `full_rect(&window)` and `hezflix.manifest` (`PerMonitorV2`).
4. **Cookies & clean shutdown**: Each app uses an isolated WebView2 profile (`%APPDATA%\Hez\apps\<id>\data`, or legacy `%APPDATA%\Hezflix` if it already exists). `host.shutdown()` **must** drop all webviews/contexts and close native child processes before `ControlFlow::Exit` so WebView2 flushes cookies cleanly.
5. **Background apps & red dot**: Rail icons show a red dot on the top-right corner when running in the background (`keep` mode) and pulse when playing media; in `pause` mode switching away calls `window.__hezSetPaused(true)`.
6. **Per-app audio**: Controlled in-page via `window.__hezSetAudio(vol01, muted)` (HTMLMediaElement + Web Audio `GainNode`) and natively via `ICoreWebView2_8::SetIsMuted` on Windows. Native Aeri syncs `appearance`, `custom_accent`, and `volume` to `resources/music/data/app.ron`.
7. **After compiling**: Clean up unnecessary temporary/cache files in `C:\` (such as `$env:TEMP` scratch leftovers) without deleting user data.
