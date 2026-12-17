//! Vista previa de un volcado de la biblioteca, sin abrir el editor: un
//! resumen según el tipo (mapa de sectores y valores en MIFARE Classic,
//! páginas y NDEF en Ultralight/NTAG, campos de LF) y los primeros bytes.
//! El contenido es de fuera: todo se acota y nada se ejecuta.

use std::path::Path;

/// Bytes como máximo que se leen para previsualizar.
pub const MAX_READ: u64 = 1024 * 1024;
/// Filas hex como máximo.
pub const MAX_ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// Clave de fábrica (FFFFFFFFFFFF).
    Default,
    Known,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectorCell {
    pub a: KeyState,
    pub b: KeyState,
    /// Algún bloque de datos distinto de cero.
    pub data: bool,
    pub values: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub title: String,
    /// (clave i18n de la etiqueta, valor).
    pub facts: Vec<(&'static str, String)>,
    pub sectors: Vec<SectorCell>,
    /// (dirección, bytes; `None` = desconocido).
    pub hex: Vec<(String, Vec<Option<u8>>)>,
    pub ndef: Vec<String>,
    /// No se pudo interpretar (clave i18n); se enseñan los primeros bytes.
    pub error: Option<&'static str>,
}

/// Resumen de un fichero. Lee como mucho `MAX_READ` bytes.
pub fn of_file(path: &Path) -> Preview {
    use std::io::Read;
    let mut data = Vec::new();
    let ok = std::fs::File::open(path).and_then(|f| f.take(MAX_READ).read_to_end(&mut data)).is_ok();
    if !ok {
        return Preview { error: Some("pv-unreadable"), ..Default::default() };
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    of_bytes(&data, &name)
}

pub fn of_bytes(data: &[u8], name: &str) -> Preview {
    if let Ok(crate::export::Imported::Mfc(d, _)) = crate::export::import_bytes(data, name) {
        return mfc(&d);
    }
    if let Ok(text) = std::str::from_utf8(data) {
        if name.ends_with(".json")
            && let Ok(d) = crate::hf::mfu::Dump::from_json(text)
        {
            return mfu(&d);
        }
        if name.ends_with(".rfid") || text.starts_with("Filetype: Flipper RFID key") {
            return rfid(text);
        }
    }
    if let Some((card, uid)) = crate::hf::inspect_dump(data, name) {
        let mut p = Preview { title: card, hex: raw_rows(data), ..Default::default() };
        if let Some(u) = uid {
            p.facts.push(("col-uid", u));
        }
        return p;
    }
    Preview { error: Some("pv-unknown"), hex: raw_rows(data), ..Default::default() }
}

fn raw_rows(data: &[u8]) -> Vec<(String, Vec<Option<u8>>)> {
    data.chunks(16).take(MAX_ROWS).enumerate().map(|(i, c)| (format!("{:04X}", i * 16), c.iter().map(|b| Some(*b)).collect())).collect()
}

fn mfc(d: &crate::mifare::Dump) -> Preview {
    use crate::mifare;
    let mut p = Preview { title: format!("MIFARE Classic {}", d.size.label()), ..Default::default() }; // i18n-ok: producto
    p.facts.push(("col-uid", d.uid()));
    let mut known = 0;
    let mut values = Vec::new();
    for s in 0..d.sectors() {
        let tb = mifare::trailer_of(s);
        let key = |r: std::ops::Range<usize>| {
            if r.clone().any(|i| d.unknown[tb][i]) {
                KeyState::Unknown
            } else if d.blocks[tb][r].iter().all(|b| *b == 0xFF) {
                KeyState::Default
            } else {
                KeyState::Known
            }
        };
        let (a, b) = (key(0..6), key(10..16));
        known += (a != KeyState::Unknown) as usize + (b != KeyState::Unknown) as usize;
        let first = mifare::first_block(s);
        let blocks = first..first + mifare::blocks_in_sector(s);
        let mut data = false;
        let mut nv = 0;
        for blk in blocks.filter(|b| !mifare::is_trailer(*b) && *b != 0) {
            if d.blocks[blk].iter().any(|x| *x != 0) && !d.unknown[blk].iter().all(|x| *x) {
                data = true;
            }
            if let Some((v, _)) = crate::export::value_block(&d.blocks[blk]) {
                nv += 1;
                if values.len() < 6 {
                    values.push(format!("{blk:03}: {v}"));
                }
            }
        }
        p.sectors.push(SectorCell { a, b, data, values: nv });
    }
    p.facts.push(("pv-keys", format!("{known}/{}", d.sectors() * 2)));
    if !values.is_empty() {
        p.facts.push(("pv-values", values.join("  ")));
    }
    if let Some((ver, entries, crc, _)) = crate::hf::mfc::mad(d) {
        let ndef = entries.iter().any(|(_, aid)| *aid == 0xE103);
        p.facts.push(("pv-mad", format!("v{ver}{}{}", if crc { "" } else { " (CRC!)" }, if ndef { ", NDEF" } else { "" })));
    }
    p.hex = (0..d.blocks.len().min(MAX_ROWS))
        .map(|b| (format!("{b:03}"), d.blocks[b].iter().zip(&d.unknown[b]).map(|(x, u)| if *u { None } else { Some(*x) }).collect()))
        .collect();
    p
}

fn mfu(d: &crate::hf::mfu::Dump) -> Preview {
    let mut p = Preview { title: format!("{:?}", d.model()), ..Default::default() };
    p.facts.push(("col-uid", d.uid()));
    p.facts.push(("pv-pages", d.pages.len().to_string()));
    let area: Vec<u8> = d.pages.iter().skip(4).flat_map(|x| x.unwrap_or([0; 4])).collect();
    if let Some(msg) = crate::hf::mfu::ndef_from_tlv(&area)
        && let Ok(recs) = crate::ndef::parse_message(&msg)
    {
        p.ndef = recs.iter().take(8).map(record_line).collect();
    }
    p.hex = d.pages.chunks(4).take(MAX_ROWS).enumerate().map(|(i, c)| (format!("{:03}", i * 4), c.iter().flat_map(|pg| pg.map(|x| x.map(Some)).unwrap_or([None; 4])).collect())).collect();
    p
}

/// Una línea legible por registro NDEF (enlace o texto; si no, el tipo).
pub(crate) fn record_line(r: &crate::ndef::Record) -> String {
    use crate::ndef::Decoded;
    let s = match r.decode() {
        Decoded::Uri(u) => u,
        Decoded::Text { text, .. } => text,
        _ => r.type_str(),
    };
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}

fn rfid(text: &str) -> Preview {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|x| x.trim().chars().take(120).collect::<String>());
    let mut p = Preview { title: get("Key type:").unwrap_or_else(|| "LF".into()), ..Default::default() };
    if let Some(d) = get("Data:") {
        p.facts.push(("pv-data", d.clone()));
        // HID H10301 (26 bits): facility code y número de tarjeta.
        if p.title.eq_ignore_ascii_case("H10301") {
            let b: Vec<u8> = d.split_whitespace().filter_map(|x| u8::from_str_radix(x, 16).ok()).collect();
            if b.len() == 3 {
                p.facts.push(("pv-fc", b[0].to_string()));
                p.facts.push(("pv-cn", (u16::from(b[1]) << 8 | u16::from(b[2])).to_string()));
            }
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mifare_classic_summary() {
        let d = crate::mock::mock_dump();
        let p = of_bytes(&d.to_bin(), "hf-mf-3AF73501-dump.bin");
        assert!(p.title.starts_with("MIFARE Classic"));
        assert_eq!(p.sectors.len(), 16);
        assert!(p.facts.iter().any(|(k, v)| *k == "col-uid" && v == "3AF73501"));
        assert!(p.facts.iter().any(|(k, v)| *k == "pv-mad" && v.contains("NDEF")));
        assert_eq!(p.hex.len(), MAX_ROWS);
        assert!(p.error.is_none());
    }

    #[test]
    fn hid_rfid_fields() {
        let p = of_bytes(b"Filetype: Flipper RFID key\nVersion: 1\nKey type: H10301\nData: 2A 30 39\n", "x.rfid");
        assert_eq!(p.title, "H10301");
        assert!(p.facts.contains(&("pv-fc", "42".into())));
        assert!(p.facts.contains(&("pv-cn", "12345".into())));
    }

    #[test]
    fn ultralight_pages_and_ndef() {
        // NTAG213 con un registro URI "https://example.com".
        let mut blocks = serde_json::Map::new();
        let mut mem = vec![0x04, 0xA1, 0xB2, 0x9F, 0x8C, 0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0xE1, 0x10, 0x12, 0x00];
        let rec = crate::ndef::encode_message(&[crate::ndef::Record::uri("https://example.com")]);
        mem.extend(crate::ndef::wrap_tlv(&rec));
        mem.resize(45 * 4, 0);
        for (i, c) in mem.chunks(4).enumerate() {
            blocks.insert(i.to_string(), serde_json::Value::String(c.iter().map(|b| format!("{b:02X}")).collect()));
        }
        let json = serde_json::json!({"Created": "proxmark3", "FileType": "mfu", "Card": {"UID": "04A1B28C010203"}, "blocks": blocks});
        let p = of_bytes(json.to_string().as_bytes(), "hf-mfu-04A1B2-dump.json");
        assert!(p.error.is_none(), "{p:?}");
        assert_eq!(p.ndef, vec!["https://example.com".to_string()]);
        assert!(p.facts.contains(&("pv-pages", "45".into())));
    }

    #[test]
    fn corrupt_files_show_bytes() {
        let p = of_bytes(&[0xDE, 0xAD, 0xBE, 0xEF], "junk.bin");
        assert_eq!(p.error, Some("pv-unknown"));
        assert_eq!(p.hex[0].1.len(), 4);
        let big = vec![0u8; 10_000];
        assert_eq!(of_bytes(&big, "x.dat").hex.len(), MAX_ROWS);
    }
}
