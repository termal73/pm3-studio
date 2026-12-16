//! IDTECK (PSK1 RF/32, 64 bits). El cliente solo clona en bruto (`cmdlfidteck.c`).

use super::bits::hex;
use super::*;

pub struct Idteck;

const FIELDS: &[Field] = &[Field::new("raw", "lf-f-raw", FieldKind::Hex(8, 8), "--raw", "")];

/// (tarjeta, suma ok) como `demodIdteck`.
pub fn card(raw2: u32) -> (u32, bool) {
    let chk = (raw2 >> 24) as u8;
    let calc = ((raw2 >> 16) as u8).wrapping_add((raw2 >> 8) as u8).wrapping_add(raw2 as u8);
    let id = ((raw2 >> 16) & 0xFF) | ((raw2 >> 8) & 0xFF) << 8 | (raw2 & 0xFF) << 16;
    (id, chk == calc)
}

impl LfProtocol for Idteck {
    fn prefix(&self) -> &'static str {
        "lf idteck"
    }
    fn name(&self) -> &'static str {
        "IDTECK"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-idteck"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = hexv(v, "raw");
        if r[..4] != [0x49, 0x44, 0x54, 0x4B] {
            return Err(crate::tr!("lf-err-idteck"));
        }
        let raw2 = u32::from_be_bytes([r[4], r[5], r[6], r[7]]);
        let (id, ok) = card(raw2);
        Ok(Encoded { raw: hex(&r), blocks: vec![0x4944_544B, raw2], printed: vec![("lf-f-cn".into(), format!("{id} (0x{id:06X})")), ("lf-chk-checksum".into(), if ok { "ok" } else { "fail" }.into())] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "IDTECK Tag Found:")?;
        let id = after_num(l, "Card ID")?;
        let raw = after(l, "Raw:")?;
        let mut d = Decoded { id: id.to_string(), fields: vec![("lf-f-cn".into(), id.to_string())], raw: Some(raw.clone()), values: vals(&[("raw", raw)]), ..Default::default() };
        if let Some(ok) = status_ok(l) {
            d.checks.push(("lf-chk-checksum".into(), ok));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Idteck")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(hexv(v, "raw")).filter(|r| r.len() == 8)
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 8).then(|| vals(&[("raw", hex(d))]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        (b.len() >= 2 && b[0] == 0x4944_544B).then(|| vals(&[("raw", blocks_hex(&b[..2]))]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-raw-only"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum() {
        // Comentario del cliente: 0x90370752 → tarjeta 523707 (CUSUM 52+37+07 = 90).
        let (_, ok) = card(0x9037_0752);
        assert!(ok);
        let v = vals(&[("raw", "4944544B90370752".into())]);
        let e = Idteck.encode(&v).unwrap();
        assert_eq!(Idteck.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Idteck.values_from_flipper(&Idteck.to_flipper(&v).unwrap()).unwrap(), v);
    }
}
