//! Visa2000 (ASK/Manchester RF/64, 96 bits). Marca de control de accesos; no
//! es una tarjeta de pago Visa. `cmdlfvisa2000.c`.

use super::*;

pub struct Visa2000;

const FIELDS: &[Field] = &[Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 4294967295), "--cn", "0")];

const BLOCK1: u32 = 0x5649_5332;

fn checksum(id: u32) -> u32 {
    (0..8).fold(0, |s, i| s ^ ((id >> (4 * i)) & 0xF))
}

fn parity(id: u32) -> u32 {
    const LUT: [u32; 16] = [0, 1, 1, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 1, 1, 0];
    (0..8).fold(0, |p, i| p | (LUT[((id >> (4 * i)) & 0xF) as usize] << i))
}

pub fn blocks(id: u32) -> [u32; 3] {
    [BLOCK1, id, (parity(id) << 4) | checksum(id)]
}

impl LfProtocol for Visa2000 {
    fn prefix(&self) -> &'static str {
        "lf visa2000"
    }
    fn name(&self) -> &'static str {
        "Visa2000"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-visa2000"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = blocks(num(v, "cn") as u32);
        Ok(Encoded { raw: blocks_hex(&b), blocks: b.to_vec(), printed: vec![] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Visa2000 - Card")?;
        let cn = after_num(l, "Card")?;
        Some(Decoded { id: cn.to_string(), fields: vec![("lf-f-cn".into(), cn.to_string())], raw: after(l, "Raw:"), values: vals(&[("cn", cn.to_string())]), checks: vec![("lf-chk-checksum".into(), true)], ..Default::default() })
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        (b.len() >= 3 && b[..3] == blocks(b[1])).then(|| vals(&[("cn", b[1].to_string())]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-no-flipper"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Visa2000 - Card 112233, Raw: 564953320001B66900000183"
        let v = vals(&[("cn", "112233".into())]);
        let e = Visa2000.encode(&v).unwrap();
        assert_eq!(e.raw, "564953320001B66900000183");
        assert_eq!(Visa2000.values_from_blocks(&e.blocks).unwrap(), v);
    }
}
