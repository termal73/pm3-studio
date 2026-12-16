//! Trovan (PSK2 RF/16, 64 bits). `trovan_encode` de `cmdlftrovan.c`.

use super::*;

pub struct Trovan;

const FIELDS: &[Field] = &[Field::new("id", "lf-f-id", FieldKind::Text(0), "--id", "")];

const SYNC: [u8; 8] = [0, 1, 1, 1, 1, 1, 1, 1];

pub fn encode_bits(id: u64) -> Vec<u8> {
    let mut b = SYNC.to_vec();
    let mut rows = vec![0u8; 56];
    for r in 0..13 {
        let mut ones = 0;
        for c in 0..3 {
            let bit = ((id >> (38 - (r * 3 + c))) & 1) as u8;
            rows[r * 4 + c] = bit;
            ones += bit;
        }
        rows[r * 4 + 3] = if ones & 1 == 1 { 0 } else { 1 };
    }
    let mut last = 0;
    for c in 0..3 {
        let ones: u8 = (0..13).map(|r| rows[r * 4 + c]).sum();
        let p = if ones & 1 == 1 { 0 } else { 1 };
        rows[52 + c] = p;
        last += p;
    }
    rows[55] = if last & 1 == 1 { 0 } else { 1 };
    b.extend(rows);
    b
}

/// `XX-XXXX-XXXX`.
pub fn printed(id: u64) -> String {
    format!("{:02X}-{:04X}-{:04X}", (id >> 32) & 0xFF, (id >> 16) & 0xFFFF, id & 0xFFFF)
}

fn parse_id(s: &str) -> Result<u64, String> {
    let d: String = s.chars().filter(|c| *c != '-' && *c != ' ').collect();
    if d.len() != 10 {
        return Err(crate::tr!("lf-err-trovan"));
    }
    let id = u64::from_str_radix(&d, 16).map_err(|_| crate::tr!("lf-err-hex"))?;
    if id > 0x7F_FFFF_FFFF {
        return Err(crate::tr!("lf-err-trovan"));
    }
    Ok(id)
}

impl LfProtocol for Trovan {
    fn prefix(&self) -> &'static str {
        "lf trovan"
    }
    fn name(&self) -> &'static str {
        "Trovan"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["mascota", "pet", "animal"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-trovan"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let id = parse_id(v.get("id").map(String::as_str).unwrap_or(""))?;
        let b: Vec<u8> = encode_bits(id).iter().map(|x| x ^ 1).collect();
        Ok(Encoded { raw: format!("{id:010X}"), blocks: blocks_of(&b), printed: vec![("lf-p-printed".into(), printed(id))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Trovan animal ID")?;
        let p = after(l, "animal ID")?;
        let id = parse_id(&p).ok()?;
        Some(Decoded { id: p.clone(), fields: vec![("lf-f-id".into(), p.clone())], values: vals(&[("id", format!("{id:010X}"))]), printed: vec![("lf-p-printed".into(), p)], ..Default::default() })
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bits: Vec<u8> = bits_of_blocks(b.get(..2)?).iter().map(|x| x ^ 1).collect();
        let id = (0..13).flat_map(|r| (0..3).map(move |c| (r, c))).fold(0u64, |a, (r, c)| (a << 1) | bits[8 + r * 4 + c] as u64);
        (encode_bits(id) == bits).then(|| vals(&[("id", format!("{id:010X}"))]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-no-flipper"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_roundtrip() {
        let v = vals(&[("id", "01-2345-6789".into())]);
        let e = Trovan.encode(&v).unwrap();
        assert_eq!(e.printed[0].1, "01-2345-6789");
        assert_eq!(Trovan.values_from_blocks(&e.blocks).unwrap(), vals(&[("id", "0123456789".into())]));
        // Cada fila de 4 bits tiene paridad impar.
        let b = encode_bits(0x0123456789);
        assert!((0..14).all(|r| b[8 + r * 4..12 + r * 4].iter().sum::<u8>() % 2 == 1));
        assert!(Trovan.encode(&vals(&[("id", "FF23456789".into())])).is_err());
    }
}
