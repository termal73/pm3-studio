//! Firmware: versión instalada frente a la última de proxmarkbuilds, descarga
//! y extracción, y el asistente de flasheo en dos pasos.

use super::widgets as w;
use super::{App, BgMsg, ToastKind};
use crate::builds::{BuildRef, Mismatch, UpdateState};
use crate::flasher::{FlashMsg, FlashPlan, FlashStep, Flasher};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;

pub enum DlMsg {
    Progress(f32, String),
    Done(Result<std::path::PathBuf, String>),
}

pub struct Download {
    pub build: BuildRef,
    pub progress: f32,
    pub text: String,
    pub cancel: Arc<AtomicBool>,
}

pub struct Wizard {
    pub plan: FlashPlan,
    pub flasher: Option<Flasher>,
    pub rx: Option<Receiver<FlashMsg>>,
    pub step: Option<FlashStep>,
    pub log: Vec<String>,
    pub replug: bool,
    pub result: Option<Result<String, String>>,
}

#[derive(Default)]
pub struct FwState {
    pub download: Option<Download>,
    pub wizard: Option<Wizard>,
}

impl FwState {
    pub fn flashing(&self) -> bool {
        self.wizard.as_ref().is_some_and(|w| w.flasher.is_some() && w.result.is_none())
    }

    pub fn on_download(&mut self, m: DlMsg) {
        match m {
            DlMsg::Progress(p, t) => {
                if let Some(d) = self.download.as_mut() {
                    d.progress = p;
                    d.text = t;
                }
            }
            DlMsg::Done(r) => {
                if let Some(d) = self.download.as_mut() {
                    d.progress = 1.0;
                    d.text = match r {
                        Ok(p) => tr!("dl-done", path = crate::platform::shown(&p.to_string_lossy())),
                        Err(e) => tr!("dl-failed", err = e),
                    };
                    d.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    }

    pub fn poll(&mut self) {
        if let Some(wz) = self.wizard.as_mut()
            && let Some(rx) = &wz.rx
        {
            while let Ok(m) = rx.try_recv() {
                match m {
                    FlashMsg::Step(s) => {
                        wz.step = Some(s);
                        wz.replug = false;
                    }
                    FlashMsg::Log(l) => wz.log.push(l),
                    FlashMsg::NeedReplug => wz.replug = true,
                    FlashMsg::Port(p) => wz.log.push(tr!("flash-port", port = p)),
                    FlashMsg::Done(r) => {
                        wz.result = Some(r);
                        wz.replug = false;
                    }
                }
            }
        }
    }
}

fn start_download(app: &mut App, b: BuildRef) {
    let cancel = Arc::new(AtomicBool::new(false));
    app.fw.download = Some(Download { build: b.clone(), progress: 0.0, text: String::new(), cancel: cancel.clone() });
    let tx = app.bg_tx.clone();
    let rp = app.repaint.clone();
    std::thread::spawn(move || {
        let send = |m: DlMsg| {
            let _ = tx.send(BgMsg::Download(m));
            rp();
        };
        let dir = crate::builds::build_dir(&b);
        let archive = crate::platform::builds_dir().join(format!("{}.7z", b.name));
        let r = (|| {
            std::fs::create_dir_all(crate::platform::builds_dir()).map_err(|e| e.to_string())?;
            if !archive.exists() {
                crate::builds::download(&b, &archive, &cancel, &|p, t| send(DlMsg::Progress(p * 0.8, t.to_string())))?;
            }
            crate::builds::extract(&archive, &dir, &cancel, &|p, t| send(DlMsg::Progress(0.8 + p * 0.2, t.to_string()))).inspect_err(|_| {
                // Dañado o a medias: el próximo intento lo descarga de nuevo.
                let _ = std::fs::remove_file(&archive);
            })?;
            let _ = crate::builds::fetch_commands_json(&b.sha, &dir);
            let _ = std::fs::remove_file(&archive);
            Ok(dir)
        })();
        send(DlMsg::Done(r));
    });
}

pub fn demo_wizard(app: &mut App) {
    open_wizard(app, true);
    if let Some(wz) = app.fw.wizard.as_mut() {
        wz.step = Some(FlashStep::WaitPort);
        wz.replug = true;
        for l in include_str!("../../tests/samples/flash_bootrom_only_log.txt").lines().take(14) {
            wz.log.push(crate::ansi::strip_level(l).to_string());
        }
    }
}

fn open_wizard(app: &mut App, dry: bool) {
    let Some(c) = app.client() else {
        app.toast(tr!("err-no-client"), ToastKind::Error);
        return;
    };
    let Some((bootrom, fullimage)) = c.bundled_firmware() else {
        app.toast(tr!("no-elf"), ToastKind::Error);
        return;
    };
    let plan = FlashPlan { client: c, port: app.port.clone().unwrap_or_else(|| "COM6".into()), bootrom, fullimage, dry_run: dry };
    app.fw.wizard = Some(Wizard { plan, flasher: None, rx: None, step: None, log: vec![], replug: false, result: None });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        w::header(ui, &t, &tr!("nav-firmware"));
        crate::ui::learn::intro(app, ui, "firmware");
        let st = app.update_state();
        let (col, icon, title, body) = match &st {
            UpdateState::UpToDate => (t.success, ic::CHECK_CIRCLE, tr!("upd-uptodate"), tr!("upd-uptodate-body")),
            UpdateState::Available { latest, days_newer, current_sha, .. } => (
                t.accent,
                ic::LIGHTNING,
                tr!("upd-available"),
                match days_newer {
                    Some(d) => tr!("upd-available-body", date = latest.date_str(), sha = latest.short_sha(), days = *d),
                    None => tr!("upd-available-body-nodays", date = latest.date_str(), sha = latest.short_sha()),
                } + &current_sha.as_ref().map(|s| format!("  ({} {s})", tr!("current"))).unwrap_or_default(),
            ),
            UpdateState::Mismatch(m) => (
                t.warning,
                ic::WARNING,
                tr!("upd-mismatch"),
                m.iter().map(|x| if *x == Mismatch::BootromVsOs { tr!("mm-bootrom") } else { tr!("mm-client") }).collect::<Vec<_>>().join(" "),
            ),
            UpdateState::Unknown => (t.warning, ic::WARNING, tr!("upd-unknown"), tr!("upd-unknown-body")),
            UpdateState::Offline { cached, .. } => (
                t.muted,
                ic::PLUGS,
                tr!("upd-offline"),
                cached.as_ref().map(|c| tr!("upd-offline-cached", date = c.date_str())).unwrap_or_else(|| tr!("upd-offline-body")),
            ),
        };
        // Solo una actualización disponible o un desajuste merecen un aviso destacado;
        // el resto del tiempo el estado es una línea bajo el título.
        let quiet = matches!(st, UpdateState::UpToDate | UpdateState::Offline { .. });
        let actions = |app: &mut App, ui: &mut egui::Ui| {
            if ui.add_enabled(!app.update.checking, egui::Button::new(format!("{}  {}", ic::ARROW_CLOCKWISE, tr!("check-now")))).clicked() {
                app.check_updates(true);
            }
            if let UpdateState::Available { latest, current_sha, .. } = &st {
                if let Some(old) = current_sha
                    && ui.button(format!("{}  {}", ic::ARROW_SQUARE_OUT, tr!("view-changes"))).clicked()
                {
                    crate::platform::open_external(&UpdateState::compare_url(old, &latest.sha));
                }
                if w::primary(ui, &t, &tr!("update-to", date = latest.date_str()), app.fw.download.is_none()).clicked() {
                    let installed = crate::builds::is_installed(&crate::builds::build_dir(latest));
                    if installed {
                        app.settings.client_path = crate::platform::detect_client(Some(&crate::builds::build_dir(latest))).map(|c| c.exe);
                        app.settings.save();
                        open_wizard(app, app.settings.dry_run);
                    } else {
                        start_download(app, latest.clone());
                    }
                }
            }
            if app.update.checking {
                ui.add(egui::Spinner::new().color(t.accent));
            }
        };
        if quiet {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(col));
                ui.label(RichText::new(&title).color(col));
                ui.label(RichText::new(&body).color(t.muted));
                ui.add_space(8.0);
                actions(app, ui);
            });
        } else {
            w::banner(ui, &t, col, icon, &title, &body, |ui| actions(app, ui));
        }
        ui.add_space(24.0);
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            {
                w::subheading(ui, &t, &tr!("installed"));
                egui::Grid::new("inst").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                    w::kv(ui, &t, &tr!("client"), &short_version(app.update.client_version.as_deref()), true);
                    let v = app.device.version.clone().unwrap_or_default();
                    w::kv(ui, &t, "Bootrom", &short_version(v.bootrom.as_deref()), true);
                    w::kv(ui, &t, "OS", &short_version(v.os.as_deref()), true);
                    if let Some(c) = app.client() {
                        let dir = c.dir.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                        let parent = c.dir.parent().and_then(|p| p.file_name()).map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                        ui.label(RichText::new(tr!("client-path")).color(t.muted));
                        ui.label(RichText::new(format!("…/{parent}/{dir}")).monospace()).on_hover_text(crate::platform::shown(&c.exe.to_string_lossy()));
                        ui.end_row();
                    }
                });
            }
            let ui = &mut cols[1];
            {
                w::subheading(ui, &t, &tr!("latest"));
                match &app.update.latest {
                    Some(b) => {
                        egui::Grid::new("lat").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                            w::kv(ui, &t, &tr!("date"), &b.date_str(), true);
                            w::kv(ui, &t, "Commit", b.short_sha(), true);
                            w::kv(ui, &t, &tr!("file"), &format!("rrg_other-{}-{}.7z", b.date_str().replace('-', ""), b.short_sha()), true);
                        });
                        let installed = crate::builds::is_installed(&crate::builds::build_dir(b));
                        ui.add_space(6.0);
                        if installed {
                            w::badge(ui, &t, &tr!("downloaded"), t.success);
                        } else if app.fw.download.is_none() && ui.horizontal(|ui| ui.button(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("download"))).clicked()).inner {
                            start_download(app, b.clone());
                        }
                    }
                    None => {
                        ui.label(RichText::new(tr!("no-data")).color(t.muted));
                    }
                }
                if let Some(d) = &app.fw.download {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&d.build.name).monospace().small());
                    ui.add(egui::ProgressBar::new(d.progress).fill(t.accent).show_percentage());
                    ui.label(RichText::new(&d.text).small().color(t.muted));
                    if d.progress < 1.0 && ui.button(tr!("cancel")).clicked() {
                        d.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                }
            }
        });
        ui.add_space(20.0);
        ui.separator();
        ui.add_space(14.0);
        // Builds instalados
        {
            w::subheading(ui, &t, &tr!("builds"));
            ui.label(RichText::new(crate::platform::shown(&crate::platform::builds_dir().to_string_lossy())).small().monospace().color(t.muted));
            let builds = crate::platform::installed_builds();
            if builds.is_empty() {
                ui.label(RichText::new(tr!("no-builds")).color(t.muted));
            }
            for b in builds {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&b.name).monospace());
                    if ui.button(tr!("use-this")).clicked() {
                        app.settings.client_path = crate::platform::detect_client(Some(&b.path)).map(|c| c.exe);
                        app.settings.save();
                        app.load_build_catalog();
                        app.query_client_version();
                        app.restart_session();
                    }
                });
            }
        }
        ui.add_space(20.0);
        ui.separator();
        ui.add_space(14.0);
        {
            w::subheading(ui, &t, &tr!("flash-title"));
            ui.label(RichText::new(tr!("flash-explain")).color(t.muted));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if w::danger(ui, &t, &tr!("flash-open"), app.port.is_some() || app.settings.dry_run).clicked() {
                    open_wizard(app, app.settings.dry_run);
                }
                if ui.button(tr!("flash-dry")).on_hover_text(tr!("flash-dry-tip")).clicked() {
                    open_wizard(app, true);
                }
            });
        }
    });
}

pub fn wizard_dialog(app: &mut App, ctx: &egui::Context) {
    if app.fw.wizard.is_none() {
        return;
    }
    let t = app.t.clone();
    let mut close = false;
    let mut start = false;
    egui::Modal::new(egui::Id::unique("flashwiz")).show(ctx, |ui| {
        let Some(wz) = app.fw.wizard.as_mut() else { return };
        ui.set_width(640.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::LIGHTNING).size(22.0).color(t.accent));
            ui.label(RichText::new(tr!("flash-title")).heading());
            if wz.plan.dry_run {
                w::badge(ui, &t, &tr!("dry-run"), t.warning);
            }
        });
        ui.add_space(8.0);
        let steps = [(FlashStep::Bootrom, "fs-bootrom"), (FlashStep::WaitPort, "fs-wait"), (FlashStep::Fullimage, "fs-full"), (FlashStep::Verify, "fs-verify")];
        let cur = wz.step.map(|s| steps.iter().position(|x| x.0 == s).unwrap_or(0));
        for (i, (_, key)) in steps.iter().enumerate() {
            let (icon, col) = match (cur, &wz.result) {
                (_, Some(Ok(_))) => (ic::CHECK_CIRCLE, t.success),
                (Some(c), Some(Err(_))) if i == c => (ic::X_CIRCLE, t.danger),
                (Some(c), _) if i < c => (ic::CHECK_CIRCLE, t.success),
                (Some(c), None) if i == c => (ic::SPINNER, t.accent),
                _ => (ic::CIRCLE, t.muted),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(col));
                ui.label(RichText::new(tr!(key)).color(if Some(i) == cur { t.text } else { t.muted }));
            });
        }
        ui.add_space(6.0);
        egui::Grid::new("plan").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            w::kv(ui, &t, &tr!("port"), &wz.plan.port, true);
            w::kv(ui, &t, "bootrom", &crate::platform::shown(&wz.plan.bootrom.to_string_lossy()), true);
            w::kv(ui, &t, "fullimage", &crate::platform::shown(&wz.plan.fullimage.to_string_lossy()), true);
        });
        if wz.replug {
            ui.add_space(8.0);
            w::banner(ui, &t, t.warning, ic::USB, &tr!("replug-title"), &tr!("replug-body"), |_| {});
        }
        if let Some(r) = &wz.result {
            ui.add_space(8.0);
            match r {
                Ok(p) => w::banner(ui, &t, t.success, ic::CHECK_CIRCLE, &tr!("flash-ok"), &tr!("flash-ok-body", port = p.as_str()), |_| {}),
                Err(e) => {
                    let body = match e.as_str() {
                        "small-memory" => tr!("flash-err-256"),
                        "old-bootloader" => tr!("flash-err-oldbl"),
                        "phdr" => tr!("flash-err-phdr"),
                        "no-port" => tr!("flash-err-noport"),
                        "cancel" => tr!("cancelled"),
                        other => other.to_string(),
                    };
                    w::banner(ui, &t, t.danger, ic::X_CIRCLE, &tr!("flash-failed"), &body, |_| {});
                }
            }
        }
        ui.add_space(8.0);
        egui::Frame::new().fill(crate::theme::blend(t.bg, t.surface, 0.5)).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(t.small_radius()).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().max_height(180.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                for l in &wz.log {
                    ui.label(RichText::new(l).monospace().small().color(t.muted));
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if wz.flasher.is_none() {
                ui.label(RichText::new(tr!("flash-warn")).color(t.warning));
            }
        });
        ui.horizontal(|ui| {
            if wz.flasher.is_none() {
                if w::danger(ui, &t, &tr!("flash-start"), true).clicked() {
                    start = true;
                }
                if ui.button(tr!("cancel")).clicked() {
                    close = true;
                }
            } else if wz.result.is_none() {
                if ui.button(tr!("cancel")).clicked()
                    && let Some(f) = &wz.flasher
                {
                    f.stop();
                }
            } else if ui.button(tr!("close")).clicked() {
                close = true;
            }
        });
    });
    if start {
        // El puerto lo necesita el flasheador: se cierra la sesión.
        app.session = None;
        app.session_ready = false;
        let rp = app.repaint.clone();
        if let Some(wz) = app.fw.wizard.as_mut() {
            let (tx, rx) = std::sync::mpsc::channel();
            wz.flasher = Some(Flasher::start(wz.plan.clone(), tx, rp));
            wz.rx = Some(rx);
        }
    }
    if close {
        let flashed = app.fw.wizard.as_ref().is_some_and(|w| w.flasher.is_some());
        app.fw.wizard = None;
        if flashed {
            app.restart_session();
        }
    }
}

/// "Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:15:35 567c…" → "v4.21611-636-gda509461b · 2026-08-02".
fn short_version(s: Option<&str>) -> String {
    let Some(s) = s else { return "—".into() };
    let ver = s.split_whitespace().next().and_then(|v| v.rsplit('/').next()).map(|v| v.trim_end_matches("-suspect").trim_end_matches("-dirty")).unwrap_or(s);
    match s.split_whitespace().find(|w| w.len() == 10 && w.as_bytes().get(4) == Some(&b'-')) {
        Some(d) => format!("{ver} · {d}"),
        None => ver.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_version() {
        assert_eq!(super::short_version(Some("Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:13:23 567c")), "v4.21611-636-gda509461b · 2026-08-02");
        assert_eq!(super::short_version(None), "—");
    }
}
