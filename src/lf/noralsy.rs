//! Noralsy (ASK/Manchester RF/32, 96 bits). `getnoralsyBits` de `cmdlfnoralsy.c`.

use super::bits::*;
use super::*;

pub struct Noralsy;

const FIELDS: &[Field] = &[Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 9_999_999), "--cn", "0"), Field::new("year", "lf-f-year", FieldKind::Dec(0, 2099), "--year", "2000")];

fn nibble_xor(b: &[u8], from: usize, to: usize) -> u64 {
    (from..to).step_by(4).fold(0, |a, i| a ^ to_num(&b[i..i + 4]))
}

pub fn encode_bits(id: u64, year: u64) -> Vec<u8> {
    let mut b = num_bits(0xBB02_14FF, 32);
    let id = dec2bcd(id);
    let year = dec2bcd(year) & 0xFF;
    b.extend(num_bits((id & 0xFFF_0000) >> 16, 12));
    b.extend(num_bits(year, 8));
    b.extend(num_bits(0, 4));
    b.extend(num_bits((id & 0xFF00) >> 8, 8));
    b.extend(num_bits(id & 0xFF, 8));
    let c1 = nibble_xor(&b, 32, 72);
    b.extend(num_bits(c1, 4));
    let c2 = nibble_xor(&b, 0, 76);
    b.extend(num_bits(c2, 4));
    b.resize(96, 0);
    b
}

fn values_of(b: &[u8]) -> Option<Values> {
    let raw = to_num(&b[32..44]) << 16 | to_num(&b[56..64]) << 8 | to_num(&b[64..72]);
    let id = bcd2dec(raw)?;
    let y = bcd2dec(to_num(&b[44..52]))?;
    let year = if y > 60 { 1900 + y } else { 2000 + y };
    Some(vals(&[("cn", id.to_string()), ("year", year.to_string())]))
}

impl LfProtocol for Noralsy {
    fn prefix(&self) -> &'static str {
        "lf noralsy"
    }
    fn name(&self) -> &'static str {
        "Noralsy"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-noralsy"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = encode_bits(num(v, "cn"), num(v, "year"));
        Ok(Encoded { raw: hex(&to_bytes(&b)), blocks: blocks_of(&b), printed: vec![] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Noralsy - Card:")?;
        let cn = after_num(l, "Card:")?;
        let year = after_num(l, "Year:")?;
        Some(Decoded { id: cn.to_string(), fields: vec![("lf-f-cn".into(), cn.to_string()), ("lf-f-year".into(), year.to_string())], raw: after(l, "Raw:"), values: vals(&[("cn", cn.to_string()), ("year", year.to_string())]), ..Default::default() })
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Noralsy")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(to_bytes(&encode_bits(num(v, "cn"), num(v, "year"))))
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 12).then(|| values_of(&from_bytes(d)))?
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bits = bits_of_blocks(b.get(..3)?);
        let v = values_of(&bits)?;
        (encode_bits(num(&v, "cn"), num(&v, "year")) == bits).then_some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Noralsy - Card: 112233, Year: 2000, Raw: BB0214FF0110002233070000"
        let v = vals(&[("cn", "112233".into()), ("year", "2000".into())]);
        let e = Noralsy.encode(&v).unwrap();
        assert_eq!(e.raw, "BB0214FF0110002233070000");
        assert_eq!(Noralsy.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Noralsy.values_from_flipper(&Noralsy.to_flipper(&v).unwrap()).unwrap(), v);
    }
}
