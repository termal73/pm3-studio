//! Baja frecuencia: auto-detección con acciones contextuales, un panel
//! destacado por protocolo (`crate::lf`), paneles de chips programables
//! (T5577, EM4x05/4x50/4x70, Hitag, PCF7931), importación de Flipper y el
//! resto de órdenes de cada uno con su protección.

pub mod allcmds;
mod chips;
mod context;
pub mod dlg;
mod flipper;
pub mod proto;
mod t55;

use super::widgets as w;
use super::{App, Job, ToastKind};
use crate::commands::{Catalog, FormState};
use crate::icons as ic;
use crate::lf::{Decoded, LfJob, Values};
use crate::parse::lf::LfSearch;
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::{HashMap, HashSet};

pub use proto::Tab;

/// Chips programables o de memoria con panel propio (no son un ID fijo).
pub const CHIPS: &[(&str, &str)] = &[
    ("lf t55xx", "T5577 / T55x7 / Q5"),
    ("lf em 4x05", "EM4205 / EM4305 / EM4469"),
    ("lf em 4x50", "EM4x50"),
    ("lf em 4x70", "EM4x70 / ID48"),
    ("lf hitag", "Hitag 1 / Hitag 2"),
    ("lf hitag hts", "Hitag S (82xx)"),
    ("lf hitag htu", "Hitag µ (8265)"),
    ("lf pcf7931", "PCF7931"),
];

/// Protocolos que aparecen primero en la lista.
pub const PINNED: [&str; 6] = ["lf hid", "lf em 410x", "lf indala", "lf awid", "lf fdxb", "lf t55xx"];

/// Órdenes LF que modifican algo y no están en ningún panel propio, con el motivo.
#[cfg(test)]
pub const ONLY_IN_ORDENES: &[(&str, &str)] = &[
    ("lf sim", "emulación en bruto del GraphBuffer, sin protocolo: sección Simular"),
    ("lf simask", "emulación ASK en bruto, sin protocolo: sección Simular"),
    ("lf simfsk", "emulación FSK en bruto, sin protocolo: sección Simular"),
    ("lf simpsk", "emulación PSK en bruto, sin protocolo: sección Simular"),
    ("lf simbidir", "emulación bidireccional en bruto, sin protocolo: sección Simular"),
];

/// Prefijos con panel propio (destacados + chips).
#[cfg(test)]
pub fn panel_prefixes(cat: &Catalog) -> Vec<String> {
    let mut v: Vec<String> = crate::lf::all().iter().map(|p| p.prefix().to_string()).collect();
    v.extend(CHIPS.iter().map(|(p, _)| p.to_string()).filter(|p| cat.commands.keys().any(|n| n.starts_with(&format!("{p} ")))));
    v
}

/// Resultado de una comprobación tras clonar.
#[derive(Clone, Debug, PartialEq)]
pub enum Verify {
    Ok(Values),
    Mismatch { expected: Values, got: Option<Values> },
}

#[derive(Default)]
pub struct LfState {
    pub search: Option<LfSearch>,
    pub searching: bool,
    /// Protocolo identificado por `lf search` y sus campos.
    pub hit: Option<(String, Decoded)>,
    pub proto: Option<String>,
    pub filter: String,
    pub forms: HashMap<String, FormState>,
    pub reading: Option<String>,
    pub decoded: HashMap<String, Decoded>,
    pub raw: HashMap<String, Vec<String>>,
    pub enc: HashMap<String, Values>,
    pub tab: HashMap<String, Tab>,
    pub target: HashMap<String, proto::Target>,
    pub clone_check: HashMap<String, proto::CloneCheck>,
    pub verify: HashMap<String, Verify>,
    pub batches: HashMap<String, crate::batch::Batch>,
    /// Última salida de una orden lanzada desde un panel: (orden, líneas).
    pub outputs: HashMap<String, (String, Vec<String>)>,
    /// Lectura de comprobación tras escribir: (orden, correcto).
    pub readback: HashMap<String, (String, Option<bool>)>,
    pub cmd_sel: HashMap<String, String>,
    pub secret_ack: HashSet<String>,
    pub brute_ack: bool,
    pub t55: t55::T55State,
    pub chips: chips::ChipState,
    pub flipper: flipper::FlipperState,
}

impl LfState {
    pub fn on_done(&mut self, kind: &Job, lines: &[String]) {
        match kind {
            Job::LfSearch => {
                self.searching = false;
                self.search = Some(crate::parse::lf::parse_lf_search(lines));
                self.hit = crate::lf::identify(lines).map(|(p, d)| (p.prefix().to_string(), d));
            }
            Job::LfRead(p) => {
                self.reading = None;
                self.store_read(p, lines);
            }
            Job::T55Detect => {
                self.reading = None;
                self.t55.on_detect(lines);
            }
            Job::T55Dump => {
                self.reading = None;
                self.t55.on_dump(lines);
            }
            _ => {}
        }
    }

    fn store_read(&mut self, prefix: &str, lines: &[String]) {
        self.raw.insert(prefix.to_string(), lines.to_vec());
        match crate::lf::by_prefix(prefix).and_then(|p| p.parse(lines)) {
            Some(d) => {
                self.decoded.insert(prefix.to_string(), d);
            }
            None => {
                self.decoded.remove(prefix);
            }
        }
    }

    /// Estado de ejemplo para las capturas e2e: lf search con EM4100 leído.
    pub fn load_demo(&mut self) {
        let (out, _) = crate::mock::respond("lf search");
        let lines = crate::ansi::to_plain_lines(&out);
        self.on_done(&Job::LfSearch, &lines);
        self.proto = Some("lf em 410x".into());
        let (out, _) = crate::mock::respond("lf em 410x reader");
        self.store_read("lf em 410x", &crate::ansi::to_plain_lines(&out));
    }

    /// Estado e2e de un protocolo concreto ya leído, en la pestaña `tab`.
    pub fn load_demo_proto(&mut self, prefix: &str, tab: Tab) {
        let cmd = format!("{prefix} reader");
        if let Some((out, _)) = crate::lf::mock::respond(&cmd, &cmd) {
            self.store_read(prefix, &crate::ansi::to_plain_lines(&out));
        }
        if let Some(d) = self.decoded.get(prefix) {
            self.enc.insert(prefix.to_string(), d.values.clone());
        }
        self.proto = Some(prefix.to_string());
        self.tab.insert(prefix.to_string(), tab);
    }
}

/// Estados e2e de los paneles LF (capturas con `PM3GUI_E2E=1`). `false` si
/// `state` no es de este paquete.
pub fn e2e_state(app: &mut App, state: &str) -> bool {
    let demo = |cmd: &str| crate::ansi::to_plain_lines(&crate::mock::respond(cmd).0);
    match state {
        "lfb-hid-read" => app.lf.load_demo_proto("lf hid", Tab::Read),
        "lfb-hid-clone" => {
            app.lf.load_demo_proto("lf hid", Tab::Clone);
            app.lf.clone_check.insert("lf hid".into(), proto::CloneCheck::from_output(&demo("lf t55xx detect")));
        }
        "lfb-fdxb" => app.lf.load_demo_proto("lf fdxb", Tab::Read),
        "lfb-em-all" => app.lf.load_demo_proto("lf em 410x", Tab::All),
        "lfb-ctx" => app.lf.load_demo(),
        "lfb-t55-blocks" | "lfb-t55-config" => {
            app.lf.t55.on_detect(&demo("lf t55xx detect"));
            app.lf.t55.on_dump(&demo("lf t55xx dump"));
            app.lf.t55.tab = if state == "lfb-t55-blocks" { t55::T55Tab::Blocks } else { t55::T55Tab::Config };
            app.lf.proto = Some("lf t55xx".into());
        }
        "lfb-hitag" => {
            let lines = crate::ansi::to_plain_lines(&crate::lf::mock::respond("lf hitag info", "lf hitag info").map(|r| r.0).unwrap_or_default());
            app.lf.chips.on_cmd("lf hitag", "lf hitag info", &lines);
            app.lf.proto = Some("lf hitag".into());
        }
        "lfb-zx" => app.lf.proto = Some("lf zx".into()),
        "lfb-flipper" => {
            let em = crate::flipper::rfid::to_string(&crate::flipper::rfid::RfidFile::new("EM4100", &[0x0F, 0x03, 0x68, 0x56, 0x8B]));
            let hid = crate::flipper::rfid::to_string(&crate::flipper::rfid::RfidFile::new("H10301", &[0x76, 0x06, 0x43]));
            let samples = [
                ("lfrfid/oficina.rfid", em),
                ("lfrfid/garaje.rfid", hid),
                ("lfrfid/llavero.rfid", "Filetype: Flipper RFID key\nVersion: 1\nKey type: Hitag1\nData: 1A 2B 3C 4D\n".into()),
                ("lfrfid/roto.rfid", "Filetype: Flipper RFID key\nVersion: 1\nKey type: EM4100\nData: 01\n".into()),
                ("subghz/puerta.sub", "Filetype: Flipper SubGhz Key File\n".into()),
            ];
            app.lf.flipper.items = samples.iter().map(|(n, t)| flipper::inspect(std::path::Path::new(n), t)).collect();
            app.lf.proto = Some(flipper::KEY.into());
        }
        _ => return false,
    }
    true
}

/// Resultado de una orden `Job::LfX`.
pub fn on_done(app: &mut App, job: LfJob, lines: &[String]) {
    let lf = &mut app.lf;
    match job {
        LfJob::CloneDetect { prefix } => {
            lf.reading = None;
            lf.clone_check.insert(prefix, proto::CloneCheck::from_output(lines));
        }
        LfJob::Verify { prefix, expected } => {
            lf.reading = None;
            let got = crate::lf::by_prefix(&prefix).and_then(|p| p.parse(lines)).map(|d| d.values);
            let ok = got.as_ref().is_some_and(|g| expected.iter().all(|(k, v)| g.get(k).is_none_or(|x| x.eq_ignore_ascii_case(v))));
            let res = if ok { Verify::Ok(got.unwrap_or_default()) } else { Verify::Mismatch { expected, got } };
            let ok = matches!(res, Verify::Ok(_));
            lf.verify.insert(prefix, res);
            if ok {
                app.toast(tr!("lf-verify-ok"), ToastKind::Ok);
            } else {
                app.toast(tr!("lf-verify-bad"), ToastKind::Error);
            }
        }
        LfJob::Batch { prefix } => {
            let decoded = crate::lf::by_prefix(&prefix).and_then(|p| p.parse(lines));
            let again = proto::batch_row(lf, &prefix, decoded);
            if again {
                let cmd = format!("{prefix} reader");
                app.run(&cmd, Job::LfX(LfJob::Batch { prefix }));
            }
        }
        LfJob::Cmd { owner, name } => {
            lf.reading = None;
            if owner == "lf t55xx" {
                lf.t55.on_cmd(&name, lines);
            } else {
                lf.chips.on_cmd(&owner, &name, lines);
            }
            if name.ends_with(" reader") || name.ends_with(" demod") {
                lf.store_read(&owner, lines);
            }
            lf.outputs.insert(owner, (name, lines.to_vec()));
        }
        LfJob::Readback { owner, name, expected } => {
            if owner == "lf t55xx" {
                lf.t55.on_cmd(&name, lines);
            }
            let ok = expected.as_deref().map(|e| allcmds::readback_ok(lines, e));
            lf.readback.insert(owner.clone(), (name, ok));
            lf.outputs.insert(owner, (tr!("lf-readback"), lines.to_vec()));
            match ok {
                Some(true) => app.toast(tr!("lf-readback-ok"), ToastKind::Ok),
                Some(false) => app.toast(tr!("lf-readback-bad"), ToastKind::Error),
                None => {}
            }
        }
    }
}

/// Salida parcial de una orden `Job::LfX` (progreso de fuerza bruta).
pub fn on_chunk(lf: &mut LfState, job: &LfJob, text: &str) {
    if let LfJob::Cmd { owner, name } = job
        && owner == "lf t55xx"
        && name == "lf t55xx bruteforce"
    {
        lf.t55.on_brute_chunk(text);
    }
}

pub fn demo_confirm_parts() -> (String, String, Vec<(String, Job)>) {
    (tr!("lf-confirm-write-title"), tr!("lf-confirm-write-body"), vec![("lf em 410x clone --id 0F0368568B".into(), Job::LfX(LfJob::Cmd { owner: "lf em 410x".into(), name: "lf em 410x clone".into() }))])
}

/// Elemento de la lista de la izquierda.
struct Entry {
    key: String,
    name: String,
    aliases: &'static [&'static str],
    khz: u32,
}

fn entries(cat: &Catalog) -> (Vec<Entry>, Vec<Entry>, Vec<Entry>) {
    let mut ids: Vec<Entry> = crate::lf::all().iter().map(|p| Entry { key: p.prefix().into(), name: p.name().into(), aliases: p.aliases(), khz: p.freq_khz() }).collect();
    ids.sort_by_key(|e| (PINNED.iter().position(|p| *p == e.key).unwrap_or(99), e.name.to_lowercase()));
    let chips = CHIPS
        .iter()
        .filter(|(p, _)| cat.commands.keys().any(|n| n.starts_with(&format!("{p} "))))
        .map(|(p, n)| Entry { key: p.to_string(), name: n.to_string(), aliases: &[], khz: 125 })
        .collect();
    let absent = crate::lf::ABSENT.iter().map(|(p, n, _)| Entry { key: p.to_string(), name: n.to_string(), aliases: &[], khz: 125 }).collect();
    (ids, chips, absent)
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    w::header(ui, &t, &tr!("nav-lf"), &tr!("lf-sub"));
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("autodetect")), app.connected() && !app.busy()).clicked() {
            app.lf.searching = true;
            app.run("lf search", Job::LfSearch);
        }
        ui.label(RichText::new(tr!("lf-place")).color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.selectable_label(app.lf.proto.as_deref() == Some(flipper::KEY), tr!("flp-open")).clicked() {
                app.lf.proto = Some(flipper::KEY.into());
            }
            if app.busy() && ui.button(format!("{}  {}", ic::STOP, tr!("lf-stop"))).clicked()
                && let Some(s) = &app.session
            {
                s.cancel();
            }
        });
    });
    ui.add_space(10.0);
    if app.lf.searching {
        w::spinner_label(ui, &t, &tr!("lf-searching"));
        ui.add_space(12.0);
    } else if app.lf.search.is_some() && (app.lf.proto.is_none() || app.lf.proto == app.lf.hit.as_ref().map(|h| h.0.clone())) {
        // Las acciones de la última detección, solo mientras se mira esa tarjeta.
        context::show(app, ui);
        ui.add_space(12.0);
    }

    let (ids, chips, absent) = entries(&app.catalog);
    egui::Panel::left("lfprotos").resizable(false).exact_size(220.0).frame(egui::Frame::new()).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.lf.filter).hint_text(tr!("lf-filter")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("lfp").show(ui, |ui| {
            let f = app.lf.filter.to_lowercase();
            let matches = |e: &Entry| f.is_empty() || e.name.to_lowercase().contains(&f) || e.key.contains(&f) || e.aliases.iter().any(|a| a.to_lowercase().contains(&f));
            for (title, list) in [(tr!("lf-group-ids"), &ids), (tr!("lf-group-chips"), &chips), (tr!("lf-group-absent"), &absent)] {
                let shown: Vec<&Entry> = list.iter().filter(|e| matches(e)).collect();
                if shown.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(title).small().strong().color(t.muted));
                for e in shown {
                    let sel = app.lf.proto.as_deref() == Some(e.key.as_str());
                    let r = ui
                        .horizontal(|ui| {
                            let r = ui.selectable_label(sel, RichText::new(&e.name).color(if sel { t.accent } else { t.text }));
                            if e.khz != 125 {
                                ui.label(RichText::new(format!("{} kHz", e.khz)).small().monospace().color(t.muted));
                            }
                            r
                        })
                        .inner;
                    if r.clicked() {
                        app.lf.proto = Some(e.key.clone());
                    }
                }
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 18, ..Default::default() })).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("lfpanel").auto_shrink(false).show(ui, |ui| {
            let key = app.lf.proto.clone();
            match key.as_deref() {
                None => w::empty(ui, &t, ic::WAVE_SINE, &tr!("lf-pick"), &tr!("lf-pick-hint")),
                Some(flipper::KEY) => flipper::show(app, ui),
                Some("lf t55xx") => t55::show(app, ui),
                Some(k) => match crate::lf::by_prefix(k) {
                    Some(p) => proto::show(app, ui, p),
                    None => chips::show(app, ui, k),
                },
            }
        });
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Sim,
}

/// Formulario de una orden con su botón de emular. Lo usan otros paneles
/// (HF) para sus órdenes `sim`.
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
                ui.label(RichText::new(format!("pm3 --> {l}")).monospace().color(t.secondary));
                ui.add_space(6.0);
                let ok = app.connected() && !app.busy();
                match action {
                    Action::Sim => {
                        if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), ok).clicked() {
                            app.sim.start(l.clone(), cmd.name.clone());
                            app.run(&l, Job::Sim);
                            app.set_section(super::Section::Simulate);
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

/// Línea de salida de la última orden del panel `owner`, plegable.
pub fn last_output(app: &mut App, ui: &mut egui::Ui, owner: &str) {
    let t = app.t.clone();
    if let Some((name, ok)) = app.lf.readback.get(owner) {
        let (txt, col) = match ok {
            Some(true) => (tr!("lf-readback-ok"), t.success),
            Some(false) => (tr!("lf-readback-bad"), t.danger),
            None => (tr!("lf-readback-done"), t.muted),
        };
        ui.label(RichText::new(format!("{txt} ({name})")).color(col));
    }
    if let Some((name, lines)) = app.lf.outputs.get(owner) {
        egui::CollapsingHeader::new(RichText::new(tr!("lf-last-output", cmd = name.clone())).color(t.muted)).id_salt(("lfout", owner)).show(ui, |ui| {
            w::mono_block(ui, &t, &lines.join("\n"));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claves que se pasan por variable (etiquetas de campo, descripciones,
    /// notas, formatos impresos, roles…): todas existen en los dos idiomas.
    #[test]
    fn dynamic_keys_resolve() {
        use crate::i18n::{Lang, translate_in};
        let dirs = [concat!(env!("CARGO_MANIFEST_DIR"), "/src/lf"), concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui/lf")];
        let mut keys = std::collections::BTreeSet::new();
        for d in dirs {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let text = std::fs::read_to_string(e.path()).unwrap();
                for part in text.split('"').skip(1).step_by(2) {
                    if (part.starts_with("lf-") || part.starts_with("flp-")) && !part.ends_with('-') && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
                        keys.insert(part.to_string());
                    }
                }
            }
        }
        assert!(keys.len() > 200, "{}", keys.len());
        for k in keys {
            for l in [Lang::Es, Lang::En] {
                assert_ne!(translate_in(l, &k, &[]), k, "{k} ({l:?})");
            }
        }
    }

    /// Cada subárbol LF con órdenes de tarjeta tiene panel: destacado, chip o "no disponible".
    #[test]
    fn every_lf_subtree_has_a_panel() {
        let cat = Catalog::bundled();
        let panels = panel_prefixes(&cat);
        for name in cat.commands.keys().filter(|n| n.starts_with("lf ")) {
            let (prefix, last) = name.rsplit_once(' ').unwrap();
            if prefix == "lf" || prefix == "lf em" || last == "help" {
                continue;
            }
            assert!(panels.iter().any(|p| p == prefix), "{name} sin panel");
        }
        let (ids, chips, _) = entries(&cat);
        assert_eq!(ids[0].key, "lf hid");
        assert_eq!(chips.len(), CHIPS.len());
    }

    #[test]
    fn search_identifies_protocol() {
        let mut s = LfState::default();
        s.load_demo();
        assert_eq!(s.hit.as_ref().map(|h| h.0.as_str()), Some("lf em 410x"));
        assert!(s.decoded.contains_key("lf em 410x"));
    }

    #[test]
    fn guardall_is_searchable() {
        let p = crate::lf::by_prefix("lf gproxii").unwrap();
        assert!(p.aliases().iter().any(|a| a.contains("Guardall")));
    }
}
