//! PAC / Stanley (NRZ RF/32, 128 bits). `pac_cardid_to_raw` de `cmdlfpac.c`.

use super::bits::*;
use super::*;

pub struct Pac;

const FIELDS: &[Field] = &[Field::new("cn", "lf-f-pac-id", FieldKind::Text(8), "--cn", "")];

fn oddparity8(x: u8) -> u8 {
    x.count_ones().is_multiple_of(2) as u8
}

pub fn raw(id: &str) -> Option<[u8; 16]> {
    let idb: Vec<u8> = format!("20{}", id.to_uppercase()).into_bytes();
    if idb.len() != 10 {
        return None;
    }
    let mut dst = [0u8; 16];
    for (i, d) in dst.iter_mut().enumerate() {
        *d = (0x40u32 >> (((i + 3) % 5) * 2)) as u8;
    }
    dst[0] = 0xFF;
    dst[1] = 0x20;
    let mut checksum = 0u8;
    for i in 2..13 {
        let shift = 7 - ((i + 3) % 4) * 2;
        let index = i + (i - 1) / 4;
        let mut pattern: u16 = if i < 12 {
            let c = idb[i - 2];
            if i > 3 {
                checksum ^= c;
            }
            ((reflect8(c) | oddparity8(c)) as u16) << shift
        } else {
            (((reflect8(checksum) & 0xFE) | oddparity8(checksum)) as u16) << shift
        };
        pattern &= 0xFFFF;
        dst[index] |= (pattern >> 8) as u8;
        dst[index + 1] |= pattern as u8;
    }
    Some(dst)
}

pub fn card_id(src: &[u8]) -> Option<String> {
    let mut out = String::new();
    for i in 4..12 {
        let shift = 7 - ((i + 3) % 4) * 2;
        let index = i + (i - 1) / 4;
        let w = ((*src.get(index)? as u16) << 8) | *src.get(index + 1)? as u16;
        out.push(reflect8(((w >> shift) & 0xFE) as u8) as char);
    }
    out.chars().all(|c| c.is_ascii_graphic()).then_some(out)
}

fn id_of(v: &Values) -> String {
    v.get("cn").cloned().unwrap_or_default().to_uppercase()
}

impl LfProtocol for Pac {
    fn prefix(&self) -> &'static str {
        "lf pac"
    }
    fn name(&self) -> &'static str {
        "PAC / Stanley"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Stanley"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-pac"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Nrz
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = raw(&id_of(v)).ok_or_else(|| crate::tr!("lf-err-len", n = "8"))?;
        Ok(Encoded { raw: hex(&r), blocks: blocks_of(&from_bytes(&r)), printed: vec![] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "PAC/Stanley - Card:")?;
        let id = after(l, "Card:")?;
        Some(Decoded { id: id.clone(), fields: vec![("lf-f-pac-id".into(), id.clone())], raw: after(l, "Raw:"), values: vals(&[("cn", id)]), ..Default::default() })
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("PAC/Stanley")
    }
    /// Flipper guarda los 8 caracteres como 4 bytes (`CIN: %08lX`).
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        parse_hex(&id_of(v)).filter(|b| b.len() == 4)
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 4).then(|| vals(&[("cn", hex(d))]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bytes = to_bytes(&bits_of_blocks(b.get(..4)?));
        let id = card_id(&bytes)?;
        (raw(&id)?[..] == bytes[..]).then(|| vals(&[("cn", id)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "PAC/Stanley - Card: CD4F5552, Raw: FF2049906D8511C593155B56D5B2649F"
        let v = vals(&[("cn", "CD4F5552".into())]);
        let e = Pac.encode(&v).unwrap();
        assert_eq!(e.raw, "FF2049906D8511C593155B56D5B2649F");
        assert_eq!(Pac.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Pac.values_from_flipper(&Pac.to_flipper(&v).unwrap()).unwrap(), v);
    }
}
