//! Escritura de mensajes NDEF en cada tipo de etiqueta que el cliente sabe
//! escribir (build da509461b, comprobado en `assets/commands.json`):
//!
//! - Tipo 1 (Topaz): `hf topaz wrbl --blk N -d <8 bytes>`; zona de datos
//!   estática desde el byte 12 del bloque 1 (los bytes 8–11 son el CC).
//! - Tipo 2 (Ultralight/NTAG): `hf mfu wrbl -b N -d <4 bytes> [-k]` desde la página 4.
//! - Tipo 4 (ISO 14443-4 con aplicación NDEF, ST25TA, DESFire NDEF):
//!   `hf 14a ndefwrite -d <NLEN + mensaje>`.
//! - NTAG 424 DNA: `hf ntag424 write --fileno 2 --keyno K -k <clave> -o 0 -d <NLEN + mensaje> -m <modo>`.
//! - Tipo 5 (ISO 15693): `hf 15 wrbl -* -b N -d <4 bytes>` desde el bloque 1
//!   (el bloque 0 es el CC).
//! - MIFARE Classic (MAD + NDEF): `hf mf ndefwrite -d <TLV> --1k|--2k|--4k|--mini`.
//! - MIFARE Plus: `hf mfp ndefwrite -d <TLV>`.
//!
//! Tras escribir se vuelve a leer (`ndefread -f`, `hf topaz info -f` o
//! `hf 15 rdbl`) y se compara con lo escrito.

use super::{Record, encode_message, hex, wrap_tlv};

/// Variante de Tipo 2 (capacidad de la zona de datos y CC de fábrica).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum T2 {
    Ultralight,
    UltralightC,
    Ntag213,
    Ntag215,
    Ntag216,
}

impl T2 {
    pub const ALL: [T2; 5] = [
        T2::Ultralight,
        T2::UltralightC,
        T2::Ntag213,
        T2::Ntag215,
        T2::Ntag216,
    ];
    pub fn name(self) -> &'static str {
        match self {
            T2::Ultralight => "MIFARE Ultralight",
            T2::UltralightC => "MIFARE Ultralight C",
            T2::Ntag213 => "NTAG213",
            T2::Ntag215 => "NTAG215",
            T2::Ntag216 => "NTAG216",
        }
    }
    /// Bytes de usuario desde la página 4 (hojas de datos de NXP).
    pub fn data_bytes(self) -> usize {
        match self {
            T2::Ultralight => 48,
            T2::UltralightC => 144,
            T2::Ntag213 => 144,
            T2::Ntag215 => 504,
            T2::Ntag216 => 888,
        }
    }
}

/// Tamaño de MIFARE Classic (flag de `hf mf ndefwrite`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mfc {
    Mini,
    K1,
    K2,
    K4,
}

impl Mfc {
    pub const ALL: [Mfc; 4] = [Mfc::Mini, Mfc::K1, Mfc::K2, Mfc::K4];
    pub fn flag(self) -> &'static str {
        match self {
            Mfc::Mini => "--mini",
            Mfc::K1 => "--1k",
            Mfc::K2 => "--2k",
            Mfc::K4 => "--4k",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mfc::Mini => "Mini",
            Mfc::K1 => "1K",
            Mfc::K2 => "2K",
            Mfc::K4 => "4K",
        }
    }
    /// Bytes de datos NDEF: sectores de datos (sin el 0 de la MAD ni el 16 de la
    /// MAD2 en 4K) × 3 bloques × 16, más los sectores grandes de 4K (15 × 16).
    pub fn data_bytes(self) -> usize {
        match self {
            Mfc::Mini => 4 * 48,
            Mfc::K1 => 15 * 48,
            Mfc::K2 => 31 * 48,
            Mfc::K4 => 30 * 48 + 8 * 240,
        }
    }
}

/// Destino de la escritura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Type1,
    Type2(T2),
    Type4,
    Ntag424,
    Type5,
    Classic(Mfc),
    Plus,
}

impl Target {
    /// Las siete familias, con la variante por defecto.
    pub const KINDS: [Target; 7] = [
        Target::Type2(T2::Ntag215),
        Target::Classic(Mfc::K1),
        Target::Type4,
        Target::Ntag424,
        Target::Type5,
        Target::Type1,
        Target::Plus,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Target::Type1 => "ndef-t1",
            Target::Type2(_) => "ndef-t2",
            Target::Type4 => "ndef-t4",
            Target::Ntag424 => "ndef-t424",
            Target::Type5 => "ndef-t5",
            Target::Classic(_) => "ndef-tmfc",
            Target::Plus => "ndef-tmfp",
        }
    }

    pub fn same_family(self, o: Target) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&o)
    }

    /// Bytes disponibles para la zona TLV (o NLEN + mensaje en tipo 4).
    /// `None`: depende del chip y lo comprueba el cliente al escribir.
    pub fn capacity(self, t5_blocks: usize) -> Option<usize> {
        match self {
            // Topaz-96: bloques 1..=0x0C (96 bytes) menos los 4 del CC.
            Target::Type1 => Some(92),
            Target::Type2(v) => Some(v.data_bytes()),
            Target::Type5 => Some(t5_blocks.saturating_sub(1) * 4),
            Target::Classic(m) => Some(m.data_bytes()),
            // NTAG 424 DNA: fichero NDEF de 256 bytes.
            Target::Ntag424 => Some(256),
            Target::Type4 | Target::Plus => None,
        }
    }

    /// Orden de lectura usada para verificar (guarda el NDEF en bruto en `file`).
    /// Protocolo de `trace list` de esta familia.
    pub fn trace_proto(self) -> &'static str {
        match self {
            Target::Type1 => "topaz",
            Target::Type5 => "15",
            Target::Classic(_) => "mf",
            Target::Plus => "mfp",
            Target::Type2(_) | Target::Type4 | Target::Ntag424 => "14a",
        }
    }

    pub fn verify_read(self, file: &str) -> Option<String> {
        Some(match self {
            Target::Type1 => format!("hf topaz info -f {file}"),
            Target::Type2(_) => format!("hf mfu ndefread -f {file}"),
            Target::Type4 | Target::Ntag424 => format!("hf 14a ndefread -f {file}"),
            Target::Classic(_) => format!("hf mf ndefread -f {file}"),
            Target::Plus => format!("hf mfp ndefread -f {file}"),
            Target::Type5 => return None,
        })
    }
}

/// Opciones de escritura que dependen del destino.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Clave de Tipo 2 (`-k`, 4 bytes EV1/NTAG o 16 UL-C), vacía si no hay.
    pub t2_key: String,
    /// NTAG 424: número de clave, clave AES y modo de comunicación.
    pub n424_keyno: u8,
    pub n424_key: String,
    pub n424_mode: &'static str,
    /// Tipo 5: bloques totales de la etiqueta (`hf 15 info`), para la capacidad.
    pub t5_blocks: usize,
    /// Tipo 1: CC actual del bloque 1 (bytes 8–11), se reescribe igual.
    pub t1_cc: [u8; 4],
}

impl Default for Options {
    fn default() -> Self {
        Options {
            t2_key: String::new(),
            n424_keyno: 0,
            n424_key: "00000000000000000000000000000000".into(),
            n424_mode: "plain",
            t5_blocks: 28,
            t1_cc: [0xE1, 0x10, 0x0E, 0x00],
        }
    }
}

/// Lo que hay que ejecutar y lo que se espera leer después.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub writes: Vec<String>,
    /// Tipo 5: (bloque, 4 bytes) que deben leerse con `hf 15 rdbl`.
    pub expect_blocks: Vec<(u8, [u8; 4])>,
    /// Mensaje NDEF que debe leerse (registros codificados).
    pub message: Vec<u8>,
}

fn is_hex(s: &str, lens: &[usize]) -> bool {
    s.chars().all(|c| c.is_ascii_hexdigit()) && lens.contains(&s.len())
}

/// Bytes con terminador y relleno a múltiplos de `unit`.
fn padded(tlv: &[u8], unit: usize) -> Vec<u8> {
    let mut v = tlv.to_vec();
    while !v.len().is_multiple_of(unit) {
        v.push(0);
    }
    v
}

/// Construye las órdenes de escritura. Error = clave i18n.
pub fn plan(target: Target, records: &[Record], o: &Options) -> Result<Plan, String> {
    let message = encode_message(records);
    if message.is_empty() {
        return Err("ndef-err-empty".into());
    }
    let tlv = wrap_tlv(&message);
    let nlen = {
        let mut v = (message.len() as u16).to_be_bytes().to_vec();
        v.extend_from_slice(&message);
        v
    };
    let fits = |n: usize| target.capacity(o.t5_blocks).is_none_or(|c| n <= c);
    let mut p = Plan {
        writes: Vec::new(),
        expect_blocks: Vec::new(),
        message: message.clone(),
    };
    match target {
        Target::Type1 => {
            if !fits(tlv.len()) {
                return Err("ndef-err-capacity".into());
            }
            // Bloque 1 = CC (4 bytes) + 4 primeros bytes de datos; luego bloques de 8.
            let mut area = o.t1_cc.to_vec();
            area.extend_from_slice(&tlv);
            for (i, chunk) in padded(&area, 8).chunks(8).enumerate() {
                p.writes
                    .push(format!("hf topaz wrbl --blk {} -d {}", i + 1, hex(chunk)));
            }
        }
        Target::Type2(_) => {
            if !fits(tlv.len()) {
                return Err("ndef-err-capacity".into());
            }
            let key = o.t2_key.trim();
            if !key.is_empty() && !is_hex(key, &[8, 32]) {
                return Err("ndef-err-key".into());
            }
            let k = if key.is_empty() {
                String::new()
            } else {
                format!(" -k {key}")
            };
            for (i, chunk) in padded(&tlv, 4).chunks(4).enumerate() {
                p.writes
                    .push(format!("hf mfu wrbl -b {} -d {}{k}", i + 4, hex(chunk)));
            }
        }
        Target::Type5 => {
            if !fits(tlv.len()) {
                return Err("ndef-err-capacity".into());
            }
            for (i, chunk) in padded(&tlv, 4).chunks(4).enumerate() {
                let b = (i + 1) as u8;
                p.writes
                    .push(format!("hf 15 wrbl -* -b {b} -d {}", hex(chunk)));
                p.expect_blocks
                    .push((b, [chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
        }
        Target::Type4 => p.writes.push(format!("hf 14a ndefwrite -d {}", hex(&nlen))),
        Target::Ntag424 => {
            if !fits(nlen.len()) {
                return Err("ndef-err-capacity".into());
            }
            if !is_hex(o.n424_key.trim(), &[32]) {
                return Err("ndef-err-key".into());
            }
            p.writes.push(format!(
                "hf ntag424 write --fileno 2 --keyno {} -k {} -o 0 -d {} -m {}",
                o.n424_keyno,
                o.n424_key.trim(),
                hex(&nlen),
                o.n424_mode
            ));
        }
        Target::Classic(m) => {
            if !fits(tlv.len()) {
                return Err("ndef-err-capacity".into());
            }
            p.writes
                .push(format!("hf mf ndefwrite -d {} {}", hex(&tlv), m.flag()));
        }
        Target::Plus => p.writes.push(format!("hf mfp ndefwrite -d {}", hex(&tlv))),
    }
    Ok(p)
}

/// Ruta que imprime el cliente al guardar (`Saved N bytes to binary file `ruta``).
pub fn saved_binary_path(lines: &[String]) -> Option<String> {
    crate::transit::saved_path(lines, "binary file")
}

/// Bloque leído con `hf 15 rdbl`: fila `hex | lck | ascii` (4 bytes).
pub fn parse_15_rdbl(lines: &[String]) -> Option<[u8; 4]> {
    lines.iter().find_map(|l| {
        let t = crate::ansi::strip_level(l).trim();
        let (h, rest) = t.split_once('|')?;
        if !rest.contains('|') {
            return None;
        }
        let bytes: Vec<u8> = h
            .split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).ok())
            .collect::<Option<Vec<_>>>()?;
        <[u8; 4]>::try_from(bytes.get(..4)?).ok()
    })
}

/// Registros y TLV de lo que ha guardado la orden de lectura de `target`.
///
/// - Tipo 1: `hf topaz info -f` guarda la estructura `topaz_tag_t` (datos en el
///   byte 12, cmdhftopaz.h da509461b) o, con memoria dinámica, la memoria desde el
///   bloque 0; la zona TLV empieza 12 bytes después (UID + CC).
/// - Tipo 5: bloques leídos desde el 0; la zona TLV sigue al CC de 4 bytes.
/// - El resto (`ndefread -f`) guarda el mensaje, el fichero NDEF con NLEN o la zona TLV.
pub fn extract(target: Target, data: &[u8]) -> Result<(Vec<Record>, Vec<super::Tlv>), String> {
    let area = |off: usize| -> Option<(Vec<Record>, Vec<super::Tlv>)> {
        let a = data.get(off..)?;
        let tlvs = super::parse_tlv_area(a).ok()?;
        let msg = tlvs.iter().find(|t| t.tag == super::TLV_NDEF)?;
        Some((super::parse_message(&msg.value).ok()?, tlvs))
    };
    match target {
        Target::Type1 => [24, 12]
            .into_iter()
            .find_map(area)
            .ok_or_else(|| crate::tr!("ndef-err-no-message")),
        Target::Type5 => area(4).ok_or_else(|| crate::tr!("ndef-err-no-message")),
        _ => match area(0) {
            Some(x) => Ok(x),
            None => super::parse_any(data).map(|r| (r, Vec::new())),
        },
    }
}

/// ¿Lo leído contiene el mismo mensaje que lo escrito?
pub fn verify_bytes(target: Target, read: &[u8], expected_message: &[u8]) -> bool {
    extract(target, read)
        .map(|(r, _)| encode_message(&r) == expected_message)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> Vec<Record> {
        vec![Record::uri("https://example.org")]
    }

    #[test]
    fn type2_pages_from_4() {
        let p = plan(Target::Type2(T2::Ntag213), &rec(), &Options::default()).unwrap();
        // TLV: 03 10 D1 01 0C 55 04 "example.org" FE = 19 bytes -> 5 páginas.
        assert_eq!(p.writes.len(), 5);
        assert!(p.writes[0].starts_with("hf mfu wrbl -b 4 -d 03"));
        assert!(p.writes[4].starts_with("hf mfu wrbl -b 8 -d "));
        let k = Options {
            t2_key: "FFFFFFFF".into(),
            ..Default::default()
        };
        assert!(
            plan(Target::Type2(T2::Ntag213), &rec(), &k).unwrap().writes[0]
                .ends_with(" -k FFFFFFFF")
        );
        let bad = Options {
            t2_key: "XYZ".into(),
            ..Default::default()
        };
        assert_eq!(
            plan(Target::Type2(T2::Ntag213), &rec(), &bad),
            Err("ndef-err-key".into())
        );
    }

    #[test]
    fn capacity_is_enforced() {
        let big = vec![Record::text("en", &"x".repeat(60))];
        assert_eq!(
            plan(Target::Type2(T2::Ultralight), &big, &Options::default()),
            Err("ndef-err-capacity".into())
        );
        assert!(plan(Target::Type2(T2::Ntag215), &big, &Options::default()).is_ok());
        assert_eq!(
            plan(Target::Type2(T2::Ntag215), &[], &Options::default()),
            Err("ndef-err-empty".into())
        );
    }

    #[test]
    fn type1_keeps_cc() {
        let p = plan(Target::Type1, &rec(), &Options::default()).unwrap();
        assert!(p.writes[0].starts_with("hf topaz wrbl --blk 1 -d E1100E0003"));
        assert!(
            p.writes
                .iter()
                .all(|w| w.split(" -d ").nth(1).unwrap().len() == 16)
        );
    }

    #[test]
    fn type4_and_424_use_nlen() {
        let p = plan(Target::Type4, &rec(), &Options::default()).unwrap();
        assert_eq!(
            p.writes,
            vec![format!("hf 14a ndefwrite -d 0010{}", hex(&p.message))]
        );
        let p = plan(Target::Ntag424, &rec(), &Options::default()).unwrap();
        assert!(p.writes[0].starts_with("hf ntag424 write --fileno 2 --keyno 0 -k 0000"));
        assert!(p.writes[0].ends_with(" -m plain"));
    }

    #[test]
    fn classic_plus_and_type5() {
        let p = plan(Target::Classic(Mfc::K4), &rec(), &Options::default()).unwrap();
        assert!(p.writes[0].starts_with("hf mf ndefwrite -d 0310"));
        assert!(p.writes[0].ends_with("FE --4k"));
        let p = plan(Target::Plus, &rec(), &Options::default()).unwrap();
        assert!(p.writes[0].starts_with("hf mfp ndefwrite -d 0310"));
        let p = plan(Target::Type5, &rec(), &Options::default()).unwrap();
        assert_eq!(p.writes.len(), 5);
        assert_eq!(p.expect_blocks[0].0, 1);
        assert!(p.writes[0].starts_with("hf 15 wrbl -* -b 1 -d 03"));
    }

    #[test]
    fn every_command_is_in_the_catalog() {
        let cat = crate::commands::Catalog::bundled();
        for t in [
            Target::Type1,
            Target::Type2(T2::Ntag213),
            Target::Type4,
            Target::Ntag424,
            Target::Type5,
            Target::Classic(Mfc::K1),
            Target::Plus,
        ] {
            let p = plan(t, &rec(), &Options::default()).unwrap();
            for w in p.writes.iter().chain(t.verify_read("x").iter()) {
                assert!(crate::commands::line_is_valid(&cat, w), "{w}");
            }
        }
        assert!(crate::commands::line_is_valid(&cat, "hf 15 rdbl -* -b 1"));
    }

    #[test]
    fn read_back_helpers() {
        let lines: Vec<String> =
            ["[+] Saved 21 bytes to binary file `C:\\x\\pm3-studio-ndef-verify.bin`".to_string()]
                .to_vec();
        assert_eq!(
            saved_binary_path(&lines).as_deref(),
            Some("C:\\x\\pm3-studio-ndef-verify.bin")
        );
        let rows = vec![
            "[=] #  1        |lck| ascii".to_string(),
            "[=] 03 11 D1 01 | 0 | ....".to_string(),
        ];
        assert_eq!(parse_15_rdbl(&rows), Some([0x03, 0x11, 0xD1, 0x01]));
        let p = plan(Target::Type2(T2::Ntag213), &rec(), &Options::default()).unwrap();
        let t2 = Target::Type2(T2::Ntag213);
        assert!(verify_bytes(t2, &wrap_tlv(&p.message), &p.message));
        assert!(verify_bytes(t2, &p.message, &p.message));
        assert!(!verify_bytes(t2, &[0x03, 0x00, 0xFE], &p.message));
    }

    #[test]
    fn extract_by_layout() {
        let msg = encode_message(&rec());
        let tlv = wrap_tlv(&msg);
        // Tipo 1 estático: estructura con los datos en el byte 12; UID y CC delante.
        let mut t1 = vec![0u8; 12];
        t1.extend([0u8; 8]);
        t1.extend([0xE1, 0x10, 0x0E, 0x00]);
        t1.extend(&tlv);
        assert_eq!(extract(Target::Type1, &t1).unwrap().0, rec());
        // Tipo 1 dinámico: memoria desde el bloque 0.
        assert_eq!(extract(Target::Type1, &t1[12..]).unwrap().0, rec());
        // Tipo 5: CC de 4 bytes y la zona TLV, con un Lock Control delante.
        let mut t5 = vec![0xE1, 0x40, 0x0D, 0x00, 0x01, 0x03, 0xA0, 0x0C, 0x34];
        t5.extend(&tlv);
        let (r, tlvs) = extract(Target::Type5, &t5).unwrap();
        assert_eq!(r, rec());
        assert_eq!(tlvs[0].tag, crate::ndef::TLV_LOCK_CONTROL);
        // Tipo 4: fichero con NLEN.
        let mut t4 = (msg.len() as u16).to_be_bytes().to_vec();
        t4.extend(&msg);
        assert_eq!(extract(Target::Type4, &t4).unwrap().0, rec());
    }
}
