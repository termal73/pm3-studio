//! HID Prox (FSK2a RF/50). Formatos Wiegand del cliente (`wiegand.rs`), la
//! cabecera de longitud y la trama Manchester con preámbulo 0x1D.

use super::bits::*;
use super::wiegand::{self, Card, Msg};
use super::*;

pub struct Hid;

static FORMAT_NAMES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| wiegand::FORMATS.iter().map(|f| f.name).collect());

fn fields() -> &'static [Field] {
    static F: std::sync::LazyLock<Vec<Field>> = std::sync::LazyLock::new(|| {
        let names: &'static [&'static str] = Box::leak(FORMAT_NAMES.clone().into_boxed_slice());
        vec![
            Field::new("fmt", "lf-f-wiegand", FieldKind::Choice(names), "--wiegand", "H10301"),
            Field::new("fc", "lf-f-fc", FieldKind::Dec(0, u32::MAX as u64), "--fc", "0"),
            Field::new("cn", "lf-f-cn", FieldKind::Dec(0, u64::MAX >> 1), "--cn", "0"),
            Field::new("il", "lf-f-issue", FieldKind::Dec(0, u32::MAX as u64), "-i", "0"),
            Field::new("oem", "lf-f-oem", FieldKind::Dec(0, u32::MAX as u64), "--oem", "0"),
        ]
    });
    &F
}

pub fn card(v: &Values) -> Card {
    Card { fc: num(v, "fc"), cn: num(v, "cn"), il: num(v, "il"), oem: num(v, "oem") }
}

/// Mensaje Wiegand de los valores (formato + campos, o `raw` con cabecera).
pub fn message(v: &Values) -> Result<Msg, String> {
    if let Some(r) = v.get("raw").filter(|r| !r.is_empty()) {
        let n = u128::from_str_radix(r, 16).map_err(|_| crate::tr!("lf-err-hex"))?;
        return wiegand::from_header(n).ok_or_else(|| crate::tr!("lf-err-hid-raw"));
    }
    let f = wiegand::find(v.get("fmt").map(String::as_str).unwrap_or("H10301")).ok_or_else(|| crate::tr!("lf-err-choice"))?;
    wiegand::pack(f, &card(v))
}

/// Trama corta (hasta 44 bits con cabecera): 0x1D + Manchester (1 → 10, 0 → 01).
pub fn frame(header_value: u128) -> Option<Vec<u8>> {
    if header_value >> 44 != 0 {
        return None;
    }
    let mut b = num_bits(0x1D, 8);
    for i in (0..44).rev() {
        if (header_value >> i) & 1 == 1 {
            b.extend([1, 0]);
        } else {
            b.extend([0, 1]);
        }
    }
    Some(b)
}

pub fn unframe(b: &[u8]) -> Option<u128> {
    if b.len() < 96 || to_num(&b[..8]) != 0x1D {
        return None;
    }
    let mut v = 0u128;
    for i in 0..44 {
        v = (v << 1)
            | match (b[8 + 2 * i], b[9 + 2 * i]) {
                (1, 0) => 1,
                (0, 1) => 0,
                _ => return None,
            };
    }
    Some(v)
}

/// Valores desde un mensaje: el primer formato de esa longitud con paridad correcta.
pub fn values_of(m: &Msg) -> Values {
    let raw = wiegand::header_hex(m).unwrap_or_default();
    match wiegand::decode_all(m).into_iter().find(|(_, _, ok)| *ok) {
        Some((f, c, _)) => vals(&[("fmt", f.name.into()), ("fc", c.fc.to_string()), ("cn", c.cn.to_string()), ("il", c.il.to_string()), ("oem", c.oem.to_string()), ("raw", String::new())]),
        None => vals(&[("fmt", String::new()), ("fc", "0".into()), ("cn", "0".into()), ("il", "0".into()), ("oem", "0".into()), ("raw", raw)]),
    }
}

impl LfProtocol for Hid {
    fn prefix(&self) -> &'static str {
        "lf hid"
    }
    fn name(&self) -> &'static str {
        "HID Prox"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["H10301", "ProxCard", "Wiegand", "Corporate 1000", "26-bit"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-hid"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Fsk
    }
    fn fields(&self) -> &'static [Field] {
        fields()
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let m = message(v)?;
        let h = wiegand::with_header(&m).ok_or_else(|| crate::tr!("lf-err-hid-raw"))?;
        let blocks = frame(h).map(|b| blocks_of(&b)).unwrap_or_default();
        let mut printed = vec![("lf-p-wiegand-bin".into(), m.bin()), ("lf-p-wiegand".into(), m.hex())];
        if v.get("fmt").is_some_and(|f| f == "H10301") {
            printed.push(("lf-p-fc-cn".into(), format!("{:03}:{:05}", num(v, "fc"), num(v, "cn"))));
        }
        Ok(Encoded { raw: format!("{h:X}"), blocks, printed })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let raw_line = line_with(lines, "raw:")?;
        let raw = after(raw_line, "raw:")?;
        let n = u128::from_str_radix(&raw, 16).ok()?;
        let m = wiegand::from_header(n)?;
        let mut d = Decoded { raw: Some(raw.trim_start_matches('0').to_uppercase()), ..Default::default() };
        // Líneas "[H10301  ] HID H10301 26-bit   FC: 118  CN: 1603  parity ( ok )".
        let mut first_ok = None;
        for l in lines.iter().filter(|l| l.contains("] ") && l.contains('[')) {
            let Some(name) = l.split('[').nth(1).and_then(|x| x.split(']').next()).map(str::trim) else { continue };
            let Some(f) = wiegand::find(name) else { continue };
            let ok = status_ok(l).unwrap_or(true);
            if ok && first_ok.is_none() {
                first_ok = Some(f);
            }
        }
        let decoded = wiegand::decode_all(&m);
        let pick = first_ok.and_then(|f| decoded.iter().find(|(g, _, _)| g.name == f.name)).or_else(|| decoded.iter().find(|(_, _, ok)| *ok));
        d.fields.push(("lf-f-bits".into(), m.len.to_string()));
        if let Some((f, c, ok)) = pick {
            d.id = if f.fc { format!("{}:{}", c.fc, c.cn) } else { c.cn.to_string() };
            d.fields.push(("lf-f-wiegand".into(), format!("{} · {}", f.name, f.desc)));
            if f.fc {
                d.fields.push(("lf-f-fc".into(), c.fc.to_string()));
            }
            d.fields.push(("lf-f-cn".into(), c.cn.to_string()));
            if f.il {
                d.fields.push(("lf-f-issue".into(), c.il.to_string()));
            }
            if f.oem {
                d.fields.push(("lf-f-oem".into(), c.oem.to_string()));
            }
            if f.parity {
                d.checks.push(("lf-chk-parity".into(), *ok));
            }
        } else {
            d.id = m.hex();
        }
        d.values = values_of(&m);
        if let Some((f, c, _)) = pick {
            d.values = vals(&[("fmt", f.name.into()), ("fc", c.fc.to_string()), ("cn", c.cn.to_string()), ("il", c.il.to_string()), ("oem", c.oem.to_string()), ("raw", String::new())]);
        }
        d.printed.push(("lf-p-wiegand-bin".into(), m.bin()));
        Some(d)
    }
    fn args(&self, v: &Values) -> String {
        if let Some(r) = v.get("raw").filter(|r| !r.is_empty()) {
            return format!("--raw {r}");
        }
        let f = wiegand::find(v.get("fmt").map(String::as_str).unwrap_or("H10301"));
        let mut a = format!("--wiegand {}", f.map(|f| f.name).unwrap_or("H10301"));
        if let Some(f) = f {
            if f.fc {
                a += &format!(" --fc {}", num(v, "fc"));
            }
            if f.cn {
                a += &format!(" --cn {}", num(v, "cn"));
            }
            if f.il {
                a += &format!(" -i {}", num(v, "il"));
            }
            if f.oem {
                a += &format!(" --oem {}", num(v, "oem"));
            }
        }
        a
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("HIDProx")
    }
    fn flipper_type(&self, v: &Values) -> Option<&'static str> {
        if v.get("fmt").is_some_and(|f| f == "H10301") && v.get("raw").is_none_or(|r| r.is_empty()) {
            return Some("H10301");
        }
        let h = wiegand::with_header(&message(v).ok()?)?;
        Some(if h >> 44 == 0 { "HIDProx" } else { "HIDExt" })
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        match self.flipper_type(v)? {
            "H10301" => {
                let cn = num(v, "cn");
                Some(vec![num(v, "fc") as u8, (cn >> 8) as u8, cn as u8])
            }
            "HIDProx" => Some((wiegand::with_header(&message(v).ok()?)? << 4).to_be_bytes()[10..].to_vec()),
            _ => Some((wiegand::with_header(&message(v).ok()?)? << 4).to_be_bytes()[4..].to_vec()),
        }
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        self.values_from_flipper_typed("HIDProx", d)
    }
    fn values_from_flipper_typed(&self, key_type: &str, d: &[u8]) -> Option<Values> {
        match (key_type, d.len()) {
            ("H10301", 3) => Some(vals(&[("fmt", "H10301".into()), ("fc", d[0].to_string()), ("cn", u16::from_be_bytes([d[1], d[2]]).to_string()), ("il", "0".into()), ("oem", "0".into()), ("raw", String::new())])),
            ("HIDProx", 6) | ("HIDExt", 12) => {
                let v = d.iter().fold(0u128, |a, b| (a << 8) | *b as u128) >> 4;
                Some(values_of(&wiegand::from_header(v)?))
            }
            _ => None,
        }
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let h = unframe(&bits_of_blocks(b.get(..3)?))?;
        Some(values_of(&wiegand::from_header(h)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h10301(fc: u64, cn: u64) -> Values {
        vals(&[("fmt", "H10301".into()), ("fc", fc.to_string()), ("cn", cn.to_string()), ("il", "0".into()), ("oem", "0".into()), ("raw", String::new())])
    }

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: wiegand decode --raw 2006F623AE → FC 123 CN 4567
        let v = h10301(123, 4567);
        let e = Hid.encode(&v).unwrap();
        assert_eq!(e.raw, "2006F623AE");
        assert_eq!(Hid.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Hid.args(&v), "--wiegand H10301 --fc 123 --cn 4567");
        assert_eq!(Hid.flipper_type(&v), Some("H10301"));
        assert_eq!(Hid.values_from_flipper_typed("H10301", &Hid.to_flipper(&v).unwrap()).unwrap(), v);
        // HID demod: "FC: 118  CN: 1603"
        let lines: Vec<String> = ["[+] [H10301  ] HID H10301 26-bit                FC: 118  CN: 1603  parity ( ok )", "[=] raw: 000000000000002006ec0c86"].iter().map(|s| s.to_string()).collect();
        let d = Hid.parse(&lines).unwrap();
        assert_eq!(d.values, h10301(118, 1603));
        assert_eq!(d.checks, vec![("lf-chk-parity".to_string(), true)]);
        // C1k48s ("HID Corporate 1000 48-bit") por HIDExt/HIDProx.
        let c = vals(&[("fmt", "C1k48s".into()), ("fc", "42069".into()), ("cn", "42069".into()), ("il", "0".into()), ("oem", "0".into()), ("raw", String::new())]);
        let t = Hid.flipper_type(&c).unwrap();
        assert_eq!(Hid.values_from_flipper_typed(t, &Hid.to_flipper(&c).unwrap()).unwrap()["fc"], "42069");
    }
}
