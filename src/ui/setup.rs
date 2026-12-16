//! Asistente de instalación para Linux (también visible en Windows en modo
//! simulado para revisarlo): dependencias con pkexec, código, compilación,
//! permisos USB y prueba del dispositivo.

use super::widgets as w;
use super::App;
use crate::icons as ic;
use crate::linux_setup::{SetupMsg, SetupOptions, StepCtx, StepId, StepStatus};
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

pub struct SetupState {
    pub status: HashMap<StepId, StepStatus>,
    pub progress: HashMap<StepId, f32>,
    pub log: Vec<(StepId, String)>,
    pub rx: Option<Receiver<SetupMsg>>,
    pub running: Option<StepId>,
    pub cancel: Arc<AtomicBool>,
    pub firmware: bool,
    pub disable_mm: bool,
    pub mock: bool,
    pub ready_client: Option<std::path::PathBuf>,
}

impl Default for SetupState {
    fn default() -> Self {
        SetupState {
            status: StepId::ALL.iter().map(|s| (*s, StepStatus::Pending)).collect(),
            progress: HashMap::new(),
            log: vec![],
            rx: None,
            running: None,
            cancel: Arc::new(AtomicBool::new(false)),
            firmware: false,
            disable_mm: true,
            mock: cfg!(windows),
            ready_client: None,
        }
    }
}

impl SetupState {
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        while let Ok(m) = rx.try_recv() {
            match m {
                SetupMsg::Log(s, l) => self.log.push((s, l)),
                SetupMsg::Progress(s, p) => {
                    self.progress.insert(s, p);
                }
                SetupMsg::Status(s, st) => {
                    let finished = !matches!(st, StepStatus::Running);
                    self.status.insert(s, st);
                    if finished && self.running == Some(s) {
                        self.running = None;
                    }
                }
                SetupMsg::ClientReady(p) => self.ready_client = Some(p),
                SetupMsg::DeviceFound { port, version } => {
                    let os = version.and_then(|v| v.os).unwrap_or_default();
                    self.log.push((StepId::Device, format!("→ {port} {os}")));
                }
            }
        }
        let n = self.log.len();
        if n > 3000 {
            self.log.drain(..n - 3000);
        }
    }

    fn run(&mut self, steps: Vec<StepId>, sha: String, repaint: Arc<dyn Fn() + Send + Sync>) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.cancel = Arc::new(AtomicBool::new(false));
        let opts = SetupOptions { sha, firmware: self.firmware, qt: false, disable_mm: self.disable_mm, mock: self.mock, clean: false };
        let ctx = StepCtx { tx: tx.clone(), cancel: self.cancel.clone(), child: Arc::new(Mutex::new(None)), repaint };
        self.running = steps.first().copied();
        std::thread::spawn(move || {
            for s in steps {
                let _ = tx.send(SetupMsg::Status(s, StepStatus::Running));
                let st = crate::linux_setup::run_step(s, &opts, &ctx);
                let failed = matches!(st, StepStatus::Error(_));
                let _ = tx.send(SetupMsg::Status(s, st));
                (ctx.repaint)();
                if failed || ctx.cancel.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
            }
        });
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        w::header(ui, &t, &tr!("nav-setup"));
        if cfg!(windows) {
            w::banner(ui, &t, t.secondary, ic::INFO, &tr!("setup-windows"), &tr!("setup-windows-body"), |_| {});
            ui.add_space(10.0);
        }
        let sha = app.update.latest.as_ref().map(|b| b.sha.clone()).unwrap_or_else(|| crate::builds::BUNDLED_SHA.to_string());
        ui.horizontal(|ui| {
            ui.checkbox(&mut app.setup.firmware, tr!("setup-fw"));
            ui.checkbox(&mut app.setup.disable_mm, tr!("setup-mm"));
            if cfg!(not(windows)) {
                ui.checkbox(&mut app.setup.mock, tr!("setup-mock"));
            }
        });
        ui.add_space(8.0);
        let running = app.setup.running.is_some();
        ui.horizontal(|ui| {
            if w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("setup-run-all")), !running).clicked() {
                app.setup.log.clear();
                let rp = app.repaint.clone();
                app.setup.run(StepId::ALL.to_vec(), sha.clone(), rp);
            }
            if running && ui.button(tr!("cancel")).clicked() {
                app.setup.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            ui.label(RichText::new(format!("commit {}", &sha[..9.min(sha.len())])).monospace().color(t.muted));
        });
        ui.add_space(12.0);
        for (i, s) in StepId::ALL.iter().enumerate() {
            let st = app.setup.status.get(s).cloned().unwrap_or(StepStatus::Pending);
            let (icon, col, label) = match &st {
                StepStatus::Pending => (ic::CIRCLE, t.muted, tr!("st-pending")),
                StepStatus::Running => (ic::SPINNER, t.accent, tr!("st-running")),
                StepStatus::Ok(_) => (ic::CHECK_CIRCLE, t.success, tr!("st-ok")),
                StepStatus::Skipped(_) => (ic::CHECK_CIRCLE, t.success, tr!("st-skipped")),
                StepStatus::Error(_) => (ic::X_CIRCLE, t.danger, tr!("st-error")),
            };
            // Pasos como lista numerada, sin tarjetas: el icono de estado ya separa cada fila.
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(18.0).color(col));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}. {}", i + 1, s.title())).strong());
                        if !matches!(st, StepStatus::Pending) {
                            w::badge(ui, &t, &label, col);
                        }
                    });
                    ui.label(RichText::new(s.explanation()).color(t.muted));
                    if let StepStatus::Error(e) = &st {
                        ui.label(RichText::new(e).color(t.danger));
                    }
                    if matches!(st, StepStatus::Running)
                        && let Some(p) = app.setup.progress.get(s)
                    {
                        ui.add(egui::ProgressBar::new(*p).fill(t.accent).show_percentage());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let key = match st {
                        StepStatus::Pending => Some("run"),
                        StepStatus::Error(_) => Some("retry"),
                        _ => None,
                    };
                    if let Some(k) = key
                        && !running
                        && ui.button(tr!(k)).clicked()
                    {
                        let rp = app.repaint.clone();
                        app.setup.run(vec![*s], sha.clone(), rp);
                    }
                });
            });
            ui.add_space(14.0);
        }
        if let Some(p) = app.setup.ready_client.clone() {
            ui.add_space(6.0);
            w::banner(ui, &t, t.success, ic::CHECK_CIRCLE, &tr!("setup-client-ready"), &p.to_string_lossy(), |ui| {
                if ui.button(tr!("use-this")).clicked() {
                    app.settings.client_path = Some(p.clone());
                    app.settings.setup_done = true;
                    app.settings.save();
                    app.restart_session();
                }
            });
        }
        if !app.setup.log.is_empty() {
            ui.add_space(10.0);
            egui::CollapsingHeader::new(tr!("setup-log")).default_open(true).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
                    for (_, l) in &app.setup.log {
                        ui.label(RichText::new(l).monospace().small().color(t.muted));
                    }
                });
            });
        }
    });
}
