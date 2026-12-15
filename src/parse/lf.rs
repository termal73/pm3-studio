//! `lf search`, lectores EM410x/HID y T55xx.

use super::kv;
use crate::ansi::strip_level;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LfTag {
    /// Tipo tal como lo nombra el cliente: "EM410x ID", "HID Prox ID", ...
    pub kind: String,
    /// Identificador principal legible (ID EM, FC/CN de HID, ...).
    pub id: Option<String>,
    /// Hex crudo si está disponible (HID `raw:`).
    pub raw: Option<String>,
    pub details: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LfSearch {
    pub tags: Vec<LfTag>,
    pub chipset: Option<String>,
    pub none_found: bool,
}

impl LfSearch {
    pub fn summary_es(&self) -> String {
        if let Some(t) = self.tags.first() {
            let id = t.id.clone().unwrap_or_else(|| "sin ID".into());
            format!("Detectada etiqueta {} ({id})", friendly_lf_kind(&t.kind))
        } else if let Some(c) = &self.chipset {
            format!("No se reconoce el formato, pero el chip parece {c}")
        } else {
            "No se ha encontrado ninguna etiqueta de 125/134 kHz".into()
        }
    }
}

pub fn friendly_lf_kind(kind: &str) -> String {
    kind.trim_end_matches(" ID").trim().to_string()
}

/// `EM 410x ID 0F0368568B` → `0F0368568B`.
pub fn em410x_id(line: &str) -> Option<String> {
    let s = strip_level(line);
    let rest = s.trim().strip_prefix("EM 410x ")?;
    let rest = rest.strip_prefix("XL ").unwrap_or(rest);
    let rest = rest.strip_prefix("ID ")?;
    let id: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (!id.is_empty()).then_some(id)
}

/// Línea wiegand: `[H10301  ] HID H10301 26-bit    FC: 118  CN: 1603  parity ( ok )`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wiegand {
    pub format: String,
    pub description: String,
    pub fc: Option<u32>,
    pub cn: Option<u64>,
    pub parity_ok: Option<bool>,
}

pub fn wiegand_line(line: &str) -> Option<Wiegand> {
    let s = strip_level(line).trim();
    let s = s.strip_prefix('[')?;
    let close = s.find(']')?;
    let format = s[..close].trim().to_string();
    if format.is_empty() || format.contains(' ') {
        return None;
    }
    let rest = s[close + 1..].trim();
    let fc_pos = rest.find("FC:");
    let cn_pos = rest.find("CN:");
    let desc_end = [fc_pos, cn_pos].into_iter().flatten().min().unwrap_or(rest.len());
    let num_after = |key: &str| -> Option<u64> {
        let p = rest.find(key)?;
        rest[p + key.len()..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .ok()
    };
    if fc_pos.is_none() && cn_pos.is_none() {
        return None;
    }
    Some(Wiegand {
        format,
        description: rest[..desc_end].trim().to_string(),
        fc: num_after("FC:").map(|n| n as u32),
        cn: num_after("CN:"),
        parity_ok: rest.find("parity (").map(|p| rest[p..].contains("ok")),
    })
}

pub fn parse_lf_search(lines: &[String]) -> LfSearch {
    let mut out = LfSearch::default();
    let mut pending: Vec<(String, String)> = Vec::new();
    let mut pending_id: Option<String> = None;
    let mut pending_raw: Option<String> = None;
    let mut in_known = false;
    for raw in lines {
        let s = strip_level(raw).trim().to_string();
        if s.contains("pm3 -->") || s.is_empty() {
            continue;
        }
        if s.starts_with("Checking for known tags") {
            in_known = true;
            continue;
        }
        if s.contains("No known 125/134 kHz tags found") {
            out.none_found = true;
            continue;
        }
        if let Some(rest) = s.strip_prefix("Chipset") {
            out.chipset = Some(rest.trim_start_matches('.').trim().to_string());
            continue;
        }
        if let Some(rest) = s.strip_prefix("Valid ") {
            let kind = rest.trim_end_matches("found!").trim().to_string();
            out.tags.push(LfTag {
                kind,
                id: pending_id.take().or_else(|| pending.first().map(|(_, v)| v.clone())),
                raw: pending_raw.take(),
                details: std::mem::take(&mut pending),
            });
            continue;
        }
        if !in_known {
            continue;
        }
        if s.starts_with("Note:") || s.starts_with("Hint:") || s.starts_with("Searching for") || s.starts_with("Couldn't") {
            continue;
        }
        if let Some(id) = em410x_id(&s) {
            pending_id.get_or_insert(id);
            pending.push(("ID".into(), s.clone()));
            continue;
        }
        if let Some(w) = wiegand_line(&s) {
            let id = match (w.fc, w.cn) {
                (Some(fc), Some(cn)) => format!("FC {fc} · CN {cn}"),
                (None, Some(cn)) => format!("CN {cn}"),
                _ => w.format.clone(),
            };
            pending_id.get_or_insert(id);
            pending.push((w.format.clone(), w.description.clone()));
            continue;
        }
        if let Some(r) = s.strip_prefix("raw:") {
            pending_raw = Some(r.trim().to_string());
            continue;
        }
        if let Some((k, v)) = kv(&s) {
            pending.push((k, v));
        } else {
            pending.push((String::new(), s));
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct T55Detect {
    pub chip: Option<String>,
    pub modulation: Option<String>,
    pub bit_rate: Option<String>,
    pub block0: Option<String>,
    pub password_set: Option<bool>,
    pub password: Option<String>,
    pub failed: bool,
}

pub fn parse_t55_detect(lines: &[String]) -> T55Detect {
    let mut d = T55Detect::default();
    for raw in lines {
        let s = strip_level(raw).trim();
        if s.starts_with("Could not detect modulation") {
            d.failed = true;
        }
        if let Some((k, v)) = kv(s) {
            match k.as_str() {
                "Chip type" => d.chip = Some(v),
                "Modulation" => d.modulation = Some(v),
                "Bit rate" => d.bit_rate = Some(v),
                "Block0" => d.block0 = v.split_whitespace().next().map(str::to_string),
                "Password set" => d.password_set = Some(v.starts_with("Yes")),
                "Password" => d.password = Some(v),
                _ => {}
            }
        }
    }
    d
}

#[derive(Clone, Debug, PartialEq)]
pub struct T55Block {
    pub page: u8,
    pub block: u8,
    pub hex: String,
    pub ascii: String,
}

/// Filas ` 00 | 00148040 | 0000...0000 | ..@.` de `lf t55xx dump`.
pub fn parse_t55_dump(lines: &[String]) -> Vec<T55Block> {
    let mut out = Vec::new();
    let mut page = 0u8;
    for raw in lines {
        let s = strip_level(raw).trim();
        if s.contains("Page 1") {
            page = 1;
        } else if s.contains("Page 0") {
            page = 0;
        }
        let cols: Vec<&str> = s.split('|').map(str::trim).collect();
        if cols.len() >= 3
            && cols[0].len() == 2
            && cols[0].chars().all(|c| c.is_ascii_digit())
            && cols[1].len() == 8
            && cols[1].chars().all(|c| c.is_ascii_hexdigit())
        {
            out.push(T55Block {
                page,
                block: cols[0].parse().unwrap_or(0),
                hex: cols[1].to_string(),
                ascii: cols.get(3).map(|s| s.to_string()).unwrap_or_default(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    const LF_NONE: &str = include_str!("../../tests/samples/lf_search.ansi.txt");

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn lf_search_real_empty() {
        let r = parse_lf_search(&to_plain_lines(LF_NONE));
        assert!(r.none_found);
        assert!(r.tags.is_empty());
        assert_eq!(r.chipset, None);
        assert_eq!(r.summary_es(), "No se ha encontrado ninguna etiqueta de 125/134 kHz");
    }

    // Formato reproducido de cmdlf.c / cmdlfem410x.c (PrintAndLogEx) en el commit da509461b.
    #[test]
    fn lf_search_em410x() {
        let s = "[=] Note: False Positives ARE possible\n[=] \n[=] Checking for known tags...\n[=] \n[+] EM 410x ID 0F0368568B\n[+] EM410x ( RF/64 )\n[=] -------- Possible de-scramble patterns ---------\n[+] Unique TAG ID      : F0C0166AD1\n[=] HoneyWell IdentKey\n[+]     DEZ 8          : 06837899\n[+] \n[+] Valid EM410x ID found!\n\n[=] Searching for auth LF and special cases...\n[+] Chipset... T55xx\n";
        let r = parse_lf_search(&lines(s));
        assert!(!r.none_found);
        assert_eq!(r.tags.len(), 1);
        assert_eq!(r.tags[0].kind, "EM410x ID");
        assert_eq!(r.tags[0].id.as_deref(), Some("0F0368568B"));
        assert_eq!(r.chipset.as_deref(), Some("T55xx"));
        assert!(r.summary_es().contains("0F0368568B"));
    }

    #[test]
    fn lf_search_hid() {
        let s = "[=] Checking for known tags...\n[+] [H10301  ] HID H10301 26-bit                FC: 118  CN: 1603  parity ( ok )\n[=] found 1 matching format\n[=] raw: 000000000000002006ec0c86\n\n[+] Valid HID Prox ID found!\n";
        let r = parse_lf_search(&lines(s));
        assert_eq!(r.tags[0].kind, "HID Prox ID");
        assert_eq!(r.tags[0].id.as_deref(), Some("FC 118 · CN 1603"));
        assert_eq!(r.tags[0].raw.as_deref(), Some("000000000000002006ec0c86"));
        let w = wiegand_line("[+] [H10301  ] HID H10301 26-bit                FC: 118  CN: 1603  parity ( ok )").unwrap();
        assert_eq!(w.format, "H10301");
        assert_eq!(w.fc, Some(118));
        assert_eq!(w.cn, Some(1603));
        assert_eq!(w.parity_ok, Some(true));
    }

    #[test]
    fn em_reader_line() {
        assert_eq!(em410x_id("[+] EM 410x ID 0F0368568B").as_deref(), Some("0F0368568B"));
        assert_eq!(em410x_id("[+] EM 410x XL ID 123456789ABCDEF0123456").as_deref(), Some("123456789ABCDEF0123456"));
        assert_eq!(em410x_id("[+] nothing"), None);
    }

    #[test]
    fn t55() {
        let s = "[=]  Chip type......... T55x7\n[=]  Modulation........ ASK\n[=]  Bit rate.......... 5 - RF/64\n[=]  Inverted.......... No\n[=]  Offset............ 33\n[=]  Seq. terminator... Yes\n[=]  Block0............ 00148040 (auto detect)\n[=]  Downlink mode..... default/fixed bit length\n[=]  Password set...... No\n";
        let d = parse_t55_detect(&lines(s));
        assert_eq!(d.chip.as_deref(), Some("T55x7"));
        assert_eq!(d.block0.as_deref(), Some("00148040"));
        assert_eq!(d.password_set, Some(false));
        let dump = "[=] Reading Page 0:\n[=] blk | hex data | binary                           | ascii\n[=] ----+----------+----------------------------------+-------\n[+]  00 | 00148040 | 00000000000101001000000001000000 | ..@.\n[+]  01 | FF83C03A | 11111111100000111100000000111010 | ...:\n[=] Reading Page 1:\n[+]  00 | 00148040 | 00000000000101001000000001000000 | ..@.\n";
        let b = parse_t55_dump(&lines(dump));
        assert_eq!(b.len(), 3);
        assert_eq!(b[1].hex, "FF83C03A");
        assert_eq!(b[2].page, 1);
    }
}
