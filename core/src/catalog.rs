pub use crate::model::Catalog;
use crate::paths::Paths;

const DEFAULT_CATALOG: &str = include_str!("../../apps/catalog.json");

impl Catalog {
    /// Bundled catalog, overlaid with the user's editable copy when present.
    /// Older user copies are gently upgraded so new bundled icons (like YouTube)
    /// and native apps (like Aeri) appear without clobbering custom apps.
    pub fn load(paths: &Paths) -> Self {
        let bundled: Catalog = serde_json::from_str(DEFAULT_CATALOG).unwrap_or(Catalog {
            version: 1,
            apps: Vec::new(),
        });
        let mut catalog = bundled.clone();

        let user_file = paths.catalog_file();
        let mut upgraded = false;
        if let Ok(text) = std::fs::read_to_string(&user_file) {
            if let Ok(user) = serde_json::from_str::<Catalog>(&text) {
                if !user.apps.is_empty() {
                    catalog = user;
                    // Backfill bundled icon_url / native metadata for matching built-in IDs.
                    for app in &mut catalog.apps {
                        if let Some(def) = bundled.apps.iter().find(|b| b.id == app.id) {
                            if app.icon_url.is_none() && def.icon_url.is_some() {
                                app.icon_url = def.icon_url.clone();
                                upgraded = true;
                            }
                            if app.kind.is_none() && def.kind.is_some() {
                                app.kind = def.kind.clone();
                                upgraded = true;
                            }
                            if app.native_exe.is_none() && def.native_exe.is_some() {
                                app.native_exe = def.native_exe.clone();
                                upgraded = true;
                            }
                        }
                    }
                    // Ensure bundled native Music app is present if the user's older
                    // catalog predated it.
                    for def in &bundled.apps {
                        if def.is_native() && !catalog.apps.iter().any(|a| a.id == def.id) {
                            catalog.apps.push(def.clone());
                            upgraded = true;
                        }
                    }
                }
            }
        } else {
            // First run: drop an editable copy next to settings.json.
            upgraded = true;
        }

        for app in &mut catalog.apps {
            app.id = app.id.trim().to_string();
            if app.id.is_empty() {
                app.id = slug(&app.name);
            }
            if app.icon.trim().is_empty() {
                app.icon = app.initial();
            }
            app.fallback_url = app
                .fallback_url
                .take()
                .map(|url| url.trim().to_string())
                .filter(|url| !url.is_empty());
            app.icon_url = app
                .icon_url
                .take()
                .map(|url| url.trim().to_string())
                .filter(|url| !url.is_empty());
        }
        catalog
            .apps
            .retain(|a| !a.id.is_empty() && (!a.url.trim().is_empty() || a.is_native()));

        if upgraded {
            let _ = catalog.save(paths);
        }

        catalog
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        std::fs::write(paths.catalog_file(), text)
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::{Catalog, DEFAULT_CATALOG};

    #[test]
    fn bundled_catalog_exposes_aeri_as_a_native_app() {
        let catalog: Catalog =
            serde_json::from_str(DEFAULT_CATALOG).expect("valid bundled catalog");
        let aeri = catalog
            .get("aeri")
            .expect("Aeri should be available in the app catalog");

        assert!(aeri.is_native());
        assert_eq!(aeri.native_exe.as_deref(), Some("ytm-rs.exe"));
    }
}
