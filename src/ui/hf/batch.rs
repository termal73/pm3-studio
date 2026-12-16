//! Registro de UID por lotes (lectura repetida de la familia) con CSV.
//! No existe para EMV, transporte ni eMRTD (§2.4): esas familias lo
//! desactivan en el registro (`FamilyDef::batch`).

use super::view;
use crate::ui::widgets as w;
use super::Family;
use crate::ui::{App, ToastKind};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct UidLog {
    /// (familia, UID, hora local, nota).
    pub rows: Vec<(String, String, String, String)>,
}

impl UidLog {
    pub fn add(&mut self, fam: &str, uid: &str) -> bool {
        if self.rows.iter().any(|r| r.0 == fam && r.1 == uid) {
            return false;
        }
        let now = chrono_like_now();
        self.rows.push((fam.to_string(), uid.to_string(), now, String::new()));
        true
    }

    pub fn csv(&self, fam: &str) -> String {
        let mut s = String::from("family,uid,time,note\n");
        for r in self.rows.iter().filter(|r| r.0 == fam) {
            s += &format!("{},{},{},\"{}\"\n", r.0, r.1, r.2, r.3.replace('"', "\"\""));
        }
        s
    }
}

/// Hora local HH:MM:SS sin dependencias extra (segundos desde medianoche UTC).
fn chrono_like_now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
    format!("{:02}:{:02}:{:02} UTC", s / 3600, (s / 60) % 60, s % 60)
}

pub fn on_result(app: &mut App, fam: &str, lines: &[String]) {
    match crate::hf::uid_from(lines) {
        Some(u) => {
            if !app.hf.batch.add(fam, &u) {
                app.toast(tr!("hf-batch-dup", uid = u), ToastKind::Info);
            }
        }
        None => app.toast(tr!("hf-batch-none"), ToastKind::Info),
    }
}

pub fn card(app: &mut App, ui: &mut egui::Ui, prefix: &str, f: &Family) {
    let t = app.t.clone();
    let Some(read) = f.read.iter().find(|r| r.ends_with(" reader") || r.ends_with(" info")).cloned() else { return };
    egui::CollapsingHeader::new(RichText::new(format!("{}  {}", ic::TABLE, tr!("hf-batch-title"))).strong()).id_salt(("batch", prefix)).show(ui, |ui| {
        ui.label(RichText::new(tr!("hf-batch-hint")).color(t.muted));
        ui.horizontal(|ui| {
            view::run_btn(app, ui, &format!("{}  {}", ic::PLUS, tr!("hf-batch-read")), &read, prefix, "batch");
            let n = app.hf.batch.rows.iter().filter(|r| r.0 == prefix).count();
            ui.label(RichText::new(tr!("hf-batch-count", n = n)).color(t.muted));
            if n > 0 && ui.button(format!("{}  CSV", ic::FILE_CSV)).clicked() {
                let csv = app.hf.batch.csv(prefix);
                view::save_file(app, ui.ctx(), &format!("{}-uids.csv", prefix.replace(' ', "-")), &[("CSV", "csv")], move |_| Ok(csv.clone().into_bytes()));
            }
            if n > 0 && ui.button(tr!("hf-clear")).clicked() {
                app.hf.batch.rows.retain(|r| r.0 != prefix);
            }
        });
        egui::Grid::new(("batchg", prefix)).num_columns(3).striped(true).show(ui, |ui| {
            for r in app.hf.batch.rows.iter_mut().filter(|r| r.0 == prefix) {
                ui.label(RichText::new(&r.1).monospace());
                ui.label(RichText::new(&r.2).color(t.muted));
                ui.add(egui::TextEdit::singleline(&mut r.3).hint_text(tr!("hf-batch-note")).desired_width(160.0));
                ui.end_row();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_dedup() {
        let mut l = UidLog::default();
        assert!(l.add("hf 15", "E004010012345678"));
        assert!(!l.add("hf 15", "E004010012345678"));
        l.rows[0].3 = "puerta \"A\"".into();
        let c = l.csv("hf 15");
        assert!(c.starts_with("family,uid,time,note\n"));
        assert!(c.contains("E004010012345678"));
        assert!(c.contains("\"puerta \"\"A\"\"\""));
        assert_eq!(l.csv("hf mfu").lines().count(), 1);
    }
}
