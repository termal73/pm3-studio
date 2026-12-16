//! Biblioteca de volcados: listado, búsqueda, etiquetas, exportación e importación.

use super::widgets as w;
use super::{App, Section, ToastKind};
use crate::export::{self, Format, Imported};
use crate::icons as ic;
use crate::library::{Kind, Library};
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;

pub struct DumpsState {
    pub lib: Library,
    pub query: String,
    pub selected: BTreeSet<usize>,
    pub format: Format,
    pub import_report: Vec<(String, String, bool)>,
    pub confirm_delete: Option<usize>,
}

impl DumpsState {
    pub fn new() -> Self {
        let mut lib = Library::load();
        if lib.refresh(&crate::platform::dumps_dir()) {
            lib.save();
        }
        DumpsState { lib, query: String::new(), selected: BTreeSet::new(), format: Format::Flipper, import_report: vec![], confirm_delete: None }
    }

    pub fn refresh(&mut self) {
        if self.lib.refresh(&crate::platform::dumps_dir()) {
            self.lib.save();
        }
    }
}

fn date(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    // Algoritmo civil inverso (días desde 1970 → fecha).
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
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", (secs % 86400) / 3600, (secs % 3600) / 60)
}

pub fn import_paths(app: &mut App, paths: Vec<std::path::PathBuf>) {
    let dir = crate::platform::dumps_dir();
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                files.extend(rd.flatten().map(|e| e.path()).filter(|x| x.is_file()));
            }
        } else {
            files.push(p);
        }
    }
    app.dumps.import_report.clear();
    for f in files {
        let name = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let res = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| export::import_bytes(&b, &name));
        match res {
            Ok(Imported::Mfc(d, src)) => {
                let partial = d.unknown.iter().any(|u| u.iter().any(|x| *x));
                let out = dir.join(format!("{}-{}.json", f.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), d.uid()));
                let _ = std::fs::write(&out, d.to_json());
                if let Some(mut e) = crate::library::inspect(&out) {
                    e.notes = tr!("imported-from", src = src, file = name.as_str());
                    app.dumps.lib.add(e);
                }
                let msg = if partial { tr!("import-partial", src = src) } else { tr!("import-ok", src = src) };
                app.dumps.import_report.push((name, msg, true));
            }
            Ok(Imported::Keys(k)) => {
                let p = dir.join("pm3-studio-user-keys.dic");
                let mut cur = std::fs::read_to_string(&p).unwrap_or_default();
                let have = export::parse_key_list(&cur);
                let mut added = 0;
                for key in k {
                    if !have.contains(&key) {
                        cur.push_str(&format!("{key}\n"));
                        added += 1;
                    }
                }
                let _ = std::fs::write(&p, cur);
                app.dumps.import_report.push((name, tr!("import-keys", n = added), true));
            }
            Ok(Imported::Unsupported(t)) => app.dumps.import_report.push((name, tr!("import-unsupported", kind = t), false)),
            Err(e) => app.dumps.import_report.push((name, e, false)),
        }
    }
    app.dumps.lib.save();
    app.dumps.refresh();
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    batch_export_poll(app);
    let t = app.t.clone();
    // Arrastrar y soltar ficheros o carpetas sobre la ventana.
    let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    if !dropped.is_empty() {
        import_paths(app, dropped);
    }
    w::header(ui, &t, &tr!("nav-dumps"));
    crate::ui::learn::intro(app, ui, "dumps");
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.dumps.query).hint_text(format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("dumps-search"))).desired_width(280.0));
        // diálogo no bloqueante (crate::filedlg)
        if ui.add_enabled(!crate::filedlg::is_open_keyed("dumps-import"), egui::Button::new(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("import")))).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), "dumps-import", crate::filedlg::Pick::OpenMany, rfd::FileDialog::new());
        }
        if let Some(ps) = crate::filedlg::take_keyed("dumps-import")
            && !ps.is_empty()
        {
            import_paths(app, ps);
        }
        if ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-folder"))).clicked() {
            crate::platform::open_external(&crate::platform::dumps_dir().to_string_lossy());
        }
        ui.separator();
        ui.label(RichText::new(tr!("export-as")).color(t.muted));
        egui::ComboBox::from_id_salt("fmt").selected_text(format!(".{}  {}", app.dumps.format.ext(), tr!(app.dumps.format.key()))).show_ui(ui, |ui| {
            for f in Format::ALL {
                ui.selectable_value(&mut app.dumps.format, f, format!(".{}  {}", f.ext(), tr!(f.key()))).on_hover_text(tr!(&format!("{}-desc", f.key())));
            }
        });
        let n = app.dumps.selected.len();
        if ui.add_enabled(n > 0, egui::Button::new(format!("{}  {}", ic::EXPORT, tr!("export-n", n = n)))).clicked() {
            batch_export(ui.ctx());
        }
    });
    if app.dumps.format == Format::Flipper {
        ui.label(RichText::new(tr!("export-no-flipper-note")).small().color(t.muted));
    }
    ui.add_space(12.0);
    if !app.dumps.import_report.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("import-result"));
            for (f, m, ok) in &app.dumps.import_report {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if *ok { ic::CHECK_CIRCLE } else { ic::X_CIRCLE }).color(if *ok { t.success } else { t.warning }));
                    ui.label(RichText::new(f).monospace());
                    ui.label(RichText::new(m).color(t.muted));
                });
            }
        });
        ui.add_space(10.0);
    }
    let rows = app.dumps.lib.filter(&app.dumps.query);
    if rows.is_empty() {
        w::empty(ui, &t, ic::ARCHIVE, &tr!("dumps-empty"), &tr!("dumps-empty-hint"));
        return;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Grid::new("dumps").num_columns(6).striped(true).spacing([16.0, 8.0]).show(ui, |ui| {
            for h in ["", "card", "uid", "label", "date", ""] {
                ui.label(RichText::new(if h.is_empty() { String::new() } else { tr!(&format!("col-{h}")) }).small().color(t.muted));
            }
            ui.end_row();
            for i in rows {
                let e = app.dumps.lib.entries[i].clone();
                let mut sel = app.dumps.selected.contains(&i);
                if ui.checkbox(&mut sel, "").changed() {
                    if sel {
                        app.dumps.selected.insert(i);
                    } else {
                        app.dumps.selected.remove(&i);
                    }
                }
                ui.vertical(|ui| {
                    let kind = tr!(e.kind.key());
                    let card = if e.kind == Kind::Keys {
                        let n: u32 = e.card.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
                        tr!("dump-keys-n", n = n)
                    } else {
                        e.card.clone()
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&card).color(t.text));
                        // El tipo solo si el nombre de la tarjeta no lo dice ya.
                        if e.kind != Kind::Keys && !card.to_lowercase().contains(&kind.to_lowercase()) {
                            ui.label(RichText::new(&kind).small().color(t.muted));
                        }
                    });
                    let file = e.path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    ui.add(egui::Label::new(RichText::new(file).small().monospace().color(t.muted)).wrap_mode(egui::TextWrapMode::Extend));
                });
                ui.label(RichText::new(e.uid.clone().unwrap_or_else(|| "—".into())).monospace().color(t.hex_uid));
                let mut label = e.label.clone();
                let lr = ui.add_sized([150.0, 26.0], egui::TextEdit::singleline(&mut label).hint_text(tr!("add-label")));
                if i == 0 {
                    app.tut_mark(crate::tutorial::Target::DumpLabel, lr.rect);
                }
                if lr.changed() {
                    app.dumps.lib.entries[i].label = label;
                    app.dumps.lib.save();
                }
                if lr.lost_focus() && !app.dumps.lib.entries[i].label.is_empty() {
                    app.tut_event(crate::tutorial::Event::LabelEdited);
                }
                ui.label(RichText::new(date(e.created)).small().color(t.muted));
                ui.horizontal(|ui| {
                    if e.kind == Kind::MifareClassic && app.tut_click(crate::tutorial::Target::DumpOpen, ui.button(tr!("open")))
                        && let Ok(d) = crate::mifare::Dump::load(&e.path).or_else(|_| {
                            std::fs::read(&e.path).map_err(|x| x.to_string()).and_then(|b| match export::import_bytes(&b, &e.path.to_string_lossy()) {
                                Ok(Imported::Mfc(d, _)) => Ok(d),
                                _ => Err(String::new()),
                            })
                        }) {
                            app.hf.set_dump(d, Some(e.path.clone()));
                            app.hf.family = Some("hf mf".into());
                            app.set_section(Section::Hf);
                            app.tut_event(crate::tutorial::Event::DumpOpened);
                        }
                    // Las trazas se abren en el visor de traza (`trace load`).
                    if e.kind == Kind::Trace && ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(tr!("open"))).on_hover_text("trace load").clicked() {
                        super::trace::load_file(app, &e.path);
                    }
                    if e.kind == Kind::MifareClassic && ui.button(tr!("emulate")).on_hover_text("hf mf eload + hf mf sim").clicked() {
                        let size = crate::mifare::Dump::load(&e.path).map(|d| d.size.flag()).unwrap_or("--1k");
                        let load = format!("hf mf eload {size} -f {}", crate::session::quote_path(&e.path.display().to_string()));
                        app.run(&load, super::Job::Quiet);
                        app.sim.selected = Some("hf mf sim".into());
                        app.set_section(Section::Simulate);
                        app.toast(tr!("eload-done"), ToastKind::Info);
                    }
                    if ui.button(ic::TRASH).on_hover_text(tr!("delete")).clicked() {
                        app.dumps.confirm_delete = Some(i);
                    }
                });
                ui.end_row();
                if !e.notes.is_empty() {
                    ui.label("");
                    ui.label(RichText::new(&e.notes).small().color(t.muted));
                    ui.end_row();
                }
            }
        });
    });
    if let Some(i) = app.dumps.confirm_delete {
        let mut done = None;
        egui::Modal::new(egui::Id::unique("del")).show(ui.ctx(), |ui| {
            ui.label(RichText::new(tr!("delete-confirm")).strong());
            if let Some(e) = app.dumps.lib.entries.get(i) {
                ui.label(RichText::new(e.path.to_string_lossy()).monospace().small());
            }
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr!("delete")).color(eframe::egui::Color32::WHITE)).fill(t.danger)).clicked() {
                    done = Some(true);
                }
                if ui.button(tr!("cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(d) = done {
            if d {
                let _ = app.dumps.lib.delete(i);
                app.dumps.lib.save();
                app.dumps.selected.clear();
            }
            app.dumps.confirm_delete = None;
        }
    }
}

fn batch_export(ctx: &egui::Context) {
    // diálogo no bloqueante: se abre aquí y se recoge en `batch_export_poll`.
    crate::filedlg::open_keyed(ctx, "dumps-batch", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
}

/// Recoge la carpeta elegida para la exportación por lotes.
fn batch_export_poll(app: &mut App) {
    let Some(dirs) = crate::filedlg::take_keyed("dumps-batch") else { return };
    let Some(dir) = dirs.into_iter().next() else { return };
    let f = app.dumps.format;
    let mut ok = 0;
    for &i in &app.dumps.selected {
        let Some(e) = app.dumps.lib.entries.get(i) else { continue };
        let Ok(bytes) = std::fs::read(&e.path) else { continue };
        if let Ok(Imported::Mfc(d, _)) = export::import_bytes(&bytes, &e.path.to_string_lossy()) {
            let name = format!("hf-mf-{}{}.{}", d.uid(), f.file_suffix(), f.ext());
            if std::fs::write(dir.join(name), export::export(&d, f)).is_ok() {
                ok += 1;
            }
        }
    }
    app.toast(tr!("exported-n", n = ok), ToastKind::Ok);
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date(0), "1970-01-01 00:00");
        assert_eq!(super::date(1_785_628_800), "2026-08-02 00:00");
    }
}
