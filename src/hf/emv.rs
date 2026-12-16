//! EMV sin contacto (`emv`): inspección de solo lectura de tarjetas propias.
//!
//! Flujo PPSE → SELECT → GPO → READ RECORD con `emv pse|select|gpo|readrec -a`
//! (registro de APDU), análisis BER-TLV propio y decodificadores de EMV Book 3
//! (anexo A y C): AIP, AFL, lista CVM, control de uso, país (ISO 3166),
//! moneda (ISO 4217), caducidad y método de autenticación offline.
//!
//! Privacidad (§2.4): PAN, pistas (57/9F6B/56) y titular (5F20) se
//! enmascaran siempre al mostrarse salvo el conmutador de sesión; nunca se
//! guardan salvo petición expresa; no hay CSV ni lotes.

use super::apdu::{self, Tlv};

/// Subórdenes que generan transacciones o hacen relay/roleplay: no aparecen en
/// el panel EMV (siguen en el explorador, con aviso).
pub const HIDDEN: [&str; 6] = ["emv exec", "emv genac", "emv intauth", "emv challenge", "emv smart2nfc", "emv scan"];

pub fn hidden_from_panel(name: &str) -> bool {
    HIDDEN.contains(&name)
}

pub const SENSITIVE: [u32; 5] = [0x5A, 0x57, 0x9F6B, 0x56, 0x5F20];

/// Nombre de la etiqueta (EMV Book 3 anexo A; nombres en inglés de la norma).
pub fn tag_name(tag: u32) -> &'static str {
    match tag {
        0x42 => "Issuer Identification Number (IIN)",
        0x4F => "Application Identifier (AID)",
        0x50 => "Application Label",
        0x56 => "Track 1 Data",
        0x57 => "Track 2 Equivalent Data",
        0x5A => "Application PAN",
        0x5F20 => "Cardholder Name",
        0x5F24 => "Application Expiration Date",
        0x5F25 => "Application Effective Date",
        0x5F28 => "Issuer Country Code",
        0x5F2A => "Transaction Currency Code",
        0x5F2D => "Language Preference",
        0x5F30 => "Service Code",
        0x5F34 => "PAN Sequence Number",
        0x5F55 => "Issuer Country Code (alpha2)",
        0x5F56 => "Issuer Country Code (alpha3)",
        0x61 => "Application Template",
        0x6F => "File Control Information (FCI) Template",
        0x70 => "READ RECORD Response Template",
        0x77 => "Response Message Template Format 2",
        0x80 => "Response Message Template Format 1",
        0x82 => "Application Interchange Profile (AIP)",
        0x84 => "Dedicated File (DF) Name",
        0x87 => "Application Priority Indicator",
        0x88 => "Short File Identifier (SFI)",
        0x8C => "CDOL1",
        0x8D => "CDOL2",
        0x8E => "Cardholder Verification Method (CVM) List",
        0x8F => "Certification Authority Public Key Index",
        0x90 => "Issuer Public Key Certificate",
        0x92 => "Issuer Public Key Remainder",
        0x93 => "Signed Static Application Data",
        0x94 => "Application File Locator (AFL)",
        0x9F07 => "Application Usage Control",
        0x9F08 => "Application Version Number",
        0x9F0D => "Issuer Action Code - Default",
        0x9F0E => "Issuer Action Code - Denial",
        0x9F0F => "Issuer Action Code - Online",
        0x9F10 => "Issuer Application Data",
        0x9F11 => "Issuer Code Table Index",
        0x9F12 => "Application Preferred Name",
        0x9F1F => "Track 1 Discretionary Data",
        0x9F26 => "Application Cryptogram",
        0x9F27 => "Cryptogram Information Data",
        0x9F32 => "Issuer Public Key Exponent",
        0x9F36 => "Application Transaction Counter (ATC)",
        0x9F38 => "Processing Options Data Object List (PDOL)",
        0x9F42 => "Application Currency Code",
        0x9F44 => "Application Currency Exponent",
        0x9F46 => "ICC Public Key Certificate",
        0x9F47 => "ICC Public Key Exponent",
        0x9F48 => "ICC Public Key Remainder",
        0x9F49 => "Dynamic Data Authentication Data Object List (DDOL)",
        0x9F4A => "Static Data Authentication Tag List",
        0x9F4B => "Signed Dynamic Application Data",
        0x9F4D => "Log Entry",
        0x9F4F => "Log Format",
        0x9F69 => "Card Authentication Related Data",
        0x9F6B => "Track 2 Data (Mastercard)",
        0x9F6C => "Card Transaction Qualifiers (CTQ)",
        0x9F6E => "Form Factor Indicator / Third Party Data",
        0x9F7C => "Customer Exclusive Data",
        0xA5 => "FCI Proprietary Template",
        0xBF0C => "FCI Issuer Discretionary Data",
        _ => "",
    }
}

/// Esquema por RID (5 primeros bytes del AID). Fuente: registros RID de ISO/IEC 7816-5.
pub fn scheme(aid: &[u8]) -> Option<&'static str> {
    let rid = aid.get(..5)?;
    Some(match rid {
        [0xA0, 0, 0, 0, 0x03] => "Visa",
        [0xA0, 0, 0, 0, 0x04] => "Mastercard",
        [0xA0, 0, 0, 0, 0x25] => "American Express",
        [0xA0, 0, 0, 0x01, 0x52] => "Discover",
        [0xA0, 0, 0, 0, 0x65] => "JCB",
        [0xA0, 0, 0, 0x03, 0x33] => "UnionPay",
        [0xA0, 0, 0, 0x03, 0x59] => "girocard",
        [0xA0, 0, 0, 0, 0x42] => "CB",
        [0xA0, 0, 0, 0x02, 0x77] => "Interac",
        [0xA0, 0, 0, 0x01, 0x21] => "Dankort",
        [0xA0, 0, 0, 0x05, 0x24] => "RuPay",
        [0xA0, 0, 0, 0x06, 0x58] => "MIR",
        _ => return None,
    })
}

/// Núcleo sin contacto (EMV Book C-x) según el esquema.
pub fn kernel(aid: &[u8]) -> Option<&'static str> {
    Some(match scheme(aid)? {
        "Mastercard" => "C-2 (Mastercard)",
        "Visa" => "C-3 (Visa)",
        "American Express" => "C-4 (Amex)",
        "JCB" => "C-5 (JCB)",
        "Discover" => "C-6 (Discover)",
        "UnionPay" => "C-7 (UnionPay)",
        _ => return None,
    })
}

/// AIP (EMV Book 3 tabla C-1): claves i18n de los bits activos.
pub fn aip(b: &[u8]) -> Vec<&'static str> {
    let mut v = Vec::new();
    let Some(&b1) = b.first() else { return v };
    for (bit, k) in [(0x40, "hf-emv-aip-sda"), (0x20, "hf-emv-aip-dda"), (0x10, "hf-emv-aip-cvm"), (0x08, "hf-emv-aip-risk"), (0x04, "hf-emv-aip-auth"), (0x01, "hf-emv-aip-cda")] {
        if b1 & bit != 0 {
            v.push(k);
        }
    }
    if b.get(1).is_some_and(|x| x & 0x80 != 0) {
        v.push("hf-emv-aip-msd");
    }
    v
}

/// Métodos de autenticación offline del AIP.
pub fn offline_auth(b: &[u8]) -> Vec<&'static str> {
    let b1 = b.first().copied().unwrap_or(0);
    let mut v = Vec::new();
    if b1 & 0x40 != 0 {
        v.push("SDA");
    }
    if b1 & 0x20 != 0 {
        v.push("DDA");
    }
    if b1 & 0x01 != 0 {
        v.push("CDA");
    }
    v
}

/// Entrada del AFL: SFI, primer y último registro, registros para ODA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AflEntry {
    pub sfi: u8,
    pub first: u8,
    pub last: u8,
    pub oda: u8,
}

pub fn afl(b: &[u8]) -> Vec<AflEntry> {
    b.chunks(4).filter(|c| c.len() == 4).map(|c| AflEntry { sfi: c[0] >> 3, first: c[1], last: c[2], oda: c[3] }).collect()
}

/// Lecturas READ RECORD que pide el AFL (argumento de `emv readrec`: SFI + registro).
pub fn afl_reads(b: &[u8]) -> Vec<String> {
    let mut v = Vec::new();
    for e in afl(b) {
        for r in e.first..=e.last.max(e.first) {
            v.push(format!("{:02X}{:02X}", e.sfi, r));
        }
    }
    v
}

/// Regla CVM (EMV Book 3 anexo C3): (método, condición, si falla sigue).
pub fn cvm_list(b: &[u8]) -> (u32, u32, Vec<(String, String, bool)>) {
    if b.len() < 8 {
        return (0, 0, Vec::new());
    }
    let x = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let y = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    let rules = b[8..]
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| {
            let m = match c[0] & 0x3F {
                0x00 => "hf-cvm-fail",
                0x01 => "hf-cvm-offline-plain",
                0x02 => "hf-cvm-online-pin",
                0x03 => "hf-cvm-plain-sig",
                0x04 => "hf-cvm-offline-enc",
                0x05 => "hf-cvm-enc-sig",
                0x1E => "hf-cvm-signature",
                0x1F => "hf-cvm-none",
                _ => "hf-cvm-other",
            };
            let cond = match c[1] {
                0x00 => "hf-cvc-always",
                0x01 => "hf-cvc-unattended-cash",
                0x02 => "hf-cvc-not-cash",
                0x03 => "hf-cvc-supported",
                0x04 => "hf-cvc-manual-cash",
                0x05 => "hf-cvc-cashback",
                0x06 => "hf-cvc-app-currency-under-x",
                0x07 => "hf-cvc-app-currency-over-x",
                0x08 => "hf-cvc-app-currency-under-y",
                0x09 => "hf-cvc-app-currency-over-y",
                _ => "hf-cvc-other",
            };
            (crate::tr!(m), crate::tr!(cond), c[0] & 0x40 != 0)
        })
        .collect();
    (x, y, rules)
}

/// Control de uso (9F07, EMV Book 3 tabla C-4), claves i18n.
pub fn usage_control(b: &[u8]) -> Vec<&'static str> {
    let mut v = Vec::new();
    if let Some(&b1) = b.first() {
        for (bit, k) in [
            (0x80, "hf-auc-dom-cash"),
            (0x40, "hf-auc-int-cash"),
            (0x20, "hf-auc-dom-goods"),
            (0x10, "hf-auc-int-goods"),
            (0x08, "hf-auc-dom-serv"),
            (0x04, "hf-auc-int-serv"),
            (0x02, "hf-auc-atm"),
            (0x01, "hf-auc-non-atm"),
        ] {
            if b1 & bit != 0 {
                v.push(k);
            }
        }
    }
    if let Some(&b2) = b.get(1) {
        for (bit, k) in [(0x80, "hf-auc-dom-cashback"), (0x40, "hf-auc-int-cashback")] {
            if b2 & bit != 0 {
                v.push(k);
            }
        }
    }
    v
}

/// ISO 3166-1 numérico → alfa-2 (selección de países frecuentes).
pub fn country(n: u16) -> Option<&'static str> {
    Some(match n {
        36 => "AU",
        40 => "AT",
        56 => "BE",
        76 => "BR",
        124 => "CA",
        152 => "CL",
        156 => "CN",
        170 => "CO",
        203 => "CZ",
        208 => "DK",
        246 => "FI",
        250 => "FR",
        276 => "DE",
        300 => "GR",
        344 => "HK",
        348 => "HU",
        356 => "IN",
        372 => "IE",
        376 => "IL",
        380 => "IT",
        392 => "JP",
        410 => "KR",
        442 => "LU",
        484 => "MX",
        504 => "MA",
        528 => "NL",
        554 => "NZ",
        578 => "NO",
        604 => "PE",
        616 => "PL",
        620 => "PT",
        642 => "RO",
        643 => "RU",
        682 => "SA",
        702 => "SG",
        710 => "ZA",
        724 => "ES",
        752 => "SE",
        756 => "CH",
        764 => "TH",
        784 => "AE",
        792 => "TR",
        804 => "UA",
        826 => "GB",
        840 => "US",
        858 => "UY",
        32 => "AR",
        _ => return None,
    })
}

/// ISO 4217 numérico → código (selección).
pub fn currency(n: u16) -> Option<&'static str> {
    Some(match n {
        36 => "AUD",
        124 => "CAD",
        156 => "CNY",
        203 => "CZK",
        208 => "DKK",
        344 => "HKD",
        348 => "HUF",
        356 => "INR",
        376 => "ILS",
        392 => "JPY",
        410 => "KRW",
        484 => "MXN",
        554 => "NZD",
        578 => "NOK",
        643 => "RUB",
        682 => "SAR",
        702 => "SGD",
        710 => "ZAR",
        752 => "SEK",
        756 => "CHF",
        784 => "AED",
        826 => "GBP",
        840 => "USD",
        949 => "TRY",
        978 => "EUR",
        985 => "PLN",
        986 => "BRL",
        _ => return None,
    })
}

/// Código numérico BCD de 2 bytes (país/moneda).
pub fn bcd_u16(b: &[u8]) -> Option<u16> {
    let s = super::hex(b);
    s.parse().ok()
}

/// Caducidad YYMMDD → "MM/YY".
pub fn expiry(b: &[u8]) -> Option<String> {
    let s = super::hex(b);
    (s.len() >= 4).then(|| format!("{}/{}", &s[2..4], &s[0..2]))
}

/// PAN desde 5A (BCD con relleno F) o desde la pista 2 (hasta el separador D).
pub fn pan(tlvs: &[Tlv]) -> Option<String> {
    if let Some(t) = Tlv::find(tlvs, 0x5A) {
        return Some(super::hex(&t.value).trim_end_matches('F').to_string());
    }
    for tag in [0x57, 0x9F6B] {
        if let Some(t) = Tlv::find(tlvs, tag) {
            let h = super::hex(&t.value);
            return h.split('D').next().map(str::to_string);
        }
    }
    None
}

/// Lectura completa acumulada de los pasos del flujo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    /// (AID, etiqueta, prioridad) de PPSE.
    pub aids: Vec<(Vec<u8>, String, Option<u8>)>,
    pub selected: Option<Vec<u8>>,
    pub tlvs: Vec<Tlv>,
    /// Pasos hechos: (orden, SW).
    pub steps: Vec<(String, Option<(u8, u8)>)>,
}

impl Read {
    /// Añade las respuestas APDU de una salida del cliente.
    pub fn absorb(&mut self, step: &str, lines: &[String]) {
        let resps = apdu::responses(lines);
        let mut sw = None;
        for r in &resps {
            let Some((data, s1, s2)) = apdu::split_response(r) else { continue };
            sw = Some((s1, s2));
            if let Ok(t) = apdu::parse_ber_tlv(data) {
                if step == "pse" {
                    self.aids = ppse_aids(&t);
                }
                // GPO formato 1 (80: AIP + AFL) se expande a 82 y 94.
                if let Some(f1) = t.iter().find(|x| x.tag == 0x80 && x.value.len() >= 2) {
                    let v = f1.value.clone();
                    self.tlvs.push(Tlv { tag: 0x82, value: v[..2].to_vec(), children: vec![] });
                    self.tlvs.push(Tlv { tag: 0x94, value: v[2..].to_vec(), children: vec![] });
                }
                self.tlvs.extend(t);
            }
        }
        self.steps.push((step.to_string(), sw));
    }

    pub fn get(&self, tag: u32) -> Option<&Tlv> {
        Tlv::find(&self.tlvs, tag)
    }

    pub fn summary(&self, reveal: bool) -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        let aid = self.selected.clone().or_else(|| self.get(0x4F).map(|t| t.value.clone())).or_else(|| self.get(0x84).map(|t| t.value.clone()));
        if let Some(a) = &aid {
            if let Some(s) = scheme(a) {
                v.push(("hf-emv-scheme", s.to_string()));
            }
            v.push(("hf-emv-aid", super::hex(a)));
            if let Some(k) = kernel(a) {
                v.push(("hf-emv-kernel", k.to_string()));
            }
        }
        if let Some(l) = self.get(0x50) {
            v.push(("hf-emv-label", String::from_utf8_lossy(&l.value).trim().to_string()));
        }
        if let Some(l) = self.get(0x9F12) {
            v.push(("hf-emv-pref-name", String::from_utf8_lossy(&l.value).trim().to_string()));
        }
        if let Some(p) = pan(&self.tlvs) {
            v.push(("hf-emv-pan", if reveal { group4(&p) } else { super::mask::mask_pan(&p) }));
        }
        if let Some(e) = self.get(0x5F24).and_then(|t| expiry(&t.value)) {
            v.push(("hf-emv-expiry", e));
        }
        if let Some(c) = self.get(0x5F28).and_then(|t| bcd_u16(&t.value)) {
            v.push(("hf-emv-country", format!("{} ({c:03})", country(c).unwrap_or("?"))));
        }
        if let Some(c) = self.get(0x9F42).and_then(|t| bcd_u16(&t.value)) {
            v.push(("hf-emv-currency", format!("{} ({c:03})", currency(c).unwrap_or("?"))));
        }
        if let Some(a) = self.get(0x82) {
            let m = offline_auth(&a.value);
            v.push(("hf-emv-oda", if m.is_empty() { "—".into() } else { m.join(" / ") }));
        }
        if let Some(n) = self.get(0x5F20) {
            v.push(("hf-emv-holder", if reveal { String::from_utf8_lossy(&n.value).trim().to_string() } else { "••••••••".into() }));
        }
        if let Some(l) = self.get(0x9F4D)
            && l.value.len() >= 2
        {
            v.push(("hf-emv-log", crate::tr!("hf-emv-log-desc", sfi = l.value[0] as u32, n = l.value[1] as u32)));
        }
        v
    }

    /// Resumen enmascarado para la biblioteca (lo único que se guarda por defecto).
    pub fn masked_json(&self) -> String {
        let mut m = serde_json::Map::new();
        m.insert("FileType".into(), "pm3-studio emv summary".into());
        for (k, val) in self.summary(false) {
            m.insert(k.trim_start_matches("hf-emv-").into(), serde_json::Value::String(val));
        }
        // Etiquetas no sensibles (sin PAN, pistas, titular, certificados ni criptogramas).
        let mut tags = serde_json::Map::new();
        for (_, t) in Tlv::walk(&self.tlvs) {
            if !t.constructed() && !SENSITIVE.contains(&t.tag) && !matches!(t.tag, 0x9F26 | 0x9F10 | 0x9F36 | 0x90 | 0x92 | 0x93 | 0x9F46 | 0x9F48 | 0x9F4B | 0x9F1F | 0x9F7C) {
                tags.insert(t.tag_hex(), super::hex(&t.value).into());
            }
        }
        m.insert("tags".into(), serde_json::Value::Object(tags));
        serde_json::to_string_pretty(&serde_json::Value::Object(m)).unwrap_or_default()
    }

    /// Datos completos (solo tras el diálogo de riesgo; excluido de lotes).
    pub fn full_json(&self) -> String {
        let mut tags = serde_json::Map::new();
        for (_, t) in Tlv::walk(&self.tlvs) {
            if !t.constructed() {
                tags.insert(t.tag_hex(), super::hex(&t.value).into());
            }
        }
        let mut m = serde_json::Map::new();
        m.insert("FileType".into(), "pm3-studio emv full".into());
        m.insert("tags".into(), serde_json::Value::Object(tags));
        serde_json::to_string_pretty(&serde_json::Value::Object(m)).unwrap_or_default()
    }
}

fn group4(p: &str) -> String {
    p.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_string()).collect::<Vec<_>>().join(" ")
}

/// AIDs de la respuesta PPSE (61 → 4F/50/87).
pub fn ppse_aids(t: &[Tlv]) -> Vec<(Vec<u8>, String, Option<u8>)> {
    let mut v = Vec::new();
    for (_, n) in Tlv::walk(t) {
        if n.tag == 0x61 {
            let aid = n.children.iter().find(|c| c.tag == 0x4F).map(|c| c.value.clone());
            let label = n.children.iter().find(|c| c.tag == 0x50).map(|c| String::from_utf8_lossy(&c.value).to_string()).unwrap_or_default();
            let prio = n.children.iter().find(|c| c.tag == 0x87).and_then(|c| c.value.first().copied());
            if let Some(a) = aid {
                v.push((a, label, prio));
            }
        }
    }
    v.sort_by_key(|x| x.2.unwrap_or(0xFF) & 0x0F);
    v
}

/// Valor legible de una etiqueta para el árbol (enmascarado si procede).
pub fn display_value(t: &Tlv, reveal: bool) -> String {
    if SENSITIVE.contains(&t.tag) && !reveal {
        return match t.tag {
            0x5A | 0x57 | 0x9F6B => pan(std::slice::from_ref(t)).map(|p| super::mask::mask_pan(&p)).unwrap_or_else(|| "••••".into()),
            _ => "••••••••".into(),
        };
    }
    match t.tag {
        0x50 | 0x9F12 | 0x5F2D | 0x5F20 | 0x56 => format!("\"{}\"", String::from_utf8_lossy(&t.value).trim()),
        0x5F24 | 0x5F25 => expiry(&t.value).unwrap_or_default(),
        0x5F28 => bcd_u16(&t.value).map(|c| format!("{c:03} {}", country(c).unwrap_or(""))).unwrap_or_default(),
        0x9F42 | 0x5F2A => bcd_u16(&t.value).map(|c| format!("{c:03} {}", currency(c).unwrap_or(""))).unwrap_or_default(),
        _ => super::hex_spaced(&t.value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Respuestas sintéticas con la estructura de EMV Book 1/3 y el PAN de
    // prueba público 4111 1111 1111 1111 (nunca datos reales).
    fn sample() -> Vec<String> {
        [
            "[+] >>>> 00 A4 04 00 0E 32 50 41 59 2E 53 59 53 2E 44 44 46 30 31 00",
            "[+] <<<< 6F 29 84 0E 32 50 41 59 2E 53 59 53 2E 44 44 46 30 31 A5 17 BF 0C 14 61 12 4F 07 A0 00 00 00 03 10 10 50 04 56 49 53 41 87 01 01 90 00",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    #[test]
    fn full_flow() {
        let mut r = Read::default();
        r.absorb("pse", &sample());
        assert_eq!(r.aids.len(), 1);
        assert_eq!(super::super::hex(&r.aids[0].0), "A0000000031010");
        assert_eq!(r.aids[0].1, "VISA");
        assert_eq!(r.aids[0].2, Some(1));
        r.selected = Some(r.aids[0].0.clone());
        // GPO formato 2: AIP 1980 (SDA+DDA+CVM+risk), AFL SFI1 rec 1-2.
        let gpo = vec!["[+] <<<< 77 0A 82 02 39 80 94 04 08 01 02 00 90 00".to_string()];
        r.absorb("gpo", &gpo);
        let afl_v = r.get(0x94).unwrap().value.clone();
        assert_eq!(afl_reads(&afl_v), vec!["0101", "0102"]);
        let rec =
            vec!["[+] <<<< 70 30 57 11 41 11 11 11 11 11 11 11 D2 51 22 01 12 34 56 78 9F 5F 20 0A 44 4F 45 2F 4A 4F 48 4E 20 20 5F 24 03 25 12 31 5F 28 02 07 24 9F 42 02 09 78 90 00".to_string()];
        r.absorb("readrec 0101", &rec);
        let s = r.summary(false);
        let get = |k: &str| s.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or_default();
        assert_eq!(get("hf-emv-scheme"), "Visa");
        assert_eq!(get("hf-emv-pan"), "•••• •••• •••• 1111");
        assert_eq!(get("hf-emv-expiry"), "12/25");
        assert_eq!(get("hf-emv-country"), "ES (724)");
        assert_eq!(get("hf-emv-currency"), "EUR (978)");
        assert_eq!(get("hf-emv-holder"), "••••••••");
        assert_eq!(get("hf-emv-oda"), "DDA / CDA");
        let rs = r.summary(true);
        assert!(rs.iter().any(|x| x.1 == "4111 1111 1111 1111"));
        // El JSON guardado por defecto no contiene nada sensible.
        let j = r.masked_json();
        assert!(!j.contains("4111111111111111") && !j.contains("444F452F"));
        assert!(j.contains("5F24"));
        assert!(r.full_json().contains("4111111111111111D2512201"));
        // El árbol enmascara por defecto.
        let t57 = r.get(0x57).unwrap();
        assert_eq!(display_value(t57, false), "•••• •••• •••• 1111");
    }

    #[test]
    fn decoders() {
        assert_eq!(aip(&[0x39, 0x80]), vec!["hf-emv-aip-dda", "hf-emv-aip-cvm", "hf-emv-aip-risk", "hf-emv-aip-cda", "hf-emv-aip-msd"]);
        let (x, y, rules) = cvm_list(&[0, 0, 0, 0, 0, 0, 0, 0, 0x42, 0x03, 0x1F, 0x03]);
        assert_eq!((x, y), (0, 0));
        assert_eq!(rules.len(), 2);
        assert!(rules[0].2);
        assert_eq!(scheme(&[0xA0, 0, 0, 0, 4, 0x10, 0x10]), Some("Mastercard"));
        assert!(hidden_from_panel("emv genac") && !hidden_from_panel("emv search"));
        assert_eq!(usage_control(&[0xFF, 0x00]).len(), 8);
    }
}
