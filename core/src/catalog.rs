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
                    if let Some(music) = bundled
                        .apps
                        .iter()
                        .find(|app| app.id == "music" && app.is_native())
                    {
                        if let Some(user_music) =
                            catalog.apps.iter_mut().find(|app| app.id == "music")
                        {
                            if !user_music.is_native()
                                || user_music.native_exe != music.native_exe
                                || !user_music.url.is_empty()
                                || user_music.name != music.name
                            {
                                user_music.name = music.name.clone();
                                user_music.url.clear();
                                user_music.kind = music.kind.clone();
                                user_music.native_exe = music.native_exe.clone();
                                upgraded = true;
                            }
                        } else {
                            catalog.apps.push(music.clone());
                            upgraded = true;
                        }

                        let old_len = catalog.apps.len();
                        catalog.apps.retain(|app| {
                            !(app.id == "aeri" && app.native_exe == music.native_exe)
                        });
                        upgraded |= catalog.apps.len() != old_len;
                    }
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
                    // Ensure any other bundled native apps are present if the user's
                    // catalog predates them.
                    for def in &bundled.apps {
                        if def.is_native()
                            && def.id != "music"
                            && !catalog.apps.iter().any(|a| a.id == def.id)
                        {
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

    fn load_isolated(catalog: &Catalog) -> Catalog {
        let root = std::env::temp_dir().join(format!(
            "hez-catalog-migration-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("create isolated catalog directory");
        let paths = crate::paths::Paths {
            cache: root.join("cache"),
            root: root.clone(),
        };
        std::fs::write(
            paths.catalog_file(),
            serde_json::to_vec(catalog).expect("serialize user catalog"),
        )
        .expect("write user catalog");

        let migrated = Catalog::load(&paths);
        std::fs::remove_dir_all(root).expect("remove isolated catalog directory");
        migrated
    }

    #[test]
    fn bundled_catalog_exposes_aeri_as_a_native_app() {
        let catalog: Catalog =
            serde_json::from_str(DEFAULT_CATALOG).expect("valid bundled catalog");
        let music = catalog
            .get("music")
            .expect("Music should be available in the app catalog");

        assert_eq!(catalog.apps.len(), 4);
        assert!(music.is_native());
        assert_eq!(music.name, "Aeri");
        assert_eq!(music.native_exe.as_deref(), Some("ytm-rs.exe"));
        assert!(catalog.get("aeri").is_none());
    }

    #[test]
    fn upgrades_legacy_music_and_removes_duplicate_aeri_entry() {
        let mut legacy: Catalog =
            serde_json::from_str(DEFAULT_CATALOG).expect("valid bundled catalog");
        let music = legacy
            .apps
            .iter_mut()
            .find(|app| app.id == "music")
            .expect("Music should be in the catalog");
        music.url = "https://music.youtube.com".into();
        music.kind = None;
        music.native_exe = None;

        let mut duplicate = music.clone();
        duplicate.id = "aeri".into();
        duplicate.name = "Aeri".into();
        duplicate.url.clear();
        duplicate.kind = Some("native".into());
        duplicate.native_exe = Some("ytm-rs.exe".into());
        legacy.apps.push(duplicate);

        let migrated = load_isolated(&legacy);
        let music = migrated.get("music").expect("Music should remain");
        assert_eq!(migrated.apps.len(), 4);
        assert!(music.is_native());
        assert!(music.url.is_empty());
        assert_eq!(music.name, "Aeri");
        assert!(migrated.get("aeri").is_none());

    }

    #[test]
    fn renames_the_previous_native_music_entry_and_removes_duplicate_aeri() {
        let mut previous: Catalog =
            serde_json::from_str(DEFAULT_CATALOG).expect("valid bundled catalog");
        let music = previous
            .apps
            .iter_mut()
            .find(|app| app.id == "music")
            .expect("Music should be in the catalog");
        music.name = "Music".into();

        let mut duplicate = music.clone();
        duplicate.id = "aeri".into();
        duplicate.name = "Aeri".into();
        previous.apps.push(duplicate);

        let migrated = load_isolated(&previous);
        let music = migrated.get("music").expect("Music slot should remain");
        assert_eq!(migrated.apps.len(), 4);
        assert_eq!(music.name, "Aeri");
        assert!(music.is_native());
        assert!(migrated.get("aeri").is_none());
    }
}
