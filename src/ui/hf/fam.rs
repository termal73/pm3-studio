//! Extras por familia sobre el panel genérico: decodificadores que
//! enriquecen la ficha (`enrich`) y herramientas propias (`extra`).

use eframe::egui::{self, RichText};

use super::view;
use crate::hf::{Card, HfJob, Tone, hex, unhex};
use crate::icons as ic;
use crate::tr;
use crate::ui::widgets as w;
use crate::ui::{App, Job, ToastKind};

#[derive(Default)]
pub struct FamUi {
    pub n424: N424Ui,
    pub i15: Option<crate::hf::iso15::Info>,
    pub d15: Option<crate::hf::iso15::Dump>,
    pub icl: Option<crate::hf::iclass::Dump>,
    /// Familia que abrió el selector "fam-open".
    pub open_for: String,
}

pub struct N424Ui {
    pub files: Vec<crate::hf::ntag424::FileSettings>,
    pub url: String,
    pub meta_key: String,
    pub file_key: String,
    pub result: Option<Result<crate::hf::ntag424::SunResult, &'static str>>,
    pub tpl: String,
    pub auth_key: String,
    pub meta_no: u8,
    pub file_no: u8,
    /// La clave de fábrica (todo ceros) autentica la clave 0.
    pub factory: Option<bool>,
}

impl Default for N424Ui {
    fn default() -> Self {
        N424Ui {
            files: Vec::new(),
            url: String::new(),
            meta_key: String::new(),
            file_key: String::new(),
            result: None,
            tpl: "https://example.com/t?e={picc}&c={cmac}".into(), // i18n-ok: plantilla de URL
            auth_key: String::new(),
            meta_no: 2,
            file_no: 1,
            factory: None,
        }
    }
}

const ZERO_KEY: &str = "00000000000000000000000000000000";

/// Ajusta la ficha genérica con lo que sabe decodificar cada familia.
pub fn enrich(app: &mut App, fam: &str, step: &str, lines: &[String], c: &mut Card) {
    use crate::hf::{iclass, iso15};
    match (fam, step) {
        ("hf 15", "info" | "reader") => {
            let i = iso15::parse_info(lines);
            if !i.uid.is_empty() {
                *c = i.card();
                app.hf.fam.i15 = Some(i);
            }
        }
        ("hf 15", "dump" | "view" | "rdmulti") => {
            if let Some(d) = iso15::Dump::from_table(app.hf.fam.i15.as_ref(), lines) {
                app.hf.mems.insert(fam.into(), d.mem());
                app.hf.fam.d15 = Some(d);
            }
        }
        ("hf iclass", "info" | "reader") => {
            let i = iclass::parse_info(lines);
            if !i.csn.is_empty() {
                *c = i.card();
            }
        }
        ("hf iclass", "chk") => {
            if let Some(k) = iclass::chk_key(lines) {
                c.push(crate::hf::Field::key("hf-f-aa1key", k).mono());
                c.badge("hf-key-found", Tone::Good);
            }
        }
        ("hf iclass", "dump" | "view") => {
            if let Some(d) = iclass::Dump::from_table(lines) {
                set_iclass(app, d, c);
            }
        }
        _ => {}
    }
    if fam == "hf ntag424" {
        match step {
            "getfs" => {
                for f in crate::hf::ntag424::parse_getfs(lines) {
                    let n = &mut app.hf.fam.n424.files;
                    n.retain(|x| x.file != f.file);
                    n.push(f);
                }
                app.hf.fam.n424.files.sort_by_key(|f| f.file);
                *c = crate::hf::ntag424::card(&app.hf.fam.n424.files);
            }
            "auth" => {
                let ok = lines
                    .iter()
                    .any(|l| l.contains("Auth key") && l.contains("ok")); // i18n-ok: salida del cliente
                app.hf.fam.n424.factory = Some(ok);
                if ok {
                    c.badge("hf-n424-factory", Tone::Warn);
                }
            }
            "read" => {
                // El fichero NDEF suele ser libre: si contiene una URL, se ofrece para verificar.
                let bytes: Vec<u8> = lines
                    .iter()
                    .flat_map(|l| {
                        crate::hf::leading_hex(
                            crate::ansi::strip_level(l).split('|').next().unwrap_or(""),
                        )
                    })
                    .collect();
                let text = String::from_utf8_lossy(&bytes).to_string();
                if let Some(i) = text.find("http").or_else(|| text.find("?e=")) {
                    let url: String = text[i..]
                        .chars()
                        .take_while(|ch| ch.is_ascii_graphic())
                        .collect();
                    app.hf.fam.n424.url = url;
                }
            }
            _ => {}
        }
    }
}

/// Herramientas propias de la familia, debajo de la ficha.
pub fn extra(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    match prefix {
        "hf ntag424" => ntag424(app, ui),
        "hf 15" | "hf iclass" => dump_bar(app, ui, prefix),
        _ => {}
    }
}

fn set_iclass(app: &mut App, d: crate::hf::iclass::Dump, c: &mut Card) {
    let k = d.kind();
    c.badges
        .retain(|b| !matches!(b.text, crate::hf::Label::Key(s) if s.starts_with("hf-iclass-")));
    c.badge(
        k.key(),
        if k == crate::hf::iclass::Kind::Se {
            Tone::Warn
        } else {
            Tone::Normal
        },
    );
    let sio = d.sio_blocks();
    if !sio.is_empty() {
        c.push(crate::hf::Field::raw(
            tr!("hf-f-sio"),
            tr!("hf-sio-blocks", from = sio.start, to = sio.end - 1),
        ));
    }
    app.hf.mems.insert("hf iclass".into(), d.mem());
    app.hf.fam.icl = Some(d);
}

/// Abrir / guardar volcados de ISO 15693 e iCLASS en todos sus formatos.
fn dump_bar(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    let iclass = prefix == "hf iclass";
    ui.horizontal(|ui| {
        let exts: &[&str] = if iclass {
            &["bin", "json", "eml", "picopass"]
        } else {
            &["bin", "json", "nfc"]
        };
        if ui
            .add_enabled(
                !app.hf.dlg.is_open(),
                egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump"))),
            )
            .clicked()
        {
            app.hf.fam.open_for = prefix.to_string();
            view::open_file(app, ui.ctx(), "fam-open", exts);
        }
        if iclass {
            if let Some(d) = app.hf.fam.icl.clone()
                && ui
                    .button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as")))
                    .clicked()
            {
                let name = format!("hf-iclass-{}-dump.bin", hex(d.block(0).unwrap_or(&[])));
                let filters = [
                    ("bin", "bin"),
                    ("JSON", "json"),
                    ("EML", "eml"),
                    ("Flipper .picopass", "picopass"),
                ]; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), &name, &filters, move |ext| {
                    Ok(match ext {
                        "json" => d.to_json().into_bytes(),
                        "eml" => d.to_eml().into_bytes(),
                        "picopass" => d.to_picopass().into_bytes(),
                        _ => d.to_bin(),
                    })
                });
            }
        } else if let Some(d) = app.hf.fam.d15.clone()
            && ui
                .button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as")))
                .clicked()
        {
            let name = format!("hf-15-{}-dump.json", hex(&d.uid));
            let filters = [("JSON", "json"), ("bin", "bin"), ("Flipper .nfc", "nfc")]; // i18n-ok: formatos
            view::save_file(app, ui.ctx(), &name, &filters, move |ext| {
                Ok(match ext {
                    "bin" => d.to_bin(),
                    "nfc" => d.to_flipper().into_bytes(),
                    _ => d.to_json().into_bytes(),
                })
            });
        }
    });
    ui.add_space(8.0);
}

/// Carga el volcado elegido en "fam-open" (familia en `open_for`).
pub fn apply_open(app: &mut App, paths: &[std::path::PathBuf]) -> Result<(), String> {
    use crate::hf::{iclass, iso15};
    let Some(p) = paths.first() else {
        return Ok(());
    };
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let text = || String::from_utf8_lossy(&b).to_string();
    if app.hf.fam.open_for == "hf iclass" {
        let d = match ext.as_str() {
            "json" => iclass::Dump::from_json(&text())?,
            "eml" => iclass::Dump::from_eml(&text())?,
            "picopass" => iclass::Dump::from_picopass(&text())?,
            _ => iclass::Dump::from_bin(&b)?,
        };
        let mut c = app.hf.cards.remove("hf iclass").unwrap_or_else(|| Card {
            title: Some("iCLASS / Picopass".into()),
            found: true,
            ..Default::default()
        }); // i18n-ok: producto
        set_iclass(app, d, &mut c);
        app.hf.cards.insert("hf iclass".into(), c);
    } else {
        let d = match ext.as_str() {
            "json" => iso15::Dump::from_json(&text())?,
            "nfc" => iso15::Dump::from_flipper(&text())?,
            _ => iso15::Dump::from_bin(
                &b,
                app.hf
                    .fam
                    .i15
                    .as_ref()
                    .and_then(|i| i.block_size)
                    .unwrap_or(4),
            ),
        };
        app.hf.mems.insert("hf 15".into(), d.mem());
        app.hf.fam.d15 = Some(d);
    }
    Ok(())
}

fn key16(s: &str) -> Option<[u8; 16]> {
    unhex(s.trim()).and_then(|b| b.try_into().ok())
}

fn ntag424(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    // Ajustes de los tres ficheros estándar y prueba de la clave de fábrica.
    ui.horizontal_wrapped(|ui| {
        for n in 1..=3 {
            view::run_btn(
                app,
                ui,
                &tr!("hf-n424-getfs", n = n),
                &format!("hf ntag424 getfs --fileno {n}"),
                "hf ntag424",
                "getfs",
            );
        }
        view::run_btn(
            app,
            ui,
            &tr!("hf-n424-read-ndef"),
            "hf ntag424 read --fileno 2 -l 128 -m plain",
            "hf ntag424",
            "read",
        );
        view::run_btn(
            app,
            ui,
            &tr!("hf-n424-try-factory"),
            &format!("hf ntag424 auth --keyno 0 -k {ZERO_KEY}"),
            "hf ntag424",
            "auth",
        );
        view::spinner_if(app, ui, "hf ntag424");
    });
    if app.hf.fam.n424.factory == Some(true) {
        ui.label(RichText::new(tr!("hf-n424-factory-body")).color(t.warning));
    }
    ui.add_space(8.0);

    // Verificar SUN en local.
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-sun-title"));
        let n = &mut app.hf.fam.n424;
        ui.add(
            egui::TextEdit::singleline(&mut n.url)
                .hint_text(tr!("hf-sun-url"))
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        let p = crate::hf::ntag424::parse_sun_url(&n.url);
        if !n.url.is_empty() {
            let (txt, col) = if p.is_sun() {
                (tr!("hf-sun-is"), t.secondary)
            } else {
                (tr!("hf-sun-not"), t.muted)
            };
            ui.label(RichText::new(txt).small().color(col));
        }
        egui::Grid::new("sunkeys")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new(tr!("hf-sun-meta-key")).color(t.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut n.meta_key)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(tr!("hf-aes-hint"))
                        .desired_width(300.0),
                );
                ui.end_row();
                ui.label(RichText::new(tr!("hf-sun-file-key")).color(t.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut n.file_key)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(tr!("hf-aes-hint"))
                        .desired_width(300.0),
                );
                ui.end_row();
            });
        let keys = (key16(&n.meta_key), key16(&n.file_key));
        if ui
            .add_enabled(
                p.is_sun() && keys.0.is_some() && keys.1.is_some(),
                egui::Button::new(format!("{}  {}", ic::SEAL_CHECK, tr!("hf-sun-verify"))),
            )
            .clicked()
            && let (Some(m), Some(f)) = keys
        {
            n.result = Some(crate::hf::ntag424::verify_sun(&m, &f, &p));
        }
        match &n.result {
            Some(Ok(r)) => {
                let (txt, col) = if r.mac_ok {
                    (tr!("hf-sun-valid"), t.success)
                } else {
                    (tr!("hf-sun-invalid"), t.danger)
                };
                ui.label(RichText::new(txt).strong().color(col));
                w::kv(ui, &t, "UID", &hex(&r.uid), true); // i18n-ok: término técnico
                w::kv(ui, &t, &tr!("hf-sun-ctr"), &r.ctr.to_string(), true);
                if let Some(d) = &r.file_data {
                    w::kv(
                        ui,
                        &t,
                        &tr!("hf-sun-file-data"),
                        &String::from_utf8_lossy(d),
                        true,
                    );
                }
            }
            Some(Err(e)) => {
                ui.label(RichText::new(tr!(e)).color(t.danger));
            }
            None => {}
        }
    });
    ui.add_space(8.0);

    // Asistente "Configurar SUN".
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-sunw-title"));
        ui.label(RichText::new(tr!("hf-sunw-hint")).color(t.muted));
        let n = &mut app.hf.fam.n424;
        ui.add(
            egui::TextEdit::singleline(&mut n.tpl)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        egui::Grid::new("sunw")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new(tr!("hf-sunw-auth")).color(t.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut n.auth_key)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(tr!("hf-aes-hint"))
                        .desired_width(300.0),
                );
                ui.end_row();
                ui.label(RichText::new(tr!("hf-sunw-meta-no")).color(t.muted));
                ui.add(egui::DragValue::new(&mut n.meta_no).range(0..=4));
                ui.end_row();
                ui.label(RichText::new(tr!("hf-sunw-file-no")).color(t.muted));
                ui.add(egui::DragValue::new(&mut n.file_no).range(0..=4));
                ui.end_row();
            });
        let layout = crate::hf::ntag424::sun_layout(&n.tpl);
        let cmds = match (&layout, key16(&n.auth_key)) {
            (Ok(l), Some(_)) => {
                ui.label(
                    RichText::new(tr!(
                        "hf-sunw-offsets",
                        picc = l.picc_offset,
                        mac = l.mac_offset
                    ))
                    .monospace()
                    .color(t.text),
                );
                Some(crate::hf::ntag424::sun_commands(
                    l,
                    n.auth_key.trim(),
                    n.meta_no,
                    n.file_no,
                ))
            }
            (Err(e), _) => {
                ui.label(RichText::new(tr!(e)).color(t.danger));
                None
            }
            _ => None,
        };
        if let Some(c) = &cmds {
            w::mono_block(
                ui,
                &t,
                &c.iter()
                    .map(|l| format!("pm3 --> {l}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        let ok = app.connected() && !app.busy() && cmds.is_some();
        if w::danger(
            ui,
            &t,
            &format!("{}  {}", ic::PENCIL_SIMPLE, tr!("hf-sunw-apply")),
            ok,
        )
        .clicked()
            && let Some(c) = cmds
        {
            if app.settings.dry_run {
                for l in &c {
                    app.push_console_text(&format!("pm3 --> {l}\n{}\n", tr!("dry-run-skipped")));
                }
                app.toast(tr!("dry-run-skipped"), ToastKind::Info);
            } else {
                let jobs = vec![
                    (
                        c[0].clone(),
                        Job::HfX(HfJob {
                            fam: "hf ntag424".into(),
                            step: "write:hf ntag424 write".into(),
                        }),
                    ), // i18n-ok: paso interno
                    (
                        c[1].clone(),
                        Job::HfX(HfJob {
                            fam: "hf ntag424".into(),
                            step: "write:hf ntag424 changefs".into(),
                        }),
                    ), // i18n-ok: paso interno
                ];
                app.hf
                    .pending_write
                    .insert("hf ntag424 changefs".into(), c[1].clone());
                app.ask_confirm(
                    tr!("hf-sunw-confirm-title"),
                    format!(
                        "{}\n\npm3 --> {}\npm3 --> {}",
                        tr!("hf-sunw-confirm"),
                        c[0],
                        c[1]
                    ),
                    jobs,
                    None,
                );
            }
        }
    });
    ui.add_space(8.0);
}
