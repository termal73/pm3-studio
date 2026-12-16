//! `.nfc` de Flipper (`Filetype: Flipper NFC device`), versiones 1–4, sin
//! interpretar el tipo de tarjeta (contrato §4.4).
//!
//! Lo que no es cabecera, páginas ni bloques se guarda en `fields` en el orden
//! del fichero, comentarios incluidos (clave `#`). Unas pocas claves internas
//! que empiezan por `@` marcan dónde iban `Device type`, `UID`, las páginas y
//! los bloques, y guardan los bloques con bytes desconocidos sueltos
//! (`@block N`), de modo que `parse(x)?.to_string() == x` para los ficheros
//! que escribe el Flipper.

use super::{parse_hex_tokens, spaced_hex};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfcFile {
    pub version: u32,
    pub device_type: String,
    pub uid: Vec<u8>,
    /// Resto de la cabecera, en orden (comentarios con clave `#`).
    pub fields: Vec<(String, String)>,
    /// `Page N` (NTAG/Ultralight). `None` = no leída.
    pub pages: Vec<Option<[u8; 4]>>,
    /// `Block N` (MIFARE Classic, SLIX, FeliCa…). `None` = desconocido (`??`).
    pub blocks: Vec<Option<Vec<u8>>>,
}

/// Familia según `Device type` (y el tipo de Ultralight en v1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Iso14443_3a,
    Iso14443_3b,
    Iso14443_4a,
    Iso14443_4b,
    NtagUltralight,
    MifareClassic,
    MifarePlus,
    Desfire,
    Iso15693,
    Slix,
    Felica,
    St25tb,
    Other(String),
}

impl DeviceKind {
    /// Tipos que el resto de la app solo puede importar con UID/información.
    pub fn info_only(&self) -> bool {
        !matches!(self, DeviceKind::MifareClassic | DeviceKind::NtagUltralight | DeviceKind::Iso14443_3a | DeviceKind::Iso14443_4a)
    }
}

const UL_TYPES: [&str; 13] = [
    "Mifare Ultralight",
    "Mifare Ultralight 11",
    "Mifare Ultralight 21",
    "Mifare Ultralight C",
    "NTAG203",
    "NTAG213",
    "NTAG215",
    "NTAG216",
    "NTAG I2C 1K",
    "NTAG I2C 2K",
    "NTAG I2C Plus 1K",
    "NTAG I2C Plus 2K",
    "NTAG/Ultralight",
];

fn std_comment(after: &str) -> Option<&'static str> {
    match after {
        "version" => Some("Device type can be ISO14443-3A, ISO14443-3B, ISO14443-4A, NTAG/Ultralight, Mifare Classic, Mifare DESFire"),
        "device" => Some("UID is common for all formats"),
        _ => None,
    }
}

#[allow(dead_code)] // API de contrato para A/C
impl NfcFile {
    /// Fichero mínimo (versión 4) con las líneas de comentario estándar.
    pub fn new(device_type: &str, uid: &[u8]) -> NfcFile {
        NfcFile { version: 4, device_type: device_type.to_string(), uid: uid.to_vec(), fields: Vec::new(), pages: Vec::new(), blocks: Vec::new() }
    }

    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Cambia (o añade al final) un campo de la cabecera.
    pub fn set_field(&mut self, key: &str, value: &str) {
        if let Some(f) = self.fields.iter_mut().find(|(k, _)| k == key) {
            f.1 = value.to_string();
        } else {
            self.fields.push((key.to_string(), value.to_string()));
        }
    }

    fn hex_field(&self, key: &str) -> Option<Vec<u8>> {
        parse_hex_tokens(self.field(key)?).ok()?.into_iter().collect()
    }

    /// ATQA en orden MSB (la versión 2 lo guardaba al revés).
    pub fn atqa(&self) -> Option<[u8; 2]> {
        let v = self.hex_field("ATQA")?;
        let a: [u8; 2] = v.try_into().ok()?;
        Some(if self.version <= 2 { [a[1], a[0]] } else { a })
    }

    pub fn sak(&self) -> Option<u8> {
        self.hex_field("SAK")?.first().copied()
    }

    pub fn ats(&self) -> Option<Vec<u8>> {
        self.hex_field("ATS")
    }

    /// Tipo concreto de Ultralight/NTAG (en v1 iba en `Device type`).
    pub fn ultralight_type(&self) -> Option<String> {
        if let Some(t) = self.field("NTAG/Ultralight type").or_else(|| self.field("Mifare Ultralight type")) {
            return Some(t.to_string());
        }
        UL_TYPES.iter().find(|t| **t == self.device_type).map(|t| t.to_string())
    }

    pub fn kind(&self) -> DeviceKind {
        match self.device_type.as_str() {
            "ISO14443-3A" | "UID" => DeviceKind::Iso14443_3a,
            "ISO14443-3B" => DeviceKind::Iso14443_3b,
            "ISO14443-4A" => DeviceKind::Iso14443_4a,
            "ISO14443-4B" => DeviceKind::Iso14443_4b,
            "Mifare Classic" => DeviceKind::MifareClassic,
            "Mifare Plus" => DeviceKind::MifarePlus,
            "Mifare DESFire" => DeviceKind::Desfire,
            "ISO15693-3" | "ISO15693" => DeviceKind::Iso15693,
            "SLIX" => DeviceKind::Slix,
            "FeliCa" | "Felica" => DeviceKind::Felica,
            "ST25TB" => DeviceKind::St25tb,
            t if UL_TYPES.contains(&t) || t.starts_with("NTAG") || t.starts_with("Mifare Ultralight") => DeviceKind::NtagUltralight,
            t => DeviceKind::Other(t.to_string()),
        }
    }

    /// Bloque con máscara de bytes desconocidos (`??` sueltos incluidos).
    pub fn block_with_unknown(&self, n: usize) -> Option<(Vec<u8>, Vec<bool>)> {
        if let Some(Some(b)) = self.blocks.get(n) {
            return Some((b.clone(), vec![false; b.len()]));
        }
        let raw = self.field(&format!("@block {n}"))?;
        let toks = parse_hex_tokens(raw).ok()?;
        Some((toks.iter().map(|x| x.unwrap_or(0)).collect(), toks.iter().map(|x| x.is_none()).collect()))
    }

    fn render(&self) -> String {
        let mut s = format!("Filetype: Flipper NFC device\nVersion: {}\n", self.version);
        let has = |k: &str| self.fields.iter().any(|(x, _)| x == k);
        let put_device = |s: &mut String| *s += &format!("Device type: {}\n", self.device_type);
        let uid_line = format!("UID: {}\n", spaced_hex(&self.uid));
        if !has("@device") {
            s += &format!("# {}\n", std_comment("version").unwrap_or_default());
            put_device(&mut s);
        }
        if !has("@uid") {
            if !has("@device") {
                s += &format!("# {}\n", std_comment("device").unwrap_or_default());
            }
            s += &uid_line;
        }
        let mut pages_done = false;
        let mut blocks_done = false;
        for (k, v) in &self.fields {
            match k.as_str() {
                "#" => s += &if v.is_empty() { "#\n".to_string() } else { format!("# {v}\n") },
                "@device" => put_device(&mut s),
                "@uid" => s += &uid_line,
                "@pages" => {
                    s += &self.pages_text();
                    pages_done = true;
                }
                "@blocks" => {
                    s += &self.blocks_text();
                    blocks_done = true;
                }
                k if k.starts_with("@block ") => {}
                k if k.starts_with('@') => {}
                _ => s += &format!("{k}: {v}\n"),
            }
        }
        if !pages_done {
            s += &self.pages_text();
        }
        if !blocks_done {
            s += &self.blocks_text();
        }
        s
    }

    fn pages_text(&self) -> String {
        let mut s = String::new();
        for (i, p) in self.pages.iter().enumerate() {
            match p {
                Some(b) => s += &format!("Page {i}: {}\n", spaced_hex(b)),
                None => s += &format!("Page {i}: ?? ?? ?? ??\n"),
            }
        }
        s
    }

    fn blocks_text(&self) -> String {
        let width = self.blocks.iter().flatten().map(Vec::len).next().unwrap_or(16);
        let mut s = String::new();
        for (i, b) in self.blocks.iter().enumerate() {
            match b {
                Some(b) => s += &format!("Block {i}: {}\n", spaced_hex(b)),
                None => match self.field(&format!("@block {i}")) {
                    Some(raw) => s += &format!("Block {i}: {raw}\n"),
                    None => s += &format!("Block {i}: {}\n", vec!["??"; width].join(" ")),
                },
            }
        }
        s
    }
}

pub fn parse(text: &str) -> Result<NfcFile, String> {
    let mut lines = text.lines();
    let first = lines.by_ref().map(str::trim_end).find(|l| !l.trim().is_empty()).ok_or("empty")?;
    if first.trim() != "Filetype: Flipper NFC device" {
        return Err(format!("not a Flipper NFC file: {first}"));
    }
    let mut f = NfcFile { version: 0, device_type: String::new(), uid: Vec::new(), fields: Vec::new(), pages: Vec::new(), blocks: Vec::new() };
    let mut seen_version = false;
    let mut pending_comments: Vec<(String, String)> = Vec::new();
    for line in lines {
        let l = line.trim_end_matches('\r');
        if l.trim().is_empty() {
            continue;
        }
        if let Some(c) = l.strip_prefix('#') {
            pending_comments.push(("#".into(), c.strip_prefix(' ').unwrap_or(c).to_string()));
            continue;
        }
        let Some((k, v)) = l.split_once(':') else { return Err(format!("line without ':': {l}")) };
        let (k, v) = (k.trim(), v.trim());
        if !seen_version {
            if k != "Version" {
                return Err("missing Version".into());
            }
            f.version = v.parse().map_err(|_| format!("bad version {v}"))?;
            seen_version = true;
            f.fields.append(&mut pending_comments);
            continue;
        }
        f.fields.append(&mut pending_comments);
        match k {
            "Device type" => {
                f.device_type = v.to_string();
                f.fields.push(("@device".into(), String::new()));
            }
            "UID" => {
                f.uid = parse_hex_tokens(v)?.into_iter().collect::<Option<Vec<u8>>>().ok_or("UID with ??")?;
                f.fields.push(("@uid".into(), String::new()));
            }
            k if k.starts_with("Page ") => {
                let n: usize = k[5..].trim().parse().map_err(|_| format!("bad page {k}"))?;
                let toks = parse_hex_tokens(v)?;
                let page = if toks.iter().all(Option::is_some) && toks.len() == 4 {
                    let b: Vec<u8> = toks.into_iter().flatten().collect();
                    Some([b[0], b[1], b[2], b[3]])
                } else {
                    None
                };
                if f.pages.is_empty() {
                    f.fields.push(("@pages".into(), String::new()));
                }
                if f.pages.len() <= n {
                    f.pages.resize(n + 1, None);
                }
                f.pages[n] = page;
            }
            k if k.starts_with("Block ") => {
                let n: usize = k[6..].trim().parse().map_err(|_| format!("bad block {k}"))?;
                let toks = parse_hex_tokens(v)?;
                if f.blocks.is_empty() {
                    f.fields.push(("@blocks".into(), String::new()));
                }
                if f.blocks.len() <= n {
                    f.blocks.resize(n + 1, None);
                }
                if toks.iter().all(Option::is_some) {
                    f.blocks[n] = Some(toks.into_iter().flatten().collect());
                } else {
                    if !toks.iter().all(Option::is_none) {
                        f.fields.push((format!("@block {n}"), v.to_string()));
                    }
                    f.blocks[n] = None;
                }
            }
            _ => f.fields.push((k.to_string(), v.to_string())),
        }
    }
    // Comentarios finales.
    f.fields.append(&mut pending_comments);
    if !seen_version {
        return Err("missing Version".into());
    }
    if f.device_type.is_empty() {
        return Err("missing Device type".into());
    }
    Ok(f)
}

/// `NfcFile::to_string()` escribe el fichero.
impl std::fmt::Display for NfcFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.render())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MFC: &str = include_str!("../../tests/samples/flipper/mfc_1k_v4.nfc");
    const NTAG: &str = include_str!("../../tests/samples/flipper/ntag216_v4.nfc");
    const UL_V2: &str = include_str!("../../tests/samples/flipper/ultralight_v2.nfc");
    const DESFIRE: &str = include_str!("../../tests/samples/flipper/desfire_v4.nfc");
    const ISO3A: &str = include_str!("../../tests/samples/flipper/iso14443_3a_v4.nfc");
    const MFC_V2_KEYMAP: &str = include_str!("../../tests/samples/flipper/mfc_1k_v2_keymaps.nfc");

    #[test]
    fn roundtrip_exact() {
        for (name, src) in [("mfc", MFC), ("ntag", NTAG), ("ulv2", UL_V2), ("desfire", DESFIRE), ("3a", ISO3A), ("mfc-v2", MFC_V2_KEYMAP)] {
            let f = parse(src).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(f.to_string(), src.replace("\r\n", "\n"), "{name}");
        }
    }

    #[test]
    fn mfc_fields() {
        let f = parse(MFC).unwrap();
        assert_eq!(f.version, 4);
        assert_eq!(f.kind(), DeviceKind::MifareClassic);
        assert_eq!(f.uid, vec![0xBA, 0xE2, 0x7C, 0x9D]);
        assert_eq!(f.atqa(), Some([0x00, 0x04]));
        assert_eq!(f.sak(), Some(0x08));
        assert_eq!(f.field("Mifare Classic type"), Some("1K"));
        assert_eq!(f.blocks.len(), 64);
        assert_eq!(f.blocks[3].as_ref().unwrap()[6..10], [0xFF, 0x07, 0x80, 0x69]);
        // Bloque 7 con la clave B desconocida.
        assert!(f.blocks[7].is_none());
        let (b, u) = f.block_with_unknown(7).unwrap();
        assert_eq!(&b[..6], &[0xFF; 6]);
        assert_eq!(u.iter().filter(|x| **x).count(), 6);
        // Sector 15 entero sin leer.
        assert!(f.block_with_unknown(60).is_none());
    }

    #[test]
    fn ultralight_versions() {
        let f = parse(NTAG).unwrap();
        assert_eq!(f.kind(), DeviceKind::NtagUltralight);
        assert_eq!(f.ultralight_type().as_deref(), Some("NTAG216"));
        assert_eq!(f.pages.len(), 231);
        assert_eq!(f.pages[0], Some([0x04, 0x85, 0x92, 0x9B]));
        assert_eq!(f.field("Pages read"), Some("231"));
        assert_eq!(f.field("Failed authentication attempts"), Some("0"));
        // v2: ATQA guardado LSB primero.
        let v2 = parse(UL_V2).unwrap();
        assert_eq!(v2.version, 2);
        assert_eq!(v2.atqa(), Some([0x00, 0x44]));
        assert_eq!(v2.ultralight_type().as_deref(), Some("Mifare Ultralight 11"));
    }

    #[test]
    fn info_only_types() {
        let d = parse(DESFIRE).unwrap();
        assert_eq!(d.kind(), DeviceKind::Desfire);
        assert!(d.kind().info_only());
        assert_eq!(d.field("PICC Free Memory"), Some("7520"));
        assert_eq!(d.ats(), Some(vec![0x06, 0x75, 0x77, 0x81, 0x02, 0x80]));
        let a = parse(ISO3A).unwrap();
        assert_eq!(a.kind(), DeviceKind::Iso14443_3a);
        assert!(!a.kind().info_only());
    }

    #[test]
    fn build_new_file() {
        let mut f = NfcFile::new("ISO14443-3A", &[0x34, 0x19, 0x6D, 0x41, 0x14, 0x56, 0xE6]);
        f.fields.push(("#".into(), "ISO14443-3A specific data".into()));
        f.set_field("ATQA", "00 44");
        f.set_field("SAK", "00");
        assert_eq!(f.to_string(), ISO3A.replace("\r\n", "\n"));
        assert!(parse("Filetype: Flipper RFID key\nVersion: 1\n").is_err());
        assert!(parse("Filetype: Flipper NFC device\nDevice type: UID\n").is_err());
    }
}
