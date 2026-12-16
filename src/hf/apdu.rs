//! APDU ISO 7816-4: palabras de estado (SW1 SW2), BER-TLV y SELECT por AID.
//!
//! Contrato con el paquete C (Calypso): `sw_text`, `parse_ber_tlv`,
//! `select_aid_apdu`. Los textos de SW salen de ISO/IEC 7816-4 (tablas 5 y 6)
//! y de las extensiones de EMV Book 3 y GlobalPlatform que imprime el cliente.

use crate::tr;

/// Un nodo BER-TLV. `children` solo tiene contenido si la etiqueta es construida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tlv {
    pub tag: u32,
    pub value: Vec<u8>,
    pub children: Vec<Tlv>,
}

impl Tlv {
    /// ¿Etiqueta construida (bit 6 del primer byte)?
    pub fn constructed(&self) -> bool {
        let first = if self.tag > 0xFFFF {
            (self.tag >> 16) as u8
        } else if self.tag > 0xFF {
            (self.tag >> 8) as u8
        } else {
            self.tag as u8
        };
        first & 0x20 != 0
    }

    pub fn tag_hex(&self) -> String {
        if self.tag > 0xFFFF {
            format!("{:06X}", self.tag)
        } else if self.tag > 0xFF {
            format!("{:04X}", self.tag)
        } else {
            format!("{:02X}", self.tag)
        }
    }

    /// Recorrido en profundidad: (nivel, nodo).
    pub fn walk(list: &[Tlv]) -> Vec<(usize, &Tlv)> {
        fn go<'a>(l: &'a [Tlv], depth: usize, out: &mut Vec<(usize, &'a Tlv)>) {
            for t in l {
                out.push((depth, t));
                go(&t.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        go(list, 0, &mut out);
        out
    }

    /// Primera aparición de una etiqueta en todo el árbol.
    pub fn find(list: &[Tlv], tag: u32) -> Option<&Tlv> {
        Tlv::walk(list).into_iter().map(|(_, t)| t).find(|t| t.tag == tag)
    }
}

/// Analiza una secuencia BER-TLV (con anidamiento). Los bytes de relleno
/// `00`/`FF` entre objetos se ignoran, como permite ISO 7816-4 §5.2.2.
pub fn parse_ber_tlv(data: &[u8]) -> Result<Vec<Tlv>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0x00 || data[i] == 0xFF {
            i += 1;
            continue;
        }
        // Etiqueta: si los 5 bits bajos son 1, siguen bytes mientras b8 = 1.
        let mut tag = data[i] as u32;
        let constructed = data[i] & 0x20 != 0;
        if data[i] & 0x1F == 0x1F {
            loop {
                i += 1;
                let b = *data.get(i).ok_or_else(|| tr!("hf-tlv-truncated"))?;
                tag = (tag << 8) | b as u32;
                if b & 0x80 == 0 {
                    break;
                }
                if tag > 0x00FF_FFFF {
                    return Err(tr!("hf-tlv-bad-tag"));
                }
            }
        }
        i += 1;
        // Longitud: corta (< 0x80) o larga (0x81..0x84 + n bytes).
        let l0 = *data.get(i).ok_or_else(|| tr!("hf-tlv-truncated"))?;
        i += 1;
        let len = if l0 < 0x80 {
            l0 as usize
        } else {
            let n = (l0 & 0x7F) as usize;
            if n == 0 || n > 3 {
                return Err(tr!("hf-tlv-bad-len"));
            }
            let mut l = 0usize;
            for _ in 0..n {
                l = (l << 8) | *data.get(i).ok_or_else(|| tr!("hf-tlv-truncated"))? as usize;
                i += 1;
            }
            l
        };
        let end = i.checked_add(len).filter(|e| *e <= data.len()).ok_or_else(|| tr!("hf-tlv-truncated"))?;
        let value = data[i..end].to_vec();
        let children = if constructed { parse_ber_tlv(&value).unwrap_or_default() } else { Vec::new() };
        out.push(Tlv { tag, value, children });
        i = end;
    }
    Ok(out)
}

/// APDU SELECT por nombre de DF (AID): `00 A4 04 00 Lc AID 00`, en hex.
pub fn select_aid_apdu(aid: &[u8]) -> String {
    let mut v = vec![0x00, 0xA4, 0x04, 0x00, aid.len() as u8];
    v.extend_from_slice(aid);
    v.push(0x00);
    crate::hf::hex(&v)
}

/// Texto de la palabra de estado, en el idioma activo.
pub fn sw_text(sw1: u8, sw2: u8) -> String {
    let key = match (sw1, sw2) {
        (0x90, 0x00) => "hf-sw-9000",
        (0x61, n) => return tr!("hf-sw-61xx", n = n as u32),
        (0x6C, n) => return tr!("hf-sw-6cxx", n = n as u32),
        (0x62, 0x81) => "hf-sw-6281",
        (0x62, 0x82) => "hf-sw-6282",
        (0x62, 0x83) => "hf-sw-6283",
        (0x62, 0x84) => "hf-sw-6284",
        (0x62, _) => "hf-sw-62xx",
        (0x63, 0x00) => "hf-sw-6300",
        (0x63, n) if n & 0xF0 == 0xC0 => return tr!("hf-sw-63cx", n = (n & 0x0F) as u32),
        (0x63, _) => "hf-sw-63xx",
        (0x64, _) => "hf-sw-64xx",
        (0x65, 0x81) => "hf-sw-6581",
        (0x65, _) => "hf-sw-65xx",
        (0x67, 0x00) => "hf-sw-6700",
        (0x68, 0x81) => "hf-sw-6881",
        (0x68, 0x82) => "hf-sw-6882",
        (0x68, _) => "hf-sw-68xx",
        (0x69, 0x81) => "hf-sw-6981",
        (0x69, 0x82) => "hf-sw-6982",
        (0x69, 0x83) => "hf-sw-6983",
        (0x69, 0x84) => "hf-sw-6984",
        (0x69, 0x85) => "hf-sw-6985",
        (0x69, 0x86) => "hf-sw-6986",
        (0x69, 0x87) | (0x69, 0x88) => "hf-sw-6988",
        (0x69, _) => "hf-sw-69xx",
        (0x6A, 0x80) => "hf-sw-6a80",
        (0x6A, 0x81) => "hf-sw-6a81",
        (0x6A, 0x82) => "hf-sw-6a82",
        (0x6A, 0x83) => "hf-sw-6a83",
        (0x6A, 0x84) => "hf-sw-6a84",
        (0x6A, 0x86) => "hf-sw-6a86",
        (0x6A, 0x88) => "hf-sw-6a88",
        (0x6A, _) => "hf-sw-6axx",
        (0x6B, 0x00) => "hf-sw-6b00",
        (0x6D, 0x00) => "hf-sw-6d00",
        (0x6E, 0x00) => "hf-sw-6e00",
        (0x6F, 0x00) => "hf-sw-6f00",
        // Estado nativo de DESFire envuelto en ISO (91xx).
        (0x91, 0x00) => "hf-sw-9100",
        (0x91, 0xAE) => "hf-sw-91ae",
        (0x91, 0x9D) => "hf-sw-919d",
        (0x91, 0xA0) => "hf-sw-91a0",
        (0x91, 0xF0) => "hf-sw-91f0",
        (0x91, _) => "hf-sw-91xx",
        _ => "hf-sw-unknown",
    };
    tr!(key)
}

/// Separa los datos de respuesta y la SW de una respuesta APDU completa.
pub fn split_response(resp: &[u8]) -> Option<(&[u8], u8, u8)> {
    if resp.len() < 2 {
        return None;
    }
    let n = resp.len();
    Some((&resp[..n - 2], resp[n - 2], resp[n - 1]))
}

/// ¿La SW indica éxito (9000, 61xx, 9100)?
pub fn sw_ok(sw1: u8, sw2: u8) -> bool {
    matches!((sw1, sw2), (0x90, 0x00) | (0x91, 0x00)) || sw1 == 0x61
}

/// Respuesta de `hf 14a apdu` / `hf 14b apdu`: la primera línea `<<< hex`.
pub fn parse_apdu_output(lines: &[String]) -> Option<Vec<u8>> {
    responses(lines).into_iter().next()
}

/// Todas las respuestas APDU registradas (`<<< hex | ascii` de `hf 14a apdu`
/// y `<<<< 6F 1A …` del registro ISO 7816 con `-a`), SW incluida.
pub fn responses(lines: &[String]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for l in lines {
        let s = crate::ansi::strip_level(l).trim();
        if s.starts_with("<<<") && !s.contains("status:") {
            let rest = s.trim_start_matches('<');
            let rest = rest.split('|').next().unwrap_or(rest);
            let h: String = rest.split_whitespace().take_while(|t| t.chars().all(|c| c.is_ascii_hexdigit())).collect();
            if let Some(b) = crate::hf::unhex(&h)
                && b.len() >= 2
            {
                out.push(b);
            }
        }
    }
    out
}

/// Peticiones APDU registradas (`>>> hex` / `>>>> 00 A4 …`).
pub fn requests(lines: &[String]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for l in lines {
        let s = crate::ansi::strip_level(l).trim();
        if s.starts_with(">>>") {
            let rest = s.trim_start_matches('>');
            let h: String = rest.split_whitespace().take_while(|t| t.chars().all(|c| c.is_ascii_hexdigit())).collect();
            if let Some(b) = crate::hf::unhex(&h)
                && b.len() >= 4
            {
                out.push(b);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, translate_in};

    #[test]
    fn sw_texts() {
        // Idioma por defecto (ES); ninguna prueba cambia el idioma global.
        assert_eq!(sw_text(0x90, 0x00), "Correcto");
        assert_eq!(sw_text(0x6A, 0x82), "Fichero o aplicación no encontrados");
        assert_eq!(sw_text(0x61, 0x10), "Correcto, quedan 16 bytes (GET RESPONSE)");
        assert_eq!(sw_text(0x63, 0xC2), "Verificación fallida, quedan 2 intentos");
        assert!(sw_ok(0x90, 0x00) && sw_ok(0x61, 0x05) && !sw_ok(0x6A, 0x82));
        assert_eq!(translate_in(Lang::En, "hf-sw-6982", &[]), "Security status not satisfied");
        assert_eq!(translate_in(Lang::En, "hf-sw-unknown", &[]), "Unknown status word");
        assert_eq!(sw_text(0x12, 0x34), "Palabra de estado desconocida");
    }

    #[test]
    fn select_ppse() {
        // "2PAY.SYS.DDF01", el SELECT que envía `emv search` para PPSE.
        assert_eq!(select_aid_apdu(b"2PAY.SYS.DDF01"), "00A404000E325041592E5359532E444446303100");
    }

    // Respuesta FCI real de PPSE con la estructura de EMV Book 1 (AID de prueba Visa).
    #[test]
    fn ber_tlv_nested() {
        let fci = crate::hf::unhex("6F23840E325041592E5359532E4444463031A511BF0C0E610C4F07A00000000310108701019000").unwrap();
        let (data, sw1, sw2) = split_response(&fci).unwrap();
        assert_eq!((sw1, sw2), (0x90, 0x00));
        let t = parse_ber_tlv(data).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].tag, 0x6F);
        assert!(t[0].constructed());
        let aid = Tlv::find(&t, 0x4F).unwrap();
        assert_eq!(crate::hf::hex(&aid.value), "A0000000031010");
        let fe = Tlv::find(&t, 0xBF0C).unwrap();
        assert_eq!(fe.tag_hex(), "BF0C");
        assert_eq!(Tlv::find(&t, 0x87).unwrap().value, vec![1]);
        let depth: Vec<usize> = Tlv::walk(&t).iter().map(|x| x.0).collect();
        assert_eq!(depth, vec![0, 1, 1, 2, 3, 4, 4]);
    }

    #[test]
    fn ber_tlv_long_length_and_errors() {
        let mut v = vec![0x5F, 0x50, 0x81, 0x80];
        v.extend(std::iter::repeat_n(b'a', 0x80));
        let t = parse_ber_tlv(&v).unwrap();
        assert_eq!(t[0].tag, 0x5F50);
        assert_eq!(t[0].value.len(), 128);
        assert!(parse_ber_tlv(&[0x5A, 0x08, 0x01]).is_err());
        assert!(parse_ber_tlv(&[0x9F]).is_err());
    }

    #[test]
    fn apdu_output() {
        let l = vec!["[+] >>> 00A404000E325041592E5359532E444446303100".to_string(), "[+] <<< 6F 04 84 02 32 50 90 00 | ok".to_string()];
        assert_eq!(parse_apdu_output(&l), Some(vec![0x6F, 0x04, 0x84, 0x02, 0x32, 0x50, 0x90, 0x00]));
    }
}
