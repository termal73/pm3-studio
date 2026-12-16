//! ISO 14443-B: ficha de `hf 14b info`/`reader` (PUPI y ATQB decodificados,
//! ST SRx con modelo, ASK CTS, Innovatron B′) y memoria de las SRx de
//! `hf 14b dump`/`view` con el bloque de sistema, OTP, contadores y bits de
//! bloqueo marcados. Volcados `.bin` (con el bloque 0xFF al final, como el
//! cliente), `.eml` y JSON "14b v2". Flipper no guarda memoria 14443-B.

use super::{Card, Field, Mem, Role, Tone, dumpfmt::Blocks, hex_spaced, leading_hex};
use crate::ansi::strip_level as strip;

/// Modelo ST por chip id (`get_st_chip_model`, cmdhf14b.c).
pub fn st_model(chip: u8) -> Option<&'static str> {
    Some(match chip {
        0x0 => "SRIX4K (Special)",
        0x2 => "SR176",
        0x3 => "SRIX4K",
        0x4 => "SRIX512",
        0x6 => "SRI512",
        0x7 => "SRI4K",
        0xC => "SRT512",
        _ => return None,
    })
}

/// Bloques de usuario de un modelo SRx (sin el de sistema).
pub fn st_blocks(chip: u8) -> usize {
    match chip {
        0x4 | 0x6 | 0xC => 16,
        0x2 => 16,
        _ => 128,
    }
}

/// Tamaño máximo de trama por el nibble alto de ATQB[5] (ISO 14443-3).
pub fn max_frame(n: u8) -> u16 {
    match n {
        0..=4 => u16::from(n) * 8 + 16,
        5 => 64,
        6 => 96,
        7 => 128,
        8 => 256,
        _ => 257,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub kind: Kind,
    pub uid: Vec<u8>,
    pub atqb: Vec<u8>,
    pub chip: Option<u8>,
    pub mfg: Option<String>,
    pub product: Option<String>,
    pub tcos: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    None,
    Std,
    St,
    AskCts,
    Innovatron,
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    for l in lines {
        let s = strip(l).trim();
        let kv = s.split_once(':').map(|(k, v)| (k.trim(), v.trim()));
        match kv {
            Some(("UID", v)) => {
                i.uid = leading_hex(v);
                if i.kind == Kind::None {
                    i.kind = Kind::St;
                }
            }
            Some(("ATQB", v)) => {
                i.atqb = leading_hex(v);
                i.kind = Kind::Std;
            }
            Some(("CHIPID", v)) => i.chip = leading_hex(v).first().copied(),
            Some(("MFG", v)) => i.mfg = v.split_once(',').map(|x| x.1.trim().to_string()),
            Some(("Chip", v)) => i.chip = leading_hex(v.split(',').next().unwrap_or("")).first().copied(),
            Some(("Product Code", v)) => {
                i.kind = Kind::AskCts;
                i.product = v.split_once('(').map(|x| x.1.trim_end_matches(')').trim().to_string());
            }
            _ => {}
        }
        if s.contains("--- ASK CTS") {
            i.kind = Kind::AskCts;
        } else if s.contains("--- Type B' / Innovatron") {
            i.kind = Kind::Innovatron;
        } else if s.starts_with("Tiananxin TCOS CPU card") && !s.ends_with("n/a") {
            i.tcos = true;
        }
    }
    i
}

impl Info {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some("ISO 14443-B".into()), found: self.kind != Kind::None, ..Default::default() }; // i18n-ok: norma
        match self.kind {
            Kind::St => {
                c.title = self.chip.and_then(st_model).map(|m| format!("ST {m}")).or(c.title);
                c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
                if let Some(m) = &self.mfg {
                    c.push(Field::raw(crate::tr!("hf-f-mfr"), m.clone()));
                }
                if let Some(ch) = self.chip {
                    c.push(Field::raw(crate::tr!("hf-f-chip"), format!("0x{ch:02X}")));
                    c.push(Field::raw(crate::tr!("hf-f-memory"), crate::tr!("hf-mem-blocks", n = st_blocks(ch), b = 4, total = st_blocks(ch) * 4)));
                }
            }
            Kind::Std => {
                c.push(Field::hex("hf-f-pupi", hex_spaced(&self.uid)));
                c.push(Field::hex("hf-f-atqb", hex_spaced(&self.atqb)));
                if self.atqb.len() >= 7 {
                    let a = &self.atqb;
                    c.push(Field::raw(crate::tr!("hf-f-appdata"), hex_spaced(&a[..4])).mono());
                    let br = a[4];
                    let rate = if br == 0 {
                        "106 kbit/s".to_string()
                    } else {
                        [(0x10, "212"), (0x20, "424"), (0x40, "847")].iter().filter(|(m, _)| br & m != 0).map(|(_, r)| format!("{r} kbit/s")).collect::<Vec<_>>().join(", ")
                    }; // i18n-ok: unidades
                    c.push(Field::raw(crate::tr!("hf-f-bitrate"), rate));
                    c.push(Field::raw(crate::tr!("hf-f-maxframe"), format!("{} B", max_frame(a[5] >> 4)))); // i18n-ok: unidad
                    c.push(Field::raw(crate::tr!("hf-f-iso4"), crate::tr!(if a[5] & 0x01 != 0 { "yes" } else { "no" })));
                    let fwi = a[6] >> 4;
                    if fwi < 15 {
                        c.push(Field::raw("FWI", format!("{fwi} · {} µs", 302u32 << fwi))); // i18n-ok: término técnico
                    }
                    c.push(Field::raw(
                        crate::tr!("hf-f-cid-nad"),
                        format!("CID {} · NAD {}", crate::tr!(if a[6] & 0x01 != 0 { "yes" } else { "no" }), crate::tr!(if a[6] & 0x02 != 0 { "yes" } else { "no" })),
                    )); // i18n-ok: siglas
                }
                if let Some(ch) = self.chip {
                    c.push(Field::raw("CHIPID", format!("{ch:02X}"))); // i18n-ok: término técnico
                }
                if self.tcos {
                    c.badge_raw("TCOS", Tone::Warn);
                }
                c.notes.push("hf-14b-apdu-note");
            }
            Kind::AskCts => {
                c.title = Some(format!("ASK CTS {}", self.product.clone().unwrap_or_default())); // i18n-ok: producto
            }
            Kind::Innovatron => c.title = Some("Innovatron (Calypso)".into()), // i18n-ok: producto
            Kind::None => c.notes.push("hf-no-tag-note"),
        }
        c
    }
}

/// Memoria SRx: bloques de 4 bytes y el bloque de sistema (0xFF) aparte.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SrDump {
    pub chip: Option<u8>,
    pub blocks: Vec<Vec<u8>>,
    pub system: Vec<u8>,
}

impl SrDump {
    /// Tabla de `print_sr_blocks`: "%3d/0x%02X | hex | lck | ascii".
    pub fn from_table(chip: Option<u8>, lines: &[String]) -> Option<SrDump> {
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        let mut system = Vec::new();
        for (n, d, _) in super::parse_block_table(lines) {
            if d.len() != 4 {
                continue;
            }
            if n == 0xFF {
                system = d;
            } else {
                if blocks.len() <= n {
                    blocks.resize(n + 1, vec![0; 4]);
                }
                blocks[n] = d;
            }
        }
        (!blocks.is_empty()).then_some(SrDump { chip, blocks, system })
    }

    /// Bloqueado según `get_st_lock_info` (bit a 0 = bloqueado, salvo SR176).
    pub fn locked(&self, blk: usize) -> bool {
        let Some(chip) = self.chip else { return false };
        let s = &self.system;
        if s.len() < 4 || blk > 15 {
            return false;
        }
        match chip {
            0x2 => s[2] & (1 << (blk / 2)) != 0,
            0x4 | 0x6 | 0xC => {
                let (byte, bit) = if blk < 8 { (s[2], blk) } else { (s[3], blk - 8) };
                byte & (1 << bit) == 0
            }
            _ => match blk {
                7 | 8 => s[3] & 0x01 == 0,
                9..=15 => s[3] & (1 << (blk - 8)) == 0,
                _ => false,
            },
        }
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(4, self.blocks.len());
        let four_k = !matches!(self.chip, Some(0x2 | 0x4 | 0x6 | 0xC));
        for (i, b) in self.blocks.iter().enumerate() {
            m.blocks[i] = Some(b.clone());
            m.locked[i] = self.locked(i);
            // SRIX4K/SRI4K: 0–4 OTP/reload, 5–6 contadores decrementales.
            if four_k {
                m.roles[i] = match i {
                    0..=4 => Role::Otp,
                    5 | 6 => Role::Counter,
                    _ => Role::Data,
                };
            }
        }
        m
    }

    /// Contadores de 32 bits (bloques 5 y 6, little endian).
    pub fn counters(&self) -> Vec<(usize, u32)> {
        [5, 6].iter().filter_map(|&i| self.blocks.get(i).map(|b| (i, u32::from_le_bytes([b[0], b[1], b[2], b[3]])))).collect()
    }

    pub fn to_bin(&self) -> Vec<u8> {
        let mut v = self.blocks.concat();
        v.extend(if self.system.len() == 4 { self.system.clone() } else { vec![0xFF; 4] });
        v
    }

    pub fn from_bin(b: &[u8]) -> Result<SrDump, String> {
        if b.len() < 8 || !b.len().is_multiple_of(4) {
            return Err(crate::tr!("hf-14b-bad-size"));
        }
        let mut blocks: Vec<Vec<u8>> = b.chunks(4).map(<[u8]>::to_vec).collect();
        let system = blocks.pop().unwrap_or_default();
        Ok(SrDump { chip: None, blocks, system })
    }

    fn to_blocks(&self) -> Blocks {
        Blocks::from_data("14b v2", 4, &self.to_bin())
    }

    pub fn to_json(&self) -> String {
        self.to_blocks().to_json()
    }

    pub fn from_json(t: &str) -> Result<SrDump, String> {
        let b = Blocks::from_json(t)?;
        if !b.file_type.starts_with("14b") {
            return Err(crate::tr!("hf-14b-bad-json"));
        }
        SrDump::from_bin(&b.data())
    }

    pub fn to_eml(&self) -> String {
        self.to_blocks().to_eml()
    }

    pub fn from_eml(t: &str) -> Result<SrDump, String> {
        SrDump::from_bin(&Blocks::from_eml(t, 4)?.data())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn std_info() {
        let i = parse_info(&lines(
            "\n[=] --- Tag Information ---------------------------\n\
[+]  UID    : 1A 2B 3C 4D \n\
[+]  ATQB   : 00 00 00 00 00 71 81 \n\
[+]  CHIPID : 00\n\
[+]       App Data: 00 00 00 00 \n\
[+]       Protocol: 00 71 81 \n",
        ));
        assert_eq!(i.kind, Kind::Std);
        assert_eq!(i.uid, vec![0x1A, 0x2B, 0x3C, 0x4D]);
        assert_eq!(max_frame(0x7), 128);
        let c = i.card();
        assert!(c.fields.iter().any(|f| f.value == "128 B"));
        assert!(c.fields.iter().any(|f| f.value.starts_with("8 · 77312")));
    }

    #[test]
    fn st_info_and_dump() {
        let i = parse_info(&lines("\n[+]  UID: D0 02 1A 2B 3C 4D 5E 6F \n[+]  MFG: 02, STMicroelectronics SA France\n[+] Chip: 0C, SRT512\n"));
        assert_eq!((i.kind, i.chip), (Kind::St, Some(0x0C)));
        assert_eq!(i.card().title.as_deref(), Some("ST SRT512"));
        let mut t = String::from("[=]  block#  | data        |lck| ascii\n[=] ---------+-------------+---+------\n");
        for n in 0..16 {
            t += &format!("[=] {n:3}/0x{n:02X} | {:02X} 00 00 00 |   | ....\n", n);
        }
        t += "[=] 255/0xFF | FF FF FE FF |   | ....\n";
        let d = SrDump::from_table(i.chip, &lines(&t)).unwrap();
        assert_eq!(d.blocks.len(), 16);
        assert!(d.locked(0) && !d.locked(1) && !d.locked(8));
        assert_eq!(SrDump::from_bin(&d.to_bin()).unwrap().blocks, d.blocks);
        let j = SrDump::from_json(&d.to_json()).unwrap();
        assert_eq!((j.blocks.clone(), j.system.clone()), (d.blocks.clone(), d.system.clone()));
        assert_eq!(SrDump::from_eml(&d.to_eml()).unwrap().system, d.system);
    }

    #[test]
    fn srix4k_roles_and_counters() {
        let mut blocks = vec![vec![0xFF; 4]; 128];
        blocks[5] = vec![0x10, 0x27, 0, 0];
        let d = SrDump { chip: Some(0x3), blocks, system: vec![0xFF, 0xFF, 0xFF, 0xFE] };
        let m = d.mem();
        assert_eq!((m.roles[0], m.roles[5], m.roles[7]), (Role::Otp, Role::Counter, Role::Data));
        assert!(m.locked[7] && m.locked[8] && !m.locked[9]);
        assert_eq!(d.counters()[0], (5, 10000));
    }
}
