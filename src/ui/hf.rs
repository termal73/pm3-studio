//! Alta frecuencia: auto-detección, familias generadas desde commands.json y
//! el panel completo de MIFARE Classic (autopwn, editor de sectores, escritura).

use super::widgets as w;
use super::{App, Job, Section, ToastKind};
use crate::commands::Catalog;
use crate::export::{self, Format};
use crate::icons as ic;
use crate::mifare::{self, Dump};
use crate::parse::hf::{AutopwnEvent, HfSearch, Magic};
use crate::theme::blend;
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Default)]
pub struct Autopwn {
    pub running: bool,
    pub started: Option<Instant>,
    pub keys: BTreeMap<(usize, char), String>,
    pub phase: String,
    pub saved: Vec<String>,
    pub seconds: Option<f32>,
    pub failure: Option<String>,
    partial: String,
}

#[derive(Default)]
pub struct HfState {
    pub search: Option<HfSearch>,
    pub searching: bool,
    pub family: Option<String>,
    pub filter: String,
    pub results: HashMap<String, Vec<String>>,
    pub reading: Option<String>,
    pub autopwn: Autopwn,
    pub dump: Option<Dump>,
    pub original: Option<Dump>,
    pub dump_path: Option<PathBuf>,
    pub sel_sector: usize,
    pub edit: Option<(usize, String)>,
    pub backdoor: Option<bool>,
}

pub const PINNED: [&str; 6] = ["hf mf", "hf mfu", "hf iclass", "hf mfdes", "hf 15", "hf 14a"];

#[derive(Clone, Debug)]
pub struct Family {
    pub prefix: String,
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub sim: Option<String>,
    pub sniff: Option<String>,
}

/// Familias HF: subárboles `hf X` con alguna orden de identificación.
pub fn families(cat: &Catalog) -> Vec<Family> {
    let mut map: BTreeMap<String, Family> = BTreeMap::new();
    for name in cat.commands.keys().filter(|n| n.starts_with("hf ")) {
        let parts: Vec<&str> = name.split(' ').collect();
        if parts.len() < 3 {
            continue;
        }
        let prefix = format!("hf {}", parts[1]);
        let last = *parts.last().unwrap_or(&"");
        let e = map.entry(prefix.clone()).or_insert_with(|| Family { prefix, read: vec![], write: vec![], sim: None, sniff: None });
        if parts.len() == 3 {
            match last {
                "info" | "reader" | "search" | "dump" | "list" | "rdbl" | "detect" | "scan" | "ndefread" => e.read.push(name.clone()),
                "sim" => e.sim = Some(name.clone()),
                "sniff" => e.sniff = Some(name.clone()),
                _ if crate::commands::is_destructive_name(name) => e.write.push(name.clone()),
                _ => {}
            }
        }
    }
    let mut v: Vec<Family> = map.into_values().filter(|f| f.read.iter().any(|r| r.ends_with(" info") || r.ends_with(" reader") || r.ends_with(" search"))).collect();
    // Orden: info/reader primero dentro de cada familia.
    for f in &mut v {
        f.read.sort_by_key(|r| (!(r.ends_with(" info") || r.ends_with(" reader")), r.clone()));
    }
    v.sort_by_key(|f| (!PINNED.contains(&f.prefix.as_str()), f.prefix.clone()));
    v
}

impl HfState {
    pub fn on_autopwn_chunk(&mut self, text: &str) {
        self.autopwn.partial.push_str(text);
        while let Some(i) = self.autopwn.partial.find('\n') {
            let line: String = self.autopwn.partial.drain(..=i).collect();
            let plain = crate::ansi::to_plain_lines(&line).join(" ");
            match crate::parse::hf::parse_autopwn_line(&plain) {
                Some(AutopwnEvent::KeyFound { sector, key_type, key }) => {
                    self.autopwn.keys.insert((sector, key_type), key);
                }
                Some(AutopwnEvent::Phase(p)) => self.autopwn.phase = p,
                Some(AutopwnEvent::Saved(f)) => self.autopwn.saved.push(f),
                Some(AutopwnEvent::Finished { seconds }) => self.autopwn.seconds = seconds,
                Some(AutopwnEvent::Failure(f)) => self.autopwn.failure = Some(f),
                None => {
                    if let Some((s, a, b)) = crate::parse::hf::parse_key_row(&plain) {
                        if let Some(a) = a {
                            self.autopwn.keys.insert((s, 'A'), a);
                        }
                        if let Some(b) = b {
                            self.autopwn.keys.insert((s, 'B'), b);
                        }
                    }
                }
            }
        }
    }

    pub fn on_done(&mut self, kind: &Job, lines: &[String]) -> Option<(String, ToastKind)> {
        match kind {
            Job::HfSearch => {
                self.searching = false;
                let s = crate::parse::hf::parse_hf_search(lines);
                if s.is_mifare_classic() {
                    self.family = Some("hf mf".into());
                }
                self.search = Some(s);
                None
            }
            Job::HfRead(f) => {
                self.reading = None;
                self.results.insert(f.clone(), lines.iter().map(|l| crate::ansi::strip_level(l).to_string()).filter(|l| !l.trim().is_empty()).collect());
                None
            }
            Job::MagicProbe => {
                self.backdoor = Some(crate::parse::hf::cgetblk_data(lines).is_some());
                None
            }
            Job::Autopwn => {
                self.autopwn.running = false;
                for l in lines {
                    self.on_autopwn_chunk(&format!("{l}\n"));
                }
                let bin = self.autopwn.saved.iter().find(|f| f.ends_with(".bin")).cloned();
                if let Some(b) = bin {
                    let p = PathBuf::from(&b);
                    let p = if p.is_absolute() { p } else { crate::platform::dumps_dir().join(p.file_name().unwrap_or_default()) };
                    if let Ok(d) = Dump::load(&p) {
                        self.set_dump(d, Some(p));
                        return Some((tr!("autopwn-done"), ToastKind::Ok));
                    }
                }
                Some((self.autopwn.failure.clone().unwrap_or_else(|| tr!("autopwn-nodump")), ToastKind::Error))
            }
            _ => None,
        }
    }

    pub fn set_dump(&mut self, d: Dump, path: Option<PathBuf>) {
        self.original = Some(d.clone());
        self.dump = Some(d);
        self.dump_path = path;
        self.sel_sector = 0;
        self.edit = None;
        self.family = Some("hf mf".into());
    }

    pub fn load_demo(&mut self) {
        let (out, _) = crate::mock::respond("hf search");
        self.search = Some(crate::parse::hf::parse_hf_search(&crate::ansi::to_plain_lines(&out)));
        let mut d = crate::mock::mock_dump();
        for u in &mut d.unknown[60..64] {
            *u = [true; 16];
        }
        self.set_dump(d, Some(crate::platform::dumps_dir().join("hf-mf-3AF73501-dump.bin")));
        if let Some(d) = self.dump.as_mut() {
            let _ = d.set_block_hex(5, "48 6F 6C 61 00 00 00 00 00 00 00 00 00 00 00 00");
        }
        self.sel_sector = 1;
        for s in 0..15 {
            self.autopwn.keys.insert((s, 'A'), "A0A1A2A3A4A5".into());
        }
        self.autopwn.seconds = Some(41.0);
    }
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
    let t = app.t.clone();
    let fams = families(&app.catalog);
    w::header(ui, &t, &tr!("nav-hf"), &tr!("hf-sub"));
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("identify-read")), app.connected() && !app.busy()).clicked() {
            app.hf.searching = true;
            app.run("hf search", Job::HfSearch);
        }
        ui.label(RichText::new(tr!("hf-place")).color(t.muted));
    });
    ui.add_space(10.0);
    if app.hf.searching {
        w::spinner_label(ui, &t, &tr!("hf-searching"));
    } else if let Some(s) = app.hf.search.clone() {
        search_card(app, ui, &s);
    }
    ui.add_space(12.0);
    egui::Panel::left("hf-fams").resizable(false).exact_size(190.0).frame(egui::Frame::new()).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.hf.filter).hint_text(tr!("filter")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("hff").show(ui, |ui| {
            let f = app.hf.filter.to_lowercase();
            for fam in fams.iter().filter(|x| f.is_empty() || x.prefix.contains(&f)) {
                let sel = app.hf.family.as_deref() == Some(fam.prefix.as_str());
                let pinned = PINNED.contains(&fam.prefix.as_str());
                let name = family_label(&fam.prefix);
                if ui.selectable_label(sel, RichText::new(format!("{}{name}", if pinned { "★ " } else { "" })).color(if sel { t.accent } else { t.text })).clicked() {
                    app.hf.family = Some(fam.prefix.clone());
                }
            }
            // [C]
            for (id, key) in [("transit", "tr-family"), ("ndef", "ndef-family")] {
                let sel = app.hf.family.as_deref() == Some(id);
                let name = tr!(key);
                if (f.is_empty() || name.to_lowercase().contains(&f)) && ui.selectable_label(sel, RichText::new(name).color(if sel { t.accent } else { t.text })).clicked() {
                    app.hf.family = Some(id.into());
                }
            }
            // [/C]
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 18, ..Default::default() })).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("hfpanel").auto_shrink(false).show(ui, |ui| match app.hf.family.clone() {
            None => w::empty(ui, &t, ic::CONTACTLESS_PAYMENT, &tr!("hf-pick"), &tr!("hf-pick-hint")),
            Some(f) if f == "hf mf" => mifare_panel(app, ui),
            // [C]
            Some(f) if f == "transit" => crate::ui::transit::show(app, ui),
            Some(f) if f == "ndef" => crate::ui::ndef::writer(app, ui),
            // [/C]
            Some(f) => {
                if let Some(fam) = fams.iter().find(|x| x.prefix == f).cloned() {
                    family_panel(app, ui, &fam);
                }
            }
        });
    });
}

pub fn family_label(prefix: &str) -> String {
    match prefix {
        "hf mf" => "MIFARE Classic".into(), // i18n-ok: nombre de producto
        "hf mfu" => "NTAG / Ultralight".into(), // i18n-ok: nombre de producto
        "hf mfdes" => "DESFire".into(),
        "hf mfp" => "MIFARE Plus".into(), // i18n-ok: nombre de producto
        "hf iclass" => "iCLASS / Picopass".into(), // i18n-ok: nombre de producto
        "hf 15" => "ISO 15693".into(),
        "hf 14a" => "ISO 14443-A".into(),
        "hf 14b" => "ISO 14443-B".into(),
        "hf felica" => "FeliCa".into(),
        "hf legic" => "LEGIC".into(),
        p => p.trim_start_matches("hf ").to_uppercase(),
    }
}

fn search_card(app: &mut App, ui: &mut egui::Ui, s: &HfSearch) {
    let t = app.t.clone();
    if s.uid.is_none() {
        w::banner(ui, &t, t.muted, ic::CONTACTLESS_PAYMENT, &s.summary_es(), &tr!("hf-none-hint"), |_| {});
        return;
    }
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(s.types.first().cloned().unwrap_or_else(|| tr!("card"))).size(17.0).strong().color(t.text));
            for m in &s.magic {
                w::badge(ui, &t, &format!("{} {}", ic::SPARKLE, m.label()), t.hex_key_b);
            }
        });
        ui.add_space(6.0);
        egui::Grid::new("hfs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            w::kv_tip(ui, &t, "UID", &term_tip("UID"), s.uid.as_deref().unwrap_or("—"), true);
            w::kv_tip(ui, &t, "ATQA", &term_tip("ATQA"), s.atqa.as_deref().unwrap_or("—"), true);
            w::kv_tip(ui, &t, "SAK", &term_tip("SAK"), s.sak.as_deref().unwrap_or("—"), true);
            if let Some(p) = &s.prng {
                w::kv_tip(ui, &t, "PRNG", &term_tip("PRNG"), p, false);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr!("simulate-read")).clicked() {
                app.sim.prefill_from_hf(s);
                app.set_section(Section::Simulate);
            }
        });
    });
}

fn family_panel(app: &mut App, ui: &mut egui::Ui, f: &Family) {
    let t = app.t.clone();
    ui.label(RichText::new(family_label(&f.prefix)).size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(&f.prefix).monospace().color(t.muted));
    ui.horizontal(|ui| {
        w::badge(ui, &t, &tr!("cap-read"), t.secondary);
        if !f.write.is_empty() {
            w::badge(ui, &t, &tr!("cap-write"), t.secondary);
        }
        if f.sim.is_some() {
            w::badge(ui, &t, &tr!("cap-sim"), t.secondary);
        }
        if f.sniff.is_some() {
            w::badge(ui, &t, &tr!("cap-sniff"), t.secondary);
        }
    });
    if let Some(limit) = limits_key(&f.prefix) {
        ui.add_space(8.0);
        w::banner(ui, &t, t.warning, ic::LOCK, &tr!("limits-title"), &tr!(limit), |_| {});
    }
    ui.add_space(10.0);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("identify-read"));
        ui.horizontal_wrapped(|ui| {
            for r in &f.read {
                let simple = app.catalog.get(r).is_some_and(|c| c.options.iter().all(|o| o.is_help() || !o.required));
                if simple && ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(RichText::new(r.trim_start_matches(&format!("{} ", f.prefix))).monospace())).on_hover_text(r).clicked() {
                    app.hf.reading = Some(f.prefix.clone());
                    app.run(r, Job::HfRead(f.prefix.clone()));
                }
            }
            if app.hf.reading.as_deref() == Some(f.prefix.as_str()) {
                ui.add(egui::Spinner::new().color(t.accent));
            }
        });
        if let Some(lines) = app.hf.results.get(&f.prefix) {
            ui.add_space(8.0);
            let kv = w::output_kv(lines);
            if !kv.is_empty() {
                egui::Grid::new(("hfkv", &f.prefix)).num_columns(2).spacing([16.0, 5.0]).show(ui, |ui| {
                    for (k, v) in kv.iter().take(40) {
                        w::kv(ui, &t, k, v, true);
                    }
                });
            }
            egui::CollapsingHeader::new(tr!("raw-output")).id_salt(("hfraw", &f.prefix)).default_open(kv.is_empty()).show(ui, |ui| w::mono_block(ui, &t, &lines.join("\n")));
        }
    });
    ui.add_space(10.0);
    if let Some(sim) = f.sim.clone() {
        super::lf::form_card(app, ui, &sim, &tr!("sim-title"), &tr!("sim-hint"), super::lf::Action::Sim);
        ui.add_space(10.0);
    }
    let all: Vec<String> = app.catalog.commands.keys().filter(|n| n.starts_with(&format!("{} ", f.prefix))).cloned().collect();
    egui::CollapsingHeader::new(tr!("all-commands", n = all.len())).id_salt(("hfall", &f.prefix)).show(ui, |ui| {
        for o in all {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&o).monospace());
                if crate::commands::is_destructive_name(&o) {
                    w::badge(ui, &t, &tr!("destructive"), t.danger);
                }
                if ui.small_button(tr!("open-in-explorer")).clicked() {
                    app.cmds.select(&o, &app.catalog);
                    app.set_section(Section::Commands);
                }
            });
        }
    });
}

/// Límites honestos de la Proxmark3 Easy por familia.
pub fn limits_key(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "hf mfdes" => "limit-desfire",
        "hf mfp" => "limit-mfp",
        "hf iclass" => "limit-iclass",
        "hf seos" => "limit-seos",
        "emv" | "hf emv" => "limit-emv",
        "hf felica" => "limit-felica",
        "hf legic" => "limit-legic",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// MIFARE Classic
// ---------------------------------------------------------------------------

fn mifare_panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new("MIFARE Classic").size(20.0) /* i18n-ok */.family(t.heading_family()).color(t.text));
    ui.add_space(8.0);
    autopwn_card(app, ui);
    ui.add_space(12.0);
    // Barra de fichero
    ui.horizontal(|ui| {
        if ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump"))).clicked()
            && let Some(p) = rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()).add_filter("Dump", &["bin", "eml", "json", "nfc", "mct", "mfd"]).pick_file()
        {
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| export::import_bytes(&b, &p.to_string_lossy())) {
                Ok(export::Imported::Mfc(d, _)) => app.hf.set_dump(d, Some(p)),
                Ok(_) => app.toast(tr!("import-not-mfc"), ToastKind::Error),
                Err(e) => app.toast(e, ToastKind::Error),
            }
        }
        if app.hf.dump.is_some() {
            if ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked() {
                save_dialog(app);
            }
            let modified = app.hf.dump != app.hf.original;
            if modified {
                w::badge(ui, &t, &tr!("modified"), t.hex_modified);
            }
            if let Some(p) = &app.hf.dump_path {
                ui.label(RichText::new(p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()).monospace().color(t.muted));
            }
        }
    });
    ui.add_space(8.0);
    if app.hf.dump.is_none() {
        w::empty(ui, &t, ic::KEY, &tr!("mf-empty"), &tr!("mf-empty-hint"));
        return;
    }
    editor(app, ui);
    ui.add_space(12.0);
    write_card(app, ui);
}

fn autopwn_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, "Autopwn");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.hf.autopwn.running {
                    if ui.button(format!("{}  {}", ic::STOP, tr!("stop"))).clicked()
                        && let Some(s) = &app.session
                    {
                        s.cancel();
                    }
                } else {
                    let size = app.hf.search.as_ref().map(|s| s.mfc_size()).unwrap_or_default();
                    if w::primary(ui, &t, &tr!("autopwn-run"), app.connected() && !app.busy()).clicked() {
                        app.hf.autopwn = Autopwn { running: true, started: Some(Instant::now()), ..Default::default() };
                        app.run(&format!("hf mf autopwn {}", size.flag()), Job::Autopwn);
                    }
                }
            });
        });
        ui.label(RichText::new(tr!("autopwn-hint")).color(t.muted));
        let a = &app.hf.autopwn;
        if a.running || !a.keys.is_empty() {
            ui.add_space(8.0);
            let sectors = app.hf.search.as_ref().map(|s| s.mfc_size().sectors()).or(app.hf.dump.as_ref().map(|d| d.sectors())).unwrap_or(16);
            let found = a.keys.len();
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(found as f32 / (sectors * 2) as f32).desired_width(260.0).fill(t.accent).text(tr!("keys-found", n = found, total = sectors * 2)));
                if a.running {
                    if let Some(s) = a.started {
                        ui.label(RichText::new(format!("{} s", s.elapsed().as_secs())).monospace().color(t.muted));
                    }
                    if !a.phase.is_empty() {
                        ui.label(RichText::new(&a.phase).color(t.secondary));
                    }
                } else if let Some(s) = a.seconds {
                    ui.label(RichText::new(tr!("done-in", s = s as u32)).color(t.success));
                }
            });
            // Rejilla de sectores: un cuadro por clave.
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                for s in 0..sectors {
                    for k in ['A', 'B'] {
                        let have = a.keys.contains_key(&(s, k));
                        let col = if have { if k == 'A' { t.hex_key_a } else { t.hex_key_b } } else { blend(t.surface, t.text, 0.08) };
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, col);
                        resp.on_hover_text(format!("{} {s} · {k}: {}", tr!("sector"), a.keys.get(&(s, k)).cloned().unwrap_or_else(|| "?".into())));
                    }
                }
            });
        }
    });
}

fn save_dialog(app: &mut App) {
    let Some(d) = app.hf.dump.clone() else { return };
    let base = format!("hf-mf-{}-dump", d.uid());
    let mut dlg = rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()).set_file_name(format!("{base}.bin"));
    for f in Format::ALL {
        dlg = dlg.add_filter(tr!(f.key()), &[f.ext()]);
    }
    if let Some(p) = dlg.save_file() {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_lowercase();
        let fmt = Format::ALL.into_iter().find(|f| f.ext() == ext).unwrap_or(Format::Bin);
        match std::fs::write(&p, export::export(&d, fmt)) {
            Ok(_) => {
                app.hf.original = Some(d);
                app.hf.dump_path = Some(p.clone());
                if let Some(e) = crate::library::inspect(&p) {
                    app.dumps.lib.add(e);
                    app.dumps.lib.save();
                }
                app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok);
            }
            Err(e) => app.toast(e.to_string(), ToastKind::Error),
        }
    }
}

fn editor(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    let orig = app.hf.original.clone();
    ui.columns(2, |cols| {
        // Columna izquierda: selector de sector + bloques en hex.
        let ui = &mut cols[0];
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for s in 0..d.sectors() {
                    let sel = s == app.hf.sel_sector;
                    let ok = d.access(s).is_ok();
                    let txt = RichText::new(format!("{s:02}")).monospace().color(if sel { t.on_accent } else if ok { t.text } else { t.danger });
                    let b = egui::Button::new(txt).fill(if sel { t.accent } else { t.raised }).min_size(egui::vec2(30.0, 24.0));
                    if ui.add(b).clicked() {
                        app.hf.sel_sector = s;
                        app.hf.edit = None;
                    }
                }
            });
            ui.add_space(10.0);
            let s = app.hf.sel_sector.min(d.sectors() - 1);
            let first = mifare::first_block(s);
            for b in first..first + mifare::blocks_in_sector(s) {
                let trailer = mifare::is_trailer(b);
                let row = ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{b:03}")).monospace().color(t.muted));
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for i in 0..16 {
                        let unk = d.unknown[b][i];
                        let txt = if unk { "??".to_string() } else { format!("{:02X}", d.blocks[b][i]) };
                        let changed = orig.as_ref().is_some_and(|o| o.blocks[b][i] != d.blocks[b][i] || o.unknown[b][i] != unk);
                        let col = if unk {
                            t.hex_unknown
                        } else if changed {
                            t.hex_modified
                        } else if b == 0 && i < 4 {
                            t.hex_uid
                        } else if trailer && i < 6 {
                            t.hex_key_a
                        } else if trailer && i < 10 {
                            t.hex_access
                        } else if trailer {
                            t.hex_key_b
                        } else {
                            t.text
                        };
                        let mut r = RichText::new(txt).monospace().color(col);
                        if changed {
                            r = r.underline();
                        }
                        ui.label(r);
                        if i == 7 {
                            ui.add_space(4.0);
                        }
                    }
                    if ui.small_button(ic::PENCIL_SIMPLE).on_hover_text(tr!("edit-block")).clicked() {
                        app.hf.edit = Some((b, mifare::hex(&d.blocks[b])));
                    }
                    if ui.small_button(ic::COPY).on_hover_text(tr!("copy-hex")).clicked() {
                        ui.ctx().copy_text(mifare::hex(&d.blocks[b]));
                    }
                });
                if trailer {
                    ui.painter().rect_filled(row.response.rect.expand(2.0), 3.0, t.hex_trailer);
                }
            }
            if ui.button(format!("{}  {}", ic::COPY, tr!("copy-sector"))).clicked() {
                let txt: Vec<String> = (first..first + mifare::blocks_in_sector(s)).map(|b| mifare::hex(&d.blocks[b])).collect();
                ui.ctx().copy_text(txt.join("\n"));
            }
            if let Some((b, mut txt)) = app.hf.edit.clone() {
                ui.add_space(8.0);
                ui.label(RichText::new(tr!("editing-block", n = b)).color(t.accent));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut txt).font(egui::TextStyle::Monospace).desired_width(330.0));
                    if ui.button(tr!("apply")).clicked() {
                        if let Some(dm) = app.hf.dump.as_mut() {
                            match dm.set_block_hex(b, &txt) {
                                Ok(_) => app.hf.edit = None,
                                Err(e) => app.toasts.push(super::Toast { text: e, kind: ToastKind::Error, until: Instant::now() + std::time::Duration::from_secs(4) }),
                            }
                        }
                    } else if ui.button(tr!("cancel")).clicked() {
                        app.hf.edit = None;
                    } else if app.hf.edit.is_some() {
                        app.hf.edit = Some((b, txt));
                    }
                });
            }
            ui.add_space(6.0);
            legend(ui, &t);
        });
        // Columna derecha: claves y condiciones de acceso.
        let ui = &mut cols[1];
        access_card(ui, &t, &d, app.hf.sel_sector.min(d.sectors() - 1));
    });
}

fn legend(ui: &mut egui::Ui, t: &crate::theme::Tokens) {
    ui.horizontal_wrapped(|ui| {
        for (c, k) in [(t.hex_uid, "lg-uid"), (t.hex_key_a, "lg-keya"), (t.hex_access, "lg-access"), (t.hex_key_b, "lg-keyb"), (t.hex_modified, "lg-modified"), (t.hex_unknown, "lg-unknown")] {
            ui.label(RichText::new("■").color(c));
            ui.label(RichText::new(tr!(k)).small().color(t.muted));
        }
    });
}

fn never(p: &str) -> String {
    if p == "nunca" { tr!("never") } else { p.to_string() }
}

fn access_card(ui: &mut egui::Ui, t: &crate::theme::Tokens, d: &Dump, s: usize) {
    crate::theme::card(ui, t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, t, &format!("{} {s}", tr!("sector")));
        let tr_b = mifare::trailer_of(s);
        egui::Grid::new("keys").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            let k = |r: std::ops::Range<usize>| if r.clone().all(|i| !d.unknown[tr_b][i]) { mifare::hex(&d.blocks[tr_b][r]) } else { "????????????".into() };
            ui.label(RichText::new(tr!("key-a")).color(t.hex_key_a));
            ui.label(RichText::new(k(0..6)).monospace().size(15.0));
            ui.end_row();
            ui.label(RichText::new(tr!("key-b")).color(t.hex_key_b));
            ui.label(RichText::new(k(10..16)).monospace().size(15.0));
            ui.end_row();
            ui.label(RichText::new(format!("{} {}", tr!("access-bits"), ic::INFO)).color(t.hex_access)).on_hover_text(tr!("tip-access"));
            ui.label(RichText::new(mifare::hex(&d.blocks[tr_b][6..10])).monospace());
            ui.end_row();
        });
        ui.add_space(10.0);
        match d.access(s) {
            Err(_) => {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("access-invalid"))).color(t.danger));
                ui.label(RichText::new(tr!("access-invalid-hint")).color(t.muted));
            }
            Ok(a) => {
                let blocks = mifare::blocks_in_sector(s);
                egui::Grid::new("acc").num_columns(6).striped(true).spacing([12.0, 5.0]).show(ui, |ui| {
                    for h in [tr!("block"), "C1C2C3".into(), tr!("perm-read"), tr!("perm-write"), tr!("perm-inc"), tr!("perm-dec")] {
                        ui.label(RichText::new(h).small().color(t.muted));
                    }
                    ui.end_row();
                    for (g, grp) in a.groups.iter().enumerate().take(3) {
                        let label = if blocks == 4 { format!("{}", mifare::first_block(s) + g) } else { format!("{}–{}", mifare::first_block(s) + g * 5, mifare::first_block(s) + g * 5 + 4) };
                        ui.label(RichText::new(label).monospace());
                        ui.label(RichText::new(format!("{}{}{}", grp.0 as u8, grp.1 as u8, grp.2 as u8)).monospace().color(t.hex_access));
                        for p in mifare::data_permissions(*grp) {
                            ui.label(never(p));
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                for grp in a.groups.iter().take(3) {
                    ui.label(RichText::new(format!("· {}", mifare::data_summary(*grp))).small().color(t.muted));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(tr!("trailer")).strong()).on_hover_text(tr!("tip-trailer"));
                egui::Grid::new("acct").num_columns(5).spacing([12.0, 5.0]).show(ui, |ui| {
                    for h in ["tw-a", "tr-bits", "tw-bits", "tr-b", "tw-b"] {
                        ui.label(RichText::new(tr!(h)).small().color(t.muted));
                    }
                    ui.end_row();
                    for p in mifare::trailer_permissions(a.groups[3]) {
                        ui.label(never(p));
                    }
                    ui.end_row();
                });
                ui.label(RichText::new(mifare::trailer_summary(a.groups[3])).small().color(t.muted));
            }
        }
        // Bloques de valor del sector.
        let first = mifare::first_block(s);
        for (b, blk) in d.blocks.iter().enumerate().skip(first).take(mifare::blocks_in_sector(s)) {
            if !mifare::is_trailer(b)
                && let Some((v, addr)) = export::value_block(blk)
            {
                ui.label(RichText::new(tr!("role-value", value = v, addr = addr as u32)).color(t.secondary));
            }
        }
    });
}

fn write_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("write-card"));
        ui.label(RichText::new(tr!("write-card-hint")).color(t.muted));
        ui.add_space(6.0);
        let magic: Vec<Magic> = app.hf.search.as_ref().map(|s| s.magic.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            if ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(tr!("probe-magic"))).on_hover_text("hf mf cgetblk --blk 0").clicked() {
                app.run("hf mf cgetblk --blk 0", Job::MagicProbe);
            }
            match app.hf.backdoor {
                Some(true) => w::badge(ui, &t, &tr!("backdoor-yes"), t.success),
                Some(false) => w::badge(ui, &t, &tr!("backdoor-no"), t.muted),
                None => {}
            }
            for m in &magic {
                w::badge(ui, &t, m.label(), t.hex_key_b);
            }
        });
        ui.add_space(8.0);
        // El fichero que se escribe es el volcado actual guardado en la carpeta de volcados.
        let ok = app.connected() && !app.busy();
        let size = d.size.flag();
        let gen1 = app.hf.backdoor == Some(true) || magic.iter().any(|m| m.has_backdoor());
        ui.horizontal(|ui| {
            if w::danger(ui, &t, &tr!("restore-normal"), ok).clicked()
                && let Some((dump, keys)) = write_temp(app, &d)
            {
                let cmd = format!("hf mf restore {size} -f \"{}\" -k \"{}\"", dump.display(), keys.display());
                app.ask_confirm(tr!("restore-normal"), tr!("restore-normal-body"), vec![(cmd, Job::Write("hf mf restore".into()))], None);
            }
            if w::danger(ui, &t, &tr!("restore-gen1"), ok && gen1).on_hover_text(tr!("restore-gen1-tip")).clicked()
                && let Some((dump, _)) = write_temp(app, &d)
            {
                let cmd = format!("hf mf cload {size} -f \"{}\"", dump.display());
                app.ask_confirm(tr!("restore-gen1"), tr!("restore-gen1-body"), vec![(cmd, Job::Write("hf mf cload".into()))], None);
            }
            let gen2 = magic.contains(&Magic::Gen2Cuid);
            if w::danger(ui, &t, &tr!("restore-gen2"), ok && gen2).on_hover_text(tr!("restore-gen2-tip")).clicked()
                && let Some((dump, keys)) = write_temp(app, &d)
            {
                let cmd = format!("hf mf restore {size} -f \"{}\" -k \"{}\" --force", dump.display(), keys.display());
                app.ask_confirm(tr!("restore-gen2"), tr!("restore-gen2-body"), vec![(cmd, Job::Write("hf mf restore".into()))], Some("UID".into()));
            }
        });
        if gen1 && let Some((b, _)) = app.hf.edit.clone() {
            ui.add_space(6.0);
            if w::danger(ui, &t, &tr!("csetblk", n = b), ok).clicked() {
                let cmd = format!("hf mf csetblk --blk {b} -d {}", mifare::hex(&d.blocks[b]));
                app.ask_confirm(tr!("csetblk", n = b), tr!("csetblk-body"), vec![(cmd, Job::Write("hf mf csetblk".into()))], None);
            }
        }
    });
}

/// Guarda el volcado y sus claves junto a él para que el cliente los lea.
fn write_temp(app: &mut App, d: &Dump) -> Option<(PathBuf, PathBuf)> {
    let dir = crate::platform::dumps_dir();
    let dump = dir.join(format!("pm3gui-write-{}.bin", d.uid()));
    let keys = dir.join(format!("pm3gui-write-{}-key.bin", d.uid()));
    if d.unknown.iter().any(|u| u.iter().any(|x| *x)) {
        app.toast(tr!("write-unknown"), ToastKind::Error);
        return None;
    }
    std::fs::write(&dump, d.to_bin()).ok()?;
    std::fs::write(&keys, d.keys_bin()).ok()?;
    Some((dump, keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hf_family_with_info_has_a_panel() {
        let cat = Catalog::bundled();
        let fams = families(&cat);
        for name in cat.commands.keys().filter(|n| n.starts_with("hf ") && n.split(' ').count() == 3 && (n.ends_with(" info") || n.ends_with(" reader"))) {
            let prefix = name.rsplit_once(' ').unwrap().0;
            assert!(fams.iter().any(|f| f.prefix == prefix), "{name}");
        }
        assert_eq!(fams[0].prefix, "hf 14a");
        let mf = fams.iter().find(|f| f.prefix == "hf mf").unwrap();
        assert_eq!(mf.sim.as_deref(), Some("hf mf sim"));
    }

    #[test]
    fn autopwn_progress_from_mock_output() {
        let mut s = HfState::default();
        let (out, _) = crate::mock::respond("hf mf autopwn");
        s.on_autopwn_chunk(&out);
        assert!(s.autopwn.keys.len() >= 4);
        assert!(s.autopwn.saved.iter().any(|f| f.ends_with(".bin")));
    }
}
