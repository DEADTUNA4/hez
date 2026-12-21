use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One website (or bundled native Windows companion app) that Hezflix presents as an "app".
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Optional app kind: `None` / `"web"` for webview apps, `"native"` for a bundled native app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Executable filename for native apps (e.g. `ytm-rs.exe` under `resources/music/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_exe: Option<String>,
    /// Alternate URL loaded once when the initial load of `url` fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_url: Option<String>,
    /// Emoji or single glyph shown when there is no `icon_url` (or it fails to load).
    #[serde(default)]
    pub icon: String,
    /// Optional path to an icon image served by the shell, e.g. `icons/nflix.svg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default = "default_accent")]
    pub accent: String,
    /// When true the webview may not navigate outside `url`'s domain.
    #[serde(default)]
    pub lock_domain: bool,
    /// Extra hosts allowed when `lock_domain` is on (auth providers, mirrors).
    #[serde(default)]
    pub extra_hosts: Vec<String>,
}

fn default_accent() -> String {
    "#5865f2".to_string()
}

impl AppEntry {
    /// First letter fallback when the icon is missing.
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_default()
    }

    pub fn display_icon(&self) -> String {
        if self.icon.trim().is_empty() {
            self.initial()
        } else {
            self.icon.clone()
        }
    }

    pub fn host(&self) -> Option<String> {
        crate::nav::host_of(&self.url)
    }

    pub fn is_native(&self) -> bool {
        self.kind.as_deref() == Some("native")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    #[serde(default = "catalog_version")]
    pub version: u32,
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

fn catalog_version() -> u32 {
    1
}

impl Catalog {
    pub fn get(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.id == id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "yes")]
    pub block_ads: bool,
    /// Give every app its own cookie jar / storage.
    #[serde(default = "yes")]
    pub isolate_apps: bool,
    /// Kept for settings.json compatibility; startup always shows Home now.
    #[serde(default)]
    pub start_app: Option<String>,
    /// Global behavior when switching away from a running app: `"keep"` or `"pause"`.
    #[serde(default = "default_bg_mode")]
    pub background_mode: String,
    /// Optional per-app override: `"global"`, `"keep"`, or `"pause"`.
    #[serde(default)]
    pub app_background_modes: HashMap<String, String>,
    /// Master volume applied across apps (0–100).
    #[serde(default = "default_volume")]
    pub master_volume: u8,
    /// Per-app volume (0–100).
    #[serde(default)]
    pub app_volumes: HashMap<String, u8>,
    /// Per-app mute flags.
    #[serde(default)]
    pub app_muted: HashMap<String, bool>,
    /// Curated theme preset (`midnight`, `oled`, `obsidian`, `slate`, `crimson`).
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Curated accent color hex.
    #[serde(default = "default_accent")]
    pub accent: String,
    /// Enable shell animations.
    #[serde(default = "yes")]
    pub animations: bool,
    /// Use a narrower sidebar rail.
    #[serde(default)]
    pub compact_rail: bool,
    /// Display/content zoom percentage (75–150).
    #[serde(default = "default_zoom")]
    pub zoom_percent: u16,
    /// Legacy setting retained for compatibility; Aeri is embedded by default.
    #[serde(default = "yes")]
    pub native_music_embed: bool,
}

fn yes() -> bool {
    true
}

fn default_bg_mode() -> String {
    "keep".to_string()
}

fn default_volume() -> u8 {
    100
}

fn default_theme() -> String {
    "black".to_string()
}

fn default_zoom() -> u16 {
    100
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            block_ads: true,
            isolate_apps: true,
            start_app: None,
            background_mode: default_bg_mode(),
            app_background_modes: HashMap::new(),
            master_volume: 100,
            app_volumes: HashMap::new(),
            app_muted: HashMap::new(),
            theme: default_theme(),
            accent: default_accent(),
            animations: true,
            compact_rail: false,
            zoom_percent: 100,
            native_music_embed: true,
        }
    }
}

/// Partial update coming from the shell UI.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub block_ads: Option<bool>,
    pub isolate_apps: Option<bool>,
    pub start_app: Option<Option<String>>,
    pub background_mode: Option<String>,
    pub app_background_modes: Option<HashMap<String, String>>,
    pub master_volume: Option<u8>,
    pub app_volumes: Option<HashMap<String, u8>>,
    pub app_muted: Option<HashMap<String, bool>>,
    pub theme: Option<String>,
    pub accent: Option<String>,
    pub animations: Option<bool>,
    pub compact_rail: Option<bool>,
    pub zoom_percent: Option<u16>,
    pub native_music_embed: Option<bool>,
}

impl Settings {
    pub fn apply(&mut self, patch: &SettingsPatch) {
        if let Some(v) = patch.block_ads {
            self.block_ads = v;
        }
        if let Some(v) = patch.isolate_apps {
            self.isolate_apps = v;
        }
        if let Some(v) = &patch.start_app {
            self.start_app = v.clone();
        }
        if let Some(v) = &patch.background_mode {
            if v == "keep" || v == "pause" {
                self.background_mode = v.clone();
            }
        }
        if let Some(map) = &patch.app_background_modes {
            for (k, v) in map {
                if v == "global" {
                    self.app_background_modes.remove(k);
                } else if v == "keep" || v == "pause" {
                    self.app_background_modes.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(v) = patch.master_volume {
            self.master_volume = v.min(100);
        }
        if let Some(map) = &patch.app_volumes {
            for (k, v) in map {
                self.app_volumes.insert(k.clone(), (*v).min(100));
            }
        }
        if let Some(map) = &patch.app_muted {
            for (k, v) in map {
                self.app_muted.insert(k.clone(), *v);
            }
        }
        if let Some(v) = &patch.theme {
            if matches!(
                v.as_str(),
                "black" | "charcoal" | "slate" | "navy" | "forest" | "burgundy"
                    | "aeri" | "midnight" | "oled" | "obsidian" | "crimson"
            ) {
                self.theme = v.clone();
            }
        }
        if let Some(v) = &patch.accent {
            if v.starts_with('#') && (v.len() == 4 || v.len() == 7) {
                self.accent = v.clone();
            }
        }
        if let Some(v) = patch.animations {
            self.animations = v;
        }
        if let Some(v) = patch.compact_rail {
            self.compact_rail = v;
        }
        if let Some(v) = patch.zoom_percent {
            self.zoom_percent = v.clamp(75, 150);
        }
        if let Some(v) = patch.native_music_embed {
            self.native_music_embed = v;
        }
    }

    pub fn app_volume(&self, id: &str) -> u8 {
        self.app_volumes.get(id).copied().unwrap_or(100).min(100)
    }

    pub fn app_is_muted(&self, id: &str) -> bool {
        self.app_muted.get(id).copied().unwrap_or(false)
    }

    pub fn effective_volume_f64(&self, id: &str) -> f64 {
        if self.app_is_muted(id) {
            return 0.0;
        }
        let m = (self.master_volume.min(100) as f64) / 100.0;
        let a = (self.app_volume(id) as f64) / 100.0;
        (m * a).clamp(0.0, 1.0)
    }

    pub fn should_pause_on_switch(&self, id: &str) -> bool {
        match self.app_background_modes.get(id).map(String::as_str) {
            Some("pause") => true,
            Some("keep") => false,
            _ => self.background_mode == "pause",
        }
    }
}

/// Live runtime status of a single app, sent to the shell UI.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRuntimeInfo {
    pub id: String,
    pub running: bool,
    pub paused: bool,
    pub playing: bool,
    pub volume: u8,
    pub muted: bool,
    pub has_data: bool,
    pub data_bytes: u64,
    pub is_native: bool,
    pub native_available: bool,
    pub background_mode: String,
}

/* ------------------------------------------------------------------ */
/* shell UI -> host                                                    */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Cmd {
    /// Shell finished loading; send it the catalog.
    Boot,
    /// Show an app (creates its webview or launches native app on first use).
    Open { id: String },
    /// Hide the active webview and show the Home grid in the shell UI.
    Home,
    Nav { action: NavAction },
    /// The shell measured the content area, in CSS pixels.
    Bounds { x: f64, y: f64, w: f64, h: f64 },
    /// The shell opened/closed a full-window overlay (command palette / settings).
    /// Native child views sit above the shell, so the active one is hidden while an
    /// overlay is up.
    Overlay { open: bool },
    Win { action: WinAction },
    SetSettings { patch: SettingsPatch },
    CloseApp { id: String },
    SetAppVolume {
        id: String,
        volume: u8,
        #[serde(default)]
        muted: Option<bool>,
    },
    SetAppPaused { id: String, paused: bool },
    SetMasterVolume { volume: u8 },
    ClearAppData { id: String },
    ClearAllData,
    RefreshDataSizes,
    OpenDataFolder,
    LaunchNativeDetached { id: String },
    LaunchNativeEmbedded { id: String },
    CheckForUpdates,
    InstallUpdate,
    Devtools { id: String },
    Quit,
    /// Sent by the in-page guard script when it cancels a request.
    Blocked { host: String },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NavAction {
    Back,
    Forward,
    Reload,
    Home,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WinAction {
    Min,
    Max,
    Close,
    Drag,
}

/* ------------------------------------------------------------------ */
/* host -> shell UI                                                    */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum UiEvent {
    State {
        catalog: Vec<AppEntry>,
        settings: Settings,
        active: Option<String>,
        app_status: Vec<AppRuntimeInfo>,
        platform: String,
        version: String,
        data_path: String,
    },
    /// An app became active, or `id: None` when the user went Home.
    Active {
        id: Option<String>,
        name: Option<String>,
    },
    /// Updated running/paused/playing/volume/cookie status for every app.
    AppsStatus {
        apps: Vec<AppRuntimeInfo>,
    },
    Nav {
        url: String,
        title: String,
        can_back: bool,
        can_forward: bool,
        loading: bool,
    },
    Stats {
        blocked: u64,
        hosts: u64,
        block_ads: bool,
    },
    /// The app failed to load (primary and fallback both failed). The host hides
    /// the webview so this error view can be shown in the content area.
    LoadError {
        id: String,
        name: String,
    },
    /// Notice shown in the content area when a native app is running in its own window
    /// or waiting to launch.
    NativeNotice {
        id: String,
        name: String,
        mode: String,
        message: String,
    },
    Toast {
        message: String,
    },
    UpdateStatus {
        status: String,
        current_version: String,
        latest_version: Option<String>,
        message: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::Cmd;

    #[test]
    fn embedded_native_command_deserializes() {
        let cmd: Cmd = serde_json::from_str(r#"{"type":"launchNativeEmbedded","id":"aeri"}"#)
            .expect("valid embedded-native command");

        assert!(matches!(cmd, Cmd::LaunchNativeEmbedded { id } if id == "aeri"));
    }
}

/// Internal event pushed from a webview callback back onto the event loop.
/// `title: None` means "keep whatever title we already had" (URL/title changes
/// arrive as separate events), so the URL is always read from the webview itself.
#[derive(Clone, Debug)]
pub struct NavState {
    pub id: String,
    pub title: Option<String>,
    pub loading: bool,
}
