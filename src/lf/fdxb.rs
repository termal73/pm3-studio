//! FDX-B / ISO 11784/85 (Biphase RF/32, 128 bits, 134,2 kHz).
//! `getFDXBBits` y `CmdFDXBdemodBI` de `cmdlffdxb.c`; la tabla de países es
//! `fdxbCountryMapping` del mismo fichero (da509461b).

use super::bits::*;
use super::*;

pub struct Fdxb;

const FIELDS: &[Field] = &[
    Field::new("country", "lf-f-country", FieldKind::Dec(0, 1023), "--country", "999"),
    Field::new("national", "lf-f-national", FieldKind::Dec(0, 274_877_906_943), "--national", "0"),
    Field::new("animal", "lf-f-animal", FieldKind::Flag, "--animal", "1"),
    Field::new("extended", "lf-f-extended", FieldKind::Hex(0, 3), "--extended", ""),
];

/// Trama de 128 bits.
pub fn encode_bits(national: u64, country: u16, animal: bool, ext: Option<u32>) -> Vec<u8> {
    let mut b = vec![1u8; 128];
    for x in b.iter_mut().take(10) {
        *x = 0;
    }
    put(&mut b, 66, &num_bits_lsbf(0, 7));
    put(&mut b, 74, &num_bits_lsbf(0, 7));
    b[81] = animal as u8;
    b[65] = ext.is_some() as u8;
    put(&mut b, 11, &num_bits_lsbf(national, 8));
    put(&mut b, 20, &num_bits_lsbf(national >> 8, 8));
    put(&mut b, 29, &num_bits_lsbf(national >> 16, 8));
    put(&mut b, 38, &num_bits_lsbf(national >> 24, 8));
    put(&mut b, 47, &num_bits_lsbf(national >> 32, 6));
    put(&mut b, 53, &num_bits_lsbf(country as u64, 2));
    put(&mut b, 56, &num_bits_lsbf(country as u64 >> 2, 8));
    let raw: Vec<u8> = (0..8).map(|i| to_num(&b[11 + i * 9..19 + i * 9]) as u8).collect();
    let crc = crc16_fdxb(&raw) as u64;
    put(&mut b, 83, &num_bits_lsbf(crc, 8));
    put(&mut b, 92, &num_bits_lsbf(crc >> 8, 8));
    let e = ext.unwrap_or(0) as u64;
    put(&mut b, 101, &num_bits_lsbf(e, 8));
    put(&mut b, 110, &num_bits_lsbf(e >> 8, 8));
    put(&mut b, 119, &num_bits_lsbf(e >> 16, 8));
    b
}

/// Los 13 grupos de datos (sin los bits de control) en orden de emisión.
fn stream(frame: &[u8]) -> Vec<u8> {
    (0..13).flat_map(|i| frame[11 + 9 * i..19 + 9 * i].to_vec()).collect()
}

/// Valores desde el flujo de 104 bits (8 bytes + CRC + 3 bytes extendidos).
fn values_from_stream(s: &[u8], check_crc: bool) -> Option<Values> {
    let national = to_num_lsbf(&s[0..38]);
    let country = to_num_lsbf(&s[38..48]);
    let has_ext = s[48] == 1;
    let animal = s[63] == 1;
    let ext = to_num_lsbf(&s[80..104]);
    if check_crc {
        let raw: Vec<u8> = (0..8).map(|i| to_num(&s[i * 8..i * 8 + 8]) as u8).collect();
        if to_num_lsbf(&s[64..80]) as u16 != crc16_fdxb(&raw) {
            return None;
        }
    }
    Some(vals(&[
        ("country", country.to_string()),
        ("national", national.to_string()),
        ("animal", if animal { "1" } else { "0" }.into()),
        ("extended", if has_ext { format!("{ext:06X}") } else { String::new() }),
    ]))
}

pub fn country_name(code: u16) -> Option<&'static str> {
    COUNTRIES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// `Bio-Thermo`: temperatura en el dato extendido.
pub fn temperature(ext: u32) -> Option<(f32, f32)> {
    let par = (ext & 0x100) >> 8;
    let t = ext & 0xFF;
    let calc = if t.count_ones() & 1 == 1 { 0 } else { 1 };
    (calc == par && ext & 0xE00 == 0).then(|| {
        let f = 74.0 + t as f32 * 0.2;
        (f, (f - 32.0) / 1.8)
    })
}

fn ext_of(v: &Values) -> Option<u32> {
    let b = hexv(v, "extended");
    (!b.is_empty()).then(|| b.iter().fold(0u32, |a, x| (a << 8) | *x as u32))
}

impl LfProtocol for Fdxb {
    fn prefix(&self) -> &'static str {
        "lf fdxb"
    }
    fn name(&self) -> &'static str {
        "FDX-B"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["ISO 11784", "ISO 11785", "animal", "mascota", "pet"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-fdxb"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Biphase
    }
    fn freq_khz(&self) -> u32 {
        134
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let country = num(v, "country") as u16;
        let b = encode_bits(num(v, "national"), country, v.get("animal").is_some_and(|a| a == "1"), ext_of(v));
        let mut printed = vec![("lf-p-animal-id".into(), format!("{:03}-{:012}", country, num(v, "national")))];
        if let Some(n) = country_name(country) {
            printed.push(("lf-f-country".into(), n.to_string()));
        }
        Ok(Encoded { raw: hex(&to_bytes(&stream(&b))), blocks: blocks_of(&b), printed })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Animal ID...")?;
        let id = after(l, "Animal ID")?;
        let (c, n) = id.split_once('-')?;
        let country: u16 = c.parse().ok()?;
        let national: u64 = n.parse().ok()?;
        let animal = line_with(lines, "Animal bit set?").is_some_and(|l| l.contains("True"));
        let ext = line_with(lines, "Data block?").filter(|l| l.contains("True")).and_then(|l| l.split("0x").nth(1)).and_then(|x| u32::from_str_radix(x.trim().trim_end_matches(')').trim(), 16).ok());
        let mut d = Decoded {
            id: id.clone(),
            fields: vec![("lf-f-country".into(), format!("{country:03} · {}", country_name(country).unwrap_or("?"))), ("lf-f-national".into(), format!("{national:012}"))],
            raw: line_with(lines, "Raw....").and_then(|l| l.split("Raw").nth(1)).map(|x| x.trim_start_matches(['.', ' ']).trim().to_string()),
            values: vals(&[("country", country.to_string()), ("national", national.to_string()), ("animal", if animal { "1" } else { "0" }.into()), ("extended", ext.map(|e| format!("{e:06X}")).unwrap_or_default())]),
            printed: vec![("lf-p-animal-id".into(), format!("{country:03}{national:012}"))],
            ..Default::default()
        };
        d.fields.push(("lf-f-animal".into(), if animal { crate::tr!("yes") } else { crate::tr!("no") }));
        if let Some(e) = ext {
            d.fields.push(("lf-f-extended".into(), format!("{e:06X}")));
            if let Some((f, c)) = temperature(e) {
                d.fields.push(("lf-f-temperature".into(), format!("{c:.1} °C / {f:.1} °F")));
            }
        }
        if let Some(l) = line_with(lines, "CRC-16")
            && let Some(ok) = status_ok(l) {
                d.checks.push(("lf-chk-crc".into(), ok));
            }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("FDX-B")
    }
    /// Flipper guarda los 8 bytes de datos y los 3 extendidos tal como se emiten.
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let s = stream(&encode_bits(num(v, "national"), num(v, "country") as u16, v.get("animal").is_some_and(|a| a == "1"), ext_of(v)));
        let mut d = to_bytes(&s[..64]);
        d.extend(to_bytes(&s[80..104]));
        Some(d)
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        if d.len() != 11 {
            return None;
        }
        let mut s = from_bytes(&d[..8]);
        s.extend(vec![0u8; 16]);
        s.extend(from_bytes(&d[8..]));
        values_from_stream(&s, false)
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let frame = bits_of_blocks(b.get(..4)?);
        if frame[..11] != [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] {
            return None;
        }
        values_from_stream(&stream(&frame), true)
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-134"]
    }
}

include!("fdxb_countries.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_flipper() {
        // pm3_tests.sh: "lf fdxb clone --country 999 --national 112233 --animal" → "Animal ID......... 999-000000112233"
        let v = vals(&[("country", "999".into()), ("national", "112233".into()), ("animal", "1".into()), ("extended", String::new())]);
        let e = Fdxb.encode(&v).unwrap();
        assert_eq!(e.printed[0].1, "999-000000112233");
        assert_eq!(e.blocks.len(), 4);
        assert_eq!(Fdxb.values_from_blocks(&e.blocks).unwrap(), v);
        let f = Fdxb.to_flipper(&v).unwrap();
        assert_eq!(f.len(), 11);
        assert_eq!(Fdxb.values_from_flipper(&f).unwrap(), v);
        let ext = vals(&[("country", "724".into()), ("national", "274877906943".into()), ("animal", "0".into()), ("extended", "00012C".into())]);
        let e = Fdxb.encode(&ext).unwrap();
        assert_eq!(Fdxb.values_from_blocks(&e.blocks).unwrap(), ext);
        assert_eq!(country_name(724), Some("Spain"));
        // Bio-Thermo: "temperature... 95.2 F / 35.1 C" → 0x16A (paridad + 106).
        let (f, c) = temperature(0x16A).unwrap();
        assert!((f - 95.2).abs() < 0.01 && (c - 35.1).abs() < 0.06);
        let lines: Vec<String> = ["[+] Animal ID......... 999-000000112233", "[+] Animal bit set?... True", "[+] Data block?....... False  ( 0x0 )", "[+] CRC-16............ 0x1234 ( ok )"].iter().map(|s| s.to_string()).collect();
        let d = Fdxb.parse(&lines).unwrap();
        assert_eq!(d.values, v);
        assert!(d.checks[0].1);
    }
}
