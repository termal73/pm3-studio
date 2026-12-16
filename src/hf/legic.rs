//! LEGIC prime: ficha de `hf legic reader`/`info` y decodificador propio de
//! la memoria (el mismo algoritmo que `decode_and_print_memory` de
//! `cmdhflegic.c`, da509461b): área de sistema (MCD/MSN/MCC con su CRC8),
//! DCF con el tipo de token, cabeceras de segmento con WRP/WRC/RD y CRC.
//! Volcados `.bin`, `.eml` y JSON "legic v2" (Flipper no admite LEGIC).

use super::{Card, Field, Mem, Role, Tone, dumpfmt::Blocks, hex, hex_spaced, leading_hex};
use crate::ansi::strip_level as strip;

/// CRC8 de LEGIC (`CRC8Legic`, crc.c): polinomio 0x63, valor inicial 0x55
/// con entrada reflejada. La función del cliente invierte la salida dos
/// veces, así que el resultado es el registro tal cual (check 0xC6).
pub fn crc8(data: &[u8]) -> u8 {
    let mut st: u8 = 0x55u8.reverse_bits();
    for b in data {
        st ^= b.reverse_bits();
        for _ in 0..8 {
            st = if st & 0x80 != 0 { (st << 1) ^ 0x63 } else { st << 1 };
        }
    }
    st
}

pub fn type_name(size: usize) -> Option<&'static str> {
    Some(match size {
        22 => "MIM22",
        256 => "MIM256",
        1024 => "MIM1024",
        _ => return None,
    })
}

/// `hf legic reader`: " MCD: XX", " MSN: XX XX XX", "TYPE: MIMxxx card (…)".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reader {
    pub mcd: Option<u8>,
    pub msn: Vec<u8>,
    pub size: Option<usize>,
}

pub fn parse_reader(lines: &[String]) -> Reader {
    let mut r = Reader::default();
    for l in lines {
        let s = strip(l).trim();
        if let Some(v) = s.strip_prefix("MCD:") {
            r.mcd = leading_hex(v.trim()).first().copied();
        } else if let Some(v) = s.strip_prefix("MSN:") {
            r.msn = leading_hex(v.trim());
        } else if let Some(v) = s.strip_prefix("TYPE: MIM") {
            r.size = v.split(' ').next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| match n {
                22 => Some(22),
                256 => Some(256),
                1024 => Some(1024),
                _ => None,
            });
        }
    }
    r
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    NewMedia,
    /// Token maestro: tipo (IAM/SAM/GAM/XAM), OLE, longitud de sello, FL.
    Master {
        kind: &'static str,
        ole: bool,
        stamp_len: u8,
        fl: u8,
    },
    /// Medio de identificación: segmentado (IM-S) o no.
    Im {
        segmented: bool,
        ole: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub num: usize,
    /// Desplazamiento de la cabecera en la memoria.
    pub offset: usize,
    pub header: [u8; 4],
    pub len: usize,
    pub valid: bool,
    pub last: bool,
    pub wrp: u8,
    pub wrc: u8,
    pub rd: bool,
    pub crc_ok: bool,
    /// Datos (sin ofuscar) a partir de la cabecera: WRC, WRP y resto.
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub mcd: u8,
    pub msn: [u8; 3],
    pub mcc: u8,
    pub mcc_ok: bool,
    pub dcf: u16,
    pub token: Token,
    /// WRP/WRC/RD del área de datos (IM-S o no segmentada).
    pub wrp: u8,
    pub wrc: u8,
    pub rd: bool,
    pub segments: Vec<Segment>,
    pub error: Option<&'static str>,
}

pub fn decode(data: &[u8]) -> Result<Decoded, String> {
    let size = data.len();
    if type_name(size).is_none() {
        return Err(crate::tr!("hf-legic-bad-size"));
    }
    let crc = data[4];
    let dcf = u16::from_le_bytes([data[5], data[6]]);
    let ole = data[5] & 0x80 != 0;
    let token = if dcf == 0xFFFF {
        Token::NewMedia
    } else if dcf > 60000 {
        if data[6] == 0xEC {
            Token::Master { kind: "XAM", ole, stamp_len: 0x0C - (data[5] >> 4), fl: 1 }
        } else {
            let t = data[5] & 0x7F;
            let (kind, fl) = match t {
                0..=0x2F => ("IAM", 0x2F - t + 1),
                0x30..=0x6F => ("SAM", 0x6F - t + 1),
                _ => ("GAM", 0x7F - t + 1),
            };
            Token::Master { kind, ole, stamp_len: 0xFCu8.wrapping_sub(data[6]), fl }
        }
    } else {
        Token::Im { segmented: data[7] == 0x9F && data[8] == 0xFF, ole }
    };
    let mut d = Decoded {
        mcd: data[0],
        msn: [data[1], data[2], data[3]],
        mcc: crc,
        mcc_ok: crc8(&data[..4]) == crc,
        dcf,
        token: token.clone(),
        wrp: data[7] & 0x0F,
        wrc: (data[7] & 0x70) >> 4,
        rd: data[7] & 0x80 != 0,
        segments: Vec::new(),
        error: None,
    };
    if !matches!(token, Token::Im { segmented: true, .. }) || size == 22 {
        return Ok(d);
    }
    let mut i = 22;
    for num in 1..128 {
        if i + 5 > size {
            d.error = Some("hf-legic-seg-short");
            break;
        }
        let h = [data[i] ^ crc, data[i + 1] ^ crc, data[i + 2] ^ crc, data[i + 3] ^ crc];
        let len = usize::from(h[1] & 0x0F) * 256 + usize::from(h[0]);
        let flag = h[1] >> 4;
        let (wrp, wrc) = (h[2], (h[3] & 0x70) >> 4);
        let mut crc_in = data[..4].to_vec();
        crc_in.extend(h);
        let crc_ok = crc8(&crc_in) == data[i + 4] ^ crc;
        let body = len.saturating_sub(5);
        let start = i + 5;
        let end = (start + body).min(size);
        if start + body > size {
            d.error = Some("hf-legic-seg-short");
        }
        d.segments.push(Segment {
            num,
            offset: i,
            header: h,
            len,
            valid: flag & 0x4 != 0,
            last: flag & 0x8 != 0,
            wrp,
            wrc,
            rd: h[3] & 0x80 != 0,
            crc_ok,
            data: data[start..end].iter().map(|b| b ^ crc).collect(),
        });
        if flag & 0x8 != 0 || d.error.is_some() || len < 5 {
            break;
        }
        i = end;
    }
    Ok(d)
}

impl Decoded {
    pub fn card(&self, size: usize) -> Card {
        let mut c = Card { title: Some(format!("LEGIC prime {}", type_name(size).unwrap_or(""))), found: true, ..Default::default() }; // i18n-ok: producto
        c.push(Field::raw("MCD", format!("{:02X}", self.mcd)).mono()); // i18n-ok: término técnico
        c.push(Field::raw("MSN", hex_spaced(&self.msn)).mono()); // i18n-ok: término técnico
        c.push(Field::raw("MCC", format!("{:02X}", self.mcc)).mono().tone(if self.mcc_ok { Tone::Normal } else { Tone::Bad })); // i18n-ok: término técnico
        let tok = match &self.token {
            Token::NewMedia => crate::tr!("hf-legic-nm"),
            Token::Master { kind, ole, stamp_len, fl } => crate::tr!("hf-legic-master", kind = *kind, ole = u8::from(*ole), ol = *stamp_len, fl = *fl),
            Token::Im { segmented: true, .. } => crate::tr!("hf-legic-ims"),
            Token::Im { segmented: false, .. } => crate::tr!("hf-legic-im"),
        };
        c.push(Field::raw("DCF", format!("{} ({:04X}) · {tok}", self.dcf, self.dcf))); // i18n-ok: término técnico
        if matches!(self.token, Token::Im { .. }) {
            c.push(Field::raw(crate::tr!("hf-legic-flags"), format!("WRP {} · WRC {} · RD {}", self.wrp, self.wrc, u8::from(self.rd)))); // i18n-ok: siglas
        }
        if !self.segments.is_empty() {
            c.push(Field::raw(crate::tr!("hf-legic-segments"), self.segments.len().to_string()));
        }
        c.badge(if self.mcc_ok { "hf-legic-mcc-ok" } else { "hf-legic-mcc-bad" }, if self.mcc_ok { Tone::Good } else { Tone::Bad });
        if self.segments.iter().any(|s| !s.crc_ok) {
            c.badge("hf-legic-segcrc-bad", Tone::Bad);
        }
        if let Some(e) = self.error {
            c.notes.push(e);
        }
        c
    }

    /// Memoria en filas de 16 bytes: área de sistema, filas con cabeceras de
    /// segmento y filas dentro de zonas protegidas (WRP) marcadas.
    pub fn mem(&self, data: &[u8]) -> Mem {
        let rows = data.len().div_ceil(16);
        let mut m = Mem::new(16, rows);
        for (i, c) in data.chunks(16).enumerate() {
            m.blocks[i] = Some(c.to_vec());
        }
        m.roles[0] = Role::Uid;
        if rows > 1 {
            m.roles[1] = Role::System;
        }
        for s in &self.segments {
            m.roles[s.offset / 16] = Role::Config;
            let (from, to) = (s.offset + 5, s.offset + 5 + usize::from(s.wrp));
            for r in from / 16..to.div_ceil(16).min(rows) {
                m.locked[r] = to > from;
            }
        }
        m
    }
}

/// Tabla hex de `hf legic info -v` / `view -v` (`print_hex_break`, 16 bytes por fila).
pub fn parse_hex_table(lines: &[String]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for l in lines {
        let s = strip(l).trim();
        let mut cols = s.split('|');
        let (Some(n), Some(h)) = (cols.next(), cols.next()) else { continue };
        if n.trim().is_empty() || !n.trim().chars().all(|c| c.is_ascii_digit()) || !h.trim().chars().all(|c| c.is_ascii_hexdigit() || c == ' ') {
            continue;
        }
        out.extend(leading_hex(h.trim()));
    }
    type_name(out.len()).map(|_| out)
}

/// `.bin`: memoria tal cual; `.eml`: 16 bytes por línea; JSON "legic v2".
pub fn to_json(data: &[u8]) -> String {
    Blocks { file_type: "legic v2".into(), card: vec![("UID".into(), hex(&data[..4.min(data.len())]))], block_size: 16, blocks: data.chunks(16).map(|c| Some(c.to_vec())).collect() }.to_json()
}

pub fn from_json(t: &str) -> Result<Vec<u8>, String> {
    let b = Blocks::from_json(t)?;
    if !b.file_type.starts_with("legic") {
        return Err(crate::tr!("hf-legic-bad-json"));
    }
    Ok(b.blocks.into_iter().flat_map(|x| x.unwrap_or_default()).collect())
}

pub fn to_eml(data: &[u8]) -> String {
    data.chunks(16).map(|c| hex(c).to_lowercase()).collect::<Vec<_>>().join("\n") + "\n"
}

pub fn from_eml(t: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        out.extend(super::unhex(l).ok_or_else(|| crate::tr!("hf-eml-bad"))?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MIM256 sintético con un segmento: cabecera ofuscada con MCC como el cliente.
    pub fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 256];
        d[..4].copy_from_slice(&[0x3F, 0x12, 0x34, 0x56]);
        d[4] = crc8(&d[..4]);
        let mcc = d[4];
        d[5] = 0x60;
        d[6] = 0xEA; // DCF 0xEA60 = 60000 → IM
        d[7] = 0x9F;
        d[8] = 0xFF;
        // Segmento 1: longitud 20, válido y último (flag 0xC), WRP 4, WRC 1.
        let h = [20u8, 0xC0, 4, 0x10];
        let mut crc_in = d[..4].to_vec();
        crc_in.extend(h);
        let seg_crc = crc8(&crc_in);
        for (k, b) in h.iter().chain(std::iter::once(&seg_crc)).enumerate() {
            d[22 + k] = b ^ mcc;
        }
        for k in 0..15 {
            d[27 + k] = (0xA0 + k as u8) ^ mcc;
        }
        d
    }

    #[test]
    fn crc_check_value() {
        // Valor de comprobación del catálogo CRC-8/LEGIC (comentario en crc.c).
        assert_eq!(crc8(b"123456789"), 0xC6);
    }

    #[test]
    fn decodes_segments() {
        let d = decode(&sample()).unwrap();
        assert!(d.mcc_ok);
        assert_eq!(d.token, Token::Im { segmented: true, ole: false });
        assert_eq!(d.segments.len(), 1);
        let s = &d.segments[0];
        assert!(s.valid && s.last && s.crc_ok);
        assert_eq!((s.len, s.wrp, s.wrc), (20, 4, 1));
        assert_eq!(s.data[0], 0xA0);
        assert!(d.mem(&sample()).locked[1]);
        assert_eq!(d.mem(&sample()).roles[1], Role::Config);
        let r = parse_reader(&["[+]  MCD: 3F".into(), "[+]  MSN: 12 34 56 ".into(), "[+] TYPE: MIM256 card (234 bytes)".into()]);
        assert_eq!((r.mcd, r.msn, r.size), (Some(0x3F), vec![0x12, 0x34, 0x56], Some(256)));
    }

    #[test]
    fn master_token_and_formats() {
        let mut m = sample();
        m[5] = 0x10;
        m[6] = 0xFC;
        let d = decode(&m).unwrap();
        assert_eq!(d.token, Token::Master { kind: "IAM", ole: false, stamp_len: 0, fl: 0x20 });
        assert!(d.segments.is_empty());
        for data in [sample(), sample()[..22].to_vec(), vec![0x11; 1024]] {
            assert_eq!(from_json(&to_json(&data)).unwrap(), data);
            assert_eq!(from_eml(&to_eml(&data)).unwrap(), data);
        }
        assert!(decode(&[0; 100]).is_err());
        let t: Vec<String> = std::iter::once("[=] ## |  0  1  2  3  4  5  6  7  8  9  A  B  C  D  E  F | ascii".to_string())
            .chain(sample().chunks(16).enumerate().map(|(i, c)| format!("[=] {i:02} | {} | ................", hex_spaced(c))))
            .collect();
        assert_eq!(parse_hex_table(&t).unwrap(), sample());
    }
}
