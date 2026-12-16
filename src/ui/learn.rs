//! Aprender: tutorial práctico (panel guía no modal que resalta el control
//! real), explicaciones "¿Qué es esto?" de cada sección y glosario.

use super::widgets as w;
use super::{App, Section};
use crate::icons as ic;
use crate::theme::blend;
use crate::tr;
use crate::tutorial::{Event, GLOSSARY, LessonId, Target, Tutorial};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct LearnUi {
    pub query: String,
    /// "Ahora no": la oferta del primer arranque no vuelve en esta sesión.
    pub offer_hidden: bool,
    /// Rectángulos de los controles que el tutorial puede señalar (este fotograma).
    pub rects: std::collections::HashMap<Target, egui::Rect>,
    /// Estado anterior para detectar cambios (sección, paleta, familia, sector).
    pub prev: Option<(Section, bool, Option<String>, usize)>,
    /// Llevar la vista al glosario en el próximo fotograma.
    pub scroll_glossary: bool,
    /// El objetivo del paso está más abajo en la página (hay que desplazarse).
    pub below: bool,
}

impl App {
    /// Registra dónde está un control que el tutorial puede señalar.
    pub fn tut_mark(&mut self, target: Target, r: egui::Rect) {
        self.learn.rects.insert(target, r);
    }

    /// Registra el control y devuelve si se pulsó.
    pub fn tut_click(&mut self, target: Target, r: egui::Response) -> bool {
        self.tut_mark(target, r.rect);
        r.clicked()
    }

    /// Un evento real de la aplicación; puede hacer avanzar el tutorial.
    pub fn tut_event(&mut self, ev: Event) {
        if self.tut.on_event(ev, &mut self.settings.learn) && self.tut.finished.is_some() {
            self.settings.save();
        }
    }

    /// Eventos que se deducen comparando el estado con el fotograma anterior.
    pub fn tut_watch(&mut self) {
        let now = (self.section, self.palette.open, self.hf.family.clone(), self.hf.sel_sector);
        if let Some((sec, pal, fam, sector)) = self.learn.prev.clone() {
            if sec != now.0 {
                self.tut_event(Event::Section(now.0));
            }
            if !pal && now.1 {
                self.tut_event(Event::PaletteOpened);
            }
            if fam != now.2 && now.2.as_deref() == Some("hf mf") {
                self.tut_event(Event::MifareOpened);
            }
            if sector != now.3 {
                self.tut_event(Event::SectorPicked);
            }
        }
        // Pasos que ya se cumplen al llegar (equipo conectado y firmware leído).
        if self.tut.current().is_some_and(|s| s.goal == Event::VersionRead) && self.device.version.is_some() {
            self.tut_event(Event::VersionRead);
        }
        if self.tut.current().is_some_and(|s| s.goal == Event::MifareOpened) && self.section == Section::Hf && now.2.as_deref() == Some("hf mf") {
            self.tut_event(Event::MifareOpened);
        }
        self.learn.prev = Some(now);
    }

    /// Practicar sin hardware: cambia a modo demostración y reconecta.
    pub fn practice_demo(&mut self) {
        crate::tutorial::enter_demo(&mut self.settings.backend, &mut self.settings.learn);
        self.settings.save();
        self.restart_session();
    }

    pub fn leave_practice(&mut self) {
        if crate::tutorial::leave_demo(&mut self.settings.backend, &mut self.settings.learn) {
            self.settings.save();
            self.restart_session();
        }
    }
}

fn lesson_title(l: LessonId) -> String {
    tr!(&format!("tut-{}-title", l.key()))
}

/// Página Aprender: lecciones con su progreso y el glosario.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        w::header(ui, &t, &tr!("nav-learn"));
        ui.set_max_width(820.0);
        ui.label(RichText::new(tr!("learn-intro")).color(blend(t.muted, t.text, 0.3)));
        ui.add_space(4.0);
        let n_done = LessonId::ALL.iter().filter(|l| app.settings.learn.is_done(**l)).count();
        ui.label(RichText::new(tr!("learn-progress", done = n_done, total = LessonId::ALL.len())).small().color(t.muted));
        if app.settings.backend != crate::session::Backend::Mock && !app.connected() {
            ui.add_space(8.0);
            if ui.button(format!("{}  {}", ic::PLAY, tr!("tut-practice-demo"))).on_hover_text(tr!("tut-practice-demo-tip")).clicked() {
                app.practice_demo();
            }
        } else if app.settings.learn.restore_backend.is_some() && ui.button(tr!("tut-leave-demo")).clicked() {
            app.leave_practice();
        }
        ui.add_space(14.0);
        // Lecciones: lista con separadores, sin tarjetas por fila.
        for (i, l) in LessonId::ALL.into_iter().enumerate() {
            let done = app.settings.learn.is_done(l);
            let current = app.tut.lesson == Some(l);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}", i + 1)).monospace().size(15.0).color(if done { t.success } else { t.muted }));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 150.0).max(200.0));
                    ui.label(RichText::new(lesson_title(l)).strong().color(t.text));
                    ui.label(RichText::new(tr!(&format!("tut-{}-desc", l.key()))).color(t.muted));
                    let status = if current {
                        tr!("tut-status-current", n = app.tut.step + 1, total = l.steps().len())
                    } else if done {
                        tr!("tut-status-done")
                    } else {
                        tr!("tut-status-steps", n = l.steps().len())
                    };
                    ui.label(RichText::new(status).small().color(if done { t.success } else { t.muted }));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if current { tr!("tut-restart") } else if done { tr!("tut-repeat") } else { tr!("tut-start") };
                    let first_pending = !done && LessonId::ALL.iter().find(|x| !app.settings.learn.is_done(**x)) == Some(&l);
                    let clicked = if first_pending && !current { w::primary(ui, &t, &label, true).clicked() } else { ui.button(label).clicked() };
                    if clicked {
                        app.tut.start(l);
                    }
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
        }
        if n_done > 0 && ui.small_button(tr!("tut-reset")).clicked() {
            app.settings.learn.done.clear();
            app.settings.save();
        }
        ui.add_space(24.0);
        if std::mem::take(&mut app.learn.scroll_glossary) {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
        glossary(app, ui);
    });
}

/// Glosario con búsqueda (término o definición, sin distinguir mayúsculas).
fn glossary(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    w::subheading(ui, &t, &tr!("gl-title"));
    ui.add(egui::TextEdit::singleline(&mut app.learn.query).hint_text(tr!("gl-search")).desired_width(320.0));
    ui.add_space(10.0);
    let q = app.learn.query.trim().to_lowercase();
    let mut shown = 0;
    egui::Grid::new("glossary").num_columns(2).spacing([24.0, 10.0]).min_col_width(150.0).show(ui, |ui| {
        for g in GLOSSARY {
            let term = tr!(&format!("gl-{g}-term"));
            let def = tr!(&format!("gl-{g}-def"));
            if !q.is_empty() && !term.to_lowercase().contains(&q) && !def.to_lowercase().contains(&q) {
                continue;
            }
            shown += 1;
            ui.label(RichText::new(term).strong().color(t.text));
            ui.add(egui::Label::new(RichText::new(def).color(blend(t.muted, t.text, 0.35))).wrap());
            ui.end_row();
        }
    });
    if shown == 0 {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("gl-none")).color(t.muted));
            if ui.small_button(tr!("gl-clear")).clicked() {
                app.learn.query.clear();
            }
        });
    }
}

/// Abre el glosario filtrado por un término.
pub fn open_term(app: &mut App, term: &str) {
    app.learn.query = tr!(&format!("gl-{term}-term"));
    app.learn.scroll_glossary = true;
    app.set_section(Section::Learn);
}

/// Bloque "¿Qué es esto?" bajo el título de una sección: plegable (se
/// recuerda) y oculto del todo si el usuario quitó la ayuda para principiantes.
pub fn intro(app: &mut App, ui: &mut egui::Ui, key: &str) {
    if app.settings.learn.hide_help {
        return;
    }
    let t = app.t.clone();
    let collapsed = app.settings.learn.collapsed.iter().any(|k| k == key);
    let caret = if collapsed { ic::CARET_RIGHT } else { ic::CARET_DOWN };
    let head = ui.add(egui::Label::new(RichText::new(format!("{caret}  {}", tr!("intro-what"))).small().color(t.muted)).sense(egui::Sense::click()));
    if head.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        if collapsed {
            app.settings.learn.collapsed.retain(|k| k != key);
        } else {
            app.settings.learn.collapsed.push(key.to_string());
        }
        app.settings.save();
    }
    if !collapsed {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(tr!(&format!("intro-{key}"))).color(blend(t.muted, t.text, 0.35))).wrap());
        let terms = crate::tutorial::intro_terms(key);
        if !terms.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(tr!("intro-terms")).small().color(t.muted));
                for term in terms {
                    if ui.link(RichText::new(tr!(&format!("gl-{term}-term"))).small().underline()).on_hover_text(tr!(&format!("gl-{term}-def"))).clicked() {
                        open_term(app, term);
                    }
                }
            });
        }
    }
    ui.add_space(14.0);
}

/// Panel guía (abajo a la derecha, no modal) y el resaltado del control.
pub fn coach(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let offer = !app.tut.active() && !app.settings.learn.offered && !app.learn.offer_hidden && app.section != Section::Setup;
    if !app.tut.active() && !offer {
        app.learn.rects.clear();
        return;
    }
    // Resaltado del objetivo; si no se ve en esta pantalla, el de su sección.
    let screen = ctx.content_rect();
    app.learn.below = false;
    if let Some(step) = app.tut.current().filter(|_| !app.tut.minimized) {
        let own = app.learn.rects.get(&step.target).copied();
        app.learn.below = own.is_some_and(|r| r.top() > screen.bottom() - 40.0);
        let r = own.filter(|r| screen.intersects(*r)).or_else(|| step.section.filter(|s| *s != app.section).and_then(|s| app.learn.rects.get(&Target::Nav(s)).copied()));
        if let Some(r) = r {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tut-hl")));
            p.rect_stroke(r.expand(3.0), t.small_radius(), egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
        }
    }
    app.learn.rects.clear();
    let frame = egui::Frame::new()
        .fill(t.raised)
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(t.small_radius())
        .inner_margin(egui::Margin::same(16))
        .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: egui::Color32::from_black_alpha(if t.kind == crate::theme::ThemeKind::Light { 28 } else { 90 }) });
    egui::Area::new(egui::Id::unique("tut-coach"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-24.0, -24.0))
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(340.0);
                if offer {
                    offer_body(app, ui);
                } else if let Some(l) = app.tut.finished {
                    finished_body(app, ui, l);
                } else {
                    step_body(app, ui);
                }
            });
        });
}

fn offer_body(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new(tr!("tut-offer-title")).size(16.0).strong().color(t.text));
    ui.add_space(4.0);
    ui.label(RichText::new(tr!("tut-offer-body")).color(blend(t.muted, t.text, 0.35)));
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if w::primary(ui, &t, &tr!("tut-offer-start"), true).clicked() {
            app.tut.start(LessonId::Intro);
            app.settings.learn.offered = true;
            app.settings.save();
        }
        if !app.connected() && app.settings.backend != crate::session::Backend::Mock && ui.button(tr!("tut-practice-demo")).on_hover_text(tr!("tut-practice-demo-tip")).clicked() {
            app.practice_demo();
            app.tut.start(LessonId::Intro);
            app.settings.learn.offered = true;
            app.settings.save();
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.small_button(tr!("tut-offer-later")).clicked() {
            app.learn.offer_hidden = true;
        }
        if ui.small_button(tr!("tut-offer-never")).on_hover_text(tr!("tut-offer-never-tip")).clicked() {
            app.settings.learn.offered = true;
            app.settings.save();
        }
    });
}

fn finished_body(app: &mut App, ui: &mut egui::Ui, l: LessonId) {
    let t = app.t.clone();
    ui.label(RichText::new(format!("{}  {}", ic::CHECK_CIRCLE, tr!("tut-done-title"))).size(16.0).strong().color(t.success));
    ui.add_space(4.0);
    ui.label(RichText::new(tr!(&format!("tut-{}-done", l.key()))).color(blend(t.muted, t.text, 0.35)));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if let Some(next) = Tutorial::next_lesson(l, &app.settings.learn) {
            if w::primary(ui, &t, &tr!("tut-next", title = lesson_title(next)), true).clicked() {
                app.tut.start(next);
            }
        } else if app.settings.learn.restore_backend.is_some() && ui.button(tr!("tut-leave-demo")).clicked() {
            app.leave_practice();
            app.tut.close();
        }
        if ui.button(tr!("close")).clicked() {
            app.tut.close();
        }
    });
}

fn step_body(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let (Some(l), Some(step)) = (app.tut.lesson, app.tut.current()) else { return };
    let n = l.steps().len();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("tut-step-of", lesson = lesson_title(l), n = app.tut.step + 1, total = n)).small().color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new(ic::X).color(t.muted)).frame(false)).on_hover_text(tr!("tut-exit")).clicked() {
                app.tut.close();
            }
            let (icon, tip) = if app.tut.minimized { (ic::CARET_UP, tr!("tut-expand")) } else { (ic::CARET_DOWN, tr!("tut-minimize")) };
            if ui.add(egui::Button::new(RichText::new(icon).color(t.muted)).frame(false)).on_hover_text(tip).clicked() {
                app.tut.minimized = !app.tut.minimized;
            }
        });
    });
    // Barra de progreso de la lección: segmentos por paso.
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 3.0), egui::Sense::hover());
    let seg = (r.width() - (n as f32 - 1.0) * 4.0) / n as f32;
    for i in 0..n {
        let x = r.left() + i as f32 * (seg + 4.0);
        let col = if i < app.tut.step { t.accent } else if i == app.tut.step { blend(t.accent, t.raised, 0.5) } else { blend(t.raised, t.text, 0.12) };
        ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, r.top()), egui::vec2(seg, 3.0)), 1.5, col);
    }
    if app.tut.minimized {
        ui.add_space(6.0);
        ui.label(RichText::new(tr!(&format!("tut-{}-{}-title", l.key(), app.tut.step + 1))).strong().color(t.text));
        return;
    }
    ui.add_space(10.0);
    ui.label(RichText::new(tr!(&format!("tut-{}-{}-title", l.key(), app.tut.step + 1))).size(16.0).strong().color(t.text));
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(tr!(&format!("tut-{}-{}-body", l.key(), app.tut.step + 1))).color(blend(t.muted, t.text, 0.35))).wrap());
    // Si el objetivo está en otra sección, se dice dónde.
    if let Some(s) = step.section
        && s != app.section
    {
        ui.add_space(6.0);
        ui.label(RichText::new(tr!("tut-go-to", section = tr!(s.key()))).small().color(t.accent));
    }
    if app.learn.below {
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{}  {}", ic::CARET_DOWN, tr!("tut-below"))).small().color(t.accent));
    }
    if step.needs_device && !app.connected() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr!("tut-needs-device")).small().color(t.warning));
        if app.settings.backend != crate::session::Backend::Mock && ui.button(tr!("tut-practice-demo")).on_hover_text(tr!("tut-practice-demo-tip")).clicked() {
            app.practice_demo();
        }
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("tut-waiting")).small().color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(tr!("tut-skip")).on_hover_text(tr!("tut-skip-tip")).clicked() {
                app.tut.skip(&mut app.settings.learn);
                app.settings.save();
            }
        });
    });
}
