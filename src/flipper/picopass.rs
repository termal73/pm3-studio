//! `.picopass` de la app Picopass del Flipper (iCLASS):
//!
//! ```text
//! Filetype: Flipper Picopass device
//! Version: 1
//! Credential: 00 00 00 00 00 00 00 00
//! # Picopass blocks
//! Block 0: 2A D4 C8 01 1F 00 12 E0
//! Block 1: 12 FF FF FF 7F 1F FF 3C
//! ...
//! ```
//!
//! Bloques de 8 bytes; los no leídos se escriben `?? ?? ?? ?? ?? ?? ?? ??`
//! (bettse/picopass `picopass_device.c`, `unknown_block`). El número de bloques
//! lo marca el primer byte del bloque 1 (límite de aplicación).

use super::parse_hex_tokens;

/// Máximo de bloques aceptados (iCLASS llega a 256).
const MAX_BLOCKS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PicopassFile {
    pub version: u32,
    /// Credencial PACS descifrada que guarda la app (8 bytes), si la hay.
    pub credential: Option<[u8; 8]>,
    pub blocks: Vec<Option<[u8; 8]>>,
}

impl PicopassFile {
    /// CSN (bloque 0).
    pub fn csn(&self) -> Option<[u8; 8]> {
        self.blocks.first().copied().flatten()
    }
}

pub fn parse(text: &str) -> Result<PicopassFile, String> {
    let mut f = PicopassFile { version: 0, credential: None, blocks: Vec::new() };
    let mut header = false;
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((k, v)) = l.split_once(':') else { return Err(format!("line without ':': {l}")) };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "Filetype" => {
                if v != "Flipper Picopass device" {
                    return Err(format!("not a Picopass file: {v}"));
                }
                header = true;
            }
            "Version" => f.version = v.parse().map_err(|_| format!("bad version {v}"))?,
            "Credential" => {
                let b: Vec<u8> = parse_hex_tokens(v)?.into_iter().map(|x| x.unwrap_or(0)).collect();
                f.credential = b.try_into().ok();
            }
            k if k.starts_with("Block ") => {
                let n: usize = k[6..].trim().parse().map_err(|_| format!("bad block {k}"))?;
                // Límite: un `Block 999999999999` haría reservar memoria sin fin.
                if n >= MAX_BLOCKS {
                    return Err(format!("{k}: block out of range"));
                }
                let toks = parse_hex_tokens(v)?;
                if toks.len() != 8 {
                    return Err(format!("{k}: {} bytes", toks.len()));
                }
                let block = if toks.iter().all(Option::is_some) {
                    let b: Vec<u8> = toks.into_iter().flatten().collect();
                    b.try_into().ok()
                } else {
                    None
                };
                if f.blocks.len() <= n {
                    f.blocks.resize(n + 1, None);
                }
                f.blocks[n] = block;
            }
            _ => {}
        }
    }
    if !header {
        return Err("missing Filetype".into());
    }
    if f.blocks.len() < 6 {
        return Err(format!("only {} blocks", f.blocks.len()));
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../tests/samples/flipper/legacy_standard.picopass");

    #[test]
    fn roundtrip_and_fields() {
        let f = parse(SAMPLE).unwrap();
        assert_eq!(f.version, 1);
        assert_eq!(f.blocks.len(), 0x12);
        assert_eq!(f.csn().unwrap()[7], 0xE0);
        assert_eq!(f.credential.unwrap()[7], 0x52);
        // Bloque 2 (e-purse) sin leer.
        assert!(f.blocks[2].is_none());
        assert!(parse("Filetype: Flipper NFC device\nVersion: 4\n").is_err());
    }
}
