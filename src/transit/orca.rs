//! ORCA (Seattle / Puget Sound), MIFARE DESFire, generación original.
//!
//! Sigue Metrodroid `transit/orca/OrcaTransitData.kt` y `OrcaTransaction.kt`
//! (commit b910c1806fd86aa545223baf1d21fc5afe68eee2, GPL-3.0-or-later) y la
//! tabla `data/orca/agencies.csv`: aplicación `0x3010F2`, saldo en el fichero 4
//! (bytes 41–42, big endian, céntimos de USD), historial de usos (fichero 2) y
//! de recargas (fichero 3) en registros de 48 bytes, y número de serie en la
//! aplicación `FFFFFF`, fichero 0x0F, bytes 4–7. El firmware de Flipper no tiene
//! analizador de ORCA en ese commit. Metrodroid no documenta la "next-gen ORCA"
//! (2022+): esas tarjetas se reconocen pero sus datos quedan como "no documentado".

use super::{DesApp, Kind, Mode, Stamp, TransitView, Trip, be, bits, pacific_offset};
use crate::tr;

/// `0x3010F2` en el orden del cliente.
pub const AID: u32 = 0xF21030;
/// Aplicación `FFFFFF` con el número de serie.
pub const AID_SERIAL: u32 = 0xFFFFFF;
/// Otra aplicación ORCA listada en `aid_desfire.json` (solo reconocimiento).
pub const AID_EXTRA: u32 = 0xF213F0;

const RECORD: usize = 48;

const AGENCIES: &[(u64, &str, &str)] = &[
    (2, "Community Transit", "CT"),
    (3, "Everett Transit", "ET"),
    (4, "King County Metro Transit", "KCM"),
    (5, "Kitsap Transit", "KT"),
    (6, "Pierce Transit", "PT"),
    (7, "Sound Transit", "ST"),
    (8, "Washington State Ferries", "WSF"),
];

const CT: u64 = 0x02;
const KCM: u64 = 0x04;
const ST: u64 = 0x07;

const FTP_FERRY: u64 = 0x08;
const FTP_SOUNDER: u64 = 0x09;
const FTP_BUS: u64 = 0x80;
const FTP_STREETCAR: u64 = 0xF9;
const FTP_BRT: u64 = 0xFA;
const FTP_LINK: u64 = 0xFB;
const FTP_PURSE_DEBIT: u64 = 0xFE;

const TRANS_CANCEL: u64 = 0x01;
const TRANS_TAP_IN: u64 = 0x03;
const TRANS_TAP_OUT: u64 = 0x07;

pub fn agency_name(id: u64) -> String {
    AGENCIES
        .iter()
        .find(|a| a.0 == id)
        .map(|a| a.1.to_string())
        .unwrap_or_else(|| format!("0x{id:x}"))
}

fn record(r: &[u8], topup: bool) -> Option<Trip> {
    let ts = bits(r, 28, 32)?;
    if ts == 0 {
        return None;
    }
    let agency = bits(r, 24, 4)?;
    let ftp = bits(r, 60, 8)?;
    let coach = bits(r, 68, 24)?;
    let fare = bits(r, 120, 15)? as i64;
    let trans = bits(r, 136, 8)?;
    let monorail = agency == KCM && ftp == FTP_PURSE_DEBIT && coach == 3;
    let water_taxi = agency == KCM && ftp == FTP_PURSE_DEBIT && coach != 3;
    let mode = if topup {
        Mode::TicketMachine
    } else if monorail {
        Mode::Monorail
    } else if water_taxi {
        Mode::Ferry
    } else {
        match ftp {
            FTP_LINK => Mode::Metro,
            FTP_SOUNDER => Mode::Train,
            FTP_FERRY => Mode::Ferry,
            FTP_STREETCAR => Mode::Tram,
            _ => Mode::Bus,
        }
    };
    let mut t = Trip::new(mode, r);
    let unix = ts as i64;
    t.when = Some(Stamp::from_seconds(
        unix,
        (1970, 1, 1),
        pacific_offset(unix),
    ));
    t.agency = Some(if monorail {
        "SMS".into()
    } else if water_taxi {
        "KCWT".into()
    } else {
        agency_name(agency)
    });
    t.fare = Some(if topup || trans == TRANS_TAP_OUT {
        -fare
    } else {
        fare
    });
    t.balance_after = bits(r, 272, 16).map(|b| b as i64);
    t.what = Some(if topup {
        tr!("tr-topup")
    } else {
        tr!(match trans {
            TRANS_TAP_IN => "tr-tap-on",
            TRANS_TAP_OUT => "tr-tap-off",
            TRANS_CANCEL => "tr-cancelled",
            _ => "tr-purse-use",
        })
    });
    // Rutas tal como las nombra Metrodroid cuando no hay base de estaciones.
    t.route = Some(if topup {
        tr!("tr-topup")
    } else if monorail {
        "Seattle Monorail".into()
    } else if water_taxi {
        "Water Taxi".into()
    } else if agency == ST && ftp == FTP_LINK {
        "Link Light Rail".into()
    } else if agency == ST && ftp == FTP_SOUNDER {
        "Sounder".into()
    } else if ftp == FTP_STREETCAR {
        "Seattle Streetcar".into()
    } else if agency == ST {
        "Express Bus".into()
    } else if ftp == FTP_BRT && agency == KCM {
        "RapidRide".into()
    } else if ftp == FTP_BRT && agency == CT {
        "Swift".into()
    } else if ftp == FTP_BUS {
        tr!("tr-mode-bus")
    } else {
        format!("0x{ftp:02X}")
    });
    // Número de coche o de estación en bruto (Metrodroid lo busca en MdST).
    let station_like = (agency == ST && (ftp == FTP_LINK || ftp == FTP_SOUNDER))
        || agency == 8
        || ftp == FTP_STREETCAR
        || ftp == FTP_BRT;
    if station_like {
        t.from = Some(format!("#{coach}"));
    } else if coach != 0 && !monorail {
        t.vehicle = Some(coach.to_string());
    }
    Some(t)
}

pub fn decode(app: &DesApp, serial_app: Option<&DesApp>) -> Option<TransitView> {
    let mut v = TransitView::new(Kind::Orca, super::Currency::Usd, "tr-tz-pacific");
    v.source_credits = vec![super::SRC_METRODROID];
    v.serial = serial_app
        .and_then(|a| a.data(0x0F))
        .and_then(|d| be(d, 4, 4))
        .map(|s| s.to_string());
    v.balance = app.data(4).and_then(|d| be(d, 41, 2)).map(|b| b as i64);
    if v.balance.is_none() && v.serial.is_none() && app.files.is_empty() {
        return None;
    }
    let mut trips: Vec<Trip> = app
        .records(2, RECORD)
        .iter()
        .filter_map(|r| record(r, false))
        .collect();
    trips.extend(
        app.records(3, RECORD)
            .iter()
            .filter_map(|r| record(r, true)),
    );
    trips.sort_by_key(|t| std::cmp::Reverse(t.when));
    v.trips = trips;
    v.notes.push(tr!("tr-orca-nextgen"));
    v.raw = app.raw();
    if let Some(s) = serial_app {
        v.raw.extend(s.raw());
    }
    Some(v)
}

/// Registro sintético de 48 bytes con los campos documentados.
pub fn sample_record(
    agency: u64,
    unix: u64,
    ftp: u64,
    coach: u64,
    fare: u64,
    trans: u64,
    balance: u64,
) -> Vec<u8> {
    let mut r = vec![0u8; RECORD];
    let mut put = |start: usize, len: usize, val: u64| {
        for i in 0..len {
            let bit = (val >> (len - 1 - i)) & 1;
            let p = start + i;
            if bit == 1 {
                r[p / 8] |= 0x80 >> (p % 8);
            }
        }
    };
    put(24, 4, agency);
    put(28, 32, unix);
    put(60, 8, ftp);
    put(68, 24, coach);
    put(120, 15, fare);
    put(136, 8, trans);
    put(272, 16, balance);
    r
}

pub fn sample_apps() -> (DesApp, DesApp) {
    let t = |y: i32, m: u32, d: u32, h: i64| {
        (super::days_from_civil(y, m, d) * 86400 + h * 3600) as u64
    };
    let mut purse = vec![0u8; 64];
    purse[41..43].copy_from_slice(&2345u16.to_be_bytes());
    let uses = [
        sample_record(
            KCM,
            t(2025, 4, 3, 16),
            FTP_BUS,
            4321,
            275,
            TRANS_TAP_IN,
            2345,
        ),
        sample_record(ST, t(2025, 4, 2, 23), FTP_LINK, 12, 300, TRANS_TAP_IN, 2620),
    ];
    let topups = [sample_record(ST, t(2025, 4, 1, 18), 0x0B, 0, 2000, 0, 2920)];
    let f = |id, ftype, data: Vec<u8>, records: Vec<Vec<u8>>| super::DesFile {
        id,
        ftype: Some(ftype),
        data,
        records,
        ..Default::default()
    };
    let main = DesApp {
        aid: AID,
        files: vec![
            f(2, 4, Vec::new(), uses.to_vec()),
            f(3, 4, Vec::new(), topups.to_vec()),
            f(4, 0, purse, Vec::new()),
        ],
        failed: false,
    };
    let mut ser = vec![0u8; 16];
    ser[4..8].copy_from_slice(&12_030_625u32.to_be_bytes());
    let serial = DesApp {
        aid: AID_SERIAL,
        files: vec![f(0x0F, 0, ser, Vec::new())],
        failed: false,
    };
    (main, serial)
}

pub fn sample_view() -> Option<TransitView> {
    let (a, s) = sample_apps();
    decode(&a, Some(&s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_card() {
        let v = sample_view().unwrap();
        assert_eq!(v.serial.as_deref(), Some("12030625"));
        assert_eq!(v.balance, Some(2345));
        assert_eq!(v.trips.len(), 3);
        let bus = &v.trips[0];
        assert_eq!(bus.agency.as_deref(), Some("King County Metro Transit"));
        assert_eq!(bus.mode, Mode::Bus);
        assert_eq!(bus.fare, Some(275));
        assert_eq!(bus.vehicle.as_deref(), Some("4321"));
        // 16:00 UTC en abril = 09:00 PDT.
        assert_eq!(bus.when.unwrap().text(), "2025-04-03 09:00");
        assert_eq!(v.trips[1].mode, Mode::Metro);
        assert_eq!(v.trips[1].from.as_deref(), Some("#12"));
        assert_eq!(v.trips[2].fare, Some(-2000));
        assert_eq!(agency_name(0xF), "0xf");
    }
}
