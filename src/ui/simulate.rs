//! Simular: cualquier orden `lf * sim` / `hf * sim` del build, con panel en
//! vivo, registro de lo que hace el lector y parada limpia.

use super::widgets as w;
use super::{App, Job};
use crate::commands::{Catalog, FormState};
use crate::icons as ic;
use crate::parse::hf::HfSearch;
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
    /// Formularios rápidos: pestaña y valores por tipo.
    pub quick: usize,
    pub quick_vals: std::collections::HashMap<String, crate::lf::Values>,
    pub uid14: String,
    pub type14: u8,
}

/// Tipos de `hf 14a sim -t` y su ATQA/SAK en el firmware (armsrc/iso14443a.c, da509461b).
#[rustfmt::skip]
pub const SIM14A_TYPES: [(u8, &str, [u8; 2], u8); 15] = [
    (1, "MIFARE Classic 1k", [0x00, 0x04], 0x08), // i18n-ok
    (2, "MIFARE Ultralight", [0x00, 0x44], 0x00), // i18n-ok
    (3, "MIFARE DESFire", [0x03, 0x44], 0x20), // i18n-ok
    (4, "ISO/IEC 14443-4", [0x00, 0x04], 0x28), // i18n-ok
    (5, "MIFARE Tnp3xxx", [0x0F, 0x01], 0x01), // i18n-ok
    (6, "MIFARE Mini", [0x00, 0x44], 0x09), // i18n-ok
    (7, "MFU EV1 / NTAG215", [0x00, 0x44], 0x00), // i18n-ok
    (8, "MIFARE Classic 4k", [0x00, 0x02], 0x18), // i18n-ok
    (9, "FM11RF005SH", [0x00, 0x03], 0x0A), // i18n-ok
    (10, "ST25TA", [0x00, 0x42], 0x20), // i18n-ok
    (11, "JCOP / EMV", [0x00, 0x04], 0x20), // i18n-ok
    (12, "Seos 4K", [0x00, 0x01], 0x20), // i18n-ok
    (13, "MIFARE Ultralight C", [0x00, 0x44], 0x00), // i18n-ok
    (14, "MIFARE Ultralight AES", [0x00, 0x44], 0x00), // i18n-ok
    (15, "MIFARE Plus", [0x00, 0x44], 0x20), // i18n-ok
];

/// ATQA que responde la simulación: el firmware fija los bits 6-7 según el tamaño del UID.
pub fn sim14a_atqa(base: [u8; 2], uid_len: usize) -> [u8; 2] {
    let lo = base[1] & 0xBF;
    let lo = match uid_len {
        7 => lo | 0x40,
        10 => lo | 0x80,
        _ => lo,
    };
    [base[0], lo]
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

    /// Formulario rápido de ISO 14443-A con UID y tipo (desde un `.nfc` de Flipper).
    pub fn prefill_14a(&mut self, uid: &str, ty: u8) {
        self.uid14 = uid.to_string();
        self.type14 = ty;
        self.quick = 3;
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
    w::header(ui, &t, &tr!("nav-sim"));
    crate::ui::learn::intro(app, ui, "sim");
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
                        w::badge(ui, &t, &tr!(if hf { "nav-hf" } else { "nav-lf" }), t.secondary);
                        ui.label(RichText::new(format!("{:02}:{:02}", secs / 60, secs % 60)).monospace().size(16.0));
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if app.tut_click(crate::tutorial::Target::SimStop, w::danger(ui, &t, &tr!("stop"), true))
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
            quick(app, ui);
            ui.add_space(10.0);
            // Avanzado: todas las órdenes de simulación del build, con su
            // descripción primero y la orden después. Plegado salvo que haya una elegida.
            let open = app.sim.selected.is_some();
            egui::CollapsingHeader::new(RichText::new(tr!("sim-advanced")).strong().color(t.text)).id_salt("sim-adv").default_open(open).open(open.then_some(true)).show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.sim.filter).hint_text(tr!("filter")).desired_width(f32::INFINITY));
            let all = sim_commands(&app.catalog);
            let f = app.sim.filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("simlist").max_height(180.0).show(ui, |ui| {
                for n in all.iter() {
                    let desc = app.catalog.get(n).map(|c| c.description.lines().next().unwrap_or("").trim().trim_end_matches('.').to_string()).unwrap_or_default();
                    if !(f.is_empty() || n.contains(&f) || desc.to_lowercase().contains(&f)) {
                        continue;
                    }
                    let sel = app.sim.selected.as_deref() == Some(n.as_str());
                    let mut job = egui::text::LayoutJob::default();
                    let body = egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: t.text, ..Default::default() };
                    let mono = egui::TextFormat { font_id: egui::FontId::monospace(11.5), color: t.muted, ..Default::default() };
                    job.append(if desc.is_empty() { n } else { &desc }, 0.0, body);
                    job.append(n, 10.0, mono);
                    if ui.selectable_label(sel, job).clicked() {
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
                    if app.tut_click(crate::tutorial::Target::SimStart, w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("start-sim")), ok)) {
                        app.sim.start(l.clone(), name.clone());
                        app.run(&l, Job::Sim);
                    }
                }
            }
            });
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
                    let mut added = 0;
                    for k in app.sim.keys.clone() {
                        if app.keys.add(crate::keystore::Family::MfClassic, crate::keystore::KeyEntry::new(&k, "Crypto1", &tr!("lf-sq-key-label"))).is_ok() {
                            added += 1;
                        }
                    }
                    app.toast(tr!("lf-sq-keys-saved", n = added), super::ToastKind::Ok);
                }
            }
        });
    });
    ui.add_space(10.0);
    ui.label(RichText::new(tr!("easy-sim-note")).small().color(t.muted));
}

/// Formularios con campos legibles: EM4100, HID, FDX-B e ISO 14443-A.
fn quick(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    w::subheading(ui, &t, &tr!("lf-sq-quick"));
    let tabs = ["EM4100", "HID Prox", "FDX-B", "ISO 14443-A"]; // i18n-ok: protocolos
    ui.horizontal(|ui| {
        for (i, n) in tabs.iter().enumerate() {
            if ui.selectable_label(app.sim.quick == i, *n).clicked() {
                app.sim.quick = i;
            }
        }
    });
    ui.add_space(6.0);
    let ready = app.connected() && !app.busy();
    // Por qué no se puede simular todavía (el botón se ve siempre).
    let mut missing: Option<String> = None;
    let line = if app.sim.quick < 3 {
        let prefix = ["lf em 410x", "lf hid", "lf fdxb"][app.sim.quick];
        let Some(p) = crate::lf::by_prefix(prefix) else { return };
        let mut v = app.sim.quick_vals.get(prefix).cloned().unwrap_or_else(|| p.fields().iter().map(|f| (f.id.to_string(), f.default.to_string())).collect());
        egui::Grid::new(("simq", prefix)).num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            for f in p.fields().iter().filter(|f| !matches!(f.kind, crate::lf::FieldKind::Flag) || f.id == "animal") {
                ui.label(RichText::new(super::lf::proto::label(f.label)).color(t.text));
                let cur = v.entry(f.id.to_string()).or_insert_with(|| f.default.to_string());
                match f.kind {
                    crate::lf::FieldKind::Choice(opts) => {
                        egui::ComboBox::from_id_salt(("simqc", prefix, f.id)).selected_text(RichText::new(cur.as_str()).monospace()).show_ui(ui, |ui| {
                            for o in opts {
                                ui.selectable_value(cur, o.to_string(), RichText::new(*o).monospace());
                            }
                        });
                    }
                    crate::lf::FieldKind::Flag => {
                        let mut on = cur == "1";
                        if ui.checkbox(&mut on, "").changed() {
                            *cur = if on { "1".into() } else { "0".into() };
                        }
                    }
                    _ => {
                        ui.add(egui::TextEdit::singleline(cur).font(egui::TextStyle::Monospace).desired_width(180.0));
                    }
                }
                ui.end_row();
            }
        });
        app.sim.quick_vals.insert(prefix.to_string(), v.clone());
        // Sin errores mientras falte un campo obligatorio por rellenar.
        let blank = p.fields().iter().any(|f| f.default.is_empty() && f.kind != crate::lf::FieldKind::Flag && v.get(f.id).is_none_or(|x| x.trim().is_empty()));
        if blank {
            missing = Some(tr!("sim-fill-first"));
            None
        } else {
            match crate::lf::validate(p.fields(), &v).and_then(|ok| p.encode(&ok).map(|_| ok).map_err(|e| vec![(String::new(), e)])) {
                Ok(ok) => {
                    let a = p.sim_args(&ok);
                    Some((format!("{prefix} sim {a}").trim().to_string(), format!("{prefix} sim")))
                }
                Err(errs) => {
                    for (_, e) in errs {
                        ui.label(RichText::new(e).small().color(t.danger));
                    }
                    None
                }
            }
        }
    } else {
        if app.sim.type14 == 0 {
            app.sim.type14 = 1;
        }
        let mut ty = app.sim.type14;
        egui::Grid::new("simq14a").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("UID").color(t.text));
            ui.add(egui::TextEdit::singleline(&mut app.sim.uid14).font(egui::TextStyle::Monospace).desired_width(220.0).hint_text(tr!("lf-sq-uid-hint")));
            ui.end_row();
            ui.label(RichText::new(tr!("lf-sq-type")).color(t.text));
            let cur = SIM14A_TYPES.iter().find(|x| x.0 == ty).map(|x| x.1).unwrap_or("");
            egui::ComboBox::from_id_salt("simq14t").selected_text(format!("{ty}  {cur}")).show_ui(ui, |ui| {
                for (n, name, _, _) in SIM14A_TYPES {
                    ui.selectable_value(&mut ty, n, format!("{n}  {name}"));
                }
            });
            ui.end_row();
        });
        app.sim.type14 = ty;
        let uid: String = app.sim.uid14.chars().filter(|c| !c.is_whitespace() && *c != ':').collect::<String>().to_uppercase();
        let len = uid.len() / 2;
        let valid = uid.len().is_multiple_of(2) && uid.chars().all(|c| c.is_ascii_hexdigit()) && [4, 7, 10].contains(&len);
        if let Some((_, _, atqa, sak)) = SIM14A_TYPES.iter().find(|x| x.0 == ty) {
            let a = sim14a_atqa(*atqa, if valid { len } else { 4 });
            ui.label(RichText::new(format!("ATQA {:02X}{:02X}   SAK {sak:02X}", a[0], a[1])).monospace().color(t.secondary));
            ui.label(RichText::new(tr!("lf-sq-atqa-note")).small().color(t.muted));
        }
        if valid {
            Some((format!("hf 14a sim -t {ty} -u {uid}"), "hf 14a sim".to_string()))
        } else {
            missing = Some(tr!("sim-fill-uid"));
            if !uid.is_empty() {
                ui.label(RichText::new(tr!("lf-sq-uid-bad")).small().color(t.danger));
            }
            None
        }
    };
    if let Some((l, _)) = &line {
        ui.label(RichText::new(format!("pm3 --> {l}")).monospace().color(t.secondary));
    }
    let why = missing.unwrap_or_else(|| if app.connected() { tr!("hf-busy") } else { tr!("hf-need-device") });
    let r = w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("start-sim")), ready && line.is_some()).on_disabled_hover_text(why);
    if app.tut_click(crate::tutorial::Target::SimStart, r)
        && let Some((l, name)) = line
    {
        app.sim.start(l.clone(), name);
        app.run(&l, Job::Sim);
    }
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
    fn atqa_follows_uid_size() {
        assert_eq!(sim14a_atqa([0x00, 0x04], 4), [0x00, 0x04]);
        assert_eq!(sim14a_atqa([0x00, 0x44], 7), [0x00, 0x44]);
        assert_eq!(sim14a_atqa([0x00, 0x44], 4), [0x00, 0x04]);
        assert_eq!(sim14a_atqa([0x00, 0x04], 10), [0x00, 0x84]);
        let cat = Catalog::bundled();
        let c = cat.get("hf 14a sim").unwrap();
        assert!(c.options.iter().any(|o| o.short.as_deref() == Some("-t")) && c.options.iter().any(|o| o.short.as_deref() == Some("-u")));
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
