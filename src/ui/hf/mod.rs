//! Alta frecuencia: auto-detección, selector de familias con distintivos y un
//! panel por familia del marco HF (`crate::hf`). Las familias sin panel propio
//! usan el panel genérico generado desde commands.json.

mod apdu;
mod batch;
use super::context;
mod emv;
mod fam;
mod mfc;
mod mfu;
pub(crate) mod view;

use crate::ui::widgets as w;
use super::{App, Job, Section, ToastKind};
use crate::commands::{Catalog, FormState};
use crate::hf::{Card, FamilyDef, HfJob, Mem, Panel};
use crate::icons as ic;
use crate::mifare::Dump;
use crate::parse::hf::HfSearch;
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

pub use mfc::Autopwn;

#[derive(Default)]
pub struct HfState {
    pub search: Option<HfSearch>,
    pub searching: bool,
    pub family: Option<String>,
    pub filter: String,
    pub autopwn: Autopwn,
    pub dump: Option<Dump>,
    pub original: Option<Dump>,
    pub dump_path: Option<PathBuf>,
    pub sel_sector: usize,
    pub edit: Option<(usize, String)>,
    pub backdoor: Option<bool>,
    // --- marco HF ---
    /// (familia, paso) del trabajo en curso.
    pub busy: Option<(String, String)>,
    pub forms: HashMap<String, FormState>,
    /// Salida por "familia|paso".
    pub out: HashMap<String, Vec<String>>,
    /// Ficha analizada por familia (panel genérico).
    pub cards: HashMap<String, Card>,
    pub mems: HashMap<String, Mem>,
    pub mfc: mfc::MfcExtra,
    pub mfu: mfu::MfuUi,
    pub apdu: apdu::ApduUi,
    pub batch: batch::UidLog,
    /// Órdenes de cambio de clave con "He guardado la clave" marcado.
    pub key_saved: HashSet<String>,
    /// Última línea de cada escritura en curso (para la relectura).
    pub pending_write: HashMap<String, String>,
    /// Relecturas de verificación: orden de escritura → salida.
    pub verified: HashMap<String, Vec<String>>,
    pub emv: emv::EmvUi,
    pub emv_full_confirm: bool,
    /// Diálogos de fichero no bloqueantes del área HF.
    pub dlg: crate::filedlg::FileDlg,
    pub pending_save: Option<view::SaveContent>,
    /// Panel contextual de acciones (pestaña/orden abierta, clave manual).
    pub ctx: context::CtxState,
    /// Modo e2e: desplaza la vista hasta el panel de acciones.
    pub e2e_focus: bool,
    /// Estado de los extras por familia (NTAG 424, …).
    pub fam: fam::FamUi,
}

/// Estados de demostración del modo e2e (`PM3STUDIO_E2E`) para el área HF.
/// Devuelve `false` si el estado no es de HF.
pub fn e2e_prepare(app: &mut App, state: &str) -> bool {
    app.hf.e2e_focus = false;
    match state {
        "hf-mfc-autopwn" => {
            // "Recuperar claves y volcar" ya terminado, con la salida simulada
            // de `hf mf autopwn` pasada por los mismos manejadores que la sesión.
            app.hf.family = Some("hf mf".into());
            app.hf.autopwn = Autopwn { running: true, started: Some(std::time::Instant::now()), ..Default::default() };
            let (out, _) = crate::mock::respond("hf mf autopwn --1k");
            app.hf.on_autopwn_chunk(&out);
            let _ = mfc::on_autopwn_done(&mut app.hf, &crate::ansi::to_plain_lines(&out));
        }
        "hf-mfc-open-cancel" => {
            // "Abrir volcado" y el usuario cancela el diálogo: el hilo del
            // diálogo devuelve una lista vacía (sin abrir un diálogo real).
            app.hf.family = Some("hf mf".into());
            app.hf.dlg.inject("mf-open", Vec::new());
        }
        "hf-mfc-after-cancel" => app.hf.family = Some("hf mf".into()),
        "hf-editor" => {
            app.hf.load_demo();
            app.hf.mfc.sel_block = Some(5);
            app.hf.mfc.e2e_editor = true;
        }
        "hf-clone" => {
            // Destino detectado como gen1a y la confirmación de cload abierta.
            app.hf.load_demo();
            app.hf.backdoor = Some(true);
            app.hf.mfc.e2e_editor = true;
            let p = crate::platform::dumps_dir().join("pm3-studio-write-3AF73501.bin");
            app.ask_confirm(tr!("restore-gen1"), tr!("restore-gen1-body"), vec![(format!("hf mf cload --1k -f {}", crate::session::quote_path(&p.display().to_string())), Job::Write("hf mf cload".into()))], None);
        }
        "hf-cload" => {
            // Volcado recién leído (autopwn simulado lo guarda en disco) y la
            // orden cload abierta: el fichero aparece ya rellenado.
            app.hf.load_demo();
            let _ = crate::mock::respond("hf mf autopwn");
            let p = crate::platform::dumps_dir().join(format!("hf-mf-{}-dump.bin", crate::mock::MOCK_UID));
            app.hf.dump_path = Some(p.clone());
            app.recent.note(&p, "hf mf", Some(crate::mock::MOCK_UID.into()), Some(crate::parse::hf::MfcSize::K1));
            app.hf.forms.clear();
            app.hf.ctx.sel.insert("hf mf".into(), (context::Intent::Write, Some("hf mf cload".into())));
            app.hf.e2e_focus = true;
        }
        "hf-actions" => {
            app.hf.load_demo();
            app.hf.e2e_focus = true;
        }
        "hf-mfu" => {
            app.hf.family = Some("hf mfu".into());
            let lines = crate::ansi::to_plain_lines(crate::hf::mfu::INFO_NTAG215);
            app.hf.mfu.info = Some(crate::hf::mfu::parse_info(&lines));
        }
        "hf-mfdes" => {
            app.hf.family = Some("hf mfdes".into());
            let to = |t: &str| t.lines().map(String::from).collect::<Vec<_>>();
            generic_result(app, "hf mfdes", "info", &to(crate::hf::desfire::DEMO_INFO));
            generic_result(app, "hf mfdes", "lsapp", &to(crate::hf::desfire::DEMO_LSAPP));
            app.hf.fam.e2e_extra = true;
        }
        "hf-thinfilm" => {
            app.hf.family = Some("hf thinfilm".into());
            app.hf.fam.tf_url = "https://proxmark.com".into(); // i18n-ok: ejemplo
            app.hf.fam.e2e_extra = true;
        }
        _ => return false,
    }
    true
}

#[derive(Clone, Debug)]
pub struct Family {
    pub prefix: String,
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub sim: Option<String>,
    pub sniff: Option<String>,
}

/// Órdenes de cada subárbol HF del catálogo, clasificadas para los distintivos.
pub fn families(cat: &Catalog) -> Vec<Family> {
    use crate::hf::actions::{Kind, classify};
    let mut map: BTreeMap<String, Family> = BTreeMap::new();
    for name in cat.commands.keys() {
        let Some(prefix) = crate::hf::subtree(name) else { continue };
        if name.ends_with(" help") {
            continue;
        }
        let e = map.entry(prefix.clone()).or_insert_with(|| Family { prefix, read: vec![], write: vec![], sim: None, sniff: None });
        let last = name.rsplit(' ').next().unwrap_or("");
        match classify(name) {
            Kind::Sim => e.sim = e.sim.clone().or(Some(name.clone())),
            Kind::Sniff => e.sniff = Some(name.clone()),
            k if k.writes() => e.write.push(name.clone()),
            Kind::Read if matches!(last, "info" | "reader" | "search" | "dump" | "list" | "detect" | "scan" | "ndefread" | "read" | "litedump" | "lsapp" | "getfs" | "decode" | "getuid" | "getversion" | "pse") => e.read.push(name.clone()),
            _ => {}
        }
    }
    let mut v: Vec<Family> = map.into_values().collect();
    for f in &mut v {
        f.read.sort_by_key(|r| (!(r.ends_with(" info") || r.ends_with(" reader")), r.clone()));
    }
    v
}

impl HfState {
    pub fn on_autopwn_chunk(&mut self, text: &str) {
        mfc::on_autopwn_chunk(self, text);
    }

    pub fn on_done(&mut self, kind: &Job, lines: &[String]) -> Option<(String, ToastKind)> {
        match kind {
            Job::HfSearch => {
                self.searching = false;
                let s = crate::parse::hf::parse_hf_search(lines);
                if let Some(f) = crate::hf::route_search(&s, lines) {
                    self.family = Some(f.to_string());
                }
                self.search = Some(s);
                None
            }
            Job::MagicProbe => {
                self.backdoor = Some(crate::parse::hf::cgetblk_data(lines).is_some());
                None
            }
            Job::Autopwn => mfc::on_autopwn_done(self, lines),
            _ => None,
        }
    }

    pub fn set_dump(&mut self, d: Dump, path: Option<PathBuf>) {
        mfc::set_dump(self, d, path);
    }

    pub fn load_demo(&mut self) {
        mfc::load_demo(self);
    }
}

fn key(fam: &str, step: &str) -> String {
    format!("{fam}|{step}")
}

/// Salida guardada de un paso.
pub fn out<'a>(app: &'a App, fam: &str, step: &str) -> Option<&'a Vec<String>> {
    app.hf.out.get(&key(fam, step))
}

/// Resultado de un trabajo `Job::HfX`: se guarda la salida y se pasa al panel.
pub fn on_job(app: &mut App, job: HfJob, lines: Vec<String>) {
    if app.hf.busy.as_ref().is_some_and(|(f, s)| *f == job.fam && *s == job.step) {
        app.hf.busy = None;
    }
    let lines: Vec<String> = lines.into_iter().filter(|l| !l.contains("pm3 -->")).collect();
    if let Some(name) = job.step.strip_prefix("write:") {
        write_done(app, &job.fam, name, &lines);
        return;
    }
    if let Some(name) = job.step.strip_prefix("verify:") {
        app.hf.verified.insert(name.to_string(), lines.clone());
        let failed = write_failed(&lines);
        app.toast(if failed { tr!("hf-verify-failed", cmd = name) } else { tr!("hf-verify-done", cmd = name) }, if failed { ToastKind::Error } else { ToastKind::Ok });
        app.hf.out.insert(key(&job.fam, "verify"), lines);
        return;
    }
    match job.fam.as_str() {
        "hf mfu" => mfu::on_result(app, &job.step, &lines),
        "hf 14a" if job.step.starts_with("apdu") => apdu::on_result(app, &job.step, &lines),
        _ if job.step == "batch" => batch::on_result(app, &job.fam, &lines),
        "hf mf" | "magic" => mfc::on_result(app, &job.fam, &job.step, &lines),
        "emv" => emv::on_result(app, &job.step, &lines),
        _ => generic_result(app, &job.fam, &job.step, &lines),
    }
    app.hf.out.insert(key(&job.fam, &job.step), lines);
}

/// Salida en streaming (progreso de órdenes largas).
pub fn on_chunk(app: &mut App, job: &HfJob, text: &str) {
    if job.fam == "hf mf" {
        mfc::on_chunk(app, &job.step, text);
    }
}

fn write_failed(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let l = l.to_lowercase();
        l.contains("failed") || l.contains("error") || l.contains("can't") || l.contains("fail ") || l.contains("aborted")
    })
}

/// Fin de una escritura: aviso y relectura de verificación si hay lectura.
fn write_done(app: &mut App, fam: &str, name: &str, lines: &[String]) {
    app.hf.out.insert(key(fam, "write"), lines.to_vec());
    app.hf.key_saved.remove(name);
    if write_failed(lines) {
        app.toast(tr!("write-failed", what = name), ToastKind::Error);
        return;
    }
    app.toast(tr!("write-ok", what = name), ToastKind::Ok);
    let line = app.hf.pending_write.remove(name).unwrap_or_default();
    if let Some(rb) = crate::hf::actions::readback(&app.catalog, name, &line) {
        view::start(app, &rb, fam, &format!("verify:{name}"));
    }
}

/// Panel genérico: ficha con los pares clave/valor y memoria si hay tabla.
fn generic_result(app: &mut App, fam: &str, step: &str, lines: &[String]) {
    if step == "sniff" {
        return;
    }
    let rows = crate::hf::parse_block_table(lines);
    if rows.len() >= 2 {
        let size = rows[0].1.len();
        app.hf.mems.insert(fam.to_string(), Mem::from_rows(size, &rows));
    }
    let mut c = Card { title: Some(family_label(fam)), found: !crate::hf::no_tag(lines), ..Default::default() };
    if let Some(u) = crate::hf::uid_from(lines) {
        c.fields.push(crate::hf::Field::hex("hf-f-uid", u));
    }
    for (k, v) in crate::hf::kv_lines(lines).into_iter().take(40) {
        if k.eq_ignore_ascii_case("uid") {
            continue;
        }
        c.fields.push(crate::hf::Field::raw(k, v));
    }
    let (sig, signer) = crate::hf::mfu::parse_signature(lines);
    match sig {
        Some(true) => c.badge("hf-sig-ok", crate::hf::Tone::Good),
        Some(false) => c.badge("hf-sig-bad", crate::hf::Tone::Bad),
        None => {}
    }
    if let Some(s) = signer {
        c.fields.push(crate::hf::Field::key("hf-f-signer", s));
    }
    if !c.found {
        c.notes.push("hf-no-tag-note");
    }
    fam::enrich(app, fam, step, lines, &mut c);
    app.hf.cards.insert(fam.to_string(), c);
}

pub fn family_label(prefix: &str) -> String {
    if prefix == "magic" {
        return tr!("hf-fam-magic");
    }
    crate::hf::def(prefix).map(|d| d.label.to_string()).unwrap_or_else(|| prefix.trim_start_matches("hf ").to_uppercase())
}

fn term_tip(term: &str) -> String {
    tr!(match term {
        "UID" => "tip-uid",
        "ATQA" => "tip-atqa",
        "SAK" => "tip-sak",
        _ => "tip-prng",
    })
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    view::poll_dialogs(app);
    let t = app.t.clone();
    let defs = crate::hf::available(&app.catalog);
    let fams = families(&app.catalog);
    let main = app.hf.family.is_none() && app.hf.search.is_none();
    w::header_with(ui, &t, &tr!("nav-hf"), |ui| {
        if app.tut_click(crate::tutorial::Target::HfIdentify, w::action(ui, &t, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("hf-autodetect")), app.connected() && !app.busy(), main).on_hover_text("hf search")) {
            app.hf.searching = true;
            app.run("hf search", Job::HfSearch);
        }
        ui.label(RichText::new(tr!("hf-place")).color(t.muted));
    });
    crate::ui::learn::intro(app, ui, "hf");
    if app.hf.searching {
        w::spinner_label(ui, &t, &tr!("hf-searching"));
    } else if let Some(s) = app.hf.search.clone() {
        search_card(app, ui, &s);
    }
    ui.add_space(12.0);
    egui::Panel::left("hf-fams").resizable(false).exact_size(212.0).frame(egui::Frame::new()).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.hf.filter).hint_text(tr!("hf-filter")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("hff").show(ui, |ui| {
            let q = app.hf.filter.to_lowercase();
            let mut last_pinned = true;
            for d in defs.iter().filter(|d| q.is_empty() || matches(d, &q)) {
                if last_pinned && !d.pinned {
                    ui.add_space(4.0);
                    ui.separator();
                    last_pinned = false;
                }
                fam_row(app, ui, d, fams.iter().find(|f| f.prefix == d.prefix));
            }
            for (id, key) in [("transit", "tr-family"), ("ndef", "ndef-family")] {
                let sel = app.hf.family.as_deref() == Some(id);
                let name = tr!(key);
                if (q.is_empty() || name.to_lowercase().contains(&q)) && {
                    let r = ui.selectable_label(sel, RichText::new(name).color(if sel { t.accent } else { t.text }));
                    if id == "hf mf" {
                        app.tut_mark(crate::tutorial::Target::MifareFamily, r.rect);
                    }
                    r.clicked()
                } {
                    app.hf.family = Some(id.into());
                }
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 18, ..Default::default() })).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("hfpanel").auto_shrink(false).show(ui, |ui| match app.hf.family.clone() {
            None => w::empty(ui, &t, ic::CONTACTLESS_PAYMENT, &tr!("hf-pick"), &tr!("hf-pick-hint")),
            Some(f) if f == "transit" => crate::ui::transit::show(app, ui),
            Some(f) if f == "ndef" => crate::ui::ndef::writer(app, ui),
            Some(p) => {
                let def = crate::hf::def(&p).copied();
                let fam = fams.iter().find(|f| f.prefix == p).cloned().unwrap_or(Family { prefix: p.clone(), read: vec![], write: vec![], sim: None, sniff: None });
                match def.map(|d| d.panel) {
                    Some(Panel::Mfc) => mfc::panel(app, ui),
                    Some(Panel::Magic) => mfc::magic_panel(app, ui),
                    Some(Panel::Mfu) => mfu::panel(app, ui),
                    Some(Panel::Iso14a) => apdu::panel(app, ui, &fam),
                    Some(Panel::Emv) => emv::panel(app, ui),
                    _ => family_panel(app, ui, def.as_ref(), &fam),
                }
            }
        });
    });
}

fn matches(d: &FamilyDef, q: &str) -> bool {
    d.prefix.contains(q) || d.label.to_lowercase().contains(q) || d.search.contains(q) || (d.prefix == "magic" && tr!("hf-fam-magic").to_lowercase().contains(q))
}

fn fam_row(app: &mut App, ui: &mut egui::Ui, d: &FamilyDef, f: Option<&Family>) {
    let t = app.t.clone();
    let sel = app.hf.family.as_deref() == Some(d.prefix);
    let name = family_label(d.prefix);
    let resp = ui
        .horizontal(|ui| {
            let r = ui.selectable_label(sel, RichText::new(name).color(t.text));
            // Las capacidades van en el tooltip: cuatro iconos por fila eran ruido.
            match f {
                Some(f) => {
                    let caps: Vec<String> = [(!f.read.is_empty(), "cap-read"), (!f.write.is_empty(), "cap-write"), (f.sim.is_some(), "cap-sim"), (f.sniff.is_some(), "cap-sniff")]
                        .into_iter()
                        .filter(|c| c.0)
                        .map(|c| tr!(c.1))
                        .collect();
                    r.on_hover_text(caps.join(", "))
                }
                None => r,
            }
        })
        .inner;
    if resp.clicked() {
        app.hf.family = Some(d.prefix.to_string());
    }
}

fn search_card(app: &mut App, ui: &mut egui::Ui, s: &HfSearch) {
    let t = app.t.clone();
    if s.uid.is_none() && s.valid.is_empty() {
        w::banner(ui, &t, t.muted, ic::CONTACTLESS_PAYMENT, &s.summary_es(), &tr!("hf-none-hint"), |_| {});
        return;
    }
    // Con la familia abierta, su panel ya muestra la ficha completa: aquí
    // basta una línea con el tipo y el UID.
    if let Some(f) = app.hf.family.clone() {
        ui.horizontal(|ui| {
            let title = s.types.first().cloned().or_else(|| s.valid.first().cloned()).unwrap_or_else(|| tr!("card"));
            ui.label(RichText::new(title).strong().color(t.text));
            ui.label(RichText::new(s.uid.as_deref().unwrap_or("")).monospace().color(t.text));
            for m in &s.magic {
                ui.label(RichText::new(m.label()).small().color(t.hex_key_b));
            }
            ui.label(RichText::new(format!("{}  {}", ic::ARROW_RIGHT, family_label(&f))).color(t.muted));
            if s.atqa.is_some() && ui.small_button(tr!("simulate-read")).clicked() {
                app.sim.prefill_from_hf(s);
                app.set_section(Section::Simulate);
            }
        });
        return;
    }
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let title = s.types.first().cloned().or_else(|| s.valid.first().cloned()).unwrap_or_else(|| tr!("card"));
            ui.label(RichText::new(title).size(17.0).strong().color(t.text));
            for m in &s.magic {
                w::badge(ui, &t, &format!("{} {}", ic::SPARKLE, m.label()), t.hex_key_b);
            }
        });
        ui.add_space(6.0);
        egui::Grid::new("hfs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            w::kv_tip(ui, &t, "UID", &term_tip("UID"), s.uid.as_deref().unwrap_or("—"), true);
            if s.atqa.is_some() {
                w::kv_tip(ui, &t, "ATQA", &term_tip("ATQA"), s.atqa.as_deref().unwrap_or("—"), true);
                w::kv_tip(ui, &t, "SAK", &term_tip("SAK"), s.sak.as_deref().unwrap_or("—"), true);
            }
            if let Some(p) = &s.prng {
                w::kv_tip(ui, &t, "PRNG", &term_tip("PRNG"), p, false);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if s.atqa.is_some() && ui.button(tr!("simulate-read")).clicked() {
                app.sim.prefill_from_hf(s);
                app.set_section(Section::Simulate);
            }
            if let Some(f) = app.hf.family.clone() {
                ui.label(RichText::new(format!("{}  {}", ic::ARROW_RIGHT, tr!("hf-routed", fam = family_label(&f)))).color(t.secondary));
            }
        });
    });
}

/// Panel genérico del marco: distintivos, límites, lecturas con ficha
/// analizada, memoria, formularios de escritura con confirmación, simulación,
/// sniff → traza, registro de UID y todas las órdenes.
pub fn family_panel(app: &mut App, ui: &mut egui::Ui, _def: Option<&FamilyDef>, f: &Family) {
    if family_panel_head(app, ui, f) {
        family_panel_tail(app, ui, f);
    }
}

/// Cabecera común: título, distintivos, límites, lecturas rápidas, ficha y
/// memoria analizadas. Devuelve `false` si la familia no se puede usar.
pub fn family_panel_head(app: &mut App, ui: &mut egui::Ui, f: &Family) -> bool {
    let t = app.t.clone();
    let prefix = f.prefix.clone();
    let def = crate::hf::def(&prefix);
    view::title(ui, &t, &family_label(&prefix), &prefix);
    caps_row(ui, &t, f);
    if let Some(k) = def.and_then(|d| d.limits) {
        ui.add_space(6.0);
        view::limits(ui, &t, k);
    }
    // Solo información: la UI lo dice (R-20).
    if f.write.is_empty() && f.sim.is_none() {
        w::banner(ui, &t, t.secondary, ic::INFO, &tr!("hf-info-only"), &tr!("hf-info-only-body"), |_| {});
        ui.add_space(8.0);
    }
    if def.is_some_and(|d| d.panel == Panel::Smart) {
        w::banner(ui, &t, t.danger, ic::SIM_CARD, &tr!("hf-smart-title"), &tr!("hf-smart-body"), |_| {});
        ui.add_space(8.0);
        all_commands(app, ui, &prefix);
        return false;
    }
    if !f.read.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("identify-read"));
            ui.horizontal_wrapped(|ui| {
                for r in &f.read {
                    let simple = app.catalog.get(r).is_some_and(|c| c.options.iter().all(|o| o.is_help() || !o.required));
                    if simple {
                        let label = r.trim_start_matches(&format!("{prefix} ")).to_string();
                        view::run_btn(app, ui, &label, r, &prefix, &label);
                    }
                }
                view::spinner_if(app, ui, &prefix);
            });
        });
        ui.add_space(8.0);
    }
    if let Some(c) = app.hf.cards.get(&prefix).cloned() {
        view::card_view(ui, &t, &c, &prefix);
        ui.add_space(8.0);
    }
    if let Some(m) = app.hf.mems.get(&prefix).cloned() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-memory"));
            view::mem_view(ui, &t, &m, &prefix, 0);
        });
        ui.add_space(8.0);
    }
    fam::extra(app, ui, &prefix);
    let last: Vec<String> = app.hf.out.iter().filter(|(k, _)| k.starts_with(&format!("{prefix}|"))).flat_map(|(_, v)| v.clone()).collect();
    // Lecturas NDEF (`ndefread`, `nfc … read`): registros decodificados encima de la salida.
    let ndef: Vec<String> = app.hf.out.iter().filter(|(k, _)| k.starts_with(&format!("{prefix}|")) && (k.contains("ndef") || prefix == "nfc")).flat_map(|(_, v)| v.clone()).collect();
    if !ndef.is_empty() {
        view::ndef_block(ui, &t, &ndef);
    }
    view::raw(ui, &t, &last, &prefix);
    ui.add_space(8.0);
    true
}

/// Pie común: sniff → traza, verificación, todas las acciones agrupadas,
/// registro de UID y enlace a Órdenes.
pub fn family_panel_tail(app: &mut App, ui: &mut egui::Ui, f: &Family) {
    let prefix = f.prefix.clone();
    let def = crate::hf::def(&prefix);
    context::panel(app, ui, &prefix, None);
    verify_card(app, ui, &prefix);
    if def.is_none_or(|d| d.batch) {
        batch::card(app, ui, &prefix, f);
    }
    all_commands(app, ui, &prefix);
}

/// Resultado de la última relectura de verificación de esta familia.
pub fn verify_card(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    let t = app.t.clone();
    let Some(lines) = app.hf.out.get(&key(prefix, "verify")).cloned() else { return };
    w::banner(ui, &t, t.secondary, ic::SEAL_CHECK, &tr!("hf-verify-title"), &tr!("hf-verify-body"), |ui| {
        w::mono_block(ui, &t, &lines.join("\n"));
    });
    ui.add_space(8.0);
}

fn caps_row(ui: &mut egui::Ui, t: &crate::theme::Tokens, f: &Family) {
    ui.horizontal(|ui| {
        w::badge(ui, t, &tr!("cap-read"), t.secondary);
        if !f.write.is_empty() {
            w::badge(ui, t, &tr!("cap-write"), t.secondary);
        }
        if f.sim.is_some() {
            w::badge(ui, t, &tr!("cap-sim"), t.secondary);
        }
        if f.sniff.is_some() {
            w::badge(ui, t, &tr!("cap-sniff"), t.secondary);
        }
    });
}

pub fn all_commands(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    let t = app.t.clone();
    let p = if prefix == "magic" { "hf mf" } else { prefix };
    let all: Vec<String> = app.catalog.commands.keys().filter(|n| n.starts_with(&format!("{p} "))).cloned().collect();
    egui::CollapsingHeader::new(tr!("all-commands", n = all.len())).id_salt(("hfall", prefix)).show(ui, |ui| {
        for o in all {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&o).monospace());
                if crate::commands::is_destructive_name(&o) {
                    w::badge(ui, &t, &tr!("destructive"), t.danger);
                }
                if crate::hf::emv::hidden_from_panel(&o) {
                    w::badge(ui, &t, &tr!("hf-emv-hidden-badge"), t.warning);
                }
                if ui.small_button(tr!("open-in-explorer")).clicked() {
                    app.cmds.select(&o, &app.catalog);
                    app.set_section(Section::Commands);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hf_family_with_info_has_a_panel() {
        let cat = Catalog::bundled();
        let fams = families(&cat);
        for name in cat.commands.keys().filter(|n| n.ends_with(" info") || n.ends_with(" reader")) {
            if let Some(prefix) = crate::hf::subtree(name) {
                assert!(fams.iter().any(|f| f.prefix == prefix), "{name}");
                assert!(crate::hf::def(&prefix).is_some(), "{name}");
            }
        }
        let mf = fams.iter().find(|f| f.prefix == "hf mf").unwrap();
        assert_eq!(mf.sim.as_deref(), Some("hf mf sim"));
        assert!(families(&cat).iter().any(|f| f.prefix == "emv"));
    }

    #[test]
    fn autopwn_progress_from_mock_output() {
        let mut s = HfState::default();
        let (out, _) = crate::mock::respond("hf mf autopwn");
        s.on_autopwn_chunk(&out);
        assert!(s.autopwn.keys.len() >= 4);
        assert!(s.autopwn.saved.iter().any(|f| f.ends_with(".bin")));
    }

    /// Igual que `i18n::no_hardcoded_ui_strings`, pero para `src/ui/hf/*.rs`
    /// (esa prueba no entra en subcarpetas).
    #[test]
    fn no_hardcoded_ui_strings_in_hf() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui").join("hf");
        let prefixes = ["hw ", "lf ", "hf ", "data ", "mem ", "script ", "trace ", "wiegand ", "nfc ", "smart ", "prefs ", "rem ", "emv ", "analyse "];
        let mut offenders = Vec::new();
        for e in std::fs::read_dir(&dir).expect("src/ui/hf").flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            for (n, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("#[cfg(test)]") {
                    break;
                }
                if t.starts_with("//") || t.contains("i18n-ok") || t.starts_with("#[") {
                    continue;
                }
                let mut rest = t;
                while let Some(a) = rest.find('"') {
                    let after = &rest[a + 1..];
                    let Some(b) = after.find('"') else { break };
                    let lit = &after[..b];
                    let before = &rest[..a];
                    let in_tr = before.ends_with("tr!(") || before.ends_with("translate(");
                    let words = lit.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3).count();
                    if !in_tr && words >= 2 && !prefixes.iter().any(|p| lit.starts_with(p)) && !lit.contains('{') {
                        offenders.push(format!("{}:{}: \"{lit}\"", e.file_name().to_string_lossy(), n + 1));
                    }
                    rest = &after[b + 1..];
                }
            }
        }
        assert!(offenders.is_empty(), "cadenas sin traducir:\n{}", offenders.join("\n"));
    }
}
