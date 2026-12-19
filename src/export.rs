//! Exportación/importación de volcados MIFARE Classic en todos los formatos
//! a partir del mismo modelo [`Dump`]. La importación detecta el formato por el
//! contenido, no por la extensión.

use crate::mifare::{self, Dump, hex, trailer_of};
use crate::parse::hf::MfcSize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bin,
    Eml,
    Json,
    Flipper,
    Mct,
    KeysDic,
    KeysBin,
    Txt,
    Md,
    Html,
    Pdf,
}

impl Format {
    pub const ALL: [Format; 11] = [Format::Bin, Format::Eml, Format::Json, Format::Flipper, Format::Mct, Format::KeysDic, Format::KeysBin, Format::Txt, Format::Md, Format::Html, Format::Pdf];
    pub fn ext(self) -> &'static str {
        match self {
            Format::Bin => "bin",
            Format::Eml => "eml",
            Format::Json => "json",
            Format::Flipper => "nfc",
            Format::Mct => "mct",
            Format::KeysDic => "dic",
            Format::KeysBin => "bin",
            Format::Txt => "txt",
            Format::Md => "md",
            Format::Html => "html",
            Format::Pdf => "pdf",
        }
    }
    /// Clave i18n del nombre y de la descripción.
    pub fn key(self) -> &'static str {
        match self {
            Format::Bin => "fmt-bin",
            Format::Eml => "fmt-eml",
            Format::Json => "fmt-json",
            Format::Flipper => "fmt-flipper",
            Format::Mct => "fmt-mct",
            Format::KeysDic => "fmt-dic",
            Format::KeysBin => "fmt-keybin",
            Format::Txt => "fmt-txt",
            Format::Md => "fmt-md",
            Format::Html => "fmt-html",
            Format::Pdf => "fmt-pdf",
        }
    }
    /// Formato de informe (sirve para cualquier tipo de volcado).
    pub fn report(self) -> Option<crate::report::RFormat> {
        use crate::report::RFormat;
        match self {
            Format::Txt => Some(RFormat::Txt),
            Format::Md => Some(RFormat::Md),
            Format::Html => Some(RFormat::Html),
            Format::Pdf => Some(RFormat::Pdf),
            _ => None,
        }
    }
    pub fn file_suffix(self) -> &'static str {
        match self {
            Format::KeysBin => "-key",
            Format::KeysDic => "-keys",
            _ => "",
        }
    }
}

pub fn export(d: &Dump, f: Format) -> Vec<u8> {
    match f {
        Format::Bin => d.to_bin(),
        Format::Eml => d.to_eml().into_bytes(),
        Format::Json => d.to_json().into_bytes(),
        Format::Flipper => to_flipper(d).into_bytes(),
        Format::Mct => to_mct(d).into_bytes(),
        Format::KeysDic => unique_keys(d).join("\n").into_bytes(),
        Format::KeysBin => d.keys_bin(),
        Format::Txt | Format::Md | Format::Html | Format::Pdf => export_report(d, f, false),
    }
}

/// Informe de un MIFARE Classic; las claves solo si `keys`.
pub fn export_report(d: &Dump, f: Format, keys: bool) -> Vec<u8> {
    let rf = f.report().unwrap_or(crate::report::RFormat::Txt);
    crate::report::render(&[crate::report::from_mfc(d, None, None, keys)], rf)
}

fn spaced(b: &[u8], unknown: &[bool]) -> String {
    b.iter()
        .zip(unknown)
        .map(|(x, u)| if *u { "??".to_string() } else { format!("{x:02X}") })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn atqa_sak(d: &Dump) -> ([u8; 2], u8) {
    let b0 = &d.blocks[0];
    ([b0[7], b0[6]], b0[5])
}

/// Flipper Zero `.nfc`, versión 4, formato de datos 2.
pub fn to_flipper(d: &Dump) -> String {
    let (atqa, sak) = atqa_sak(d);
    let typ = match d.size {
        MfcSize::Mini => "MINI",
        MfcSize::K1 => "1K",
        MfcSize::K2 => "2K",
        MfcSize::K4 => "4K",
    };
    let mut s = String::from("Filetype: Flipper NFC device\nVersion: 4\n# Device type can be ISO14443-3A, ISO14443-3B, ISO14443-4A, NTAG/Ultralight, Mifare Classic, Mifare DESFire\nDevice type: Mifare Classic\n# UID is common for all formats\n");
    s += &format!("UID: {}\n", spaced(&d.blocks[0][..4], &d.unknown[0][..4]));
    s += &format!("# ISO14443-3A specific data\nATQA: {:02X} {:02X}\nSAK: {sak:02X}\n", atqa[0], atqa[1]);
    s += &format!("# Mifare Classic specific data\nMifare Classic type: {typ}\nData format version: 2\n# Mifare Classic blocks, '??' means unknown data\n");
    for (i, (b, u)) in d.blocks.iter().zip(&d.unknown).enumerate() {
        s += &format!("Block {i}: {}\n", spaced(b, u));
    }
    s
}

pub fn from_flipper(text: &str) -> Result<Dump, String> {
    let mut device = String::new();
    let mut typ = String::new();
    let mut blocks: Vec<(usize, [u8; 16], [bool; 16])> = Vec::new();
    let mut key_a_map: Option<u64> = None;
    let mut key_b_map: Option<u64> = None;
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        match k.trim() {
            "Device type" => device = v.to_string(),
            "Mifare Classic type" => typ = v.to_string(),
            "Key A map" => key_a_map = u64::from_str_radix(v, 16).ok(),
            "Key B map" => key_b_map = u64::from_str_radix(v, 16).ok(),
            k if k.starts_with("Block ") => {
                let n: usize = k[6..].trim().parse().map_err(|_| format!("bloque inválido: {k}"))?;
                let mut b = [0u8; 16];
                let mut u = [false; 16];
                for (i, tok) in v.split_whitespace().take(16).enumerate() {
                    if tok == "??" {
                        u[i] = true;
                    } else {
                        b[i] = u8::from_str_radix(tok, 16).map_err(|_| format!("byte inválido en {k}"))?;
                    }
                }
                blocks.push((n, b, u));
            }
            _ => {}
        }
    }
    if !device.contains("Mifare Classic") {
        return Err(format!("unsupported:{device}"));
    }
    let size = match typ.as_str() {
        "MINI" | "Mini" => MfcSize::Mini,
        "4K" => MfcSize::K4,
        "2K" => MfcSize::K2,
        _ => MfcSize::K1,
    };
    let mut d = Dump::new(size);
    // Los bloques que falten en el fichero quedan como desconocidos.
    d.unknown = vec![[true; 16]; size.blocks()];
    for (n, b, u) in blocks {
        if n < d.blocks.len() {
            d.blocks[n] = b;
            d.unknown[n] = u;
        }
    }
    // Formato de datos 1: máscaras de claves en lugar de '??'.
    for (map, range) in [(key_a_map, 0..6), (key_b_map, 10..16)] {
        if let Some(m) = map {
            for s in 0..d.sectors() {
                if m & (1 << s) == 0 {
                    let t = trailer_of(s);
                    for i in range.clone() {
                        d.unknown[t][i] = true;
                    }
                }
            }
        }
    }
    Ok(d)
}

/// MIFARE Classic Tool (Android).
pub fn to_mct(d: &Dump) -> String {
    let mut s = String::new();
    for sec in 0..d.sectors() {
        s += &format!("+Sector: {sec}\n");
        let first = mifare::first_block(sec);
        for b in first..first + mifare::blocks_in_sector(sec) {
            for i in 0..16 {
                if d.unknown[b][i] {
                    s += "--";
                } else {
                    s += &format!("{:02X}", d.blocks[b][i]);
                }
            }
            s.push('\n');
        }
    }
    s
}

pub fn from_mct(text: &str) -> Result<Dump, String> {
    let mut sectors: Vec<(usize, Vec<String>)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(n) = line.strip_prefix("+Sector:") {
            sectors.push((n.trim().parse().map_err(|_| "sector inválido".to_string())?, Vec::new()));
        } else if let Some(cur) = sectors.last_mut() {
            cur.1.push(line.to_string());
        }
    }
    let max_sec = sectors.iter().map(|s| s.0).max().ok_or("sin sectores")?;
    if max_sec >= 40 {
        return Err("sector fuera de rango".into());
    }
    let size = if max_sec >= 32 { MfcSize::K4 } else if max_sec >= 16 { MfcSize::K2 } else if max_sec >= 5 { MfcSize::K1 } else { MfcSize::Mini };
    let mut d = Dump::new(size);
    d.unknown = vec![[true; 16]; size.blocks()];
    for (sec, lines) in sectors {
        let first = mifare::first_block(sec);
        for (i, l) in lines.iter().enumerate() {
            if l.len() != 32 || !l.is_ascii() {
                return Err(format!("sector {sec}: línea de longitud {}", l.len()));
            }
            let b = first + i;
            if b >= d.blocks.len() {
                return Err(format!("sector {sec}: demasiadas líneas"));
            }
            for j in 0..16 {
                let p = &l[j * 2..j * 2 + 2];
                if p == "--" {
                    d.unknown[b][j] = true;
                } else {
                    d.blocks[b][j] = u8::from_str_radix(p, 16).map_err(|_| format!("hex inválido en sector {sec}"))?;
                    d.unknown[b][j] = false;
                }
            }
        }
    }
    Ok(d)
}

/// Claves distintas conocidas (A y B), en mayúsculas.
pub fn unique_keys(d: &Dump) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for s in 0..d.sectors() {
        let t = trailer_of(s);
        for range in [0..6, 10..16] {
            if range.clone().all(|i| !d.unknown[t][i]) {
                let k = hex(&d.blocks[t][range]);
                if !v.contains(&k) {
                    v.push(k);
                }
            }
        }
    }
    v
}

/// Claves de un diccionario (`.dic`, o los `mf_classic_dict*.nfc` del Flipper).
pub fn parse_key_list(text: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    // Con un conjunto aparte: un fichero enorme no se vuelve cuadrático.
    let mut seen = std::collections::HashSet::new();
    for l in text.lines() {
        let k = l.split('#').next().unwrap_or("").trim().to_uppercase();
        if k.len() == 12 && k.chars().all(|c| c.is_ascii_hexdigit()) && seen.insert(k.clone()) {
            v.push(k);
        }
    }
    v
}

/// Claves que una sola importación puede añadir al diccionario: un enlace
/// compartido que trae más se rechaza; un fichero que trae más se recorta a
/// las primeras (con aviso).
pub const MAX_IMPORT_KEYS: usize = 20_000;
/// Tope de tamaño de un fichero de claves (`.dic`, `.nfc`, `.txt`, `.keys`):
/// cabe el diccionario por defecto de RRG (unas 2500 claves) con margen.
pub const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;

/// Recorta una lista de claves a [`MAX_IMPORT_KEYS`]; devuelve cuántas se descartaron.
pub fn cap_keys(keys: &mut Vec<String>) -> usize {
    let extra = keys.len().saturating_sub(MAX_IMPORT_KEYS);
    keys.truncate(MAX_IMPORT_KEYS);
    extra
}

/// Lee un fichero de claves en texto con tope de tamaño; si es mayor, un
/// error claro sin leerlo entero.
pub fn read_key_file(p: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(p).and_then(|f| f.take(MAX_KEY_FILE_BYTES + 1).read_to_end(&mut b)).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_KEY_FILE_BYTES {
        return Err(crate::tr!("import-keys-big", max = (MAX_KEY_FILE_BYTES / 1024) as i64));
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Valor de un bloque de valor MIFARE, si lo es.
pub fn value_block(b: &[u8; 16]) -> Option<(i32, u8)> {
    let v = i32::from_le_bytes(b[0..4].try_into().ok()?);
    let nv = i32::from_le_bytes(b[4..8].try_into().ok()?);
    let v2 = i32::from_le_bytes(b[8..12].try_into().ok()?);
    (v == v2 && nv == !v && b[12] == b[14] && b[13] == b[15] && b[12] == !b[13]).then_some((v, b[12]))
}

#[derive(Debug)]
pub enum Imported {
    Mfc(Dump, &'static str),
    Keys(Vec<String>),
    /// Fichero reconocido pero no importable como volcado (p. ej. otro tipo de tarjeta).
    Unsupported(String),
}

/// Detecta el formato por el contenido.
pub fn import_bytes(data: &[u8], file_name: &str) -> Result<Imported, String> {
    let text = String::from_utf8_lossy(data);
    let head = text.trim_start();
    if head.starts_with("Filetype: Flipper NFC device") {
        return match from_flipper(&text) {
            Ok(d) => Ok(Imported::Mfc(d, "Flipper .nfc")),
            Err(e) if e.starts_with("unsupported:") => Ok(Imported::Unsupported(e[12..].to_string())),
            Err(e) => Err(e),
        };
    }
    if head.starts_with("Filetype:") {
        let t = head.lines().next().unwrap_or("").trim_start_matches("Filetype:").trim().to_string();
        return Ok(Imported::Unsupported(t));
    }
    if head.starts_with("+Sector:") {
        return from_mct(&text).map(|d| Imported::Mfc(d, "MCT"));
    }
    if head.starts_with('{') {
        return Dump::from_json(&text).map(|d| Imported::Mfc(d, "JSON"));
    }
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let is_hex = |l: &str, n: usize| l.len() == n && l.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if !lines.is_empty() && lines.iter().all(|l| is_hex(l, 32)) && data.iter().all(|b| b.is_ascii()) {
        return Dump::from_eml(&text).map(|d| Imported::Mfc(d, "EML"));
    }
    let keys = parse_key_list(&text);
    if !keys.is_empty() && data.iter().all(|b| b.is_ascii()) {
        return Ok(Imported::Keys(keys));
    }
    if MfcSize::from_blocks(data.len() / 16).is_some() && data.len().is_multiple_of(16) {
        return Dump::from_bin(data).map(|d| Imported::Mfc(d, "BIN"));
    }
    // Fichero de claves binario: 12 bytes por sector (A y B).
    if data.len().is_multiple_of(12) && [5usize, 16, 32, 40].contains(&(data.len() / 12)) && file_name.contains("key") {
        let n = data.len() / 12;
        let mut v = Vec::new();
        for i in 0..2 * n {
            let k = hex(&data[i * 6..i * 6 + 6]);
            if !v.contains(&k) {
                v.push(k);
            }
        }
        return Ok(Imported::Keys(v));
    }
    Err(crate::tr!("import-unknown"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn partial() -> Dump {
        let mut d = crate::mock::mock_dump();
        // Sector 15 sin leer y clave B del sector 2 desconocida.
        for u in &mut d.unknown[60..64] {
            *u = [true; 16];
        }
        d.unknown[11][10..16].fill(true);
        d
    }

    /// Los bytes desconocidos no tienen valor: se igualan a 0 para comparar.
    fn norm(mut d: Dump) -> Dump {
        for (b, u) in d.blocks.iter_mut().zip(&d.unknown) {
            for i in 0..16 {
                if u[i] {
                    b[i] = 0;
                }
            }
        }
        d
    }

    fn roundtrip(f: Format) -> Dump {
        let d = partial();
        match import_bytes(&export(&d, f), &format!("x.{}", f.ext())).unwrap() {
            Imported::Mfc(x, _) => x,
            o => panic!("{f:?}: {o:?}"),
        }
    }

    #[test]
    fn roundtrip_all_dump_formats() {
        let d = partial();
        for f in [Format::Eml, Format::Json, Format::Flipper, Format::Mct] {
            assert_eq!(norm(roundtrip(f)), norm(d.clone()), "{f:?}");
        }
        // .bin no puede representar bytes desconocidos: vuelven como 0 pero el resto es idéntico.
        let b = roundtrip(Format::Bin);
        assert_eq!(b.blocks[4], d.blocks[4]);
    }

    #[test]
    fn flipper_layout() {
        let s = to_flipper(&crate::mock::mock_dump());
        assert!(s.starts_with("Filetype: Flipper NFC device\nVersion: 4\n"));
        assert!(s.contains("Device type: Mifare Classic\n"));
        assert!(s.contains("UID: 3A F7 35 01\n"));
        assert!(s.contains("ATQA: 00 04\nSAK: 08\n"));
        assert!(s.contains("Mifare Classic type: 1K\nData format version: 2\n"));
        assert!(s.contains("Block 3: A0 A1 A2 A3 A4 A5 78 77 88 C1 B0 B1 B2 B3 B4 B5\n"));
        assert!(s.contains("Block 63: "));
    }

    #[test]
    fn flipper_v1_key_maps() {
        let mut s = to_flipper(&crate::mock::mock_dump()).replace("Data format version: 2", "Data format version: 1\nKey A map: 000000000000FFFE\nKey B map: 000000000000FFFF");
        s = s.replace("Version: 4", "Version: 2");
        let d = from_flipper(&s).unwrap();
        assert!(d.unknown[3][0]);
        assert!(!d.unknown[3][10]);
        assert!(!d.unknown[7][0]);
    }

    #[test]
    fn flipper_other_types_unsupported() {
        let s = "Filetype: Flipper NFC device\nVersion: 4\nDevice type: Mifare DESFire\nUID: 04 11 22 33 44 55 66\n";
        assert!(matches!(import_bytes(s.as_bytes(), "a.nfc").unwrap(), Imported::Unsupported(t) if t == "Mifare DESFire"));
        let r = "Filetype: Flipper RFID key\nVersion: 1\nKey type: EM4100\nData: 0F 03 68 56 8B\n";
        assert!(matches!(import_bytes(r.as_bytes(), "a.rfid").unwrap(), Imported::Unsupported(_)));
    }

    #[test]
    fn mct_layout() {
        let s = to_mct(&partial());
        assert!(s.starts_with("+Sector: 0\n3AF73501F90804006263646566676869\n"));
        assert!(s.contains("+Sector: 15\n--------------------------------\n"));
    }

    #[test]
    fn keys() {
        let d = crate::mock::mock_dump();
        let k = unique_keys(&d);
        assert_eq!(k, vec!["A0A1A2A3A4A5", "B0B1B2B3B4B5", "FFFFFFFFFFFF"]);
        let dic = String::from_utf8(export(&d, Format::KeysDic)).unwrap();
        assert!(matches!(import_bytes(dic.as_bytes(), "k.dic").unwrap(), Imported::Keys(v) if v == k));
        let flipper_dict = "# Flipper dict\nFFFFFFFFFFFF\na0a1a2a3a4a5\nFFFFFFFFFFFF\n";
        assert_eq!(parse_key_list(flipper_dict), vec!["FFFFFFFFFFFF", "A0A1A2A3A4A5"]);
        let kb = export(&d, Format::KeysBin);
        assert_eq!(kb.len(), 192);
        assert!(matches!(import_bytes(&kb, "hf-mf-x-key.bin").unwrap(), Imported::Keys(v) if v.len() == 3));
    }

    #[test]
    fn sec_key_import_caps() {
        // Muchas claves: se recortan a las primeras y se dice cuántas sobraban.
        let dic: String = (0..MAX_IMPORT_KEYS + 25).map(|i| format!("{i:012X}\n")).collect();
        let Imported::Keys(mut k) = import_bytes(dic.as_bytes(), "k.dic").unwrap() else { panic!("no es una lista de claves") };
        assert_eq!(k.len(), MAX_IMPORT_KEYS + 25);
        assert_eq!(cap_keys(&mut k), 25);
        assert_eq!((k.len(), k[0].as_str()), (MAX_IMPORT_KEYS, "000000000000"));
        let mut few = vec!["FFFFFFFFFFFF".to_string()];
        assert_eq!((cap_keys(&mut few), few.len()), (0, 1));
        // Fichero demasiado grande: error sin leerlo entero.
        let d = std::env::temp_dir().join(format!("pm3-keycap-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let big = d.join("big.dic");
        std::fs::write(&big, vec![b'#'; (MAX_KEY_FILE_BYTES + 1) as usize]).unwrap();
        assert!(read_key_file(&big).is_err());
        let ok = d.join("ok.dic");
        std::fs::write(&ok, "FFFFFFFFFFFF\n").unwrap();
        assert_eq!(read_key_file(&ok).unwrap(), "FFFFFFFFFFFF\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn value_blocks_and_reports() {
        let mut b = [0u8; 16];
        let v: i32 = 1234;
        b[0..4].copy_from_slice(&v.to_le_bytes());
        b[4..8].copy_from_slice(&(!v).to_le_bytes());
        b[8..12].copy_from_slice(&v.to_le_bytes());
        b[12] = 5;
        b[13] = !5;
        b[14] = 5;
        b[15] = !5;
        assert_eq!(value_block(&b), Some((1234, 5)));
        assert_eq!(value_block(&[0u8; 16]), None);
        let txt = String::from_utf8(export(&crate::mock::mock_dump(), Format::Txt)).unwrap();
        assert!(txt.contains("3AF73501"));
        assert!(!txt.contains("A0A1A2A3A4A5"));
        let txt = String::from_utf8(export_report(&crate::mock::mock_dump(), Format::Txt, true)).unwrap();
        assert!(txt.contains("A0A1A2A3A4A5"));
        let html = String::from_utf8(export(&partial(), Format::Html)).unwrap();
        assert!(html.contains("??"));
    }
}
