//! MIFARE Classic: análisis de `hf mf info` (EV1, Fudan, FM11RF08S, PRNG,
//! nonce estático, firma), plan de ataque explicado con ETA, MAD v1/v2 y
//! elección de tamaño (`--mini/--1k/--2k/--4k`) por SAK con forzado manual.

use super::{Card, Field, Tone};
use crate::mifare::{self, Dump};
use crate::parse::hf::MfcSize;

/// Resultado de `hf mf info`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub uid: Option<String>,
    pub atqa: Option<String>,
    pub sak: Option<String>,
    /// `Prng....... weak|hard|fail`.
    pub prng: Option<String>,
    pub static_nonce: bool,
    pub static_enc_nonce: bool,
    /// Huella (`--- Fingerprint`): "Fudan FM11RF08S 1234", "NXP MF1ICS5005"…
    pub fingerprint: Vec<String>,
    pub backdoor_key: Option<String>,
    pub magic: Vec<String>,
    pub signature_ok: Option<bool>,
    pub signer: Option<String>,
    pub block0: Option<String>,
    /// Claves de sector 0/1 halladas por el diccionario rápido.
    pub keys: Vec<(String, String)>,
    /// El cliente redirige a otra familia (DESFire, UL, Plus, Fudan…).
    pub redirect: Option<&'static str>,
}

impl Info {
    pub fn is_fm11rf08s(&self) -> bool {
        self.fingerprint.iter().any(|f| f.contains("FM11RF08S"))
    }
    pub fn is_fudan(&self) -> bool {
        self.fingerprint.iter().any(|f| f.contains("Fudan"))
    }
    /// EV1: firma de originalidad NXP legible (sector 17 / bloque 69) y PRNG endurecido.
    pub fn is_ev1(&self) -> bool {
        self.signature_ok.is_some() && self.prng.as_deref() == Some("hard") && !self.is_fudan()
    }
    pub fn hard_prng(&self) -> bool {
        self.prng.as_deref() == Some("hard")
    }
    pub fn size(&self) -> MfcSize {
        size_from_sak(self.sak.as_deref().unwrap_or(""))
    }

    pub fn card(&self) -> Card {
        let mut c = Card { found: self.uid.is_some(), ..Default::default() };
        let size = self.size();
        let model = if self.is_ev1() {
            format!("MIFARE Classic EV1 {}", size.label()) // i18n-ok: nombre de producto
        } else if let Some(f) = self.fingerprint.first() {
            f.clone()
        } else {
            format!("MIFARE Classic {}", size.label()) // i18n-ok: nombre de producto
        };
        c.title = Some(model);
        if let Some(u) = &self.uid {
            c.push(Field::hex("hf-f-uid", u.clone()));
        }
        if let Some(a) = &self.atqa {
            c.push(Field::raw("ATQA", a.clone()).mono());
        }
        if let Some(s) = &self.sak {
            c.push(Field::raw("SAK", format!("{s} → {}", size.label())).mono());
        }
        if let Some(p) = &self.prng {
            let (k, t) = match p.as_str() {
                "weak" => ("hf-prng-weak", Tone::Warn),
                "hard" => ("hf-prng-hard", Tone::Good),
                _ => ("hf-prng-fail", Tone::Muted),
            };
            c.push(Field::key("hf-f-prng", crate::tr!(k)).tone(t));
        }
        if self.static_enc_nonce {
            c.push(Field::key("hf-f-nonce", crate::tr!("hf-nonce-static-enc")).tone(Tone::Bad));
        } else if self.static_nonce {
            c.push(Field::key("hf-f-nonce", crate::tr!("hf-nonce-static")).tone(Tone::Warn));
        }
        match self.signature_ok {
            Some(true) => c.badge("hf-sig-ok", Tone::Good),
            Some(false) => c.badge("hf-sig-bad", Tone::Bad),
            None => {}
        }
        if let Some(s) = &self.signer {
            c.push(Field::key("hf-f-signer", s.clone()));
        }
        if let Some(b) = &self.backdoor_key {
            c.push(Field::key("hf-f-backdoor", b.clone()).tone(Tone::Warn).mono());
        }
        for (k, v) in &self.keys {
            c.push(Field::raw(k.clone(), v.clone()).mono().tone(Tone::Good));
        }
        if let Some(b) = &self.block0 {
            c.push(Field::key("hf-f-block0", b.clone()).mono());
        }
        for m in &self.magic {
            c.badge_raw(m.clone(), Tone::Accent);
        }
        if self.is_ev1() {
            c.badge("hf-ev1", Tone::Good);
            c.notes.push("hf-ev1-note");
        }
        if self.is_fm11rf08s() {
            c.badge_raw("FM11RF08S", Tone::Warn);
            c.notes.push("hf-fm08s-note");
        }
        c
    }
}

pub fn size_from_sak(sak: &str) -> MfcSize {
    match u8::from_str_radix(sak.trim(), 16).unwrap_or(0x08) {
        0x18 | 0x38 | 0x98 | 0xB8 => MfcSize::K4,
        0x09 | 0x89 => MfcSize::Mini,
        0x19 => MfcSize::K2,
        _ => MfcSize::K1,
    }
}

fn after_dots(s: &str) -> &str {
    s.split_once("..").map(|(_, v)| v.trim_start_matches('.').trim()).unwrap_or("")
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    let mut section = "";
    for l in lines {
        let s = crate::ansi::strip_level(l).trim();
        if s.starts_with("---") {
            section = if s.contains("Fingerprint") {
                "fp"
            } else if s.contains("Magic") {
                "magic"
            } else if s.contains("PRNG") {
                "prng"
            } else if s.contains("Keys") {
                "keys"
            } else {
                "iso"
            };
            continue;
        }
        if let Some(v) = s.strip_prefix("UID:") {
            i.uid = Some(v.trim().replace(' ', ""));
        } else if let Some(v) = s.strip_prefix("ATQA:") {
            i.atqa = Some(v.trim().to_string());
        } else if let Some(v) = s.strip_prefix("SAK:") {
            i.sak = v.split_whitespace().next().map(str::to_string);
        } else if s.starts_with("Prng") {
            i.prng = Some(after_dots(s).split_whitespace().next().unwrap_or("").to_string());
        } else if s.starts_with("Static enc nonce") {
            i.static_enc_nonce = after_dots(s).starts_with("yes");
        } else if s.starts_with("Static nonce") {
            i.static_nonce = after_dots(s).starts_with("yes");
        } else if s.starts_with("Backdoor key") {
            i.backdoor_key = Some(after_dots(s).to_string());
        } else if s.starts_with("Block 0..") {
            i.block0 = Some(after_dots(s).split('|').next().unwrap_or("").trim().to_string());
        } else if s.starts_with("Sector ") && s.contains(" key ") {
            if let Some((k, v)) = s.split_once("...") {
                i.keys.push((k.trim().to_string(), v.trim_start_matches('.').trim().to_string()));
            }
        } else if s.starts_with("Signature verification:") {
            i.signature_ok = Some(s.contains("successful"));
        } else if let Some(v) = s.strip_prefix("IC signature public key name:") {
            i.signer = Some(v.trim().to_string());
        } else if s.contains("DESFire detected") {
            i.redirect = Some("hf mfdes");
        } else if s.contains("Ultralight / NTAG detected") {
            i.redirect = Some("hf mfu");
        } else if s.contains("MIFARE Plus detected") {
            i.redirect = Some("hf mfp");
        } else if s.contains("FUDAN FM11RF005 detected") {
            i.redirect = Some("hf fudan");
        } else if s.contains("EMV detected") {
            i.redirect = Some("emv");
        } else if section == "fp" && !s.is_empty() && !s.starts_with("Hint") && s != "<n/a>" && s != "n/a" && !s.starts_with("Please report") {
            i.fingerprint.push(s.to_string());
        } else if section == "magic" && s.starts_with("Magic capabilities") {
            i.magic.push(after_dots(s).to_string());
        }
    }
    i
}

/// Ataque recomendado, con el motivo y una ETA orientativa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Clave i18n del ataque.
    pub attack: &'static str,
    /// Clave i18n del motivo.
    pub why: &'static str,
    /// Orden propuesta (verificada contra el catálogo por quien la lance).
    pub cmd: String,
    /// Segundos estimados (mín, máx).
    pub eta: (u32, u32),
    /// Hace falta una clave conocida antes.
    pub needs_key: bool,
}

/// Elige el camino: diccionario primero, luego darkside/nested (PRNG débil),
/// hardnested (PRNG endurecido con una clave conocida), staticnested (nonce
/// estático) o la clave de fábrica de los FM11RF08S (autopwn la usa).
pub fn plan(info: &Info, known_key: bool, size: MfcSize) -> Plan {
    let f = size.flag();
    let sectors = size.sectors() as u32;
    if !known_key && !(info.is_fm11rf08s() || info.static_enc_nonce) {
        return Plan { attack: "hf-atk-dict", why: "hf-why-dict", cmd: format!("hf mf fchk {f}"), eta: (5, 10 + sectors), needs_key: false };
    }
    // autopwn detecta el nonce cifrado estático y pasa solo a `hf mf sen`
    // (clave de puerta trasera del fabricante en los FM11RF08S).
    if info.is_fm11rf08s() || info.static_enc_nonce || info.backdoor_key.is_some() {
        return Plan { attack: "hf-atk-backdoor", why: "hf-why-backdoor", cmd: format!("hf mf autopwn {f}"), eta: (30, 60 * sectors / 4 + 60), needs_key: false };
    }
    if info.static_nonce {
        return Plan { attack: "hf-atk-staticnested", why: "hf-why-static", cmd: format!("hf mf autopwn {f}"), eta: (20, 20 * sectors), needs_key: true };
    }
    if info.hard_prng() {
        return Plan { attack: "hf-atk-hardnested", why: "hf-why-hard", cmd: format!("hf mf autopwn {f}"), eta: (60 * sectors / 4, 300 * sectors), needs_key: true };
    }
    Plan { attack: "hf-atk-nested", why: "hf-why-weak", cmd: format!("hf mf autopwn {f}"), eta: (10, 8 * sectors + 30), needs_key: false }
}

/// ETA restante de autopwn a partir del progreso (claves halladas) y el tiempo.
pub fn eta_left(found: usize, total: usize, elapsed: f32) -> Option<u32> {
    if found == 0 || found >= total || elapsed < 1.0 {
        return None;
    }
    Some(((total - found) as f32 * elapsed / found as f32).round() as u32)
}

/// Fase de autopwn → clave i18n del ataque en curso.
pub fn phase_attack(phase: &str) -> Option<&'static str> {
    let p = phase.to_lowercase();
    Some(if p.contains("hardnested") {
        "hf-atk-hardnested"
    } else if p.contains("static") {
        "hf-atk-staticnested"
    } else if p.contains("nested") {
        "hf-atk-nested"
    } else if p.contains("darkside") {
        "hf-atk-darkside"
    } else if p.contains("dictionary") || p.contains("chk") || p.contains("key check") {
        "hf-atk-dict"
    } else if p.contains("backdoor") || p.contains("sen ") {
        "hf-atk-backdoor"
    } else {
        return None;
    })
}

/// Entrada de un directorio MAD: (sector, código de aplicación).
pub type MadEntry = (usize, u16);

/// (versión, entradas MAD1, CRC1 correcto, MAD2 con su CRC).
pub type Mad = (u8, Vec<MadEntry>, bool, Option<(Vec<MadEntry>, bool)>);

/// MAD v1 (sector 0, bloques 1–2) y v2 (sector 16, bloques 64–66) del volcado.
/// Devuelve (versión, entradas, CRC correcto) o `None` si el GPB no marca MAD.
pub fn mad(d: &Dump) -> Option<Mad> {
    let gpb = d.blocks.get(3)?[9];
    if gpb & 0x80 == 0 {
        return None;
    }
    let ver = gpb & 0x03;
    let mut raw1 = Vec::new();
    raw1.extend_from_slice(&d.blocks[1]);
    raw1.extend_from_slice(&d.blocks[2]);
    // raw1[0] = CRC, raw1[1] = info; luego 15 AIDs de 2 bytes (LE) para los sectores 1–15.
    let e1: Vec<MadEntry> = (1..16).map(|s| (s, u16::from_le_bytes([raw1[s * 2], raw1[s * 2 + 1]]))).collect();
    let crc1 = mad_crc(&raw1[1..]) == raw1[0];
    let v2 = if ver == 2 && d.blocks.len() > 66 {
        let mut raw2 = Vec::new();
        for b in &d.blocks[64..67] {
            raw2.extend_from_slice(b);
        }
        // raw2[0] = CRC, raw2[1] = info; 23 AIDs para los sectores 17–39.
        let e2: Vec<MadEntry> = (0..23).map(|i| (17 + i, u16::from_le_bytes([raw2[2 + i * 2], raw2[3 + i * 2]]))).filter(|(s, _)| *s < d.sectors()).collect();
        Some((e2, mad_crc(&raw2[1..]) == raw2[0]))
    } else {
        None
    };
    Some((ver, e1, crc1, v2))
}

/// CRC-8 del MAD (polinomio 0x1D, valor inicial 0xC7; NXP AN10787).
pub fn mad_crc(data: &[u8]) -> u8 {
    let mut crc: u8 = 0xC7;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x1D } else { crc << 1 };
        }
    }
    crc
}

/// Nombre de las aplicaciones MAD más comunes (AN10787 §3.10). Para el resto,
/// `hf mf mad` muestra el nombre que trae el cliente en `mad.json`.
pub fn mad_name(aid: u16) -> Option<&'static str> {
    Some(match aid {
        0x0000 => "free",
        0x0001 => "defect",
        0x0002 => "reserved",
        0x0003 => "additional directory",
        0x0004 => "cardholder info",
        0x0005 => "not applicable",
        0xE103 => "NDEF",
        _ => return None,
    })
}

/// Entradas MAD agrupadas en tramos de sectores consecutivos con la misma
/// aplicación: (primer sector, último sector, AID). Así "1–7 NDEF" y "8–15
/// libres" ocupan dos filas en lugar de quince.
pub fn mad_ranges(entries: &[MadEntry]) -> Vec<(usize, usize, u16)> {
    let mut out: Vec<(usize, usize, u16)> = Vec::new();
    for &(s, aid) in entries {
        match out.last_mut() {
            Some(last) if last.2 == aid && last.1 + 1 == s => last.1 = s,
            _ => out.push((s, s, aid)),
        }
    }
    out
}

/// Orden para que el cliente decodifique el MAD de un volcado guardado.
/// `--force` evita que se niegue si la clave del sector 0 no es la pública.
pub fn mad_cmd(path: &str) -> String {
    format!("hf mf mad -f {} --force", crate::session::quote_path(path))
}

/// Líneas útiles de la salida de `hf mf mad`: sin el eco ni separadores vacíos.
pub fn mad_output(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| crate::ansi::strip_level(l).trim_end().to_string())
        .filter(|l| !l.trim().is_empty() && !l.contains("pm3 -->") && !l.trim_start().starts_with("---"))
        .collect()
}

/// Lectura de un bloque cuyo sector y posición son de la disposición real.
pub fn block_label(b: usize) -> String {
    let s = mifare::sector_of(b);
    format!("{b:03} · S{s:02}.{}", b - mifare::first_block(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Formato de `hf mf info` (cmdhfmf.c da509461b) de una EV1 1K.
    const INFO_EV1: &[&str] = &[
        "[=] --- ISO14443-a Information -----------------------------",
        "[+]  UID: 5A 3B 21 09 ",
        "[+] ATQA: 00 04",
        "[+]  SAK: 08 [2]",
        "[=] --- Keys Information",
        "[+] Sector 0 key A... FFFFFFFFFFFF",
        "[+] Block 0.......... 5A3B21094F080400 | 62636465666768",
        "[=]              TAG IC Signature: 1D7A5D0A4B3E2F10A1B2C3D4E5F60718",
        "[=]                              : 293A4B5C6D7E8F90A1B2C3D4E5F60718",
        "[+]        Signature verification: successful",
        "[=]  IC signature public key name: NXP Mifare Classic MFC1C14_x",
        "[=] --- Fingerprint",
        "[+] NXP MF1ICS5005",
        "[=] --- Magic Tag Information",
        "[=] <n/a>",
        "[=] --- PRNG Information",
        "[+] Prng....... hard",
    ];

    #[test]
    fn info_ev1() {
        let i = parse_info(&l(INFO_EV1));
        assert_eq!(i.uid.as_deref(), Some("5A3B2109"));
        assert_eq!(i.sak.as_deref(), Some("08"));
        assert_eq!(i.prng.as_deref(), Some("hard"));
        assert_eq!(i.signature_ok, Some(true));
        assert_eq!(i.fingerprint, vec!["NXP MF1ICS5005"]);
        assert!(i.magic.is_empty());
        assert!(i.is_ev1());
        assert_eq!(i.keys.len(), 1);
        let p = plan(&i, true, i.size());
        assert_eq!(p.attack, "hf-atk-hardnested");
        assert!(p.needs_key);
        assert_eq!(plan(&i, false, MfcSize::K1).attack, "hf-atk-dict");
    }

    #[test]
    fn info_fm11rf08s() {
        let i = parse_info(&l(&[
            "[+]  UID: 11 22 33 44 ",
            "[+]  SAK: 08 [2]",
            "[+] Backdoor key..... A396EFA4E24F",
            "[=] --- Fingerprint",
            "[+] Fudan FM11RF08S 0390",
            "[=] --- Magic Tag Information",
            "[+] Magic capabilities... Gen 1a",
            "[=] --- PRNG Information",
            "[+] Static enc nonce... yes",
            "[?] Hint: Try `hf mf sen`",
        ]));
        assert!(i.is_fm11rf08s() && i.is_fudan() && !i.is_ev1());
        assert!(i.static_enc_nonce);
        assert_eq!(i.backdoor_key.as_deref(), Some("A396EFA4E24F"));
        assert_eq!(i.magic, vec!["Gen 1a"]);
        assert_eq!(plan(&i, true, MfcSize::K1).attack, "hf-atk-backdoor");
        let r = parse_info(&l(&["[=] MIFARE DESFire detected"]));
        assert_eq!(r.redirect, Some("hf mfdes"));
    }

    #[test]
    fn sizes_and_boundaries() {
        assert_eq!(size_from_sak("18"), MfcSize::K4);
        assert_eq!(size_from_sak("09"), MfcSize::Mini);
        assert_eq!(size_from_sak("19"), MfcSize::K2);
        assert_eq!(size_from_sak("08"), MfcSize::K1);
        // 4K: frontera 127/128 y 31/32, último trailer 255.
        assert_eq!(mifare::sector_of(127), 31);
        assert_eq!(mifare::sector_of(128), 32);
        assert!(mifare::is_trailer(127) && !mifare::is_trailer(128));
        assert_eq!(mifare::trailer_of(31), 127);
        assert_eq!(mifare::first_block(32), 128);
        assert_eq!(mifare::trailer_of(32), 143);
        assert_eq!(mifare::trailer_of(39), 255);
        assert!(mifare::is_trailer(255));
        assert_eq!(mifare::access_group(142), 2);
        assert_eq!(block_label(143), "143 · S32.15");
        // Round trip de todos los tamaños en todos los formatos del cliente.
        for size in [MfcSize::Mini, MfcSize::K1, MfcSize::K2, MfcSize::K4] {
            let mut d = Dump::new(size);
            d.blocks[0][..4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
            let last = size.blocks() - 2;
            d.blocks[last] = [0x42; 16];
            assert_eq!(d.to_bin().len(), size.blocks() * 16);
            assert_eq!(Dump::from_bin(&d.to_bin()).unwrap(), d);
            assert_eq!(Dump::from_eml(&d.to_eml()).unwrap().blocks, d.blocks);
            assert_eq!(d.to_eml().lines().count(), size.blocks());
            assert_eq!(Dump::from_json(&d.to_json()).unwrap().blocks, d.blocks);
            let f = crate::export::from_flipper(&crate::export::to_flipper(&d)).unwrap();
            assert_eq!((f.size, f.blocks.clone()), (size, d.blocks.clone()));
            let m = crate::export::from_mct(&crate::export::to_mct(&d)).unwrap();
            assert_eq!(m.blocks, d.blocks);
            assert_eq!(crate::export::to_mct(&d).matches("+Sector").count(), size.sectors());
        }
    }

    #[test]
    fn mad_v1_v2() {
        let mut d = Dump::new(MfcSize::K4);
        d.blocks[3][9] = 0xC2; // GPB: MAD v2, DA
        // MAD1: sector 1 = NDEF (E103), sectores 2–15 libres.
        let mut m1 = [0u8; 32];
        m1[1] = 0x01;
        m1[2] = 0x03;
        m1[3] = 0xE1;
        m1[0] = mad_crc(&m1[1..]);
        d.blocks[1].copy_from_slice(&m1[..16]);
        d.blocks[2].copy_from_slice(&m1[16..]);
        let mut m2 = [0u8; 48];
        m2[2] = 0x03;
        m2[3] = 0xE1; // sector 17
        m2[0] = mad_crc(&m2[1..]);
        for (i, b) in (64..67).enumerate() {
            d.blocks[b].copy_from_slice(&m2[i * 16..i * 16 + 16]);
        }
        let (v, e1, ok1, v2) = mad(&d).unwrap();
        assert_eq!(v, 2);
        assert!(ok1);
        assert_eq!(e1[0], (1, 0xE103));
        assert_eq!(mad_name(e1[0].1), Some("NDEF"));
        let (e2, ok2) = v2.unwrap();
        assert!(ok2);
        assert_eq!(e2[0], (17, 0xE103));
        assert_eq!(e2.len(), 23);
        // Mini no tiene MAD v2.
        let mut mini = Dump::new(MfcSize::Mini);
        mini.blocks[3][9] = 0xC1;
        assert!(mad(&mini).unwrap().3.is_none());
        assert!(mad(&Dump::new(MfcSize::K1)).is_none());
    }

    /// MAD real de una 1K formateada en fábrica como NDEF: el CRC 0x14 valida
    /// y el AID se lee como el cliente (`hf mf mad` muestra E103).
    #[test]
    fn mad_factory_ndef() {
        let mut d = Dump::new(MfcSize::K1);
        d.blocks[3][9] = 0xC1;
        let _ = d.set_block_hex(1, "140103E103E103E103E103E103E103E1");
        let _ = d.set_block_hex(2, "03E103E103E103E103E103E103E103E1");
        let (v, e1, ok, _) = mad(&d).unwrap();
        assert_eq!(v, 1);
        assert!(ok, "CRC de un MAD NDEF real");
        assert!(e1.iter().all(|e| e.1 == 0xE103));
        assert_eq!(mad_ranges(&e1), vec![(1, 15, 0xE103)]);
        // El volcado de demostración también tiene un MAD válido.
        let m = crate::mock::mock_dump();
        let (_, e1, ok, _) = mad(&m).unwrap();
        assert!(ok);
        assert_eq!(mad_ranges(&e1), vec![(1, 7, 0xE103), (8, 15, 0)]);
    }

    #[test]
    fn mad_client_command() {
        assert_eq!(mad_cmd("dump.bin"), "hf mf mad -f \"dump.bin\" --force");
        assert!(mad_cmd("C:/a b/x.bin").contains("\"C:/a b/x.bin\""));
        let out = mad_output(&["[=] ---- MAD v1 ----".into(), "[=]  01 [E103] NFC Forum".into(), String::new()]);
        assert_eq!(out, vec![" 01 [E103] NFC Forum"]);
    }

    #[test]
    fn autopwn_eta() {
        assert_eq!(eta_left(20, 80, 60.0), Some(180));
        assert_eq!(eta_left(0, 80, 60.0), None);
        assert_eq!(phase_attack("running hardnested attack"), Some("hf-atk-hardnested"));
        assert_eq!(phase_attack("loaded 5 keys from dictionary"), Some("hf-atk-dict"));
    }
}
