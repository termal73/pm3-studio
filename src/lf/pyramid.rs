//! Farpointe / Pyramid (FSK2a RF/50, 128 bits). `getPyramidBits` de `cmdlfpyramid.c`.

use super::bits::*;
use super::*;

pub struct Pyramid;

const FIELDS: &[Field] = &[Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 255), "--fc", "0"), Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 65535), "--cn", "0")];

pub fn encode_bits(fc: u64, cn: u64) -> Vec<u8> {
    let mut pre = vec![0u8; 128];
    pre[79] = 1;
    let mut w = num_bits(fc, 8);
    w.extend(num_bits(cn, 16));
    put(&mut pre, 80, &wiegand_add_parity(&w));
    let mut out = vec![0u8; 8];
    out.extend(add_parity(&pre[8..], 102, 8, 1));
    out.truncate(120);
    let bytes: Vec<u8> = (0..13).map(|i| to_num(&out[16 + 8 * i..24 + 8 * i]) as u8).collect();
    out.extend(num_bits(crc8_maxim(&bytes) as u64, 8));
    out
}

impl LfProtocol for Pyramid {
    fn prefix(&self) -> &'static str {
        "lf pyramid"
    }
    fn name(&self) -> &'static str {
        "Farpointe / Pyramid"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Farpointe"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-pyramid"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = encode_bits(num(v, "fc"), num(v, "cn"));
        let w = wiegand::pack(wiegand::find("H10301").unwrap(), &wiegand::Card { fc: num(v, "fc"), cn: num(v, "cn"), ..Default::default() })?;
        Ok(Encoded { raw: hex(&to_bytes(&b)).to_lowercase(), blocks: blocks_of(&b), printed: vec![("lf-p-fc-cn".into(), format!("{}:{}", num(v, "fc"), num(v, "cn"))), ("lf-p-wiegand".into(), format!("{:x}", w.v))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Pyramid - len:")?;
        let len = after_num(l, "len:")?;
        let fc = after_num(l, "FC:");
        let cn = after_num(l, "Card:")?;
        let mut d = Decoded { id: format!("{}:{cn}", fc.unwrap_or(0)), raw: after(l, "Raw:"), ..Default::default() };
        d.fields.push(("lf-f-fmt".into(), len.to_string()));
        if let Some(fc) = fc {
            d.fields.push(("lf-f-fc".into(), fc.to_string()));
        }
        d.fields.push(("lf-f-cn".into(), cn.to_string()));
        if len == 26 {
            d.values = vals(&[("fc", fc.unwrap_or(0).to_string()), ("cn", cn.to_string())]);
        }
        if let Some(w) = after(l, "Wiegand:") {
            d.fields.push(("lf-p-wiegand".into(), w));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Pyramid")
    }
    /// Flipper: `[26, FC, CN alto, CN bajo]`.
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let cn = num(v, "cn");
        Some(vec![26, num(v, "fc") as u8, (cn >> 8) as u8, cn as u8])
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 4 && d[0] == 26).then(|| vals(&[("fc", d[1].to_string()), ("cn", u16::from_be_bytes([d[2], d[3]]).to_string())]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bits = bits_of_blocks(b.get(..4)?);
        let pre = remove_parity(&bits[8..120], 8, 1)?;
        // pre[i] corresponde a pre[8 + i] del cliente: la Wiegand empieza en 72.
        let fc = to_num(&pre[73..81]);
        let cn = to_num(&pre[81..97]);
        (encode_bits(fc, cn) == bits).then(|| vals(&[("fc", fc.to_string()), ("cn", cn.to_string())]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Pyramid - len: 26, FC: 123 Card: 11223 - Wiegand: 2f657ae, Raw: 00010101010101010101016eb35e5da4"
        let v = vals(&[("fc", "123".into()), ("cn", "11223".into())]);
        let e = Pyramid.encode(&v).unwrap();
        assert_eq!(e.raw, "00010101010101010101016eb35e5da4");
        assert_eq!(e.printed[1].1, "2f657ae");
        assert_eq!(Pyramid.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Pyramid.values_from_flipper(&Pyramid.to_flipper(&v).unwrap()).unwrap(), v);
        let d = Pyramid.parse(&["[+] Pyramid - len: 26, FC: 123 Card: 11223 - Wiegand: 2f657ae, Raw: 00010101010101010101016eb35e5da4".to_string()]).unwrap();
        assert_eq!(d.values, v);
    }
}
