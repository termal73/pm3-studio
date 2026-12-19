//! Exportaciones de datos (CSV, JSON, XML, YAML, XLSX, SQLite) de uno o varios volcados.
//! Todo sale del modelo de [`crate::report::Report`]: las claves van ocultas
//! salvo que el informe se construyera con ellas. Etiquetas, notas y
//! etiquetas de usuario son texto hostil: se escapan en cada formato y en CSV
//! se neutralizan las fórmulas.

use crate::i18n::Lang;
use crate::library::Entry;
use crate::report::{Cell, Kind, Report};
use serde::Serialize;

/// Formatos de datos del diálogo de exportación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DFormat {
    CsvList,
    CsvBlocks,
    Json,
    Xml,
    Yaml,
    Xlsx,
    Sqlite,
}

impl DFormat {
    pub const ALL: [DFormat; 7] = [DFormat::CsvList, DFormat::CsvBlocks, DFormat::Json, DFormat::Xml, DFormat::Yaml, DFormat::Xlsx, DFormat::Sqlite];
    pub fn ext(self) -> &'static str {
        match self {
            DFormat::CsvList | DFormat::CsvBlocks => "csv",
            DFormat::Json => "json",
            DFormat::Xml => "xml",
            DFormat::Yaml => "yaml",
            DFormat::Xlsx => "xlsx",
            DFormat::Sqlite => "sqlite",
        }
    }
    /// Clave i18n del nombre (y `-desc` de la descripción).
    pub fn key(self) -> &'static str {
        match self {
            DFormat::CsvList => "dx-csv-list",
            DFormat::CsvBlocks => "dx-csv-blocks",
            DFormat::Json => "dx-json",
            DFormat::Xml => "dx-xml",
            DFormat::Yaml => "dx-yaml",
            DFormat::Xlsx => "dx-xlsx",
            DFormat::Sqlite => "dx-sqlite",
        }
    }
    /// ¿Puede llevar la tabla de bloques como opción?
    pub fn optional_blocks(self) -> bool {
        matches!(self, DFormat::Json | DFormat::Xml | DFormat::Yaml)
    }
    /// ¿Necesita los bloques (y por tanto leer cada volcado)?
    pub fn needs_blocks(self, opt: bool) -> bool {
        matches!(self, DFormat::CsvBlocks | DFormat::Xlsx | DFormat::Sqlite) || (self.optional_blocks() && opt)
    }
}

/// Bytes del fichero de datos. SQLite necesita una ruta: va por [`write_sqlite`].
pub fn render(items: &[Item], f: DFormat, keys_shown: bool, lang: Lang) -> Result<Vec<u8>, String> {
    Ok(match f {
        DFormat::CsvList => csv_list(items, csv_sep(lang)),
        DFormat::CsvBlocks => csv_blocks(items, csv_sep(lang)),
        DFormat::Json => to_json(items, keys_shown),
        DFormat::Xml => to_xml(items, keys_shown),
        DFormat::Yaml => to_yaml(items, keys_shown),
        DFormat::Xlsx => return to_xlsx(items),
        DFormat::Sqlite => return Err("sqlite".into()),
    })
}

/// Una fila de la tabla de bloques.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Block {
    pub block: String,
    pub sector: Option<usize>,
    pub hex: String,
    pub ascii: String,
    pub kind: &'static str,
}

/// Un volcado del listado, con sus bloques si se pidieron.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub name: String,
    pub card: String,
    pub uid: String,
    pub date: String,
    #[serde(skip)]
    pub created: u64,
    pub folder: String,
    pub file: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub keys_known: String,
    pub source: String,
    pub status: String,
    /// Solo el nombre del lugar (nunca la dirección ni las coordenadas).
    pub place: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
}

/// Tipo de una fila según los papeles de sus bytes.
fn row_kind(cells: &[Cell]) -> &'static str {
    let has = |k: Kind| cells.iter().any(|c| matches!(c, Cell::Byte(_, x) | Cell::Masked(x) if *x == k));
    if has(Kind::Uid) {
        "uid"
    } else if has(Kind::KeyA) && has(Kind::Access) {
        "trailer"
    } else if has(Kind::KeyA) || has(Kind::KeyB) {
        "key"
    } else if has(Kind::Access) {
        "config"
    } else if has(Kind::Modified) {
        "modified"
    } else if cells.iter().all(|c| *c == Cell::Unknown) && !cells.is_empty() {
        "unknown"
    } else {
        "data"
    }
}

fn sector_of(b: usize) -> usize {
    if b < 128 { b / 4 } else { 32 + (b - 128) / 16 }
}

/// Construye el elemento de un volcado a partir de su entrada y su informe.
pub fn item(e: &Entry, r: &Report, blocks: bool) -> Item {
    let mfc = r.card.starts_with("MIFARE Classic"); // i18n-ok: producto
    let unknown = crate::tr!("pv-key-unknown");
    let keys_known = if r.sectors.is_empty() {
        String::new()
    } else {
        let n: usize = r.sectors.iter().map(|s| (s.key_a != unknown) as usize + (s.key_b != unknown) as usize).sum();
        format!("{n}/{}", r.sectors.len() * 2)
    };
    let blocks = if blocks {
        r.rows
            .iter()
            .map(|row| Block {
                block: row.addr.clone(),
                sector: if mfc { row.addr.parse().ok().map(sector_of) } else { None },
                hex: row.cells.iter().map(crate::report::cell_hex).collect::<Vec<_>>().join(" "),
                ascii: row.cells.iter().map(crate::report::cell_ascii).collect(),
                kind: row_kind(&row.cells),
            })
            .collect()
    } else {
        Vec::new()
    };
    Item {
        name: crate::library::display_name(e),
        card: r.card.clone(),
        uid: e.uid.clone().unwrap_or_default(),
        date: if e.created > 0 { crate::report::date(e.created) } else { String::new() },
        created: e.created,
        folder: e.path.parent().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
        file: e.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        tags: e.tags.clone(),
        favorite: e.fav,
        keys_known,
        source: crate::tr!(crate::report::source_key(e.source)),
        status: crate::tr!(e.status.key()),
        place: e.location.as_ref().map(|l| l.place.clone()).unwrap_or_default(),
        blocks,
    }
}

// ------------------------------------------------------------------ CSV

/// Separador según el idioma: `;` en español (Excel con coma decimal), `,` en inglés.
pub fn csv_sep(l: Lang) -> char {
    match l {
        Lang::Es => ';',
        Lang::En => ',',
    }
}

/// Neutraliza fórmulas (=, +, -, @, tabulador, CR, LF) con un apóstrofo delante,
/// también si van tras espacios en blanco (incluido NBSP).
pub fn defuse(s: &str) -> String {
    if s.starts_with(['\t', '\r', '\n']) || s.trim_start().starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() }
}

/// Campo CSV según RFC 4180, ya neutralizado.
pub fn csv_field(s: &str, sep: char) -> String {
    let s = defuse(s);
    if s.contains([sep, '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

fn csv(rows: &[Vec<String>], sep: char) -> Vec<u8> {
    let mut out = String::from("\u{FEFF}");
    for r in rows {
        out += &r.iter().map(|f| csv_field(f, sep)).collect::<Vec<_>>().join(&sep.to_string());
        out += "\r\n";
    }
    out.into_bytes()
}

fn list_head() -> Vec<String> {
    ["lib-col-name", "lib-col-type", "col-uid", "col-date", "lib-col-folder", "lib-col-tags", "lib-col-fav", "lib-col-keys", "lib-col-source", "lib-col-status", "lib-col-place"].iter().map(|k| crate::tr!(k)).collect()
}

fn list_row(i: &Item) -> Vec<String> {
    vec![i.name.clone(), i.card.clone(), i.uid.clone(), i.date.clone(), i.folder.clone(), i.tags.join(", "), crate::tr!(if i.favorite { "yes" } else { "no" }), i.keys_known.clone(), i.source.clone(), i.status.clone(), i.place.clone()]
}

fn block_head() -> Vec<String> {
    ["lib-col-name", "dx-block", "dx-sector", "dx-hex", "dx-ascii", "dx-kind"].iter().map(|k| crate::tr!(k)).collect()
}

/// Listado de volcados.
pub fn csv_list(items: &[Item], sep: char) -> Vec<u8> {
    let mut rows = vec![list_head()];
    rows.extend(items.iter().map(list_row));
    csv(&rows, sep)
}

/// Tabla de bloques de uno o varios volcados (primera columna: el volcado).
pub fn csv_blocks(items: &[Item], sep: char) -> Vec<u8> {
    let mut rows = vec![block_head()];
    for i in items {
        for b in &i.blocks {
            rows.push(vec![i.name.clone(), b.block.clone(), b.sector.map(|s| s.to_string()).unwrap_or_default(), b.hex.clone(), b.ascii.clone(), b.kind.to_string()]);
        }
    }
    csv(&rows, sep)
}

// ----------------------------------------------------------------- JSON

pub fn to_json(items: &[Item], keys_shown: bool) -> Vec<u8> {
    let v = serde_json::json!({
        "app": "PM3 Studio",
        "version": env!("CARGO_PKG_VERSION"),
        "keys_shown": keys_shown,
        "dumps": items,
    });
    serde_json::to_vec_pretty(&v).unwrap_or_default()
}

// ------------------------------------------------------------------ XML

/// Escapa texto y atributos XML; los controles no válidos en XML 1.0 se sustituyen.
pub fn xml_esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\'' => o += "&apos;",
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => o.push('\u{FFFD}'),
            c => o.push(c),
        }
    }
    o
}

pub fn to_xml(items: &[Item], keys_shown: bool) -> Vec<u8> {
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<pm3studio version=\"{}\" keys_shown=\"{keys_shown}\">\n", env!("CARGO_PKG_VERSION"));
    for i in items {
        s += "  <dump>\n";
        for (k, v) in [("name", &i.name), ("card", &i.card), ("uid", &i.uid), ("date", &i.date), ("folder", &i.folder), ("file", &i.file), ("keys_known", &i.keys_known), ("source", &i.source), ("status", &i.status), ("place", &i.place)] {
            s += &format!("    <{k}>{}</{k}>\n", xml_esc(v));
        }
        s += &format!("    <favorite>{}</favorite>\n    <tags>\n", i.favorite);
        for t in &i.tags {
            s += &format!("      <tag>{}</tag>\n", xml_esc(t));
        }
        s += "    </tags>\n";
        if !i.blocks.is_empty() {
            s += "    <blocks>\n";
            for b in &i.blocks {
                let sector = b.sector.map(|x| format!(" sector=\"{x}\"")).unwrap_or_default();
                s += &format!("      <block n=\"{}\"{sector} kind=\"{}\"><hex>{}</hex><ascii>{}</ascii></block>\n", xml_esc(&b.block), b.kind, xml_esc(&b.hex), xml_esc(&b.ascii));
            }
            s += "    </blocks>\n";
        }
        s += "  </dump>\n";
    }
    s += "</pm3studio>\n";
    s.into_bytes()
}

// ----------------------------------------------------------------- YAML

/// Cadena YAML siempre entre comillas dobles, con escapes.
pub fn yaml_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => o += "\\\\",
            '"' => o += "\\\"",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            '\t' => o += "\\t",
            c if (c as u32) < 0x20 || ('\u{7F}'..='\u{9F}').contains(&c) || c == '\u{FFFE}' || c == '\u{FFFF}' || c == '\u{2028}' || c == '\u{2029}' || c == '\u{FEFF}' => o += &format!("\\u{:04X}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn to_yaml(items: &[Item], keys_shown: bool) -> Vec<u8> {
    let mut s = format!("app: \"PM3 Studio\"\nversion: \"{}\"\nkeys_shown: {keys_shown}\ndumps:\n", env!("CARGO_PKG_VERSION"));
    if items.is_empty() {
        s = s.replace("dumps:\n", "dumps: []\n");
    }
    for i in items {
        s += &format!("  - name: {}\n", yaml_str(&i.name));
        for (k, v) in [("card", &i.card), ("uid", &i.uid), ("date", &i.date), ("folder", &i.folder), ("file", &i.file), ("keys_known", &i.keys_known), ("source", &i.source), ("status", &i.status), ("place", &i.place)] {
            s += &format!("    {k}: {}\n", yaml_str(v));
        }
        s += &format!("    favorite: {}\n", i.favorite);
        if i.tags.is_empty() {
            s += "    tags: []\n";
        } else {
            s += "    tags:\n";
            for t in &i.tags {
                s += &format!("      - {}\n", yaml_str(t));
            }
        }
        if !i.blocks.is_empty() {
            s += "    blocks:\n";
            for b in &i.blocks {
                s += &format!("      - block: {}\n", yaml_str(&b.block));
                if let Some(x) = b.sector {
                    s += &format!("        sector: {x}\n");
                }
                s += &format!("        hex: {}\n        ascii: {}\n        kind: {}\n", yaml_str(&b.hex), yaml_str(&b.ascii), yaml_str(b.kind));
            }
        }
    }
    s.into_bytes()
}

// ----------------------------------------------------------------- XLSX

/// Hoja del listado (nunca la puede ocupar un volcado).
pub fn list_sheet() -> String {
    crate::tr!("dx-sheet")
}

/// Longitud en unidades UTF-16 (la que cuenta Excel).
fn u16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Recorta a `max` unidades UTF-16 sin partir caracteres.
fn cut16(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars().take_while(|c| {
        n += c.len_utf16();
        n <= max
    }).collect()
}

/// Nombre de hoja válido y único (sin distinguir mayúsculas): sin `[]:*?/\`,
/// sin apóstrofo en los extremos, como mucho 31 unidades y nunca vacío.
pub fn sheet_name(raw: &str, taken: &mut std::collections::HashSet<String>) -> String {
    let clean: String = raw.chars().map(|c| if "[]:*?/\\".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut base = cut16(clean.trim_matches('\''), 31).trim().trim_matches('\'').to_string();
    if base.is_empty() {
        base = "-".into();
    }
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name.to_lowercase()) || name.eq_ignore_ascii_case("history") {
        let suf = format!(" ({n})");
        name = format!("{}{suf}", cut16(&base, 31 - u16_len(&suf)).trim_end_matches('\''));
        n += 1;
    }
    taken.insert(name.to_lowercase());
    name
}

/// Relleno claro de una fila según su tipo (colores del editor, aclarados).
fn kind_fill(kind: &str) -> Option<u32> {
    match kind {
        "uid" => Some(0xD9ECF6),
        "trailer" => Some(0xFCE4D4),
        "key" => Some(0xFDEBDD),
        "config" => Some(0xFBF1CF),
        "modified" => Some(0xDBF2E5),
        "unknown" => Some(0xE6E8EB),
        _ => None,
    }
}

pub fn to_xlsx(items: &[Item]) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
    let e = |e: rust_xlsxwriter::XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold().set_background_color(0xE7EAEE);
    let date_f = Format::new().set_num_format("yyyy-mm-dd hh:mm");
    let mut taken = std::collections::HashSet::new();
    let list = sheet_name(&list_sheet(), &mut taken);
    let ws = wb.add_worksheet();
    ws.set_name(&list).map_err(e)?;
    let head = list_head();
    for (c, h) in head.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, h, &bold).map_err(e)?;
    }
    for (c, w) in [36.0, 22.0, 14.0, 17.0, 16.0, 24.0, 9.0, 10.0, 14.0, 16.0, 18.0].into_iter().enumerate() {
        ws.set_column_width(c as u16, w).map_err(e)?;
    }
    for (r, i) in items.iter().enumerate() {
        let r = r as u32 + 1;
        for (c, v) in list_row(i).iter().enumerate() {
            if c == 3 {
                if i.created > 0 {
                    let t = ExcelDateTime::from_timestamp(i.created as i64 + crate::platform::utc_offset()).map_err(e)?;
                    ws.write_datetime_with_format(r, 3, &t, &date_f).map_err(e)?;
                }
            } else {
                ws.write_string(r, c as u16, v).map_err(e)?;
            }
        }
    }
    ws.autofilter(0, 0, items.len() as u32, head.len() as u16 - 1).map_err(e)?;
    ws.set_freeze_panes(1, 0).map_err(e)?;
    let bhead: Vec<String> = block_head().into_iter().skip(1).collect();
    for i in items {
        let ws = wb.add_worksheet();
        ws.set_name(sheet_name(&i.name, &mut taken)).map_err(e)?;
        for (c, h) in bhead.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, h, &bold).map_err(e)?;
        }
        for (c, w) in [8.0, 8.0, 50.0, 20.0, 11.0].into_iter().enumerate() {
            ws.set_column_width(c as u16, w).map_err(e)?;
        }
        for (r, b) in i.blocks.iter().enumerate() {
            let r = r as u32 + 1;
            let f = match kind_fill(b.kind) {
                Some(c) => Format::new().set_background_color(c).set_font_name("Consolas"),
                None => Format::new().set_font_name("Consolas"),
            };
            let sector = b.sector.map(|s| s.to_string()).unwrap_or_default();
            for (c, v) in [b.block.as_str(), &sector, &b.hex, &b.ascii, b.kind].into_iter().enumerate() {
                ws.write_string_with_format(r, c as u16, v, &f).map_err(e)?;
            }
        }
        ws.set_freeze_panes(1, 0).map_err(e)?;
    }
    wb.save_to_buffer().map_err(e)
}

// --------------------------------------------------------------- SQLite

/// Base SQLite con el listado, las etiquetas, los bloques y la actividad. Se escribe en un
/// temporal junto al destino y se renombra al terminar.
pub fn write_sqlite(items: &[Item], log: &[crate::activity::Event], path: &std::path::Path) -> Result<(), String> {
    let tmp = path.with_extension("sqlite.part");
    let _ = std::fs::remove_file(&tmp);
    let res = (|| -> rusqlite::Result<()> {
        let mut c = rusqlite::Connection::open(&tmp)?;
        c.execute_batch(
            "CREATE TABLE dumps(id INTEGER PRIMARY KEY, name TEXT, card TEXT, uid TEXT, date TEXT, created INTEGER, folder TEXT, file TEXT, favorite INTEGER, keys_known TEXT, source TEXT, status TEXT, place TEXT);
             CREATE TABLE tags(dump_id INTEGER REFERENCES dumps(id), tag TEXT);
             CREATE TABLE blocks(dump_id INTEGER REFERENCES dumps(id), block TEXT, sector INTEGER, hex TEXT, ascii TEXT, kind TEXT);
             CREATE TABLE activity(id INTEGER PRIMARY KEY, ts INTEGER, date TEXT, kind TEXT, action TEXT, name TEXT);",
        )?;
        let tx = c.transaction()?;
        {
            let mut d = tx.prepare("INSERT INTO dumps(id, name, card, uid, date, created, folder, file, favorite, keys_known, source, status, place) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)")?;
            let mut t = tx.prepare("INSERT INTO tags(dump_id, tag) VALUES (?1, ?2)")?;
            let mut b = tx.prepare("INSERT INTO blocks(dump_id, block, sector, hex, ascii, kind) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for (n, i) in items.iter().enumerate() {
                let id = n as i64 + 1;
                d.execute(rusqlite::params![id, i.name, i.card, i.uid, i.date, i.created as i64, i.folder, i.file, i.favorite, i.keys_known, i.source, i.status, i.place])?;
                for tag in &i.tags {
                    t.execute(rusqlite::params![id, tag])?;
                }
                for x in &i.blocks {
                    b.execute(rusqlite::params![id, x.block, x.sector.map(|s| s as i64), x.hex, x.ascii, x.kind])?;
                }
            }
            let mut a = tx.prepare("INSERT INTO activity(ts, date, kind, action, name) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for ev in log {
                a.execute(rusqlite::params![ev.ts as i64, crate::report::date(ev.ts), ev.kind.key(), crate::tr!(ev.kind.key()), ev.name])?;
            }
        }
        tx.commit()?;
        c.close().map_err(|(_, e)| e)
    })()
    .map_err(|e| e.to_string())
    .and_then(|_| std::fs::rename(&tmp, path).map_err(|e| e.to_string()));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub const HOSTILE: &str = "=cmd|' /C calc'!A0 </x> \"q\" a: b\nline2";

    pub fn entry(label: &str) -> Entry {
        Entry {
            path: PathBuf::from("/d/fold/hf-mf-3AF73501-dump.bin"),
            kind: crate::library::Kind::MifareClassic,
            uid: Some("3AF73501".into()),
            card: "MIFARE Classic 1K".into(),
            created: 1_700_000_000,
            label: label.into(),
            notes: String::new(),
            fav: true,
            tags: vec!["oficina".into(), "@x; y".into()],
            source: crate::library::Source::Proxmark,
            size: 1024,
            hash: None,
            edited: 0,
            status: Default::default(),
            location: None,
        }
    }

    pub fn items(keys: bool) -> Vec<Item> {
        let e = entry(HOSTILE);
        let r = crate::report::from_mfc(&crate::mock::mock_dump(), None, Some(&e), keys);
        vec![item(&e, &r, true)]
    }

    /// Hex de la clave A del sector 0 del volcado de ejemplo.
    pub fn key_hex() -> String {
        let d = crate::mock::mock_dump();
        d.blocks[3][..6].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn csv_quoting_and_injection() {
        assert_eq!(csv_field("a;b", ';'), "\"a;b\"");
        assert_eq!(csv_field("a,b", ';'), "a,b");
        assert_eq!(csv_field("a,b", ','), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\"", ','), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("l1\nl2", ','), "\"l1\nl2\"");
        for p in ["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"] {
            assert!(csv_field(p, ',').trim_start_matches('"').starts_with('\''), "{p}");
        }
        assert_eq!(csv_field("ok", ','), "ok");
        for p in [" =1+1", "\u{A0}@x", "\n=1", "  \t-1"] {
            assert!(csv_field(p, ',').trim_start_matches('"').starts_with('\''), "{p:?}");
        }
        assert_eq!(csv_field("a =b", ','), "a =b");
        assert_eq!(csv_sep(Lang::Es), ';');
        assert_eq!(csv_sep(Lang::En), ',');
    }

    #[test]
    fn sec_yaml_str_escapes_c1_and_noncharacters() {
        for c in ['\u{80}', '\u{8D}', '\u{9F}', '\u{FFFE}', '\u{FFFF}'] {
            let y = yaml_str(&format!("a{c}b"));
            assert!(!y.contains(c), "{:X}", c as u32);
            assert!(y.contains(&format!("\\u{:04X}", c as u32)));
        }
        assert_eq!(yaml_str("ñ"), "\"ñ\"");
    }

    #[test]
    fn listings_carry_only_the_place_label() {
        let mut e = entry("Portal");
        e.location = crate::library::Location::new("Oficina", "Carrer Major 1, Terrassa", Some((41.5633, 2.0089)));
        let r = crate::report::from_mfc(&crate::mock::mock_dump(), None, Some(&e), false);
        let it = vec![item(&e, &r, false)];
        assert_eq!(it[0].place, "Oficina");
        for out in [csv_list(&it, ','), to_json(&it, false), to_xml(&it, false), to_yaml(&it, false)] {
            let s = String::from_utf8(out).unwrap();
            assert!(s.contains("Oficina") && !s.contains("Major") && !s.contains("41.56") && !s.contains("2.0089"), "{s}");
        }
    }

    #[test]
    fn csv_list_and_blocks() {
        let it = items(false);
        let l = String::from_utf8(csv_list(&it, ';')).unwrap();
        assert!(l.starts_with('\u{FEFF}'));
        assert_eq!(l.matches("\r\n").count(), 2, "cabecera + fila (el salto de la etiqueta va entre comillas)");
        assert!(l.contains("\"'=cmd|' /C calc'!A0 </x> \"\"q\"\" a: b\nline2\""));
        assert!(l.contains("3AF73501") && l.contains("oficina, @x; y"));
        let b = String::from_utf8(csv_blocks(&it, ',')).unwrap();
        assert_eq!(b.lines().filter(|x| x.contains("trailer")).count(), 16);
        assert!(!b.contains(&key_hex()), "claves ocultas");
        assert!(b.contains("••"));
        let b = String::from_utf8(csv_blocks(&items(true), ',')).unwrap();
        assert!(b.contains(&key_hex()), "claves visibles");
    }

    #[test]
    fn json_structure_and_masking() {
        let v: serde_json::Value = serde_json::from_slice(&to_json(&items(false), false)).unwrap();
        assert_eq!(v["keys_shown"], false);
        let d = &v["dumps"][0];
        assert_eq!(d["name"], HOSTILE);
        assert_eq!(d["tags"][1], "@x; y");
        assert_eq!(d["blocks"].as_array().unwrap().len(), 64);
        assert_eq!(d["blocks"][3]["kind"], "trailer");
        assert_eq!(d["blocks"][7]["sector"], 1);
        assert!(!String::from_utf8(to_json(&items(false), false)).unwrap().contains(&key_hex()));
        assert!(String::from_utf8(to_json(&items(true), true)).unwrap().contains(&key_hex()));
    }

    #[test]
    fn xml_escaping_and_masking() {
        let x = String::from_utf8(to_xml(&items(false), false)).unwrap();
        assert!(!x.contains("</x>") && x.contains("&lt;/x&gt;") && x.contains("&quot;q&quot;"));
        assert_eq!(x.matches("<dump>").count(), 1);
        assert_eq!(x.matches("<block ").count(), 64);
        assert_eq!(x.matches("<tag>").count(), 2);
        assert_eq!(xml_esc("a\u{1}b&"), "a\u{FFFD}b&amp;");
        assert!(!x.contains(&key_hex()));
        assert!(String::from_utf8(to_xml(&items(true), true)).unwrap().contains(&key_hex()));
    }

    #[test]
    fn yaml_quoting_and_masking() {
        let y = String::from_utf8(to_yaml(&items(false), false)).unwrap();
        assert!(y.contains("  - name: \"=cmd|' /C calc'!A0 </x> \\\"q\\\" a: b\\nline2\"\n"));
        assert!(y.contains("      - \"@x; y\"\n"));
        // Cada línea es «clave: valor» o elemento de lista; ningún valor sin comillas lleva «: ».
        for l in y.lines() {
            let t = l.trim_start().trim_start_matches("- ");
            if let Some((_, v)) = t.split_once(": ") {
                assert!(v.starts_with('"') || v.parse::<f64>().is_ok() || v == "true" || v == "false" || v == "[]", "{l}");
            }
        }
        assert_eq!(y.matches("      - block: ").count(), 64);
        assert_eq!(yaml_str("a\u{2028}\\"), "\"a\\u2028\\\\\"");
        assert!(!y.contains(&key_hex()));
        assert!(String::from_utf8(to_yaml(&items(true), true)).unwrap().contains(&key_hex()));
        assert!(String::from_utf8(to_yaml(&[], false)).unwrap().contains("dumps: []"));
    }

    #[test]
    fn sheet_names() {
        let mut t = std::collections::HashSet::new();
        assert_eq!(sheet_name(&list_sheet(), &mut t), list_sheet());
        assert_eq!(sheet_name(&list_sheet().to_uppercase(), &mut t), format!("{} (2)", list_sheet().to_uppercase()));
        assert_eq!(sheet_name("a[b]:c*d?e/f\\g", &mut t), "a b c d e f g");
        assert_eq!(sheet_name("'x'", &mut t), "x");
        assert_eq!(sheet_name("", &mut t), "-");
        assert_eq!(sheet_name("[]", &mut t), "- (2)");
        let long = "ñ".repeat(40);
        let a = sheet_name(&long, &mut t);
        assert_eq!(a.chars().count(), 31);
        let b = sheet_name(&long, &mut t);
        assert!(b.ends_with(" (2)") && u16_len(&b) <= 31 && b != a);
        assert_eq!(u16_len(&sheet_name(&"😀".repeat(20), &mut t)), 30);
        assert_eq!(sheet_name("History", &mut t), "History (2)");
    }

    #[test]
    fn xlsx_is_zip_with_sheets() {
        let mut it = items(false);
        it.push(it[0].clone());
        let x = to_xlsx(&it).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(x)).unwrap();
        let mut wb = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/workbook.xml").unwrap(), &mut wb).unwrap();
        assert!(wb.contains(&format!("name=\"{}\"", list_sheet())));
        assert_eq!(wb.matches("<sheet ").count(), 3);
        assert!(wb.contains(" (2)\""), "volcados con el mismo nombre: hojas distintas");
        let mut s2 = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut s2).unwrap();
        assert!(s2.contains("<autoFilter") && !s2.contains("<f>"), "filtro y sin fórmulas");
        let mut sh = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/sharedStrings.xml").unwrap(), &mut sh).unwrap();
        assert!(sh.contains("=cmd|") && !sh.contains(&key_hex()));
    }

    #[test]
    fn sqlite_rows_injection_and_masking() {
        let dir = std::env::temp_dir().join(format!("pm3-dx-sql-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("v.sqlite");
        let it = items(false);
        let mut log = Vec::new();
        crate::activity::push(&mut log, 1_700_000_000, crate::activity::Kind::Added, "'); DROP TABLE activity;--");
        crate::activity::push(&mut log, 1_700_000_100, crate::activity::Kind::Exported, "b");
        write_sqlite(&it, &log, &p).unwrap();
        assert!(!dir.join("v.sqlite.part").exists());
        let c = rusqlite::Connection::open(&p).unwrap();
        let n = |t: &str| c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((n("dumps"), n("tags"), n("blocks"), n("activity")), (1, 2, 64, log.len() as i64));
        assert!(log.len() >= 2);
        let an: String = c.query_row("SELECT name FROM activity ORDER BY ts LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(an, "'); DROP TABLE activity;--");
        let name: String = c.query_row("SELECT name FROM dumps", [], |r| r.get(0)).unwrap();
        assert_eq!(name, HOSTILE);
        let hex: Vec<String> = c.prepare("SELECT hex FROM blocks").unwrap().query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert!(!hex.iter().any(|h| h.contains(&key_hex())));
        drop(c);
        let mut evil = items(false);
        evil[0].name = "'); DROP TABLE dumps;--".into();
        let p2 = dir.join("e.sqlite");
        write_sqlite(&evil, &[], &p2).unwrap();
        let c = rusqlite::Connection::open(&p2).unwrap();
        let name: String = c.query_row("SELECT name FROM dumps", [], |r| r.get(0)).unwrap();
        assert_eq!(name, "'); DROP TABLE dumps;--");
        drop(c);
        let p3 = dir.join("k.sqlite");
        write_sqlite(&items(true), &[], &p3).unwrap();
        let c = rusqlite::Connection::open(&p3).unwrap();
        let k: i64 = c.query_row("SELECT COUNT(*) FROM blocks WHERE hex LIKE ?1", [format!("%{}%", key_hex())], |r| r.get(0)).unwrap();
        assert!(k > 0, "claves visibles si se piden");
        drop(c);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
