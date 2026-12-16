//! Acciones contextuales tras "Auto-detectar": la etiqueta identificada y
//! todo lo que se puede hacer con ella, agrupado por intención (Leer,
//! Escribir/Clonar, Emular, Probar lector, Exportar). Cada acción abre su
//! formulario ya relleno con los campos leídos. Misma forma que el panel
//! contextual de HF (`ContextActions { groups }`) para unificarlos al fusionar.

use super::super::widgets as w;
use super::super::{App, Job};
use super::allcmds::Intent;
use super::proto::{self, Tab, Target};
use crate::icons as ic;
use crate::lf::{Decoded, LfProtocol};
use crate::tr;
use eframe::egui::{self, RichText};

/// Qué hace una acción al pulsarla.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Abre el panel del protocolo en una pestaña (con el destino de clonado).
    Open { prefix: String, tab: Tab, target: Option<Target> },
    /// Lanza una orden de lectura sin confirmación.
    Run { line: String, prefix: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CtxAction {
    pub label: String,
    pub command: String,
    pub effect: Effect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionGroup {
    pub intent: Intent,
    pub actions: Vec<CtxAction>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextActions {
    pub groups: Vec<ActionGroup>,
}

impl ContextActions {
    fn push(&mut self, intent: Intent, a: CtxAction) {
        match self.groups.iter_mut().find(|g| g.intent == intent) {
            Some(g) => g.actions.push(a),
            None => self.groups.push(ActionGroup { intent, actions: vec![a] }),
        }
    }
}

/// Acciones para el protocolo identificado (y el chip, si `lf search` lo vio).
pub fn build(app: &App, p: &dyn LfProtocol, d: &Decoded, chipset: Option<&str>) -> ContextActions {
    let prefix = p.prefix().to_string();
    let open = |tab: Tab, target: Option<Target>| Effect::Open { prefix: prefix.clone(), tab, target };
    let mut c = ContextActions::default();
    let has = |last: &str| app.catalog.get(&format!("{prefix} {last}")).is_some();
    c.push(Intent::Read, CtxAction { label: tr!("lf-ctx-read"), command: format!("{prefix} reader"), effect: Effect::Run { line: format!("{prefix} reader"), prefix: prefix.clone() } });
    if chipset.is_some_and(|c| c.to_lowercase().contains("t55")) {
        c.push(Intent::Read, CtxAction { label: tr!("lf-ctx-t55-dump"), command: "lf t55xx dump".into(), effect: Effect::Open { prefix: "lf t55xx".into(), tab: Tab::Read, target: None } });
    }
    if has("clone") && !p.fields().is_empty() {
        for t in proto::targets(app, p) {
            let args = p.args(&d.values);
            let cmd = format!("{prefix} clone {args} {}", t.flag()).trim().to_string();
            c.push(Intent::Write, CtxAction { label: tr!("lf-ctx-clone", target = t.label()), command: cmd, effect: open(Tab::Clone, Some(t)) });
        }
    }
    if has("sim") && !p.fields().is_empty() {
        c.push(Intent::Emulate, CtxAction { label: tr!("lf-ctx-sim"), command: format!("{prefix} sim {}", p.sim_args(&d.values)).trim().to_string(), effect: open(Tab::Emulate, None) });
    }
    if has("brute") {
        c.push(Intent::Reader, CtxAction { label: tr!("lf-ctx-brute"), command: format!("{prefix} brute"), effect: open(Tab::Reader, None) });
    }
    c.push(Intent::Tools, CtxAction { label: tr!("lf-ctx-batch"), command: format!("{prefix} reader"), effect: open(Tab::Batch, None) });
    if p.flipper().is_some() {
        c.push(Intent::Tools, CtxAction { label: tr!("lf-ctx-flipper"), command: String::new(), effect: open(Tab::Flipper, None) });
    }
    c.push(Intent::Tools, CtxAction { label: tr!("lf-ctx-all"), command: String::new(), effect: open(Tab::All, None) });
    c
}

fn group_title(i: Intent) -> String {
    match i {
        Intent::Read => tr!("lf-int-read"),
        Intent::Write => tr!("lf-ctx-g-write"),
        Intent::Emulate => tr!("lf-int-emulate"),
        Intent::Reader => tr!("lf-int-reader"),
        Intent::Tools => tr!("lf-ctx-g-export"),
    }
}

pub fn apply(app: &mut App, e: &Effect, d: &Decoded) {
    match e {
        Effect::Open { prefix, tab, target } => {
            if prefix != "lf t55xx" {
                app.lf.enc.insert(prefix.clone(), d.values.clone());
                app.lf.decoded.insert(prefix.clone(), d.clone());
            }
            if let Some(t) = target {
                app.lf.target.insert(prefix.clone(), *t);
                app.lf.clone_check.remove(prefix);
            }
            app.lf.tab.insert(prefix.clone(), *tab);
            app.lf.proto = Some(prefix.clone());
        }
        Effect::Run { line, prefix } => {
            app.lf.proto = Some(prefix.clone());
            app.lf.tab.insert(prefix.clone(), Tab::Read);
            app.lf.reading = Some(prefix.clone());
            app.run(line, Job::LfRead(prefix.clone()));
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(s) = app.lf.search.clone() else { return };
    let hit = app.lf.hit.clone().and_then(|(p, d)| crate::lf::by_prefix(&p).map(|q| (q, d)));
    let Some((p, d)) = hit else {
        let col = if s.tags.is_empty() { t.muted } else { t.success };
        w::banner(ui, &t, col, ic::WAVE_SINE, &s.summary_es(), &s.chipset.clone().map(|c| tr!("chipset", chip = c)).unwrap_or_default(), |_| {});
        if s.tags.is_empty() {
            ui.label(RichText::new(tr!("lf-search-none")).color(t.muted));
        }
        return;
    };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(p.name()).strong().color(t.text));
            ui.label(RichText::new(&d.id).monospace().size(18.0).color(t.text));
            if let Some(c) = &s.chipset {
                ui.label(RichText::new(tr!("chipset", chip = c.clone())).color(t.muted));
            }
        });
        let fields: Vec<String> = d.fields.iter().take(4).map(|(k, v)| format!("{} {v}", proto::label(k))).collect();
        if !fields.is_empty() {
            ui.label(RichText::new(fields.join("   ")).monospace().color(t.muted));
        }
        ui.add_space(8.0);
        let ctx = build(app, p, &d, s.chipset.as_deref());
        let mut clicked: Option<Effect> = None;
        egui::Grid::new("lfctx").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            for g in &ctx.groups {
                ui.label(RichText::new(group_title(g.intent)).color(t.muted));
                ui.horizontal_wrapped(|ui| {
                    for a in &g.actions {
                        let mut b = ui.add_enabled(app.connected() || !matches!(a.effect, Effect::Run { .. }), egui::Button::new(&a.label));
                        if !a.command.is_empty() {
                            b = b.on_hover_text(RichText::new(&a.command).monospace());
                        }
                        if b.clicked() {
                            clicked = Some(a.effect.clone());
                        }
                    }
                });
                ui.end_row();
            }
        });
        if let Some(e) = clicked {
            apply(app, &e, &d);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_follow_capabilities() {
        let p = crate::lf::by_prefix("lf hid").unwrap();
        let (out, _) = crate::lf::mock::respond("lf hid reader", "lf hid reader").unwrap();
        let d = p.parse(&crate::ansi::to_plain_lines(&out)).unwrap();
        let cat = crate::commands::Catalog::bundled();
        // Sin App: comprobamos la parte que depende solo del catálogo.
        assert!(cat.get("lf hid brute").is_some() && cat.get("lf hid clone").is_some());
        assert!(!d.values.is_empty());
        let line = proto::clone_line(p, &d.values, Target::Em4305);
        assert!(line.starts_with("lf hid clone ") && line.ends_with("--em"), "{line}");
    }
}
