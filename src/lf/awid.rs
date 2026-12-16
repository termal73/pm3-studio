//! AWID (FSK2a RF/50, 96 bits). `getAWIDBits` de `cmdlfawid.c`.

use super::bits::*;
use super::*;

pub struct Awid;

const FIELDS: &[Field] = &[
    Field::new("fmt", "lf-f-fmt", FieldKind::Choice(&["26", "34", "37", "50"]), "--fmt", "26"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 65535), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 4294967295), "--cn", "0"),
];

/// (bits FC, bits CN) por longitud.
fn widths(fmt: u64) -> Option<(usize, usize)> {
    match fmt {
        26 => Some((8, 16)),
        34 => Some((8, 24)),
        37 => Some((13, 18)),
        50 => Some((16, 32)),
        _ => None,
    }
}

/// Los 66 bits sin paridad AWID (longitud + Wiegand con paridad).
pub fn pre_bits(fmt: u64, fc: u64, cn: u64) -> Result<Vec<u8>, String> {
    let (wf, wc) = widths(fmt).ok_or_else(|| crate::tr!("lf-err-choice"))?;
    if fc >= 1 << wf {
        return Err(crate::tr!("lf-err-range", min = "0", max = ((1u64 << wf) - 1).to_string()));
    }
    if cn >= 1 << wc {
        return Err(crate::tr!("lf-err-range", min = "0", max = ((1u64 << wc) - 1).to_string()));
    }
    let mut pre = vec![0u8; 66];
    put(&mut pre, 0, &num_bits(fmt, 8));
    let mut w = num_bits(fc, wf);
    w.extend(num_bits(cn, wc));
    let wp = wiegand_add_parity(&w);
    put(&mut pre, 8, &wp);
    Ok(pre)
}

pub fn encode_bits(fmt: u64, fc: u64, cn: u64) -> Result<Vec<u8>, String> {
    let pre = pre_bits(fmt, fc, cn)?;
    let mut out = vec![0u8; 8];
    out[7] = 1;
    out.extend(add_parity(&pre, 66, 4, 1));
    Ok(out)
}

/// Valores desde los 66 bits sin paridad.
fn values_from_pre(pre: &[u8]) -> Option<Values> {
    let fmt = to_num(&pre[..8]);
    let (wf, wc) = widths(fmt)?;
    let fc = to_num(&pre[9..9 + wf]);
    let cn = to_num(&pre[9 + wf..9 + wf + wc]);
    // Comprueba la paridad Wiegand reconstruyendo.
    let again = pre_bits(fmt, fc, cn).ok()?;
    (again[..66] == pre[..66]).then(|| vals(&[("fmt", fmt.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]))
}

impl LfProtocol for Awid {
    fn prefix(&self) -> &'static str {
        "lf awid"
    }
    fn name(&self) -> &'static str {
        "AWID"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-awid"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let b = encode_bits(num(v, "fmt"), num(v, "fc"), num(v, "cn"))?;
        let mut printed = vec![("lf-p-fc-cn".to_string(), format!("{}:{}", num(v, "fc"), num(v, "cn")))];
        if num(v, "fmt") == 26 {
            let m = wiegand::pack(wiegand::find("H10301").unwrap(), &wiegand::Card { fc: num(v, "fc"), cn: num(v, "cn"), ..Default::default() })?;
            printed.push(("lf-p-wiegand".into(), format!("{:x}", m.v)));
        }
        Ok(Encoded { raw: hex(&to_bytes(&b)).to_lowercase(), blocks: blocks_of(&b), printed })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "AWID - len:")?;
        let fmt = after_num(l, "len:")?;
        let fc = after_num(l, "FC:")?;
        let cn = after_num(l, "Card:")?;
        let mut d = Decoded {
            id: format!("{fc}:{cn}"),
            fields: vec![("lf-f-fmt".into(), fmt.to_string()), ("lf-f-fc".into(), fc.to_string()), ("lf-f-cn".into(), cn.to_string())],
            raw: after(l, "Raw:"),
            values: vals(&[("fmt", fmt.to_string()), ("fc", fc.to_string()), ("cn", cn.to_string())]),
            ..Default::default()
        };
        if let Some(w) = after(l, "Wiegand:") {
            d.fields.push(("lf-p-wiegand".into(), w));
        }
        d.printed.push(("lf-p-printed-awid".into(), cn.to_string()));
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("AWID")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let pre = pre_bits(num(v, "fmt"), num(v, "fc"), num(v, "cn")).ok()?;
        Some(to_bytes(&pre))
    }
    fn values_from_flipper(&self, data: &[u8]) -> Option<Values> {
        (data.len() == 9).then(|| values_from_pre(&from_bytes(data)[..66]))?
    }
    fn values_from_blocks(&self, blocks: &[u32]) -> Option<Values> {
        let b = bits_of_blocks(blocks.get(..3)?);
        if to_num(&b[..8]) != 1 {
            return None;
        }
        let pre = remove_parity(&b[8..96], 4, 1)?;
        values_from_pre(&pre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: "AWID - len: 50 FC: 2001 Card: 13371337 - Wiegand: 20fa201980f92, Raw: 0128b12eb1811d7117e22111"
        let e = Awid.encode(&vals(&[("fmt", "50".into()), ("fc", "2001".into()), ("cn", "13371337".into())])).unwrap();
        assert_eq!(e.raw, "0128b12eb1811d7117e22111");
        // "AWID - len: 26 FC: 224 Card: 1337 - Wiegand: 3c00a73"
        let v = vals(&[("fmt", "26".into()), ("fc", "224".into()), ("cn", "1337".into())]);
        let e = Awid.encode(&v).unwrap();
        assert!(e.printed.iter().any(|(_, x)| x == "3c00a73"));
        assert_eq!(Awid.values_from_blocks(&e.blocks).unwrap(), v);
        // Flipper ida y vuelta.
        let f = Awid.to_flipper(&v).unwrap();
        assert_eq!(f.len(), crate::flipper::rfid::data_size("AWID").unwrap());
        assert_eq!(Awid.values_from_flipper(&f).unwrap(), v);
        let lines = vec!["[+] AWID - len: 26 FC: 224 Card: 1337 - Wiegand: 3c00a73, Raw: 2004800000000000000000".to_string()];
        let d = Awid.parse(&lines).unwrap();
        assert_eq!(d.values, v);
        assert!(Awid.encode(&vals(&[("fmt", "26".into()), ("fc", "256".into()), ("cn", "1".into())])).is_err());
    }
}
