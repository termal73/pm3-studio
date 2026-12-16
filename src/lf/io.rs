//! ioProx / Kantech XSF (FSK2a RF/64, 64 bits). `getIOProxBits` de `cmdlfio.c`.

use super::bits::*;
use super::*;

pub struct Io;

const FIELDS: &[Field] = &[
    Field::new("vn", "lf-f-version", FieldKind::Dec(0, 255), "--vn", "1"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 255), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 65535), "--cn", "0"),
];

pub fn encode_bits(vn: u64, fc: u64, cn: u64) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    let mut pos = 9;
    for byte in [0xF0, fc, vn, (cn >> 8) & 0xFF, cn & 0xFF] {
        put(&mut b, pos, &num_bits(byte, 8));
        pos += 8;
        b[pos] = 1;
        pos += 1;
    }
    let crc: u64 = (1..6).map(|i| to_num(&b[9 * i..9 * i + 8])).sum::<u64>() & 0xFF;
    put(&mut b, pos, &num_bits(0xFF - crc, 8));
    pos += 8;
    b[pos] = 1;
    b[pos + 1] = 1;
    b
}

/// `XSF(VV)FF:CCCCC`, como lo imprimen el cliente y los llaveros Kantech.
pub fn xsf(vn: u64, fc: u64, cn: u64) -> String {
    format!("XSF({vn:02}){fc:02}:{cn:05}")
}

/// Lee `XSF(01)65:01337`.
pub fn parse_xsf(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().strip_prefix("XSF(")?;
    let (vn, rest) = s.split_once(')')?;
    let (fc, cn) = rest.split_once(':')?;
    Some((vn.parse().ok()?, fc.parse().ok()?, cn.trim_end_matches(',').parse().ok()?))
}

impl LfProtocol for Io {
    fn prefix(&self) -> &'static str {
        "lf io"
    }
    fn name(&self) -> &'static str {
        "ioProx"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Kantech", "XSF"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-io"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = encode_bits(num(v, "vn"), num(v, "fc"), num(v, "cn"));
        Ok(Encoded { raw: hex(&to_bytes(&b)).to_lowercase(), blocks: blocks_of(&b), printed: vec![("lf-p-xsf".into(), xsf(num(v, "vn"), num(v, "fc"), num(v, "cn")))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "IO Prox - XSF")?;
        let x = l[l.find("XSF")?..].split(',').next()?.to_string();
        let (vn, fc, cn) = parse_xsf(&x)?;
        let mut d = Decoded {
            id: x.clone(),
            fields: vec![("lf-f-version".into(), vn.to_string()), ("lf-f-fc".into(), fc.to_string()), ("lf-f-cn".into(), cn.to_string())],
            raw: after(l, "Raw:"),
            values: vals(&[("vn", vn.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]),
            printed: vec![("lf-p-xsf".into(), x)],
            ..Default::default()
        };
        if let Some(ok) = status_ok(l) {
            d.checks.push(("lf-chk-checksum".into(), ok));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("IoProxXSF")
    }
    /// Flipper: `[FC, versión, CN alto, CN bajo]`.
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let cn = num(v, "cn");
        Some(vec![num(v, "fc") as u8, num(v, "vn") as u8, (cn >> 8) as u8, cn as u8])
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 4).then(|| vals(&[("vn", d[1].to_string()), ("fc", d[0].to_string()), ("cn", (((d[2] as u16) << 8) | d[3] as u16).to_string())]))
    }
    fn values_from_blocks(&self, blocks: &[u32]) -> Option<Values> {
        let b = bits_of_blocks(blocks.get(..2)?);
        let vn = to_num(&b[27..35]);
        let fc = to_num(&b[18..26]);
        let cn = (to_num(&b[36..44]) << 8) | to_num(&b[45..53]);
        (encode_bits(vn, fc, cn) == b).then(|| vals(&[("vn", vn.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "IO Prox - XSF(01)01:01337, Raw: 007840603059cf3f ( ok )"
        let v = vals(&[("vn", "1".into()), ("fc", "1".into()), ("cn", "1337".into())]);
        let e = Io.encode(&v).unwrap();
        assert_eq!(e.raw, "007840603059cf3f");
        assert_eq!(Io.values_from_blocks(&e.blocks).unwrap(), v);
        let d = Io.parse(&["[+] IO Prox - XSF(01)01:01337, Raw: 007840603059cf3f ( ok )".to_string()]).unwrap();
        assert_eq!(d.values, v);
        assert_eq!(d.checks, vec![("lf-chk-checksum".to_string(), true)]);
        assert_eq!(parse_xsf("XSF(01)65:01337"), Some((1, 65, 1337)));
        assert_eq!(Io.values_from_flipper(&Io.to_flipper(&v).unwrap()).unwrap(), v);
    }
}
