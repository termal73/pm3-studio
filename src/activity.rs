//! Actividad de la biblioteca (registro que solo crece, con tope), calendario
//! y estadísticas. Lógica pura y probada; la vista está en `ui::dumps`.
//!
//! El registro guarda qué pasó, cuándo y el nombre visible del volcado: nunca
//! claves ni contenido de tarjetas.

use crate::library::{Entry, civil, local_day};
use serde::{Deserialize, Serialize};

/// Entradas máximas del registro (las más antiguas se descartan).
pub const MAX_EVENTS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Added,
    Imported,
    Renamed,
    Moved,
    Duplicated,
    Deleted,
    Restored,
    Exported,
    Flipper,
    Shared,
}

impl Kind {
    pub const ALL: [Kind; 10] = [Kind::Added, Kind::Imported, Kind::Renamed, Kind::Moved, Kind::Duplicated, Kind::Deleted, Kind::Restored, Kind::Exported, Kind::Flipper, Kind::Shared];
    pub fn key(self) -> &'static str {
        match self {
            Kind::Added => "act-added",
            Kind::Imported => "act-imported",
            Kind::Renamed => "act-renamed",
            Kind::Moved => "act-moved",
            Kind::Duplicated => "act-duplicated",
            Kind::Deleted => "act-deleted",
            Kind::Restored => "act-restored",
            Kind::Exported => "act-exported",
            Kind::Flipper => "act-flipper",
            Kind::Shared => "act-shared",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub ts: u64,
    pub kind: Kind,
    /// Nombre visible (etiqueta o fichero), recortado.
    pub name: String,
}

/// Nombre de un suceso: sin caracteres de control y recortado.
pub fn clean_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(80).collect()
}

/// Añade un suceso al registro, con tope y sin caracteres de control.
pub fn push(log: &mut Vec<Event>, ts: u64, kind: Kind, name: &str) {
    let name = clean_name(name);
    log.push(Event { ts, kind, name });
    if log.len() > MAX_EVENTS {
        let extra = log.len() - MAX_EVENTS;
        log.drain(..extra);
    }
}

/// Sucesos agrupados por día local, del más reciente al más antiguo.
pub fn by_day<'a>(log: &'a [Event], offset: i64, filter: &[Kind]) -> Vec<(i64, Vec<&'a Event>)> {
    let mut out: Vec<(i64, Vec<&Event>)> = Vec::new();
    for e in log.iter().rev().filter(|e| filter.is_empty() || filter.contains(&e.kind)) {
        let d = local_day(e.ts, offset);
        match out.last_mut() {
            Some((day, v)) if *day == d => v.push(e),
            _ => out.push((d, vec![e])),
        }
    }
    out
}

pub fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Días desde 1970-01-01 de una fecha civil (inversa de `library::civil`).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Día de la semana: 0 = lunes … 6 = domingo (1970-01-01 fue jueves).
pub fn weekday(day: i64) -> u32 {
    (day + 3).rem_euclid(7) as u32
}

/// Celdas de un mes en semanas de 7: `None` fuera del mes. La semana empieza
/// en lunes (`monday`) o en domingo.
pub fn month_grid(y: i64, m: u32, monday: bool) -> Vec<Option<i64>> {
    let first = days_from_civil(y, m, 1);
    let lead = if monday { weekday(first) } else { (weekday(first) + 1) % 7 };
    let mut v: Vec<Option<i64>> = (0..lead).map(|_| None).collect();
    v.extend((0..days_in_month(y, m) as i64).map(|i| Some(first + i)));
    while !v.len().is_multiple_of(7) {
        v.push(None);
    }
    v
}

/// Volcados creados por día local.
pub fn per_day(entries: &[Entry], offset: i64) -> std::collections::HashMap<i64, usize> {
    let mut m = std::collections::HashMap::new();
    for e in entries {
        *m.entry(local_day(e.created, offset)).or_insert(0) += 1;
    }
    m
}

/// Mes siguiente o anterior.
pub fn add_month(y: i64, m: u32, delta: i32) -> (i64, u32) {
    let idx = y * 12 + m as i64 - 1 + delta as i64;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

/// Mes y año de un día.
pub fn month_of(day: i64) -> (i64, u32) {
    let (y, m, _) = civil(day);
    (y, m)
}

/// Estadísticas de la biblioteca.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub total: usize,
    pub favs: usize,
    pub tags: usize,
    /// (tipo de tarjeta, cuántos), de más a menos.
    pub by_card: Vec<(String, usize)>,
    /// Últimos 12 meses: ((año, mes), cuántos), del más antiguo al actual.
    pub by_month: Vec<((i64, u32), usize)>,
    pub lf: usize,
    pub hf: usize,
}

pub fn stats(entries: &[Entry], now: u64, offset: i64) -> Stats {
    let mut by_card: std::collections::BTreeMap<String, usize> = Default::default();
    let mut tags = std::collections::BTreeSet::new();
    for e in entries {
        *by_card.entry(if e.card.is_empty() { "?".into() } else { e.card.clone() }).or_insert(0) += 1;
        tags.extend(e.tags.iter().map(|t| t.to_lowercase()));
    }
    let mut by_card: Vec<(String, usize)> = by_card.into_iter().collect();
    by_card.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let (cy, cm) = month_of(local_day(now, offset));
    let by_month = (0..12)
        .rev()
        .map(|k| {
            let ym = add_month(cy, cm, -k);
            (ym, entries.iter().filter(|e| month_of(local_day(e.created, offset)) == ym).count())
        })
        .collect();
    let lf = entries.iter().filter(|e| crate::library::is_lf(e)).count();
    Stats { total: entries.len(), favs: entries.iter().filter(|e| e.fav).count(), tags: tags.len(), by_card, by_month, lf, hf: entries.len() - lf }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_years_and_month_lengths() {
        assert!(is_leap(2024) && is_leap(2000) && !is_leap(1900) && !is_leap(2026));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
        for d in [-1000i64, 0, 19000, 20804, 30000] {
            let (y, m, dd) = civil(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(days_from_civil(2024, 2, 29) + 1, days_from_civil(2024, 3, 1));
    }

    #[test]
    fn week_starts() {
        // 1 de diciembre de 2026 es martes.
        let first = days_from_civil(2026, 12, 1);
        assert_eq!(weekday(first), 1);
        let g = month_grid(2026, 12, true);
        assert_eq!(g[0], None);
        assert_eq!(g[1], Some(first));
        assert_eq!(g.len() % 7, 0);
        let g = month_grid(2026, 12, false);
        assert_eq!(g[2], Some(first));
        // Febrero de 2021 empieza en lunes y cabe justo en cuatro semanas.
        assert_eq!(month_grid(2021, 2, true).len(), 28);
        assert_eq!(add_month(2026, 1, -1), (2025, 12));
        assert_eq!(add_month(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn local_time_bucketing() {
        // 23:30 UTC del 31/12/2026 ya es 1/1/2027 en Madrid (UTC+1).
        let ts = (days_from_civil(2026, 12, 31) * 86400 + 23 * 3600 + 1800) as u64;
        assert_eq!(civil(local_day(ts, 0)), (2026, 12, 31));
        assert_eq!(civil(local_day(ts, 3600)), (2027, 1, 1));
        let mut log = vec![];
        push(&mut log, ts, Kind::Added, "a");
        push(&mut log, ts + 3600, Kind::Renamed, "b\nc");
        assert_eq!(log[1].name, "bc");
        let g = by_day(&log, 3600, &[]);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].1[0].kind, Kind::Renamed);
        assert_eq!(by_day(&log, 0, &[]).len(), 2);
        assert_eq!(by_day(&log, 0, &[Kind::Added]).len(), 1);
    }

    #[test]
    fn log_is_capped() {
        let mut log = vec![];
        for i in 0..MAX_EVENTS + 5 {
            push(&mut log, i as u64, Kind::Added, "x");
        }
        assert_eq!(log.len(), MAX_EVENTS);
        assert_eq!(log[0].ts, 5);
    }

    #[test]
    fn statistics() {
        let mk = |card: &str, created: u64, fav: bool| Entry {
            path: format!("{card}{created}.bin").into(),
            kind: crate::library::Kind::MifareClassic,
            uid: None,
            card: card.into(),
            created,
            label: String::new(),
            notes: String::new(),
            fav,
            tags: vec!["Trabajo".into()],
            source: crate::library::Source::Proxmark,
            size: 0,
            hash: None,
            edited: 0,
            status: Default::default(),
            location: None,
        };
        let now = (days_from_civil(2026, 12, 17) * 86400) as u64;
        let old = (days_from_civil(2025, 1, 5) * 86400) as u64;
        let s = stats(&[mk("MIFARE Classic 1K", now, true), mk("MIFARE Classic 1K", now - 40 * 86400, false), mk("NTAG215", old, false)], now, 0);
        assert_eq!((s.total, s.favs, s.tags), (3, 1, 1));
        assert_eq!(s.by_card[0], ("MIFARE Classic 1K".into(), 2));
        assert_eq!(s.by_month.len(), 12);
        assert_eq!(s.by_month[11], ((2026, 12), 1));
        assert_eq!(s.by_month[10], ((2026, 11), 1));
        assert_eq!(s.by_month[0].0, (2026, 1));
    }
}
