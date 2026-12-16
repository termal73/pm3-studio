//! Biblioteca de volcados: índice pequeño (`library.json`) con etiqueta y notas
//! sobre los ficheros de la carpeta de volcados.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    MifareClassic,
    T55xx,
    Keys,
    // [A]
    HfDump,
    Other,
    // [C]
    Trace,
    Transit,
    // [/C]
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::MifareClassic => "kind-mfc",
            Kind::T55xx => "kind-t55",
            Kind::Keys => "kind-keys",
            Kind::HfDump => "hf-kind-dump", // [A]
            Kind::Other => "kind-other",
            // [C]
            Kind::Trace => "trace-kind",
            Kind::Transit => "tr-kind",
            // [/C]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub uid: Option<String>,
    pub card: String,
    pub created: u64,
    pub label: String,
    pub notes: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub entries: Vec<Entry>,
}

fn index_path() -> PathBuf {
    crate::platform::data_dir().join("library.json")
}

/// Mira un fichero y deduce tipo, UID y descripción.
pub fn inspect(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let data = std::fs::read(path).ok()?;
    let created = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mk = |kind, uid: Option<String>, card: String| Entry { path: path.to_path_buf(), kind, uid, card, created, label: String::new(), notes: String::new() };
    if name.starts_with("lf-t55xx") || name.contains("t55") {
        return Some(mk(Kind::T55xx, None, "T55xx".into()));
    }
    // [C]
    if name.ends_with(".trace") {
        return Some(mk(Kind::Trace, None, crate::tr!("trace-kind")));
    }
    if let Some(card) = crate::transit::library_card(&data) {
        return Some(mk(Kind::Transit, None, card));
    }
    // [/C]
    // [A]
    if let Some((card, uid)) = crate::hf::inspect_dump(&data, &name) {
        return Some(mk(Kind::HfDump, uid, card));
    }
    match crate::export::import_bytes(&data, &name) {
        Ok(crate::export::Imported::Mfc(d, _)) => Some(mk(Kind::MifareClassic, Some(d.uid()), format!("MIFARE Classic {}", d.size.label()))),
        Ok(crate::export::Imported::Keys(k)) => Some(mk(Kind::Keys, None, format!("{} keys", k.len()))),
        Ok(crate::export::Imported::Unsupported(t)) => Some(mk(Kind::Other, None, t)),
        Err(_) => None,
    }
}

impl Library {
    pub fn load() -> Library {
        std::fs::read_to_string(index_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(index_path(), s);
        }
    }

    /// Añade los ficheros nuevos de la carpeta de volcados y olvida los borrados.
    pub fn refresh(&mut self, dir: &Path) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.path.exists());
        let mut changed = before != self.entries.len();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for f in rd.flatten() {
                let p = f.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if !["bin", "eml", "json", "nfc", "mct", "dic", "trace" /* [C] */, "picopass"].contains(&ext.as_str()) || self.entries.iter().any(|e| e.path == p) {
                    continue;
                }
                // Los ficheros de claves que genera autopwn acompañan al volcado.
                if let Some(e) = inspect(&p) {
                    self.entries.push(e);
                    changed = true;
                }
            }
        }
        self.entries.sort_by_key(|a| std::cmp::Reverse(a.created));
        changed
    }

    pub fn add(&mut self, e: Entry) {
        self.entries.retain(|x| x.path != e.path);
        self.entries.insert(0, e);
    }

    pub fn filter(&self, q: &str) -> Vec<usize> {
        let q = q.to_lowercase();
        (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                q.is_empty()
                    || e.label.to_lowercase().contains(&q)
                    || e.notes.to_lowercase().contains(&q)
                    || e.card.to_lowercase().contains(&q)
                    || e.uid.as_deref().unwrap_or("").to_lowercase().contains(&q)
                    || e.path.to_string_lossy().to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn delete(&mut self, i: usize) -> std::io::Result<()> {
        let e = self.entries.remove(i);
        std::fs::remove_file(e.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_and_filters() {
        let dir = std::env::temp_dir().join(format!("pm3gui-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = crate::mock::mock_dump();
        std::fs::write(dir.join("hf-mf-3AF73501-dump.bin"), d.to_bin()).unwrap();
        std::fs::write(dir.join("keys.dic"), "FFFFFFFFFFFF\n").unwrap();
        std::fs::write(dir.join("junk.bin"), [1u8, 2, 3]).unwrap();
        let mut lib = Library::default();
        assert!(lib.refresh(&dir));
        assert_eq!(lib.entries.len(), 2);
        let mfc = lib.entries.iter().position(|e| e.kind == Kind::MifareClassic).unwrap();
        assert_eq!(lib.entries[mfc].uid.as_deref(), Some("3AF73501"));
        lib.entries[mfc].label = "Portal".into();
        assert_eq!(lib.filter("portal"), vec![mfc]);
        assert_eq!(lib.filter("3af7").len(), 1);
        lib.delete(mfc).unwrap();
        assert!(!dir.join("hf-mf-3AF73501-dump.bin").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
