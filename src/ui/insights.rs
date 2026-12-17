//! Vistas de la biblioteca que miran el conjunto: estadísticas.

use super::App;
use crate::activity;
use crate::theme::{Tokens, blend};
use crate::tr;
use eframe::egui::{self, Align2, FontId, RichText, Sense, Stroke, vec2};

/// Cifra grande con su etiqueta (tarjeta de resumen).
fn tile(ui: &mut egui::Ui, t: &Tokens, value: usize, label: &str) {
    crate::theme::card(ui, t, |ui| {
        ui.vertical(|ui| {
            ui.set_min_width(96.0);
            ui.label(RichText::new(value.to_string()).size(26.0).strong().color(t.text));
            ui.label(RichText::new(label).small().color(t.muted));
        });
    });
}

/// Barras horizontales con el valor al final de cada una (una sola serie, un solo color).
fn hbars(ui: &mut egui::Ui, t: &Tokens, rows: &[(String, usize)]) {
    let max = rows.iter().map(|r| r.1).max().unwrap_or(1).max(1) as f32;
    let label_w = 190.0;
    let w = (ui.available_width() - label_w - 48.0).max(80.0);
    for (name, n) in rows {
        let (rect, resp) = ui.allocate_exact_size(vec2(label_w + w + 40.0, 24.0), Sense::hover());
        let p = ui.painter();
        let font = FontId::proportional(13.0);
        let galley = p.layout(name.clone(), font.clone(), t.text, label_w - 12.0);
        p.galley(rect.left_center() - vec2(0.0, galley.size().y / 2.0), galley, t.text);
        let bw = (w * *n as f32 / max).max(2.0);
        let bar = egui::Rect::from_min_size(rect.min + vec2(label_w, 5.0), vec2(bw, 14.0));
        p.rect_filled(bar, 3.0, if resp.hovered() { t.accent } else { blend(t.accent, t.surface, 0.18) });
        p.text(bar.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, n.to_string(), font, t.muted);
        resp.on_hover_text(format!("{name}: {n}"));
    }
}

/// Columnas por mes con el valor encima (meses sin volcados quedan a cero).
fn columns(ui: &mut egui::Ui, t: &Tokens, months: &[((i64, u32), usize)], names: &[String]) {
    let h = 150.0;
    let w = ui.available_width().min(720.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h + 40.0), Sense::hover());
    let p = ui.painter();
    let max = months.iter().map(|m| m.1).max().unwrap_or(0).max(1) as f32;
    let slot = w / months.len().max(1) as f32;
    let base = rect.top() + h + 16.0;
    p.line_segment([egui::pos2(rect.left(), base), egui::pos2(rect.right(), base)], Stroke::new(1.0, t.border));
    for (i, ((_, m), n)) in months.iter().enumerate() {
        let x = rect.left() + slot * i as f32 + slot * 0.2;
        let bh = h * *n as f32 / max;
        let r = egui::Rect::from_min_max(egui::pos2(x, base - bh), egui::pos2(x + slot * 0.6, base));
        let hover = ui.rect_contains_pointer(r.expand2(vec2(slot * 0.2, h)));
        if *n > 0 {
            p.rect_filled(r, 3.0, if hover || i + 1 == months.len() { t.accent } else { blend(t.accent, t.surface, 0.3) });
            p.text(r.center_top() - vec2(0.0, 4.0), Align2::CENTER_BOTTOM, n.to_string(), FontId::proportional(12.0), t.muted);
        }
        let name = names.get(*m as usize - 1).cloned().unwrap_or_default();
        let short: String = name.chars().take(3).collect();
        p.text(egui::pos2(r.center().x, base + 6.0), Align2::CENTER_TOP, short, FontId::proportional(11.0), t.muted);
    }
}

pub fn stats_view(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let s = activity::stats(&app.dumps.lib.entries, now, crate::platform::utc_offset());
    ui.label(RichText::new(tr!("st-title")).size(18.0).strong().color(t.text));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        tile(ui, &t, s.total, &tr!("st-total"));
        tile(ui, &t, s.hf, &tr!("st-hf"));
        tile(ui, &t, s.lf, &tr!("st-lf"));
        tile(ui, &t, s.favs, &tr!("st-favs"));
        tile(ui, &t, s.tags, &tr!("st-tags"));
    });
    if s.total == 0 {
        return;
    }
    ui.add_space(18.0);
    ui.label(RichText::new(tr!("st-by-card")).strong().color(t.text));
    ui.add_space(6.0);
    let mut rows: Vec<(String, usize)> = s.by_card.iter().take(8).cloned().collect();
    let rest: usize = s.by_card.iter().skip(8).map(|r| r.1).sum();
    if rest > 0 {
        rows.push((tr!("st-others"), rest));
    }
    hbars(ui, &t, &rows);
    ui.add_space(18.0);
    ui.label(RichText::new(tr!("st-by-month")).strong().color(t.text));
    ui.add_space(6.0);
    let names: Vec<String> = (1..=12).map(|m| tr!(&format!("lib-month-{m}"))).collect();
    columns(ui, &t, &s.by_month, &names);
}

/// Estado de la vista de actividad: mes del calendario, día elegido y filtros.
#[derive(Default)]
pub struct ActUi {
    pub month: Option<(i64, u32)>,
    pub day: Option<i64>,
    pub kinds: Vec<activity::Kind>,
}

fn day_label(day: i64, today: i64, months: &[String]) -> String {
    match today - day {
        0 => tr!("lib-today"),
        1 => tr!("lib-day-yesterday"),
        _ => {
            let (y, m, d) = crate::library::civil(day);
            format!("{d} {} {y}", months[m as usize - 1])
        }
    }
}

/// Calendario del mes (semana desde el lunes en español), con un punto por día con volcados.
fn calendar(app: &mut App, ui: &mut egui::Ui, today: i64, per_day: &std::collections::HashMap<i64, usize>, months: &[String]) {
    let t = app.t.clone();
    let (y, m) = app.dumps.act.month.unwrap_or_else(|| activity::month_of(today));
    ui.horizontal(|ui| {
        if ui.small_button(crate::icons::CARET_LEFT).on_hover_text(tr!("act-prev-month")).clicked() {
            app.dumps.act.month = Some(activity::add_month(y, m, -1));
        }
        ui.label(RichText::new(format!("{} {y}", months[m as usize - 1])).strong().color(t.text));
        if ui.small_button(crate::icons::CARET_RIGHT).on_hover_text(tr!("act-next-month")).clicked() {
            app.dumps.act.month = Some(activity::add_month(y, m, 1));
        }
    });
    let monday = crate::i18n::lang() == crate::i18n::Lang::Es;
    let cell = vec2(38.0, 34.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for i in 0..7 {
            let k = if monday { i + 1 } else { (i + 6) % 7 + 1 };
            ui.add_sized(cell * vec2(1.0, 0.6), egui::Label::new(RichText::new(tr!(&format!("act-wd-{k}"))).small().color(t.muted)));
        }
    });
    for week in activity::month_grid(y, m, monday).chunks(7) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for c in week {
                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                let Some(d) = c else { continue };
                let n = per_day.get(d).copied().unwrap_or(0);
                let sel = app.dumps.act.day == Some(*d);
                let p = ui.painter();
                let r = rect.shrink(2.0);
                if sel {
                    p.rect_filled(r, 6.0, t.accent_soft);
                } else if resp.hovered() {
                    p.rect_filled(r, 6.0, blend(t.surface, t.text, 0.06));
                }
                if *d == today {
                    p.rect_stroke(r, 6.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
                }
                let (_, _, dd) = crate::library::civil(*d);
                p.text(r.center() - vec2(0.0, 4.0), Align2::CENTER_CENTER, dd.to_string(), FontId::proportional(13.0), if n > 0 || sel { t.text } else { t.muted });
                if n > 0 {
                    p.circle_filled(r.center_bottom() - vec2(0.0, 6.0), 2.5, t.accent);
                }
                let resp = resp.on_hover_text(tr!("act-day-n", n = n));
                if resp.clicked() {
                    app.dumps.act.day = if sel { None } else { Some(*d) };
                }
            }
        });
    }
}

/// Mapa de calor del último año: una columna por semana, más intenso cuantos más volcados.
fn heatmap(app: &mut App, ui: &mut egui::Ui, today: i64, per_day: &std::collections::HashMap<i64, usize>) {
    let t = app.t.clone();
    let monday = crate::i18n::lang() == crate::i18n::Lang::Es;
    let wd = |d: i64| if monday { activity::weekday(d) } else { (activity::weekday(d) + 1) % 7 } as i64;
    let s = 11.0;
    let gap = 2.0;
    // Tantas semanas como quepan (hasta 53), terminando hoy.
    let fit = ((ui.available_width() / (s + gap)) as i64).clamp(8, 53);
    let start = today - wd(today) - (fit - 1) * 7;
    let weeks = ((today - start) / 7 + 1) as usize;
    let (rect, _) = ui.allocate_exact_size(vec2(weeks as f32 * (s + gap), 7.0 * (s + gap)), Sense::hover());
    let max = per_day.iter().filter(|(d, _)| **d >= start).map(|(_, n)| *n).max().unwrap_or(1).max(1) as f32;
    let mut clicked = None;
    for d in start..=today {
        let col = ((d - start) / 7) as f32;
        let row = wd(d) as f32;
        let r = egui::Rect::from_min_size(rect.min + vec2(col * (s + gap), row * (s + gap)), vec2(s, s));
        let n = per_day.get(&d).copied().unwrap_or(0);
        let fill = if n == 0 { blend(t.surface, t.text, 0.07) } else { blend(t.surface, t.accent, 0.3 + 0.7 * n as f32 / max) };
        ui.painter().rect_filled(r, 2.0, fill);
        if app.dumps.act.day == Some(d) {
            ui.painter().rect_stroke(r, 2.0, Stroke::new(1.5, t.text), egui::StrokeKind::Outside);
        }
        let resp = ui.interact(r, ui.scope_id().with(("heat", d)), Sense::click());
        if resp.clicked() {
            clicked = Some(d);
        }
        if resp.hovered() {
            resp.on_hover_text(tr!("act-day-n", n = n));
        }
    }
    if let Some(d) = clicked {
        app.dumps.act.day = Some(d);
        app.dumps.act.month = Some(activity::month_of(d));
    }
}

pub fn activity_view(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let offset = crate::platform::utc_offset();
    let today = crate::library::local_day(crate::builds::now_secs(), offset);
    let per_day = activity::per_day(&app.dumps.lib.entries, offset);
    let months: Vec<String> = (1..=12).map(|m| tr!(&format!("lib-month-{m}"))).collect();
    ui.label(RichText::new(tr!("act-title")).size(18.0).strong().color(t.text));
    ui.add_space(8.0);
    let full = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| calendar(app, ui, today, &per_day, &months));
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.set_max_width(full - 24.0 - 7.0 * 38.0 - 16.0);
            ui.label(RichText::new(tr!("act-year")).small().color(t.muted));
            ui.add_space(4.0);
            heatmap(app, ui, today, &per_day);
        });
    });
    ui.add_space(14.0);
    // Filtros por tipo de suceso y por día.
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(app.dumps.act.kinds.is_empty(), tr!("act-all")).clicked() {
            app.dumps.act.kinds.clear();
        }
        for k in activity::Kind::ALL {
            let on = app.dumps.act.kinds.contains(&k);
            if ui.selectable_label(on, tr!(k.key())).clicked() {
                if on {
                    app.dumps.act.kinds.retain(|x| *x != k);
                } else {
                    app.dumps.act.kinds.push(k);
                }
            }
        }
        if let Some(d) = app.dumps.act.day {
            ui.add_space(8.0);
            if ui.button(format!("{}  {}", day_label(d, today, &months), crate::icons::X)).on_hover_text(tr!("act-clear-day")).clicked() {
                app.dumps.act.day = None;
            }
        }
    });
    ui.add_space(8.0);
    let groups = activity::by_day(&app.dumps.lib.log, offset, &app.dumps.act.kinds);
    let groups: Vec<_> = groups.into_iter().filter(|(d, _)| app.dumps.act.day.is_none_or(|x| x == *d)).take(60).collect();
    if groups.is_empty() {
        ui.label(RichText::new(tr!("act-empty")).color(t.muted));
        return;
    }
    for (d, evs) in groups {
        ui.add_space(6.0);
        ui.label(RichText::new(day_label(d, today, &months)).strong().color(t.text));
        for e in evs {
            ui.horizontal(|ui| {
                let secs = (e.ts as i64 + offset).rem_euclid(86400);
                ui.label(RichText::new(format!("{:02}:{:02}", secs / 3600, secs / 60 % 60)).monospace().small().color(t.muted));
                ui.label(RichText::new(tr!(e.kind.key())).small().color(t.secondary));
                ui.label(RichText::new(&e.name).color(t.text));
            });
        }
    }
}
