//! Comparar dos volcados: diferencias por bloque (o por fila de 16 bytes si
//! no son MIFARE Classic), un resumen que explica qué cambió y exportación a
//! texto y CSV. Sin interfaz: la vista está en `ui::dumps`.

use crate::mifare::{Dump, is_trailer, sector_of};

/// Qué es el bloque que cambia (para explicar el cambio con palabras).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Uid,
    Trailer,
    Value,
    Data,
    /// Fila de bytes de un fichero que no es MIFARE Classic.
    Raw,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Bloque (o fila) y sector si es MIFARE Classic.
    pub index: usize,
    pub sector: Option<usize>,
    pub role: Role,
    pub a: Vec<Option<u8>>,
    pub b: Vec<Option<u8>>,
    /// Posiciones que cambian dentro de la fila.
    pub changed: Vec<usize>,
}

/// Resumen semántico: claves de texto i18n con sus argumentos.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Summary {
    pub uid: Option<(String, String)>,
    pub key_sectors: Vec<usize>,
    pub access_sectors: Vec<usize>,
    /// (bloque, valor antes, valor después)
    pub values: Vec<(usize, Option<i32>, Option<i32>)>,
    pub data_blocks: usize,
    pub size_differs: bool,
    /// Sectores donde A (o B) no tiene datos (`--`: claves desconocidas o sin
    /// leer) y el otro sí. No cuentan como cambios de claves, permisos o datos.
    pub unknown_a: Vec<usize>,
    pub unknown_b: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Diff {
    /// Todas las filas (con o sin cambios), en orden.
    pub rows: Vec<Row>,
    pub summary: Summary,
}

impl Diff {
    /// Índices de las filas con cambios (para saltar con n/p y F7).
    pub fn changes(&self) -> Vec<usize> {
        self.rows.iter().enumerate().filter(|(_, r)| !r.changed.is_empty()).map(|(i, _)| i).collect()
    }
}

fn bytes(d: &Dump, i: usize) -> Vec<Option<u8>> {
    match d.blocks.get(i) {
        Some(b) => b.iter().enumerate().map(|(j, x)| if d.unknown[i][j] { None } else { Some(*x) }).collect(),
        None => vec![None; 16],
    }
}

fn changed(a: &[Option<u8>], b: &[Option<u8>]) -> Vec<usize> {
    (0..a.len().max(b.len())).filter(|&j| a.get(j).copied().flatten() != b.get(j).copied().flatten() || a.get(j).is_none() != b.get(j).is_none()).collect()
}

fn hex(v: &[Option<u8>]) -> String {
    v.iter().map(|b| b.map(|x| format!("{x:02X}")).unwrap_or_else(|| "--".into())).collect::<Vec<_>>().join(" ")
}

pub fn mfc(a: &Dump, b: &Dump) -> Diff {
    let n = a.blocks.len().max(b.blocks.len());
    let mut d = Diff { summary: Summary { size_differs: a.blocks.len() != b.blocks.len(), ..Default::default() }, ..Default::default() };
    if a.uid() != b.uid() {
        d.summary.uid = Some((a.uid(), b.uid()));
    }
    for i in 0..n {
        let (x, y) = (bytes(a, i), bytes(b, i));
        let ch = changed(&x, &y);
        let s = sector_of(i);
        let full = |v: &[Option<u8>]| -> Option<[u8; 16]> { v.iter().copied().collect::<Option<Vec<u8>>>().and_then(|v| v.try_into().ok()) };
        let va = full(&x).and_then(|b| crate::export::value_block(&b)).map(|v| v.0);
        let vb = full(&y).and_then(|b| crate::export::value_block(&b)).map(|v| v.0);
        let role = if i == 0 {
            Role::Uid
        } else if is_trailer(i) {
            Role::Trailer
        } else if va.is_some() || vb.is_some() {
            Role::Value
        } else {
            Role::Data
        };
        // Un byte desconocido en un lado y conocido en el otro no es un cambio:
        // es falta de datos (se resalta igual, pero el resumen lo dice aparte).
        let known = |v: &[Option<u8>], j: usize| v.get(j).copied().flatten().is_some();
        for (side, mine, other) in [(&mut d.summary.unknown_a, &x, &y), (&mut d.summary.unknown_b, &y, &x)] {
            if ch.iter().any(|&j| !known(mine, j) && known(other, j)) && side.last() != Some(&s) {
                side.push(s);
            }
        }
        let real: Vec<usize> = ch.iter().copied().filter(|&j| known(&x, j) && known(&y, j)).collect();
        if !real.is_empty() {
            match role {
                Role::Trailer => {
                    if real.iter().any(|&j| !(6..10).contains(&j)) {
                        d.summary.key_sectors.push(s);
                    }
                    if real.iter().any(|&j| (6..10).contains(&j)) {
                        d.summary.access_sectors.push(s);
                    }
                }
                Role::Value => d.summary.values.push((i, va, vb)),
                Role::Data => d.summary.data_blocks += 1,
                _ => {}
            }
        }
        d.rows.push(Row { index: i, sector: Some(s), role, a: x, b: y, changed: ch });
    }
    d
}

/// Diferencias de dos ficheros cualesquiera, por filas de 16 bytes (con tope).
pub fn raw(a: &[u8], b: &[u8]) -> Diff {
    const MAX: usize = 64 * 1024;
    let (a, b) = (&a[..a.len().min(MAX)], &b[..b.len().min(MAX)]);
    let n = a.len().max(b.len()).div_ceil(16);
    let mut d = Diff { summary: Summary { size_differs: a.len() != b.len(), ..Default::default() }, ..Default::default() };
    for i in 0..n {
        let row = |s: &[u8]| -> Vec<Option<u8>> { (0..16).map(|j| s.get(i * 16 + j).copied()).collect() };
        let (x, y) = (row(a), row(b));
        let ch = changed(&x, &y);
        if !ch.is_empty() {
            d.summary.data_blocks += 1;
        }
        d.rows.push(Row { index: i, sector: None, role: Role::Raw, a: x, b: y, changed: ch });
    }
    d
}

/// Exportación en texto: resumen ya traducido y una línea por fila cambiada.
pub fn to_txt(d: &Diff, a_name: &str, b_name: &str, summary_lines: &[String]) -> String {
    let mut s = format!("A: {a_name}\nB: {b_name}\n\n");
    for l in summary_lines {
        s.push_str(&format!("* {l}\n"));
    }
    s.push('\n');
    for r in d.rows.iter().filter(|r| !r.changed.is_empty()) {
        let idx = match r.sector {
            Some(sec) => format!("{:03} (S{sec:02})", r.index),
            None => format!("{:06X}", r.index * 16),
        };
        s.push_str(&format!("{idx}\n  A {}\n  B {}\n", hex(&r.a), hex(&r.b)));
    }
    s
}

/// CSV (una fila por bloque cambiado). Los campos pasan por `datax::csv_field`:
/// las celdas `--` (sin dato) empiezan por `-` y se neutralizan.
pub fn to_csv(d: &Diff) -> String {
    let mut s = String::from("index,sector,role,a,b,changed_bytes\n");
    for r in d.rows.iter().filter(|r| !r.changed.is_empty()) {
        let role = format!("{:?}", r.role).to_lowercase();
        let sec = r.sector.map(|x| x.to_string()).unwrap_or_default();
        let ch = r.changed.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ");
        let f = |x: &str| crate::datax::csv_field(x, ',');
        s.push_str(&format!("{},{sec},{role},{},{},{ch}\n", r.index, f(&hex(&r.a)), f(&hex(&r.b))));
    }
    s
}

/// Siguiente o anterior cambio desde la fila actual (con vuelta al principio).
pub fn step(changes: &[usize], cur: Option<usize>, forward: bool) -> Option<usize> {
    if changes.is_empty() {
        return None;
    }
    Some(match (cur, forward) {
        (None, true) => changes[0],
        (None, false) => *changes.last()?,
        (Some(c), true) => changes.iter().copied().find(|&x| x > c).unwrap_or(changes[0]),
        (Some(c), false) => changes.iter().rev().copied().find(|&x| x < c).unwrap_or(*changes.last()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_summary_of_a_mifare_diff() {
        let a = crate::mock::mock_dump();
        let mut b = a.clone();
        b.set_block_hex(0, "11223344F90804006263646566676869").unwrap();
        // Claves del sector 5 y bits de acceso del sector 6.
        b.set_block_hex(23, "112233445566FF078069FFFFFFFFFFFF").unwrap();
        b.set_block_hex(27, "FFFFFFFFFFFF7F078869FFFFFFFFFFFF").unwrap();
        // Monedero: 100 -> 90 en el bloque 9; dato en el bloque 13.
        let val = |v: i32| {
            let x = v.to_le_bytes();
            let n = (!v).to_le_bytes();
            format!("{}{}{}09F609F6", hex_s(&x), hex_s(&n), hex_s(&x))
        };
        let mut a2 = a.clone();
        a2.set_block_hex(9, &val(100)).unwrap();
        b.set_block_hex(9, &val(90)).unwrap();
        b.set_block_hex(13, "00000000000000000000000000000001").unwrap();
        let d = mfc(&a2, &b);
        assert_eq!(d.summary.uid, Some(("3AF73501".into(), "11223344".into())));
        assert_eq!(d.summary.key_sectors, vec![5]);
        assert_eq!(d.summary.access_sectors, vec![6]);
        assert_eq!(d.summary.values, vec![(9, Some(100), Some(90))]);
        assert_eq!(d.summary.data_blocks, 1);
        assert_eq!(d.changes(), vec![0, 9, 13, 23, 27]);
        assert_eq!(d.rows[0].changed, vec![0, 1, 2, 3]);
    }

    /// Un sector sin datos en B (claves desconocidas, `--`) no se resume como
    /// cambio de claves ni de permisos, sino como falta de datos.
    #[test]
    fn unknown_is_not_a_change() {
        let a = crate::mock::mock_dump();
        let mut b = a.clone();
        for blk in [56usize, 57, 58, 59, 60, 61, 62, 63] {
            b.unknown[blk] = [true; 16];
        }
        // Y un cambio real en el sector 2 para comprobar que no se mezclan.
        b.blocks[11][0] ^= 0xFF;
        let d = mfc(&a, &b);
        assert_eq!(d.summary.unknown_b, vec![14, 15]);
        assert!(d.summary.unknown_a.is_empty());
        assert_eq!(d.summary.key_sectors, vec![2]);
        assert!(d.summary.access_sectors.is_empty());
        assert_eq!(d.summary.data_blocks, 0);
        // Las filas siguen marcadas para verlas al navegar.
        assert!(d.changes().contains(&63));
        // Al revés, la falta de datos es de A.
        let r = mfc(&b, &a);
        assert_eq!(r.summary.unknown_a, vec![14, 15]);
        // Desconocido en los dos lados: ni cambio ni falta.
        let e = mfc(&b, &b);
        assert!(e.summary.unknown_a.is_empty() && e.summary.unknown_b.is_empty() && e.changes().is_empty());
    }

    fn hex_s(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02X}")).collect()
    }

    #[test]
    fn sec_diff_csv_defuses_missing_cells() {
        let d = Diff { rows: vec![Row { index: 0, sector: None, role: Role::Raw, a: vec![None, Some(1)], b: vec![Some(2), Some(3)], changed: vec![0] }], ..Default::default() };
        let c = to_csv(&d);
        assert!(c.contains(",'-- 01,"), "{c}");
    }

    #[test]
    fn navigation_wraps() {
        let c = [3, 7, 20];
        assert_eq!(step(&c, None, true), Some(3));
        assert_eq!(step(&c, Some(3), true), Some(7));
        assert_eq!(step(&c, Some(20), true), Some(3));
        assert_eq!(step(&c, Some(3), false), Some(20));
        assert_eq!(step(&c, Some(10), false), Some(7));
        assert_eq!(step(&[], None, true), None);
    }

    #[test]
    fn raw_and_exports() {
        let d = raw(b"abcdefghijklmnopXYZ", b"abcdefghijklmnopXYW!");
        assert!(d.summary.size_differs);
        assert_eq!(d.changes(), vec![1]);
        assert_eq!(d.rows[1].changed, vec![2, 3]);
        let csv = to_csv(&d);
        assert_eq!(csv.lines().count(), 2);
        assert!(csv.lines().nth(1).unwrap().starts_with("1,,raw,58 59 5A --"));
        let txt = to_txt(&d, "a.bin", "b.bin", &["1 fila".into()]);
        assert!(txt.contains("* 1 fila") && txt.contains("000010"));
        // Iguales: sin cambios.
        assert!(mfc(&crate::mock::mock_dump(), &crate::mock::mock_dump()).changes().is_empty());
    }
}
