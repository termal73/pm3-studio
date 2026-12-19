//! Almacén de claves del usuario, separado por familia de tarjeta.
//!
//! Contrato entre paquetes (docs/PENDING.md §4.4): la app nunca incluye,
//! descarga ni adivina claves; solo guarda las que introduce o importa el
//! usuario. Cada familia vive en `data_dir()/keys/<familia>.json` y nunca va a
//! la biblioteca ni a las exportaciones salvo que el usuario lo pida.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Familia de tarjeta a la que pertenece una clave.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Family {
    MfClassic,
    MfUltralightC,
    MfPlusAes,
    Desfire,
    Ntag424,
    Iclass,
    Seos,
    Cipurse,
    Icode,
    Hitag,
    T55xx,
    Em4x05,
    St25ta,
    Felica,
    Legic,
    Gallagher,
    Other(String),
}

impl Family {
    /// Familias fijas, en el orden en que se muestran.
    pub const FIXED: [Family; 16] = [
        Family::MfClassic,
        Family::MfUltralightC,
        Family::MfPlusAes,
        Family::Desfire,
        Family::Ntag424,
        Family::Iclass,
        Family::Seos,
        Family::Cipurse,
        Family::Icode,
        Family::Hitag,
        Family::T55xx,
        Family::Em4x05,
        Family::St25ta,
        Family::Felica,
        Family::Legic,
        Family::Gallagher,
    ];

    /// Nombre de fichero (sin extensión). `Other` se sanea.
    pub fn slug(&self) -> String {
        match self {
            Family::MfClassic => "mf-classic".into(),
            Family::MfUltralightC => "mf-ultralight-c".into(),
            Family::MfPlusAes => "mf-plus-aes".into(),
            Family::Desfire => "desfire".into(),
            Family::Ntag424 => "ntag424".into(),
            Family::Iclass => "iclass".into(),
            Family::Seos => "seos".into(),
            Family::Cipurse => "cipurse".into(),
            Family::Icode => "icode".into(),
            Family::Hitag => "hitag".into(),
            Family::T55xx => "t55xx".into(),
            Family::Em4x05 => "em4x05".into(),
            Family::St25ta => "st25ta".into(),
            Family::Felica => "felica".into(),
            Family::Legic => "legic".into(),
            Family::Gallagher => "gallagher".into(),
            Family::Other(s) => {
                let clean: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                format!("other-{}", clean.trim_matches('-'))
            }
        }
    }

    pub fn from_slug(s: &str) -> Family {
        Family::FIXED.iter().find(|f| f.slug() == s).cloned().unwrap_or_else(|| Family::Other(s.trim_start_matches("other-").to_string()))
    }

    /// Nombre visible (marcas de producto, no se traducen).
    pub fn label(&self) -> String {
        match self {
            Family::MfClassic => "MIFARE Classic".into(),
            Family::MfUltralightC => "MIFARE Ultralight C".into(),
            Family::MfPlusAes => "MIFARE Plus (AES)".into(),
            Family::Desfire => "MIFARE DESFire".into(),
            Family::Ntag424 => "NTAG 424 DNA".into(),
            Family::Iclass => "iCLASS / Picopass".into(),
            Family::Seos => "SEOS".into(),
            Family::Cipurse => "CIPURSE".into(),
            Family::Icode => "ICODE (ISO 15693)".into(),
            Family::Hitag => "Hitag".into(),
            Family::T55xx => "T55xx".into(),
            Family::Em4x05 => "EM4x05 / EM4x69".into(),
            Family::St25ta => "ST25TA".into(),
            Family::Felica => "FeliCa".into(),
            Family::Legic => "LEGIC".into(),
            Family::Gallagher => "Gallagher".into(),
            Family::Other(s) => s.clone(),
        }
    }

    /// Tipo de clave por defecto y su longitud en bytes al importar listas.
    pub fn default_kind(&self) -> (&'static str, &'static [usize]) {
        match self {
            Family::MfClassic => ("Crypto1", &[6]),
            Family::MfUltralightC => ("2K3DES", &[16]),
            Family::MfPlusAes | Family::Ntag424 | Family::Cipurse | Family::Seos => ("AES", &[16]),
            Family::Desfire | Family::Gallagher => ("AES", &[8, 16, 24]),
            Family::Iclass => ("DES", &[8]),
            Family::Icode | Family::T55xx | Family::Em4x05 => ("PWD32", &[4]),
            Family::Hitag => ("Hitag2", &[4, 6]),
            Family::St25ta => ("PWD128", &[16]),
            Family::Felica => ("3DES", &[16]),
            Family::Legic => ("KEY", &[1, 2, 4, 6, 8, 16]),
            Family::Other(_) => ("KEY", &[]),
        }
    }

    /// Tipo de clave según la longitud, para listas que mezclan tamaños.
    pub fn kind_for_len(&self, bytes: usize) -> String {
        match (self, bytes) {
            (Family::Desfire | Family::Gallagher, 8) => "DES".into(),
            (Family::Desfire | Family::Gallagher, 24) => "3K3DES".into(),
            (Family::Hitag, 4) => "PWD32".into(),
            (Family::Hitag, 6) => "Hitag2".into(),
            _ => self.default_kind().0.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEntry {
    pub id: String,
    pub label: String,
    pub site: Option<String>,
    /// Hex en mayúsculas sin espacios.
    pub key_hex: String,
    /// DES/2K3DES/3K3DES/AES/Crypto1/Hitag2/PWD32/…
    pub kind: String,
    pub key_no: Option<u8>,
    pub notes: String,
}

impl KeyEntry {
    /// Entrada nueva con id derivado de la clave (estable y sin colisiones prácticas).
    pub fn new(key_hex: &str, kind: &str, label: &str) -> KeyEntry {
        let key_hex = normalize_hex(key_hex);
        KeyEntry { id: make_id(&key_hex, kind, None), label: label.to_string(), site: None, key_hex, kind: kind.to_string(), key_no: None, notes: String::new() }
    }
}

/// Quita espacios, `:` y `0x`, y pasa a mayúsculas.
pub fn normalize_hex(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    s.chars().filter(|c| !c.is_whitespace() && *c != ':' && *c != '-').collect::<String>().to_uppercase()
}

fn make_id(key_hex: &str, kind: &str, key_no: Option<u8>) -> String {
    // FNV-1a de 64 bits: determinista entre ejecuciones (no hace falta criptografía).
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key_hex.bytes().chain([0u8]).chain(kind.bytes()).chain([0u8, key_no.unwrap_or(0xFF)]) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

#[derive(Clone, Debug, Default)]
pub struct Store {
    dir: Option<PathBuf>,
    families: BTreeMap<String, (Family, Vec<KeyEntry>)>,
}

const EMPTY: &[KeyEntry] = &[];

/// Escribe un fichero con claves: 0600 en Unix (otros usuarios no lo leen).
/// En Windows hereda la ACL del perfil del usuario (carpeta por usuario): riesgo aceptado.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    // Si ya existía con otro modo (versiones anteriores), lo restringe igualmente.
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(data)
}

impl Store {
    /// Carga el almacén de `data_dir()/keys`.
    pub fn load() -> Store {
        Store::load_from(&crate::platform::data_dir().join("keys"))
    }

    pub fn load_from(dir: &Path) -> Store {
        let mut s = Store { dir: Some(dir.to_path_buf()), families: BTreeMap::new() };
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) != Some("json") {
                    continue;
                }
                let Some(stem) = p.file_stem().map(|x| x.to_string_lossy().to_string()) else { continue };
                let fam = Family::from_slug(&stem);
                if let Some(v) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Vec<KeyEntry>>(&t).ok()) {
                    s.families.insert(fam.slug(), (fam, v));
                }
            }
        }
        s
    }

    pub fn list(&self, f: Family) -> &[KeyEntry] {
        self.families.get(&f.slug()).map(|(_, v)| v.as_slice()).unwrap_or(EMPTY)
    }

    /// Familias con alguna clave.
    pub fn families(&self) -> Vec<Family> {
        self.families.values().filter(|(_, v)| !v.is_empty()).map(|(f, _)| f.clone()).collect()
    }

    pub fn count(&self) -> usize {
        self.families.values().map(|(_, v)| v.len()).sum()
    }

    /// Añade una clave. Si ya existe la misma clave del mismo tipo (y número),
    /// no la duplica y devuelve `Ok` sin cambios.
    pub fn add(&mut self, f: Family, e: KeyEntry) -> Result<(), String> {
        if self.add_unsaved(&f, e)? { self.save_family(&f) } else { Ok(()) }
    }

    /// Como [`Store::add`] pero sin guardar; devuelve si se añadió.
    fn add_unsaved(&mut self, f: &Family, mut e: KeyEntry) -> Result<bool, String> {
        e.key_hex = normalize_hex(&e.key_hex);
        if e.key_hex.is_empty() || !e.key_hex.chars().all(|c| c.is_ascii_hexdigit()) || !e.key_hex.len().is_multiple_of(2) {
            return Err(crate::tr!("kst-err-hex"));
        }
        let (_, lens) = f.default_kind();
        if !lens.is_empty() && !lens.contains(&(e.key_hex.len() / 2)) {
            return Err(crate::tr!("kst-err-len", n = e.key_hex.len() / 2));
        }
        if e.id.is_empty() {
            e.id = make_id(&e.key_hex, &e.kind, e.key_no);
        }
        let slot = self.families.entry(f.slug()).or_insert_with(|| (f.clone(), Vec::new()));
        if slot.1.iter().any(|x| x.key_hex == e.key_hex && x.kind == e.kind && x.key_no == e.key_no) {
            return Ok(false);
        }
        slot.1.push(e);
        Ok(true)
    }

    pub fn remove(&mut self, f: Family, id: &str) {
        if let Some((_, v)) = self.families.get_mut(&f.slug()) {
            v.retain(|e| e.id != id);
        }
        let _ = self.save_family(&f);
    }

    fn save_family(&self, f: &Family) -> Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let list = self.list(f.clone());
        let p = dir.join(format!("{}.json", f.slug()));
        let tmp = p.with_extension("tmp");
        write_private(&tmp, serde_json::to_string_pretty(list).map_err(|e| e.to_string())?.as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }

    /// Importa una lista de claves (`.dic`, `mf_classic_dict*.nfc` de Flipper,
    /// `mf_ultralight_c_dict.nfc`…): una por línea, `#` comenta. Devuelve
    /// (añadidas, ignoradas por longitud o formato, descartadas por pasar de
    /// [`crate::export::MAX_IMPORT_KEYS`] claves válidas).
    pub fn import_list(&mut self, f: Family, text: &str, label: &str) -> (usize, usize, usize) {
        let (_, lens) = f.default_kind();
        let (mut added, mut skipped, mut valid, mut dropped) = (0, 0, 0, 0);
        for line in text.lines() {
            let k = normalize_hex(line.split('#').next().unwrap_or(""));
            if k.is_empty() {
                continue;
            }
            let ok_hex = k.chars().all(|c| c.is_ascii_hexdigit()) && k.len().is_multiple_of(2);
            if !ok_hex || (!lens.is_empty() && !lens.contains(&(k.len() / 2))) {
                skipped += 1;
                continue;
            }
            valid += 1;
            if valid > crate::export::MAX_IMPORT_KEYS {
                dropped += 1;
                continue;
            }
            let kind = f.kind_for_len(k.len() / 2);
            if self.add_unsaved(&f, KeyEntry::new(&k, &kind, label)) == Ok(true) {
                added += 1;
            }
        }
        // Un solo guardado al final, no uno por clave.
        if added > 0 {
            let _ = self.save_family(&f);
        }
        (added, skipped, dropped)
    }

    /// Exporta las claves de una familia como diccionario `.dic` (una por línea).
    pub fn export_dic(&self, f: Family) -> String {
        let mut s = String::new();
        for e in self.list(f) {
            if !e.label.is_empty() {
                s += &format!("# {}\n", e.label.replace('\n', " "));
            }
            s += &e.key_hex;
            s.push('\n');
        }
        s
    }

    /// Escribe un `.dic` temporal con las claves de la familia para pasarlo al
    /// cliente (`hf mf autopwn -f`, `lf t55xx chk -f`…). `None` si no hay claves.
    pub fn dic_file(&self, f: Family) -> Option<PathBuf> {
        if self.list(f.clone()).is_empty() {
            return None;
        }
        let dir = self.dir.clone().unwrap_or_else(|| crate::platform::data_dir().join("keys"));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("{}.dic", f.slug()));
        write_private(&p, self.export_dic(f).as_bytes()).ok()?;
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3-studio-kst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn add_list_dedup_and_persist() {
        let dir = tmp("persist");
        let mut s = Store::load_from(&dir);
        s.add(Family::MfClassic, KeyEntry::new("a0a1a2a3a4a5", "Crypto1", "MAD")).unwrap();
        s.add(Family::MfClassic, KeyEntry::new("A0 A1 A2 A3 A4 A5", "Crypto1", "otra")).unwrap();
        assert_eq!(s.list(Family::MfClassic).len(), 1);
        assert_eq!(s.list(Family::MfClassic)[0].key_hex, "A0A1A2A3A4A5");
        assert!(s.add(Family::MfClassic, KeyEntry::new("A0A1", "Crypto1", "")).is_err());
        assert!(s.add(Family::T55xx, KeyEntry::new("zz112233", "PWD32", "")).is_err());
        s.add(Family::T55xx, KeyEntry::new("51243648", "PWD32", "cloner")).unwrap();
        s.add(Family::Other("Mi lector".into()), KeyEntry::new("0102", "KEY", "")).unwrap();
        let again = Store::load_from(&dir);
        assert_eq!(again.list(Family::MfClassic).len(), 1);
        assert_eq!(again.list(Family::T55xx)[0].label, "cloner");
        assert_eq!(again.list(Family::Other("mi-lector".into())).len(), 1);
        assert!(dir.join("mf-classic.json").exists());
        let id = again.list(Family::MfClassic)[0].id.clone();
        let mut s = again;
        s.remove(Family::MfClassic, &id);
        assert!(Store::load_from(&dir).list(Family::MfClassic).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn import_flipper_and_dic_lists() {
        let mut s = Store::default();
        // Formato de mf_classic_dict.nfc (NfcFileFormats.md, "Mifare Classic Dictionary").
        let flipper = "# Key dictionary from https://github.com/ikarus23/MifareClassicTool.git\n\n# Standard keys\nFFFFFFFFFFFF\nA0A1A2A3A4A5\nD3F7D3F7D3F7\n000000000000\nFFFFFFFFFFFF\nnot-a-key\n";
        assert_eq!(s.import_list(Family::MfClassic, flipper, "Flipper"), (4, 1, 0));
        let ulc = "# Sample Key (BREAKMEIFYOUCAN!)\n425245414B4D454946594F5543414E21\n";
        assert_eq!(s.import_list(Family::MfUltralightC, ulc, ""), (1, 0, 0));
        assert_eq!(s.list(Family::MfUltralightC)[0].kind, "2K3DES");
        let des = "0000000000000000\n00000000000000000000000000000000\n";
        assert_eq!(s.import_list(Family::Desfire, des, ""), (2, 0, 0));
        assert_eq!(s.list(Family::Desfire)[0].kind, "DES");
        let dic = s.export_dic(Family::MfClassic);
        assert!(dic.contains("# Flipper\nFFFFFFFFFFFF\n"));
        let mut t = Store::default();
        assert_eq!(t.import_list(Family::MfClassic, &dic, "x").0, 4);
        assert_eq!(s.count(), 7);
        assert_eq!(s.families().len(), 3);
    }

    #[test]
    fn sec_import_list_caps_key_count() {
        let d = tmp("keycap");
        let mut s = Store::load_from(&d);
        let max = crate::export::MAX_IMPORT_KEYS;
        let text: String = (0..max + 7).map(|i| format!("{i:012X}\nzz\n")).collect();
        let (added, skipped, dropped) = s.import_list(Family::MfClassic, &text, "x");
        assert_eq!((added, dropped), (max, 7));
        assert_eq!(skipped, max + 7, "las líneas no válidas se cuentan aparte");
        assert_eq!(s.list(Family::MfClassic).len(), max);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn slugs_roundtrip() {
        for f in Family::FIXED {
            assert_eq!(Family::from_slug(&f.slug()), f);
        }
        assert_eq!(Family::Other("Site A/B".into()).slug(), "other-site-a-b");
    }

    #[cfg(unix)]
    #[test]
    fn sec_keystore_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("perm");
        let mut s = Store::load_from(&dir);
        s.add(Family::MfClassic, KeyEntry::new("a0a1a2a3a4a5", "Crypto1", "x")).unwrap();
        let f = std::fs::read_dir(&dir).unwrap().flatten().find(|e| e.path().extension().is_some_and(|x| x == "json")).unwrap().path();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o077, 0);
        let d = s.dic_file(Family::MfClassic).unwrap();
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o077, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sec_write_private_overwrites() {
        let dir = tmp("wp");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("k.json");
        write_private(&p, b"long content").unwrap();
        write_private(&p, b"x").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"x");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
