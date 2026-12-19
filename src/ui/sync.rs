//! Sincronización con un NAS (carpeta SMB/montada o WebDAV): menú de la
//! biblioteca, ajustes, vista previa y conflictos. El trabajo va en un hilo.

use super::{App, ToastKind};
use crate::icons as ic;
use crate::sync::{self as sy, Kind, Mode, Report, Summary, dsm};
use crate::tr;
use crate::ui::widgets as w;
use age::secrecy::{ExposeSecret, SecretString};
use eframe::egui::{self, RichText};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dlg {
    Settings,
    Preview,
}

pub enum Job {
    Tested(Result<(), sy::Error>),
    Ran { auto: bool, res: Result<Report, sy::Error> },
}

#[derive(Default)]
pub struct SyncUi {
    pub dlg: Option<Dlg>,
    pw: String,
    /// Contraseña solo para esta sesión (si no se recuerda en el sistema).
    session: Option<SecretString>,
    busy: Option<Receiver<Job>>,
    testing: Option<Receiver<Job>>,
    pub preview: Option<Summary>,
    pub test: Option<Result<(), String>>,
    /// Último error o aviso (se ve en el menú y en Ajustes).
    pub error: Option<String>,
    /// (original, copia en conflicto) relativas a la carpeta de volcados.
    pub conflicts: Vec<(String, String)>,
    /// Aviso informativo hasta que se oculta (p. ej. tras cifrar un destino en claro).
    pub notice: Option<String>,
    next_try: u64,
    started: bool,
    /// Contraseña de DSM mientras se escribe (va directa al almacén del sistema).
    dsm_pw: String,
    /// (id de la credencial, ¿está en el almacén?): no se consulta en cada fotograma.
    dsm_stored: Option<(String, bool)>,
    /// Frase de paso del cifrado mientras se escribe (va directa al almacén del sistema).
    crypt_pw: String,
    crypt_pw2: String,
    /// (id del destino, ¿hay frase guardada?).
    crypt_stored: Option<(String, bool)>,
}

impl SyncUi {
    fn clear_pw(&mut self) {
        self.pw.replace_range(.., &"\0".repeat(self.pw.len()));
        self.pw.clear();
        self.dsm_pw.replace_range(.., &"\0".repeat(self.dsm_pw.len()));
        self.dsm_pw.clear();
        for s in [&mut self.crypt_pw, &mut self.crypt_pw2] {
            s.replace_range(.., &"\0".repeat(s.len()));
            s.clear();
        }
    }
    /// Destino nuevo: la contraseña de la sesión era para el anterior.
    fn target_changed(&mut self) {
        self.test = None;
        self.session = None;
        self.clear_pw();
    }
}

pub(super) fn err_text(e: &sy::Error) -> String {
    match e {
        sy::Error::Io(io) => tr!("sy-err-io", err = io.to_string()),
        sy::Error::Net(m) => tr!("sy-err-net", err = m.clone()),
        sy::Error::Http(c) => tr!("sy-err-http", code = *c),
        sy::Error::UnsafePath(p) | sy::Error::TooBig(p) | sy::Error::CryptDamaged(p) => tr!(e.key(), file = p.clone()),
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

/// «Sincronizado hace 3 min» (o «Nunca sincronizado»).
pub fn last_text(last: u64, now: u64) -> String {
    if last == 0 {
        return tr!("sy-never");
    }
    let m = now.saturating_sub(last) / 60;
    match m {
        0..=119 => tr!("sy-last-min", n = m as i64),
        120..=2879 => tr!("sy-last-h", n = (m / 60) as i64),
        _ => tr!("sy-last-d", n = (m / 1440) as i64),
    }
}

pub(super) fn password(app: &App) -> Option<SecretString> {
    let p = &app.settings.sync;
    if p.kind != Kind::WebDav || p.user.trim().is_empty() {
        return None;
    }
    app.sync.session.clone().or_else(|| p.remember.then(|| sy::keyring_get(&p.target_id())).flatten().map(SecretString::from))
}

/// Lanza una sincronización (o su vista previa) en segundo plano.
pub fn start(app: &mut App, mode: Mode, auto: bool) {
    if app.sync.busy.is_some() || !app.settings.sync.configured() {
        return;
    }
    let p = app.settings.sync.clone();
    let pw = password(app);
    let paths = crate::backup::Paths::app();
    let index = app.dumps.lib.clone();
    let state = p.state_path(&paths.data);
    let now = crate::builds::now_secs();
    app.sync.busy = Some(spawn(move || {
        let res = p.open(pw.as_ref().map(|s| s.expose_secret())).and_then(|mut r| sy::run(r.as_mut(), &paths, &index, &state, &sy::Trash::Os, mode, now));
        Job::Ran { auto, res }
    }));
}

fn summary_text(s: &Summary) -> String {
    tr!("sy-summary", up = s.up, down = s.down, conflicts = s.conflicts, deletes = s.deletes)
}

/// Menú «Sincronizar» junto a «Copias».
pub fn menu(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let busy = app.sync.busy.is_some();
    let warn = app.sync.error.is_some() || !app.sync.conflicts.is_empty();
    let icon = if busy { ic::SPINNER } else if warn { ic::WARNING } else { ic::ARROW_CLOCKWISE };
    let mut open: Option<std::path::PathBuf> = None;
    let mut cmp: Option<(std::path::PathBuf, std::path::PathBuf)> = None;
    let r = ui.menu_button(format!("{icon}  {}", tr!("sy-menu")), |ui| {
        ui.set_min_width(280.0);
        let ready = app.settings.sync.configured();
        if ui.add_enabled(!busy && ready, egui::Button::new(format!("{}  {}", ic::ARROW_CLOCKWISE, tr!("sy-now")))).clicked() {
            start(app, Mode::Auto, false);
            ui.close();
        }
        if ui.button(format!("{}  {}", ic::SLIDERS_HORIZONTAL, tr!("sy-configure"))).clicked() {
            app.sync.dlg = Some(Dlg::Settings);
            app.sync.test = None;
            ui.close();
        }
        ui.separator();
        if busy {
            w::spinner_label(ui, &t, &tr!("sy-working"));
        } else {
            let p = &app.settings.sync;
            let s = if !ready { tr!("sy-not-configured") } else { last_text(p.last, crate::builds::now_secs()) };
            ui.label(RichText::new(s).small().color(t.muted));
        }
        if let Some(e) = &app.sync.error {
            ui.label(RichText::new(e).small().color(t.warning));
        }
        if let Some(n) = &app.sync.notice {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}  {n}", ic::INFO)).small());
            if ui.small_button(tr!("sy-notice-hide")).clicked() {
                app.sync.notice = None;
            }
        }
        if !app.sync.conflicts.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(tr!("sy-conflicts", n = app.sync.conflicts.len())).strong().color(t.warning));
            ui.label(RichText::new(tr!("sy-conflicts-tip")).small().color(t.muted));
            let root = crate::platform::dumps_dir();
            for (a, c) in app.sync.conflicts.iter().take(8) {
                ui.horizontal(|ui| {
                    let name = c.rsplit('/').next().unwrap_or(c);
                    ui.label(RichText::new(name).small()).on_hover_text(c);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(tr!("sy-compare")).clicked() {
                            cmp = Some((root.join(a), root.join(c)));
                            ui.close();
                        }
                        if ui.small_button(tr!("sy-open")).clicked() {
                            open = Some(root.join(c));
                            ui.close();
                        }
                    });
                });
            }
            if ui.small_button(tr!("sy-conflicts-clear")).clicked() {
                app.sync.conflicts.clear();
            }
        }
    });
    if warn && !r.response.context_menu_opened() {
        let tip = app.sync.error.clone().unwrap_or_else(|| tr!("sy-conflicts", n = app.sync.conflicts.len()));
        r.response.on_hover_text(tip);
    }
    if let Some(p) = open.filter(|p| p.exists()) {
        super::dumps::open_in_editor(app, &p, false);
    }
    if let Some((a, b)) = cmp.filter(|(a, b)| a.exists() && b.exists()) {
        super::dumps::open_compare(app, a, b);
    }
}

fn settings_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let mut close = false;
    let mut changed = false;
    let mut pick = false;
    let mut test = false;
    let id_before = app.settings.sync.target_id();
    let s = &mut app.sync;
    let p = &mut app.settings.sync;
    egui::Modal::new(egui::Id::unique("sy-settings")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(tr!("sy-title")).size(16.0).strong());
        ui.label(RichText::new(tr!("sy-body")).color(t.muted));
        ui.add_space(10.0);
        changed |= ui.checkbox(&mut p.enabled, tr!("sy-on")).changed();
        // Con WebDAV, DSM y cifrado abiertos no cabe en pantallas bajas: se desplaza.
        let max_h = (ctx.content_rect().height() - 260.0).max(200.0);
        egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.add_enabled_ui(p.enabled, |ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(tr!("sy-where")).strong());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    changed |= ui.selectable_value(&mut p.kind, Kind::Folder, format!("{}  {}", ic::FOLDER, tr!("sy-kind-folder"))).changed();
                    changed |= ui.selectable_value(&mut p.kind, Kind::WebDav, format!("{}  WebDAV", ic::BROADCAST)).changed();
                });
                ui.add_space(6.0);
                match p.kind {
                    Kind::Folder => {
                        let mut text = p.folder.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
                        ui.horizontal(|ui| {
                            let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text(tr!("sy-folder-hint")).desired_width(360.0));
                            if r.changed() {
                                p.folder = (!text.trim().is_empty()).then(|| std::path::PathBuf::from(text.trim()));
                                changed = true;
                            }
                            pick = ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("bk-auto-choose"))).clicked();
                        });
                        ui.label(RichText::new(tr!("sy-folder-tip")).small().color(t.muted));
                    }
                    Kind::WebDav => {
                        egui::Grid::new("sy-dav").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            ui.label(tr!("sy-url"));
                            changed |= ui.add(egui::TextEdit::singleline(&mut p.url).hint_text("https://nas.example:5006/pm3-studio").desired_width(340.0)).changed(); // i18n-ok: ejemplo de URL
                            ui.end_row();
                            ui.label(tr!("sy-user"));
                            changed |= ui.add(egui::TextEdit::singleline(&mut p.user).desired_width(200.0)).changed();
                            ui.end_row();
                            ui.label(tr!("bk-pw"));
                            ui.horizontal(|ui| {
                                let r = ui.add(egui::TextEdit::singleline(&mut s.pw).password(true).desired_width(200.0));
                                if r.changed() {
                                    s.session = (!s.pw.is_empty()).then(|| SecretString::from(s.pw.clone()));
                                }
                                if s.session.is_some() || (p.remember && sy::keyring_get(&p.target_id()).is_some()) {
                                    ui.label(RichText::new(ic::CHECK).color(t.success)).on_hover_text(tr!("sy-pw-ready"));
                                }
                            });
                            ui.end_row();
                        });
                        let mut remember = p.remember;
                        if ui.checkbox(&mut remember, format!("{}  {}", ic::KEY, tr!("sy-remember"))).changed() {
                            changed = true;
                            if remember {
                                match s.session.as_ref() {
                                    Some(pw) if sy::keyring_set(&p.target_id(), pw.expose_secret()) => p.remember = true,
                                    Some(_) => s.test = Some(Err(tr!("bk-auto-pw-fail"))),
                                    None => s.test = Some(Err(tr!("sy-pw-first"))),
                                }
                            } else {
                                sy::keyring_forget(&p.target_id());
                                p.remember = false;
                            }
                        }
                        ui.label(RichText::new(tr!("sy-remember-tip")).small().color(t.muted));
                        let http = p.url.trim().to_ascii_lowercase().starts_with("http://");
                        if http {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("sy-http-warn"))).color(t.warning));
                            changed |= ui.checkbox(&mut p.allow_http, tr!("sy-http-allow")).changed();
                        } else if !p.url.trim().is_empty() && !p.configured() {
                            ui.label(RichText::new(tr!("sy-url-bad")).small().color(t.danger));
                        }
                        ui.add_space(8.0);
                        changed |= dsm_section(ui, &t, s, &mut p.dsm);
                    }
                }
                ui.add_space(8.0);
                changed |= crypt_section(ui, &t, s, p);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let testing = s.testing.is_some();
                    if testing {
                        w::spinner_label(ui, &t, &tr!("sy-testing"));
                    } else if w::action(ui, &t, &tr!("sy-test"), p.configured(), false).clicked() {
                        test = true;
                    }
                    match &s.test {
                        Some(Ok(())) if !testing => {
                            ui.label(RichText::new(format!("{}  {}", ic::CHECK_CIRCLE, tr!("sy-test-ok"))).color(t.success));
                        }
                        Some(Err(e)) if !testing => {
                            ui.label(RichText::new(format!("{}  {e}", ic::WARNING_CIRCLE)).color(t.danger));
                        }
                        _ => {}
                    }
                });
                ui.add_space(10.0);
                ui.label(RichText::new(tr!("sy-when")).strong());
                ui.add_space(4.0);
                changed |= ui.checkbox(&mut p.on_start, tr!("sy-on-start")).changed();
                changed |= ui.checkbox(&mut p.on_close, tr!("sy-on-close")).changed();
                ui.horizontal(|ui| {
                    ui.label(tr!("sy-every"));
                    changed |= ui.add(egui::DragValue::new(&mut p.every_min).range(0..=1440)).changed();
                    ui.label(RichText::new(tr!("sy-every-unit")).small().color(t.muted));
                });
                ui.label(RichText::new(tr!("sy-safety")).small().color(t.muted));
            });
        });
        if let Some(e) = &s.error {
            ui.add_space(6.0);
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
    if app.settings.sync.target_id() != id_before {
        // Destino nuevo: su estado empieza de cero (con vista previa) y el resultado de la prueba ya no vale.
        app.sync.target_changed();
        app.settings.sync.last = 0;
        app.settings.sync.remember = app.settings.sync.remember && sy::keyring_get(&app.settings.sync.target_id()).is_some();
    }
    if pick {
        crate::filedlg::open_keyed(ctx, "sy-dir", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
    }
    if test {
        let p = app.settings.sync.clone();
        let pw = password(app);
        app.sync.test = None;
        app.sync.testing = Some(spawn(move || Job::Tested(p.open(pw.as_ref().map(|s| s.expose_secret())).and_then(|mut r| r.test()))));
    }
    if changed {
        app.settings.save();
    }
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.sync.clear_pw();
        app.sync.dlg = None;
    }
}

/// Longitud mínima de la frase de paso del cifrado en el NAS.
const MIN_PHRASE: usize = 8;

/// Cifrado en el NAS (age): interruptor y frase de paso (solo al almacén del
/// sistema). Devuelve si cambió algo guardable.
fn crypt_section(ui: &mut egui::Ui, t: &crate::theme::Tokens, s: &mut SyncUi, p: &mut sy::Prefs) -> bool {
    let mut changed = ui.checkbox(&mut p.encrypt, format!("{}  {}", ic::LOCK, tr!("sy-enc"))).changed();
    ui.label(RichText::new(tr!("sy-enc-tip")).small().color(t.muted));
    if !p.encrypt {
        return changed;
    }
    let id = p.target_id();
    if s.crypt_stored.as_ref().is_none_or(|(i, _)| *i != id) {
        s.crypt_stored = Some((id.clone(), sy::crypt::keyring_get(&id).is_some()));
    }
    ui.indent("sy-enc-i", |ui| {
        if s.crypt_stored.as_ref().is_some_and(|(_, ok)| *ok) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  {}", ic::KEY, tr!("sy-enc-saved"))).color(t.success));
                if ui.button(tr!("bk-auto-pw-forget")).clicked() {
                    sy::crypt::keyring_forget(&id);
                    s.crypt_stored = Some((id.clone(), false));
                }
            });
        } else {
            ui.label(RichText::new(tr!("sy-enc-phrase")).small().color(t.muted));
            egui::Grid::new("sy-enc-pw").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr!("sy-enc-pass"));
                ui.add(egui::TextEdit::singleline(&mut s.crypt_pw).password(true).desired_width(240.0));
                ui.end_row();
                ui.label(tr!("bk-pw2"));
                ui.add(egui::TextEdit::singleline(&mut s.crypt_pw2).password(true).desired_width(240.0));
                ui.end_row();
            });
            let n = s.crypt_pw.chars().count();
            if n > 0 && n < MIN_PHRASE {
                ui.label(RichText::new(tr!("bk-pw-short", n = MIN_PHRASE)).small().color(t.muted));
            } else if !s.crypt_pw2.is_empty() && s.crypt_pw != s.crypt_pw2 {
                ui.label(RichText::new(tr!("sy-enc-mismatch")).small().color(t.danger));
            }
            let ok = n >= MIN_PHRASE && s.crypt_pw == s.crypt_pw2;
            if w::action(ui, t, &tr!("sy-enc-save"), ok, false).clicked() {
                let saved = sy::crypt::keyring_set(&id, &s.crypt_pw);
                s.crypt_stored = Some((id.clone(), saved));
                if !saved {
                    s.test = Some(Err(tr!("bk-auto-pw-fail")));
                }
                for x in [&mut s.crypt_pw, &mut s.crypt_pw2] {
                    x.replace_range(.., &"\0".repeat(x.len()));
                    x.clear();
                }
                changed = true;
            }
        }
        ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("sy-enc-warn"))).small().color(t.warning));
    });
    changed
}

/// Enlaces de descarga de Synology DSM: host, puerto, usuario, carpeta y
/// contraseña (solo al almacén del sistema). Devuelve si cambió algo guardable.
fn dsm_section(ui: &mut egui::Ui, t: &crate::theme::Tokens, s: &mut SyncUi, d: &mut dsm::Prefs) -> bool {
    let mut changed = false;
    egui::CollapsingHeader::new(RichText::new(format!("{}  {}", ic::LINK, tr!("dsm-section"))).strong()).id_salt("sy-dsm").show(ui, |ui| {
        ui.label(RichText::new(tr!("dsm-body")).small().color(t.muted));
        ui.add_space(4.0);
        egui::Grid::new("sy-dsm-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr!("dsm-host"));
            ui.horizontal(|ui| {
                changed |= ui.add(egui::TextEdit::singleline(&mut d.host).hint_text(tr!("dsm-host-hint")).desired_width(220.0)).changed();
                ui.label(tr!("dsm-port"));
                changed |= ui.add(egui::DragValue::new(&mut d.port).range(1..=65535)).changed();
            });
            ui.end_row();
            ui.label(tr!("sy-user"));
            changed |= ui.add(egui::TextEdit::singleline(&mut d.user).desired_width(200.0)).changed();
            ui.end_row();
            ui.label(tr!("bk-pw"));
            ui.horizontal(|ui| {
                let id = d.id();
                if s.dsm_stored.as_ref().is_none_or(|(i, _)| *i != id) {
                    s.dsm_stored = Some((id.clone(), d.keyring_get().is_some()));
                }
                ui.add(egui::TextEdit::singleline(&mut s.dsm_pw).password(true).desired_width(160.0));
                if ui.add_enabled(!s.dsm_pw.is_empty() && !d.user.trim().is_empty(), egui::Button::new(format!("{}  {}", ic::KEY, tr!("dsm-pw-save")))).clicked() {
                    let ok = d.keyring_set(&s.dsm_pw);
                    s.dsm_pw.replace_range(.., &"\0".repeat(s.dsm_pw.len()));
                    s.dsm_pw.clear();
                    s.dsm_stored = Some((id.clone(), ok));
                    if !ok {
                        s.test = Some(Err(tr!("bk-auto-pw-fail")));
                    }
                }
                if s.dsm_stored.as_ref().is_some_and(|(_, ok)| *ok) {
                    ui.label(RichText::new(ic::CHECK).color(t.success)).on_hover_text(tr!("sy-pw-ready"));
                    if ui.small_button(tr!("dsm-pw-forget")).clicked() {
                        d.keyring_forget();
                        s.dsm_stored = Some((id, false));
                    }
                }
            });
            ui.end_row();
            ui.label(tr!("dsm-folder"));
            changed |= ui.add(egui::TextEdit::singleline(&mut d.folder).desired_width(200.0)).changed();
            ui.end_row();
            ui.label(tr!("dsm-expire"));
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(&mut d.expire_days).range(0..=365)).changed();
                ui.label(RichText::new(tr!("dsm-expire-unit")).small().color(t.muted));
            });
            ui.end_row();
        });
        ui.label(RichText::new(tr!("dsm-pw-tip")).small().color(t.muted));
        if dsm::folder_rel(&d.folder).is_none() {
            ui.label(RichText::new(tr!("dsm-folder-bad")).small().color(t.danger));
        }
        if !d.host.trim().is_empty() && !dsm::valid_host(d.host.trim()) {
            ui.label(RichText::new(tr!("dsm-host-bad")).small().color(t.danger));
        }
        changed |= ui.checkbox(&mut d.http, tr!("dsm-http")).changed();
        if d.http {
            ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("sy-http-warn"))).color(t.warning));
            changed |= ui.checkbox(&mut d.allow_http, tr!("sy-http-allow")).changed();
        }
    });
    changed
}

fn preview_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let Some(s) = app.sync.preview else {
        app.sync.dlg = None;
        return;
    };
    let mut go = false;
    let mut close = false;
    egui::Modal::new(egui::Id::unique("sy-preview")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.label(RichText::new(tr!("sy-preview-title")).size(16.0).strong());
        ui.label(RichText::new(if app.settings.sync.last == 0 { tr!("sy-preview-first") } else { tr!("sy-preview-deletes") }).color(t.muted));
        ui.add_space(10.0);
        egui::Grid::new("sy-pv").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            let mut row = |k: String, v: usize, warn: bool| {
                ui.label(k);
                ui.label(RichText::new(v.to_string()).strong().color(if warn && v > 0 { t.warning } else { t.text }));
                ui.end_row();
            };
            row(tr!("sy-pv-up"), s.up, false);
            row(tr!("sy-pv-down"), s.down, false);
            row(tr!("sy-pv-conflicts"), s.conflicts, true);
            row(tr!("sy-pv-deletes"), s.deletes, true);
            if s.verify > 0 {
                row(tr!("sy-pv-verify"), s.verify, false);
            }
        });
        if s.deletes > 0 {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("sy-pv-trash"))).small().color(t.muted));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w::primary(ui, &t, &tr!("sy-go"), app.sync.busy.is_none()).clicked() {
                go = true;
            }
            if ui.button(tr!("cancel")).clicked() {
                close = true;
            }
        });
    });
    if go {
        app.sync.dlg = None;
        start(app, Mode::Confirmed(s.deletes), false);
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.sync.dlg = None;
        app.sync.preview = None;
    }
}

/// Aplica el índice fusionado sin perder lo editado mientras tanto.
fn apply_index(app: &mut App, ix: crate::library::Library) {
    let cur = &mut app.dumps.lib;
    for e in ix.entries {
        match cur.entries.iter_mut().find(|x| x.path == e.path) {
            Some(x) if x.edited > e.edited => {
                for t in e.tags {
                    if !x.tags.iter().any(|y| y.eq_ignore_ascii_case(&t)) {
                        x.tags.push(t);
                    }
                }
            }
            Some(x) => {
                x.label = e.label;
                x.notes = e.notes;
                x.fav = e.fav;
                x.status = e.status;
                x.edited = e.edited;
                x.tags = e.tags;
            }
            None => cur.entries.push(e),
        }
    }
    cur.log = ix.log;
    cur.save();
}

fn handle(app: &mut App, job: Job) {
    match job {
        Job::Tested(r) => app.sync.test = Some(r.map_err(|e| err_text(&e))),
        Job::Ran { auto, res: Ok(rep) } => {
            if rep.needs_confirm {
                if auto {
                    app.sync.error = Some(tr!("sy-needs-review", summary = summary_text(&rep.summary)));
                } else {
                    app.sync.preview = Some(rep.summary);
                    app.sync.dlg = Some(Dlg::Preview);
                }
                return;
            }
            if let Some(ix) = rep.index {
                apply_index(app, ix);
                app.dumps.refresh();
                app.dumps.lib.save();
            }
            app.settings.sync.last = crate::builds::now_secs();
            app.settings.save();
            app.sync.preview = None;
            if rep.migrated > 0 {
                // Una sola vez: solo la sincronización que cifra un destino en claro lo dice.
                let n = tr!("sy-enc-migrated", n = rep.migrated);
                app.toast(n.clone(), ToastKind::Info);
                app.sync.notice = Some(n);
            }
            for c in rep.conflicts {
                if !app.sync.conflicts.contains(&c) {
                    app.sync.conflicts.push(c);
                }
            }
            app.sync.error = if !rep.failed.is_empty() {
                Some(tr!("sy-failed", n = rep.failed.len(), file = rep.failed[0].0.clone(), err = rep.failed[0].1.clone()))
            } else if rep.truncated {
                Some(tr!("sy-truncated", n = sy::MAX_FILES))
            } else {
                None
            };
            let s = rep.summary;
            if !auto {
                let kind = if app.sync.error.is_some() || s.conflicts > 0 { ToastKind::Error } else { ToastKind::Ok };
                app.toast(tr!("sy-done", summary = summary_text(&s)), kind);
            }
        }
        Job::Ran { res: Err(e), .. } => {
            app.sync.error = Some(err_text(&e));
            app.sync.next_try = crate::builds::now_secs() + 300;
        }
    }
}

fn poll(app: &mut App) {
    if let Some(d) = crate::filedlg::take_keyed("sy-dir").and_then(|v| v.into_iter().next()) {
        app.settings.sync.folder = Some(d);
        app.settings.sync.last = 0;
        app.sync.test = None;
        app.settings.save();
    }
    for testing in [true, false] {
        let slot = if testing { &mut app.sync.testing } else { &mut app.sync.busy };
        let Some(rx) = slot else { continue };
        let Ok(job) = rx.try_recv() else { continue };
        *slot = None;
        handle(app, job);
    }
}

/// Diálogos y sondeo; se llama en cada fotograma de la biblioteca.
pub fn show(app: &mut App, ctx: &egui::Context) {
    poll(app);
    match app.sync.dlg {
        Some(Dlg::Settings) => settings_dialog(app, ctx),
        Some(Dlg::Preview) => preview_dialog(app, ctx),
        None => {}
    }
}

/// Sincronización al arrancar y periódica. Se llama en cada fotograma.
pub fn tick(app: &mut App) {
    if app.sync.busy.is_some() || app.sync.testing.is_some() {
        poll(app);
        return;
    }
    let p = &app.settings.sync;
    if app.e2e.is_some() || !p.enabled || !p.configured() {
        return;
    }
    let now = crate::builds::now_secs();
    let first = !std::mem::replace(&mut app.sync.started, true) && p.on_start;
    if (first || p.due(now)) && now >= app.sync.next_try {
        app.sync.next_try = now + 60;
        start(app, Mode::Auto, true);
    }
}

/// Sincronización al cerrar (si está activada). Espera como mucho 30 s.
pub fn on_exit(app: &mut App) {
    let p = &app.settings.sync;
    if app.e2e.is_some() || !p.enabled || !p.on_close || !p.configured() {
        return;
    }
    if app.sync.busy.is_none() {
        start(app, Mode::Auto, true);
    }
    if let Some(rx) = app.sync.busy.take()
        && let Ok(job) = rx.recv_timeout(std::time::Duration::from_secs(30))
    {
        handle(app, job);
    }
}

/// Bloque de Ajustes: estado y accesos a configurar y sincronizar.
pub fn settings_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let p = &app.settings.sync;
    let target = match p.kind {
        Kind::Folder => p.folder.as_ref().map(|d| crate::platform::shown(&d.display().to_string())),
        Kind::WebDav => (!p.url.trim().is_empty()).then(|| sy::webdav::strip_userinfo(p.url.trim())),
    };
    let status = if !p.enabled { tr!("sy-off") } else if !p.configured() { tr!("sy-not-configured") } else { last_text(p.last, crate::builds::now_secs()) };
    ui.label(RichText::new(tr!("sy-body")).small().color(t.muted));
    ui.add_space(4.0);
    if let Some(tg) = target {
        ui.label(RichText::new(tg).monospace().small());
    }
    ui.label(RichText::new(status).small().color(t.muted));
    if let Some(e) = &app.sync.error {
        ui.label(RichText::new(e).small().color(t.warning));
    }
    ui.horizontal(|ui| {
        if ui.button(format!("{}  {}", ic::SLIDERS_HORIZONTAL, tr!("sy-configure"))).clicked() {
            app.set_section(super::Section::Dumps);
            app.sync.dlg = Some(Dlg::Settings);
            app.sync.test = None;
        }
        let ready = app.settings.sync.configured() && app.sync.busy.is_none();
        if ui.add_enabled(ready, egui::Button::new(format!("{}  {}", ic::ARROW_CLOCKWISE, tr!("sy-now")))).clicked() {
            app.set_section(super::Section::Dumps);
            start(app, Mode::Auto, false);
        }
    });
}

/// Estados e2e: `sy-settings`, `sy-webdav`, `sy-preview`.
pub fn e2e_state(app: &mut App, state: &str) {
    let s = &mut app.sync;
    s.dlg = None;
    s.test = None;
    let p = &mut app.settings.sync;
    p.enabled = true;
    p.encrypt = false;
    match state {
        "sy-settings" => {
            p.kind = Kind::Folder;
            p.folder = Some(std::path::PathBuf::from(r"\\nas\pm3-studio")); // i18n-ok: ruta de ejemplo
            p.on_start = true;
            p.every_min = 15;
            p.encrypt = true;
            s.dlg = Some(Dlg::Settings);
            s.test = Some(Ok(()));
        }
        "sy-webdav" => {
            p.kind = Kind::WebDav;
            p.url = "http://nas.local:5005/pm3-studio".into(); // i18n-ok: URL de ejemplo
            p.user = "pm3".into(); // i18n-ok: usuario de ejemplo
            s.dlg = Some(Dlg::Settings);
            s.test = Some(Err(tr!("sy-err-auth")));
        }
        "sy-preview" => {
            p.last = 0;
            s.preview = Some(Summary { up: 5, down: 2, conflicts: 1, verify: 0, deletes: 0 });
            s.dlg = Some(Dlg::Preview);
        }
        _ => {
            p.kind = Kind::Folder;
            p.folder = Some(std::path::PathBuf::from(r"\\nas\pm3-studio")); // i18n-ok: ruta de ejemplo
            p.last = crate::builds::now_secs() - 180;
            s.conflicts = vec![("Portal-dump.bin".into(), "Portal (conflicto 2026-12-17)-dump.bin".into())]; // i18n-ok: nombres de ejemplo
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_sync_target_change_forgets_session_password() {
        let mut s = SyncUi { pw: "s3cr3t".into(), session: Some(SecretString::from("s3cr3t")), test: Some(Ok(())), ..Default::default() };
        s.target_changed();
        assert!(s.session.is_none() && s.pw.is_empty() && s.test.is_none());
    }
}
