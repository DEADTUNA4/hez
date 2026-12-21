use std::path::{Path, PathBuf};

/// Where Hezflix keeps its data. `HEZFLIX_HOME` overrides everything, which is
/// handy for tests and for keeping a portable copy on a USB stick.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    pub fn resolve() -> Self {
        if let Some(dir) = std::env::var_os("HEZFLIX_HOME") {
            let root = PathBuf::from(dir);
            let cache = root.join("cache");
            return Self { root, cache };
        }

        #[cfg(target_os = "windows")]
        {
            let appdata = env_dir("APPDATA");
            let root = match &appdata {
                Some(p) => {
                    let hez = p.join("Hez");
                    let legacy = p.join("Hezflix");
                    // Preserve existing cookies/settings if the user already has Hezflix data.
                    if hez.exists() || !legacy.exists() {
                        hez
                    } else {
                        legacy
                    }
                }
                None => PathBuf::from(".").join("Hez"),
            };
            let cache = env_dir("LOCALAPPDATA")
                .map(|p| {
                    let hez = p.join("Hez").join("cache");
                    let legacy = p.join("Hezflix").join("cache");
                    if hez.exists() || !legacy.exists() {
                        hez
                    } else {
                        legacy
                    }
                })
                .unwrap_or_else(|| root.join("cache"));
            return Self { root, cache };
        }

        #[cfg(target_os = "macos")]
        {
            let home = env_dir("HOME").unwrap_or_else(|| PathBuf::from("."));
            return Self {
                root: home
                    .join("Library")
                    .join("Application Support")
                    .join("Hezflix"),
                cache: home.join("Library").join("Caches").join("Hezflix"),
            };
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let home = env_dir("HOME").unwrap_or_else(|| PathBuf::from("."));
            let root = env_dir("XDG_CONFIG_HOME")
                .unwrap_or_else(|| home.join(".config"))
                .join("hezflix");
            let cache = env_dir("XDG_CACHE_HOME")
                .unwrap_or_else(|| home.join(".cache"))
                .join("hezflix");
            return Self { root, cache };
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::create_dir_all(&self.cache)?;
        std::fs::create_dir_all(self.filters_dir())?;
        std::fs::create_dir_all(self.shell_data())?;
        Ok(())
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn catalog_file(&self) -> PathBuf {
        self.root.join("catalog.json")
    }

    /// WebView2 / WKWebView profile directory for the shell UI itself.
    pub fn shell_data(&self) -> PathBuf {
        self.root.join("shell-data")
    }

    /// Isolated profile (cookies, storage, cache) for one app.
    pub fn app_data(&self, key: &str) -> PathBuf {
        self.root.join("apps").join(sanitize(key)).join("data")
    }

    pub fn filters_dir(&self) -> PathBuf {
        self.cache.join("filters")
    }

    pub fn extensions_dir(&self) -> PathBuf {
        self.root.join("extensions")
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn sanitize(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "app".to_string()
    } else {
        cleaned
    }
}

/// True when `dir` can be handed to the webview backend as an extensions folder.
///
/// wry's Windows loader calls `AddBrowserExtension` on *every* entry of the
/// folder, so one stray file (a README, a `.gitkeep`, a half-extracted zip)
/// makes every app fail to open. Require at least one entry and nothing but
/// unpacked extensions (a directory with a manifest.json).
pub fn extensions_ready(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join("manifest.json").is_file() {
            return false;
        }
        count += 1;
    }
    count > 0
}

/// Locate a bundled extension folder (uBO Lite) in dev and packaged layouts.
pub fn find_extensions_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(dir) = std::env::var_os("HEZ_EXTENSIONS").or_else(|| std::env::var_os("HEZFLIX_EXTENSIONS")) {
        candidates.push(PathBuf::from(dir));
    }
    for base in [std::env::current_dir().ok(), std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf))]
        .into_iter()
        .flatten()
    {
        let mut dir = Some(base.as_path());
        for _ in 0..4 {
            if let Some(d) = dir {
                candidates.push(d.join("resources").join("extensions"));
                dir = d.parent();
            }
        }
    }

    candidates.into_iter().find(|p| extensions_ready(p))
}

/// Locate a bundled native companion executable (e.g. `ytm-rs.exe` / Aeri).
pub fn find_native_exe(exe_name: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if exe_name.eq_ignore_ascii_case("ytm-rs.exe") {
        if let Some(custom) = std::env::var_os("HEZ_MUSIC_EXE").or_else(|| std::env::var_os("HEZFLIX_MUSIC_EXE")) {
            candidates.push(PathBuf::from(custom));
        }
    }

    for base in [std::env::current_dir().ok(), std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf))]
        .into_iter()
        .flatten()
    {
        let mut dir = Some(base.as_path());
        for _ in 0..4 {
            if let Some(d) = dir {
                candidates.push(d.join("resources").join("music").join(exe_name));
                dir = d.parent();
            }
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Best-effort recursive directory size for showing saved cookie/session storage.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        } else if p.is_dir() {
            total += dir_size(&p);
        }
    }
    total
}
