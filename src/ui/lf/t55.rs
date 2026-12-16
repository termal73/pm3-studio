//! Panel T5577 / T55x7 / Q5: detección y diagnóstico, bloques con su papel y
//! su contenido reconocido, editor del bloque 0, contraseña, recuperación,
//! borrado, exportar/importar `.bin`/`.json` con "Restaurar a tarjeta" y el
//! resto de órdenes.

use super::super::widgets as w;
use super::super::{App, Job, ToastKind};
use super::allcmds;
use crate::icons as ic;
use crate::keystore::{Family, KeyEntry};
use crate::lf::LfJob;
use crate::lf::t55xx::{self, Block0, Detect, Dump, Row};
use crate::tr;
use eframe::egui::{self, RichText};
use std::time::Instant;

const OWNER: &str = "lf t55xx";
/// Tope de candidatos de la fuerza bruta desde el panel (16 M).
pub const BRUTE_MAX: u64 = 0x0100_0000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum T55Tab {
    #[default]
    State,
    Blocks,
    Config,
    Password,
    Recover,
    Wipe,
    All,
}

impl T55Tab {
    const ALL: [T55Tab; 7] = [T55Tab::State, T55Tab::Blocks, T55Tab::Config, T55Tab::Password, T55Tab::Recover, T55Tab::Wipe, T55Tab::All];
    fn key(self) -> &'static str {
        match self {
            T55Tab::State => "lf-t55-tab-state",
            T55Tab::Blocks => "lf-t55-tab-blocks",
            T55Tab::Config => "lf-t55-tab-config",
            T55Tab::Password => "lf-t55-tab-pwd",
            T55Tab::Recover => "lf-t55-tab-recover",
            T55Tab::Wipe => "lf-t55-tab-wipe",
            T55Tab::All => "lf-tab-all",
        }
    }
}

#[derive(Default)]
pub struct Brute {
    pub start: String,
    pub end: String,
    pub started: Option<Instant>,
    pub last: Option<u32>,
}

#[derive(Default)]
pub struct T55State {
    pub tab: T55Tab,
    pub detect: Option<Detect>,
    pub detect_failed: bool,
    pub rows: Vec<Row>,
    pub b0: Option<u32>,
    pub b0_text: String,
    /// Contraseña conocida con la que se lanzan las órdenes (no se guarda en disco).
    pub pwd: String,
    pub new_pwd: String,
    pub pwd_ack: bool,
    pub cfg_ack: bool,
    pub found: Option<u32>,
    pub dict: String,
    pub em_id: String,
    /// Modo de enlace: 0-3 (`--rN`) o 4 (`--all` donde exista).
    pub downlink: u8,
    pub brute: Brute,
    pub imported: Option<(std::path::PathBuf, Dump)>,
    pub wipe_q5: bool,
}

impl T55State {
    pub fn on_detect(&mut self, lines: &[String]) {
        self.detect = t55xx::parse_detect(lines);
        self.detect_failed = self.detect.is_none();
        if let Some(b) = self.detect.as_ref().and_then(|d| d.block0) {
            self.b0 = Some(b);
            self.b0_text = format!("{b:08X}");
        }
        if let Some(p) = self.detect.as_ref().and_then(|d| d.password) {
            self.pwd = format!("{p:08X}");
        }
    }

    pub fn on_dump(&mut self, lines: &[String]) {
        let rows = t55xx::parse_rows(lines);
        if !rows.is_empty() {
            if let Some(r) = rows.iter().find(|r| r.page == 0 && r.block == 0) {
                self.b0 = Some(r.data);
                self.b0_text = format!("{:08X}", r.data);
            }
            self.rows = rows;
        }
    }

    pub fn on_cmd(&mut self, name: &str, lines: &[String]) {
        match name.rsplit(' ').next().unwrap_or("") {
            "detect" => self.on_detect(lines),
            "dump" => self.on_dump(lines),
            "read" => {
                for r in t55xx::parse_rows(lines) {
                    match self.rows.iter_mut().find(|x| x.page == r.page && x.block == r.block) {
                        Some(x) => x.data = r.data,
                        None => self.rows.push(r),
                    }
                }
            }
            "chk" | "bruteforce" | "recoverpw" => {
                self.brute.started = None;
                self.found = t55xx::parse_found_password(lines);
                if let Some(p) = self.found {
                    self.pwd = format!("{p:08X}");
                }
            }
            _ => {}
        }
    }

    /// Progreso de `bruteforce`: el cliente imprime "Trying password XXXXXXXX".
    pub fn on_brute_chunk(&mut self, text: &str) {
        for l in text.lines() {
            if let Some(i) = l.find("Trying password ") {
                let h: String = l[i + 16..].chars().take(8).collect();
                if let Ok(v) = u32::from_str_radix(&h, 16) {
                    self.brute.last = Some(v);
                }
            }
        }
    }

    fn dl(&self, all_ok: bool) -> String {
        match self.downlink {
            4 if all_ok => " --all".into(),
            4 => String::new(),
            n => format!(" --r{n}"),
        }
    }

    fn pwd_arg(&self) -> String {
        let p = self.pwd.trim();
        if p.len() == 8 && p.chars().all(|c| c.is_ascii_hexdigit()) { format!(" -p {}", p.to_uppercase()) } else { String::new() }
    }

    pub fn dump(&self) -> Dump {
        Dump::from_rows(&self.rows)
    }
}

/// Candidatos y tiempo restante estimado (s) de una fuerza bruta en marcha.
pub fn brute_eta(start: u32, end: u32, last: Option<u32>, elapsed_s: f64) -> (u64, Option<f64>) {
    let total = (end as u64).saturating_sub(start as u64) + 1;
    let done = last.map(|l| (l as u64).saturating_sub(start as u64) + 1).unwrap_or(0);
    let eta = (done > 0 && elapsed_s > 0.0).then(|| elapsed_s / done as f64 * (total.saturating_sub(done)) as f64);
    (total, eta)
}

fn hex8(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.len() == 8 { u32::from_str_radix(s, 16).ok() } else { None }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new("T5577 / T55x7 / Q5").size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(tr!("lf-t55-sub")).color(t.muted));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lf-t55-pwd-known")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.pwd).font(egui::TextStyle::Monospace).desired_width(90.0).hint_text("00000000"));
        if let Some(k) = super::super::keystore::picker(ui, &t, &app.keys, Family::T55xx) {
            app.lf.t55.pwd = k.key_hex;
        }
        ui.add_space(12.0);
        ui.label(RichText::new(tr!("lf-t55-downlink")).color(t.muted));
        let names = ["r0", "r1", "r2", "r3", "all"];
        egui::ComboBox::from_id_salt("t55dl").selected_text(RichText::new(names[app.lf.t55.downlink as usize]).monospace()).width(60.0).show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut app.lf.t55.downlink, i as u8, RichText::new(*n).monospace());
            }
        });
    });
    ui.add_space(8.0);
    let mut cur = app.lf.t55.tab;
    ui.horizontal(|ui| {
        for tb in T55Tab::ALL {
            if ui.selectable_label(cur == tb, RichText::new(tr!(tb.key())).color(if cur == tb { t.accent } else { t.text })).clicked() {
                cur = tb;
            }
        }
    });
    app.lf.t55.tab = cur;
    ui.separator();
    ui.add_space(8.0);
    match cur {
        T55Tab::State => state_tab(app, ui),
        T55Tab::Blocks => blocks_tab(app, ui),
        T55Tab::Config => config_tab(app, ui),
        T55Tab::Password => password_tab(app, ui),
        T55Tab::Recover => recover_tab(app, ui),
        T55Tab::Wipe => wipe_tab(app, ui),
        T55Tab::All => allcmds::section(app, ui, OWNER, &[]),
    }
    ui.add_space(10.0);
    super::last_output(app, ui, OWNER);
}

fn run_cmd(app: &mut App, line: &str) {
    let name = line.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    app.lf.reading = Some(OWNER.into());
    app.run(line, Job::LfX(LfJob::Cmd { owner: OWNER.into(), name }));
}

fn state_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ready = app.connected() && !app.busy();
    let s = &app.lf.t55;
    let detect = format!("lf t55xx detect{}{}", s.pwd_arg(), s.dl(true));
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &tr!("t55-detect"), ready).clicked() {
            app.lf.reading = Some(OWNER.into());
            app.run(&detect, Job::T55Detect);
        }
        ui.label(RichText::new(&detect).monospace().color(t.muted));
        if app.lf.reading.as_deref() == Some(OWNER) {
            ui.add(egui::Spinner::new().color(t.accent));
        }
    });
    ui.add_space(10.0);
    if let Some(d) = app.lf.t55.detect.clone() {
        let c = d.block0.map(Block0::decode);
        egui::Grid::new("t55det").num_columns(2).spacing([20.0, 5.0]).show(ui, |ui| {
            let rows: Vec<(String, String)> = vec![
                (tr!("chip"), d.chip.clone()),
                (tr!("modulation"), d.modulation.clone()),
                (tr!("bitrate"), d.bitrate.clone()),
                (tr!("lf-t55-inverted"), if d.inverted { tr!("yes") } else { tr!("no") }),
                (tr!("lf-t55-offset"), d.offset.to_string()),
                (tr!("lf-t55-st"), if d.st { tr!("yes") } else { tr!("no") }),
                (tr!("lf-t55-downlink"), d.downlink.clone()),
                (tr!("password-set"), if d.password_set { tr!("yes") } else { tr!("no") }),
            ];
            for (k, v) in rows {
                ui.label(RichText::new(k).color(t.muted));
                ui.label(RichText::new(v).monospace().color(t.text));
                ui.end_row();
            }
            if let Some(b) = d.block0 {
                ui.label(RichText::new(tr!("block0")).color(t.muted));
                ui.label(RichText::new(format!("{b:08X}  {}", t55xx::preset_name(b).unwrap_or(""))).monospace().color(t.hex_access));
                ui.end_row();
            }
        });
        if let Some(c) = c
            && c.otp
        {
            ui.label(RichText::new(tr!("lf-t55-danger-otp")).color(t.danger));
        }
    } else if app.lf.t55.detect_failed {
        diagnosis(app, ui);
    } else {
        ui.label(RichText::new(tr!("lf-t55-detect-hint")).color(t.muted));
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let s = &app.lf.t55;
        let info = format!("lf t55xx info{}", s.pwd_arg());
        let trace = format!("lf t55xx trace{}", s.dl(false));
        if ui.add_enabled(ready, egui::Button::new(tr!("lf-t55-info"))).on_hover_text(&info).clicked() {
            run_cmd(app, &info);
        }
        if ui.add_enabled(ready, egui::Button::new(tr!("lf-t55-trace"))).on_hover_text(&trace).clicked() {
            run_cmd(app, &trace);
        }
    });
    if let Some((name, lines)) = app.lf.outputs.get(OWNER).cloned()
        && (name.ends_with(" info") || name.ends_with(" trace"))
    {
        let kv = w::output_kv(&lines);
        if !kv.is_empty() {
            ui.add_space(6.0);
            egui::Grid::new("t55info").num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
                for (k, v) in kv {
                    ui.label(RichText::new(k).color(t.muted));
                    ui.label(RichText::new(v).monospace().color(t.text));
                    ui.end_row();
                }
            });
        }
    }
}

/// Qué probar cuando `detect` no reconoce nada.
fn diagnosis(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ready = app.connected() && !app.busy();
    ui.label(RichText::new(tr!("t55-failed")).color(t.warning));
    ui.add_space(6.0);
    let s = &app.lf.t55;
    let steps: Vec<(String, String, Option<Job>)> = vec![
        (tr!("lf-t55-diag-pwd"), format!("lf t55xx detect{}", s.pwd_arg()), Some(Job::T55Detect)),
        (tr!("lf-t55-diag-all"), format!("lf t55xx detect --all{}", s.pwd_arg()), Some(Job::T55Detect)),
        (tr!("lf-t55-diag-chk"), "lf t55xx chk --all".into(), None),
        (tr!("lf-t55-diag-search"), "lf search".into(), Some(Job::LfSearch)),
    ];
    egui::Grid::new("t55diag").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
        for (i, (txt, line, job)) in steps.into_iter().enumerate() {
            ui.label(RichText::new(format!("{}.", i + 1)).monospace().color(t.muted));
            ui.label(RichText::new(txt).color(t.text)).on_hover_text(RichText::new(&line).monospace());
            let disabled = i == 0 && app.lf.t55.pwd_arg().is_empty();
            if ui.add_enabled(ready && !disabled, egui::Button::new(tr!("lf-run"))).clicked() {
                match job {
                    Some(Job::LfSearch) => {
                        app.lf.searching = true;
                        app.run(&line, Job::LfSearch);
                    }
                    Some(j) => {
                        app.lf.reading = Some(OWNER.into());
                        app.run(&line, j);
                    }
                    None => {
                        app.lf.t55.tab = T55Tab::Recover;
                    }
                }
            }
            ui.end_row();
        }
    });
}

fn blocks_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ready = app.connected() && !app.busy();
    let dump_line = format!("lf t55xx dump{}{}", app.lf.t55.pwd_arg(), app.lf.t55.dl(false));
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &tr!("t55-dump"), ready).clicked() {
            app.lf.reading = Some(OWNER.into());
            app.run(&dump_line, Job::T55Dump);
        }
        ui.label(RichText::new(&dump_line).monospace().color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("lf-t55-import"))).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "t55-import", crate::filedlg::Pick::Open, rfd::FileDialog::new().add_filter("T55xx", &["bin", "json"]).set_directory(crate::platform::dumps_dir()));
            }
            let has = !app.lf.t55.rows.is_empty();
            if ui.add_enabled(has, egui::Button::new(format!("{}  .json", ic::EXPORT))).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "t55-json", crate::filedlg::Pick::Save, rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("lf-t55xx-dump.json").set_directory(crate::platform::dumps_dir()));
            }
            if ui.add_enabled(has, egui::Button::new(format!("{}  .bin", ic::EXPORT))).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), "t55-bin", crate::filedlg::Pick::Save, rfd::FileDialog::new().add_filter("BIN", &["bin"]).set_file_name("lf-t55xx-dump.bin").set_directory(crate::platform::dumps_dir()));
            }
        });
    });
    file_results(app);
    ui.add_space(10.0);
    if app.lf.t55.rows.is_empty() {
        ui.label(RichText::new(tr!("lf-t55-blocks-hint")).color(t.muted));
    } else {
        let dump = app.lf.t55.dump();
        let b0 = dump.config();
        ui.label(RichText::new(dump.summary()).monospace().color(t.text));
        ui.add_space(6.0);
        egui::Grid::new("t55rows").num_columns(4).striped(true).spacing([20.0, 4.0]).show(ui, |ui| {
            for h in [tr!("page"), tr!("block"), "Hex".to_string(), tr!("role")] {
                ui.label(RichText::new(h).small().color(t.muted));
            }
            ui.end_row();
            for r in &app.lf.t55.rows {
                ui.label(RichText::new(r.page.to_string()).monospace().color(t.muted));
                ui.label(RichText::new(r.block.to_string()).monospace().color(t.muted));
                let col = if r.page == 0 && r.block == 0 { t.hex_access } else { t.text };
                ui.label(RichText::new(format!("{:08X}", r.data)).monospace().color(col)).on_hover_text(RichText::new(format!("{:032b}", r.data)).monospace());
                ui.label(RichText::new(tr!(t55xx::role(r.page, r.block, Some(&b0)))).color(t.muted));
                ui.end_row();
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new(tr!("lf-t55-contains")).strong().color(t.text));
        let page0: Vec<u32> = dump.blocks[..8].to_vec();
        let found = t55xx::recognise(&page0);
        if found.is_empty() {
            ui.label(RichText::new(tr!("lf-t55-contains-none")).color(t.muted));
        }
        let mut open = None;
        for (p, v) in found {
            ui.horizontal(|ui| {
                let summary = p.encode(&v).map(|e| e.printed.first().map(|x| x.1.clone()).unwrap_or(e.raw)).unwrap_or_default();
                ui.label(RichText::new(p.name()).color(t.text));
                ui.label(RichText::new(summary).monospace().color(t.secondary));
                if ui.small_button(tr!("open-panel")).clicked() {
                    open = Some((p.prefix().to_string(), v.clone()));
                }
            });
        }
        if let Some((prefix, v)) = open {
            app.lf.enc.insert(prefix.clone(), v);
            app.lf.tab.insert(prefix.clone(), super::Tab::Clone);
            app.lf.proto = Some(prefix);
        }
    }
    if let Some((path, d)) = app.lf.t55.imported.clone() {
        ui.add_space(14.0);
        restore_view(app, ui, &path, &d);
    }
}

/// Resultados de los diálogos de exportar/importar (cancelar = nada).
fn file_results(app: &mut App) {
    for (key, json) in [("t55-json", true), ("t55-bin", false)] {
        if let Some(p) = crate::filedlg::take_keyed(key).and_then(|v| v.into_iter().next()) {
            let d = app.lf.t55.dump();
            let r = if json { std::fs::write(&p, d.to_json()) } else { std::fs::write(&p, d.to_bin()) };
            match r {
                Ok(()) => app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok),
                Err(e) => app.toast(e.to_string(), ToastKind::Error),
            }
        }
    }
    if let Some(p) = crate::filedlg::take_keyed("t55-import").and_then(|v| v.into_iter().next()) {
        let r = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Dump::from_json(&s))
        } else {
            std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Dump::from_bin(&b))
        };
        match r {
            Ok(d) => app.lf.t55.imported = Some((p, d)),
            Err(e) => app.toast(e, ToastKind::Error),
        }
    }
}

fn restore_view(app: &mut App, ui: &mut egui::Ui, path: &std::path::Path, d: &Dump) {
    let t = app.t.clone();
    ui.label(RichText::new(tr!("lf-t55-imported", file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())).strong().color(t.text));
    ui.label(RichText::new(d.summary()).monospace().color(t.muted));
    ui.label(RichText::new(d.blocks.iter().map(|b| format!("{b:08X}")).collect::<Vec<_>>().join(" ")).monospace().small().color(t.secondary));
    let c = d.config();
    for k in c.danger() {
        ui.label(RichText::new(tr!(k)).color(t.danger));
    }
    if c.pwd {
        ui.label(RichText::new(tr!("lf-t55-restore-pwd", pwd = format!("{:08X}", d.blocks[7]))).monospace().color(t.danger));
        ui.checkbox(&mut app.lf.t55.pwd_ack, tr!("lf-secret-ack"));
    }
    let line = format!("lf t55xx restore -f {}{}", quote(path), app.lf.t55.pwd_arg());
    ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
    let ok = app.connected() && !app.busy() && (!c.pwd || app.lf.t55.pwd_ack);
    if w::danger(ui, &t, &tr!("lf-t55-restore"), ok).clicked() {
        let cmds = vec![(line, Job::LfX(LfJob::Cmd { owner: OWNER.into(), name: "lf t55xx restore".into() })), (format!("lf t55xx dump{}", app.lf.t55.pwd_arg()), Job::T55Dump)];
        if c.otp {
            app.ask_confirm(tr!("lf-confirm-irrev-title"), tr!("lf-confirm-irrev-body"), cmds, Some("IRREVERSIBLE".into()));
        } else {
            app.ask_confirm(tr!("lf-confirm-write-title"), tr!("lf-t55-restore-body"), cmds, None);
        }
    }
}

fn quote(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().to_string();
    if s.contains(' ') { format!("\"{s}\"") } else { s }
}

fn config_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("block0")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.b0_text).font(egui::TextStyle::Monospace).desired_width(90.0));
        egui::ComboBox::from_id_salt("t55preset").selected_text(tr!("lf-t55-presets")).width(240.0).show_ui(ui, |ui| {
            for (v, n) in t55xx::PRESETS {
                if ui.selectable_label(false, RichText::new(format!("{v:08X}  {n}")).monospace()).clicked() {
                    app.lf.t55.b0_text = format!("{v:08X}");
                }
            }
        });
    });
    let Some(b) = hex8(&app.lf.t55.b0_text) else {
        ui.label(RichText::new(tr!("lf-err-bytes", n = "4")).color(t.danger));
        return;
    };
    let mut c = Block0::decode(b);
    ui.add_space(10.0);
    bitmap(ui, &t, b);
    ui.add_space(10.0);
    egui::Grid::new("t55cfg").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
        ui.label(RichText::new(tr!("lf-t55-f-safer")).color(t.muted));
        egui::ComboBox::from_id_salt("t55safer").selected_text(RichText::new(c.safer.to_string()).monospace()).show_ui(ui, |ui| {
            for v in [0u8, 6, 9] {
                ui.selectable_value(&mut c.safer, v, RichText::new(v.to_string()).monospace());
            }
        });
        ui.end_row();
        ui.label(RichText::new(tr!("lf-t55-f-extended")).color(t.muted));
        ui.checkbox(&mut c.extended, "");
        ui.end_row();
        ui.label(RichText::new(tr!("bitrate")).color(t.muted));
        if c.extended {
            let mut n = c.bitrate as u32;
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut n).range(0..=63));
                ui.label(RichText::new(format!("RF/{}", 2 * n + 2)).monospace().color(t.text));
            });
            c.bitrate = n as u8;
        } else {
            c.bitrate &= 7;
            egui::ComboBox::from_id_salt("t55rate").selected_text(RichText::new(format!("RF/{}", c.rf())).monospace()).show_ui(ui, |ui| {
                for (i, r) in t55xx::BASIC_RATES.iter().enumerate() {
                    ui.selectable_value(&mut c.bitrate, i as u8, RichText::new(format!("RF/{r}")).monospace());
                }
            });
        }
        ui.end_row();
        ui.label(RichText::new(tr!("modulation")).color(t.muted));
        egui::ComboBox::from_id_salt("t55mod").selected_text(RichText::new(c.modulation_name()).monospace()).show_ui(ui, |ui| {
            for m in [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 16, 24] {
                let name = Block0 { modulation: m, extended: true, ..c }.modulation_name();
                ui.selectable_value(&mut c.modulation, m, RichText::new(name).monospace());
            }
        });
        ui.end_row();
        ui.label(RichText::new(tr!("lf-t55-f-pskcf")).color(t.muted));
        egui::ComboBox::from_id_salt("t55psk").selected_text(RichText::new(format!("RF/{}", 2u32 << c.pskcf)).monospace()).show_ui(ui, |ui| {
            for i in 0..3u8 {
                ui.selectable_value(&mut c.pskcf, i, RichText::new(format!("RF/{}", 2u32 << i)).monospace());
            }
        });
        ui.end_row();
        ui.label(RichText::new(tr!("lf-t55-f-maxblock")).color(t.muted));
        ui.add(egui::DragValue::new(&mut c.maxblock).range(0..=7));
        ui.end_row();
        for (k, v) in [("lf-t55-f-aor", &mut c.aor), ("lf-t55-f-pwd", &mut c.pwd), ("lf-t55-f-st", &mut c.st), ("lf-t55-f-fw", &mut c.fast_write), ("lf-t55-f-inv", &mut c.inverse), ("lf-t55-f-por", &mut c.por_delay)] {
            ui.label(RichText::new(tr!(k)).color(t.muted));
            ui.checkbox(v, "");
            ui.end_row();
        }
        ui.label(RichText::new(tr!("lf-t55-f-otp")).color(t.danger));
        ui.checkbox(&mut c.otp, "");
        ui.end_row();
    });
    let nb = c.encode();
    if nb != b {
        app.lf.t55.b0_text = format!("{nb:08X}");
    }
    ui.add_space(10.0);
    for k in c.danger() {
        ui.label(RichText::new(tr!(k)).color(t.danger));
    }
    let line = format!("lf t55xx write -b 0 -d {nb:08X}{}{}", app.lf.t55.pwd_arg(), app.lf.t55.dl(false));
    let risk = allcmds::line_risk("lf t55xx write", &line);
    ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
    let mut allowed = true;
    if risk == allcmds::Risk::Secret {
        let blk7 = app.lf.t55.rows.iter().find(|r| r.page == 0 && r.block == 7).map(|r| format!("{:08X}", r.data));
        ui.label(RichText::new(match blk7 {
            Some(p) => tr!("lf-t55-cfg-pwd-known", pwd = p),
            None => tr!("lf-t55-cfg-pwd-unknown"),
        }).color(t.danger));
        ui.checkbox(&mut app.lf.t55.cfg_ack, tr!("lf-secret-ack"));
        allowed = app.lf.t55.cfg_ack;
    }
    ui.add_space(4.0);
    if w::danger(ui, &t, &tr!("lf-t55-apply"), allowed && app.connected() && !app.busy()).clicked() {
        allcmds::launch(app, "lf t55xx write", line, OWNER);
    }
}

/// Los 32 bits del bloque 0 agrupados por campo.
fn bitmap(ui: &mut egui::Ui, t: &crate::theme::Tokens, b: u32) {
    let c = Block0::decode(b);
    let groups: Vec<(usize, &str)> = if c.extended {
        vec![(4, "safer"), (4, "resv"), (6, "rate"), (1, "X"), (5, "mod"), (2, "psk"), (1, "aor"), (1, "otp"), (3, "max"), (1, "pwd"), (1, "st"), (1, "fw"), (1, "inv"), (1, "por")]
    } else {
        vec![(4, "safer"), (7, "resv"), (3, "rate"), (1, "X"), (5, "mod"), (2, "psk"), (1, "aor"), (1, "otp"), (3, "max"), (1, "pwd"), (1, "st"), (1, "fw"), (1, "inv"), (1, "por")]
    };
    let bits = format!("{b:032b}");
    let mut segs = Vec::new();
    let mut i = 0;
    for (n, name) in groups {
        segs.push((&bits[i..i + n], name));
        i += n;
    }
    egui::Grid::new("t55bits").spacing([12.0, 2.0]).show(ui, |ui| {
        for (seg, name) in &segs {
            let col = if *name == "otp" && *seg == "1" { t.danger } else if seg.contains('1') { t.text } else { t.muted };
            ui.label(RichText::new(*seg).monospace().color(col));
        }
        ui.end_row();
        for (_, name) in &segs {
            ui.label(RichText::new(*name).small().monospace().color(t.muted));
        }
        ui.end_row();
    });
}

fn password_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ready = app.connected() && !app.busy();
    ui.label(RichText::new(tr!("lf-t55-pwd-intro")).color(t.muted));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lf-t55-pwd-new")).color(t.text));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.new_pwd).font(egui::TextStyle::Monospace).desired_width(90.0).hint_text("8 hex"));
    });
    let newp = hex8(&app.lf.t55.new_pwd);
    if let Some(n) = newp {
        let line = format!("lf t55xx protect -n {n:08X}{}{}", app.lf.t55.pwd_arg(), app.lf.t55.dl(false));
        ui.add_space(6.0);
        ui.label(RichText::new(tr!("lf-secret-warn")).color(t.danger));
        ui.label(RichText::new(format!("{n:08X}")).monospace().size(18.0).color(t.danger));
        ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
        ui.checkbox(&mut app.lf.t55.pwd_ack, tr!("lf-t55-pwd-ack"));
        ui.horizontal(|ui| {
            if w::danger(ui, &t, &tr!("lf-t55-pwd-set"), ready && app.lf.t55.pwd_ack).clicked() {
                let cmds = vec![
                    (line.clone(), Job::LfX(LfJob::Cmd { owner: OWNER.into(), name: "lf t55xx protect".into() })),
                    (format!("lf t55xx detect -p {n:08X}"), Job::T55Detect),
                ];
                app.ask_confirm(tr!("lf-confirm-secret-title"), tr!("lf-confirm-secret-body", secret = format!("{n:08X}")), cmds, None);
            }
            if ui.button(format!("{}  {}", ic::KEY, tr!("lf-save-key"))).clicked() {
                save_key(app, n, "PWD32");
            }
        });
    }
    ui.add_space(14.0);
    ui.label(RichText::new(tr!("lf-t55-pwd-remove-title")).strong().color(t.text));
    let cur = app.lf.t55.b0;
    match (cur, app.lf.t55.pwd_arg().is_empty()) {
        (Some(b0), false) if Block0::decode(b0).pwd => {
            let nb = b0 & !0x10;
            let line = format!("lf t55xx write -b 0 -d {nb:08X}{}{}", app.lf.t55.pwd_arg(), app.lf.t55.dl(false));
            ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
            if w::danger(ui, &t, &tr!("lf-t55-pwd-remove"), ready).clicked() {
                let cmds = vec![(line, Job::LfX(LfJob::Cmd { owner: OWNER.into(), name: "lf t55xx write".into() })), ("lf t55xx detect".into(), Job::T55Detect)];
                app.ask_confirm(tr!("lf-confirm-write-title"), tr!("lf-t55-pwd-remove-body"), cmds, None);
            }
        }
        _ => {
            ui.label(RichText::new(tr!("lf-t55-pwd-remove-need")).color(t.muted));
        }
    }
}

fn save_key(app: &mut App, v: u32, kind: &str) {
    let e = KeyEntry::new(&format!("{v:08X}"), kind, &tr!("lf-t55-key-label"));
    match app.keys.add(Family::T55xx, e) {
        Ok(()) => app.toast(tr!("kst-saved"), ToastKind::Ok),
        Err(e) => app.toast(e, ToastKind::Error),
    }
}

fn recover_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ready = app.connected() && !app.busy();
    ui.label(RichText::new(tr!("lf-t55-recover-intro")).color(t.muted));
    ui.checkbox(&mut app.lf.brute_ack, tr!("lf-t55-recover-ack"));
    if !app.lf.brute_ack {
        return;
    }
    if let Some(p) = app.lf.t55.found {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("lf-t55-found")).color(t.success));
            ui.label(RichText::new(format!("{p:08X}")).monospace().size(18.0).color(t.success));
            if ui.button(format!("{}  {}", ic::KEY, tr!("lf-save-key"))).clicked() {
                save_key(app, p, "PWD32");
            }
        });
    }
    ui.add_space(10.0);
    ui.label(RichText::new(tr!("lf-t55-chk")).strong().color(t.text));
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lf-t55-dict")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.dict).desired_width(280.0).hint_text(tr!("lf-t55-dict-default")));
        if ui.button(ic::FOLDER_OPEN).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), "t55-dict", crate::filedlg::Pick::Open, rfd::FileDialog::new().add_filter("dic", &["dic", "txt"]));
        }
        if !app.keys.list(Family::T55xx).is_empty() && ui.button(tr!("lf-t55-dict-store")).clicked()
            && let Some(p) = app.keys.dic_file(Family::T55xx) {
                app.lf.t55.dict = p.to_string_lossy().to_string();
            }
    });
    if let Some(p) = crate::filedlg::take_keyed("t55-dict").and_then(|v| v.into_iter().next()) {
        app.lf.t55.dict = p.to_string_lossy().to_string();
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lf-t55-em-id")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.em_id).font(egui::TextStyle::Monospace).desired_width(110.0).hint_text("10 hex"));
    });
    let mut chk = format!("lf t55xx chk{}", app.lf.t55.dl(true));
    if !app.lf.t55.dict.trim().is_empty() {
        chk.push_str(&format!(" -f {}", quote(std::path::Path::new(app.lf.t55.dict.trim()))));
    }
    let em = app.lf.t55.em_id.trim().to_uppercase();
    if em.len() == 10 && em.chars().all(|c| c.is_ascii_hexdigit()) {
        chk.push_str(&format!(" --em {em}"));
    }
    ui.label(RichText::new(format!("pm3 --> {chk}")).monospace().color(t.secondary));
    if w::primary(ui, &t, &tr!("lf-run-attack"), ready).clicked() {
        run_cmd(app, &chk);
    }

    ui.add_space(14.0);
    ui.label(RichText::new(tr!("lf-t55-brute")).strong().color(t.text));
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("lf-t55-from")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.brute.start).font(egui::TextStyle::Monospace).desired_width(90.0).hint_text("00000000"));
        ui.label(RichText::new(tr!("lf-t55-to")).color(t.muted));
        ui.add(egui::TextEdit::singleline(&mut app.lf.t55.brute.end).font(egui::TextStyle::Monospace).desired_width(90.0).hint_text("0000FFFF"));
    });
    let (s, e) = (hex8(&app.lf.t55.brute.start), hex8(&app.lf.t55.brute.end));
    match (s, e) {
        (Some(s), Some(e)) if s <= e => {
            let total = e as u64 - s as u64 + 1;
            let over = total > BRUTE_MAX;
            ui.label(RichText::new(tr!("lf-t55-candidates", n = total.to_string())).monospace().color(if over { t.danger } else { t.muted }));
            if over {
                ui.label(RichText::new(tr!("lf-t55-brute-max", n = BRUTE_MAX.to_string())).color(t.danger));
            }
            let line = format!("lf t55xx bruteforce -s {s:08X} -e {e:08X}{}", app.lf.t55.dl(true));
            ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
            let running = app.lf.t55.brute.started.is_some() && app.busy();
            if running {
                let el = app.lf.t55.brute.started.map(|x| x.elapsed().as_secs_f64()).unwrap_or(0.0);
                let (_, eta) = brute_eta(s, e, app.lf.t55.brute.last, el);
                let last = app.lf.t55.brute.last.map(|l| format!("{l:08X}")).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(t.accent));
                    ui.label(RichText::new(tr!("lf-t55-brute-progress", last = last, eta = eta.map(|x| format!("{:.0}", x)).unwrap_or_else(|| "?".into()))).monospace().color(t.text));
                    if w::danger(ui, &t, &tr!("stop"), true).clicked()
                        && let Some(sess) = &app.session
                    {
                        sess.cancel();
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            } else if w::primary(ui, &t, &tr!("lf-run-attack"), ready && !over).clicked() {
                app.lf.t55.brute.started = Some(Instant::now());
                app.lf.t55.brute.last = None;
                run_cmd(app, &line);
            }
        }
        _ => {
            ui.label(RichText::new(tr!("lf-t55-range-hint")).color(t.muted));
        }
    }

    ui.add_space(14.0);
    ui.label(RichText::new(tr!("lf-t55-recoverpw")).strong().color(t.text));
    ui.label(RichText::new(tr!("lf-t55-recoverpw-hint")).color(t.muted));
    let rl = format!("lf t55xx recoverpw{}{}", app.lf.t55.pwd_arg(), app.lf.t55.dl(true));
    ui.label(RichText::new(format!("pm3 --> {rl}")).monospace().color(t.secondary));
    if w::primary(ui, &t, &tr!("lf-run-attack"), ready && !app.lf.t55.pwd_arg().is_empty()).clicked() {
        run_cmd(app, &rl);
    }
}

fn wipe_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new(tr!("t55-wipe-body")).color(t.muted));
    ui.checkbox(&mut app.lf.t55.wipe_q5, tr!("lf-t55-wipe-q5"));
    let line = format!("lf t55xx wipe{}{}{}", app.lf.t55.pwd_arg(), if app.lf.t55.wipe_q5 { " --q5" } else { "" }, app.lf.t55.dl(false));
    ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
    ui.add_space(6.0);
    if w::danger(ui, &t, &tr!("t55-wipe"), app.connected() && !app.busy()).clicked() {
        let cmds = vec![(line, Job::LfX(LfJob::Cmd { owner: OWNER.into(), name: "lf t55xx wipe".into() })), ("lf t55xx detect".into(), Job::T55Detect)];
        app.ask_confirm(tr!("t55-wipe"), tr!("t55-wipe-body"), cmds, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_and_progress() {
        let (n, eta) = brute_eta(0, 999, Some(99), 10.0);
        assert_eq!(n, 1000);
        assert!((eta.unwrap() - 90.0).abs() < 0.01);
        assert_eq!(brute_eta(0, 9, None, 1.0).1, None);
        let mut s = T55State::default();
        s.on_brute_chunk("[=] Trying password 0000002A\n....");
        assert_eq!(s.brute.last, Some(0x2A));
        s.on_cmd("lf t55xx chk", &["[+] found valid password: [ 51243648 ]".to_string()]);
        assert_eq!(s.pwd, "51243648");
        assert_eq!(s.pwd_arg(), " -p 51243648");
    }

    #[test]
    fn lines_use_catalog_flags() {
        let cat = crate::commands::Catalog::bundled();
        let s = T55State { downlink: 4, pwd: "11223344".into(), ..Default::default() };
        for l in [format!("lf t55xx detect{}{}", s.pwd_arg(), s.dl(true)), format!("lf t55xx dump{}{}", s.pwd_arg(), s.dl(false)), "lf t55xx chk --all -f x.dic --em 0F0368568B".into(), "lf t55xx bruteforce -s 00000000 -e 0000FFFF --all".into(), "lf t55xx protect -n 11223344 -p 00000000 --r1".into(), "lf t55xx wipe --q5 -p 11223344".into(), "lf t55xx restore -f a.bin -p 11223344".into(), "lf t55xx recoverpw -p 11223344 --all".into()] {
            let name = l.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
            let c = cat.get(&name).unwrap();
            for a in l.split_whitespace().filter(|a| a.starts_with('-')) {
                assert!(c.options.iter().any(|o| o.long.as_deref() == Some(a) || o.short.as_deref() == Some(a)), "{l}: {a}");
            }
        }
    }
}
