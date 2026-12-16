//! Tarjetas de transporte: detección, modelo de vista común y análisis de la
//! salida del cliente (`hf mfdes`, `hf felica`, `hf calypso`).
//!
//! Solo lectura. Cada decodificador sigue una implementación pública y lo
//! cita en su cabecera:
//! - Flipper Zero firmware, `applications/main/nfc/plugins/supported_cards/`
//!   en el commit 430e9978c6e744e58a19f50d28df90b85cf31612 (GPL-3.0).
//! - Metrodroid, commit b910c1806fd86aa545223baf1d21fc5afe68eee2 (GPL-3.0-or-later).
//!
//! Los AID van en el orden en que los imprime el cliente (`hf mfdes getaids`,
//! `DesfireAIDByteToUint`) y en que los acepta `--aid`: el byte transmitido en
//! primer lugar es el menos significativo. Clipper (bytes `90 11 F2`) es `F21190`.

pub mod calypso;
pub mod clipper;
pub mod en1545;
pub mod hsl;
pub mod intercode;
pub mod myki;
pub mod opal;
pub mod orca;
pub mod oyster;
pub mod suica;

use crate::tr;
use serde::Serialize;

/// Tarjeta reconocida.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Kind {
    Clipper,
    Orca,
    Opal,
    Myki,
    Hsl,
    Waltti,
    Oyster,
    /// Tarjetas IC japonesas interoperables (Suica, PASMO, ICOCA…).
    JapanIc,
    Calypso,
}

impl Kind {
    /// Nombre comercial (no se traduce).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Clipper => "Clipper",
            Kind::Orca => "ORCA",
            Kind::Opal => "Opal",
            Kind::Myki => "myki",
            Kind::Hsl => "HSL",
            Kind::Waltti => "Waltti",
            Kind::Oyster => "Oyster (TfL)",
            Kind::JapanIc => "Japan IC",
            Kind::Calypso => "Calypso",
        }
    }
    /// AID de DESFire que hay que volcar para decodificarla (vacío si no hay datos libres).
    pub fn dump_aids(self, present: &[u32]) -> Vec<u32> {
        let want: &[u32] = match self {
            Kind::Clipper => &[clipper::AID_CARD, clipper::AID_MOBILE],
            Kind::Orca => &[orca::AID, orca::AID_SERIAL],
            Kind::Opal => &[opal::AID],
            Kind::Myki => &[myki::AID],
            Kind::Hsl | Kind::Waltti => &[hsl::AID_V1, hsl::AID_V2, hsl::AID_WALTTI],
            _ => &[],
        };
        want.iter()
            .copied()
            .filter(|a| present.contains(a))
            .collect()
    }
}

/// Reconoce una tarjeta DESFire de transporte por su lista de AID.
pub fn detect_desfire(aids: &[u32]) -> Option<Kind> {
    let has = |a: u32| aids.contains(&a);
    if has(clipper::AID_CARD) || has(clipper::AID_MOBILE) {
        Some(Kind::Clipper)
    } else if has(orca::AID) || has(orca::AID_EXTRA) {
        Some(Kind::Orca)
    } else if has(opal::AID) {
        Some(Kind::Opal)
    } else if has(myki::AID) || has(myki::AID_EXTRA) {
        Some(Kind::Myki)
    } else if has(hsl::AID_V1) || has(hsl::AID_V2) {
        Some(Kind::Hsl)
    } else if has(hsl::AID_WALTTI) {
        Some(Kind::Waltti)
    } else if oyster::AIDS.iter().any(|a| has(*a)) {
        Some(Kind::Oyster)
    } else {
        None
    }
}

/// Reconoce una tarjeta FeliCa de transporte por sus códigos de sistema.
pub fn detect_felica(system_codes: &[u16]) -> Option<Kind> {
    system_codes
        .contains(&suica::SYSTEM_CODE)
        .then_some(Kind::JapanIc)
}

// ---------------------------------------------------------------------------
// Modelo de vista
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Currency {
    Usd,
    Aud,
    Eur,
    Jpy,
    Gbp,
}

impl Currency {
    pub fn format(self, minor: i64) -> String {
        let sign = if minor < 0 { "-" } else { "" };
        let a = minor.unsigned_abs();
        match self {
            Currency::Usd => format!("{sign}${}.{:02}", a / 100, a % 100),
            Currency::Aud => format!("{sign}A${}.{:02}", a / 100, a % 100),
            Currency::Eur => format!("{sign}{},{:02} €", a / 100, a % 100),
            Currency::Jpy => format!("{sign}¥{a}"),
            Currency::Gbp => format!("{sign}£{}.{:02}", a / 100, a % 100),
        }
    }
}

/// Fecha y hora de pared en la zona del operador (o UTC si así lo guarda la tarjeta).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Stamp {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    /// (hora, minuto) si la tarjeta guarda la hora.
    pub hm: Option<(u32, u32)>,
}

impl Stamp {
    pub fn date(days_since_epoch: i64, epoch: (i32, u32, u32)) -> Stamp {
        let (y, mo, d) =
            civil_from_days(days_from_civil(epoch.0, epoch.1, epoch.2) + days_since_epoch);
        Stamp { y, mo, d, hm: None }
    }
    pub fn date_time(days_since_epoch: i64, minutes: u32, epoch: (i32, u32, u32)) -> Stamp {
        let mut s = Stamp::date(days_since_epoch, epoch);
        if minutes < 24 * 60 {
            s.hm = Some((minutes / 60, minutes % 60));
        }
        s
    }
    /// Segundos desde una época a medianoche (UTC) más un desfase en segundos.
    pub fn from_seconds(secs: i64, epoch: (i32, u32, u32), offset: i64) -> Stamp {
        let t = secs + offset;
        let days = t.div_euclid(86400);
        let sod = t.rem_euclid(86400) as u32;
        let mut s = Stamp::date(days, epoch);
        s.hm = Some((sod / 3600, (sod % 3600) / 60));
        s
    }
    pub fn text(&self) -> String {
        match self.hm {
            Some((h, m)) => format!("{:04}-{:02}-{:02} {h:02}:{m:02}", self.y, self.mo, self.d),
            None => format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d),
        }
    }
}

/// Días desde 1970-01-01 (algoritmo de H. Hinnant, calendario gregoriano proléptico).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// Desfase de la hora del Pacífico (America/Los_Angeles) para un instante UTC,
/// con la regla de EE. UU. vigente desde 2007: horario de verano del segundo
/// domingo de marzo (02:00 local) al primer domingo de noviembre (02:00 local).
pub fn pacific_offset(unix: i64) -> i64 {
    let (y, _, _) = civil_from_days(unix.div_euclid(86400));
    let nth_sunday = |m: u32, n: i64| {
        let first = days_from_civil(y, m, 1);
        let wd = (first + 4).rem_euclid(7); // 0 = domingo
        first + (7 - wd) % 7 + 7 * (n - 1)
    };
    let start = nth_sunday(3, 2) * 86400 + 10 * 3600;
    let end = nth_sunday(11, 1) * 86400 + 9 * 3600;
    if y >= 2007 && unix >= start && unix < end {
        -7 * 3600
    } else {
        -8 * 3600
    }
}

/// Medio de transporte de un viaje.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Mode {
    Bus,
    Train,
    Metro,
    Tram,
    Ferry,
    Monorail,
    TicketMachine,
    VendingMachine,
    Pos,
    Other,
    Unknown,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Bus => "tr-mode-bus",
            Mode::Train => "tr-mode-train",
            Mode::Metro => "tr-mode-metro",
            Mode::Tram => "tr-mode-tram",
            Mode::Ferry => "tr-mode-ferry",
            Mode::Monorail => "tr-mode-monorail",
            Mode::TicketMachine => "tr-mode-tvm",
            Mode::VendingMachine => "tr-mode-vending",
            Mode::Pos => "tr-mode-pos",
            Mode::Other => "tr-mode-other",
            Mode::Unknown => "tr-mode-unknown",
        }
    }
}

/// Viaje, validación o recarga.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trip {
    pub when: Option<Stamp>,
    pub end: Option<Stamp>,
    pub mode: Mode,
    /// Qué fue: "Entrada", "Recarga"… (ya traducido).
    pub what: Option<String>,
    pub agency: Option<String>,
    pub route: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub vehicle: Option<String>,
    /// Importe en unidades menores; negativo = recarga.
    pub fare: Option<i64>,
    pub balance_after: Option<i64>,
    pub raw: String,
}

impl Trip {
    pub fn new(mode: Mode, raw: &[u8]) -> Trip {
        Trip {
            when: None,
            end: None,
            mode,
            what: None,
            agency: None,
            route: None,
            from: None,
            to: None,
            vehicle: None,
            fare: None,
            balance_after: None,
            raw: hex(raw),
        }
    }
}

/// Abono, contrato o título.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pass {
    pub name: String,
    pub from: Option<Stamp>,
    pub to: Option<Stamp>,
    pub zones: Option<String>,
    pub price: Option<i64>,
    pub detail: Vec<(String, String)>,
    pub raw: String,
}

/// Lo que se muestra de una tarjeta de transporte.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransitView {
    pub kind: Kind,
    pub card_name: String,
    pub serial: Option<String>,
    pub balance: Option<i64>,
    pub currency: Currency,
    /// Zona horaria de las fechas (clave i18n).
    pub tz_key: &'static str,
    pub passes: Vec<Pass>,
    pub trips: Vec<Trip>,
    /// Datos de la tarjeta (etiqueta traducida, valor).
    pub info: Vec<(String, String)>,
    /// Datos del titular: siempre ocultos hasta pulsar "Mostrar".
    pub holder: Vec<(String, String)>,
    /// Avisos y límites (ya traducidos).
    pub notes: Vec<String>,
    /// De qué fuente pública sale la decodificación.
    pub source_credits: Vec<&'static str>,
    /// Interpretación aproximada (EN 1545/Intercode).
    pub approximate: bool,
    /// Ficheros en bruto: (nombre, hex).
    pub raw: Vec<(String, String)>,
}

impl TransitView {
    pub fn new(kind: Kind, currency: Currency, tz_key: &'static str) -> TransitView {
        TransitView {
            kind,
            card_name: kind.name().to_string(),
            serial: None,
            balance: None,
            currency,
            tz_key,
            passes: Vec::new(),
            trips: Vec::new(),
            info: Vec::new(),
            holder: Vec::new(),
            notes: Vec::new(),
            source_credits: Vec::new(),
            approximate: false,
            raw: Vec::new(),
        }
    }
    pub fn money(&self, minor: i64) -> String {
        self.currency.format(minor)
    }
}

/// Fuentes citadas en la vista y en el README.
pub const SRC_FLIPPER: &str = "Flipper Zero firmware 430e997 (GPL-3.0)";
pub const SRC_METRODROID: &str = "Metrodroid b910c18 (GPL-3.0-or-later)";
pub const SRC_RRG: &str = "Proxmark3 RRG da509461b (GPL-3.0)";

// ---------------------------------------------------------------------------
// Trabajos de la sesión (variante única `Job::Tr`)
// ---------------------------------------------------------------------------

/// Órdenes de traza y de transporte: comparten
/// variante para no tocar más el `match` de `App::on_done`.
#[derive(Clone, Debug, PartialEq)]
pub enum TrJob {
    TraceList,
    TraceSave(String),
    TraceLoad(String),
    DesAids,
    DesDump(u32),
    FelSystems,
    FelServices,
    FelBlock {
        service: u16,
        block: u8,
    },
    Calypso,
    /// Escritura NDEF (paso `n` de `total`).
    NdefWrite {
        n: usize,
        total: usize,
    },
    /// Relectura NDEF con `ndefread -f` / `hf topaz info -f`.
    NdefVerify,
    /// Relectura de un bloque ISO 15693.
    NdefVerify15(u8),
    /// `ndefformat` de MIFARE Classic, MIFARE Plus o tipo 4.
    NdefFormat,
    /// Lectura del mensaje NDEF de la etiqueta (`ndefread -f` / `hf topaz info -f`).
    NdefRead,
    /// Lectura NDEF de ISO 15693, bloque a bloque (`n` de `last`).
    NdefRead15 {
        block: u8,
        last: u8,
    },
}

/// Ruta entre comillas invertidas de una línea `Saved ... <qué> `ruta``.
pub fn saved_path(lines: &[String], what: &str) -> Option<String> {
    lines.iter().find_map(|l| {
        let t = crate::ansi::strip_level(l);
        if !t.contains(what) {
            return None;
        }
        let a = t.find('`')?;
        let b = t[a + 1..].find('`')?;
        Some(t[a + 1..a + 1 + b].to_string())
    })
}

// ---------------------------------------------------------------------------
// Utilidades de bits y bytes
// ---------------------------------------------------------------------------

pub use crate::hf::hex;

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// Bits leídos de mayor a menor peso: el bit 0 es el 0x80 del byte 0
/// (`getBitsFromBuffer` de Metrodroid).
pub fn bits(data: &[u8], start: usize, len: usize) -> Option<u64> {
    if len > 64 || start + len > data.len() * 8 {
        return None;
    }
    let mut v = 0u64;
    for i in start..start + len {
        v = (v << 1) | ((data[i / 8] >> (7 - i % 8)) & 1) as u64;
    }
    Some(v)
}

pub fn be(data: &[u8], off: usize, len: usize) -> Option<u64> {
    data.get(off..off + len)
        .map(|b| b.iter().fold(0u64, |a, x| (a << 8) | *x as u64))
}

pub fn le(data: &[u8], off: usize, len: usize) -> Option<u64> {
    data.get(off..off + len)
        .map(|b| b.iter().rev().fold(0u64, |a, x| (a << 8) | *x as u64))
}

/// BCD byte a byte (sin sujetar nibbles; los no decimales devuelven `None`).
pub fn bcd(v: u64, nibbles: usize) -> Option<u64> {
    let mut out = 0u64;
    for i in (0..nibbles).rev() {
        let n = (v >> (i * 4)) & 0xF;
        if n > 9 {
            return None;
        }
        out = out * 10 + n;
    }
    Some(out)
}

/// Enmascara un dato personal: deja ver solo el primer y el último carácter.
pub fn mask(s: &str) -> String {
    let n = s.chars().count();
    if n <= 2 {
        return "•".repeat(n.max(1));
    }
    let f = s.chars().next().unwrap_or('•');
    let l = s.chars().last().unwrap_or('•');
    format!("{f}{}{l}", "•".repeat(n - 2))
}

// ---------------------------------------------------------------------------
// Salida del cliente: DESFire
// ---------------------------------------------------------------------------

/// AID que imprime `hf mfdes getaids` (`--- AID list ( N found )` + `%06X comentario`).
pub fn parse_aids(lines: &[String]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut on = false;
    for l in lines {
        let t = crate::ansi::strip_level(l).trim();
        if t.contains("AID list") {
            on = true;
            continue;
        }
        if !on {
            continue;
        }
        let first = t.split_whitespace().next().unwrap_or("");
        if first.len() == 6
            && let Ok(v) = u32::from_str_radix(first, 16)
        {
            out.push(v);
        }
    }
    out
}

/// Un fichero de `hf mfdes dump`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesFile {
    pub id: u8,
    /// 0 estándar, 1 backup, 2 valor, 3 registro lineal, 4 cíclico, 5 MAC.
    pub ftype: Option<u8>,
    pub data: Vec<u8>,
    pub records: Vec<Vec<u8>>,
    pub value: Option<i64>,
    pub error: bool,
}

impl DesFile {
    pub fn is_record(&self) -> bool {
        matches!(self.ftype, Some(3) | Some(4))
    }
}

/// Una aplicación de `hf mfdes dump --aid X --no-auth`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesApp {
    pub aid: u32,
    pub files: Vec<DesFile>,
    /// La selección o autenticación falló.
    pub failed: bool,
}

impl DesApp {
    pub fn file(&self, id: u8) -> Option<&DesFile> {
        self.files.iter().find(|f| f.id == id && !f.error)
    }
    pub fn data(&self, id: u8) -> Option<&[u8]> {
        self.file(id)
            .map(|f| f.data.as_slice())
            .filter(|d| !d.is_empty())
    }
    /// Registros del fichero; si es de datos, se trocea en bloques de `size`.
    pub fn records(&self, id: u8, size: usize) -> Vec<Vec<u8>> {
        match self.file(id) {
            Some(f) if f.is_record() => f.records.clone(),
            Some(f) if size > 0 => f
                .data
                .chunks(size)
                .filter(|c| c.len() == size)
                .map(|c| c.to_vec())
                .collect(),
            _ => Vec::new(),
        }
    }
    pub fn raw(&self) -> Vec<(String, String)> {
        self.files
            .iter()
            .map(|f| {
                let body = if f.is_record() {
                    f.records
                        .iter()
                        .map(|r| hex(r))
                        .collect::<Vec<_>>()
                        .join(" / ")
                } else if let Some(v) = f.value {
                    v.to_string()
                } else {
                    hex(&f.data)
                };
                (format!("{:06X}/{:02X}", self.aid, f.id), body)
            })
            .collect()
    }
}

/// Convierte la salida de `hf mfdes dump` (formato de `DesfileReadFileAndPrint`
/// y `print_buffer_with_offset` en `client/src/cmdhfmfdes.c`/`util.c`).
pub fn parse_mfdes_dump(aid: u32, lines: &[String]) -> DesApp {
    let mut app = DesApp {
        aid,
        ..Default::default()
    };
    for l in lines {
        let t = crate::ansi::strip_level(l).trim();
        if t.starts_with("Select or authentication") && t.contains("failed") {
            app.failed = true;
        } else if let Some(v) = t.strip_prefix("File ID") {
            let id = v.trim_start_matches([' ', ':']).trim();
            if let Ok(id) = u8::from_str_radix(id, 16) {
                app.files.push(DesFile {
                    id,
                    ..Default::default()
                });
            }
        } else if t.starts_with("File type") {
            if let (Some(f), Some(p)) = (app.files.last_mut(), t.find("[0x")) {
                f.ftype = u8::from_str_radix(t[p + 3..].trim_end_matches(']').trim(), 16).ok();
            }
        } else if t.starts_with("Read file 0x") && t.contains("value:") {
            if let (Some(f), Some(v)) = (app.files.last_mut(), t.split("value:").nth(1)) {
                f.value = v.split_whitespace().next().and_then(|n| n.parse().ok());
            }
        } else if t.starts_with("Desfire") && t.contains("error") {
            if let Some(f) = app.files.last_mut() {
                f.error = true;
            }
        } else if let Some((off, rest)) = t.split_once('|')
            && let Some((dec, _)) = off.trim().split_once("/0x")
            && let Ok(off) = dec.trim().parse::<usize>()
        {
            let hexpart = rest.split('|').next().unwrap_or("");
            let bytes: Vec<u8> = hexpart
                .split_whitespace()
                .filter_map(|b| {
                    (b.len() == 2)
                        .then(|| u8::from_str_radix(b, 16).ok())
                        .flatten()
                })
                .collect();
            if let Some(f) = app.files.last_mut() {
                if f.is_record() {
                    if off == 0 || f.records.is_empty() {
                        f.records.push(Vec::new());
                    }
                    if let Some(r) = f.records.last_mut() {
                        r.extend_from_slice(&bytes);
                    }
                } else {
                    f.data.extend_from_slice(&bytes);
                }
            }
        }
    }
    app
}

// ---------------------------------------------------------------------------
// Salida del cliente: FeliCa
// ---------------------------------------------------------------------------

/// `hf felica rqsyscode`: `Systems........ N` y líneas `  XXXX............. nombre`.
pub fn parse_felica_systems(lines: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    let mut on = false;
    for l in lines {
        let t = crate::ansi::strip_level(l).trim();
        if t.starts_with("Systems....") {
            on = true;
            continue;
        }
        if on
            && let Some((code, _)) = t.split_once("....")
            && code.len() == 4
            && let Ok(v) = u16::from_str_radix(code, 16)
        {
            out.push(v);
        }
    }
    out
}

/// `hf felica scsvcode`: nodos `SVC_XXXX (n)` (código de servicio en orden de red).
pub fn parse_felica_services(lines: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    for l in lines {
        let t = crate::ansi::strip_level(l);
        if let Some(p) = t.find("SVC_")
            && let Some(code) = t.get(p + 4..p + 8)
            && let Ok(v) = u16::from_str_radix(code, 16)
            && !out.contains(&v)
        {
            out.push(v);
        }
    }
    out
}

/// `hf felica rdbl`: filas `  XXXX | 16 bytes` (o los indicadores de estado si falla).
pub fn parse_felica_blocks(lines: &[String]) -> Vec<(u16, Option<[u8; 16]>)> {
    let mut out = Vec::new();
    for l in lines {
        let t = crate::ansi::strip_level(l).trim();
        let Some((blk, rest)) = t.split_once('|') else {
            continue;
        };
        let Ok(n) = u16::from_str_radix(blk.trim(), 16) else {
            continue;
        };
        if blk.trim().len() != 4 {
            continue;
        }
        if rest.contains("Status flag") {
            out.push((n, None));
            continue;
        }
        let bytes: Vec<u8> = rest
            .split_whitespace()
            .filter_map(|b| {
                (b.len() == 2)
                    .then(|| u8::from_str_radix(b, 16).ok())
                    .flatten()
            })
            .collect();
        if let Ok(a) = <[u8; 16]>::try_from(bytes.as_slice()) {
            out.push((n, Some(a)));
        }
    }
    out
}

/// Orden de lectura de un bloque FeliCa sin cifrar (servicio en little endian
/// en `--scl`, elemento de lista de 2 bytes `80 NN`).
pub fn felica_rdbl_cmd(service: u16, block: u8) -> String {
    format!(
        "hf felica rdbl --sn 01 --scl {:02X}{:02X} --bn 01 --ble 80{block:02X}",
        service & 0xFF,
        service >> 8
    )
}

// ---------------------------------------------------------------------------
// Biblioteca: informe enmascarado
// ---------------------------------------------------------------------------

/// Marca de los informes que guarda la app en la carpeta de volcados.
pub const REPORT_TYPE: &str = "pm3-studio-transit";
/// Tipo que escribían las versiones anteriores (pm3gui); se sigue aceptando.
const LEGACY_REPORT_TYPE: &str = "pm3gui-transit";

#[derive(Serialize)]
struct Report<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    card: &'a str,
    view: &'a TransitView,
}

/// JSON del informe. Los datos del titular se guardan enmascarados.
pub fn report_json(v: &TransitView) -> String {
    let mut masked = v.clone();
    for (_, val) in masked.holder.iter_mut() {
        *val = mask(val);
    }
    serde_json::to_string_pretty(&Report {
        kind: REPORT_TYPE,
        card: &v.card_name,
        view: &masked,
    })
    .unwrap_or_default()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Informe HTML autónomo (enmascarado), para abrir sin la app.
pub fn report_html(v: &TransitView) -> String {
    let mut h = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>body{{font-family:sans-serif;max-width:900px;margin:2em auto;color:#222}}td,th{{padding:4px 10px;border-bottom:1px solid #ddd;text-align:left}}code{{font-family:monospace}}</style></head><body>",
        esc(&v.card_name)
    );
    h += &format!("<h1>{}</h1>", esc(&v.card_name));
    h += "<table>";
    if let Some(s) = &v.serial {
        h += &format!(
            "<tr><th>{}</th><td><code>{}</code></td></tr>",
            esc(&tr!("tr-serial")),
            esc(s)
        );
    }
    if let Some(b) = v.balance {
        h += &format!(
            "<tr><th>{}</th><td>{}</td></tr>",
            esc(&tr!("tr-balance")),
            esc(&v.money(b))
        );
    }
    for (k, val) in &v.info {
        h += &format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(val));
    }
    for (k, val) in &v.holder {
        h += &format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(&mask(val)));
    }
    h += "</table>";
    if !v.passes.is_empty() {
        h += &format!("<h2>{}</h2><table>", esc(&tr!("tr-passes")));
        for p in &v.passes {
            let range = format!(
                "{} - {}",
                p.from.map(|s| s.text()).unwrap_or_default(),
                p.to.map(|s| s.text()).unwrap_or_default()
            );
            h += &format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&p.name),
                esc(&range),
                esc(p.zones.as_deref().unwrap_or(""))
            );
        }
        h += "</table>";
    }
    if !v.trips.is_empty() {
        h += &format!("<h2>{}</h2><table>", esc(&tr!("tr-trips")));
        for t in &v.trips {
            h += &format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&t.when.map(|s| s.text()).unwrap_or_default()),
                esc(&tr!(t.mode.key())),
                esc(&[t.what.clone(), t.agency.clone(), t.route.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ")),
                esc(&[t.from.clone(), t.to.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" → ")),
                esc(&t.fare.map(|f| v.money(f)).unwrap_or_default()),
            );
        }
        h += "</table>";
    }
    for n in &v.notes {
        h += &format!("<p>{}</p>", esc(n));
    }
    h += &format!(
        "<p><small>{}: {}</small></p></body></html>",
        esc(&tr!("tr-source")),
        esc(&v.source_credits.join(", "))
    );
    h
}

/// Para la biblioteca: (tipo, descripción) de un informe de transporte.
pub fn library_card(data: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(data).ok()?;
    [REPORT_TYPE, LEGACY_REPORT_TYPE].contains(&v.get("type")?.as_str()?).then(|| {
        v.get("card")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string()
    })
}

/// Respuestas simuladas (modo sin hardware). Datos sintéticos.
pub mod mock {
    use super::*;

    fn ok(s: &str) -> String {
        format!("[\x1b[32m+\x1b[0m] {s}\r\n")
    }
    fn info(s: &str) -> String {
        format!("[\x1b[33m=\x1b[0m] {s}\r\n")
    }

    fn dump_text(files: &[(u8, u8, Vec<Vec<u8>>)]) -> String {
        let mut s = String::new();
        for (id, ftype, chunks) in files {
            s += &info(&format!(
                "--------------------------------- File {id:02x} ----------------------------------"
            ));
            s += &ok(&format!("File ID         : {id:02x}"));
            s += &ok(&format!("File type       : x  [0x{ftype:02x}]"));
            s += &info(&format!(
                "------------------------------- File {id:02x} data -------------------------------"
            ));
            s += &ok(&format!(
                "Read {} bytes from file 0x{id:02x} offset 0",
                chunks.iter().map(|c| c.len()).sum::<usize>()
            ));
            s += &info(" Offset  | Data                                            | Ascii");
            for c in chunks {
                for (i, row) in c.chunks(16).enumerate() {
                    s += &info(&format!(
                        "{:3}/0x{:02X} | {} | ",
                        i * 16,
                        i * 16,
                        row.iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ));
                }
            }
        }
        s
    }

    /// Salida para `cmd` si es una orden de lectura de transporte.
    pub fn respond(cmd: &str) -> Option<(String, u64)> {
        let w: Vec<&str> = cmd.split_whitespace().collect();
        let name = w
            .iter()
            .take_while(|x| !x.starts_with('-'))
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let arg = |k: &str| {
            w.iter()
                .position(|x| *x == k)
                .and_then(|i| w.get(i + 1))
                .map(|s| s.to_string())
        };
        match name.as_str() {
            "hf mfdes getaids" => Some((
                ok("--- AID list ( 2 found )")
                    + &ok("F21190 Clipper Card (SFO)")
                    + &ok("FFFFFF Reserved for Future Use"),
                400,
            )),
            "hf mfdes dump" => {
                let aid = u32::from_str_radix(&arg("--aid")?, 16).ok()?;
                (aid == clipper::AID_CARD).then(|| (dump_text(&clipper::sample_files()), 1200))
            }
            "hf felica rqsyscode" => Some((
                info("Systems........ 2")
                    + &info("  0003............. Suica (JP, transport)")
                    + &info("  FE00............. Common area"),
                300,
            )),
            "hf felica scsvcode" => Some((
                suica::SAMPLE_SERVICES
                    .iter()
                    .map(|s| info(&format!("  SVC_{s:04X} (1)")))
                    .collect(),
                900,
            )),
            "hf felica rdbl" => {
                let scl = arg("--scl")?;
                let ble = arg("--ble")?;
                let service = u16::from_str_radix(&scl, 16).ok().map(|v| v.swap_bytes())?;
                let block = u8::from_str_radix(ble.get(2..4)?, 16).ok()?;
                let rows = suica::sample_history();
                let data = if service == suica::SERVICE_HISTORY {
                    rows.get(block as usize).copied()
                } else {
                    None
                };
                let line = match data {
                    Some(d) => format!(
                        "  {block:04X} | {}  ",
                        d.iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                    None => format!("  {block:04X} | Status flag 1... 01; Status flag 2... A8"),
                };
                Some((
                    info("block | data  ")
                        + &info("------+----------------------------------------")
                        + &info(&line),
                    80,
                ))
            }
            "trace list" => Some((
                crate::ui::trace::DEMO
                    .lines()
                    .map(|l| format!("{l}\r\n"))
                    .collect(),
                300,
            )),
            "trace load" => Some((
                ok("Recorded Activity (TraceLen = 196 bytes)")
                    + &info("Use `trace list -1 -t ...` to view, `data savesamples` to save"),
                200,
            )),
            "trace save" => Some((
                ok(&format!(
                    "Recorded Activity (TraceLen = 196 bytes) written to file `{}.trace`",
                    arg("-f").unwrap_or_default()
                )),
                200,
            )),
            "hf calypso dump" => {
                // El cliente guarda el JSON y escribe la ruta; la simulación lo deja en la carpeta temporal.
                let name = arg("-f").unwrap_or_else(|| "hf-calypso-dump".into());
                let path = std::env::temp_dir().join(format!("{name}.json"));
                std::fs::write(&path, calypso::sample_json()).ok()?;
                Some((
                    ok("Calypso profile 1 / 1")
                        + &ok(&format!("Saved to json file `{}`", path.display())),
                    2500,
                ))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(civil_from_days(-25567), (1900, 1, 1));
        assert_eq!(Stamp::date(0, (1997, 1, 1)).text(), "1997-01-01");
        assert_eq!(
            Stamp::date_time(366, 8 * 60 + 5, (1980, 1, 1)).text(),
            "1981-01-01 08:05"
        );
    }

    #[test]
    fn pacific_dst() {
        // 2024-07-01 12:00 UTC: horario de verano (UTC-7).
        assert_eq!(
            pacific_offset(days_from_civil(2024, 7, 1) * 86400 + 12 * 3600),
            -7 * 3600
        );
        // 2024-01-15: invierno (UTC-8).
        assert_eq!(
            pacific_offset(days_from_civil(2024, 1, 15) * 86400),
            -8 * 3600
        );
        // Cambio: 2024-03-10 10:00 UTC.
        assert_eq!(
            pacific_offset(days_from_civil(2024, 3, 10) * 86400 + 9 * 3600 + 59 * 60),
            -8 * 3600
        );
        assert_eq!(
            pacific_offset(days_from_civil(2024, 3, 10) * 86400 + 10 * 3600),
            -7 * 3600
        );
    }

    #[test]
    fn bit_helpers() {
        let d = [0b1010_0000, 0xFF];
        assert_eq!(bits(&d, 0, 3), Some(0b101));
        assert_eq!(bits(&d, 6, 4), Some(0b0011));
        assert_eq!(bits(&d, 10, 7), None);
        assert_eq!(be(&[1, 2, 3], 0, 2), Some(0x0102));
        assert_eq!(le(&[1, 2, 3], 1, 2), Some(0x0302));
        assert_eq!(bcd(0x1999, 4), Some(1999));
        assert_eq!(bcd(0x19A9, 4), None);
        assert_eq!(mask("DUPONT"), "D••••T");
        assert_eq!(Currency::Usd.format(-105), "-$1.05");
        assert_eq!(Currency::Eur.format(1250), "12,50 €");
        assert_eq!(Currency::Jpy.format(1980), "¥1980");
    }

    #[test]
    fn detection() {
        assert_eq!(detect_desfire(&[0xF21190]), Some(Kind::Clipper));
        assert_eq!(detect_desfire(&[0x534531]), Some(Kind::Opal));
        assert_eq!(detect_desfire(&[0xF21030, 0xFFFFFF]), Some(Kind::Orca));
        assert_eq!(detect_desfire(&[0xF21100]), Some(Kind::Myki));
        assert_eq!(detect_desfire(&[0xEF2014]), Some(Kind::Hsl));
        assert_eq!(detect_desfire(&[0xAB1000]), Some(Kind::Waltti));
        assert_eq!(detect_desfire(&[0x4F5931]), Some(Kind::Oyster));
        assert_eq!(detect_desfire(&[0x123456]), None);
        assert_eq!(detect_felica(&[0xFE00, 0x0003]), Some(Kind::JapanIc));
        assert_eq!(detect_felica(&[0x88B4]), None);
        assert_eq!(
            Kind::Orca.dump_aids(&[0xF21030, 0xFFFFFF, 0x1]),
            vec![0xF21030, 0xFFFFFF]
        );
    }

    #[test]
    fn client_output_parsers() {
        let out = mock::respond("hf mfdes getaids --no-auth").unwrap().0;
        assert_eq!(
            parse_aids(&crate::ansi::to_plain_lines(&out)),
            vec![0xF21190, 0xFFFFFF]
        );
        let out = mock::respond("hf mfdes dump --aid F21190 --no-auth")
            .unwrap()
            .0;
        let app = parse_mfdes_dump(0xF21190, &crate::ansi::to_plain_lines(&out));
        assert!(!app.failed);
        assert_eq!(app.data(8).map(|d| d.len()), Some(32));
        assert!(app.data(0x0E).map(|d| d.len()).unwrap_or(0) >= 512);
        // Registros, valor y error.
        let text = "[+] File ID         : 03\n[+] File type       : Cyclic Record  [0x04]\n[=] ------ File 03 data ------\n[+] Read 8 bytes from file 0x03 from record 0 record count 2 record length 4\n[=]   0/0x00 | 01 02 03 04 | ....\n[+] Record 0\n[=]   0/0x00 | 05 06 07 08 | ....\n[+] File ID         : 04\n[+] File type       : Value  [0x02]\n[+] Read file 0x04 value: -12 (0xfffffff4)\n[+] File ID         : 05\n[=] ------ File 05 data ------\n[-] Desfire ReadFile command error. Result: -20\n";
        let app = parse_mfdes_dump(1, &crate::ansi::to_plain_lines(text));
        assert_eq!(app.records(3, 0), vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]]);
        assert_eq!(app.file(4).and_then(|f| f.value), Some(-12));
        assert!(app.file(5).is_none());
        let fail = parse_mfdes_dump(
            1,
            &crate::ansi::to_plain_lines(
                "[-] Select or authentication AID 123456 failed. Result [-20] x\n",
            ),
        );
        assert!(fail.failed);
        let sys = mock::respond("hf felica rqsyscode").unwrap().0;
        assert_eq!(
            parse_felica_systems(&crate::ansi::to_plain_lines(&sys)),
            vec![0x0003, 0xFE00]
        );
        let svc = mock::respond("hf felica scsvcode").unwrap().0;
        assert!(parse_felica_services(&crate::ansi::to_plain_lines(&svc)).contains(&0x090F));
        let cmd = felica_rdbl_cmd(suica::SERVICE_HISTORY, 1);
        assert_eq!(cmd, "hf felica rdbl --sn 01 --scl 0F09 --bn 01 --ble 8001");
        let blk = parse_felica_blocks(&crate::ansi::to_plain_lines(
            &mock::respond(&cmd).unwrap().0,
        ));
        assert_eq!(blk.len(), 1);
        assert!(blk[0].1.is_some());
        let none = parse_felica_blocks(&crate::ansi::to_plain_lines(
            &mock::respond(&felica_rdbl_cmd(suica::SERVICE_HISTORY, 0x30))
                .unwrap()
                .0,
        ));
        assert_eq!(none, vec![(0x30, None)]);
    }

    #[test]
    fn report_is_masked() {
        let mut v = TransitView::new(Kind::Calypso, Currency::Eur, "tr-tz-paris");
        v.holder.push(("Apellido".into(), "MARTIN".into()));
        let j = report_json(&v);
        assert!(!j.contains("MARTIN"));
        assert!(j.contains("M••••N"));
        assert_eq!(library_card(j.as_bytes()).as_deref(), Some("Calypso"));
        assert!(!report_html(&v).contains("MARTIN"));
    }
}
