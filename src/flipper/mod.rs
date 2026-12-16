//! Ficheros de Flipper Zero: `.nfc` neutro (v2/v3/v4), `.rfid`, `.picopass` y
//! diccionarios de claves.
//!
//! Formatos según la documentación oficial de flipperdevices/flipperzero-firmware
//! (`documentation/file_formats/NfcFileFormats.md` y `LfRfidFileFormat.md`,
//! commit 430e9978c6e744e58a19f50d28df90b85cf31612) y la app Picopass
//! (bettse/picopass `picopass_device.c`, commit 793e4e6d15a4a9675aa683ca638872c4c01ef8a7).
//! Este módulo no conoce los modelos de tarjeta: las conversiones a MIFARE,
//! Ultralight… las hace cada paquete (las LF en `crate::lf`).

pub mod nfc;
pub mod picopass;
pub mod rfid;

/// `"0A 1B ??"` → bytes; `None` en las posiciones `??`. Error si un token no es hex.
pub fn parse_hex_tokens(s: &str) -> Result<Vec<Option<u8>>, String> {
    s.split_whitespace()
        .map(|t| if t == "??" { Ok(None) } else { u8::from_str_radix(t, 16).map(Some).map_err(|_| format!("hex: {t}")) })
        .collect()
}

/// Bytes en hex mayúsculas separados por espacios (estilo Flipper).
pub fn spaced_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

/// Tipo de fichero por la cabecera `Filetype:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Nfc,
    Rfid,
    Picopass,
    /// Lista de claves (sin cabecera `Filetype:`), p. ej. `mf_classic_dict.nfc`.
    KeyList,
    Unknown,
}

pub fn detect(text: &str) -> FileKind {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    match first.strip_prefix("Filetype:").map(str::trim) {
        Some("Flipper NFC device") => FileKind::Nfc,
        Some("Flipper RFID key") => FileKind::Rfid,
        Some("Flipper Picopass device") => FileKind::Picopass,
        Some(_) => FileKind::Unknown,
        None => {
            let keys = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
            if !keys.is_empty() && keys.iter().all(|k| k.len() >= 8 && k.len() % 2 == 0 && k.chars().all(|c| c.is_ascii_hexdigit())) {
                FileKind::KeyList
            } else {
                FileKind::Unknown
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kinds() {
        assert_eq!(detect("Filetype: Flipper NFC device\nVersion: 4\n"), FileKind::Nfc);
        assert_eq!(detect("\nFiletype: Flipper RFID key\n"), FileKind::Rfid);
        assert_eq!(detect("Filetype: Flipper Picopass device\n"), FileKind::Picopass);
        assert_eq!(detect("# Standard keys\nFFFFFFFFFFFF\nA0A1A2A3A4A5\n"), FileKind::KeyList);
        assert_eq!(detect("Filetype: Flipper SubGhz Key File\n"), FileKind::Unknown);
        assert_eq!(detect("hola mundo"), FileKind::Unknown);
        assert_eq!(parse_hex_tokens("0A ?? ff").unwrap(), vec![Some(0x0A), None, Some(0xFF)]);
        assert!(parse_hex_tokens("0G").is_err());
        assert_eq!(spaced_hex(&[1, 0xAB]), "01 AB");
    }
}
