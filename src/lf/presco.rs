//! Presco (ASK/Manchester RF/32, 128 bits). `cmdlfpresco.c`.

use super::*;

pub struct Presco;

const FIELDS: &[Field] = &[Field::new("code", "lf-f-fullcode", FieldKind::Hex(0, 4), "-c", ""), Field::new("digits", "lf-f-presco-digits", FieldKind::Text(0), "-d", "")];

/// `getWiegandFromPrintedPresco`: dígitos en base 12 (`*` = 10, `#` = 11).
pub fn from_printed(s: &str) -> Option<u32> {
    let mut full: u32 = 0;
    let n = s.chars().count();
    for (i, c) in s.chars().enumerate() {
        let val = match c {
            '*' => 10,
            '#' => 11,
            '0'..='9' => c as u32 - '0' as u32,
            _ => return None,
        };
        full = full.wrapping_add(val);
        if i + 1 < n {
            full = full.wrapping_mul(12);
        }
    }
    Some(full)
}

fn full(v: &Values) -> Result<u32, String> {
    match v.get("digits").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(d) => from_printed(d).ok_or_else(|| crate::tr!("lf-err-presco")),
        None => Ok(hexv(v, "code").iter().fold(0u32, |a, x| (a << 8) | *x as u32)),
    }
}

impl LfProtocol for Presco {
    fn prefix(&self) -> &'static str {
        "lf presco"
    }
    fn name(&self) -> &'static str {
        "Presco"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-presco"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let f = full(v)?;
        let blocks = vec![0x10D0_0000, 0, 0, f];
        Ok(Encoded { raw: blocks_hex(&blocks), blocks, printed: vec![("lf-p-site-user".into(), format!("{} · {}", f >> 24, f & 0xFFFF)), ("lf-f-fullcode".into(), format!("{f:08X}"))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Presco Site code:")?;
        let site = after_num(l, "Site code:")?;
        let user = after_num(l, "User code:")?;
        let f = after(l, "Full code:")?;
        Some(Decoded {
            id: f.clone(),
            fields: vec![("lf-f-site".into(), site.to_string()), ("lf-f-user".into(), user.to_string()), ("lf-f-fullcode".into(), f.clone())],
            raw: after(l, "Raw:"),
            values: vals(&[("code", f), ("digits", String::new())]),
            ..Default::default()
        })
    }
    fn args(&self, v: &Values) -> String {
        match v.get("digits").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            Some(d) => format!("-d {d}"),
            None => format!("-c {}", v.get("code").cloned().unwrap_or_default()),
        }
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        (b.len() >= 4 && b[..3] == [0x10D0_0000, 0, 0]).then(|| vals(&[("code", format!("{:08X}", b[3])), ("digits", String::new())]))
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
        // pm3_tests.sh: "Presco Site code: 30 User code: 8665 Full code: 1E8021D9 Raw: 10D0000000000000000000001E8021D9"
        let v = vals(&[("code", "1E8021D9".into()), ("digits", String::new())]);
        let e = Presco.encode(&v).unwrap();
        assert_eq!(e.raw, "10D0000000000000000000001E8021D9");
        assert_eq!(e.printed[0].1, "30 · 8665");
        assert_eq!(Presco.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(from_printed("1"), Some(1));
        assert_eq!(from_printed("1#"), Some(23));
        assert_eq!(Presco.args(&vals(&[("digits", "123456789".into())])), "-d 123456789");
    }
}
