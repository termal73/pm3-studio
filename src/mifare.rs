//! Modelo de volcado MIFARE Classic: sectores, bloques trailer, bits de acceso
//! y lectura/escritura en los formatos del cliente (.bin, .eml, .json).

use crate::parse::hf::MfcSize;
use std::path::Path;

pub const BLOCK_LEN: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Dump {
    pub blocks: Vec<[u8; BLOCK_LEN]>,
    /// Bytes desconocidos (en .eml aparecen como `--`), por bloque.
    pub unknown: Vec<[bool; BLOCK_LEN]>,
    pub size: MfcSize,
}

/// Número de sector al que pertenece un bloque.
pub fn sector_of(block: usize) -> usize {
    if block < 128 { block / 4 } else { 32 + (block - 128) / 16 }
}

pub fn first_block(sector: usize) -> usize {
    if sector < 32 { sector * 4 } else { 128 + (sector - 32) * 16 }
}

pub fn blocks_in_sector(sector: usize) -> usize {
    if sector < 32 { 4 } else { 16 }
}

pub fn trailer_of(sector: usize) -> usize {
    first_block(sector) + blocks_in_sector(sector) - 1
}

pub fn is_trailer(block: usize) -> bool {
    trailer_of(sector_of(block)) == block
}

/// Índice de grupo de bits de acceso (0..=3) para un bloque dentro de su sector.
/// En sectores de 16 bloques, los grupos 0..2 cubren 5 bloques cada uno.
pub fn access_group(block: usize) -> usize {
    let s = sector_of(block);
    let off = block - first_block(s);
    if blocks_in_sector(s) == 4 { off } else if off == 15 { 3 } else { off / 5 }
}

impl Dump {
    pub fn new(size: MfcSize) -> Self {
        let mut d = Dump {
            blocks: vec![[0u8; 16]; size.blocks()],
            unknown: vec![[false; 16]; size.blocks()],
            size,
        };
        // Trailers de fábrica: FFFFFFFFFFFF FF078069 FFFFFFFFFFFF
        for s in 0..size.sectors() {
            d.blocks[trailer_of(s)] = TRANSPORT_TRAILER;
        }
        d
    }

    pub fn from_blocks(blocks: Vec<[u8; 16]>) -> Result<Self, String> {
        let size = MfcSize::from_blocks(blocks.len()).ok_or_else(|| {
            format!(
                "El volcado tiene {} bloques; se esperaban 20 (Mini), 64 (1K), 128 (2K) o 256 (4K).",
                blocks.len()
            )
        })?;
        let n = blocks.len();
        Ok(Dump { blocks, unknown: vec![[false; 16]; n], size })
    }

    pub fn sectors(&self) -> usize {
        self.size.sectors()
    }

    pub fn uid(&self) -> String {
        // UID de 4 bytes (el caso habitual en Classic); los de 7 bytes también se
        // leen del bloque 0 pero no se pueden distinguir sin el ATQA.
        hex(&self.blocks[0][..4])
    }

    pub fn key_a(&self, sector: usize) -> [u8; 6] {
        let t = &self.blocks[trailer_of(sector)];
        t[0..6].try_into().unwrap_or([0; 6])
    }

    pub fn key_b(&self, sector: usize) -> [u8; 6] {
        let t = &self.blocks[trailer_of(sector)];
        t[10..16].try_into().unwrap_or([0; 6])
    }

    pub fn access(&self, sector: usize) -> Result<AccessBits, AccessError> {
        let t = &self.blocks[trailer_of(sector)];
        AccessBits::decode([t[6], t[7], t[8]])
    }

    pub fn set_block_hex(&mut self, block: usize, hex_str: &str) -> Result<(), String> {
        let bytes = parse_hex(hex_str)?;
        if bytes.len() != 16 {
            return Err(format!("Un bloque son 16 bytes (32 caracteres hex); has puesto {}.", bytes.len()));
        }
        self.blocks[block].copy_from_slice(&bytes);
        self.unknown[block] = [false; 16];
        Ok(())
    }

    // ---- Carga ---------------------------------------------------------------

    pub fn load(path: &Path) -> Result<Self, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let data = std::fs::read(path).map_err(|e| format!("No se pudo leer {}: {e}", path.display()))?;
        match ext.as_str() {
            "bin" | "mfd" | "dump" => Self::from_bin(&data),
            "eml" => Self::from_eml(&String::from_utf8_lossy(&data)),
            "json" => Self::from_json(&String::from_utf8_lossy(&data)),
            _ => Err("Formato no reconocido: usa .bin, .eml o .json".into()),
        }
    }

    pub fn from_bin(data: &[u8]) -> Result<Self, String> {
        if data.len() % 16 != 0 {
            return Err(format!("Tamaño {} no es múltiplo de 16 bytes.", data.len()));
        }
        let blocks = data.chunks(16).map(|c| c.try_into().unwrap_or([0; 16])).collect();
        Self::from_blocks(blocks)
    }

    pub fn from_eml(text: &str) -> Result<Self, String> {
        let mut blocks = Vec::new();
        let mut unknown = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            if l.len() != 32 {
                return Err(format!("Línea {}: se esperaban 32 caracteres hex.", n + 1));
            }
            let mut b = [0u8; 16];
            let mut u = [false; 16];
            for i in 0..16 {
                let pair = &l[i * 2..i * 2 + 2];
                if pair == "--" {
                    u[i] = true;
                } else {
                    b[i] = u8::from_str_radix(pair, 16).map_err(|_| format!("Línea {}: hex inválido '{pair}'.", n + 1))?;
                }
            }
            blocks.push(b);
            unknown.push(u);
        }
        let mut d = Self::from_blocks(blocks)?;
        d.unknown = unknown;
        Ok(d)
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("JSON inválido: {e}"))?;
        let blocks_obj = v
            .get("blocks")
            .and_then(|b| b.as_object())
            .ok_or("El JSON no contiene el objeto \"blocks\" de un volcado MIFARE.")?;
        let n = blocks_obj.keys().filter_map(|k| k.parse::<usize>().ok()).max().map(|m| m + 1).unwrap_or(0);
        let mut blocks = vec![[0u8; 16]; n];
        let mut unknown = vec![[false; 16]; n];
        for (k, val) in blocks_obj {
            let i: usize = k.parse().map_err(|_| format!("Clave de bloque inválida: {k}"))?;
            let s = val.as_str().unwrap_or("");
            for j in 0..16 {
                let pair = s.get(j * 2..j * 2 + 2).unwrap_or("--");
                if pair == "--" {
                    unknown[i][j] = true;
                } else {
                    blocks[i][j] = u8::from_str_radix(pair, 16).map_err(|_| format!("Bloque {i}: hex inválido."))?;
                }
            }
        }
        let mut d = Self::from_blocks(blocks)?;
        d.unknown = unknown;
        Ok(d)
    }

    // ---- Guardado ------------------------------------------------------------

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let bytes = match ext.as_str() {
            "bin" | "mfd" | "dump" => self.to_bin(),
            "eml" => self.to_eml().into_bytes(),
            "json" => self.to_json().into_bytes(),
            _ => return Err("Usa la extensión .bin, .eml o .json".into()),
        };
        std::fs::write(path, bytes).map_err(|e| format!("No se pudo guardar {}: {e}", path.display()))
    }

    pub fn to_bin(&self) -> Vec<u8> {
        self.blocks.iter().flat_map(|b| b.iter().copied()).collect()
    }

    pub fn to_eml(&self) -> String {
        let mut s = String::new();
        for (b, u) in self.blocks.iter().zip(&self.unknown) {
            for i in 0..16 {
                if u[i] {
                    s.push_str("--");
                } else {
                    s.push_str(&format!("{:02X}", b[i]));
                }
            }
            s.push('\n');
        }
        s
    }

    /// Formato JSON "mfc v2" del cliente RRG.
    pub fn to_json(&self) -> String {
        let mut blocks = serde_json::Map::new();
        for (i, b) in self.blocks.iter().enumerate() {
            let mut h = String::new();
            for j in 0..16 {
                if self.unknown[i][j] {
                    h.push_str("--");
                } else {
                    h.push_str(&format!("{:02X}", b[j]));
                }
            }
            blocks.insert(i.to_string(), serde_json::Value::String(h));
        }
        let mut keys = serde_json::Map::new();
        for s in 0..self.sectors() {
            let t = &self.blocks[trailer_of(s)];
            keys.insert(
                s.to_string(),
                serde_json::json!({
                    "KeyA": hex(&t[0..6]),
                    "KeyB": hex(&t[10..16]),
                    "AccessConditions": hex(&t[6..10]),
                }),
            );
        }
        let b0 = &self.blocks[0];
        let v = serde_json::json!({
            "Created": "pm3gui",
            "FileType": "mfc v2",
            "Card": {
                "UID": hex(&b0[0..4]),
                "SAK": format!("{:02X}", b0[5]),
                "ATQA": format!("{:02X}{:02X}", b0[6], b0[7]),
            },
            "blocks": blocks,
            "SectorKeys": keys,
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    /// Fichero de claves binario del cliente: todas las A y luego todas las B.
    pub fn keys_bin(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for s in 0..self.sectors() {
            out.extend_from_slice(&self.key_a(s));
        }
        for s in 0..self.sectors() {
            out.extend_from_slice(&self.key_b(s));
        }
        out
    }
}

pub const TRANSPORT_TRAILER: [u8; 16] =
    [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x07, 0x80, 0x69, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    /// Los bits invertidos no coinciden: el sector quedaría bloqueado.
    Inconsistent,
}

/// Bits C1 C2 C3 para los 4 grupos (0..2 = datos, 3 = trailer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessBits {
    pub groups: [(bool, bool, bool); 4],
}

impl AccessBits {
    pub fn decode(b: [u8; 3]) -> Result<Self, AccessError> {
        let (b6, b7, b8) = (b[0], b[1], b[2]);
        let c1 = b7 >> 4;
        let c2 = b8 & 0x0F;
        let c3 = b8 >> 4;
        let nc1 = b6 & 0x0F;
        let nc2 = b6 >> 4;
        let nc3 = b7 & 0x0F;
        if c1 != (!nc1 & 0x0F) || c2 != (!nc2 & 0x0F) || c3 != (!nc3 & 0x0F) {
            return Err(AccessError::Inconsistent);
        }
        let mut groups = [(false, false, false); 4];
        for (i, g) in groups.iter_mut().enumerate() {
            *g = ((c1 >> i) & 1 == 1, (c2 >> i) & 1 == 1, (c3 >> i) & 1 == 1);
        }
        Ok(AccessBits { groups })
    }

    pub fn encode(&self) -> [u8; 3] {
        let mut c1 = 0u8;
        let mut c2 = 0u8;
        let mut c3 = 0u8;
        for (i, g) in self.groups.iter().enumerate() {
            c1 |= (g.0 as u8) << i;
            c2 |= (g.1 as u8) << i;
            c3 |= (g.2 as u8) << i;
        }
        let b6 = ((!c2 & 0x0F) << 4) | (!c1 & 0x0F);
        let b7 = (c1 << 4) | (!c3 & 0x0F);
        let b8 = (c3 << 4) | c2;
        [b6, b7, b8]
    }

    pub fn bits_str(g: (bool, bool, bool)) -> String {
        format!("{}{}{}", g.0 as u8, g.1 as u8, g.2 as u8)
    }
}

/// Permisos de un bloque de datos: (leer, escribir, incrementar, decrementar/transferir/restaurar).
pub fn data_permissions(g: (bool, bool, bool)) -> [&'static str; 4] {
    match g {
        (false, false, false) => ["A|B", "A|B", "A|B", "A|B"],
        (false, true, false) => ["A|B", "nunca", "nunca", "nunca"],
        (true, false, false) => ["A|B", "B", "nunca", "nunca"],
        (true, true, false) => ["A|B", "B", "B", "A|B"],
        (false, false, true) => ["A|B", "nunca", "nunca", "A|B"],
        (false, true, true) => ["B", "B", "nunca", "nunca"],
        (true, false, true) => ["B", "nunca", "nunca", "nunca"],
        (true, true, true) => ["nunca", "nunca", "nunca", "nunca"],
    }
}

/// Resumen en español de un grupo de datos.
pub fn data_summary(g: (bool, bool, bool)) -> &'static str {
    match g {
        (false, false, false) => "Configuración de transporte: lectura y escritura con A o B",
        (false, true, false) => "Solo lectura (A o B)",
        (true, false, false) => "Lectura A|B, escritura solo con B",
        (true, true, false) => "Bloque de valor: recarga con B, cargo con A|B",
        (false, false, true) => "Bloque de valor sin recarga: solo cargo con A|B",
        (false, true, true) => "Lectura y escritura solo con clave B",
        (true, false, true) => "Solo lectura con clave B",
        (true, true, true) => "Bloqueado: sin acceso",
    }
}

/// Permisos del trailer: (escribir A, leer bits, escribir bits, leer B, escribir B).
pub fn trailer_permissions(g: (bool, bool, bool)) -> [&'static str; 5] {
    match g {
        (false, false, false) => ["A", "A", "nunca", "A", "A"],
        (false, true, false) => ["nunca", "A", "nunca", "A", "nunca"],
        (true, false, false) => ["B", "A|B", "nunca", "nunca", "B"],
        (true, true, false) => ["nunca", "A|B", "nunca", "nunca", "nunca"],
        (false, false, true) => ["A", "A", "A", "A", "A"],
        (false, true, true) => ["B", "A|B", "B", "nunca", "B"],
        (true, false, true) => ["nunca", "A|B", "B", "nunca", "nunca"],
        (true, true, true) => ["nunca", "A|B", "nunca", "nunca", "nunca"],
    }
}

pub fn trailer_summary(g: (bool, bool, bool)) -> &'static str {
    match g {
        (false, false, false) => "Clave B legible: la clave A gestiona todo salvo los bits",
        (false, true, false) => "Claves congeladas; la clave B es legible con A",
        (true, false, false) => "La clave B gestiona las claves; bits congelados",
        (true, true, false) => "Todo congelado (solo lectura de bits)",
        (false, false, true) => "Transporte: la clave A lo controla todo (clave B legible)",
        (false, true, true) => "La clave B lo controla todo (configuración habitual)",
        (true, false, true) => "La clave B solo puede cambiar los bits de acceso",
        (true, true, true) => "Trailer congelado por completo",
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

pub fn parse_hex(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() % 2 != 0 {
        return Err("Número impar de caracteres hex.".into());
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).map_err(|_| format!("'{}' no es hex.", &clean[i..i + 2])))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry() {
        assert_eq!(sector_of(3), 0);
        assert_eq!(sector_of(127), 31);
        assert_eq!(sector_of(128), 32);
        assert_eq!(sector_of(255), 39);
        assert!(is_trailer(3));
        assert!(is_trailer(143));
        assert!(!is_trailer(142));
        assert_eq!(trailer_of(39), 255);
        assert_eq!(access_group(128), 0);
        assert_eq!(access_group(133), 1);
        assert_eq!(access_group(142), 2);
        assert_eq!(access_group(143), 3);
    }

    #[test]
    fn transport_access_bits() {
        let a = AccessBits::decode([0xFF, 0x07, 0x80]).unwrap();
        assert_eq!(a.groups[0], (false, false, false));
        assert_eq!(a.groups[3], (false, false, true));
        assert_eq!(a.encode(), [0xFF, 0x07, 0x80]);
        assert_eq!(trailer_summary(a.groups[3]), "Transporte: la clave A lo controla todo (clave B legible)");
    }

    #[test]
    fn common_access_bits_roundtrip() {
        // 7F 07 88 (bloques A|B lectura / B escritura, trailer 011)
        for bytes in [[0x7F, 0x07, 0x88], [0x78, 0x77, 0x88], [0x08, 0x77, 0x8F], [0xFF, 0x07, 0x80]] {
            let a = AccessBits::decode(bytes).unwrap();
            assert_eq!(a.encode(), bytes, "{bytes:02X?}");
        }
        let a = AccessBits::decode([0x78, 0x77, 0x88]).unwrap();
        assert_eq!(a.groups[3], (false, true, true));
        assert_eq!(data_permissions(a.groups[0]), ["A|B", "B", "nunca", "nunca"]);
    }

    #[test]
    fn inconsistent_access_bits() {
        assert_eq!(AccessBits::decode([0x00, 0x00, 0x00]), Err(AccessError::Inconsistent));
    }

    #[test]
    fn formats_roundtrip() {
        let mut d = Dump::new(MfcSize::K1);
        d.set_block_hex(0, "3AF73501F90804006263646566676869").unwrap();
        d.set_block_hex(4, "00112233445566778899AABBCCDDEEFF").unwrap();
        let bin = Dump::from_bin(&d.to_bin()).unwrap();
        assert_eq!(bin, d);
        let eml = Dump::from_eml(&d.to_eml()).unwrap();
        assert_eq!(eml, d);
        let json = Dump::from_json(&d.to_json()).unwrap();
        assert_eq!(json, d);
        assert_eq!(d.uid(), "3AF73501");
        assert_eq!(d.keys_bin().len(), 16 * 12);
        assert!(d.access(5).is_ok());
    }

    #[test]
    fn eml_unknown_bytes() {
        let mut text = String::new();
        for i in 0..64 {
            if i == 7 {
                text.push_str("------------FF078069------------\n");
            } else {
                text.push_str("00000000000000000000000000000000\n");
            }
        }
        let d = Dump::from_eml(&text).unwrap();
        assert!(d.unknown[7][0]);
        assert!(!d.unknown[7][6]);
        assert_eq!(d.to_eml().lines().nth(7), Some("------------FF078069------------"));
    }

    #[test]
    fn rejects_bad_sizes() {
        assert!(Dump::from_bin(&[0u8; 100]).is_err());
        assert!(Dump::from_bin(&[0u8; 32]).is_err());
        assert!(Dump::new(MfcSize::K4).blocks.len() == 256);
    }

    #[test]
    fn json_from_client_format() {
        // Estructura mínima producida por el cliente (fileutils.c, "mfc v2").
        let mut blocks = String::new();
        for i in 0..64 {
            let v = if i % 4 == 3 { "FFFFFFFFFFFFFF078069FFFFFFFFFFFF" } else { "00000000000000000000000000000000" };
            blocks.push_str(&format!("\"{i}\": \"{v}\"{}", if i < 63 { "," } else { "" }));
        }
        let json = format!("{{\"Created\":\"proxmark3\",\"FileType\":\"mfc v2\",\"Card\":{{\"UID\":\"00000000\"}},\"blocks\":{{{blocks}}}}}");
        let d = Dump::from_json(&json).unwrap();
        assert_eq!(d.size, MfcSize::K1);
        assert_eq!(hex(&d.key_a(15)), "FFFFFFFFFFFF");
    }
}
