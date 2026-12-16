//! Lector de estructuras EN 1545 (bits de mayor a menor peso, mapas de bits
//! cuyo bit menos significativo activa el primer campo, repeticiones y cadenas
//! de 5 bits). Sigue `transit/en1545/*.kt` de Metrodroid (commit
//! b910c1806fd86aa545223baf1d21fc5afe68eee2, GPL-3.0-or-later).

use super::{Stamp, bits};
use std::collections::BTreeMap;

/// Época de las fechas EN 1545.
pub const EPOCH: (i32, u32, u32) = (1997, 1, 1);

#[derive(Clone, Debug)]
pub enum F {
    Int(String, usize),
    Hex(String, usize),
    Str(String, usize),
    Bitmap(Vec<F>),
    Container(Vec<F>),
    Repeat(usize, Box<F>),
}

pub fn int(n: &str, l: usize) -> F {
    F::Int(n.into(), l)
}
pub fn hexf(n: &str, l: usize) -> F {
    F::Hex(n.into(), l)
}
pub fn string(n: &str, l: usize) -> F {
    F::Str(n.into(), l)
}
pub fn date(n: &str) -> F {
    F::Int(format!("{n}Date"), 14)
}
pub fn time_local(n: &str) -> F {
    F::Int(format!("{n}TimeLocal"), 11)
}
pub fn date_bcd(n: &str) -> F {
    F::Int(format!("{n}DateBCD"), 32)
}
pub fn date_time_local(n: &str) -> F {
    F::Int(format!("{n}DateTimeLocal"), 30)
}
pub fn bitmap(f: Vec<F>) -> F {
    F::Bitmap(f)
}
pub fn container(f: Vec<F>) -> F {
    F::Container(f)
}
pub fn repeat(ctr: usize, f: F) -> F {
    F::Repeat(ctr, Box::new(f))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Int(u64),
    Str(String),
}

/// Campos leídos. Los de una repetición llevan delante `i/`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub map: BTreeMap<String, Val>,
}

impl Parsed {
    pub fn int(&self, n: &str) -> Option<u64> {
        match self.map.get(n)? {
            Val::Int(v) => Some(*v),
            Val::Str(_) => None,
        }
    }
    pub fn int_nz(&self, n: &str) -> Option<u64> {
        self.int(n).filter(|v| *v != 0)
    }
    pub fn str(&self, n: &str) -> Option<String> {
        match self.map.get(n)? {
            Val::Str(s) => Some(s.clone()),
            Val::Int(_) => None,
        }
    }
    /// Fecha y hora: `<base>Date` + `<base>TimeLocal`, `<base>DateTimeLocal` o `<base>DateBCD`.
    pub fn stamp(&self, base: &str) -> Option<Stamp> {
        if let Some(s) = self.int_nz(&format!("{base}DateTimeLocal")) {
            return Some(Stamp::from_seconds(s as i64, EPOCH, 0));
        }
        let d = self.int(&format!("{base}Date"));
        let t = self.int(&format!("{base}TimeLocal"));
        match (d, t) {
            (Some(d), Some(t)) if d != 0 || t != 0 => {
                return Some(Stamp::date_time(d as i64, t as u32, EPOCH));
            }
            (Some(d), None) if d != 0 => return Some(Stamp::date(d as i64, EPOCH)),
            _ => {}
        }
        let b = self.int_nz(&format!("{base}DateBCD"))?;
        let y = super::bcd(b >> 16, 4)? as i32;
        let m = super::bcd((b >> 8) & 0xFF, 2)? as u32;
        let dd = super::bcd(b & 0xFF, 2)? as u32;
        ((1..=12).contains(&m) && (1..=31).contains(&dd)).then_some(Stamp {
            y,
            mo: m,
            d: dd,
            hm: None,
        })
    }
}

fn width(f: &F) -> usize {
    match f {
        F::Int(_, l) | F::Hex(_, l) | F::Str(_, l) => *l,
        F::Bitmap(v) => v.len(),
        F::Container(v) => v.iter().map(width).sum(),
        F::Repeat(c, _) => *c,
    }
}

/// Analiza `f` a partir del bit `off` y devuelve el bit siguiente.
pub fn parse_into(data: &[u8], off: usize, f: &F, path: &str, out: &mut Parsed) -> usize {
    match f {
        F::Int(n, l) => {
            if *l == 0 {
                out.map.insert(format!("{path}{n}"), Val::Int(0));
            } else if let Some(v) = bits(data, off, *l) {
                out.map.insert(format!("{path}{n}"), Val::Int(v));
            }
            off + l
        }
        F::Hex(n, l) => {
            if off + l <= data.len() * 8 {
                let mut s = String::new();
                let mut p = off;
                let lead = l % 4;
                if lead > 0 {
                    s.push_str(&format!("{:X}", bits(data, p, lead).unwrap_or(0)));
                    p += lead;
                }
                while p < off + l {
                    s.push_str(&format!("{:X}", bits(data, p, 4).unwrap_or(0)));
                    p += 4;
                }
                out.map.insert(format!("{path}{n}"), Val::Str(s));
            }
            off + l
        }
        F::Str(n, l) => {
            if off + l <= data.len() * 8 {
                let mut s = String::new();
                let mut i = off;
                while i + 4 < off + l {
                    let c = bits(data, i, 5).unwrap_or(0);
                    if c == 0 || c == 31 {
                        if !s.is_empty() {
                            s.push(' ');
                        }
                    } else {
                        s.push((b'A' + c as u8 - 1) as char);
                    }
                    i += 5;
                }
                out.map
                    .insert(format!("{path}{n}"), Val::Str(s.trim_end().to_string()));
            }
            off + l
        }
        F::Container(v) => v.iter().fold(off, |o, x| parse_into(data, o, x, path, out)),
        F::Bitmap(v) => {
            let Some(mask) = bits(data, off, v.len()) else {
                return off + width(f);
            };
            let mut o = off + v.len();
            for (i, x) in v.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    o = parse_into(data, o, x, path, out);
                }
            }
            o
        }
        F::Repeat(c, x) => {
            let Some(n) = bits(data, off, *c) else {
                return off + c;
            };
            let mut o = off + c;
            for i in 0..n {
                o = parse_into(data, o, x, &format!("{path}{i}/"), out);
            }
            o
        }
    }
}

pub fn parse(data: &[u8], f: &F) -> Parsed {
    let mut p = Parsed::default();
    parse_into(data, 0, f, "", &mut p);
    p
}

/// Escritor de bits para construir registros sintéticos en las pruebas y la demo.
#[derive(Default)]
pub struct BitWriter {
    pub bits: Vec<bool>,
}

impl BitWriter {
    pub fn put(&mut self, v: u64, len: usize) -> &mut Self {
        for i in (0..len).rev() {
            self.bits.push((v >> i) & 1 == 1);
        }
        self
    }
    pub fn put_str(&mut self, s: &str, len: usize) -> &mut Self {
        let mut chars = s.bytes();
        for _ in 0..len / 5 {
            let c = chars
                .next()
                .map(|b| {
                    if b.is_ascii_uppercase() {
                        (b - b'A' + 1) as u64
                    } else {
                        0
                    }
                })
                .unwrap_or(0);
            self.put(c, 5);
        }
        self.put(0, len % 5)
    }
    pub fn bytes(&self, total: usize) -> Vec<u8> {
        let mut out = vec![0u8; total];
        for (i, b) in self.bits.iter().enumerate() {
            if *b && i / 8 < total {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_lsb_selects_first_field() {
        // Mapa de 3 bits = 0b101: campos 1 y 3 presentes.
        let mut w = BitWriter::default();
        w.put(0b101, 3).put(0xAB, 8).put(0x3, 2);
        let f = bitmap(vec![int("A", 8), int("B", 4), int("C", 2)]);
        let p = parse(&w.bytes(4), &f);
        assert_eq!(p.int("A"), Some(0xAB));
        assert_eq!(p.int("B"), None);
        assert_eq!(p.int("C"), Some(3));
    }

    #[test]
    fn repeat_string_hex_and_dates() {
        let mut w = BitWriter::default();
        w.put(2, 2).put(7, 4).put(9, 4);
        w.put_str("DUPONT", 85);
        w.put(0xABC, 12);
        w.put(10_000, 14).put(8 * 60 + 30, 11);
        w.put(0x1985_0412, 32);
        let f = container(vec![
            repeat(2, int("N", 4)),
            string("S", 85),
            hexf("H", 12),
            date("Ev"),
            time_local("Ev"),
            date_bcd("Birth"),
        ]);
        let p = parse(&w.bytes(40), &f);
        assert_eq!(p.int("0/N"), Some(7));
        assert_eq!(p.int("1/N"), Some(9));
        assert_eq!(p.str("S").as_deref(), Some("DUPONT"));
        assert_eq!(p.str("H").as_deref(), Some("ABC"));
        assert_eq!(p.stamp("Ev").unwrap().text(), "2024-05-19 08:30");
        assert_eq!(p.stamp("Birth").unwrap().text(), "1985-04-12");
    }

    #[test]
    fn short_buffer_is_tolerated() {
        let f = container(vec![int("A", 8), bitmap(vec![int("B", 8)]), int("C", 8)]);
        let p = parse(&[0x01], &f);
        assert_eq!(p.int("A"), Some(1));
        assert_eq!(p.int("C"), None);
    }
}
