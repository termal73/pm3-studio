//! Paneles de chips con memoria: EM4x05/4x69, EM4x50, EM4x70, Hitag 1/2,
//! Hitag S, Hitag µ y PCF7931, más los protocolos que esta build no trae
//! (ZX8211). Lectura analizada, clave o contraseña (con el almacén) y todas
//! las órdenes del chip con su protección.

use super::super::widgets as w;
use super::super::{App, Section, ToastKind};
use super::allcmds;
use crate::icons as ic;
use crate::keystore::{Family, KeyEntry};
use crate::lf::LfJob;
use crate::lf::hitag::{self, Info, Page};
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::HashMap;

#[derive(Default)]
pub struct ChipState {
    /// Clave o contraseña por chip (no se guarda en disco).
    pub key: HashMap<String, String>,
    pub info: HashMap<String, Info>,
    pub pages: HashMap<String, Vec<Page>>,
    pub found: HashMap<String, String>,
}

impl ChipState {
    pub fn on_cmd(&mut self, owner: &str, name: &str, lines: &[String]) {
        if !owner.starts_with("lf hitag") {
            return;
        }
        if let Some(i) = hitag::parse_info(lines) {
            self.info.insert(owner.to_string(), i);
        }
        let p = hitag::parse_pages(lines);
        if !p.is_empty() {
            self.pages.insert(owner.to_string(), p);
        }
        if name.ends_with(" chk")
            && let Some(k) = hitag::parse_found_key(lines)
        {
            self.key.insert(owner.to_string(), k.clone());
            self.found.insert(owner.to_string(), k);
        }
    }
}

/// Descripción, familia del almacén, opción de clave y lecturas rápidas de cada chip.
struct Spec {
    desc: &'static str,
    family: Option<Family>,
    key_flag: &'static str,
    key_label: &'static str,
    default_key: &'static str,
    reads: &'static [(&'static str, &'static str)],
}

fn spec(prefix: &str) -> Spec {
    match prefix {
        "lf em 4x05" => Spec { desc: "lf-chip-em4x05", family: Some(Family::Em4x05), key_flag: "-p", key_label: "lf-chip-pwd", default_key: "", reads: &[("lf-chip-info", "lf em 4x05 info"), ("lf-chip-dump", "lf em 4x05 dump --ns")] },
        "lf em 4x50" => Spec { desc: "lf-chip-em4x50", family: Some(Family::Other("em4x50".into())), key_flag: "-p", key_label: "lf-chip-pwd", default_key: "", reads: &[("lf-chip-info", "lf em 4x50 info"), ("lf-chip-dump", "lf em 4x50 dump --ns")] },
        "lf em 4x70" => Spec { desc: "lf-chip-em4x70", family: Some(Family::Other("em4x70".into())), key_flag: "", key_label: "", default_key: "", reads: &[("lf-chip-info", "lf em 4x70 info")] },
        "lf hitag" => Spec { desc: "lf-chip-hitag2", family: Some(Family::Hitag), key_flag: "-k", key_label: "lf-chip-key", default_key: hitag::HITAG2_DEFAULT_PWD, reads: &[("lf-chip-reader", "lf hitag reader"), ("lf-chip-info", "lf hitag info"), ("lf-chip-dump", "lf hitag dump --pwd --ns")] },
        "lf hitag hts" => Spec { desc: "lf-chip-hts", family: Some(Family::Hitag), key_flag: "-k", key_label: "lf-chip-key", default_key: "", reads: &[("lf-chip-reader", "lf hitag hts reader"), ("lf-chip-dump", "lf hitag hts dump --ns")] },
        "lf hitag htu" => Spec { desc: "lf-chip-htu", family: Some(Family::Hitag), key_flag: "-k", key_label: "lf-chip-key", default_key: "", reads: &[("lf-chip-reader", "lf hitag htu reader"), ("lf-chip-dump", "lf hitag htu dump --ns")] },
        "lf pcf7931" => Spec { desc: "lf-chip-pcf7931", family: None, key_flag: "", key_label: "", default_key: "", reads: &[] },
        _ => Spec { desc: "", family: None, key_flag: "", key_label: "", default_key: "", reads: &[] },
    }
}

/// Lectura rápida con la clave si la orden la admite.
fn read_line(app: &App, prefix: &str, base: &str, sp: &Spec) -> String {
    let key = app.lf.chips.key.get(prefix).cloned().unwrap_or_else(|| sp.default_key.to_string());
    let name = base.split_whitespace().take_while(|w| !w.starts_with('-')).collect::<Vec<_>>().join(" ");
    let takes = app.catalog.get(&name).is_some_and(|c| c.options.iter().any(|o| o.short.as_deref() == Some(sp.key_flag)));
    if !sp.key_flag.is_empty() && !key.trim().is_empty() && takes {
        format!("{base} {} {}", sp.key_flag, key.trim().to_uppercase())
    } else {
        base.to_string()
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    if let Some((_, name, desc)) = crate::lf::ABSENT.iter().find(|(p, _, _)| *p == prefix) {
        absent(app, ui, name, desc);
        return;
    }
    let t = app.t.clone();
    let sp = spec(prefix);
    let title = super::CHIPS.iter().find(|(p, _)| *p == prefix).map(|(_, n)| *n).unwrap_or(prefix);
    ui.label(RichText::new(title).size(20.0).family(t.heading_family()).color(t.text));
    if !sp.desc.is_empty() {
        ui.label(RichText::new(tr!(sp.desc)).color(t.muted));
    }
    ui.add_space(10.0);
    if !sp.key_flag.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!(sp.key_label)).color(t.text));
            let k = app.lf.chips.key.entry(prefix.to_string()).or_insert_with(|| sp.default_key.to_string());
            ui.add(egui::TextEdit::singleline(k).font(egui::TextStyle::Monospace).desired_width(130.0).hint_text("hex"));
            if let Some(f) = sp.family.clone()
                && let Some(e) = super::super::keystore::picker(ui, &t, &app.keys, f)
            {
                app.lf.chips.key.insert(prefix.to_string(), e.key_hex);
            }
        });
        ui.add_space(8.0);
    }
    if !sp.reads.is_empty() {
        let ready = app.connected() && !app.busy();
        ui.horizontal(|ui| {
            for (i, (label, base)) in sp.reads.iter().enumerate() {
                let line = read_line(app, prefix, base, &sp);
                let r = if i == 0 { w::primary(ui, &t, &tr!(label), ready) } else { ui.add_enabled(ready, egui::Button::new(tr!(label))) };
                if r.on_hover_text(RichText::new(&line).monospace()).clicked() {
                    let name = base.split_whitespace().take_while(|w| !w.starts_with('-')).collect::<Vec<_>>().join(" ");
                    app.lf.reading = Some(prefix.to_string());
                    app.run(&line, super::Job::LfX(LfJob::Cmd { owner: prefix.to_string(), name }));
                }
            }
            if app.lf.reading.as_deref() == Some(prefix) && app.busy() {
                ui.add(egui::Spinner::new().color(t.accent));
            }
        });
        ui.add_space(10.0);
    }
    if prefix.starts_with("lf hitag") {
        hitag_view(app, ui, prefix, &sp);
    } else if let Some((name, lines)) = app.lf.outputs.get(prefix).cloned() {
        let kv = w::output_kv(&lines);
        if !kv.is_empty() {
            ui.label(RichText::new(&name).monospace().small().color(t.muted));
            egui::Grid::new(("chipkv", prefix)).num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
                for (k, v) in kv {
                    ui.label(RichText::new(k).color(t.muted));
                    ui.label(RichText::new(v).monospace().color(t.text));
                    ui.end_row();
                }
            });
        }
    }
    ui.add_space(14.0);
    ui.label(RichText::new(tr!("lf-tab-all")).strong().color(t.text));
    ui.add_space(4.0);
    let key = app.lf.chips.key.get(prefix).cloned().unwrap_or_default();
    let prefill: Vec<(&str, String)> = if sp.key_flag.is_empty() || key.trim().is_empty() { vec![] } else { vec![(sp.key_flag, key.trim().to_uppercase())] };
    allcmds::section(app, ui, prefix, &prefill);
    ui.add_space(10.0);
    super::last_output(app, ui, prefix);
}

fn hitag_view(app: &mut App, ui: &mut egui::Ui, prefix: &str, sp: &Spec) {
    let t = app.t.clone();
    ui.label(RichText::new(tr!("lf-hitag-limits")).small().color(t.muted));
    if let Some(i) = app.lf.chips.info.get(prefix).cloned() {
        egui::Grid::new(("htinfo", prefix)).num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new("UID").color(t.muted));
            ui.label(RichText::new(&i.uid).monospace().size(18.0).color(t.text));
            ui.end_row();
            if !i.kind.is_empty() {
                ui.label(RichText::new(tr!("chip")).color(t.muted));
                ui.label(RichText::new(&i.kind).color(t.text));
                ui.end_row();
            }
            if let Some(c) = &i.config {
                ui.label(RichText::new(tr!("lf-hitag-config")).color(t.muted));
                ui.label(RichText::new(c).monospace().color(t.text));
                ui.end_row();
            }
            for (k, v) in &i.fields {
                ui.label(RichText::new(k).color(t.muted));
                ui.label(RichText::new(v).monospace().color(t.text));
                ui.end_row();
            }
        });
    }
    if let Some(pages) = app.lf.chips.pages.get(prefix).cloned() {
        ui.add_space(8.0);
        egui::Grid::new(("htpages", prefix)).num_columns(4).striped(true).spacing([18.0, 3.0]).show(ui, |ui| {
            for h in [tr!("page"), "Hex".to_string(), tr!("lf-hitag-perm"), tr!("role")] {
                ui.label(RichText::new(h).small().color(t.muted));
            }
            ui.end_row();
            for p in pages {
                ui.label(RichText::new(p.addr.to_string()).monospace().color(t.muted));
                ui.label(RichText::new(&p.data).monospace().color(t.text));
                ui.label(RichText::new(&p.perm).monospace().color(if p.perm.contains('L') || p.perm.contains("RO") { t.warning } else { t.muted }));
                ui.label(RichText::new(&p.info).color(t.muted));
                ui.end_row();
            }
        });
    }
    if let Some(k) = app.lf.chips.found.get(prefix).cloned() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("lf-hitag-found")).color(t.success));
            ui.label(RichText::new(&k).monospace().color(t.success));
            if let Some(f) = sp.family.clone()
                && ui.button(format!("{}  {}", ic::KEY, tr!("lf-save-key"))).clicked()
            {
                let kind = if k.len() == 12 { "Hitag2" } else { "PWD32" };
                match app.keys.add(f, KeyEntry::new(&k, kind, &tr!("lf-hitag-key-label"))) {
                    Ok(()) => app.toast(tr!("kst-saved"), ToastKind::Ok),
                    Err(e) => app.toast(e, ToastKind::Error),
                }
            }
        });
    }
}

fn absent(app: &mut App, ui: &mut egui::Ui, name: &str, desc: &str) {
    let t = app.t.clone();
    ui.label(RichText::new(name).size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(tr!(desc)).color(t.muted));
    ui.add_space(10.0);
    ui.label(RichText::new(tr!("lf-absent")).strong().color(t.warning));
    ui.label(RichText::new(tr!("lf-absent-hint")).color(t.muted));
    ui.add_space(6.0);
    if ui.button(format!("{}  {}", ic::ARROW_CLOCKWISE, tr!("lf-absent-update"))).clicked() {
        app.set_section(Section::Firmware);
    }
    ui.add_space(12.0);
    ui.label(RichText::new(tr!("lf-absent-search")).strong().color(t.text));
    match &app.lf.search {
        Some(s) => {
            ui.label(RichText::new(s.summary_es()).color(t.text));
        }
        None => {
            ui.label(RichText::new(tr!("lf-absent-search-none")).color(t.muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reads_exist_in_catalog() {
        let cat = crate::commands::Catalog::bundled();
        for (p, _) in super::super::CHIPS.iter().filter(|(p, _)| *p != "lf t55xx") {
            for (_, base) in spec(p).reads {
                let name = base.split_whitespace().take_while(|w| !w.starts_with('-')).collect::<Vec<_>>().join(" ");
                let c = cat.get(&name).unwrap_or_else(|| panic!("{name}"));
                for a in base.split_whitespace().filter(|a| a.starts_with('-')) {
                    assert!(c.options.iter().any(|o| o.long.as_deref() == Some(a) || o.short.as_deref() == Some(a)), "{base}: {a}");
                }
            }
        }
    }

    #[test]
    fn hitag_chk_key_is_kept() {
        let mut s = ChipState::default();
        s.on_cmd("lf hitag", "lf hitag chk", &["[+] found valid key [ 4D494B52 ]".to_string()]);
        assert_eq!(s.key.get("lf hitag").map(String::as_str), Some("4D494B52"));
    }
}
