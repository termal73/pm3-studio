//! Simular: cualquier orden `lf * sim` / `hf * sim` del build, con panel en
//! vivo, registro de lo que hace el lector y parada limpia.

use super::widgets as w;
use super::{App, Job};
use crate::commands::{Catalog, FormState};
use crate::icons as ic;
use crate::parse::hf::HfSearch;
use crate::parse::lf::LfSearch;
use crate::tr;
use eframe::egui::{self, RichText};
use std::time::Instant;

pub struct SimRun {
    pub line: String,
    pub name: String,
    pub started: Instant,
}

#[derive(Default)]
pub struct SimState {
    pub active: Option<SimRun>,
    pub log: Vec<String>,
    pub keys: Vec<String>,
    pub selected: Option<String>,
    pub forms: std::collections::HashMap<String, FormState>,
    pub filter: String,
    pub ended_by_button: bool,
    partial: String,
}

/// Lo que interesa de cada línea de una simulación.
#[derive(Debug, PartialEq)]
pub enum SimLine {
    ButtonStop,
    Key(String),
    Reader(String),
    Other,
}

pub fn parse_sim_line(l: &str) -> SimLine {
    let low = l.to_lowercase();
    if low.contains("button pressed") || low.contains("aborted via keyboard") || low.contains("simulation stopped") || low.contains("user aborted") { // i18n-ok: salida del cliente
        return SimLine::ButtonStop;
    }
    if low.contains("key") && (low.contains("found") || low.contains("recovered") || low.contains("mfkey"))
        && let Some(k) = l.split(|c: char| !c.is_ascii_hexdigit()).find(|x| x.len() == 12) {
            return SimLine::Key(k.to_uppercase());
        }
    if low.contains("auth") || low.contains("read") || low.contains("reader") || low.contains("nt:") || low.contains("nr:") || low.contains("ar:") {
        return SimLine::Reader(l.trim().to_string());
    }
    SimLine::Other
}

/// Todas las órdenes de simulación del build.
pub fn sim_commands(cat: &Catalog) -> Vec<String> {
    let mut v: Vec<String> = cat.commands.keys().filter(|n| (n.starts_with("lf ") || n.starts_with("hf ")) && (n.ends_with(" sim") || n.ends_with(" brute") || n.ends_with(" litesim"))).cloned().collect();
    v.sort_by_key(|n| (!n.starts_with("lf "), n.clone()));
    v
}

impl SimState {
    pub fn start(&mut self, line: String, name: String) {
        self.active = Some(SimRun { line, name, started: Instant::now() });
        self.log.clear();
        self.keys.clear();
        self.ended_by_button = false;
        self.partial.clear();
    }

    pub fn on_chunk(&mut self, text: &str) {
        self.partial.push_str(text);
        while let Some(i) = self.partial.find('\n') {
            let raw: String = self.partial.drain(..=i).collect();
            for l in crate::ansi::to_plain_lines(&raw) {
                let l = crate::ansi::strip_level(&l).to_string();
                if l.trim().is_empty() || l.contains("pm3 -->") {
                    continue;
                }
                match parse_sim_line(&l) {
                    SimLine::ButtonStop => self.ended_by_button = true,
                    SimLine::Key(k)
                        if !self.keys.contains(&k) => {
                            self.keys.push(k);
                        }
                    _ => {}
                }
                self.log.push(l);
            }
        }
        let n = self.log.len();
        if n > 2000 {
            self.log.drain(..n - 2000);
        }
    }

    pub fn finish(&mut self, cancelled: bool) {
        if let Some(r) = self.active.take() {
            let secs = r.started.elapsed().as_secs();
            self.log.push(if cancelled { tr!("sim-stopped", s = secs) } else { tr!("sim-ended", s = secs) });
        }
    }

    pub fn prefill_from_lf(&mut self, s: &LfSearch) {
        let Some(tag) = s.tags.first() else { return };
        let k = tag.kind.to_lowercase();
        if k.contains("em410x") || k.contains("em 410x") {
            self.selected = Some("lf em 410x sim".into());
            let cat = Catalog::bundled();
            if let Some(c) = cat.get("lf em 410x sim") {
                let mut st = FormState::for_command(c);
                if let (Some(i), Some(id)) = (c.options.iter().position(|o| o.long.as_deref() == Some("--id")), tag.id.clone()) {
                    st.values[i] = id;
                }
                self.forms.insert("lf em 410x sim".into(), st);
            }
        } else if k.contains("hid") {
            self.selected = Some("lf hid sim".into());
            let cat = Catalog::bundled();
            if let (Some(c), Some(raw)) = (cat.get("lf hid sim"), tag.raw.clone()) {
                let mut st = FormState::for_command(c);
                if let Some(i) = c.options.iter().position(|o| o.long.as_deref() == Some("--raw")) {
                    st.values[i] = raw;
                }
                self.forms.insert("lf hid sim".into(), st);
            }
        }
    }

    pub fn prefill_from_hf(&mut self, s: &HfSearch) {
        let cat = Catalog::bundled();
        let name = "hf 14a sim";
        let Some(c) = cat.get(name) else { return };
        let mut st = FormState::for_command(c);
        if let (Some(i), Some(uid)) = (c.options.iter().position(|o| o.long.as_deref() == Some("--uid")), s.uid.clone()) {
            st.values[i] = uid.replace(' ', "");
        }
        if let Some(i) = c.options.iter().position(|o| o.long.as_deref() == Some("--type")) {
            // Tipos de `hf 14a sim`: 1 = MIFARE Classic 1k, 7 = NTAG215 / Amiibo...
            st.values[i] = if s.is_mifare_classic() { "1".into() } else { "2".into() };
        }
        self.forms.insert(name.into(), st);
        self.selected = Some(name.into());
    }
}

pub fn demo(app: &mut App) {
    app.sim.selected = Some("lf em 410x sim".into());
    app.sim.start("lf em 410x sim --id 0F0368568B".into(), "lf em 410x sim".into());
    app.sim.on_chunk("[=] Simulating EM410x ID 0F0368568B\n[=] Press pm3-button to abort simulation\n[#] reader auth attempt\n"); // i18n-ok: demo
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    w::header(ui, &t, &tr!("nav-sim"), &tr!("sim-sub"));
    if let Some(run) = &app.sim.active {
        let hf = run.name.starts_with("hf ");
        let secs = run.started.elapsed().as_secs();
        let line = run.line.clone();
        crate::theme::card_colored(ui, &t, crate::theme::blend(t.surface, t.secondary, 0.08), t.secondary, app.settings.cyber_glow && t.is_cyber(), |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::BROADCAST).size(34.0).color(t.secondary));
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr!("simulating")).size(22.0).family(t.heading_family()).color(t.text));
                    ui.label(RichText::new(&line).monospace().color(t.muted));
                    ui.horizontal(|ui| {
                        w::badge(ui, &t, if hf { "HF 13,56 MHz" } else { "LF 125 kHz" }, t.secondary);
                        ui.label(RichText::new(format!("{:02}:{:02}", secs / 60, secs % 60)).monospace().size(16.0));
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::danger(ui, &t, &tr!("stop"), true).clicked()
                        && let Some(s) = &app.session
                    {
                        s.cancel();
                    }
                });
            });
            ui.label(RichText::new(if hf { tr!("antenna-hf") } else { tr!("antenna-lf") }).small().color(t.muted));
        });
        ui.add_space(10.0);
    }
    if app.sim.ended_by_button && app.sim.active.is_none() {
        ui.label(RichText::new(tr!("sim-button")).color(t.muted));
    }
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("sim-source"));
            ui.add(egui::TextEdit::singleline(&mut app.sim.filter).hint_text(tr!("filter")).desired_width(f32::INFINITY));
            let all = sim_commands(&app.catalog);
            let f = app.sim.filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("simlist").max_height(150.0).show(ui, |ui| {
                for n in all.iter().filter(|n| f.is_empty() || n.contains(&f)) {
                    let sel = app.sim.selected.as_deref() == Some(n.as_str());
                    if ui.selectable_label(sel, RichText::new(n).monospace()).clicked() {
                        app.sim.selected = Some(n.clone());
                    }
                }
            });
            ui.add_space(8.0);
            if let Some(name) = app.sim.selected.clone()
                && let Some(cmd) = app.catalog.get(&name).cloned()
            {
                ui.label(RichText::new(&cmd.description).color(t.muted));
                if name.ends_with(" brute") {
                    ui.label(RichText::new(tr!("brute-notice")).color(t.warning));
                    ui.checkbox(&mut app.lf.brute_ack, tr!("brute-ack"));
                }
                let st = app.sim.forms.entry(name.clone()).or_insert_with(|| FormState::for_command(&cmd));
                let line = w::command_form(ui, &t, &cmd, st, "sim");
                if name == "hf mf sim" {
                    ui.label(RichText::new(tr!("mf-sim-eload")).small().color(t.muted));
                }
                if let Ok(l) = line {
                    w::mono_block(ui, &t, &format!("pm3 --> {l}"));
                    let ok = app.connected() && !app.busy() && (!name.ends_with(" brute") || app.lf.brute_ack);
                    if w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("start-sim")), ok).clicked() {
                        app.sim.start(l.clone(), name.clone());
                        app.run(&l, Job::Sim);
                    }
                }
            }
        });
        let ui = &mut cols[1];
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("sim-log"));
            if app.sim.log.is_empty() {
                ui.label(RichText::new(tr!("sim-log-empty")).color(t.muted));
            }
            egui::ScrollArea::vertical().id_salt("simlog").max_height(360.0).stick_to_bottom(true).show(ui, |ui| {
                for l in &app.sim.log {
                    let col = match parse_sim_line(l) {
                        SimLine::Key(_) => t.success,
                        SimLine::Reader(_) => t.secondary,
                        SimLine::ButtonStop => t.warning,
                        SimLine::Other => t.text,
                    };
                    ui.label(RichText::new(l).monospace().color(col));
                }
            });
            if !app.sim.keys.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(tr!("keys-recovered")).strong());
                for k in &app.sim.keys {
                    ui.label(RichText::new(k).monospace().color(t.success));
                }
                if ui.button(tr!("save-to-dict")).clicked() {
                    let p = crate::platform::dumps_dir().join("pm3gui-user-keys.dic");
                    let mut cur = std::fs::read_to_string(&p).unwrap_or_default();
                    let have = crate::export::parse_key_list(&cur);
                    for k in &app.sim.keys {
                        if !have.contains(k) {
                            cur.push_str(&format!("{k}\n"));
                        }
                    }
                    let _ = std::fs::write(&p, cur);
                    app.toast(tr!("saved", file = p.to_string_lossy().to_string()), super::ToastKind::Ok);
                }
            }
        });
    });
    ui.add_space(10.0);
    ui.label(RichText::new(tr!("easy-sim-note")).small().color(t.muted));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_output_lines() {
        assert_eq!(parse_sim_line("[=] Button pressed, user aborted"), SimLine::ButtonStop);
        assert_eq!(parse_sim_line("[+] Found valid key [ a0a1a2a3a4a5 ]"), SimLine::Key("A0A1A2A3A4A5".into()));
        assert_eq!(parse_sim_line("[+] mfkey32v2 ... key 0 [ FFFFFFFFFFFF ] found"), SimLine::Key("FFFFFFFFFFFF".into()));
        assert!(matches!(parse_sim_line("[#] Auth attempt sector 0 key A nt: 01200145 nr: 3a2b ar: 77"), SimLine::Reader(_)));
        assert_eq!(parse_sim_line("[=] Simulating EM410x"), SimLine::Other);
    }

    #[test]
    fn sim_commands_come_from_catalog() {
        let v = sim_commands(&Catalog::bundled());
        for n in ["lf em 410x sim", "lf hid sim", "hf 14a sim", "hf mf sim", "lf fdxb sim"] {
            assert!(v.iter().any(|x| x == n), "{n}");
        }
        assert!(v.first().unwrap().starts_with("lf "));
    }

    #[test]
    fn chunks_split_into_lines() {
        let mut s = SimState::default();
        s.start("lf em 410x sim --id 01".into(), "lf em 410x sim".into());
        s.on_chunk("[=] Simulating\n[+] Found valid ke");
        s.on_chunk("y [ A0A1A2A3A4A5 ]\n");
        assert_eq!(s.keys, vec!["A0A1A2A3A4A5"]);
        s.on_chunk("[=] Button pressed, user aborted\n");
        assert!(s.ended_by_button);
    }
}
