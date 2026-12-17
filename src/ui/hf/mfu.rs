//! Panel NTAG / MIFARE Ultralight / Ultralight C / EV1 / AES: `hf mfu info`
//! analizado, volcado con roles de página y bits de bloqueo, contraseñas
//! derivadas (`pwdgen`, Amiibo), exportación (.bin/.json/.eml/Flipper),
//! emulador + simulación con el tipo correcto y todas las órdenes del subárbol.

use super::view;
use crate::ui::widgets as w;
use crate::ui::App;
use crate::hf::mfu::{self, Dump, Model};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};
use std::path::PathBuf;

#[derive(Default)]
pub struct MfuUi {
    pub info: Option<mfu::Info>,
    pub dump: Option<Dump>,
    pub dump_path: Option<PathBuf>,
    pub pwd_uid: String,
    pub pwdgen: Vec<(String, String, String)>,
}

pub fn on_result(app: &mut App, step: &str, lines: &[String]) {
    match step {
        "info" => app.hf.mfu.info = Some(mfu::parse_info(lines)),
        "pwdgen" => app.hf.mfu.pwdgen = mfu::parse_pwdgen(lines),
        "dump" => {
            // El cliente guarda `hf-mfu-<UID>-dump.bin`; si no, se usa la tabla impresa.
            let saved = lines.iter().find_map(|l| l.split('`').nth(1).filter(|f| f.ends_with(".bin")).map(str::to_string));
            let loaded = saved.and_then(|f| {
                let p = PathBuf::from(&f);
                let p = if p.is_absolute() { p } else { crate::platform::dumps_dir().join(p.file_name().unwrap_or_default()) };
                std::fs::read(&p).ok().and_then(|b| Dump::from_bin(&b).ok()).map(|d| (d, p))
            });
            match loaded {
                Some((d, p)) => {
                    app.hf.mfu.dump = Some(d);
                    app.hf.mfu.dump_path = Some(p);
                }
                None => {
                    let rows = crate::hf::parse_block_table(lines);
                    if !rows.is_empty() {
                        app.hf.mfu.dump = Some(Dump::from_mem(&crate::hf::Mem::from_rows(4, &rows)));
                        app.hf.mfu.dump_path = None;
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    view::title(ui, &t, "NTAG / Ultralight", "hf mfu"); // i18n-ok: nombre de producto
    ui.horizontal(|ui| {
        view::run_primary(app, ui, &format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("hf-mfu-info")), "hf mfu info", "hf mfu", "info");
        view::run_btn(app, ui, &format!("{}  {}", ic::DOWNLOAD, tr!("hf-mfu-dump")), "hf mfu dump", "hf mfu", "dump");
        view::run_btn(app, ui, &format!("{}  NDEF", ic::TAG), "hf mfu ndefread", "hf mfu", "ndefread");
        view::spinner_if(app, ui, "hf mfu");
    });
    ui.add_space(8.0);
    if let Some(i) = app.hf.mfu.info.clone() {
        view::card_view(ui, &t, &i.card(), "mfu");
        ui.add_space(8.0);
    }
    if let Some(l) = super::out(app, "hf mfu", "ndefread").cloned() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, "NDEF");
            view::ndef_block(ui, &t, &l);
            view::raw(ui, &t, &l, "mfundef");
        });
        ui.add_space(8.0);
    }
    crate::ui::context::panel(app, ui, "hf mfu", None);
    super::verify_card(app, ui, "hf mfu");
    dump_card(app, ui);
    pwd_card(app, ui);
    emu_card(app, ui);
    super::all_commands(app, ui, "hf mfu");
}

fn dump_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.horizontal(|ui| {
        if ui.add_enabled(!app.hf.dlg.is_open(), egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump")))).clicked() {
            view::open_file(app, ui.ctx(), "mfu-open", &["bin", "json", "eml", "nfc"]);
        }
        if let Some(d) = app.hf.mfu.dump.clone()
            && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
        {
            let name = format!("hf-mfu-{}-dump.bin", d.uid());
            let filters = [("bin", "bin"), ("JSON", "json"), ("EML", "eml"), ("Flipper .nfc", "nfc")]; // i18n-ok: formatos
            view::save_file(app, ui.ctx(), &name, &filters, move |ext| {
                Ok(match ext {
                    "json" => d.to_json().into_bytes(),
                    "eml" => d.to_eml().into_bytes(),
                    "nfc" => d.to_flipper().into_bytes(),
                    _ => d.to_bin(),
                })
            });
        }
        if let Some(p) = &app.hf.mfu.dump_path {
            ui.label(RichText::new(p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()).monospace().color(t.muted));
        }
    });
    view::flipper_note(ui, &t, crate::hf::Flipper::Full);
    ui.add_space(6.0);
    let Some(d) = app.hf.mfu.dump.clone() else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::subheading(ui, &t, &format!("{} · UID {}", d.model().label(), d.uid()));
        });
        view::mem_view(ui, &t, &d.mem(), "mfu", 0);
        if let Some(n) = d.ndef_message() {
            ui.label(RichText::new(tr!("hf-ndef-bytes", n = n.len())).color(t.secondary));
            if let Ok(records) = crate::ndef::parse_message(&n) {
                crate::ui::ndef::show(ui, &t, &records);
            }
        }
    });
    ui.add_space(8.0);
}

/// Cierre del diálogo de abrir: lista vacía = cancelado.
pub fn apply_open(s: &mut super::HfState, paths: &[PathBuf]) -> Result<Option<PathBuf>, String> {
    let Some(p) = paths.first() else { return Ok(None) };
    s.mfu.dump = Some(load(p)?);
    s.mfu.dump_path = Some(p.clone());
    Ok(Some(p.clone()))
}

fn load(p: &std::path::Path) -> Result<Dump, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "json" => Dump::from_json(&String::from_utf8_lossy(&b)),
        "eml" => Dump::from_eml(&String::from_utf8_lossy(&b)),
        "nfc" => Dump::from_flipper(&String::from_utf8_lossy(&b)),
        _ => Dump::from_bin(&b),
    }
}

/// UID de 7 bytes escrito por el usuario (admite espacios, `:` y `-`).
fn pwdgen_uid(s: &str) -> Option<[u8; 7]> {
    crate::hf::unhex(s.trim()).and_then(|b| b.try_into().ok())
}

fn pwd_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-pwdgen-title"));
        ui.label(RichText::new(tr!("hf-pwdgen-hint")).color(t.muted));
        ui.horizontal(|ui| {
            if app.hf.mfu.pwd_uid.is_empty()
                && let Some(u) = app.hf.mfu.info.as_ref().and_then(|i| i.uid.clone())
            {
                app.hf.mfu.pwd_uid = u;
            }
            ui.add(egui::TextEdit::singleline(&mut app.hf.mfu.pwd_uid).font(egui::TextStyle::Monospace).hint_text("04B2A7AA3F4F80").desired_width(170.0));
            let u = pwdgen_uid(&app.hf.mfu.pwd_uid);
            let ok = u.is_some();
            // Se envía el UID normalizado, nunca el texto tal cual (separadores, espacios…).
            let uid = u.map(|b| crate::hf::hex(&b)).unwrap_or_default();
            if ui.add_enabled(ok && !app.busy() && app.session.is_some(), egui::Button::new(tr!("hf-pwdgen-run"))).on_hover_text(format!("hf mfu pwdgen -u {uid}")).clicked() {
                view::start(app, &format!("hf mfu pwdgen -u {uid}"), "hf mfu", "pwdgen");
            }
            if let Some(u) = u {
                ui.label(RichText::new(format!("Amiibo: {} / PACK 8080", crate::hf::hex(&mfu::amiibo_pwd(&u)))).monospace().color(t.secondary)); // i18n-ok: nombre de producto
            }
        });
        if !app.hf.mfu.pwdgen.is_empty() {
            egui::Grid::new("pwdgen").num_columns(3).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                for (n, p, k) in &app.hf.mfu.pwdgen {
                    ui.label(n);
                    ui.label(RichText::new(p).monospace());
                    ui.label(RichText::new(k).monospace().color(t.muted));
                    ui.end_row();
                }
            });
        }
        if app.hf.mfu.info.as_ref().is_some_and(|i| i.model == Model::UlC) {
            ui.add_space(6.0);
            ui.label(RichText::new(tr!("hf-ulc-defaults")).color(t.muted));
            for k in mfu::ULC_DEFAULT_KEYS {
                ui.label(RichText::new(k).monospace().small());
            }
        }
    });
    ui.add_space(8.0);
}

fn emu_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(d) = app.hf.mfu.dump.clone() else { return };
    let Some(ty) = d.model().sim_type() else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-emu-title"));
        ui.label(RichText::new(tr!("hf-mfu-emu-hint", t = ty as u32)).color(t.muted));
        let ok = app.connected() && !app.busy();
        ui.horizontal(|ui| {
            if ui.add_enabled(ok, egui::Button::new(format!("{}  {}", ic::UPLOAD, tr!("hf-eload")))).clicked()
                && let Some(p) = view::temp_file(&format!("pm3-studio-emu-{}.bin", d.uid()), &d.to_bin())
            {
                view::start(app, &format!("hf mfu eload -f {}", crate::session::quote_path(&p.display().to_string())), "hf mfu", "eload");
            }
            let cmd = format!("hf mfu sim -t {ty}");
            if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), ok).on_hover_text(&cmd).clicked() {
                view::sim(app, &cmd, "hf mfu sim");
            }
        });
    });
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_pwdgen_sends_normalized_uid() {
        let u = pwdgen_uid(" 04:b2 a7-aa 3f4f80 ").unwrap();
        assert_eq!(crate::hf::hex(&u), "04B2A7AA3F4F80");
        assert!(pwdgen_uid("04B2A7AA3F4F").is_none());
        assert!(pwdgen_uid("04B2A7AA3F4F80;hw tune").is_none());
    }
}
