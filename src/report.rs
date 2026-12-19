//! Informes legibles de volcados (TXT, Markdown, HTML, PDF) e impresión.
//! Un único modelo [`Report`] se construye a partir del volcado y de su
//! entrada de la biblioteca; cada formato es un renderizador fino encima.
//! Las claves van ocultas salvo que se pida lo contrario: permiten clonar.
//! Etiquetas, notas y nombres vienen del usuario o de ficheros: se escapan
//! en todos los formatos que interpretan marcas.

use crate::library::Entry;
use crate::mifare::{self, Dump};
use crate::tr;
use std::path::{Path, PathBuf};

/// Máscara de una clave de 6 bytes.
pub const MASK: &str = "••••••••••••";

/// Papel de un byte en la tabla de bloques (colores como en el editor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Data,
    Uid,
    KeyA,
    Access,
    KeyB,
    Modified,
}

/// Un byte de la tabla: conocido, desconocido u oculto (clave).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Byte(u8, Kind),
    Unknown,
    Masked(Kind),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub addr: String,
    pub cells: Vec<Cell>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectorLine {
    pub sector: usize,
    pub key_a: String,
    pub key_b: String,
    pub access: String,
    pub data: bool,
    pub values: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Nombre visible (etiqueta o fichero).
    pub name: String,
    pub card: String,
    /// (etiqueta traducida, valor).
    pub header: Vec<(String, String)>,
    /// Frases en lenguaje llano.
    pub summary: Vec<String>,
    pub sectors: Vec<SectorLine>,
    /// IDs decodificados de LF, NDEF y datos parecidos.
    pub decoded: Vec<(String, String)>,
    /// (bloque, valor, dirección).
    pub values: Vec<(usize, i32, u8)>,
    pub rows: Vec<Row>,
    /// Título de la tabla de bloques (bloques o páginas).
    pub rows_title: String,
    pub keys_shown: bool,
}

fn key_text(d: &Dump, t: usize, r: std::ops::Range<usize>, keys: bool) -> String {
    if r.clone().any(|i| d.unknown[t][i]) {
        tr!("pv-key-unknown")
    } else if !keys {
        let default = d.blocks[t][r].iter().all(|b| *b == 0xFF);
        if default { format!("{MASK} ({})", tr!("pv-key-default")) } else { MASK.to_string() }
    } else {
        mifare::hex(&d.blocks[t][r])
    }
}

/// Informe de un MIFARE Classic. `orig` marca los bytes cambiados (editor).
pub fn from_mfc(d: &Dump, orig: Option<&Dump>, e: Option<&Entry>, keys: bool) -> Report {
    let card = format!("MIFARE Classic {}", d.size.label()); // i18n-ok: producto
    let mut r = Report { card: card.clone(), keys_shown: keys, rows_title: tr!("rp-blocks"), ..Default::default() };
    let (atqa, sak) = crate::export::atqa_sak(d);
    let mut header = vec![(tr!("col-uid"), d.uid()), ("ATQA / SAK".to_string(), format!("{:02X}{:02X} / {sak:02X}", atqa[0], atqa[1]))];
    let (mut known, mut default, mut with_data, mut unknown_bytes) = (0, 0, 0, 0);
    for s in 0..d.sectors() {
        let t = mifare::trailer_of(s);
        for rg in [0..6, 10..16] {
            if rg.clone().all(|i| !d.unknown[t][i]) {
                known += 1;
                default += d.blocks[t][rg].iter().all(|b| *b == 0xFF) as usize;
            }
        }
        let access = match d.access(s) {
            Ok(a) => mifare::trailer_summary(a.groups[3]).to_string(),
            Err(_) => tr!("access-invalid"),
        };
        let first = mifare::first_block(s);
        let (mut data, mut nv) = (false, 0);
        for b in first..first + mifare::blocks_in_sector(s) {
            let trailer = mifare::is_trailer(b);
            let mut cells = Vec::with_capacity(16);
            for i in 0..16 {
                let changed = orig.is_some_and(|o| o.blocks.get(b).is_some_and(|ob| ob[i] != d.blocks[b][i]));
                let kind = if changed {
                    Kind::Modified
                } else if b == 0 && i < 4 {
                    Kind::Uid
                } else if trailer && i < 6 {
                    Kind::KeyA
                } else if trailer && i < 10 {
                    Kind::Access
                } else if trailer {
                    Kind::KeyB
                } else {
                    Kind::Data
                };
                let key_byte = trailer && !(6..10).contains(&i);
                cells.push(if d.unknown[b][i] {
                    unknown_bytes += 1;
                    Cell::Unknown
                } else if key_byte && !keys {
                    Cell::Masked(if i < 6 { Kind::KeyA } else { Kind::KeyB })
                } else {
                    Cell::Byte(d.blocks[b][i], kind)
                });
            }
            let note = if b == 0 {
                tr!("role-manufacturer")
            } else if trailer {
                tr!("role-trailer")
            } else if let Some((v, a)) = crate::export::value_block(&d.blocks[b]) {
                nv += 1;
                r.values.push((b, v, a));
                tr!("role-value", value = v, addr = a as u32)
            } else {
                if d.blocks[b].iter().any(|x| *x != 0) && !d.unknown[b].iter().all(|x| *x) {
                    data = true;
                }
                match d.access(s) {
                    Ok(a) => mifare::data_summary(a.groups[mifare::access_group(b)]).to_string(),
                    Err(_) => String::new(),
                }
            };
            r.rows.push(Row { addr: format!("{b:03}"), cells, note });
        }
        with_data += data as usize;
        r.sectors.push(SectorLine { sector: s, key_a: key_text(d, t, 0..6, keys), key_b: key_text(d, t, 10..16, keys), access, data, values: nv });
    }
    header.push((tr!("pv-keys"), format!("{known}/{}", d.sectors() * 2)));
    r.summary.push(tr!("rp-sum-mfc", card = card.as_str(), sectors = d.sectors(), blocks = d.blocks.len()));
    r.summary.push(tr!("rp-sum-keys", known = known, total = d.sectors() * 2, default = default));
    r.summary.push(tr!("rp-sum-data", n = with_data));
    if !r.values.is_empty() {
        r.summary.push(tr!("rp-sum-values", n = r.values.len()));
    }
    if let Some((ver, entries, crc, _)) = crate::hf::mfc::mad(d) {
        let ndef = entries.iter().any(|(_, aid)| *aid == 0xE103);
        let mad = format!("v{ver}{}{}", if crc { "" } else { " (CRC!)" }, if ndef { ", NDEF" } else { "" });
        r.summary.push(tr!("rp-sum-mad", mad = mad.as_str()));
    }
    if unknown_bytes > 0 {
        r.summary.push(tr!("rp-sum-unknown", n = unknown_bytes));
    }
    if !keys {
        r.summary.push(tr!("rp-sum-masked"));
    }
    r.header = header;
    finish(r, e)
}

/// Informe de un NTAG / Ultralight: mapa de páginas con sus papeles.
pub fn from_mfu(d: &crate::hf::mfu::Dump, e: Option<&Entry>, keys: bool) -> Report {
    use crate::hf::Role;
    let model = d.model();
    let card = model.label().to_string();
    let mut r = Report { card: card.clone(), keys_shown: keys, rows_title: tr!("rp-pages"), ..Default::default() };
    r.header.push((tr!("col-uid"), d.uid()));
    r.header.push((tr!("pv-pages"), d.pages.len().to_string()));
    let roles = crate::hf::mfu::roles(model, d.pages.len());
    for (i, pg) in d.pages.iter().enumerate() {
        let role = roles.get(i).copied().unwrap_or_default();
        let (kind, secret) = match role {
            Role::Uid => (Kind::Uid, false),
            Role::Lock | Role::Cc | Role::Otp | Role::Config | Role::Counter => (Kind::Access, false),
            Role::Password | Role::Key => (Kind::KeyA, true),
            _ => (Kind::Data, false),
        };
        let cells = match pg {
            None => vec![Cell::Unknown; 4],
            Some(b) if secret && !keys => vec![Cell::Masked(kind); 4],
            Some(b) => b.iter().map(|x| Cell::Byte(*x, kind)).collect(),
        };
        let note = match role {
            Role::Uid => tr!("lg-uid"),
            Role::Config => tr!("role-config"),
            Role::Password | Role::Key => tr!("role-password"),
            Role::Lock => tr!("rp-role-lock"),
            Role::Cc => tr!("rp-role-cc"),
            _ => String::new(),
        };
        r.rows.push(Row { addr: format!("{i:03}"), cells, note });
    }
    r.summary.push(tr!("rp-sum-mfu", card = card.as_str(), pages = d.pages.len(), user = model.user_bytes()));
    let area: Vec<u8> = d.pages.iter().skip(4).flat_map(|x| x.unwrap_or([0; 4])).collect();
    if let Some(msg) = crate::hf::mfu::ndef_from_tlv(&area)
        && let Ok(recs) = crate::ndef::parse_message(&msg)
    {
        for rec in recs.iter().take(16) {
            let line = crate::preview::record_line(rec);
            r.summary.push(tr!("rp-sum-ndef", text = line.as_str()));
            r.decoded.push(("NDEF".into(), line)); // i18n-ok: término técnico
        }
    }
    if model.has_pwd() && !keys {
        r.summary.push(tr!("rp-sum-masked"));
    }
    finish(r, e)
}

/// Informe de cualquier fichero: MIFARE Classic, Ultralight/NTAG, LF (Flipper
/// `.rfid`) o, para lo demás, el resumen de la vista previa y los bytes en bruto.
pub fn from_bytes(data: &[u8], name: &str, e: Option<&Entry>, keys: bool) -> Report {
    let lname = name.to_lowercase();
    if let Ok(crate::export::Imported::Mfc(d, _)) = crate::export::import_bytes(data, &lname) {
        return from_mfc(&d, None, e, keys);
    }
    if lname.ends_with(".json")
        && let Ok(text) = std::str::from_utf8(data)
        && let Ok(d) = crate::hf::mfu::Dump::from_json(text)
    {
        return from_mfu(&d, e, keys);
    }
    // Ultralight/NTAG de Flipper (.nfc) o binario de `hf mfu dump`: con un modelo
    // reconocido, el informe de páginas oculta PWD/PACK y claves.
    let mfu = match std::str::from_utf8(data) {
        Ok(t) if t.trim_start().starts_with("Filetype: Flipper NFC device") => crate::hf::mfu::Dump::from_flipper(t).ok(),
        _ if lname.ends_with(".bin") && lname.contains("mfu") => crate::hf::mfu::Dump::from_bin(data).ok(),
        _ => None,
    };
    if let Some(d) = mfu
        && d.model() != crate::hf::mfu::Model::Unknown
        && d.model().layout().pages == d.pages.len()
    {
        return from_mfu(&d, e, keys);
    }
    let pv = crate::preview::of_bytes(data, &lname);
    let card = if pv.title.is_empty() { e.map(|e| e.card.clone()).unwrap_or_default() } else { pv.title.clone() };
    let mut r = Report { card: card.clone(), keys_shown: keys, rows_title: tr!("rp-bytes"), ..Default::default() };
    let lf = lname.ends_with(".rfid") || data.starts_with(b"Filetype: Flipper RFID key");
    for (k, v) in &pv.facts {
        if *k == "col-uid" {
            r.header.push((tr!(k), v.clone()));
        } else {
            r.decoded.push((tr!(k), v.clone()));
        }
    }
    if lf {
        r.summary.push(tr!("rp-sum-lf", card = card.as_str()));
        for (k, v) in &r.decoded {
            r.summary.push(format!("{k}: {v}"));
        }
    } else {
        r.summary.push(tr!("rp-sum-raw", card = card.as_str(), bytes = data.len()));
        // Bytes en bruto (sin tope de la vista previa, pero acotados). Sin saber
        // dónde van las claves (.dic, .picopass, iCLASS…), con claves ocultas se
        // ocultan todos: ni el hex ni el ASCII pueden filtrarlas.
        for (i, c) in data.chunks(16).take(4096).enumerate() {
            let cell = |b: &u8| if keys { Cell::Byte(*b, Kind::Data) } else { Cell::Masked(Kind::Data) };
            r.rows.push(Row { addr: format!("{:04X}", i * 16), cells: c.iter().map(cell).collect(), note: String::new() });
        }
        if !keys {
            r.summary.push(tr!("rp-sum-masked"));
        }
    }
    finish(r, e)
}

/// Completa nombre y cabecera con los datos de la biblioteca.
fn finish(mut r: Report, e: Option<&Entry>) -> Report {
    let mut h = vec![(tr!("rp-card"), r.card.clone())];
    h.append(&mut r.header);
    if let Some(e) = e {
        r.name = crate::library::display_name(e);
        let file = e.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        h.push((tr!("rp-file"), file));
        if let Some(folder) = e.path.parent().and_then(|p| p.file_name()) {
            h.push((tr!("lib-col-folder"), folder.to_string_lossy().to_string()));
        }
        if e.created > 0 {
            h.push((tr!("col-date"), date(e.created)));
        }
        h.push((tr!("lib-col-size"), format!("{} B", e.size)));
        h.push((tr!("lib-col-source"), tr!(source_key(e.source))));
        if !e.tags.is_empty() {
            h.push((tr!("lib-tags"), e.tags.join(", ")));
        }
        if e.fav {
            h.push((tr!("rp-fav"), tr!("yes")));
        }
        if !e.notes.is_empty() {
            h.push((tr!("rp-notes"), e.notes.clone()));
        }
    }
    if r.name.is_empty() {
        r.name = r.card.clone();
    }
    r.header = h;
    r
}

pub fn source_key(s: crate::library::Source) -> &'static str {
    match s {
        crate::library::Source::Proxmark => "lib-src-pm3",
        crate::library::Source::Flipper => "lib-src-flipper",
        crate::library::Source::Import => "lib-src-import",
    }
}

/// Fecha local `AAAA-MM-DD hh:mm`.
pub fn date(secs: u64) -> String {
    let t = secs as i64 + crate::platform::utc_offset();
    let (y, m, d) = crate::library::civil(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", s / 3600, s % 3600 / 60)
}

// ---------------------------------------------------------------- texto

pub fn cell_hex(c: &Cell) -> String {
    match c {
        Cell::Byte(b, _) => format!("{b:02X}"),
        Cell::Unknown => "??".into(),
        Cell::Masked(_) => "••".into(),
    }
}

/// ASCII imprimible (sin acento grave, para no romper el Markdown).
pub fn cell_ascii(c: &Cell) -> char {
    match c {
        Cell::Byte(b, _) if (0x20..0x7F).contains(b) && *b != b'`' => *b as char,
        _ => '.',
    }
}

fn hex_line(r: &Row, width: usize) -> String {
    let mut hex: Vec<String> = r.cells.iter().map(cell_hex).collect();
    hex.resize(width, "  ".into());
    let ascii: String = r.cells.iter().map(cell_ascii).collect();
    format!("{}  {}  |{ascii:<width$}|", r.addr, hex.join(" "))
}

fn width(r: &Report) -> usize {
    r.rows.iter().map(|x| x.cells.len()).max().unwrap_or(16)
}

fn pad(s: &str, n: usize) -> String {
    let c = s.chars().count();
    if c >= n { s.to_string() } else { format!("{s}{}", " ".repeat(n - c)) }
}

/// Texto plano alineado (UTF-8).
pub fn to_txt(r: &Report) -> String {
    let title = format!("{} — {}", tr!("rp-title"), r.name);
    let mut s = format!("{title}\n{}\n\n", "=".repeat(title.chars().count()));
    let kw = r.header.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0);
    for (k, v) in &r.header {
        s += &format!("{} : {}\n", pad(k, kw), v.replace('\n', " "));
    }
    s += &format!("\n{}\n", tr!("rp-summary"));
    for l in &r.summary {
        s += &format!("  - {l}\n");
    }
    if !r.decoded.is_empty() {
        s += &format!("\n{}\n", tr!("rp-decoded"));
        for (k, v) in &r.decoded {
            s += &format!("  {k}: {v}\n");
        }
    }
    if !r.sectors.is_empty() {
        s += &format!("\n{}\n", tr!("rp-sector-map"));
        let cols = sector_cols();
        s += &format!("  {:>3}  {}  {}  {}  {}\n", "#", pad(&cols[1], 28), pad(&cols[2], 28), pad(&cols[4], 6), cols[3]);
        for x in &r.sectors {
            s += &format!("  {:>3}  {}  {}  {}  {}\n", x.sector, pad(&x.key_a, 28), pad(&x.key_b, 28), pad(&sector_data(x), 6), x.access);
        }
    }
    if !r.values.is_empty() {
        s += &format!("\n{}\n", tr!("rp-values"));
        for (b, v, a) in &r.values {
            s += &format!("  {b:03}  {v:>11}  ({a})\n");
        }
    }
    s += &format!("\n{}\n", r.rows_title);
    let w = width(r);
    for row in &r.rows {
        s += &format!("  {}  {}\n", hex_line(row, w), row.note);
    }
    s += &format!("\n{}\n", tr!("rp-footer"));
    s
}

fn sector_cols() -> [String; 5] {
    [tr!("sector"), tr!("lg-keya"), tr!("lg-keyb"), tr!("lg-access"), tr!("rp-col-data")]
}

fn sector_data(x: &SectorLine) -> String {
    match (x.data, x.values) {
        (_, n) if n > 0 => format!("{n} $"),
        (true, _) => tr!("yes"),
        _ => "-".into(),
    }
}

// ------------------------------------------------------------- Markdown

/// Escapa texto para Markdown (tablas incluidas) sin dejar pasar HTML.
pub fn md_esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '|' | '#' | '~' | '!' => {
                o.push('\\');
                o.push(c);
            }
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '&' => o += "&amp;",
            '\n' | '\r' => o.push(' '),
            _ => o.push(c),
        }
    }
    o
}

pub fn to_md(r: &Report) -> String {
    let mut s = format!("# {} — {}\n\n", md_esc(&tr!("rp-title")), md_esc(&r.name));
    s += &format!("| {} | |\n|---|---|\n", md_esc(&tr!("rp-card-data")));
    for (k, v) in &r.header {
        s += &format!("| {} | {} |\n", md_esc(k), md_esc(v));
    }
    s += &format!("\n## {}\n\n", md_esc(&tr!("rp-summary")));
    for l in &r.summary {
        s += &format!("- {}\n", md_esc(l));
    }
    if !r.decoded.is_empty() {
        s += &format!("\n## {}\n\n", md_esc(&tr!("rp-decoded")));
        for (k, v) in &r.decoded {
            s += &format!("- **{}**: {}\n", md_esc(k), md_esc(v));
        }
    }
    if !r.sectors.is_empty() {
        let c = sector_cols();
        s += &format!("\n## {}\n\n| {} | {} | {} | {} | {} |\n|---:|---|---|---|---|\n", md_esc(&tr!("rp-sector-map")), md_esc(&c[0]), md_esc(&c[1]), md_esc(&c[2]), md_esc(&c[3]), md_esc(&c[4]));
        for x in &r.sectors {
            s += &format!("| {} | {} | {} | {} | {} |\n", x.sector, md_esc(&x.key_a), md_esc(&x.key_b), md_esc(&x.access), md_esc(&sector_data(x)));
        }
    }
    if !r.values.is_empty() {
        s += &format!("\n## {}\n\n| # | {} |\n|---:|---:|\n", md_esc(&tr!("rp-values")), md_esc(&tr!("rp-col-value")));
        for (b, v, _) in &r.values {
            s += &format!("| {b:03} | {v} |\n");
        }
    }
    s += &format!("\n## {}\n\n```text\n", md_esc(&r.rows_title));
    let w = width(r);
    for row in &r.rows {
        // Las notas son nuestras, pero se limpian por si acaso de acentos graves.
        s += &format!("{}  {}\n", hex_line(row, w), row.note.replace('`', "'"));
    }
    s += &format!("```\n\n_{}_\n", md_esc(&tr!("rp-footer")));
    s
}

// ----------------------------------------------------------------- HTML

/// Escapa texto para HTML (contenido y atributos).
pub fn html_esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\'' => o += "&#39;",
            _ => o.push(c),
        }
    }
    o
}

fn class(k: Kind) -> &'static str {
    match k {
        Kind::Data => "",
        Kind::Uid => "u",
        Kind::KeyA => "ka",
        Kind::Access => "ac",
        Kind::KeyB => "kb",
        Kind::Modified => "m",
    }
}

const CSS: &str = ":root{--bg:#ECEEF1;--sf:#fff;--tx:#1B1F25;--mu:#56606C;--bd:#d3d8df;--u:#1F6E93;--ka:#A2461A;--kb:#6B3FA0;--ac:#7A5A00;--m:#1B7A4E;--x:#8E96A0;--tr:rgba(185,80,26,.09)}@media(prefers-color-scheme:dark){:root{--bg:#111317;--sf:#181b20;--tx:#E7E9EC;--mu:#99A2AE;--bd:#2a2f37;--u:#6FB7D9;--ka:#F0A06E;--kb:#C9A2F0;--ac:#E6C24F;--m:#4CC48C;--x:#5B636E;--tr:rgba(240,136,74,.10)}}body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;margin:0;padding:2rem;background:var(--bg);color:var(--tx)}main{max-width:72rem;margin:auto}section{background:var(--sf);border:1px solid var(--bd);border-radius:10px;padding:1rem 1.25rem;margin:0 0 1rem}h1{font-size:1.4rem;margin:.2rem 0 1rem}h2{font-size:1.05rem;margin:0 0 .6rem}table{border-collapse:collapse}td,th{padding:.2rem .7rem .2rem 0;text-align:left;vertical-align:top;border-bottom:1px solid var(--bd)}th{color:var(--mu);font-weight:500}code,pre,.hex{font-family:'JetBrains Mono',ui-monospace,Consolas,monospace;font-size:.85rem}.hex td{border:0;padding:.05rem .9rem .05rem 0;white-space:pre}.hex tr.t{background:var(--tr)}.mu{color:var(--mu)}.u{color:var(--u)}.ka{color:var(--ka)}.kb{color:var(--kb)}.ac{color:var(--ac)}.m{color:var(--m);text-decoration:underline}.x{color:var(--x)}.lg span{margin-right:1rem}footer{color:var(--mu);font-size:.8rem}";

fn html_cell(c: &Cell) -> String {
    match c {
        Cell::Byte(b, k) if *k == Kind::Data => format!("{b:02X}"),
        Cell::Byte(b, k) => format!("<span class=\"{}\">{b:02X}</span>", class(*k)),
        Cell::Unknown => "<span class=\"x\">??</span>".into(),
        Cell::Masked(k) => format!("<span class=\"{}\">••</span>", class(*k)),
    }
}

fn html_body(r: &Report) -> String {
    let mut s = format!("<h1>{} — {}</h1><section><h2>{}</h2><table>", html_esc(&tr!("rp-title")), html_esc(&r.name), html_esc(&tr!("rp-card-data")));
    for (k, v) in &r.header {
        s += &format!("<tr><th>{}</th><td>{}</td></tr>", html_esc(k), html_esc(v));
    }
    s += &format!("</table></section><section><h2>{}</h2><ul>", html_esc(&tr!("rp-summary")));
    for l in &r.summary {
        s += &format!("<li>{}</li>", html_esc(l));
    }
    s += "</ul></section>";
    if !r.decoded.is_empty() {
        s += &format!("<section><h2>{}</h2><table>", html_esc(&tr!("rp-decoded")));
        for (k, v) in &r.decoded {
            s += &format!("<tr><th>{}</th><td><code>{}</code></td></tr>", html_esc(k), html_esc(v));
        }
        s += "</table></section>";
    }
    if !r.sectors.is_empty() {
        let c = sector_cols();
        s += &format!("<section><h2>{}</h2><table><tr>", html_esc(&tr!("rp-sector-map")));
        for h in &c {
            s += &format!("<th>{}</th>", html_esc(h));
        }
        s += "</tr>";
        for x in &r.sectors {
            s += &format!(
                "<tr><td>{}</td><td><code class=\"ka\">{}</code></td><td><code class=\"kb\">{}</code></td><td>{}</td><td>{}</td></tr>",
                x.sector,
                html_esc(&x.key_a),
                html_esc(&x.key_b),
                html_esc(&x.access),
                html_esc(&sector_data(x))
            );
        }
        s += "</table></section>";
    }
    if !r.values.is_empty() {
        s += &format!("<section><h2>{}</h2><table>", html_esc(&tr!("rp-values")));
        for (b, v, a) in &r.values {
            s += &format!("<tr><td><code>{b:03}</code></td><td><code>{v}</code></td><td class=\"mu\">({a})</td></tr>");
        }
        s += "</table></section>";
    }
    s += &format!("<section><h2>{}</h2><p class=\"lg\">", html_esc(&r.rows_title));
    for (k, cl) in [("lg-uid", "u"), ("lg-keya", "ka"), ("lg-access", "ac"), ("lg-keyb", "kb"), ("lg-modified", "m"), ("lg-unknown", "x")] {
        s += &format!("<span class=\"{cl}\">■ {}</span>", html_esc(&tr!(k)));
    }
    s += "</p><table class=\"hex\">";
    for row in &r.rows {
        let trailer = row.cells.iter().any(|c| matches!(c, Cell::Byte(_, Kind::KeyA | Kind::KeyB | Kind::Access) | Cell::Masked(_)));
        let hex: Vec<String> = row.cells.iter().map(html_cell).collect();
        let ascii: String = row.cells.iter().map(cell_ascii).collect();
        s += &format!(
            "<tr{}><td class=\"mu\">{}</td><td>{}</td><td class=\"mu\">{}</td><td class=\"mu\">{}</td></tr>",
            if trailer { " class=\"t\"" } else { "" },
            html_esc(&row.addr),
            hex.join(" "),
            html_esc(&ascii),
            html_esc(&row.note)
        );
    }
    s += &format!("</table></section><footer>{}</footer>", html_esc(&tr!("rp-footer")));
    s
}

/// HTML autónomo: CSS incrustado, sin JS ni recursos externos.
pub fn to_html(reports: &[Report]) -> String {
    let title = reports.first().map(|r| r.name.as_str()).unwrap_or("");
    let mut s = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"light dark\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>{}</title><style>{CSS}</style></head><body><main>",
        html_esc(title)
    );
    for r in reports {
        s += &html_body(r);
    }
    s + "</main></body></html>"
}

// ------------------------------------------------------------------ PDF

const PAGE_W: f32 = 595.0;
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 40.0;
/// Avance de JetBrains Mono (600/1000 em).
const ADV: f32 = 0.6;

/// Texto a WinAnsiEncoding (lo que no cabe sale como `?`).
fn win_ansi(s: &str) -> Vec<u8> {
    s.chars()
        .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}' | '\u{200E}' | '\u{200F}'))
        .map(|c| match c {
            ' '..='~' => c as u8,
            '\u{A0}'..='\u{FF}' => c as u32 as u8,
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '■' => 0x95,
            _ => b'?',
        })
        .collect()
}

/// Colores claros del editor (el papel es blanco).
fn rgb(k: Option<Kind>) -> (f32, f32, f32) {
    let c = |x: u32| (((x >> 16) & 0xFF) as f32 / 255.0, ((x >> 8) & 0xFF) as f32 / 255.0, (x & 0xFF) as f32 / 255.0);
    match k {
        None => c(0x8E96A0),
        Some(Kind::Data) => c(0x1B1F25),
        Some(Kind::Uid) => c(0x1F6E93),
        Some(Kind::KeyA) => c(0xA2461A),
        Some(Kind::Access) => c(0x7A5A00),
        Some(Kind::KeyB) => c(0x6B3FA0),
        Some(Kind::Modified) => c(0x1B7A4E),
    }
}
const MUTED: (f32, f32, f32) = (0.34, 0.38, 0.42);
const TEXT: (f32, f32, f32) = (0.106, 0.122, 0.145);

/// Una página en construcción: tramos de texto (x, y, tamaño, color, negrita, texto) y rectángulos.
type Rgb = (f32, f32, f32);
/// (x, y, tamaño, color, negrita, texto).
type Span = (f32, f32, f32, Rgb, bool, String);

#[derive(Default)]
struct PdfPage {
    text: Vec<Span>,
    /// (x, y, ancho, alto, color).
    rects: Vec<(f32, f32, f32, f32, Rgb)>,
}

struct Layout {
    pages: Vec<PdfPage>,
    y: f32,
}

impl Layout {
    fn new() -> Layout {
        Layout { pages: vec![PdfPage::default()], y: PAGE_H - MARGIN }
    }
    fn new_page(&mut self) {
        self.pages.push(PdfPage::default());
        self.y = PAGE_H - MARGIN;
    }
    fn need(&mut self, h: f32) {
        if self.y - h < MARGIN + 14.0 {
            self.new_page();
        }
    }
    fn put(&mut self, x: f32, size: f32, col: (f32, f32, f32), bold: bool, s: &str) {
        self.pages.last_mut().expect("página").text.push((x, self.y, size, col, bold, s.to_string()));
    }
    /// Línea con ajuste por caracteres (fuente monoespaciada).
    fn line(&mut self, x: f32, size: f32, col: (f32, f32, f32), bold: bool, s: &str) {
        let max = ((PAGE_W - MARGIN - x) / (size * ADV)).floor().max(10.0) as usize;
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;
        loop {
            self.need(size * 1.35);
            let end = (i + max).min(chars.len());
            let part: String = chars[i..end].iter().collect();
            self.put(x, size, col, bold, &part);
            self.y -= size * 1.35;
            i = end;
            if i >= chars.len() {
                break;
            }
        }
    }
    fn heading(&mut self, s: &str) {
        self.need(40.0);
        self.y -= 6.0;
        self.line(MARGIN, 11.5, TEXT, true, s);
        self.y -= 2.0;
    }
}

fn pdf_report(l: &mut Layout, r: &Report) {
    let size = 8.0;
    let cw = size * ADV;
    l.line(MARGIN, 15.0, TEXT, true, &r.name);
    l.line(MARGIN, 9.0, MUTED, false, &tr!("rp-title"));
    l.y -= 6.0;
    let kw = r.header.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0).min(24);
    for (k, v) in &r.header {
        l.need(12.0);
        l.put(MARGIN, size, MUTED, false, &k.chars().take(24).collect::<String>());
        l.line(MARGIN + (kw as f32 + 2.0) * cw, size, TEXT, false, &v.replace('\n', " "));
    }
    l.heading(&tr!("rp-summary"));
    for s in &r.summary {
        l.line(MARGIN, size + 1.0, TEXT, false, &format!("• {s}"));
    }
    if !r.decoded.is_empty() {
        l.heading(&tr!("rp-decoded"));
        for (k, v) in &r.decoded {
            l.line(MARGIN, size + 1.0, TEXT, false, &format!("{k}: {v}"));
        }
    }
    if !r.sectors.is_empty() {
        l.heading(&tr!("rp-sector-map"));
        let c = sector_cols();
        let cols = [MARGIN, MARGIN + 4.0 * cw, MARGIN + 31.0 * cw, MARGIN + 58.0 * cw, MARGIN + 64.0 * cw];
        l.need(12.0);
        for (x, h) in cols.iter().zip(["#".to_string(), c[1].clone(), c[2].clone(), c[4].clone(), c[3].clone()]) {
            l.put(*x, size, MUTED, true, &h);
        }
        l.y -= size * 1.4;
        for x in &r.sectors {
            l.need(12.0);
            l.put(cols[0], size, MUTED, false, &x.sector.to_string());
            l.put(cols[1], size, rgb(Some(Kind::KeyA)), false, &x.key_a);
            l.put(cols[2], size, rgb(Some(Kind::KeyB)), false, &x.key_b);
            l.put(cols[3], size, TEXT, false, &sector_data(x));
            // Los permisos se parten en varias líneas dentro de su columna.
            let room = ((PAGE_W - MARGIN - cols[4]) / cw).max(8.0) as usize;
            let acc: Vec<char> = x.access.chars().collect();
            for (i, part) in acc.chunks(room).enumerate() {
                if i > 0 {
                    l.need(size * 1.2);
                }
                l.put(cols[4], size, if i == 0 { TEXT } else { MUTED }, false, &part.iter().collect::<String>());
                l.y -= size * 1.2;
            }
            l.y -= size * 0.25;
        }
    }
    if !r.values.is_empty() {
        l.heading(&tr!("rp-values"));
        for (b, v, a) in &r.values {
            l.line(MARGIN, size, TEXT, false, &format!("{b:03}  {v:>11}  ({a})"));
        }
    }
    // Tabla de bloques: cada byte con su color; fondo suave en los trailers.
    l.heading(&r.rows_title);
    l.need(12.0);
    let mut x = MARGIN;
    for (k, key) in [(Kind::Uid, "lg-uid"), (Kind::KeyA, "lg-keya"), (Kind::Access, "lg-access"), (Kind::KeyB, "lg-keyb"), (Kind::Modified, "lg-modified")] {
        let t = format!("■ {}", tr!(key));
        l.put(x, size - 1.0, rgb(Some(k)), false, &t);
        x += (t.chars().count() as f32 + 2.0) * (size - 1.0) * ADV;
    }
    l.y -= size * 1.6;
    let w = width(r);
    let addr_w = r.rows.first().map(|r| r.addr.len()).unwrap_or(3) as f32 + 2.0;
    for row in &r.rows {
        l.need(size * 1.4);
        let trailer = row.cells.iter().any(|c| matches!(c, Cell::Byte(_, Kind::KeyA | Kind::KeyB | Kind::Access) | Cell::Masked(_)));
        if trailer {
            let y = l.y;
            l.pages.last_mut().expect("página").rects.push((MARGIN - 2.0, y - 2.5, PAGE_W - 2.0 * MARGIN + 4.0, size * 1.35, (0.985, 0.93, 0.90)));
        }
        l.put(MARGIN, size, MUTED, false, &row.addr);
        let hx = MARGIN + addr_w * cw;
        for (i, c) in row.cells.iter().enumerate() {
            let col = match c {
                Cell::Byte(_, k) | Cell::Masked(k) => rgb(Some(*k)),
                Cell::Unknown => rgb(None),
            };
            l.put(hx + i as f32 * 3.0 * cw, size, col, false, &cell_hex(c));
        }
        let ax = hx + (w as f32 * 3.0 + 1.0) * cw;
        let ascii: String = row.cells.iter().map(cell_ascii).collect();
        l.put(ax, size, MUTED, false, &ascii);
        let nx = ax + (w as f32 + 2.0) * cw;
        let room = ((PAGE_W - MARGIN - nx) / ((size - 1.0) * ADV)).max(0.0) as usize;
        let note: String = row.note.chars().take(room).collect();
        l.put(nx, size - 1.0, MUTED, false, &note);
        l.y -= size * 1.4;
    }
}

/// PDF de uno o varios informes (cada uno empieza en página nueva).
/// Fuente incrustada: JetBrains Mono (TrueType, WinAnsi).
pub fn to_pdf(reports: &[Report]) -> Vec<u8> {
    use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
    let mut l = Layout::new();
    for (i, r) in reports.iter().enumerate() {
        if i > 0 {
            l.new_page();
        }
        pdf_report(&mut l, r);
    }
    let n = l.pages.len();
    let mut pdf = Pdf::new();
    let (cat, tree, font, desc, file, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5), Ref::new(6));
    let first_page = 7;
    let page_ids: Vec<Ref> = (0..n).map(|i| Ref::new(first_page + 2 * i as i32)).collect();
    pdf.catalog(cat).pages(tree);
    pdf.pages(tree).kids(page_ids.iter().copied()).count(n as i32);
    let title = reports.first().map(|r| r.name.clone()).unwrap_or_default();
    pdf.document_info(info).title(TextStr(&title)).producer(TextStr("PM3 Studio"));
    let footer = tr!("rp-footer");
    for (i, p) in l.pages.iter().enumerate() {
        let mut c = Content::new();
        for (x, y, w, h, col) in &p.rects {
            c.set_fill_rgb(col.0, col.1, col.2);
            c.rect(*x, *y, *w, *h);
            c.fill_nonzero();
        }
        let mut foot = p.text.clone();
        foot.push((MARGIN, MARGIN - 16.0, 7.0, MUTED, false, footer.clone()));
        let num = format!("{}/{n}", i + 1);
        foot.push((PAGE_W - MARGIN - num.len() as f32 * 7.0 * ADV, MARGIN - 16.0, 7.0, MUTED, false, num));
        c.set_line_width(0.35);
        for (x, y, size, col, bold, s) in &foot {
            c.set_fill_rgb(col.0, col.1, col.2);
            c.set_stroke_rgb(col.0, col.1, col.2);
            c.begin_text();
            c.set_text_rendering_mode(if *bold { pdf_writer::types::TextRenderingMode::FillStroke } else { pdf_writer::types::TextRenderingMode::Fill });
            c.set_font(Name(b"F1"), *size);
            c.next_line(*x, *y);
            c.show(Str(&win_ansi(s)));
            c.end_text();
        }
        let raw = c.finish();
        let data = deflate(&raw);
        let cid = Ref::new(first_page + 2 * i as i32 + 1);
        pdf.stream(cid, &data).filter(Filter::FlateDecode);
        let mut page = pdf.page(page_ids[i]);
        page.media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H)).parent(tree).contents(cid);
        page.resources().fonts().pair(Name(b"F1"), font);
        page.finish();
    }
    // Fuente TrueType simple con WinAnsi: todas las letras miden 600.
    {
        let mut f = pdf.indirect(font).dict();
        f.pair(Name(b"Type"), Name(b"Font"));
        f.pair(Name(b"Subtype"), Name(b"TrueType"));
        f.pair(Name(b"BaseFont"), Name(b"JetBrainsMono-Regular"));
        f.pair(Name(b"FirstChar"), 32);
        f.pair(Name(b"LastChar"), 255);
        f.insert(Name(b"Widths")).array().items(std::iter::repeat_n(600, 224));
        f.pair(Name(b"Encoding"), Name(b"WinAnsiEncoding"));
        f.pair(Name(b"FontDescriptor"), desc);
        f.finish();
    }
    {
        let mut d = pdf.indirect(desc).dict();
        d.pair(Name(b"Type"), Name(b"FontDescriptor"));
        d.pair(Name(b"FontName"), Name(b"JetBrainsMono-Regular"));
        d.pair(Name(b"Flags"), 33); // FixedPitch + Nonsymbolic
        d.pair(Name(b"FontBBox"), Rect::new(-1000.0, -300.0, 1000.0, 1020.0));
        d.pair(Name(b"ItalicAngle"), 0);
        d.pair(Name(b"Ascent"), 1020);
        d.pair(Name(b"Descent"), -300);
        d.pair(Name(b"CapHeight"), 730);
        d.pair(Name(b"StemV"), 80);
        d.pair(Name(b"FontFile2"), file);
        d.finish();
    }
    let font_data = deflate(crate::theme::JB_REGULAR);
    pdf.stream(file, &font_data).filter(Filter::FlateDecode).pair(Name(b"Length1"), crate::theme::JB_REGULAR.len() as i32);
    pdf.finish()
}

fn deflate(b: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}

// ------------------------------------------------------------ formatos

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RFormat {
    Txt,
    Md,
    Html,
    Pdf,
}

/// Bytes de un fichero con uno o varios informes.
pub fn render(reports: &[Report], f: RFormat) -> Vec<u8> {
    let join = |sep: &str, g: fn(&Report) -> String| reports.iter().map(g).collect::<Vec<_>>().join(sep).into_bytes();
    match f {
        RFormat::Txt => join("\n\n", to_txt),
        RFormat::Md => join("\n\n---\n\n", to_md),
        RFormat::Html => to_html(reports).into_bytes(),
        RFormat::Pdf => to_pdf(reports),
    }
}

// ------------------------------------------------------------ imprimir

/// Cómo se manda un PDF a imprimir, en orden de preferencia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintCmd {
    /// Windows: ShellExecuteW con el verbo indicado ("print" u "open").
    Shell(&'static str, PathBuf),
    /// Programa y argumentos (Linux/macOS).
    Run(String, Vec<String>),
}

pub fn print_plan(path: &Path, windows: bool, has_lp: bool) -> Vec<PrintCmd> {
    let p = path.to_string_lossy().to_string();
    if windows {
        vec![PrintCmd::Shell("print", path.to_path_buf()), PrintCmd::Shell("open", path.to_path_buf())]
    } else if has_lp {
        vec![PrintCmd::Run("lp".into(), vec![p.clone()]), PrintCmd::Run(opener().into(), vec![p])]
    } else {
        vec![PrintCmd::Run(opener().into(), vec![p])]
    }
}

fn opener() -> &'static str {
    if cfg!(target_os = "macos") { "open" } else { "xdg-open" }
}

/// Carpeta de impresión privada del usuario (`data_dir()/print`), no la temporal
/// compartida del sistema.
fn print_dir() -> PathBuf {
    crate::platform::data_dir().join("print")
}

/// Crea la carpeta (0700 en Unix, reaplicado si ya existía), rechaza que sea un
/// enlace simbólico y la vacía de ficheros de más de una hora.
fn prepare_print_dir(d: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(d).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other("print dir is a symlink"));
    }
    std::fs::create_dir_all(d)?;
    #[cfg(unix)]
    std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    if let Ok(rd) = std::fs::read_dir(d) {
        for f in rd.flatten() {
            let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() > 3600);
            if old {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
    Ok(())
}

/// Escribe un fichero nuevo (0600 en Unix); falla si el nombre ya existe, incluso
/// como enlace simbólico plantado.
fn write_new_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)?.write_all(data)
}

/// Genera el PDF en un temporal y lo manda al sistema para imprimir.
pub fn print(reports: &[Report]) -> Result<PathBuf, String> {
    let dir = print_dir();
    prepare_print_dir(&dir).map_err(|e| e.to_string())?;
    let stem = crate::library::sanitize(&reports.first().map(|r| r.name.clone()).unwrap_or_default());
    let path = dir.join(format!("{}-{}.pdf", if stem.is_empty() { "pm3studio".into() } else { stem }, crate::builds::now_secs()));
    write_new_private(&path, &to_pdf(reports)).map_err(|e| e.to_string())?;
    let plan = print_plan(&path, cfg!(windows), crate::platform::which("lp").is_some());
    let mut last = String::new();
    for cmd in plan {
        match run(&cmd) {
            Ok(()) => return Ok(path),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(windows)]
fn run(cmd: &PrintCmd) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    match cmd {
        PrintCmd::Shell(verb, p) => {
            let (v, f) = (w(verb), w(&p.to_string_lossy()));
            // SAFETY: cadenas UTF-16 terminadas en cero que viven durante la llamada.
            let h = unsafe { ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), f.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
            if h as isize > 32 { Ok(()) } else { Err(format!("ShellExecute {verb}: {}", h as isize)) }
        }
        PrintCmd::Run(prog, args) => spawn(prog, args),
    }
}

#[cfg(not(windows))]
fn run(cmd: &PrintCmd) -> Result<(), String> {
    match cmd {
        PrintCmd::Shell(..) => Err("shell".into()),
        PrintCmd::Run(prog, args) => spawn(prog, args),
    }
}

fn spawn(prog: &str, args: &[String]) -> Result<(), String> {
    let mut c = std::process::Command::new(prog);
    c.args(args);
    crate::platform::no_window(&mut c);
    c.spawn().map(|_| ()).map_err(|e| format!("{prog}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(label: &str) -> Entry {
        Entry {
            path: PathBuf::from("/d/fold/hf-mf-3AF73501-dump.bin"),
            kind: crate::library::Kind::MifareClassic,
            uid: Some("3AF73501".into()),
            card: "MIFARE Classic 1K".into(),
            created: 1_700_000_000,
            label: label.into(),
            notes: String::new(),
            fav: true,
            tags: vec!["oficina|`x`".into()],
            source: crate::library::Source::Proxmark,
            size: 1024,
            hash: None,
            edited: 0,
            status: Default::default(),
            location: None,
        }
    }

    fn ntag() -> crate::hf::mfu::Dump {
        let mut d = crate::hf::mfu::Dump::new(45);
        let mut mem = vec![0x04, 0xA1, 0xB2, 0x9F, 0x8C, 0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0xE1, 0x10, 0x12, 0x00];
        mem.extend(crate::ndef::wrap_tlv(&crate::ndef::encode_message(&[crate::ndef::Record::uri("https://example.com")])));
        mem.resize(45 * 4, 0);
        for (i, c) in mem.chunks(4).enumerate() {
            d.pages[i] = Some([c[0], c[1], c[2], c[3]]);
        }
        d.pages[0x2B] = Some([0x12, 0x34, 0x56, 0x78]); // PWD de NTAG213
        d
    }

    fn pages(pdf: &[u8]) -> usize {
        let s = String::from_utf8_lossy(pdf);
        s.matches("/Type /Page").count() - s.matches("/Type /Pages").count()
    }

    /// Flujos de contenido descomprimidos (la fuente se salta: no es zlib de texto).
    fn pdf_text(pdf: &[u8]) -> String {
        use std::io::Read;
        let mut out = String::new();
        let mut rest = pdf;
        while let Some(i) = rest.windows(7).position(|w| w == b"stream\n") {
            let body = &rest[i + 7..];
            let end = body.windows(10).position(|w| w == b"\nendstream").unwrap_or(body.len());
            let mut s = Vec::new();
            if flate2::read::ZlibDecoder::new(&body[..end]).read_to_end(&mut s).is_ok() {
                out += &String::from_utf8_lossy(&s);
            }
            rest = &body[end..];
        }
        out
    }

    fn all(r: &Report) -> Vec<String> {
        [RFormat::Txt, RFormat::Md, RFormat::Html].iter().map(|f| String::from_utf8(render(std::slice::from_ref(r), *f)).unwrap()).collect()
    }

    #[test]
    fn sec_print_dir_private() {
        assert_eq!(print_dir(), crate::platform::data_dir().join("print"));
        assert_ne!(print_dir(), std::env::temp_dir().join("pm3studio-print"));
        let d = std::env::temp_dir().join(format!("pm3-print-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        prepare_print_dir(&d).unwrap();
        let f = d.join("a.pdf");
        write_new_private(&f, b"x").unwrap();
        assert!(write_new_private(&f, b"y").is_err(), "no pisa un fichero existente");
        assert_eq!(std::fs::read(&f).unwrap(), b"x");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
            prepare_print_dir(&d).unwrap();
            assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
            let outside = d.join("outside.txt");
            std::fs::write(&outside, "keep").unwrap();
            let link = d.join("link.pdf");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(write_new_private(&link, b"pwn").is_err());
            assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
            let l2 = std::env::temp_dir().join(format!("pm3-print-link-{}", std::process::id()));
            let _ = std::fs::remove_file(&l2);
            std::os::unix::fs::symlink(&d, &l2).unwrap();
            assert!(prepare_print_dir(&l2).is_err());
            let _ = std::fs::remove_file(&l2);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sec_report_raw_fallback_masks_keys() {
        let nfc = ntag().to_flipper();
        let pico = "Filetype: Flipper picopass device\nVersion: 1\nCSN: 01 02 03 04 05 06 07 08\nBlock 3: 5B 7C 62 C1 11 2F 4E 77\n";
        let cases: [(&[u8], &str, &[&str]); 3] = [
            (b"A0A1A2A3A4A5\nB0B1B2B3B4B5\n", "keys.dic", &["A0A1A2A3A4A5", "A0 A1 A2", "B0B1B2B3B4B5"]),
            (nfc.as_bytes(), "tag.nfc", &["12 34 56 78", "12345678", "4Vx"]),
            (pico.as_bytes(), "card.picopass", &["5B 7C 62 C1", "5B7C62C1", "5B7C62"]),
        ];
        for (data, name, secrets) in cases {
            let e = entry("x");
            let r = from_bytes(data, name, Some(&e), false);
            let it = crate::datax::item(&e, &r, true);
            let mut outs = vec![to_txt(&r), to_md(&r), to_html(std::slice::from_ref(&r))];
            for sep in [',', ';'] {
                outs.push(String::from_utf8(crate::datax::csv_blocks(std::slice::from_ref(&it), sep)).unwrap());
            }
            for o in &outs {
                for sec in secrets {
                    assert!(!o.contains(sec), "{name}: filtra {sec}");
                }
            }
        }
        // Con claves visibles el volcado en bruto sigue mostrándose.
        let r = from_bytes(b"A0A1A2A3A4A5\n", "keys.dic", None, true);
        assert!(to_txt(&r).contains("41 30"));
    }

    #[test]
    fn mfc_1k_and_4k_model() {
        let d = crate::mock::mock_dump();
        let r = from_mfc(&d, None, Some(&entry("Oficina")), false);
        assert_eq!(r.name, "Oficina");
        assert_eq!(r.sectors.len(), 16);
        assert_eq!(r.rows.len(), 64);
        assert!(r.header.iter().any(|(_, v)| v == "3AF73501"));
        assert!(matches!(r.rows[0].cells[0], Cell::Byte(0x3A, Kind::Uid)));
        assert!(matches!(r.rows[3].cells[0], Cell::Masked(Kind::KeyA)));
        assert!(matches!(r.rows[3].cells[6], Cell::Byte(_, Kind::Access)));
        assert!(matches!(r.rows[3].cells[15], Cell::Masked(Kind::KeyB)));
        let mut big = Dump::new(crate::parse::hf::MfcSize::K4);
        big.blocks[0][..4].copy_from_slice(&[1, 2, 3, 4]);
        let r4 = from_mfc(&big, None, None, true);
        assert_eq!(r4.sectors.len(), 40);
        assert_eq!(r4.rows.len(), 256);
        assert_eq!(r4.rows[255].addr, "255");
        // Bytes cambiados respecto al original (editor).
        let mut m = d.clone();
        m.blocks[1][0] ^= 0xFF;
        let rm = from_mfc(&m, Some(&d), None, false);
        assert!(matches!(rm.rows[1].cells[0], Cell::Byte(_, Kind::Modified)));
    }

    #[test]
    fn ntag_and_lf_model() {
        let r = from_mfu(&ntag(), None, false);
        assert!(r.card.contains("NTAG"), "{}", r.card);
        assert_eq!(r.rows.len(), 45);
        assert!(matches!(r.rows[0].cells[0], Cell::Byte(0x04, Kind::Uid)));
        assert!(r.decoded.iter().any(|(_, v)| v == "https://example.com"));
        assert!(matches!(r.rows[0x2B].cells[0], Cell::Masked(_)));
        let shown = from_mfu(&ntag(), None, true);
        assert!(matches!(shown.rows[0x2B].cells[0], Cell::Byte(0x12, _)));
        let lf = from_bytes(b"Filetype: Flipper RFID key\nVersion: 1\nKey type: H10301\nData: 2A 30 39\n", "x.rfid", None, false);
        assert_eq!(lf.card, "H10301");
        assert!(lf.decoded.iter().any(|(_, v)| v == "12345"));
        assert!(lf.decoded.iter().any(|(_, v)| v == "42"));
        assert!(lf.rows.is_empty());
        let raw = from_bytes(&[1, 2, 3], "junk.dat", None, false);
        assert_eq!(raw.rows.len(), 1);
    }

    #[test]
    fn key_masking_in_every_renderer() {
        let d = crate::mock::mock_dump();
        for keys in [false, true] {
            let r = from_mfc(&d, None, None, keys);
            let pdf = to_pdf(std::slice::from_ref(&r));
            for out in all(&r) {
                assert_eq!(out.contains("A0A1A2A3A4A5"), keys, "keys={keys}");
                assert!(out.contains("<html>") || out.contains("A0 A1 A2 A3 A4 A5") == keys);
                assert_eq!(out.contains("••"), !keys);
            }
            // En el PDF el texto va en flujos comprimidos: se descomprimen.
            assert!(pdf.starts_with(b"%PDF"));
            let text = pdf_text(&pdf);
            assert_eq!(text.contains("(A0)"), keys);
            assert_eq!(text.contains("<9595>"), !keys);
            assert_eq!(r.keys_shown, keys);
        }
        let t = from_mfu(&ntag(), None, false);
        for out in all(&t) {
            assert!(!out.contains("12 34 56 78"));
        }
    }

    #[test]
    fn html_and_markdown_escaping() {
        let d = crate::mock::mock_dump();
        let mut e = entry("<script>alert('x')</script> | `rm` *b*");
        e.notes = "a\n<img src=x onerror=y>".into();
        let r = from_mfc(&d, None, Some(&e), false);
        let html = to_html(std::slice::from_ref(&r));
        assert!(!html.contains("<script"));
        assert!(!html.contains("<img"));
        assert!(html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
        assert!(!html.contains("http://") && !html.contains("https://") && !html.contains("<link"));
        let md = to_md(&r);
        assert!(!md.contains("<script"));
        assert!(md.contains("&lt;script&gt;"));
        assert!(md.contains("\\| \\`rm\\` \\*b\\*"));
        assert!(md.contains("oficina\\|\\`x\\`"));
        // Ninguna fila de tabla se parte por un `|` del usuario.
        let bare = |l: &str| l.char_indices().filter(|(i, c)| *c == '|' && (*i == 0 || l.as_bytes()[i - 1] != b'\\')).count();
        for l in md.lines().filter(|l| l.starts_with("| ") && !l.starts_with("| #")) {
            let n = bare(l);
            assert!(n == 3 || n == 6, "{l}");
        }
        assert_eq!(md.matches("```").count(), 2);
    }

    #[test]
    fn pdf_pages() {
        let d = crate::mock::mock_dump();
        let one = to_pdf(&[from_mfc(&d, None, None, false)]);
        assert!(one.starts_with(b"%PDF"));
        let n1 = pages(&one);
        assert!(n1 >= 2, "{n1}");
        let two = to_pdf(&[from_mfc(&d, None, None, false), from_mfu(&ntag(), None, false)]);
        assert!(pages(&two) > n1);
        let lf = to_pdf(&[from_bytes(b"Filetype: Flipper RFID key\nKey type: EM4100\nData: 01 02 03 04 05\n", "a.rfid", None, false)]);
        assert_eq!(pages(&lf), 1);
        assert!(String::from_utf8_lossy(&lf).contains("/FontFile2"));
        assert_eq!(win_ansi("añ•€\u{2068}x\u{2069}"), vec![b'a', 0xF1, 0x95, 0x80, b'x']);
    }

    #[test]
    fn print_commands() {
        let p = Path::new("/tmp/r.pdf");
        assert_eq!(print_plan(p, true, false), vec![PrintCmd::Shell("print", p.into()), PrintCmd::Shell("open", p.into())]);
        let lp = print_plan(p, false, true);
        assert_eq!(lp[0], PrintCmd::Run("lp".into(), vec!["/tmp/r.pdf".into()]));
        assert_eq!(lp.len(), 2);
        let none = print_plan(p, false, false);
        assert_eq!(none.len(), 1);
        assert!(matches!(&none[0], PrintCmd::Run(prog, _) if prog != "lp"));
    }
}
