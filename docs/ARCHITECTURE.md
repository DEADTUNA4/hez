# Architecture

```
┌────────────────────────────────────────────────────────────────────┐
│ tao event loop (main thread)                                       │
│                                                                    │
│  Window (frameless, resizable)                                     │
│   ├── shell WebView        ui/shell.html served from hez://         │
│   │      └── ipc ──────────────┐                                   │
│   └── app WebView  (1 per app) │                                   │
│          ├── own WebContext ───┼──> %APPDATA%/Hezflix/apps/<id>/data│
│          ├── guard script      │                                   │
│          └── ipc ──────────────┤                                   │
│                                ▼                                   │
│                        EventLoopProxy<UserEvent>                   │
│                                │                                   │
│                          Host::handle(cmd)                         │
└────────────────────────────────────────────────────────────────────┘
```

## Why the proxy indirection

`wry::WebView` is `!Send` and owned by the event loop, so a webview callback cannot
borrow `Host`. Callbacks therefore only clone an `EventLoopProxy<UserEvent>` and
`send_event(...)`. The loop then applies the change with full access to state. No
mutexes, no `Arc<Mutex<Host>>`, no data races.

## Layout handshake

The shell UI is the layout authority. It measures `#content` with a
`ResizeObserver` and posts `{type:"bounds",x,y,w,h}` in CSS pixels. The host stores
that and calls `WebView::set_bounds` with `Position::Logical` / `Size::Logical`, so
DPI scaling is handled by the webview backend, not by us.

This means the CSS and the native webviews can never drift apart: the webview is
always exactly where the `<section id="content">` is. While no app is active (or
while an app's error view is up) the shell paints the Home grid / error view in
that same area. The shell also styles the overlay palette; when it opens, the
host hides the active webview and restores it on close (unless the app is in the
error state).

## Home, fallback URLs and load errors

- Startup `Cmd::Boot` only emits state + stats; no app is auto-opened. The shell
  renders Home from the catalog.
- `Cmd::Home` hides every app webview, clears `active`, and refocuses the shell.
- On Windows, `watch_navigation_windows()` hooks WebView2's `NavigationCompleted`
  and forwards `UserEvent::LoadOk` / `LoadFailed` (ignoring `OPERATION_CANCELED`,
  which is just a superseded navigation).
- `Host::on_load_failed` acts only until the app has loaded successfully once. The
  first failure loads `fallbackUrl` (if any) once; a further failure marks the app
  errored, hides its webview, and emits `UiEvent::LoadError`. The error view's
  "Try again" sends `NavAction::Reload`, which resets the app's load state and
  retries the primary URL.
- `nav::is_allowed` includes the primary host, the fallback host and `extraHosts`
  when `lockDomain` is on.

## Per-app isolation

Each app gets `WebContext::new(Some(paths.app_data(id)))`, which is a separate
WebView2 user-data folder / WKWebsiteDataStore / WebKitWebContext. Cookies, cache
and storage do not leak between apps. `settings.isolateApps = false` makes all apps
share one profile (key `_shared`).

The profile is taken out of the map, used to build the webview, then put back —
the builder needs `&mut WebContext` and the map must keep it alive.

## Ad blocking data flow

```
bundled-filters.txt ──┐
easylist.txt ─────────┤  (downloaded to cache/filters, 7-day TTL)
easyprivacy.txt ──────┼──> collect_lists() ──> RuleEngine::compile (C++)
ublock-filters.txt ───┤                             ├─> hosts_json()      -> in-page guard (all platforms)
ublock-badware.txt ───┘                             ├─> is_blocked(url)   (host API; native request gate pending)
                                                    └─> webkit_rules_json (copied into app data; macOS / Linux wiring pending)
```

`FilterService` compiles the bundled list synchronously at startup so blocking
works on the very first page load, then refreshes remote lists on a background
thread and swaps the engine atomically.

The C++ engine first understands what can be expressed as a hostname: `||host^`,
`|https://host/path`, bare hostnames and hosts-file lines. Only whole-host rules
are accepted — path rules (`||cdn.site.com/ads.js`), narrow options
(`$script,domain=...`), cosmetic rules and regex rules are skipped rather than
approximated, because over-blocking a shared CDN breaks sites and uBO Lite
covers the long tail on Windows.

The injected guard script receives that host list at view creation. Views opened
while the bundled 60-host list is still active are updated afterwards: when the
background worker swaps in the full engine it fires `UserEvent::FiltersReady`,
and the host re-emits stats and calls `window.__hezGuardUpdate(hosts)` in every
existing view.

## Threading

| Thread | Work |
|---|---|
| main | event loop, webviews, IPC |
| `hez-filters` | list download + C++ compile |
| webview backends | their own processes (WebView2 renderer, WebKit web process) |

## Platform differences

| | Windows | macOS | Linux |
|---|---|---|---|
| backend | WebView2 | WKWebView | WebKitGTK |
| extensions | **yes** (uBO Lite) | no | no |
| context menu off | `with_default_context_menus(false)` | injected JS | injected JS |
| native ad blocking | extension + engine | `WKContentRuleList` | `WebKitUserContentFilter` |
| child webviews | HWND child | NSView subview | X11 only |
