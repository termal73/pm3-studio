//! Paradox (FSK2a RF/50, 96 bits Manchester). `GetParadoxBits` de `cmdlfparadox.c`.

use super::bits::*;
use super::*;

pub struct Paradox;

const FIELDS: &[Field] = &[Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 255), "--fc", "0"), Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 65535), "--cn", "0")];

/// 12 bytes de la trama y el checksum.
pub fn encode_bytes(fc: u64, cn: u64) -> ([u8; 12], u8) {
    let mut m = [0u8; 13];
    m[0] = 0x0F;
    m[1] = 0x05;
    m[2] = 0x55;
    m[3] = 0x55;
    let t = manchester2(fc as u16);
    m[4] = (t >> 8) as u8;
    m[5] = t as u8;
    let t = manchester2(cn as u16);
    m[6] = (t >> 24) as u8;
    m[7] = (t >> 16) as u8;
    m[8] = (t >> 8) as u8;
    m[9] = t as u8;
    let crc = crc8_maxim(&m[1..10]) ^ 0x6;
    let t = manchester2(crc as u16);
    m[10] = (t >> 8) as u8;
    m[11] = t as u8;
    for i in 1..12 {
        m[i] = (m[i] << 4).wrapping_add(m[i + 1] >> 4);
    }
    m[11] |= 1 << 3;
    m[11] |= 1 << 1;
    let mut out = [0u8; 12];
    out.copy_from_slice(&m[..12]);
    (out, crc)
}

/// Bits Manchester decodificados (44) desde la trama de 96 bits.
fn decoded_bits(raw: &[u8]) -> Option<Vec<u8>> {
    let b = from_bytes(raw);
    let mut out = Vec::new();
    for i in (8..96).step_by(2) {
        match (b[i], b[i + 1]) {
            (1, 0) => out.push(1),
            (0, 1) => out.push(0),
            _ => return None,
        }
    }
    Some(out)
}

fn values_from_raw(raw: &[u8]) -> Option<Values> {
    let d = decoded_bits(raw)?;
    let fc = to_num(&d[10..18]);
    let cn = to_num(&d[18..34]);
    (encode_bytes(fc, cn).0[..] == raw[..12]).then(|| vals(&[("fc", fc.to_string()), ("cn", cn.to_string())]))
}

impl LfProtocol for Paradox {
    fn prefix(&self) -> &'static str {
        "lf paradox"
    }
    fn name(&self) -> &'static str {
        "Paradox"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-paradox"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let (b, crc) = encode_bytes(num(v, "fc"), num(v, "cn"));
        Ok(Encoded { raw: hex(&b).to_lowercase(), blocks: blocks_of(&from_bytes(&b)), printed: vec![("lf-p-fc-cn".into(), format!("{}:{}", num(v, "fc"), num(v, "cn"))), ("lf-chk-checksum".into(), format!("{crc:02x}"))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Paradox - ID:")?;
        let fc = after_num(l, "FC:")?;
        let cn = after_num(l, "Card:")?;
        let raw = after(l, "Raw:");
        let mut d = Decoded {
            id: format!("{fc}:{cn}"),
            fields: vec![("lf-f-fc".into(), fc.to_string()), ("lf-f-cn".into(), cn.to_string()), ("lf-f-id".into(), after(l, "ID:").unwrap_or_default())],
            raw: raw.clone(),
            values: vals(&[("fc", fc.to_string()), ("cn", cn.to_string())]),
            ..Default::default()
        };
        if let Some(c) = after(l, "Checksum:") {
            let ok = u8::from_str_radix(&c, 16).ok() == Some(encode_bytes(fc, cn).1);
            d.fields.push(("lf-chk-checksum".into(), c));
            d.checks.push(("lf-chk-checksum".into(), ok));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Paradox")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let mut d = decoded_bits(&encode_bytes(num(v, "fc"), num(v, "cn")).0)?;
        d.extend([0, 0, 0, 0]);
        Some(to_bytes(&d))
    }
    fn values_from_flipper(&self, data: &[u8]) -> Option<Values> {
        if data.len() != 6 {
            return None;
        }
        let d = from_bytes(data);
        Some(vals(&[("fc", to_num(&d[10..18]).to_string()), ("cn", to_num(&d[18..34]).to_string())]))
    }
    fn values_from_blocks(&self, blocks: &[u32]) -> Option<Values> {
        values_from_raw(&to_bytes(&bits_of_blocks(blocks.get(..3)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Paradox - ID: 004209dea FC: 96 Card: 40426, Checksum: b2, Raw: 0f55555695596a6a9999a59a"
        let v = vals(&[("fc", "96".into()), ("cn", "40426".into())]);
        let e = Paradox.encode(&v).unwrap();
        assert_eq!(e.raw, "0f55555695596a6a9999a59a");
        assert_eq!(encode_bytes(96, 40426).1, 0xb2);
        assert_eq!(Paradox.values_from_blocks(&e.blocks).unwrap(), v);
        let f = Paradox.to_flipper(&v).unwrap();
        assert_eq!(f.len(), 6);
        assert_eq!(Paradox.values_from_flipper(&f).unwrap(), v);
        let d = Paradox.parse(&["[+] Paradox - ID: 004209dea FC: 96 Card: 40426, Checksum: b2, Raw: 0f55555695596a6a9999a59a".to_string()]).unwrap();
        assert_eq!(d.values, v);
        assert!(d.checks[0].1);
    }
}
