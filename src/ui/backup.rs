//! Copias de seguridad de la biblioteca: crear, restaurar y copias automáticas.
//! El trabajo pesado (comprimir, cifrar, comprobar) va en un hilo aparte.

use super::{App, ToastKind};
use crate::backup::{self as bk, Mode, Paths, Preview};
use age::secrecy::{ExposeSecret, SecretString};
use crate::icons as ic;
use crate::tr;
use crate::ui::widgets as w;
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

/// Contraseña mínima (age usa scrypt; lo demás lo decide el usuario).
const MIN_PW: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dlg {
    Create,
    Restore,
    Auto,
}

pub enum Job {
    /// Ruta y si la copia se cortó en el tope de ficheros.
    Created(Result<(PathBuf, bool), bk::Error>),
    Previewed(PathBuf, Result<Preview, bk::Error>),
    Restored(Result<bk::Outcome, bk::Error>),
    Auto(Result<bool, bk::Error>),
}

#[derive(Default)]
pub struct BackupUi {
    pub dlg: Option<Dlg>,
    pw: String,
    pw2: String,
    pub include_keys: bool,
    pub encrypt: bool,
    pub mode: Option<Mode>,
    pub src: Option<PathBuf>,
    pub src_encrypted: bool,
    pub preview: Option<Preview>,
    pub error: Option<String>,
    busy: Option<Receiver<Job>>,
    auto: Option<Receiver<Job>>,
    /// Aviso de la última copia automática que no se pudo hacer.
    pub auto_warn: Option<String>,
    next_try: u64,
    /// Ya se limpió `backups-safety` al arrancar.
    safety_cleaned: bool,
}

impl BackupUi {
    fn clear_pw(&mut self) {
        // Mejor esfuerzo: sobrescribe antes de soltar la memoria.
        for s in [&mut self.pw, &mut self.pw2] {
            s.replace_range(.., &"\0".repeat(s.len()));
            s.clear();
        }
    }
    fn close(&mut self) {
        self.clear_pw();
        self.dlg = None;
        self.preview = None;
        self.src = None;
        self.error = None;
        self.mode = None;
    }
}

fn err_text(e: &bk::Error) -> String {
    match e {
        bk::Error::Io(io) => tr!("bk-err-io", err = io.to_string()),
        bk::Error::NewerVersion(v) => tr!("bk-err-version", v = *v),
        bk::Error::UnsafePath(p) | bk::Error::Hash(p) => tr!(e.key(), file = p.clone()),
        _ => tr!(e.key()),
    }
}

fn spawn(f: impl FnOnce() -> Job + Send + 'static) -> Receiver<Job> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

/// «Última copia: hace 2 días» (o `None` si nunca).
pub fn last_text(last: u64, now: u64) -> Option<String> {
    (last > 0).then(|| tr!("bk-last", days = (now.saturating_sub(last) / 86400) as i64))
}

/// Menú «Copias» de la barra de la biblioteca.
pub fn menu(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let busy = app.dumps.bk.busy.is_some();
    let warn = app.dumps.bk.auto_warn.is_some();
    let icon = if warn { ic::WARNING } else { ic::ARCHIVE };
    let r = ui.menu_button(format!("{icon}  {}", tr!("bk-menu")), |ui| {
        ui.set_min_width(240.0);
        if ui.add_enabled(!busy, egui::Button::new(format!("{}  {}", ic::ARCHIVE, tr!("bk-create")))).clicked() {
            app.dumps.bk.close();
            app.dumps.bk.dlg = Some(Dlg::Create);
            ui.close();
        }
        if ui.add_enabled(!busy && !crate::filedlg::is_open_keyed("bk-src"), egui::Button::new(format!("{}  {}", ic::UPLOAD, tr!("bk-restore")))).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), "bk-src", crate::filedlg::Pick::Open, rfd::FileDialog::new().add_filter(tr!("bk-filter"), &["zip", "age"]));
            ui.close();
        }
        ui.separator();
        if ui.button(format!("{}  {}", ic::CLOCK, tr!("bk-auto"))).clicked() {
            app.dumps.bk.close();
            app.dumps.bk.dlg = Some(Dlg::Auto);
            ui.close();
        }
        let p = &app.settings.backup;
        let status = if !p.auto { tr!("bk-auto-off") } else { last_text(p.last, crate::builds::now_secs()).unwrap_or_else(|| tr!("bk-never")) };
        ui.label(RichText::new(status).small().color(t.muted));
        if let Some(wn) = &app.dumps.bk.auto_warn {
            ui.label(RichText::new(wn).small().color(t.warning));
        }
    });
    if warn {
        r.response.on_hover_text(app.dumps.bk.auto_warn.clone().unwrap_or_default());
    }
}

fn pw_fields(ui: &mut egui::Ui, t: &crate::theme::Tokens, pw: &mut String, pw2: &mut String) -> bool {
    egui::Grid::new("bk-pw").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr!("bk-pw"));
        ui.add(egui::TextEdit::singleline(pw).password(true).desired_width(240.0));
        ui.end_row();
        ui.label(tr!("bk-pw2"));
        ui.add(egui::TextEdit::singleline(pw2).password(true).desired_width(240.0));
        ui.end_row();
    });
    let ok = pw.chars().count() >= MIN_PW && pw == pw2;
    let hint = if pw.is_empty() {
        None
    } else if pw.chars().count() < MIN_PW {
        Some((tr!("bk-pw-short", n = MIN_PW), t.muted))
    } else if !pw2.is_empty() && pw != pw2 {
        Some((tr!("bk-pw-mismatch"), t.danger))
    } else {
        None
    };
    if let Some((h, c)) = hint {
        ui.label(RichText::new(h).small().color(c));
    }
    ui.add_space(2.0);
    ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("bk-pw-lost"))).small().color(t.warning));
    ok
}

fn paths_and_index(app: &App) -> (Paths, crate::library::Library) {
    (Paths::app(), app.dumps.lib.clone())
}

fn create_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let busy = app.dumps.bk.busy.is_some();
    let mut close = false;
    let mut go = false;
    let n = app.dumps.lib.entries.len();
    let b = &mut app.dumps.bk;
    egui::Modal::new(egui::Id::unique("bk-create")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.label(RichText::new(tr!("bk-create-title")).size(16.0).strong());
        ui.label(RichText::new(tr!("bk-create-body", n = n)).color(t.muted));
        ui.add_space(10.0);
        ui.checkbox(&mut b.include_keys, tr!("bk-include-keys"));
        ui.indent("bk-k", |ui| {
            ui.add_space(2.0);
            ui.label(RichText::new(tr!("bk-include-keys-tip")).small().color(if b.include_keys { t.warning } else { t.muted }));
        });
        ui.add_space(8.0);
        ui.checkbox(&mut b.encrypt, format!("{}  {}", ic::LOCK, tr!("bk-encrypt")));
        let mut ok = true;
        if b.encrypt {
            ui.indent("bk-e", |ui| ok = pw_fields(ui, &t, &mut b.pw, &mut b.pw2));
        } else if b.include_keys {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("bk-suggest-encrypt"))).color(t.warning));
        }
        if let Some(e) = &b.error {
            ui.add_space(4.0);
            ui.label(RichText::new(e).color(t.danger));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!busy, egui::Button::new(tr!("cancel"))).clicked() {
                close = true;
            }
            if busy {
                w::spinner_label(ui, &t, &tr!("bk-working"));
            } else if w::primary(ui, &t, &tr!("bk-create-go"), ok && !crate::filedlg::is_open_keyed("bk-dest")).clicked() {
                go = true;
            }
        });
    });
    if go {
        crate::filedlg::open_keyed(ctx, "bk-dest", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
    }
    if close {
        app.dumps.bk.close();
    }
}

fn restore_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let busy = app.dumps.bk.busy.is_some();
    let (mut close, mut open, mut run) = (false, false, false);
    let b = &mut app.dumps.bk;
    let name = b.src.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    egui::Modal::new(egui::Id::unique("bk-restore")).show(ctx, |ui| {
        ui.set_width(500.0);
        ui.label(RichText::new(tr!("bk-restore-title")).size(16.0).strong());
        ui.label(RichText::new(&name).monospace().small().color(t.muted));
        ui.add_space(10.0);
        match &b.preview {
            None if b.src_encrypted => {
                ui.label(format!("{}  {}", ic::LOCK, tr!("bk-restore-locked")));
                ui.add_space(4.0);
                let r = ui.add(egui::TextEdit::singleline(&mut b.pw).password(true).hint_text(tr!("bk-pw")).desired_width(260.0));
                open = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !b.pw.is_empty();
            }
            None => {}
            Some(pv) => {
                let m = &pv.manifest;
                egui::Grid::new("bk-pv").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: String, v: String| {
                        ui.label(RichText::new(k).color(t.muted));
                        ui.label(v);
                        ui.end_row();
                    };
                    row(ui, tr!("bk-pv-created"), super::dumps::human(m.created));
                    row(ui, tr!("bk-pv-dumps"), tr!("bk-pv-dumps-v", n = m.dumps, f = m.folders));
                    row(ui, tr!("bk-pv-siblings"), m.siblings.to_string());
                    row(ui, tr!("bk-pv-keys"), if pv.has_keys { m.keys.to_string() } else { tr!("bk-pv-nokeys") });
                    row(ui, tr!("bk-pv-app"), format!("PM3 Studio {}", m.app_version));
                    row(ui, tr!("bk-pv-check"), format!("{}  {}", ic::CHECK, tr!("bk-pv-check-ok", n = m.files.len())));
                });
                ui.add_space(10.0);
                ui.label(RichText::new(tr!("bk-mode")).strong());
                for (mode, title, tip) in [(Mode::Merge, "bk-merge", "bk-merge-tip"), (Mode::Replace, "bk-replace", "bk-replace-tip")] {
                    ui.radio_value(&mut b.mode, Some(mode), tr!(title));
                    ui.indent(title, |ui| {
                        ui.label(RichText::new(tr!(tip)).small().color(t.muted));
                    });
                }
            }
        }
        if let Some(e) = &b.error {
            ui.add_space(4.0);
            ui.label(RichText::new(e).color(t.danger));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!busy, egui::Button::new(tr!("cancel"))).clicked() {
                close = true;
            }
            if busy {
                w::spinner_label(ui, &t, &tr!("bk-checking"));
            } else if b.preview.is_none() {
                if b.src_encrypted && w::primary(ui, &t, &tr!("bk-unlock"), !b.pw.is_empty()).clicked() {
                    open = true;
                }
            } else {
                let label = if b.mode == Some(Mode::Replace) { tr!("bk-replace-go") } else { tr!("bk-restore-go") };
                let resp = if b.mode == Some(Mode::Replace) { w::danger(ui, &t, &label, true) } else { w::primary(ui, &t, &label, b.mode.is_some()) };
                run = resp.clicked();
            }
        });
    });
    let b = &mut app.dumps.bk;
    if open && let Some(p) = b.src.clone() {
        b.error = None;
        // La copia va a una SecretString, que se borra de memoria al soltarse.
        let pw = SecretString::from(b.pw.clone());
        b.busy = Some(spawn(move || Job::Previewed(p.clone(), bk::preview(&p, Some(pw.expose_secret()), &crate::platform::data_dir()))));
    }
    if run && let (Some(p), Some(mode)) = (b.src.clone(), b.mode) {
        b.error = None;
        let pw = (!b.pw.is_empty()).then(|| SecretString::from(b.pw.clone()));
        let paths = Paths::app();
        b.busy = Some(spawn(move || Job::Restored(bk::restore(&p, pw.as_ref().map(|s| s.expose_secret()), mode, &paths, crate::builds::now_secs()))));
    }
    if close {
        app.dumps.bk.close();
    }
}

fn auto_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let mut close = false;
    let mut changed = false;
    let mut pick = false;
    let b = &mut app.dumps.bk;
    let p = &mut app.settings.backup;
    egui::Modal::new(egui::Id::unique("bk-auto")).show(ctx, |ui| {
        ui.set_width(500.0);
        ui.label(RichText::new(tr!("bk-auto-title")).size(16.0).strong());
        ui.label(RichText::new(tr!("bk-auto-body")).color(t.muted));
        ui.add_space(10.0);
        changed |= ui.checkbox(&mut p.auto, tr!("bk-auto-on")).changed();
        ui.add_enabled_ui(p.auto, |ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(tr!("bk-auto-where")).strong());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let shown = p.dir.as_ref().map(|d| crate::platform::shown(&d.display().to_string())).unwrap_or_else(|| tr!("bk-auto-nodir"));
                ui.label(RichText::new(shown).monospace().small());
                pick = ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("bk-auto-choose"))).clicked();
            });
            if let Some(d) = &p.dir
                && !d.is_dir()
            {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("bk-auto-unreachable"))).small().color(t.warning));
            }
            ui.add_space(14.0);
            ui.label(RichText::new(tr!("bk-auto-when")).strong());
            ui.add_space(4.0);
            changed |= ui.checkbox(&mut p.on_close, tr!("bk-auto-close")).changed();
            egui::Grid::new("bk-auto-sched").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr!("bk-auto-every"));
                changed |= ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut p.every_days).range(0..=90)).changed();
                ui.label(RichText::new(tr!("bk-auto-days")).small().color(t.muted));
                ui.end_row();
                ui.label(tr!("bk-auto-keep"));
                changed |= ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut p.keep).range(1..=100)).changed();
                ui.label(RichText::new(tr!("bk-auto-keep-tip")).small().color(t.muted));
                ui.end_row();
            });
            ui.add_space(14.0);
            ui.label(RichText::new(tr!("bk-auto-what")).strong());
            ui.add_space(4.0);
            changed |= ui.checkbox(&mut p.include_keys, tr!("bk-include-keys")).changed();
            changed |= ui.checkbox(&mut p.encrypt, format!("{}  {}", ic::LOCK, tr!("bk-encrypt"))).changed();
            if p.encrypt {
                ui.indent("bk-auto-e", |ui| {
                    if p.remember {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}  {}", ic::KEY, tr!("bk-auto-pw-saved"))).color(t.success));
                            if ui.button(tr!("bk-auto-pw-forget")).clicked() {
                                bk::keyring_forget();
                                p.remember = false;
                                changed = true;
                            }
                        });
                    } else {
                        ui.label(RichText::new(tr!("bk-auto-pw-why")).small().color(t.muted));
                        let ok = pw_fields(ui, &t, &mut b.pw, &mut b.pw2);
                        if w::action(ui, &t, &tr!("bk-auto-pw-save"), ok, false).clicked() {
                            if bk::keyring_set(&b.pw) {
                                p.remember = true;
                                changed = true;
                                b.error = None;
                            } else {
                                b.error = Some(tr!("bk-auto-pw-fail"));
                            }
                            b.clear_pw();
                        }
                    }
                });
            } else if p.include_keys {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("bk-suggest-encrypt"))).small().color(t.warning));
            }
            let now = crate::builds::now_secs();
            let status = last_text(p.last, now).unwrap_or_else(|| tr!("bk-never"));
            ui.add_space(6.0);
            ui.label(RichText::new(status).small().color(t.muted));
        });
        // Fuera del interruptor: las carpetas apartadas existen aunque no haya copias automáticas.
        ui.add_space(14.0);
        ui.label(RichText::new(tr!("bk-safety-title")).strong());
        ui.add_space(4.0);
        egui::Grid::new("bk-safety").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr!("bk-auto-keep"));
            changed |= ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut p.safety_keep).range(1..=100)).changed();
            ui.label(RichText::new(tr!("bk-safety-folders")).small().color(t.muted));
            ui.end_row();
            ui.label(tr!("bk-safety-days"));
            changed |= ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut p.safety_days).range(0..=3650)).changed();
            ui.label(RichText::new(tr!("bk-safety-days-unit")).small().color(t.muted));
            ui.end_row();
        });
        ui.label(RichText::new(tr!("bk-safety-tip")).small().color(t.muted));
        if let Some(e) = b.error.as_ref().or(b.auto_warn.as_ref()) {
            ui.label(RichText::new(e).small().color(t.warning));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w::primary(ui, &t, &tr!("bk-done"), true).clicked() {
                close = true;
            }
        });
    });
    if pick {
        crate::filedlg::open_keyed(ctx, "bk-auto-dir", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
    }
    if changed {
        app.settings.save();
    }
    if close {
        app.dumps.bk.close();
    }
}

/// Recoge diálogos de ficheros y resultados de los hilos.
fn poll(app: &mut App) {
    if let Some(d) = crate::filedlg::take_keyed("bk-dest").and_then(|v| v.into_iter().next()) {
        let (paths, index) = paths_and_index(app);
        let b = &mut app.dumps.bk;
        let o_keys = b.include_keys;
        let pw = b.encrypt.then(|| SecretString::from(std::mem::take(&mut b.pw)));
        b.clear_pw();
        b.busy = Some(spawn(move || Job::Created(bk::create(&d, &paths, &index, &bk::Options { include_keys: o_keys, password: pw.as_ref().map(|s| s.expose_secret()) }, crate::builds::now_secs()).map(|(p, m)| (p, m.truncated)))));
    }
    if let Some(d) = crate::filedlg::take_keyed("bk-auto-dir").and_then(|v| v.into_iter().next()) {
        app.settings.backup.dir = Some(d);
        app.dumps.bk.auto_warn = None;
        app.settings.save();
    }
    if let Some(p) = crate::filedlg::take_keyed("bk-src").and_then(|v| v.into_iter().next()) {
        let b = &mut app.dumps.bk;
        b.close();
        b.dlg = Some(Dlg::Restore);
        b.mode = Some(Mode::Merge);
        b.src_encrypted = bk::is_encrypted(&p).unwrap_or(false);
        b.src = Some(p.clone());
        if !b.src_encrypted {
            b.busy = Some(spawn(move || Job::Previewed(p.clone(), bk::preview(&p, None, &crate::platform::data_dir()))));
        }
    }
    for auto in [false, true] {
        let slot = if auto { &mut app.dumps.bk.auto } else { &mut app.dumps.bk.busy };
        let Some(rx) = slot else { continue };
        let Ok(job) = rx.try_recv() else { continue };
        *slot = None;
        handle(app, job);
    }
}

fn handle(app: &mut App, job: Job) {
    match job {
        Job::Created(Ok((p, truncated))) => {
            app.dumps.bk.close();
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if truncated {
                app.toast(format!("{}\n{}", tr!("bk-created", name = name), tr!("bk-truncated", n = bk::MAX_FILES)), ToastKind::Error);
            } else {
                app.toast(tr!("bk-created", name = name), ToastKind::Ok);
            }
        }
        Job::Previewed(p, Ok(pv)) if app.dumps.bk.src.as_ref() == Some(&p) => app.dumps.bk.preview = Some(pv),
        Job::Previewed(..) => {
            if let Job::Previewed(_, Err(e)) = job {
                app.dumps.bk.error = Some(err_text(&e));
            }
        }
        Job::Restored(Ok(o)) => {
            app.dumps.bk.close();
            if let Some(prev) = o.previous.clone() {
                // Tras «Sustituir»: limpieza de las carpetas apartadas antiguas, nunca la recién creada.
                clean_safety_bg(&app.settings.backup, Some(prev));
            }
            app.dumps.lib = crate::library::Library::load();
            app.dumps.refresh();
            app.dumps.sel.clear();
            app.keys = crate::keystore::Store::load();
            app.toast(tr!("bk-restored", n = o.added, s = o.skipped), ToastKind::Ok);
        }
        Job::Created(Err(e)) | Job::Restored(Err(e)) => app.dumps.bk.error = Some(err_text(&e)),
        Job::Auto(r) => match r {
            Ok(truncated) => {
                app.settings.backup.last = crate::builds::now_secs();
                app.dumps.bk.auto_warn = truncated.then(|| tr!("bk-truncated", n = bk::MAX_FILES));
                app.settings.save();
            }
            Err(e) => app.dumps.bk.auto_warn = Some(auto_err(&e)),
        },
    }
}

fn auto_err(e: &bk::Error) -> String {
    match e {
        bk::Error::NeedPassword => tr!("bk-auto-skip-pw"),
        bk::Error::Io(_) => tr!("bk-auto-unreachable"),
        e => err_text(e),
    }
}

/// Diálogos y sondeo; se llama en cada fotograma de la biblioteca.
pub fn show(app: &mut App, ctx: &egui::Context) {
    poll(app);
    match app.dumps.bk.dlg {
        Some(Dlg::Create) => create_dialog(app, ctx),
        Some(Dlg::Restore) => restore_dialog(app, ctx),
        Some(Dlg::Auto) => auto_dialog(app, ctx),
        None => {}
    }
}

/// Borra en segundo plano las carpetas `backups-safety/dumps-<ts>` que sobran.
fn clean_safety_bg(p: &bk::Prefs, protect: Option<PathBuf>) {
    let p = p.clone();
    let data = crate::platform::data_dir();
    std::thread::spawn(move || {
        let _ = p.clean_safety(&data, crate::builds::now_secs(), protect.as_deref());
    });
}

/// Copia periódica en segundo plano (si toca). Se llama en cada fotograma.
pub fn tick(app: &mut App) {
    if app.e2e.is_none() && !std::mem::replace(&mut app.dumps.bk.safety_cleaned, true) {
        clean_safety_bg(&app.settings.backup, None);
    }
    if app.e2e.is_some() || app.dumps.bk.auto.is_some() {
        if app.dumps.bk.auto.is_some() {
            poll(app);
        }
        return;
    }
    let now = crate::builds::now_secs();
    let p = app.settings.backup.clone();
    // Un fallo no se reintenta en bucle: se espera una hora.
    if p.due(now) && now >= app.dumps.bk.next_try {
        app.dumps.bk.next_try = now + 3600;
        let (paths, index) = paths_and_index(app);
        app.dumps.bk.auto = Some(spawn(move || Job::Auto(bk::run_auto(&p, &paths, &index, now).map(|(_, m)| m.truncated))));
    }
}

/// Copia al cerrar (si está activada). Espera como mucho 20 s.
pub fn on_exit(app: &mut App) {
    let p = app.settings.backup.clone();
    if app.e2e.is_some() || !p.auto || !p.on_close || p.dir.is_none() {
        return;
    }
    let (paths, index) = paths_and_index(app);
    let now = crate::builds::now_secs();
    let rx = spawn(move || Job::Auto(bk::run_auto(&p, &paths, &index, now).map(|(_, m)| m.truncated)));
    if let Ok(Job::Auto(Ok(_))) = rx.recv_timeout(std::time::Duration::from_secs(20)) {
        app.settings.backup.last = now;
    }
}

/// Estados e2e: `bk-create`, `bk-restore`, `bk-auto`.
pub fn e2e_state(app: &mut App, state: &str) {
    let b = &mut app.dumps.bk;
    b.close();
    match state {
        "bk-create" => {
            b.dlg = Some(Dlg::Create);
            b.include_keys = true;
            b.encrypt = true;
            b.pw = "contraseña-larga".into(); // i18n-ok: dato de ejemplo
            b.pw2 = "contraseña-larg".into(); // i18n-ok: dato de ejemplo
        }
        "bk-restore" => {
            let m = bk::Manifest { format: bk::FORMAT.into(), version: bk::FORMAT_VERSION, app_version: env!("CARGO_PKG_VERSION").into(), created: crate::builds::now_secs() - 2 * 86400, dumps: 7, siblings: 3, folders: 2, keys: 14, files: vec![Default::default(); 11], truncated: false };
            b.dlg = Some(Dlg::Restore);
            b.src = Some(PathBuf::from("pm3-studio-backup-2026-12-15-1930.zip.age")); // i18n-ok: nombre de fichero
            b.src_encrypted = true;
            b.mode = Some(Mode::Replace);
            b.preview = Some(Preview { manifest: m, encrypted: true, has_keys: true });
        }
        "bk-auto" => {
            b.dlg = Some(Dlg::Auto);
            let p = &mut app.settings.backup;
            p.auto = true;
            p.dir = Some(PathBuf::from(r"\\nas\copias\pm3-studio")); // i18n-ok: ruta de ejemplo
            p.on_close = true;
            p.every_days = 7;
            p.keep = 5;
            p.include_keys = true;
            p.encrypt = true;
            p.remember = true;
            p.last = crate::builds::now_secs() - 2 * 86400;
        }
        _ => {}
    }
}
