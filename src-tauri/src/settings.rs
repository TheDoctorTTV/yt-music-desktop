//! User settings, saved as settings.json in the app's config folder.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const THEMES: [&str; 10] = [
    "amethyst", "cobalt", "ruby", "graphite", "evergreen", "lagoon", "amber", "rose", "ember", "midnight",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// One of THEMES.
    pub theme: String,
    /// Which side the main sidebar is on: "left" or "right".
    pub sidebar: String,
    /// Discord Rich Presence on or off.
    pub discord: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "amethyst".into(),
            sidebar: "left".into(),
            discord: false,
        }
    }
}

impl Settings {
    /// Unknown values (from an older or hand-edited file) fall back to the defaults.
    fn cleaned(mut self) -> Self {
        let defaults = Self::default();
        if !THEMES.contains(&self.theme.as_str()) {
            self.theme = defaults.theme;
        }
        if self.sidebar != "left" && self.sidebar != "right" {
            self.sidebar = defaults.sidebar;
        }
        self
    }
}

pub struct Store {
    path: PathBuf,
    value: Mutex<Settings>,
}

impl Store {
    pub fn load(dir: PathBuf) -> Self {
        let path = dir.join("settings.json");
        let value = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_default()
            .cleaned();
        crate::info!("Settings loaded from {}: {value:?}", path.display());
        Self { path, value: Mutex::new(value) }
    }

    pub fn get(&self) -> Settings {
        self.value.lock().unwrap().clone()
    }

    /// Save new settings. Written to a temporary file first, so a crash
    /// can't leave a half-written settings.json.
    pub fn set(&self, settings: Settings) -> Result<Settings, String> {
        let settings = settings.cleaned();
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
        let temp = self.path.with_extension("json.part");
        std::fs::write(&temp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|e| e.to_string())?;
        crate::info!("Settings saved: {settings:?}");
        *self.value.lock().unwrap() = settings.clone();
        Ok(settings)
    }
}
