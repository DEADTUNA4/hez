//! Shared core for every Hezflix platform binary.
//!
//! The platform crates (`windows/`, `apple/`, `linux/`) are thin: they decide
//! where resources live and then call [`host::run`]. Everything that makes the
//! app work — window, shell UI, per-app webviews, ad blocking — lives here.

pub mod catalog;
pub mod ffi;
pub mod filters;
pub mod host;
pub mod model;
pub mod nav;
pub mod paths;
pub mod scripts;
pub mod settings;
pub mod updater;

pub const APP_NAME: &str = "Hez";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// URL the shell UI is served from. WebView2 needs a real http(s) origin for
/// `localStorage` to work, while WKWebView/WebKitGTK accept the custom scheme.
#[cfg(target_os = "windows")]
pub const SHELL_URL: &str = "http://hez.app/index.html";
#[cfg(not(target_os = "windows"))]
pub const SHELL_URL: &str = "hez://app/index.html";

pub const SHELL_HTML: &str = include_str!("../../ui/shell.html");

/// Bundled app icons, served by the shell's custom protocol at `icons/<name>.svg`.
pub const ICON_HEZFLIX_SVG: &str = include_str!("../../assets/icons/hezflix-animated.svg");
pub const ICON_YOUTUBE_SVG: &str = include_str!("../../apps/icons/youtube.svg");
pub const ICON_NFLIX_SVG: &str = include_str!("../../apps/icons/nflix.svg");
pub const ICON_TIM_STREAMS_SVG: &str = include_str!("../../apps/icons/tim-streams.svg");
pub const ICON_MUSIC_SVG: &str = include_str!("../../apps/icons/music.svg");

/// 64×64 RGBA raw window icon bytes (for taskbar / titlebar / Alt-Tab).
pub const ICON_HEZFLIX_RGBA: &[u8] = include_bytes!("../../assets/icons/hezflix-64.rgba");
pub const ICON_HEZFLIX_SIZE: u32 = 64;
