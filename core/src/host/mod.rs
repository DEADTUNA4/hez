//! The host process: one native window, one shell webview, one child webview
//! per web app, plus optional embedded native Windows companion apps (like
//! `ytm-rs.exe` / Aeri for Music).
//!
//! Everything runs on the event-loop thread because `wry::WebView` is not
//! `Send`. Webview and background callbacks therefore push [`UserEvent`]s
//! through the event-loop proxy and the loop applies them.

#[cfg(target_os = "windows")]
mod native_win;

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use std::process::Command;

use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Theme, Window, WindowBuilder};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use crate::catalog::Catalog;
use crate::filters::FilterService;
use crate::model::{
    AppEntry, AppRuntimeInfo, Cmd, NavAction, NavState, Settings, UiEvent, WinAction,
};
use crate::paths::Paths;
use crate::scripts;
use crate::updater::{self, UpdateInfo};

/// Platform-specific launch configuration supplied by the thin binaries.
pub struct Launch {
    pub title: &'static str,
    pub width: f64,
    pub height: f64,
    pub platform: &'static str,
    /// Folder holding unpacked browser extensions (uBO Lite).
    pub extensions_dir: Option<PathBuf>,
}

pub enum UserEvent {
    Cmd(Cmd),
    Nav(NavState),
    Blocked,
    Loaded(String),
    /// An app webview reported whether HTML5 media is currently playing.
    Media { id: String, playing: bool },
    /// An app webview asked for the command palette (Ctrl/Cmd+K).
    Palette,
    /// An app webview asked for Settings (Ctrl/Cmd+,).
    OpenSettings,
    /// An app webview pressed Ctrl/Cmd+1..9 to jump to an app by index.
    SwitchIndex(usize),
    /// The remote filter lists finished compiling and were swapped in.
    FiltersReady,
    /// The main-document load of an app finished successfully (Windows).
    LoadOk(String),
    /// The main-document load of an app failed (Windows).
    LoadFailed(String),
    /// A spawned native app's main window handle was discovered (Windows).
    #[cfg(target_os = "windows")]
    NativeReady { id: String, hwnd: isize },
    /// A spawned native app failed to produce a window or exited.
    NativeExited { id: String },
    /// Cached cookie/data folder sizes computed off the UI thread.
    DataSizesReady(HashMap<String, u64>),
    UpdateCheckFinished(Result<Option<UpdateInfo>, String>),
    UpdateInstallerReady(Result<PathBuf, String>),
}

/// Initial-load bookkeeping for one app: whether the app has ever loaded
/// successfully, and whether the fallback URL has already been tried.
#[derive(Clone, Copy, Debug, Default)]
struct LoadState {
    ok: bool,
    tried_fallback: bool,
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        // Matches the default shell layout: 72px rail, 34px titlebar.
        Self {
            x: 72.0,
            y: 34.0,
            w: 1168.0,
            h: 766.0,
        }
    }
}

struct Host {
    launch: Launch,
    window: Window,
    proxy: EventLoopProxy<UserEvent>,
    shell: WebView,
    views: HashMap<String, WebView>,
    contexts: HashMap<String, WebContext>,
    titles: HashMap<String, String>,
    active: Option<String>,
    overlay_open: bool,
    bounds: Bounds,
    catalog: Catalog,
    settings: Settings,
    filters: FilterService,
    paths: Paths,
    last_stats: u64,
    load_state: HashMap<String, LoadState>,
    /// Apps whose primary and fallback loads both failed; they show the shell's
    /// error view with the webview hidden.
    errored: HashSet<String>,
    /// Apps explicitly paused (either by switching away in `pause` mode or manually).
    paused: HashSet<String>,
    /// Apps currently reporting active audio/video playback.
    playing: HashSet<String>,
    /// Native companion apps (Windows, e.g. `ytm-rs.exe` for Music).
    #[cfg(target_os = "windows")]
    native_apps: HashMap<String, native_win::NativeApp>,
    /// Whether the user forced a native app to open in a detached window.
    native_detached: HashSet<String>,
    /// Cached app data folder sizes (computed off the UI thread so switching apps never blocks).
    data_sizes: HashMap<String, u64>,
    /// Cached availability of native companion executables.
    native_available: HashMap<String, bool>,
    update_available: Option<UpdateInfo>,
    update_checking: bool,
    update_download_in_progress: bool,
}

impl Host {
    fn new(
        launch: Launch,
        window: Window,
        proxy: EventLoopProxy<UserEvent>,
        paths: Paths,
        catalog: Catalog,
        settings: Settings,
        filters: FilterService,
    ) -> Result<Self, wry::Error> {
        let mut shell_context = WebContext::new(Some(paths.shell_data()));
        let shell_proxy = proxy.clone();

        let shell = WebViewBuilder::new_with_web_context(&mut shell_context)
            .with_url(crate::SHELL_URL)
            .with_initialization_script(scripts::shell_guard())
            .with_custom_protocol("hez".into(), |_id, request| {
                let path = request.uri().path().trim_start_matches('/').to_string();
                let (content_type, body): (&str, &[u8]) = match path.as_str() {
                    "" | "index.html" | "shell.html" => {
                        ("text/html; charset=utf-8", crate::SHELL_HTML.as_bytes())
                    }
                    "icons/hezflix.svg" => ("image/svg+xml", crate::ICON_HEZFLIX_SVG.as_bytes()),
                    "icons/youtube.svg" => ("image/svg+xml", crate::ICON_YOUTUBE_SVG.as_bytes()),
                    "icons/nflix.svg" => ("image/svg+xml", crate::ICON_NFLIX_SVG.as_bytes()),
                    "icons/tim-streams.svg" => {
                        ("image/svg+xml", crate::ICON_TIM_STREAMS_SVG.as_bytes())
                    }
                    "icons/music.svg" => ("image/svg+xml", crate::ICON_MUSIC_SVG.as_bytes()),
                    _ => ("text/plain; charset=utf-8", b""),
                };
                http::Response::builder()
                    .header("Content-Type", content_type)
                    .header("Cache-Control", "no-store")
                    .body(std::borrow::Cow::Borrowed(body))
                    .expect("static response")
            })
            .with_ipc_handler(move |request| {
                if let Ok(cmd) = serde_json::from_str::<Cmd>(request.body()) {
                    let _ = shell_proxy.send_event(UserEvent::Cmd(cmd));
                }
            })
            .with_bounds(full_rect(&window))
            .build_as_child(&window)?;

        let native_available: HashMap<String, bool> = catalog
            .apps
            .iter()
            .filter_map(|app| {
                let exe = app.native_exe.as_deref()?;
                let ok = crate::paths::find_native_exe(exe).is_some();
                Some((app.id.clone(), ok))
            })
            .collect();

        Ok(Self {
            launch,
            window,
            proxy,
            shell,
            views: HashMap::new(),
            contexts: HashMap::new(),
            titles: HashMap::new(),
            active: None,
            overlay_open: false,
            bounds: Bounds::default(),
            catalog,
            settings,
            filters,
            paths,
            last_stats: 0,
            load_state: HashMap::new(),
            errored: HashSet::new(),
            paused: HashSet::new(),
            playing: HashSet::new(),
            #[cfg(target_os = "windows")]
            native_apps: HashMap::new(),
            native_detached: HashSet::new(),
            data_sizes: HashMap::new(),
            native_available,
            update_available: None,
            update_checking: false,
            update_download_in_progress: false,
        })
    }

    /* ---------------- geometry (DPI-accurate physical pixels) ---------------- */

    fn physical_content_rect(&self) -> (i32, i32, u32, u32) {
        let scale = self.window.scale_factor();
        let win = self.window.inner_size();
        let x = (self.bounds.x * scale).round().max(0.0) as i32;
        let y = (self.bounds.y * scale).round().max(0.0) as i32;
        let max_w = (win.width as i32 - x).max(1) as u32;
        let max_h = (win.height as i32 - y).max(1) as u32;
        let w = ((self.bounds.w * scale).round().max(1.0) as u32).min(max_w);
        let h = ((self.bounds.h * scale).round().max(1.0) as u32).min(max_h);
        (x, y, w, h)
    }

    fn rect(&self) -> Rect {
        let (x, y, w, h) = self.physical_content_rect();
        Rect {
            position: Position::Physical(PhysicalPosition::new(x, y)),
            size: Size::Physical(PhysicalSize::new(w, h)),
        }
    }

    fn sync_active_bounds(&self) {
        let rect = self.rect();
        if let Some(id) = &self.active {
            if let Some(view) = self.views.get(id) {
                let _ = view.set_bounds(rect);
            }
            #[cfg(target_os = "windows")]
            if let Some(native) = self.native_apps.get(id) {
                let (x, y, w, h) = self.physical_content_rect();
                native.set_bounds(x, y, w as i32, h as i32);
            }
        }
    }

    fn on_window_resized(&self) {
        let _ = self.shell.set_bounds(full_rect(&self.window));
        self.sync_active_bounds();
        let _ = self
            .shell
            .evaluate_script("window.hez && window.hez.resized && window.hez.resized();");
    }

    /* ---------------- status & shell messaging ---------------- */

    fn spawn_data_size_scan(&self) {
        let items: Vec<(String, PathBuf)> = self
            .catalog
            .apps
            .iter()
            .filter(|a| !a.is_native())
            .map(|a| (a.id.clone(), self.paths.app_data(&self.context_key(&a.id))))
            .collect();
        let proxy = self.proxy.clone();
        std::thread::Builder::new()
            .name("hez-data-sizes".into())
            .spawn(move || {
                let mut map = HashMap::with_capacity(items.len());
                for (id, dir) in items {
                    if dir.exists() {
                        map.insert(id, crate::paths::dir_size(&dir));
                    }
                }
                let _ = proxy.send_event(UserEvent::DataSizesReady(map));
            })
            .ok();
    }

    fn app_status_list(&self) -> Vec<AppRuntimeInfo> {
        self.catalog
            .apps
            .iter()
            .map(|app| {
                let key = self.context_key(&app.id);
                let data_dir = self.paths.app_data(&key);
                let has_data = !app.is_native() && data_dir.exists();
                let data_bytes = self.data_sizes.get(&app.id).copied().unwrap_or(0);
                #[cfg(target_os = "windows")]
                let native_running = self.native_apps.contains_key(&app.id);
                #[cfg(not(target_os = "windows"))]
                let native_running = false;
                let native_available = self.native_available.get(&app.id).copied().unwrap_or(false);

                let running = self.views.contains_key(&app.id) || native_running;
                let background_mode = self
                    .settings
                    .app_background_modes
                    .get(&app.id)
                    .cloned()
                    .unwrap_or_else(|| "global".to_string());

                AppRuntimeInfo {
                    id: app.id.clone(),
                    running,
                    paused: self.paused.contains(&app.id),
                    playing: self.playing.contains(&app.id),
                    volume: self.settings.app_volume(&app.id),
                    muted: self.settings.app_is_muted(&app.id),
                    has_data,
                    data_bytes,
                    is_native: app.is_native(),
                    native_available,
                    background_mode,
                }
            })
            .collect()
    }

    fn emit(&self, event: UiEvent) {
        if let Ok(json) = serde_json::to_string(&event) {
            let _ = self
                .shell
                .evaluate_script(&format!("window.hez && window.hez.on({json});"));
        }
    }

    fn toast(&self, message: &str) {
        self.emit(UiEvent::Toast {
            message: message.to_string(),
        });
    }

    fn emit_update_status(&self, status: &str, message: Option<String>) {
        self.emit(UiEvent::UpdateStatus {
            status: status.to_string(),
            current_version: crate::VERSION.to_string(),
            latest_version: self
                .update_available
                .as_ref()
                .map(|update| update.version.clone()),
            message,
        });
    }

    fn check_for_updates(&mut self) {
        if self.launch.platform != "windows" {
            self.emit_update_status(
                "unsupported",
                Some("Updates are available for Windows only.".into()),
            );
            return;
        }
        if self.update_checking {
            return;
        }

        self.update_checking = true;
        self.emit_update_status("checking", Some("Checking GitHub for updates…".into()));
        let proxy = self.proxy.clone();
        let current_version = crate::VERSION.to_string();
        if let Err(error) = std::thread::Builder::new()
            .name("hez-update-check".into())
            .spawn(move || {
                let result = updater::check_latest(&current_version);
                let _ = proxy.send_event(UserEvent::UpdateCheckFinished(result));
            })
        {
            self.update_checking = false;
            self.emit_update_status(
                "error",
                Some(format!("Could not start the update check: {error}")),
            );
        }
    }

    fn on_update_check_finished(&mut self, result: Result<Option<UpdateInfo>, String>) {
        self.update_checking = false;
        match result {
            Ok(Some(update)) => {
                self.update_available = Some(update);
                self.emit_update_status(
                    "available",
                    Some("A new version is ready to install.".into()),
                );
            }
            Ok(None) => {
                self.update_available = None;
                self.emit_update_status("current", Some("Hez is up to date.".into()));
            }
            Err(error) => self.emit_update_status("error", Some(error)),
        }
    }

    fn download_update(&mut self) {
        if self.launch.platform != "windows" {
            self.emit_update_status(
                "unsupported",
                Some("Updates are available for Windows only.".into()),
            );
            return;
        }
        if self.update_download_in_progress {
            return;
        }
        let Some(update) = self.update_available.clone() else {
            self.emit_update_status("error", Some("Check for updates before installing.".into()));
            return;
        };

        self.update_download_in_progress = true;
        self.emit_update_status(
            "downloading",
            Some(format!("Downloading Hez {}…", update.version)),
        );
        let proxy = self.proxy.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("hez-update-download".into())
            .spawn(move || {
                let result = updater::download_installer(&update);
                let _ = proxy.send_event(UserEvent::UpdateInstallerReady(result));
            })
        {
            self.update_download_in_progress = false;
            self.emit_update_status(
                "error",
                Some(format!("Could not start the update download: {error}")),
            );
        }
    }

    fn on_update_installer_ready(&mut self, result: Result<PathBuf, String>) -> bool {
        self.update_download_in_progress = false;
        let path = match result {
            Ok(path) => path,
            Err(error) => {
                self.emit_update_status("error", Some(error));
                return false;
            }
        };

        #[cfg(target_os = "windows")]
        {
            let cleanup_path = path.clone();
            let (sender, receiver) =
                std::sync::mpsc::sync_channel::<Option<std::process::Child>>(1);
            if let Err(error) = std::thread::Builder::new()
                .name("hez-update-cleanup".into())
                .spawn(move || {
                    if let Ok(Some(mut installer)) = receiver.recv() {
                        let _ = installer.wait();
                    }
                    let _ = std::fs::remove_file(cleanup_path);
                })
            {
                let _ = std::fs::remove_file(&path);
                self.emit_update_status(
                    "error",
                    Some(format!("Could not prepare installer cleanup: {error}")),
                );
                return false;
            }

            match Command::new("msiexec.exe")
                .arg("/i")
                .arg(&path)
                .args(["/passive", "/norestart"])
                .spawn()
            {
                Ok(installer) => {
                    if let Err(error) = sender.send(Some(installer)) {
                        if let Some(mut installer) = error.0 {
                            let _ = installer.kill();
                            let _ = installer.wait();
                        }
                        let _ = std::fs::remove_file(&path);
                        self.emit_update_status(
                            "error",
                            Some("Could not hand the installer to its cleanup process.".into()),
                        );
                        return false;
                    }
                    true
                }
                Err(error) => {
                    let _ = sender.send(None);
                    self.emit_update_status(
                        "error",
                        Some(format!("Could not launch the Windows installer: {error}")),
                    );
                    false
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = std::fs::remove_file(path);
            self.emit_update_status(
                "unsupported",
                Some("Updates are available for Windows only.".into()),
            );
            false
        }
    }

    fn emit_stats(&self) {
        self.emit(UiEvent::Stats {
            blocked: self.filters.blocked_count(),
            hosts: self.filters.host_count(),
            block_ads: self.filters.enabled(),
        });
    }

    fn emit_status(&self) {
        self.emit(UiEvent::AppsStatus {
            apps: self.app_status_list(),
        });
    }

    fn emit_state(&self) {
        self.emit(UiEvent::State {
            catalog: self.catalog.apps.clone(),
            settings: self.settings.clone(),
            active: self.active.clone(),
            app_status: self.app_status_list(),
            platform: self.launch.platform.to_string(),
            version: crate::VERSION.to_string(),
            data_path: self.paths.root.display().to_string(),
        });
    }

    fn emit_nav(&self, id: &str, loading: bool) {
        let Some(view) = self.views.get(id) else {
            return;
        };
        let url = view.url().unwrap_or_default();
        let title = self.titles.get(id).cloned().unwrap_or_default();
        self.emit(UiEvent::Nav {
            url,
            title,
            can_back: view.can_go_back().unwrap_or(false),
            can_forward: view.can_go_forward().unwrap_or(false),
            loading,
        });
    }

    /* ---------------- audio & zoom helpers ---------------- */

    fn apply_audio_to_view(&self, id: &str) {
        let vol = self.settings.effective_volume_f64(id);
        let muted = self.settings.app_is_muted(id) || self.settings.master_volume == 0;
        if let Some(view) = self.views.get(id) {
            let script = format!(
                "window.__hezSetAudio && window.__hezSetAudio({vol:.4}, {});",
                if muted { "true" } else { "false" }
            );
            let _ = view.evaluate_script(&script);
            #[cfg(target_os = "windows")]
            set_webview_muted_windows(view, muted);
        }
    }

    fn apply_audio_all(&self) {
        let ids: Vec<String> = self.views.keys().cloned().collect();
        for id in ids {
            self.apply_audio_to_view(&id);
        }
        #[cfg(target_os = "windows")]
        for app in &self.catalog.apps {
            if let Some(exe_name) = app.native_exe.as_deref() {
                if let Some(exe) = crate::paths::find_native_exe(exe_name) {
                    native_win::sync_music_config(
                        &exe,
                        &self.settings.accent,
                        self.settings.effective_volume_f64(&app.id),
                        self.settings.app_is_muted(&app.id) || self.settings.master_volume == 0,
                    );
                }
            }
        }
    }

    fn apply_zoom_all(&self) {
        let factor = (self.settings.zoom_percent.clamp(75, 150) as f64) / 100.0;
        for view in self.views.values() {
            let _ = view.zoom(factor);
        }
    }

    fn set_app_paused(&mut self, id: &str, paused: bool) {
        if paused {
            self.paused.insert(id.to_string());
        } else {
            self.paused.remove(id);
        }
        if let Some(view) = self.views.get(id) {
            let script = format!(
                "window.__hezSetPaused && window.__hezSetPaused({});",
                if paused { "true" } else { "false" }
            );
            let _ = view.evaluate_script(&script);
        }
        self.emit_status();
    }

    /* ---------------- switching visibility ---------------- */

    fn hide_all_except(&self, keep: Option<&str>) {
        for (key, view) in &self.views {
            let show = keep == Some(key.as_str())
                && !self.overlay_open
                && !self.errored.contains(key);
            let _ = view.set_visible(show);
        }
        #[cfg(target_os = "windows")]
        for (key, native) in &self.native_apps {
            if native.detached {
                continue;
            }
            let show = keep == Some(key.as_str()) && !self.overlay_open;
            native.set_visible(show);
        }
    }

    fn handle_leaving_app(&mut self, leaving_id: &str) {
        if self.settings.should_pause_on_switch(leaving_id) && self.views.contains_key(leaving_id) {
            self.set_app_paused(leaving_id, true);
        }
    }

    /* ---------------- commands ---------------- */

    /// Returns `true` when the app should quit.
    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Boot => {
                // Startup always lands on Home; no app is auto-opened.
                self.emit_state();
                self.emit_stats();
                self.check_for_updates();
            }
            Cmd::Open { id } => self.open(&id),
            Cmd::Home => self.go_home(),
            Cmd::Nav { action } => self.navigate(action),
            Cmd::Bounds { x, y, w, h } => {
                self.bounds = Bounds { x, y, w, h };
                self.sync_active_bounds();
            }
            Cmd::Overlay { open } => {
                self.overlay_open = open;
                let active = self.active.clone();
                self.hide_all_except(active.as_deref());
                if open {
                    let _ = self.shell.focus();
                } else if let Some(id) = active {
                    if !self.errored.contains(&id) {
                        if let Some(view) = self.views.get(&id) {
                            let _ = view.focus();
                        }
                        #[cfg(target_os = "windows")]
                        if let Some(native) = self.native_apps.get(&id) {
                            native.focus();
                        }
                    }
                }
            }
            Cmd::Win { action } => match action {
                WinAction::Min => self.window.set_minimized(true),
                WinAction::Max => {
                    let maximized = self.window.is_maximized();
                    self.window.set_maximized(!maximized);
                    self.on_window_resized();
                }
                WinAction::Close => return true,
                WinAction::Drag => {
                    let _ = self.window.drag_window();
                }
            },
            Cmd::SetSettings { patch } => {
                let old_zoom = self.settings.zoom_percent;
                let old_block = self.settings.block_ads;
                self.settings.apply(&patch);
                let _ = self.settings.save(&self.paths);
                self.filters.set_enabled(self.settings.block_ads);

                if self.settings.block_ads != old_block {
                    let script = format!(
                        "window.__hezSetBlockEnabled && window.__hezSetBlockEnabled({});",
                        if self.settings.block_ads {
                            "true"
                        } else {
                            "false"
                        }
                    );
                    for view in self.views.values() {
                        let _ = view.evaluate_script(&script);
                    }
                }
                if self.settings.zoom_percent != old_zoom {
                    self.apply_zoom_all();
                }
                self.apply_audio_all();
                self.emit_state();
                self.emit_stats();
            }
            Cmd::CloseApp { id } => self.close_app(&id),
            Cmd::SetAppVolume { id, volume, muted } => {
                self.settings.app_volumes.insert(id.clone(), volume.min(100));
                if let Some(m) = muted {
                    self.settings.app_muted.insert(id.clone(), m);
                }
                let _ = self.settings.save(&self.paths);
                self.apply_audio_to_view(&id);

                #[cfg(target_os = "windows")]
                if let Some(app) = self.catalog.get(&id) {
                    if app.is_native() {
                        if let Some(exe_name) = app.native_exe.as_deref() {
                            if let Some(exe) = crate::paths::find_native_exe(exe_name) {
                                native_win::sync_music_config(
                                    &exe,
                                    &self.settings.accent,
                                    self.settings.effective_volume_f64(&id),
                                    self.settings.app_is_muted(&id)
                                        || self.settings.master_volume == 0,
                                );
                            }
                        }
                    }
                }
                self.emit_status();
            }
            Cmd::SetMasterVolume { volume } => {
                self.settings.master_volume = volume.min(100);
                let _ = self.settings.save(&self.paths);
                self.apply_audio_all();
                self.emit_status();
            }
            Cmd::SetAppPaused { id, paused } => {
                self.set_app_paused(&id, paused);
            }
            Cmd::ClearAppData { id } => self.clear_app_data(&id),
            Cmd::ClearAllData => self.clear_all_data(),
            Cmd::RefreshDataSizes => self.spawn_data_size_scan(),
            Cmd::OpenDataFolder => {
                #[cfg(target_os = "windows")]
                native_win::open_folder(&self.paths.root);
            }
            Cmd::LaunchNativeDetached { id } => {
                self.launch_native(&id, true);
            }
            Cmd::LaunchNativeEmbedded { id } => {
                self.launch_native(&id, false);
            }
            Cmd::CheckForUpdates => self.check_for_updates(),
            Cmd::InstallUpdate => self.download_update(),
            Cmd::Devtools { id } => {
                #[cfg(debug_assertions)]
                if let Some(view) = self.views.get(&id) {
                    view.open_devtools();
                }
                #[cfg(not(debug_assertions))]
                {
                    let _ = id;
                    self.toast("Devtools are only available in debug builds.");
                }
            }
            Cmd::Blocked { .. } => self.on_blocked(),
            Cmd::Quit => return true,
        }
        false
    }

    fn navigate(&mut self, action: NavAction) {
        let Some(id) = self.active.clone() else {
            return;
        };
        if matches!(action, NavAction::Reload) && self.errored.contains(&id) {
            self.retry(&id);
            return;
        }
        let home = self.catalog.get(&id).map(|a| a.url.clone());
        let Some(view) = self.views.get(&id) else {
            return;
        };
        match action {
            NavAction::Back => {
                let _ = view.go_back();
            }
            NavAction::Forward => {
                let _ = view.go_forward();
            }
            NavAction::Reload => {
                let _ = view.reload();
            }
            NavAction::Home => {
                if let Some(url) = home {
                    let _ = view.load_url(&url);
                }
            }
        }
        self.emit_nav(&id, true);
    }

    fn open(&mut self, id: &str) {
        let Some(app) = self.catalog.get(id).cloned() else {
            return;
        };

        // Handle switching away from previous app (e.g., auto-pause mode).
        if let Some(prev) = self.active.clone() {
            if prev != id {
                self.handle_leaving_app(&prev);
            }
        }

        // Native Windows companion app (ytm-rs / Aeri for Music).
        if app.is_native() {
            #[cfg(target_os = "windows")]
            {
                let exe_opt = app
                    .native_exe
                    .as_deref()
                    .and_then(crate::paths::find_native_exe);
                self.active = Some(id.to_string());
                self.emit(UiEvent::Active {
                    id: Some(id.to_string()),
                    name: Some(app.name.clone()),
                });
                self.hide_all_except(Some(id));

                if exe_opt.is_none() {
                    self.native_available.insert(id.to_string(), false);
                    self.emit(UiEvent::NativeNotice {
                        id: id.to_string(),
                        name: app.name.clone(),
                        mode: "missing".into(),
                        message:
                            "Native Aeri (ytm-rs.exe) was not found in resources/music.".into(),
                    });
                    self.emit_status();
                    return;
                }
                self.native_available.insert(id.to_string(), true);

                let mut detached = self.native_detached.contains(id);
                let alive = self
                    .native_apps
                    .get_mut(id)
                    .map(|n| n.is_alive())
                    .unwrap_or(false);
                if !alive {
                    self.native_apps.remove(id);
                    self.native_detached.remove(id);
                    detached = false;
                }
                self.launch_native(id, detached);
                self.emit_status();
                return;
            }
        }

        if !self.views.contains_key(id) {
            if let Err(err) = self.create_view(&app) {
                debug(format!("view for {id} failed: {err}"));
                self.toast(&format!("Could not open {}: {err}", app.name));
                return;
            }
            debug(format!("view for {id} ready"));
        }

        let showing_error = self.errored.contains(id);
        self.active = Some(id.to_string());
        self.hide_all_except(Some(id));
        if let Some(view) = self.views.get(id) {
            let _ = view.set_bounds(self.rect());
            if !showing_error && !self.overlay_open {
                let _ = view.set_visible(true);
                let _ = view.focus();
            }
        }

        self.emit(UiEvent::Active {
            id: Some(id.to_string()),
            name: Some(app.name.clone()),
        });
        if showing_error {
            self.emit(UiEvent::LoadError {
                id: id.to_string(),
                name: app.name.clone(),
            });
        }
        self.emit_nav(id, false);
        self.emit_status();
    }

    #[cfg(target_os = "windows")]
    fn launch_native(&mut self, id: &str, detached: bool) {
        let Some(app) = self.catalog.get(id).cloned() else {
            return;
        };
        let Some(exe_name) = app.native_exe.as_deref() else {
            return;
        };
        let Some(exe) = crate::paths::find_native_exe(exe_name) else {
            self.emit(UiEvent::NativeNotice {
                id: id.to_string(),
                name: app.name.clone(),
                mode: "missing".into(),
                message: format!("Native {} app was not found in resources/music.", app.name),
            });
            return;
        };

        let alive = self
            .native_apps
            .get_mut(id)
            .map(|native| native.is_alive())
            .unwrap_or(false);
        if alive {
            let (x, y, w, h) = self.physical_content_rect();
            let visible = self.active.as_deref() == Some(id) && !self.overlay_open;
            let result = self.native_apps.get_mut(id).map(|native| {
                native.set_mode(detached, &self.window, x, y, w as i32, h as i32, visible)
            });
            if let Some(Err(error)) = result {
                let message = format!("Could not change {} window mode: {error}", app.name);
                let mode = if self
                    .native_apps
                    .get(id)
                    .map(|native| native.detached)
                    .unwrap_or(false)
                {
                    "detached"
                } else {
                    "error"
                };
                self.toast(&message);
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name: app.name,
                    mode: mode.into(),
                    message,
                });
                return;
            }
            if detached {
                self.native_detached.insert(id.to_string());
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name: app.name.clone(),
                    mode: "detached".into(),
                    message: format!("{} is running in its own native window.", app.name),
                });
            } else {
                self.native_detached.remove(id);
                self.emit(UiEvent::Active {
                    id: Some(id.to_string()),
                    name: Some(app.name),
                });
            }
            self.emit_status();
            return;
        }

        self.native_apps.remove(id);
        if detached {
            self.native_detached.insert(id.to_string());
        } else {
            self.native_detached.remove(id);
        }

        native_win::sync_music_config(
            &exe,
            &self.settings.accent,
            self.settings.effective_volume_f64(id),
            self.settings.app_is_muted(id) || self.settings.master_volume == 0,
        );

        match native_win::NativeApp::spawn(&exe, detached) {
            Ok(native) => {
                let pid = native.pid;
                self.native_apps.insert(id.to_string(), native);
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name: app.name.clone(),
                    mode: if detached { "detached" } else { "loading" }.into(),
                    message: if detached {
                        format!("{} is open in its own native window.", app.name)
                    } else {
                        format!("Starting native {}…", app.name)
                    },
                });
                let proxy = self.proxy.clone();
                let app_id = id.to_string();
                let app_name = app.name.clone();
                let finder = std::thread::Builder::new()
                    .name("hez-native-find".into())
                    .spawn(move || {
                        if let Some(hwnd) = native_win::find_main_window_for_pid(
                            pid,
                            std::time::Duration::from_secs(15),
                        ) {
                            debug(format!(
                                "native window found for {}: pid={pid} hwnd={hwnd}",
                                app_id
                            ));
                            if proxy
                                .send_event(UserEvent::NativeReady { id: app_id, hwnd })
                                .is_err()
                            {
                                debug("native-ready event loop has exited".into());
                            }
                        } else {
                            debug(format!("native window not found for {} (pid={pid})", app_id));
                            if proxy
                                .send_event(UserEvent::NativeExited { id: app_id })
                                .is_err()
                            {
                                debug("native-exited event loop has exited".into());
                            }
                        }
                    });
                if let Err(error) = finder {
                    let message = format!("Could not watch the {} window: {error}", app.name);
                    debug(message.clone());
                    self.toast(&message);
                    self.emit(UiEvent::NativeNotice {
                        id: id.to_string(),
                        name: app_name,
                        mode: "error".into(),
                        message,
                    });
                }
                self.emit_status();
            }
            Err(err) => {
                self.toast(&format!("Could not start {}: {err}", app.name));
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name: app.name.clone(),
                    mode: "error".into(),
                    message: format!("Failed to launch native {}: {err}", app.name),
                });
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn launch_native(&mut self, _id: &str, _detached: bool) {
        self.toast("Native Music embedding is Windows-only right now.");
    }

    #[cfg(target_os = "windows")]
    fn on_native_ready(&mut self, id: &str, hwnd: isize) {
        let show = self.active.as_deref() == Some(id) && !self.overlay_open;
        debug(format!(
            "attaching native window for {id}: hwnd={hwnd} visible={show}"
        ));
        let (x, y, w, h) = self.physical_content_rect();
        let attach_result = self.native_apps.get_mut(id).map(|native| {
            let result = native.attach_hwnd(hwnd, &self.window, x, y, w as i32, h as i32, show);
            (native.detached, result)
        });
        match attach_result {
            Some((_, Err(error))) => {
                debug(format!("native window attach failed for {id}: {error}"));
                let name = self
                    .catalog
                    .get(id)
                    .map(|app| app.name.clone())
                    .unwrap_or_else(|| "the app".into());
                let message = format!("Could not embed {name} inside Hez: {error}");
                self.toast(&message);
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name,
                    mode: "error".into(),
                    message,
                });
            }
            Some((false, Ok(()))) if self.active.as_deref() == Some(id) => {
                debug(format!("native window attached for {id}: hwnd={hwnd}"));
                if let Some(app) = self.catalog.get(id) {
                    self.emit(UiEvent::Active {
                        id: Some(id.to_string()),
                        name: Some(app.name.clone()),
                    });
                }
            }
            _ => {}
        }
        self.emit_status();
    }

    fn on_native_exited(&mut self, id: &str) {
        #[cfg(target_os = "windows")]
        if let Some(native) = self.native_apps.remove(id) {
            native.close_background();
        }
        self.native_detached.remove(id);
        self.playing.remove(id);
        if self.active.as_deref() == Some(id) {
            if let Some(app) = self.catalog.get(id) {
                self.emit(UiEvent::NativeNotice {
                    id: id.to_string(),
                    name: app.name.clone(),
                    mode: "stopped".into(),
                    message: format!("{} closed.", app.name),
                });
            }
        }
        self.emit_status();
    }

    fn close_app(&mut self, id: &str) {
        self.views.remove(id);
        self.errored.remove(id);
        self.load_state.remove(id);
        self.paused.remove(id);
        self.playing.remove(id);
        self.titles.remove(id);
        self.native_detached.remove(id);
        #[cfg(target_os = "windows")]
        if let Some(native) = self.native_apps.remove(id) {
            native.close_background();
        }
        if self.active.as_deref() == Some(id) {
            self.active = None;
            self.emit(UiEvent::Active {
                id: None,
                name: None,
            });
            let _ = self.shell.focus();
        }
        self.emit_status();
    }

    fn clear_app_data(&mut self, id: &str) {
        let name = self
            .catalog
            .get(id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| id.to_string());
        let key = self.context_key(id);
        // Must close the webview & drop its context so SQLite cookie locks release.
        self.close_app(id);
        self.contexts.remove(&key);
        let dir = self.paths.app_data(&key);
        if dir.exists() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        self.toast(&format!("Cleared cookies & data for {name}"));
        self.emit_status();
    }

    fn clear_all_data(&mut self) {
        let ids: Vec<String> = self.views.keys().cloned().collect();
        for id in ids {
            self.close_app(&id);
        }
        self.contexts.clear();
        let apps_dir = self.paths.root.join("apps");
        if apps_dir.exists() {
            let _ = std::fs::remove_dir_all(&apps_dir);
        }
        self.toast("Cleared all saved app cookies & data");
        self.emit_status();
    }

    /// Hide every app webview and let the shell show the Home grid.
    fn go_home(&mut self) {
        if let Some(prev) = self.active.clone() {
            self.handle_leaving_app(&prev);
        }
        self.active = None;
        self.hide_all_except(None);
        self.emit(UiEvent::Active {
            id: None,
            name: None,
        });
        self.emit_status();
        let _ = self.shell.focus();
    }

    /// Try the primary URL again after the error view was shown.
    fn retry(&mut self, id: &str) {
        let Some(app) = self.catalog.get(id).cloned() else {
            return;
        };
        self.errored.remove(id);
        self.load_state.remove(id);
        if let Some(view) = self.views.get(id) {
            let _ = view.set_bounds(self.rect());
            if !self.overlay_open {
                let _ = view.set_visible(true);
                let _ = view.focus();
            }
            let _ = view.load_url(&app.url);
        }
        self.emit(UiEvent::Active {
            id: Some(id.to_string()),
            name: Some(app.name.clone()),
        });
        self.emit_nav(id, true);
    }

    fn context_key(&self, id: &str) -> String {
        if self.settings.isolate_apps {
            id.to_string()
        } else {
            "_shared".to_string()
        }
    }

    fn create_view(&mut self, app: &AppEntry) -> wry::Result<()> {
        let key = self.context_key(&app.id);

        // Take the profile out of the map, build with it, put it back: the
        // builder needs `&mut`, and the map must keep the profile alive.
        let mut context = match self.contexts.remove(&key) {
            Some(context) => context,
            None => {
                let dir = self.paths.app_data(&key);
                let _ = std::fs::create_dir_all(&dir);
                WebContext::new(Some(dir))
            }
        };

        let title_proxy = self.proxy.clone();
        let title_id = app.id.clone();
        let load_proxy = self.proxy.clone();
        let load_id = app.id.clone();
        let ipc_proxy = self.proxy.clone();
        let ipc_id = app.id.clone();

        let eff_vol = self.settings.effective_volume_f64(&app.id);
        let eff_muted = self.settings.app_is_muted(&app.id) || self.settings.master_volume == 0;
        let guard = scripts::guard_script(
            &self.filters.hosts_json(),
            eff_vol,
            eff_muted,
            self.settings.block_ads,
        );

        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(&app.url)
            .with_incognito(false)
            .with_bounds(self.rect())
            .with_initialization_script(guard)
            .with_navigation_handler({
                let app = app.clone();
                move |url| crate::nav::is_allowed(&app, &url)
            })
            .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Allow)
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(UserEvent::Nav(NavState {
                    id: title_id.clone(),
                    title: Some(title),
                    loading: false,
                }));
            })
            .with_on_page_load_handler(move |event, _url| {
                let loading = matches!(event, wry::PageLoadEvent::Started);
                let _ = load_proxy.send_event(UserEvent::Nav(NavState {
                    id: load_id.clone(),
                    title: None,
                    loading,
                }));
                if !loading {
                    let _ = load_proxy.send_event(UserEvent::Loaded(load_id.clone()));
                }
            })
            .with_ipc_handler(move |request| {
                let body = request.body();
                if body.contains("\"palette\"") {
                    let _ = ipc_proxy.send_event(UserEvent::Palette);
                } else if body.contains("\"settings\"") {
                    let _ = ipc_proxy.send_event(UserEvent::OpenSettings);
                } else if body.contains("\"blocked\"") {
                    let _ = ipc_proxy.send_event(UserEvent::Blocked);
                } else if body.contains("\"media\"") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
                        if let Some(playing) = v.get("playing").and_then(|p| p.as_bool()) {
                            let _ = ipc_proxy.send_event(UserEvent::Media {
                                id: ipc_id.clone(),
                                playing,
                            });
                        }
                    }
                } else if body.contains("\"switchIndex\"") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
                        if let Some(idx) = v.get("index").and_then(|i| i.as_u64()) {
                            let _ = ipc_proxy.send_event(UserEvent::SwitchIndex(idx as usize));
                        }
                    }
                }
            });

        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            let mut builder = builder
                .with_default_context_menus(false)
                .with_browser_accelerator_keys(false);
            if let Some(dir) = &self.launch.extensions_dir {
                if crate::paths::extensions_ready(dir) {
                    builder = builder
                        .with_browser_extensions_enabled(true)
                        .with_extensions_path(dir.to_path_buf());
                    debug(format!("extensions enabled from {}", dir.display()));
                }
            }
            builder
        };

        let view = builder.build_as_child(&self.window)?;
        let zoom = (self.settings.zoom_percent.clamp(75, 150) as f64) / 100.0;
        let _ = view.zoom(zoom);

        #[cfg(target_os = "windows")]
        {
            watch_navigation_windows(&view, self.proxy.clone(), app.id.clone());
            set_webview_muted_windows(&view, eff_muted);
        }

        self.contexts.insert(key, context);
        self.views.insert(app.id.clone(), view);
        Ok(())
    }

    fn on_nav(&mut self, state: NavState) {
        if let Some(title) = state.title {
            self.titles.insert(state.id.clone(), title);
        }
        if self.active.as_deref() == Some(state.id.as_str()) {
            self.emit_nav(&state.id, state.loading);
        }
    }

    fn on_loaded(&mut self, id: &str) {
        self.apply_audio_to_view(id);
        if self.active.as_deref() == Some(id) {
            self.emit_nav(id, false);
        }
    }

    fn on_media(&mut self, id: &str, playing: bool) {
        let changed = if playing {
            self.playing.insert(id.to_string())
        } else {
            self.playing.remove(id)
        };
        if changed {
            if playing {
                self.paused.remove(id);
            }
            self.emit_status();
        }
    }

    fn on_load_ok(&mut self, id: &str) {
        let state = self.load_state.entry(id.to_string()).or_default();
        state.ok = true;
        if self.errored.remove(id) && self.active.as_deref() == Some(id) {
            if let Some(app) = self.catalog.get(id) {
                self.emit(UiEvent::Active {
                    id: Some(id.to_string()),
                    name: Some(app.name.clone()),
                });
            }
            self.emit_nav(id, false);
        }
    }

    /// A main-document load failed. On the initial load, try the app's
    /// fallbackUrl once; if that fails too (or there is none), show the error
    /// view in the shell with the webview hidden.
    fn on_load_failed(&mut self, id: &str) {
        let Some(app) = self.catalog.get(id).cloned() else {
            return;
        };
        let (ok, tried) = {
            let state = self.load_state.entry(id.to_string()).or_default();
            (state.ok, state.tried_fallback)
        };
        if ok {
            return;
        }
        if let (Some(fallback), false) = (app.fallback_url.clone(), tried) {
            if let Some(state) = self.load_state.get_mut(id) {
                state.tried_fallback = true;
            }
            debug(format!("{id}: primary load failed, trying fallback {fallback}"));
            if let Some(view) = self.views.get(id) {
                let _ = view.load_url(&fallback);
            }
            return;
        }
        debug(format!(
            "{id}: load failed{}",
            if tried { " (fallback failed too)" } else { "" }
        ));
        self.errored.insert(id.to_string());
        if let Some(view) = self.views.get(id) {
            let _ = view.set_visible(false);
        }
        if self.active.as_deref() == Some(id) {
            self.emit(UiEvent::LoadError {
                id: id.to_string(),
                name: app.name.clone(),
            });
            let _ = self.shell.focus();
        }
    }

    fn on_blocked(&mut self) {
        let total = self.filters.note_blocked();
        if total - self.last_stats >= 10 {
            self.last_stats = total;
            self.emit_stats();
        }
    }

    fn open_palette(&self) {
        let _ = self
            .shell
            .evaluate_script("window.hez && window.hez.palette && window.hez.palette();");
    }

    fn open_settings(&self) {
        let _ = self
            .shell
            .evaluate_script("window.hez && window.hez.settings && window.hez.settings();");
    }

    fn switch_index(&mut self, index: usize) {
        if let Some(id) = self.catalog.apps.get(index).map(|a| a.id.clone()) {
            self.open(&id);
        }
    }

    fn on_filters_ready(&mut self) {
        self.emit_stats();
        let hosts = self.filters.hosts_json();
        if hosts.len() > 2 {
            let script = format!("window.__hezGuardUpdate && window.__hezGuardUpdate({hosts});");
            for view in self.views.values() {
                let _ = view.evaluate_script(&script);
            }
        }
    }

    /// Cleanly drop all webviews and close embedded native apps so cookies and
    /// storage flush reliably to disk before exit.
    fn shutdown(&mut self) {
        let _ = self.settings.save(&self.paths);
        #[cfg(target_os = "windows")]
        {
            let keys: Vec<String> = self.native_apps.keys().cloned().collect();
            for key in keys {
                if let Some(mut native) = self.native_apps.remove(&key) {
                    native.close();
                }
            }
        }
        self.views.clear();
        self.contexts.clear();
    }
}

/// Optional diagnostics when `HEZFLIX_DEBUG` is set.
pub fn debug(message: String) {
    if let Some(v) = std::env::var_os("HEZ_DEBUG").or_else(|| std::env::var_os("HEZFLIX_DEBUG")) {
        let _ = v;
        eprintln!("hez: {message}");
    }
}

fn load_window_icon() -> Option<Icon> {
    Icon::from_rgba(
        crate::ICON_HEZFLIX_RGBA.to_vec(),
        crate::ICON_HEZFLIX_SIZE,
        crate::ICON_HEZFLIX_SIZE,
    )
    .ok()
}

/// Mute/unmute a WebView2 instance at the browser engine level (`ICoreWebView2_8::SetIsMuted`).
#[cfg(target_os = "windows")]
fn set_webview_muted_windows(view: &WebView, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    unsafe {
        if let Ok(wv8) = view.webview().cast::<ICoreWebView2_8>() {
            let _ = wv8.SetIsMuted(muted);
        }
    }
}

/// Hook WebView2's `NavigationCompleted` for main-document navigations and
/// forward success/failure to the event loop as `LoadOk` / `LoadFailed`.
#[cfg(target_os = "windows")]
fn watch_navigation_windows(view: &WebView, proxy: EventLoopProxy<UserEvent>, id: String) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
    use webview2_com::NavigationCompletedEventHandler;
    use wry::WebViewExtWindows;

    let mut token = 0i64;
    let result = unsafe {
        let handler = NavigationCompletedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut success = Default::default();
            if args.IsSuccess(&mut success).is_err() {
                return Ok(());
            }
            let success: bool = success.into();
            if !success {
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                if args.WebErrorStatus(&mut status).is_ok()
                    && status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                {
                    return Ok(());
                }
            }
            let event = if success {
                UserEvent::LoadOk(id.clone())
            } else {
                UserEvent::LoadFailed(id.clone())
            };
            let _ = proxy.send_event(event);
            Ok(())
        }));
        view.webview().add_NavigationCompleted(&handler, &mut token)
    };
    if let Err(err) = result {
        debug(format!("NavigationCompleted hook failed: {err}"));
    }
}

fn full_rect(window: &Window) -> Rect {
    let size: PhysicalSize<u32> = window.inner_size();
    Rect {
        position: Position::Physical(PhysicalPosition::new(0, 0)),
        size: Size::Physical(PhysicalSize::new(size.width.max(1), size.height.max(1))),
    }
}

/// Start the app. Never returns on success — the event loop owns the thread.
pub fn run(launch: Launch) -> Result<(), Box<dyn Error>> {
    let paths = Paths::resolve();
    paths.ensure()?;

    let catalog = Catalog::load(&paths);
    let settings = Settings::load(&paths);

    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    let event_loop = builder.build();
    let proxy = event_loop.create_proxy();

    let filters = FilterService::start(&paths, settings.block_ads, {
        let proxy = proxy.clone();
        move || {
            let _ = proxy.send_event(UserEvent::FiltersReady);
        }
    });

    let mut win_builder = WindowBuilder::new()
        .with_title(launch.title)
        .with_inner_size(LogicalSize::new(launch.width, launch.height))
        .with_min_inner_size(LogicalSize::new(960.0, 600.0))
        .with_decorations(false)
        .with_resizable(true)
        .with_theme(Some(Theme::Dark));
    if let Some(icon) = load_window_icon() {
        win_builder = win_builder.with_window_icon(Some(icon));
    }
    let window = win_builder.build(&event_loop)?;

    let mut host = Host::new(launch, window, proxy, paths, catalog, settings, filters)?;

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    host.shutdown();
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    host.on_window_resized()
                }
                _ => {}
            },
            Event::UserEvent(event) => match event {
                UserEvent::Cmd(cmd) => {
                    if host.handle(cmd) {
                        host.shutdown();
                        *control_flow = ControlFlow::Exit;
                    }
                }
                UserEvent::Nav(state) => host.on_nav(state),
                UserEvent::Blocked => host.on_blocked(),
                UserEvent::Loaded(id) => host.on_loaded(&id),
                UserEvent::Media { id, playing } => host.on_media(&id, playing),
                UserEvent::Palette => host.open_palette(),
                UserEvent::OpenSettings => host.open_settings(),
                UserEvent::SwitchIndex(i) => host.switch_index(i),
                UserEvent::FiltersReady => host.on_filters_ready(),
                UserEvent::LoadOk(id) => host.on_load_ok(&id),
                UserEvent::LoadFailed(id) => host.on_load_failed(&id),
                #[cfg(target_os = "windows")]
                UserEvent::NativeReady { id, hwnd } => host.on_native_ready(&id, hwnd),
                UserEvent::NativeExited { id } => host.on_native_exited(&id),
                UserEvent::DataSizesReady(sizes) => {
                    host.data_sizes = sizes;
                    host.emit_status();
                }
                UserEvent::UpdateCheckFinished(result) => host.on_update_check_finished(result),
                UserEvent::UpdateInstallerReady(result) => {
                    if host.on_update_installer_ready(result) {
                        host.shutdown();
                        *control_flow = ControlFlow::Exit;
                    }
                }
            },
            _ => {}
        }
    })
}
