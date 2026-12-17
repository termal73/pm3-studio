//! Panel de MIFARE Classic (Mini/1K/2K/4K, EV1, Fudan) y de tarjetas mágicas:
//! `hf mf info` analizado, plan de ataque con motivo y ETA, autopwn con
//! progreso por sector, editor por sectores plegables, MAD v1/v2, escritura,
//! emulador/simulación y todas las órdenes del subárbol con su formulario.

use super::HfState;
use super::view;
use crate::export::{self, Format};
use crate::hf::mfc as core;
use crate::icons as ic;
use crate::mifare::{self, Dump};
use crate::parse::hf::{AutopwnEvent, Magic, MfcSize};
use crate::theme::blend;
use crate::tr;
use crate::ui::widgets as w;
use crate::ui::{App, Job, ToastKind};
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;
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
    pub(super) partial: String,
}

/// Estado propio del panel de MIFARE Classic.
#[derive(Default)]
pub struct MfcExtra {
    pub info: Option<core::Info>,
    /// Tamaño forzado por el usuario (si no, el detectado por SAK).
    pub size_override: Option<MfcSize>,
    /// Vista completa: sectores plegados.
    pub collapsed: std::collections::HashSet<usize>,
    pub full_view: bool,
    pub magic_out: Vec<String>,
    /// Bloque seleccionado en la rejilla hex.
    pub sel_block: Option<usize>,
    /// Modo e2e: desplaza la vista hasta el editor.
    pub e2e_editor: bool,
}

/// Tamaño activo: forzado › `hf mf info` › `hf search` › volcado › 1K.
pub fn size(app: &App) -> MfcSize {
    app.hf
        .mfc
        .size_override
        .or_else(|| app.hf.mfc.info.as_ref().and_then(|i| i.sak.as_ref()).map(|s| core::size_from_sak(s)))
        .or_else(|| app.hf.search.as_ref().filter(|s| s.sak.is_some()).map(|s| s.mfc_size()))
        .or_else(|| app.hf.dump.as_ref().map(|d| d.size))
        .unwrap_or(MfcSize::K1)
}

pub fn on_autopwn_chunk(s: &mut HfState, text: &str) {
    s.autopwn.partial.push_str(text);
    while let Some(i) = s.autopwn.partial.find('\n') {
        let line: String = s.autopwn.partial.drain(..=i).collect();
        let plain = crate::ansi::to_plain_lines(&line).join(" ");
        match crate::parse::hf::parse_autopwn_line(&plain) {
            Some(AutopwnEvent::KeyFound { sector, key_type, key }) => {
                s.autopwn.keys.insert((sector, key_type), key);
            }
            Some(AutopwnEvent::Phase(p)) => s.autopwn.phase = p,
            Some(AutopwnEvent::Saved(f)) => s.autopwn.saved.push(f),
            Some(AutopwnEvent::Finished { seconds }) => s.autopwn.seconds = seconds,
            Some(AutopwnEvent::Failure(f)) => s.autopwn.failure = Some(f),
            None => {
                if let Some((sec, a, b)) = crate::parse::hf::parse_key_row(&plain) {
                    if let Some(a) = a {
                        s.autopwn.keys.insert((sec, 'A'), a);
                    }
                    if let Some(b) = b {
                        s.autopwn.keys.insert((sec, 'B'), b);
                    }
                }
            }
        }
    }
}

pub fn on_autopwn_done(s: &mut HfState, lines: &[String]) -> Option<(String, ToastKind)> {
    s.autopwn.running = false;
    for l in lines {
        on_autopwn_chunk(s, &format!("{l}\n"));
    }
    let bin = s.autopwn.saved.iter().find(|f| f.ends_with(".bin")).cloned();
    if let Some(b) = bin {
        let p = PathBuf::from(&b);
        let p = if p.is_absolute() { p } else { crate::platform::dumps_dir().join(p.file_name().unwrap_or_default()) };
        if let Ok(d) = Dump::load(&p) {
            set_dump(s, d, Some(p));
            return Some((tr!("autopwn-done"), ToastKind::Ok));
        }
    }
    Some((s.autopwn.failure.clone().unwrap_or_else(|| tr!("autopwn-nodump")), ToastKind::Error))
}

pub fn set_dump(s: &mut HfState, d: Dump, path: Option<PathBuf>) {
    s.original = Some(d.clone());
    s.dump = Some(d);
    s.dump_path = path;
    s.sel_sector = 0;
    s.edit = None;
    s.family = Some("hf mf".into());
}

pub fn load_demo(s: &mut HfState) {
    let (out, _) = crate::mock::respond("hf search");
    s.search = Some(crate::parse::hf::parse_hf_search(&crate::ansi::to_plain_lines(&out)));
    let mut d = crate::mock::mock_dump();
    for u in &mut d.unknown[60..64] {
        *u = [true; 16];
    }
    set_dump(s, d, Some(crate::platform::dumps_dir().join("hf-mf-3AF73501-dump.bin")));
    if let Some(d) = s.dump.as_mut() {
        let _ = d.set_block_hex(5, "48 6F 6C 61 00 00 00 00 00 00 00 00 00 00 00 00");
    }
    s.sel_sector = 1;
    for k in 0..15 {
        s.autopwn.keys.insert((k, 'A'), "A0A1A2A3A4A5".into());
    }
    s.autopwn.seconds = Some(41.0);
    let (info, _) = crate::mock::respond("hf mf info");
    s.mfc.info = Some(core::parse_info(&crate::ansi::to_plain_lines(&info)));
}

/// Resultado de una orden del panel.
pub fn on_result(app: &mut App, _fam: &str, step: &str, lines: &[String]) {
    match step {
        "info" => {
            let i = core::parse_info(lines);
            if let Some(r) = i.redirect {
                app.toast(tr!("hf-redirect", fam = super::family_label(r)), ToastKind::Info);
            }
            app.hf.mfc.info = Some(i);
        }
        "dump" => {
            // `hf mf dump` guarda `hf-mf-<UID>-dump.bin`: se abre en el editor.
            let saved = lines.iter().find_map(|l| l.split('`').nth(1).filter(|f| f.ends_with(".bin")).map(str::to_string));
            if let Some(f) = saved {
                let p = PathBuf::from(&f);
                let p = if p.is_absolute() { p } else { crate::platform::dumps_dir().join(p.file_name().unwrap_or_default()) };
                if let Ok(d) = Dump::load(&p) {
                    set_dump(&mut app.hf, d, Some(p));
                }
            }
        }
        _ => {
            if step.starts_with('c') || step.starts_with('g') {
                app.hf.mfc.magic_out = lines.to_vec();
            }
        }
    }
}

pub fn on_chunk(_app: &mut App, _step: &str, _text: &str) {}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    view::title(ui, &t, "MIFARE Classic", "hf mf"); // i18n-ok: nombre de producto
    size_row(app, ui);
    ui.add_space(8.0);
    // De arriba abajo: analizar, recuperar claves, clonar, editar, avanzado.
    info_card(app, ui);
    autopwn_card(app, ui);
    if app.hf.mfc.e2e_editor {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    if app.hf.dump.is_some() {
        clone_card(app, ui);
        ui.add_space(12.0);
    }
    dump_toolbar(app, ui);
    ui.add_space(8.0);
    if app.hf.dump.is_none() {
        w::empty(ui, &t, ic::KEY, &tr!("mf-empty"), &tr!("mf-empty-hint"));
    } else {
        if app.hf.mfc.full_view {
            full_view(app, ui);
        } else {
            editor(app, ui);
        }
        ui.add_space(12.0);
        mad_card(app, ui);
        emu_card(app, ui);
    }
    ui.add_space(12.0);
    crate::ui::context::panel(app, ui, "hf mf", Some(export_tab));
    view::verify_card_for(app, ui, "hf mf");
    ui.add_space(12.0);
    super::all_commands(app, ui, "hf mf");
}

/// Barra del volcado: qué hay abierto (fichero, UID, tamaño, cambios), vista y acciones.
fn dump_toolbar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        match (&app.hf.dump, &app.hf.dump_path) {
            (Some(d), path) => {
                let name = path.as_ref().and_then(|p| p.file_name()).map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| tr!("hf-ed-unsaved"));
                let r = ui.label(RichText::new(name).monospace().strong().color(t.text));
                if let Some(p) = path {
                    r.on_hover_text(crate::platform::shown(&p.display().to_string()));
                }
                ui.label(RichText::new(format!("UID {}  {}", d.uid(), d.size.label())).color(t.muted)); // i18n-ok: término técnico
                if app.hf.dump != app.hf.original {
                    ui.label(RichText::new(tr!("modified")).color(t.hex_modified));
                }
            }
            (None, _) => {
                ui.label(RichText::new(tr!("hf-ed-none")).color(t.muted));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let open = !app.hf.dlg.is_open();
            if app.hf.dump.is_some() && ui.add_enabled(open, egui::Button::new(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as")))).clicked() {
                save_dialog(app, ui.ctx());
            }
            // Compartir: solo lo guardado en la biblioteca, sin cambios pendientes.
            let shareable = app.hf.dump == app.hf.original && app.hf.dump_path.as_ref().is_some_and(|p| app.dumps.lib.entries.iter().any(|e| &e.path == p));
            if app.hf.dump.is_some() && ui.add_enabled(shareable, egui::Button::new(format!("{}  {}", ic::SHARE_NETWORK, tr!("sh-share")))).on_disabled_hover_text(tr!("sh-editor-save-first")).clicked()
                && let Some(p) = app.hf.dump_path.clone()
            {
                app.set_section(crate::ui::Section::Dumps);
                app.dumps.focus = Some(p.clone());
                crate::ui::share_open(app, &p);
            }
            let f = size(app).flag();
            view::run_btn(app, ui, &format!("{}  {}", ic::DOWNLOAD, tr!("hf-mf-dump")), &format!("hf mf dump {f}"), "hf mf", "dump");
            if ui.add_enabled(open, egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump")))).clicked() {
                view::open_file(app, ui.ctx(), "mf-open", &["bin", "eml", "json", "nfc", "mct", "mfd"]);
            }
        });
    });
}

fn size_row(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let cur = size(app);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("hf-mf-size")).color(t.muted));
        for s in [MfcSize::Mini, MfcSize::K1, MfcSize::K2, MfcSize::K4] {
            let label = format!("{} · {} {}", s.label(), s.sectors(), tr!("hf-sectors"));
            if ui.selectable_label(cur == s, label).on_hover_text(s.flag()).clicked() {
                app.hf.mfc.size_override = Some(s);
                app.hf.forms.retain(|k, _| !k.starts_with("hf mf "));
            }
        }
        if app.hf.mfc.size_override.is_some() {
            if ui.small_button(tr!("hf-auto")).on_hover_text(tr!("hf-auto-tip")).clicked() {
                app.hf.mfc.size_override = None;
                app.hf.forms.retain(|k, _| !k.starts_with("hf mf "));
            }
            w::badge(ui, &t, &tr!("hf-forced"), t.warning);
        } else {
            w::badge(ui, &t, &tr!("hf-from-sak"), t.secondary);
        }
    });
}

fn info_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        // Con datos ya leídos, analizar deja de ser la acción principal (lo es autopwn).
        if app.hf.mfc.info.is_some() {
            view::run_btn(app, ui, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("hf-mf-info")), "hf mf info", "hf mf", "info");
        } else {
            view::run_primary(app, ui, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("hf-mf-info")), "hf mf info", "hf mf", "info");
        }
        view::spinner_if(app, ui, "hf mf");
    });
    ui.add_space(6.0);
    let Some(info) = app.hf.mfc.info.clone() else { return };
    view::card_view(ui, &t, &info.card(), "mfinfo");
    ui.add_space(8.0);
    // Plan de ataque: diccionario primero; luego el ataque que corresponde.
    let known = !app.hf.autopwn.keys.is_empty() || !info.keys.is_empty();
    let plan = core::plan(&info, known, size(app));
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-plan-title"));
        ui.label(RichText::new(tr!(plan.attack)).strong().color(t.accent));
        ui.label(RichText::new(tr!(plan.why)).color(t.text));
        ui.label(RichText::new(tr!("hf-eta", min = fmt_s(plan.eta.0), max = fmt_s(plan.eta.1))).color(t.muted));
        if plan.needs_key && !known {
            ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("hf-needs-key"))).color(t.warning));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let cmd = plan.cmd.clone();
            if !cmd.starts_with("hf mf autopwn") {
                view::run_btn(app, ui, &format!("{}  {}", ic::PLAY, cmd), &cmd, "hf mf", "plan");
            }
        });
    });
    ui.add_space(8.0);
}

fn fmt_s(s: u32) -> String {
    if s >= 120 { format!("{} min", s / 60) } else { format!("{s} s") }
}

fn autopwn_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let sz = size(app);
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
                } else if app.tut_click(crate::tutorial::Target::Autopwn, w::primary(ui, &t, &tr!("autopwn-run"), app.connected() && !app.busy()).on_hover_text(format!("hf mf autopwn {}", sz.flag()))) {
                    app.hf.autopwn = Autopwn { running: true, started: Some(Instant::now()), ..Default::default() };
                    app.run(&format!("hf mf autopwn {}", sz.flag()), Job::Autopwn);
                }
            });
        });
        ui.label(RichText::new(tr!("autopwn-hint")).color(t.muted));
        let a = &app.hf.autopwn;
        if a.running || !a.keys.is_empty() {
            ui.add_space(8.0);
            let sectors = app.hf.dump.as_ref().filter(|_| !a.running).map(|d| d.sectors()).unwrap_or(sz.sectors());
            let found = a.keys.len();
            let total = sectors * 2;
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(found as f32 / total as f32).desired_width(260.0).fill(t.accent).text(tr!("keys-found", n = found, total = total)));
                if a.running {
                    if let Some(s) = a.started {
                        let el = s.elapsed().as_secs_f32();
                        ui.label(RichText::new(format!("{} s", el as u32)).monospace().color(t.muted));
                        if let Some(left) = core::eta_left(found, total, el) {
                            ui.label(RichText::new(tr!("hf-eta-left", t = fmt_s(left))).color(t.muted));
                        }
                    }
                    if let Some(k) = core::phase_attack(&a.phase) {
                        ui.label(RichText::new(tr!(k)).color(t.secondary)).on_hover_text(a.phase.clone());
                    } else if !a.phase.is_empty() {
                        ui.label(RichText::new(&a.phase).color(t.secondary));
                    }
                } else if let Some(s) = a.seconds {
                    ui.label(RichText::new(tr!("done-in", s = s as u32)).color(t.success));
                }
            });
            // Progreso por sector: una fila de 2 cuadros (A/B) por sector, en rejilla de 40 como máximo.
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
                    if s % 8 == 7 {
                        ui.add_space(6.0);
                    }
                }
            });
        }
    });
}

/// Vista completa con desplazamiento virtualizado: cabecera por sector
/// (plegable) y sus bloques; solo se pintan las filas visibles.
fn full_view(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    // Filas: (sector, None) = cabecera; (sector, Some(bloque)).
    let mut rows: Vec<(usize, Option<usize>)> = Vec::new();
    for s in 0..d.sectors() {
        rows.push((s, None));
        if !app.hf.mfc.collapsed.contains(&s) {
            let f = mifare::first_block(s);
            rows.extend((f..f + mifare::blocks_in_sector(s)).map(|b| (s, Some(b))));
        }
    }
    ui.horizontal(|ui| {
        view_toggle(app, ui);
        ui.separator();
        if ui.small_button(tr!("hf-collapse-all")).clicked() {
            app.hf.mfc.collapsed = (0..d.sectors()).collect();
        }
        if ui.small_button(tr!("hf-expand-all")).clicked() {
            app.hf.mfc.collapsed.clear();
        }
        ui.label(RichText::new(tr!("hf-mem-summary", n = d.blocks.len(), size = 16, known = d.unknown.iter().filter(|u| !u.iter().any(|x| *x)).count())).color(t.muted));
    });
    let orig = app.hf.original.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("mffull").max_height(460.0).auto_shrink([false, true]).show_rows(ui, 20.0, rows.len(), |ui, range| {
            for i in range {
                let (s, b) = rows[i];
                match b {
                    None => {
                        let open = !app.hf.mfc.collapsed.contains(&s);
                        let label = format!("{} {}  {} {s:02} · {} {}", if open { "▾" } else { "▸" }, "", tr!("sector"), mifare::blocks_in_sector(s), tr!("hf-blocks"));
                        if ui.add(egui::Label::new(RichText::new(label).strong().color(t.accent)).sense(egui::Sense::click())).clicked() {
                            if open {
                                app.hf.mfc.collapsed.insert(s);
                            } else {
                                app.hf.mfc.collapsed.remove(&s);
                            }
                        }
                    }
                    Some(b) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            ui.label(RichText::new(format!("{b:03}")).monospace().color(t.muted)).on_hover_text(core::block_label(b));
                            block_bytes(ui, &t, &d, orig.as_ref(), b);
                        });
                    }
                }
            }
        });
        legend(ui, &t);
    });
}

fn block_bytes(ui: &mut egui::Ui, t: &crate::theme::Tokens, d: &Dump, orig: Option<&Dump>, b: usize) {
    let trailer = mifare::is_trailer(b);
    for i in 0..16 {
        let unk = d.unknown[b][i];
        let txt = if unk { "??".to_string() } else { format!("{:02X}", d.blocks[b][i]) };
        let changed = orig.is_some_and(|o| o.blocks.get(b).is_some_and(|ob| ob[i] != d.blocks[b][i]) || o.unknown.get(b).is_some_and(|ou| ou[i] != unk));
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
}

fn mad_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    let Some((ver, e1, ok1, v2)) = core::mad(&d) else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, &tr!("hf-mad-title", v = ver as u32));
            ui.label(RichText::new(tr!(if ok1 { "hf-crc-ok" } else { "hf-crc-bad" })).color(if ok1 { t.success } else { t.danger }));
            if let Some((_, ok2)) = &v2 {
                ui.label(RichText::new(tr!("hf-mad2", ok = tr!(if *ok2 { "hf-crc-ok" } else { "hf-crc-bad" }))).color(if *ok2 { t.muted } else { t.danger }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let running = app.hf.busy.as_ref().is_some_and(|(f, s)| f == "hf mf" && s == "mad");
                let ok = app.connected() && !app.busy();
                // El cliente lee el volcado tal como está en el editor (con los cambios).
                if ui.add_enabled(ok, egui::Button::new(tr!("hf-mad-client"))).on_hover_text(tr!("hf-mad-client-tip")).on_disabled_hover_text(tr!("hf-need-device")).clicked()
                    && let Some(p) = view::temp_file(&format!("pm3-studio-mad-{}.bin", d.uid()), &d.to_bin())
                {
                    app.hf.out.remove("hf mf|mad");
                    view::start(app, &core::mad_cmd(&p.display().to_string()), "hf mf", "mad");
                }
                if running {
                    ui.add(egui::Spinner::new().color(t.accent));
                }
            });
        });
        let mut all = e1.clone();
        if let Some((e2, _)) = &v2 {
            all.extend(e2.iter().copied());
        }
        ui.add_space(4.0);
        egui::Grid::new("mad").num_columns(3).spacing([18.0, 4.0]).show(ui, |ui| {
            for (a, b, aid) in core::mad_ranges(&all) {
                let secs = if a == b { tr!("hf-mad-sector", n = a) } else { tr!("hf-mad-sectors", a = a, b = b) };
                ui.label(RichText::new(secs).color(t.muted));
                if aid == 0 {
                    ui.label(RichText::new("0000").monospace().color(t.muted));
                    ui.label(RichText::new(tr!("hf-mad-free")).color(t.muted));
                } else {
                    ui.label(RichText::new(format!("{aid:04X}")).monospace().color(t.text));
                    let name = match aid {
                        0xE103 => tr!("hf-mad-ndef"),
                        _ => core::mad_name(aid).map(str::to_string).unwrap_or_else(|| tr!("hf-mad-unknown")),
                    };
                    ui.label(RichText::new(name).color(t.text));
                }
                ui.end_row();
            }
        });
        if let Some(out) = super::out(app, "hf mf", "mad") {
            let lines = core::mad_output(out);
            ui.add_space(8.0);
            if lines.is_empty() || out.iter().any(|l| l.to_lowercase().contains("error") || l.to_lowercase().contains("failed")) {
                ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("hf-mad-failed"))).color(t.danger));
            } else {
                ui.label(RichText::new(tr!("hf-mad-result")).small().color(t.muted));
            }
            if !lines.is_empty() {
                w::mono_block(ui, &t, &lines.join("\n"));
            }
        }
    });
    ui.add_space(8.0);
}

/// Cargar el volcado en la memoria del emulador y simular con el tamaño correcto.
fn emu_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    let f = d.size.flag();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-emu-title"));
        ui.label(RichText::new(tr!("hf-emu-hint")).color(t.muted));
        ui.add_space(6.0);
        let ok = app.connected() && !app.busy();
        ui.horizontal(|ui| {
            if ui.add_enabled(ok, egui::Button::new(format!("{}  {}", ic::UPLOAD, tr!("hf-eload")))).clicked()
                && let Some(p) = view::temp_file(&format!("pm3-studio-emu-{}.bin", d.uid()), &d.to_bin())
            {
                let cmd = format!("hf mf eload {f} -f {}", crate::session::quote_path(&p.display().to_string()));
                view::start(app, &cmd, "hf mf", "eload");
            }
            if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), ok).on_hover_text(format!("hf mf sim {f}")).clicked() {
                view::sim(app, &format!("hf mf sim {f}"), "hf mf sim");
            }
        });
    });
}

/// Pestaña Exportar del panel contextual: el volcado abierto en cualquier
/// formato (bin, eml, json, Flipper, MCT) o, sin volcado, cómo conseguirlo.
fn export_tab(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    if app.hf.dump.is_none() {
        ui.label(RichText::new(tr!("hf-export-none")).color(t.muted));
        return;
    }
    if ui.add_enabled(!app.hf.dlg.is_open(), egui::Button::new(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as")))).clicked() {
        save_dialog(app, ui.ctx());
    }
    ui.horizontal(|ui| {
        if ui.button(format!("{}  {}", ic::PRINTER, tr!("print"))).on_hover_text(tr!("print-tip")).clicked()
            && let Some(d) = app.hf.dump.as_ref()
        {
            let r = crate::report::from_mfc(d, app.hf.original.as_ref(), None, app.dumps.report_keys);
            crate::ui::dumps::print_reports(app, &[r]);
        }
        ui.checkbox(&mut app.dumps.report_keys, tr!("exp-keys")).on_hover_text(tr!("exp-keys-warn"));
    });
    view::flipper_note(ui, &t, crate::hf::Flipper::Full);
}

fn save_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.hf.dump.as_ref() else { return };
    let base = format!("hf-mf-{}-dump", d.uid());
    let mut dlg = rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()).set_file_name(format!("{base}.bin"));
    for f in Format::ALL {
        dlg = dlg.add_filter(tr!(f.key()), &[f.ext()]);
    }
    app.hf.dlg.open(ctx, "mf-save", crate::filedlg::Pick::Save, dlg);
}

/// Cierre del diálogo "Abrir volcado": lista vacía = cancelado (no cambia nada).
pub fn apply_open(s: &mut HfState, paths: &[PathBuf]) -> Result<Option<PathBuf>, String> {
    let Some(p) = paths.first() else { return Ok(None) };
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    match export::import_bytes(&b, &p.to_string_lossy())? {
        export::Imported::Mfc(d, _) => {
            set_dump(s, d, Some(p.clone()));
            Ok(Some(p.clone()))
        }
        _ => Err(tr!("import-not-mfc")),
    }
}

/// Cierre del diálogo "Guardar como": escribe en el formato de la extensión.
/// `keys`: los informes (txt/md/html/pdf) llevan las claves.
pub fn apply_save(s: &mut HfState, paths: &[PathBuf], keys: bool) -> Result<Option<PathBuf>, String> {
    let (Some(p), Some(d)) = (paths.first(), s.dump.clone()) else { return Ok(None) };
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_lowercase();
    let fmt = Format::ALL.into_iter().find(|f| f.ext() == ext).unwrap_or(Format::Bin);
    let bytes = if fmt.report().is_some() { export::export_report(&d, fmt, keys) } else { export::export(&d, fmt) };
    std::fs::write(p, bytes).map_err(|e| e.to_string())?;
    s.original = Some(d);
    s.dump_path = Some(p.clone());
    Ok(Some(p.clone()))
}

/// Estado de un sector para la tira de sectores: claves conocidas, cambios y legibilidad.
pub(crate) struct SectorState {
    pub key_a: bool,
    pub key_b: bool,
    pub modified: bool,
    /// Bloques sin leer o bits de acceso inválidos.
    pub problem: bool,
}

pub(crate) fn sector_state(d: &Dump, orig: Option<&Dump>, s: usize) -> SectorState {
    let first = mifare::first_block(s);
    let blocks = first..first + mifare::blocks_in_sector(s);
    let tb = mifare::trailer_of(s);
    let known = |r: std::ops::Range<usize>| r.into_iter().all(|i| !d.unknown[tb][i]);
    SectorState {
        key_a: known(0..6),
        key_b: known(10..16),
        modified: orig.is_some_and(|o| blocks.clone().any(|b| o.blocks.get(b) != d.blocks.get(b) || o.unknown.get(b) != d.unknown.get(b))),
        problem: d.access(s).is_err() || blocks.into_iter().any(|b| d.unknown[b].iter().all(|x| *x)),
    }
}

/// Color de un byte según su papel: UID, claves, bits de acceso, cambiado o desconocido.
fn byte_color(t: &crate::theme::Tokens, d: &Dump, orig: Option<&Dump>, b: usize, i: usize) -> (egui::Color32, bool) {
    let unk = d.unknown[b][i];
    let changed = orig.is_some_and(|o| o.blocks.get(b).is_some_and(|ob| ob[i] != d.blocks[b][i]) || o.unknown.get(b).is_some_and(|ou| ou[i] != unk));
    let trailer = mifare::is_trailer(b);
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
    (col, changed)
}

/// Editor por sectores: tira de sectores, rejilla hex con cabecera de
/// desplazamientos y columna ASCII, y el inspector del sector seleccionado.
fn editor(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    let orig = app.hf.original.clone();
    let s = app.hf.sel_sector.min(d.sectors() - 1);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let r = ui.allocate_ui(egui::vec2(ui.available_width() - 170.0, 40.0), |ui| sector_strip(app, ui, &d, orig.as_ref(), s)).response.rect;
            app.tut_mark(crate::tutorial::Target::SectorStrip, r);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| view_toggle(app, ui));
        });
        ui.add_space(10.0);
        let wide = ui.available_width() > 900.0;
        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(560.0);
                    hex_grid(app, ui, &d, orig.as_ref(), s);
                });
                ui.add_space(20.0);
                ui.vertical(|ui| inspector(ui, &t, &d, s));
            });
        } else {
            hex_grid(app, ui, &d, orig.as_ref(), s);
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            inspector(ui, &t, &d, s);
        }
    });
}

/// Sectores en una sola fila (con desplazamiento horizontal en 4K): número y
/// dos marcas A/B en el color de cada clave si se conoce.
fn sector_strip(app: &mut App, ui: &mut egui::Ui, d: &Dump, orig: Option<&Dump>, sel: usize) {
    let t = app.t.clone();
    let n = d.sectors();
    let cell = ((ui.available_width() - 2.0) / n as f32).clamp(34.0, 52.0);
    egui::ScrollArea::horizontal().id_salt("mf-strip").auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for s in 0..n {
                let st = sector_state(d, orig, s);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(cell - 2.0, 38.0), egui::Sense::click());
                let p = ui.painter();
                if s == sel {
                    p.rect_filled(r, t.small_radius(), t.accent_soft);
                    p.rect_stroke(r, t.small_radius(), egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(r, t.small_radius(), blend(t.surface, t.text, 0.06));
                }
                let num = if st.problem { t.danger } else if s == sel { t.text } else { blend(t.muted, t.text, 0.4) };
                p.text(egui::pos2(r.center().x, r.top() + 13.0), egui::Align2::CENTER_CENTER, format!("{s:02}"), egui::FontId::monospace(13.0), num);
                // Marcas de clave A y B: llenas si se conoce, apagadas si no.
                let y = r.bottom() - 9.0;
                for (k, (have, col)) in [(st.key_a, t.hex_key_a), (st.key_b, t.hex_key_b)].into_iter().enumerate() {
                    let x = r.center().x + if k == 0 { -5.0 } else { 5.0 };
                    let rr = egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(7.0, 4.0));
                    p.rect_filled(rr, 1.0, if have { col } else { blend(t.surface, t.text, 0.12) });
                }
                if st.modified {
                    p.line_segment([egui::pos2(r.left() + 6.0, r.bottom() - 2.0), egui::pos2(r.right() - 6.0, r.bottom() - 2.0)], egui::Stroke::new(2.0, t.hex_modified));
                }
                let tip = format!(
                    "{} {s:02}\n{}: {}\n{}: {}{}",
                    tr!("sector"),
                    tr!("key-a"),
                    if st.key_a { tr!("hf-ed-known") } else { tr!("hf-ed-unknown") },
                    tr!("key-b"),
                    if st.key_b { tr!("hf-ed-known") } else { tr!("hf-ed-unknown") },
                    if st.modified { format!("\n{}", tr!("modified")) } else { String::new() }
                );
                if resp.on_hover_text(tip).clicked() {
                    app.hf.sel_sector = s;
                    app.hf.edit = None;
                    app.hf.mfc.sel_block = None;
                }
            }
        });
    });
}

/// Rejilla hex del sector: cabecera 00..0F, número de bloque, bytes con su
/// color de papel, separación a mitad de bloque y ASCII. Las acciones de fila
/// (editar, copiar) solo aparecen en la fila señalada o seleccionada.
fn hex_grid(app: &mut App, ui: &mut egui::Ui, d: &Dump, orig: Option<&Dump>, s: usize) {
    let t = app.t.clone();
    let font = egui::FontId::monospace(13.0);
    let cw = ui.painter().layout_no_wrap("0".into(), font.clone(), t.text).size().x;
    let num_w = cw * 4.0;
    let byte_w = cw * 3.0;
    let mid = cw;
    let ascii_x = num_w + byte_w * 16.0 + mid + cw * 2.0;
    let row_w = ascii_x + cw * 16.0 + 64.0;
    let row_h = 24.0;
    let first = mifare::first_block(s);
    let x_of = |i: usize| num_w + byte_w * i as f32 + if i >= 8 { mid } else { 0.0 };
    // Cabecera de desplazamientos.
    let (hr, _) = ui.allocate_exact_size(egui::vec2(row_w, 18.0), egui::Sense::hover());
    let p = ui.painter();
    for i in 0..16 {
        p.text(egui::pos2(hr.left() + 8.0 + x_of(i), hr.center().y), egui::Align2::LEFT_CENTER, format!("{i:02X}"), font.clone(), t.muted);
    }
    p.text(egui::pos2(hr.left() + 8.0 + ascii_x, hr.center().y), egui::Align2::LEFT_CENTER, "ASCII", egui::FontId::proportional(11.5), t.muted); // i18n-ok: término técnico
    for b in first..first + mifare::blocks_in_sector(s) {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::click());
        let selected = app.hf.mfc.sel_block == Some(b) || app.hf.edit.as_ref().is_some_and(|e| e.0 == b);
        let hovered = ui.rect_contains_pointer(r);
        let p = ui.painter();
        if selected {
            p.rect_filled(r, t.small_radius(), t.accent_soft);
        } else if hovered {
            p.rect_filled(r, t.small_radius(), blend(t.surface, t.text, 0.05));
        } else if mifare::is_trailer(b) {
            p.rect_filled(r, t.small_radius(), t.hex_trailer);
        }
        let y = r.center().y;
        p.text(egui::pos2(r.left() + 8.0, y), egui::Align2::LEFT_CENTER, format!("{b:03}"), font.clone(), t.muted);
        let mut ascii = String::new();
        for i in 0..16 {
            let (col, changed) = byte_color(&t, d, orig, b, i);
            let txt = if d.unknown[b][i] { "??".to_string() } else { format!("{:02X}", d.blocks[b][i]) };
            let rect = p.text(egui::pos2(r.left() + 8.0 + x_of(i), y), egui::Align2::LEFT_CENTER, txt, font.clone(), col);
            if changed {
                p.line_segment([rect.left_bottom() + egui::vec2(0.0, 1.0), rect.right_bottom() + egui::vec2(0.0, 1.0)], egui::Stroke::new(1.0, t.hex_modified));
            }
            let c = d.blocks[b][i];
            ascii.push(if d.unknown[b][i] { '?' } else if (0x20..0x7F).contains(&c) { c as char } else { '.' });
        }
        p.text(egui::pos2(r.left() + 8.0 + ascii_x, y), egui::Align2::LEFT_CENTER, ascii, font.clone(), t.muted);
        let resp = resp.on_hover_text(core::block_label(b));
        if resp.double_clicked() {
            app.hf.edit = Some((b, mifare::hex(&d.blocks[b])));
        } else if resp.clicked() {
            app.hf.mfc.sel_block = Some(b);
        }
        if hovered || selected {
            // Acciones de fila pintadas sobre la propia fila (no cambian el alto).
            for (k, (icon, tip)) in [(ic::PENCIL_SIMPLE, tr!("edit-block")), (ic::COPY, tr!("copy-hex"))].into_iter().enumerate() {
                let br = egui::Rect::from_min_size(egui::pos2(r.right() - 56.0 + k as f32 * 26.0, r.top() + 1.0), egui::vec2(24.0, row_h - 2.0));
                let rb = ui.interact(br, ui.scope_id().with(("mf-row-act", b, k)), egui::Sense::click()).on_hover_text(tip);
                ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), if rb.hovered() { t.text } else { t.muted });
                if rb.clicked() {
                    if k == 0 {
                        app.hf.edit = Some((b, mifare::hex(&d.blocks[b])));
                    } else {
                        ui.ctx().copy_text(mifare::hex(&d.blocks[b]));
                    }
                }
            }
        }
    }
    if let Some((b, mut txt)) = app.hf.edit.clone() {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("editing-block", n = b)).color(t.text));
            ui.add(egui::TextEdit::singleline(&mut txt).font(egui::TextStyle::Monospace).desired_width(330.0));
            if ui.button(tr!("apply")).clicked() {
                match app.hf.dump.as_mut().map(|dm| dm.set_block_hex(b, &txt)) {
                    Some(Ok(_)) => app.hf.edit = None,
                    Some(Err(e)) => app.toast(e, ToastKind::Error),
                    None => {}
                }
            } else if ui.button(tr!("cancel")).clicked() {
                app.hf.edit = None;
            } else if app.hf.edit.is_some() {
                app.hf.edit = Some((b, txt));
            }
        });
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        legend(ui, &t);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(format!("{}  {}", ic::COPY, tr!("copy-sector"))).clicked() {
                let txt: Vec<String> = (first..first + mifare::blocks_in_sector(s)).map(|b| mifare::hex(&d.blocks[b])).collect();
                ui.ctx().copy_text(txt.join("\n"));
            }
        });
    });
}

/// Por sector / Todo, junto a la vista que cambia.
fn view_toggle(app: &mut App, ui: &mut egui::Ui) {
    ui.selectable_value(&mut app.hf.mfc.full_view, true, tr!("hf-view-all"));
    ui.selectable_value(&mut app.hf.mfc.full_view, false, tr!("hf-view-sector"));
}

fn legend(ui: &mut egui::Ui, t: &crate::theme::Tokens) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (c, k) in [(t.hex_uid, "lg-uid"), (t.hex_key_a, "lg-keya"), (t.hex_access, "lg-access"), (t.hex_key_b, "lg-keyb"), (t.hex_modified, "lg-modified"), (t.hex_unknown, "lg-unknown")] {
            ui.label(RichText::new("■").small().color(c));
            ui.label(RichText::new(tr!(k)).small().color(t.muted));
            ui.add_space(6.0);
        }
    });
}

fn never(p: &str) -> String {
    if p == "nunca" { tr!("never") } else { p.to_string() }
}

/// Inspector del sector: claves y bits en una fila, una sola tabla de
/// permisos alineada y el resumen en lenguaje llano una vez.
fn inspector(ui: &mut egui::Ui, t: &crate::theme::Tokens, d: &Dump, s: usize) {
    let first = mifare::first_block(s);
    let last = first + mifare::blocks_in_sector(s) - 1;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} {s:02}", tr!("sector"))).size(16.0).strong().color(t.text));
        ui.label(RichText::new(tr!("hf-ed-blocks", a = first, b = last)).color(t.muted));
    });
    ui.add_space(6.0);
    let tb = mifare::trailer_of(s);
    let k = |r: std::ops::Range<usize>| if r.clone().all(|i| !d.unknown[tb][i]) { mifare::hex(&d.blocks[tb][r]) } else { "?".repeat(r.len() * 2) };
    egui::Grid::new("mf-keys").num_columns(3).spacing([22.0, 2.0]).show(ui, |ui| {
        ui.label(RichText::new(tr!("key-a")).small().color(t.muted));
        ui.label(RichText::new(tr!("key-b")).small().color(t.muted));
        ui.label(RichText::new(format!("{} {}", tr!("access-bits"), ic::INFO)).small().color(t.muted)).on_hover_text(tr!("tip-access"));
        ui.end_row();
        ui.label(RichText::new(k(0..6)).monospace().size(14.0).color(t.hex_key_a));
        ui.label(RichText::new(k(10..16)).monospace().size(14.0).color(t.hex_key_b));
        ui.label(RichText::new(mifare::hex(&d.blocks[tb][6..10])).monospace().size(14.0).color(t.hex_access));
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
            egui::Grid::new("acc").num_columns(6).spacing([16.0, 4.0]).show(ui, |ui| {
                for h in [tr!("block"), "C1 C2 C3".into(), tr!("perm-read"), tr!("perm-write"), tr!("perm-inc"), tr!("perm-dec")] {
                    ui.label(RichText::new(h).small().color(t.muted));
                }
                ui.end_row();
                for (g, grp) in a.groups.iter().enumerate().take(3) {
                    let label = if blocks == 4 { format!("{:03}", first + g) } else { format!("{:03}-{:03}", first + g * 5, first + g * 5 + 4) };
                    ui.label(RichText::new(label).monospace().color(t.muted));
                    ui.label(RichText::new(format!("{} {} {}", grp.0 as u8, grp.1 as u8, grp.2 as u8)).monospace().color(t.hex_access));
                    for p in mifare::data_permissions(*grp) {
                        ui.label(RichText::new(never(p)).color(if p == "nunca" { t.muted } else { t.text }));
                    }
                    ui.end_row();
                }
                ui.label(RichText::new(format!("{tb:03}")).monospace().color(t.muted));
                let g = a.groups[3];
                ui.label(RichText::new(format!("{} {} {}", g.0 as u8, g.1 as u8, g.2 as u8)).monospace().color(t.hex_access));
                ui.label(RichText::new(tr!("trailer")).color(t.text)).on_hover_text(tr!("tip-trailer"));
                ui.end_row();
            });
            ui.add_space(8.0);
            // Resumen una sola vez: datos (si todos los grupos coinciden) y tráiler.
            let same = a.groups[..3].iter().all(|g| *g == a.groups[0]);
            let data = if same { mifare::data_summary(a.groups[0]) } else { tr!("hf-ed-data-varies") };
            ui.label(RichText::new(tr!("hf-ed-data", s = data)).color(t.text));
            let perms = mifare::trailer_permissions(a.groups[3]);
            let detail: Vec<String> = ["tw-a", "tr-bits", "tw-bits", "tr-b", "tw-b"].iter().zip(perms).map(|(h, p)| format!("{}: {}", tr!(h), never(p))).collect();
            ui.label(RichText::new(tr!("hf-ed-trailer", s = mifare::trailer_summary(a.groups[3]))).color(t.text)).on_hover_text(detail.join("\n"));
        }
    }
    for (b, blk) in d.blocks.iter().enumerate().skip(first).take(mifare::blocks_in_sector(s)) {
        if !mifare::is_trailer(b)
            && let Some((v, addr)) = export::value_block(blk)
        {
            ui.label(RichText::new(tr!("role-value", value = v, addr = addr as u32)).color(t.secondary));
        }
    }
}

/// Método de clonado según lo que se sabe de la tarjeta de destino.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneMethod {
    Normal,
    Gen1,
    Gen2,
}

/// Método recomendado: gen1a si responde a la puerta trasera, gen2/CUID si se
/// detectó, tarjeta normal si se comprobó que no es mágica; `None` sin detectar.
pub fn recommended(backdoor: Option<bool>, magic: &[Magic]) -> Option<CloneMethod> {
    if backdoor == Some(true) || magic.iter().any(|m| m.has_backdoor()) {
        Some(CloneMethod::Gen1)
    } else if magic.contains(&Magic::Gen2Cuid) {
        Some(CloneMethod::Gen2)
    } else if backdoor == Some(false) {
        Some(CloneMethod::Normal)
    } else {
        None
    }
}

/// Clonar a otra tarjeta: detectar el tipo de la de destino y un método
/// recomendado como acción principal; los demás quedan como secundarios.
fn clone_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.dump.clone() else { return };
    let magic: Vec<Magic> = app.hf.search.as_ref().map(|s| s.magic.clone()).unwrap_or_default();
    let rec = recommended(app.hf.backdoor, &magic);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("mf-clone-title"));
        ui.label(RichText::new(tr!("mf-clone-hint")).color(t.muted));
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("intro-terms")).small().color(t.muted));
            for term in ["magic", "clone"] {
                if ui.link(RichText::new(tr!(&format!("gl-{term}-term"))).small().underline()).on_hover_text(tr!(&format!("gl-{term}-def"))).clicked() {
                    crate::ui::learn::open_term(app, term);
                }
            }
        });
        ui.add_space(8.0);
        let ok = app.connected() && !app.busy();
        ui.horizontal(|ui| {
            let probe = if rec.is_none() { w::primary(ui, &t, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("probe-magic")), ok) } else { ui.add_enabled(ok, egui::Button::new(format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("probe-magic")))) };
            if app.tut_click(crate::tutorial::Target::ProbeMagic, probe.on_hover_text("hf mf cgetblk --blk 0")) {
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
        let size = d.size.flag();
        let gen1 = rec == Some(CloneMethod::Gen1);
        let gen2 = magic.contains(&Magic::Gen2Cuid);
        ui.horizontal_wrapped(|ui| {
            for m in [CloneMethod::Gen1, CloneMethod::Gen2, CloneMethod::Normal] {
                let (label, enabled, why) = match m {
                    CloneMethod::Gen1 => (if rec == Some(m) { tr!("clone-gen1-here") } else { tr!("restore-gen1") }, gen1, tr!("clone-gen1-why")),
                    CloneMethod::Gen2 => (if rec == Some(m) { tr!("clone-gen2-here") } else { tr!("restore-gen2") }, gen2, tr!("clone-gen2-why")),
                    CloneMethod::Normal => (tr!("restore-normal"), true, String::new()),
                };
                let text = format!("{}  {label}", ic::PENCIL_SIMPLE);
                let resp = if rec == Some(m) { w::primary(ui, &t, &text, ok && enabled) } else { ui.add_enabled(ok && enabled, egui::Button::new(text).min_size(egui::vec2(0.0, 32.0))) };
                let resp = if enabled { resp.on_hover_text(tr!(clone_tip(m))) } else { resp.on_disabled_hover_text(why) };
                if resp.clicked() {
                    clone_with(app, &d, m, size);
                }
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

fn clone_tip(m: CloneMethod) -> &'static str {
    match m {
        CloneMethod::Gen1 => "restore-gen1-tip",
        CloneMethod::Gen2 => "restore-gen2-tip",
        CloneMethod::Normal => "restore-normal-tip",
    }
}

/// Prepara los ficheros y pide confirmación con lo que va a pasar en claro.
fn clone_with(app: &mut App, d: &Dump, m: CloneMethod, size: &str) {
    let Some((dump, keys)) = write_temp(app, d) else { return };
    let q = |p: &PathBuf| crate::session::quote_path(&p.display().to_string());
    match m {
        CloneMethod::Normal => {
            let cmd = format!("hf mf restore {size} -f {} -k {}", q(&dump), q(&keys));
            app.ask_confirm(tr!("restore-normal"), tr!("restore-normal-body"), vec![(cmd, Job::Write("hf mf restore".into()))], None);
        }
        CloneMethod::Gen1 => {
            let cmd = format!("hf mf cload {size} -f {}", q(&dump));
            app.ask_confirm(tr!("restore-gen1"), tr!("restore-gen1-body"), vec![(cmd, Job::Write("hf mf cload".into()))], None);
        }
        CloneMethod::Gen2 => {
            let cmd = format!("hf mf restore {size} -f {} -k {} --force", q(&dump), q(&keys));
            app.ask_confirm(tr!("restore-gen2"), tr!("restore-gen2-body"), vec![(cmd, Job::Write("hf mf restore".into()))], Some("UID".into()));
        }
    }
}

/// Guarda el volcado y sus claves junto a él para que el cliente los lea.
fn write_temp(app: &mut App, d: &Dump) -> Option<(PathBuf, PathBuf)> {
    let dir = crate::platform::dumps_dir();
    let dump = dir.join(format!("pm3-studio-write-{}.bin", d.uid()));
    let keys = dir.join(format!("pm3-studio-write-{}-key.bin", d.uid()));
    if d.unknown.iter().any(|u| u.iter().any(|x| *x)) {
        app.toast(tr!("write-unknown"), ToastKind::Error);
        return None;
    }
    std::fs::write(&dump, d.to_bin()).ok()?;
    std::fs::write(&keys, d.keys_bin()).ok()?;
    Some((dump, keys))
}

/// Panel fijado "Tarjetas mágicas": detección y órdenes por generación.
pub fn magic_panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    view::title(ui, &t, &tr!("hf-fam-magic"), "hf mf · gen1a / gen2 / gen3 / gen4 GTU / GDM");
    w::banner(ui, &t, t.danger, ic::WARNING, &tr!("hf-magic-warn-title"), &tr!("hf-magic-warn"), |_| {});
    ui.add_space(8.0);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-magic-detect"));
        ui.label(RichText::new(tr!("hf-magic-detect-hint")).color(t.muted));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            view::run_primary(app, ui, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("hf-mf-info")), "hf mf info", "hf mf", "info");
            // i18n-ok: nombres de generación de tarjetas mágicas
            const GENS: [(&str, &str, &str); 4] =
                [("gen1a", "hf mf cgetblk --blk 0", "cgetblk"), ("gen3", "hf mf info", "info"), ("gen4 GTU", "hf mf ginfo", "ginfo"), ("GDM", "hf mf gdmgetcfg", "gdmgetcfg")]; // i18n-ok
            for (label, cmd, step) in GENS {
                view::run_btn(app, ui, label, cmd, "magic", step);
            }
            view::spinner_if(app, ui, "magic");
        });
        if let Some(i) = &app.hf.mfc.info
            && !i.magic.is_empty()
        {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for m in &i.magic {
                    w::badge(ui, &t, &format!("{} {m}", ic::SPARKLE), t.hex_key_b);
                }
            });
        }
        if !app.hf.mfc.magic_out.is_empty() {
            view::raw(ui, &t, &app.hf.mfc.magic_out.clone(), "magic");
        }
    });
    ui.add_space(8.0);
    for (title, hint, names) in [
        ("hf-magic-gen1", "hf-magic-gen1-hint", &["hf mf csetuid", "hf mf csetblk", "hf mf cload", "hf mf cview", "hf mf cwipe"][..]),
        ("hf-magic-gen3", "hf-magic-gen3-hint", &["hf mf gen3uid", "hf mf gen3blk", "hf mf gen3freeze"][..]),
        ("hf-magic-gen4", "hf-magic-gen4-hint", &["hf mf ginfo", "hf mf gview", "hf mf gsetblk", "hf mf gload", "hf mf gchpwd"][..]),
        ("hf-magic-gdm", "hf-magic-gdm-hint", &["hf mf gdmgetcfg", "hf mf gdmsetcfg", "hf mf gdmsetuid", "hf mf gdmsetblk", "hf mf gdmwipe"][..]),
    ] {
        let avail: Vec<&str> = names.iter().copied().filter(|n| app.catalog.get(n).is_some()).collect();
        if avail.is_empty() {
            continue;
        }
        egui::CollapsingHeader::new(RichText::new(tr!(title)).strong()).id_salt(("mg", title)).show(ui, |ui| {
            ui.label(RichText::new(tr!(hint)).color(t.muted));
            for n in avail {
                view::form(app, ui, n, n, "");
            }
        });
    }
    ui.add_space(8.0);
    crate::ui::context::panel(app, ui, "magic", None);
    view::verify_card_for(app, ui, "hf mf");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El método recomendado sigue lo detectado en la tarjeta de destino.
    #[test]
    fn clone_method_follows_detection() {
        assert_eq!(recommended(None, &[]), None);
        assert_eq!(recommended(Some(true), &[]), Some(CloneMethod::Gen1));
        assert_eq!(recommended(None, &[Magic::Gen1a]), Some(CloneMethod::Gen1));
        assert_eq!(recommended(None, &[Magic::Gen2Cuid]), Some(CloneMethod::Gen2));
        assert_eq!(recommended(Some(false), &[]), Some(CloneMethod::Normal));
    }

    /// Estado por sector de la tira: claves, cambios y sectores sin leer.
    #[test]
    fn sector_strip_state() {
        let mut s = HfState::default();
        s.load_demo();
        let d = s.dump.clone().unwrap();
        let st = sector_state(&d, s.original.as_ref(), 0);
        assert!(st.key_a && st.key_b && !st.problem);
        let mut m = d.clone();
        m.blocks[5][0] ^= 0xFF;
        assert!(sector_state(&m, Some(&d), 1).modified);
        assert!(!sector_state(&m, Some(&d), 2).modified);
        let mut u = d.clone();
        let tb = mifare::trailer_of(3);
        u.unknown[tb][10..16].iter_mut().for_each(|x| *x = true);
        assert!(!sector_state(&u, None, 3).key_b);
    }

    fn after_autopwn() -> HfState {
        let mut s = HfState::default();
        let (out, _) = crate::mock::respond("hf mf autopwn");
        let lines = crate::ansi::to_plain_lines(&out);
        on_autopwn_chunk(&mut s, &out);
        s.autopwn.running = true;
        let _ = on_autopwn_done(&mut s, &lines);
        s
    }

    /// Regresión: autopwn termina → "Abrir volcado" → Cancelar no toca nada.
    #[test]
    fn open_dump_cancel_after_autopwn_is_noop() {
        let mut s = after_autopwn();
        assert!(!s.autopwn.running);
        let before = (s.dump.clone(), s.dump_path.clone(), s.family.clone());
        s.dlg.inject("mf-open", vec![]);
        let paths = s.dlg.take("mf-open").unwrap();
        assert_eq!(apply_open(&mut s, &paths), Ok(None));
        assert_eq!((s.dump.clone(), s.dump_path.clone(), s.family.clone()), before);
        assert!(!s.dlg.is_open());
        // Guardar como → Cancelar tampoco.
        s.dlg.inject("mf-save", vec![]);
        let paths = s.dlg.take("mf-save").unwrap();
        assert_eq!(apply_save(&mut s, &paths, false), Ok(None));
    }

    /// Abrir un volcado después de autopwn lo carga en el editor.
    #[test]
    fn open_dump_after_autopwn_loads() {
        let mut s = after_autopwn();
        let dir = std::env::temp_dir().join(format!("pm3-studio-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("hf-mf-DEADBEEF-dump.bin");
        let mut d = Dump::new(MfcSize::K4);
        d.blocks[0][..4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        std::fs::write(&p, d.to_bin()).unwrap();
        s.dlg.inject("mf-open", vec![p.clone()]);
        let paths = s.dlg.take("mf-open").unwrap();
        assert_eq!(apply_open(&mut s, &paths), Ok(Some(p.clone())));
        assert_eq!(s.dump.as_ref().map(|d| d.size), Some(MfcSize::K4));
        assert_eq!(s.dump_path.as_ref(), Some(&p));
        // Y guardarlo en otro formato.
        let out = dir.join("copia.eml");
        assert_eq!(apply_save(&mut s, std::slice::from_ref(&out), false), Ok(Some(out.clone())));
        assert_eq!(std::fs::read_to_string(&out).unwrap().lines().count(), 256);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
