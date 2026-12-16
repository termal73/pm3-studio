//! Visor de traza (contrato C6): `trace list -t <proto>` en una tabla densa
//! como la de un analizador de protocolos, con filtros, guardar/cargar
//! (`trace save/load`, `.trace`) y reproducción de trazas cargadas.

use super::{App, Job, Section, ToastKind};
use crate::icons as ic;
use crate::theme::{Tokens, blend};
use crate::tr;
use crate::trace::{Crc, Filter, Src, TraceRow, parse_trace_list};
use crate::transit::TrJob;
use crate::ui::widgets;
use eframe::egui::{self, Align, Color32, Layout, RichText};
use std::path::PathBuf;

/// Lo que escribe `trace load` al cargar una traza (cmdtrace.c).
const LOADED_MARK: &str = "Recorded Activity"; // i18n-ok: salida del cliente
const FILTER_NAME: &str = "Proxmark trace"; // i18n-ok: nombre del filtro de ficheros

pub struct TraceState {
    pub proto: String,
    pub rows: Vec<TraceRow>,
    pub filter: Filter,
    /// Fichero cargado (o `None` si la traza viene del dispositivo).
    pub source: Option<String>,
    pub busy: bool,
    /// Ya hay una traza en el búfer del cliente: se puede reanotar con `-1`.
    pub have_buffer: bool,
    pub pending: Option<String>,
    pub save_name: String,
    pub selected: Option<usize>,
}

impl Default for TraceState {
    fn default() -> Self {
        TraceState {
            proto: "14a".into(),
            rows: Vec::new(),
            filter: Filter::all(),
            source: None,
            busy: false,
            have_buffer: false,
            pending: None,
            save_name: String::new(),
            selected: None,
        }
    }
}

impl TraceState {
    /// Contrato: abre la sección Traza y ejecuta `trace list -t <proto>`.
    pub fn open(&mut self, proto: &str) {
        self.pending = Some(proto.to_string());
    }

    pub fn load_demo(&mut self) {
        self.rows = parse_trace_list(&crate::ansi::to_plain_lines(DEMO));
        self.proto = "14a".into();
        self.source = Some("demo-14a.trace".into());
        self.have_buffer = true;
    }
}

/// Traza sintética de la demo (formato de `trace list -t 14a`).
pub const DEMO: &str = "      Start |        End | Src | Data (! denotes parity error)                                           | CRC | Annotation
------------+------------+-----+-------------------------------------------------------------------------+-----+--------------------
          0 |        992 | Rdr |52(7)                                                                    |     | WUPA
       2228 |       4596 | Tag |44  00                                                                   |     |
       7040 |       9504 | Rdr |93  20                                                                   |     | ANTICOLL
      10676 |      16564 | Tag |88  04  A1  B2  9F                                                       |     |
      19200 |      29728 | Rdr |93  70  88  04  A1  B2  9F  A9  C1                                       |  ok | SELECT_UID
      30900 |      34420 | Tag |04  DA  17                                                               |     |
      36864 |      47328 | Rdr |95  70  C3  D4  E5  F6  D4  21  9B                                       |  ok | SELECT_UID-2
      48500 |      52084 | Tag |00  FE  51                                                               |     |
      54912 |      59616 | Rdr |30  04  26  EE                                                           |  ok | READBLOCK(4)
      60788 |      81652 | Tag |03  10  D1  01  0C  55  04  65  78  61  6D  70  6C  65  2E  6F  72  67   |     |
            |            |     |FE  00  ED! 3C                                                           |  !! |
      86272 |      90976 | Rdr |30  08  4A  24                                                           |  ok | READBLOCK(8)
";

/// Enganche de `App::logic`: atiende `open(proto)`.
pub fn tick(app: &mut App) {
    if let Some(p) = app.trace.pending.take() {
        app.trace.proto = p;
        app.set_section(Section::Trace);
        fetch(app);
    }
}

fn fetch(app: &mut App) {
    app.trace.busy = true;
    app.trace.source = None;
    let cmd = format!("trace list -t {}", app.trace.proto);
    if app.run(&cmd, Job::Tr(TrJob::TraceList)).is_none() {
        app.trace.busy = false;
    }
}

fn relist(app: &mut App) {
    app.trace.busy = true;
    let cmd = format!("trace list -1 -t {}", app.trace.proto);
    if app.run(&cmd, Job::Tr(TrJob::TraceList)).is_none() {
        app.trace.busy = false;
    }
}

pub fn on_done(app: &mut App, job: &TrJob, lines: &[String]) {
    let st = &mut app.trace;
    match job {
        TrJob::TraceList => {
            st.busy = false;
            st.rows = parse_trace_list(lines);
            st.selected = None;
            st.have_buffer = !st.rows.is_empty();
        }
        TrJob::TraceSave(name) => {
            let err = lines
                .iter()
                .any(|l| l.contains("nothing to save") || l.contains("[!!]") || l.contains("[-]")); // i18n-ok: salida del cliente
            if err {
                app.toast(tr!("trace-save-failed"), ToastKind::Error);
            } else {
                app.toast(tr!("trace-saved", name = name.as_str()), ToastKind::Ok);
                app.dumps.refresh();
            }
        }
        TrJob::TraceLoad(path) => {
            if lines.iter().any(|l| l.contains(LOADED_MARK)) {
                st.source = Some(
                    PathBuf::from(path)
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone()),
                );
                relist(app);
            } else {
                st.busy = false;
                app.toast(tr!("trace-load-failed"), ToastKind::Error);
            }
        }
        _ => {}
    }
}

/// Carga un `.trace` (desde la biblioteca o el selector) y lo reproduce en la tabla.
pub fn load_file(app: &mut App, path: &std::path::Path) {
    let p = path.to_string_lossy().to_string();
    app.trace.busy = true;
    app.set_section(Section::Trace);
    if app
        .run(
            &format!("trace load -f {}", crate::session::quote_path(&p)),
            Job::Tr(TrJob::TraceLoad(p.clone())),
        )
        .is_none()
    {
        app.trace.busy = false;
    }
}

fn src_text(s: Src) -> String {
    tr!(match s {
        Src::Reader => "trace-rdr",
        Src::Tag => "trace-tag",
        Src::Decrypted => "trace-dec",
    })
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    widgets::header(ui, &t, &tr!("trace-title"));
    crate::ui::learn::intro(app, ui, "trace");
    toolbar(app, ui, &t);
    ui.add_space(8.0);
    if app.trace.busy {
        widgets::spinner_label(ui, &t, &tr!("trace-reading"));
        return;
    }
    if app.trace.rows.is_empty() {
        ui.add_space(16.0);
        ui.label(RichText::new(tr!("trace-empty")).color(t.text));
        ui.label(RichText::new(tr!("trace-empty-hint")).color(t.muted));
        return;
    }
    filters(app, ui, &t);
    ui.add_space(6.0);
    table(app, ui, &t);
}

fn toolbar(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let protos = crate::trace::protocols(&app.catalog);
    ui.horizontal(|ui| {
        let before = app.trace.proto.clone();
        egui::ComboBox::from_id_salt("trace-proto")
            .width(190.0)
            .selected_text(
                protos
                    .iter()
                    .find(|p| p.0 == app.trace.proto)
                    .map(|p| format!("{}  {}", p.0, p.1))
                    .unwrap_or_else(|| app.trace.proto.clone()),
            )
            .show_ui(ui, |ui| {
                for (code, desc) in &protos {
                    ui.selectable_value(
                        &mut app.trace.proto,
                        code.clone(),
                        format!("{code}  {desc}"),
                    );
                }
            });
        if app.trace.proto != before && app.trace.have_buffer && !app.busy() {
            relist(app);
        }
        let can = app.connected() && !app.busy();
        if widgets::primary(
            ui,
            t,
            &format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("trace-fetch")),
            can,
        )
        .clicked()
        {
            fetch(app);
        }
        // Diálogo no bloqueante (crate::filedlg): cancelar no hace nada.
        if ui
            .add_enabled(
                app.connected() && !app.busy() && !crate::filedlg::is_open_keyed("trace-open"),
                egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("trace-open"))),
            )
            .clicked()
        {
            crate::filedlg::open_keyed(
                ui.ctx(),
                "trace-open",
                crate::filedlg::Pick::Open,
                rfd::FileDialog::new()
                    .set_directory(crate::platform::dumps_dir())
                    .add_filter(FILTER_NAME, &["trace"]),
            );
        }
        if let Some(p) = crate::filedlg::take_keyed("trace-open").and_then(|v| v.into_iter().next()) {
            load_file(app, &p);
        }
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut app.trace.save_name)
                .hint_text(tr!("trace-save-name"))
                .desired_width(150.0),
        );
        let name = sanitize(&app.trace.save_name);
        let save_ok = !name.is_empty() && app.trace.have_buffer && app.connected() && !app.busy();
        if ui
            .add_enabled(
                save_ok,
                egui::Button::new(format!("{}  {}", ic::FLOPPY_DISK, tr!("trace-save"))),
            )
            .on_hover_text(tr!("trace-save-tip"))
            .clicked()
        {
            app.run(
                &format!("trace save -f {name}"),
                Job::Tr(TrJob::TraceSave(format!("{name}.trace"))),
            );
        }
    });
    if let Some(s) = &app.trace.source {
        ui.label(
            RichText::new(tr!("trace-from-file", name = s.as_str()))
                .small()
                .color(t.muted),
        );
    }
}

/// Nombre de fichero sin ruta: el cliente antepone la carpeta de volcados.
fn sanitize(s: &str) -> String {
    s.trim()
        .trim_end_matches(".trace")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect()
}

fn filters(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let st = &mut app.trace;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.filter.text)
                .hint_text(tr!("trace-filter-hint"))
                .desired_width(240.0),
        );
        ui.toggle_value(&mut st.filter.reader, tr!("trace-rdr"));
        ui.toggle_value(&mut st.filter.tag, tr!("trace-tag"));
        ui.toggle_value(&mut st.filter.only_crc_fail, tr!("trace-only-errors"));
        let shown = st.rows.iter().filter(|r| st.filter.accepts(r)).count();
        let errors = st
            .rows
            .iter()
            .filter(|r| r.crc == Crc::Fail || r.parity_error)
            .count();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if errors > 0 {
                ui.label(
                    RichText::new(tr!("trace-errors", n = errors))
                        .monospace()
                        .color(t.danger),
                );
            }
            ui.label(
                RichText::new(tr!("trace-count", shown = shown, total = st.rows.len()))
                    .monospace()
                    .color(t.muted),
            );
        });
    });
}

const W_START: f32 = 86.0;
const W_DUR: f32 = 64.0;
const W_SRC: f32 = 44.0;
const W_CRC: f32 = 34.0;

fn cell(ui: &mut egui::Ui, w: f32, text: RichText, right: bool) {
    let h = ui.spacing().interact_size.y.min(20.0);
    ui.allocate_ui_with_layout(
        egui::vec2(w, h),
        Layout::left_to_right(Align::Center).with_main_align(if right {
            Align::Max
        } else {
            Align::Min
        }),
        |ui| {
            ui.set_width(w);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

fn table(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let st = &mut app.trace;
    let idx: Vec<usize> = (0..st.rows.len())
        .filter(|i| st.filter.accepts(&st.rows[*i]))
        .collect();
    let mono = |s: String, c: Color32| RichText::new(s).monospace().size(12.5).color(c);
    // Ancho de la columna de datos: el de la trama más larga visible (tope 18 bytes por línea, como el cliente).
    let max_bytes = idx
        .iter()
        .map(|i| st.rows[*i].bytes.len())
        .max()
        .unwrap_or(0)
        .clamp(4, 18);
    let w_data = max_bytes as f32 * 22.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        cell(ui, W_START, mono(tr!("trace-col-start"), t.muted), true);
        cell(ui, W_DUR, mono(tr!("trace-col-dur"), t.muted), true);
        cell(ui, W_SRC, mono(tr!("trace-col-src"), t.muted), false);
        cell(ui, w_data, mono(tr!("trace-col-data"), t.muted), false);
        cell(ui, W_CRC, mono("CRC".into(), t.muted), false); // i18n-ok
        ui.label(mono(tr!("trace-col-note"), t.muted));
    });
    ui.separator();
    let row_h = 20.0;
    let spacing_y = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 2.0);
    let detail_h = if st.selected.is_some() { 120.0 } else { 0.0 };
    egui::ScrollArea::both()
        .id_salt("trace-rows")
        .auto_shrink(false)
        .max_height((ui.available_height() - detail_h).max(120.0))
        .show_rows(ui, row_h, idx.len(), |ui, range| {
            // Las filas horizontales parten de `interact_size.y`: se ajusta a la altura de fila.
            ui.spacing_mut().interact_size.y = row_h;
            let full = ui.max_rect();
            for k in range {
                let i = idx[k];
                let r = &st.rows[i];
                let sel = st.selected == Some(i);
                let bad = r.crc == Crc::Fail || r.parity_error;
                let bg = ui.painter().add(egui::Shape::Noop);
                let resp = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.set_min_height(row_h);
                        let fg = if r.src == Src::Reader {
                            t.text
                        } else {
                            t.secondary
                        };
                        cell(
                            ui,
                            W_START,
                            mono(r.start.map(fmt_num).unwrap_or_default(), t.muted),
                            true,
                        );
                        let dur = match (r.start, r.end) {
                            (Some(a), Some(b)) if b >= a => fmt_num(b - a),
                            _ => String::new(),
                        };
                        cell(ui, W_DUR, mono(dur, t.muted), true);
                        cell(
                            ui,
                            W_SRC,
                            mono(
                                src_text(r.src),
                                if r.src == Src::Reader {
                                    t.accent
                                } else {
                                    t.secondary
                                },
                            ),
                            false,
                        );
                        cell(
                            ui,
                            w_data,
                            mono(r.hex(), if bad { t.danger } else { fg }),
                            false,
                        );
                        let (crc, cc) = match r.crc {
                            Crc::Ok | Crc::PartOk => ("ok", t.success),
                            Crc::Fail => ("!!", t.danger),
                            Crc::None => ("", t.muted),
                        };
                        cell(ui, W_CRC, mono(crc.into(), cc), false);
                        ui.label(RichText::new(&r.annotation).size(12.5).color(t.muted));
                    })
                    .response;
                let hit = ui.interact(
                    resp.rect
                        .with_max_x(full.right())
                        .expand2(egui::vec2(0.0, 1.0)),
                    ui.scope_id().with(("trace-row", i)),
                    egui::Sense::click(),
                );
                if sel || hit.hovered() {
                    let c = blend(t.bg, t.accent, if sel { 0.14 } else { 0.06 });
                    ui.painter().set(
                        bg,
                        egui::epaint::RectShape::filled(
                            resp.rect
                                .with_max_x(full.right())
                                .expand2(egui::vec2(4.0, 1.0)),
                            0.0,
                            c,
                        ),
                    );
                }
                if hit.clicked() {
                    st.selected = if sel { None } else { Some(i) };
                }
            }
        });
    ui.spacing_mut().item_spacing.y = spacing_y;
    if let Some(r) = st.selected.and_then(|i| st.rows.get(i)) {
        ui.separator();
        let ascii: String = r
            .bytes
            .iter()
            .map(|b| {
                if b.is_ascii_graphic() || *b == b' ' {
                    *b as char
                } else {
                    '.'
                }
            })
            .collect();
        egui::Grid::new("trace-detail")
            .num_columns(2)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                widgets::kv(ui, t, &tr!("trace-col-data"), &r.hex(), true);
                widgets::kv(ui, t, "ASCII", &ascii, true); // i18n-ok
                widgets::kv(ui, t, &tr!("trace-bytes"), &r.bytes.len().to_string(), true);
                if r.parity_error {
                    widgets::kv(ui, t, &tr!("trace-parity"), &tr!("trace-parity-bad"), false);
                }
                if !r.data.trim().is_empty() {
                    widgets::kv(ui, t, &tr!("trace-raw-col"), r.data.trim(), true);
                }
            });
        if ui
            .button(format!("{}  {}", ic::COPY, tr!("trace-copy")))
            .clicked()
        {
            ui.ctx().copy_text(r.hex());
        }
    }
}

/// Números enteros sin decimales y con separador de miles fino para leer de un vistazo.
fn fmt_num(v: f64) -> String {
    if v.fract() != 0.0 {
        return format!("{v:.1}");
    }
    let s = format!("{}", v as i64);
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 && c != '-' {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_trace_parses() {
        let mut st = TraceState::default();
        st.load_demo();
        assert_eq!(st.rows.len(), 11);
        assert!(st.rows.iter().any(|r| r.crc == Crc::Fail));
        assert_eq!(st.rows[9].bytes.len(), 22);
    }

    #[test]
    fn names_and_numbers() {
        assert_eq!(sanitize(" sniff 1.trace"), "sniff1");
        assert_eq!(sanitize("../x"), "..x");
        assert_eq!(fmt_num(1234567.0), "1\u{2009}234\u{2009}567");
        assert_eq!(fmt_num(992.0), "992");
        let cat = crate::commands::Catalog::bundled();
        for l in [
            "trace list -t 14a",
            "trace list -1 -t felica",
            "trace save -f x",
            "trace load -f x",
        ] {
            assert!(crate::commands::line_is_valid(&cat, l), "{l}");
        }
    }
}
