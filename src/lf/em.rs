//! EM4100 / EM410x (ASK/Manchester RF/64, 64 bits) y sus interpretaciones
//! impresas (`printEM410x` de `cmdlfem410x.c`).

use super::bits::*;
use super::*;

pub struct Em410x;

const FIELDS: &[Field] = &[
    Field::new("id", "lf-f-em-id", FieldKind::Hex(5, 5), "--id", ""),
    Field::new("clk", "lf-f-clock", FieldKind::Choice(&["64", "32", "40", "16"]), "--clk", "64"),
    Field::new("electra", "lf-f-electra", FieldKind::Flag, "--electra", "0"),
];

/// Trama de 64 bits: 9 unos, 10 filas de 4 bits + paridad par, 4 paridades de columna y un 0.
pub fn encode_bits(id: u64) -> Vec<u8> {
    let mut b = vec![1u8; 9];
    for r in 0..10 {
        let nib = num_bits((id >> (36 - r * 4)) & 0xF, 4);
        let p = even_bit(&nib);
        b.extend(nib);
        b.push(p);
    }
    for c in 0..4 {
        let col: Vec<u8> = (0..10).map(|r| b[9 + r * 5 + c]).collect();
        b.push(even_bit(&col));
    }
    b.push(0);
    b
}

pub fn decode_bits(b: &[u8]) -> Option<u64> {
    if b.len() < 64 || b[..9] != [1; 9] || b[63] != 0 {
        return None;
    }
    let mut id = 0;
    for r in 0..10 {
        let nib = &b[9 + r * 5..13 + r * 5];
        if even_bit(nib) != b[13 + r * 5] {
            return None;
        }
        id = (id << 4) | to_num(nib);
    }
    (encode_bits(id) == b[..64]).then_some(id)
}

/// `Unique TAG ID`: cada byte con los bits invertidos.
pub fn unique_id(id: u64) -> u64 {
    (0..5).fold(0, |a, m| a << 8 | reflect8((id >> ((4 - m) * 8)) as u8) as u64)
}

/// Las interpretaciones de `printEM410x` (las de llaveros y lectores habituales).
pub fn printed(id: u64) -> Vec<(String, String)> {
    let u = unique_id(id);
    let paxton = (((id >> 32) << 24) | (id & 0xff_ffff)) + 0x14_3e00;
    let zk: String = (0..10).rev().map(|k| format!("{:02}", (u >> (k * 4)) & 0xF)).collect();
    vec![
        ("lf-p-em-unique".into(), format!("{u:010X}")),
        ("DEZ 8".into(), format!("{:08}", id & 0xFF_FFFF)),
        ("DEZ 10".into(), format!("{:010}", id & 0xFFFF_FFFF)),
        ("DEZ 5.5".into(), format!("{:05}.{:05}", (id >> 16) & 0xFFFF, id & 0xFFFF)),
        ("DEZ 3.5A".into(), format!("{:03}.{:05}", id >> 32, id & 0xFFFF)),
        ("DEZ 3.5B".into(), format!("{:03}.{:05}", (id & 0xFF00_0000) >> 24, id & 0xFFFF)),
        ("DEZ 3.5C".into(), format!("{:03}.{:05}", (id & 0xFF_0000) >> 16, id & 0xFFFF)),
        ("DEZ 14/IK2".into(), format!("{id:014}")),
        ("DEZ 15/IK3".into(), format!("{u:015}")),
        ("DEZ 20/ZK".into(), zk),
        ("Paxton".into(), paxton.to_string()),
        ("VD / ID".into(), format!("{:03} / {:010}", (id >> 32) & 0xFFFF, id & 0xFFFF_FFFF)),
        ("Electra".into(), format!("{} {}", (id >> 24) & 0xFFFF, id & 0xFF_FFFF)),
    ]
}

fn id_of(v: &Values) -> u64 {
    hexv(v, "id").iter().fold(0u64, |a, x| (a << 8) | *x as u64)
}

impl LfProtocol for Em410x {
    fn prefix(&self) -> &'static str {
        "lf em 410x"
    }
    fn name(&self) -> &'static str {
        "EM4100 / EM410x"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["EM4100", "EM4102", "EM 410x", "Electra", "TK4100"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-em410x"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let id = id_of(v);
        let b = encode_bits(id);
        Ok(Encoded { raw: format!("{id:010X}"), blocks: blocks_of(&b), printed: printed(id) })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "EM 410x ID")?;
        let id_s = after(l, "EM 410x ID")?;
        let id = u64::from_str_radix(&id_s, 16).ok()?;
        let electra = l.contains("Electra");
        let mut d = Decoded {
            id: id_s.clone(),
            fields: vec![("lf-f-em-id".into(), id_s.clone())],
            raw: Some(id_s.clone()),
            values: vals(&[("id", id_s), ("clk", "64".into()), ("electra", if electra { "1" } else { "0" }.into())]),
            printed: printed(id),
            ..Default::default()
        };
        if let Some(rf) = line_with(lines, "EM410x ( RF/").and_then(|l| l.split("RF/").nth(1)).and_then(|x| x.trim_end_matches([')', ' ']).parse::<u32>().ok()) {
            d.values.insert("clk".into(), rf.to_string());
            d.fields.push(("lf-f-clock".into(), format!("RF/{rf}")));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("EM4100")
    }
    fn flipper_type(&self, v: &Values) -> Option<&'static str> {
        if v.get("electra").is_some_and(|e| e == "1") {
            return Some("Electra");
        }
        match v.get("clk").map(String::as_str) {
            Some("32") => Some("EM4100/32"),
            Some("16") => Some("EM4100/16"),
            Some("40") => None,
            _ => Some("EM4100"),
        }
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let mut d = id_of(v).to_be_bytes()[3..].to_vec();
        if v.get("electra").is_some_and(|e| e == "1") {
            // Electra: el cliente calcula sus bloques; Flipper guarda 3 bytes más a cero.
            d.extend([0, 0, 0]);
        }
        Some(d)
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        self.values_from_flipper_typed("EM4100", d)
    }
    fn values_from_flipper_typed(&self, key_type: &str, d: &[u8]) -> Option<Values> {
        let (clk, electra) = match key_type {
            "EM4100/32" => ("32", "0"),
            "EM4100/16" => ("16", "0"),
            "Electra" => ("64", "1"),
            _ => ("64", "0"),
        };
        (d.len() >= 5).then(|| vals(&[("id", hex(&d[..5])), ("clk", clk.into()), ("electra", electra.into())]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let id = decode_bits(&bits_of_blocks(b.get(..2)?))?;
        Some(vals(&[("id", format!("{id:010X}")), ("clk", "64".into()), ("electra", "0".into())]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: "EM 410x ID 0F0368568B"
        let v = vals(&[("id", "0F0368568B".into()), ("clk", "64".into()), ("electra", "0".into())]);
        let e = Em410x.encode(&v).unwrap();
        assert_eq!(Em410x.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(e.printed.iter().find(|(k, _)| k == "DEZ 10").unwrap().1, format!("{:010}", 0x0368568Bu64));
        assert_eq!(unique_id(0x0F0368568B), 0xF0C0166AD1);
        let f = Em410x.to_flipper(&v).unwrap();
        assert_eq!(Em410x.flipper_type(&v), Some("EM4100"));
        assert_eq!(Em410x.values_from_flipper_typed("EM4100", &f).unwrap(), v);
        let v32 = vals(&[("id", "0F0368568B".into()), ("clk", "32".into()), ("electra", "0".into())]);
        assert_eq!(Em410x.flipper_type(&v32), Some("EM4100/32"));
        assert_eq!(Em410x.values_from_flipper_typed("EM4100/32", &f).unwrap(), v32);
        let d = Em410x.parse(&["[+] EM 410x ID 0F0368568B".to_string(), "[+] EM410x ( RF/64 )".to_string()]).unwrap();
        assert_eq!(d.values, v);
    }
}
