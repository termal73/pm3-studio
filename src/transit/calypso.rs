//! Calypso (ISO 14443-B con aplicación ISO 7816): lectura del JSON que guarda
//! `hf calypso dump` (cliente RRG da509461b, `client/src/cmdhfcalypso.c`:
//! `{"type":"calypso-dump","profiles":[{"nodes":[{"kind","lid","parent","sfi",
//! "records":{"01":"HEX"}}]}]}`), del fichero ICC y reparto entre Intercode,
//! MOBIB y Lisboa Viva según la red del entorno (bits 13..36 del registro 1
//! de 2001, como `CalypsoRegistry` de Metrodroid b910c18).

use super::intercode::{self, Files};
use super::{Currency, Kind, Stamp, TransitView, be, bits, hex};
use crate::tr;
use std::collections::BTreeMap;

/// Ficheros del volcado: LID → registros (en orden de número de registro).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dump {
    pub by_lid: BTreeMap<u16, Vec<Vec<u8>>>,
    pub by_sfi: BTreeMap<u8, Vec<Vec<u8>>>,
    pub serial: Option<String>,
}

/// SFI de reserva por LID (`CalypsoApplication.File`).
const SFI: &[(u16, u8)] = &[
    (0x0002, 0x02),
    (0x0003, 0x03),
    (0x2001, 0x07),
    (0x2010, 0x08),
    (0x2020, 0x09),
    (0x2030, 0x06),
    (0x202A, 0x0A),
    (0x202B, 0x0B),
    (0x202C, 0x0C),
    (0x202D, 0x0D),
    (0x2040, 0x1D),
    (0x2050, 0x1E),
    (0x2069, 0x19),
    (0x1014, 0x14),
];

impl Dump {
    pub fn records(&self, lid: u16) -> Vec<Vec<u8>> {
        if let Some(r) = self.by_lid.get(&lid).filter(|r| !r.is_empty()) {
            return r.clone();
        }
        SFI.iter()
            .find(|(l, _)| *l == lid)
            .and_then(|(_, s)| self.by_sfi.get(s))
            .cloned()
            .unwrap_or_default()
    }
}

pub fn parse_dump(json: &str) -> Result<Dump, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if v.get("type").and_then(|t| t.as_str()) != Some("calypso-dump") {
        return Err(tr!("tr-calypso-not-dump"));
    }
    let mut d = Dump::default();
    for prof in v
        .get("profiles")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
    {
        if d.serial.is_none() {
            d.serial = prof
                .get("serial")
                .and_then(|s| s.as_str())
                .map(str::to_string);
        }
        for n in prof
            .get("nodes")
            .and_then(|n| n.as_array())
            .into_iter()
            .flatten()
        {
            let Some(recs) = n.get("records").and_then(|r| r.as_object()) else {
                continue;
            };
            let mut list: Vec<(u32, Vec<u8>)> = recs
                .iter()
                .filter_map(|(k, h)| {
                    Some((u32::from_str_radix(k, 16).ok()?, super::unhex(h.as_str()?)?))
                })
                .collect();
            list.sort_by_key(|x| x.0);
            let records: Vec<Vec<u8>> = list.into_iter().map(|x| x.1).collect();
            if let Some(lid) = n
                .get("lid")
                .and_then(|l| l.as_str())
                .and_then(|l| u16::from_str_radix(l, 16).ok())
            {
                d.by_lid.entry(lid).or_insert_with(|| records.clone());
            }
            if let Some(sfi) = n.get("sfi").and_then(|s| s.as_u64()) {
                d.by_sfi.entry(sfi as u8).or_insert(records);
            }
        }
    }
    if d.by_lid.is_empty() && d.by_sfi.is_empty() {
        return Err(tr!("tr-calypso-empty"));
    }
    Ok(d)
}

/// Fabricante del chip (byte 22 del ICC, `CalypsoData.kt`).
fn manufacturer(b: u8) -> &'static str {
    match b {
        0x00 => "ASK",
        0x01 => "Intec",
        0x02 | 0x11 | 0x20 | 0x2E => "Calypso",
        0x03 => "Ascom",
        0x04 => "Thales",
        0x05 => "Sagem",
        0x06 => "Axalto",
        0x07 => "Bull",
        0x08 => "Spirtech",
        0x09 => "BMS",
        0x0A => "Oberthur",
        0x0B => "Gemplus",
        0x0C => "Magnadata",
        0x0D => "Calmell",
        0x0E => "Mecstar",
        0x0F => "ACG",
        0x10 => "STMicroelectronics",
        0x12 => "Gide",
        0x13 => "OTI",
        0x14 => "Gemalto",
        0x15 => "Watchdata",
        0x16 => "Alios",
        0x17 => "SPS",
        0x18 => "IRSA",
        0x21 => "Innovatron",
        _ => "?",
    }
}

pub fn decode(d: &Dump) -> TransitView {
    let mut v = TransitView::new(Kind::Calypso, Currency::Eur, "tr-tz-paris");
    v.source_credits = vec![super::SRC_METRODROID, super::SRC_RRG];
    v.approximate = true;
    if let Some(icc) = d.records(0x0002).first() {
        if icc.len() >= 27 {
            v.serial = Some(hex(&icc[12..20]));
            if let Some(c) = be(icc, 20, 2).and_then(|c| super::bcd(c, 4)) {
                v.info.push((tr!("tr-country"), c.to_string()));
            }
            v.info.push((
                tr!("tr-manufacturer"),
                format!("{} (0x{:02X})", manufacturer(icc[22]), icc[22]),
            ));
            if let Some(days) = be(icc, 25, 2) {
                v.info.push((
                    tr!("tr-manufactured"),
                    Stamp::date(days as i64, (1990, 1, 1)).text(),
                ));
            }
        }
    } else if let Some(s) = &d.serial {
        v.serial = Some(s.clone());
    }
    let get = |lid: u16| d.records(lid);
    let files = Files { get: &get };
    let env = d.records(0x2001).first().cloned().unwrap_or_default();
    let net = bits(&env, 13, 24);
    match net {
        Some(intercode::MOBIB_NETWORK) => intercode::decode_mobib(&files, &mut v),
        _ if bits(&env, 13, 12) == Some(intercode::COUNTRY_PORTUGAL) => {
            intercode::decode_lisboa(&files, &mut v)
        }
        Some(n) if intercode::is_intercode(n) => intercode::decode_intercode(&files, &mut v),
        Some(n) => {
            v.info.push((tr!("tr-network"), format!("0x{n:06X}")));
            v.notes.push(tr!("tr-calypso-unknown-net"));
        }
        None => v.notes.push(tr!("tr-calypso-no-env")),
    }
    v.trips.sort_by_key(|t| std::cmp::Reverse(t.when));
    v.notes.push(tr!("tr-calypso-limit"));
    for (lid, recs) in &d.by_lid {
        for (i, r) in recs.iter().enumerate() {
            v.raw.push((format!("{lid:04X}/{:02}", i + 1), hex(r)));
        }
    }
    v
}

/// JSON sintético con la forma del de `hf calypso dump` (para pruebas y la demo).
pub fn sample_json() -> String {
    let (env, list, contract, event) = intercode::sample_navigo();
    let mut icc = vec![0u8; 29];
    icc[12..20].copy_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x12, 0x34, 0x56, 0x78]);
    icc[20..22].copy_from_slice(&[0x02, 0x50]);
    icc[22] = 0x10;
    icc[25..27].copy_from_slice(&9000u16.to_be_bytes());
    let node = |lid: &str, parent: &str, sfi: u8, recs: &[Vec<u8>]| {
        let r: serde_json::Map<String, serde_json::Value> = recs
            .iter()
            .enumerate()
            .map(|(i, x)| (format!("{:02X}", i + 1), serde_json::Value::String(hex(x))))
            .collect();
        serde_json::json!({"kind": "ef", "lid": lid, "parent": parent, "sfi": sfi, "sources": ["known"], "records": r})
    };
    serde_json::json!({
        "type": "calypso-dump",
        "profiles": [{
            "serial": "0000000012345678",
            "startupInfo": null,
            "nodes": [
                {"kind": "df", "default": true, "aid": "315449432E494341", "lid": "2000", "parent": "3F00", "sources": ["selected"]},
                node("0002", "3F00", 2, &[icc]),
                node("2001", "2000", 7, &[env]),
                node("2050", "2000", 0x1E, &[list]),
                node("2020", "2000", 9, &[contract]),
                node("2010", "2000", 8, &[event, vec![0u8; 29]]),
                node("2069", "2000", 0x19, &[vec![0, 0, 0x0A]]),
            ]
        }]
    })
    .to_string()
}

pub fn sample_view() -> Option<TransitView> {
    parse_dump(&sample_json()).ok().map(|d| decode(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_dump_json() {
        let d = parse_dump(&sample_json()).unwrap();
        assert_eq!(d.records(0x2010).len(), 2);
        let v = decode(&d);
        assert_eq!(v.serial.as_deref(), Some("0000000012345678"));
        assert!(v.info.iter().any(|(_, x)| x == "250"));
        assert!(
            v.info
                .iter()
                .any(|(_, x)| x.starts_with("STMicroelectronics"))
        );
        assert!(v.info.iter().any(|(_, x)| x == "2014-08-23"));
        assert_eq!(v.card_name, "Navigo (Paris)");
        assert_eq!(v.trips.len(), 1);
        assert!(v.approximate);
        assert!(v.raw.iter().any(|(k, _)| k == "2001/01"));
    }

    #[test]
    fn rejects_other_json() {
        assert!(parse_dump("{\"type\":\"other\"}").is_err());
        assert!(parse_dump("no json").is_err());
        assert!(parse_dump("{\"type\":\"calypso-dump\",\"profiles\":[]}").is_err());
    }

    #[test]
    fn sfi_fallback() {
        let mut d = Dump::default();
        d.by_sfi.insert(0x07, vec![vec![1, 2, 3]]);
        assert_eq!(d.records(0x2001), vec![vec![1, 2, 3]]);
    }
}
