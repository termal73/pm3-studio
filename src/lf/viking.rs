//! Viking (ASK/Manchester RF/32, 64 bits). `getVikingBits` de `cmdlfviking.c`.

use super::bits::*;
use super::*;

pub struct Viking;

const FIELDS: &[Field] = &[Field::new("cn", "lf-f-id", FieldKind::Hex(4, 4), "--cn", "")];

pub fn raw(id: u32) -> u64 {
    let chk = ((id >> 24) ^ (id >> 16) ^ (id >> 8) ^ id) as u8 ^ 0xF2 ^ 0xA8;
    (0xF2u64 << 56) | ((id as u64) << 8) | chk as u64
}

fn id_of(v: &Values) -> u32 {
    let b = hexv(v, "cn");
    b.iter().fold(0u32, |a, x| (a << 8) | *x as u32)
}

impl LfProtocol for Viking {
    fn prefix(&self) -> &'static str {
        "lf viking"
    }
    fn name(&self) -> &'static str {
        "Viking"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-viking"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = raw(id_of(v));
        Ok(Encoded { raw: format!("{r:016X}"), blocks: vec![(r >> 32) as u32, r as u32], printed: vec![("lf-p-card".into(), format!("{:08X}", id_of(v)))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Viking - Card")?;
        let id = after(l, "Card")?;
        let r = after(l, "Raw:");
        let mut d = Decoded { id: id.clone(), fields: vec![("lf-f-id".into(), id.clone())], raw: r.clone(), values: vals(&[("cn", id.clone())]), ..Default::default() };
        if let (Ok(i), Some(r)) = (u32::from_str_radix(&id, 16), r.and_then(|x| u64::from_str_radix(&x, 16).ok())) {
            d.checks.push(("lf-chk-checksum".into(), raw(i) == r));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Viking")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(id_of(v).to_be_bytes().to_vec())
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 4).then(|| vals(&[("cn", hex(d))]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let r = ((*b.first()? as u64) << 32) | *b.get(1)? as u64;
        let id = (r >> 8) as u32;
        (raw(id) == r).then(|| vals(&[("cn", format!("{id:08X}"))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Viking - Card 0001A337, Raw: F200000001A337CF"
        let v = vals(&[("cn", "0001A337".into())]);
        let e = Viking.encode(&v).unwrap();
        assert_eq!(e.raw, "F200000001A337CF");
        assert_eq!(Viking.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Viking.values_from_flipper(&Viking.to_flipper(&v).unwrap()).unwrap(), v);
        let d = Viking.parse(&["[+] Viking - Card 0001A337, Raw: F200000001A337CF".to_string()]).unwrap();
        assert!(d.checks[0].1);
    }
}
