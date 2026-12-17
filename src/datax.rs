//! Exportaciones de datos (CSV, JSON, XML, YAML) de uno o varios volcados.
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
}

impl DFormat {
    pub const ALL: [DFormat; 5] = [DFormat::CsvList, DFormat::CsvBlocks, DFormat::Json, DFormat::Xml, DFormat::Yaml];
    pub fn ext(self) -> &'static str {
        match self {
            DFormat::CsvList | DFormat::CsvBlocks => "csv",
            DFormat::Json => "json",
            DFormat::Xml => "xml",
            DFormat::Yaml => "yaml",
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
        }
    }
    /// ¿Puede llevar la tabla de bloques como opción?
    pub fn optional_blocks(self) -> bool {
        matches!(self, DFormat::Json | DFormat::Xml | DFormat::Yaml)
    }
    /// ¿Necesita los bloques (y por tanto leer cada volcado)?
    pub fn needs_blocks(self, opt: bool) -> bool {
        self == DFormat::CsvBlocks || (self.optional_blocks() && opt)
    }
}

/// Bytes del fichero de datos.
pub fn render(items: &[Item], f: DFormat, keys_shown: bool, lang: Lang) -> Vec<u8> {
    match f {
        DFormat::CsvList => csv_list(items, csv_sep(lang)),
        DFormat::CsvBlocks => csv_blocks(items, csv_sep(lang)),
        DFormat::Json => to_json(items, keys_shown),
        DFormat::Xml => to_xml(items, keys_shown),
        DFormat::Yaml => to_yaml(items, keys_shown),
    }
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

/// Neutraliza fórmulas (=, +, -, @, tabulador, CR) con un apóstrofo delante.
pub fn defuse(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() }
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
    ["lib-col-name", "lib-col-type", "col-uid", "col-date", "lib-col-folder", "lib-col-tags", "lib-col-fav", "lib-col-keys", "lib-col-source"].iter().map(|k| crate::tr!(k)).collect()
}

fn list_row(i: &Item) -> Vec<String> {
    vec![i.name.clone(), i.card.clone(), i.uid.clone(), i.date.clone(), i.folder.clone(), i.tags.join(", "), crate::tr!(if i.favorite { "yes" } else { "no" }), i.keys_known.clone(), i.source.clone()]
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
        for (k, v) in [("name", &i.name), ("card", &i.card), ("uid", &i.uid), ("date", &i.date), ("folder", &i.folder), ("file", &i.file), ("keys_known", &i.keys_known), ("source", &i.source)] {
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
            c if (c as u32) < 0x20 || c == '\u{7F}' || c == '\u{85}' || c == '\u{2028}' || c == '\u{2029}' || c == '\u{FEFF}' => o += &format!("\\u{:04X}", c as u32),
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
        for (k, v) in [("card", &i.card), ("uid", &i.uid), ("date", &i.date), ("folder", &i.folder), ("file", &i.file), ("keys_known", &i.keys_known), ("source", &i.source)] {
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
        assert_eq!(csv_sep(Lang::Es), ';');
        assert_eq!(csv_sep(Lang::En), ',');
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
}
