//! Consola: órdenes libres, salida ANSI con los colores del tema, historial y autocompletado.

use super::widgets as w;
use super::{App, Job};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText, text::LayoutJob};

#[derive(Default)]
pub struct ConsoleState {
    pub input: String,
    pub hist_pos: Option<usize>,
}

/// Sugerencias: órdenes del catálogo que empiezan por lo escrito.
pub fn suggestions(cat: &crate::commands::Catalog, input: &str, max: usize) -> Vec<String> {
    let q = input.trim_start();
    if q.len() < 2 {
        return vec![];
    }
    cat.commands.keys().filter(|n| n.starts_with(q) && n.as_str() != q).take(max).cloned().collect()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("nav-console")).heading().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(format!("{}  {}", ic::TRASH, tr!("clear"))).clicked() {
                app.console_lines.clear();
            }
            if ui.button(format!("{}  {}", ic::COPY, tr!("copy-all"))).clicked() {
                let all: Vec<String> = app.console_lines.iter().map(|l| l.plain()).collect();
                ui.ctx().copy_text(crate::hf::mask::console(app.hf.emv.reveal, &all.join("\n")).into_owned()); // enmascarado EMV
            }
            if app.busy() && ui.button(format!("{}  {}", ic::STOP, tr!("stop"))).clicked()
                && let Some(s) = &app.session
            {
                s.cancel();
            }
        });
    });
    ui.add_space(10.0);
    crate::ui::learn::intro(app, ui, "console");
    let input_h = 64.0;
    let avail = ui.available_height() - input_h;
    let bg = if t.is_cyber() { t.bg } else { crate::theme::blend(t.bg, t.surface, 0.6) };
    egui::Frame::new().fill(bg).stroke(egui::Stroke::new(1.0, if t.is_cyber() { t.accent.gamma_multiply(0.6) } else { t.border })).corner_radius(t.radius()).inner_margin(12).show(ui, |ui| {
        ui.set_min_height(avail.max(120.0));
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).max_height(avail).show(ui, |ui| {
            if app.console_lines.is_empty() {
                ui.label(RichText::new(tr!("console-empty")).color(t.muted));
            }
            let font = egui::FontId::monospace(13.0);
            for line in &app.console_lines {
                let mut job = LayoutJob::default();
                for s in &line.spans {
                    let mut col = t.tone(s.style.fg);
                    if s.text.starts_with("pm3 -->") || s.text.contains("] pm3 -->") {
                        col = t.accent;
                    }
                    let fmt = egui::TextFormat { font_id: font.clone(), color: col, background: s.style.bg.map(|b| t.tone(b).gamma_multiply(0.25)).unwrap_or_default(), ..Default::default() };
                    job.append(&crate::hf::mask::console(app.hf.emv.reveal, &s.text), 0.0, fmt); // enmascarado EMV
                }
                if job.sections.is_empty() {
                    job.append(" ", 0.0, egui::TextFormat { font_id: font.clone(), ..Default::default() });
                }
                ui.label(job);
            }
        });
    });
    ui.add_space(8.0);
    let sugg = suggestions(&app.catalog, &app.console.input, 6);
    let mut submit = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("pm3 -->").monospace().color(t.accent));
        let resp = ui.add(egui::TextEdit::singleline(&mut app.console.input).font(egui::TextStyle::Monospace).desired_width(ui.available_width() - 110.0).hint_text(tr!("console-hint")).lock_focus(true));
        app.tut_mark(crate::tutorial::Target::ConsoleInput, resp.rect);
        if resp.has_focus() {
            let (up, down, tab) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Tab)));
            let h = &app.settings.history;
            if up && !h.is_empty() {
                let p = app.console.hist_pos.map(|p| p.saturating_sub(1)).unwrap_or(h.len() - 1);
                app.console.hist_pos = Some(p);
                app.console.input = h[p].clone();
            }
            if down && let Some(p) = app.console.hist_pos {
                if p + 1 < h.len() {
                    app.console.hist_pos = Some(p + 1);
                    app.console.input = h[p + 1].clone();
                } else {
                    app.console.hist_pos = None;
                    app.console.input.clear();
                }
            }
            if tab && let Some(s) = sugg.first() {
                app.console.input = format!("{s} ");
            }
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit = true;
            resp.request_focus();
        }
        if w::primary(ui, &t, &tr!("send"), app.session.is_some()).clicked() {
            submit = true;
        }
    });
    if !sugg.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr!("tab-complete")).small().color(t.muted));
            for s in &sugg {
                if ui.small_button(RichText::new(s).monospace()).clicked() {
                    app.console.input = format!("{s} ");
                }
            }
        });
    }
    if submit {
        let cmd = app.console.input.trim().to_string();
        if !cmd.is_empty() {
            app.console.hist_pos = None;
            app.console.input.clear();
            if crate::commands::raw_line_is_destructive(&cmd) && !cmd.ends_with(" sim") {
                app.ask_confirm(tr!("confirm-write-title"), tr!("confirm-write-body"), vec![(cmd, Job::Write(tr!("console")))], None);
            } else {
                app.run(&cmd, Job::Console);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn autocomplete() {
        let cat = crate::commands::Catalog::bundled();
        let s = super::suggestions(&cat, "hw ve", 5);
        assert_eq!(s, vec!["hw version"]);
        assert!(super::suggestions(&cat, "h", 5).is_empty());
    }
}
