//! FeliCa: ficha de `hf felica reader`/`info` (IDm, PMm con el IC y los
//! tiempos máximos de respuesta), códigos de sistema, servicios con sus
//! atributos, mapa de memoria Lite/Lite-S de `litedump`, bloques de
//! `dump` e historial de tarjetas de transporte japonesas (servicio 090F).
//! Volcados: JSON propio documentado y Flipper `.nfc` (FeliCa Lite).

use super::{Card, Field, Tone, hex, hex_spaced, leading_hex, unhex};
use crate::ansi::strip_level as strip;

/// Nombre del IC por el byte 1 del PMm (tabla del cliente y de Flipper).
pub fn ic_name(rom: u8, ic: u8) -> Option<&'static str> {
    Some(match ic {
        0x00 => "FeliCa Standard RC-S830",
        0x01 => "FeliCa Standard RC-S915",
        0x02 => "FeliCa Standard RC-S919",
        0x06 | 0x07 => "FeliCa Mobile IC V1.0",
        0x08 => "FeliCa Standard RC-S952",
        0x09 => "FeliCa Standard RC-S953",
        0x0B => "FeliCa Standard RC-S9X4 (Japan Transit IC)",
        0x0C => "FeliCa Standard RC-S954",
        0x0D => "FeliCa Standard RC-S960",
        0x10..=0x13 => "FeliCa Mobile IC V2.0",
        0x14 | 0x15 => "FeliCa Mobile IC V3.0",
        0x16 => "FeliCa Mobile IC (Japan Transit IC)",
        0x17 => "FeliCa Mobile IC V4.0",
        0x18..=0x1F => "FeliCa Mobile IC V4.1",
        0x20 => "FeliCa Standard RC-S962",
        0x31 => "FeliCa Standard RC-S104 (Japan Transit IC)",
        0x32 => "FeliCa Standard RC-SA00/1",
        0x33 => "FeliCa Standard RC-SA00/2",
        0x34 => "FeliCa Standard RC-SA01/1",
        0x35 => "FeliCa Standard RC-SA01/2",
        0x36 => "FeliCa Standard RC-SA04/1 (Japan Transit IC)",
        0x3E => "FeliCa Standard RC-SA08/1",
        0x43 => "FeliCa Standard RC-SA24/1",
        0x44 => "FeliCa Standard RC-SA20/1",
        0x45 => "FeliCa Standard RC-SA20/2",
        0x46 => "FeliCa Standard RC-SA21/2",
        0x47 => "FeliCa Standard RC-SA24/1x1",
        0x48 => "FeliCa Standard RC-SA21/2x1",
        0xA2 => "FeliCa Standard RC-SA14",
        0xE0 => "FeliCa Plug RC-S926",
        0xE1 => "FeliCa Link RC-S967 (Plug)",
        0xF0 => "FeliCa Lite RC-S965",
        0xF1 => "FeliCa Lite-S RC-S966",
        0xF2 => "FeliCa Link RC-S967 (Lite-S)",
        0xFF if rom == 0xFF => "FeliCa Link RC-S967 (NFC-DEP)",
        _ => return None,
    })
}

/// Códigos de sistema conocidos.
pub fn system_name(code: u16) -> Option<&'static str> {
    Some(match code {
        0x0003 => "hf-felica-sys-transit",
        0xFE00 => "hf-felica-sys-common",
        0x12FC => "hf-felica-sys-ndef",
        0x88B4 => "hf-felica-sys-lites",
        0x8008 => "hf-felica-sys-octopus",
        _ => return None,
    })
}

/// Tiempo máximo de respuesta de un byte del PMm (JIS X 6319-4):
/// T = T0·((B+1) + n·(A+1))·4^E, T0 = 256·16/fc. Devuelve (fijo, por bloque) en ms.
pub fn mrt(b: u8) -> (f64, f64) {
    let t0 = 256.0 * 16.0 / 13_560_000.0 * 1000.0;
    let e = 4f64.powi(i32::from(b >> 6));
    (t0 * f64::from((b & 7) + 1) * e, t0 * f64::from(((b >> 3) & 7) + 1) * e)
}

/// Orden a la que corresponde cada byte 2..7 del PMm.
pub const MRT_KEYS: [&str; 6] = ["hf-felica-mrt-service", "hf-felica-mrt-response", "hf-felica-mrt-auth", "hf-felica-mrt-read", "hf-felica-mrt-write", "hf-felica-mrt-other"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub idm: Vec<u8>,
    pub pmm: Vec<u8>,
    pub ic_text: Option<String>,
    pub systems: Vec<(u16, Option<String>)>,
}

fn after<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.strip_prefix(k).map(|r| r.trim_start_matches('.').trim())
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = after(s, "Primary IDm").or_else(|| after(s, "IDm:")) {
            i.idm = leading_hex(r);
        } else if let Some(r) = after(s, "PMM") {
            i.pmm = leading_hex(r);
        } else if let Some(r) = after(s, "IC code") {
            i.ic_text = r.split_once('(').map(|x| x.1.trim_end_matches(')').trim().to_string());
        } else if let Some(r) = after(s, "System Code") {
            if let Ok(c) = u16::from_str_radix(r.get(..4).unwrap_or(""), 16) {
                i.systems.push((c, None));
            }
        }
    }
    i.systems.extend(parse_syscodes(lines));
    i.systems.dedup_by_key(|x| x.0);
    i
}

/// `hf felica rqsyscode`: "  XXXX............. nombre".
pub fn parse_syscodes(lines: &[String]) -> Vec<(u16, Option<String>)> {
    lines
        .iter()
        .filter_map(|l| {
            let s = strip(l).trim();
            let (code, rest) = s.split_once("...")?;
            let c = u16::from_str_radix(code.trim(), 16).ok().filter(|_| code.trim().len() == 4)?;
            let name = rest.trim_start_matches('.').trim();
            Some((c, (!name.is_empty() && !name.starts_with("UNKNOWN")).then(|| name.to_string())))
        })
        .collect()
}

impl Info {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some("FeliCa".into()), found: !self.idm.is_empty(), ..Default::default() }; // i18n-ok: norma
        if let Some(n) = self.ic() {
            c.title = Some(n);
        }
        c.push(Field::hex("hf-f-idm", hex_spaced(&self.idm)));
        if self.idm.len() == 8 {
            c.push(Field::raw(crate::tr!("hf-f-mfr-code"), hex(&self.idm[..2])).mono());
            c.push(Field::raw(crate::tr!("hf-f-card-id"), hex(&self.idm[2..])).mono());
        }
        c.push(Field::hex("hf-f-pmm", hex_spaced(&self.pmm)));
        if self.pmm.len() == 8 {
            for (k, b) in MRT_KEYS.iter().zip(&self.pmm[2..]) {
                let (a, n) = mrt(*b);
                c.push(Field::raw(crate::tr!(k), crate::tr!("hf-felica-mrt-val", a = format!("{a:.2}"), n = format!("{n:.2}"))));
            }
        }
        for (code, name) in &self.systems {
            let label = system_name(*code).map(|k| crate::tr!(k)).or_else(|| name.clone()).unwrap_or_else(|| crate::tr!("hf-unknown"));
            c.push(Field::raw(crate::tr!("hf-f-system", code = format!("{code:04X}")), label));
        }
        if self.is_lite() {
            c.badge("hf-felica-lite", Tone::Normal);
        }
        c
    }

    pub fn ic(&self) -> Option<String> {
        (self.pmm.len() >= 2).then(|| ic_name(self.pmm[0], self.pmm[1]).map(str::to_string)).flatten().or_else(|| self.ic_text.clone())
    }

    pub fn is_lite(&self) -> bool {
        self.pmm.len() >= 2 && matches!(self.pmm[1], 0xF0 | 0xF1 | 0xF2)
    }
}

// ---------------------------------------------------------------------------
// Servicios
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attr(pub u8);

impl Attr {
    /// Lectura sin autenticación (bit 0).
    pub fn public(self) -> bool {
        self.0 & 0x01 != 0
    }
    pub fn purse(self) -> bool {
        self.0 & 0x10 != 0
    }
    /// Clave i18n del tipo de servicio.
    pub fn kind(self) -> &'static str {
        if self.purse() {
            match (self.0 & 0x06) >> 1 {
                0 => "hf-felica-purse-direct",
                1 => "hf-felica-purse-cashback",
                2 => "hf-felica-purse-decrement",
                _ => "hf-felica-purse-ro",
            }
        } else {
            match (self.0 & 0x0C == 0x0C, self.0 & 0x02 != 0) {
                (true, true) => "hf-felica-cyclic-ro",
                (true, false) => "hf-felica-cyclic-rw",
                (false, true) => "hf-felica-random-ro",
                (false, false) => "hf-felica-random-rw",
            }
        }
    }
}

/// Servicio leído por `hf felica dump`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub code: u16,
    pub public: bool,
    pub header: String,
    pub blocks: Vec<(u16, Vec<u8>)>,
}

impl Service {
    pub fn attr(&self) -> Attr {
        Attr((self.code & 0x3F) as u8)
    }
}

/// `hf felica dump`: "Service XXXX | Public | Random | Read Only |" y filas "  NNNN | 16 bytes".
pub fn parse_dump(lines: &[String]) -> Vec<Service> {
    let mut out: Vec<Service> = Vec::new();
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = s.strip_prefix("Service ") {
            let Ok(code) = u16::from_str_radix(r.get(..4).unwrap_or(""), 16) else { continue };
            out.push(Service { code, public: r.contains("Public"), header: r[4..].trim().trim_matches('|').trim().to_string(), blocks: Vec::new() });
        } else if let (Some(svc), Some((n, d))) = (out.last_mut(), s.split_once('|')) {
            let Ok(n) = u16::from_str_radix(n.trim(), 16) else { continue };
            let d = leading_hex(d.trim());
            if d.len() == 16 {
                svc.blocks.push((n, d));
            }
        }
    }
    out
}

/// Registro del historial de transporte japonés (servicio 090F, 16 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitRecord {
    pub terminal: u8,
    pub process: u8,
    pub date: (u16, u8, u8),
    pub entry: (u8, u8),
    pub exit: (u8, u8),
    pub balance: u16,
    pub serial: u32,
}

/// Decodificación "best effort" del formato Suica/ICOCA/PASMO más difundido.
pub fn transit_record(b: &[u8]) -> Option<TransitRecord> {
    if b.len() != 16 || b.iter().all(|x| *x == 0) {
        return None;
    }
    let d = u16::from_be_bytes([b[4], b[5]]);
    Some(TransitRecord {
        terminal: b[0],
        process: b[1],
        date: (2000 + (d >> 9), ((d >> 5) & 0x0F) as u8, (d & 0x1F) as u8),
        entry: (b[6], b[7]),
        exit: (b[8], b[9]),
        balance: u16::from_le_bytes([b[10], b[11]]),
        serial: u32::from_be_bytes([0, b[12], b[13], b[14]]),
    })
}

// ---------------------------------------------------------------------------
// FeliCa Lite / Lite-S
// ---------------------------------------------------------------------------

/// Bloques del mapa Lite-S en el orden que usa Flipper (28 bloques).
pub const LITE_BLOCKS: [(u8, &str); 28] = [
    (0x00, "S_PAD0"),
    (0x01, "S_PAD1"),
    (0x02, "S_PAD2"),
    (0x03, "S_PAD3"),
    (0x04, "S_PAD4"),
    (0x05, "S_PAD5"),
    (0x06, "S_PAD6"),
    (0x07, "S_PAD7"),
    (0x08, "S_PAD8"),
    (0x09, "S_PAD9"),
    (0x0A, "S_PAD10"),
    (0x0B, "S_PAD11"),
    (0x0C, "S_PAD12"),
    (0x0D, "S_PAD13"),
    (0x0E, "REG"),
    (0x80, "RC"),
    (0x81, "MAC"),
    (0x82, "ID"),
    (0x83, "D_ID"),
    (0x84, "SER_C"),
    (0x85, "SYS_C"),
    (0x86, "CKV"),
    (0x87, "CK"),
    (0x88, "MC"),
    (0x90, "WCNT"),
    (0x91, "MAC_A"),
    (0x92, "STATE"),
    (0xA0, "CRC_CHECK"),
];

pub fn lite_name(n: u8) -> Option<&'static str> {
    LITE_BLOCKS.iter().find(|b| b.0 == n).map(|b| b.1)
}

/// Bloque de `litedump`: número, estado, bytes (si el cliente los imprime
/// en crudo) y texto decodificado por el cliente.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiteBlock {
    pub num: u8,
    pub status: (u8, u8),
    pub data: Option<Vec<u8>>,
    pub text: Vec<String>,
}

/// `hf felica litedump`: "block number %02x, status: %02x %02x" seguido de la
/// línea con el nombre del bloque.
pub fn parse_litedump(lines: &[String]) -> Vec<LiteBlock> {
    let mut out: Vec<LiteBlock> = Vec::new();
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = s.strip_prefix("block number ") {
            let (n, st) = r.split_once(", status:").unwrap_or((r, ""));
            let Ok(num) = u8::from_str_radix(n.trim(), 16) else { continue };
            let st = leading_hex(st.trim());
            out.push(LiteBlock { num, status: (st.first().copied().unwrap_or(0), st.get(1).copied().unwrap_or(0)), ..Default::default() });
        } else if s.starts_with("---") || s.is_empty() {
            continue;
        } else if let Some(b) = out.last_mut() {
            if b.data.is_none()
                && let Some((_, v)) = s.split_once(':')
            {
                let d = leading_hex(v.trim().trim_start_matches(':').trim());
                if d.len() == 16 {
                    b.data = Some(d);
                }
            }
            b.text.push(s.to_string());
        }
    }
    out
}

/// Volcado FeliCa Lite: IDm, PMm y los 28 bloques (`None` = no leído).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiteDump {
    pub idm: Vec<u8>,
    pub pmm: Vec<u8>,
    pub blocks: Vec<Option<Vec<u8>>>,
}

impl LiteDump {
    pub fn from_blocks(info: Option<&Info>, b: &[LiteBlock]) -> LiteDump {
        let blocks = LITE_BLOCKS.iter().map(|(n, _)| b.iter().find(|x| x.num == *n && x.status.0 == 0).and_then(|x| x.data.clone())).collect();
        LiteDump { idm: info.map(|i| i.idm.clone()).unwrap_or_default(), pmm: info.map(|i| i.pmm.clone()).unwrap_or_default(), blocks }
    }

    /// JSON documentado de la app: `FileType "felica lite"`, Card.IDm/PMm y
    /// bloques por número de bloque FeliCa en hex.
    pub fn to_json(&self) -> String {
        let mut blocks = serde_json::Map::new();
        for ((n, _), b) in LITE_BLOCKS.iter().zip(&self.blocks) {
            if let Some(b) = b {
                blocks.insert(format!("{n:02X}"), serde_json::Value::String(hex(b)));
            }
        }
        let v = serde_json::json!({"Created": "pm3gui", "FileType": "felica lite", "Card": {"IDm": hex(&self.idm), "PMm": hex(&self.pmm)}, "blocks": blocks});
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub fn from_json(t: &str) -> Result<LiteDump, String> {
        let v: serde_json::Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
        if v["FileType"].as_str() != Some("felica lite") {
            return Err(crate::tr!("hf-felica-bad-json"));
        }
        let g = |k: &str| v["Card"][k].as_str().and_then(unhex).unwrap_or_default();
        let blocks = LITE_BLOCKS.iter().map(|(n, _)| v["blocks"][format!("{n:02X}")].as_str().and_then(unhex)).collect();
        Ok(LiteDump { idm: g("IDm"), pmm: g("PMm"), blocks })
    }

    /// Flipper `.nfc` (formato unificado v4, `felica.c`): bloques de 18 bytes
    /// (SF1, SF2, 16 datos); los no leídos llevan SF1=FF.
    pub fn to_flipper(&self) -> String {
        let ic = (self.pmm.len() >= 2).then(|| ic_name(self.pmm[0], self.pmm[1])).flatten().unwrap_or("FeliCa Lite RC-S965");
        let mut s = String::from(
            "Filetype: Flipper NFC device\nVersion: 4\n# Device type can be ISO14443-3A, ISO14443-3B, ISO14443-4A, ISO14443-4B, ISO15693-3, FeliCa, NTAG/Ultralight, Mifare Classic, Mifare Plus, Mifare DESFire, SLIX, ST25TB, EMV\nDevice type: FeliCa\n",
        );
        s += &format!("# UID is common for all formats\nUID: {}\n# FeliCa specific data\nData format version: 4\n", hex_spaced(&self.idm));
        s += &format!("Manufacture id: {}\nManufacture parameter: {}\nIC Type: {ic}\n\n# Felica Lite specific data\n", hex_spaced(&self.idm), hex_spaced(&self.pmm));
        let read = self.blocks.iter().filter(|b| b.is_some()).count();
        s += &format!("Blocks total: {}\nBlocks read: {read}\n", self.blocks.len());
        for (i, b) in self.blocks.iter().enumerate() {
            let mut raw = match b {
                Some(_) => vec![0, 0],
                None => vec![0xFF, 0xFF],
            };
            raw.extend(b.clone().unwrap_or_else(|| vec![0; 16]));
            s += &format!("Block {i}: {}\n", hex_spaced(&raw));
        }
        s
    }

    pub fn from_flipper(t: &str) -> Result<LiteDump, String> {
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string()));
        if get("Device type:").as_deref() != Some("FeliCa") {
            return Err(crate::tr!("hf-flipper-wrong"));
        }
        let idm = get("Manufacture id:").and_then(|v| unhex(&v)).ok_or_else(|| crate::tr!("hf-flipper-bad"))?;
        let pmm = get("Manufacture parameter:").and_then(|v| unhex(&v)).unwrap_or_default();
        let blocks = (0..LITE_BLOCKS.len()).map(|i| get(&format!("Block {i}:")).and_then(|v| unhex(&v)).filter(|r| r.len() == 18 && r[0] == 0).map(|r| r[2..].to_vec())).collect();
        Ok(LiteDump { idm, pmm, blocks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    /// Formato de `info_felica` y `rqsyscode` (da509461b); IDm inventado.
    const INFO: &str = "\n[=] --- Tag Information ---------------------------\n\
[=] Primary IDm.... 0114B3E2A1C2D3E4\n\
[=]   Code......... 0114\n\
[=]   NFCID2.......     B3E2A1C2D3E4\n\
[=] PMM............ 100B4B428485D0FF\n\
[=]   IC code...... 100B ( FeliCa Standard RC-S9X4 )\n\
[=]   MRT..........     4B428485D0FF\n\
[=] Systems........ 2:\n\
[=]   Japan transit IC (Japan, transit)\n\
[=]     System Code.... 0003\n\
[=]     IDM............ 0114B3E2A1C2D3E4\n\
[=]   Common area\n\
[=]     System Code.... FE00\n";

    #[test]
    fn info_and_mrt() {
        let i = parse_info(&lines(INFO));
        assert_eq!(hex(&i.idm), "0114B3E2A1C2D3E4");
        assert_eq!(i.ic().as_deref(), Some("FeliCa Standard RC-S9X4 (Japan Transit IC)"));
        assert_eq!(i.systems.iter().map(|s| s.0).collect::<Vec<_>>(), vec![0x0003, 0xFE00]);
        // 0x4B: E=1, A=1, B=3 → 0.302·4·4 = 4.83 ms fijo, 0.302·2·4 = 2.42 ms por bloque.
        let (a, n) = mrt(0x4B);
        assert!((a - 4.833).abs() < 0.01 && (n - 2.417).abs() < 0.01, "{a} {n}");
        assert_eq!(parse_syscodes(&lines("[=] Systems........ 1\n[=]   88B4............. FeliCa Lite-S\n")), vec![(0x88B4, Some("FeliCa Lite-S".into()))]);
    }

    #[test]
    fn service_attrs_and_dump() {
        assert_eq!(Attr(0x0B).kind(), "hf-felica-random-ro");
        assert!(Attr(0x0B).public());
        assert_eq!(Attr(0x0F).kind(), "hf-felica-cyclic-ro");
        assert_eq!(Attr(0x17).kind(), "hf-felica-purse-ro");
        assert!(!Attr(0x10).public());
        let d = parse_dump(&lines(
            "[+] Service 090F | Public  | Cyclic | Read Only  |\n\
[+]  block | data  \n\
[+] -------+----------------------------------------\n\
[+]   0000 | 16 01 00 02 2C 6A E1 0E E1 13 A0 0F 00 00 42 00   \n\
[+] Service 1008 | Private | Random | Read/Write |\n\
[+]  PIN protected; skipping unauthenticated read.\n",
        ));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].code, 0x090F);
        assert!(d[0].public && !d[1].public);
        let r = transit_record(&d[0].blocks[0].1).unwrap();
        assert_eq!(r.date, (2022, 3, 10));
        assert_eq!(r.balance, 4000);
        assert_eq!((r.entry, r.exit), ((0xE1, 0x0E), (0xE1, 0x13)));
    }

    const LITEDUMP: &str = "[+] FeliCa lite - dump started\n\
[=] ------------------------------------------------------------------------------------\n\
block number 00, status: 00 00\n\
S_PAD0: 01  02  03  04  05  06  07  08  09  0a  0b  0c  0d  0e  0f  10  \n\
block number 80, status: 00 00\n\
Random Challenge, WO:  00  00  00  00  00  00  00  00  00  00  00  00  00  00  00  00   \n\
block number 92, status: 00 00\n\
State:\n\
Polling disabled: no\n\
Authenticated: no\n\
block number 87, status: 01 a1\n\
CK (card key), WO:   ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??  ??   \n";

    #[test]
    fn litedump_and_formats() {
        let b = parse_litedump(&lines(LITEDUMP));
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].data.as_deref(), Some(&(1u8..=16).collect::<Vec<_>>()[..]));
        assert_eq!(b[2].text, vec!["State:", "Polling disabled: no", "Authenticated: no"]);
        assert_eq!(b[3].status, (1, 0xA1));
        assert_eq!(lite_name(0x88), Some("MC"));
        let i = parse_info(&lines("[+] IDm: 01FE010203040506\n[=] PMM............ 00F1000000014300\n"));
        assert!(i.is_lite());
        let d = LiteDump::from_blocks(Some(&i), &b);
        assert_eq!(d.blocks.iter().filter(|x| x.is_some()).count(), 2);
        assert_eq!(LiteDump::from_json(&d.to_json()).unwrap(), d);
        assert_eq!(LiteDump::from_flipper(&d.to_flipper()).unwrap(), d);
        assert!(d.to_flipper().contains("IC Type: FeliCa Lite-S RC-S966"));
    }
}
