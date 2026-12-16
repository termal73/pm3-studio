//! Volcado actual para el pre-relleno de formularios: el último volcado que
//! el cliente guardó al leer (`dump`, `autopwn`…), el que se abrió en el editor
//! o en la biblioteca. Las órdenes que cargan un volcado (`cload`, `restore`,
//! `eload`…) reciben esa ruta en su opción de fichero, con la extensión que
//! acepten, y el fichero de claves que lo acompaña (`*-key.bin`).

use crate::commands::{Command, OptSpec, ValueKind};
use crate::parse::hf::MfcSize;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Un volcado conocido: fichero, familia de órdenes, UID y momento.
#[derive(Clone, Debug, PartialEq)]
pub struct DumpRef {
    pub path: PathBuf,
    /// Prefijo de órdenes (`hf mf`, `hf mfu`, `lf t55xx`…).
    pub family: String,
    pub uid: Option<String>,
    pub at: SystemTime,
    /// Tamaño MIFARE Classic si se conoce (para `--1k`/`--4k`…).
    pub mfc_size: Option<MfcSize>,
}

/// Qué fichero espera una opción.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOpt {
    Dump,
    Keys,
}

/// Últimos volcados, el más reciente al final.
#[derive(Default)]
pub struct DumpHistory {
    pub items: Vec<DumpRef>,
    /// Rutas ya vistas en el editor (para notar los cambios una sola vez).
    pub seen_mf: Option<PathBuf>,
    pub seen_mfu: Option<PathBuf>,
}

const MAX: usize = 8;

/// Órdenes que leen un volcado existente (y no lo escriben).
const LOADERS: [&str; 8] = ["restore", "cload", "gload", "eload", "load", "view", "mad", "decrypt"];

impl DumpHistory {
    /// Anota un volcado guardado por el cliente: familia y UID por el nombre.
    pub fn note_saved(&mut self, path: &Path) -> bool {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if is_ours(&name) || is_key_file(&name) {
            return false;
        }
        let Some((family, uid)) = family_from_name(&name) else { return false };
        let size = mfc_size_of(path);
        self.note(path, &family, uid, size);
        true
    }

    /// Anota un volcado con familia conocida (abierto en el editor o la biblioteca).
    pub fn note(&mut self, path: &Path, family: &str, uid: Option<String>, mfc_size: Option<MfcSize>) {
        let stem = stem_key(path);
        self.items.retain(|d| stem_key(&d.path) != stem);
        let uid = uid.map(|u| u.replace(' ', "").to_uppercase()).filter(|u| !u.is_empty());
        self.items.push(DumpRef { path: path.to_path_buf(), family: family.to_string(), uid, at: SystemTime::now(), mfc_size });
        let n = self.items.len();
        if n > MAX {
            self.items.drain(..n - MAX);
        }
    }

    /// Volcado más reciente de la familia de la orden.
    pub fn best_for(&self, cmd: &str) -> Option<&DumpRef> {
        self.items.iter().rev().find(|d| in_family(cmd, &d.family))
    }
}

/// `hf mf cload` pertenece a `hf mf`; `hf mfu restore` no.
pub fn in_family(cmd: &str, family: &str) -> bool {
    cmd == family || cmd.starts_with(&format!("{family} "))
}

/// Ficheros temporales de la propia aplicación (no son lecturas).
fn is_ours(name: &str) -> bool {
    name.to_lowercase().starts_with("pm3-studio-")
}

fn is_key_file(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("-key.") || n.ends_with(".dic")
}

/// Ruta sin extensión: `.bin`, `.eml` y `.json` del mismo volcado son uno solo.
fn stem_key(p: &Path) -> PathBuf {
    p.with_extension("")
}

fn is_hex_id(s: &str) -> bool {
    s.len() >= 8 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Familia y UID a partir del nombre que pone el cliente:
/// `hf-mf-3AF73501-dump.bin` → (`hf mf`, `3AF73501`), `lf-t55xx-dump.bin` → (`lf t55xx`, —).
pub fn family_from_name(name: &str) -> Option<(String, Option<String>)> {
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(name);
    let mut it = stem.split('-');
    let band = it.next()?.to_lowercase();
    if band != "hf" && band != "lf" {
        return None;
    }
    let mut fam: Vec<String> = Vec::new();
    let mut uid = None;
    for tok in it {
        let l = tok.to_lowercase();
        if l == "dump" || l == "key" || l.starts_with("dump") {
            break;
        }
        if is_hex_id(tok) && !fam.is_empty() {
            uid = Some(tok.to_uppercase());
            break;
        }
        fam.push(match l.as_str() {
            "em4x05" | "4x05" => "em 4x05".into(),
            "em4x50" | "4x50" => "em 4x50".into(),
            "em4x70" | "4x70" => "em 4x70".into(),
            _ => l,
        });
    }
    if fam.is_empty() {
        return None;
    }
    Some((format!("{band} {}", fam.join(" ")), uid))
}

/// Tamaño de un volcado MIFARE Classic por la longitud del binario.
fn mfc_size_of(p: &Path) -> Option<MfcSize> {
    let bin = p.with_extension("bin");
    let len = std::fs::metadata(&bin).ok()?.len();
    Some(match len {
        320 => MfcSize::Mini,
        1024 => MfcSize::K1,
        2048 => MfcSize::K2,
        4096 => MfcSize::K4,
        _ => return None,
    })
}

/// ¿Qué fichero espera esta opción de esta orden? `None` = ninguno que rellenar.
/// Las opciones de salida (`dump -f`, `esave -f`) nunca se rellenan.
pub fn classify(cmd: &Command, o: &OptSpec) -> Option<FileOpt> {
    if o.is_flag() || o.kind != Some(ValueKind::File) {
        return None;
    }
    let last = cmd.name.rsplit(' ').next().unwrap_or("");
    let desc = o.description.to_lowercase();
    let long = o.long.as_deref().unwrap_or("");
    if o.library.as_deref() == Some("keys") {
        // Diccionarios de `chk`/`autopwn`: los elige el usuario.
        return None;
    }
    if !LOADERS.contains(&last) {
        return None;
    }
    if long == "--kfn" || long == "--keys" || desc.contains("key file") || desc.contains("keyfile") || desc.contains("key filename") {
        return Some(FileOpt::Keys);
    }
    if o.library.as_deref() == Some("dumps") || desc.contains("dump") || desc.contains("file") || desc.contains("restore") {
        return Some(FileOpt::Dump);
    }
    None
}

/// Extensiones aceptadas por la opción, en orden de preferencia. Si la ayuda
/// nombra formatos se respetan; si no, el binario (el cliente lo escribe
/// junto al `.json` y al `.eml`).
pub fn exts_for(o: &OptSpec) -> Vec<&'static str> {
    let d = o.description.to_lowercase();
    let mut named: Vec<(usize, &'static str)> = ["bin", "eml", "json"].iter().filter_map(|e| d.find(*e).filter(|i| word_at(&d, *i, e.len())).map(|i| (i, *e))).collect();
    named.sort();
    if named.is_empty() { vec!["bin", "json", "eml"] } else { named.into_iter().map(|x| x.1).collect() }
}

fn word_at(s: &str, i: usize, n: usize) -> bool {
    let b = s.as_bytes();
    let before = i == 0 || !b[i - 1].is_ascii_alphanumeric();
    let after = i + n >= b.len() || !b[i + n].is_ascii_alphanumeric();
    before && after
}

/// El mismo volcado con la primera extensión aceptada que exista en disco.
pub fn variant(p: &Path, exts: &[&str]) -> Option<PathBuf> {
    exts.iter().map(|e| p.with_extension(e)).find(|c| c.exists())
}

/// Fichero de claves que el cliente guarda junto al volcado:
/// `hf-mf-<UID>-dump.bin` → `hf-mf-<UID>-key.bin`.
pub fn key_file(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().to_string();
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(&name);
    let base = stem.strip_suffix("-dump").unwrap_or(stem);
    let base = base.rsplit_once("-dump-").map(|x| x.0).unwrap_or(base);
    let k = p.with_file_name(format!("{base}-key.bin"));
    k.exists().then_some(k)
}

/// Rutas de los ficheros que el cliente dice haber guardado
/// (`Saved 1024 bytes to binary file `…``).
pub fn saved_paths(lines: &[String]) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for l in lines {
        let low = l.to_lowercase();
        if !(low.contains("saved") || low.contains("save")) {
            continue;
        }
        if let Some(f) = l.split('`').nth(1) {
            let ext = f.rsplit('.').next().unwrap_or("").to_lowercase();
            if matches!(ext.as_str(), "bin" | "eml" | "json") {
                v.push(PathBuf::from(f));
            }
        }
    }
    v
}

/// Lo que se rellena en un formulario: (índice de opción, valor).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fill {
    pub values: Vec<(usize, String)>,
    /// Modificador de tamaño a marcar (`--1k`…), si la orden lo admite.
    pub size_flag: Option<&'static str>,
}

/// Calcula el relleno de los ficheros de `cmd` con el volcado `d`.
pub fn fill_for(cmd: &Command, d: &DumpRef) -> Fill {
    let mut f = Fill::default();
    for (i, o) in cmd.options.iter().enumerate() {
        match classify(cmd, o) {
            Some(FileOpt::Dump) => {
                if let Some(p) = variant(&d.path, &exts_for(o)) {
                    f.values.push((i, p.display().to_string()));
                }
            }
            Some(FileOpt::Keys) => {
                if let Some(k) = key_file(&d.path) {
                    f.values.push((i, k.display().to_string()));
                }
            }
            None => {}
        }
    }
    if !f.values.is_empty()
        && let Some(s) = d.mfc_size
        && cmd.options.iter().any(|o| o.long.as_deref() == Some(s.flag()))
    {
        f.size_flag = Some(s.flag());
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Catalog;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3-studio-dumpctx-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_to_family_and_uid() {
        assert_eq!(family_from_name("hf-mf-3AF73501-dump.bin"), Some(("hf mf".into(), Some("3AF73501".into()))));
        assert_eq!(family_from_name("hf-mfu-04A1B2C3D4E5F6-dump.json"), Some(("hf mfu".into(), Some("04A1B2C3D4E5F6".into()))));
        assert_eq!(family_from_name("lf-t55xx-dump.bin"), Some(("lf t55xx".into(), None)));
        assert_eq!(family_from_name("lf-em4x05-01020304-dump.bin").map(|x| x.0), Some("lf em 4x05".into()));
        assert_eq!(family_from_name("garaje.bin"), None);
    }

    #[test]
    fn most_recent_of_the_family_wins() {
        let mut h = DumpHistory::default();
        h.note(Path::new("a/hf-mf-11111111-dump.bin"), "hf mf", Some("11111111".into()), None);
        h.note(Path::new("a/hf-mfu-0411223344-dump.bin"), "hf mfu", None, None);
        h.note(Path::new("a/hf-mf-22222222-dump.bin"), "hf mf", Some("22222222".into()), None);
        assert_eq!(h.best_for("hf mf cload").and_then(|d| d.uid.clone()).as_deref(), Some("22222222"));
        assert_eq!(h.best_for("hf mfu restore").map(|d| d.family.as_str()), Some("hf mfu"));
        assert!(h.best_for("hf iclass restore").is_none());
        // El mismo volcado en otro formato no se duplica.
        h.note(Path::new("a/hf-mf-11111111-dump.json"), "hf mf", None, None);
        assert_eq!(h.items.len(), 3);
        assert_eq!(h.best_for("hf mf eload").map(|d| d.path.clone()), Some(PathBuf::from("a/hf-mf-11111111-dump.json")));
        // Los temporales de la aplicación y los ficheros de claves no cuentan.
        assert!(!h.note_saved(Path::new("a/pm3-studio-write-11111111.bin")));
        assert!(!h.note_saved(Path::new("a/hf-mf-11111111-key.bin")));
    }

    #[test]
    fn saved_lines() {
        let l = vec!["[+] Saved 1024 bytes to binary file `C:\\d\\hf-mf-3AF73501-dump.bin`".to_string(), "[+] Saved to json file `C:\\d\\hf-mf-3AF73501-dump.json`".into(), "[=] nada".into()];
        let p = saved_paths(&l);
        assert_eq!(p.len(), 2);
        assert!(p[0].to_string_lossy().ends_with("dump.bin"));
    }

    #[test]
    fn extension_and_key_pairing() {
        let dir = tmp("ext");
        let base = dir.join("hf-mf-3AF73501-dump.bin");
        // Solo existe el .json: se elige aunque se prefiera .bin.
        std::fs::write(base.with_extension("json"), "{}").unwrap();
        let o = OptSpec { long: Some("--file".into()), placeholder: Some("fn".into()), kind: Some(ValueKind::File), description: "Specify a filename for dump file".into(), ..Default::default() };
        assert_eq!(variant(&base, &exts_for(&o)), Some(base.with_extension("json")));
        std::fs::write(&base, [0u8; 1024]).unwrap();
        assert_eq!(variant(&base, &exts_for(&o)), Some(base.clone()));
        // La ayuda que nombra formatos manda.
        let eml = OptSpec { description: "filename of dump (eml)".into(), ..o.clone() };
        assert_eq!(exts_for(&eml), vec!["eml"]);
        assert!(key_file(&base).is_none());
        std::fs::write(dir.join("hf-mf-3AF73501-key.bin"), [0u8; 12]).unwrap();
        assert_eq!(key_file(&base), Some(dir.join("hf-mf-3AF73501-key.bin")));
        assert_eq!(mfc_size_of(&base), Some(MfcSize::K1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// cload, restore y eload del catálogo reciben el volcado; dump (salida) no.
    #[test]
    fn loaders_get_the_dump() {
        let dir = tmp("cat");
        let base = dir.join("hf-mf-3AF73501-dump.bin");
        std::fs::write(&base, [0u8; 4096]).unwrap();
        std::fs::write(dir.join("hf-mf-3AF73501-key.bin"), [0u8; 12]).unwrap();
        let mut h = DumpHistory::default();
        assert!(h.note_saved(&base));
        let d = h.best_for("hf mf cload").unwrap().clone();
        assert_eq!(d.mfc_size, Some(MfcSize::K4));
        let cat = Catalog::bundled();
        let path = base.display().to_string();
        for name in ["hf mf cload", "hf mf restore", "hf mf eload", "hf mf gload"] {
            let c = cat.get(name).unwrap();
            let f = fill_for(c, &d);
            assert!(f.values.iter().any(|(_, v)| *v == path), "{name}: {f:?}");
            assert_eq!(f.size_flag, Some("--4k"), "{name}");
        }
        let restore = fill_for(cat.get("hf mf restore").unwrap(), &d);
        assert!(restore.values.iter().any(|(_, v)| v.ends_with("-key.bin")));
        assert!(fill_for(cat.get("hf mf dump").unwrap(), &d).values.is_empty());
        assert!(fill_for(cat.get("hf mf chk").unwrap(), &d).values.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
