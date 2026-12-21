# Roadmap

## Done in this scaffold

- [x] Rust workspace, shared `core` crate, three thin platform binaries
- [x] Frameless window + Discord-style shell UI: left rail + full-width content (Home grid, no
      links panel), app cards, command palette with Home and app entries
- [x] Home as the launch view; rail Home button hides the active webview and returns to the grid
- [x] One child webview per app, created lazily, hidden/shown on switch
- [x] Per-app isolated webview profiles
- [x] Layout handshake so native webviews track the CSS content area
- [x] Right-click disabled (native flag on Windows, injected JS elsewhere)
- [x] `fallbackUrl` (tried once on initial load failure) + in-shell load-error view with retry
- [x] `lockDomain` allowlist covers primary, fallback and `extraHosts`
- [x] Bundled catalog: YouTube, Nflix (`nflixtv.eu` → fallback `nflixtv.org`) and TimStreams,
      with custom SVG icons (`iconUrl`) served by the shell
- [x] C++17 filter engine over a C ABI: hostname matching + WebKit rule JSON
- [x] Filter list download/cache/compile pipeline
- [x] uBO Lite extension loading on Windows (when the folder is present)
- [x] Settings + catalog persistence, editable JSON, `HEZFLIX_HOME` override
- [x] Landing page with per-platform download cards
- [x] **Built and verified on Windows** — Rust 1.100 GNU host + w64devkit g++ 16.2
      (`cargo build -p hezflix-windows`, `cargo test -p hez-core`: 10 tests pass).
      Home grid, rail + palette navigation, Nflix fallback and the load-error view
      are verified; uBO Lite's service worker is active in app profiles, the guard
      blocks requests and the stats card updates (93,002 hosts after the remote refresh).

## Next, in rough priority order

1. **WebResourceRequested gate on Windows.** `wry::WebViewExtWindows::webview()`
   gives `ICoreWebView2`; add a `WebResourceRequested` handler that cancels
   blocked hosts before the network, not just before the DOM. Today the C++
   engine reaches pages only through the injected guard script.
2. **Cross-platform load-failure hooks.** `fallbackUrl` and the in-shell error
   view are driven by WebView2's `NavigationCompleted` event on Windows. Add
   `WKNavigationDelegate` / WebKitGTK `load-failed` equivalents for macOS and
   Linux.
3. **macOS rule list wiring.** `FilterService::webkit_rules_json()` already emits
   the right JSON; it needs `WKUserContentController::add_content_rule_list`
   through `objc2`/`objc2-web-kit`.
4. **Linux rule list wiring.** Same JSON through
   `WebKitUserContentFilterStore`. Also needs the GTK `Fixed` container path so
   child webviews work on Wayland.
5. **Verify macOS and Linux crates** on those machines (`apple/` and `linux/`
   have never been compiled here).
6. **Installer.** `scripts/package-windows.ps1` produces a portable folder;
   wrap it in NSIS or WiX. macOS needs a `.app` bundle + codesign step.
7. **Popups.** `window.open` currently opens an unmanaged OS window. Route it to
   a small in-app overlay webview so OAuth flows keep the app's chrome.
8. **Automatic favicons.** Icons are currently bundled SVGs (`iconUrl`, e.g. Nflix and
   TimStreams) or catalog emoji. Fetch `https://<host>/favicon.ico` and cache it for apps without
   a bundled icon, falling back to the emoji.
9. **Auto-update.** Check the website's `latest.json` on launch.
10. **Per-app ad-block overrides.** Some apps (YouTube) behave better with the
   guard script relaxed.

## Known tradeoffs

- **No Chrome extensions outside Windows.** WebKit's webviews have no extension
  API. The built-in engine is the answer there, and it is hostname-level only.
- **Filter rules are simplified.** Narrow `$`-option rules are skipped, so a few
  ads that uBO would catch still load on macOS/Linux.
- **Frameless window** means no Windows Snap Layouts on the maximize button.
  Restoring native decorations is a one-line change in `core/src/host/mod.rs`.
- **Shell overlays hide the active app.** Child webviews are native views above the
  shell, so the command palette temporarily hides the active webview and takes
  focus (`Cmd::Overlay`), and toasts live over the sidebar instead of the content
  area. Anything new in the shell must follow the same rule.
