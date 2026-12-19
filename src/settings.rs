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
    /// Forzado manual del puerto (casos raros); desactivado por defecto.
    pub port_override_on: bool,
    pub port_override: String,
    /// Tutorial: progreso, oferta inicial y ayudas para principiantes.
    pub learn: crate::tutorial::Progress,
    /// Biblioteca de volcados: vista, orden, agrupación y columnas.
    pub library: crate::library::Prefs,
    /// Permitir enviar volcados al Flipper Zero (por defecto, solo lectura).
    pub flipper_write: bool,
    /// Copias de seguridad automáticas de la biblioteca.
    pub backup: crate::backup::Prefs,
    pub sync: crate::sync::Prefs,
    /// Modo mapa de la biblioteca (teselas de OpenStreetMap). Desactivado por
    /// defecto: mientras lo esté, el mapa no hace ninguna petición de red.
    pub map_enabled: bool,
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
            port_override_on: false,
            port_override: String::new(),
            learn: Default::default(),
            flipper_write: false,
            library: Default::default(),
            backup: Default::default(),
            sync: Default::default(),
            map_enabled: false,
        }
    }
}

fn path() -> PathBuf {
    crate::platform::data_dir().join("config.json")
}

/// Prefijos de opciones del cliente que llevan un secreto (admite `--key=..`, `--keya`, `--oldkey`...).
const SECRET_PREFIXES: [&str; 8] = ["--key", "--pwd", "--pass", "--new", "--old", "--ak", "--ek", "--ak2"];

fn token_is_secret(t: &str) -> bool {
    let t = t.to_lowercase();
    if SECRET_PREFIXES.iter().any(|p| t.starts_with(p)) {
        return true;
    }
    // `-k`, `-p` sueltos o con el valor pegado (`-kFFFFFFFFFFFF`, `-p51243648`).
    if let Some(rest) = t.strip_prefix("-k").or_else(|| t.strip_prefix("-p"))
        && (rest.is_empty() || rest.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return true;
    }
    // Claves (12 hex) o bloques de datos con cola de sector (32 hex) escritos en la línea.
    (t.len() == 12 || t.len() == 32) && t.chars().all(|c| c.is_ascii_hexdigit())
}

/// `false` si la línea lleva claves/contraseñas o datos de pago (no se guarda en disco).
pub fn history_persistable(line: &str) -> bool {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let writes_data = toks.iter().any(|t| t.to_lowercase().starts_with("wr")) && toks.iter().any(|t| matches!(t.to_lowercase().as_str(), "-d" | "--data") || t.to_lowercase().starts_with("--data="));
    !writes_data && !toks.iter().any(|t| token_is_secret(t)) && crate::hf::mask::redact(line) == line
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        // El historial en disco no lleva claves, contraseñas ni datos de pago.
        let mut disk = self.clone();
        disk.history.retain(|l| history_persistable(l));
        if let Ok(s) = serde_json::to_string_pretty(&disk) {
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

    #[test]
    fn sec_history_not_persisted_with_secrets() {
        assert!(history_persistable("hw version"));
        assert!(!history_persistable("hf mf rdbl --blk 0 -a -k FFFFFFFFFFFF"));
        assert!(!history_persistable("lf t55xx detect -p 51243648"));
        assert!(!history_persistable("hf emv test 4111111111111111"));
        assert!(!history_persistable("hf mf chk --oldkey FFFFFFFFFFFF"));
        assert!(!history_persistable("hf mf wrbl --blk 3 --newkey A0A1A2A3A4A5"));
        assert!(!history_persistable("hf mf rdbl --blk 0 --key=FFFFFFFFFFFF"));
        assert!(!history_persistable("hf mf rdbl --blk 0 -kFFFFFFFFFFFF"));
        assert!(!history_persistable("lf t55xx write -b 1 -d 00000000 -p51243648"));
        assert!(!history_persistable("hf mf wrbl --blk 7 -d 00000000000000000000000000000000"));
        assert!(!history_persistable("hf mf wrbl --blk 7 --data=00112233"));
    }
}
