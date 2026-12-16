//! Dispositivo: puerto, versión y estado de las antenas.

use super::widgets as w;
use super::{App, Job};
use crate::icons as ic;
use crate::parse::hw::{Rating, Tuning};
use crate::theme::blend;
use crate::tr;
use eframe::egui::{self, RichText};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        w::header_with(ui, &t, &tr!("nav-device"), |ui| port_status(app, ui));
        crate::ui::learn::intro(app, ui, "device");
        port_row(app, ui);

        if app.client().is_none() {
            w::banner(ui, &t, t.danger, ic::WARNING, &tr!("err-no-client"), &tr!("err-no-client-body"), |ui| {
                if ui.button(tr!("nav-settings")).clicked() {
                    app.set_section(super::Section::Settings);
                }
            });
            return;
        }
        if !app.device.linux_issues.is_empty() {
            linux_fix(app, ui);
        }
        if app.ports.is_empty() && app.settings.backend != crate::session::Backend::Mock {
            w::empty(ui, &t, ic::USB, &tr!("no-device"), &tr!("no-device-hint"));
            if cfg!(not(windows)) {
                ui.vertical_centered(|ui| {
                    if ui.button(tr!("nav-setup")).clicked() {
                        app.set_section(super::Section::Setup);
                    }
                });
            }
            return;
        }
        if let Some(e) = app.session_error.clone() {
            w::banner(ui, &t, t.danger, ic::PLUGS, &tr!("session-error"), &e, |ui| {
                if ui.button(tr!("retry")).clicked() {
                    app.restart_session();
                }
            });
            ui.add_space(12.0);
        }

        ui.columns(2, |cols| {
            version_card(app, &mut cols[0]);
            tune_card(app, &mut cols[1]);
        });
    });
}

fn version_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, &tr!("version-title"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.tut_click(crate::tutorial::Target::Version, ui.add_enabled(app.connected() && !app.device.version_busy, egui::Button::new(ic::ARROW_CLOCKWISE)).on_hover_text(tr!("refresh"))) {
                    app.device.version_busy = true;
                    app.run("hw version", Job::HwVersion);
                }
            });
        });
        let Some(v) = app.device.version.clone() else {
            if app.device.version_busy || (app.session.is_some() && !app.session_ready) {
                w::spinner_label(ui, &t, &tr!("talking-to-device"));
            } else if let Some(e) = &app.device.error {
                ui.label(RichText::new(e).color(t.danger));
            } else {
                ui.label(RichText::new(tr!("no-data")).color(t.muted));
            }
            return;
        };
        if let Some(chip) = &v.chip {
            ui.label(RichText::new(chip).size(18.0).family(t.heading_family()).color(t.text));
        }
        if let (Some(kb), Some(pct)) = (v.flash_kb, v.flash_used_pct) {
            ui.add_space(4.0);
            ui.label(RichText::new(tr!("flash-usage", kb = kb, pct = pct)).color(t.muted));
            ui.add(egui::ProgressBar::new(pct as f32 / 100.0).desired_height(6.0).fill(t.accent));
        }
        ui.add_space(10.0);
        egui::Grid::new("ver").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            let short = |s: &Option<String>| s.as_deref().map(|x| crate::parse::hw::version_tag(x).unwrap_or_else(|| x.to_string())).unwrap_or_else(|| "—".into());
            w::kv(ui, &t, &tr!("client"), &short(&v.client), true);
            w::kv(ui, &t, "Bootrom", &short(&v.bootrom), true);
            w::kv(ui, &t, "OS", &short(&v.os), true);
            w::kv(ui, &t, &tr!("firmware-model"), v.model.as_deref().unwrap_or("—"), false);
            if !v.fpga.is_empty() {
                w::kv(ui, &t, "FPGA", &tr!("fpga-images", n = v.fpga.len()), false);
            }
        });
        match v.firmware_matches_client() {
            Some(true) => {
                ui.add_space(8.0);
                w::badge(ui, &t, &format!("{}  {}", ic::CHECK_CIRCLE, tr!("fw-match")), t.success);
            }
            Some(false) => {
                ui.add_space(8.0);
                w::badge(ui, &t, &format!("{}  {}", ic::WARNING, tr!("fw-mismatch")), t.warning);
            }
            None => {}
        }
    });
}

fn rating_color(t: &crate::theme::Tokens, r: Rating) -> eframe::egui::Color32 {
    match r {
        Rating::Good => t.success,
        Rating::Acceptable => t.warning,
        Rating::Weak => t.danger,
    }
}

fn volt_meter(ui: &mut egui::Ui, t: &crate::theme::Tokens, label: &str, v: Option<f32>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match v {
            Some(v) => {
                let r = Rating::from_volts(v);
                ui.label(RichText::new(r.label()).color(rating_color(t, r)));
                ui.label(RichText::new(format!("{v:.2} V")).monospace().size(16.0).color(t.text));
            }
            None => {
                ui.label(RichText::new("—").color(t.muted));
            }
        });
    });
    if let Some(v) = v {
        // Escala hasta 45 V; marcas en 20 y 30 V.
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 3.0, blend(t.surface, t.text, 0.08));
        let f = (v / 45.0).clamp(0.0, 1.0);
        let mut fill = rect;
        fill.set_width(rect.width() * f);
        p.rect_filled(fill, 3.0, rating_color(t, Rating::from_volts(v)));
        for m in [20.0, 30.0] {
            let x = rect.left() + rect.width() * m / 45.0;
            p.line_segment([egui::pos2(x, rect.top() - 2.0), egui::pos2(x, rect.bottom() + 2.0)], egui::Stroke::new(1.0, t.muted));
        }
    }
    ui.add_space(8.0);
}

fn tune_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, &tr!("tune-title"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = app.device.tune_busy;
                if app.tut_click(crate::tutorial::Target::Tune, w::primary(ui, &t, &tr!("tune-run"), app.connected() && !busy && !app.busy())) {
                    app.device.tune_busy = true;
                    app.run("hw tune", Job::HwTune);
                }
            });
        });
        if app.device.tune_busy {
            w::spinner_label(ui, &t, &tr!("tune-running"));
            return;
        }
        let Some(tu) = app.device.tune.clone() else {
            ui.label(RichText::new(tr!("tune-empty")).color(t.muted));
            return;
        };
        ui.add_space(4.0);
        volt_meter(ui, &t, "LF 125 kHz", tu.lf_125_v);
        volt_meter(ui, &t, "LF 134 kHz", tu.lf_134_v);
        volt_meter(ui, &t, &tr!("nav-hf"), tu.hf_v);
        if let Some(f) = tu.lf_opt_khz {
            let tn = Tuning::from_optimal_khz(f);
            let col = match tn {
                Tuning::Tuned => t.success,
                Tuning::Shifted => t.warning,
                Tuning::Detuned => t.danger,
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("lf-optimal")).color(t.muted));
                ui.label(RichText::new(format!("{f:.2} kHz")).monospace().color(t.text));
                w::badge(ui, &t, &tn.label(), col);
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tu.verdict()).color(t.text).strong());
        if tu.rdv4_false_positive {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("rdv4-note"))).small().color(t.muted));
        }
    });
}

/// Panel "Solucionar" de Linux: cada problema con su explicación y la orden exacta.
fn linux_fix(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let user = crate::device::current_user();
    for issue in app.device.linux_issues.clone() {
        let cmd = issue.fix_command(&user);
        w::banner(ui, &t, t.warning, ic::WRENCH, &issue.title(), &issue.explanation(), |ui| {
            ui.label(RichText::new(&cmd).monospace().small());
            if ui.button(format!("{}  {}", ic::COPY, tr!("copy-cmd"))).clicked() {
                ui.ctx().copy_text(cmd.clone());
            }
            if ui.button(tr!("li-fix")).clicked() {
                app.set_section(super::Section::Setup);
            }
        });
        ui.add_space(8.0);
    }
}

/// Puerto: texto de estado con un equipo; selector con nombres legibles solo
/// si hay más de uno. La elección se recuerda por número de serie.
fn port_row(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    // Revisión del chip del equipo conectado, para nombrarlo si no tiene serie.
    if let (Some(cur), Some(rev)) = (app.ports.iter().find(|p| Some(&p.name) == app.port.as_ref()), app.device.version.as_ref().and_then(|v| v.chip.as_deref()).and_then(crate::device::chip_rev)) {
        app.device.revs.insert(crate::device::stable_id(cur), rev);
    }
    let labels: Vec<String> = app.ports.iter().map(|p| crate::device::friendly_label(p, app.device.revs.get(&crate::device::stable_id(p)).map(String::as_str))).collect();
    if app.ports.len() > 1 {
        let cur = app.ports.iter().position(|p| Some(&p.name) == app.port.as_ref()).map(|i| labels[i].clone()).unwrap_or_else(|| tr!("no-port"));
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("port-several", n = app.ports.len())).color(t.muted));
            egui::ComboBox::from_id_salt("port").width(300.0).selected_text(cur).show_ui(ui, |ui| {
                for (p, l) in app.ports.iter().zip(&labels) {
                    let r = ui.selectable_label(app.port.as_ref() == Some(&p.name), l);
                    if r.on_hover_text(RichText::new(format!("{}  {:04X}:{:04X}  {}", p.name, p.vid, p.pid, p.kind.label())).monospace()).clicked() {
                        chosen = Some(p.clone());
                    }
                }
            });
        });
        if let Some(c) = chosen {
            app.port = Some(c.name.clone());
            app.settings.preferred_port = Some(crate::device::stable_id(&c));
            app.settings.save();
            app.restart_session();
        }
        ui.add_space(14.0);
    }
}

/// Puerto actual y reconexión, a la derecha del título (de derecha a izquierda).
fn port_status(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    if ui.button(format!("{}  {}", ic::ARROW_CLOCKWISE, tr!("reconnect"))).clicked() {
        app.restart_session();
    }
    if let Some(by) = app.ports.iter().find(|p| Some(&p.name) == app.port.as_ref()).and_then(|p| p.by_id.clone()) {
        ui.label(RichText::new(by).small().monospace().color(t.muted));
    }
    match (&app.port, app.connected()) {
        (Some(p), connected) => {
            ui.label(RichText::new(p).monospace().color(if connected { t.text } else { t.muted }));
        }
        (None, _) => {
            ui.label(RichText::new(tr!("no-port")).color(t.muted));
        }
    }
    if app.settings.port_override_on {
        ui.label(RichText::new(tr!("port-override-active")).small().color(t.warning));
    }
}

/// Ajustes: forzar un puerto concreto (desactivado por defecto).
pub fn override_settings(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.add_space(10.0);
    let mut changed = ui.checkbox(&mut app.settings.port_override_on, tr!("port-override")).changed();
    if app.settings.port_override_on {
        ui.horizontal(|ui| {
            let hint = if cfg!(windows) { "COM6" } else { "/dev/ttyACM0" };
            changed |= ui.add(egui::TextEdit::singleline(&mut app.settings.port_override).font(egui::TextStyle::Monospace).desired_width(220.0).hint_text(hint)).lost_focus();
        });
    }
    ui.label(RichText::new(tr!("port-override-hint")).small().color(t.muted));
    if changed {
        app.settings.save();
        app.port = None;
        app.last_scan = std::time::Instant::now() - std::time::Duration::from_secs(10);
    }
}
