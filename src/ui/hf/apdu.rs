//! Panel ISO 14443-A: `hf 14a info` y consola APDU (`hf 14a apdu`) con el
//! decodificador de palabras de estado ISO 7816 y el árbol BER-TLV.

use super::view;
use crate::ui::widgets as w;
use super::Family;
use crate::ui::App;
use crate::hf::apdu::{self, Tlv};
use crate::icons as ic;
use crate::tr;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct ApduUi {
    pub input: String,
    /// Historial: (petición, respuesta, SW).
    pub log: Vec<(String, Option<Vec<u8>>)>,
    pub keep_field: bool,
    pub aid: String,
}

pub fn on_result(app: &mut App, step: &str, lines: &[String]) {
    let req = step.strip_prefix("apdu:").unwrap_or("").to_string();
    let resp = apdu::parse_apdu_output(lines);
    app.hf.apdu.log.push((req, resp));
    if app.hf.apdu.log.len() > 200 {
        app.hf.apdu.log.remove(0);
    }
}

pub fn panel(app: &mut App, ui: &mut egui::Ui, f: &Family) {
    let t = app.t.clone();
    super::family_panel_head(app, ui, f);
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-apdu-title"));
        ui.label(RichText::new(tr!("hf-apdu-hint")).color(t.muted));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("AID").color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut app.hf.apdu.aid).font(egui::TextStyle::Monospace).hint_text("A0000000031010").desired_width(200.0));
            if ui.button(tr!("hf-apdu-select")).on_hover_text(tr!("hf-apdu-select-tip")).clicked()
                && let Some(a) = crate::hf::unhex(&app.hf.apdu.aid)
            {
                app.hf.apdu.input = apdu::select_aid_apdu(&a);
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("APDU").color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut app.hf.apdu.input).font(egui::TextStyle::Monospace).hint_text("00A4040007A000000003101000").desired_width(360.0));
            ui.checkbox(&mut app.hf.apdu.keep_field, tr!("hf-apdu-keep")).on_hover_text("-k");
            let hex: String = app.hf.apdu.input.chars().filter(|c| !c.is_whitespace()).collect();
            let valid = crate::hf::unhex(&hex).is_some_and(|b| b.len() >= 4);
            let first = app.hf.apdu.log.is_empty() || !app.hf.apdu.keep_field;
            if ui.add_enabled(valid && app.connected() && !app.busy(), egui::Button::new(format!("{}  {}", ic::PLAY, tr!("hf-apdu-send")))).clicked() {
                let mut cmd = String::from("hf 14a apdu");
                if first {
                    cmd += " -s";
                }
                if app.hf.apdu.keep_field {
                    cmd += " -k";
                }
                cmd += &format!(" -d {hex}");
                view::start(app, &cmd, "hf 14a", &format!("apdu:{hex}"));
            }
        });
        ui.add_space(8.0);
        let log = app.hf.apdu.log.clone();
        egui::ScrollArea::vertical().id_salt("apdulog").max_height(320.0).stick_to_bottom(true).show(ui, |ui| {
            for (i, (req, resp)) in log.iter().enumerate() {
                ui.label(RichText::new(format!(">>> {req}")).monospace().color(t.secondary));
                match resp.as_ref().and_then(|r| apdu::split_response(r)) {
                    Some((data, s1, s2)) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("<<< {} {s1:02X}{s2:02X}", crate::hf::hex(data))).monospace());
                            let col = if apdu::sw_ok(s1, s2) { t.success } else { t.danger };
                            w::badge(ui, &t, &apdu::sw_text(s1, s2), col);
                        });
                        if let Ok(tlv) = apdu::parse_ber_tlv(data)
                            && !tlv.is_empty()
                        {
                            egui::CollapsingHeader::new(tr!("hf-tlv-tree")).id_salt(("tlv", i)).show(ui, |ui| tlv_tree(ui, &t, &tlv, false));
                        }
                    }
                    None => {
                        ui.label(RichText::new(format!("<<< {}", tr!("hf-apdu-noresp"))).color(t.danger));
                    }
                }
                ui.add_space(4.0);
            }
        });
        if !log.is_empty() && ui.small_button(tr!("hf-clear")).clicked() {
            app.hf.apdu.log.clear();
        }
    });
    ui.add_space(8.0);
    super::family_panel_tail(app, ui, f);
}

/// Árbol TLV con nombres EMV y valores legibles (enmascarados si `!reveal`).
pub fn tlv_tree(ui: &mut egui::Ui, t: &crate::theme::Tokens, tlv: &[Tlv], reveal: bool) {
    for n in tlv {
        let name = crate::hf::emv::tag_name(n.tag);
        if n.constructed() {
            egui::CollapsingHeader::new(RichText::new(format!("{}  {name}", n.tag_hex())).monospace().color(t.accent)).id_salt(("tlvn", n.tag, n.value.len(), ui.next_auto_id())).default_open(true).show(ui, |ui| tlv_tree(ui, t, &n.children, reveal));
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(n.tag_hex()).monospace().color(t.accent));
                ui.label(RichText::new(name).color(t.muted));
                ui.label(RichText::new(crate::hf::emv::display_value(n, reveal)).monospace());
            });
        }
    }
}
