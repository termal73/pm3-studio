//! Indala / Motorola Flexpass (PSK1 RF/32, 64 o 224 bits). `getIndalaBits`,
//! `getIndalaBits4041x`, `encodeHeden2L` y la demodulación de `cmdlfindala.c`.

use super::bits::*;
use super::*;

pub struct Indala;

const FIELDS: &[Field] = &[
    Field::new("mode", "lf-f-indala-mode", FieldKind::Choice(&["fc", "4041x", "heden", "raw"]), "", "fc"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 255), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 65535), "--cn", "0"),
    Field::new("heden", "lf-f-heden", FieldKind::Dec(0, 65535), "--heden", "0"),
    Field::new("raw", "lf-f-raw", FieldKind::Hex(0, 28), "--raw", ""),
];

const FC_POS: [usize; 8] = [57, 49, 44, 47, 48, 53, 39, 58];
const CN_POS: [usize; 16] = [42, 45, 43, 40, 52, 36, 35, 51, 46, 33, 37, 54, 56, 59, 50, 41];
const HEDEN_TEMPLATE: [u8; 64] = [
    1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0,
];
/// Posiciones (desde el desplazamiento 31) de los bits 0..15 del número Heden.
const HEDEN_POS: [usize; 16] = [8, 10, 14, 15, 12, 28, 3, 11, 19, 26, 17, 18, 20, 13, 7, 23];
const PRINTED_POS: [(usize, u32); 11] = [(3, 8), (6, 5), (8, 4), (9, 3), (11, 1), (16, 6), (19, 7), (20, 10), (21, 2), (22, 0), (24, 9)];

fn place(b: &mut [u8], fc: u64, cn: u64) {
    for (i, p) in FC_POS.iter().enumerate() {
        b[*p] = ((fc >> (7 - i)) & 1) as u8;
    }
    for (i, p) in CN_POS.iter().enumerate() {
        b[*p] = ((cn >> (15 - i)) & 1) as u8;
    }
}

pub fn bits_standard(fc: u64, cn: u64) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0] = 1;
    b[2] = 1;
    b[32] = 1;
    place(&mut b, fc, cn);
    let chk: u64 = [14, 12, 9, 8, 6, 5, 2, 0].iter().map(|s| (cn >> s) & 1).sum();
    if chk & 1 == 0 {
        b[62] = 1;
    } else {
        b[63] = 1;
    }
    let (mut p1, mut p2) = (1u8, 1u8);
    for (i, x) in b.iter().enumerate().skip(33) {
        if i % 2 == 1 {
            p1 ^= x;
        } else {
            p2 ^= x;
        }
    }
    b[34] = p1;
    b[38] = p2;
    b
}

pub fn bits_4041x(fc: u64, cn: u64) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    for p in [0, 2, 32, 40, 55] {
        b[p] = 1;
    }
    place(&mut b, fc, cn);
    b[34] = (((fc << 4) | (cn >> 12)) as u16).count_ones() as u8 & 1;
    b[38] = 1 - ((cn & 0xFFF) as u16).count_ones() as u8 % 2;
    b
}

pub fn bits_heden(card: u64) -> Vec<u8> {
    let mut t = HEDEN_TEMPLATE.to_vec();
    for (k, p) in HEDEN_POS.iter().enumerate() {
        if (card >> k) & 1 == 1 {
            t[31 + p] = 1;
        }
    }
    let counter = t[..33].iter().filter(|x| **x == 1).count();
    t[63] = (counter & 1) as u8;
    t
}

pub fn heden_of(b: &[u8]) -> u64 {
    HEDEN_POS.iter().enumerate().map(|(k, p)| (b[31 + p] as u64) << k).sum()
}

/// (FC, CN, paridad, checksum, impreso, ID interno) de un Indala de 64 bits.
pub fn fields_of(b: &[u8]) -> (u64, u64, u8, u8, u32, u64) {
    let fc = FC_POS.iter().fold(0, |a, p| (a << 1) | b[*p] as u64);
    let cn = CN_POS.iter().fold(0, |a, p| (a << 1) | b[*p] as u64);
    let printed = PRINTED_POS.iter().map(|(o, s)| (b[32 + o] as u32) << s).sum();
    let internal = to_num(&b[32..64]) & 0x7FFF_FFFF;
    (fc, cn, (b[34] << 1) | b[38], (b[62] << 1) | b[63], printed, internal)
}

fn raw_bits(v: &Values) -> Result<Vec<u8>, String> {
    Ok(match v.get("mode").map(String::as_str).unwrap_or("fc") {
        "raw" => {
            let r = hexv(v, "raw");
            if r.len() != 8 && r.len() != 28 {
                return Err(crate::tr!("lf-err-indala-raw"));
            }
            from_bytes(&r)
        }
        "heden" => bits_heden(num(v, "heden")),
        "4041x" => bits_4041x(num(v, "fc"), num(v, "cn")),
        _ => bits_standard(num(v, "fc"), num(v, "cn")),
    })
}

impl LfProtocol for Indala {
    fn prefix(&self) -> &'static str {
        "lf indala"
    }
    fn name(&self) -> &'static str {
        "Indala"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Motorola Flexpass", "Heden", "4041X", "Indala26", "Indala224"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-indala"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = raw_bits(v)?;
        let mut printed = Vec::new();
        if b.len() == 64 {
            let (fc, cn, _, _, p, internal) = fields_of(&b);
            printed.push(("lf-p-fc-cn".into(), format!("{fc}:{cn}")));
            printed.push(("lf-p-printed".into(), format!("__{p:04}__")));
            printed.push(("lf-p-internal".into(), internal.to_string()));
            if v.get("mode").is_some_and(|m| m == "heden") {
                printed.push(("Heden-2L".into(), heden_of(&b).to_string()));
            }
        }
        Ok(Encoded { raw: hex(&to_bytes(&b)).to_lowercase(), blocks: blocks_of(&b), printed })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let mut d = Decoded::default();
        if let Some(l) = line_with(lines, "Indala (len") {
            d.raw = after(l, "Raw:");
        }
        if let Some(l) = line_with(lines, "UID...") {
            d.raw = l.split('(').nth(1).map(|x| x.trim_end_matches([')', ' ']).trim().to_string()).or(d.raw);
        }
        let raw = d.raw.clone()?;
        d.id = raw.clone();
        if let Some(l) = line_with(lines, "Fmt 26 FC:") {
            let fc = after_num(l, "FC:")?;
            let cn = after_num(l, "Card:")?;
            d.id = format!("{fc}:{cn}");
            d.fields.push(("lf-f-fc".into(), fc.to_string()));
            d.fields.push(("lf-f-cn".into(), cn.to_string()));
            if let Some(p) = after(l, "Parity:") {
                d.fields.push(("lf-f-parity".into(), p));
            }
        }
        if let Some(h) = line_with(lines, "Heden-2L......").and_then(|l| after_num(l, "Heden-2L")) {
            d.printed.push(("Heden-2L".into(), h.to_string()));
        }
        if let Some(p) = line_with(lines, "Printed.......").and_then(|l| after(l, "Printed")) {
            d.printed.push(("lf-p-printed".into(), p));
        }
        if let Some(p) = line_with(lines, "Internal ID...").and_then(|l| after(l, "Internal ID")) {
            d.printed.push(("lf-p-internal".into(), p));
        }
        let bytes = parse_hex(&if raw.len() % 2 == 1 { format!("0{raw}") } else { raw.clone() })?;
        let v = match bytes.len() {
            8 => {
                let b = from_bytes(&bytes);
                let (fc, cn, ..) = fields_of(&b);
                if b == bits_standard(fc, cn) {
                    vals(&[("mode", "fc".into()), ("fc", fc.to_string()), ("cn", cn.to_string())])
                } else if b == bits_4041x(fc, cn) {
                    vals(&[("mode", "4041x".into()), ("fc", fc.to_string()), ("cn", cn.to_string())])
                } else if b == bits_heden(heden_of(&b)) {
                    vals(&[("mode", "heden".into()), ("heden", heden_of(&b).to_string())])
                } else {
                    vals(&[("mode", "raw".into()), ("raw", hex(&bytes))])
                }
            }
            _ => vals(&[("mode", "raw".into()), ("raw", hex(&bytes))]),
        };
        d.values = v;
        Some(d)
    }
    fn args(&self, v: &Values) -> String {
        match v.get("mode").map(String::as_str).unwrap_or("fc") {
            "raw" => format!("--raw {}", v.get("raw").cloned().unwrap_or_default()),
            "heden" => format!("--heden {}", num(v, "heden")),
            "4041x" => format!("--fc {} --cn {} --4041x", num(v, "fc"), num(v, "cn")),
            _ => format!("--fc {} --cn {}", num(v, "fc"), num(v, "cn")),
        }
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Indala26")
    }
    fn flipper_type(&self, v: &Values) -> Option<&'static str> {
        let b = raw_bits(v).ok()?;
        if b.len() == 224 {
            return Some("Indala224");
        }
        // Indala26 de Flipper solo guarda 29 bits: el resto tiene que ser el formato estándar.
        let (fc, cn, ..) = fields_of(&b);
        (b == bits_standard(fc, cn)).then_some("Indala26")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let b = raw_bits(v).ok()?;
        if b.len() == 224 {
            return Some(to_bytes(&b));
        }
        let mut d: Vec<u8> = b[33..55].to_vec();
        d.extend_from_slice(&b[55..60]);
        d.extend_from_slice(&b[62..64]);
        Some(to_bytes(&d))
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        self.values_from_flipper_typed("Indala26", d)
    }
    fn values_from_flipper_typed(&self, key_type: &str, d: &[u8]) -> Option<Values> {
        if key_type == "Indala224" {
            return (d.len() == 28).then(|| vals(&[("mode", "raw".into()), ("raw", hex(d))]));
        }
        if d.len() != 4 {
            return None;
        }
        let s = from_bytes(d);
        let mut b = vec![0u8; 64];
        b[0] = 1;
        b[2] = 1;
        b[32] = 1;
        b[33..55].copy_from_slice(&s[..22]);
        b[55..60].copy_from_slice(&s[22..27]);
        b[62..64].copy_from_slice(&s[27..29]);
        let (fc, cn, ..) = fields_of(&b);
        Some(if b == bits_standard(fc, cn) { vals(&[("mode", "fc".into()), ("fc", fc.to_string()), ("cn", cn.to_string())]) } else { vals(&[("mode", "raw".into()), ("raw", hex(&to_bytes(&b)))]) })
    }
    fn values_from_blocks(&self, blocks: &[u32]) -> Option<Values> {
        let b = bits_of_blocks(blocks.get(..2)?);
        if b[..3] != [1, 0, 1] || b[3..32].contains(&1) || b[32] != 1 {
            return None;
        }
        let (fc, cn, ..) = fields_of(&b);
        Some(if b == bits_standard(fc, cn) {
            vals(&[("mode", "fc".into()), ("fc", fc.to_string()), ("cn", cn.to_string())])
        } else if b == bits_heden(heden_of(&b)) {
            vals(&[("mode", "heden".into()), ("heden", heden_of(&b).to_string())])
        } else {
            vals(&[("mode", "raw".into()), ("raw", hex(&to_bytes(&b)))])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: "Fmt 26 FC: 123 Card: 1337 Parity: 11"
        let b = bits_standard(123, 1337);
        // (La paridad "11" de ese vector viene de una traza real, no del codificador.)
        let (fc, cn, ..) = fields_of(&b);
        assert_eq!((fc, cn), (123, 1337));
        // "Heden-2L...... 888"
        assert_eq!(heden_of(&bits_heden(888)), 888);
        let v = vals(&[("mode", "fc".into()), ("fc", "123".into()), ("cn", "1337".into())]);
        let e = Indala.encode(&v).unwrap();
        assert_eq!(Indala.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Indala.flipper_type(&v), Some("Indala26"));
        assert_eq!(Indala.values_from_flipper_typed("Indala26", &Indala.to_flipper(&v).unwrap()).unwrap(), v);
        let h = vals(&[("mode", "heden".into()), ("heden", "888".into())]);
        assert_eq!(Indala.values_from_blocks(&Indala.encode(&h).unwrap().blocks).unwrap(), h);
        // 224 bits: "Raw: 80000001b23523a6c2e31eba3cbee4afb3c6ad1fcf649393928c14e5"
        let l = vals(&[("mode", "raw".into()), ("raw", "80000001B23523A6C2E31EBA3CBEE4AFB3C6AD1FCF649393928C14E5".into())]);
        assert_eq!(Indala.flipper_type(&l), Some("Indala224"));
        assert_eq!(Indala.values_from_flipper_typed("Indala224", &Indala.to_flipper(&l).unwrap()).unwrap(), l);
        assert_eq!(Indala.args(&l), "--raw 80000001B23523A6C2E31EBA3CBEE4AFB3C6AD1FCF649393928C14E5");
        let x = bits_4041x(10, 100);
        assert_eq!(fields_of(&x).0, 10);
    }
}
