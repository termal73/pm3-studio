//! Almacén de claves: selector reutilizable para los paneles y la tarjeta de
//! gestión de Ajustes → "Claves" (listar, añadir, importar, exportar, borrar).

use super::widgets as w;
use super::{App, ToastKind};
use crate::icons as ic;
use crate::keystore::{Family, KeyEntry, Store, normalize_hex};
use crate::theme::Tokens;
use crate::tr;
use eframe::egui::{self, RichText};

/// Selector compacto: devuelve la entrada elegida en este fotograma.
pub fn picker(ui: &mut egui::Ui, t: &Tokens, store: &Store, family: Family) -> Option<KeyEntry> {
    let list = store.list(family.clone());
    let mut chosen = None;
    let text = if list.is_empty() { tr!("kst-picker-empty") } else { format!("{}  {}", ic::KEY, tr!("kst-picker", n = list.len())) };
    ui.add_enabled_ui(!list.is_empty(), |ui| {
        egui::ComboBox::from_id_salt(("kst-picker", family.slug())).selected_text(RichText::new(text).color(t.muted)).width(220.0).show_ui(ui, |ui| {
            for e in list {
                let label = if e.label.is_empty() { e.kind.clone() } else { format!("{} · {}", e.label, e.kind) };
                let site = e.site.as_deref().map(|s| format!("  ({s})")).unwrap_or_default();
                if ui.selectable_label(false, RichText::new(format!("{label}{site}  {}", mask(&e.key_hex))).monospace()).clicked() {
                    chosen = Some(e.clone());
                }
            }
        });
    });
    chosen
}

/// Clave parcialmente oculta: primeros y últimos 2 caracteres.
pub fn mask(hex: &str) -> String {
    if hex.len() <= 6 {
        return "•".repeat(hex.len());
    }
    format!("{}{}{}", &hex[..2], "•".repeat(hex.len() - 4), &hex[hex.len() - 2..])
}

pub struct KeystoreUi {
    pub family: Family,
    pub new_hex: String,
    pub new_kind: String,
    pub new_label: String,
    pub new_site: String,
    pub new_key_no: String,
    pub new_notes: String,
    pub reveal: bool,
    pub export_ack: bool,
    pub confirm_delete: Option<String>,
    pub other_name: String,
}

impl Default for KeystoreUi {
    fn default() -> Self {
        KeystoreUi {
            family: Family::MfClassic,
            new_hex: String::new(),
            new_kind: Family::MfClassic.default_kind().0.into(),
            new_label: String::new(),
            new_site: String::new(),
            new_key_no: String::new(),
            new_notes: String::new(),
            reveal: false,
            export_ack: false,
            confirm_delete: None,
            other_name: String::new(),
        }
    }
}

const KINDS: [&str; 12] = ["Crypto1", "DES", "2K3DES", "3K3DES", "AES", "Hitag2", "PWD32", "PWD64", "PWD128", "KEY", "Elite", "Kd/Kc"];

/// Tarjeta de gestión (Ajustes).
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, &format!("{}  {}", ic::KEY, tr!("kst-title")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(tr!("kst-count", n = app.keys.count())).small().color(t.muted));
            });
        });
        ui.label(RichText::new(tr!("kst-sub")).small().color(t.muted));
        ui.add_space(8.0);
        // Familia
        ui.horizontal_wrapped(|ui| {
            for f in Family::FIXED {
                let n = app.keys.list(f.clone()).len();
                let label = if n > 0 { format!("{} ({n})", f.label()) } else { f.label() };
                if ui.selectable_label(app.kst.family == f, label).clicked() {
                    app.kst.new_kind = f.default_kind().0.into();
                    app.kst.family = f;
                }
            }
            for f in app.keys.families().into_iter().filter(|f| matches!(f, Family::Other(_))) {
                let label = format!("{} ({})", f.label(), app.keys.list(f.clone()).len());
                if ui.selectable_label(app.kst.family == f, label).clicked() {
                    app.kst.family = f;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.kst.other_name).hint_text(tr!("kst-other-hint")).desired_width(180.0));
            if ui.add_enabled(!app.kst.other_name.trim().is_empty(), egui::Button::new(tr!("kst-other-use"))).clicked() {
                app.kst.family = Family::Other(app.kst.other_name.trim().to_string());
                app.kst.new_kind = "KEY".into();
            }
        });
        ui.add_space(8.0);
        let fam = app.kst.family.clone();
        let entries: Vec<KeyEntry> = app.keys.list(fam.clone()).to_vec();
        if entries.is_empty() {
            ui.label(RichText::new(tr!("kst-empty", family = fam.label())).color(t.muted));
        } else {
            ui.checkbox(&mut app.kst.reveal, tr!("kst-reveal"));
            egui::Grid::new("kst-grid").num_columns(5).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                for h in ["kst-col-label", "kst-col-key", "kst-col-kind", "kst-col-site", ""] {
                    ui.label(RichText::new(if h.is_empty() { String::new() } else { tr!(h) }).small().color(t.muted));
                }
                ui.end_row();
                for e in &entries {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(if e.label.is_empty() { "—".to_string() } else { e.label.clone() }).color(t.text));
                        if !e.notes.is_empty() {
                            ui.label(RichText::new(&e.notes).small().color(t.muted));
                        }
                    });
                    let shown = if app.kst.reveal { e.key_hex.clone() } else { mask(&e.key_hex) };
                    ui.label(RichText::new(shown).monospace().color(t.hex_key_a));
                    let kind = match e.key_no {
                        Some(n) => format!("{} · #{n}", e.kind),
                        None => e.kind.clone(),
                    };
                    ui.label(RichText::new(kind).small().color(t.text));
                    ui.label(RichText::new(e.site.clone().unwrap_or_else(|| "—".into())).small().color(t.muted));
                    ui.horizontal(|ui| {
                        if ui.small_button(ic::COPY).on_hover_text(tr!("kst-copy")).clicked() {
                            ui.ctx().copy_text(e.key_hex.clone());
                        }
                        if ui.small_button(ic::TRASH).on_hover_text(tr!("delete")).clicked() {
                            app.kst.confirm_delete = Some(e.id.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        }
        ui.add_space(10.0);
        // Alta manual
        egui::CollapsingHeader::new(RichText::new(format!("{}  {}", ic::PLUS, tr!("kst-add"))).strong()).id_salt("kst-add").show(ui, |ui| {
            egui::Grid::new("kst-new").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr!("kst-col-key"));
                ui.add(egui::TextEdit::singleline(&mut app.kst.new_hex).font(egui::TextStyle::Monospace).hint_text("A0A1A2A3A4A5").desired_width(320.0));
                ui.end_row();
                ui.label(tr!("kst-col-kind"));
                egui::ComboBox::from_id_salt("kst-kind").selected_text(app.kst.new_kind.clone()).show_ui(ui, |ui| {
                    for k in KINDS {
                        ui.selectable_value(&mut app.kst.new_kind, k.to_string(), k);
                    }
                });
                ui.end_row();
                ui.label(tr!("kst-col-label"));
                ui.add(egui::TextEdit::singleline(&mut app.kst.new_label).desired_width(320.0));
                ui.end_row();
                ui.label(tr!("kst-col-site"));
                ui.add(egui::TextEdit::singleline(&mut app.kst.new_site).desired_width(320.0));
                ui.end_row();
                ui.label(tr!("kst-key-no"));
                ui.add(egui::TextEdit::singleline(&mut app.kst.new_key_no).hint_text("0").desired_width(60.0));
                ui.end_row();
                ui.label(tr!("kst-notes"));
                ui.add(egui::TextEdit::singleline(&mut app.kst.new_notes).desired_width(320.0));
                ui.end_row();
            });
            let hex = normalize_hex(&app.kst.new_hex);
            let key_no = app.kst.new_key_no.trim().parse::<u8>().ok();
            if ui.add_enabled(!hex.is_empty(), egui::Button::new(format!("{}  {}", ic::FLOPPY_DISK, tr!("kst-save")))).clicked() {
                let mut e = KeyEntry::new(&hex, &app.kst.new_kind, app.kst.new_label.trim());
                e.site = Some(app.kst.new_site.trim().to_string()).filter(|s| !s.is_empty());
                e.key_no = key_no;
                e.notes = app.kst.new_notes.trim().to_string();
                e.id = String::new();
                match app.keys.add(fam.clone(), e) {
                    Ok(()) => {
                        app.kst.new_hex.clear();
                        app.kst.new_label.clear();
                        app.kst.new_notes.clear();
                        app.toast(tr!("kst-saved"), ToastKind::Ok);
                    }
                    Err(e) => app.toast(e, ToastKind::Error),
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ikey = format!("kst-import-{}", fam.slug());
            if ui.add_enabled(!crate::filedlg::is_open_keyed(&ikey), egui::Button::new(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("kst-import")))).on_hover_text(tr!("kst-import-tip")).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), &ikey, crate::filedlg::Pick::OpenMany, rfd::FileDialog::new().add_filter(tr!("kst-filter"), &["dic", "nfc", "txt", "keys"]));
            }
            // Cancelar el diálogo devuelve una lista vacía: no hace nada.
            if let Some(ps) = crate::filedlg::take_keyed(&ikey).filter(|p| !p.is_empty()) {
                let (mut added, mut skipped, mut dropped) = (0, 0, 0);
                let mut errors = Vec::new();
                for p in ps {
                    let name = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    // Tope de tamaño y de claves por fichero (los mismos que en la biblioteca).
                    let text = match crate::export::read_key_file(&p) {
                        Ok(t) => t,
                        Err(e) => {
                            errors.push(format!("{name}: {e}"));
                            continue;
                        }
                    };
                    let (a, s, d) = app.keys.import_list(fam.clone(), &text, &name);
                    added += a;
                    skipped += s;
                    dropped += d;
                }
                let mut msg = tr!("kst-imported", n = added, skipped = skipped);
                if dropped > 0 {
                    msg = format!("{msg}\n{}", tr!("kst-import-capped", n = dropped, max = crate::export::MAX_IMPORT_KEYS));
                }
                for e in &errors {
                    msg = format!("{msg}\n{e}");
                }
                app.toast(msg, if errors.is_empty() && dropped == 0 { ToastKind::Ok } else { ToastKind::Error });
            }
            ui.checkbox(&mut app.kst.export_ack, tr!("kst-export-ack"));
            let ekey = format!("kst-export-{}", fam.slug());
            if ui.add_enabled(app.kst.export_ack && !entries.is_empty() && !crate::filedlg::is_open_keyed(&ekey), egui::Button::new(format!("{}  {}", ic::EXPORT, tr!("kst-export")))).clicked() {
                crate::filedlg::open_keyed(ui.ctx(), &ekey, crate::filedlg::Pick::Save, rfd::FileDialog::new().set_file_name(format!("{}.dic", fam.slug())));
            }
            if let Some(p) = crate::filedlg::take_keyed(&ekey).and_then(|v| v.into_iter().next()) {
                match std::fs::write(&p, app.keys.export_dic(fam.clone())) {
                    Ok(()) => app.toast(tr!("saved", file = p.to_string_lossy().to_string()), ToastKind::Ok),
                    Err(e) => app.toast(e.to_string(), ToastKind::Error),
                }
                app.kst.export_ack = false;
            }
        });
        ui.label(RichText::new(tr!("kst-privacy")).small().color(t.muted));
    });
    if let Some(id) = app.kst.confirm_delete.clone() {
        let mut done = None;
        egui::Modal::new(egui::Id::unique("kst-del")).show(ui.ctx(), |ui| {
            ui.label(RichText::new(tr!("kst-delete-confirm")).strong());
            if let Some(e) = app.keys.list(app.kst.family.clone()).iter().find(|e| e.id == id) {
                ui.label(RichText::new(format!("{} · {}", if e.label.is_empty() { "—" } else { &e.label }, mask(&e.key_hex))).monospace().small());
            }
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(tr!("delete")).color(t.on_accent)).fill(t.danger)).clicked() {
                    done = Some(true);
                }
                if ui.button(tr!("cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(d) = done {
            if d {
                let f = app.kst.family.clone();
                app.keys.remove(f, &id);
            }
            app.kst.confirm_delete = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn masking() {
        assert_eq!(super::mask("A0A1A2A3A4A5"), "A0••••••••A5");
        assert_eq!(super::mask("1234"), "••••");
    }
}
