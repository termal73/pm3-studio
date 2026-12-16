//! T5577 / T55x7 (y Q5/T5555): bloque 0 (configuración), salida de
//! `lf t55xx detect`/`dump`/`chk`/`bruteforce`, reconocimiento del contenido
//! y ficheros de volcado `.bin`/`.json` con el esquema de `lf t55xx dump`
//! (`cmdlft55xx.c`, `fileutils.c`, da509461b).

use super::*;

/// Bloques de un volcado completo: página 0 (0-7) y página 1 (8-11).
pub const BLOCK_COUNT: usize = 12;

/// Configuración del bloque 0 (modo básico o extendido de T55x7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Block0 {
    /// Clave de seguridad (bits 0-3): 6 = contraseña/normal, 9 = modo test / extendido.
    pub safer: u8,
    pub extended: bool,
    /// Código de velocidad: 0-7 en modo básico, 0-63 en extendido (RF/(2n+2)).
    pub bitrate: u8,
    /// Modulación (5 bits): 0 directa, 1-3 PSK, 4-7 FSK, 8 Manchester, 16 Bifase, 24 Bifase a.
    pub modulation: u8,
    pub pskcf: u8,
    pub aor: bool,
    pub otp: bool,
    pub maxblock: u8,
    pub pwd: bool,
    pub st: bool,
    pub fast_write: bool,
    pub inverse: bool,
    pub por_delay: bool,
    /// Bits reservados (para conservarlos al editar).
    pub reserved: u32,
}

pub const BASIC_RATES: [u32; 8] = [8, 16, 32, 40, 50, 64, 100, 128];

impl Block0 {
    pub fn decode(b: u32) -> Block0 {
        let bit = |n: u32| (b >> (32 - n)) & 1 == 1;
        let extended = bit(15);
        Block0 {
            safer: ((b >> 28) & 0xF) as u8,
            extended,
            bitrate: if extended { ((b >> 18) & 0x3F) as u8 } else { ((b >> 18) & 0x7) as u8 },
            modulation: ((b >> 12) & 0x1F) as u8,
            pskcf: ((b >> 10) & 3) as u8,
            aor: bit(23),
            otp: bit(24),
            maxblock: ((b >> 5) & 7) as u8,
            pwd: bit(28),
            st: bit(29),
            fast_write: bit(30),
            inverse: bit(31),
            por_delay: bit(32),
            reserved: if extended { b & 0x0F00_0000 } else { b & 0x0FE0_0000 },
        }
    }

    pub fn encode(&self) -> u32 {
        let mut b = ((self.safer as u32) & 0xF) << 28 | self.reserved;
        if self.extended {
            b |= 1 << 17;
            b |= ((self.bitrate as u32) & 0x3F) << 18;
        } else {
            b |= ((self.bitrate as u32) & 0x7) << 18;
        }
        b |= ((self.modulation as u32) & 0x1F) << 12;
        b |= ((self.pskcf as u32) & 3) << 10;
        let flags = [(self.aor, 23), (self.otp, 24), (self.pwd, 28), (self.st, 29), (self.fast_write, 30), (self.inverse, 31), (self.por_delay, 32)];
        for (on, n) in flags {
            if on {
                b |= 1 << (32 - n);
            }
        }
        b | ((self.maxblock as u32) & 7) << 5
    }

    /// Velocidad en RF/n.
    pub fn rf(&self) -> u32 {
        if self.extended { 2 * self.bitrate as u32 + 2 } else { BASIC_RATES[(self.bitrate & 7) as usize] }
    }

    pub fn modulation_name(&self) -> &'static str {
        match self.modulation {
            0 => "Direct (ASK/NRZ)",
            1 => "PSK1",
            2 => "PSK2",
            3 => "PSK3",
            4 => "FSK1",
            5 => "FSK2",
            6 => "FSK1a",
            7 => "FSK2a",
            8 => "Manchester",
            16 => "Biphase",
            24 if self.extended => "Biphase a (CDP)",
            _ => "?",
        }
    }

    /// Campos que convierten una escritura en irreversible o arriesgada.
    pub fn danger(&self) -> Vec<&'static str> {
        let mut d = Vec::new();
        if self.otp {
            d.push("lf-t55-danger-otp");
        }
        if self.pwd {
            d.push("lf-t55-danger-pwd");
        }
        if !self.extended && (self.fast_write || self.inverse) {
            d.push("lf-t55-danger-basic-flags");
        }
        if self.safer != 6 && self.safer != 0 && self.safer != 9 {
            d.push("lf-t55-danger-safer");
        }
        d
    }
}

/// Bloques 0 conocidos (`printT5x7KnownBlock0` y `cmdlft55xx.h`).
pub const PRESETS: &[(u32, &str)] = &[
    (0x000880E8, "T55x7 Default"),
    (0x000880E0, "T55x7 Raw"),
    (0x00148040, "EM4100 / EM unique / Paxton"),
    (0x903F0082, "FDX-B"),
    (0x00098080, "FDX-B (2)"),
    (0x00107060, "HID 26 / Paradox / AWID"),
    (0x00107080, "Pyramid"),
    (0x00147040, "ioProx"),
    (0x00081040, "Indala 64 / Motorola / Idteck"),
    (0x000810E0, "Indala 224"),
    (0x00081060, "NexWatch / Quadrakey"),
    (0x603E1040, "KERI"),
    (0x00158040, "Jablotron"),
    (0x00150060, "Guardall G-Prox II"),
    (0x907F0042, "Nedap 64"),
    (0x907F0082, "Nedap 128"),
    (0x00080080, "PAC / Stanley"),
    (0x000C0080, "Verichip"),
    (0x00148068, "Visa2000"),
    (0x00088040, "Viking"),
    (0x00088C6A, "Noralsy"),
    (0x00088088, "Presco"),
    (0x000C8060, "Securakey"),
    (0x00088C40, "Pyronix"),
    (0x001C8020, "Texecom"),
    (0x001480E0, "Be-Tech"),
];

pub fn preset_name(b0: u32) -> Option<&'static str> {
    PRESETS.iter().find(|(v, _)| *v == b0).map(|(_, n)| *n)
}

/// Resultado de `lf t55xx detect`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detect {
    pub chip: String,
    pub modulation: String,
    pub bitrate: String,
    pub inverted: bool,
    pub offset: u32,
    pub st: bool,
    pub block0: Option<u32>,
    pub downlink: String,
    pub password_set: bool,
    pub password: Option<u32>,
}

impl Detect {
    pub fn is_q5(&self) -> bool {
        self.chip.contains("Q5")
    }
}

fn kv<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    let l = line_with(lines, key)?;
    let i = l.find(key)? + key.len();
    Some(l[i..].trim_start_matches(['.', ' ']).trim())
}

pub fn parse_detect(lines: &[String]) -> Option<Detect> {
    let chip = kv(lines, "Chip type")?.to_string();
    // `lf em 4x05 info` también imprime "Chip type": aquí solo valen T55x7 y Q5.
    if !(chip.contains("T55") || chip.contains("Q5")) {
        return None;
    }
    let yes = |k: &str| kv(lines, k).is_some_and(|v| v.starts_with("Yes"));
    Some(Detect {
        chip,
        modulation: kv(lines, "Modulation").unwrap_or_default().to_string(),
        bitrate: kv(lines, "Bit rate").unwrap_or_default().to_string(),
        inverted: yes("Inverted"),
        offset: kv(lines, "Offset").and_then(|v| v.parse().ok()).unwrap_or(0),
        st: yes("Seq. terminator"),
        block0: kv(lines, "Block0").and_then(|v| v.split_whitespace().next()).and_then(|v| u32::from_str_radix(v, 16).ok()),
        downlink: kv(lines, "Downlink mode").unwrap_or_default().to_string(),
        password_set: yes("Password set"),
        password: kv(lines, "Password....").and_then(|v| u32::from_str_radix(v.split_whitespace().next()?, 16).ok()),
    })
}

/// Una fila de `lf t55xx dump`/`read`: `" 01 | 00000000 | 0000… | ...."`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub page: u8,
    pub block: u8,
    pub data: u32,
}

/// Filas de la salida de `dump`/`read` (la página sale de las cabeceras "Page N").
pub fn parse_rows(lines: &[String]) -> Vec<Row> {
    let mut page = 0;
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim_start_matches(['[', '+', '=', ']', ' ']);
        if let Some(i) = t.find("Page ") {
            let n: String = t[i + 5..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(p) = n.parse() {
                page = p;
                continue;
            }
        }
        let cols: Vec<&str> = t.split('|').map(str::trim).collect();
        if cols.len() >= 3
            && let (Ok(b), Ok(d)) = (cols[0].parse::<u8>(), u32::from_str_radix(cols[1], 16))
                && cols[1].len() == 8 {
                    out.push(Row { page, block: b, data: d });
                }
    }
    out
}

/// Papel de cada bloque en la página 0/1.
pub fn role(page: u8, block: u8, b0: Option<&Block0>) -> &'static str {
    match (page, block) {
        (0, 0) => "role-config",
        (0, 7) if b0.is_some_and(|c| c.pwd) => "role-password",
        (0, n) if b0.is_some_and(|c| n > c.maxblock) => "lf-t55-role-unused",
        (0, _) => "role-data",
        (1, 0) | (1, 1) => "role-trace",
        _ => "lf-t55-role-user",
    }
}

/// "¿Qué contiene?": protocolos cuyos bloques de datos coinciden.
pub fn recognise(blocks0: &[u32]) -> Vec<(&'static dyn LfProtocol, Values)> {
    let data = blocks0.get(1..).unwrap_or(&[]);
    all().iter().copied().filter_map(|p| p.values_from_blocks(data).map(|v| (p, v))).collect()
}

/// Volcado de 12 bloques (los que falten, a cero).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dump {
    pub blocks: [u32; BLOCK_COUNT],
}

impl Dump {
    pub fn from_rows(rows: &[Row]) -> Dump {
        let mut d = Dump::default();
        for r in rows {
            let i = r.page as usize * 8 + r.block as usize;
            if i < BLOCK_COUNT && !(r.page == 1 && r.block > 3) {
                d.blocks[i] = r.data;
            }
        }
        d
    }

    /// `.bin` como el cliente: cada bloque en big-endian.
    pub fn to_bin(&self) -> Vec<u8> {
        self.blocks.iter().flat_map(|b| b.to_be_bytes()).collect()
    }

    pub fn from_bin(b: &[u8]) -> Result<Dump, String> {
        if b.len() < 4 || !b.len().is_multiple_of(4) || b.len() > BLOCK_COUNT * 4 {
            return Err(crate::tr!("lf-t55-err-bin"));
        }
        let mut d = Dump::default();
        for (i, c) in b.chunks(4).enumerate() {
            d.blocks[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        Ok(d)
    }

    /// `.json` de `pm3_save_dump(..., jsfT55x7)`.
    pub fn to_json(&self) -> String {
        let mut blocks = serde_json::Map::new();
        for (i, b) in self.blocks.iter().enumerate() {
            blocks.insert(i.to_string(), serde_json::Value::String(format!("{b:08X}")));
        }
        let v = serde_json::json!({
            "Created": "proxmark3",
            "FileType": "t55x7",
            "Card": { "ConfigBlock": format!("{:08X}", self.blocks[0]) },
            "blocks": blocks,
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Dump, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if v.get("FileType").and_then(|f| f.as_str()) != Some("t55x7") {
            return Err(crate::tr!("lf-t55-err-json"));
        }
        let blocks = v.get("blocks").and_then(|b| b.as_object()).ok_or_else(|| crate::tr!("lf-t55-err-json"))?;
        let mut d = Dump::default();
        for (k, val) in blocks {
            let i: usize = k.parse().map_err(|_| crate::tr!("lf-t55-err-json"))?;
            let s = val.as_str().ok_or_else(|| crate::tr!("lf-t55-err-json"))?;
            if i < BLOCK_COUNT {
                d.blocks[i] = u32::from_str_radix(s, 16).map_err(|_| crate::tr!("lf-t55-err-json"))?;
            }
        }
        Ok(d)
    }

    pub fn config(&self) -> Block0 {
        Block0::decode(self.blocks[0])
    }

    /// Resumen de una línea: preajuste, modulación, velocidad, bloques.
    pub fn summary(&self) -> String {
        let c = self.config();
        let name = preset_name(self.blocks[0]).map(|n| format!("{n} · ")).unwrap_or_default();
        format!("{name}{} RF/{} · {} blk{}", c.modulation_name(), c.rf(), c.maxblock, if c.pwd { " · PWD" } else { "" })
    }
}

/// Contraseña encontrada por `chk`/`bruteforce`/`recoverpw`.
pub fn parse_found_password(lines: &[String]) -> Option<u32> {
    lines.iter().find_map(|l| {
        let i = l.to_lowercase().find("found valid password")?;
        let rest = &l[i..];
        let s = rest.split('[').nth(1)?.split(']').next()?.trim();
        u32::from_str_radix(s, 16).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block0_roundtrip_presets() {
        for (b, _) in PRESETS {
            assert_eq!(Block0::decode(*b).encode(), *b, "{b:08X}");
        }
        let d = Block0::decode(0x000880E8);
        assert_eq!((d.modulation, d.rf(), d.maxblock, d.st, d.pwd), (8, 32, 7, true, false));
        let f = Block0::decode(0x903F0082);
        assert!(f.extended);
        assert_eq!(f.modulation, 16);
        assert_eq!(f.rf(), 32);
        assert_eq!(Block0::decode(0x00107060).modulation_name(), "FSK2a");
        assert!(Block0::decode(0x00107060 | 1 << 8).danger().contains(&"lf-t55-danger-otp"));
    }

    #[test]
    fn detect_and_dump() {
        let lines: Vec<String> = [
            "[=]  Chip type......... T55x7",
            "[=]  Modulation........ ASK",
            "[=]  Bit rate.......... 5 - RF/64",
            "[=]  Inverted.......... No",
            "[=]  Offset............ 33",
            "[=]  Seq. terminator... No",
            "[=]  Block0............ 00148040 (auto detect)",
            "[=]  Downlink mode..... default/fixed bit length",
            "[=]  Password set...... No",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let d = parse_detect(&lines).unwrap();
        assert_eq!(d.block0, Some(0x00148040));
        assert!(!d.password_set && !d.is_q5());
        let dump: Vec<String> = ["[+] Page 0", "[+] blk | hex data | binary                           | ascii", "[+]  00 | 00148040 | 00000000000101001000000001000000 | ..@.", "[+]  01 | FF8C65C0 | 11111111100011000110010111000000 | ..e.", "[+]  02 | 2D5C7A60 | 00101101010111000111101001100000 | -\\z`", "[+] Page 1", "[+]  00 | E0150A48 | 11100000000101010000101001001000 | ...H"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rows = parse_rows(&dump);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[3], Row { page: 1, block: 0, data: 0xE0150A48 });
        let d = Dump::from_rows(&rows);
        assert_eq!(Dump::from_bin(&d.to_bin()).unwrap(), d);
        assert_eq!(Dump::from_json(&d.to_json()).unwrap(), d);
        assert_eq!(role(0, 0, None), "role-config");
        assert_eq!(role(1, 1, None), "role-trace");
    }

    #[test]
    fn recognise_contents() {
        let v = vals(&[("id", "0F0368568B".into()), ("clk", "64".into()), ("electra", "0".into())]);
        let e = em::Em410x.encode(&v).unwrap();
        let mut blocks = vec![0x00148040];
        blocks.extend(e.blocks);
        let r = recognise(&blocks);
        assert!(r.iter().any(|(p, got)| p.prefix() == "lf em 410x" && *got == v));
        assert_eq!(parse_found_password(&["[+] found valid password: [ 51243648 ]".to_string()]), Some(0x51243648));
    }
}
