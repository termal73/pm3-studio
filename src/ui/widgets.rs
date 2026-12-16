//! Piezas de interfaz compartidas: cabeceras, banners, estados vacíos,
//! pares clave/valor y el formulario generado para cualquier orden.

use crate::commands::{self, Command, FormState, ValueKind};
use crate::icons as ic;
use crate::theme::{Tokens, blend};
use crate::tr;
use eframe::egui::{self, Color32, RichText, Vec2};

/// Título de pantalla. Uno por sección; las subsecciones usan `subheading`.
pub fn header(ui: &mut egui::Ui, t: &Tokens, title: &str) {
    header_with(ui, t, title, |_| {});
}

/// Título con contenido alineado a la derecha (estado, acciones de la pantalla).
pub fn header_with(ui: &mut egui::Ui, t: &Tokens, title: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).heading().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(18.0);
}

pub fn subheading(ui: &mut egui::Ui, t: &Tokens, s: &str) {
    ui.label(RichText::new(s).family(t.heading_family()).size(17.0).color(t.text));
    ui.add_space(2.0);
}

pub fn banner(ui: &mut egui::Ui, t: &Tokens, color: Color32, icon: &str, title: &str, body: &str, actions: impl FnOnce(&mut egui::Ui)) {
    let fill = blend(t.surface, color, 0.09);
    crate::theme::card_colored(ui, t, fill, fill, false, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(18.0).color(color));
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong().color(t.text));
                if !body.is_empty() {
                    ui.label(RichText::new(body).color(blend(t.muted, t.text, 0.3)));
                }
                ui.add_space(2.0);
                ui.horizontal(actions);
            });
        });
    });
}

/// Estado vacío: icono grande, frase y una acción.
pub fn empty(ui: &mut egui::Ui, t: &Tokens, icon: &str, title: &str, hint: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon).size(28.0).color(blend(t.muted, t.bg, 0.3)));
        ui.add_space(8.0);
        ui.label(RichText::new(title).family(t.heading_family()).size(16.0).color(t.text));
        if !hint.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new(hint).color(t.muted));
        }
    });
    ui.add_space(24.0);
}

pub fn kv(ui: &mut egui::Ui, t: &Tokens, k: &str, v: &str, mono: bool) {
    ui.label(RichText::new(k).color(t.muted));
    let mut r = RichText::new(v).color(t.text);
    if mono {
        r = r.monospace();
    }
    ui.label(r);
    ui.end_row();
}

pub fn kv_tip(ui: &mut egui::Ui, t: &Tokens, k: &str, tip: &str, v: &str, mono: bool) {
    ui.label(RichText::new(format!("{k} {}", ic::INFO)).color(t.muted)).on_hover_text(tip);
    let mut r = RichText::new(v).color(t.text);
    if mono {
        r = r.monospace().size(14.5);
    }
    ui.label(r);
    ui.end_row();
}

pub fn primary(ui: &mut egui::Ui, t: &Tokens, text: &str, enabled: bool) -> egui::Response {
    let b = egui::Button::new(RichText::new(text).color(t.on_accent).strong()).fill(t.accent).min_size(Vec2::new(0.0, 32.0));
    ui.add_enabled(enabled, b)
}

/// Botón que solo lleva el acento cuando es la acción principal de la pantalla.
pub fn action(ui: &mut egui::Ui, t: &Tokens, text: &str, enabled: bool, main: bool) -> egui::Response {
    if main { primary(ui, t, text, enabled) } else { ui.add_enabled(enabled, egui::Button::new(text).min_size(Vec2::new(0.0, 32.0))) }
}

pub fn danger(ui: &mut egui::Ui, t: &Tokens, text: &str, enabled: bool) -> egui::Response {
    let b = egui::Button::new(RichText::new(format!("{}  {text}", ic::WARNING)).color(t.danger)).stroke(egui::Stroke::new(1.0, t.danger)).min_size(Vec2::new(0.0, 32.0));
    ui.add_enabled(enabled, b)
}

/// Etiqueta de estado: texto pequeño en el color del estado, sin píldora.
pub fn badge(ui: &mut egui::Ui, _t: &Tokens, text: &str, color: Color32) {
    ui.label(RichText::new(text).small().color(color));
}

pub fn spinner_label(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().color(t.accent));
        ui.label(RichText::new(text).color(t.muted));
    });
}

/// Pares clave/valor de la salida del cliente (`Clave....... valor`).
pub fn output_kv(lines: &[String]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|l| crate::parse::kv(crate::ansi::strip_level(l)))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty() && k.len() < 40)
        .collect()
}

/// Formulario tipado generado desde commands.json. Devuelve la línea si es válida.
pub fn command_form(ui: &mut egui::Ui, t: &Tokens, cmd: &Command, st: &mut FormState, id: &str) -> Result<String, Vec<(usize, String)>> {
    egui::Grid::new(("form", id, cmd.name.as_str())).num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        for (i, o) in cmd.options.iter().enumerate() {
            if o.is_help() {
                continue;
            }
            let mut name = RichText::new(o.display_name()).monospace().color(if o.required { t.accent } else { t.text });
            if o.required {
                name = name.strong();
            }
            ui.label(name).on_hover_text(&o.description);
            if o.is_flag() {
                ui.checkbox(&mut st.checked[i], RichText::new(&o.description).color(t.muted));
            } else {
                ui.vertical(|ui| {
                    if !o.choices.is_empty() {
                        let cur = if st.values[i].is_empty() { tr!("choose") } else { st.values[i].clone() };
                        egui::ComboBox::from_id_salt(("cb", id, i)).selected_text(cur).show_ui(ui, |ui| {
                            ui.selectable_value(&mut st.values[i], String::new(), "—");
                            for c in &o.choices {
                                ui.selectable_value(&mut st.values[i], c.clone(), c);
                            }
                        });
                    } else {
                        let hint = match o.kind {
                            Some(ValueKind::Hex) => o.hex_len.as_ref().map(|l| format!("hex · {}", l.describe())).unwrap_or_else(|| "hex".into()),
                            Some(ValueKind::Number) => tr!("hint-number"),
                            Some(ValueKind::File) => tr!("hint-file"),
                            Some(ValueKind::Binary) => "0101…".into(),
                            _ => o.placeholder.clone().unwrap_or_default(),
                        };
                        ui.horizontal(|ui| {
                            let mono = matches!(o.kind, Some(ValueKind::Hex) | Some(ValueKind::Number) | Some(ValueKind::Binary));
                            let mut te = egui::TextEdit::singleline(&mut st.values[i]).hint_text(hint).desired_width(260.0);
                            if mono {
                                te = te.font(egui::TextStyle::Monospace);
                            }
                            ui.add(te);
                            // [A] diálogo no bloqueante (crate::filedlg), con clave por formulario y opción
                            let key = format!("form-file-{id}-{i}");
                            if o.kind == Some(ValueKind::File) && ui.add_enabled(!crate::filedlg::is_open_keyed(&key), egui::Button::new(ic::FOLDER_OPEN)).on_hover_text(tr!("pick-file")).clicked() {
                                crate::filedlg::open_keyed(ui.ctx(), &key, crate::filedlg::Pick::Open, rfd::FileDialog::new().set_directory(crate::platform::dumps_dir()));
                            }
                            if let Some(p) = crate::filedlg::take_keyed(&key).and_then(|v| v.into_iter().next()) {
                                st.values[i] = p.to_string_lossy().to_string();
                            }
                            // [/A]
                        });
                    }
                    ui.label(RichText::new(&o.description).small().color(t.muted));
                    if let Err(e) = commands::validate_value(o, &st.values[i]) {
                        ui.label(RichText::new(e).small().color(t.danger));
                    }
                });
            }
            ui.end_row();
        }
    });
    commands::build_line(cmd, st)
}

pub fn mono_block(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    egui::Frame::new().fill(if t.is_cyber() { t.bg } else { blend(t.bg, t.surface, 0.5) }).corner_radius(t.small_radius()).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).monospace().color(t.secondary));
    });
}
