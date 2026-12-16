//! Tabla del modo lote: filas leídas, nota editable, Detener y exportar CSV.

use super::widgets as w;
use super::{App, ToastKind};
use crate::batch::Batch;
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};

/// Muestra la tabla. El panel que la usa lanza las lecturas; aquí se para,
/// se limpia y se exporta. Prohibido usarlo con EMV y transporte (§2.4).
pub fn show(app: &mut App, ui: &mut egui::Ui, b: &mut Batch) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  {}", ic::TABLE, tr!("batch-rows", n = b.rows.len()))).strong().color(t.text));
        if b.running {
            ui.add(egui::Spinner::new().color(t.accent));
            ui.label(RichText::new(tr!("batch-running")).color(t.muted));
            if w::danger(ui, &t, &tr!("stop"), true).clicked() {
                b.running = false;
                if let Some(s) = &app.session {
                    s.cancel();
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let key = format!("batch-{}", b.name);
            if ui.add_enabled(!b.rows.is_empty() && !crate::filedlg::is_open_keyed(&key), egui::Button::new(format!("{}  {}", ic::FILE_CSV, tr!("batch-export")))).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), &key, crate::filedlg::Pick::Save, rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(format!("{}.csv", b.name.to_lowercase().replace([' ', '/'], "-"))));
            }
            if let Some(p) = crate::filedlg::take_keyed(&key).and_then(|v| v.into_iter().next()) {
                match std::fs::write(&p, b.to_csv()) {
                    Ok(()) => app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok),
                    Err(e) => app.toast(e.to_string(), ToastKind::Error),
                }
            }
            if ui.add_enabled(!b.rows.is_empty() && !b.running, egui::Button::new(format!("{}  {}", ic::TRASH, tr!("batch-clear")))).clicked() {
                b.clear();
            }
            ui.checkbox(&mut b.skip_repeats, tr!("batch-skip-repeats"));
        });
    });
    if b.rows.is_empty() {
        ui.label(RichText::new(tr!("batch-empty")).color(t.muted));
        return;
    }
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt(("batch", b.name.as_str())).max_height(260.0).stick_to_bottom(true).show(ui, |ui| {
        egui::Grid::new(("batch-grid", b.name.as_str())).num_columns(b.columns.len() + 3).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new("#").small().color(t.muted));
            ui.label(RichText::new(tr!("batch-time")).small().color(t.muted));
            for c in &b.columns {
                ui.label(RichText::new(&c.title).small().color(t.muted));
            }
            ui.label(RichText::new(tr!("batch-note")).small().color(t.muted));
            ui.end_row();
            for (i, r) in b.rows.iter_mut().enumerate() {
                ui.label(RichText::new((i + 1).to_string()).monospace().color(t.muted));
                let iso = crate::batch::iso_time(r.time);
                ui.label(RichText::new(iso.get(11..19).unwrap_or(&iso)).monospace().small().color(t.muted)).on_hover_text(iso.clone());
                for c in &r.cells {
                    ui.label(RichText::new(c).monospace().color(t.text));
                }
                ui.add(egui::TextEdit::singleline(&mut r.note).hint_text(tr!("batch-note-hint")).desired_width(160.0));
                ui.end_row();
            }
        });
    });
}
