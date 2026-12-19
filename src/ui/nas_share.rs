//! Compartir volcados con un enlace de descarga de Synology DSM: se suben por
//! WebDAV a la carpeta elegida del NAS y File Station crea el enlace.
//! El protocolo está en `crate::sync::dsm`; aquí solo el diálogo.
//! Nunca se registran contraseñas, sid ni enlaces: solo el suceso «Compartido».

use super::{App, ToastKind};
use crate::icons as ic;
use crate::library as lib;
use crate::sync::{self as sy, Kind, dsm};
use crate::tr;
use crate::ui::widgets as w;
use age::secrecy::SecretString;
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use zeroize::Zeroize;

type Done = Result<String, dsm::Fail>;

#[derive(Default)]
pub struct NasShareUi {
    /// Volcados que se comparten (diálogo abierto si no está vacío).
    paths: Vec<PathBuf>,
    include_keys: bool,
    pw: String,
    expire_days: u32,
    otp: String,
    /// Mostrar el campo del código OTP (DSM lo ha pedido).
    need_otp: bool,
    busy: Option<Receiver<Done>>,
    url: Option<String>,
    qr: Option<(usize, Vec<bool>)>,
    tex: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl NasShareUi {
    fn close(&mut self) {
        self.pw.zeroize();
        self.otp.zeroize();
        *self = Self::default();
    }
}

/// Abre el diálogo para estos volcados.
pub fn open(app: &mut App, paths: Vec<PathBuf>) {
    let s = &mut app.dumps.nas;
    s.close();
    s.expire_days = app.settings.sync.dsm.expire_days;
    s.paths = paths;
}

/// ¿Está todo configurado (destino WebDAV y DSM)?
pub fn ready(app: &App) -> bool {
    let p = &app.settings.sync;
    p.kind == Kind::WebDav && p.configured() && p.dsm.configured()
}

/// `2026-12-19-153012`, en hora local: los nombres subidos no pisan nada.
fn stamp(now: u64) -> String {
    let local = now as i64 + crate::platform::utc_offset();
    let s = local.rem_euclid(86400);
    format!("{}-{:02}{:02}{:02}", sy::date(now), s / 3600, s / 60 % 60, s % 60)
}

/// Lo que se sube: un solo fichero tal cual o un `.zip` (varios volcados o
/// con claves), con un sello de fecha delante. Sin comas (separan rutas en DSM).
fn package(files: &[(String, Vec<u8>)], now: u64) -> Result<(String, Vec<u8>), String> {
    let (name, bytes) = match files {
        [] => return Err(tr!("share-err-invalid")),
        [(n, b)] => (n.rsplit('/').next().unwrap_or(n).to_string(), b.clone()),
        _ => (format!("pm3-studio-{}.zip", files.len()), crate::zipx::build(files)?),
    };
    let name: String = format!("{}-{name}", stamp(now)).chars().map(|c| if c == ',' || c.is_control() { '_' } else { c }).collect();
    crate::backup::safe_rel(&name).map_err(|_| tr!("share-err-invalid"))?;
    Ok((name, bytes))
}

/// Nombre libre en `taken`: `a.bin`, `a (2).bin`, `a (3).bin`…
fn unique_name(name: &str, taken: &mut std::collections::BTreeSet<String>) -> String {
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    let mut n = 1;
    let mut cand = name.to_string();
    while !taken.insert(cand.to_lowercase()) {
        n += 1;
        cand = format!("{stem} ({n}){ext}");
    }
    cand
}

/// Ficheros de la biblioteca (solo el nombre, sin las carpetas de la
/// biblioteca, y sin repetir) y bytes, con sus claves si se piden.
fn collect(paths: &[PathBuf], keys: bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut taken = std::collections::BTreeSet::new();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for p in paths {
        let mut list = vec![p.clone()];
        if keys && let Some(k) = super::share::key_file_of(p) {
            list.push(k);
        }
        for f in list {
            let bytes = std::fs::read(&f).map_err(|e| tr!("sh-err-read", err = e.to_string()))?;
            out.push((unique_name(&name(&f), &mut taken), bytes));
        }
    }
    Ok(out)
}

fn fail_text(f: &dsm::Fail) -> String {
    match f {
        dsm::Fail::Upload(e) => tr!("dsm-err-upload", err = super::sync::err_text(e)),
        dsm::Fail::Dsm(e) => tr!(e.key(), code = e.code(), err = e.detail()),
    }
}

fn generate(app: &mut App) {
    let p = app.settings.sync.clone();
    app.dumps.nas.error = None;
    if !ready(app) {
        app.dumps.nas.error = Some(tr!("dsm-not-ready"));
        return;
    }
    let Some(dsm_pw) = p.dsm.keyring_get() else {
        app.dumps.nas.error = Some(tr!(dsm::Error::NeedPassword.key()));
        return;
    };
    let dav_pw = super::sync::password(app);
    if dav_pw.is_none() && !p.user.trim().is_empty() {
        app.dumps.nas.error = Some(super::sync::err_text(&sy::Error::NeedPassword));
        return;
    }
    let s = &mut app.dumps.nas;
    let now = crate::builds::now_secs();
    let (name, bytes) = match collect(&s.paths, s.include_keys).and_then(|f| package(&f, now)) {
        Ok(x) => x,
        Err(e) => {
            s.error = Some(e);
            return;
        }
    };
    let folder = dsm::folder_rel(&p.dsm.folder).unwrap_or_default();
    let rel = if folder.is_empty() { name } else { format!("{folder}/{name}") };
    let Some(station) = sy::webdav::parse_url(p.url.trim(), p.allow_http).ok().and_then(|u| dsm::station_path(&u.base, &rel)) else {
        s.error = Some(tr!("dsm-err-root"));
        return;
    };
    let opts = dsm::LinkOpts { password: (!s.pw.is_empty()).then(|| SecretString::from(s.pw.clone())), expires: (s.expire_days > 0).then(|| sy::date(now + s.expire_days as u64 * 86400)) };
    let otp = (!s.otp.trim().is_empty()).then(|| s.otp.trim().to_string());
    s.otp.zeroize();
    let (tx, rx) = std::sync::mpsc::channel();
    s.busy = Some(rx);
    std::thread::spawn(move || {
        use age::secrecy::ExposeSecret;
        let pw = || dav_pw.as_ref().map(|s| s.expose_secret());
        let uploaded = std::cell::Cell::new(false);
        let res = dsm::Ureq::new(&p.dsm).map_err(dsm::Fail::Dsm).and_then(|mut t| {
            dsm::share(&mut t, p.dsm.user.trim(), &dsm_pw, otp.as_deref(), &opts, || {
                // Siempre en claro (aunque la sincronización cifre): quien
                // descarga el enlace necesita el fichero tal cual.
                let mut r = p.open_plain(pw())?;
                r.put(&rel, &bytes)?;
                uploaded.set(true);
                Ok(station)
            })
        });
        // Sin enlace, el fichero subido no le sirve a nadie: no se deja en el NAS.
        if res.is_err()
            && uploaded.get()
            && let Ok(mut r) = p.open_plain(pw())
        {
            let _ = r.delete(&rel);
        }
        let _ = tx.send(res);
    });
}

fn poll(app: &mut App) {
    let Some(rx) = &app.dumps.nas.busy else { return };
    let res = match rx.try_recv() {
        Ok(r) => r,
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        // La tarea terminó sin responder (p. ej. un pánico): no se queda «ocupado».
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            app.dumps.nas.busy = None;
            app.dumps.nas.error = Some(tr!("dsm-err-stopped"));
            return;
        }
    };
    app.dumps.nas.busy = None;
    match res {
        Ok(url) => {
            let s = &mut app.dumps.nas;
            s.qr = crate::share::qr(&url);
            s.tex = None;
            s.url = Some(url);
            s.need_otp = false;
            s.pw.zeroize();
            // Solo el suceso y los nombres; nunca el enlace.
            let paths = s.paths.clone();
            let names: Vec<String> = app.dumps.lib.entries.iter().filter(|e| paths.contains(&e.path)).map(lib::display_name).collect();
            for n in names {
                app.dumps.lib.note(crate::activity::Kind::Shared, &n);
            }
            app.dumps.lib.save();
        }
        Err(f) => {
            let s = &mut app.dumps.nas;
            s.need_otp |= matches!(&f, dsm::Fail::Dsm(e) if e.needs_otp());
            s.error = Some(fail_text(&f));
        }
    }
}

fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let busy = app.dumps.nas.busy.is_some();
    let ok_cfg = ready(app);
    let (mut close, mut go, mut copied) = (false, false, false);
    let names: Vec<String> = app.dumps.nas.paths.iter().filter_map(|p| app.dumps.lib.entries.iter().find(|e| &e.path == p)).map(lib::display_name).collect();
    let has_keys = app.dumps.nas.paths.iter().any(|p| super::share::key_file_of(p).is_some());
    let target = format!("{}/{}", app.settings.sync.dsm.host.trim(), dsm::folder_rel(&app.settings.sync.dsm.folder).unwrap_or_default());
    let s = &mut app.dumps.nas;
    if s.tex.is_none()
        && let Some((qw, m)) = &s.qr
    {
        s.tex = Some(super::share::qr_texture(ctx, *qw, m));
    }
    egui::Modal::new(egui::Id::unique("dsm-share")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(tr!("dsm-title")).size(16.0).strong());
        let shown = if names.len() == 1 { names[0].clone() } else { tr!("lib-selected", n = names.len()) };
        ui.label(RichText::new(shown).color(t.muted));
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("sh-warning"))).color(t.warning));
        ui.add_space(8.0);
        if let Some(url) = &s.url {
            ui.label(RichText::new(tr!("sh-link")).strong());
            ui.add(egui::Label::new(RichText::new(url).monospace().small()).truncate());
            if !dsm::is_https(url) {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("dsm-link-http"))).small().color(t.warning));
            }
            ui.add_space(4.0);
            if w::primary(ui, &t, &format!("{}  {}", ic::COPY, tr!("sh-copy-link")), true).clicked() {
                ui.ctx().copy_text(url.clone());
                copied = true;
            }
            ui.add_space(8.0);
            if let Some(tex) = &s.tex {
                let side = tex.resolution_vec2();
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new((tex.id(), side)));
                    ui.label(RichText::new(tr!("sh-qr-tip")).small().color(t.muted));
                });
            }
        } else {
            if !ok_cfg {
                ui.label(RichText::new(tr!("dsm-not-ready")).color(t.danger));
            } else {
                ui.label(RichText::new(tr!("dsm-target", target = target)).small().color(t.muted));
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!busy && ok_cfg, |ui| {
                egui::Grid::new("dsm-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(tr!("dsm-link-pw"));
                    ui.add(egui::TextEdit::singleline(&mut s.pw).password(true).hint_text(tr!("dsm-optional")).desired_width(200.0));
                    ui.end_row();
                    ui.label(tr!("dsm-expire"));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut s.expire_days).range(0..=365));
                        ui.label(RichText::new(tr!("dsm-expire-unit")).small().color(t.muted));
                    });
                    ui.end_row();
                    if s.need_otp {
                        ui.label(tr!("dsm-otp"));
                        ui.add(egui::TextEdit::singleline(&mut s.otp).hint_text("123456").desired_width(120.0)); // i18n-ok: ejemplo de código
                        ui.end_row();
                    }
                });
                if s.pw.chars().count() > dsm::MAX_LINK_PW {
                    ui.label(RichText::new(tr!("dsm-pw-long", n = dsm::MAX_LINK_PW)).small().color(t.danger));
                }
                if has_keys {
                    ui.add_space(6.0);
                    ui.checkbox(&mut s.include_keys, format!("{}  {}", ic::KEY, tr!("sh-include-keys")));
                    ui.indent("dsm-k", |ui| {
                        ui.label(RichText::new(tr!("sh-include-keys-tip")).small().color(if s.include_keys { t.warning } else { t.muted }));
                    });
                }
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("dsm-tip"))).small().color(t.muted));
            });
        }
        if let Some(e) = &s.error {
            ui.add_space(6.0);
            ui.label(RichText::new(e).color(t.danger));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if s.url.is_some() {
                close |= w::primary(ui, &t, &tr!("bk-done"), true).clicked();
                return;
            }
            if ui.add_enabled(!busy, egui::Button::new(tr!("cancel"))).clicked() {
                close = true;
            }
            if busy {
                w::spinner_label(ui, &t, &tr!("dsm-working"));
            } else {
                let ok = ok_cfg && s.pw.chars().count() <= dsm::MAX_LINK_PW;
                go = w::primary(ui, &t, &format!("{}  {}", ic::LINK, tr!("sh-generate")), ok).clicked();
            }
        });
    });
    if copied {
        app.toast(tr!("sh-copied-link"), ToastKind::Ok);
    }
    if go {
        generate(app);
    }
    if close || (!busy && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        app.dumps.nas.close();
    }
}

/// Diálogo y sondeo; se llama en cada fotograma de la biblioteca.
pub fn show(app: &mut App, ctx: &egui::Context) {
    poll(app);
    if !app.dumps.nas.paths.is_empty() {
        dialog(app, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsm_package_single_raw_or_zip() {
        let now = 1_800_000_000;
        let (n, b) = package(&[("Oficina/Portal-dump.bin".into(), vec![1, 2, 3])], now).unwrap();
        assert!(n.ends_with("-Portal-dump.bin") && n.starts_with(&sy::date(now)), "{n}");
        assert_eq!(b, [1, 2, 3]);
        let (n, b) = package(&[("a,b-dump.bin".into(), vec![1]), ("a,b-key.bin".into(), vec![2])], now).unwrap();
        assert!(n.ends_with("-pm3-studio-2.zip") && !n.contains(','), "{n}");
        assert!(b.starts_with(b"PK"));
        let (n, _) = package(&[("x,y.bin".into(), vec![1])], now).unwrap();
        assert!(!n.contains(','));
        assert!(package(&[], now).is_err());
        assert!(package(&[("../x.bin".into(), vec![1]), ("y.bin".into(), vec![1])], now).is_err());
    }

    #[test]
    fn sec_dsm_zip_names_flat_and_unique() {
        let base = std::env::temp_dir().join(format!("pm3-dsm-flat-{}", std::process::id()));
        let (a, b) = (base.join("Oficina").join("Portal.bin"), base.join("Casa").join("portal.bin"));
        for p in [&a, &b] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let names: Vec<String> = collect(&[a, b], false).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Portal.bin", "portal (2).bin"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
