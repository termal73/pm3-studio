//! Gallagher LF (ASK/Manchester RF/32, 96 bits). `gallagher_encode_creds` de
//! `mifare/gallaghercore.c` y `cmdlfgallagher.c`. Los mismos campos
//! (región, instalación, tarjeta, nivel de emisión) que usa el paquete A para
//! las credenciales Gallagher en MIFARE/DESFire.

use super::bits::*;
use super::*;

pub struct Gallagher;

/// Credencial Gallagher (contrato con el paquete A).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    /// Código de región (0-15, se muestra como letra A-P).
    pub region: u8,
    pub facility: u16,
    pub card: u32,
    /// Nivel de emisión (0-15).
    pub issue: u8,
}

impl Fields {
    /// "Displayed" del cliente: letra de región + instalación (`B16640`).
    pub fn displayed(&self) -> String {
        format!("{}{}", (b'A' + (self.region & 0xF)) as char, self.facility)
    }

    /// Los 8 bytes ofuscados.
    pub fn encode(&self) -> [u8; 8] {
        let (rc, fc, cn, il) = (self.region as u32, self.facility as u32, self.card, self.issue as u32);
        let mut b = [
            ((cn & 0xff_ffff) >> 16) as u8,
            ((fc & 0xfff) >> 4) as u8,
            ((cn & 0x7ff) >> 3) as u8,
            ((cn & 0x7) << 5 | (rc & 0xf) << 1) as u8,
            ((cn & 0xffff) >> 11) as u8,
            ((fc & 0xffff) >> 12) as u8,
            0,
            ((fc & 0xf) << 4 | (il & 0xf)) as u8,
        ];
        for x in b.iter_mut() {
            *x = LUT[*x as usize];
        }
        b
    }

    pub fn decode(scrambled: &[u8; 8]) -> Fields {
        let mut a = [0u8; 8];
        for (i, x) in scrambled.iter().enumerate() {
            a[i] = LUT.iter().position(|v| v == x).unwrap_or(0) as u8;
        }
        Fields {
            region: (a[3] & 0x1E) >> 1,
            facility: ((a[5] as u16 & 0xF) << 12) | ((a[1] as u16) << 4) | ((a[7] as u16 >> 4) & 0xF),
            card: ((a[0] as u32) << 16) | ((a[4] as u32 & 0x1F) << 11) | ((a[2] as u32) << 3) | ((a[3] as u32 & 0xE0) >> 5),
            issue: a[7] & 0xF,
        }
    }

    pub fn from_values(v: &Values) -> Fields {
        Fields { region: num(v, "rc") as u8, facility: num(v, "fc") as u16, card: num(v, "cn") as u32, issue: num(v, "il") as u8 }
    }

    pub fn values(&self) -> Values {
        vals(&[("rc", self.region.to_string()), ("fc", self.facility.to_string()), ("cn", self.card.to_string()), ("il", self.issue.to_string())])
    }
}

/// Trama de 96 bits: preámbulo 0x7FEA, cada byte con el inverso de su bit bajo y CRC8.
pub fn encode_bits(f: &Fields) -> Vec<u8> {
    let p = f.encode();
    let mut b = num_bits(0x7FEA, 16);
    for x in p {
        b.extend(num_bits(x as u64, 8));
        b.push((x & 1) ^ 1);
    }
    b.extend(num_bits(crc8_cardx(&p) as u64, 8));
    b
}

const FIELDS: &[Field] = &[
    Field::new("rc", "lf-f-region", FieldKind::Dec(0, 15), "--rc", "0"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 65535), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 16_777_215), "--cn", "0"),
    Field::new("il", "lf-f-issue", FieldKind::Dec(0, 15), "--il", "0"),
];

impl LfProtocol for Gallagher {
    fn prefix(&self) -> &'static str {
        "lf gallagher"
    }
    fn name(&self) -> &'static str {
        "Gallagher"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Cardax"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-gallagher"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let f = Fields::from_values(v);
        let b = encode_bits(&f);
        Ok(Encoded { raw: hex(&to_bytes(&b)), blocks: blocks_of(&b), printed: vec![("lf-p-displayed".into(), f.displayed())] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "GALLAGHER - Region:")?;
        let f = Fields { region: after_num(l, "Region:")? as u8, facility: after_num(l, "Facility:")? as u16, card: after_num(l, "Card No.:")? as u32, issue: after_num(l, "Issue Level:")? as u8 };
        let mut d = Decoded {
            id: format!("{}:{}", f.displayed(), f.card),
            fields: vec![("lf-f-region".into(), format!("{} ({})", f.region, (b'A' + f.region) as char)), ("lf-f-fc".into(), f.facility.to_string()), ("lf-f-cn".into(), f.card.to_string()), ("lf-f-issue".into(), f.issue.to_string())],
            raw: line_with(lines, "Raw:").and_then(|l| after(l, "Raw:")),
            values: f.values(),
            printed: vec![("lf-p-displayed".into(), f.displayed())],
            ..Default::default()
        };
        if let Some(c) = line_with(lines, "CRC:") {
            d.checks.push(("lf-chk-crc".into(), c.contains("(ok)")));
        }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Gallagher")
    }
    /// Flipper: región (4 bits), nivel (4), instalación (24), tarjeta (32).
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let f = Fields::from_values(v);
        let mut d = vec![(f.region << 4) | (f.issue & 0xF)];
        d.extend(&(f.facility as u32).to_be_bytes()[1..]);
        d.extend(f.card.to_be_bytes());
        Some(d)
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        if d.len() != 8 {
            return None;
        }
        let f = Fields { region: d[0] >> 4, issue: d[0] & 0xF, facility: u16::from_be_bytes([d[2], d[3]]), card: u32::from_be_bytes([d[4], d[5], d[6], d[7]]) };
        Some(f.values())
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let bits = bits_of_blocks(b.get(..3)?);
        if to_num(&bits[..16]) != 0x7FEA {
            return None;
        }
        let mut p = [0u8; 8];
        for (i, x) in p.iter_mut().enumerate() {
            *x = to_num(&bits[16 + i * 9..24 + i * 9]) as u8;
        }
        let f = Fields::decode(&p);
        (encode_bits(&f) == bits).then(|| f.values())
    }
}

const LUT: [u8; 256] = [
    0xa3, 0xb0, 0x80, 0xc6, 0xb2, 0xf4, 0x5c, 0x6c, 0x81, 0xf1, 0xbb, 0xeb, 0x55, 0x67, 0x3c, 0x05,
    0x1a, 0x0e, 0x61, 0xf6, 0x22, 0xce, 0xaa, 0x8f, 0xbd, 0x3b, 0x1f, 0x5e, 0x44, 0x04, 0x51, 0x2e,
    0x4d, 0x9a, 0x84, 0xea, 0xf8, 0x66, 0x74, 0x29, 0x7f, 0x70, 0xd8, 0x31, 0x7a, 0x6d, 0xa4, 0x00,
    0x82, 0xb9, 0x5f, 0xb4, 0x16, 0xab, 0xff, 0xc2, 0x39, 0xdc, 0x19, 0x65, 0x57, 0x7c, 0x20, 0xfa,
    0x5a, 0x49, 0x13, 0xd0, 0xfb, 0xa8, 0x91, 0x73, 0xb1, 0x33, 0x18, 0xbe, 0x21, 0x72, 0x48, 0xb6,
    0xdb, 0xa0, 0x5d, 0xcc, 0xe6, 0x17, 0x27, 0xe5, 0xd4, 0x53, 0x42, 0xf3, 0xdd, 0x7b, 0x24, 0xac,
    0x2b, 0x58, 0x1e, 0xa7, 0xe7, 0x86, 0x40, 0xd3, 0x98, 0x97, 0x71, 0xcb, 0x3a, 0x0f, 0x01, 0x9b,
    0x6e, 0x1b, 0xfc, 0x34, 0xa6, 0xda, 0x07, 0x0c, 0xae, 0x37, 0xca, 0x54, 0xfd, 0x26, 0xfe, 0x0a,
    0x45, 0xa2, 0x2a, 0xc4, 0x12, 0x0d, 0xf5, 0x4f, 0x69, 0xe0, 0x8a, 0x77, 0x60, 0x3f, 0x99, 0x95,
    0xd2, 0x38, 0x36, 0x62, 0xb7, 0x32, 0x7e, 0x79, 0xc0, 0x46, 0x93, 0x2f, 0xa5, 0xba, 0x5b, 0xaf,
    0x52, 0x1d, 0xc3, 0x75, 0xcf, 0xd6, 0x4c, 0x83, 0xe8, 0x3d, 0x30, 0x4e, 0xbc, 0x08, 0x2d, 0x09,
    0x06, 0xd9, 0x25, 0x9e, 0x89, 0xf2, 0x96, 0x88, 0xc1, 0x8c, 0x94, 0x0b, 0x28, 0xf0, 0x47, 0x63,
    0xd5, 0xb3, 0x68, 0x56, 0x9c, 0xf9, 0x6f, 0x41, 0x50, 0x85, 0x8b, 0x9d, 0x59, 0xbf, 0x9f, 0xe2,
    0x8e, 0x6a, 0x11, 0x23, 0xa1, 0xcd, 0xb5, 0x7d, 0xc7, 0xa9, 0xc8, 0xef, 0xdf, 0x02, 0xb8, 0x03,
    0x6b, 0x35, 0x3e, 0x2c, 0x76, 0xc9, 0xde, 0x1c, 0x4b, 0xd1, 0xed, 0x14, 0xc5, 0xad, 0xe9, 0x64,
    0x4a, 0xec, 0x8d, 0xf7, 0x10, 0x43, 0x78, 0x15, 0x87, 0xe4, 0xd7, 0x92, 0xe1, 0xee, 0xe3, 0x90,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        // pm3_tests.sh: "GALLAGHER - Region: 1 Facility: 16640 Card No.: 201 Issue Level: 1"
        let f = Fields { region: 1, facility: 16640, card: 201, issue: 1 };
        assert_eq!(Fields::decode(&f.encode()), f);
        assert_eq!(f.displayed(), "B16640");
        let v = f.values();
        let e = Gallagher.encode(&v).unwrap();
        assert_eq!(e.blocks.len(), 3);
        assert_eq!(Gallagher.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(Gallagher.values_from_flipper(&Gallagher.to_flipper(&v).unwrap()).unwrap(), v);
        let lines: Vec<String> = ["[+] GALLAGHER - Region: 1 Facility: 16640 Card No.: 201 Issue Level: 1", "[+]    CRC: 1E - 1E (ok)"].iter().map(|s| s.to_string()).collect();
        let d = Gallagher.parse(&lines).unwrap();
        assert_eq!(d.values, v);
        assert!(d.checks[0].1);
    }
}
