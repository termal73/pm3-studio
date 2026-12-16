//! COTAG (132 kHz, solo lectura). `lf cotag demod/reader`; el cliente no
//! clona ni emula COTAG.

use super::*;

pub struct Cotag;

impl LfProtocol for Cotag {
    fn prefix(&self) -> &'static str {
        "lf cotag"
    }
    fn name(&self) -> &'static str {
        "COTAG"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-cotag"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Other
    }
    fn freq_khz(&self) -> u32 {
        132
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "COTAG - Card number")?;
        let cn = after_num(l, "Card number")?;
        Some(Decoded { id: cn.to_string(), fields: vec![("lf-f-cn".into(), format!("{cn} (0x{cn:06X})"))], ..Default::default() })
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-cotag", "lf-note-134"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        let d = Cotag.parse(&["[+] COTAG - Card number 1234  ( 0x0004D2 )".to_string()]).unwrap();
        assert_eq!(d.id, "1234");
    }
}
