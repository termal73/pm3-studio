//! Panel EMV (solo lectura de tarjetas propias): PPSE → SELECT → GPO → READ
//! RECORD con registro de APDU, resumen y árbol TLV enmascarados por defecto.
//! "Mostrar" dura la sesión y no se guarda. Sin CSV ni lotes; guardar en la
//! biblioteca es opcional y enmascarado; los datos completos piden un aviso.

use super::view;
use crate::ui::widgets as w;
use crate::ui::{App, ToastKind};
use crate::hf::emv::{self, Read};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct EmvUi {
    pub read: Read,
    /// Mostrar datos completos (solo esta sesión; nunca se persiste).
    pub reveal: bool,
    /// Lecturas pendientes del AFL.
    pub queue: Vec<String>,
}

pub fn on_result(app: &mut App, step: &str, lines: &[String]) {
    let e = &mut app.hf.emv;
    match step {
        "pse" => {
            e.read = Read::default();
            e.read.absorb("pse", lines);
        }
        s if s.starts_with("select") => {
            e.read.absorb(s, lines);
        }
        "gpo" => {
            e.read.absorb("gpo", lines);
            if let Some(afl) = e.read.get(0x94) {
                e.queue = emv::afl_reads(&afl.value);
            }
        }
        s if s.starts_with("readrec") => e.read.absorb(s, lines),
        _ => {}
    }
    // Encadena las lecturas del AFL una a una.
    if step == "gpo" || step.starts_with("readrec") {
        if let Some(r) = (!app.hf.emv.queue.is_empty()).then(|| app.hf.emv.queue.remove(0)) {
            view::start(app, &format!("emv readrec -k -a {r}"), "emv", &format!("readrec {r}"));
        } else {
            app.toast(tr!("hf-emv-done"), ToastKind::Ok);
        }
    }
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    view::title(ui, &t, "EMV", "emv");
    view::limits(ui, &t, "hf-limit-emv");
    w::banner(ui, &t, t.secondary, ic::SHIELD_CHECK, &tr!("hf-emv-privacy-title"), &tr!("hf-emv-privacy"), |_| {});
    ui.add_space(8.0);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-emv-flow"));
        ui.label(RichText::new(tr!("hf-emv-flow-hint")).color(t.muted));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            view::run_primary(app, ui, &format!("1 · PPSE"), "emv pse -s -k -a", "emv", "pse");
            let aids = app.hf.emv.read.aids.clone();
            for (aid, label, _) in aids {
                let h = crate::hf::hex(&aid);
                let name = if label.is_empty() { h.clone() } else { format!("{label} ({h})") };
                if view::run_btn(app, ui, &format!("2 · SELECT {name}"), &format!("emv select -k -a {h}"), "emv", &format!("select {h}")) {
                    app.hf.emv.read.selected = Some(aid.clone());
                }
            }
            if app.hf.emv.read.selected.is_some() {
                view::run_btn(app, ui, "3 · GPO + READ RECORD", "emv gpo -k -m -a", "emv", "gpo"); // i18n-ok: nombres de comandos EMV
            }
            view::run_btn(app, ui, &tr!("hf-emv-search"), "emv search -s -a", "emv", "search");
            view::spinner_if(app, ui, "emv");
        });
    });
    ui.add_space(8.0);
    let r = app.hf.emv.read.clone();
    if !r.tlvs.is_empty() || !r.aids.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                w::subheading(ui, &t, &tr!("hf-emv-summary"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (icon, k) = if app.hf.emv.reveal { (ic::EYE_SLASH, "hf-emv-hide") } else { (ic::EYE, "hf-emv-show") };
                    if ui.button(format!("{icon}  {}", tr!(k))).on_hover_text(tr!("hf-emv-show-tip")).clicked() {
                        app.hf.emv.reveal = !app.hf.emv.reveal;
                    }
                });
            });
            let reveal = app.hf.emv.reveal;
            egui::Grid::new("emvsum").num_columns(2).spacing([16.0, 5.0]).show(ui, |ui| {
                for (k, v) in r.summary(reveal) {
                    ui.label(RichText::new(tr!(k)).color(t.muted));
                    ui.label(RichText::new(v).monospace());
                    ui.end_row();
                }
            });
            if let Some(a) = r.get(0x82) {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("AIP").color(t.muted));
                    for k in emv::aip(&a.value) {
                        w::badge(ui, &t, &tr!(k), t.secondary);
                    }
                });
            }
            if let Some(c) = r.get(0x8E) {
                let (_, _, rules) = emv::cvm_list(&c.value);
                ui.label(RichText::new(tr!("hf-emv-cvm")).color(t.muted));
                for (m, cond, next) in rules {
                    ui.label(RichText::new(format!("· {m} — {cond}{}", if next { format!(" ({})", tr!("hf-cvm-next")) } else { String::new() })).small());
                }
            }
            if let Some(u) = r.get(0x9F07) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr!("hf-emv-auc")).color(t.muted));
                    for k in emv::usage_control(&u.value) {
                        w::badge(ui, &t, &tr!(k), t.muted);
                    }
                });
            }
            ui.add_space(6.0);
            egui::CollapsingHeader::new(tr!("hf-tlv-tree")).id_salt("emvtlv").show(ui, |ui| super::apdu::tlv_tree(ui, &t, &r.tlvs, reveal));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("hf-emv-save-masked"))).clicked() {
                    let j = r.masked_json();
                    view::save_file(app, ui.ctx(), "emv-summary-masked.json", &[("JSON", "json")], move |_| Ok(j.clone().into_bytes()));
                }
                if ui.button(format!("{}  {}", ic::WARNING, tr!("hf-emv-save-full"))).clicked() {
                    app.hf.emv_full_confirm = true;
                }
            });
        });
        if app.hf.emv_full_confirm {
            let mut open = true;
            let mut go = false;
            egui::Window::new(tr!("hf-emv-full-title")).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| {
                ui.label(tr!("hf-emv-full-body"));
                if w::danger(ui, &t, &tr!("hf-emv-full-ok"), true).clicked() {
                    go = true;
                }
            });
            if go {
                let j = r.full_json();
                view::save_file(app, ui.ctx(), "emv-full.json", &[("JSON", "json")], move |_| Ok(j.clone().into_bytes()));
                open = false;
            }
            app.hf.emv_full_confirm = open;
        }
    }
    ui.add_space(8.0);
    // Registro de APDU del flujo, enmascarado.
    let log: Vec<String> = app.hf.out.iter().filter(|(k, _)| k.starts_with("emv|")).flat_map(|(_, v)| v.clone()).collect();
    if !log.is_empty() {
        let text = if app.hf.emv.reveal { log.join("\n") } else { crate::hf::mask::redact(&log.join("\n")) };
        egui::CollapsingHeader::new(tr!("raw-output")).id_salt("emvraw").show(ui, |ui| w::mono_block(ui, &t, &text));
    }
    super::context::panel(app, ui, "emv", None);
}
