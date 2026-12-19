//! Biblioteca de volcados: un solo modelo (`crate::library`) y vistas finas
//! sobre él (lista, tabla, cuadrícula, tablero Kanban, árbol y mapa), con carpetas, etiquetas, favoritos,
//! búsqueda, orden y agrupación, vista previa, renombrar, duplicar, mover,
//! borrar a la papelera con deshacer, exportar e importar por lotes.

use super::widgets as w;
use super::{App, Section, ToastKind};
use crate::export::{self, Format, Imported};
use crate::icons as ic;
use crate::library::{self as lib, Entry, GroupBy, KanbanBy, Kind, Library, SortKey, Status, View};
use crate::theme::{Tokens, blend};
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Filtro de la columna izquierda.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Scope {
    #[default]
    All,
    Favs,
    Folder(PathBuf),
    Tag(String),
    Dups,
    Flipper,
    Stats,
    Activity,
}

/// Flipper Zero conectado a la vez que el Proxmark3, con su propio hilo.
#[derive(Default)]
pub struct Fz {
    conn: Option<crate::flipper::cli::Conn>,
    pub name: Option<String>,
    connecting: bool,
    dir: String,
    items: Vec<crate::flipper::cli::Item>,
    busy: bool,
    error: Option<String>,
    /// Envío pendiente de confirmar: destino, datos y si ya se sabe que existe.
    send: Option<(String, Vec<u8>, bool)>,
}

/// Borrado en espera: los ficheros están apartados y se pueden recuperar.
pub struct Pending {
    pub items: Vec<(PathBuf, PathBuf)>,
    pub entries: Vec<Entry>,
    pub until: Instant,
}

pub struct DumpsState {
    pub bk: super::backup::BackupUi,
    pub share: super::share::ShareUi,
    pub nas: super::nas_share::NasShareUi,
    pub lib: Library,
    pub query: String,
    pub scope: Scope,
    /// Selección (por ruta: sobrevive a reordenar).
    pub sel: BTreeSet<PathBuf>,
    pub focus: Option<PathBuf>,
    anchor: Option<PathBuf>,
    pub format: Format,
    /// Diálogo de exportación abierto con estos volcados.
    pub export_dlg: Option<Vec<PathBuf>>,
    /// Los informes llevan las claves (por defecto, ocultas).
    pub report_keys: bool,
    /// Varios volcados en PDF: un solo fichero.
    pub pdf_one: bool,
    /// Exportación de datos elegida (gana a `format` si está puesta).
    pub data: Option<crate::datax::DFormat>,
    /// JSON/XML/YAML: incluir la tabla de bloques.
    pub data_blocks: bool,
    /// Archivos e informes: todo en un único `.zip`.
    pub zip: bool,
    /// En el zip de archivos: añadir también el informe de cada volcado.
    pub zip_reports: bool,
    /// Formato de esos informes (PDF o HTML).
    pub zip_report_fmt: Format,
    /// Contraseña opcional del zip (se borra tras exportar).
    pub zip_pw: String,
    pub import_report: Vec<(String, String, bool)>,
    /// Recién importados (resaltados hasta la próxima importación).
    pub fresh: HashSet<PathBuf>,
    pub confirm_delete: Option<Vec<PathBuf>>,
    pub pending: Option<Pending>,
    pub renaming: Option<(PathBuf, String, Option<&'static str>)>,
    pub new_folder: Option<(String, Option<&'static str>)>,
    pub tag_input: String,
    pub collapsed: HashSet<String>,
    pub quick_look: bool,
    focus_search: bool,
    previews: HashMap<PathBuf, (u64, crate::preview::Preview)>,
    /// Pedir la carpeta de exportación en el próximo fotograma.
    export_ask: bool,
    pub fz: Fz,
    pub compare: Option<Cmp>,
    pub act: super::insights::ActUi,
    /// Nodo con el cursor del árbol (clave de `lib::TreeNode`).
    pub tree_cur: Option<String>,
    /// Columna de la que salió el arrastre en el tablero.
    kanban_from: Option<String>,
    /// Vista Mapa y diálogo de ubicación.
    pub map: super::map::MapUi,
}

/// Comparación abierta de dos volcados.
pub struct Cmp {
    pub a: PathBuf,
    pub b: PathBuf,
    pub diff: crate::diff::Diff,
    pub cur: Option<usize>,
    pub only_changes: bool,
    scroll: bool,
}

/// Lee un volcado como MIFARE Classic si lo es (para el diff semántico), a
/// partir de sus bytes ya leídos con tope.
fn load_mfc(p: &Path, b: &[u8]) -> Option<crate::mifare::Dump> {
    use crate::mifare::Dump;
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let d = match ext.as_str() {
        "bin" | "mfd" | "dump" => Dump::from_bin(b),
        "eml" => Dump::from_eml(&String::from_utf8_lossy(b)),
        "json" => Dump::from_json(&String::from_utf8_lossy(b)),
        _ => Err(String::new()),
    };
    d.ok().or_else(|| match export::import_bytes(b, &p.to_string_lossy()) {
        Ok(Imported::Mfc(d, _)) => Some(d),
        _ => None,
    })
}

pub fn open_compare(app: &mut App, a: PathBuf, b: PathBuf) {
    // Con tope de tamaño: un fichero enorme no se carga entero en memoria.
    let (ba, bb) = match (lib::read_capped(&a), lib::read_capped(&b)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) => {
            let msg = if e.kind() == std::io::ErrorKind::InvalidData { tr!("lib-import-big") } else { e.to_string() };
            app.toast(msg, ToastKind::Error);
            return;
        }
    };
    let diff = match (load_mfc(&a, &ba), load_mfc(&b, &bb)) {
        (Some(x), Some(y)) => crate::diff::mfc(&x, &y),
        _ => crate::diff::raw(&ba, &bb),
    };
    let cur = diff.changes().first().copied();
    app.dumps.compare = Some(Cmp { a, b, diff, cur, only_changes: true, scroll: true });
}

/// Resumen del diff en frases.
fn cmp_summary(d: &crate::diff::Diff) -> Vec<String> {
    let s = &d.summary;
    let list = |v: &[usize]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ");
    let mut out = Vec::new();
    if d.changes().is_empty() {
        out.push(tr!("cmp-same"));
    }
    if let Some((a, b)) = &s.uid {
        out.push(tr!("cmp-uid", a = a.as_str(), b = b.as_str()));
    }
    if !s.unknown_a.is_empty() {
        out.push(tr!("cmp-unknown-a", list = list(&s.unknown_a)));
    }
    if !s.unknown_b.is_empty() {
        out.push(tr!("cmp-unknown-b", list = list(&s.unknown_b)));
    }
    if !s.key_sectors.is_empty() {
        out.push(tr!("cmp-keys", list = list(&s.key_sectors)));
    }
    if !s.access_sectors.is_empty() {
        out.push(tr!("cmp-access", list = list(&s.access_sectors)));
    }
    for (blk, a, b) in &s.values {
        let f = |v: &Option<i32>| v.map(|x| x.to_string()).unwrap_or_else(|| "?".into());
        out.push(tr!("cmp-value", block = *blk, a = f(a), b = f(b)));
    }
    if s.data_blocks > 0 {
        out.push(tr!("cmp-data", n = s.data_blocks));
    }
    if s.size_differs {
        out.push(tr!("cmp-size"));
    }
    out
}

/// Vista de comparación (sustituye a la lista mientras está abierta).
fn compare_view(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    if let Some(ps) = crate::filedlg::take_keyed("cmp-txt").or_else(|| crate::filedlg::take_keyed("cmp-csv").map(|mut v| {
        v.push(PathBuf::from("csv"));
        v
    })) && let (Some(p), Some(c)) = (ps.first(), &app.dumps.compare)
    {
        let csv = ps.len() > 1;
        let name = |p: &Path| p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let body = if csv { crate::diff::to_csv(&c.diff) } else { crate::diff::to_txt(&c.diff, &name(&c.a), &name(&c.b), &cmp_summary(&c.diff)) };
        match std::fs::write(p, body) {
            Ok(()) => app.toast(tr!("cmp-exported"), ToastKind::Ok),
            Err(e) => app.toast(e.to_string(), ToastKind::Error),
        }
    }
    let Some(c) = app.dumps.compare.as_mut() else { return };
    let changes = c.diff.changes();
    // n / p y F7 / Mayús+F7: siguiente y anterior cambio.
    let (next, prev) = ui.input(|i| (i.key_pressed(egui::Key::N) || (i.key_pressed(egui::Key::F7) && !i.modifiers.shift), i.key_pressed(egui::Key::P) || (i.key_pressed(egui::Key::F7) && i.modifiers.shift)));
    let focused = ui.ctx().memory(|m| m.focused().is_some());
    if !focused && (next || prev) {
        c.cur = crate::diff::step(&changes, c.cur, next);
        c.scroll = true;
    }
    let name = |p: &Path| lib::sanitize(&p.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default());
    let mut close = false;
    let mut swap = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("cmp-title")).size(18.0).strong().color(t.text));
        ui.label(RichText::new(format!("A  {}", name(&c.a))).color(blend(t.text, t.danger, 0.45)));
        ui.label(RichText::new(ic::ARROWS_LEFT_RIGHT).color(t.muted));
        ui.label(RichText::new(format!("B  {}", name(&c.b))).color(blend(t.text, t.success, 0.45)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = ui.button(tr!("close")).clicked();
            if ui.button(format!("{}  CSV", ic::EXPORT)).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "cmp-csv", crate::filedlg::Pick::Save, rfd::FileDialog::new().set_file_name(format!("{}-vs-{}.csv", name(&c.a), name(&c.b))));
            }
            if ui.button(format!("{}  TXT", ic::EXPORT)).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "cmp-txt", crate::filedlg::Pick::Save, rfd::FileDialog::new().set_file_name(format!("{}-vs-{}.txt", name(&c.a), name(&c.b))));
            }
            swap = ui.button(tr!("cmp-swap")).clicked();
        });
    });
    ui.add_space(6.0);
    for l in cmp_summary(&c.diff) {
        ui.label(RichText::new(format!("•  {l}")).color(t.text));
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.only_changes, tr!("cmp-only"));
        let pos = c.cur.and_then(|x| changes.iter().position(|y| *y == x)).map(|i| i + 1).unwrap_or(0);
        ui.label(RichText::new(tr!("cmp-pos", n = pos, m = changes.len())).small().color(t.muted));
        if ui.small_button(format!("{}  {}", ic::CARET_UP, tr!("cmp-prev"))).on_hover_text("P / Mayús+F7").clicked() { // i18n-ok: atajos
            c.cur = crate::diff::step(&changes, c.cur, false);
            c.scroll = true;
        }
        if ui.small_button(format!("{}  {}", ic::CARET_DOWN, tr!("cmp-next"))).on_hover_text("N / F7").clicked() { // i18n-ok: atajos
            c.cur = crate::diff::step(&changes, c.cur, true);
            c.scroll = true;
        }
    });
    ui.add_space(6.0);
    let scroll = std::mem::take(&mut c.scroll);
    egui::ScrollArea::vertical().id_salt("cmp-rows").auto_shrink([false, false]).show(ui, |ui| {
        for (i, r) in c.diff.rows.iter().enumerate() {
            if c.only_changes && r.changed.is_empty() {
                continue;
            }
            let here = c.cur == Some(i);
            let fill = if here { t.accent_soft } else { egui::Color32::TRANSPARENT };
            let resp = egui::Frame::new().fill(fill).corner_radius(t.small_radius()).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let idx = match r.sector {
                        Some(s) => format!("{:03}  S{s:02}", r.index),
                        None => format!("{:06X}", r.index * 16),
                    };
                    ui.label(RichText::new(idx).monospace().color(t.muted));
                    let role = match r.role {
                        crate::diff::Role::Uid => tr!("cmp-role-uid"),
                        crate::diff::Role::Trailer => tr!("cmp-role-trailer"),
                        crate::diff::Role::Value => tr!("cmp-role-value"),
                        _ => String::new(),
                    };
                    if !role.is_empty() {
                        ui.label(RichText::new(role).small().color(t.secondary));
                    }
                });
                for (side, bytes, tint) in [("A", &r.a, t.danger), ("B", &r.b, t.success)] {
                    let mut job = egui::text::LayoutJob::default();
                    let f = |bg: bool| egui::TextFormat { font_id: egui::FontId::monospace(13.0), color: if bg { t.text } else { blend(t.muted, t.text, 0.5) }, background: if bg { blend(t.surface, tint, 0.35) } else { egui::Color32::TRANSPARENT }, ..Default::default() };
                    job.append(&format!("{side}  "), 0.0, f(false));
                    for (j, b) in bytes.iter().enumerate() {
                        let s = b.map(|x| format!("{x:02X}")).unwrap_or_else(|| "--".into());
                        job.append(&s, if j == 0 { 0.0 } else if j == 8 { 14.0 } else { 6.0 }, f(r.changed.contains(&j)));
                    }
                    ui.label(job);
                }
            });
            if here && scroll {
                resp.response.scroll_to_me(Some(egui::Align::Center));
            }
        }
    });
    if swap {
        let (a, b) = (c.b.clone(), c.a.clone());
        open_compare(app, a, b);
    } else if close {
        app.dumps.compare = None;
    }
}

impl DumpsState {
    pub fn new() -> Self {
        let mut lib = Library::load();
        if lib.refresh(&crate::platform::dumps_dir()) {
            lib.save();
        }
        DumpsState {
            bk: Default::default(),
            lib,
            query: String::new(),
            scope: Scope::All,
            sel: BTreeSet::new(),
            focus: None,
            anchor: None,
            format: Format::Flipper,
            export_dlg: None,
            report_keys: false,
            pdf_one: true,
            data: None,
            data_blocks: true,
            zip: false,
            zip_reports: false,
            zip_report_fmt: Format::Pdf,
            zip_pw: String::new(),
            import_report: vec![],
            fresh: HashSet::new(),
            confirm_delete: None,
            pending: None,
            renaming: None,
            new_folder: None,
            tag_input: String::new(),
            collapsed: HashSet::new(),
            quick_look: false,
            focus_search: false,
            previews: HashMap::new(),
            export_ask: false,
            fz: Fz::default(),
            share: Default::default(),
            nas: Default::default(),
            compare: None,
            act: Default::default(),
            tree_cur: None,
            kanban_from: None,
            map: Default::default(),
        }
    }

    pub fn refresh(&mut self) {
        if self.lib.refresh(&crate::platform::dumps_dir()) {
            self.lib.save();
        }
        let live: HashSet<PathBuf> = self.lib.entries.iter().map(|e| e.path.clone()).collect();
        self.sel.retain(|p| live.contains(p));
    }

    /// Vista previa con caché (se invalida si cambia la fecha del fichero).
    pub fn preview(&mut self, p: &Path) -> crate::preview::Preview {
        let mt = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        if let Some((t, pv)) = self.previews.get(p)
            && *t == mt
        {
            return pv.clone();
        }
        let pv = crate::preview::of_file(p);
        if self.previews.len() > 512 {
            self.previews.clear();
        }
        self.previews.insert(p.to_path_buf(), (mt, pv.clone()));
        pv
    }

    fn index_of(&self, p: &Path) -> Option<usize> {
        self.lib.entries.iter().position(|e| e.path == p)
    }
}

fn root() -> PathBuf {
    crate::platform::dumps_dir()
}

fn hold_dir() -> PathBuf {
    root().join(".trash-pending")
}

/// Abreviaturas de los meses del idioma activo.
fn months() -> [String; 12] {
    std::array::from_fn(|i| tr!(&format!("lib-month-{}", i + 1)))
}

pub fn human(secs: u64) -> String {
    let (m, now) = (months(), crate::builds::now_secs());
    let (a, b, c, d) = (tr!("ago-now"), tr!("lib-ago-min", n = "{n}"), tr!("lib-ago-h", n = "{n}"), tr!("lib-yesterday"));
    lib::human_date(secs, now, crate::platform::utc_offset(), &m, (&a, &b, &c, &d))
}

pub(super) fn size_text(n: u64) -> String {
    if n < 1024 { format!("{n} B") } else { format!("{:.1} KB", n as f64 / 1024.0) }
}

/// Texto con las coincidencias de la búsqueda resaltadas.
fn hl(t: &Tokens, text: &str, q: &str, color: egui::Color32, mono: bool, size: f32) -> egui::text::LayoutJob {
    let font = if mono { egui::FontId::monospace(size) } else { egui::FontId::proportional(size) };
    let mut job = egui::text::LayoutJob::default();
    let mut last = 0;
    let fmt = |bg: bool| egui::TextFormat { font_id: font.clone(), color, background: if bg { blend(t.surface, t.accent, 0.30) } else { egui::Color32::TRANSPARENT }, ..Default::default() };
    for (a, b) in lib::highlight(text, q) {
        job.append(&text[last..a], 0.0, fmt(false));
        job.append(&text[a..b], 0.0, fmt(true));
        last = b;
    }
    job.append(&text[last..], 0.0, fmt(false));
    job
}

/// Lo que el usuario ha pedido en este fotograma; se aplica tras pintar.
enum Act {
    Click(PathBuf, egui::Modifiers),
    Open(PathBuf),
    Emulate(PathBuf),
    Clone(PathBuf),
    Fav(Vec<PathBuf>, bool),
    StartRename(PathBuf),
    Rename(PathBuf, String),
    Duplicate(PathBuf),
    Delete(Vec<PathBuf>),
    Move(Vec<PathBuf>, PathBuf),
    AddTag(Vec<PathBuf>, String),
    RemoveTag(Vec<PathBuf>, String),
    Reveal(PathBuf),
    Export(Vec<PathBuf>),
    SelectAll(Vec<PathBuf>),
    SendFlipper(PathBuf),
    Compare(PathBuf, PathBuf),
    Share(PathBuf),
    /// Enlace de descarga de Synology DSM.
    NasShare(Vec<PathBuf>),
    Print(Vec<PathBuf>),
    SetStatus(Vec<PathBuf>, Status),
    /// Tarjetas soltadas en otra columna del tablero (de, a).
    KanbanDrop(Vec<PathBuf>, String, String),
    /// Abrir el diálogo de ubicación.
    EditLocation(Vec<PathBuf>),
    /// Seleccionar los volcados de un lugar del mapa (y previsualizar el primero).
    SelectPlace(Vec<PathBuf>),
}

pub fn import_paths(app: &mut App, paths: Vec<PathBuf>) {
    let dir = root();
    let (files, skipped) = lib::collect_import(&paths);
    app.dumps.import_report.clear();
    app.dumps.fresh.clear();
    for (name, why) in skipped {
        let name = if name.is_empty() { tr!("lib-import-more") } else { name };
        app.dumps.import_report.push((name, tr!(why, max = lib::MAX_FILES), false));
    }
    app.dumps.lib.ensure_hashes();
    for f in files {
        let name = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let res = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| export::import_bytes(&b, &name).map(|i| (i, b)));
        match res {
            Ok((Imported::Mfc(d, src), _)) => {
                let json = d.to_json();
                if let Some(i) = lib::find_same(&app.dumps.lib.entries, json.as_bytes()) {
                    let other = lib::display_name(&app.dumps.lib.entries[i]);
                    app.dumps.import_report.push((name, tr!("lib-import-dup", other = other), false));
                    continue;
                }
                let partial = d.unknown.iter().any(|u| u.iter().any(|x| *x));
                let stem = format!("{}-{}", f.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), d.uid());
                // Mismo UID con otro contenido: nombre con sufijo, nunca se pisa.
                let out = lib::free_name(&dir, &lib::sanitize(&stem), "json", &|p| p.exists());
                if std::fs::write(&out, &json).is_ok()
                    && let Some(mut e) = crate::library::inspect(&out)
                {
                    e.notes = tr!("imported-from", src = src, file = name.as_str());
                    e.source = if src.to_lowercase().contains("flipper") { lib::Source::Flipper } else { lib::Source::Import };
                    app.dumps.fresh.insert(out.clone());
                    app.dumps.lib.note(crate::activity::Kind::Imported, &lib::display_name(&e));
                    app.dumps.lib.add(e);
                }
                let msg = if partial { tr!("import-partial", src = src) } else { tr!("import-ok", src = src) };
                app.dumps.import_report.push((name, msg, true));
            }
            Ok((Imported::Keys(_), b)) if b.len() as u64 > export::MAX_KEY_FILE_BYTES => {
                app.dumps.import_report.push((name, tr!("import-keys-big", max = (export::MAX_KEY_FILE_BYTES / 1024) as i64), false));
            }
            Ok((Imported::Keys(mut k), _)) => {
                // Mismo tope que los enlaces compartidos: un diccionario enorme se recorta.
                let dropped = export::cap_keys(&mut k);
                let p = dir.join("pm3-studio-user-keys.dic");
                let mut cur = std::fs::read_to_string(&p).unwrap_or_default();
                let have = export::parse_key_list(&cur);
                let mut added = 0;
                for key in &k {
                    if !have.contains(key) {
                        cur.push_str(&format!("{key}\n"));
                        added += 1;
                    }
                }
                let _ = std::fs::write(&p, cur);
                let msg = if dropped > 0 { tr!("import-keys-capped", n = added, total = k.len() + dropped, max = export::MAX_IMPORT_KEYS) } else { tr!("import-keys", n = added) };
                app.dumps.import_report.push((name, msg, true));
            }
            // Otros volcados que la biblioteca reconoce (Ultralight, iCLASS, LF…): copia tal cual.
            Ok((Imported::Unsupported(t), bytes)) => {
                if let Some(i) = lib::find_same(&app.dumps.lib.entries, &bytes) {
                    let other = lib::display_name(&app.dumps.lib.entries[i]);
                    app.dumps.import_report.push((name, tr!("lib-import-dup", other = other), false));
                    continue;
                }
                let ext = f.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                let stem = lib::sanitize(&f.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default());
                let out = lib::free_name(&dir, &stem, &ext, &|p| p.exists());
                let added = lib::EXTS.contains(&ext.as_str()) && std::fs::write(&out, &bytes).is_ok() && crate::library::inspect(&out).is_some_and(|mut e| {
                    e.source = if ext == "nfc" || ext == "picopass" { lib::Source::Flipper } else { lib::Source::Import };
                    e.notes = tr!("imported-from", src = e.card.clone(), file = name.as_str());
                    app.dumps.fresh.insert(out.clone());
                    app.dumps.lib.add(e);
                    true
                });
                if added {
                    app.dumps.import_report.push((name, tr!("lib-import-copied"), true));
                } else {
                    if lib::EXTS.contains(&ext.as_str()) {
                        let _ = std::fs::remove_file(&out);
                    }
                    app.dumps.import_report.push((name, tr!("import-unsupported", kind = t), false));
                }
            }
            Err(e) => app.dumps.import_report.push((name, e, false)),
        }
    }
    app.dumps.lib.save();
    app.dumps.refresh();
    let ok = app.dumps.import_report.iter().filter(|r| r.2).count();
    app.toast(tr!("lib-import-summary", ok = ok, total = app.dumps.import_report.len()), ToastKind::Info);
}

/// Llamado en cada fotograma: el borrado en espera pasa a la papelera al caducar.
pub fn tick(app: &mut App) {
    super::backup::tick(app);
    super::sync::tick(app);
    fz_poll(app);
    if app.dumps.pending.as_ref().is_some_and(|p| p.until <= Instant::now()) {
        finalize_pending(app);
    }
}

/// Envía a la papelera del sistema lo apartado. Si falla, se queda en la
/// carpeta de espera (oculta) y se avisa: nunca se borra sin papelera.
pub fn finalize_pending(app: &mut App) {
    let Some(p) = app.dumps.pending.take() else { return };
    let held: Vec<PathBuf> = p.items.iter().map(|x| x.1.clone()).collect();
    match crate::platform::to_trash(&held) {
        Ok(()) => {
            if let Some(dir) = held.first().and_then(|h| h.parent()) {
                let _ = std::fs::remove_dir(dir);
            }
        }
        Err(e) => app.toast(tr!("lib-trash-failed", err = e), ToastKind::Error),
    }
}

/// Cambia las referencias a un fichero movido o borrado (editor, volcado reciente, formularios).
fn retarget(app: &mut App, old: &Path, new: Option<&Path>) {
    match new {
        Some(n) => {
            for r in app.recent.items.iter_mut().filter(|r| r.path == old) {
                r.path = n.to_path_buf();
            }
            for r in app.dump_fill.values_mut().filter(|r| r.path == old) {
                r.path = n.to_path_buf();
            }
        }
        None => {
            app.recent.items.retain(|r| r.path != old);
            app.dump_fill.retain(|_, r| r.path != old);
        }
    }
    if app.hf.dump_path.as_deref() == Some(old) {
        app.hf.dump_path = new.map(Path::to_path_buf);
        app.recent.seen_mf = app.hf.dump_path.clone();
    }
    if app.dumps.sel.remove(old)
        && let Some(n) = new
    {
        app.dumps.sel.insert(n.to_path_buf());
    }
    if app.dumps.focus.as_deref() == Some(old) {
        app.dumps.focus = new.map(Path::to_path_buf);
    }
}

fn apply(app: &mut App, act: Act, order: &[PathBuf]) {
    let root = root();
    // Registro de actividad: qué se hizo y con qué volcado (solo el nombre).
    use crate::activity::Kind as K;
    let name_of = |app: &App, p: &Path| app.dumps.lib.entries.iter().find(|e| e.path == p).map(lib::display_name).unwrap_or_else(|| p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default());
    let logged: Vec<(K, String)> = match &act {
        Act::Rename(p, _) => vec![(K::Renamed, name_of(app, p))],
        Act::Duplicate(p) => vec![(K::Duplicated, name_of(app, p))],
        Act::Move(ps, _) => ps.iter().map(|p| (K::Moved, name_of(app, p))).collect(),
        Act::Export(ps) => ps.iter().map(|p| (K::Exported, name_of(app, p))).collect(),
        Act::SendFlipper(p) => vec![(K::Flipper, name_of(app, p))],
        _ => vec![],
    };
    for (k, n) in logged {
        app.dumps.lib.note(k, &n);
    }
    match act {
        Act::Click(p, m) => {
            let d = &mut app.dumps;
            if m.shift
                && let Some(a) = d.anchor.clone()
            {
                let (i, j) = (order.iter().position(|x| *x == a), order.iter().position(|x| *x == p));
                if let (Some(i), Some(j)) = (i, j) {
                    if !m.command {
                        d.sel.clear();
                    }
                    d.sel.extend(order[i.min(j)..=i.max(j)].iter().cloned());
                }
            } else if m.command {
                if !d.sel.remove(&p) {
                    d.sel.insert(p.clone());
                }
                d.anchor = Some(p.clone());
            } else {
                d.sel.clear();
                d.sel.insert(p.clone());
                d.anchor = Some(p.clone());
            }
            d.focus = Some(p);
        }
        Act::SelectAll(v) => app.dumps.sel = v.into_iter().collect(),
        Act::SelectPlace(v) => {
            app.dumps.focus = v.first().cloned();
            app.dumps.anchor = app.dumps.focus.clone();
            app.dumps.sel = v.into_iter().collect();
        }
        Act::EditLocation(ps) => super::map::open_dialog(app, ps),
        Act::Open(p) => open_in_editor(app, &p, false),
        Act::Clone(p) => open_in_editor(app, &p, true),
        Act::Emulate(p) => {
            let size = crate::mifare::Dump::load(&p).map(|d| d.size.flag()).unwrap_or("--1k");
            let load = format!("hf mf eload {size} -f {}", crate::session::quote_path(&p.display().to_string()));
            app.run(&load, super::Job::Quiet);
            app.sim.selected = Some("hf mf sim".into());
            app.set_section(Section::Simulate);
            app.toast(tr!("eload-done"), ToastKind::Info);
        }
        Act::Fav(ps, on) => {
            for e in app.dumps.lib.entries.iter_mut().filter(|e| ps.contains(&e.path)) {
                e.fav = on;
                e.edited = crate::builds::now_secs();
            }
            app.dumps.lib.save();
        }
        Act::StartRename(p) => {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let cur = stem.strip_suffix("-dump").unwrap_or(&stem).to_string();
            app.dumps.renaming = Some((p, cur, None));
        }
        Act::Rename(p, name) => {
            if !lib::confined(&p, &root) {
                return;
            }
            match lib::rename_plan(&p, &name) {
                Ok(plan) => match lib::apply_moves(&plan) {
                    Ok(()) => {
                        let new_main = plan.iter().find(|(a, _)| *a == p).map(|x| x.1.clone()).unwrap_or(p.clone());
                        if let Some(i) = app.dumps.index_of(&p) {
                            app.dumps.lib.entries[i].path = new_main;
                        }
                        for (a, b) in &plan {
                            retarget(app, a, Some(b));
                        }
                        app.dumps.lib.save();
                        app.dumps.renaming = None;
                        app.tut_event(crate::tutorial::Event::LabelEdited);
                    }
                    Err(e) => app.toast(e.to_string(), ToastKind::Error),
                },
                Err(k) => {
                    if let Some(r) = app.dumps.renaming.as_mut() {
                        r.2 = Some(k);
                    }
                }
            }
        }
        Act::Duplicate(p) => {
            if !lib::confined(&p, &root) {
                return;
            }
            let plan = lib::duplicate_plan(&p, &tr!("lib-copy-suffix"));
            let ok = plan.iter().all(|(a, b)| std::fs::copy(a, b).is_ok());
            if ok && let Some(i) = app.dumps.index_of(&p) {
                let mut e = app.dumps.lib.entries[i].clone();
                e.path = plan.iter().find(|(a, _)| *a == p).map(|x| x.1.clone()).unwrap_or_default();
                e.created = crate::builds::now_secs();
                e.fav = false;
                e.hash = None;
                if !e.label.is_empty() {
                    e.label = format!("{} ({})", e.label, tr!("lib-copy-suffix"));
                }
                app.dumps.focus = Some(e.path.clone());
                app.dumps.lib.add(e);
                app.dumps.lib.save();
            }
        }
        Act::Delete(ps) => app.dumps.confirm_delete = Some(ps),
        Act::Move(ps, dest) => {
            let dest_abs = root.join(&dest);
            if !(dest.as_os_str().is_empty() || lib::confined(&dest_abs, &root)) {
                return;
            }
            let mut moved = 0;
            for p in ps {
                if !lib::confined(&p, &root) || p.parent() == Some(dest_abs.as_path()) {
                    continue;
                }
                match lib::move_plan(&p, &dest_abs) {
                    Ok(plan) if lib::apply_moves(&plan).is_ok() => {
                        if let Some(i) = app.dumps.index_of(&p) {
                            app.dumps.lib.entries[i].path = dest_abs.join(p.file_name().unwrap_or_default());
                        }
                        for (a, b) in &plan {
                            retarget(app, a, Some(b));
                        }
                        moved += 1;
                    }
                    Ok(_) => {}
                    Err(k) => app.toast(tr!(k), ToastKind::Error),
                }
            }
            app.dumps.lib.save();
            app.toast(tr!("lib-moved", n = moved), ToastKind::Ok);
        }
        Act::AddTag(ps, tag) => {
            let tag = tag.trim().chars().filter(|c| !c.is_control()).take(40).collect::<String>();
            if tag.is_empty() {
                return;
            }
            for e in app.dumps.lib.entries.iter_mut().filter(|e| ps.contains(&e.path)) {
                if !e.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                    e.tags.push(tag.clone());
                }
            }
            app.dumps.tag_input.clear();
            app.dumps.lib.save();
        }
        Act::RemoveTag(ps, tag) => {
            for e in app.dumps.lib.entries.iter_mut().filter(|e| ps.contains(&e.path)) {
                e.tags.retain(|t| !t.eq_ignore_ascii_case(&tag));
            }
            app.dumps.lib.save();
        }
        Act::Reveal(p) => crate::platform::open_external(&p.parent().unwrap_or(&root).to_string_lossy()),
        Act::Export(ps) => app.dumps.export_dlg = Some(ps),
        Act::Print(ps) => print_paths(app, &ps),
        Act::SetStatus(ps, st) => {
            let now = crate::builds::now_secs();
            for e in app.dumps.lib.entries.iter_mut().filter(|e| ps.contains(&e.path) && e.status != st) {
                e.status = st;
                e.edited = now;
            }
            app.dumps.lib.save();
        }
        Act::KanbanDrop(ps, from, to) => {
            let by = app.settings.library.kanban_by;
            match lib::kanban_drop(&mut app.dumps.lib.entries, &ps, by, &from, &to, crate::builds::now_secs()) {
                Some(dest) => apply(app, Act::Move(ps, dest), order),
                None => app.dumps.lib.save(),
            }
        }
        Act::Compare(a, b) => open_compare(app, a, b),
        Act::Share(p) => super::share::open(app, &p),
        Act::NasShare(ps) => super::nas_share::open(app, ps),
        Act::SendFlipper(p) => match fz_payload(&p) {
            Some((target, data)) => app.dumps.fz.send = Some((target, data, false)),
            None => app.toast(tr!("fz-send-unsupported"), ToastKind::Info),
        },
    }
}

/// Qué se envía al Flipper y adónde: MIFARE Classic en `.nfc`; `.nfc`,
/// `.rfid` y `.picopass` tal cual, cada uno en su carpeta.
fn fz_payload(p: &Path) -> Option<(String, Vec<u8>)> {
    use crate::flipper::cli::{ROOTS, valid_name};
    let bytes = std::fs::read(p).ok()?;
    let stem = p.file_stem()?.to_string_lossy().to_string();
    let stem = lib::sanitize(stem.strip_suffix("-dump").unwrap_or(&stem));
    let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (root, ext, data) = match ext.as_str() {
        "nfc" => (ROOTS[0], "nfc", bytes),
        "rfid" => (ROOTS[1], "rfid", bytes),
        "picopass" => (ROOTS[2], "picopass", bytes),
        _ => match export::import_bytes(&bytes, &p.to_string_lossy()) {
            Ok(Imported::Mfc(d, _)) => (ROOTS[0], "nfc", export::export(&d, Format::Flipper)),
            _ => return None,
        },
    };
    let name = format!("{stem}.{ext}");
    (valid_name(&name) && data.len() <= crate::flipper::cli::MAX_FILE).then(|| (format!("{root}/{name}"), data))
}

/// Respuestas del hilo del Flipper (cada fotograma, sin esperar).
fn fz_poll(app: &mut App) {
    use crate::flipper::cli::{Req, Resp};
    let Some(c) = &app.dumps.fz.conn else { return };
    let msgs: Vec<Resp> = c.rx.try_iter().collect();
    for m in msgs {
        let fz = &mut app.dumps.fz;
        match m {
            Resp::Connected(n) => {
                fz.name = Some(n);
                fz.connecting = false;
                fz.error = None;
                fz_list(fz, crate::flipper::cli::ROOTS[0].to_string());
            }
            Resp::Listed(d, v) => {
                fz.dir = d;
                fz.items = v;
                fz.busy = false;
            }
            Resp::Read(p, bytes) => {
                fz.busy = false;
                let name = p.rsplit('/').next().unwrap_or_default().to_string();
                // Copia temporal fuera de la biblioteca y entrada por la importación normal.
                let tmp = crate::platform::data_dir().join("flipper-in");
                let _ = std::fs::create_dir_all(&tmp);
                let f = tmp.join(lib::sanitize(&name));
                if std::fs::write(&f, &bytes).is_ok() {
                    import_paths(app, vec![f.clone()]);
                }
                let _ = std::fs::remove_file(&f);
                for e in app.dumps.lib.entries.iter_mut().filter(|e| app.dumps.fresh.contains(&e.path)) {
                    e.source = lib::Source::Flipper;
                }
                app.dumps.lib.save();
            }
            Resp::Written(p) => {
                fz.busy = false;
                fz.send = None;
                let dir = p.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
                if let Some(c) = &fz.conn {
                    let _ = c.tx.send(Req::List(dir));
                    fz.busy = true;
                }
                app.toast(tr!("fz-sent", name = p.rsplit('/').next().unwrap_or_default()), ToastKind::Ok);
            }
            Resp::Error(e) => {
                fz.busy = false;
                fz.connecting = false;
                if e == "exists" && fz.send.is_some() {
                    if let Some(s) = fz.send.as_mut() {
                        s.2 = true;
                    }
                } else {
                    fz.send = None;
                    fz.error = Some(e);
                }
            }
            Resp::Closed => {
                *fz = Fz { error: fz.error.take(), ..Default::default() };
            }
        }
    }
}

fn fz_list(fz: &mut Fz, dir: String) {
    if let Some(c) = &fz.conn
        && c.tx.send(crate::flipper::cli::Req::List(dir)).is_ok()
    {
        fz.busy = true;
    }
}

/// Explorador del Flipper: carpetas de tarjetas, importar y estado.
fn fz_panel(app: &mut App, ui: &mut egui::Ui) {
    use crate::flipper::cli::{Conn, ROOTS, Req};
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("fz-title")).size(16.0).strong().color(t.text));
        if let Some(n) = &app.dumps.fz.name {
            let txt = if n == "demo" { tr!("fz-connected-demo") } else { tr!("fz-connected", port = n.as_str()) };
            ui.label(RichText::new(format!("●  {txt}")).small().color(t.success));
        }
    });
    ui.label(RichText::new(tr!("fz-intro")).small().color(t.muted));
    ui.add_space(8.0);
    if let Some(e) = &app.dumps.fz.error {
        ui.label(RichText::new(tr!("fz-error", err = e.as_str())).color(t.warning));
        ui.add_space(4.0);
    }
    if app.dumps.fz.name.is_none() {
        let demo = app.settings.backend == crate::session::Backend::Mock;
        let ports = if demo { vec![] } else { crate::flipper::cli::scan() };
        if !demo && ports.is_empty() {
            w::empty(ui, &t, ic::USB, &tr!("fz-none"), &tr!("fz-none-hint"));
            return;
        }
        let label = if demo { tr!("fz-connect-demo") } else { tr!("fz-connect", port = ports[0].as_str()) };
        if w::primary(ui, &t, &label, !app.dumps.fz.connecting).clicked() {
            app.dumps.fz.conn = Some(Conn::open(ports.into_iter().next()));
            app.dumps.fz.connecting = true;
            app.dumps.fz.error = None;
        }
        return;
    }
    let fz = &mut app.dumps.fz;
    let mut go = None;
    ui.horizontal(|ui| {
        for (r, key) in ROOTS.iter().zip(["fz-nfc", "fz-lfrfid", "fz-picopass"]) {
            if ui.selectable_label(fz.dir.starts_with(r), tr!(key)).clicked() {
                go = Some(r.to_string());
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr!("fz-disconnect")).clicked() {
                *fz = Fz::default();
            }
            if fz.busy {
                ui.spinner();
            }
        });
    });
    if fz.name.is_none() {
        return;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !ROOTS.contains(&fz.dir.as_str()) && ui.small_button(format!("{}  {}", ic::CARET_UP, tr!("fz-up"))).clicked() {
            go = fz.dir.rsplit_once('/').map(|x| x.0.to_string());
        }
        ui.label(RichText::new(&fz.dir).monospace().small().color(t.muted));
    });
    ui.add_space(4.0);
    let mut read = None;
    if fz.items.is_empty() && !fz.busy {
        ui.label(RichText::new(tr!("fz-empty")).color(t.muted));
    }
    egui::ScrollArea::vertical().id_salt("fz-list").auto_shrink([false, true]).max_height(420.0).show(ui, |ui| {
        for it in fz.items.iter().filter(|i| !i.name.starts_with('.')) {
            ui.horizontal(|ui| {
                if it.dir {
                    if ui.add(egui::Button::new(format!("{}  {}", ic::FOLDER, it.name)).frame(false)).clicked() {
                        go = Some(format!("{}/{}", fz.dir, it.name));
                    }
                } else {
                    ui.label(RichText::new(&it.name).color(t.text));
                    ui.label(RichText::new(size_text(it.size)).small().color(t.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!fz.busy, egui::Button::new(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("import")))).clicked() {
                            read = Some(format!("{}/{}", fz.dir, it.name));
                        }
                    });
                }
            });
        }
    });
    if let Some(d) = go {
        fz_list(fz, d);
    }
    if let Some(p) = read
        && let Some(c) = &fz.conn
        && c.tx.send(Req::Read(p)).is_ok()
    {
        fz.busy = true;
    }
}

/// Confirmación de envío al Flipper (y de reemplazo si el fichero ya existe).
fn fz_send_dialog(app: &mut App, ctx: &egui::Context) {
    use crate::flipper::cli::Req;
    let Some((target, data, exists)) = app.dumps.fz.send.clone() else { return };
    if app.dumps.fz.busy {
        return;
    }
    let t = app.t.clone();
    let mut done = None;
    egui::Modal::new(egui::Id::unique("fz-send")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new(if exists { tr!("fz-replace-title") } else { tr!("fz-send-title") }).size(16.0).strong());
        ui.label(RichText::new(&target).monospace().color(t.text));
        ui.label(RichText::new(if exists { tr!("fz-replace-body") } else { tr!("fz-send-body") }).color(t.muted));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let go = if exists { w::danger(ui, &t, &tr!("fz-replace-go"), true) } else { w::primary(ui, &t, &tr!("fz-send-go"), true) };
            if go.clicked() {
                done = Some(true);
            }
            if ui.button(tr!("cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    match done {
        Some(true) => {
            if let Some(c) = &app.dumps.fz.conn
                && c.tx.send(Req::Write { path: target, data, overwrite: exists }).is_ok()
            {
                app.dumps.fz.busy = true;
            }
        }
        Some(false) => app.dumps.fz.send = None,
        None => {}
    }
}

/// Abre un volcado en su editor; con `clone`, en la sección de clonar.
pub(crate) fn open_in_editor(app: &mut App, p: &Path, clone: bool) {
    let Some(i) = app.dumps.index_of(p) else { return };
    let e = app.dumps.lib.entries[i].clone();
    match e.kind {
        Kind::MifareClassic => {
            let d = crate::mifare::Dump::load(&e.path).or_else(|_| {
                std::fs::read(&e.path).map_err(|x| x.to_string()).and_then(|b| match export::import_bytes(&b, &e.path.to_string_lossy()) {
                    Ok(Imported::Mfc(d, _)) => Ok(d),
                    _ => Err(String::new()),
                })
            });
            if let Ok(d) = d {
                app.hf.set_dump(d, Some(e.path.clone()));
                app.hf.family = Some("hf mf".into());
                app.hf.mfc.e2e_editor = clone;
                app.set_section(Section::Hf);
                app.tut_event(crate::tutorial::Event::DumpOpened);
            } else {
                app.toast(tr!("pv-unknown"), ToastKind::Error);
            }
        }
        Kind::Trace if app.connected() && !app.busy() => super::trace::load_file(app, &e.path),
        _ => crate::platform::open_external(&e.path.parent().unwrap_or(&root()).to_string_lossy()),
    }
}

/// Filas visibles con el filtro de la columna izquierda y la búsqueda, ordenadas.
pub fn visible(app: &App) -> Vec<usize> {
    let d = &app.dumps;
    let root = root();
    let (exact, same) = if d.scope == Scope::Dups { d.lib.duplicates() } else { (vec![], vec![]) };
    let dup_set: HashSet<usize> = exact.iter().chain(same.iter()).flatten().copied().collect();
    let mut rows: Vec<usize> = (0..d.lib.entries.len())
        .filter(|&i| {
            let e = &d.lib.entries[i];
            let scope = match &d.scope {
                Scope::All => true,
                Scope::Favs => e.fav,
                Scope::Folder(f) => lib::folder_of(e, &root).starts_with(f),
                Scope::Tag(t) => e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)),
                Scope::Dups => dup_set.contains(&i),
                Scope::Flipper | Scope::Stats | Scope::Activity => false,
            };
            scope && lib::matches(e, &d.query)
        })
        .collect();
    let p = &app.settings.library;
    lib::sort_rows(&d.lib.entries, &mut rows, p.sort, p.desc, p.pin_favs);
    rows
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if std::mem::take(&mut app.dumps.export_ask) {
        crate::filedlg::open_keyed(ui.ctx(), "dumps-batch", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
    }
    batch_export_poll(app);
    super::backup::show(app, ui.ctx());
    super::sync::show(app, ui.ctx());
    super::share::show(app, ui.ctx());
    super::nas_share::show(app, ui.ctx());
    let t = app.t.clone();
    let dropped: Vec<PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    if !dropped.is_empty() {
        import_paths(app, dropped);
    }
    if let Some(ps) = crate::filedlg::take_keyed("dumps-import")
        && !ps.is_empty()
    {
        import_paths(app, ps);
    }
    if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
        app.dumps.focus_search = true;
    }
    w::header(ui, &t, &tr!("nav-dumps"));
    crate::ui::learn::intro(app, ui, "dumps");
    let rows = visible(app);
    let order: Vec<PathBuf> = rows.iter().map(|&i| app.dumps.lib.entries[i].path.clone()).collect();
    let mut acts: Vec<Act> = Vec::new();
    toolbar(app, ui, &rows);
    ui.add_space(8.0);
    if !app.dumps.import_report.is_empty() {
        import_report(app, ui);
    }
    if app.dumps.sel.len() > 1 {
        bulk_bar(app, ui, &mut acts);
        ui.add_space(6.0);
    }
    pending_bar(app, ui);
    if app.dumps.compare.is_some() {
        compare_view(app, ui);
        for a in acts {
            apply(app, a, &order);
        }
        return;
    }
    keyboard(app, ui, &order, &mut acts);
    let wide = ui.available_width() > 980.0;
    // La tabla necesita el ancho; su vista previa es la vista rápida (Espacio).
    let preview_w = if wide && app.dumps.focus.is_some() && app.settings.library.view != View::Table { 300.0 } else { 0.0 };
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(170.0);
            nav(app, ui, &mut acts);
        });
        ui.add_space(12.0);
        let main_w = ui.available_width() - preview_w - if preview_w > 0.0 { 16.0 } else { 0.0 };
        ui.vertical(|ui| {
            ui.set_width(main_w);
            if app.dumps.scope == Scope::Flipper {
                fz_panel(app, ui);
            } else if app.dumps.scope == Scope::Stats {
                egui::ScrollArea::vertical().id_salt("lib-stats").show(ui, |ui| super::insights::stats_view(app, ui));
            } else if app.dumps.scope == Scope::Activity {
                egui::ScrollArea::vertical().id_salt("lib-activity").show(ui, |ui| super::insights::activity_view(app, ui));
            } else if rows.is_empty() {
                empty_state(app, ui);
            } else {
                match app.settings.library.view {
                    View::Table => {
                        egui::ScrollArea::horizontal().id_salt("lib-table-h").show(ui, |ui| table(app, ui, &rows, &mut acts));
                    }
                    View::Grid => grid(app, ui, &rows, &mut acts),
                    View::List => list(app, ui, &rows, &mut acts),
                    View::Kanban => kanban(app, ui, &rows, &mut acts),
                    View::Tree => tree(app, ui, &rows, &mut acts),
                    View::Map => {
                        if let Some(v) = super::map::view(app, ui, &rows) {
                            acts.push(Act::SelectPlace(v));
                        }
                    }
                }
            }
        });
        if preview_w > 0.0 {
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(preview_w);
                preview_pane(app, ui, &mut acts, false);
            });
        }
    });
    quick_look(app, ui.ctx(), &mut acts);
    delete_dialog(app, ui.ctx());
    export_dialog(app, ui.ctx());
    fz_send_dialog(app, ui.ctx());
    super::map::dialog(app, ui.ctx());
    for a in acts {
        apply(app, a, &order);
    }
}

fn toolbar(app: &mut App, ui: &mut egui::Ui, rows: &[usize]) {
    let t = app.t.clone();
    let total = app.dumps.lib.entries.len();
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut app.dumps.query).hint_text(format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("lib-search-hint"))).desired_width((ui.available_width() - 840.0).clamp(180.0, 320.0))).on_hover_text("Ctrl+F"); // i18n-ok: atajo
        if std::mem::take(&mut app.dumps.focus_search) {
            r.request_focus();
        }
        if !app.dumps.query.is_empty() {
            ui.label(RichText::new(tr!("lib-n-of-m", n = rows.len(), m = total)).small().color(t.muted));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            options_menu(app, ui);
            super::backup::menu(app, ui);
            super::sync::menu(app, ui);
            let p = &mut app.settings.library;
            let mut changed = false;
            for (v, icon, key) in [(View::Map, ic::MAP_TRIFOLD, "lib-view-map"), (View::Tree, ic::TREE_STRUCTURE, "lib-view-tree"), (View::Kanban, ic::KANBAN, "lib-view-kanban"), (View::Grid, ic::SQUARES_FOUR, "lib-view-grid"), (View::Table, ic::TABLE, "lib-view-table"), (View::List, ic::LIST, "lib-view-list")] {
                changed |= ui.selectable_value(&mut p.view, v, icon).on_hover_text(tr!(key)).changed();
            }
            if changed {
                app.settings.save();
            }
            ui.separator();
            if ui.add_enabled(!crate::filedlg::is_open_keyed("dumps-import"), egui::Button::new(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("import")))).on_hover_text(tr!("lib-import-tip")).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "dumps-import", crate::filedlg::Pick::OpenMany, rfd::FileDialog::new());
            }
            if ui.button(format!("{}  {}", ic::LINK, tr!("sh-import-menu"))).on_hover_text(tr!("sh-import-tip")).clicked() {
                super::share::open_import(app, None);
            }
        });
    });
}

fn options_menu(app: &mut App, ui: &mut egui::Ui) {
    let mut changed = false;
    ui.menu_button(format!("{}  {}", ic::SLIDERS_HORIZONTAL, tr!("lib-options")), |ui| {
        let p = &mut app.settings.library;
        ui.label(RichText::new(tr!("lib-sort-by")).small());
        for k in SortKey::ALL {
            changed |= ui.radio_value(&mut p.sort, k, tr!(k.key())).changed();
        }
        changed |= ui.checkbox(&mut p.desc, tr!("lib-desc")).changed();
        changed |= ui.checkbox(&mut p.pin_favs, tr!("lib-pin-favs")).changed();
        ui.separator();
        ui.label(RichText::new(tr!("lib-group-by")).small());
        for g in GroupBy::ALL {
            changed |= ui.radio_value(&mut p.group, g, tr!(g.key())).changed();
        }
        ui.separator();
        ui.label(RichText::new(tr!("lib-density")).small());
        changed |= ui.radio_value(&mut p.compact, false, tr!("lib-density-comfy")).changed();
        changed |= ui.radio_value(&mut p.compact, true, tr!("lib-density-compact")).changed();
        if p.view == View::Grid {
            ui.separator();
            ui.label(RichText::new(tr!("lib-tile")).small());
            ui.horizontal(|ui| {
                for (v, l) in [(0u8, "S"), (1, "M"), (2, "L")] {
                    changed |= ui.selectable_value(&mut p.tile, v, l).changed();
                }
            });
        }
        if p.view == View::Table {
            ui.separator();
            ui.label(RichText::new(tr!("lib-columns")).small());
            for (k, label, _) in lib::COLUMNS.iter().filter(|c| c.2) {
                let mut on = !p.hidden_cols.iter().any(|c| c == k);
                if ui.checkbox(&mut on, tr!(label)).changed() {
                    if on {
                        p.hidden_cols.retain(|c| c != k);
                    } else {
                        p.hidden_cols.push(k.to_string());
                    }
                    changed = true;
                }
            }
        }
    });
    if changed {
        app.settings.save();
    }
}

fn import_report(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        w::subheading(ui, &t, &tr!("import-result"));
        if ui.small_button(tr!("close")).clicked() {
            app.dumps.import_report.clear();
        }
    });
    egui::ScrollArea::vertical().id_salt("imp-rep").max_height(120.0).show(ui, |ui| {
        for (f, m, ok) in &app.dumps.import_report {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if *ok { ic::CHECK_CIRCLE } else { ic::X_CIRCLE }).color(if *ok { t.success } else { t.warning }));
                ui.label(RichText::new(f).monospace());
                ui.label(RichText::new(m).color(t.muted));
            });
        }
    });
    ui.add_space(8.0);
}

/// Barra de acciones sobre la selección.
fn bulk_bar(app: &mut App, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let sel: Vec<PathBuf> = app.dumps.sel.iter().cloned().collect();
    let n = sel.len();
    let fill = blend(t.surface, t.accent, 0.06);
    egui::Frame::new().fill(fill).corner_radius(t.small_radius()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("lib-selected", n = n)).strong().color(t.text));
            ui.separator();
            egui::ComboBox::from_id_salt("fmt").selected_text(format!(".{}", app.dumps.format.ext())).show_ui(ui, |ui| {
                for f in Format::ALL {
                    ui.selectable_value(&mut app.dumps.format, f, format!(".{}  {}", f.ext(), tr!(f.key()))).on_hover_text(tr!(&format!("{}-desc", f.key())));
                }
            });
            if ui.button(format!("{}  {}", ic::EXPORT, tr!("export-n", n = n))).on_hover_text(tr!("lib-export-tip")).clicked() {
                acts.push(Act::Export(sel.clone()));
            }
            if n == 2 && ui.button(format!("{}  {}", ic::ARROWS_LEFT_RIGHT, tr!("cmp-button"))).on_hover_text(tr!("cmp-button-tip")).clicked() {
                acts.push(Act::Compare(sel[0].clone(), sel[1].clone()));
            }
            ui.menu_button(format!("{}  {}", ic::FOLDER, tr!("lib-move-to")), |ui| {
                let root = root();
                if ui.button(tr!("lib-root")).clicked() {
                    acts.push(Act::Move(sel.clone(), PathBuf::new()));
                    ui.close();
                }
                for (f, _) in lib::folder_counts(&app.dumps.lib.entries, &root) {
                    if ui.button(f.to_string_lossy()).clicked() {
                        acts.push(Act::Move(sel.clone(), f.clone()));
                        ui.close();
                    }
                }
            });
            ui.menu_button(format!("{}  {}", ic::TAG, tr!("lib-tags")), |ui| {
                tag_editor(app, ui, &sel, acts);
            });
            if ui.button(format!("{}  {}", ic::MAP_PIN, tr!("loc-menu"))).on_hover_text(tr!("loc-menu-tip")).clicked() {
                acts.push(Act::EditLocation(sel.clone()));
            }
            if ui.add_enabled(super::nas_share::ready(app), egui::Button::new(format!("{}  {}", ic::LINK, tr!("dsm-menu")))).on_hover_text(tr!("dsm-menu-tip")).on_disabled_hover_text(tr!("dsm-not-ready")).clicked() {
                acts.push(Act::NasShare(sel.clone()));
            }
            let all_fav = sel.iter().all(|p| app.dumps.lib.entries.iter().any(|e| e.path == *p && e.fav));
            if ui.button(format!("{}  {}", ic::STAR, if all_fav { tr!("lib-unfav") } else { tr!("lib-fav") })).clicked() {
                acts.push(Act::Fav(sel.clone(), !all_fav));
            }
            if ui.button(RichText::new(format!("{}  {}", ic::TRASH, tr!("delete"))).color(t.danger)).clicked() {
                acts.push(Act::Delete(sel.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(tr!("lib-deselect")).clicked() {
                    app.dumps.sel.clear();
                }
            });
        });
    });
    if app.dumps.format == Format::Flipper {
        ui.label(RichText::new(tr!("export-no-flipper-note")).small().color(t.muted));
    }
}

/// Añadir y quitar etiquetas (con autocompletado de las que ya existen).
fn tag_editor(app: &mut App, ui: &mut egui::Ui, paths: &[PathBuf], acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let current: Vec<String> = {
        let mut v: Vec<String> = app.dumps.lib.entries.iter().filter(|e| paths.contains(&e.path)).flat_map(|e| e.tags.clone()).collect();
        v.sort();
        v.dedup();
        v
    };
    if !current.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for tag in &current {
                if ui.small_button(format!("{tag}  {}", ic::X)).on_hover_text(tr!("lib-tag-remove")).clicked() {
                    acts.push(Act::RemoveTag(paths.to_vec(), tag.clone()));
                }
            }
        });
    }
    let r = ui.add(egui::TextEdit::singleline(&mut app.dumps.tag_input).hint_text(tr!("lib-tag-add")).desired_width(180.0));
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        acts.push(Act::AddTag(paths.to_vec(), app.dumps.tag_input.clone()));
    }
    let q = app.dumps.tag_input.trim().to_lowercase();
    let sugg: Vec<String> = app.dumps.lib.all_tags().into_iter().filter(|x| !current.contains(x) && (q.is_empty() || x.to_lowercase().contains(&q))).take(8).collect();
    if !sugg.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for s in sugg {
                if ui.add(egui::Button::new(RichText::new(&s).small().color(t.muted)).frame(false)).clicked() {
                    acts.push(Act::AddTag(paths.to_vec(), s));
                }
            }
        });
    }
}

/// Aviso de borrado con "Deshacer" mientras los ficheros están apartados.
fn pending_bar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(p) = &app.dumps.pending else { return };
    let n = p.entries.len();
    let mut undo = false;
    let mut now = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  {}", ic::TRASH, tr!("lib-deleted-n", n = n))).color(t.text));
        undo = ui.button(format!("{}  {}", ic::ARROW_COUNTER_CLOCKWISE, tr!("lib-undo"))).clicked();
        now = ui.small_button(tr!("close")).clicked();
    });
    ui.add_space(6.0);
    if undo && let Some(p) = app.dumps.pending.take() {
        match lib::restore(&p.items) {
            Ok(()) => {
                for e in p.entries {
                    app.dumps.lib.note(crate::activity::Kind::Restored, &lib::display_name(&e));
                    app.dumps.lib.add(e);
                }
                app.dumps.lib.save();
                app.toast(tr!("lib-restored", n = n), ToastKind::Ok);
            }
            Err(e) => app.toast(e.to_string(), ToastKind::Error),
        }
    } else if now {
        finalize_pending(app);
    }
}

fn keyboard(app: &mut App, ui: &mut egui::Ui, order: &[PathBuf], acts: &mut Vec<Act>) {
    if ui.ctx().memory(|m| m.focused().is_some()) || app.dumps.renaming.is_some() || order.is_empty() || app.confirm.is_some() {
        return;
    }
    let (up, down, space, del, f2, enter, all, esc, mods) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowLeft),
            i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowRight),
            i.key_pressed(egui::Key::Space),
            i.key_pressed(egui::Key::Delete),
            i.key_pressed(egui::Key::F2),
            i.key_pressed(egui::Key::Enter),
            i.modifiers.command && i.key_pressed(egui::Key::A),
            i.key_pressed(egui::Key::Escape),
            i.modifiers,
        )
    });
    // El árbol lleva su propia navegación (flechas e Intro).
    let tree = app.settings.library.view == View::Tree;
    let (up, down, enter) = if tree { (false, false, false) } else { (up, down, enter) };
    let cur = app.dumps.focus.as_ref().and_then(|f| order.iter().position(|x| x == f));
    if up || down {
        let next = match cur {
            None => 0,
            Some(i) if up => i.saturating_sub(1),
            Some(i) => (i + 1).min(order.len() - 1),
        };
        acts.push(Act::Click(order[next].clone(), egui::Modifiers { shift: mods.shift, ..Default::default() }));
    }
    if all {
        acts.push(Act::SelectAll(order.to_vec()));
    }
    if space && app.dumps.focus.is_some() {
        app.dumps.quick_look = !app.dumps.quick_look;
    }
    if esc {
        app.dumps.quick_look = false;
    }
    if let Some(f) = app.dumps.focus.clone() {
        if f2 {
            acts.push(Act::StartRename(f.clone()));
        }
        if enter {
            acts.push(Act::Open(f));
        }
    }
    if del && !app.dumps.sel.is_empty() {
        acts.push(Act::Delete(app.dumps.sel.iter().cloned().collect()));
    }
}

/// Columna izquierda: todos, favoritos, carpetas, etiquetas y duplicados.
fn nav(app: &mut App, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let root = root();
    let entries = &app.dumps.lib.entries;
    let favs = entries.iter().filter(|e| e.fav).count();
    let mut items: Vec<(Scope, String, String, usize)> = vec![(Scope::All, ic::ARCHIVE.into(), tr!("lib-all"), entries.len()), (Scope::Favs, ic::STAR.into(), tr!("lib-favs"), favs)];
    let fz_files = app.dumps.fz.items.iter().filter(|i| !i.dir && !i.name.starts_with('.')).count();
    items.push((Scope::Flipper, ic::USB.into(), tr!("fz-title"), fz_files));
    items.push((Scope::Activity, ic::CALENDAR_BLANK.into(), tr!("act-title"), app.dumps.lib.log.len()));
    items.push((Scope::Stats, ic::CHART_BAR.into(), tr!("st-title"), entries.len()));
    for (f, n) in lib::folder_counts(entries, &root) {
        let depth = f.components().count().saturating_sub(1);
        let label = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        items.push((Scope::Folder(f), format!("{}{}", "   ".repeat(depth), ic::FOLDER), label, n));
    }
    let mut set = None;
    for (scope, icon, label, n) in items {
        let selected = app.dumps.scope == scope;
        let text = RichText::new(format!("{icon}  {label}")).color(if selected { t.text } else { blend(t.muted, t.text, 0.45) });
        let r = ui
            .horizontal(|ui| {
                let r = ui.selectable_label(selected, text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(n.to_string()).small().color(t.muted)));
                r
            })
            .inner;
        // Soltar volcados sobre una carpeta los mueve allí; sobre Favoritos, los marca.
        if let Some(ps) = r.dnd_release_payload::<Vec<PathBuf>>() {
            match &scope {
                Scope::Folder(f) => acts.push(Act::Move((*ps).clone(), f.clone())),
                Scope::All => acts.push(Act::Move((*ps).clone(), PathBuf::new())),
                Scope::Favs => acts.push(Act::Fav((*ps).clone(), true)),
                _ => {}
            }
        }
        if r.clicked() {
            set = Some(scope.clone());
        }
        if let Scope::Folder(f) = &scope {
            r.context_menu(|ui| {
                if ui.button(tr!("lib-folder-delete")).on_hover_text(tr!("lib-folder-delete-tip")).clicked() {
                    let p = root.join(f);
                    if lib::confined(&p, &root) && std::fs::remove_dir(&p).is_err() {
                        app.toast(tr!("lib-folder-not-empty"), ToastKind::Info);
                    }
                    ui.close();
                }
            });
        }
    }
    if let Some(s) = set {
        app.dumps.scope = s;
    }
    // Carpeta nueva (dentro de la carpeta elegida, o en la raíz).
    match app.dumps.new_folder.clone() {
        None => {
            if ui.add(egui::Button::new(RichText::new(format!("{}  {}", ic::FOLDER_PLUS, tr!("lib-new-folder"))).small().color(t.muted)).frame(false)).clicked() {
                app.dumps.new_folder = Some((String::new(), None));
            }
        }
        Some((mut name, err)) => {
            let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text(tr!("lib-folder-name")).desired_width(160.0));
            r.request_focus();
            if let Some(k) = err {
                ui.label(RichText::new(tr!(k)).small().color(t.danger));
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if esc {
                app.dumps.new_folder = None;
            } else if enter {
                let parent = if let Scope::Folder(f) = &app.dumps.scope { root.join(f) } else { root.clone() };
                match lib::validate_name(&name) {
                    Ok(n) if parent.join(&n).exists() => app.dumps.new_folder = Some((name, Some("lib-name-taken"))),
                    Ok(n) => {
                        let _ = std::fs::create_dir_all(parent.join(&n));
                        app.dumps.new_folder = None;
                    }
                    Err(k) => app.dumps.new_folder = Some((name, Some(k))),
                }
            } else {
                app.dumps.new_folder = Some((name, err));
            }
        }
    }
    let tags = app.dumps.lib.all_tags();
    if !tags.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new(tr!("lib-tags")).small().color(t.muted));
        ui.horizontal_wrapped(|ui| {
            for tag in tags {
                let on = app.dumps.scope == Scope::Tag(tag.clone());
                if ui.selectable_label(on, RichText::new(format!("● {tag}")).small().color(if on { t.text } else { tag_color(&t, &tag) })).clicked() {
                    app.dumps.scope = if on { Scope::All } else { Scope::Tag(tag.clone()) };
                }
            }
        });
    }
    ui.add_space(12.0);
    let on = app.dumps.scope == Scope::Dups;
    if ui.selectable_label(on, RichText::new(format!("{}  {}", ic::COPY, tr!("lib-dups"))).small()).on_hover_text(tr!("lib-dups-tip")).clicked() {
        if !on {
            app.dumps.lib.ensure_hashes();
            app.dumps.lib.save();
        }
        app.dumps.scope = if on { Scope::All } else { Scope::Dups };
    }
}

fn empty_state(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    if app.dumps.lib.entries.is_empty() {
        w::empty(ui, &t, ic::ARCHIVE, &tr!("dumps-empty"), &tr!("dumps-empty-hint"));
        return;
    }
    w::empty(ui, &t, ic::MAGNIFYING_GLASS, &tr!("lib-no-match"), "");
    ui.vertical_centered(|ui| {
        if ui.button(tr!("gl-clear")).clicked() {
            app.dumps.query.clear();
            app.dumps.scope = Scope::All;
        }
    });
}

/// Agrupa las filas según la preferencia; un solo grupo sin cabecera si no hay agrupación.
fn groups(app: &App, rows: &[usize]) -> Vec<(String, Vec<usize>)> {
    let g = app.settings.library.group;
    lib::group_rows(&app.dumps.lib.entries, rows, g, &root(), crate::builds::now_secs(), crate::platform::utc_offset())
}

fn group_title(app: &App, key: &str) -> String {
    match app.settings.library.group {
        GroupBy::Date => {
            let g = [lib::DateGroup::Today, lib::DateGroup::Yesterday, lib::DateGroup::ThisWeek, lib::DateGroup::Earlier];
            key.parse::<usize>().ok().and_then(|i| g.get(i)).map(|g| tr!(g.key())).unwrap_or_default()
        }
        GroupBy::Folder if key.is_empty() => tr!("lib-root"),
        GroupBy::Tag if key.is_empty() => tr!("lib-no-tag"),
        GroupBy::Uid if key.is_empty() => tr!("lib-no-uid"),
        _ => key.to_string(),
    }
}

/// Cabecera de grupo plegable con su cuenta. Devuelve si está desplegado.
fn group_header(app: &mut App, ui: &mut egui::Ui, key: &str, n: usize) -> bool {
    if app.settings.library.group == GroupBy::None {
        return true;
    }
    let t = app.t.clone();
    let open = !app.dumps.collapsed.contains(key);
    let caret = if open { ic::CARET_DOWN } else { ic::CARET_RIGHT };
    let r = ui.add(egui::Label::new(RichText::new(format!("{caret}  {}  {n}", group_title(app, key))).small().strong().color(t.muted)).sense(egui::Sense::click()));
    if r.clicked() {
        if open {
            app.dumps.collapsed.insert(key.to_string());
        } else {
            app.dumps.collapsed.remove(key);
        }
    }
    ui.add_space(2.0);
    open
}

/// Estrella de favorito (en color si lo es).
fn star(ui: &mut egui::Ui, t: &Tokens, on: bool) -> egui::Response {
    let col = if on { t.warning } else { blend(t.muted, t.surface, 0.4) };
    ui.add(egui::Button::new(RichText::new(ic::STAR).color(col)).frame(false)).on_hover_text(if on { tr!("lib-unfav") } else { tr!("lib-fav") })
}

/// Clic de fila: selección con Ctrl/Mayús, doble clic abre, arrastre a carpetas, menú contextual.
fn row_interact(app: &App, r: &egui::Response, e: &Entry, acts: &mut Vec<Act>) {
    if r.double_clicked() {
        acts.push(Act::Open(e.path.clone()));
    } else if r.clicked() {
        acts.push(Act::Click(e.path.clone(), r.ctx.input(|i| i.modifiers)));
    }
    if r.drag_started() {
        let ps: Vec<PathBuf> = if app.dumps.sel.contains(&e.path) { app.dumps.sel.iter().cloned().collect() } else { vec![e.path.clone()] };
        r.dnd_set_drag_payload(ps);
    }
    r.context_menu(|ui| context_menu(app, ui, e, acts));
}

fn context_menu(app: &App, ui: &mut egui::Ui, e: &Entry, acts: &mut Vec<Act>) {
    let p = e.path.clone();
    let targets: Vec<PathBuf> = if app.dumps.sel.contains(&p) && app.dumps.sel.len() > 1 { app.dumps.sel.iter().cloned().collect() } else { vec![p.clone()] };
    let mfc = e.kind == Kind::MifareClassic;
    if mfc && ui.button(tr!("lib-open-editor")).clicked() {
        acts.push(Act::Open(p.clone()));
        ui.close();
    }
    if mfc && ui.button(tr!("lib-clone")).clicked() {
        acts.push(Act::Clone(p.clone()));
        ui.close();
    }
    if mfc && ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(tr!("emulate"))).clicked() {
        acts.push(Act::Emulate(p.clone()));
        ui.close();
    }
    if mfc {
        ui.separator();
    }
    if ui.button(tr!("lib-rename")).clicked() {
        acts.push(Act::StartRename(p.clone()));
        ui.close();
    }
    if ui.button(tr!("lib-duplicate")).clicked() {
        acts.push(Act::Duplicate(p.clone()));
        ui.close();
    }
    if ui.button(if e.fav { tr!("lib-unfav") } else { tr!("lib-fav") }).clicked() {
        acts.push(Act::Fav(targets.clone(), !e.fav));
        ui.close();
    }
    if ui.button(tr!("lib-export-one")).clicked() {
        acts.push(Act::Export(targets.clone()));
        ui.close();
    }
    if ui.button(format!("{}  {}", ic::PRINTER, tr!("print"))).on_hover_text(tr!("print-tip")).clicked() {
        acts.push(Act::Print(targets.clone()));
        ui.close();
    }
    if ui.button(format!("{}  {}", ic::SHARE_NETWORK, tr!("sh-share"))).clicked() {
        acts.push(Act::Share(p.clone()));
        ui.close();
    }
    if ui.add_enabled(super::nas_share::ready(app), egui::Button::new(format!("{}  {}", ic::LINK, tr!("dsm-menu")))).on_hover_text(tr!("dsm-menu-tip")).on_disabled_hover_text(tr!("dsm-not-ready")).clicked() {
        acts.push(Act::NasShare(targets.clone()));
        ui.close();
    }
    if ui.button(tr!("lib-reveal")).clicked() {
        acts.push(Act::Reveal(p.clone()));
        ui.close();
    }
    if ui.button(format!("{}  {}", ic::MAP_PIN, tr!("loc-menu"))).on_hover_text(tr!("loc-menu-tip")).clicked() {
        acts.push(Act::EditLocation(targets.clone()));
        ui.close();
    }
    ui.menu_button(tr!("lib-col-status"), |ui| {
        for st in Status::ALL {
            if ui.radio(e.status == st, tr!(st.key())).clicked() {
                acts.push(Act::SetStatus(targets.clone(), st));
                ui.close();
            }
        }
    });
    ui.separator();
    if ui.button(RichText::new(tr!("delete")).color(app.t.danger)).clicked() {
        acts.push(Act::Delete(targets));
        ui.close();
    }
}

/// Nombre (o el campo de renombrar si está activo).
fn name_cell(app: &mut App, ui: &mut egui::Ui, e: &Entry, size: f32, acts: &mut Vec<Act>) {
    let t = app.t.clone();
    if let Some((p, mut txt, err)) = app.dumps.renaming.clone()
        && p == e.path
    {
        let r = ui.add(egui::TextEdit::singleline(&mut txt).desired_width(220.0));
        r.request_focus();
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            app.dumps.renaming = None;
        } else {
            if enter {
                acts.push(Act::Rename(p.clone(), txt.clone()));
            }
            app.dumps.renaming = Some((p, txt, err));
        }
        if let Some(k) = err {
            ui.label(RichText::new(tr!(k)).small().color(t.danger));
        }
        return;
    }
    let name = lib::display_name(e);
    let r = ui.add(egui::Label::new(hl(&t, &name, &app.dumps.query, t.text, false, size)).truncate().sense(egui::Sense::click()));
    let r = r.on_hover_text(crate::platform::shown(&e.path.display().to_string()));
    row_interact(app, &r, e, acts);
}

fn tag_chips(ui: &mut egui::Ui, t: &Tokens, tags: &[String], dots: bool) {
    for tag in tags.iter().take(4) {
        if dots {
            ui.label(RichText::new("●").small().color(tag_color(t, tag))).on_hover_text(tag);
        } else {
            ui.label(RichText::new(tag).small().color(blend(t.muted, t.text, 0.3)).background_color(blend(t.surface, t.text, 0.06)));
        }
    }
}

/// Color estable y discreto por etiqueta.
fn tag_color(t: &Tokens, tag: &str) -> egui::Color32 {
    let pal = [t.hex_key_a, t.hex_key_b, t.hex_uid, t.hex_access, t.hex_modified, t.secondary];
    pal[(lib::fnv64(tag.to_lowercase().as_bytes()) % pal.len() as u64) as usize]
}

/// Alto de fila de la lista según densidad.
pub fn lib_row_h(compact: bool) -> f32 {
    if compact { 22.0 } else { 48.0 }
}

/// Vista de lista (cómoda: dos líneas; compacta: una línea de 22 px).
fn list(app: &mut App, ui: &mut egui::Ui, rows: &[usize], acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let compact = app.settings.library.compact;
    let h = lib_row_h(compact);
    egui::ScrollArea::vertical().id_salt("lib-list").auto_shrink(false).show(ui, |ui| {
        for (key, g) in groups(app, rows) {
            if !group_header(app, ui, &key, g.len()) {
                continue;
            }
            for i in g {
                let e = app.dumps.lib.entries[i].clone();
                let selected = app.dumps.sel.contains(&e.path);
                let focused = app.dumps.focus.as_ref() == Some(&e.path);
                let fresh = app.dumps.fresh.contains(&e.path);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click_and_drag());
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, t.small_radius(), t.accent_soft);
                } else if fresh {
                    p.rect_filled(rect, t.small_radius(), blend(t.bg, t.success, 0.10));
                } else if resp.hovered() {
                    p.rect_filled(rect, t.small_radius(), blend(t.bg, t.text, 0.04));
                }
                if focused && !selected {
                    p.rect_stroke(rect, t.small_radius(), egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                }
                row_interact(app, &resp, &e, acts);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6.0, if compact { 0.0 } else { 4.0 }))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let ui = &mut child;
                if star(ui, &t, e.fav).clicked() {
                    acts.push(Act::Fav(vec![e.path.clone()], !e.fav));
                }
                if compact {
                    // Columnas fijas en proporción al ancho de la fila: nada se pisa.
                    let inner = ui.available_rect_before_wrap();
                    let mut x = inner.left();
                    for (k, f) in [0.40f32, 0.22, 0.16, 0.22].into_iter().enumerate() {
                        let r = egui::Rect::from_min_size(egui::pos2(x, inner.top()), egui::vec2(inner.width() * f - 8.0, inner.height()));
                        x += inner.width() * f;
                        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                        c.set_clip_rect(r.intersect(ui.clip_rect()));
                        match k {
                            0 => name_cell(app, &mut c, &e, 13.0, acts),
                            1 => {
                                c.add(egui::Label::new(RichText::new(&e.card).small().color(t.muted)).truncate());
                            }
                            2 => {
                                c.label(hl(&t, e.uid.as_deref().unwrap_or(""), &app.dumps.query, t.hex_uid, true, 12.0));
                            }
                            _ => {
                                c.label(RichText::new(human(e.created)).small().color(t.muted));
                                tag_chips(&mut c, &t, &e.tags, true);
                            }
                        }
                    }
                } else {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.set_width((ui.available_width() - 90.0).max(200.0));
                        name_cell(app, ui, &e, 14.5, acts);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.label(RichText::new(&e.card).small().color(t.muted));
                            if let Some(u) = e.uid.as_deref() {
                                ui.label(hl(&t, u, &app.dumps.query, t.hex_uid, true, 12.0));
                            }
                            ui.label(RichText::new(human(e.created)).small().color(t.muted));
                            tag_chips(ui, &t, &e.tags, false);
                        });
                    });
                    if (resp.hovered() || selected) && e.kind == Kind::MifareClassic {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(tr!("open")).clicked() {
                                acts.push(Act::Open(e.path.clone()));
                            }
                        });
                    }
                }
            }
            ui.add_space(6.0);
        }
    });
}

/// Vista de tabla con columnas ordenables, ocultables y redimensionables.
fn table(app: &mut App, ui: &mut egui::Ui, rows: &[usize], acts: &mut Vec<Act>) {
    use egui_extras::{Column, TableBuilder};
    let t = app.t.clone();
    let cols: Vec<(&str, &str)> = lib::COLUMNS.iter().filter(|c| !app.settings.library.hidden_cols.iter().any(|h| h == c.0)).map(|c| (c.0, c.1)).collect();
    let (exact, same) = app.dumps.lib.duplicates();
    let dup: HashSet<usize> = exact.iter().chain(same.iter()).flatten().copied().collect();
    let mut flat: Vec<(Option<(String, usize)>, usize)> = Vec::new();
    for (k, g) in groups(app, rows) {
        if app.settings.library.group != GroupBy::None {
            flat.push((Some((k.clone(), g.len())), usize::MAX));
            if app.dumps.collapsed.contains(&k) {
                continue;
            }
        }
        flat.extend(g.into_iter().map(|i| (None, i)));
    }
    let h = if app.settings.library.compact { 22.0 } else { 30.0 };
    let mut tb = TableBuilder::new(ui).striped(false).resizable(true).sense(egui::Sense::click_and_drag()).cell_layout(egui::Layout::left_to_right(egui::Align::Center));
    for (k, _) in &cols {
        tb = tb.column(match *k {
            "fav" => Column::exact(24.0),
            "name" => Column::initial(220.0).at_least(120.0).clip(true),
            "uid" => Column::initial(110.0).clip(true),
            "size" | "keys" | "dup" => Column::initial(64.0),
            _ => Column::initial(120.0).clip(true),
        });
    }
    let mut sort_click = None;
    let mut toggle_group = None;
    tb.header(24.0, |mut header| {
        for (k, label) in &cols {
            header.col(|ui| {
                let s = lib::column_sort(k);
                let cur = s.is_some_and(|s| s == app.settings.library.sort);
                let arrow = if cur {
                    if app.settings.library.desc { ic::SORT_DESC } else { ic::SORT_ASC }
                } else {
                    ""
                };
                let txt = if *k == "fav" { ic::STAR.to_string() } else { format!("{} {arrow}", tr!(label)) };
                let r = ui.add(egui::Label::new(RichText::new(txt).small().color(t.muted)).sense(egui::Sense::click()));
                if r.clicked()
                    && let Some(s) = s
                {
                    sort_click = Some(s);
                }
            });
        }
    })
    .body(|body| {
        body.rows(h, flat.len(), |mut row| {
            let (grp, i) = flat[row.index()].clone();
            if let Some((k, n)) = grp {
                for (c, _) in cols.iter().enumerate() {
                    row.col(|ui| {
                        if c == 1 {
                            let caret = if app.dumps.collapsed.contains(&k) { ic::CARET_RIGHT } else { ic::CARET_DOWN };
                            if ui.add(egui::Label::new(RichText::new(format!("{caret}  {}  {n}", group_title(app, &k))).small().strong().color(t.muted)).sense(egui::Sense::click())).clicked() {
                                toggle_group = Some(k.clone());
                            }
                        }
                    });
                }
                return;
            }
            let e = app.dumps.lib.entries[i].clone();
            row.set_selected(app.dumps.sel.contains(&e.path));
            for (k, _) in &cols {
                row.col(|ui| match *k {
                    "fav" => {
                        if star(ui, &t, e.fav).clicked() {
                            acts.push(Act::Fav(vec![e.path.clone()], !e.fav));
                        }
                    }
                    "name" => name_cell(app, ui, &e, 13.5, acts),
                    "type" => {
                        let kind = if e.card.is_empty() { tr!(e.kind.key()) } else { e.card.clone() };
                        ui.label(RichText::new(kind).color(t.muted));
                    }
                    "uid" => {
                        ui.label(hl(&t, e.uid.as_deref().unwrap_or(""), &app.dumps.query, t.hex_uid, true, 12.5));
                    }
                    "size" => {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(size_text(e.size)).monospace().small().color(t.muted)));
                    }
                    "date" => {
                        ui.label(RichText::new(human(e.created)).small().color(t.muted));
                    }
                    "folder" => {
                        ui.label(RichText::new(lib::folder_of(&e, &root()).to_string_lossy()).small().color(t.muted));
                    }
                    "tags" => tag_chips(ui, &t, &e.tags, app.settings.library.compact),
                    "source" => {
                        ui.label(RichText::new(tr!(source_key(e.source))).small().color(t.muted));
                    }
                    "keys" => {
                        let txt = if e.kind == Kind::MifareClassic { app.dumps.preview(&e.path).facts.iter().find(|f| f.0 == "pv-keys").map(|f| f.1.clone()).unwrap_or_default() } else { String::new() };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(txt).monospace().small().color(t.muted)));
                    }
                    "status" => {
                        ui.label(RichText::new(format!("● {}", tr!(e.status.key()))).small().color(status_color(&t, e.status)));
                    }
                    "dup" if dup.contains(&i) => {
                        ui.label(RichText::new(ic::COPY).color(t.warning)).on_hover_text(tr!("lib-dups"));
                    }
                    _ => {}
                });
            }
            let r = row.response();
            row_interact(app, &r, &e, acts);
        });
    });
    if let Some(k) = toggle_group
        && !app.dumps.collapsed.remove(&k)
    {
        app.dumps.collapsed.insert(k);
    }
    if let Some(s) = sort_click {
        let p = &mut app.settings.library;
        if p.sort == s {
            p.desc = !p.desc;
        } else {
            p.sort = s;
        }
        app.settings.save();
    }
}

/// Color del punto de cada estado.
fn status_color(t: &Tokens, s: Status) -> egui::Color32 {
    match s {
        Status::Analyze => t.muted,
        Status::NeedKeys => t.warning,
        Status::Ready => t.accent,
        Status::Cloned => t.success,
    }
}

/// Título de una columna del tablero.
fn kanban_title(by: KanbanBy, key: &str) -> String {
    match by {
        KanbanBy::Status => Status::from_id(key).map(|s| tr!(s.key())).unwrap_or_default(),
        KanbanBy::Tag if key.is_empty() => tr!("lib-no-tag"),
        KanbanBy::Folder if key.is_empty() => tr!("lib-root"),
        _ => key.to_string(),
    }
}

/// Tablero Kanban: columnas por estado, etiqueta o carpeta; arrastrar una
/// tarjeta a otra columna cambia el estado, la etiqueta o la carpeta.
fn kanban(app: &mut App, ui: &mut egui::Ui, rows: &[usize], acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let root = root();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lib-kanban-by")).small().color(t.muted));
        let p = &mut app.settings.library;
        let mut changed = false;
        for (v, k) in [(KanbanBy::Status, "lib-col-status"), (KanbanBy::Tag, "lib-group-tag"), (KanbanBy::Folder, "lib-group-folder")] {
            changed |= ui.selectable_value(&mut p.kanban_by, v, tr!(k)).changed();
        }
        if changed {
            app.settings.save();
        }
    });
    ui.add_space(6.0);
    let by = app.settings.library.kanban_by;
    let tags = app.dumps.lib.all_tags();
    let folders: Vec<PathBuf> = lib::folder_counts(&app.dumps.lib.entries, &root).into_iter().map(|x| x.0).collect();
    let cols = lib::kanban_columns(&app.dumps.lib.entries, rows, by, &root, &tags, &folders);
    let col_w = 212.0;
    let col_h = (ui.available_height() - 18.0).max(200.0);
    egui::ScrollArea::horizontal().id_salt("lib-kanban-h").auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (key, ix) in &cols {
                let frame = egui::Frame::new().fill(blend(t.bg, t.text, 0.03)).stroke(egui::Stroke::new(1.0, blend(t.bg, t.border, 0.6))).corner_radius(t.small_radius()).inner_margin(8);
                let (_, payload) = ui.dnd_drop_zone::<Vec<PathBuf>, _>(frame, |ui| ui.vertical(|ui| {
                    ui.set_width(col_w - 16.0);
                    ui.set_height(col_h - 16.0);
                    ui.horizontal(|ui| {
                        let dot = match by {
                            KanbanBy::Status => Status::from_id(key).map(|s| status_color(&t, s)).unwrap_or(t.muted),
                            KanbanBy::Tag if !key.is_empty() => tag_color(&t, key),
                            _ => t.muted,
                        };
                        ui.label(RichText::new("●").small().color(dot));
                        ui.add(egui::Label::new(RichText::new(kanban_title(by, key)).strong().size(13.0).color(t.text)).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(ix.len().to_string()).small().color(t.muted)));
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt(("lib-kanban-col", key.as_str())).auto_shrink([true, false]).max_width(col_w - 16.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for &i in ix {
                            let e = app.dumps.lib.entries[i].clone();
                            kanban_card(app, ui, &t, &e, key, col_w - 16.0, acts);
                        }
                        if ix.is_empty() {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| ui.label(RichText::new(tr!("lib-kanban-empty")).small().color(blend(t.muted, t.bg, 0.3))));
                        }
                    });
                }));
                if let Some(ps) = payload {
                    let from = app.dumps.kanban_from.take().unwrap_or_default();
                    acts.push(Act::KanbanDrop((*ps).clone(), from, key.clone()));
                }
            }
        });
    });
}

/// Tarjeta compacta del tablero: nombre, tipo, UID y favorito.
fn kanban_card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, e: &Entry, col: &str, w_: f32, acts: &mut Vec<Act>) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w_, 54.0), egui::Sense::click_and_drag());
    let selected = app.dumps.sel.contains(&e.path);
    let p = ui.painter();
    let fill = if selected { t.accent_soft } else if resp.hovered() { blend(t.surface, t.text, 0.05) } else { t.surface };
    p.rect_filled(rect, t.small_radius(), fill);
    let stroke = if app.dumps.focus.as_ref() == Some(&e.path) { egui::Stroke::new(1.0, if selected { t.accent } else { t.border }) } else { egui::Stroke::new(1.0, blend(t.surface, t.border, 0.5)) };
    p.rect_stroke(rect, t.small_radius(), stroke, egui::StrokeKind::Inside);
    if resp.drag_started() {
        app.dumps.kanban_from = Some(col.to_string());
    }
    row_interact(app, &resp, e, acts);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(8.0, 5.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
    ui.spacing_mut().interact_size.y = 18.0;
    ui.spacing_mut().button_padding.y = 0.0;
    ui.horizontal(|ui| {
        if star(ui, t, e.fav).clicked() {
            acts.push(Act::Fav(vec![e.path.clone()], !e.fav));
        }
        ui.add(egui::Label::new(hl(t, &lib::display_name(e), &app.dumps.query, t.text, false, 13.5)).truncate().selectable(false));
    });
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(&e.card).small().color(t.muted)).truncate().selectable(false));
        if let Some(u) = e.uid.as_deref() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(hl(t, u, &app.dumps.query, t.hex_uid, true, 11.5)));
        }
    });
}

/// Vista de árbol Carpeta → tipo → UID → volcados, con cuentas, plegable y
/// con teclado (flechas para moverse y abrir/cerrar, Intro).
fn tree(app: &mut App, ui: &mut egui::Ui, rows: &[usize], acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let root = root();
    let nodes = lib::build_tree(&app.dumps.lib.entries, rows, &root);
    let mut flat = Vec::new();
    lib::flatten_tree(&nodes, &app.settings.library.tree_open, &mut flat);
    if flat.is_empty() {
        return;
    }
    // Teclado.
    let mut moved = false;
    let free = !(ui.ctx().memory(|m| m.focused().is_some()) || app.dumps.renaming.is_some() || app.confirm.is_some());
    if free {
        let (up, down, left, right, enter, mods) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Enter), i.modifiers));
        let leaf_key = app.dumps.focus.as_ref().map(|f| format!("d:{}", f.display()));
        let cur = app.dumps.tree_cur.as_ref().and_then(|k| flat.iter().position(|n| n.key == *k)).or_else(|| leaf_key.and_then(|k| flat.iter().position(|n| n.key == k)));
        let mut go: Option<usize> = None;
        let mut toggle: Option<(String, bool)> = None;
        match cur {
            None if up || down => go = Some(0),
            Some(c) => {
                let n = flat[c];
                let open = app.settings.library.tree_open.contains(&n.key);
                if up {
                    go = Some(c.saturating_sub(1));
                } else if down {
                    go = Some((c + 1).min(flat.len() - 1));
                } else if right && !n.children.is_empty() {
                    if open { go = Some((c + 1).min(flat.len() - 1)) } else { toggle = Some((n.key.clone(), true)) }
                } else if left {
                    if open && !n.children.is_empty() {
                        toggle = Some((n.key.clone(), false));
                    } else if let Some(par) = flat[..c].iter().rposition(|x| x.level < n.level) {
                        go = Some(par);
                    }
                } else if enter {
                    match n.row {
                        Some(r) => acts.push(Act::Open(app.dumps.lib.entries[r].path.clone())),
                        None => toggle = Some((n.key.clone(), !open)),
                    }
                }
            }
            None => {}
        }
        if let Some(g) = go {
            let n = flat[g];
            app.dumps.tree_cur = Some(n.key.clone());
            if let Some(r) = n.row {
                acts.push(Act::Click(app.dumps.lib.entries[r].path.clone(), egui::Modifiers { shift: mods.shift, ..Default::default() }));
            }
            moved = true;
        }
        if let Some((k, on)) = toggle {
            tree_toggle(app, &k, on);
        }
    }
    let flat: Vec<lib::TreeNode> = flat.into_iter().map(|n| lib::TreeNode { children: vec![], ..n.clone() }).collect();
    let has_kids: HashSet<String> = {
        let mut all = Vec::new();
        lib::flatten_tree(&nodes, &[], &mut all);
        all.iter().filter(|n| !n.children.is_empty()).map(|n| n.key.clone()).collect()
    };
    let row_h = 26.0;
    let mut toggle: Option<String> = None;
    egui::ScrollArea::vertical().id_salt("lib-tree").auto_shrink(false).show_rows(ui, row_h, flat.len(), |ui, range| {
        for n in &flat[range] {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click_and_drag());
            let is_cur = app.dumps.tree_cur.as_deref() == Some(n.key.as_str());
            let entry = n.row.map(|r| app.dumps.lib.entries[r].clone());
            let selected = entry.as_ref().is_some_and(|e| app.dumps.sel.contains(&e.path));
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, t.small_radius(), t.accent_soft);
            } else if resp.hovered() {
                p.rect_filled(rect, t.small_radius(), blend(t.bg, t.text, 0.04));
            }
            if is_cur {
                p.rect_stroke(rect, t.small_radius(), egui::Stroke::new(1.0, if selected { t.accent } else { t.border }), egui::StrokeKind::Inside);
                if moved {
                    ui.scroll_to_rect(rect, None);
                }
            }
            let x = rect.left() + 6.0 + n.level as f32 * 18.0;
            let cy = rect.center().y;
            let font = egui::FontId::proportional(13.0);
            let mut tx = x;
            if has_kids.contains(&n.key) {
                let open = app.settings.library.tree_open.contains(&n.key);
                p.text(egui::pos2(x, cy), egui::Align2::LEFT_CENTER, if open { ic::CARET_DOWN } else { ic::CARET_RIGHT }, egui::FontId::proportional(12.0), t.muted);
                tx += 16.0;
            }
            let (icon, icol, label, lcol, mono) = match n.level {
                0 => (ic::FOLDER, t.accent, if n.label.is_empty() { tr!("lib-root") } else { n.label.clone() }, t.text, false),
                1 => (ic::SIM_CARD, t.muted, n.label.clone(), t.text, false),
                2 => (ic::IDENTIFICATION_CARD, t.muted, if n.label.is_empty() { tr!("lib-no-uid") } else { n.label.clone() }, if n.label.is_empty() { t.muted } else { t.hex_uid }, !n.label.is_empty()),
                _ => (ic::FILE, entry.as_ref().map(|e| status_color(&t, e.status)).unwrap_or(t.muted), n.label.clone(), t.text, false),
            };
            p.text(egui::pos2(tx, cy), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(13.0), icol);
            let right = if n.row.is_none() {
                let r = p.text(egui::pos2(rect.right() - 8.0, cy), egui::Align2::RIGHT_CENTER, n.count.to_string(), egui::FontId::proportional(11.5), t.muted);
                r.left() - 8.0
            } else if let Some(e) = &entry {
                let r = p.text(egui::pos2(rect.right() - 8.0, cy), egui::Align2::RIGHT_CENTER, human(e.created), egui::FontId::proportional(11.5), t.muted);
                r.left() - 8.0
            } else {
                rect.right() - 8.0
            };
            let lx = tx + 20.0;
            let galley = ui.painter().layout(label, if mono { egui::FontId::monospace(12.5) } else { font }, lcol, f32::INFINITY);
            let clip = egui::Rect::from_min_max(egui::pos2(lx, rect.top()), egui::pos2(right.max(lx), rect.bottom()));
            ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(egui::pos2(lx, cy - galley.size().y / 2.0), galley, lcol);
            match &entry {
                Some(e) => {
                    if resp.clicked() || resp.double_clicked() {
                        app.dumps.tree_cur = Some(n.key.clone());
                    }
                    row_interact(app, &resp, e, acts);
                }
                None => {
                    if resp.clicked() {
                        app.dumps.tree_cur = Some(n.key.clone());
                        if resp.ctx.input(|i| i.modifiers.command) {
                            let src = find_node(&nodes, &n.key);
                            let mut rs = Vec::new();
                            if let Some(s) = src {
                                lib::tree_rows(s, &mut rs);
                            }
                            acts.push(Act::SelectAll(rs.into_iter().map(|r| app.dumps.lib.entries[r].path.clone()).collect()));
                        } else {
                            toggle = Some(n.key.clone());
                        }
                    }
                    // Soltar volcados en una carpeta del árbol los mueve allí.
                    if n.level == 0
                        && let Some(ps) = resp.dnd_release_payload::<Vec<PathBuf>>()
                    {
                        acts.push(Act::Move((*ps).clone(), PathBuf::from(&n.label)));
                    }
                }
            }
        }
    });
    if let Some(k) = toggle {
        let on = !app.settings.library.tree_open.contains(&k);
        tree_toggle(app, &k, on);
    }
}

fn find_node<'a>(nodes: &'a [lib::TreeNode], key: &str) -> Option<&'a lib::TreeNode> {
    nodes.iter().find_map(|n| if n.key == key { Some(n) } else { find_node(&n.children, key) })
}

/// Despliega o pliega un nodo del árbol y lo recuerda.
fn tree_toggle(app: &mut App, key: &str, open: bool) {
    let v = &mut app.settings.library.tree_open;
    v.retain(|k| k != key);
    if open {
        v.push(key.to_string());
        // Tope para que la preferencia no crezca sin fin.
        if v.len() > 500 {
            v.drain(..v.len() - 500);
        }
    }
    app.settings.save();
}

fn source_key(s: lib::Source) -> &'static str {
    match s {
        lib::Source::Proxmark => "lib-src-pm3",
        lib::Source::Flipper => "lib-src-flipper",
        lib::Source::Import => "lib-src-import",
    }
}

/// Lado de tesela según la preferencia S/M/L.
pub fn tile_side(pref: u8) -> f32 {
    [150.0, 190.0, 240.0][pref.min(2) as usize]
}

/// Cuadrícula de teselas virtualizada por filas; cada tesela lleva un resumen
/// visual que informa (mapa de sectores, identificador grande), no adorna.
fn grid(app: &mut App, ui: &mut egui::Ui, rows: &[usize], acts: &mut Vec<Act>) {
    let t = app.t.clone();
    let tile = tile_side(app.settings.library.tile);
    let gap = 12.0;
    let cols = lib::grid_columns(ui.available_width(), tile, gap);
    let items: Vec<usize> = groups(app, rows).into_iter().flat_map(|g| g.1).collect();
    let n_rows = items.len().div_ceil(cols);
    let row_h = tile * 0.86 + gap;
    egui::ScrollArea::vertical().id_salt("lib-grid").auto_shrink(false).show_rows(ui, row_h, n_rows, |ui, range| {
        for r in range {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for c in 0..cols {
                    let Some(&i) = items.get(r * cols + c) else { break };
                    let e = app.dumps.lib.entries[i].clone();
                    tile_ui(app, ui, &t, &e, tile, acts);
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    });
}

fn key_color(t: &Tokens, k: crate::preview::KeyState) -> egui::Color32 {
    use crate::preview::KeyState as K;
    match k {
        K::Unknown => blend(t.surface, t.danger, 0.5),
        K::Default => blend(t.surface, t.text, 0.15),
        K::Known => blend(t.surface, t.success, 0.55),
    }
}

fn tile_ui(app: &mut App, ui: &mut egui::Ui, t: &Tokens, e: &Entry, w_: f32, acts: &mut Vec<Act>) {
    let h = w_ * 0.86;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w_, h), egui::Sense::click_and_drag());
    let selected = app.dumps.sel.contains(&e.path);
    let p = ui.painter().clone();
    let fill = if selected { t.accent_soft } else if resp.hovered() { blend(t.surface, t.text, 0.05) } else { t.surface };
    p.rect_filled(rect, t.small_radius(), fill);
    if app.dumps.focus.as_ref() == Some(&e.path) {
        p.rect_stroke(rect, t.small_radius(), egui::Stroke::new(1.0, if selected { t.accent } else { t.border }), egui::StrokeKind::Inside);
    }
    row_interact(app, &resp, e, acts);
    let inner = rect.shrink(10.0);
    let vis = egui::Rect::from_min_size(inner.min, egui::vec2(inner.width(), inner.height() * 0.48));
    let pv = if e.kind == Kind::MifareClassic { Some(app.dumps.preview(&e.path)) } else { None };
    if let Some(pv) = pv.filter(|p| !p.sectors.is_empty()) {
        // Mapa de sectores: mitad izquierda clave A, derecha clave B.
        let n = pv.sectors.len();
        let per_row = if n <= 16 { 8 } else { 10 };
        let rows_n = n.div_ceil(per_row);
        let cw = vis.width() / per_row as f32;
        let ch = (vis.height() / rows_n as f32).min(cw);
        for (s, cell) in pv.sectors.iter().enumerate() {
            let x = vis.left() + (s % per_row) as f32 * cw;
            let y = vis.top() + (s / per_row) as f32 * ch;
            let r = egui::Rect::from_min_size(egui::pos2(x + 1.0, y + 1.0), egui::vec2(cw - 2.0, ch - 2.0));
            let (a, b) = r.split_left_right_at_fraction(0.5);
            p.rect_filled(a, 1.5, key_color(t, cell.a));
            p.rect_filled(b, 1.5, key_color(t, cell.b));
            if cell.values > 0 {
                p.circle_filled(r.center(), 1.8, t.text);
            }
        }
    } else {
        let id = e.uid.clone().unwrap_or_else(|| e.card.clone());
        p.text(vis.center(), egui::Align2::CENTER_CENTER, id, egui::FontId::monospace((w_ / 11.0).clamp(12.0, 20.0)), t.hex_uid);
    }
    let mut y = vis.bottom() + 8.0;
    let mut job = egui::text::LayoutJob::simple_singleline(lib::display_name(e), egui::FontId::proportional(13.0), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(inner.width() - 18.0);
    let galley = p.layout_job(job);
    let name_h = galley.size().y;
    p.galley(egui::pos2(inner.left(), y), galley, t.text);
    if e.fav {
        p.text(egui::pos2(inner.right(), y + 7.0), egui::Align2::RIGHT_CENTER, ic::STAR, egui::FontId::proportional(13.0), t.warning);
    }
    y += name_h + 2.0;
    let sub = format!("{}  {}", e.card, e.uid.as_deref().map(|u| u.chars().take(8).collect::<String>()).unwrap_or_default());
    p.text(egui::pos2(inner.left(), y + 7.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.5), t.muted);
    p.text(egui::pos2(inner.left(), inner.bottom() - 6.0), egui::Align2::LEFT_CENTER, human(e.created), egui::FontId::proportional(11.0), t.muted);
    for (k, tag) in e.tags.iter().take(5).enumerate() {
        p.circle_filled(egui::pos2(inner.right() - 4.0 - k as f32 * 10.0, inner.bottom() - 6.0), 3.5, tag_color(t, tag));
    }
}

/// Panel de vista previa del volcado enfocado (sin abrir el editor).
fn preview_pane(app: &mut App, ui: &mut egui::Ui, acts: &mut Vec<Act>, big: bool) {
    let t = app.t.clone();
    let Some(path) = app.dumps.focus.clone() else { return };
    let Some(i) = app.dumps.index_of(&path) else { return };
    let e = app.dumps.lib.entries[i].clone();
    let pv = app.dumps.preview(&path);
    egui::ScrollArea::vertical().id_salt(("lib-pv", big)).auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            if star(ui, &t, e.fav).clicked() {
                acts.push(Act::Fav(vec![path.clone()], !e.fav));
            }
            ui.add(egui::Label::new(RichText::new(lib::display_name(&e)).size(16.0).strong().color(t.text)).wrap());
        });
        ui.label(RichText::new(if pv.title.is_empty() { e.card.clone() } else { pv.title.clone() }).color(t.muted));
        ui.add_space(6.0);
        egui::Grid::new(("pv-facts", big)).num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
            let mut kv = |k: String, v: String, mono: bool| {
                ui.label(RichText::new(k).small().color(t.muted));
                ui.add(egui::Label::new(if mono { RichText::new(v).monospace().color(t.text) } else { RichText::new(v).color(t.text) }).wrap());
                ui.end_row();
            };
            for (k, v) in &pv.facts {
                kv(tr!(k), v.clone(), ["col-uid", "pv-data", "pv-keys"].contains(k));
            }
            kv(tr!("lib-col-size"), size_text(e.size), false);
            kv(tr!("col-date"), human(e.created), false);
            let folder = lib::folder_of(&e, &root());
            kv(tr!("lib-col-folder"), if folder.as_os_str().is_empty() { tr!("lib-root") } else { folder.to_string_lossy().to_string() }, false);
            kv(tr!("lib-col-source"), tr!(source_key(e.source)), false);
            if let Some(l) = &e.location {
                kv(tr!("lib-col-place"), l.title(), false);
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr!("lib-tags")).small().color(t.muted));
            tag_chips(ui, &t, &e.tags, false);
            ui.menu_button(RichText::new(ic::PLUS).small(), |ui| tag_editor(app, ui, std::slice::from_ref(&path), acts)).response.on_hover_text(tr!("lib-tag-add"));
        });
        if !e.notes.is_empty() {
            ui.label(RichText::new(&e.notes).small().color(t.muted));
        }
        ui.add_space(8.0);
        // Acciones: llevan a los flujos de siempre (las escrituras siguen pidiendo confirmación).
        ui.horizontal_wrapped(|ui| {
            let mfc = e.kind == Kind::MifareClassic;
            if mfc && w::primary(ui, &t, &tr!("lib-open-editor"), true).clicked() {
                acts.push(Act::Open(path.clone()));
            }
            if mfc && ui.button(tr!("lib-clone")).on_hover_text(tr!("lib-clone-tip")).clicked() {
                acts.push(Act::Clone(path.clone()));
            }
            if mfc && ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(tr!("emulate"))).on_hover_text("hf mf eload + hf mf sim").clicked() {
                acts.push(Act::Emulate(path.clone()));
            }
            if ui.button(format!("{}  {}", ic::EXPORT, tr!("lib-export-one"))).clicked() {
                acts.push(Act::Export(vec![path.clone()]));
            }
            if ui.button(format!("{}  {}", ic::PRINTER, tr!("print"))).on_hover_text(tr!("print-tip")).clicked() {
                acts.push(Act::Print(vec![path.clone()]));
            }
            if ui.button(format!("{}  {}", ic::SHARE_NETWORK, tr!("sh-share"))).on_hover_text(tr!("sh-share-tip")).clicked() {
                acts.push(Act::Share(path.clone()));
            }
            if ui.button(format!("{}  {}", ic::MAP_PIN, tr!("loc-menu"))).on_hover_text(tr!("loc-menu-tip")).clicked() {
                acts.push(Act::EditLocation(vec![path.clone()]));
            }
            if app.dumps.fz.name.is_some() {
                let r = ui.add_enabled(app.settings.flipper_write && !app.dumps.fz.busy, egui::Button::new(format!("{}  {}", ic::USB, tr!("fz-send"))));
                if r.on_disabled_hover_text(tr!("fz-send-off")).clicked() {
                    acts.push(Act::SendFlipper(path.clone()));
                }
            }
            if ui.button(tr!("lib-rename")).clicked() {
                acts.push(Act::StartRename(path.clone()));
            }
            if ui.button(tr!("lib-duplicate")).clicked() {
                acts.push(Act::Duplicate(path.clone()));
            }
            if ui.button(RichText::new(ic::TRASH).color(t.danger)).on_hover_text(tr!("delete")).clicked() {
                acts.push(Act::Delete(vec![path.clone()]));
            }
        });
        ui.add_space(10.0);
        if let Some(err) = pv.error {
            ui.label(RichText::new(tr!(err)).color(t.warning));
        }
        if !pv.sectors.is_empty() {
            sector_map(ui, &t, &pv.sectors);
            ui.add_space(8.0);
        }
        for l in &pv.ndef {
            ui.label(RichText::new(format!("NDEF  {l}")).small().color(t.text)); // i18n-ok: término técnico
        }
        for (addr, bytes) in &pv.hex {
            let hexs: Vec<String> = bytes.iter().map(|b| b.map(|x| format!("{x:02X}")).unwrap_or_else(|| "??".into())).collect();
            ui.label(RichText::new(format!("{addr}  {}", hexs.join(" "))).monospace().size(10.5).color(blend(t.muted, t.text, 0.4)));
        }
    });
}

/// Mapa de sectores: un cuadro por sector con A y B (conocida, de fábrica o desconocida).
fn sector_map(ui: &mut egui::Ui, t: &Tokens, cells: &[crate::preview::SectorCell]) {
    use crate::preview::KeyState as K;
    let per_row = 8;
    let cw = (ui.available_width() / per_row as f32).min(34.0);
    let ch = 22.0;
    let n_rows = cells.len().div_ceil(per_row);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(cw * per_row as f32, ch * n_rows as f32), egui::Sense::hover());
    let p = ui.painter();
    for (s, c) in cells.iter().enumerate() {
        let x = rect.left() + (s % per_row) as f32 * cw;
        let y = rect.top() + (s / per_row) as f32 * ch;
        let r = egui::Rect::from_min_size(egui::pos2(x + 1.0, y + 1.0), egui::vec2(cw - 2.0, ch - 2.0));
        let (a, b) = r.split_left_right_at_fraction(0.5);
        p.rect_filled(a, 2.0, key_color(t, c.a));
        p.rect_filled(b, 2.0, key_color(t, c.b));
        p.text(r.center(), egui::Align2::CENTER_CENTER, format!("{s}"), egui::FontId::monospace(10.0), if c.values > 0 { t.text } else { blend(t.muted, t.text, 0.3) });
    }
    ui.horizontal_wrapped(|ui| {
        for (c, k) in [(key_color(t, K::Known), "pv-key-known"), (key_color(t, K::Default), "pv-key-default"), (key_color(t, K::Unknown), "pv-key-unknown")] {
            ui.label(RichText::new("■").small().color(c));
            ui.label(RichText::new(tr!(k)).small().color(t.muted));
        }
    });
}

/// Vista rápida (Espacio): la vista previa en grande, sin salir de la lista.
fn quick_look(app: &mut App, ctx: &egui::Context, acts: &mut Vec<Act>) {
    if !app.dumps.quick_look || app.dumps.focus.is_none() {
        return;
    }
    let t = app.t.clone();
    let modal = egui::Modal::new(egui::Id::unique("lib-ql")).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.set_max_height(560.0);
        preview_pane(app, ui, acts, true);
        ui.add_space(6.0);
        ui.label(RichText::new(tr!("lib-ql-hint")).small().color(t.muted));
    });
    if modal.should_close() {
        app.dumps.quick_look = false;
    }
}

/// Confirmación de borrado: dice qué ficheros se van y que van a la papelera.
fn delete_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(ps) = app.dumps.confirm_delete.clone() else { return };
    let t = app.t.clone();
    let root = root();
    let files: Vec<PathBuf> = ps.iter().filter(|p| lib::confined(p, &root)).flat_map(|p| lib::siblings(p)).collect();
    let mut done = None;
    egui::Modal::new(egui::Id::unique("lib-del")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new(tr!("lib-delete-title", n = ps.len())).size(16.0).strong());
        ui.label(RichText::new(tr!("lib-delete-body")).color(t.muted));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            for f in &files {
                ui.label(RichText::new(f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()).monospace().small()).on_hover_text(crate::platform::shown(&f.display().to_string()));
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if w::danger(ui, &t, &tr!("lib-delete-go"), !files.is_empty()).clicked() {
                done = Some(true);
            }
            if ui.button(tr!("cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    let Some(go) = done else { return };
    app.dumps.confirm_delete = None;
    if !go {
        return;
    }
    // Un borrado anterior pendiente se cierra antes de abrir otro.
    finalize_pending(app);
    match lib::hold(&files, &hold_dir()) {
        Ok(items) => {
            let entries: Vec<Entry> = app.dumps.lib.entries.iter().filter(|e| ps.contains(&e.path)).cloned().collect();
            app.dumps.lib.entries.retain(|e| !ps.contains(&e.path));
            for p in &ps {
                retarget(app, p, None);
            }
            app.dumps.lib.save();
            for e in &entries {
                app.dumps.lib.note(crate::activity::Kind::Deleted, &lib::display_name(e));
            }
            app.dumps.pending = Some(Pending { items, entries, until: Instant::now() + Duration::from_secs(10) });
        }
        Err(e) => app.toast(e.to_string(), ToastKind::Error),
    }
}

/// Recoge la carpeta elegida y exporta la selección: MIFARE Classic en el
/// formato elegido, el resto tal cual; nombres de las etiquetas, sin pisar nada.
fn batch_export_poll(app: &mut App) {
    let Some(dirs) = crate::filedlg::take_keyed("dumps-batch") else { return };
    let Some(dir) = dirs.into_iter().next() else { return };
    if let Some(df) = app.dumps.data {
        return data_export(app, &dir, df);
    }
    let f = app.dumps.format;
    if app.dumps.zip {
        return zip_export(app, &dir, f);
    }
    if let Some(rf) = f.report() {
        return report_export(app, &dir, f, rf);
    }
    let mut used = HashSet::new();
    let (mut ok, mut copied, mut failed) = (0, 0, 0);
    let stem_of = |n: &str| Path::new(n).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for p in app.dumps.sel.clone() {
        let Some(e) = app.dumps.lib.entries.iter().find(|e| e.path == p).cloned() else { continue };
        let Ok(bytes) = std::fs::read(&e.path) else {
            failed += 1;
            continue;
        };
        let res = if let Ok(Imported::Mfc(d, _)) = export::import_bytes(&bytes, &e.path.to_string_lossy()) {
            let name = lib::export_name(&e, f.ext(), &mut used);
            std::fs::write(lib::free_name(&dir, &format!("{}{}", stem_of(&name), f.file_suffix()), f.ext(), &|p| p.exists()), export::export(&d, f)).map(|_| ok += 1)
        } else {
            let ext = e.path.extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| "bin".into());
            let name = lib::export_name(&e, &ext, &mut used);
            std::fs::write(lib::free_name(&dir, &stem_of(&name), &ext, &|p| p.exists()), &bytes).map(|_| copied += 1)
        };
        if res.is_err() {
            failed += 1;
        }
    }
    app.toast(tr!("lib-export-summary", ok = ok, copied = copied, failed = failed), if failed == 0 { ToastKind::Ok } else { ToastKind::Error });
}

/// Informes de la selección: uno por volcado o, en PDF, todos en uno si se pidió.
fn report_export(app: &mut App, dir: &Path, f: Format, rf: crate::report::RFormat) {
    let entries: Vec<Entry> = app.dumps.sel.iter().filter_map(|p| app.dumps.lib.entries.iter().find(|e| e.path == *p).cloned()).collect();
    let mut reports = Vec::new();
    let mut failed = 0;
    for e in &entries {
        match std::fs::read(&e.path) {
            Ok(b) => reports.push((e, report_of(&b, e, app.dumps.report_keys))),
            Err(_) => failed += 1,
        }
    }
    let mut used = HashSet::new();
    let stem_of = |n: &str| Path::new(n).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut ok = 0;
    if f == Format::Pdf && app.dumps.pdf_one && reports.len() > 1 {
        let all: Vec<_> = reports.into_iter().map(|(_, r)| r).collect();
        match std::fs::write(lib::free_name(dir, &tr!("rp-title"), "pdf", &|p| p.exists()), crate::report::render(&all, rf)) {
            Ok(()) => ok = all.len(),
            Err(_) => failed += all.len(),
        }
    } else {
        for (e, r) in reports {
            let name = lib::export_name(e, f.ext(), &mut used);
            match std::fs::write(lib::free_name(dir, &stem_of(&name), f.ext(), &|p| p.exists()), crate::report::render(&[r], rf)) {
                Ok(()) => ok += 1,
                Err(_) => failed += 1,
            }
        }
    }
    app.toast(tr!("lib-export-summary", ok = ok, copied = 0, failed = failed), if failed == 0 { ToastKind::Ok } else { ToastKind::Error });
}

/// Un único fichero de datos con la selección (listado y, si hace falta, bloques).
fn data_export(app: &mut App, dir: &Path, df: crate::datax::DFormat) {
    let keys = app.dumps.report_keys;
    let blocks = df.needs_blocks(app.dumps.data_blocks);
    let mut items = Vec::new();
    let mut failed = 0;
    for p in &app.dumps.sel {
        let Some(e) = app.dumps.lib.entries.iter().find(|e| e.path == *p) else { continue };
        match std::fs::read(&e.path) {
            Ok(b) => items.push(crate::datax::item(e, &report_of(&b, e, keys), blocks)),
            Err(_) => failed += 1,
        }
    }
    let path = lib::free_name(dir, &tr!("dx-file"), df.ext(), &|p| p.exists());
    let res = if df == crate::datax::DFormat::Sqlite {
        crate::datax::write_sqlite(&items, &app.dumps.lib.log, &path)
    } else {
        crate::datax::render(&items, df, keys, crate::i18n::lang()).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
    };
    let ok = match res {
        Ok(()) => items.len(),
        Err(_) => {
            failed += items.len();
            0
        }
    };
    app.toast(tr!("lib-export-summary", ok = ok, copied = 0, failed = failed), if failed == 0 { ToastKind::Ok } else { ToastKind::Error });
}

/// La selección en un único `.zip` (o `.zip.age` con contraseña), con las
/// carpetas de la biblioteca: cada volcado convertido como en la exportación
/// por ficheros (o su informe) y, si se pidió, su informe al lado.
fn zip_export(app: &mut App, dir: &Path, f: Format) {
    use zeroize::Zeroize;
    let root = root();
    let keys = app.dumps.report_keys;
    let extra = (app.dumps.zip_reports && f.report().is_none()).then_some(app.dumps.zip_report_fmt).and_then(|x| Some((x, x.report()?)));
    let mut files = Vec::new();
    let (mut ok, mut copied, mut failed) = (0, 0, 0);
    for p in app.dumps.sel.clone() {
        let Some(e) = app.dumps.lib.entries.iter().find(|e| e.path == p).cloned() else { continue };
        let Ok(bytes) = std::fs::read(&e.path) else {
            failed += 1;
            continue;
        };
        let file = e.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let rel = crate::backup::rel_name(&e.path, &root).unwrap_or(file);
        let (folder, name) = rel.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), rel.clone()));
        let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(name.clone());
        if let Some(rf) = f.report() {
            files.push((format!("{folder}{stem}.{}", f.ext()), crate::report::render(&[report_of(&bytes, &e, keys)], rf)));
            ok += 1;
        } else if let Ok(Imported::Mfc(d, _)) = export::import_bytes(&bytes, &e.path.to_string_lossy()) {
            files.push((format!("{folder}{stem}{}.{}", f.file_suffix(), f.ext()), export::export(&d, f)));
            ok += 1;
        } else {
            files.push((rel.clone(), bytes.clone()));
            copied += 1;
        }
        if let Some((rf, rr)) = extra {
            files.push((format!("{folder}{stem}.{}", rf.ext()), crate::report::render(&[report_of(&bytes, &e, keys)], rr)));
        }
    }
    let pw = std::mem::take(&mut app.dumps.zip_pw);
    let res = crate::zipx::build(&files).and_then(|z| if pw.is_empty() { Ok(z) } else { crate::zipx::encrypt(&z, &pw) });
    let ext = if pw.is_empty() { "zip" } else { "zip.age" };
    let mut pw = pw;
    pw.zeroize();
    let written = res.and_then(|b| std::fs::write(lib::free_name(dir, &tr!("zx-file"), ext, &|p| p.exists()), b).map_err(|e| e.to_string()));
    if let Err(err) = written {
        app.toast(tr!("zx-failed", err = err), ToastKind::Error);
        return;
    }
    app.toast(tr!("lib-export-summary", ok = ok, copied = copied, failed = failed), if failed == 0 { ToastKind::Ok } else { ToastKind::Error });
}

fn report_of(bytes: &[u8], e: &Entry, keys: bool) -> crate::report::Report {
    crate::report::from_bytes(bytes, &e.path.to_string_lossy(), Some(e), keys)
}

/// Imprime los volcados (un PDF con todos) con las claves según el diálogo de exportar.
fn print_paths(app: &mut App, ps: &[PathBuf]) {
    let reports: Vec<_> = ps
        .iter()
        .filter_map(|p| {
            let e = app.dumps.lib.entries.iter().find(|e| e.path == *p)?;
            Some(report_of(&std::fs::read(p).ok()?, e, app.dumps.report_keys))
        })
        .collect();
    if reports.is_empty() {
        return;
    }
    print_reports(app, &reports);
}

pub fn print_reports(app: &mut App, reports: &[crate::report::Report]) {
    if crate::platform::env_flag("E2E") {
        return; // Las capturas nunca imprimen.
    }
    match crate::report::print(reports) {
        Ok(_) => app.toast(tr!("print-sent"), ToastKind::Info),
        Err(e) => app.toast(tr!("print-failed", err = e), ToastKind::Error),
    }
}

/// Diálogo de exportación: formato, claves en los informes y PDF único o por volcado.
fn export_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(ps) = app.dumps.export_dlg.clone() else { return };
    let t = app.t.clone();
    let mut done = None;
    egui::Modal::new(egui::Id::unique("lib-export")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new(format!("{}  ·  {}", tr!("exp-title"), tr!("lib-selected", n = ps.len()))).size(16.0).strong());
        ui.add_space(8.0);
        ui.label(RichText::new(tr!("exp-format")).small().color(t.muted));
        let (ext, key) = match app.dumps.data {
            Some(d) => (d.ext(), d.key()),
            None => (app.dumps.format.ext(), app.dumps.format.key()),
        };
        egui::ComboBox::from_id_salt("exp-fmt").width(300.0).selected_text(format!(".{ext}  {}", tr!(key))).show_ui(ui, |ui| {
            let head = |ui: &mut egui::Ui, k: &str| {
                ui.label(RichText::new(tr!(k)).small().strong().color(t.muted));
            };
            head(ui, "exp-group-reports");
            for f in Format::ALL.into_iter().filter(|f| f.report().is_some()) {
                if ui.selectable_label(app.dumps.data.is_none() && app.dumps.format == f, format!(".{}  {}", f.ext(), tr!(f.key()))).on_hover_text(tr!(&format!("{}-desc", f.key()))).clicked() {
                    (app.dumps.format, app.dumps.data) = (f, None);
                }
            }
            ui.separator();
            head(ui, "exp-group-data");
            for d in crate::datax::DFormat::ALL {
                if ui.selectable_label(app.dumps.data == Some(d), format!(".{}  {}", d.ext(), tr!(d.key()))).on_hover_text(tr!(&format!("{}-desc", d.key()))).clicked() {
                    app.dumps.data = Some(d);
                }
            }
            ui.separator();
            head(ui, "exp-group-files");
            for f in Format::ALL.into_iter().filter(|f| f.report().is_none()) {
                if ui.selectable_label(app.dumps.data.is_none() && app.dumps.format == f, format!(".{}  {}", f.ext(), tr!(f.key()))).on_hover_text(tr!(&format!("{}-desc", f.key()))).clicked() {
                    (app.dumps.format, app.dumps.data) = (f, None);
                }
            }
        });
        ui.label(RichText::new(tr!(&format!("{key}-desc"))).small().color(t.muted));
        ui.add_space(6.0);
        if let Some(d) = app.dumps.data {
            if d.optional_blocks() {
                ui.checkbox(&mut app.dumps.data_blocks, tr!("exp-data-blocks"));
            }
            ui.checkbox(&mut app.dumps.report_keys, tr!("exp-keys"));
            if app.dumps.report_keys {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("exp-keys-warn"))).small().color(t.warning));
            }
        } else if app.dumps.format.report().is_some() {
            ui.checkbox(&mut app.dumps.report_keys, tr!("exp-keys"));
            if app.dumps.report_keys {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("exp-keys-warn"))).small().color(t.warning));
            }
            if app.dumps.format == Format::Pdf && ps.len() > 1 && !app.dumps.zip {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut app.dumps.pdf_one, true, tr!("exp-pdf-one"));
                    ui.radio_value(&mut app.dumps.pdf_one, false, tr!("exp-pdf-each"));
                });
            }
        } else if app.dumps.format == Format::Flipper {
            ui.label(RichText::new(tr!("export-no-flipper-note")).small().color(t.muted));
        }
        if app.dumps.data.is_none() {
            ui.checkbox(&mut app.dumps.zip, tr!("zx-zip"));
            if app.dumps.zip {
                if app.dumps.format.report().is_none() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut app.dumps.zip_reports, tr!("zx-reports"));
                        ui.add_enabled_ui(app.dumps.zip_reports, |ui| {
                            ui.radio_value(&mut app.dumps.zip_report_fmt, Format::Pdf, "PDF");
                            ui.radio_value(&mut app.dumps.zip_report_fmt, Format::Html, "HTML");
                        });
                    });
                    if app.dumps.zip_reports {
                        ui.checkbox(&mut app.dumps.report_keys, tr!("exp-keys"));
                    }
                }
                ui.horizontal(|ui| {
                    ui.label(tr!("zx-pw"));
                    ui.add(egui::TextEdit::singleline(&mut app.dumps.zip_pw).password(true).desired_width(200.0));
                });
                ui.label(RichText::new(tr!("zx-pw-note")).small().color(t.muted));
            }
        }
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("exp-report-note")).small().color(t.muted));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if w::primary(ui, &t, &format!("{}  {}", ic::EXPORT, tr!("exp-choose")), true).on_hover_text(tr!("lib-export-tip")).clicked() {
                done = Some(true);
            }
            if ui.button(tr!("cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    let Some(go) = done else { return };
    app.dumps.export_dlg = None;
    if !go {
        zeroize::Zeroize::zeroize(&mut app.dumps.zip_pw);
    }
    if go {
        app.dumps.sel = ps.into_iter().collect();
        app.dumps.export_ask = true;
    }
}

/// Biblioteca de ejemplo para las capturas e2e. Solo escribe si la carpeta de
/// datos es la alternativa (`PM3STUDIO_DATA_DIR`), nunca en la del usuario.
pub fn e2e_state(app: &mut App, state: &str) {
    app.dumps.share = Default::default();
    app.dumps.export_dlg = None;
    app.dumps.report_keys = false;
    let root = root();
    // Sin carpeta alternativa no se escribe nada: el estado del diálogo o la
    // vista se prepara igual (antes se salía aquí y `lib-export` salía sin diálogo).
    if crate::platform::env_var("DATA_DIR").is_some() {
        e2e_seed(app, &root);
    }
    e2e_view(app, state, &root);
}

/// Volcados de ejemplo (solo con `PM3STUDIO_DATA_DIR`).
fn e2e_seed(app: &mut App, root: &Path) {
    let now = crate::builds::now_secs();
    // (carpeta, uid, etiqueta, etiquetas, favorito, antigüedad en segundos, sectores sin clave)
    type Spec<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], bool, u64, usize);
    let specs: [Spec; 7] = [
        ("", "3AF73501", "Portal oficina", &["trabajo"], true, 900, 0), // i18n-ok: datos de ejemplo
        ("", "04A1B29F", "Gimnasio", &["personal"], false, 3 * 3600, 2),
        ("Oficina", "9C3E1A77", "Garaje planta -1", &["trabajo", "garaje"], true, 86400 + 3600, 0), // i18n-ok: datos de ejemplo
        ("Oficina", "5B0D44E2", "Taquilla 12", &["trabajo"], false, 3 * 86400, 5),
        ("", "E1F0C3A9", "", &[], false, 9 * 86400, 0),
        ("Pruebas", "A7A7A701", "Tarjeta mágica gen1", &["pruebas"], false, 40 * 86400, 0), // i18n-ok: datos de ejemplo
        ("Pruebas", "3AF73501", "Portal oficina (otra lectura)", &["pruebas"], false, 41 * 86400, 0), // i18n-ok: datos de ejemplo
    ];
    for (folder, uid, label, tags, fav, age, unknown) in specs {
        let dir = if folder.is_empty() { root.to_path_buf() } else { root.join(folder) };
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("hf-mf-{uid}-{age}-dump.json"));
        if !p.exists() {
            let mut d = crate::mock::mock_dump();
            let _ = d.set_block_hex(0, &format!("{uid}F90804006263646566676869"));
            for s in 16 - unknown..16 {
                let t = crate::mifare::trailer_of(s);
                d.unknown[t] = [true; 16];
            }
            let _ = std::fs::write(&p, d.to_json());
        }
        app.dumps.refresh();
        if let Some(i) = app.dumps.index_of(&p) {
            let e = &mut app.dumps.lib.entries[i];
            e.label = label.into();
            e.tags = tags.iter().map(|t| t.to_string()).collect();
            e.fav = fav;
            e.created = now - age;
            e.source = if folder == "Pruebas" { lib::Source::Import } else { lib::Source::Proxmark };
            e.location = None;
        }
    }
}

/// Estado de la vista para cada captura `lib-*`.
fn e2e_view(app: &mut App, state: &str, root: &Path) {
    let d = &mut app.dumps;
    d.query.clear();
    d.scope = Scope::All;
    d.sel.clear();
    d.confirm_delete = None;
    d.renaming = None;
    d.quick_look = false;
    d.import_report.clear();
    d.compare = None;
    d.map = Default::default();
    app.settings.map_enabled = false;
    let p = &mut app.settings.library;
    *p = lib::Prefs::default();
    let first = |app: &App| visible(app).first().map(|&i| app.dumps.lib.entries[i].path.clone());
    match state {
        "lib-list" => {}
        "lib-compact" => {
            p.compact = true;
            p.group = GroupBy::Date;
        }
        "lib-table" => p.view = View::Table,
        "lib-grid" => p.view = View::Grid,
        "lib-kanban" | "lib-kanban-tag" | "lib-tree" => {
            p.view = if state == "lib-tree" { View::Tree } else { View::Kanban };
            if state == "lib-kanban-tag" {
                p.kanban_by = KanbanBy::Tag;
            }
            for e in &mut app.dumps.lib.entries {
                if e.label.starts_with("Garaje") {
                    e.status = Status::Ready;
                } else if e.label.starts_with("Tarjeta") {
                    e.status = Status::Cloned;
                }
            }
            let nodes = lib::build_tree(&app.dumps.lib.entries, &visible(app), root);
            let p = &mut app.settings.library;
            p.tree_open = nodes.iter().map(|n| n.key.clone()).collect();
            if let Some(n) = nodes.first().and_then(|n| n.children.first()) {
                p.tree_open.push(n.key.clone());
                p.tree_open.extend(n.children.iter().map(|u| u.key.clone()));
            }
            if let Some(f) = first(app) {
                app.dumps.sel.insert(f.clone());
                app.dumps.tree_cur = Some(format!("d:{}", f.display()));
                app.dumps.focus = Some(f);
            }
        }
        "lib-map" | "lib-map-off" => {
            p.view = View::Map;
            super::map::e2e_seed(app);
            app.settings.map_enabled = state == "lib-map";
            let f = app.dumps.lib.entries.iter().find(|e| e.label.starts_with("Portal")).map(|e| e.path.clone());
            let g = app.dumps.lib.entries.iter().find(|e| e.label.starts_with("Taquilla")).map(|e| e.path.clone());
            app.dumps.sel = f.iter().chain(g.iter()).cloned().collect();
            app.dumps.focus = f;
            return;
        }
        "lib-search" => app.dumps.query = "3af7".into(),
        "lib-folder" => {
            app.dumps.scope = Scope::Folder("Oficina".into());
            p.view = View::Table;
            p.group = GroupBy::Tag;
        }
        "lib-bulk" => {
            let v = visible(app);
            app.dumps.sel = v.iter().take(3).map(|&i| app.dumps.lib.entries[i].path.clone()).collect();
        }
        "lib-export" => {
            let v = visible(app);
            app.dumps.export_dlg = Some(v.iter().take(3).map(|&i| app.dumps.lib.entries[i].path.clone()).collect());
            app.dumps.format = Format::Pdf;
            app.dumps.data = Some(crate::datax::DFormat::Json);
            app.dumps.report_keys = true;
        }
        "lib-delete" => app.dumps.confirm_delete = first(app).map(|p| vec![p]),
        "lib-ql" => app.dumps.quick_look = true,
        "lib-stats" => app.dumps.scope = Scope::Stats,
        "lib-activity" => {
            use crate::activity::Kind as K;
            let now = crate::builds::now_secs();
            let names: Vec<String> = app.dumps.lib.entries.iter().map(lib::display_name).collect();
            app.dumps.lib.log.clear();
            for (i, (k, ago)) in [(K::Added, 40 * 86400), (K::Added, 33 * 86400), (K::Imported, 9 * 86400), (K::Renamed, 9 * 86400 - 600), (K::Added, 2 * 86400), (K::Moved, 86400 + 3000), (K::Exported, 86400), (K::Added, 5400), (K::Flipper, 3000), (K::Deleted, 1200)].into_iter().enumerate() {
                crate::activity::push(&mut app.dumps.lib.log, now - ago, k, &names[i % names.len().max(1)]);
            }
            app.dumps.scope = Scope::Activity;
        }
        "lib-compare" => {
            let find = |app: &App, uid: &str| app.dumps.lib.entries.iter().find(|e| e.uid.as_deref() == Some(uid)).map(|e| e.path.clone());
            if let (Some(a), Some(b)) = (find(app, "3AF73501"), find(app, "04A1B29F")) {
                open_compare(app, a, b);
            }
        }
        "lib-flipper" => {
            app.dumps.scope = Scope::Flipper;
            app.settings.flipper_write = true;
            let c = crate::flipper::cli::Conn::open(None);
            // Espera corta al Flipper simulado para que la captura salga con datos.
            for _ in 0..2 {
                if let Ok(m) = c.rx.recv_timeout(Duration::from_secs(2)) {
                    if let crate::flipper::cli::Resp::Connected(n) = m {
                        app.dumps.fz.name = Some(n);
                        let _ = c.tx.send(crate::flipper::cli::Req::List(crate::flipper::cli::ROOTS[0].into()));
                    } else if let crate::flipper::cli::Resp::Listed(d, v) = m {
                        app.dumps.fz.dir = d;
                        app.dumps.fz.items = v;
                    }
                }
            }
            app.dumps.fz.conn = Some(c);
        }
        _ => {}
    }
    app.dumps.focus = first(app);
    if let Some(f) = app.dumps.focus.clone()
        && state != "lib-bulk"
    {
        app.dumps.sel.insert(f);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn densities_and_tiles() {
        assert_eq!(super::lib_row_h(true), 22.0);
        assert!(super::lib_row_h(false) > 40.0);
        assert!(super::tile_side(0) < super::tile_side(1) && super::tile_side(1) < super::tile_side(2));
        assert_eq!(super::tile_side(9), super::tile_side(2));
    }
}
