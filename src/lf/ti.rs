//! TI / TIRIS (134,2 kHz, HDX). Lectura con `lf ti reader`; escritura solo en
//! etiquetas de lectura/escritura con `lf ti write --raw [--crc]`. Sin T5577.

use super::*;

pub struct Ti;

const FIELDS: &[Field] = &[Field::new("raw", "lf-f-raw", FieldKind::Hex(1, 8), "--raw", ""), Field::new("crc", "lf-f-crc", FieldKind::Hex(0, 2), "--crc", "")];

impl LfProtocol for Ti {
    fn prefix(&self) -> &'static str {
        "lf ti"
    }
    fn name(&self) -> &'static str {
        "TI / TIRIS"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["TIRIS", "Texas Instruments", "HDX"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-ti"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Hdx
    }
    fn freq_khz(&self) -> u32 {
        134
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        Ok(Encoded { raw: v.get("raw").cloned().unwrap_or_default(), blocks: vec![], printed: vec![] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Tag data =")?;
        let data = after(l, "Tag data =")?;
        let crc = l.split('[').nth(1).and_then(|x| x.split(']').next()).map(str::to_string);
        let rw = line_with(lines, "Rewriteable TI tag").is_some();
        let mut d = Decoded {
            id: data.clone(),
            fields: vec![("lf-f-raw".into(), data.clone()), ("lf-f-ti-kind".into(), crate::tr!(if rw { "lf-ti-rw" } else { "lf-ti-ro" }))],
            raw: Some(data.clone()),
            values: vals(&[("raw", data), ("crc", String::new())]),
            ..Default::default()
        };
        if let Some(c) = crc {
            d.fields.push(("lf-f-crc".into(), c));
        }
        if let Some(ok) = status_ok(l) {
            d.checks.push(("lf-chk-crc".into(), ok));
        }
        Some(d)
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-ti", "lf-note-134"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        let lines: Vec<String> = ["[=] Rewriteable TI tag detected.", "[=] Tag data = 0000000012345678  [ABCD] ( ok )"].iter().map(|s| s.to_string()).collect();
        let d = Ti.parse(&lines).unwrap();
        assert_eq!(d.values["raw"], "0000000012345678");
        assert!(d.checks[0].1);
    }
}
