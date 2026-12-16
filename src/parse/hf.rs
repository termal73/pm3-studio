//! `hf search`, `hf mf autopwn` y detección de tarjetas "mágicas".

use super::{backticked, hex_tokens, kv};
use crate::ansi::strip_level;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Magic {
    Gen1a,
    Gen1b,
    Gen2Cuid,
    Gen3,
    Gen4Gtu,
    Gen4Gdm,
    Fuid,
}

impl Magic {
    pub fn label(self) -> &'static str {
        match self {
            Magic::Gen1a => "Gen1a (backdoor)",
            Magic::Gen1b => "Gen1b (backdoor)",
            Magic::Gen2Cuid => "Gen2 / CUID",
            Magic::Gen3 => "Gen3 / APDU",
            Magic::Gen4Gtu => "Gen4 GTU",
            Magic::Gen4Gdm => "Gen4 GDM / USCUID",
            Magic::Fuid => "FUID (write-once)",
        }
    }
    pub fn from_capability(s: &str) -> Option<Magic> {
        let s = s.trim();
        Some(if s.starts_with("Gen 1a") {
            Magic::Gen1a
        } else if s.starts_with("Gen 1b") {
            Magic::Gen1b
        } else if s.starts_with("Gen 2") {
            Magic::Gen2Cuid
        } else if s.starts_with("Gen 3") {
            Magic::Gen3
        } else if s.starts_with("Gen 4 GTU") {
            Magic::Gen4Gtu
        } else if s.starts_with("Gen 4 GDM") {
            Magic::Gen4Gdm
        } else if s.starts_with("Write Once") {
            Magic::Fuid
        } else {
            return None;
        })
    }
    /// ¿Admite `hf mf cload` / `csetblk` (comandos de puerta trasera)?
    pub fn has_backdoor(self) -> bool {
        matches!(self, Magic::Gen1a | Magic::Gen1b)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HfSearch {
    pub uid: Option<String>,
    pub atqa: Option<String>,
    pub sak: Option<String>,
    pub types: Vec<String>,
    pub valid: Vec<String>,
    pub magic: Vec<Magic>,
    pub prng: Option<String>,
    pub static_nonce: bool,
    pub none_found: bool,
}

impl HfSearch {
    pub fn is_mifare_classic(&self) -> bool {
        self.types.iter().any(|t| t.contains("MIFARE Classic") || t.contains("MIFARE Mini") || t.contains("MIFARE Plus"))
            || self.sak.as_deref().is_some_and(|s| matches!(s, "08" | "09" | "18" | "88" | "28" | "38"))
    }
    /// ¿El cliente la lista expresamente como Classic/Mini (no solo como Plus)?
    pub fn is_mifare_classic_only(&self) -> bool {
        self.types.iter().any(|t| t.contains("MIFARE Classic") || t.contains("MIFARE Mini"))
    }
    /// Tamaño de MIFARE Classic deducido del SAK / tipos.
    pub fn mfc_size(&self) -> MfcSize {
        if self.types.iter().any(|t| t.contains("4K")) || self.sak.as_deref() == Some("18") {
            MfcSize::K4
        } else if self.types.iter().any(|t| t.contains("Mini")) || self.sak.as_deref() == Some("09") {
            MfcSize::Mini
        } else if self.types.iter().any(|t| t.contains("2K")) || self.sak.as_deref() == Some("19") {
            MfcSize::K2
        } else {
            MfcSize::K1
        }
    }
    pub fn summary_es(&self) -> String {
        match (&self.uid, self.types.first(), self.valid.first()) {
            (Some(uid), Some(t), _) => format!("{t} · UID {uid}"),
            (Some(uid), None, Some(v)) => format!("{v} · UID {uid}"),
            (Some(uid), None, None) => crate::tr!("hf-uid-only", uid = uid),
            (None, _, Some(v)) => crate::tr!("hf-found", kind = v),
            _ => crate::tr!("hf-none"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MfcSize {
    Mini,
    #[default]
    K1,
    K2,
    K4,
}

impl MfcSize {
    pub fn flag(self) -> &'static str {
        match self {
            MfcSize::Mini => "--mini",
            MfcSize::K1 => "--1k",
            MfcSize::K2 => "--2k",
            MfcSize::K4 => "--4k",
        }
    }
    pub fn sectors(self) -> usize {
        match self {
            MfcSize::Mini => 5,
            MfcSize::K1 => 16,
            MfcSize::K2 => 32,
            MfcSize::K4 => 40,
        }
    }
    pub fn blocks(self) -> usize {
        match self {
            MfcSize::Mini => 20,
            MfcSize::K1 => 64,
            MfcSize::K2 => 128,
            MfcSize::K4 => 256,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            MfcSize::Mini => "Mini",
            MfcSize::K1 => "1K",
            MfcSize::K2 => "2K",
            MfcSize::K4 => "4K",
        }
    }
    pub fn from_blocks(n: usize) -> Option<MfcSize> {
        Some(match n {
            20 => MfcSize::Mini,
            64 => MfcSize::K1,
            128 => MfcSize::K2,
            256 => MfcSize::K4,
            _ => return None,
        })
    }
}

pub fn parse_hf_search(lines: &[String]) -> HfSearch {
    let mut h = HfSearch::default();
    let mut in_types = false;
    for raw in lines {
        let full = strip_level(raw);
        let s = full.trim();
        if s.contains("pm3 -->") {
            continue;
        }
        if s.starts_with("Possible types") {
            in_types = true;
            continue;
        }
        if in_types {
            // Las líneas de tipo van sangradas (3+ espacios) tras el prefijo de nivel.
            if full.starts_with("   ") && !s.is_empty() {
                h.types.push(s.to_string());
                continue;
            }
            in_types = false;
        }
        if s.contains("No known/supported 13.56 MHz tags found") {
            h.none_found = true;
            continue;
        }
        if let Some(rest) = s.strip_prefix("Valid ") {
            h.valid.push(rest.trim_end_matches("found").trim().to_string());
            continue;
        }
        if let Some(rest) = s.strip_prefix("Magic capabilities") {
            let cap = rest.trim_start_matches('.').trim();
            if let Some(m) = Magic::from_capability(cap)
                && !h.magic.contains(&m)
            {
                h.magic.push(m);
            }
            continue;
        }
        if let Some((k, v)) = kv(s) {
            match k.as_str() {
                "UID" if h.uid.is_none() => {
                    let hex = hex_tokens(&v);
                    if !hex.is_empty() {
                        h.uid = Some(group_hex(&hex));
                    }
                }
                "ATQA" if h.atqa.is_none() => h.atqa = Some(group_hex(&hex_tokens(&v))),
                "SAK" if h.sak.is_none() => h.sak = Some(hex_tokens(&v)),
                "Prng detection" => h.prng = Some(v),
                "Static nonce" => h.static_nonce = v.starts_with("yes"),
                _ => {}
            }
        }
    }
    h
}

fn group_hex(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).to_uppercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Evento incremental producido por cada línea de `hf mf autopwn`.
#[derive(Clone, Debug, PartialEq)]
pub enum AutopwnEvent {
    KeyFound { sector: usize, key_type: char, key: String },
    Phase(String),
    Saved(String),
    Finished { seconds: Option<f32> },
    Failure(String),
}

pub fn parse_autopwn_line(line: &str) -> Option<AutopwnEvent> {
    let s = strip_level(line).trim();
    if let Some(rest) = s.strip_prefix("Target sector") {
        // "Target sector   3 key type A -- found valid key [ FFFFFFFFFFFF ]"
        let mut it = rest.split_whitespace();
        let sector = it.next()?.parse().ok()?;
        let kt_pos = rest.find("key type")?;
        let key_type = rest[kt_pos + 8..].trim_start().chars().next()?;
        let k0 = rest.find('[')?;
        let k1 = rest[k0..].find(']')? + k0;
        let key = rest[k0 + 1..k1].trim().to_uppercase();
        return Some(AutopwnEvent::KeyFound { sector, key_type, key });
    }
    if s.starts_with("--- ") && s.contains("mode") {
        let name = s.trim_start_matches("- ").trim_matches('-').trim();
        let name = name.trim_start_matches("Enter ").trim_end_matches(" mode");
        return Some(AutopwnEvent::Phase(name.to_string()));
    }
    if s.starts_with("Saved") {
        if let Some(p) = backticked(s) {
            return Some(AutopwnEvent::Saved(p));
        }
        if let Some(p) = s.strip_prefix("Saved to json file ") {
            return Some(AutopwnEvent::Saved(p.trim().to_string()));
        }
    }
    if s.starts_with("Found keys have been dumped to")
        && let Some(p) = backticked(s) {
            return Some(AutopwnEvent::Saved(p));
        }
    if let Some(rest) = s.strip_prefix("Autopwn execution time:") {
        return Some(AutopwnEvent::Finished { seconds: super::first_number(rest) });
    }
    for f in [
        "No usable key was found",
        "Tag isn't vulnerable to Nested Attack",
        "Failed to recover a key",
        "Fail, transfer from device time-out",
        "aborted via keyboard",
        "Can't select card",
        "No tag detected or wrong tag type",
    ] {
        if s.contains(f) {
            return Some(AutopwnEvent::Failure(s.to_string()));
        }
    }
    None
}

/// Fila de la tabla de claves ` 000 | 003 | FFFFFFFFFFFF | D | FFFFFFFFFFFF | D `.
pub fn parse_key_row(line: &str) -> Option<(usize, Option<String>, Option<String>)> {
    let s = strip_level(line).trim();
    let cols: Vec<&str> = s.split('|').map(str::trim).collect();
    if cols.len() < 6 || cols[0].len() != 3 || !cols[0].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let key = |c: &str| (c.len() == 12 && c.chars().all(|x| x.is_ascii_hexdigit())).then(|| c.to_uppercase());
    Some((cols[0].parse().ok()?, key(cols[2]), key(cols[4])))
}

/// Resultado de `hf mf cgetblk --blk 0`: si devuelve datos, la tarjeta es Gen1a.
pub fn cgetblk_data(lines: &[String]) -> Option<String> {
    for raw in lines {
        let s = strip_level(raw).trim();
        // " 0 | 01 02 03 04 ... | ascii" o "data: 01 02 ..."
        let candidate = if let Some(p) = s.find('|') {
            let rest = &s[p + 1..];
            rest.split('|').next().unwrap_or(rest)
        } else if let Some(r) = s.strip_prefix("data:") {
            r
        } else {
            continue;
        };
        let hex = hex_tokens(candidate.trim());
        if hex.len() == 32 {
            return Some(hex.to_uppercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    const HF_NONE: &str = include_str!("../../tests/samples/hf_search.ansi.txt");

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn hf_search_real_empty() {
        let h = parse_hf_search(&to_plain_lines(HF_NONE));
        assert!(h.none_found);
        assert_eq!(h.uid, None);
        assert_eq!(h.summary_es(), "No se ha encontrado ninguna tarjeta de 13,56 MHz");
    }

    // Formato reproducido de cmdhf14a.c (hf 14a info) en el commit da509461b.
    #[test]
    fn hf_search_mfc_1k_gen1a() {
        let s = "\n[+]  UID: 3A F7 35 01   ( ONUID, re-used )\n[+] ATQA: 00 04\n[+]  SAK: 08 [2]\n[+] Possible types:\n[+]    MIFARE Classic 1K\n[=] \n[=] Proprietary non iso14443-4 card found\n[=] RATS not supported\n[+] Magic capabilities... Gen 1a\n[+] Prng detection..... weak\n[?] Hint: Use `hf mf c*` magic commands\n\n[+] Valid ISO 14443-A tag found\n";
        let h = parse_hf_search(&lines(s));
        assert_eq!(h.uid.as_deref(), Some("3A F7 35 01"));
        assert_eq!(h.atqa.as_deref(), Some("00 04"));
        assert_eq!(h.sak.as_deref(), Some("08"));
        assert_eq!(h.types, vec!["MIFARE Classic 1K".to_string()]);
        assert_eq!(h.magic, vec![Magic::Gen1a]);
        assert_eq!(h.prng.as_deref(), Some("weak"));
        assert_eq!(h.valid, vec!["ISO 14443-A tag".to_string()]);
        assert!(h.is_mifare_classic());
        assert_eq!(h.mfc_size(), MfcSize::K1);
        assert!(!h.none_found);
    }

    #[test]
    fn autopwn_lines() {
        assert_eq!(
            parse_autopwn_line("[+] Target sector   3 key type A -- found valid key [ ffffffffffff ]"),
            Some(AutopwnEvent::KeyFound { sector: 3, key_type: 'A', key: "FFFFFFFFFFFF".into() })
        );
        assert_eq!(
            parse_autopwn_line("[=] --- Enter nested key recovery mode -----------------------------"),
            Some(AutopwnEvent::Phase("nested key recovery".into()))
        );
        assert_eq!(
            parse_autopwn_line("[+] Saved 1024 bytes to binary file `C:\\d\\hf-mf-3AF73501-dump.bin`"),
            Some(AutopwnEvent::Saved("C:\\d\\hf-mf-3AF73501-dump.bin".into()))
        );
        assert_eq!(
            parse_autopwn_line("[+] Saved to json file C:\\d\\hf-mf-3AF73501-dump.json"),
            Some(AutopwnEvent::Saved("C:\\d\\hf-mf-3AF73501-dump.json".into()))
        );
        assert_eq!(
            parse_autopwn_line("[=] Autopwn execution time: 7 seconds"),
            Some(AutopwnEvent::Finished { seconds: Some(7.0) })
        );
        assert!(matches!(parse_autopwn_line("[-] No usable key was found!"), Some(AutopwnEvent::Failure(_))));
        assert_eq!(parse_autopwn_line("[=] random line"), None);
    }

    #[test]
    fn key_rows() {
        assert_eq!(
            parse_key_row("[+]  000 | 003 | FFFFFFFFFFFF | D | A0A1A2A3A4A5 | D "),
            Some((0, Some("FFFFFFFFFFFF".into()), Some("A0A1A2A3A4A5".into())))
        );
        assert_eq!(parse_key_row("[+]  001 | 007 | ------------ | 0 | FFFFFFFFFFFF | D "), Some((1, None, Some("FFFFFFFFFFFF".into()))));
        assert_eq!(parse_key_row("[+] -----+-----+--------------+---+--------------+----"), None);
    }

    #[test]
    fn cgetblk() {
        let s = "[=]   # | data                                            | ascii\n[=] ----+-------------------------------------------------+-----------------\n[=]   0 | 3A F7 35 01 F9 08 04 00 62 63 64 65 66 67 68 69 | :.5.....bcdefghi\n";
        assert_eq!(cgetblk_data(&lines(s)).as_deref(), Some("3AF73501F90804006263646566676869"));
        assert_eq!(cgetblk_data(&lines("[!] Can't select card")), None);
    }
}
