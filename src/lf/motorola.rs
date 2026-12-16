//! Motorola Flexpass (PSK1 RF/32, 64 bits). El cliente solo clona en bruto;
//! FC y tarjeta se leen con la misma permutación que `demodMotorola`.

use super::bits::*;
use super::*;

pub struct Motorola;

const FIELDS: &[Field] = &[Field::new("raw", "lf-f-raw", FieldKind::Hex(8, 8), "--raw", "")];
const FC_POS: [usize; 9] = [34, 44, 47, 57, 49, 53, 48, 58, 39];
const CN_POS: [usize; 16] = [42, 45, 43, 40, 52, 36, 35, 51, 46, 33, 37, 54, 56, 59, 50, 41];

pub fn fc_cn(b: &[u8]) -> (u64, u64) {
    (FC_POS.iter().fold(0, |a, p| (a << 1) | b[*p] as u64), CN_POS.iter().fold(0, |a, p| (a << 1) | b[*p] as u64))
}

impl LfProtocol for Motorola {
    fn prefix(&self) -> &'static str {
        "lf motorola"
    }
    fn name(&self) -> &'static str {
        "Motorola Flexpass"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Flexpass"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-motorola"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = hexv(v, "raw");
        let b = from_bytes(&r);
        let (fc, cn) = fc_cn(&b);
        Ok(Encoded { raw: hex(&r), blocks: blocks_of(&b), printed: vec![("lf-p-fc-cn".into(), format!("{fc}:{cn}"))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Motorola - fmt:")?;
        let fc = after_num(l, "FC:")?;
        let cn = after_num(l, "Card:")?;
        let raw = after(l, "Raw:")?;
        Some(Decoded { id: format!("{fc}:{cn}"), fields: vec![("lf-f-fc".into(), fc.to_string()), ("lf-f-cn".into(), cn.to_string())], raw: Some(raw.clone()), values: vals(&[("raw", raw)]), ..Default::default() })
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let r = blocks_hex(b.get(..2)?);
        r.starts_with("A0000000").then(|| vals(&[("raw", r)]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-raw-only", "lf-note-no-flipper"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Motorola - fmt: 26 FC: 258 Card: 2, Raw: A0000000A0002021"
        let b = from_bytes(&parse_hex("A0000000A0002021").unwrap());
        assert_eq!(fc_cn(&b), (258, 2));
        let v = vals(&[("raw", "A0000000A0002021".into())]);
        assert_eq!(Motorola.values_from_blocks(&Motorola.encode(&v).unwrap().blocks).unwrap(), v);
    }
}
