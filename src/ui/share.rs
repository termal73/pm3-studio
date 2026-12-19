//! Compartir un volcado por enlace e importarlo desde un enlace pegado.
//! El formato y el cifrado están en `crate::share`; aquí solo los diálogos.
//! Nunca se registran enlaces, claves ni contenidos: solo el suceso «Compartido».

use super::{App, ToastKind};
use crate::icons as ic;
use crate::library as lib;
use crate::share::{self as sh, Error, Link, Mode, Shared};
use crate::tr;
use crate::ui::widgets as w;
use age::secrecy::{ExposeSecret, SecretString};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use zeroize::Zeroize;

const MIN_PW: usize = 8;
/// Módulos de margen alrededor del QR (lo que pide la norma).
const QUIET: usize = 4;
/// Claves que un solo enlace puede añadir al diccionario de usuario (el mismo
/// tope que las importaciones de ficheros).
const MAX_KEYS: usize = crate::export::MAX_IMPORT_KEYS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Prot {
    #[default]
    Embedded,
    Separate,
    Password,
}

enum Job {
    Encoded(Result<Link, Error>),
    Decoded(Result<Shared, Error>),
}

#[derive(Default)]
pub struct ShareUi {
    /// Volcado que se comparte (diálogo «Compartir» abierto).
    src: Option<PathBuf>,
    key_file: Option<PathBuf>,
    include_key: bool,
    prot: Prot,
    pw: String,
    pw2: String,
    link: Option<Link>,
    qr: Option<(usize, Vec<bool>)>,
    tex: Option<egui::TextureHandle>,
    error: Option<String>,
    /// Diálogo «Importar desde enlace» abierto.
    import: bool,
    text: String,
    secret: String,
    parsed: Option<Result<Mode, Error>>,
    /// Si el enlace ya trae la clave dentro.
    has_key: bool,
    got: Option<Shared>,
    /// Tipo detectado en los bytes descifrados (no el que dice el enlace).
    got_kind: Option<lib::Kind>,
    /// Claves que la importación añadiría al diccionario.
    got_keys: usize,
    busy: Option<Receiver<Job>>,
}

fn wipe(s: &mut String) {
    s.zeroize();
}

impl ShareUi {
    fn close(&mut self) {
        for s in [&mut self.pw, &mut self.pw2, &mut self.text, &mut self.secret] {
            wipe(s);
        }
        // Link (SecretString) y Shared se borran de memoria al soltarse.
        *self = Self::default();
    }
}

fn spawn(f: impl FnOnce() -> Job + Send + 'static) -> Receiver<Job> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

fn err_text(e: &Error) -> String {
    tr!(e.key())
}

/// Fichero de claves junto al volcado (`<base>-key.bin`), si existe.
pub(super) fn key_file_of(p: &Path) -> Option<PathBuf> {
    lib::siblings(p).into_iter().skip(1).find(|q| q.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with("-key.bin")))
}

/// Abre el diálogo «Compartir» para un volcado de la biblioteca.
pub fn open(app: &mut App, p: &Path) {
    let s = &mut app.dumps.share;
    s.close();
    s.key_file = key_file_of(p);
    s.src = Some(p.to_path_buf());
}

/// Abre «Importar desde enlace», con el enlace ya pegado si viene de fuera.
pub fn open_import(app: &mut App, text: Option<String>) {
    let s = &mut app.dumps.share;
    s.close();
    s.import = true;
    if let Some(t) = text {
        s.text = t;
        reparse(s);
    }
}

fn reparse(s: &mut ShareUi) {
    s.got = None;
    s.got_kind = None;
    s.got_keys = 0;
    s.error = None;
    if s.text.trim().is_empty() {
        s.parsed = None;
        return;
    }
    match sh::parse(&s.text) {
        Ok(p) => {
            s.has_key = p.key.is_some();
            s.parsed = Some(Ok(p.mode));
        }
        Err(e) => s.parsed = Some(Err(e)),
    }
}

/// Lo que viaja: metadatos de la entrada de la biblioteca y los bytes.
fn build(app: &App, p: &Path, key: Option<&Path>) -> Result<Shared, String> {
    let e = app.dumps.lib.entries.iter().find(|e| e.path == p).ok_or_else(|| tr!("share-err-invalid"))?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let data = std::fs::read(p).map_err(|e| tr!("sh-err-read", err = e.to_string()))?;
    let (key_name, key) = match key {
        Some(k) => (k.file_name().map(|n| n.to_string_lossy().to_string()), Some(std::fs::read(k).map_err(|e| tr!("sh-err-read", err = e.to_string()))?)),
        None => (None, None),
    };
    let uid = e.uid.as_deref().map(lib::norm_uid).filter(|u| !u.is_empty() && u.len() <= 64);
    let label: String = e.label.chars().filter(|c| !c.is_control()).take(200).collect();
    Ok(Shared { meta: sh::Meta { kind: e.kind.key().into(), uid, label, name, key_name, ..Default::default() }, data, key })
}

fn generate(app: &mut App) {
    let Some(p) = app.dumps.share.src.clone() else { return };
    let s = &app.dumps.share;
    let key = if s.include_key { s.key_file.clone() } else { None };
    let shared = match build(app, &p, key.as_deref()) {
        Ok(x) => x,
        Err(e) => {
            app.dumps.share.error = Some(e);
            return;
        }
    };
    let s = &mut app.dumps.share;
    s.error = None;
    s.link = None;
    s.qr = None;
    s.tex = None;
    let pw = (s.prot == Prot::Password).then(|| SecretString::from(std::mem::take(&mut s.pw)));
    wipe(&mut s.pw2);
    let embed = s.prot == Prot::Embedded;
    s.busy = Some(spawn(move || Job::Encoded(sh::encode(&shared, pw.as_ref(), embed))));
}

fn set_link(app: &mut App, l: Link) {
    let s = &mut app.dumps.share;
    s.qr = sh::qr(l.link.expose_secret());
    s.link = Some(l);
    // Solo el suceso y el nombre del volcado; nunca el enlace.
    if let Some(p) = &s.src
        && let Some(e) = app.dumps.lib.entries.iter().find(|e| &e.path == p)
    {
        let name = lib::display_name(e);
        app.dumps.lib.note(crate::activity::Kind::Shared, &name);
        app.dumps.lib.save();
    }
}

fn decode_start(s: &mut ShareUi) {
    let text = SecretString::from(s.text.clone());
    let secret = (!s.secret.is_empty()).then(|| SecretString::from(s.secret.clone()));
    wipe(&mut s.secret);
    s.error = None;
    s.busy = Some(spawn(move || Job::Decoded(sh::parse(text.expose_secret()).and_then(|p| sh::decode(&p, secret.as_ref())))));
}

fn poll(app: &mut App) {
    let Some(rx) = &app.dumps.share.busy else { return };
    let Ok(job) = rx.try_recv() else { return };
    app.dumps.share.busy = None;
    match job {
        Job::Encoded(Ok(l)) => set_link(app, l),
        Job::Decoded(Ok(x)) => set_got(&mut app.dumps.share, x),
        Job::Encoded(Err(e)) | Job::Decoded(Err(e)) => app.dumps.share.error = Some(err_text(&e)),
    }
}

/// QR en blanco y negro (sea cual sea el tema), con margen y módulos enteros.
pub(super) fn qr_texture(ctx: &egui::Context, w_: usize, m: &[bool]) -> egui::TextureHandle {
    let n = w_ + 2 * QUIET;
    let scale = (264 / n).max(2);
    let side = n * scale;
    let mut px = vec![egui::Color32::WHITE; side * side];
    for y in 0..w_ {
        for x in 0..w_ {
            if m[y * w_ + x] {
                for dy in 0..scale {
                    let row = (y + QUIET) * scale + dy;
                    let start = row * side + (x + QUIET) * scale;
                    px[start..start + scale].fill(egui::Color32::BLACK);
                }
            }
        }
    }
    let img = egui::ColorImage::new([side, side], px);
    ctx.load_texture("share-qr", img, egui::TextureOptions::NEAREST)
}

fn share_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let busy = app.dumps.share.busy.is_some();
    let (mut close, mut go) = (false, false);
    let mut copied: Option<String> = None;
    let name = app.dumps.share.src.as_ref().and_then(|p| app.dumps.lib.entries.iter().find(|e| &e.path == p)).map(lib::display_name).unwrap_or_default();
    let s = &mut app.dumps.share;
    if s.tex.is_none()
        && let Some((qw, m)) = &s.qr
    {
        s.tex = Some(qr_texture(ctx, *qw, m));
    }
    egui::Modal::new(egui::Id::unique("sh-share")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(tr!("sh-title")).size(16.0).strong());
        ui.label(RichText::new(&name).color(t.muted));
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("sh-warning"))).color(t.warning));
        ui.add_space(10.0);
        if s.link.is_none() {
            ui.add_enabled_ui(!busy, |ui| {
                ui.label(RichText::new(tr!("sh-prot")).strong());
                ui.add_space(2.0);
                for (p, title, tip) in [(Prot::Embedded, "sh-prot-embed", "sh-prot-embed-tip"), (Prot::Separate, "sh-prot-separate", "sh-prot-separate-tip"), (Prot::Password, "sh-prot-pw", "sh-prot-pw-tip")] {
                    ui.radio_value(&mut s.prot, p, tr!(title));
                    ui.indent(title, |ui| {
                        ui.label(RichText::new(tr!(tip)).small().color(t.muted));
                    });
                }
                if s.prot == Prot::Password {
                    ui.add_space(4.0);
                    ui.indent("sh-pw", |ui| {
                        egui::Grid::new("sh-pw-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            ui.label(tr!("bk-pw"));
                            ui.add(egui::TextEdit::singleline(&mut s.pw).password(true).desired_width(240.0));
                            ui.end_row();
                            ui.label(tr!("bk-pw2"));
                            ui.add(egui::TextEdit::singleline(&mut s.pw2).password(true).desired_width(240.0));
                            ui.end_row();
                        });
                        if !s.pw.is_empty() && s.pw.chars().count() < MIN_PW {
                            ui.label(RichText::new(tr!("bk-pw-short", n = MIN_PW)).small().color(t.muted));
                        } else if !s.pw2.is_empty() && s.pw != s.pw2 {
                            ui.label(RichText::new(tr!("bk-pw-mismatch")).small().color(t.danger));
                        }
                    });
                }
                if s.key_file.is_some() {
                    ui.add_space(10.0);
                    ui.checkbox(&mut s.include_key, format!("{}  {}", ic::KEY, tr!("sh-include-keys")));
                    ui.indent("sh-k", |ui| {
                        ui.label(RichText::new(tr!("sh-include-keys-tip")).small().color(if s.include_key { t.warning } else { t.muted }));
                    });
                }
            });
        } else if let Some(l) = &s.link {
            let full = l.link.expose_secret();
            ui.label(RichText::new(tr!("sh-link")).strong());
            ui.add_space(2.0);
            let shown: String = full.chars().take(60).collect();
            ui.add(egui::Label::new(RichText::new(format!("{shown}…")).monospace().small().color(t.text)).truncate());
            ui.label(RichText::new(tr!("sh-link-len", n = full.len())).small().color(t.muted));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if w::primary(ui, &t, &format!("{}  {}", ic::COPY, tr!("sh-copy-link")), true).clicked() {
                    ui.ctx().copy_text(full.to_string());
                    copied = Some(tr!("sh-copied-link"));
                }
                if let Some(k) = &l.secret
                    && ui.button(format!("{}  {}", ic::KEY, tr!("sh-copy-key"))).clicked()
                {
                    ui.ctx().copy_text(k.expose_secret().to_string());
                    copied = Some(tr!("sh-copied-key"));
                }
            });
            if l.secret.is_some() {
                ui.label(RichText::new(tr!("sh-separate-hint")).small().color(t.muted));
            }
            ui.add_space(10.0);
            match &s.tex {
                Some(tex) => {
                    let side = tex.resolution_vec2();
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Image::new((tex.id(), side)));
                        ui.label(RichText::new(tr!("sh-qr-tip")).small().color(t.muted));
                    });
                }
                None => {
                    ui.label(RichText::new(tr!("sh-qr-too-long")).small().color(t.muted));
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("sh-persist"))).small().color(t.muted));
        }
        if let Some(e) = &s.error {
            ui.add_space(6.0);
            ui.label(RichText::new(e).color(t.danger));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if s.link.is_some() {
                if w::primary(ui, &t, &tr!("bk-done"), true).clicked() {
                    close = true;
                }
                return;
            }
            if ui.add_enabled(!busy, egui::Button::new(tr!("cancel"))).clicked() {
                close = true;
            }
            if busy {
                w::spinner_label(ui, &t, &tr!("sh-working"));
            } else {
                let ok = s.prot != Prot::Password || (s.pw.chars().count() >= MIN_PW && s.pw == s.pw2);
                go = w::primary(ui, &t, &format!("{}  {}", ic::LINK, tr!("sh-generate")), ok).clicked();
            }
        });
    });
    if let Some(m) = copied {
        app.toast(m, ToastKind::Ok);
    }
    if go {
        generate(app);
    }
    if close {
        app.dumps.share.close();
    }
}

/// Tipo según el contenido, en el mismo orden que `library::inspect`: el
/// `kind` del enlace lo escribe quien comparte y no se muestra.
fn detected_kind(data: &[u8], name: &str) -> Option<lib::Kind> {
    let name = name.to_lowercase();
    if name.starts_with("lf-t55xx") || name.contains("t55") {
        return Some(lib::Kind::T55xx);
    }
    if name.ends_with(".trace") {
        return Some(lib::Kind::Trace);
    }
    if crate::transit::library_card(data).is_some() {
        return Some(lib::Kind::Transit);
    }
    if crate::hf::inspect_dump(data, &name).is_some() {
        return Some(lib::Kind::HfDump);
    }
    match crate::export::import_bytes(data, &name) {
        Ok(crate::export::Imported::Mfc(..)) => Some(lib::Kind::MifareClassic),
        Ok(crate::export::Imported::Keys(_)) => Some(lib::Kind::Keys),
        Ok(crate::export::Imported::Unsupported(_)) => Some(lib::Kind::Other),
        Err(_) => None,
    }
}

/// Claves que acabarían en el diccionario de usuario (volcado y fichero de claves).
fn keys_added(x: &Shared) -> usize {
    let n = |d: &[u8], name: &str| match crate::export::import_bytes(d, name) {
        Ok(crate::export::Imported::Keys(k)) => k.len(),
        _ => 0,
    };
    n(&x.data, &x.meta.name) + x.meta.key_name.as_deref().zip(x.key.as_deref()).map_or(0, |(name, k)| n(k, name))
}

fn set_got(s: &mut ShareUi, x: Shared) {
    s.got_kind = detected_kind(&x.data, &x.meta.name);
    s.got_keys = keys_added(&x);
    s.error = (s.got_keys > MAX_KEYS).then(|| tr!("sh-err-keys", n = s.got_keys, max = MAX_KEYS));
    s.got = Some(x);
}

fn import_dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let busy = app.dumps.share.busy.is_some();
    let (mut close, mut unlock, mut run) = (false, false, false);
    let s = &mut app.dumps.share;
    egui::Modal::new(egui::Id::unique("sh-import")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(tr!("sh-import-title")).size(16.0).strong());
        ui.label(RichText::new(tr!("sh-import-body")).color(t.muted));
        ui.add_space(10.0);
        // El enlace puede ocupar 8 KB: caja de altura fija con desplazamiento.
        let r = egui::ScrollArea::vertical()
            .id_salt("sh-text")
            .max_height(96.0)
            .show(ui, |ui| ui.add_enabled(!busy && s.got.is_none(), egui::TextEdit::multiline(&mut s.text).hint_text(tr!("sh-import-hint")).desired_rows(4).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace)))
            .inner;
        if r.changed() {
            reparse(s);
        }
        match (&s.parsed, &s.got) {
            (_, Some(x)) => {
                ui.add_space(10.0);
                let m = &x.meta;
                egui::Grid::new("sh-pv").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: String, v: String, mono: bool| {
                        ui.label(RichText::new(k).color(t.muted));
                        ui.add(egui::Label::new(if mono { RichText::new(v).monospace() } else { RichText::new(v) }).truncate());
                        ui.end_row();
                    };
                    row(ui, tr!("sh-pv-kind"), s.got_kind.map_or_else(|| "—".into(), |k| tr!(k.key())), false);
                    row(ui, tr!("col-uid"), m.uid.clone().unwrap_or_else(|| "—".into()), true);
                    row(ui, tr!("sh-pv-label"), if m.label.is_empty() { "—".into() } else { m.label.clone() }, false);
                    row(ui, tr!("sh-pv-file"), m.name.clone(), true);
                    row(ui, tr!("lib-col-size"), super::dumps::size_text(m.size as u64), false);
                    row(ui, tr!("sh-pv-keys"), if m.key_name.is_some() { tr!("sh-yes") } else { tr!("sh-no") }, false);
                });
                if m.key_name.is_some() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr!("sh-pv-keys-tip")).small().color(t.muted));
                }
            }
            (Some(Ok(mode)), None) => {
                ui.add_space(8.0);
                let need = *mode == Mode::Password || !s.has_key;
                if need {
                    let (icon, msg, hint) = if *mode == Mode::Password { (ic::LOCK, "sh-need-pw", "bk-pw") } else { (ic::KEY, "sh-need-key", "sh-key") };
                    ui.label(format!("{icon}  {}", tr!(msg)));
                    ui.add_space(4.0);
                    let r = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut s.secret).password(true).hint_text(tr!(hint)).desired_width(320.0));
                    unlock = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !s.secret.is_empty();
                } else {
                    ui.label(RichText::new(format!("{}  {}", ic::CHECK, tr!("sh-link-ok"))).color(t.success));
                }
            }
            (Some(Err(e)), None) => {
                ui.add_space(6.0);
                ui.label(RichText::new(err_text(e)).color(t.danger));
            }
            (None, None) => {}
        }
        if let Some(e) = &s.error {
            ui.add_space(6.0);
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
                w::spinner_label(ui, &t, &tr!("sh-opening"));
            } else if s.got.is_some() {
                run = w::primary(ui, &t, &format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("import")), s.got_keys <= MAX_KEYS).clicked();
            } else {
                let ok = matches!(s.parsed, Some(Ok(m)) if (m == Mode::Key && s.has_key) || !s.secret.is_empty());
                unlock |= w::primary(ui, &t, &tr!("sh-open"), ok).clicked();
            }
        });
    });
    if unlock {
        decode_start(&mut app.dumps.share);
    }
    if run {
        import_now(app);
    }
    if close {
        app.dumps.share.close();
    }
}

/// Carpeta privada y temporal para pasar los ficheros por la importación de siempre.
fn staging_dir() -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    crate::platform::data_dir().join(format!(".share-{:x}-{:x}", std::process::id(), n))
}

/// Crea la carpeta de paso, solo para este usuario (0700 en Unix). Falla si ya
/// existe: nunca se reutiliza (ni luego se borra) una carpeta que no es nuestra.
fn create_staging(dir: &Path) -> std::io::Result<()> {
    #[allow(unused_mut)] // el modo solo se fija en Unix
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
}

/// Escribe los ficheros en la carpeta recién creada; nunca sigue ni pisa nada
/// que ya esté ahí (0600 en Unix).
fn write_staged(dir: &Path, x: &Shared) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let files = std::iter::once((&x.meta.name, &x.data)).chain(x.meta.key_name.as_ref().zip(x.key.as_ref()));
    for (name, bytes) in files {
        // Los nombres ya vienen validados; aun así, nada fuera de la carpeta.
        if !sh::valid_name(name) {
            return Err(std::io::Error::other("name"));
        }
        let p = dir.join(name);
        if p.parent() != Some(dir) {
            return Err(std::io::Error::other("name"));
        }
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        std::io::Write::write_all(&mut o.open(&p)?, bytes)?;
        out.push(p);
    }
    Ok(out)
}

fn import_now(app: &mut App) {
    if app.dumps.share.got_keys > MAX_KEYS {
        return;
    }
    let Some(x) = app.dumps.share.got.take() else { return };
    let dir = staging_dir();
    if let Err(e) = create_staging(&dir) {
        app.dumps.share.error = Some(tr!("sh-err-write", err = e.to_string()));
        app.dumps.share.got = Some(x);
        return;
    }
    let res = write_staged(&dir, &x);
    match res {
        Ok(paths) => {
            super::dumps::import_paths(app, paths);
            if !x.meta.label.is_empty() {
                let fresh = app.dumps.fresh.clone();
                for e in app.dumps.lib.entries.iter_mut().filter(|e| fresh.contains(&e.path) && e.label.is_empty()) {
                    e.label = x.meta.label.clone();
                }
                app.dumps.lib.save();
            }
            app.dumps.share.close();
        }
        Err(e) => app.dumps.share.error = Some(tr!("sh-err-write", err = e.to_string())),
    }
    // Solo la carpeta que acabamos de crear.
    let _ = std::fs::remove_dir_all(&dir);
}

/// Diálogos y sondeo; se llama en cada fotograma de la biblioteca.
pub fn show(app: &mut App, ctx: &egui::Context) {
    poll(app);
    if app.dumps.share.src.is_some() {
        share_dialog(app, ctx);
    } else if app.dumps.share.import {
        import_dialog(app, ctx);
    }
}

/// Estados e2e: `sh-share` (enlace y QR generados) y `sh-import` (vista previa).
pub fn e2e_state(app: &mut App, state: &str) {
    app.dumps.share.close();
    let Some(p) = app.dumps.lib.entries.iter().find(|e| e.kind == lib::Kind::MifareClassic && !e.label.is_empty()).map(|e| e.path.clone()) else { return };
    let Ok(x) = build(app, &p, None) else { return };
    let Ok(l) = sh::encode(&x, None, true) else { return };
    match state {
        "sh-share" => {
            open(app, &p);
            set_link(app, l);
        }
        "sh-import" => {
            open_import(app, Some(l.link.expose_secret().to_string()));
            let s = &mut app.dumps.share;
            if let Ok(x) = sh::parse(&s.text).and_then(|p| sh::decode(&p, None)) {
                set_got(s, x);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(name: &str, data: Vec<u8>) -> Shared {
        Shared { meta: sh::Meta { kind: "kind-mfc".into(), name: name.into(), ..Default::default() }, data, key: None }
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3s-share-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn sec_share_staging_never_reuses_existing_dir() {
        let base = tmp("stage");
        std::fs::create_dir_all(&base).unwrap();
        let dir = base.join("st");
        // Una carpeta que ya existe no se reutiliza (y por tanto no se borra).
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("ajeno.txt"), b"x").unwrap();
        assert!(create_staging(&dir).is_err());
        assert!(dir.join("ajeno.txt").exists());
        // Un fichero ya presente con el mismo nombre no se pisa.
        std::fs::write(dir.join("a.bin"), b"previo").unwrap();
        assert!(write_staged(&dir, &shared("a.bin", vec![1; 64])).is_err());
        assert_eq!(std::fs::read(dir.join("a.bin")).unwrap(), b"previo");
        let fresh = base.join("nueva");
        create_staging(&fresh).unwrap();
        let out = write_staged(&fresh, &shared("b.bin", vec![2; 64])).unwrap();
        assert_eq!(std::fs::read(&out[0]).unwrap(), vec![2; 64]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&out[0]).unwrap().permissions().mode() & 0o777, 0o600);
            // Un enlace simbólico plantado con el nombre del fichero no se sigue.
            let outside = base.join("fuera.bin");
            std::fs::write(&outside, b"fuera").unwrap();
            std::os::unix::fs::symlink(&outside, fresh.join("c.bin")).unwrap();
            assert!(write_staged(&fresh, &shared("c.bin", vec![3; 64])).is_err());
            assert_eq!(std::fs::read(&outside).unwrap(), b"fuera");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sec_share_import_kind_and_key_cap() {
        // El tipo sale del contenido, no del `kind` que trae el enlace.
        let dic = |n: usize| (0..n).map(|i| format!("{i:012X}\n")).collect::<String>().into_bytes();
        let x = shared("claves.dic", dic(10));
        assert_eq!(detected_kind(&x.data, &x.meta.name), Some(lib::Kind::Keys));
        assert_eq!(keys_added(&x), 10);
        // Muchas claves: se cuentan y la importación se bloquea.
        let mut ui = ShareUi::default();
        set_got(&mut ui, shared("claves.dic", dic(MAX_KEYS + 1)));
        assert_eq!(ui.got_keys, MAX_KEYS + 1);
        assert!(ui.error.is_some());
        let mut ui = ShareUi::default();
        set_got(&mut ui, shared("claves.dic", dic(MAX_KEYS)));
        assert!(ui.error.is_none());
    }
}
