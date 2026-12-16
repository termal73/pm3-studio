//! Jablotron (Biphase RF/64, 64 bits). `getJablotronBits` de `cmdlfjablotron.c`.

use super::bits::*;
use super::*;

pub struct Jablotron;

const FIELDS: &[Field] = &[Field::new("cn", "lf-f-cn-hex", FieldKind::Hex(1, 5), "--cn", "")];

fn full(v: &Values) -> u64 {
    hexv(v, "cn").iter().fold(0u64, |a, x| (a << 8) | *x as u64) & 0x7F_FFFF_FFFF
}

pub fn encode_bits(fullcode: u64) -> Vec<u8> {
    let mut b = num_bits(0xFFFF, 16);
    b.extend(num_bits(fullcode, 40));
    let chk = (0..5).fold(0u8, |s, i| s.wrapping_add(to_num(&b[16 + 8 * i..24 + 8 * i]) as u8)) ^ 0x3A;
    b.extend(num_bits(chk as u64, 8));
    b
}

/// `getJablontronCardId`: cada byte como dos dígitos decimales.
pub fn card_id(fullcode: u64) -> u64 {
    (0..5).rev().fold(0, |id, i| {
        let b = (fullcode >> (8 * i)) & 0xFF;
        id * 100 + (b >> 4) * 10 + (b & 0xF)
    })
}

/// Número impreso `1410-nn-nnnn-nnnn`.
pub fn printed(fullcode: u64) -> String {
    let id = dec2bcd(card_id(fullcode));
    format!("1410-{:02X}-{:04X}-{:04X}", (id >> 32) & 0xFF, (id >> 16) & 0xFFFF, id & 0xFFFF)
}

impl LfProtocol for Jablotron {
    fn prefix(&self) -> &'static str {
        "lf jablotron"
    }
    fn name(&self) -> &'static str {
        "Jablotron"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-jablotron"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Biphase
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let f = full(v);
        let b = encode_bits(f);
        Ok(Encoded { raw: hex(&to_bytes(&b)), blocks: blocks_of(&b), printed: vec![("lf-p-printed".into(), printed(f))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Jablotron - Card:")?;
        let card = after(l, "Card:")?;
        let raw = after(l, "Raw:");
        let mut d = Decoded { id: card.clone(), fields: vec![("lf-f-card".into(), card)], raw: raw.clone(), ..Default::default() };
        if let Some(r) = raw.as_deref().and_then(parse_hex) {
            let f = r.get(2..7).map(|x| x.iter().fold(0u64, |a, b| (a << 8) | *b as u64)).unwrap_or(0);
            d.values = vals(&[("cn", format!("{f:010X}"))]);
            d.checks.push(("lf-chk-checksum".into(), encode_bits(f) == from_bytes(&r)));
        }
        if let Some(p) = line_with(lines, "Printed:").and_then(|l| after(l, "Printed:")) {
            d.printed.push(("lf-p-printed".into(), p));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Jablotron")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(full(v).to_be_bytes()[3..].to_vec())
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 5).then(|| vals(&[("cn", hex(d))]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bits = bits_of_blocks(b.get(..2)?);
        let f = to_num(&bits[16..56]);
        (encode_bits(f) == bits).then(|| vals(&[("cn", format!("{f:010X}"))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Printed: 1410-00-0011-2233" (lf jablotron clone --cn 112233).
        let v = vals(&[("cn", "0000112233".into())]);
        let e = Jablotron.encode(&v).unwrap();
        assert_eq!(e.printed[0].1, "1410-00-0011-2233");
        assert_eq!(card_id(0x112233), 112233);
        assert_eq!(Jablotron.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Jablotron.values_from_flipper(&Jablotron.to_flipper(&v).unwrap()).unwrap(), v);
        let line = format!("[+] Jablotron - Card: 1b669, Raw: {}", e.raw);
        let d = Jablotron.parse(&[line]).unwrap();
        assert_eq!(d.values, v);
        assert!(d.checks[0].1);
    }
}
