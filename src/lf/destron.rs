//! Destron / FDX-A FECAVA (FSK, 96 bits). Implantes de mascota antiguos: los
//! de vidrio no se pueden reescribir; se clona a un T5577. `cmdlfdestron.c`.

use super::bits::*;
use super::*;

pub struct Destron;

const FIELDS: &[Field] = &[Field::new("uid", "lf-f-uid", FieldKind::Hex(5, 5), "--uid", "")];

/// Bytes del `.rfid` (FDX-A): cada byte con su paridad impar en el bit 7.
pub fn with_parity(uid: &[u8]) -> Vec<u8> {
    uid.iter().map(|b| (b & 0x7F) | if (b & 0x7F).count_ones() % 2 == 0 { 0x80 } else { 0 }).collect()
}

impl LfProtocol for Destron {
    fn prefix(&self) -> &'static str {
        "lf destron"
    }
    fn name(&self) -> &'static str {
        "Destron (FDX-A)"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["FDX-A", "FECAVA", "mascota", "pet"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-destron"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let uid = hexv(v, "uid");
        if uid.iter().any(|b| b & 0x80 != 0) {
            return Err(crate::tr!("lf-err-7bit"));
        }
        Ok(Encoded { raw: hex(&uid), blocks: vec![], printed: vec![] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "FDX-A FECAVA Destron:")?;
        let uid = after(l, "Destron:")?;
        let mut d = Decoded { id: uid.clone(), fields: vec![("lf-f-uid".into(), uid.clone())], raw: Some(uid.clone()), values: vals(&[("uid", uid)]), ..Default::default() };
        if let Some(p) = line_with(lines, "parity")
            && let Some(ok) = status_ok(p) {
                d.checks.push(("lf-chk-parity".into(), ok));
            }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("FDX-A")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(with_parity(&hexv(v, "uid")))
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 5).then(|| vals(&[("uid", hex(&d.iter().map(|b| b & 0x7F).collect::<Vec<_>>()))]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-destron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipper_parity() {
        let v = vals(&[("uid", "0102030405".into())]);
        let f = Destron.to_flipper(&v).unwrap();
        assert_eq!(f, vec![0x01, 0x02, 0x83, 0x04, 0x85]);
        assert_eq!(Destron.values_from_flipper(&f).unwrap(), v);
        assert!(Destron.encode(&vals(&[("uid", "8102030405".into())])).is_err());
    }
}
