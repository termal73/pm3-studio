//! Piezas comunes de los paneles HF: ficha analizada, visor de memoria con
//! roles, botones de orden, formularios con confirmación, sniff → traza,
//! límites honestos, guardado de volcados y comprobación de clave guardada.

use crate::ui::widgets as w;
use crate::ui::{App, Job, Section, ToastKind};
use crate::hf::actions::Kind;
use crate::hf::{Card, HfJob, Mem, Role, Tone};
use crate::icons as ic;
use crate::theme::{Tokens, blend};
use crate::tr;
use eframe::egui::{self, Color32, RichText};

pub fn tone(t: &Tokens, x: Tone) -> Color32 {
    match x {
        Tone::Normal => t.text,
        Tone::Good => t.success,
        Tone::Bad => t.danger,
        Tone::Warn => t.warning,
        Tone::Muted => t.muted,
        Tone::Accent => t.accent,
    }
}

pub fn role_color(t: &Tokens, r: Role) -> Color32 {
    match r {
        Role::Uid => t.hex_uid,
        Role::Config | Role::System | Role::Cc => t.hex_trailer,
        Role::Key => t.hex_key_a,
        Role::Password => t.hex_key_b,
        Role::Lock | Role::Otp => t.hex_access,
        Role::Counter | Role::Signature => t.secondary,
        Role::Hidden => t.hex_unknown,
        Role::Data => t.text,
    }
}

/// Título de panel de familia con su orden base.
pub fn title(ui: &mut egui::Ui, t: &Tokens, label: &str, prefix: &str) {
    ui.label(RichText::new(label).size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(prefix).monospace().color(t.muted));
    ui.add_space(6.0);
}

/// Ficha de identificación: título, distintivos, pares clave/valor y notas.
pub fn card_view(ui: &mut egui::Ui, t: &Tokens, c: &Card, id: &str) {
    crate::theme::card(ui, t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let title = c.title.clone().unwrap_or_else(|| tr!("card"));
            ui.label(RichText::new(title).size(17.0).strong().color(t.text));
            for b in &c.badges {
                w::badge(ui, t, &b.text.text(), tone(t, b.tone));
            }
        });
        ui.add_space(6.0);
        egui::Grid::new(("hfcard", id)).num_columns(2).spacing([16.0, 5.0]).show(ui, |ui| {
            for f in &c.fields {
                ui.label(RichText::new(f.label.text()).color(t.muted));
                let mut r = RichText::new(&f.value).color(tone(t, f.tone));
                if f.mono {
                    r = r.monospace();
                }
                ui.add(egui::Label::new(r).wrap());
                ui.end_row();
            }
        });
        for n in &c.notes {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!(n))).color(t.muted));
        }
    });
}

/// Visor de bloques/páginas con roles, bloqueos y columna ASCII. Usa
/// desplazamiento virtualizado: solo pinta las filas visibles.
pub fn mem_view(ui: &mut egui::Ui, t: &Tokens, m: &Mem, id: &str, first_label: usize) {
    if m.is_empty() {
        return;
    }
    let row_h = 20.0;
    let h = (m.len() as f32 * row_h).min(380.0);
    let unit = if m.block_size == 4 { tr!("hf-page") } else { tr!("block") };
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("hf-mem-summary", n = m.len(), size = m.block_size, known = m.known())).color(t.muted));
        if ui.small_button(format!("{}  {}", ic::COPY, tr!("hf-copy-all"))).clicked() {
            let txt: Vec<String> = m.blocks.iter().map(|b| b.as_ref().map(|d| crate::hf::hex(d)).unwrap_or_else(|| "??".repeat(m.block_size))).collect();
            ui.ctx().copy_text(txt.join("\n"));
        }
    });
    egui::ScrollArea::vertical().id_salt(("mem", id)).max_height(h).auto_shrink([false, true]).show_rows(ui, row_h, m.len(), |ui, range| {
        for i in range {
            let role = m.roles.get(i).copied().unwrap_or_default();
            let col = role_color(t, role);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(format!("{:>3}", i + first_label)).monospace().color(t.muted)).on_hover_text(format!("{unit} {} · 0x{:02X}", i + first_label, i + first_label));
                match &m.blocks[i] {
                    Some(d) => {
                        ui.label(RichText::new(crate::hf::hex_spaced(d)).monospace().color(col)).on_hover_text(tr!(role.key()));
                        ui.label(RichText::new(crate::hf::ascii(d)).monospace().color(t.muted));
                    }
                    None => {
                        ui.label(RichText::new(vec!["??"; m.block_size].join(" ")).monospace().color(t.hex_unknown)).on_hover_text(tr!("hf-unread"));
                    }
                }
                if m.locked.get(i).copied().unwrap_or(false) {
                    ui.label(RichText::new(ic::LOCK).color(t.hex_access)).on_hover_text(tr!("hf-locked"));
                }
                if role != Role::Data {
                    ui.label(RichText::new(tr!(role.key())).small().color(blend(col, t.muted, 0.3)));
                }
            });
        }
    });
    legend(ui, t, m);
}

fn legend(ui: &mut egui::Ui, t: &Tokens, m: &Mem) {
    let mut seen: Vec<Role> = Vec::new();
    for r in &m.roles {
        if !seen.contains(r) {
            seen.push(*r);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for r in seen {
            ui.label(RichText::new("■").color(role_color(t, r)));
            ui.label(RichText::new(tr!(r.key())).small().color(t.muted));
        }
        if m.locked.iter().any(|x| *x) {
            ui.label(RichText::new(ic::LOCK).color(t.hex_access));
            ui.label(RichText::new(tr!("hf-locked")).small().color(t.muted));
        }
    });
}

/// Botón que lanza una orden de lectura de la familia.
pub fn run_btn(app: &mut App, ui: &mut egui::Ui, label: &str, cmd: &str, fam: &str, step: &str) -> bool {
    let ok = app.connected() && !app.busy() && app.catalog.get(&cmd_name(cmd)).is_some();
    let clicked = ui.add_enabled(ok, egui::Button::new(label)).on_hover_text(cmd).on_disabled_hover_text(disabled_reason(app, cmd)).clicked();
    if clicked {
        start(app, cmd, fam, step);
    }
    clicked
}

/// Igual que [`run_btn`] pero con estilo principal.
pub fn run_primary(app: &mut App, ui: &mut egui::Ui, label: &str, cmd: &str, fam: &str, step: &str) -> bool {
    let ok = app.connected() && !app.busy() && app.catalog.get(&cmd_name(cmd)).is_some();
    let t = app.t.clone();
    let clicked = w::primary(ui, &t, label, ok).on_hover_text(cmd).on_disabled_hover_text(disabled_reason(app, cmd)).clicked();
    if clicked {
        start(app, cmd, fam, step);
    }
    clicked
}

pub fn start(app: &mut App, cmd: &str, fam: &str, step: &str) {
    app.hf.busy = Some((fam.to_string(), step.to_string()));
    if app.run(cmd, Job::HfX(HfJob { fam: fam.into(), step: step.into() })).is_none() {
        app.hf.busy = None;
    }
}

fn disabled_reason(app: &App, cmd: &str) -> String {
    if app.catalog.get(&cmd_name(cmd)).is_none() {
        tr!("hf-not-in-build", cmd = cmd_name(cmd))
    } else if !app.connected() {
        tr!("hf-need-device")
    } else {
        tr!("hf-busy")
    }
}

/// Nombre de la orden (palabras antes del primer modificador).
pub fn cmd_name(line: &str) -> String {
    line.split_whitespace().take_while(|w| !w.starts_with('-') && !w.starts_with('"')).collect::<Vec<_>>().join(" ")
}

pub fn spinner_if(app: &App, ui: &mut egui::Ui, fam: &str) {
    if app.hf.busy.as_ref().is_some_and(|(f, _)| f == fam) {
        ui.add(egui::Spinner::new().color(app.t.accent));
    }
}

/// Salida en bruto plegada.
pub fn raw(ui: &mut egui::Ui, t: &Tokens, lines: &[String], id: &str) {
    if lines.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(tr!("raw-output")).id_salt(("hfraw", id)).show(ui, |ui| w::mono_block(ui, t, &lines.join("\n")));
}

/// Banner de límites honestos.
pub fn limits(ui: &mut egui::Ui, t: &Tokens, key: &str) {
    w::banner(ui, t, t.warning, ic::LOCK, &tr!("limits-title"), &tr!(key), |_| {});
    ui.add_space(8.0);
}

/// Aviso "No disponible en esta build" con la pista de actualizaciones.
pub fn unavailable(ui: &mut egui::Ui, t: &Tokens, cmd: &str, why: &str) {
    w::banner(ui, t, t.muted, ic::PROHIBIT, &tr!("hf-unavailable", cmd = cmd), why, |ui| {
        ui.label(RichText::new(tr!("hf-update-hint")).small().color(t.muted));
    });
    ui.add_space(8.0);
}

/// Formulario tipado de una orden del catálogo con el botón adecuado a su
/// tipo: lectura (se ejecuta y analiza), escritura (confirmación y relectura),
/// cambio de clave ("He guardado la clave"), irreversible (teclear
/// IRREVERSIBLE), emulador, simulación (Simular) o sniff.
pub fn form(app: &mut App, ui: &mut egui::Ui, name: &str, title: &str, hint: &str) {
    let t = app.t.clone();
    let Some(cmd) = app.catalog.get(name).cloned() else {
        unavailable(ui, &t, name, &tr!("hf-not-in-build-why"));
        return;
    };
    let kind = crate::hf::actions::classify(name);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            w::subheading(ui, &t, title);
        }
        if !hint.is_empty() {
            ui.label(RichText::new(hint).color(t.muted));
            ui.add_space(6.0);
        }
        form_body(app, ui, &cmd, kind);
    });
    ui.add_space(8.0);
}

fn form_body(app: &mut App, ui: &mut egui::Ui, cmd: &crate::commands::Command, kind: Kind) {
    let t = app.t.clone();
    let name = cmd.name.clone();
    if !app.hf.forms.contains_key(&name) {
        let mut st = crate::commands::FormState::for_command(cmd);
        prefill(app, cmd, &mut st);
        app.hf.forms.insert(name.clone(), st);
    }
    let st = app.hf.forms.get_mut(&name).expect("form");
    let line = w::command_form(ui, &t, cmd, st, &format!("hf-{name}"));
    ui.add_space(6.0);
    match line {
        Ok(l) => {
            w::mono_block(ui, &t, &format!("pm3 --> {l}"));
            ui.add_space(6.0);
            let ok = app.connected() && !app.busy();
            match kind {
                Kind::Sim => {
                    if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), ok).clicked() {
                        sim(app, &l, &name);
                    }
                }
                Kind::Key => {
                    let mut saved = app.hf.key_saved.contains(&name);
                    ui.label(RichText::new(format!("{}  {}", ic::WARNING, tr!("hf-key-change-body"))).color(t.danger));
                    if ui.checkbox(&mut saved, RichText::new(tr!("hf-key-saved")).strong().color(t.danger)).changed() {
                        if saved {
                            app.hf.key_saved.insert(name.clone());
                        } else {
                            app.hf.key_saved.remove(&name);
                        }
                    }
                    if w::danger(ui, &t, &format!("{}  {}", ic::KEY, tr!("hf-apply-key")), ok && saved).clicked() {
                        write(app, &l, &name, kind);
                    }
                }
                Kind::Write | Kind::Irreversible => {
                    let label = if kind == Kind::Irreversible { tr!("hf-run-irreversible") } else { tr!("hf-run-write") };
                    if w::danger(ui, &t, &format!("{}  {label}", ic::PENCIL_SIMPLE), ok).clicked() {
                        write(app, &l, &name, kind);
                    }
                }
                _ => {
                    let icon = if kind == Kind::Sniff { ic::EAR } else { ic::PLAY };
                    let can = ok || (kind == Kind::Offline && app.connected() && !app.busy());
                    if ui.add_enabled(can, egui::Button::new(format!("{icon}  {}", tr!("hf-run")))).clicked() {
                        let fam = crate::hf::subtree(&name).unwrap_or_default();
                        let step = name.rsplit(' ').next().unwrap_or("").to_string();
                        start(app, &l, &fam, &step);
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
}

/// Rellena el tamaño MIFARE Classic detectado (`--mini/--1k/--2k/--4k`).
fn prefill(app: &App, cmd: &crate::commands::Command, st: &mut crate::commands::FormState) {
    if !cmd.name.starts_with("hf mf ") {
        return;
    }
    let flag = super::mfc::size(app).flag();
    if let Some(i) = cmd.options.iter().position(|o| o.long.as_deref() == Some(flag)) {
        st.checked[i] = true;
    }
}

/// Lanza una escritura: modo simulación, confirmación según el tipo y,
/// al terminar, relectura de verificación.
pub fn write(app: &mut App, line: &str, name: &str, kind: Kind) {
    if app.settings.dry_run {
        app.push_console_text(&format!("pm3 --> {line}\n{}\n", tr!("dry-run-skipped")));
        app.toast(tr!("dry-run-skipped"), ToastKind::Info);
        return;
    }
    let fam = crate::hf::subtree(name).unwrap_or_default();
    let job = Job::HfX(HfJob { fam, step: format!("write:{name}") });
    app.hf.pending_write.insert(name.to_string(), line.to_string());
    let (title, body, typed) = match kind {
        Kind::Irreversible => (tr!("hf-confirm-irrev-title", cmd = name), tr!("hf-confirm-irrev"), Some("IRREVERSIBLE".to_string())),
        Kind::Key => (tr!("hf-confirm-key-title", cmd = name), tr!("hf-confirm-key"), None),
        _ => (tr!("hf-confirm-write-title", cmd = name), tr!("hf-confirm-generic"), None),
    };
    app.ask_confirm(title, format!("{body}\n\npm3 --> {line}"), vec![(line.to_string(), job)], typed);
}

/// Todas las órdenes del subárbol agrupadas por tipo, cada una con su
/// formulario (se pinta solo al desplegarla). `skip` excluye las que el panel
/// ya muestra con una tarjeta propia.
pub fn actions_section(app: &mut App, ui: &mut egui::Ui, prefix: &str, skip: &[&str]) {
    let t = app.t.clone();
    let acts = crate::hf::actions::panel_actions(&app.catalog, prefix);
    let mut groups: Vec<(Kind, Vec<String>)> = Vec::new();
    for (n, k) in acts {
        if skip.contains(&n.as_str()) || (prefix == "emv" && crate::hf::emv::hidden_from_panel(&n)) {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(n),
            None => groups.push((k, vec![n])),
        }
    }
    if groups.is_empty() {
        return;
    }
    w::subheading(ui, &t, &tr!("hf-actions-title"));
    ui.label(RichText::new(tr!("hf-actions-hint")).color(t.muted));
    ui.add_space(6.0);
    for (k, names) in groups {
        let col = match k {
            Kind::Irreversible | Kind::Key => t.danger,
            Kind::Write => t.warning,
            Kind::Attack => t.hex_key_b,
            _ => t.text,
        };
        egui::CollapsingHeader::new(RichText::new(format!("{}  ({})", tr!(k.key()), names.len())).strong().color(col)).id_salt(("hfgrp", prefix, k.key())).show(ui, |ui| {
            if k == Kind::Attack {
                ui.label(RichText::new(tr!("hf-attack-note")).small().color(t.muted));
            }
            for n in names {
                let desc = app.catalog.get(&n).map(|c| c.description.lines().next().unwrap_or("").to_string()).unwrap_or_default();
                egui::CollapsingHeader::new(RichText::new(&n).monospace()).id_salt(("hfact", &n)).show(ui, |ui| {
                    if !desc.is_empty() {
                        ui.label(RichText::new(&desc).small().color(t.muted));
                    }
                    if let Some(cmd) = app.catalog.get(&n).cloned() {
                        form_body(app, ui, &cmd, k);
                    }
                });
            }
        });
    }
    ui.add_space(8.0);
}

/// Arranca una simulación desde la infraestructura de Simular.
pub fn sim(app: &mut App, line: &str, name: &str) {
    app.sim.start(line.to_string(), name.to_string());
    app.run(line, Job::Sim);
    app.set_section(Section::Simulate);
}

/// Tarjeta "Sniff → ver traza". Mientras no exista el visor de traza del
/// paquete C, la traza se abre en la consola con `trace list -t <proto>`.
pub fn sniff_card(app: &mut App, ui: &mut egui::Ui, sniff: &str, proto: Option<&str>) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-sniff-title"));
        ui.label(RichText::new(tr!("hf-sniff-hint")).color(t.muted));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let sniffing = app.hf.busy.as_ref().is_some_and(|(_, s)| s == "sniff");
            if sniffing {
                if ui.button(format!("{}  {}", ic::STOP, tr!("stop"))).clicked()
                    && let Some(s) = &app.session
                {
                    s.cancel();
                }
                ui.add(egui::Spinner::new().color(t.accent));
            } else if app.catalog.get(sniff).is_some() {
                let fam = crate::hf::subtree(sniff).unwrap_or_default();
                if ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(format!("{}  {}", ic::EAR, tr!("hf-sniff-start")))).on_hover_text(sniff).clicked() {
                    start(app, sniff, &fam, "sniff");
                }
            }
            if let Some(p) = proto {
                let cmd = format!("trace list -t {p}");
                if ui.add_enabled(app.connected() && !app.busy(), egui::Button::new(format!("{}  {}", ic::TERMINAL_WINDOW, tr!("hf-trace-open")))).on_hover_text(&cmd).clicked() {
                    app.run(&cmd, Job::Console);
                    app.set_section(Section::Console);
                }
            }
        });
    });
    ui.add_space(8.0);
}

/// Casilla obligatoria antes de un cambio de clave o contraseña: aviso rojo,
/// clave nueva visible, generador y "He guardado la clave".
pub fn key_change_gate(ui: &mut egui::Ui, t: &Tokens, new_key: &mut String, bytes: usize, saved: &mut bool, pwd: bool) -> bool {
    w::banner(ui, t, t.danger, ic::WARNING, &tr!(if pwd { "hf-pwd-change-title" } else { "hf-key-change-title" }), &tr!(if pwd { "hf-pwd-change-body" } else { "hf-key-change-body" }), |_| {});
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!(if pwd { "hf-new-pwd" } else { "hf-new-key" })).color(t.muted));
        ui.add(egui::TextEdit::singleline(new_key).font(egui::TextStyle::Monospace).desired_width(bytes as f32 * 19.0 + 20.0));
        if ui.button(format!("{}  {}", ic::SPARKLE, tr!("hf-keygen"))).on_hover_text(tr!("hf-keygen-tip")).clicked() {
            *new_key = random_hex(bytes);
            *saved = false;
        }
        if ui.small_button(ic::COPY).on_hover_text(tr!("copy-hex")).clicked() {
            ui.ctx().copy_text(new_key.clone());
        }
    });
    let valid = crate::hf::unhex(new_key).is_some_and(|b| b.len() == bytes);
    if !valid {
        ui.label(RichText::new(tr!("hf-key-len", n = bytes)).small().color(t.danger));
    }
    ui.checkbox(saved, RichText::new(tr!(if pwd { "hf-pwd-saved" } else { "hf-key-saved" })).strong().color(t.danger));
    valid && *saved
}

/// Clave aleatoria a partir del reloj y la dirección de pila (no criptográfica
/// en sentido estricto, pero suficiente para no reutilizar claves de ejemplo).
pub fn random_hex(bytes: usize) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = Vec::with_capacity(bytes);
    while out.len() < bytes {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_usize(out.len());
        out.extend_from_slice(&h.finish().to_le_bytes());
    }
    out.truncate(bytes);
    crate::hf::hex(&out)
}

/// Campo de clave manual (sin persistir) con su tipo.
pub fn key_field(ui: &mut egui::Ui, t: &Tokens, label: &str, key: &mut String, bytes: &[usize]) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(t.muted));
        ui.add(egui::TextEdit::singleline(key).font(egui::TextStyle::Monospace).hint_text(tr!("hf-key-hint", n = bytes.iter().map(|b| b.to_string()).collect::<Vec<_>>().join("/"))).desired_width(330.0));
    });
    let ok = key.trim().is_empty() || crate::hf::unhex(key).is_some_and(|b| bytes.contains(&b.len()));
    if !ok {
        ui.label(RichText::new(tr!("hf-key-len", n = bytes[0])).small().color(t.danger));
    }
    ok
}

/// Contenido pendiente de guardar mientras el diálogo está abierto.
pub type SaveContent = Box<dyn Fn(&str) -> Result<Vec<u8>, String>>;

/// Guarda bytes/texto con un diálogo nativo no bloqueante (`crate::filedlg`)
/// y lo añade a la biblioteca. El resultado se recoge en [`poll_dialogs`].
pub fn save_file(app: &mut App, ctx: &egui::Context, default_name: &str, filters: &[(&str, &str)], content: impl Fn(&str) -> Result<Vec<u8>, String> + 'static) {
    let mut dlg = rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()).set_file_name(default_name);
    for (name, ext) in filters {
        dlg = dlg.add_filter(*name, &[*ext]);
    }
    if app.hf.dlg.open(ctx, "save", crate::filedlg::Pick::Save, dlg) {
        app.hf.pending_save = Some(Box::new(content));
    }
}

/// Abre un selector de fichero no bloqueante con el identificador `id`.
pub fn open_file(app: &mut App, ctx: &egui::Context, id: &str, exts: &[&str]) {
    let dlg = rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()).add_filter("Dump", exts); // i18n-ok: filtro
    app.hf.dlg.open(ctx, id, crate::filedlg::Pick::Open, dlg);
}

/// Recoge los diálogos que hayan terminado. Cancelar no hace nada.
pub fn poll_dialogs(app: &mut App) {
    if let Some(paths) = app.hf.dlg.take("save") {
        let content = app.hf.pending_save.take();
        if let (Some(p), Some(content)) = (paths.into_iter().next(), content) {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            match content(&ext).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) {
                Ok(_) => {
                    if let Some(e) = crate::library::inspect(&p) {
                        app.dumps.lib.add(e);
                        app.dumps.lib.save();
                    }
                    app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok);
                }
                Err(e) => app.toast(e, ToastKind::Error),
            }
        }
    }
    for id in ["mf-open", "mf-save", "mfu-open"] {
        if let Some(paths) = app.hf.dlg.take(id) {
            let paths: Vec<std::path::PathBuf> = paths;
            let r = match id {
                "mf-open" => super::mfc::apply_open(&mut app.hf, &paths),
                "mf-save" => super::mfc::apply_save(&mut app.hf, &paths),
                _ => super::mfu::apply_open(&mut app.hf, &paths),
            };
            match r {
                Ok(Some(p)) => {
                    if id == "mf-save" {
                        if let Some(e) = crate::library::inspect(&p) {
                            app.dumps.lib.add(e);
                            app.dumps.lib.save();
                        }
                        app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok);
                    }
                }
                Ok(None) => {}
                Err(e) => app.toast(e, ToastKind::Error),
            }
        }
    }
}

/// Fichero temporal en la carpeta de volcados para pasárselo al cliente.
pub fn temp_file(name: &str, data: &[u8]) -> Option<std::path::PathBuf> {
    let p = crate::platform::dumps_dir().join(name);
    std::fs::write(&p, data).ok()?;
    Some(p)
}

/// Nota de compatibilidad con Flipper Zero para el selector de exportación.
pub fn flipper_note(ui: &mut egui::Ui, t: &Tokens, f: crate::hf::Flipper) {
    let k = match f {
        crate::hf::Flipper::Full => "hf-flipper-full",
        crate::hf::Flipper::InfoOnly => "hf-flipper-info",
        crate::hf::Flipper::None => "hf-flipper-none",
    };
    ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!(k))).small().color(t.muted));
}

/// Resultado de la última relectura de verificación de una familia.
pub fn verify_card_for(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    super::verify_card(app, ui, prefix);
}
