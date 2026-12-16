//! Opal (Sídney, Nueva Gales del Sur), MIFARE DESFire.
//!
//! Sigue el plugin de Flipper `applications/main/nfc/plugins/supported_cards/opal.c`
//! (commit 430e9978c6e744e58a19f50d28df90b85cf31612, GPL-3.0): aplicación
//! `31 45 53`, fichero 7 de 16 bytes con campos de bits en little endian
//! (serie 32, dígito de control 4, bloqueada 1, nº de transacción 16, saldo 21
//! con signo, días 15, minutos 11, medio 3, uso 4, recarga automática 1,
//! viajes semanales 4, suma de control 16), época 1980-01-01 en hora local.
//! Contrastado con Metrodroid `transit/opal/OpalTransitData.kt` y `OpalData.kt`
//! (commit b910c1806fd86aa545223baf1d21fc5afe68eee2, GPL-3.0-or-later).

use super::{DesApp, Kind, Mode, Stamp, TransitView, Trip};
use crate::tr;

/// Bytes `31 45 53` en el orden del cliente.
pub const AID: u32 = 0x534531;
const FILE: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpalFile {
    pub serial: u32,
    pub check_digit: u8,
    pub blocked: bool,
    pub txn_number: u16,
    pub balance: i32,
    pub days: u16,
    pub minutes: u16,
    pub mode: u8,
    pub usage: u8,
    pub auto_topup: bool,
    pub weekly_journeys: u8,
    pub checksum: u16,
}

fn field(v: u128, start: u32, len: u32) -> u128 {
    (v >> start) & ((1u128 << len) - 1)
}

pub fn parse(d: &[u8]) -> Option<OpalFile> {
    let b: [u8; 16] = d.get(..16)?.try_into().ok()?;
    let v = u128::from_le_bytes(b);
    let raw_bal = field(v, 53, 21) as i32;
    let f = OpalFile {
        serial: field(v, 0, 32) as u32,
        check_digit: field(v, 32, 4) as u8,
        blocked: field(v, 36, 1) == 1,
        txn_number: field(v, 37, 16) as u16,
        balance: if raw_bal & (1 << 20) != 0 {
            raw_bal - (1 << 21)
        } else {
            raw_bal
        },
        days: field(v, 74, 15) as u16,
        minutes: field(v, 89, 11) as u16,
        mode: field(v, 100, 3) as u8,
        usage: field(v, 103, 4) as u8,
        auto_topup: field(v, 107, 1) == 1,
        weekly_journeys: field(v, 108, 4) as u8,
        checksum: field(v, 112, 16) as u16,
    };
    (f.check_digit <= 9).then_some(f)
}

/// Número impreso en la tarjeta: `3085 22SS SSSS SSSC`.
pub fn card_number(f: &OpalFile) -> String {
    format!(
        "3085 22{:02} {:04} {:03}{}",
        f.serial / 10_000_000,
        (f.serial / 1000) % 10_000,
        f.serial % 1000,
        f.check_digit
    )
}

pub fn decode(app: &DesApp) -> Option<TransitView> {
    let raw = app.data(FILE)?;
    let f = parse(raw)?;
    let mut v = TransitView::new(Kind::Opal, super::Currency::Aud, "tr-tz-sydney");
    v.source_credits = vec![super::SRC_FLIPPER, super::SRC_METRODROID];
    v.serial = Some(card_number(&f));
    v.balance = Some(f.balance as i64);
    // Usos 4..6 son del ferry de Manly (equivalen a 1..3 en otros medios).
    let manly = (4..=6).contains(&f.usage);
    let mode = if manly { 4 } else { f.mode };
    let usage = if manly { f.usage - 3 } else { f.usage };
    let mut t = Trip::new(
        match mode {
            0 => Mode::Train,
            1 => Mode::Ferry,
            2 => Mode::Bus,
            4 => Mode::Ferry,
            _ => Mode::Unknown,
        },
        &raw[..16],
    );
    t.when = Some(Stamp::date_time(
        f.days as i64,
        f.minutes as u32,
        (1980, 1, 1),
    ));
    t.what = Some(tr!(match usage {
        0 => "tr-opal-new",
        1 => "tr-opal-tapon-new",
        2 => "tr-opal-tapon-same",
        3 => "tr-opal-tapon-other",
        7 => "tr-opal-tapoff-distance",
        8 => "tr-opal-tapoff-flat",
        9 => "tr-opal-tapoff-auto",
        10 => "tr-opal-tapoff-nostart",
        11 => "tr-opal-reversal",
        12 => "tr-opal-rejected",
        _ => "tr-opal-unknown",
    }));
    t.route = Some(tr!(match mode {
        0 => "tr-opal-mode-rail",
        1 => "tr-opal-mode-ferry-lr",
        2 => "tr-opal-mode-bus",
        4 => "tr-opal-mode-manly",
        _ => "tr-opal-mode-unknown",
    }));
    v.trips.push(t);
    v.info
        .push((tr!("tr-opal-weekly"), f.weekly_journeys.to_string()));
    v.info.push((tr!("tr-opal-txn"), f.txn_number.to_string()));
    v.info.push((
        tr!("tr-opal-autotopup"),
        tr!(if f.auto_topup { "tr-yes" } else { "tr-no" }),
    ));
    v.info.push((
        tr!("tr-opal-blocked"),
        tr!(if f.blocked { "tr-yes" } else { "tr-no" }),
    ));
    v.info
        .push((tr!("tr-checksum"), format!("{:04X}", f.checksum)));
    v.notes.push(tr!("tr-opal-limit"));
    v.raw = app.raw();
    Some(v)
}

/// Fichero 7 sintético a partir de los campos (para pruebas y demostración).
pub fn encode(f: &OpalFile) -> [u8; 16] {
    let mut v: u128 = 0;
    let mut put = |start: u32, len: u32, val: u128| v |= (val & ((1u128 << len) - 1)) << start;
    put(0, 32, f.serial as u128);
    put(32, 4, f.check_digit as u128);
    put(36, 1, f.blocked as u128);
    put(37, 16, f.txn_number as u128);
    put(53, 21, (f.balance as i64 & 0x1F_FFFF) as u128);
    put(74, 15, f.days as u128);
    put(89, 11, f.minutes as u128);
    put(100, 3, f.mode as u128);
    put(103, 4, f.usage as u128);
    put(107, 1, f.auto_topup as u128);
    put(108, 4, f.weekly_journeys as u128);
    put(112, 16, f.checksum as u128);
    v.to_le_bytes()
}

pub fn sample() -> OpalFile {
    OpalFile {
        serial: 12_345_678,
        check_digit: 5,
        blocked: false,
        txn_number: 321,
        balance: 1625,
        days: (super::days_from_civil(2025, 3, 14) - super::days_from_civil(1980, 1, 1)) as u16,
        minutes: 17 * 60 + 42,
        mode: 0,
        usage: 7,
        auto_topup: true,
        weekly_journeys: 3,
        checksum: 0xBEEF,
    }
}

pub fn sample_view() -> Option<TransitView> {
    let files = vec![super::DesFile {
        id: FILE,
        ftype: Some(0),
        data: encode(&sample()).to_vec(),
        ..Default::default()
    }];
    decode(&DesApp {
        aid: AID,
        files,
        failed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_view() {
        let s = sample();
        assert_eq!(parse(&encode(&s)), Some(s));
        let neg = OpalFile { balance: -75, ..s };
        assert_eq!(parse(&encode(&neg)).unwrap().balance, -75);
        let v = sample_view().unwrap();
        assert_eq!(v.serial.as_deref(), Some("3085 2201 2345 6785"));
        assert_eq!(v.money(1625), "A$16.25");
        assert_eq!(v.trips[0].when.unwrap().text(), "2025-03-14 17:42");
        assert_eq!(v.trips[0].mode, Mode::Train);
        // Manly: uso 5 → transbordo del mismo medio en ferry.
        let manly = parse(&encode(&OpalFile {
            usage: 5,
            mode: 2,
            ..s
        }))
        .unwrap();
        assert_eq!(manly.usage, 5);
        // Dígito de control fuera de rango: no es un fichero Opal.
        assert!(
            parse(&encode(&OpalFile {
                check_digit: 12,
                ..s
            }))
            .is_none()
        );
    }

    #[test]
    fn metrodroid_bit_order_matches() {
        // Metrodroid invierte los 16 bytes y lee MSB primero: la suma de control
        // ocupa los bits 0..16 del búfer invertido.
        let raw = encode(&sample());
        let mut rev = raw;
        rev.reverse();
        assert_eq!(super::super::bits(&rev, 0, 16), Some(0xBEEF));
        assert_eq!(super::super::bits(&rev, 96, 32), Some(12_345_678));
        assert_eq!(super::super::bits(&rev, 92, 4), Some(5));
    }
}
