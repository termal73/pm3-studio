//! ISO 15693 / ICODE: ficha de `hf 15 info` (fabricante por el byte 6 del
//! UID, modelo según la tabla del cliente, AFI decodificado, memoria,
//! funciones NXP y EAS), memoria con bloqueos y volcados JSON "15693 v4"
//! (`fileutils.c`), `.bin` y Flipper `.nfc` (ISO15693-3).

use super::{Card, Field, Mem, Role, Tone, hex, hex_spaced, leading_hex, unhex};
use crate::ansi::strip_level as strip;

/// Fabricantes ISO/IEC 7816-6 (byte 6 del UID, tras `E0`), como la tabla
/// `uidmapping` de `cmdhf15.c` (nombres cortos).
pub fn manufacturer(code: u8) -> Option<&'static str> {
    Some(match code {
        0x01 => "Motorola",
        0x02 => "STMicroelectronics",
        0x03 => "Hitachi",
        0x04 => "NXP",
        0x05 => "Infineon",
        0x06 => "Cylink",
        0x07 => "Texas Instruments",
        0x08 => "Fujitsu",
        0x09 => "Matsushita",
        0x0A => "NEC",
        0x0B => "Oki",
        0x0C => "Toshiba",
        0x0D => "Mitsubishi",
        0x0E => "Samsung",
        0x0F => "Hynix",
        0x10 => "LG",
        0x11 => "Emosyn-EM",
        0x12 => "HID / INSIDE",
        0x13 => "ORGA",
        0x14 => "Sharp",
        0x15 => "Atmel",
        0x16 => "EM Microelectronic",
        0x17 => "KSW Microtec",
        0x18 => "ZMD",
        0x19 => "XICOR",
        0x1A => "Sony",
        0x1B => "Malaysia Microelectronic",
        0x1C => "Emosyn",
        0x1D => "Shanghai Fudan",
        0x1E => "Magellan",
        0x1F => "Melexis",
        0x20 => "Renesas",
        0x21 => "TAGSYS",
        0x22 => "Transcore",
        0x23 => "Shanghai Belling",
        0x24 => "Masktech",
        0x25 => "Innovision",
        0x26 => "Hitachi ULSI",
        0x27 => "Cypak",
        0x28 => "Ricoh",
        0x29 => "ASK",
        0x2A => "Unicore",
        0x2B => "Dallas / Maxim",
        0x2C => "Impinj",
        0x2D => "RightPlug Alliance",
        0x2E => "Broadcom",
        0x2F => "MStar",
        0x30 => "BeeDar",
        0x31 => "RFIDsec",
        0x32 => "Schweizer Electronic",
        0x33 => "AMIC",
        0x34 => "Mikron",
        0x35 => "Fraunhofer IPMS",
        0x36 => "IDS Microchip",
        _ => return None,
    })
}

/// Familia de aplicación del AFI (ISO 15693-3, nibble alto).
pub fn afi_family(afi: u8) -> &'static str {
    match afi >> 4 {
        0x0 => "hf-afi-all",
        0x1 => "hf-afi-transport",
        0x2 => "hf-afi-finance",
        0x3 => "hf-afi-id",
        0x4 => "hf-afi-telecom",
        0x5 => "hf-afi-medical",
        0x6 => "hf-afi-multimedia",
        0x7 => "hf-afi-gaming",
        0x8 => "hf-afi-storage",
        0x9 => "hf-afi-items",
        0xA => "hf-afi-parcels",
        0xB => "hf-afi-postal",
        0xC => "hf-afi-airline",
        _ => "hf-afi-rfu",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// UID en orden de pantalla (E0 primero).
    pub uid: Vec<u8>,
    pub models: Vec<String>,
    pub dsfid: Option<u8>,
    pub afi: Option<u8>,
    pub ic: Option<u8>,
    pub block_size: Option<usize>,
    pub blocks: Option<usize>,
    /// Líneas `clave... valor` del bloque "NXP Sysinfo".
    pub nxp: Vec<(String, String)>,
    pub features: Vec<String>,
    pub eas: bool,
    pub signature_ok: Option<bool>,
}

fn byte_after(s: &str, key: &str) -> Option<u8> {
    let r = s.strip_prefix(key)?.trim();
    let r = r.strip_prefix("0x").unwrap_or(r);
    u8::from_str_radix(r.get(..2)?, 16).ok()
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    let mut feats = false;
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = s.strip_prefix("UID.......") {
            i.uid = leading_hex(r.trim());
        } else if let Some(r) = s
            .strip_prefix("TYPE MATCH")
            .or_else(|| s.strip_prefix("TYPE......"))
        {
            i.models.push(r.trim().to_string());
        } else if let Some(v) = byte_after(s, "DSFID.....") {
            i.dsfid = Some(v);
        } else if let Some(v) = byte_after(s, "AFI.......") {
            i.afi = Some(v);
        } else if let Some(v) = byte_after(s, "IC ref....") {
            i.ic = Some(v);
        } else if s.contains("bytes/blocks x") || s.contains("bytes / blocks x") {
            let n: Vec<usize> = s
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|x| x.parse().ok())
                .collect();
            // "%u ( or %u ) bytes/blocks x %u blocks": el tamaño real es el primero.
            i.block_size = n.first().copied();
            i.blocks = n.last().copied();
        } else if s.starts_with("Features") {
            feats = true;
        } else if s.starts_with("EAS (Electronic Article Surveillance) is active") {
            i.eas = true;
        } else if feats && s.contains(" supported") {
            if !s.contains(" not supported") {
                i.features.push(
                    s.replace(" supported", "")
                        .replace(" by INVENTORY READ command", "")
                        .trim()
                        .to_string(),
                );
            }
        } else if let Some((k, v)) = s.split_once("...") {
            let k = k.trim();
            let v = v.trim_start_matches('.').trim();
            if matches!(
                k,
                "Page L read"
                    | "Page L write"
                    | "Page H read"
                    | "Page H write"
                    | "AFI"
                    | "EAS"
                    | "DSFID"
                    | "Password protection configuration"
                    | "Page prot. ptr."
            ) {
                i.nxp.push((k.to_string(), v.to_string()));
            }
        }
        if s.contains("Signature verification:") {
            i.signature_ok = Some(s.contains("successful"));
        }
    }
    i
}

impl Info {
    /// Código de fabricante: segundo byte del UID en orden de pantalla.
    pub fn mfr(&self) -> Option<u8> {
        (self.uid.len() == 8 && self.uid[0] == 0xE0).then(|| self.uid[1])
    }

    pub fn card(&self) -> Card {
        let mut c = Card {
            title: Some("ISO 15693".into()),
            found: !self.uid.is_empty(),
            ..Default::default()
        }; // i18n-ok: norma
        if let Some(m) = self.models.first() {
            c.title = Some(m.split(';').nth(1).unwrap_or(m).trim().to_string());
        }
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        if let Some(m) = self.mfr() {
            let name = manufacturer(m)
                .map(str::to_string)
                .unwrap_or_else(|| crate::tr!("hf-unknown"));
            c.push(Field::raw(
                crate::tr!("hf-f-mfr"),
                format!("{name} (0x{m:02X})"),
            ));
        }
        for m in self.models.iter().skip(1) {
            c.push(Field::raw(crate::tr!("hf-f-model"), m.clone()));
        }
        if let Some(v) = self.dsfid {
            c.push(Field::raw("DSFID", format!("0x{v:02X}"))); // i18n-ok: término técnico
        }
        if let Some(v) = self.afi {
            c.push(Field::raw(
                "AFI",
                format!("0x{v:02X} · {}", crate::tr!(afi_family(v))),
            )); // i18n-ok: término técnico
        }
        if let Some(v) = self.ic {
            c.push(Field::raw(crate::tr!("hf-f-icref"), format!("0x{v:02X}")));
        }
        if let (Some(b), Some(n)) = (self.block_size, self.blocks) {
            c.push(Field::raw(
                crate::tr!("hf-f-memory"),
                crate::tr!("hf-mem-blocks", n = n, b = b, total = n * b),
            ));
        }
        for (k, v) in &self.nxp {
            c.push(Field::raw(k.clone(), v.clone()));
        }
        if !self.features.is_empty() {
            c.push(Field::raw(
                crate::tr!("hf-f-features"),
                self.features.join(", "),
            ));
        }
        if self.eas {
            c.badge("hf-eas-on", Tone::Warn);
        }
        if self.features.iter().any(|f| f.contains("ENABLE PRIVACY")) {
            c.badge("hf-privacy-cap", Tone::Normal);
        }
        match self.signature_ok {
            Some(true) => c.badge("hf-sig-ok", Tone::Good),
            Some(false) => c.badge("hf-sig-bad", Tone::Bad),
            None => {}
        }
        c
    }
}

// ---------------------------------------------------------------------------
// Volcado
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dump {
    pub uid: Vec<u8>,
    pub dsfid: u8,
    pub afi: u8,
    pub ic: u8,
    pub block_size: usize,
    pub blocks: Vec<Vec<u8>>,
    pub locks: Vec<u8>,
}

impl Dump {
    /// Tabla de `hf 15 dump`/`view`/`rdmulti` (bloque | datos | bloqueo | ascii).
    pub fn from_table(info: Option<&Info>, lines: &[String]) -> Option<Dump> {
        let mut rows: Vec<(usize, Vec<u8>, u8)> = Vec::new();
        for l in lines {
            let s = strip(l).trim();
            let cols: Vec<&str> = s.split('|').map(str::trim).collect();
            if cols.len() < 3 {
                continue;
            }
            let Ok(n) = cols[0]
                .split('/')
                .next()
                .unwrap_or("")
                .trim()
                .parse::<usize>()
            else {
                continue;
            };
            let d = leading_hex(cols[1]);
            if d.is_empty() || !cols[1].chars().all(|c| c.is_ascii_hexdigit() || c == ' ') {
                continue;
            }
            rows.push((n, d, cols[2].parse().unwrap_or(0)));
        }
        let bs = rows.first()?.1.len();
        let n = rows.iter().map(|r| r.0 + 1).max()?;
        let mut d = Dump {
            block_size: bs,
            blocks: vec![vec![0; bs]; n],
            locks: vec![0; n],
            ..Default::default()
        };
        for (i, b, l) in rows {
            if b.len() == bs {
                d.blocks[i] = b;
                d.locks[i] = l;
            }
        }
        if let Some(i) = info {
            d.uid = i.uid.clone();
            d.dsfid = i.dsfid.unwrap_or(0);
            d.afi = i.afi.unwrap_or(0);
            d.ic = i.ic.unwrap_or(0);
        }
        Some(d)
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(self.block_size, self.blocks.len());
        for (i, b) in self.blocks.iter().enumerate() {
            m.blocks[i] = Some(b.clone());
            m.locked[i] = self.locks.get(i).is_some_and(|l| *l != 0);
            if m.locked[i] {
                m.roles[i] = Role::Lock;
            }
        }
        m
    }

    pub fn to_bin(&self) -> Vec<u8> {
        self.blocks.concat()
    }

    pub fn from_bin(data: &[u8], block_size: usize) -> Dump {
        let blocks: Vec<Vec<u8>> = data
            .chunks(block_size)
            .filter(|c| c.len() == block_size)
            .map(<[u8]>::to_vec)
            .collect();
        Dump {
            block_size,
            locks: vec![0; blocks.len()],
            blocks,
            ..Default::default()
        }
    }

    /// JSON "15693 v4" de `fileutils.c` (UID guardado LSB primero, como `iso15_tag_t`).
    pub fn to_json(&self) -> String {
        let mut uid = self.uid.clone();
        uid.reverse();
        let mut card = serde_json::Map::new();
        for (k, v) in [
            ("uid", hex(&uid)),
            ("dsfid", hex(&[self.dsfid])),
            ("dsfidlock", "00".into()),
            ("afi", hex(&[self.afi])),
            ("afilock", "00".into()),
            ("bytesperpage", hex(&[self.block_size as u8])),
            ("pagescount", hex(&[self.blocks.len() as u8])),
            ("ic", hex(&[self.ic])),
            ("locks", hex(&self.locks)),
            ("random", "0000".into()),
            ("privacypasswd", "00000000".into()),
            ("state", "00".into()),
        ] {
            card.insert(k.into(), serde_json::Value::String(v));
        }
        let mut blocks = serde_json::Map::new();
        for (i, b) in self.blocks.iter().enumerate() {
            blocks.insert(i.to_string(), serde_json::Value::String(hex(b)));
        }
        let root = serde_json::json!({"Created": "proxmark3", "FileType": "15693 v4", "Card": card, "blocks": blocks});
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Dump, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if v["FileType"].as_str() != Some("15693 v4") {
            return Err(crate::tr!("hf-15-json-type"));
        }
        let g = |k: &str| v["Card"][k].as_str().and_then(unhex).unwrap_or_default();
        let mut uid = g("uid");
        uid.reverse();
        let bs = g("bytesperpage").first().copied().unwrap_or(4) as usize;
        let n = g("pagescount").first().copied().unwrap_or(0) as usize;
        let blocks: Vec<Vec<u8>> = (0..n)
            .map(|i| {
                v["blocks"][i.to_string()]
                    .as_str()
                    .and_then(unhex)
                    .unwrap_or_else(|| vec![0; bs])
            })
            .collect();
        let mut locks = g("locks");
        locks.resize(n, 0);
        Ok(Dump {
            uid,
            dsfid: g("dsfid").first().copied().unwrap_or(0),
            afi: g("afi").first().copied().unwrap_or(0),
            ic: g("ic").first().copied().unwrap_or(0),
            block_size: bs,
            blocks,
            locks,
        })
    }

    /// Flipper Zero `.nfc` versión 4, tipo ISO15693-3.
    pub fn to_flipper(&self) -> String {
        let mut s =
            String::from("Filetype: Flipper NFC device\nVersion: 4\nDevice type: ISO15693-3\n");
        s += &format!("UID: {}\n", hex_spaced(&self.uid));
        s += &format!(
            "DSFID: {:02X}\nAFI: {:02X}\nIC Reference: {:02X}\n",
            self.dsfid, self.afi, self.ic
        );
        s += "Lock DSFID: false\nLock AFI: false\n";
        s += &format!(
            "Block Count: {}\nBlock Size: {:02X}\n",
            self.blocks.len(),
            self.block_size
        );
        s += &format!("Data Content: {}\n", hex_spaced(&self.blocks.concat()));
        s += &format!("Security Status: {}\n", hex_spaced(&self.locks));
        s
    }

    pub fn from_flipper(text: &str) -> Result<Dump, String> {
        let get = |k: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string()))
        };
        if !get("Device type:").is_some_and(|t| t.starts_with("ISO15693") || t.starts_with("SLIX"))
        {
            return Err(crate::tr!("hf-flipper-wrong"));
        }
        let b = |k: &str| get(k).and_then(|v| unhex(&v)).unwrap_or_default();
        let bs = usize::from_str_radix(&get("Block Size:").unwrap_or_default(), 16)
            .map_err(|_| crate::tr!("hf-flipper-bad"))?;
        let data = b("Data Content:");
        let mut d = Dump::from_bin(&data, bs.max(1));
        d.uid = b("UID:");
        d.dsfid = b("DSFID:").first().copied().unwrap_or(0);
        d.afi = b("AFI:").first().copied().unwrap_or(0);
        d.ic = b("IC Reference:").first().copied().unwrap_or(0);
        let mut l = b("Security Status:");
        l.resize(d.blocks.len(), 0);
        d.locks = l;
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Formato de `hf 15 info` (CmdHF15Info + NxpSysInfo de da509461b) para
    /// una ICODE SLIX2; UID inventado.
    pub const INFO_SLIX2: &str = "\n[=] --- Tag Information ---------------------------\n\
[+] UID....... E0 04 01 08 6A 2B 3C 4D\n\
[+] TYPE MATCH NXP (Philips); IC SL2 ICS2602 ( SLIX2 )\n\
[+] SYSINFO... 0F 4D 3C 2B 6A 08 01 04 E0 00 00 4F 03 01\n\
[+] DSFID..... 0x00\n\
[+] AFI....... 0x00\n\
[+] IC ref.... 0x01\n\
[+] Tag memory layout (vendor dependent)\n\
[+]     4 ( or 3 ) bytes/blocks x 80 blocks\n\
[+]     320 total bytes\n\
[=] \n\
[=] --- NXP Sysinfo\n\
[=]     Raw............ 01 00 00 00 FF 01 00 00\n\
[=]  Password protection configuration\n\
[=]     Page prot. ptr. 0\n\
[=]     Page L read.... no password\n\
[=]     Page L write... no password\n\
[=]  Lock bits\n\
[=]     AFI............ unlocked\n\
[=]     EAS............ unlocked\n\
[=]  Features\n\
[=]     User memory password protection supported\n\
[=]     Counter feature supported\n\
[=]     READ SIGNATURE command supported\n\
[=]     ENABLE PRIVACY command supported\n\
[=]     DESTROY command supported\n\
[=]     Additional 32 bits feature flags are not transmitted\n\
[=]  IC signature public key name: NXP ICODE SLIX2\n\
[+]        Signature verification: successful\n";

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn info_slix2() {
        let i = parse_info(&lines(INFO_SLIX2));
        assert_eq!(i.mfr(), Some(0x04));
        assert_eq!((i.block_size, i.blocks), (Some(4), Some(80)));
        assert_eq!(i.ic, Some(1));
        assert!(i.features.iter().any(|f| f.contains("DESTROY")));
        assert!(!i.features.iter().any(|f| f.contains("Additional")));
        assert_eq!(i.signature_ok, Some(true));
        let c = i.card();
        assert_eq!(c.title.as_deref(), Some("IC SL2 ICS2602 ( SLIX2 )"));
        assert!(c.fields.iter().any(|f| f.value.contains("NXP (0x04)")));
        assert_eq!(manufacturer(0x1D), Some("Shanghai Fudan"));
        assert_eq!(afi_family(0x13), "hf-afi-transport");
    }

    #[test]
    fn dump_round_trips() {
        let t = "[=] -----+-------------+---+------\n\
[=]  blk | data        |lck| ascii\n\
[=] -----+-------------+---+------\n\
[=]    0 | 01 02 03 04 | 0 | ....\n\
[=]    1 | 41 42 43 44 | 1 | ABCD\n\
[=]    2 | 00 00 00 00 | 0 | ....\n";
        let i = parse_info(&lines(INFO_SLIX2));
        let d = Dump::from_table(Some(&i), &lines(t)).unwrap();
        assert_eq!(
            (d.block_size, d.blocks.len(), d.locks.clone()),
            (4, 3, vec![0, 1, 0])
        );
        assert!(d.mem().locked[1]);
        assert_eq!(Dump::from_json(&d.to_json()).unwrap(), d);
        assert_eq!(Dump::from_flipper(&d.to_flipper()).unwrap(), d);
        let b = Dump::from_bin(&d.to_bin(), 4);
        assert_eq!(b.blocks, d.blocks);
        assert!(d.to_json().contains("\"uid\": \"4D3C2B6A080104E0\""));
    }
}
