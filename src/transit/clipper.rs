//! Clipper (área de la Bahía de San Francisco), MIFARE DESFire.
//!
//! Sigue el plugin de Flipper `applications/main/nfc/plugins/supported_cards/clipper.c`
//! (commit 430e9978c6e744e58a19f50d28df90b85cf31612, GPL-3.0): AID, ficheros
//! 2 (monedero), 6 (índice del historial), 8 (identidad) y 14 (historial de
//! 0x20 bytes por registro), tablas de agencias y estaciones, y la época
//! 1900-01-01. De Metrodroid (`transit/clipper/ClipperTransitData.kt`,
//! `ClipperTrip.kt`, commit b910c1806fd86aa545223baf1d21fc5afe68eee2,
//! GPL-3.0-or-later) se toman las recargas (fichero 4), la caducidad
//! (fichero 1, bytes 8–9) y el código de medio (bytes 0x1E–0x1F).

use super::{DesApp, Kind, Mode, Stamp, TransitView, Trip, be, pacific_offset};
use crate::tr;

/// Bytes `90 11 F2` (tarjeta) y `91 11 F2` (móvil), en el orden del cliente.
pub const AID_CARD: u32 = 0xF21190;
pub const AID_MOBILE: u32 = 0xF21191;

const FILE_ECASH: u8 = 2;
const FILE_HISTIDX: u8 = 6;
const FILE_IDENTITY: u8 = 8;
const FILE_HISTORY: u8 = 0x0E;
const FILE_REFILLS: u8 = 4;
const FILE_EXPIRY: u8 = 1;
const RECORD: usize = 0x20;

const AGENCIES: &[(u16, &str)] = &[
    (0x0001, "AC Transit"),
    (0x0004, "BART"),
    (0x0006, "Caltrain"),
    (0x0008, "CCTA"),
    (0x000b, "GGT"),
    // SMART: ClipperData.kt de Metrodroid (b910c18), AGENCY_SMART = 0x0c.
    (0x000c, "SMART"),
    (0x000f, "SamTrans"),
    (0x0011, "VTA"),
    (0x0012, "Muni"),
    (0x0019, "GG Ferry"),
    (0x001b, "SF Bay Ferry"),
];

const BART: &[(u16, &str)] = &[
    (0x01, "Colma"),
    (0x02, "Daly City"),
    (0x03, "Balboa Park"),
    (0x04, "Glen Park"),
    (0x05, "24th St Mission"),
    (0x06, "16th St Mission"),
    (0x07, "Civic Center/UN Plaza"),
    (0x08, "Powell St"),
    (0x09, "Montgomery St"),
    (0x0a, "Embarcadero"),
    (0x0b, "West Oakland"),
    (0x0c, "12th St/Oakland City Center"),
    (0x0d, "19th St/Oakland"),
    (0x0e, "MacArthur"),
    (0x0f, "Rockridge"),
    (0x10, "Orinda"),
    (0x11, "Lafayette"),
    (0x12, "Walnut Creek"),
    (0x13, "Pleasant Hill/Contra Costa Centre"),
    (0x14, "Concord"),
    (0x15, "North Concord/Martinez"),
    (0x16, "Pittsburg/Bay Point"),
    (0x17, "Ashby"),
    (0x18, "Downtown Berkeley"),
    (0x19, "North Berkeley"),
    (0x1a, "El Cerrito Plaza"),
    (0x1b, "El Cerrito Del Norte"),
    (0x1c, "Richmond"),
    (0x1d, "Lake Merrit"),
    (0x1e, "Fruitvale"),
    (0x1f, "Coliseum"),
    (0x20, "San Leandro"),
    (0x21, "Bay Fair"),
    (0x22, "Hayward"),
    (0x23, "South Hayward"),
    (0x24, "Union City"),
    (0x25, "Fremont"),
    (0x26, "Castro Valley"),
    (0x27, "Dublin/Pleasanton"),
    (0x28, "South San Francisco"),
    (0x29, "San Bruno"),
    (0x2a, "SFO Airport"),
    (0x2b, "Millbrae"),
    (0x2c, "West Dublin/Pleasanton"),
    (0x2d, "OAK Airport"),
    (0x2e, "Warm Springs/South Fremont"),
    (0x2f, "Milpitas"),
    (0x30, "Berryessa/North San Jose"),
];

/// Muni: Flipper marca Church (0x0a) y West Portal (0x0d) como deducidos.
const MUNI: &[(u16, &str)] = &[
    (0x00, "City Street"),
    (0x05, "Embarcadero"),
    (0x06, "Montgomery"),
    (0x07, "Powell"),
    (0x08, "Civic Center"),
    (0x09, "Van Ness"),
    (0x0a, "Church"),
    (0x0b, "Castro"),
    (0x0c, "Forest Hill"),
    (0x0d, "West Portal"),
    (0x19, "Union Square/Market Street"),
    (0x1a, "Chinatown - Rose Pak"),
    (0x1b, "Yerba Buena/Moscone"),
];

const AC_TRANSIT: &[(u16, &str)] = &[(0x00, "City Street")];

const CALTRAIN: &[(u16, &str)] = &[
    (1, "Zone 1"),
    (2, "Zone 2"),
    (3, "Zone 3"),
    (4, "Zone 4"),
    (5, "Zone 5"),
    (6, "Zone 6"),
];

fn lookup(t: &[(u16, &'static str)], id: u16) -> Option<&'static str> {
    t.iter().find(|(i, _)| *i == id).map(|(_, n)| *n)
}

pub fn agency_name(id: u16) -> String {
    lookup(AGENCIES, id)
        .map(str::to_string)
        .unwrap_or_else(|| format!("0x{id:04x}"))
}

fn station(agency: u16, id: u16) -> String {
    let table = match agency {
        0x0001 => Some(AC_TRANSIT),
        0x0004 => Some(BART),
        0x0006 => Some(CALTRAIN),
        0x0012 => Some(MUNI),
        _ => None,
    };
    table
        .and_then(|t| lookup(t, id))
        .map(|n| format!("{n} (0x{id:04x})"))
        .unwrap_or_else(|| format!("0x{id:04x}"))
}

/// Segundos desde 1900-01-01 UTC → hora del Pacífico.
fn stamp_1900(secs: u64) -> Option<Stamp> {
    if secs == 0 {
        return None;
    }
    let unix = secs as i64 - 2_208_988_800;
    Some(Stamp::from_seconds(
        unix,
        (1970, 1, 1),
        pacific_offset(unix),
    ))
}

/// Medio según el código de transporte (Metrodroid `ClipperTrip.mode`).
fn mode(code: u16, agency: u16) -> Mode {
    match code {
        0x62 => match agency {
            0x0019 | 0x001b => Mode::Ferry,
            0x0006 | 0x000c => Mode::Train,
            _ => Mode::Tram,
        },
        0x6f => Mode::Metro,
        0x61 | 0x75 | 0x77 => Mode::Bus,
        0x73 => Mode::Ferry,
        0x78 => Mode::Train,
        _ => Mode::Other,
    }
}

/// Registro de viaje (Flipper `dump_ride_event`).
fn ride(r: &[u8]) -> Option<Trip> {
    if r.len() < RECORD || r[0] != 0x10 {
        return None;
    }
    let agency = be(r, 2, 2)? as u16;
    if agency == 0 {
        return None;
    }
    let mut t = Trip::new(mode(be(r, 0x1e, 2)? as u16, agency), r);
    t.agency = Some(agency_name(agency));
    t.fare = Some(be(r, 6, 2)? as u16 as i16 as i64);
    let vehicle = be(r, 0x0a, 2)? as u16;
    if vehicle != 0 && vehicle != 0xffff {
        t.vehicle = Some(vehicle.to_string());
    }
    t.when = stamp_1900(be(r, 0x0c, 4)?);
    t.from = Some(station(agency, be(r, 0x14, 2)? as u16));
    let off = be(r, 0x10, 4)?;
    if off != 0 {
        t.end = stamp_1900(off);
        t.to = Some(station(agency, be(r, 0x16, 2)? as u16));
    }
    Some(t)
}

pub fn decode(app: &DesApp) -> Option<TransitView> {
    let ident = app.data(FILE_IDENTITY).filter(|d| d.len() >= 5)?;
    let mut v = TransitView::new(Kind::Clipper, super::Currency::Usd, "tr-tz-pacific");
    v.source_credits = vec![super::SRC_FLIPPER, super::SRC_METRODROID];
    v.serial = be(ident, 1, 4).map(|s| s.to_string());
    v.info.push((
        tr!("tr-clipper-type"),
        tr!(if app.aid == AID_MOBILE {
            "tr-clipper-mobile"
        } else {
            "tr-clipper-card"
        }),
    ));
    if let Some(cash) = app.data(FILE_ECASH).filter(|d| d.len() >= 32) {
        v.balance = be(cash, 0x12, 2).map(|b| b as u16 as i16 as i64);
        if let Some(s) = be(cash, 4, 4).and_then(stamp_1900) {
            v.info.push((tr!("tr-last-update"), s.text()));
        }
        if let Some(c) = be(cash, 2, 2) {
            v.info.push((tr!("tr-counter"), c.to_string()));
        }
    }
    if let Some(exp) = app
        .data(FILE_EXPIRY)
        .and_then(|d| be(d, 8, 2))
        .filter(|d| *d != 0)
    {
        v.info.push((
            tr!("tr-expiry"),
            Stamp::date(exp as i64, (1900, 1, 1)).text(),
        ));
    }
    // Historial: en el orden del índice (Flipper) o, sin índice, de atrás adelante (Metrodroid).
    let history = app.data(FILE_HISTORY).unwrap_or(&[]);
    let mut trips: Vec<Trip> = Vec::new();
    let order: Vec<usize> = match app.data(FILE_HISTIDX) {
        Some(idx) => idx
            .iter()
            .take(16)
            .take_while(|b| **b != 0xFF)
            .map(|b| *b as usize)
            .collect(),
        None => (0..history.len() / RECORD).rev().collect(),
    };
    for i in order {
        let Some(r) = history.get(i * RECORD..(i + 1) * RECORD) else {
            break;
        };
        let Some(t) = ride(r) else { continue };
        // Registros temporales con la misma hora: se queda el que tiene salida.
        if let Some(p) = trips.iter().position(|o| o.when == t.when) {
            if trips[p].end.is_some() {
                continue;
            }
            trips.remove(p);
        }
        trips.push(t);
    }
    for r in app.records(FILE_REFILLS, RECORD) {
        let Some(when) = be(&r, 4, 4).and_then(stamp_1900) else {
            continue;
        };
        let mut t = Trip::new(Mode::TicketMachine, &r);
        t.when = Some(when);
        t.what = Some(tr!("tr-topup"));
        t.agency = be(&r, 2, 2).map(|a| agency_name(a as u16));
        t.vehicle = Some(super::hex(&r[8..12]));
        t.fare = be(&r, 0x0e, 2).map(|a| -(a as i64));
        trips.push(t);
    }
    trips.sort_by_key(|t| std::cmp::Reverse(t.when));
    v.trips = trips;
    v.raw = app.raw();
    Some(v)
}

/// Ficheros sintéticos (no son de ninguna tarjeta real) con la estructura
/// documentada: (id, tipo, contenido). Los usan las pruebas, el modo simulado
/// y la demostración.
pub fn sample_files() -> Vec<(u8, u8, Vec<Vec<u8>>)> {
    let t1900 = |y, m, d, h: u64, mi: u64| {
        ((super::days_from_civil(y, m, d) - super::days_from_civil(1900, 1, 1)) as u64 * 86400
            + h * 3600
            + mi * 60) as u32
    };
    let mut ident = vec![0u8; 32];
    ident[1..5].copy_from_slice(&1_234_567_890u32.to_be_bytes());
    let mut cash = vec![0u8; 32];
    cash[2..4].copy_from_slice(&7u16.to_be_bytes());
    cash[4..8].copy_from_slice(&t1900(2025, 6, 2, 16, 40).to_be_bytes());
    cash[0x12..0x14].copy_from_slice(&1234i16.to_be_bytes());
    let mut hist = vec![0u8; 512];
    let mut put =
        |slot: usize, agency: u16, fare: i16, on: u32, off: u32, zon: u16, zoff: u16, code: u16| {
            let r = &mut hist[slot * RECORD..(slot + 1) * RECORD];
            r[0] = 0x10;
            r[2..4].copy_from_slice(&agency.to_be_bytes());
            r[6..8].copy_from_slice(&fare.to_be_bytes());
            r[0x0c..0x10].copy_from_slice(&on.to_be_bytes());
            r[0x10..0x14].copy_from_slice(&off.to_be_bytes());
            r[0x14..0x16].copy_from_slice(&zon.to_be_bytes());
            r[0x16..0x18].copy_from_slice(&zoff.to_be_bytes());
            r[0x1e..0x20].copy_from_slice(&code.to_be_bytes());
        };
    put(
        0,
        0x0004,
        410,
        t1900(2025, 6, 2, 15, 5),
        t1900(2025, 6, 2, 15, 31),
        0x09,
        0x18,
        0x6f,
    );
    put(1, 0x0012, 250, t1900(2025, 6, 1, 9, 12), 0, 0x05, 0, 0x62);
    put(2, 0x0001, 225, t1900(2025, 5, 30, 18, 0), 0, 0x00, 0, 0x61);
    let mut idx = vec![0xFFu8; 16];
    idx[..3].copy_from_slice(&[0, 1, 2]);
    let mut refill = vec![0u8; 32];
    refill[2..4].copy_from_slice(&0x0004u16.to_be_bytes());
    refill[4..8].copy_from_slice(&t1900(2025, 5, 29, 8, 30).to_be_bytes());
    refill[8..12].copy_from_slice(&[0x00, 0x00, 0x12, 0x34]);
    refill[0x0e..0x10].copy_from_slice(&2000u16.to_be_bytes());
    vec![
        (1, 1, vec![vec![0u8; 32]]),
        (2, 1, vec![cash]),
        (4, 1, vec![refill]),
        (6, 1, vec![idx]),
        (8, 0, vec![ident]),
        (0x0E, 0, vec![hist]),
    ]
}

/// Vista de demostración construida con [`sample_files`].
pub fn sample_view() -> Option<TransitView> {
    let files = sample_files()
        .into_iter()
        .map(|(id, ftype, chunks)| super::DesFile {
            id,
            ftype: Some(ftype),
            data: chunks.concat(),
            ..Default::default()
        })
        .collect();
    decode(&DesApp {
        aid: AID_CARD,
        files,
        failed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_card() {
        let v = sample_view().unwrap();
        assert_eq!(v.serial.as_deref(), Some("1234567890"));
        assert_eq!(v.balance, Some(1234));
        assert_eq!(v.money(1234), "$12.34");
        assert_eq!(v.trips.len(), 4);
        let bart = &v.trips[0];
        assert_eq!(bart.agency.as_deref(), Some("BART"));
        assert_eq!(bart.mode, Mode::Metro);
        assert_eq!(bart.fare, Some(410));
        assert_eq!(bart.from.as_deref(), Some("Montgomery St (0x0009)"));
        assert_eq!(bart.to.as_deref(), Some("Downtown Berkeley (0x0018)"));
        // 15:05 UTC del 2 de junio = 08:05 PDT.
        assert_eq!(bart.when.unwrap().text(), "2025-06-02 08:05");
        assert_eq!(v.trips[1].agency.as_deref(), Some("Muni"));
        assert_eq!(v.trips[1].mode, Mode::Tram);
        assert_eq!(v.trips[1].to, None);
        let refill = v.trips.last().unwrap();
        assert_eq!(refill.fare, Some(-2000));
        assert_eq!(refill.mode, Mode::TicketMachine);
    }

    #[test]
    fn empty_and_negative() {
        let mut files = sample_files();
        // Saldo negativo (I16BE).
        files[1].2[0][0x12..0x14].copy_from_slice(&(-150i16).to_be_bytes());
        // Sin índice: se recorre el historial de atrás adelante.
        files.retain(|f| f.0 != 6);
        let files = files
            .into_iter()
            .map(|(id, ftype, c)| super::super::DesFile {
                id,
                ftype: Some(ftype),
                data: c.concat(),
                ..Default::default()
            })
            .collect();
        let v = decode(&DesApp {
            aid: AID_MOBILE,
            files,
            failed: false,
        })
        .unwrap();
        assert_eq!(v.balance, Some(-150));
        assert_eq!(v.trips.len(), 4);
        assert!(decode(&DesApp::default()).is_none());
        assert_eq!(agency_name(0x99), "0x0099");
    }
}
