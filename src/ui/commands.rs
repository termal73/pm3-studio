//! Explorador de órdenes y scripts del cliente, y paleta Ctrl+K.

use super::widgets as w;
use super::{App, Job, Section, ToastKind}; // [C] ToastKind
use crate::commands::{self, Catalog, Command, FormState};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub struct ExplorerState {
    pub query: String,
    pub selected: Option<String>,
    pub form: Option<FormState>,
    pub result: Option<(Vec<String>, Duration)>,
    pub running: bool,
    pub script: Option<Script>,
    pub script_args: String,
    scripts: Option<Vec<Script>>,
}

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub sel: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptKind {
    Lua,
    Cmd,
    Python,
}

#[derive(Clone, Debug)]
pub struct Script {
    pub name: String,
    pub path: PathBuf,
    pub kind: ScriptKind,
    pub desc: String,
    pub author: String,
    pub usage: String,
    pub args: Vec<(String, String)>,
    pub destructive: bool,
}

/// Cabecera de un script Lua de RRG: `author`, `version`, `desc`, `example`, `usage`, `arguments`.
pub fn parse_lua_header(name: &str, src: &str) -> Script {
    let field = |key: &str| -> String {
        for pat in [format!("{key} = [["), format!("{key}=[["), format!("{key} = '"), format!("{key} = \"")] {
            if let Some(i) = src.find(&pat) {
                let rest = &src[i + pat.len()..];
                let end = if pat.ends_with("[[") { rest.find("]]") } else { rest.find(['\'', '"']) };
                if let Some(e) = end {
                    return rest[..e].trim().to_string();
                }
            }
        }
        String::new()
    };
    let arguments = field("arguments");
    let args = arguments
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            l.starts_with('-').then(|| {
                let (flag, d) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
                (flag.to_string(), d.trim().to_string())
            })
        })
        .collect();
    let desc = field("desc");
    let low = format!("{name} {desc}").to_lowercase();
    let destructive = ["write", "wipe", "format", "clone", "brute", "restore", "burn", "lock", "setuid", "dumptoemul"].iter().any(|k| low.contains(k));
    Script { name: name.to_string(), path: PathBuf::new(), kind: ScriptKind::Lua, desc, author: field("author"), usage: field("usage"), args, destructive }
}

pub fn scan_scripts(client_dir: &Path) -> Vec<Script> {
    let mut v = Vec::new();
    for (sub, ext, kind) in [("luascripts", "lua", ScriptKind::Lua), ("cmdscripts", "cmd", ScriptKind::Cmd), ("pyscripts", "py", ScriptKind::Python)] {
        let Ok(rd) = std::fs::read_dir(client_dir.join(sub)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some(ext) {
                continue;
            }
            let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let src = std::fs::read_to_string(&p).unwrap_or_default();
            let mut s = match kind {
                ScriptKind::Lua => parse_lua_header(&name, &src),
                _ => {
                    let destructive = src.lines().any(commands::raw_line_is_destructive);
                    Script { name: name.clone(), path: PathBuf::new(), kind: kind.clone(), desc: src.lines().take(12).collect::<Vec<_>>().join("\n"), author: String::new(), usage: String::new(), args: vec![], destructive }
                }
            };
            s.path = p;
            s.kind = kind.clone();
            v.push(s);
        }
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// Rellena el formulario a partir de una línea de ejemplo.
pub fn fill_from_line(cmd: &Command, st: &mut FormState, line: &str) {
    *st = FormState::for_command(cmd);
    let rest = line.trim().strip_prefix(&cmd.name).unwrap_or("").trim();
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let tok = toks[i];
        if let Some(idx) = cmd.options.iter().position(|o| o.short.as_deref() == Some(tok) || o.long.as_deref() == Some(tok)) {
            if cmd.options[idx].is_flag() {
                st.checked[idx] = true;
            } else if i + 1 < toks.len() {
                st.values[idx] = toks[i + 1].trim_matches('"').to_string();
                i += 1;
            }
        } else if let Some(idx) = cmd.options.iter().position(|o| o.positional && st.values[cmd.options.iter().position(|x| x == o).unwrap_or(0)].is_empty()) {
            st.values[idx] = tok.to_string();
        }
        i += 1;
    }
}

impl ExplorerState {
    pub fn select(&mut self, name: &str, cat: &Catalog) {
        self.selected = Some(name.to_string());
        self.form = cat.get(name).map(FormState::for_command);
        self.result = None;
        self.script = None;
    }

    pub fn on_done(&mut self, lines: Vec<String>, elapsed: Duration) {
        self.running = false;
        self.result = Some((lines, elapsed));
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    w::header(ui, &t, &tr!("nav-commands"), &tr!("commands-sub", n = app.catalog.commands.len()));
    egui::Panel::left("cmdtree").resizable(true).default_size(300.0).frame(egui::Frame::new()).show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.cmds.query).hint_text(format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("search-commands"))).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("tree").auto_shrink(false).show(ui, |ui| {
            let mut pick: Option<String> = None;
            if app.cmds.query.trim().is_empty() {
                if !app.settings.favorites.is_empty() {
                    ui.label(RichText::new(format!("{} {}", ic::STAR, tr!("favorites"))).small().color(t.muted));
                    for f in app.settings.favorites.clone() {
                        if ui.selectable_label(app.cmds.selected.as_ref() == Some(&f), RichText::new(&f).monospace()).clicked() {
                            pick = Some(f);
                        }
                    }
                    ui.add_space(6.0);
                }
                if !app.settings.recents.is_empty() {
                    ui.label(RichText::new(format!("{} {}", ic::CLOCK, tr!("recents"))).small().color(t.muted));
                    for f in app.settings.recents.clone().into_iter().take(6) {
                        if ui.selectable_label(app.cmds.selected.as_ref() == Some(&f), RichText::new(&f).monospace()).clicked() {
                            pick = Some(f);
                        }
                    }
                    ui.add_space(6.0);
                }
                for (cat, groups) in app.catalog.tree() {
                    egui::CollapsingHeader::new(RichText::new(format!("{cat}  ·  {}", commands::category_label(&cat))).color(t.text)).id_salt(("cat", &cat)).show(ui, |ui| {
                        for (g, names) in groups {
                            let body = |ui: &mut egui::Ui| {
                                for n in names {
                                    let destructive = app.catalog.get(&n).is_some_and(|c| c.destructive);
                                    let label = RichText::new(n.trim_start_matches(&format!("{g} ")).to_string()).monospace().color(if destructive { t.warning } else { t.text });
                                    if ui.selectable_label(app.cmds.selected.as_deref() == Some(n.as_str()), label).on_hover_text(&n).clicked() {
                                        pick = Some(n.clone());
                                    }
                                }
                            };
                            if g == cat {
                                body(ui);
                            } else {
                                egui::CollapsingHeader::new(RichText::new(&g).monospace()).id_salt(("grp", &g)).show(ui, body);
                            }
                        }
                    });
                }
                // Scripts del cliente
                let client_dir = app.client().map(|c| c.dir);
                egui::CollapsingHeader::new(RichText::new(format!("script  ·  {}", tr!("scripts"))).color(t.text)).id_salt("scripts").show(ui, |ui| {
                    if app.cmds.scripts.is_none() {
                        app.cmds.scripts = Some(client_dir.as_deref().map(scan_scripts).unwrap_or_default());
                    }
                    for s in app.cmds.scripts.clone().unwrap_or_default() {
                        let col = if s.destructive { t.warning } else { t.text };
                        let tag = match s.kind {
                            ScriptKind::Lua => "lua",
                            ScriptKind::Cmd => "cmd",
                            ScriptKind::Python => "py",
                        };
                        if ui.selectable_label(app.cmds.script.as_ref().is_some_and(|x| x.path == s.path), RichText::new(format!("{} .{tag}", s.name)).monospace().color(col)).clicked() {
                            app.cmds.script = Some(s.clone());
                            app.cmds.selected = None;
                            app.cmds.script_args.clear();
                        }
                    }
                });
            } else {
                for c in app.catalog.search(&app.cmds.query, 80) {
                    let resp = ui.selectable_label(app.cmds.selected.as_deref() == Some(c.name.as_str()), RichText::new(&c.name).monospace());
                    if resp.on_hover_text(&c.description).clicked() {
                        pick = Some(c.name.clone());
                    }
                }
            }
            if let Some(p) = pick {
                app.cmds.select(&p, &app.catalog);
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 18, ..Default::default() })).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("cmdform").auto_shrink(false).show(ui, |ui| {
            if let Some(s) = app.cmds.script.clone() {
                script_panel(app, ui, &s);
                return;
            }
            let Some(name) = app.cmds.selected.clone() else {
                w::empty(ui, &t, ic::LIST_MAGNIFYING_GLASS, &tr!("cmd-pick"), &tr!("cmd-pick-hint"));
                return;
            };
            let Some(cmd) = app.catalog.get(&name).cloned() else { return };
            command_panel(app, ui, &cmd);
        });
    });
}

fn command_panel(app: &mut App, ui: &mut egui::Ui, cmd: &Command) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(&cmd.name).size(20.0).monospace().color(t.text));
        let fav = app.settings.favorites.contains(&cmd.name);
        if ui.button(RichText::new(ic::STAR).color(if fav { t.warning } else { t.muted })).on_hover_text(tr!("toggle-fav")).clicked() {
            app.settings.toggle_favorite(&cmd.name);
            app.settings.save();
        }
        if cmd.destructive {
            w::badge(ui, &t, &format!("{} {}", ic::WARNING, tr!("destructive")), t.danger);
        }
        if cmd.offline {
            w::badge(ui, &t, &tr!("offline-ok"), t.muted);
        }
        if cmd.name.starts_with("smart ") || cmd.name.ends_with(" sam") {
            w::badge(ui, &t, &tr!("not-on-easy"), t.warning);
        }
    });
    ui.label(RichText::new(&cmd.description).color(t.text));
    for n in &cmd.notes {
        ui.label(RichText::new(n).small().color(t.muted));
    }
    ui.add_space(10.0);
    // [C] Precarga desde la última tarjeta leída (CardContext).
    if !app.card.is_empty() {
        let r = ui.button(format!("{}  {}", ic::IDENTIFICATION_CARD, tr!("ovr-prefill"))).on_hover_text(app.card.summary());
        if r.clicked() {
            let st = app.cmds.form.get_or_insert_with(|| FormState::for_command(cmd));
            let n = app.card.prefill(cmd, st);
            let (msg, kind) = if n == 0 { (tr!("ovr-prefill-none"), ToastKind::Info) } else { (tr!("ovr-prefill-n", n = n), ToastKind::Ok) };
            app.toast(msg, kind);
        }
        ui.add_space(6.0);
    }
    // [/C]
    let st = app.cmds.form.get_or_insert_with(|| FormState::for_command(cmd));
    let line = w::command_form(ui, &t, cmd, st, "explorer");
    ui.add_space(8.0);
    match &line {
        Ok(l) => w::mono_block(ui, &t, &format!("pm3 --> {l}")),
        Err(errs) => {
            for (i, e) in errs {
                let n = cmd.options.get(*i).map(|o| o.display_name()).unwrap_or_default();
                ui.label(RichText::new(format!("{n}: {e}")).color(t.danger));
            }
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if let Ok(l) = &line {
            let destructive = app.cmds.form.as_ref().is_some_and(|f| commands::line_is_destructive(cmd, f));
            let ok = (app.connected() || cmd.offline && app.session.is_some()) && !app.busy();
            if w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("run")), ok).clicked() {
                app.settings.push_recent(&cmd.name);
                if cmd.name.ends_with(" sim") || cmd.name.ends_with(" brute") || cmd.name.ends_with(" sniff") {
                    app.sim.start(l.clone(), cmd.name.clone());
                    app.run(l, Job::Sim);
                    app.set_section(Section::Simulate);
                } else if destructive {
                    app.ask_confirm(tr!("confirm-write-title"), tr!("confirm-write-body"), vec![(l.clone(), Job::Write(cmd.name.clone()))], None);
                } else {
                    app.cmds.running = true;
                    app.cmds.result = None;
                    app.run(l, Job::Explorer);
                }
            }
            if ui.button(format!("{}  {}", ic::TERMINAL_WINDOW, tr!("copy-to-console"))).clicked() {
                app.console.input = l.clone();
                app.set_section(Section::Console);
            }
        }
        if app.cmds.running {
            ui.add(egui::Spinner::new().color(t.accent));
        }
    });
    let ex = cmd.examples();
    if !ex.is_empty() {
        ui.add_space(12.0);
        w::subheading(ui, &t, &tr!("examples"));
        for (line, desc) in ex {
            ui.horizontal(|ui| {
                if ui.small_button(tr!("fill-example")).clicked()
                    && let Some(st) = app.cmds.form.as_mut()
                {
                    fill_from_line(cmd, st, &line);
                }
                ui.label(RichText::new(&line).monospace().color(t.secondary));
                if !desc.is_empty() {
                    ui.label(RichText::new(desc).small().color(t.muted));
                }
            });
        }
    }
    if let Some((lines, el)) = &app.cmds.result {
        ui.add_space(12.0);
        w::subheading(ui, &t, &tr!("result-ms", ms = el.as_millis() as u64));
        let text = lines.join("\n");
        let low = text.to_lowercase();
        if low.contains("error") || low.contains("failed") || low.contains("no tag") || low.contains("not found") { // i18n-ok: salida del cliente
            ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("result-problem"))).color(t.warning));
        }
        w::mono_block(ui, &t, &text);
    }
    egui::CollapsingHeader::new(tr!("original-help")).id_salt("help").show(ui, |ui| w::mono_block(ui, &t, &cmd.usage));
}

fn script_panel(app: &mut App, ui: &mut egui::Ui, s: &Script) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(&s.name).size(20.0).monospace().color(t.text));
        if s.destructive {
            w::badge(ui, &t, &format!("{} {}", ic::WARNING, tr!("destructive")), t.danger);
        }
    });
    if !s.author.is_empty() {
        ui.label(RichText::new(tr!("author", who = s.author.as_str())).small().color(t.muted));
    }
    if s.kind == ScriptKind::Python && cfg!(windows) {
        w::banner(ui, &t, t.warning, ic::INFO, &tr!("py-unavailable"), &tr!("py-unavailable-body"), |_| {});
        return;
    }
    ui.add_space(6.0);
    w::mono_block(ui, &t, &s.desc);
    if !s.usage.is_empty() {
        w::mono_block(ui, &t, &s.usage);
    }
    if !s.args.is_empty() {
        ui.add_space(6.0);
        egui::Grid::new("sargs").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (f, d) in &s.args {
                ui.label(RichText::new(f).monospace().color(t.accent));
                ui.label(RichText::new(d).color(t.muted));
                ui.end_row();
            }
        });
    }
    ui.add_space(8.0);
    let line = match s.kind {
        ScriptKind::Cmd => format!("script run {}.cmd", s.name),
        _ => format!("script run {} {}", s.name, app.cmds.script_args.trim()).trim().to_string(),
    };
    if s.kind != ScriptKind::Cmd {
        ui.add(egui::TextEdit::singleline(&mut app.cmds.script_args).hint_text(tr!("script-args")).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
    }
    w::mono_block(ui, &t, &format!("pm3 --> {line}"));
    if w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("run")), app.connected() && !app.busy()).clicked() {
        if s.destructive {
            app.ask_confirm(tr!("confirm-write-title"), tr!("confirm-script-body"), vec![(line, Job::Write(s.name.clone()))], None);
        } else {
            app.cmds.running = true;
            app.run(&line, Job::Explorer);
        }
    }
    if let Some((lines, _)) = &app.cmds.result {
        ui.add_space(8.0);
        w::mono_block(ui, &t, &lines.join("\n"));
    }
}

pub fn palette(app: &mut App, ctx: &egui::Context) {
    if !app.palette.open {
        return;
    }
    let t = app.t.clone();
    let mut close = false;
    let mut choose: Option<String> = None;
    let mut goto: Option<Section> = None;
    egui::Modal::new(egui::Id::unique("palette")).show(ctx, |ui| {
        ui.set_width(560.0);
        let r = ui.add(egui::TextEdit::singleline(&mut app.palette.query).hint_text(tr!("palette-hint")).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        r.request_focus();
        ui.add_space(6.0);
        let q = app.palette.query.to_lowercase();
        let sections: Vec<Section> = Section::MAIN.into_iter().filter(|s| !q.is_empty() && tr!(s.key()).to_lowercase().contains(&q)).collect();
        let cmds: Vec<String> = if q.is_empty() {
            app.settings.favorites.iter().chain(app.settings.recents.iter()).take(10).cloned().collect()
        } else {
            app.catalog.search(&q, 10).into_iter().map(|c| c.name.clone()).collect()
        };
        let total = sections.len() + cmds.len();
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            app.palette.sel = (app.palette.sel + 1).min(total.saturating_sub(1));
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            app.palette.sel = app.palette.sel.saturating_sub(1);
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        for (i, s) in sections.iter().enumerate() {
            let sel = app.palette.sel == i;
            if ui.selectable_label(sel, format!("{}  {}", s.icon(), tr!(s.key()))).clicked() || (sel && enter) {
                goto = Some(*s);
            }
        }
        for (j, n) in cmds.iter().enumerate() {
            let i = j + sections.len();
            let sel = app.palette.sel == i;
            let desc = app.catalog.get(n).map(|c| c.description.clone()).unwrap_or_default();
            // Una sola línea: orden en monoespaciada y descripción recortada en gris.
            let first = desc.split(['.', '\n']).next().unwrap_or("").trim();
            let mut job = egui::text::LayoutJob::default();
            job.append(n, 0.0, egui::TextFormat { font_id: egui::FontId::monospace(13.0), color: if sel { t.accent } else { t.text }, ..Default::default() });
            job.append(first, 14.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: t.muted, ..Default::default() });
            job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width() - 16.0);
            let resp = ui.add(egui::Button::selectable(sel, job).wrap_mode(egui::TextWrapMode::Truncate).min_size(egui::vec2(ui.available_width(), 26.0)));
            if resp.clicked() || (sel && enter) {
                choose = Some(n.clone());
            }
        }
        if total == 0 {
            ui.label(RichText::new(tr!("no-results")).color(t.muted));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    });
    if let Some(s) = goto {
        app.set_section(s);
        close = true;
    }
    if let Some(n) = choose {
        app.cmds.select(&n, &app.catalog);
        app.set_section(Section::Commands);
        close = true;
    }
    if close {
        app.palette.open = false;
        app.palette.sel = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_header() {
        let src = "local author = 'Iceman'\nlocal version = 'v1.0.2'\nlocal desc = [[\nThis script dumps a tag to emulator memory\n]]\nlocal arguments = [[\n    -h          This help\n    -i <file>   Specifies the dump-file (input).\n]]\n";
        let s = parse_lua_header("hf_mf_dumptoemul", src);
        assert_eq!(s.author, "Iceman");
        assert!(s.desc.contains("dumps a tag"));
        assert_eq!(s.args.len(), 2);
        assert_eq!(s.args[1].0, "-i");
        assert!(s.destructive);
    }

    #[test]
    fn example_fills_form() {
        let cat = Catalog::bundled();
        let c = cat.get("lf em 410x clone").unwrap();
        let mut st = FormState::for_command(c);
        fill_from_line(c, &mut st, "lf em 410x clone --id 0F0368568B --q5");
        let line = commands::build_line(c, &st).unwrap();
        assert!(line.contains("--id 0F0368568B"));
        assert!(line.contains("--q5"));
    }

    /// Cobertura: todas las opciones de todas las órdenes tienen un control.
    #[test]
    fn every_option_has_a_widget() {
        let cat = Catalog::bundled();
        let (mut total, mut typed, mut free) = (0, 0, 0);
        for c in cat.commands.values() {
            for o in c.options.iter().filter(|o| !o.is_help()) {
                total += 1;
                if o.is_flag() || !o.choices.is_empty() || o.kind.is_some() {
                    typed += 1;
                } else {
                    free += 1;
                }
            }
        }
        assert_eq!(typed + free, total);
        eprintln!("cobertura: {} órdenes, {total} opciones, {typed} tipadas ({}%), {free} texto libre", cat.commands.len(), typed * 100 / total);
        assert!(total > 3500, "{total}");
        assert!(typed * 100 / total >= 90, "{typed}/{total}");
    }
}
