//! Tarjetas IC japonesas interoperables (Suica, PASMO, ICOCA, Kitaca, manaca,
//! TOICA, SUGOCA, nimoca, Hayakaken, PiTaPa) sobre FeliCa, sistema 0x0003.
//!
//! Sigue Metrodroid `transit/suica/SuicaTransitData.kt`, `SuicaTrip.kt`,
//! `SuicaUtil.kt` y `SuicaConsts.kt` (commit
//! b910c1806fd86aa545223baf1d21fc5afe68eee2, GPL-3.0-or-later): historial en
//! el servicio 0x090F (bloque 0 = el más reciente, 16 bytes: consola, proceso,
//! fecha en los bytes 4–5 con año 7 bits + mes 4 + día 5, línea y estación de
//! entrada 6/7, de salida 8/9, saldo little endian en 10–11, región en 15) y
//! las validaciones de torno en el servicio 0x108F (horas BCD en los bytes 8–9).
//! La familia se distingue por los códigos de servicio exclusivos.
//!
//! No se incluye la base de estaciones: las estaciones se muestran con sus
//! códigos de línea y estación.

use super::{Kind, Mode, Stamp, TransitView, Trip, bcd, be, le};
use crate::tr;

pub const SYSTEM_CODE: u16 = 0x0003;
pub const SERVICE_HISTORY: u16 = 0x090F;
pub const SERVICE_INOUT: u16 = 0x108F;
/// Bloques que guarda el historial y el registro de torniquetes.
pub const HISTORY_BLOCKS: u8 = 20;
pub const INOUT_BLOCKS: u8 = 3;

const HAYAKAKEN: &[u16] = &[
    0x1f88, 0x1f8a, 0x2048, 0x204a, 0x2448, 0x244a, 0x2488, 0x248a, 0x24c8, 0x24ca, 0x2508, 0x250a,
    0x2548, 0x254a,
];
const ICOCA: &[u16] = &[0x1a48, 0x1a4a, 0x1a88, 0x1a8a, 0x9608, 0x960a];
const KITACA: &[u16] = &[
    0x1848, 0x184b, 0x2088, 0x208b, 0x20c8, 0x20cb, 0x2108, 0x210b, 0x2148, 0x214b, 0x2188, 0x218b,
];
const MANACA: &[u16] = &[
    0x9888, 0x988b, 0x98cc, 0x98cf, 0x9908, 0x990a, 0x9948, 0x994a, 0x9988, 0x998b,
];
const NIMOCA: &[u16] = &[
    0x1f48, 0x1f4a, 0x1f88, 0x1f8a, 0x1fc8, 0x1fca, 0x2008, 0x200a, 0x2048, 0x204a,
];
const PASMO: &[u16] = &[
    0x1848, 0x184b, 0x1908, 0x190a, 0x1948, 0x194b, 0x1988, 0x198b, 0x1cc8, 0x1cca, 0x1d08, 0x1d0a,
    0x2308, 0x230a, 0x2348, 0x234b, 0x2388, 0x238b, 0x23c8, 0x23cb,
];
const PITAPA: &[u16] = &[0x1b88, 0x1b8a, 0x9748, 0x974a];
const SUGOCA: &[u16] = &[
    0x1f88, 0x1f8a, 0x2048, 0x204b, 0x21c8, 0x21cb, 0x2208, 0x220a, 0x2248, 0x224a, 0x2288, 0x228a,
];
const SUICA: &[u16] = &[
    0x1808, 0x180a, 0x1848, 0x184b, 0x18c8, 0x18ca, 0x1908, 0x190a, 0x1948, 0x194b, 0x1988, 0x198b,
    0x2308, 0x230a, 0x2348, 0x234b, 0x2388, 0x238b, 0x23c8, 0x23cb,
];
const TOICA: &[u16] = &[
    0x1848, 0x184b, 0x1e08, 0x1e0a, 0x1e48, 0x1e4a, 0x1e88, 0x1e8a, 0x1e8b, 0x1ecc, 0x1ecf,
];

const FAMILIES: &[(&str, &[u16])] = &[
    ("Hayakaken", HAYAKAKEN),
    ("ICOCA", ICOCA),
    ("Kitaca", KITACA),
    ("manaca", MANACA),
    ("nimoca", NIMOCA),
    ("PASMO", PASMO),
    ("PiTaPa", PITAPA),
    // SUGOCA no tiene servicios propios: solo se resta de los demás (SuicaUtil.kt).
    ("SUGOCA", SUGOCA),
    ("Suica", SUICA),
    ("TOICA", TOICA),
];

/// Servicios de la tarjeta sintética de la demo (incluye 0x1808, exclusivo de Suica).
pub const SAMPLE_SERVICES: &[u16] = &[0x008B, 0x090F, 0x108F, 0x10CB, 0x1808, 0x180A];

/// Nombre de la familia según los servicios exclusivos; `None` si es ambiguo.
/// Igual que `getCardName`: Suica no descarta los de manaca (comparten servicios).
pub fn family(services: &[u16]) -> Option<&'static str> {
    let unique = |i: usize| -> usize {
        let (name, mine) = FAMILIES[i];
        mine.iter()
            .filter(|s| {
                FAMILIES.iter().enumerate().all(|(j, (other, set))| {
                    j == i || (name == "Suica" && *other == "manaca") || !set.contains(s)
                })
            })
            .filter(|s| services.contains(s))
            .count()
    };
    let hits: Vec<&str> = (0..FAMILIES.len())
        .filter(|&i| FAMILIES[i].0 != "SUGOCA" && unique(i) > 0)
        .map(|i| FAMILIES[i].0)
        .collect();
    (hits.len() == 1).then(|| hits[0])
}

fn console_key(c: u8) -> Option<&'static str> {
    Some(match c {
        0x03 => "tr-jp-term-fare-adjust",
        0x04 => "tr-jp-term-portable",
        0x05 => "tr-jp-term-vehicle",
        0x07 | 0x08 => "tr-jp-term-ticket",
        0x09 => "tr-jp-term-quick-charge",
        0x12 => "tr-jp-term-tvm-monorail",
        0x13..=0x15 => "tr-jp-term-tvm",
        0x16 => "tr-jp-term-turnstile",
        0x17 => "tr-jp-term-validator",
        0x18 => "tr-jp-term-booth",
        0x19 => "tr-jp-term-green",
        0x1a => "tr-jp-term-gate",
        0x1b => "tr-jp-term-mobile",
        0x1c => "tr-jp-term-connection",
        0x1d => "tr-jp-term-transfer",
        0x1f => "tr-jp-term-simple-deposit",
        0x46 | 0x48 => "tr-jp-term-view-altte",
        0xc7 => "tr-jp-term-pos",
        0xc8 => "tr-jp-term-vending",
        _ => return None,
    })
}

fn process_key(p: u8) -> Option<&'static str> {
    Some(match p {
        0x01 => "tr-jp-proc-fare",
        0x02 => "tr-jp-proc-charge",
        0x03 => "tr-jp-proc-magnetic",
        0x04 => "tr-jp-proc-adjust",
        0x05 => "tr-jp-proc-admission",
        0x06 => "tr-jp-proc-booth-exit",
        0x07 => "tr-jp-proc-issue",
        0x08 => "tr-jp-proc-booth-deduction",
        0x0d | 0x0f | 0x1f => "tr-jp-proc-bus",
        0x11 => "tr-jp-proc-reissue",
        0x13 => "tr-jp-proc-shinkansen",
        0x14 => "tr-jp-proc-entry-autocharge",
        0x15 => "tr-jp-proc-exit-autocharge",
        0x23 => "tr-jp-proc-special-ticket",
        0x46 | 0xc6 => "tr-jp-proc-purchase",
        0x48 => "tr-jp-proc-bonus",
        0x49 => "tr-jp-proc-deposit",
        0x4a => "tr-jp-proc-cancel",
        0x4b | 0xcb => "tr-jp-proc-merch-admission",
        0x84 => "tr-jp-proc-third-pay",
        0x85 => "tr-jp-proc-third-admission",
        _ => return None,
    })
}

fn name_or_hex(k: Option<&'static str>, v: u8) -> String {
    k.map(|k| tr!(k)).unwrap_or_else(|| format!("0x{v:02X}"))
}

fn is_tvm(c: u8) -> bool {
    matches!(c, 0x03 | 0x07 | 0x08 | 0x12 | 0x13 | 0x14 | 0x15)
}

fn is_sale(c: u8) -> bool {
    c == 0xc7 || c == 0xc8
}

/// Fecha del bloque (`extractDate`): en ventas también hora y minuto.
pub fn date(b: &[u8; 16]) -> Option<Stamp> {
    if be(b, 4, 2)? == 0 {
        return None;
    }
    let y = super::bits(b, 32, 7)? as i32 + 2000;
    let mo = super::bits(b, 39, 4)? as u32;
    let d = super::bits(b, 43, 5)? as u32;
    let hm = if is_sale(b[0]) {
        Some((super::bits(b, 48, 5)? as u32, super::bits(b, 53, 6)? as u32))
    } else {
        None
    };
    Some(Stamp { y, mo, d, hm })
}

fn bcd_byte(b: u8) -> Option<u32> {
    bcd(b as u64, 2).map(|v| v as u32)
}

/// Decodifica el historial (bloque 0 = el más reciente) y las validaciones de torno.
pub fn decode(services: &[u16], history: &[[u8; 16]], inout: &[[u8; 16]]) -> TransitView {
    let mut v = TransitView::new(Kind::JapanIc, super::Currency::Jpy, "tr-tz-tokyo");
    v.source_credits = vec![super::SRC_METRODROID];
    v.card_name = family(services)
        .map(str::to_string)
        .unwrap_or_else(|| tr!("tr-jp-generic"));
    let mut used = vec![false; inout.len()];
    for (i, b) in history.iter().enumerate() {
        let Some(when) = date(b) else { continue };
        let balance = le(b, 10, 2).unwrap_or(0) as i64;
        if v.balance.is_none() {
            v.balance = Some(balance);
        }
        let prev = history
            .get(i + 1)
            .filter(|p| date(p).is_some())
            .and_then(|p| le(p, 10, 2))
            .map(|p| p as i64);
        let (c, p) = (b[0], b[1]);
        let mode = if is_tvm(c) {
            Mode::TicketMachine
        } else if c == 0xc8 {
            Mode::VendingMachine
        } else if c == 0xc7 {
            Mode::Pos
        } else if c == 0x05 {
            Mode::Bus
        } else {
            Mode::Metro
        };
        let mut t = Trip::new(mode, b);
        t.when = Some(when);
        t.what = Some(format!(
            "{} · {}",
            name_or_hex(console_key(c), c),
            name_or_hex(process_key(p), p)
        ));
        t.fare = prev.map(|pb| pb - balance);
        t.balance_after = Some(balance);
        let region = b[15];
        let places = !(is_sale(c) || p == 0x02);
        if places && c == 0x05 {
            t.route = be(b, 6, 2).map(|x| format!("{x:04X}"));
            t.from = be(b, 8, 2).map(|x| format!("{region:02X}/{x:04X}"));
        } else if places {
            t.from = Some(format!("{region:02X}/{:02X}-{:02X}", b[6], b[7]));
            if !is_tvm(c) {
                t.to = Some(format!("{region:02X}/{:02X}-{:02X}", b[8], b[9]));
            }
        }
        // Torniquetes: hora de salida y de entrada a partir de 0x108F.
        if c == 0x16 {
            let fare = t.fare.unwrap_or(0);
            for (k, tap) in inout.iter().enumerate() {
                if used[k]
                    || tap[0] & 0x80 != 0
                    || be(tap, 2, 2) != be(b, 8, 2)
                    || be(tap, 6, 2) != be(b, 4, 2)
                    || le(tap, 10, 2).map(|x| x as i64) != Some(fare)
                {
                    continue;
                }
                if let (Some(h), Some(m)) = (bcd_byte(tap[8]), bcd_byte(tap[9])) {
                    t.end = Some(Stamp {
                        hm: Some((h, m)),
                        ..when
                    });
                }
                used[k] = true;
                break;
            }
            for (k, tap) in inout.iter().enumerate() {
                if used[k]
                    || tap[0] & 0x80 == 0
                    || be(tap, 2, 2) != be(b, 6, 2)
                    || be(tap, 6, 2) != be(b, 4, 2)
                {
                    continue;
                }
                if let (Some(h), Some(m)) = (bcd_byte(tap[8]), bcd_byte(tap[9])) {
                    t.when = Some(Stamp {
                        hm: Some((h, m)),
                        ..when
                    });
                }
                used[k] = true;
                break;
            }
        }
        v.trips.push(t);
    }
    v.info
        .push((tr!("tr-system-code"), format!("{SYSTEM_CODE:04X}")));
    v.info.push((
        tr!("tr-services"),
        services
            .iter()
            .map(|s| format!("{s:04X}"))
            .collect::<Vec<_>>()
            .join(" "),
    ));
    v.notes.push(tr!("tr-jp-stations"));
    for (i, b) in history.iter().enumerate() {
        v.raw
            .push((format!("{SERVICE_HISTORY:04X}/{i:02}"), super::hex(b)));
    }
    for (i, b) in inout.iter().enumerate() {
        v.raw
            .push((format!("{SERVICE_INOUT:04X}/{i:02}"), super::hex(b)));
    }
    v
}

/// Bloque de historial sintético (campos en el orden del registro de 16 bytes).
#[allow(clippy::too_many_arguments)]
fn block(
    c: u8,
    p: u8,
    y: u32,
    mo: u32,
    d: u32,
    entry: (u8, u8),
    exit: (u8, u8),
    balance: u16,
) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0] = c;
    b[1] = p;
    let date = ((y - 2000) << 9) | (mo << 5) | d;
    b[4..6].copy_from_slice(&(date as u16).to_be_bytes());
    b[6] = entry.0;
    b[7] = entry.1;
    b[8] = exit.0;
    b[9] = exit.1;
    b[10..12].copy_from_slice(&balance.to_le_bytes());
    b
}

/// Historial sintético (bloque 0 = el más reciente).
pub fn sample_history() -> Vec<[u8; 16]> {
    vec![
        block(0x16, 0x01, 2025, 2, 11, (0x01, 0x10), (0x02, 0x20), 1820),
        block(0xc7, 0x46, 2025, 2, 10, (0, 0), (0, 0), 2020),
        block(0x05, 0x0d, 2025, 2, 9, (0x12, 0x34), (0x00, 0x56), 2250),
        block(0x08, 0x02, 2025, 2, 8, (0x01, 0x10), (0, 0), 2460),
        block(0x16, 0x01, 2025, 2, 7, (0x02, 0x20), (0x01, 0x10), 460),
        [0u8; 16],
    ]
}

/// Validaciones sintéticas del torno (salida y entrada del viaje más reciente).
pub fn sample_inout() -> Vec<[u8; 16]> {
    let date = ((25u16) << 9) | (2 << 5) | 11;
    let tap = |exit: bool, station: (u8, u8), h: u8, m: u8, fare: u16| {
        let mut b = [0u8; 16];
        b[0] = if exit { 0x20 } else { 0xA0 };
        b[2] = station.0;
        b[3] = station.1;
        b[6..8].copy_from_slice(&date.to_be_bytes());
        b[8] = h;
        b[9] = m;
        b[10..12].copy_from_slice(&fare.to_le_bytes());
        b
    };
    vec![
        tap(true, (0x02, 0x20), 0x08, 0x47, 200),
        tap(false, (0x01, 0x10), 0x08, 0x21, 0),
    ]
}

pub fn sample_view() -> TransitView {
    decode(SAMPLE_SERVICES, &sample_history(), &sample_inout())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(family(SAMPLE_SERVICES), Some("Suica"));
        assert_eq!(family(&[0x1a48]), Some("ICOCA"));
        assert_eq!(family(&[0x1cc8]), Some("PASMO"));
        // 0x1848 lo comparten varias: ambiguo.
        assert_eq!(family(&[0x1848]), None);
        assert_eq!(family(&[0x1a48, 0x1cc8]), None);
    }

    #[test]
    fn decodes_history() {
        let v = sample_view();
        assert_eq!(v.card_name, "Suica");
        assert_eq!(v.balance, Some(1820));
        assert_eq!(v.trips.len(), 5);
        let t = &v.trips[0];
        assert_eq!(t.mode, Mode::Metro);
        assert_eq!(t.fare, Some(200));
        assert_eq!(t.when.unwrap().text(), "2025-02-11 08:21");
        assert_eq!(t.end.unwrap().text(), "2025-02-11 08:47");
        assert_eq!(t.from.as_deref(), Some("00/01-10"));
        assert_eq!(v.trips[1].mode, Mode::Pos);
        assert_eq!(v.trips[2].mode, Mode::Bus);
        // Recarga: el saldo sube, el importe es negativo.
        assert_eq!(v.trips[3].fare, Some(-2000));
        assert_eq!(v.trips[3].mode, Mode::TicketMachine);
        // El registro más antiguo no tiene anterior: sin importe.
        assert_eq!(v.trips[4].fare, None);
    }
}
