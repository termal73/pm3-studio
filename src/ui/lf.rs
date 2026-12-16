//! Baja frecuencia: auto-detección, un panel por protocolo generado desde
//! commands.json (lectura, clonado, simulación, prueba de lector) y T55xx.

use super::widgets as w;
use super::{App, Job, Section};
use crate::commands::{Catalog, FormState};
use crate::icons as ic;
use crate::parse::lf::{LfSearch, T55Block, T55Detect};
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::HashMap;

#[derive(Default)]
pub struct LfState {
    pub search: Option<LfSearch>,
    pub searching: bool,
    pub proto: Option<String>,
    pub filter: String,
    pub forms: HashMap<String, FormState>,
    pub results: HashMap<String, Vec<String>>,
    pub reading: Option<String>,
    pub t55: Option<T55Detect>,
    pub t55_dump: Vec<T55Block>,
    pub brute_ack: bool,
}

/// Protocolo LF: prefijo de órdenes (`lf em 410x`) y qué permite.
#[derive(Clone, Debug, PartialEq)]
pub struct Proto {
    pub prefix: String,
    pub read: Option<String>,
    pub clone: Option<String>,
    pub sim: Option<String>,
    pub brute: Option<String>,
    pub others: Vec<String>,
}

pub const PINNED: [&str; 6] = ["lf hid", "lf em 410x", "lf indala", "lf awid", "lf t55xx", "lf fdxb"];

/// Todos los protocolos LF con orden de lectura (`reader`/`demod`/`detect`/`info`).
pub fn protocols(cat: &Catalog) -> Vec<Proto> {
    let mut map: std::collections::BTreeMap<String, Proto> = Default::default();
    for name in cat.commands.keys().filter(|n| n.starts_with("lf ")) {
        let Some((prefix, last)) = name.rsplit_once(' ') else { continue };
        if prefix == "lf" {
            continue;
        }
        let e = map.entry(prefix.to_string()).or_insert_with(|| Proto { prefix: prefix.to_string(), read: None, clone: None, sim: None, brute: None, others: vec![] });
        match last {
            "reader" => e.read = Some(name.clone()),
            "demod" | "detect" | "info" if e.read.is_none() || last == "detect" => e.read = Some(name.clone()),
            "clone" => e.clone = Some(name.clone()),
            "sim" => e.sim = Some(name.clone()),
            "brute" => e.brute = Some(name.clone()),
            _ => e.others.push(name.clone()),
        }
    }
    // Solo los que leen algo; los subárboles de utilidades (p. ej. `lf em`) quedan fuera.
    let mut v: Vec<Proto> = map.into_values().filter(|p| p.read.is_some()).collect();
    v.sort_by_key(|p| (!PINNED.contains(&p.prefix.as_str()), p.prefix.clone()));
    v
}

/// Panel al que lleva una etiqueta encontrada por `lf search`.
pub fn proto_for_kind(kind: &str, protos: &[Proto]) -> Option<String> {
    let k = kind.to_lowercase().replace(' ', "");
    protos
        .iter()
        .filter(|p| p.prefix != "lf t55xx")
        .find(|p| {
            let last = p.prefix.trim_start_matches("lf ").replace(' ', "");
            k.contains(&last) || (last == "em410x" && k.contains("em410x")) || (last == "hid" && k.contains("hidprox"))
        })
        .map(|p| p.prefix.clone())
}

impl LfState {
    pub fn on_done(&mut self, kind: &Job, lines: &[String]) {
        match kind {
            Job::LfSearch => {
                self.searching = false;
                self.search = Some(crate::parse::lf::parse_lf_search(lines));
            }
            Job::LfRead(p) => {
                self.reading = None;
                self.results.insert(p.clone(), lines.iter().map(|l| crate::ansi::strip_level(l).to_string()).filter(|l| !l.trim().is_empty()).collect());
            }
            Job::T55Detect => {
                self.reading = None;
                self.t55 = Some(crate::parse::lf::parse_t55_detect(lines));
            }
            Job::T55Dump => {
                self.reading = None;
                self.t55_dump = crate::parse::lf::parse_t55_dump(lines);
            }
            _ => {}
        }
    }

    pub fn load_demo(&mut self) {
        let (out, _) = crate::mock::respond("lf search");
        self.search = Some(crate::parse::lf::parse_lf_search(&crate::ansi::to_plain_lines(&out)));
        self.proto = Some("lf em 410x".into());
        let (out, _) = crate::mock::respond("lf em 410x reader");
        self.results.insert("lf em 410x".into(), crate::ansi::to_plain_lines(&out).iter().map(|l| crate::ansi::strip_level(l).to_string()).collect());
    }
}

pub fn demo_confirm_parts() -> (String, String, Vec<(String, Job)>) {
    (tr!("confirm-clone-title"), tr!("confirm-clone-body"), vec![("lf em 410x clone --id 0F0368568B".into(), Job::Write("EM410x".into()))])
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let protos = protocols(&app.catalog);
    w::header(ui, &t, &tr!("nav-lf"), &tr!("lf-sub"));
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("autodetect")), app.connected() && !app.busy()).clicked() {
            app.lf.searching = true;
            app.run("lf search", Job::LfSearch);
        }
        ui.label(RichText::new(tr!("lf-place")).color(t.muted));
    });
    ui.add_space(10.0);
    if app.lf.searching {
        w::spinner_label(ui, &t, &tr!("lf-searching"));
    } else if let Some(s) = app.lf.search.clone() {
        let target = s.tags.first().and_then(|tag| proto_for_kind(&tag.kind, &protos));
        let col = if s.tags.is_empty() { t.muted } else { t.success };
        w::banner(ui, &t, col, ic::WAVE_SINE, &s.summary_es(), &s.chipset.clone().map(|c| tr!("chipset", chip = c)).unwrap_or_default(), |ui| {
            if let Some(p) = target {
                if ui.button(tr!("open-panel")).clicked() {
                    app.lf.proto = Some(p);
                }
                if ui.button(tr!("simulate-read")).clicked() {
                    app.sim.prefill_from_lf(&s);
                    app.set_section(Section::Simulate);
                }
            }
        });
    }
    ui.add_space(12.0);

    egui::Panel::left("lf-protos").resizable(false).exact_size(210.0).frame(egui::Frame::new()).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.lf.filter).hint_text(tr!("filter")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("lfp").show(ui, |ui| {
            let f = app.lf.filter.to_lowercase();
            for p in protos.iter().filter(|p| f.is_empty() || p.prefix.contains(&f)) {
                let sel = app.lf.proto.as_deref() == Some(p.prefix.as_str());
                let name = p.prefix.trim_start_matches("lf ").to_uppercase();
                let pinned = PINNED.contains(&p.prefix.as_str());
                let mut tags = String::new();
                if p.clone.is_some() {
                    tags.push_str(" ✎");
                }
                if p.sim.is_some() {
                    tags.push_str(" ◉");
                }
                let label = RichText::new(format!("{}{name}{tags}", if pinned { "★ " } else { "" })).monospace().color(if sel { t.accent } else { t.text });
                if ui.selectable_label(sel, label).clicked() {
                    app.lf.proto = Some(p.prefix.clone());
                }
            }
        });
        ui.label(RichText::new(tr!("lf-legend")).small().color(t.muted));
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 18, ..Default::default() })).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("lfpanel").auto_shrink(false).show(ui, |ui| match app.lf.proto.clone() {
            None => w::empty(ui, &t, ic::WAVE_SINE, &tr!("lf-pick"), &tr!("lf-pick-hint")),
            Some(p) if p == "lf t55xx" => t55_panel(app, ui),
            Some(p) => {
                if let Some(proto) = protos.iter().find(|x| x.prefix == p).cloned() {
                    proto_panel(app, ui, &proto);
                }
            }
        });
    });
}

fn proto_panel(app: &mut App, ui: &mut egui::Ui, p: &Proto) {
    let t = app.t.clone();
    let title = p.prefix.trim_start_matches("lf ").to_uppercase();
    ui.label(RichText::new(&title).size(20.0).family(t.heading_family()).color(t.text));
    if let Some(c) = p.read.as_ref().and_then(|r| app.catalog.get(r)) {
        ui.label(RichText::new(&c.description).color(t.muted));
    }
    ui.horizontal(|ui| {
        for (has, key) in [(p.read.is_some(), "cap-read"), (p.clone.is_some(), "cap-clone"), (p.sim.is_some(), "cap-sim"), (p.brute.is_some(), "cap-brute")] {
            if has {
                w::badge(ui, &t, &tr!(key), t.secondary);
            }
        }
        if p.clone.is_none() && p.sim.is_none() {
            w::badge(ui, &t, &tr!("read-only"), t.muted);
        }
    });
    ui.add_space(12.0);

    // Lectura
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("read"));
        if let Some(r) = &p.read {
            let reading = app.lf.reading.as_deref() == Some(p.prefix.as_str());
            ui.horizontal(|ui| {
                if w::primary(ui, &t, &tr!("read-card"), app.connected() && !app.busy()).clicked() {
                    app.lf.reading = Some(p.prefix.clone());
                    app.run(r, Job::LfRead(p.prefix.clone()));
                }
                ui.label(RichText::new(r).monospace().color(t.muted));
                if reading {
                    ui.add(egui::Spinner::new().color(t.accent));
                }
            });
        }
        if let Some(lines) = app.lf.results.get(&p.prefix) {
            ui.add_space(8.0);
            let kv = w::output_kv(lines);
            if kv.is_empty() {
                w::mono_block(ui, &t, &lines.join("\n"));
                let txt = lines.join(" ").to_lowercase();
                if txt.contains("no ") || txt.contains("fail") || txt.contains("couldn't") {
                    ui.label(RichText::new(tr!("demod-help")).color(t.warning));
                }
            } else {
                egui::Grid::new(("lfkv", &p.prefix)).num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    for (k, v) in kv {
                        w::kv(ui, &t, &k, &v, true);
                    }
                });
                egui::CollapsingHeader::new(tr!("raw-output")).id_salt(("raw", &p.prefix)).show(ui, |ui| w::mono_block(ui, &t, &lines.join("\n")));
            }
        }
    });
    ui.add_space(12.0);

    if let Some(c) = p.clone.clone() {
        form_card(app, ui, &c, &tr!("clone-title"), &tr!("clone-hint"), Action::Write);
        ui.add_space(12.0);
    }
    if let Some(c) = p.sim.clone() {
        form_card(app, ui, &c, &tr!("sim-title"), &tr!("sim-hint"), Action::Sim);
        ui.add_space(12.0);
    }
    if let Some(c) = p.brute.clone() {
        egui::CollapsingHeader::new(RichText::new(tr!("brute-title")).color(t.warning)).id_salt(("brute", &p.prefix)).show(ui, |ui| {
            ui.label(RichText::new(tr!("brute-notice")).color(t.warning));
            ui.checkbox(&mut app.lf.brute_ack, tr!("brute-ack"));
            if app.lf.brute_ack {
                form_card(app, ui, &c, &tr!("brute-title"), "", Action::Sim);
            }
        });
        ui.add_space(12.0);
    }
    if !p.others.is_empty() {
        egui::CollapsingHeader::new(tr!("more-commands")).id_salt(("more", &p.prefix)).show(ui, |ui| {
            for o in &p.others {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(o).monospace());
                    if crate::commands::is_destructive_name(o) {
                        w::badge(ui, &t, &tr!("destructive"), t.danger);
                    }
                    if ui.small_button(tr!("open-in-explorer")).clicked() {
                        app.cmds.select(o, &app.catalog);
                        app.set_section(Section::Commands);
                    }
                });
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Write,
    Sim,
}

/// Formulario de una orden con su botón: escritura (con confirmación) o simulación.
pub fn form_card(app: &mut App, ui: &mut egui::Ui, name: &str, title: &str, hint: &str, action: Action) {
    let t = app.t.clone();
    let Some(cmd) = app.catalog.get(name).cloned() else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, title);
        if !hint.is_empty() {
            ui.label(RichText::new(hint).color(t.muted));
            ui.add_space(6.0);
        }
        let st = app.lf.forms.entry(name.to_string()).or_insert_with(|| FormState::for_command(&cmd));
        let line = w::command_form(ui, &t, &cmd, st, name);
        ui.add_space(8.0);
        match line {
            Ok(l) => {
                w::mono_block(ui, &t, &format!("pm3 --> {l}"));
                ui.add_space(6.0);
                let ok = app.connected() && !app.busy();
                match action {
                    Action::Write => {
                        if w::danger(ui, &t, title, ok).clicked() {
                            app.ask_confirm(tr!("confirm-clone-title"), tr!("confirm-clone-body"), vec![(l, Job::Write(cmd.name.clone()))], None);
                        }
                    }
                    Action::Sim => {
                        if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), ok).clicked() {
                            app.sim.start(l.clone(), cmd.name.clone());
                            app.run(&l, Job::Sim);
                            app.set_section(Section::Simulate);
                        }
                    }
                }
            }
            Err(errs) => {
                for (i, e) in errs {
                    let n = cmd.options.get(i).map(|o| o.display_name()).unwrap_or_default();
                    ui.label(RichText::new(format!("{n}: {e}")).small().color(t.danger));
                }
            }
        }
    });
}

fn t55_panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new("T55xx / T5577").size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(tr!("t55-sub")).color(t.muted));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let ok = app.connected() && !app.busy();
        if w::primary(ui, &t, &tr!("t55-detect"), ok).clicked() {
            app.lf.reading = Some("lf t55xx".into());
            app.run("lf t55xx detect", Job::T55Detect);
        }
        if ui.add_enabled(ok, egui::Button::new(tr!("t55-dump"))).clicked() {
            app.lf.reading = Some("lf t55xx".into());
            app.run("lf t55xx dump", Job::T55Dump);
        }
        if w::danger(ui, &t, &tr!("t55-wipe"), ok).clicked() {
            app.ask_confirm(tr!("t55-wipe"), tr!("t55-wipe-body"), vec![("lf t55xx wipe".into(), Job::Write("T55xx".into())), ("lf t55xx detect".into(), Job::T55Detect)], None);
        }
        if app.lf.reading.as_deref() == Some("lf t55xx") {
            ui.add(egui::Spinner::new().color(t.accent));
        }
    });
    ui.add_space(10.0);
    if let Some(d) = app.lf.t55.clone() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            if d.failed {
                ui.label(RichText::new(tr!("t55-failed")).color(t.warning));
                return;
            }
            egui::Grid::new("t55").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                w::kv(ui, &t, &tr!("chip"), d.chip.as_deref().unwrap_or("—"), false);
                w::kv(ui, &t, &tr!("modulation"), d.modulation.as_deref().unwrap_or("—"), false);
                w::kv(ui, &t, &tr!("bitrate"), d.bit_rate.as_deref().unwrap_or("—"), false);
                w::kv_tip(ui, &t, &tr!("block0"), &tr!("block0-tip"), d.block0.as_deref().unwrap_or("—"), true);
                let pw = match d.password_set {
                    Some(true) => tr!("yes"),
                    Some(false) => tr!("no"),
                    None => "—".into(),
                };
                w::kv(ui, &t, &tr!("password-set"), &pw, false);
            });
        });
        ui.add_space(10.0);
    }
    if !app.lf.t55_dump.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("t55d").num_columns(4).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
                for h in [tr!("page"), tr!("block"), "Hex".to_string(), tr!("role")] {
                    ui.label(RichText::new(h).color(t.muted));
                }
                ui.end_row();
                for b in &app.lf.t55_dump {
                    let role = match (b.page, b.block) {
                        (0, 0) => tr!("role-config"),
                        (0, 7) => tr!("role-password"),
                        (1, _) => tr!("role-trace"),
                        _ => tr!("role-data"),
                    };
                    ui.label(RichText::new(b.page.to_string()).monospace());
                    ui.label(RichText::new(b.block.to_string()).monospace());
                    ui.label(RichText::new(&b.hex).monospace().color(if b.block == 0 { t.hex_access } else { t.text }));
                    ui.label(RichText::new(role).color(t.muted));
                    ui.end_row();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lf_reader_has_a_panel() {
        let cat = Catalog::bundled();
        let protos = protocols(&cat);
        for name in cat.commands.keys().filter(|n| n.starts_with("lf ") && (n.ends_with(" reader") || n.ends_with(" demod"))) {
            let prefix = name.rsplit_once(' ').unwrap().0;
            assert!(protos.iter().any(|p| p.prefix == prefix), "{name}");
        }
        let em = protos.iter().find(|p| p.prefix == "lf em 410x").unwrap();
        assert_eq!(em.clone.as_deref(), Some("lf em 410x clone"));
        assert_eq!(em.sim.as_deref(), Some("lf em 410x sim"));
        assert!(protos.iter().any(|p| p.prefix == "lf t55xx"));
        assert_eq!(&protos[0].prefix, "lf awid");
    }

    #[test]
    fn search_result_maps_to_panel() {
        let protos = protocols(&Catalog::bundled());
        assert_eq!(proto_for_kind("EM410x ID", &protos).as_deref(), Some("lf em 410x"));
        assert_eq!(proto_for_kind("HID Prox ID", &protos).as_deref(), Some("lf hid"));
        assert_eq!(proto_for_kind("Indala ID", &protos).as_deref(), Some("lf indala"));
    }
}
