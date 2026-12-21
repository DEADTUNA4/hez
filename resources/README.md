# resources

Runtime data shipped next to the binary.

```
resources/
└── extensions/              <- passed to WebView2 as the extensions folder
    └── ublock-origin-lite/  <- one folder per extension
        └── manifest.json
```

## Rules for `resources/extensions/`

- **Only extension folders belong in `extensions/`.** No README, no zip, no
  `.gitkeep`. wry hands *every* entry in that folder to
  `ICoreWebView2Profile::AddBrowserExtension`, and a single stray file makes
  view creation fail. `paths::extensions_ready()` enforces this: if anything in
  the folder is not an unpacked extension, Hezflix silently skips extension
  loading and runs on the built-in blocker only.
- Extensions only load on **Windows** (WebView2). macOS and Linux system
  webviews have no Chrome extension support; there the C++ filter engine is the
  blocker.

## Installing uBlock Origin Lite

```powershell
.\scripts\fetch-ublock-lite.ps1
```

Downloads the latest `uBOLite_*.chromium.zip` release from
`uBlockOrigin/uBOL-home` and unpacks it into `extensions/ublock-origin-lite/`.
Restart Hezflix afterwards.

With `HEZFLIX_DEBUG=1` the app prints `extensions enabled from …` when the
folder passes the check.
