//! `.rfid` de Flipper (`Filetype: Flipper RFID key`, versión 1):
//!
//! ```text
//! Filetype: Flipper RFID key
//! Version: 1
//! Key type: EM4100
//! Data: 01 23 45 67 89
//! ```
//!
//! `Key type` es el nombre del protocolo en el firmware y `Data` sus datos
//! decodificados, con un tamaño fijo por protocolo (`LfRfidFileFormat.md` y
//! `lib/lfrfid/protocols/protocol_*.c`, commit 430e9978c6e744e58a19f50d28df90b85cf31612).
//! El significado de los bytes de cada protocolo lo conoce `crate::lf`.

use super::spaced_hex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfidFile {
    pub key_type: String,
    pub data: Vec<u8>,
}

/// Nombres de protocolo del firmware oficial y tamaño de `Data` en bytes.
pub const KEY_TYPES: [(&str, usize); 26] = [
    ("EM4100", 5),
    ("EM4100/32", 5),
    ("EM4100/16", 5),
    ("Electra", 8),
    ("H10301", 3),
    ("Idteck", 8),
    ("Indala26", 4),
    ("Indala224", 28),
    ("IoProxXSF", 4),
    ("AWID", 9),
    ("FDX-A", 5),
    ("FDX-B", 11),
    ("HIDProx", 6),
    ("HIDExt", 12),
    ("Pyramid", 4),
    ("PyramidExt", 13),
    ("Viking", 4),
    ("Jablotron", 5),
    ("Paradox", 6),
    ("PAC/Stanley", 4),
    ("Keri", 4),
    ("Gallagher", 8),
    ("GProxII", 12),
    ("Noralsy", 12),
    ("Nexwatch", 8),
    ("Radio Key", 6),
];

/// Tamaño esperado de `Data` para un tipo (sin distinguir mayúsculas).
pub fn data_size(key_type: &str) -> Option<usize> {
    KEY_TYPES.iter().find(|(k, _)| k.eq_ignore_ascii_case(key_type)).map(|(_, n)| *n)
}

/// Nombre canónico (`"ioproxxsf"` → `"IoProxXSF"`).
pub fn canonical(key_type: &str) -> Option<&'static str> {
    KEY_TYPES.iter().find(|(k, _)| k.eq_ignore_ascii_case(key_type)).map(|(k, _)| *k)
}

impl RfidFile {
    pub fn new(key_type: &str, data: &[u8]) -> RfidFile {
        RfidFile { key_type: key_type.to_string(), data: data.to_vec() }
    }

    /// `true` si el tipo es del firmware oficial y el tamaño cuadra.
    #[allow(dead_code)] // API de contrato para A/C
    pub fn is_official(&self) -> bool {
        data_size(&self.key_type) == Some(self.data.len())
    }
}

pub fn to_string(f: &RfidFile) -> String {
    format!("Filetype: Flipper RFID key\nVersion: 1\nKey type: {}\nData: {}\n", f.key_type, spaced_hex(&f.data))
}

/// Lee el fichero. Admite también el tipo antiguo `I40134` (3 bytes FC/CN),
/// que el firmware convierte a `Indala26` al cargarlo; aquí se hace lo mismo.
/// Los tipos que no son del firmware oficial (p. ej. `Hitag1` de firmwares
/// modificados) se devuelven tal cual: quien los use decide qué hacer.
pub fn parse(text: &str) -> Result<RfidFile, String> {
    let mut filetype = None;
    let mut version = None;
    let mut key_type = None;
    let mut data = None;
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((k, v)) = l.split_once(':') else { return Err(format!("line without ':': {l}")) };
        let v = v.trim();
        match k.trim() {
            "Filetype" => filetype = Some(v.to_string()),
            "Version" => version = v.parse::<u32>().ok(),
            "Key type" => key_type = Some(v.to_string()),
            "Data" => {
                let bytes: Result<Vec<u8>, _> = v.split_whitespace().map(|t| u8::from_str_radix(t, 16)).collect();
                data = Some(bytes.map_err(|_| format!("bad Data: {v}"))?);
            }
            _ => {}
        }
    }
    if filetype.as_deref() != Some("Flipper RFID key") {
        return Err("not a Flipper RFID file".into());
    }
    if version != Some(1) {
        return Err("unsupported version".into());
    }
    let key_type = key_type.ok_or("missing Key type")?;
    let data = data.ok_or("missing Data")?;
    if key_type == "I40134" {
        if data.len() != 3 {
            return Err("I40134: 3 bytes expected".into());
        }
        return Ok(RfidFile::new("Indala26", &indala26_from_legacy(&data)));
    }
    match canonical(&key_type) {
        Some(k) => {
            let n = data_size(k).unwrap_or(0);
            if data.len() != n {
                return Err(format!("{k}: {n} bytes expected, {} found", data.len()));
            }
            Ok(RfidFile::new(k, &data))
        }
        None => Ok(RfidFile { key_type, data }),
    }
}

fn get_bit(d: &[u8], i: usize) -> bool {
    d[i / 8] >> (7 - i % 8) & 1 == 1
}

fn set_bit(d: &mut [u8], i: usize, v: bool) {
    if v {
        d[i / 8] |= 1 << (7 - i % 8);
    } else {
        d[i / 8] &= !(1 << (7 - i % 8));
    }
}

/// `lfrfid_dict_protocol_indala_data` (lfrfid_dict_file.c): FC(8)+CN(16) → 4 bytes Indala26.
fn indala26_from_legacy(data: &[u8]) -> [u8; 4] {
    const FC: [usize; 8] = [24, 16, 11, 14, 15, 20, 6, 25];
    const CN: [usize; 16] = [9, 12, 10, 7, 19, 3, 2, 18, 13, 0, 4, 21, 23, 26, 17, 8];
    let mut out = [0u8; 4];
    for (i, p) in FC.iter().enumerate() {
        set_bit(&mut out, *p, get_bit(data, i));
    }
    for (i, p) in CN.iter().enumerate() {
        set_bit(&mut out, *p, get_bit(data, 8 + i));
    }
    let v = (data[0] as u32) << 16 | (data[1] as u32) << 8 | data[2] as u32;
    let chk = [14, 12, 9, 8, 6, 5, 2, 0].iter().map(|s| (v >> s) & 1).sum::<u32>() & 1;
    set_bit(&mut out, 27, chk == 0);
    set_bit(&mut out, 28, chk == 1);
    let even = (12..24).filter(|i| (v >> i) & 1 == 1).count();
    set_bit(&mut out, 1, even % 2 == 1);
    let odd = 1 + (0..12).filter(|i| (v >> i) & 1 == 1).count();
    set_bit(&mut out, 5, odd % 2 == 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_validation() {
        let src = "Filetype: Flipper RFID key\nVersion: 1\nKey type: EM4100\nData: 01 23 45 67 89\n";
        let f = parse(src).unwrap();
        assert_eq!(f, RfidFile::new("EM4100", &[0x01, 0x23, 0x45, 0x67, 0x89]));
        assert!(f.is_official());
        assert_eq!(to_string(&f), src);
        // Nombre con otra capitalización → canónico.
        let f = parse("Filetype: Flipper RFID key\nVersion: 1\nKey type: ioproxxsf\nData: 65 01 05 39\n").unwrap();
        assert_eq!(f.key_type, "IoProxXSF");
        // Tamaño incorrecto.
        assert!(parse("Filetype: Flipper RFID key\nVersion: 1\nKey type: H10301\nData: 01 02\n").is_err());
        // Tipo no oficial: se conserva.
        let f = parse("Filetype: Flipper RFID key\nVersion: 1\nKey type: Hitag1\nData: 11 22 33 44\n").unwrap();
        assert!(!f.is_official());
        assert!(parse("Filetype: Flipper NFC device\nVersion: 1\n").is_err());
        assert!(parse("Filetype: Flipper RFID key\nVersion: 2\nKey type: EM4100\nData: 01 23 45 67 89\n").is_err());
    }

    #[test]
    fn legacy_i40134() {
        let f = parse("Filetype: Flipper RFID key\nVersion: 1\nKey type: I40134\nData: 00 00 00\n").unwrap();
        assert_eq!(f.key_type, "Indala26");
        // Todo a cero: checksum par → bit 27; paridad impar del bloque bajo → bit 5.
        let mut want = [0u8; 4];
        set_bit(&mut want, 27, true);
        set_bit(&mut want, 5, true);
        assert_eq!(f.data, want);
        for (k, n) in KEY_TYPES {
            assert_eq!(data_size(k), Some(n));
        }
    }
}
