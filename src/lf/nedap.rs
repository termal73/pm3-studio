//! NEDAP (Biphase RF/64, 64 o 128 bits). `NedapGen` de `cmdlfnedap.c`.

use super::bits::*;
use super::*;

pub struct Nedap;

const FIELDS: &[Field] = &[
    Field::new("st", "lf-f-subtype", FieldKind::Dec(0, 15), "--st", "5"),
    Field::new("cc", "lf-f-customer", FieldKind::Dec(0, 4095), "--cc", "0"),
    Field::new("id", "lf-f-id", FieldKind::Dec(0, 99_999), "--id", "0"),
    Field::new("long", "lf-f-long", FieldKind::Flag, "--long", "0"),
];

const T: [u8; 10] = [8, 2, 1, 12, 4, 5, 10, 13, 0, 9];

fn is_even_64_63(d: &[u8]) -> u8 {
    let ones: u32 = d[..7].iter().map(|b| b.count_ones()).sum::<u32>() + (d[7] & 0xFE).count_ones();
    (ones & 1) as u8
}

pub fn generate(st: u8, cc: u16, id: u32, long: bool) -> Vec<u8> {
    let r = [id / 10000, (id % 10000) / 1000, (id % 1000) / 100, (id % 100) / 10, id % 10].map(|x| x as u8);
    let c1 = r[0];
    let c2 = (c1 + 1 + r[1]) % 10;
    let c3 = (c2 + 1 + r[2]) % 10;
    let c4 = (c3 + 1 + r[3]) % 10;
    let c5 = (c4 + 1 + r[4]) % 10;
    let mut b = [0u8; 7];
    b[0] = 0xC0 | (st & 0x0F);
    b[1] = ((cc & 0x0FF0) >> 4) as u8;
    b[2] = (((cc & 0xF) << 4) as u8) | T[c1 as usize];
    b[3] = (T[c2 as usize] << 4) | T[c3 as usize];
    b[4] = (T[c4 as usize] << 4) | T[c5 as usize];
    let crc = crc16_ccitt(&b[..5], 0);
    b[6] = (((crc & 0xF) << 4) as u8) | (b[4] & 0x0F);
    b[5] = ((crc & 0xF0) as u8) | ((b[4] & 0xF0) >> 4);
    b[4] = (((crc & 0x0F00) >> 4) as u8) | (b[3] & 0x0F);
    b[3] = (((crc & 0xF000) >> 8) as u8) | ((b[3] & 0xF0) >> 4);
    let mut data = vec![0u8; if long { 16 } else { 8 }];
    let mut carry = 0;
    for i in 0..7 {
        let tmp = b[6 - i];
        data[7 - i] = ((tmp & 0x7F) << 1) | carry;
        carry = (tmp & 0x80) >> 7;
    }
    data[0] = 0xFE | carry;
    data[7] |= is_even_64_63(&data[..8]);
    if long {
        let id0 = r[0];
        let id1 = (r[1] << 4) | r[2];
        let id2 = (r[3] << 4) | r[4];
        data[8] = id2 >> 1;
        data[9] = ((id2 & 1) << 7) | (id1 >> 2);
        data[10] = ((id1 & 3) << 6) | (id0 >> 3);
        data[11] = ((id0 & 7) << 5) | (0x71 >> 4);
        data[12] = ((0x71 & 0x0F) << 4) | (0x40 >> 5);
        data[13] = (0x40 & 0x1F) << 3;
        data[14] = 0;
        data[15] = 0;
        let p = is_even_64_63(&data[8..16]);
        data[15] |= p;
    }
    data
}

/// Inverso de `generate` para los 8 primeros bytes: (subtipo, cliente, ID).
pub fn decode(data: &[u8]) -> Option<(u8, u16, u32)> {
    if data.len() < 8 || data[0] & 0xFE != 0xFE {
        return None;
    }
    let b: Vec<u8> = (0..7).map(|j| ((data[j] & 1) << 7) | (data[j + 1] >> 1)).collect();
    let ob3 = ((b[3] & 0xF) << 4) | (b[4] & 0xF);
    let ob4 = ((b[5] & 0xF) << 4) | (b[6] & 0xF);
    let inv = |n: u8| T.iter().position(|t| *t == n).map(|p| p as u8);
    let c = [inv(b[2] & 0xF)?, inv(ob3 >> 4)?, inv(ob3 & 0xF)?, inv(ob4 >> 4)?, inv(ob4 & 0xF)?];
    let mut id = c[0] as u32;
    for k in 1..5 {
        id = id * 10 + ((c[k] as u32 + 20 - c[k - 1] as u32 - 1) % 10);
    }
    let st = b[0] & 0xF;
    let cc = ((b[1] as u16) << 4) | (b[2] >> 4) as u16;
    (generate(st, cc, id, false)[..] == data[..8]).then_some((st, cc, id))
}

impl LfProtocol for Nedap {
    fn prefix(&self) -> &'static str {
        "lf nedap"
    }
    fn name(&self) -> &'static str {
        "NEDAP"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-nedap"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Biphase
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let d = generate(num(v, "st") as u8, num(v, "cc") as u16, num(v, "id") as u32, v.get("long").is_some_and(|x| x == "1"));
        Ok(Encoded { raw: hex(&d), blocks: blocks_of(&from_bytes(&d)), printed: vec![("lf-f-customer".into(), format!("{} / 0x{:03X}", num(v, "cc"), num(v, "cc")))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "NEDAP (")?;
        let long = l.contains("(128b)");
        let id = after_num(l, "ID:")?;
        let st = after_num(l, "subtype:")?;
        let cc = after_num(l, "customer code:")?;
        let raw = after(l, "Raw:");
        let mut d = Decoded {
            id: format!("{id:05}"),
            fields: vec![("lf-f-id".into(), format!("{id:05}")), ("lf-f-subtype".into(), st.to_string()), ("lf-f-customer".into(), format!("{cc} / 0x{cc:03X}"))],
            raw: raw.clone(),
            values: vals(&[("st", st.to_string()), ("cc", cc.to_string()), ("id", id.to_string()), ("long", if long { "1" } else { "0" }.into())]),
            ..Default::default()
        };
        if let Some(r) = raw.as_deref().and_then(parse_hex) {
            d.checks.push(("lf-chk-crc".into(), r == generate(st as u8, cc as u16, id as u32, long)));
        }
        Some(d)
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bytes = to_bytes(&bits_of_blocks(b.get(..2)?));
        let (st, cc, id) = decode(&bytes)?;
        let long = b.len() >= 4 && to_bytes(&bits_of_blocks(&b[..4])) == generate(st, cc, id, true);
        Some(vals(&[("st", st.to_string()), ("cc", cc.to_string()), ("id", id.to_string()), ("long", if long { "1" } else { "0" }.into())]))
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
        // pm3_tests.sh: "NEDAP (64b) - ID: 12345 subtype: 1 customer code: 291 / 0x123 Raw: FF82246508209953"
        let v = vals(&[("st", "1".into()), ("cc", "291".into()), ("id", "12345".into()), ("long", "0".into())]);
        let e = Nedap.encode(&v).unwrap();
        assert_eq!(e.raw, "FF82246508209953");
        let d = Nedap.parse(&["[+] NEDAP (64b) - ID: 12345 subtype: 1 customer code: 291 / 0x123 Raw: FF82246508209953".to_string()]).unwrap();
        assert_eq!(d.values, v);
        assert!(d.checks[0].1);
        assert_eq!(generate(1, 291, 12345, true).len(), 16);
        assert_eq!(Nedap.values_from_blocks(&e.blocks).unwrap(), v);
        let lv = vals(&[("st", "5".into()), ("cc", "4095".into()), ("id", "99999".into()), ("long", "1".into())]);
        assert_eq!(Nedap.values_from_blocks(&Nedap.encode(&lv).unwrap().blocks).unwrap(), lv);
    }
}
