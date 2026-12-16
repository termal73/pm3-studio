//! Panel contextual de acciones tras "Identificar": todas las órdenes de la
//! familia detectada agrupadas por intención (Claves, Leer, Escribir, Emular,
//! Escuchar, Cálculo y Exportar), en una vista lista + detalle. Cada orden
//! abre su formulario ya rellenado con lo que se sabe de la tarjeta (UID,
//! tamaño, claves encontradas o la clave escrita arriba) y conserva sus
//! confirmaciones (escritura, IRREVERSIBLE, "He guardado la clave").
//!
//! Lo usan HF (prefijos `hf …`, `emv`, `magic`) y LF (prefijos `lf …`, con
//! los valores decodificados por `lf search` como relleno):
//! `context::panel(app, ui, prefix, export)`; `export` pinta la pestaña
//! Exportar (o `None` si la familia no exporta nada propio).

use std::collections::HashMap;

use eframe::egui::{self, RichText};

use super::hf::view;
use crate::hf::actions::{Kind, in_family, panel_actions};
use crate::tr;
use crate::ui::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Intent {
    Keys,
    Read,
    Write,
    Emulate,
    Sniff,
    Tools,
    Export,
}

impl Intent {
    pub const ALL: [Intent; 7] = [Intent::Keys, Intent::Read, Intent::Write, Intent::Emulate, Intent::Sniff, Intent::Tools, Intent::Export];

    pub fn key(self) -> &'static str {
        match self {
            Intent::Keys => "hf-int-keys",
            Intent::Read => "hf-int-read",
            Intent::Write => "hf-int-write",
            Intent::Emulate => "hf-int-emulate",
            Intent::Sniff => "hf-int-sniff",
            Intent::Tools => "hf-int-tools",
            Intent::Export => "hf-int-export",
        }
    }

    pub fn of(kind: Kind) -> Intent {
        match kind {
            Kind::Attack => Intent::Keys,
            Kind::Read => Intent::Read,
            Kind::Write | Kind::Key | Kind::Irreversible => Intent::Write,
            Kind::Emulator | Kind::Sim => Intent::Emulate,
            Kind::Sniff => Intent::Sniff,
            Kind::Offline => Intent::Tools,
        }
    }
}

/// Selección del panel por familia: pestaña y orden abierta.
#[derive(Default)]
pub struct CtxState {
    pub sel: HashMap<String, (Intent, Option<String>)>,
    /// Clave escrita a mano para rellenar formularios (no se guarda en disco).
    pub key: String,
}

/// Órdenes de la familia agrupadas por intención, en el orden de `Intent::ALL`.
pub fn grouped(app: &App, prefix: &str) -> Vec<(Intent, Vec<(String, Kind)>)> {
    let mut out: Vec<(Intent, Vec<(String, Kind)>)> = Vec::new();
    for (n, k) in panel_actions(&app.catalog, prefix) {
        if prefix == "emv" && crate::hf::emv::hidden_from_panel(&n) {
            continue;
        }
        if prefix == "hf mfdes" && app.hf.fam.des.as_ref().is_some_and(|i| i.version.product() == crate::hf::desfire::Product::Light) && crate::hf::desfire::hidden_on_light(&n) {
            continue;
        }
        let i = Intent::of(k);
        match out.iter_mut().find(|g| g.0 == i) {
            Some(g) => g.1.push((n, k)),
            None => out.push((i, vec![(n, k)])),
        }
    }
    out.sort_by_key(|g| Intent::ALL.iter().position(|x| *x == g.0));
    out
}

/// UID de la tarjeta identificada (familia actual) si se conoce.
pub fn card_uid(app: &App, prefix: &str) -> Option<String> {
    let from_mfc = (prefix == "hf mf" || prefix == "magic").then(|| app.hf.mfc.info.as_ref().and_then(|i| i.uid.clone())).flatten();
    let from_mfu = (prefix == "hf mfu").then(|| app.hf.mfu.info.as_ref().and_then(|i| i.uid.clone())).flatten();
    from_mfc.or(from_mfu).or_else(|| app.hf.search.as_ref().and_then(|s| s.uid.clone())).map(|u| u.replace(' ', ""))
}

/// Claves conocidas: escrita arriba, recuperadas por autopwn o leídas por info.
pub fn known_keys(app: &App) -> Vec<String> {
    let mut v = Vec::new();
    let manual = app.hf.ctx.key.trim().replace(' ', "");
    if !manual.is_empty() {
        v.push(manual);
    }
    v.extend(app.hf.autopwn.keys.values().cloned());
    if let Some(i) = &app.hf.mfc.info {
        v.extend(i.keys.iter().map(|(_, k)| k.clone()));
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|k| seen.insert(k.clone()));
    v
}

/// Rellena UID y clave en los campos vacíos que los aceptan.
pub fn prefill(app: &App, cmd: &crate::commands::Command, st: &mut crate::commands::FormState) {
    // LF: los campos leídos por `lf search` rellenan las opciones con el mismo
    // nombre (`--fc`, `--cn`, `--raw`…) de las órdenes de ese protocolo.
    if cmd.name.starts_with("lf ")
        && let Some((p, d)) = &app.lf.hit
        && in_family(&cmd.name, p)
    {
        let flags: std::collections::HashMap<&str, &str> = crate::lf::by_prefix(p).map(|q| q.fields().iter().map(|f| (f.flag, f.id)).collect()).unwrap_or_default();
        for (i, o) in cmd.options.iter().enumerate() {
            let Some(long) = o.long.as_deref() else { continue };
            let id = flags.get(long).copied().unwrap_or(long.trim_start_matches('-'));
            if let Some(v) = d.values.get(id).filter(|v| !v.is_empty())
                && o.placeholder.is_some()
                && st.values.get(i).is_some_and(|x| x.is_empty())
            {
                st.values[i] = v.clone();
            }
        }
        return;
    }
    let uid = card_uid(app, crate::hf::subtree(&cmd.name).as_deref().unwrap_or(""));
    // Los ataques de diccionario y autopwn prueban sus propias listas: una
    // clave rellenada cambiaría su comportamiento, así que no se toca.
    let last = cmd.name.rsplit(' ').next().unwrap_or("");
    let dict = matches!(last, "chk" | "fchk" | "cchk" | "autopwn") || last.contains("brute");
    let key = if dict { None } else { known_keys(app).into_iter().next() };
    for (i, o) in cmd.options.iter().enumerate() {
        if o.placeholder.is_none() || !st.values.get(i).is_some_and(|v| v.is_empty()) {
            continue;
        }
        let long = o.long.as_deref().unwrap_or("");
        let fill = match long {
            "--uid" => uid.clone().filter(|u| o.hex_len.as_ref().is_none_or(|h| h.accepts(u.len() / 2))),
            "--key" => key.clone().filter(|k| o.hex_len.as_ref().is_none_or(|h| h.accepts(k.len() / 2))),
            _ => None,
        };
        if let Some(v) = fill {
            st.values[i] = v;
        }
    }
}

/// Rellena los ficheros de volcado/claves de las órdenes que cargan un volcado
/// con el volcado actual de la misma familia (y el tamaño MIFARE Classic).
pub fn prefill_dump(app: &mut App, cmd: &crate::commands::Command, st: &mut crate::commands::FormState) {
    app.dump_fill.remove(&cmd.name);
    let Some(d) = app.recent.best_for(&cmd.name).cloned() else { return };
    let f = crate::dumpctx::fill_for(cmd, &d);
    let mut any = false;
    for (i, v) in f.values {
        if st.values.get(i).is_some_and(|x| x.is_empty()) {
            st.values[i] = v;
            st.checked[i] = true;
            any = true;
        }
    }
    if !any {
        return;
    }
    if let Some(flag) = f.size_flag {
        for (i, o) in cmd.options.iter().enumerate() {
            if let Some(l) = o.long.as_deref().filter(|l| SIZE_FLAGS.contains(l)) {
                st.checked[i] = l == flag;
            }
        }
    }
    app.dump_fill.insert(cmd.name.clone(), d);
}

const SIZE_FLAGS: [&str; 5] = ["--mini", "--1k", "--1k+", "--2k", "--4k"];

/// "hace 2 min" a partir de un instante del reloj del sistema.
pub fn ago(at: std::time::SystemTime) -> String {
    let s = at.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    if s < 60 {
        tr!("ago-now")
    } else if s < 3600 {
        tr!("ago-min", n = s / 60)
    } else if s < 86400 {
        tr!("ago-h", n = s / 3600)
    } else {
        tr!("days-ago", n = s / 86400)
    }
}

/// Nota bajo el formulario cuando un fichero viene del volcado actual: nombre,
/// cuándo se leyó y de qué UID, aviso si no es la tarjeta presente y "Quitar".
pub fn dump_note(app: &mut App, ui: &mut egui::Ui, cmd: &crate::commands::Command, st: &mut crate::commands::FormState) {
    let Some(d) = app.dump_fill.get(&cmd.name).cloned() else { return };
    let stem = d.path.with_extension("");
    let idx: Vec<usize> = st.values.iter().enumerate().filter(|(_, v)| !v.is_empty() && {
        let p = std::path::Path::new(v.as_str());
        p.with_extension("") == stem || crate::dumpctx::key_file(&d.path).is_some_and(|k| k == p)
    }).map(|(i, _)| i).collect();
    if idx.is_empty() {
        return;
    }
    let t = app.t.clone();
    let file = d.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let current = card_uid(app, crate::hf::subtree(&cmd.name).as_deref().unwrap_or(""));
    let mismatch = matches!((&current, &d.uid), (Some(c), Some(u)) if !c.eq_ignore_ascii_case(u));
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::icons::FILE).color(t.muted));
        ui.label(RichText::new(&file).monospace().small().color(t.text)).on_hover_text(d.path.display().to_string());
        let when = ago(d.at);
        let note = match &d.uid {
            Some(u) => tr!("dump-fill-note-uid", when = when, uid = u.as_str()),
            None => tr!("dump-fill-note", when = when),
        };
        ui.label(RichText::new(note).small().color(t.muted));
        if ui.small_button(tr!("dump-fill-clear")).on_hover_text(tr!("dump-fill-clear-tip")).clicked() {
            for i in &idx {
                st.values[*i].clear();
            }
            app.dump_fill.remove(&cmd.name);
        }
    });
    if mismatch {
        ui.label(RichText::new(format!("{}  {}", crate::icons::WARNING, tr!("dump-fill-mismatch", uid = current.unwrap_or_default()))).small().color(t.warning));
    }
}

/// Pinta el panel. `export` dibuja la pestaña Exportar de la familia.
pub fn panel(app: &mut App, ui: &mut egui::Ui, prefix: &str, export: Option<fn(&mut App, &mut egui::Ui)>) {
    let t = app.t.clone();
    let mut groups = grouped(app, prefix);
    if export.is_some() {
        groups.push((Intent::Export, Vec::new()));
    }
    if groups.is_empty() {
        return;
    }
    let (mut tab, mut open) = app.hf.ctx.sel.get(prefix).cloned().unwrap_or((groups[0].0, None));
    if !groups.iter().any(|g| g.0 == tab) {
        tab = groups[0].0;
        open = None;
    }
    if std::mem::take(&mut app.hf.e2e_focus) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let lf = prefix.starts_with("lf ");
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("hf-ctx-title")).size(16.0).strong().color(t.text));
            ui.add_space(12.0);
            for (i, items) in &groups {
                // En LF los ataques son pruebas de lectores (`brute`), no recuperación de claves.
                let name = if lf && *i == Intent::Keys { tr!("lf-int-reader") } else { tr!(i.key()) };
                let label = if items.is_empty() { name } else { format!("{name}  {}", items.len()) };
                if ui.selectable_label(tab == *i, label).clicked() && tab != *i {
                    tab = *i;
                    open = None;
                }
            }
        });
        let uid = card_uid(app, prefix);
        // LF: la ficha de arriba ya muestra lo leído y no hay claves de sector.
        ui.horizontal(|ui| {
            if !lf {
                ui.label(RichText::new("UID").small().color(t.muted)); // i18n-ok: término técnico
                ui.label(RichText::new(uid.as_deref().unwrap_or("-")).monospace().color(t.text));
                ui.add_space(16.0);
                ui.label(RichText::new(tr!("hf-ctx-key")).small().color(t.muted));
                ui.add(egui::TextEdit::singleline(&mut app.hf.ctx.key).font(egui::TextStyle::Monospace).hint_text(tr!("hf-ctx-key-hint")).desired_width(200.0));
                let n = known_keys(app).len();
                if n > 0 {
                    ui.label(RichText::new(tr!("hf-ctx-keys-known", n = n)).small().color(t.secondary));
                }
            }
            if ui.small_button(tr!("hf-ctx-refill")).on_hover_text(tr!("hf-ctx-refill-tip")).clicked() {
                let names: Vec<String> = app.hf.forms.keys().filter(|k| in_family(k, prefix)).cloned().collect();
                for k in names {
                    app.hf.forms.remove(&k);
                }
            }
        });
        ui.separator();
        if tab == Intent::Export {
            if let Some(f) = export {
                f(app, ui);
            }
            return;
        }
        let items = groups.iter().find(|g| g.0 == tab).map(|g| g.1.clone()).unwrap_or_default();
        if tab == Intent::Keys {
            ui.label(RichText::new(tr!("hf-attack-note")).small().color(t.muted));
        }
        let open_name = open.clone().filter(|o| items.iter().any(|(n, _)| n == o)).or_else(|| items.first().map(|x| x.0.clone()));
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(210.0);
                {
                    for (n, k) in &items {
                        let short = n.strip_prefix(&format!("{} ", if prefix == "magic" { "hf mf" } else { prefix })).unwrap_or(n);
                        let col = match k {
                            Kind::Irreversible | Kind::Key => t.danger,
                            Kind::Write => t.warning,
                            _ => t.text,
                        };
                        let sel = open_name.as_deref() == Some(n.as_str());
                        if ui.selectable_label(sel, RichText::new(short).monospace().color(col)).clicked() {
                            open = Some(n.clone());
                        }
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                let Some(n) = open_name.clone() else { return };
                let Some(cmd) = app.catalog.get(&n).cloned() else { return };
                ui.label(RichText::new(&n).monospace().strong().color(t.text));
                // Primera frase de la ayuda del cliente (en inglés, tal cual).
                let first = cmd.description.lines().next().unwrap_or("");
                let desc = first.split_inclusive(". ").next().unwrap_or(first).trim().to_string();
                if !desc.is_empty() {
                    ui.label(RichText::new(desc).color(t.muted));
                }
                ui.add_space(6.0);
                let k = items.iter().find(|x| x.0 == n).map(|x| x.1).unwrap_or(Kind::Read);
                view::form_body(app, ui, &cmd, k);
                if k == Kind::Sniff {
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr!("hf-sniff-hint")).small().color(t.muted));
                    view::trace_row(app, ui, crate::hf::def(prefix).and_then(|d| d.trace));
                }
            });
        });
    });
    app.hf.ctx.sel.insert(prefix.to_string(), (tab, open));
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents_cover_every_kind() {
        for k in [Kind::Read, Kind::Write, Kind::Key, Kind::Irreversible, Kind::Emulator, Kind::Sim, Kind::Sniff, Kind::Attack, Kind::Offline] {
            assert!(Intent::ALL.contains(&Intent::of(k)));
        }
        assert_eq!(Intent::of(Kind::Attack), Intent::Keys);
        assert_eq!(Intent::of(Kind::Key), Intent::Write);
    }
}
