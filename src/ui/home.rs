//! Inicio orientado a tareas: "Pon una tarjeta en la Proxmark" y un solo
//! botón que identifica en las dos frecuencias (LF y luego HF), y lleva al
//! panel de la familia con los pasos siguientes: leer, clonar, emular, guardar.

use super::widgets as w;
use super::{App, Job, Section};
use crate::icons as ic;
use crate::theme::blend;
use crate::tr;
use eframe::egui::{self, RichText};

/// En qué punto está la identificación de las dos frecuencias.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Lf,
    Hf,
    Done,
}

#[derive(Default)]
pub struct HomeState {
    pub stage: Stage,
}

/// Siguiente paso de la identificación (lógica pura, probada aparte).
pub fn next_stage(stage: Stage, lf_searching: bool, hf_searching: bool, busy: bool) -> Option<Stage> {
    match stage {
        Stage::Lf if !lf_searching && !busy => Some(Stage::Hf),
        Stage::Hf if !hf_searching && !busy => Some(Stage::Done),
        _ => None,
    }
}

/// Avanza la identificación LF → HF (cada fotograma, desde la lógica).
pub fn tick(app: &mut App) {
    let Some(next) = next_stage(app.home.stage, app.lf.searching, app.hf.searching, app.busy()) else { return };
    app.home.stage = next;
    if next == Stage::Done {
        app.tut_event(crate::tutorial::Event::HomeIdentified);
    }
    if next == Stage::Hf {
        if app.connected() {
            app.hf.searching = true;
            app.run("hf search", Job::HfSearch);
        } else {
            app.home.stage = Stage::Done;
        }
    }
}

fn start(app: &mut App) {
    app.lf.search = None;
    app.hf.search = None;
    app.lf.searching = true;
    app.home.stage = Stage::Lf;
    app.run("lf search", Job::LfSearch);
}

/// Una tarjeta encontrada: banda, nombre, identificador y a dónde llevan sus pasos.
struct Found {
    band: Section,
    name: String,
    id: Option<String>,
    mfc: bool,
}

fn found(app: &App) -> Vec<Found> {
    let mut v = Vec::new();
    if let Some(s) = &app.lf.search
        && !s.tags.is_empty()
    {
        let t = &s.tags[0];
        v.push(Found { band: Section::Lf, name: crate::parse::lf::friendly_lf_kind(&t.kind), id: t.id.clone(), mfc: false });
    }
    if let Some(s) = &app.hf.search
        && !s.none_found
        && (s.uid.is_some() || !s.types.is_empty())
    {
        let name = s.types.first().cloned().unwrap_or_else(|| tr!("home-hf-card"));
        v.push(Found { band: Section::Hf, name, id: s.uid.clone(), mfc: s.is_mifare_classic() });
    }
    v
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.add_space(8.0);
    ui.label(RichText::new(tr!("home-title")).size(30.0).family(t.heading_family()).strong().color(t.text));
    ui.add_space(4.0);
    ui.label(RichText::new(tr!("home-sub")).size(15.0).color(t.muted));
    ui.add_space(18.0);
    let running = matches!(app.home.stage, Stage::Lf | Stage::Hf);
    let can = app.connected() && !app.busy();
    ui.horizontal(|ui| {
        let label = format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("home-identify"));
        let b = egui::Button::new(RichText::new(label).size(18.0).strong().color(t.on_accent)).fill(t.accent).min_size(egui::vec2(280.0, 52.0)).corner_radius(t.small_radius());
        let why = if !app.connected() { tr!("hf-need-device") } else { tr!("hf-busy") };
        let r = ui.add_enabled(can, b).on_hover_text("lf search + hf search").on_disabled_hover_text(why);
        if app.tut_click(crate::tutorial::Target::HomeIdentify, r) {
            start(app);
        }
        ui.add_space(12.0);
        if running {
            ui.spinner();
            ui.label(RichText::new(if app.home.stage == Stage::Lf { tr!("home-searching-lf") } else { tr!("home-searching-hf") }).color(t.text));
        } else if !app.connected() {
            ui.vertical(|ui| {
                ui.label(RichText::new(tr!("home-no-device")).color(t.muted));
                if app.settings.backend != crate::session::Backend::Mock && ui.button(tr!("tut-practice-demo")).clicked() {
                    app.practice_demo();
                }
            });
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new(tr!("home-antennas")).small().color(t.muted));
    ui.add_space(20.0);
    if app.home.stage == Stage::Done {
        results(app, ui);
        ui.add_space(20.0);
    }
    favourites(app, ui);
    ui.add_space(20.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr!("home-more")).color(t.muted));
        for (s, key) in [(Section::Dumps, "home-go-dumps"), (Section::Simulate, "home-go-sim"), (Section::Device, "home-go-device"), (Section::Learn, "home-go-learn")] {
            if ui.link(tr!(key)).clicked() {
                app.set_section(s);
            }
        }
    });
}

fn results(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let list = found(app);
    if list.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr!("home-none")).size(16.0).strong().color(t.text));
            ui.label(RichText::new(tr!("home-none-tips")).color(t.muted));
        });
        return;
    }
    for f in list {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let band = if f.band == Section::Lf { tr!("home-band-lf") } else { tr!("home-band-hf") };
                egui::Frame::new().fill(blend(t.surface, t.accent, 0.16)).corner_radius(t.small_radius()).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.label(RichText::new(band).small().strong().color(t.accent));
                });
                ui.label(RichText::new(&f.name).size(17.0).strong().color(t.text));
                if let Some(id) = &f.id {
                    ui.label(RichText::new(id).monospace().color(t.hex_uid));
                }
            });
            ui.add_space(8.0);
            // Pasos siguientes, en orden: cada uno lleva al sitio donde se hace.
            ui.horizontal_wrapped(|ui| {
                let steps = [("home-step-read", "home-step-read-tip"), ("home-step-clone", "home-step-clone-tip"), ("home-step-emulate", "home-step-emulate-tip"), ("home-step-save", "home-step-save-tip")];
                for (i, (k, tip)) in steps.iter().enumerate() {
                    if i > 0 {
                        ui.label(RichText::new(ic::ARROW_RIGHT).color(t.muted));
                    }
                    let r = if i == 0 { w::primary(ui, &t, &tr!(k), true) } else { ui.button(tr!(k)) };
                    if r.on_hover_text(tr!(tip)).clicked() {
                        go(app, &f, i);
                    }
                }
            });
        });
        ui.add_space(10.0);
    }
}

/// Lleva al panel de la familia (leer y clonar), a Simular o a Volcados.
fn go(app: &mut App, f: &Found, step: usize) {
    match (step, f.band) {
        (2, Section::Hf) => {
            if let Some(s) = app.hf.search.clone() {
                app.sim.prefill_from_hf(&s);
            }
            app.set_section(Section::Simulate);
        }
        (2, _) => app.set_section(Section::Simulate),
        (3, _) => app.set_section(Section::Dumps),
        (_, Section::Lf) => {
            if let Some((p, _)) = app.lf.hit.clone() {
                app.lf.proto = Some(p);
            }
            app.set_section(Section::Lf);
        }
        _ => {
            if f.mfc {
                app.hf.family = Some("hf mf".into());
                app.hf.mfc.e2e_editor = step == 1;
            }
            app.set_section(Section::Hf);
        }
    }
}

/// Accesos rápidos a los volcados favoritos (o los más recientes si no hay).
fn favourites(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let mut picks: Vec<(std::path::PathBuf, String, bool)> = app.dumps.lib.entries.iter().filter(|e| e.fav).map(|e| (e.path.clone(), crate::library::display_name(e), true)).collect();
    if picks.is_empty() {
        let mut recent: Vec<&crate::library::Entry> = app.dumps.lib.entries.iter().collect();
        recent.sort_by_key(|e| std::cmp::Reverse(e.created));
        picks = recent.into_iter().take(4).map(|e| (e.path.clone(), crate::library::display_name(e), false)).collect();
    }
    if picks.is_empty() {
        return;
    }
    let favs = picks[0].2;
    ui.label(RichText::new(if favs { tr!("home-favs") } else { tr!("home-recent") }).strong().color(t.text));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (p, name, fav) in picks.into_iter().take(8) {
            let txt = if fav { format!("{}  {name}", ic::STAR) } else { name };
            if ui.button(txt).on_hover_text(tr!("home-open-dump")).clicked() {
                super::dumps::open_in_editor(app, &p, false);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identify_runs_lf_then_hf() {
        assert_eq!(next_stage(Stage::Idle, false, false, false), None);
        assert_eq!(next_stage(Stage::Lf, true, false, true), None);
        assert_eq!(next_stage(Stage::Lf, false, false, false), Some(Stage::Hf));
        assert_eq!(next_stage(Stage::Hf, false, true, true), None);
        assert_eq!(next_stage(Stage::Hf, false, false, false), Some(Stage::Done));
        assert_eq!(next_stage(Stage::Done, false, false, false), None);
    }
}
