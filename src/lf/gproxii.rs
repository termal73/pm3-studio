//! Guardall G-Prox II (Biphase RF/64, 96 bits). `getGuardBits` de `cmdlfguard.c`.

use super::bits::*;
use super::*;

pub struct GProxII;

const FIELDS: &[Field] = &[
    Field::new("xor", "lf-f-xor", FieldKind::Dec(0, 255), "--xor", "0"),
    Field::new("fmt", "lf-f-fmt", FieldKind::Choice(&["26", "36"]), "--fmt", "26"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 16383), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 1_048_575), "--cn", "0"),
];

pub fn encode_bits(xor: u8, fmt: u64, fc: u64, cn: u64) -> Result<Vec<u8>, String> {
    let (wf, wc) = match fmt {
        26 => (8, 16),
        36 => (14, 20),
        _ => return Err(crate::tr!("lf-err-choice")),
    };
    if fc >= 1 << wf || cn >= 1 << wc {
        return Err(crate::tr!("lf-err-range", min = "0", max = format!("{}/{}", (1u64 << wf) - 1, (1u64 << wc) - 1)));
    }
    let mut w = num_bits(fc, wf);
    w.extend(num_bits(cn, wc));
    let mut pre = wiegand_add_parity(&w);
    pre.resize(40, 0);
    let mut rb = [0u8; 12];
    rb[0] = xor;
    rb[1] = (fmt << 2) as u8;
    rb[2] = 1;
    for i in 0..5 {
        rb[i + 4] = to_num(&pre[i * 8..i * 8 + 8]) as u8;
    }
    for b in rb.iter_mut().skip(1) {
        *b ^= xor;
    }
    let lsbf: Vec<u8> = rb.iter().flat_map(|b| num_bits_lsbf(*b as u64, 8)).collect();
    let mut out = vec![1, 1, 1, 1, 1, 0];
    out.extend(add_parity(&lsbf, 72, 5, 3));
    out.truncate(96);
    Ok(out)
}

fn values_of(bits: &[u8]) -> Option<Values> {
    if bits[..6] != [1, 1, 1, 1, 1, 0] {
        return None;
    }
    let d = remove_parity(&bits[6..96], 5, 3)?;
    let xor = to_num_lsbf(&d[..8]) as u8;
    let p: Vec<u8> = (0..8).map(|i| to_num_lsbf(&d[8 + i * 8..16 + i * 8]) as u8 ^ xor).collect();
    let fmt = p[0] >> 2;
    let (fc, cn) = match fmt {
        36 => ((((p[3] & 0x7F) as u64) << 7) | (p[4] >> 1) as u64, (((p[4] & 1) as u64) << 19) | ((p[5] as u64) << 11) | ((p[6] as u64) << 3) | ((p[7] & 0xE0) >> 5) as u64),
        26 => ((((p[3] & 0x7F) as u64) << 1) | (p[4] >> 7) as u64, (((p[4] & 0x7F) as u64) << 9) | ((p[5] as u64) << 1) | (p[6] >> 7) as u64),
        _ => return None,
    };
    let v = vals(&[("xor", xor.to_string()), ("fmt", fmt.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]);
    (encode_bits(xor, fmt as u64, fc, cn).ok()? == bits[..96]).then_some(v)
}

impl LfProtocol for GProxII {
    fn prefix(&self) -> &'static str {
        "lf gproxii"
    }
    fn name(&self) -> &'static str {
        "G-Prox II (Guardall)"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Guardall", "GProx", "G-Prox"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-gproxii"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Biphase
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = encode_bits(num(v, "xor") as u8, num(v, "fmt"), num(v, "fc"), num(v, "cn"))?;
        Ok(Encoded { raw: hex(&to_bytes(&b)).to_lowercase(), blocks: blocks_of(&b), printed: vec![("lf-p-fc-cn".into(), format!("{}:{}", num(v, "fc"), num(v, "cn")))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "G-Prox-II - Len:")?;
        let fmt = after_num(l, "Len:")?;
        let fc = after_num(l, "FC:")?;
        let cn = after_num(l, "Card:")?;
        let xor = after_num(l, "xor:")?;
        Some(Decoded {
            id: format!("{fc}:{cn}"),
            fields: vec![("lf-f-fmt".into(), fmt.to_string()), ("lf-f-fc".into(), fc.to_string()), ("lf-f-cn".into(), cn.to_string()), ("lf-f-xor".into(), xor.to_string())],
            raw: after(l, "Raw:"),
            values: vals(&[("xor", xor.to_string()), ("fmt", fmt.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]),
            ..Default::default()
        })
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("GProxII")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(to_bytes(&encode_bits(num(v, "xor") as u8, num(v, "fmt"), num(v, "fc"), num(v, "cn")).ok()?))
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 12).then(|| values_of(&from_bytes(d)))?
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        values_of(&bits_of_blocks(b.get(..3)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "G-Prox-II - Len: 26 FC: 123 Card: 11223 xor: 102, Raw: f98c7038c63356c7ac26398c"
        let v = vals(&[("xor", "102".into()), ("fmt", "26".into()), ("fc", "123".into()), ("cn", "11223".into())]);
        let e = GProxII.encode(&v).unwrap();
        assert_eq!(e.raw, "f98c7038c63356c7ac26398c");
        assert_eq!(GProxII.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(GProxII.values_from_flipper(&GProxII.to_flipper(&v).unwrap()).unwrap(), v);
        let v36 = vals(&[("xor", "7".into()), ("fmt", "36".into()), ("fc", "9999".into()), ("cn", "654321".into())]);
        assert_eq!(GProxII.values_from_blocks(&GProxII.encode(&v36).unwrap().blocks).unwrap(), v36);
    }
}
