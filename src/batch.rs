//! Modo lote: cada lectura añade una fila a una tabla que se exporta a CSV.
//!
//! Contrato entre paquetes (docs/PENDING.md §4.4). Lo usan los paneles LF y el
//! registro de UID HF. **Prohibido** con EMV y tarjetas de transporte: los
//! datos de pago y los viajes son personales y no se tabulan.

/// Columna de la tabla: identificador estable (cabecera CSV) y título visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub id: String,
    pub title: String,
}

impl Column {
    pub fn new(id: &str, title: &str) -> Column {
        Column { id: id.to_string(), title: title.to_string() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Segundos Unix de la lectura.
    pub time: u64,
    pub cells: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// Lectura en curso (el panel relanza el lector tras cada resultado).
    pub running: bool,
    /// Descarta una lectura idéntica a la fila anterior (la misma tarjeta sigue en la antena).
    pub skip_repeats: bool,
}

impl Batch {
    pub fn new(name: &str, columns: Vec<Column>) -> Batch {
        Batch { name: name.to_string(), columns, rows: Vec::new(), running: false, skip_repeats: true }
    }

    /// Añade una fila con la hora actual. Devuelve `false` si se descartó por
    /// repetida. Las celdas que falten se rellenan vacías y las sobrantes se ignoran.
    pub fn push(&mut self, cells: Vec<String>) -> bool {
        self.push_at(crate::builds::now_secs(), cells)
    }

    pub fn push_at(&mut self, time: u64, mut cells: Vec<String>) -> bool {
        cells.resize(self.columns.len(), String::new());
        if self.skip_repeats && self.rows.last().is_some_and(|r| r.cells == cells) {
            return false;
        }
        self.rows.push(Row { time, cells, note: String::new() });
        true
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }

    /// CSV (RFC 4180): `time` en ISO 8601 UTC, las columnas y `note`.
    pub fn to_csv(&self) -> String {
        let mut s = String::from("time");
        for c in &self.columns {
            s.push(',');
            s.push_str(&csv_field(&c.id));
        }
        s.push_str(",note\r\n");
        for r in &self.rows {
            s.push_str(&iso_time(r.time));
            for c in &r.cells {
                s.push(',');
                s.push_str(&csv_field(c));
            }
            s.push(',');
            s.push_str(&csv_field(&r.note));
            s.push_str("\r\n");
        }
        s
    }
}

/// Comillas solo si hace falta. Un campo que empieza por `=`, `+`, `-` o `@`
/// se prefija con `'` para que una hoja de cálculo no lo ejecute como fórmula
/// (también si empieza por tabulador o salto de línea).
pub fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['\t', '\r', '\n']) || s.starts_with(['=', '+', '-', '@']) && !s.chars().skip(1).all(|c| c.is_ascii_digit() || c == '.') { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
pub fn iso_time(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", (secs % 86400) / 3600, (secs % 3600) / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_batch_csv_defuses_tab_cr_lf() {
        for p in ["\tx", "\rx", "\nx", "=1+1", "@a"] {
            assert!(csv_field(p).trim_start_matches('"').starts_with('\''), "{p:?}");
        }
        assert_eq!(csv_field("0057169547"), "0057169547");
    }

    #[test]
    fn rows_notes_and_csv() {
        let mut b = Batch::new("EM4100", vec![Column::new("id", "ID"), Column::new("dez10", "DEZ 10")]);
        assert!(b.push_at(1_785_628_800, vec!["0F0368568B".into(), "0057169547".into()]));
        // La misma tarjeta sigue en la antena: no se repite.
        assert!(!b.push_at(1_785_628_801, vec!["0F0368568B".into(), "0057169547".into()]));
        assert!(b.push_at(1_785_628_802, vec!["0102030405".into()]));
        b.rows[0].note = "Puerta, \"norte\"".into();
        let csv = b.to_csv();
        assert_eq!(
            csv,
            "time,id,dez10,note\r\n2026-08-02T00:00:00Z,0F0368568B,0057169547,\"Puerta, \"\"norte\"\"\"\r\n2026-08-02T00:00:02Z,0102030405,,\r\n"
        );
        b.skip_repeats = false;
        assert!(b.push_at(5, vec!["0102030405".into(), String::new()]));
        assert_eq!(b.rows.len(), 3);
    }

    #[test]
    fn csv_injection_guard() {
        assert_eq!(csv_field("=cmd|' /C calc'!A0"), "'=cmd|' /C calc'!A0");
        assert_eq!(csv_field("-12"), "-12");
        assert_eq!(csv_field("@SUM(1)"), "'@SUM(1)");
        assert_eq!(csv_field("a\nb"), "\"a\nb\"");
    }
}
