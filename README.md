# Hezflix

A desktop "app-of-apps". Not a browser — a launcher shell that hosts a fixed, curated list of
websites as if they were native apps, with a Discord-style layout:

```
┌──────────────────────────────────────────────────────────────┐
│  titlebar  (back/forward/reload when an app is open)         │
├──────┬───────────────────────────────────────────────────────┤
│ rail │                                                       │
│  ⌂   │   Home grid (app cards)   or   the active site in its │
│  💬  │                                own isolated webview   │
│  ▶   │                                                       │
│  ♪   │                                                       │
└──────┴───────────────────────────────────────────────────────┘
```

No address bar, no tabs, no right-click menus. Hezflix starts on **Home**, a grid of your apps;
click a card or a rail icon and the site opens in its own cookie jar. The Home button at the top of
the rail hides the active view and brings the grid back. `Ctrl+K` jumps to Home or any app.

## Stack

| Layer | Tech | Why |
|---|---|---|
| Shell / host process | **Rust** (`tao` + `wry`) | one event loop, real child webviews, per-app isolation |
| Filter engine | **C++17** (`native/hezfilter`) | fast hostname matcher + WebKit rule-list generator, called over a C ABI |
| UI | HTML/CSS/JS | the Discord look, no framework, no build step |
| Ad blocking | **uBlock Origin Lite** (real extension, Windows) + built-in engine everywhere | see below |
| Landing page | static HTML | `website/` |

## Folders

```
core/       shared Rust crate: catalog, settings, filters, window host, IPC
windows/    Windows binary + resources + packaging
apple/      macOS binary + resources + packaging
linux/      Linux binary + resources + packaging
website/    download / features landing page
native/     C++ filter engine (CMake + plain C ABI)
ui/         the shell UI (single self-contained html)
apps/       catalog.json + icons/ - the list of sites that become "apps"
scripts/    setup, dev, packaging helpers
docs/       architecture + roadmap
```

Only `core/`, `ui/`, `apps/` and `native/` are shared. Each platform folder is a thin binary that
calls `hez_core::host::run(...)` with its own platform defaults, so there is exactly one code path
to maintain.

## Run it (Windows)

Hezflix builds with either Rust toolchain flavor — **MSVC** or **GNU**:

```powershell
# one-time: Rust
winget install Rustlang.Rustup
rustup default stable                  # MSVC host: also install VS Build Tools (Desktop development with C++)
# rustup default stable-x86_64-pc-windows-gnu   # GNU host: needs a mingw-w64 g++ (e.g. w64devkit) on PATH

# optional: fetch the real uBO Lite extension
.\scripts\fetch-ublock-lite.ps1

# check the toolchain, then run
.\scripts\setup.ps1
cargo run -p hezflix-windows

# filter engine tests (exercises the real C++ code)
cargo test -p hez-core
```

The only build-time requirement beyond Rust is a C++17 compiler for `native/hezfilter`: MSVC
Build Tools, or `g++` from w64devkit/MinGW for the GNU host.

If rustup and cargo live outside your user profile, set `RUSTUP_HOME` and `CARGO_HOME` to those
folders and put `<cargo-home>\bin` and (for the GNU host) `w64devkit\bin` on `PATH` before running
cargo. For example:

```powershell
$env:RUSTUP_HOME = "E:\rustup-home"; $env:CARGO_HOME = "E:\cargo-home"
$env:PATH = "E:\cargo-home\bin;E:\w64devkit\bin;$env:PATH"
```

## Adding an app

Everything lives in `apps/catalog.json`:

```json
{
  "id": "nflix",
  "name": "Nflix",
  "url": "https://nflixtv.eu",
  "fallbackUrl": "https://nflixtv.org",
  "icon": "N",
  "iconUrl": "icons/nflix.svg",
  "accent": "#e50914",
  "lockDomain": false,
  "extraHosts": ["nflixtv.org"]
}
```

The bundled catalog ships with YouTube, Nflix and TimStreams. Each app is a single site — there are
no channels or sub-links. Optional fields:

- `fallbackUrl` — loaded once if the initial load of `url` fails; if that also fails (or there is
  none) the shell shows an error view with **Try again** and **Back to Home**.
- `iconUrl` — path to a bundled SVG/PNG icon served by the shell (`apps/icons/`), used in the rail,
  Home cards and palette. Falls back to the `icon` glyph (or first letter) if missing.
- `lockDomain` — restricts navigation to the app's own hosts (primary, fallback and `extraHosts`,
  subdomains included).
- `extraHosts` — additional hosts allowed when `lockDomain` is on.

Bundled icon files are compiled into the binary and served at `hez://app/icons/<name>` — see
`core/src/lib.rs` and the custom-protocol handler in `core/src/host/mod.rs` when adding a new one.

On first launch the catalog is copied to `%APPDATA%\Hezflix\catalog.json`, so you can also edit it
without rebuilding.

## Ad blocking

Three layers, best-effort per platform:

1. **uBO Lite as a real extension** — Windows only. WebView2 can load unpacked MV3 extensions, so
   `resources/extensions/ublock-origin-lite/` is loaded into every app profile when present
   (`scripts/fetch-ublock-lite.ps1` installs it). Only extension folders may live in
   `resources/extensions/`; see `resources/README.md`.
2. **Built-in engine** (`native/hezfilter`) — parses EasyList / EasyPrivacy / uBO lists (cached
   for a week, ~93k blocked hosts) and blocks by hostname. Works on all three platforms.
3. **WebKit rule lists** — `hez_filter_webkit_rules_json()` emits the JSON format used by both
   `WKContentRuleList` (macOS) and `WebKitUserContentFilter` (Linux). The generator is tested;
   wiring it into the macOS/Linux webviews is still on the roadmap.

On every platform, app webviews also receive an injected guard script built from the engine's host
list (fetch/XHR/beacon/element sources + context-menu suppression); that is what currently blocks
and counts requests in the UI. See `docs/ROADMAP.md` for the native request-gate work.

## Status

Windows build compiles and runs (verified end-to-end with Rust 1.100 GNU host + w64devkit): Home
grid, rail navigation, command palette (Home + apps), fallback URL and error view all work; the
bundled Nflix, TimStreams and YouTube apps use custom SVG icons, Nflix loads in its isolated view,
uBO Lite service worker is active, the guard blocks requests and updates the stats card; the
`fallbackUrl` / load-error detection hook is currently Windows-only.
Diagnostics: set `HEZFLIX_DEBUG=1` for stderr logs. macOS and Linux crates are written but have not
been compiled on those machines yet.
