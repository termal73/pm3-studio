//! Explorador de órdenes y scripts del cliente, y paleta Ctrl+K.

use super::widgets as w;
use super::{App, Job, Section, ToastKind};
use crate::commands::{self, Catalog, Command, FormState};
use crate::icons as ic;
use crate::theme::blend;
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
    pub destructive: bool,
    /// Formulario tipado generado de `arguments`/`usage` (o del override).
    pub form: Vec<commands::OptSpec>,
    /// Pide datos durante la ejecución: se lanza desde la consola.
    pub interactive: bool,
    /// Motivo del override de `assets/overrides/scripts.json`, si lo hay.
    pub note: Option<String>,
}

impl Script {
    /// La orden `script run <nombre>` como un `Command` para reutilizar el formulario tipado.
    pub fn as_command(&self) -> Command {
        Command {
            name: format!("script run {}", self.name),
            description: self.desc.clone(),
            notes: Vec::new(),
            offline: false,
            // `-h` solo imprime la ayuda, que ya se muestra arriba.
            options: self.form.iter().filter(|o| o.short.as_deref() != Some("-h")).cloned().collect(),
            usage: self.usage.clone(),
            destructive: self.destructive,
        }
    }
}

/// Overrides revisables de los scripts (`assets/overrides/scripts.json`).
pub const SCRIPT_OVERRIDES_JSON: &str = include_str!("../../assets/overrides/scripts.json");

#[derive(Clone, Debug, serde::Deserialize)]
pub struct ScriptOverride {
    pub name: String,
    /// `parsed` (el formulario de la cabecera es correcto), `args` (formulario de `args`) o `none` (sin argumentos).
    pub form: String,
    /// Pide datos por la entrada estándar durante la ejecución (`io.read`).
    #[serde(default)]
    pub interactive: bool,
    #[serde(default)]
    pub args: Vec<ScriptArg>,
    /// Corrige la detección de scripts destructivos.
    #[serde(default)]
    pub destructive: Option<bool>,
    pub why: String,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct ScriptArg {
    pub flag: String,
    /// Marcador del valor (`hex`, `dec`, `fn`...); ausente si es un interruptor.
    #[serde(default)]
    pub value: Option<String>,
    pub desc: String,
}

#[derive(serde::Deserialize)]
struct ScriptOverrideFile {
    scripts: Vec<ScriptOverride>,
}

pub fn script_overrides() -> &'static [ScriptOverride] {
    static LIST: std::sync::OnceLock<Vec<ScriptOverride>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str::<ScriptOverrideFile>(SCRIPT_OVERRIDES_JSON).map(|f| f.scripts).unwrap_or_default())
}

/// Marcador de valor de un argumento de script según su nombre y su ayuda.
fn script_value_kind(ph: &str, desc: &str) -> (commands::ValueKind, Option<commands::HexLen>) {
    use commands::{HexLen, ValueKind};
    let p = ph.to_lowercase();
    let d = desc.to_lowercase();
    // "(8 hexsymbols)", "(8-20 hexsymbols)": dígitos hex, la mitad en bytes.
    let symbols = d.find("hexsymbols").map(|i| {
        let before: String = d[..i].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '-' || *c == ' ').collect::<String>().chars().rev().collect();
        let n: Vec<usize> = before.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
        match n.as_slice() {
            [a, b] => HexLen::Range(a / 2, b / 2),
            [a] => HexLen::OneOf(vec![a / 2]),
            _ => HexLen::Max(usize::MAX),
        }
    });
    let has = |words: &[&str], s: &str| words.iter().any(|w| s.contains(w));
    if has(&["file", ".json", ".bin", ".eml", ".dic"], &p) || (has(&["file"], &d) && !has(&["hex"], &p)) {
        (ValueKind::File, None)
    } else if p.contains("hex") || d.contains("hex") || has(&["uid", "key", "passwd", "pack", "signature", "otp", "access"], &p) {
        let len = symbols.filter(|l| *l != HexLen::Max(usize::MAX));
        (ValueKind::Hex, len.or_else(|| commands::hex_len_from(&d, &[])))
    } else if has(&["dec", "num", "count", "year", "timeout", "blk", "block", "sector", "offset", "length", "steps", "delay", "start", "end", "id", " us", "facility", "addr", "type"], &format!(" {p}")) {
        (ValueKind::Number, None)
    } else {
        (ValueKind::Text, None)
    }
}

/// Construye el formulario a partir de las líneas de `arguments` y de `usage`.
pub fn script_form(arguments: &str, usage: &str) -> Vec<commands::OptSpec> {
    let mut out: Vec<commands::OptSpec> = Vec::new();
    for raw in arguments.lines() {
        let l = raw.trim();
        if l.is_empty() || l == "end" {
            continue;
        }
        // Primer bloque: "-k <key>" (hasta '>'), o hasta dos espacios o un tabulador.
        let cut = match (l.starts_with('-'), l.find(" <"), l.find('>')) {
            (true, Some(a), Some(b)) if a < b && !l[..a].contains(' ') => b + 1,
            _ => l.find("  ").or_else(|| l.find('\t')).unwrap_or(l.len()),
        };
        let (head, rest) = l.split_at(cut);
        let mut words = head.split_whitespace();
        let Some(first) = words.next() else { continue };
        let flag = if first.starts_with('-') {
            first.trim_end_matches([':', ',']).to_string()
        } else if first.len() == 1 && first.chars().all(|c| c.is_ascii_alphabetic()) && !rest.trim().is_empty() {
            format!("-{first}")
        } else {
            // Línea de continuación de la anterior (tablas de tipos, notas).
            if let Some(o) = out.last_mut() {
                o.description.push(' ');
                o.description.push_str(l);
            }
            continue;
        };
        if flag.len() < 2 || flag == "--" || out.iter().any(|o| o.short.as_deref() == Some(flag.as_str())) {
            continue;
        }
        let desc = rest.trim().trim_start_matches([':', '-']).trim().to_string();
        let second: Vec<&str> = words.collect();
        let mut ph = (!second.is_empty()).then(|| second.join(" ").trim_matches(['<', '>']).to_string());
        // La ayuda nunca lleva valor.
        if flag == "-h" {
            ph = None;
        } else if ph.is_none() {
            // `usage`: "-k <key>" o "-f facility".
            let toks: Vec<&str> = usage.split_whitespace().map(|t| t.trim_matches(['[', ']'])).collect();
            if let Some(i) = toks.iter().position(|t| *t == flag)
                && let Some(next) = toks.get(i + 1)
                && !next.starts_with('-')
                && !next.is_empty()
                && *next != "|"
            {
                ph = Some(next.trim_matches(['<', '>']).to_string());
            }
        }
        let mut o = commands::OptSpec { short: Some(flag), description: desc, ..Default::default() };
        if let Some(p) = ph {
            let (kind, hex_len) = script_value_kind(&p, &o.description);
            o.kind = Some(kind);
            o.hex_len = hex_len;
            o.placeholder = Some(p);
        }
        out.push(o);
    }
    out
}

/// ¿Tiene el script un formulario útil (algún argumento además de `-h`)?
pub fn has_form(s: &Script) -> bool {
    s.form.iter().any(|o| o.short.as_deref() != Some("-h"))
}

/// Aplica el override de un script si existe.
pub fn apply_script_override(s: &mut Script, list: &[ScriptOverride]) -> bool {
    let Some(ov) = list.iter().find(|o| o.name == s.name) else { return false };
    if ov.form == "parsed" {
        // Se queda el formulario de la cabecera.
    } else if ov.form == "args" {
        s.form = ov
            .args
            .iter()
            .map(|a| {
                let mut o = commands::OptSpec { short: Some(a.flag.clone()), description: a.desc.clone(), ..Default::default() };
                if let Some(p) = &a.value {
                    let (kind, hex_len) = script_value_kind(p, &a.desc);
                    o.kind = Some(kind);
                    o.hex_len = hex_len;
                    o.placeholder = Some(p.clone());
                }
                o
            })
            .collect();
    } else {
        s.form.clear();
    }
    s.interactive = ov.interactive;
    if let Some(d) = ov.destructive {
        s.destructive = d;
    }
    s.note = Some(ov.why.clone());
    true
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
    let arguments = Some(field("arguments")).filter(|a| !a.is_empty()).unwrap_or_else(|| field("options"));
    let desc = field("desc");
    let low = format!("{name} {desc}").to_lowercase();
    let destructive = ["write", "wipe", "format", "clone", "brute", "restore", "burn", "lock", "setuid", "dumptoemul"].iter().any(|k| low.contains(k));
    let usage = field("usage");
    let form = script_form(&arguments, &usage);
    Script { name: name.to_string(), path: PathBuf::new(), kind: ScriptKind::Lua, desc, author: field("author"), usage, destructive, form, interactive: false, note: None }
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
                    // `.cmd`: el contenido entero (las órdenes que ejecuta).
                    let desc = if kind == ScriptKind::Cmd { src.trim().to_string() } else { src.lines().take(12).collect::<Vec<_>>().join("\n") };
                    Script { name: name.clone(), path: PathBuf::new(), kind: kind.clone(), desc, author: String::new(), usage: String::new(), destructive, form: Vec::new(), interactive: false, note: None }
                }
            };
            s.path = p;
            s.kind = kind.clone();
            apply_script_override(&mut s, script_overrides());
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
    let n = app.catalog.commands.len();
    w::header_with(ui, &t, &tr!("nav-commands"), |ui| {
        ui.label(RichText::new(tr!("commands-count", n = n)).monospace().color(t.muted));
    });
    crate::ui::learn::intro(app, ui, "commands");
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
                            app.cmds.form = None;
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
    // Precarga desde la última tarjeta leída (CardContext).
    if !app.card.is_empty() || app.recent.best_for(&cmd.name).is_some() {
        let r = ui.button(format!("{}  {}", ic::IDENTIFICATION_CARD, tr!("ovr-prefill"))).on_hover_text(app.card.summary());
        if r.clicked() {
            let mut st = app.cmds.form.take().unwrap_or_else(|| FormState::for_command(cmd));
            let mut n = app.card.prefill(cmd, &mut st);
            // Y el volcado actual en las opciones de fichero que cargan un volcado.
            crate::ui::context::prefill_dump(app, cmd, &mut st);
            n += usize::from(app.dump_fill.contains_key(&cmd.name));
            app.cmds.form = Some(st);
            let (msg, kind) = if n == 0 { (tr!("ovr-prefill-none"), ToastKind::Info) } else { (tr!("ovr-prefill-n", n = n), ToastKind::Ok) };
            app.toast(msg, kind);
        }
        ui.add_space(6.0);
    }
    let mut st = app.cmds.form.take().unwrap_or_else(|| FormState::for_command(cmd));
    let line = w::command_form(ui, &t, cmd, &mut st, "explorer");
    crate::ui::context::dump_note(app, ui, cmd, &mut st);
    app.cmds.form = Some(st);
    // Opciones de fichero enlazadas a la biblioteca por un override.
    for (i, o) in cmd.options.iter().enumerate() {
        let Some(lib) = o.library.as_deref() else { continue };
        let want = if lib == "keys" { crate::library::Kind::Keys } else { crate::library::Kind::MifareClassic };
        // Favoritos primero, luego los más recientes.
        let mut picks: Vec<&crate::library::Entry> = app.dumps.lib.entries.iter().filter(|e| e.kind == want).collect();
        picks.sort_by_key(|e| (!e.fav, std::cmp::Reverse(e.created)));
        let files: Vec<(String, String)> = picks.into_iter().map(|e| (e.path.to_string_lossy().to_string(), format!("{}{}", if e.fav { format!("{} ", crate::icons::STAR) } else { String::new() }, crate::library::display_name(e)))).collect();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}  {}", ic::ARCHIVE, tr!("ovr-from-library", opt = o.display_name()))).small().color(t.muted));
            let Some(st) = app.cmds.form.as_mut() else { return };
            if files.is_empty() {
                ui.label(RichText::new(tr!("ovr-library-empty")).small().color(t.muted));
                return;
            }
            egui::ComboBox::from_id_salt(("ovr-lib", i)).selected_text(tr!("ovr-choose")).show_ui(ui, |ui| {
                for (path, label) in &files {
                    if ui.selectable_label(st.values[i] == *path, label).on_hover_text(path).clicked() {
                        st.values[i] = path.clone();
                    }
                }
            });
        });
    }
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
    if s.kind == ScriptKind::Cmd {
        // `.cmd`: las órdenes que ejecuta, con las que escriben marcadas.
        ui.label(RichText::new(tr!("ovr-cmd-contents")).small().color(t.muted));
        egui::Frame::new().fill(blend(t.bg, t.surface, 0.5)).corner_radius(t.small_radius()).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for l in s.desc.lines() {
                let bad = commands::raw_line_is_destructive(l);
                let c = if bad { t.danger } else if l.trim_start().starts_with("rem") { t.muted } else { t.secondary };
                ui.label(RichText::new(l).monospace().color(c));
            }
        });
    } else {
        ui.label(RichText::new(&s.desc).color(t.text));
    }
    if let Some(n) = &s.note {
        ui.label(RichText::new(n).small().color(t.muted));
    }
    if s.interactive {
        ui.label(RichText::new(format!("{}  {}", ic::TERMINAL_WINDOW, tr!("ovr-interactive"))).color(t.warning));
    }
    ui.add_space(8.0);
    let cmd = s.as_command();
    let line = if s.kind == ScriptKind::Cmd {
        Ok(format!("script run {}.cmd", s.name))
    } else if has_form(s) {
        // Precarga desde la última tarjeta leída.
        if !app.card.is_empty() && ui.button(format!("{}  {}", ic::IDENTIFICATION_CARD, tr!("ovr-prefill"))).on_hover_text(app.card.summary()).clicked() {
            let st = app.cmds.form.get_or_insert_with(|| FormState::for_command(&cmd));
            let n = app.card.prefill(&cmd, st);
            let (msg, kind) = if n == 0 { (tr!("ovr-prefill-none"), ToastKind::Info) } else { (tr!("ovr-prefill-n", n = n), ToastKind::Ok) };
            app.toast(msg, kind);
        }
        let st = app.cmds.form.get_or_insert_with(|| FormState::for_command(&cmd));
        if st.values.len() != cmd.options.len() {
            *st = FormState::for_command(&cmd);
        }
        w::command_form(ui, &t, &cmd, st, "script")
    } else {
        ui.label(RichText::new(tr!("ovr-no-args")).small().color(t.muted));
        Ok(format!("script run {}", s.name))
    };
    ui.add_space(8.0);
    let line = match line {
        Ok(l) => l,
        Err(errs) => {
            for (i, e) in errs {
                let n = cmd.options.get(i).map(|o| o.display_name()).unwrap_or_default();
                ui.label(RichText::new(format!("{n}: {e}")).color(t.danger));
            }
            return;
        }
    };
    w::mono_block(ui, &t, &format!("pm3 --> {line}"));
    if w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("run")), app.connected() && !app.busy()).clicked() {
        let job = if s.interactive { Job::Console } else if s.destructive { Job::Write(s.name.clone()) } else { Job::Explorer };
        if s.destructive {
            app.ask_confirm(tr!("confirm-write-title"), tr!("confirm-script-body"), vec![(line, job)], None);
        } else {
            app.cmds.running = !s.interactive;
            app.run(&line, job);
        }
        // Los scripts interactivos leen la entrada estándar: se responde desde la consola.
        if s.interactive {
            app.set_section(Section::Console);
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
    use crate::commands::ValueKind;

    #[test]
    fn lua_header() {
        let src = "local author = 'Iceman'\nlocal version = 'v1.0.2'\nlocal desc = [[\nThis script dumps a tag to emulator memory\n]]\nlocal arguments = [[\n    -h          This help\n    -i <file>   Specifies the dump-file (input).\n]]\n";
        let s = parse_lua_header("hf_mf_dumptoemul", src);
        assert_eq!(s.author, "Iceman");
        assert!(s.desc.contains("dumps a tag"));
        assert_eq!(s.form.len(), 2);
        assert_eq!(s.form[1].short.as_deref(), Some("-i"));
        assert_eq!(s.form[1].kind, Some(ValueKind::File));
        assert!(s.form[0].is_flag());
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
        // Cobertura: cada opción tiene un control específico o un override que dice
        // que el texto libre es correcto. Sin ninguna excepción.
        let cat = Catalog::bundled();
        let (mut total, mut specific, mut free_ok) = (0, 0, 0);
        let mut missing = Vec::new();
        for c in cat.commands.values() {
            for o in c.options.iter().filter(|o| !o.is_help()) {
                total += 1;
                let typed = o.is_flag() || !o.choices.is_empty() || matches!(o.kind, Some(ValueKind::Hex | ValueKind::Number | ValueKind::Decimal | ValueKind::File | ValueKind::Binary));
                if typed {
                    specific += 1;
                } else if o.free_text.is_some() {
                    free_ok += 1;
                } else {
                    missing.push(format!("{} {}", c.name, o.display_name()));
                }
            }
        }
        let applied = commands::apply_overrides(&mut Catalog::bundled(), commands::overrides());
        eprintln!(
            "cobertura: {} órdenes, {total} opciones, {specific} con control específico ({:.1} %), {free_ok} texto libre por override, {} overrides",
            cat.commands.len(),
            specific as f64 * 100.0 / total as f64,
            commands::overrides().len()
        );
        assert!(missing.is_empty(), "{} opciones sin control ni override:\n{}", missing.len(), missing.join("\n"));
        // Cada override es de una orden y una opción que existen en esta build.
        assert_eq!(applied, commands::overrides().len());
        assert_eq!(specific + free_ok, total);
    }

    /// Firma del formulario de un script: `-d<hex>`, `-s`...
    fn form_sig(s: &Script) -> Vec<String> {
        s.form.iter().map(|o| format!("{}{}", o.short.clone().unwrap_or_default(), o.placeholder.as_ref().map(|p| format!("<{p}>")).unwrap_or_default())).collect()
    }

    fn kind_tag(k: &ScriptKind) -> &'static str {
        match k {
            ScriptKind::Lua => "lua",
            ScriptKind::Cmd => "cmd",
            ScriptKind::Python => "py",
        }
    }

    #[test]
    fn every_script_has_a_form_or_override() {
        #[derive(serde::Deserialize)]
        struct Entry {
            name: String,
            kind: String,
            form: Vec<String>,
        }
        #[derive(serde::Deserialize)]
        struct File {
            manifest: Vec<Entry>,
        }
        let file: File = serde_json::from_str(SCRIPT_OVERRIDES_JSON).unwrap();
        let ovs = script_overrides();
        // Cada override nombra un script de la build y tiene un formulario coherente.
        for o in ovs {
            assert!(file.manifest.iter().any(|m| m.name == o.name), "override de un script que no está: {}", o.name);
            assert!(matches!(o.form.as_str(), "parsed" | "args" | "none"), "{}", o.name);
            assert_eq!(o.form == "args", !o.args.is_empty(), "{}", o.name);
        }
        let (mut lua, mut cmd, mut py, mut with_form) = (0, 0, 0, 0);
        let mut missing = Vec::new();
        for m in &file.manifest {
            match m.kind.as_str() {
                "lua" => lua += 1,
                "cmd" => cmd += 1,
                _ => py += 1,
            }
            let ov = ovs.iter().find(|o| o.name == m.name);
            let parsed = m.form.iter().any(|f| f != "-h");
            if parsed || ov.is_some_and(|o| o.form == "args") {
                with_form += 1;
            }
            // .cmd muestra su contenido; .py se marca no disponible en Windows.
            if m.kind == "lua" && !parsed && ov.is_none() {
                missing.push(m.name.clone());
            }
        }
        eprintln!(
            "scripts: {lua} lua, {cmd} cmd, {py} py; {with_form} con formulario ({:.1} %), {} overrides",
            with_form as f64 * 100.0 / (lua + cmd + py) as f64,
            ovs.len()
        );
        assert!(missing.is_empty(), "scripts sin formulario ni override: {missing:?}");
        // Con el cliente instalado, el manifiesto debe coincidir con lo que hay en disco.
        if let Some(dir) = crate::platform::env_var("CLIENT_DIR") {
            let found = scan_scripts(Path::new(&dir));
            let mut raw = found.clone();
            for s in &mut raw {
                if let Ok(src) = std::fs::read_to_string(&s.path)
                    && s.kind == ScriptKind::Lua
                {
                    s.form = parse_lua_header(&s.name, &src).form;
                }
            }
            let got: Vec<(String, &str, Vec<String>)> = raw.iter().map(|s| (s.name.clone(), kind_tag(&s.kind), form_sig(s))).collect();
            let want: Vec<(String, &str, Vec<String>)> = file.manifest.iter().map(|m| (m.name.clone(), m.kind.as_str(), m.form.clone())).collect();
            assert_eq!(got, want, "el manifiesto de scripts.json no coincide con {dir}");
        }
    }

    #[test]
    fn script_forms_from_headers() {
        let f = script_form("    -h             - this help\n    -k <key>       - the current six byte key\n    -x             - execute\n", "");
        assert_eq!(f.len(), 3);
        assert_eq!(f[1].kind, Some(ValueKind::Hex));
        assert!(f[2].is_flag());
        // Sin guion y con el valor en `usage`.
        let f = script_form("    -h      : this help\n    -f      : facility id\n    -c      : count,  number of cards to make\n", "script run x -f facility -b base_id_num -c count");
        assert_eq!(f[1].placeholder.as_deref(), Some("facility"));
        assert_eq!(f[1].kind, Some(ValueKind::Number));
        // Las tablas de tipos son continuación, no opciones.
        let f = script_form("    -t      tag type to impersonate\n                 1 = Mifare Mini S20 4-byte\n    -u      UID (8-20 hexsymbols), set UID on tag\n", "script run x -t <type> -u <uid>");
        assert_eq!(f.len(), 2);
        assert_eq!(f[1].hex_len, Some(commands::HexLen::Range(4, 10)));
        let line = commands::build_line(&Script { name: "hf_x".into(), path: PathBuf::new(), kind: ScriptKind::Lua, desc: String::new(), author: String::new(), usage: String::new(), destructive: false, form: f.clone(), interactive: false, note: None }.as_command(), &{
            let mut st = FormState::for_command(&Command { options: f, ..Command::default() });
            st.values[1] = "04112233".into();
            st
        });
        assert_eq!(line.unwrap(), "script run hf_x -u 04112233");
    }
}
