//! iCLASS / Picopass: ficha de `hf iclass info`/`reader` (CSN, bloque de
//! configuración, fusibles, tipo de tarjeta Legacy / SR / SE), memoria con
//! roles (CSN, config, e-purse, Kd, Kc, AIA, PACS 6–9, SIO), clave hallada
//! por `chk` y volcados `.bin`/`.json` ("iclass")/`.eml`/Flipper `.picopass`.

use super::{Card, Field, Mem, Role, Tone, dumpfmt::Blocks, hex, hex_spaced, leading_hex, unhex};
use crate::ansi::strip_level as strip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Legacy,
    /// Legacy con SIO en AA1 (iCLASS SR).
    Sr,
    /// Solo SIO, clave segura (iCLASS SE).
    Se,
    /// Página no segura (sin claves).
    NonSecure,
    Unknown,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Legacy => "hf-iclass-legacy",
            Kind::Sr => "hf-iclass-sr",
            Kind::Se => "hf-iclass-se",
            Kind::NonSecure => "hf-iclass-nonsecure",
            Kind::Unknown => "hf-iclass-unknown",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub csn: Vec<u8>,
    pub config: Vec<u8>,
    pub epurse: Vec<u8>,
    pub aia: Vec<u8>,
    pub card_type: Option<String>,
    pub credential: Option<String>,
    pub mode: Option<String>,
    pub crypt: Option<String>,
    pub hid_range: Option<bool>,
    pub aa1_key: Option<String>,
    pub aa2_key: Option<String>,
    pub memory: Option<String>,
}

fn after<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.strip_prefix(k).map(|r| r.trim_start_matches('.').trim())
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) =
            after(s, "CSN:").or_else(|| s.split_once("iCLASS / Picopass CSN:").map(|x| x.1.trim()))
        {
            i.csn = leading_hex(r);
        } else if let Some(r) = after(s, "Config:") {
            i.config = leading_hex(r);
        } else if let Some(r) = after(s, "E-purse:") {
            i.epurse = leading_hex(r);
        } else if let Some(r) = after(s, "AIA:") {
            i.aia = leading_hex(r);
        } else if let Some(r) = after(s, "Card type") {
            i.card_type = Some(r.to_string());
        } else if let Some(r) = after(s, "Credential") {
            i.credential = Some(r.to_string());
        } else if let Some(r) = after(s, "mode") {
            i.mode = Some(r.to_string());
        } else if let Some(r) = after(s, "crypt") {
            i.crypt = Some(r.to_string());
        } else if let Some(r) = after(s, "CSN") {
            i.hid_range = Some(r.starts_with("HID range"));
        } else if let Some(r) = after(s, "AA1 Key") {
            i.aa1_key = Some(r.to_string());
        } else if let Some(r) = after(s, "AA2 Key") {
            i.aa2_key = Some(r.to_string());
        } else if s.contains("KBits") {
            i.memory = Some(s.to_string());
        }
    }
    i
}

impl Info {
    /// Tipo con lo que da `info` (sin volcado): legacy por AIA FF×8, SE por
    /// el AIA de SE, no segura por el modo de página.
    pub fn kind(&self) -> Kind {
        if self
            .crypt
            .as_deref()
            .is_some_and(|c| c.starts_with("Non secured"))
        {
            return Kind::NonSecure;
        }
        match self.aia.as_slice() {
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF] => Kind::Legacy,
            [0xFF, 0xFF, 0xFF, 0x00, 0x06, 0xFF, 0xFF, 0xFF] => Kind::Se,
            a if a.len() == 8 && a[4] >= 6 && a[4] != 0xFF => Kind::Se,
            _ => Kind::Unknown,
        }
    }

    pub fn card(&self) -> Card {
        let mut c = Card {
            title: Some("iCLASS / Picopass".into()),
            found: !self.csn.is_empty(),
            ..Default::default()
        }; // i18n-ok: producto
        c.push(Field::hex("hf-f-csn", hex_spaced(&self.csn)));
        if !self.config.is_empty() {
            c.push(Field::hex("hf-f-config", hex_spaced(&self.config)));
        }
        if !self.epurse.is_empty() {
            c.push(Field::hex("hf-f-epurse", hex_spaced(&self.epurse)));
        }
        if !self.aia.is_empty() {
            c.push(Field::hex("hf-f-aia", hex_spaced(&self.aia)));
        }
        for (k, v) in [
            ("hf-f-cardtype", &self.card_type),
            ("hf-f-credential", &self.credential),
            ("hf-f-fuses", &self.mode),
            ("hf-f-crypt", &self.crypt),
            ("hf-f-memory", &self.memory),
        ] {
            if let Some(v) = v {
                c.push(Field::raw(crate::tr!(k), v.clone()));
            }
        }
        if let Some(k) = &self.aa1_key {
            c.push(Field::key("hf-f-aa1key", k.clone()));
        }
        if let Some(k) = &self.aa2_key {
            c.push(Field::key("hf-f-aa2key", k.clone()));
        }
        if !self.csn.is_empty() {
            let k = self.kind();
            c.badges.push(super::Badge {
                text: super::Label::Key(k.key()),
                tone: if k == Kind::Se {
                    Tone::Warn
                } else {
                    Tone::Normal
                },
            });
            if k == Kind::Se {
                c.notes.push("hf-iclass-se-note");
            }
        }
        c
    }
}

/// Clave hallada por `hf iclass chk` ("Found valid key XX XX …").
pub fn chk_key(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|l| {
        strip(l)
            .split_once("Found valid key")
            .map(|x| hex(&leading_hex(x.1.trim())))
    })
}

// ---------------------------------------------------------------------------
// Volcado
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dump {
    pub blocks: Vec<Vec<u8>>,
}

impl Dump {
    pub fn block(&self, i: usize) -> Option<&[u8]> {
        self.blocks.get(i).map(Vec::as_slice)
    }

    pub fn non_secure(&self) -> bool {
        // Fusibles: bits CRYPT1|CRYPT0 (0x18) == 0x08 → página no segura.
        self.block(1)
            .is_some_and(|c| c.len() == 8 && (c[7] & 0x18) >> 3 == 1)
    }

    /// Legacy / SR / SE según `printIclassDumpContents` del cliente.
    pub fn kind(&self) -> Kind {
        if self.non_secure() {
            return Kind::NonSecure;
        }
        let Some(aia) = self.block(5) else {
            return Kind::Unknown;
        };
        if aia.iter().all(|b| *b == 0xFF) {
            let sr = self.block(6).is_some_and(|b| b[0] & 0x01 != 0)
                && self.block(10).is_some_and(|b| b.iter().any(|x| *x != 0xFF));
            return if sr { Kind::Sr } else { Kind::Legacy };
        }
        if aia.len() == 8 && aia[4] >= 6 && aia[4] != 0xFF {
            Kind::Se
        } else {
            Kind::Unknown
        }
    }

    /// Bloque donde empieza el SIO (ASN.1 0x30 + longitud corta).
    pub fn sio_start(&self) -> Option<usize> {
        let start = match self.kind() {
            Kind::Sr => 10,
            Kind::Se => self.block(5)?[4] as usize,
            _ => return None,
        };
        let b = self.block(start)?;
        (b[0] == 0x30 && b[1] < 0x80).then_some(start)
    }

    /// Bloques que ocupa el SIO.
    pub fn sio_blocks(&self) -> std::ops::Range<usize> {
        match self.sio_start() {
            Some(s) => {
                let len = self.blocks[s][1] as usize + 2;
                s..(s + len.div_ceil(8)).min(self.blocks.len())
            }
            None => 0..0,
        }
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(8, self.blocks.len());
        let ns = self.non_secure();
        for (i, b) in self.blocks.iter().enumerate() {
            m.blocks[i] = Some(b.clone());
            m.roles[i] = match (i, ns) {
                (0, _) => Role::Uid,
                (1, _) => Role::Config,
                (2, true) => Role::System,
                (2, false) => Role::Counter,
                (3 | 4, false) => Role::Key,
                (5, false) => Role::System,
                _ => Role::Data,
            };
        }
        for i in self.sio_blocks() {
            m.roles[i] = Role::Signature;
        }
        if matches!(self.kind(), Kind::Legacy | Kind::Sr) {
            for i in 6..10.min(self.blocks.len()) {
                m.roles[i] = Role::Hidden;
            }
        }
        // Bloqueo de escritura: byte 3 de la configuración (bit 0x80 = sin bloqueos).
        if let Some(c) = self.block(1) {
            let wl = c[3];
            for i in 6..13.min(self.blocks.len()) {
                m.locked[i] = wl & 0x80 == 0 || wl & (1 << (i - 6)) == 0;
            }
        }
        m
    }

    pub fn from_table(lines: &[String]) -> Option<Dump> {
        let rows = super::parse_block_table(lines);
        let n = rows
            .iter()
            .filter(|r| r.1.len() == 8)
            .map(|r| r.0 + 1)
            .max()?;
        let mut blocks = vec![vec![0xFF; 8]; n];
        for (i, d, _) in rows {
            if d.len() == 8 {
                blocks[i] = d;
            }
        }
        Some(Dump { blocks })
    }

    pub fn to_bin(&self) -> Vec<u8> {
        self.blocks.concat()
    }

    pub fn from_bin(b: &[u8]) -> Result<Dump, String> {
        if b.len() < 48 || !b.len().is_multiple_of(8) {
            return Err(crate::tr!("hf-iclass-bad-size"));
        }
        Ok(Dump {
            blocks: b.chunks(8).map(<[u8]>::to_vec).collect(),
        })
    }

    fn to_blocks(&self) -> Blocks {
        let mut card = vec![
            ("CSN".into(), hex(self.block(0).unwrap_or(&[]))),
            ("Configuration".into(), hex(self.block(1).unwrap_or(&[]))),
        ];
        if self.non_secure() {
            card.push(("AIA".into(), hex(self.block(2).unwrap_or(&[]))));
        } else {
            for (k, i) in [("Epurse", 2), ("Kd", 3), ("Kc", 4), ("AIA", 5)] {
                card.push((k.into(), hex(self.block(i).unwrap_or(&[]))));
            }
        }
        Blocks {
            file_type: "iclass".into(),
            card,
            block_size: 8,
            blocks: self.blocks.iter().cloned().map(Some).collect(),
        }
    }

    pub fn to_json(&self) -> String {
        self.to_blocks().to_json()
    }

    pub fn from_json(t: &str) -> Result<Dump, String> {
        let b = Blocks::from_json(t)?;
        if b.file_type != "iclass" {
            return Err(crate::tr!("hf-iclass-bad-json"));
        }
        Ok(Dump {
            blocks: b
                .blocks
                .into_iter()
                .map(|x| x.unwrap_or_else(|| vec![0xFF; 8]))
                .collect(),
        })
    }

    pub fn to_eml(&self) -> String {
        self.to_blocks().to_eml()
    }

    pub fn from_eml(t: &str) -> Result<Dump, String> {
        let b = Blocks::from_eml(t, 8)?;
        Ok(Dump {
            blocks: b
                .blocks
                .into_iter()
                .map(|x| x.unwrap_or_else(|| vec![0xFF; 8]))
                .collect(),
        })
    }

    /// Flipper Zero `.picopass` (Picopass app, versión 1).
    pub fn to_picopass(&self) -> String {
        let mut s =
            String::from("Filetype: Flipper Picopass device\nVersion: 1\n# Picopass blocks\n");
        for (i, b) in self.blocks.iter().enumerate() {
            s += &format!("Block {i}: {}\n", hex_spaced(b));
        }
        s
    }

    pub fn from_picopass(t: &str) -> Result<Dump, String> {
        if !t.lines().next().is_some_and(|l| l.contains("Picopass")) {
            return Err(crate::tr!("hf-flipper-wrong"));
        }
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        for l in t.lines() {
            if let Some((k, v)) = l.strip_prefix("Block ").and_then(|r| r.split_once(':')) {
                let i: usize = k.trim().parse().map_err(|_| crate::tr!("hf-flipper-bad"))?;
                // Los bloques no leídos se guardan como "?? ??…".
                let b = unhex(v).unwrap_or_else(|| vec![0xFF; 8]);
                if blocks.len() <= i {
                    blocks.resize(i + 1, vec![0xFF; 8]);
                }
                blocks[i] = b;
            }
        }
        if blocks.is_empty() {
            return Err(crate::tr!("hf-flipper-bad"));
        }
        Ok(Dump { blocks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    /// Formato de `info_iclass` (da509461b) para una tarjeta legacy de HID.
    const INFO_LEGACY: &str = "\n[=] --- Tag Information -------------------------------------\n\
[+]     CSN: 75 D0 E0 13 FE FF 12 E0  uid\n\
[+]  Config: 12 FF FF FF 7F 1F FF 3C  card configuration\n\
[+] E-purse: FF FF FF FF E3 FF FF FF  card challenge, CC\n\
[+]      Kd: -- -- -- -- -- -- -- --  debit key ( hidden )\n\
[+]      Kc: -- -- -- -- -- -- -- --  credit key ( hidden )\n\
[+]     AIA: FF FF FF FF FF FF FF FF  application issuer area\n\
[=] ------------------- Card configuration ------------------\n\
[+]     mode......... Application (locked)\n\
[+]     coding....... ISO 14443-2 B / 15693\n\
[+]     crypt........ Secured page, keys not locked\n\
[=] ------------------------ Memory -------------------------\n\
[=]  2 KBits/2 App Areas ( 256 bytes )\n\
[=] ----------------------- Fingerprint ---------------------\n\
[+]     CSN.......... HID range\n\
[+]     Credential... iCLASS legacy\n\
[+]     Card type.... PicoPass 2K\n\
[+]     Card chip.... New silicon (No 14b support)\n\
[+]     AA1 Key...... AEA684A6DAB23278\n";

    #[test]
    fn info_legacy() {
        let i = parse_info(&lines(INFO_LEGACY));
        assert_eq!(hex(&i.csn), "75D0E013FEFF12E0");
        assert_eq!(i.kind(), Kind::Legacy);
        assert_eq!(i.hid_range, Some(true));
        assert_eq!(i.card_type.as_deref(), Some("PicoPass 2K"));
        assert_eq!(i.aa1_key.as_deref(), Some("AEA684A6DAB23278"));
        assert_eq!(
            i.card().badges[0].text,
            super::super::Label::Key("hf-iclass-legacy")
        );
        assert_eq!(
            chk_key(&lines("[+] Found valid key AE A6 84 A6 DA B2 32 78 \n")).as_deref(),
            Some("AEA684A6DAB23278")
        );
    }

    fn sample(se: bool) -> Dump {
        let mut b = vec![vec![0xFF; 8]; 19];
        b[0] = unhex("75D0E013FEFF12E0").unwrap();
        b[1] = unhex("12FFFFFF7F1FFF3C").unwrap();
        b[6] = unhex("030303030003E017").unwrap();
        if se {
            b[5] = unhex("FFFFFF0006FFFFFF").unwrap();
            b[6] = unhex("3012A00F06082B06").unwrap();
            b[7] = unhex("0104010201020101").unwrap();
            b[8] = unhex("0101030201050000").unwrap();
        } else {
            b[6][0] |= 0x01;
            b[10] = unhex("301A020100A00F06").unwrap();
        }
        Dump { blocks: b }
    }

    #[test]
    fn kinds_and_sio() {
        let sr = sample(false);
        assert_eq!(sr.kind(), Kind::Sr);
        assert_eq!(sr.sio_start(), Some(10));
        assert_eq!(sr.sio_blocks(), 10..14);
        assert_eq!(sr.mem().roles[11], Role::Signature);
        let se = sample(true);
        assert_eq!(se.kind(), Kind::Se);
        assert_eq!(se.sio_blocks(), 6..9);
    }

    #[test]
    fn round_trips() {
        for d in [sample(false), sample(true)] {
            assert_eq!(Dump::from_bin(&d.to_bin()).unwrap(), d);
            assert_eq!(Dump::from_json(&d.to_json()).unwrap(), d);
            assert_eq!(Dump::from_eml(&d.to_eml()).unwrap(), d);
            assert_eq!(Dump::from_picopass(&d.to_picopass()).unwrap(), d);
        }
        assert!(sample(false).to_json().contains("\"Kd\""));
    }
}
