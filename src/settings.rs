//! Ajustes persistentes en `<datos>/config.json`.

use crate::i18n::LangPref;
use crate::session::Backend;
use crate::theme::ThemePref;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Ejecutable del cliente (o su carpeta). `None` = detección automática.
    pub client_path: Option<PathBuf>,
    pub backend: Backend,
    /// Simulación: las órdenes de escritura no se envían.
    pub dry_run: bool,
    pub theme: ThemePref,
    pub lang: LangPref,
    pub cyber_glow: bool,
    pub cyber_scanlines: bool,
    pub favorites: Vec<String>,
    pub recents: Vec<String>,
    pub history: Vec<String>,
    pub skipped_build: Option<String>,
    pub remind_after: u64,
    pub setup_done: bool,
    pub preferred_port: Option<String>,
    // [B]
    /// Forzado manual del puerto (casos raros); desactivado por defecto.
    pub port_override_on: bool,
    pub port_override: String,
    // [/B]
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            client_path: None,
            backend: Backend::Persistent,
            dry_run: false,
            theme: ThemePref::System,
            lang: LangPref::System,
            cyber_glow: true,
            cyber_scanlines: false,
            favorites: Vec::new(),
            recents: Vec::new(),
            history: Vec::new(),
            skipped_build: None,
            remind_after: 0,
            setup_done: false,
            preferred_port: None,
            // [B]
            port_override_on: false,
            port_override: String::new(),
            // [/B]
        }
    }
}

fn path() -> PathBuf {
    crate::platform::data_dir().join("config.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = path().with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, path());
            }
        }
    }

    pub fn push_recent(&mut self, name: &str) {
        self.recents.retain(|r| r != name);
        self.recents.insert(0, name.to_string());
        self.recents.truncate(20);
    }

    pub fn push_history(&mut self, line: &str) {
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
        }
        let n = self.history.len();
        if n > 500 {
            self.history.drain(..n - 500);
        }
    }

    pub fn toggle_favorite(&mut self, name: &str) {
        if let Some(i) = self.favorites.iter().position(|f| f == name) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(name.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recents_and_history() {
        let mut s = Settings::default();
        s.push_recent("hw version");
        s.push_recent("hf search");
        s.push_recent("hw version");
        assert_eq!(s.recents, vec!["hw version", "hf search"]);
        s.push_history("hw ping");
        s.push_history("hw ping");
        assert_eq!(s.history.len(), 1);
        s.toggle_favorite("lf search");
        assert_eq!(s.favorites, vec!["lf search"]);
        s.toggle_favorite("lf search");
        assert!(s.favorites.is_empty());
    }

    #[test]
    fn old_config_loads_with_defaults() {
        let s: Settings = serde_json::from_str("{\"dry_run\":true}").unwrap();
        assert!(s.dry_run);
        assert!(s.cyber_glow);
    }
}
