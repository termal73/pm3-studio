//! Familias HF pequeñas: Topaz/Jewel, CIPURSE, Fudan, Thinfilm (NFC
//! Barcode), LTO-CM, Gallagher HF y SEOS. ST25TA y Texkom no tienen orden
//! de lectura en esta build (solo ndefread/protect/pwd/sim y sim). Cada parser sigue el
//! formato de impresión de su `cmdhf*.c` en da509461b.

use super::{Card, Field, Mem, Role, Tone, dumpfmt::Blocks, hex, hex_spaced, leading_hex};
use crate::ansi::strip_level as strip;

fn lines_of(l: &[String]) -> impl Iterator<Item = &str> {
    l.iter().map(|s| strip(s).trim())
}

fn after<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.strip_prefix(k).map(|r| r.trim_start().trim_start_matches('.').trim_start_matches(':').trim())
}

/// CRC-A (ISO 14443-3): polinomio 0x8408 reflejado, valor inicial 0x6363.
pub fn crc_a(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x6363;
    for b in data {
        crc ^= u16::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0x8408 } else { crc >> 1 };
        }
    }
    crc
}

// ---------------------------------------------------------------------------
// Topaz / Jewel (NFC Forum Type 1)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topaz {
    /// UID en orden de pantalla (uid[6]..uid[0]).
    pub uid: Vec<u8>,
    pub hr: Vec<u8>,
    pub mfr: Option<String>,
    pub cc: Vec<u8>,
    pub blocks: Vec<(Vec<u8>, bool)>,
}

pub fn parse_topaz(lines: &[String]) -> Topaz {
    let mut t = Topaz::default();
    for s in lines_of(lines) {
        if let Some(v) = after(s, "UID") {
            t.uid = leading_hex(v);
        } else if let Some(v) = after(s, "HR") {
            t.hr = leading_hex(v);
        } else if let Some(v) = after(s, "MANUFACTURER") {
            t.mfr = Some(v.to_string());
        } else if let Some(v) = after(s, "Capability Container") {
            t.cc = leading_hex(v);
        } else {
            // Bloques estáticos: " %3u / 0x%02x | 8 bytes | lck | info".
            let cols: Vec<&str> = s.split('|').collect();
            if cols.len() >= 3
                && let Some((n, _)) = cols[0].split_once('/')
                && let Ok(n) = n.trim().parse::<usize>()
            {
                let d = leading_hex(cols[1].trim());
                if d.len() == 8 {
                    if t.blocks.len() <= n {
                        t.blocks.resize(n + 1, (vec![0; 8], false));
                    }
                    t.blocks[n] = (d, cols[2].trim() == "x");
                }
            }
        }
    }
    t
}

impl Topaz {
    /// HR0 0x11 = memoria estática (Topaz 96 / Jewel), 0x12 = dinámica (Topaz 512).
    pub fn model(&self) -> Option<&'static str> {
        match self.hr.first()? {
            0x11 => Some("Topaz 96 / Jewel"),
            0x12 => Some("Topaz 512"),
            h if h & 0xF0 == 0x10 => Some("Topaz (Type 1)"),
            _ => None,
        }
    }

    pub fn card(&self) -> Card {
        let mut c = Card { title: Some(self.model().unwrap_or("Topaz").into()), found: !self.uid.is_empty(), ..Default::default() };
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        c.push(Field::raw("HR0 HR1", hex_spaced(&self.hr)).mono()); // i18n-ok: término técnico
        if let Some(m) = &self.mfr {
            c.push(Field::raw(crate::tr!("hf-f-mfr"), m.clone()));
        }
        if let Some(h) = self.hr.first() {
            c.push(Field::raw(crate::tr!("hf-f-memory"), crate::tr!(if h & 0x0F == 1 { "hf-topaz-static" } else { "hf-topaz-dynamic" })));
        }
        if self.cc.len() == 4 {
            let ndef = self.cc[0] == 0xE1;
            c.push(Field::raw("CC", format!("{} · v{}.{} · {} B", hex_spaced(&self.cc), self.cc[1] >> 4, self.cc[1] & 0x0F, (usize::from(self.cc[2]) + 1) * 8)).mono()); // i18n-ok: término técnico
            c.badge(if ndef { "hf-ndef-yes" } else { "hf-ndef-no" }, if ndef { Tone::Good } else { Tone::Muted });
        }
        c
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(8, self.blocks.len());
        for (i, (b, l)) in self.blocks.iter().enumerate() {
            m.blocks[i] = Some(b.clone());
            m.locked[i] = *l;
            m.roles[i] = match i {
                0 => Role::Uid,
                1 => Role::Cc,
                0x0D => Role::System,
                0x0E => Role::Lock,
                _ => Role::Data,
            };
        }
        m
    }

    /// JSON "topaz" de `fileutils.c`: UID en orden de memoria, H0R1, Size (u16 LE) y 15 bloques.
    pub fn to_json(&self) -> String {
        let mut uid = self.uid.clone();
        uid.reverse();
        let size = (self.blocks.len() * 8) as u16;
        Blocks {
            file_type: "topaz".into(),
            card: vec![("UID".into(), hex(&uid)), ("H0R1".into(), hex(&self.hr)), ("Size".into(), hex(&size.to_le_bytes()))],
            block_size: 8,
            blocks: self.blocks.iter().map(|b| Some(b.0.clone())).collect(),
        }
        .to_json()
    }

    pub fn from_json(t: &str) -> Result<Topaz, String> {
        let b = Blocks::from_json(t)?;
        if b.file_type != "topaz" {
            return Err(crate::tr!("hf-json-wrong-type"));
        }
        let mut uid = b.card_bytes("UID").unwrap_or_default();
        uid.reverse();
        Ok(Topaz { uid, hr: b.card_bytes("H0R1").unwrap_or_default(), blocks: b.blocks.into_iter().map(|x| (x.unwrap_or_else(|| vec![0; 8]), false)).collect(), ..Default::default() })
    }
}

// ---------------------------------------------------------------------------
// CIPURSE
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cipurse {
    pub is_cipurse: bool,
    pub mf: bool,
    pub info_file: bool,
    pub pxse: Option<bool>,
    pub perso: bool,
    pub sw: Option<String>,
}

pub fn parse_cipurse(lines: &[String]) -> Cipurse {
    let mut c = Cipurse::default();
    for s in lines_of(lines) {
        if s.starts_with("Cipurse card") && s.contains("ok") {
            c.is_cipurse = true;
        } else if s.starts_with("MasterFile exist") {
            c.mf = true;
        } else if s.starts_with("Info file") && s.contains("ok") {
            c.info_file = true;
        } else if let Some(v) = after(s, "PxSE exist") {
            c.pxse = Some(v.starts_with("true") || v.starts_with("yes") || v.starts_with("ok"));
        } else if s.contains("perso state") {
            c.perso = true;
        } else if let Some(v) = s.strip_prefix("Not a CIPURSE card. APDU response:") {
            c.sw = Some(v.trim().to_string());
        }
    }
    c
}

impl Cipurse {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some("CIPURSE".into()), found: self.is_cipurse || self.mf, ..Default::default() }; // i18n-ok: producto
        c.push(Field::raw(crate::tr!("hf-cip-mf"), crate::tr!(if self.mf { "yes" } else { "no" })));
        c.push(Field::raw(crate::tr!("hf-cip-info"), crate::tr!(if self.info_file { "yes" } else { "no" })));
        if let Some(p) = self.pxse {
            c.push(Field::raw("PxSE", crate::tr!(if p { "yes" } else { "no" }))); // i18n-ok: término técnico
        }
        if let Some(sw) = &self.sw {
            c.push(Field::raw("SW", sw.clone()).mono()); // i18n-ok: término técnico
            c.badge("hf-cip-not", Tone::Muted);
        } else if self.is_cipurse {
            c.badge("hf-cip-ok", Tone::Good);
        }
        if self.perso {
            c.badge("hf-cip-perso", Tone::Warn);
        }
        c.notes.push("hf-cip-limits");
        c
    }
}

// ---------------------------------------------------------------------------
// Fudan
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fudan {
    pub uid: Vec<u8>,
    pub atqa: Vec<u8>,
    pub sak: Option<u8>,
    pub blocks: Vec<Vec<u8>>,
}

pub fn parse_fudan(lines: &[String]) -> Fudan {
    let mut f = Fudan::default();
    for s in lines_of(lines) {
        if let Some(v) = after(s, "UID") {
            f.uid = leading_hex(v);
        } else if let Some(v) = after(s, "ATQA") {
            f.atqa = leading_hex(v);
        } else if let Some(v) = after(s, "SAK") {
            f.sak = leading_hex(v).first().copied();
        } else {
            // "%3d | 4 bytes | ascii"
            let cols: Vec<&str> = s.split('|').collect();
            if cols.len() >= 2
                && let Ok(n) = cols[0].trim().parse::<usize>()
            {
                let d = leading_hex(cols[1].trim());
                if d.len() == 4 {
                    if f.blocks.len() <= n {
                        f.blocks.resize(n + 1, vec![0; 4]);
                    }
                    f.blocks[n] = d;
                }
            }
        }
    }
    f
}

impl Fudan {
    /// Tipo por SAK/ATQA como `hf fudan` (cmdhffudan.c).
    pub fn model(&self) -> Option<&'static str> {
        let sak = self.sak?;
        let atqa0 = *self.atqa.first()?;
        if sak & 0x0A == 0x0A {
            if atqa0 & 0x03 != 0 {
                return Some("FM11RF005SH");
            }
            if atqa0 & 0x05 != 0 {
                return Some("FM11RF005M");
            }
            if atqa0 & 0x08 != 0 {
                return Some("FM11RF008M");
            }
        }
        (sak & 0x53 != 0).then_some("FM11RF08SH")
    }

    pub fn card(&self) -> Card {
        let mut c = Card { title: Some(format!("Fudan {}", self.model().unwrap_or(""))), found: !self.uid.is_empty(), ..Default::default() }; // i18n-ok: producto
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        c.push(Field::raw("ATQA", hex_spaced(&self.atqa)).mono()); // i18n-ok: término técnico
        if let Some(s) = self.sak {
            c.push(Field::raw("SAK", format!("{s:02X}")).mono()); // i18n-ok: término técnico
        }
        c
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(4, self.blocks.len());
        for (i, b) in self.blocks.iter().enumerate() {
            m.blocks[i] = Some(b.clone());
        }
        if !m.is_empty() {
            m.roles[0] = Role::Uid;
        }
        m
    }

    /// JSON "fudan" (`fileutils.c`): UID, ATQA, SAK y bloques de 4 bytes.
    pub fn to_json(&self) -> String {
        Blocks {
            file_type: "fudan".into(),
            card: vec![("UID".into(), hex(&self.uid)), ("ATQA".into(), hex(&self.atqa)), ("SAK".into(), hex(&[self.sak.unwrap_or(0)]))],
            block_size: 4,
            blocks: self.blocks.iter().cloned().map(Some).collect(),
        }
        .to_json()
    }

    pub fn from_json(t: &str) -> Result<Fudan, String> {
        let b = Blocks::from_json(t)?;
        if b.file_type != "fudan" {
            return Err(crate::tr!("hf-json-wrong-type"));
        }
        Ok(Fudan {
            uid: b.card_bytes("UID").unwrap_or_default(),
            atqa: b.card_bytes("ATQA").unwrap_or_default(),
            sak: b.card_bytes("SAK").and_then(|s| s.first().copied()),
            blocks: b.blocks.into_iter().map(|x| x.unwrap_or_else(|| vec![0; 4])).collect(),
        })
    }
}

// ---------------------------------------------------------------------------
// Thinfilm / NFC Barcode
// ---------------------------------------------------------------------------

/// Prefijos de URL del NFC Barcode (formatos 1–4).
pub const URL_PREFIX: [(u8, &str); 4] = [(1, "http://www."), (2, "https://www."), (3, "http://"), (4, "https://")];

/// Identificador de fabricante de Thinfilm/Kovio (tabla de cmdhf14a.c).
pub const KOVIO: u8 = 0x37;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Barcode {
    Url(String),
    Epc(Vec<u8>),
    Reserved,
    Rfu(u8),
}

/// Decodifica un NFC Barcode completo (con CRC al final, como lo emite la etiqueta).
pub fn decode_barcode(b: &[u8]) -> Option<(u8, Barcode, bool)> {
    if b.len() < 4 {
        return None;
    }
    let crc = crc_a(&b[..b.len() - 2]);
    let ok = b[b.len() - 2] == (crc >> 8) as u8 && b[b.len() - 1] == crc as u8;
    let body = &b[2..b.len() - 2];
    let content = match b[1] {
        0 => Barcode::Reserved,
        f @ 1..=4 => {
            let end = body.iter().position(|x| *x == 0xFE).unwrap_or(body.len());
            Barcode::Url(format!("{}{}", URL_PREFIX[usize::from(f - 1)].1, String::from_utf8_lossy(&body[..end])))
        }
        5 => Barcode::Epc(body.iter().take(12).copied().collect()),
        f => Barcode::Rfu(f),
    };
    Some((b[0] & 0x7F, content, ok))
}

/// Compone los datos de `hf thinfilm sim -d` (sin CRC: lo añade el cliente)
/// para una URL, en 14 o 30 bytes (tramas de 128 o 256 bits).
pub fn encode_url(url: &str) -> Result<Vec<u8>, String> {
    // El prefijo más largo que encaje ("https://www." antes que "https://").
    let (fmt, rest) = URL_PREFIX.iter().filter_map(|(f, p)| url.strip_prefix(p).map(|r| (*f, r))).min_by_key(|(_, r)| r.len()).ok_or_else(|| crate::tr!("hf-tf-need-prefix"))?;
    let size = if rest.len() <= 12 {
        14
    } else if rest.len() <= 28 {
        30
    } else {
        return Err(crate::tr!("hf-tf-too-long"));
    };
    let mut v = vec![0x80 | KOVIO, fmt];
    v.extend(rest.as_bytes());
    v.resize(size, 0xFE);
    Ok(v)
}

pub fn with_crc(data: &[u8]) -> Vec<u8> {
    let crc = crc_a(data);
    let mut v = data.to_vec();
    v.push((crc >> 8) as u8);
    v.push(crc as u8);
    v
}

pub fn thinfilm_card(raw: &[u8]) -> Card {
    let mut c = Card { title: Some("Thinfilm NFC Barcode".into()), found: true, ..Default::default() }; // i18n-ok: producto
    c.push(Field::raw(crate::tr!("hf-f-raw"), hex_spaced(raw)).mono());
    if let Some((mfr, content, ok)) = decode_barcode(raw) {
        c.push(Field::raw(crate::tr!("hf-f-mfr"), format!("0x{mfr:02X}")));
        let v = match content {
            Barcode::Url(u) => u,
            Barcode::Epc(e) => format!("EPC {}", hex_spaced(&e)), // i18n-ok: término técnico
            Barcode::Reserved => crate::tr!("hf-tf-reserved"),
            Barcode::Rfu(f) => crate::tr!("hf-tf-rfu", f = format!("{f:02X}")),
        };
        c.push(Field::raw(crate::tr!("hf-f-content"), v));
        c.badge(if ok { "hf-crc-ok" } else { "hf-crc-bad" }, if ok { Tone::Good } else { Tone::Bad });
    }
    c.notes.push("hf-tf-readonly");
    c
}

// ---------------------------------------------------------------------------
// LTO-CM
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lto {
    pub uid: Vec<u8>,
    pub memory: Option<String>,
    pub fields: Vec<(String, String)>,
}

/// Campos de `hf lto info` que se muestran (interpretación aproximada del cliente).
const LTO_KEYS: [&str; 12] = [
    "Type info",
    "CM Serial number",
    "Manufacture Id",
    "CM Size",
    "Type",
    "Cartridge Manufacturer",
    "Serial number",
    "Cartridge type",
    "Date of manufacture",
    "Tape len",
    "Tape thickness",
    "Servowriter Manufacturer",
];

pub fn parse_lto(lines: &[String]) -> Lto {
    let mut l = Lto::default();
    for s in lines_of(lines) {
        if let Some(v) = after(s, "UID") {
            l.uid = leading_hex(v);
        } else if let Some(v) = after(s, "Memory") {
            l.memory = Some(v.to_string());
        } else if let Some((k, v)) = s.split_once("...") {
            let k = k.trim();
            if LTO_KEYS.contains(&k) {
                l.fields.push((k.to_string(), v.trim_start_matches('.').trim().to_string()));
            }
        }
    }
    l
}

impl Lto {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some("LTO-CM".into()), found: !self.uid.is_empty(), ..Default::default() }; // i18n-ok: producto
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        if let Some(m) = &self.memory {
            c.push(Field::raw(crate::tr!("hf-f-memory"), m.clone()));
        }
        for (k, v) in &self.fields {
            c.push(Field::raw(k.clone(), v.clone()));
        }
        if !self.fields.is_empty() {
            c.notes.push("hf-lto-approx");
        }
        c
    }
}

/// `hf lto rdbl`: "BLK %03d: hex" (bloques de 32 bytes).
pub fn parse_lto_blocks(lines: &[String]) -> Vec<(usize, Vec<u8>)> {
    lines_of(lines).filter_map(|s| s.strip_prefix("BLK ")?.split_once(':').and_then(|(n, d)| Some((n.trim().parse().ok()?, leading_hex(d.trim()))))).filter(|(_, d)| d.len() == 32).collect()
}

/// Volcado LTO: bloques de 32 bytes, JSON "lto".
pub fn lto_to_json(data: &[u8]) -> String {
    Blocks::from_data("lto", 32, data).to_json()
}

pub fn lto_from_json(t: &str) -> Result<Vec<u8>, String> {
    let b = Blocks::from_json(t)?;
    if b.file_type != "lto" {
        return Err(crate::tr!("hf-json-wrong-type"));
    }
    Ok(b.data())
}

// ---------------------------------------------------------------------------
// Gallagher HF y SEOS
// ---------------------------------------------------------------------------

/// Credencial Gallagher: región, instalación, número de tarjeta y nivel de emisión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gallagher {
    pub aid: Option<String>,
    pub region: char,
    pub facility: u32,
    pub card: u32,
    pub issue: u32,
}

/// "Gallagher (AID %06X) - region: %c ( %u ), facility: %u, card number: %u, issue level: %u".
pub fn parse_gallagher(lines: &[String]) -> Vec<Gallagher> {
    lines_of(lines)
        .filter_map(|s| {
            let r = s.strip_prefix("Gallagher")?;
            let aid = r.trim().strip_prefix("(AID ").and_then(|x| x.split(')').next()).map(str::to_string);
            let num = |k: &str| -> Option<u32> { r.split(k).nth(1)?.trim().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok() };
            let region = r.split("region:").nth(1)?.trim().chars().next()?;
            Some(Gallagher { aid, region, facility: num("facility:")?, card: num("card number:")?, issue: num("issue level:")? })
        })
        .collect()
}

/// `lf gallagher reader` (cmdlfgallagher.c): "GALLAGHER - Region: N Facility: F Card No.: C Issue Level: I".
pub fn parse_gallagher_lf(lines: &[String]) -> Vec<Gallagher> {
    lines_of(lines)
        .filter_map(|s| {
            let r = s.strip_prefix("GALLAGHER - ")?;
            let num = |k: &str| -> Option<u32> { r.split(k).nth(1)?.trim().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok() };
            let region = char::from_u32('A' as u32 + num("Region:")?)?;
            Some(Gallagher { aid: None, region, facility: num("Facility:")?, card: num("Card No.:")?, issue: num("Issue Level:")? })
        })
        .collect()
}

/// Misma credencial en LF y HF (los cuatro campos).
pub fn same_credential(a: &Gallagher, b: &Gallagher) -> bool {
    (a.region, a.facility, a.card, a.issue) == (b.region, b.facility, b.card, b.issue)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seos {
    pub adf: Option<String>,
    pub rnd: Option<String>,
    pub static_rnd: bool,
    pub cipher: Option<String>,
    pub hash: Option<String>,
    pub diversifier: Option<String>,
    pub error: Option<String>,
}

pub fn parse_seos(lines: &[String]) -> Seos {
    let mut s = Seos::default();
    for l in lines_of(lines) {
        if let Some(v) = after(l, "Selected ADF") {
            s.adf = Some(v.to_string());
        } else if let Some(v) = after(l, "Static Response Detected") {
            s.static_rnd = true;
            s.rnd = Some(v.to_string());
        } else if let Some(v) = after(l, "RND.ICC") {
            s.rnd = Some(v.to_string());
        } else if let Some(v) = after(l, "algoIdCipher (Encryption)") {
            s.cipher = Some(v.to_string());
        } else if let Some(v) = after(l, "algoIdHash (MAC)") {
            s.hash = Some(v.to_string());
        } else if let Some(v) = after(l, "Diversifier") {
            s.diversifier = Some(v.to_string());
        } else if l.starts_with("Selecting SEOS applet") || l.starts_with("Selecting ADF file failed") {
            s.error = Some(l.to_string());
        }
    }
    s
}

impl Seos {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some("HID Seos".into()), found: self.adf.is_some() || self.rnd.is_some(), ..Default::default() }; // i18n-ok: producto
        if let Some(v) = &self.adf {
            c.push(Field::raw("ADF", v.clone()).mono()); // i18n-ok: término técnico
        }
        if let Some(v) = &self.cipher {
            c.push(Field::raw(crate::tr!("hf-seos-cipher"), v.clone()));
        }
        if let Some(v) = &self.hash {
            c.push(Field::raw(crate::tr!("hf-seos-hash"), v.clone()));
        }
        if let Some(v) = &self.rnd {
            c.push(Field::raw("RND.ICC", v.clone()).mono()); // i18n-ok: término técnico
        }
        if let Some(v) = &self.diversifier {
            c.push(Field::raw(crate::tr!("hf-seos-div"), v.clone()).mono());
        }
        if self.static_rnd {
            c.badge("hf-seos-static", Tone::Warn);
        }
        if let Some(e) = &self.error {
            c.push(Field::raw(crate::tr!("hf-f-error"), e.clone()).tone(Tone::Bad));
        }
        c.notes.push("hf-seos-uid-note");
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn crc_a_check() {
        assert_eq!(crc_a(b"123456789"), 0xBF05);
    }

    #[test]
    fn topaz_info_and_json() {
        let mut out = String::from(
            "[=] --- Tag Information ---------------------------\n[+]  UID: 04 4B 7F 1A 12 34 56\n[+] ATQA: 0C 00\n[+] MANUFACTURER: Innovision R&T\n[+]   HR: 11 48\n[+] Capability Container: E1 10 0E 00\n\
[=] block#      | data                    |lck| info\n",
        );
        for n in 0..15u8 {
            out += &format!("[=]  {n:3} / 0x{n:02x} | {} | {} | user\n", hex_spaced(&[n; 8]), if n == 14 { "x" } else { " " });
        }
        let t = parse_topaz(&lines(&out));
        assert_eq!(t.model(), Some("Topaz 96 / Jewel"));
        assert_eq!(t.blocks.len(), 15);
        assert!(t.mem().locked[14]);
        let back = Topaz::from_json(&t.to_json()).unwrap();
        assert_eq!((back.uid.clone(), back.hr.clone()), (t.uid.clone(), t.hr.clone()));
        assert_eq!(back.blocks.iter().map(|b| b.0.clone()).collect::<Vec<_>>(), t.blocks.iter().map(|b| b.0.clone()).collect::<Vec<_>>());
        assert!(t.to_json().contains("\"UID\": \"5634121A7F4B04\""));
    }

    #[test]
    fn cipurse() {
        let c = parse_cipurse(&lines("[=] MasterFile exist and can be selected.\n[+] Info file ( ok )\n[=] PxSE exist: false\n[+] Cipurse card ( ok )\n"));
        assert!(c.is_cipurse && c.mf && c.info_file && c.pxse == Some(false));
        assert_eq!(parse_cipurse(&lines("[!] Not a CIPURSE card. APDU response: 6a82 - File or application not found\n")).sw.as_deref(), Some("6a82 - File or application not found"));
    }

    #[test]
    fn fudan_dump_and_json() {
        let f = parse_fudan(&lines(
            "[+]  UID: 4F 2A 11 9C\n[+] ATQA: 03 00\n[+]  SAK: 0A [1]\n[=] ----+-------------+-----------------\n[=] blk | data        | ascii\n[=]   0 | 4F 2A 11 9C | O*..\n[=]   1 | 00 00 00 00 | ....\n",
        ));
        assert_eq!(f.model(), Some("FM11RF005SH"));
        assert_eq!(f.blocks.len(), 2);
        assert_eq!(Fudan::from_json(&f.to_json()).unwrap(), f);
    }

    #[test]
    fn thinfilm_barcode_round_trip() {
        let d = encode_url("https://www.pm3.es").unwrap();
        assert_eq!(d.len(), 14);
        let full = with_crc(&d);
        let (mfr, content, ok) = decode_barcode(&full).unwrap();
        assert_eq!((mfr, ok), (KOVIO, true));
        assert_eq!(content, Barcode::Url("https://www.pm3.es".into()));
        assert!(encode_url("ftp://x").is_err());
        // Ejemplo de la ayuda de `hf thinfilm sim`.
        assert_eq!(hex(&encode_url("https://proxmark.com").unwrap()), "B70470726F786D61726B2E636F6D");
    }

    #[test]
    fn lto_gallagher_seos() {
        let l = parse_lto(&lines("[+] UID......... 0102030405\n[+] Memory...... 255 blocks / 8160 bytes\n[+] Cartridge Manufacturer...... FUJIFILM\n[+] Tape len.................... 960\n"));
        assert_eq!(l.uid.len(), 5);
        assert_eq!(l.fields[0], ("Cartridge Manufacturer".into(), "FUJIFILM".into()));
        let b = parse_lto_blocks(&lines(&format!("[+] BLK 000: {}\n[+] BLK 001: {}\n", hex(&[0xAB; 32]), hex(&[1; 32]))));
        assert_eq!((b.len(), b[1].0), (2, 1));
        let data: Vec<u8> = (0..64).collect();
        assert_eq!(lto_from_json(&lto_to_json(&data)).unwrap(), data);
        let g = parse_gallagher(&lines("[+] Gallagher (AID 2081F4) - region: B ( 1 ), facility: 12345, card number: 678901, issue level: 2\n"));
        assert_eq!(g, vec![Gallagher { aid: Some("2081F4".into()), region: 'B', facility: 12345, card: 678901, issue: 2 }]);
        let lf = parse_gallagher_lf(&lines("[+] GALLAGHER - Region: 1 Facility: 12345 Card No.: 678901 Issue Level: 2\n"));
        assert!(same_credential(&lf[0], &g[0]));
        let s = parse_seos(&lines(
            "[=] Selected ADF..................... 06112B0601040181E438010102011801010202\n[=] RND.ICC.......................... 0102030405060708\n[=] algoIdCipher (Encryption)........ 9 (AES-128_CBC_MODE)\n[=] algoIdHash (MAC)................. 7 (SHA-256)\n",
        ));
        assert_eq!(s.cipher.as_deref(), Some("9 (AES-128_CBC_MODE)"));
        assert!(!s.static_rnd);
    }
}
