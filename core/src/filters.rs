//! Filter-list lifecycle: fetch, cache, compile, answer queries.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

use crate::ffi::RuleEngine;
use crate::paths::Paths;

/// Always-on baseline so blocking works on a machine that never had network.
const BUNDLED: &str = include_str!("../../apps/bundled-filters.txt");

/// Remote lists, cached for a week. Each list tries its mirrors in order.
/// `easylist.to` is listed second because its certificate chain does not
/// validate against ureq's bundled roots; the adblockplus.org mirror is primary.
const LISTS: &[(&str, &[&str])] = &[
    (
        "easylist.txt",
        &[
            "https://easylist-downloads.adblockplus.org/easylist.txt",
            "https://easylist.to/easylist/easylist.txt",
        ],
    ),
    (
        "easyprivacy.txt",
        &[
            "https://easylist-downloads.adblockplus.org/easyprivacy.txt",
            "https://easylist.to/easylist/easyprivacy.txt",
        ],
    ),
    (
        "ublock-filters.txt",
        &[
            "https://ublockorigin.github.io/uAssets/filters/filters.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
        ],
    ),
    (
        "ublock-badware.txt",
        &[
            "https://ublockorigin.github.io/uAssets/filters/badware.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt",
        ],
    ),
];

const MAX_AGE: Duration = Duration::from_secs(60 * 60 * 24 * 7);

#[derive(Clone)]
pub struct FilterService {
    engine: Arc<RwLock<Option<RuleEngine>>>,
    hosts_json: Arc<RwLock<String>>,
    enabled: Arc<AtomicBool>,
    host_count: Arc<AtomicU64>,
    blocked: Arc<AtomicU64>,
}

impl FilterService {
    /// Compiles the bundled list immediately (so blocking works from the first
    /// page load) and refreshes remote lists on a background thread. `on_refresh`
    /// runs once the larger remote engine has been swapped in, so the host can
    /// update the UI counters and re-arm views that were created earlier.
    pub fn start(
        paths: &Paths,
        enabled: bool,
        on_refresh: impl FnOnce() + Send + 'static,
    ) -> Self {
        let service = Self {
            engine: Arc::new(RwLock::new(Some(RuleEngine::compile(BUNDLED)))),
            hosts_json: Arc::new(RwLock::new("[]".to_string())),
            enabled: Arc::new(AtomicBool::new(enabled)),
            host_count: Arc::new(AtomicU64::new(0)),
            blocked: Arc::new(AtomicU64::new(0)),
        };

        if let Ok(guard) = service.engine.read() {
            if let Some(engine) = guard.as_ref() {
                service.store_engine_meta(engine);
            }
        }

        let worker = service.clone();
        let dir = paths.filters_dir();
        std::thread::Builder::new()
            .name("hez-filters".into())
            .spawn(move || {
                let text = collect_lists(&dir);
                let engine = RuleEngine::compile(&text);
                if std::env::var_os("HEZFLIX_DEBUG").is_some() {
                    eprintln!(
                        "hez-filters: {} blocked hosts from {} bytes of rules",
                        engine.host_count(),
                        text.len()
                    );
                }
                worker.store_engine_meta(&engine);
                if let Ok(mut slot) = worker.engine.write() {
                    *slot = Some(engine);
                }
                on_refresh();
            })
            .ok();

        service
    }

    fn store_engine_meta(&self, engine: &RuleEngine) {
        if let Ok(mut hosts) = self.hosts_json.write() {
            *hosts = engine.hosts_json();
        }
        self.host_count
            .store(engine.host_count() as u64, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn is_blocked(&self, url: &str) -> bool {
        if !self.enabled() {
            return false;
        }
        let Ok(guard) = self.engine.read() else {
            return false;
        };
        match guard.as_ref() {
            Some(engine) => engine.is_blocked(url),
            None => false,
        }
    }

    /// JSON array of blocked hostnames, for the in-page guard script.
    pub fn hosts_json(&self) -> String {
        self.hosts_json
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "[]".to_string())
    }

    /// WebKit content-blocker rules (macOS `WKContentRuleList`,
    /// Linux `WebKitUserContentFilter`).
    pub fn webkit_rules_json(&self) -> String {
        let Ok(guard) = self.engine.read() else {
            return "[]".to_string();
        };
        match guard.as_ref() {
            Some(engine) => engine.webkit_rules_json(),
            None => "[]".to_string(),
        }
    }

    pub fn host_count(&self) -> u64 {
        self.host_count.load(Ordering::Relaxed)
    }

    pub fn note_blocked(&self) -> u64 {
        self.blocked.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn blocked_count(&self) -> u64 {
        self.blocked.load(Ordering::Relaxed)
    }
}

/// Concatenate cached lists, refreshing anything stale or missing.
fn collect_lists(dir: &std::path::Path) -> String {
    let mut out = String::with_capacity(4 * 1024 * 1024);
    out.push_str(BUNDLED);
    out.push('\n');

    let client = agent();

    for (name, urls) in LISTS {
        let path = dir.join(name);
        if is_fresh(&path) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push_str(&text);
                out.push('\n');
                continue;
            }
        }
        let fetched = urls.iter().find_map(|url| download(&client, url).ok());
        match fetched {
            Some(text) => {
                let _ = std::fs::write(&path, &text);
                out.push_str(&text);
                out.push('\n');
            }
            None => {
                // Keep whatever we already had, even if stale.
                if let Ok(text) = std::fs::read_to_string(&path) {
                    out.push_str(&text);
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn is_fresh(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.len() < 1024 {
        return false;
    }
    match meta.modified() {
        Ok(modified) => SystemTime::now()
            .duration_since(modified)
            .map(|age| age < MAX_AGE)
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// ureq 3 defaults to a Rustls provider even when only `native-tls` is compiled
/// in, so the provider has to be selected explicitly. NativeTls means SChannel
/// on Windows, Security.framework on macOS and OpenSSL on Linux.
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .tls_config(tls)
        .build();
    ureq::Agent::new_with_config(config)
}

fn download(agent: &ureq::Agent, url: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut response = agent.get(url).call()?;
    Ok(response.body_mut().read_to_string()?)
}
