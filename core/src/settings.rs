use crate::model::Settings;
use crate::paths::Paths;

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        match std::fs::read_to_string(paths.settings_file()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => {
                let settings = Settings::default();
                let _ = settings.save(paths);
                settings
            }
        }
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        std::fs::write(paths.settings_file(), text)
    }
}
