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
    pub felica: Option<crate::hf::felica::Info>,
    pub fl_services: Vec<crate::hf::felica::Service>,
    pub fl_lite: Vec<crate::hf::felica::LiteBlock>,
    pub fl_dump: Option<crate::hf::felica::LiteDump>,
    pub legic: Option<Vec<u8>>,
    pub b14: Option<crate::hf::iso14b::Info>,
    pub sr: Option<crate::hf::iso14b::SrDump>,
    pub des: Option<crate::hf::desfire::Info>,
    pub des_apps: Vec<crate::hf::desfire::App>,
    pub des_fs: Option<crate::hf::desfire::File>,
    /// Nombres de AID del cliente (se cargan una vez).
    pub aid_names: Option<std::collections::HashMap<String, String>>,
    pub mfp: Option<crate::hf::desfire::Plus>,
    pub topaz: Option<crate::hf::small::Topaz>,
    pub fudan: Option<crate::hf::small::Fudan>,
    pub lto: Vec<(usize, Vec<u8>)>,
    pub gallagher: Vec<crate::hf::small::Gallagher>,
    pub tf_url: String,
    pub e2e_extra: bool,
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
        ("hf felica", "info" | "reader" | "rqsyscode") => {
            let mut i = crate::hf::felica::parse_info(lines);
            if let Some(prev) = app.hf.fam.felica.clone() {
                if i.idm.is_empty() {
                    i.idm = prev.idm;
                }
                if i.pmm.is_empty() {
                    i.pmm = prev.pmm;
                }
                for s in prev.systems {
                    if !i.systems.iter().any(|x| x.0 == s.0) {
                        i.systems.push(s);
                    }
                }
            }
            if !i.idm.is_empty() || !i.systems.is_empty() {
                *c = i.card();
                app.hf.fam.felica = Some(i);
            }
        }
        ("hf felica", "dump") => {
            let s = crate::hf::felica::parse_dump(lines);
            if !s.is_empty() {
                app.hf.fam.fl_services = s;
            }
        }
        ("hf felica", "litedump") => {
            let b = crate::hf::felica::parse_litedump(lines);
            if !b.is_empty() {
                let d = crate::hf::felica::LiteDump::from_blocks(app.hf.fam.felica.as_ref(), &b);
                app.hf.mems.insert(fam.into(), lite_mem(&d));
                app.hf.fam.fl_dump = Some(d);
                app.hf.fam.fl_lite = b;
            }
        }
        ("hf legic", "reader") => {
            let r = crate::hf::legic::parse_reader(lines);
            if let Some(mcd) = r.mcd {
                c.title = Some(format!("LEGIC prime {}", r.size.and_then(crate::hf::legic::type_name).unwrap_or(""))); // i18n-ok: producto
                c.fields.retain(|f| !matches!(&f.label, crate::hf::Label::Raw(k) if k == "MCD" || k == "MSN" || k == "TYPE"));
                c.push(crate::hf::Field::raw("MCD", format!("{mcd:02X}")).mono()); // i18n-ok: término técnico
                c.push(crate::hf::Field::raw("MSN", crate::hf::hex_spaced(&r.msn)).mono()); // i18n-ok: término técnico
            }
        }
        ("hf legic", "info" | "view" | "dump") => {
            if let Some(data) = crate::hf::legic::parse_hex_table(lines) {
                set_legic(app, data, c);
            }
        }
        ("hf 14b", "info" | "reader") => {
            let i = crate::hf::iso14b::parse_info(lines);
            if i.kind != crate::hf::iso14b::Kind::None {
                *c = i.card();
                app.hf.fam.b14 = Some(i);
            }
        }
        ("hf 14b", "dump" | "view") => {
            let chip = app.hf.fam.b14.as_ref().and_then(|i| i.chip);
            if let Some(d) = crate::hf::iso14b::SrDump::from_table(chip, lines) {
                app.hf.mems.insert(fam.into(), d.mem());
                app.hf.fam.sr = Some(d);
            }
        }
        ("hf mfdes", "info") => {
            let i = crate::hf::desfire::parse_info(lines);
            if !i.uid.is_empty() {
                *c = i.card();
                app.hf.fam.des = Some(i);
            }
        }
        ("hf mfdes", "lsapp" | "getfilesettings") if app.hf.cards.contains_key(fam) => {
            // La ficha sigue siendo la de `info`; la salida va al explorador.
            *c = app.hf.cards[fam].clone();
            if step == "lsapp" {
                let a = crate::hf::desfire::parse_lsapp(lines);
                if !a.is_empty() {
                    app.hf.fam.des_apps = a;
                }
            } else {
                app.hf.fam.des_fs = crate::hf::desfire::parse_filesettings(lines);
            }
        }
        ("hf mfdes", "lsapp") => {
            let a = crate::hf::desfire::parse_lsapp(lines);
            if !a.is_empty() {
                app.hf.fam.des_apps = a;
            }
        }
        ("hf mfdes", "getfilesettings") => app.hf.fam.des_fs = crate::hf::desfire::parse_filesettings(lines),
        ("hf mfp", "info") => {
            let p = crate::hf::desfire::parse_plus(lines);
            if !p.uid.is_empty() {
                *c = p.card();
                app.hf.fam.mfp = Some(p);
            }
        }
        ("hf seos", "info") => {
            let s = crate::hf::small::parse_seos(lines);
            if s.adf.is_some() || s.rnd.is_some() || s.error.is_some() {
                *c = s.card();
            }
        }
        ("hf topaz", "info" | "reader" | "dump" | "view") => {
            let mut t = crate::hf::small::parse_topaz(lines);
            if let Some(prev) = &app.hf.fam.topaz {
                if t.uid.is_empty() {
                    t.uid = prev.uid.clone();
                    t.hr = prev.hr.clone();
                }
                if t.blocks.is_empty() {
                    t.blocks = prev.blocks.clone();
                }
            }
            if !t.uid.is_empty() {
                *c = t.card();
            }
            if !t.blocks.is_empty() {
                app.hf.mems.insert(fam.into(), t.mem());
            }
            app.hf.fam.topaz = Some(t);
        }
        ("hf cipurse", "info") => *c = crate::hf::small::parse_cipurse(lines).card(),
        ("hf fudan", "dump" | "view") => {
            let f = crate::hf::small::parse_fudan(lines);
            if !f.uid.is_empty() {
                *c = f.card();
            }
            if !f.blocks.is_empty() {
                app.hf.mems.insert(fam.into(), f.mem());
            }
            app.hf.fam.fudan = Some(f);
        }
        ("hf lto", "info" | "reader") => {
            let l = crate::hf::small::parse_lto(lines);
            if !l.uid.is_empty() {
                *c = l.card();
            }
        }
        ("hf lto", "rdbl") => {
            for (n, d) in crate::hf::small::parse_lto_blocks(lines) {
                let v = &mut app.hf.fam.lto;
                v.retain(|x| x.0 != n);
                v.push((n, d));
            }
            app.hf.fam.lto.sort_by_key(|x| x.0);
            let rows: Vec<(usize, Vec<u8>, bool)> = app.hf.fam.lto.iter().map(|(n, d)| (*n, d.clone(), false)).collect();
            app.hf.mems.insert(fam.into(), crate::hf::Mem::from_rows(32, &rows));
        }
        ("hf gallagher", "reader" | "decode") => {
            let g = crate::hf::small::parse_gallagher(lines);
            if !g.is_empty() {
                c.title = Some("Gallagher".into()); // i18n-ok: producto
                for x in &g {
                    if let Some(a) = &x.aid {
                        c.push(crate::hf::Field::raw("AID", a.clone()).mono()); // i18n-ok: término técnico
                    }
                    c.push(crate::hf::Field::key("hf-gal-region", format!("{} ({})", x.region, x.region as u32 - 'A' as u32)));
                    c.push(crate::hf::Field::key("hf-gal-facility", x.facility.to_string()));
                    c.push(crate::hf::Field::key("hf-gal-card", x.card.to_string()));
                    c.push(crate::hf::Field::key("hf-gal-issue", x.issue.to_string()));
                }
                app.hf.fam.gallagher = g;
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
                let ok = lines.iter().any(|l| l.contains("Auth key") && l.contains("ok")); // i18n-ok: salida del cliente
                app.hf.fam.n424.factory = Some(ok);
                if ok {
                    c.badge("hf-n424-factory", Tone::Warn);
                }
            }
            "read" => {
                // El fichero NDEF suele ser libre: si contiene una URL, se ofrece para verificar.
                // Primero con el analizador NDEF (registro URI); si no, buscando la URL en el texto.
                if let Some(url) = crate::hf::ndef_records(lines).and_then(|r| {
                    r.iter().find_map(|x| match x.decode() {
                        crate::ndef::Decoded::Uri(u) => Some(u),
                        _ => None,
                    })
                }) {
                    app.hf.fam.n424.url = url;
                    return;
                }
                let bytes: Vec<u8> = lines.iter().flat_map(|l| crate::hf::leading_hex(crate::ansi::strip_level(l).split('|').next().unwrap_or(""))).collect();
                let text = String::from_utf8_lossy(&bytes).to_string();
                if let Some(i) = text.find("http").or_else(|| text.find("?e=")) {
                    let url: String = text[i..].chars().take_while(|ch| ch.is_ascii_graphic()).collect();
                    app.hf.fam.n424.url = url;
                }
            }
            _ => {}
        }
    }
}

/// Herramientas propias de la familia, debajo de la ficha.
pub fn extra(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    // Modo e2e: las capturas enfocan las herramientas de la familia.
    if std::mem::take(&mut app.hf.fam.e2e_extra) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    match prefix {
        "hf ntag424" => ntag424(app, ui),
        "hf 15" | "hf iclass" | "hf legic" | "hf 14b" => dump_bar(app, ui, prefix),
        "hf felica" => felica(app, ui),
        "hf mfdes" => desfire(app, ui),
        "hf mfp" => mfp(app, ui),
        "hf thinfilm" => thinfilm(app, ui),
        "hf gallagher" => gallagher(app, ui),
        "hf topaz" | "hf fudan" | "hf lto" => dump_bar(app, ui, prefix),
        _ => {}
    }
    match prefix {
        "hf legic" => legic_segments(app, ui),
        "hf 14b" => sr_counters(app, ui),
        _ => {}
    }
}

fn lite_mem(d: &crate::hf::felica::LiteDump) -> crate::hf::Mem {
    let mut m = crate::hf::Mem::new(16, d.blocks.len());
    m.blocks = d.blocks.clone();
    for (i, (n, _)) in crate::hf::felica::LITE_BLOCKS.iter().enumerate() {
        m.roles[i] = match n {
            0x00..=0x0D => crate::hf::Role::Data,
            0x0E | 0x90 => crate::hf::Role::Counter,
            0x82 | 0x83 => crate::hf::Role::Uid,
            0x86 | 0x87 => crate::hf::Role::Key,
            0x88 => crate::hf::Role::Config,
            0x81 | 0x91 => crate::hf::Role::Signature,
            _ => crate::hf::Role::System,
        };
    }
    m
}

fn set_legic(app: &mut App, data: Vec<u8>, c: &mut Card) {
    match crate::hf::legic::decode(&data) {
        Ok(d) => {
            *c = d.card(data.len());
            app.hf.mems.insert("hf legic".into(), d.mem(&data));
        }
        Err(e) => app.toast(e, ToastKind::Error),
    }
    app.hf.fam.legic = Some(data);
}

/// Segmentos LEGIC: cabecera, protección y CRC, con los datos de cada uno.
fn legic_segments(app: &mut App, ui: &mut egui::Ui) {
    let Some(data) = app.hf.fam.legic.clone() else { return };
    let Ok(d) = crate::hf::legic::decode(&data) else { return };
    if d.segments.is_empty() {
        return;
    }
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-legic-segments"));
        egui::Grid::new("legicseg").num_columns(6).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
            for h in ["hf-legic-col-seg", "hf-legic-col-len", "hf-legic-col-state", "hf-legic-col-prot", "hf-legic-col-crc", "hf-legic-col-data"] {
                ui.label(RichText::new(tr!(h)).small().color(t.muted));
            }
            ui.end_row();
            for s in &d.segments {
                ui.label(RichText::new(s.num.to_string()).monospace());
                ui.label(s.len.to_string());
                let st = if s.valid { tr!("hf-legic-valid") } else { tr!("hf-legic-deleted") };
                ui.label(if s.last { format!("{st} · {}", tr!("hf-legic-last")) } else { st });
                let prot = format!("WRP {} · WRC {} · RD {}", s.wrp, s.wrc, u8::from(s.rd)); // i18n-ok: siglas
                ui.label(RichText::new(format!("{}  {prot}", if s.wrp > 0 { ic::LOCK_SIMPLE } else { ic::LOCK_SIMPLE_OPEN })).color(if s.wrp > 0 { t.warning } else { t.text }));
                ui.label(RichText::new(if s.crc_ok { "ok" } else { "fail" }).color(if s.crc_ok { t.success } else { t.danger })); // i18n-ok: estado de CRC
                let preview: Vec<u8> = s.data.iter().take(16).copied().collect();
                ui.label(RichText::new(format!("{}{}", crate::hf::hex_spaced(&preview), if s.data.len() > 16 { " …" } else { "" })).monospace().small());
                ui.end_row();
            }
        });
        ui.label(RichText::new(tr!("hf-legic-header-warn")).small().color(t.muted));
    });
    ui.add_space(8.0);
}

/// Contadores decrementales de las SRIX4K/SRI4K (bloques 5 y 6).
fn sr_counters(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = app.hf.fam.sr.clone() else { return };
    if matches!(d.chip, Some(0x2 | 0x4 | 0x6 | 0xC)) {
        return;
    }
    let t = app.t.clone();
    let counters = d.counters();
    if counters.is_empty() {
        return;
    }
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-14b-counters"));
        for (b, v) in counters {
            w::kv(ui, &t, &tr!("hf-14b-counter", n = b), &v.to_string(), true);
        }
        ui.label(RichText::new(tr!("hf-14b-counter-note")).small().color(t.muted));
    });
    ui.add_space(8.0);
}

/// FeliCa: servicios con sus atributos, historial de transporte y mapa Lite.
fn felica(app: &mut App, ui: &mut egui::Ui) {
    use crate::hf::felica as fl;
    let t = app.t.clone();
    let services = app.hf.fam.fl_services.clone();
    if !services.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-felica-services"));
            egui::Grid::new("flsvc").num_columns(4).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                for s in &services {
                    let a = s.attr();
                    ui.label(RichText::new(format!("{:04X}", s.code)).monospace());
                    ui.label(tr!(a.kind()));
                    if s.public {
                        ui.label(RichText::new(format!("{}  {}", ic::LOCK_SIMPLE_OPEN, tr!("hf-felica-public"))).color(t.text));
                    } else {
                        ui.label(RichText::new(format!("{}  {}", ic::LOCK_SIMPLE, tr!("hf-felica-auth"))).color(t.warning)).on_hover_text(tr!("hf-felica-auth-tip"));
                    }
                    ui.label(RichText::new(tr!("hf-felica-nblocks", n = s.blocks.len())).color(t.muted));
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
    }
    if let Some(h) = services.iter().find(|s| s.code == 0x090F) {
        let recs: Vec<fl::TransitRecord> = h.blocks.iter().filter_map(|(_, b)| fl::transit_record(b)).collect();
        if !recs.is_empty() {
            crate::theme::card(ui, &t, |ui| {
                ui.set_width(ui.available_width());
                w::subheading(ui, &t, &tr!("hf-felica-history"));
                egui::Grid::new("flhist").num_columns(6).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                    for h in ["hf-felica-col-date", "hf-felica-col-term", "hf-felica-col-proc", "hf-felica-col-in", "hf-felica-col-out", "hf-felica-col-bal"] {
                        ui.label(RichText::new(tr!(h)).small().color(t.muted));
                    }
                    ui.end_row();
                    for r in &recs {
                        ui.label(RichText::new(format!("{:04}-{:02}-{:02}", r.date.0, r.date.1, r.date.2)).monospace());
                        ui.label(RichText::new(format!("{:02X}", r.terminal)).monospace());
                        ui.label(RichText::new(format!("{:02X}", r.process)).monospace());
                        ui.label(RichText::new(format!("{:02X}-{:02X}", r.entry.0, r.entry.1)).monospace());
                        ui.label(RichText::new(format!("{:02X}-{:02X}", r.exit.0, r.exit.1)).monospace());
                        ui.label(RichText::new(r.balance.to_string()).monospace());
                        ui.end_row();
                    }
                });
                ui.label(RichText::new(tr!("hf-felica-history-note")).small().color(t.muted));
            });
            ui.add_space(8.0);
        }
    }
    let lite = app.hf.fam.fl_lite.clone();
    if !lite.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-felica-litemap"));
            egui::Grid::new("fllite").num_columns(3).striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                for b in &lite {
                    ui.label(RichText::new(format!("{:02X}", b.num)).monospace().color(t.muted));
                    ui.label(RichText::new(fl::lite_name(b.num).unwrap_or("?")).strong());
                    let txt = if b.status.0 != 0 { tr!("hf-felica-noread", s1 = format!("{:02X}", b.status.0), s2 = format!("{:02X}", b.status.1)) } else { b.text.join(" · ") };
                    ui.label(RichText::new(txt).monospace().small());
                    ui.end_row();
                }
            });
            ui.label(RichText::new(tr!("hf-felica-mc-warn")).small().color(t.warning));
        });
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!app.hf.dlg.is_open(), egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump")))).clicked() {
            app.hf.fam.open_for = "hf felica".into();
            view::open_file(app, ui.ctx(), "fam-open", &["json", "nfc"]);
        }
        if let Some(d) = app.hf.fam.fl_dump.clone()
            && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
        {
            let name = format!("hf-felica-{}-dump.json", hex(&d.idm));
            let filters = [("JSON", "json"), ("Flipper .nfc", "nfc")]; // i18n-ok: formatos
            view::save_file(app, ui.ctx(), &name, &filters, move |ext| Ok(if ext == "nfc" { d.to_flipper().into_bytes() } else { d.to_json().into_bytes() }));
        }
        if !services.is_empty() && ui.button(format!("{}  {}", ic::FILE_TEXT, tr!("hf-report-txt"))).clicked() {
            let idm = app.hf.fam.felica.as_ref().map(|i| hex(&i.idm)).unwrap_or_default();
            let report = felica_report(&services);
            view::save_file(app, ui.ctx(), &format!("hf-felica-{idm}.txt"), &[("TXT", "txt")], move |_| Ok(report.clone().into_bytes())); // i18n-ok: formato
        }
    });
    ui.add_space(8.0);
}

fn felica_report(services: &[crate::hf::felica::Service]) -> String {
    let mut s = String::new();
    for svc in services {
        s += &format!("{} {:04X} | {} | {}\n", tr!("hf-felica-service"), svc.code, tr!(svc.attr().kind()), if svc.public { tr!("hf-felica-public") } else { tr!("hf-felica-auth") });
        for (n, b) in &svc.blocks {
            s += &format!("  {n:04X} | {}\n", crate::hf::hex_spaced(b));
        }
    }
    s
}

/// DESFire: explorador de aplicaciones y ficheros con nombres de AID y derechos.
fn desfire(app: &mut App, ui: &mut egui::Ui) {
    use crate::hf::desfire as d;
    let t = app.t.clone();
    if app.hf.fam.aid_names.is_none() {
        let exe = crate::platform::client_candidates(app.settings.client_path.as_deref()).into_iter().find(|p| p.is_file());
        app.hf.fam.aid_names = Some(exe.and_then(|e| d::aid_json_near(&e)).map(|p| d::load_aid_names(&p)).unwrap_or_default());
    }
    ui.horizontal_wrapped(|ui| {
        view::run_btn(app, ui, &tr!("hf-des-explore"), "hf mfdes lsapp --no-auth --files", "hf mfdes", "lsapp");
        view::run_btn(app, ui, &tr!("hf-des-detect"), "hf mfdes detect", "hf mfdes", "detect");
        view::spinner_if(app, ui, "hf mfdes");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(info) = app.hf.fam.des.clone()
                && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
            {
                let r = d::Report::new(info, app.hf.fam.des_apps.clone());
                let names = app.hf.fam.aid_names.clone().unwrap_or_default();
                let filters = [("JSON", "json"), ("TXT", "txt")]; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), &format!("hf-mfdes-{}.json", hex(&r.info.uid)), &filters, move |ext| Ok(if ext == "txt" { r.to_txt(&names) } else { r.to_json() }.into_bytes()));
            }
            if ui.add_enabled(!app.hf.dlg.is_open(), egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump")))).clicked() {
                app.hf.fam.open_for = "hf mfdes".into();
                view::open_file(app, ui.ctx(), "fam-open", &["json"]);
            }
        });
    });
    ui.label(RichText::new(tr!("hf-des-explore-hint")).small().color(t.muted));
    ui.add_space(6.0);
    let names = app.hf.fam.aid_names.clone().unwrap_or_default();
    let product = app.hf.fam.des.as_ref().map(|i| i.version.product());
    if let Some(info) = app.hf.fam.des.clone()
        && !info.aids.is_empty()
    {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-des-aids"));
            egui::Grid::new("desaids").num_columns(2).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                for (aid, comment) in &info.aids {
                    ui.label(RichText::new(aid).monospace());
                    ui.label(names.get(aid).cloned().unwrap_or_else(|| comment.clone()));
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
    }
    let apps = app.hf.fam.des_apps.clone();
    if !apps.is_empty() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-des-apps"));
            for a in &apps {
                let name = names.get(&a.aid).cloned().unwrap_or_default();
                let short: String = if name.chars().count() > 64 { format!("{}…", name.chars().take(63).collect::<String>()) } else { name.clone() };
                let mut head = egui::text::LayoutJob::default();
                head.append(&a.aid, 0.0, egui::TextFormat { font_id: egui::FontId::monospace(13.0), color: t.text, ..Default::default() });
                head.append(&format!("   {short}"), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: t.muted, ..Default::default() });
                egui::CollapsingHeader::new(head).id_salt(("desapp", &a.aid)).default_open(apps.len() <= 3).show(ui, |ui| {
                    if short != name {
                        ui.label(RichText::new(&name).small().color(t.muted));
                    }
                    let mut rows: Vec<(String, String)> = Vec::new();
                    if let Some(k) = a.key_cnt {
                        rows.push((tr!("hf-f-keycnt"), k.to_string()));
                    }
                    if let Some(v) = &a.iso {
                        rows.push(("ISO ID".into(), v.clone())); // i18n-ok: término técnico
                    }
                    if let Some(v) = a.df_name.as_ref().filter(|v| !v.trim_matches(|c| c == '(' || c == ')' || c == ' ').is_empty()) {
                        rows.push(("DF name".into(), v.clone())); // i18n-ok: término técnico
                    }
                    rows.extend(a.rights.iter().cloned());
                    egui::Grid::new(("desappkv", &a.aid)).num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                        for (k, v) in &rows {
                            ui.label(RichText::new(k).color(t.muted));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    if a.files.is_empty() {
                        ui.label(RichText::new(tr!("hf-des-nofiles")).small().color(t.muted));
                        return;
                    }
                    egui::Grid::new(("desfiles", &a.aid)).num_columns(4).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                        for h in ["hf-des-col-file", "hf-des-col-type", "hf-des-col-comm", "hf-des-col-r", "hf-des-col-w", "hf-des-col-rw", "hf-des-col-ch"] {
                            ui.label(RichText::new(tr!(h)).small().color(t.muted));
                        }
                        ui.end_row();
                        for f in &a.files {
                            ui.label(RichText::new(format!("{:02X}", f.id)).monospace());
                            let size = f.extra.iter().find(|(k, _)| k.starts_with("File size")).and_then(|(_, v)| v.split_whitespace().next()).map(|n| format!(" · {n} B")).unwrap_or_default(); // i18n-ok: unidad
                            ui.label(format!("{}{size}", f.ftype));
                            ui.label(&f.comm);
                            let rights = f.access.map(d::rights);
                            for (i, n) in rights.unwrap_or([0xF; 4]).into_iter().enumerate() {
                                if rights.is_none() {
                                    ui.label("");
                                    continue;
                                }
                                // Leer (0) y leer/escribir (2) libres hacen el fichero legible sin clave.
                                let col = match n {
                                    0xE => t.success,
                                    0xF => t.muted,
                                    _ if i == 0 || i == 2 => t.warning,
                                    _ => t.text,
                                };
                                let r = ui.label(RichText::new(d::right(n)).color(col));
                                if (0..=0xD).contains(&n) && (i == 0 || i == 2) {
                                    r.on_hover_text(tr!("hf-des-needkey"));
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            }
        });
        ui.add_space(8.0);
    }
    if let Some(f) = app.hf.fam.des_fs.clone() {
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("hf-des-fs"));
            w::kv(ui, &t, &tr!("hf-des-col-type"), &f.ftype, false);
            w::kv(ui, &t, &tr!("hf-des-col-comm"), &f.comm, false);
            if let Some(v) = f.access {
                w::kv(ui, &t, &tr!("hf-des-col-rights"), &d::rights_text(v), false);
            }
            for (k, v) in &f.extra {
                w::kv(ui, &t, k, v, true);
            }
        });
        ui.add_space(8.0);
    }
    if product == Some(d::Product::Light) {
        w::banner(ui, &t, t.secondary, ic::INFO, &tr!("hf-des-light-title"), &tr!("hf-des-light-body"), |_| {});
        ui.add_space(8.0);
    }
    // EV2/EV3/Light: SDM en ficheros estándar, verificable igual que en NTAG 424.
    if matches!(product, Some(d::Product::Ev2 | d::Product::Ev3 | d::Product::Light | d::Product::Ev2Xl)) {
        sun_verify(app, ui);
    }
    let t = app.t.clone();
    ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!("hf-des-sim-note"))).small().color(t.muted));
    ui.add_space(8.0);
}

/// MIFARE Plus: comparativa de variantes y el camino según el nivel de seguridad.
fn mfp(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let Some(p) = app.hf.fam.mfp.clone() else { return };
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-mfp-variants"));
        egui::Grid::new("mfpvar").num_columns(5).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
            for h in ["hf-mfp-col-var", "hf-mfp-col-sl", "hf-mfp-col-sl2", "hf-mfp-col-prox", "hf-mfp-col-value"] {
                ui.label(RichText::new(tr!(h)).small().color(t.muted));
            }
            ui.end_row();
            let here = p.variant();
            for (v, sl, sl2, prox, value) in
                [("S", "0/1/3", false, false, false), ("X", "0/1/2/3", true, true, true), ("SE", "1/3", false, false, false), ("EV1", "0/1/3", false, true, true), ("EV2", "0/1/3", false, true, true)]
            {
                let txt = RichText::new(format!("MIFARE Plus {v}"));
                ui.label(if here == Some(v) { txt.strong().color(t.accent) } else { txt });
                ui.label(sl);
                for b in [sl2, prox, value] {
                    ui.label(tr!(if b { "yes" } else { "no" }));
                }
                ui.end_row();
            }
        });
        ui.label(RichText::new(tr!("hf-mfp-variants-note")).small().color(t.muted));
    });
    ui.add_space(8.0);
    if p.sl == Some(1) {
        let go = std::cell::Cell::new(false);
        w::banner(ui, &t, t.secondary, ic::INFO, &tr!("hf-mfp-sl1-title"), &tr!("hf-mfp-sl1-body"), |ui| {
            if ui.button(tr!("hf-mfp-open-mfc")).clicked() {
                go.set(true);
            }
        });
        if go.get() {
            app.hf.family = Some("hf mf".into());
        }
        ui.add_space(8.0);
    }
}

/// Thinfilm: composer de NFC Barcode (URL) para `hf thinfilm sim`.
fn thinfilm(app: &mut App, ui: &mut egui::Ui) {
    use crate::hf::small as s;
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-tf-compose"));
        ui.add(egui::TextEdit::singleline(&mut app.hf.fam.tf_url).hint_text("https://www.example.com").desired_width(f32::INFINITY).font(egui::TextStyle::Monospace)); // i18n-ok: ejemplo de URL
        let url = app.hf.fam.tf_url.trim().to_string();
        if url.is_empty() {
            return;
        }
        match s::encode_url(&url) {
            Ok(d) => {
                let full = s::with_crc(&d);
                ui.add_space(4.0);
                view::card_body(ui, &t, &s::thinfilm_card(&full), "tf-preview");
                ui.add_space(4.0);
                let line = format!("hf thinfilm sim -d {}", hex(&d));
                ui.label(RichText::new(format!("pm3 --> {line}")).monospace().small().color(t.muted));
                let ok = app.connected() && !app.busy();
                if ui.add_enabled(ok, egui::Button::new(format!("{}  {}", ic::BROADCAST, tr!("hf-tf-sim")))).clicked() {
                    view::sim(app, &line, "hf thinfilm sim");
                }
            }
            Err(e) => {
                ui.label(RichText::new(e).color(t.danger));
            }
        }
    });
    ui.add_space(8.0);
}

/// Gallagher HF: enlace con la credencial LF si coinciden los cuatro campos.
fn gallagher(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    if app.hf.fam.gallagher.is_empty() {
        return;
    }
    // Credenciales LF Gallagher leídas en esta sesión (salida de consola).
    let lf: Vec<String> = app.console_lines.iter().map(|l| l.plain()).filter(|l| l.contains("GALLAGHER - ")).collect();
    let lf = crate::hf::small::parse_gallagher_lf(&lf);
    let matched = app.hf.fam.gallagher.iter().any(|h| lf.iter().any(|l| crate::hf::small::same_credential(l, h)));
    ui.label(RichText::new(format!("{}  {}", ic::INFO, tr!(if matched { "hf-gal-lf-match" } else { "hf-gal-lf-link" }))).small().color(if matched { t.success } else { t.muted }));
    ui.add_space(8.0);
}

fn set_iclass(app: &mut App, d: crate::hf::iclass::Dump, c: &mut Card) {
    let k = d.kind();
    c.badges.retain(|b| !matches!(b.text, crate::hf::Label::Key(s) if s.starts_with("hf-iclass-")));
    c.badge(k.key(), if k == crate::hf::iclass::Kind::Se { Tone::Warn } else { Tone::Normal });
    let sio = d.sio_blocks();
    if !sio.is_empty() {
        c.push(crate::hf::Field::raw(tr!("hf-f-sio"), tr!("hf-sio-blocks", from = sio.start, to = sio.end - 1)));
    }
    app.hf.mems.insert("hf iclass".into(), d.mem());
    app.hf.fam.icl = Some(d);
}

/// Abrir / guardar volcados de ISO 15693 e iCLASS en todos sus formatos.
fn dump_bar(app: &mut App, ui: &mut egui::Ui, prefix: &str) {
    let iclass = prefix == "hf iclass";
    let t = app.t.clone();
    ui.horizontal(|ui| {
        let exts: &[&str] = match prefix {
            "hf iclass" => &["bin", "json", "eml", "picopass"],
            "hf 15" => &["bin", "json", "nfc"],
            "hf topaz" => &["json"],
            "hf fudan" | "hf lto" => &["bin", "json"],
            _ => &["bin", "json", "eml"],
        };
        if ui.add_enabled(!app.hf.dlg.is_open(), egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-dump")))).clicked() {
            app.hf.fam.open_for = prefix.to_string();
            view::open_file(app, ui.ctx(), "fam-open", exts);
        }
        if iclass {
            if let Some(d) = app.hf.fam.icl.clone()
                && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
            {
                let name = format!("hf-iclass-{}-dump.bin", hex(d.block(0).unwrap_or(&[])));
                let filters = [("bin", "bin"), ("JSON", "json"), ("EML", "eml"), ("Flipper .picopass", "picopass")]; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), &name, &filters, move |ext| {
                    Ok(match ext {
                        "json" => d.to_json().into_bytes(),
                        "eml" => d.to_eml().into_bytes(),
                        "picopass" => d.to_picopass().into_bytes(),
                        _ => d.to_bin(),
                    })
                });
            }
        } else if prefix == "hf legic" {
            if let Some(d) = app.hf.fam.legic.clone()
                && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
            {
                let name = format!("hf-legic-{}-dump.bin", hex(&d[..4.min(d.len())]));
                let filters = [("bin", "bin"), ("JSON", "json"), ("EML", "eml")]; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), &name, &filters, move |ext| {
                    Ok(match ext {
                        "json" => crate::hf::legic::to_json(&d).into_bytes(),
                        "eml" => crate::hf::legic::to_eml(&d).into_bytes(),
                        _ => d.clone(),
                    })
                });
            }
            view::flipper_note(ui, &t, crate::hf::Flipper::None);
        } else if prefix == "hf topaz" || prefix == "hf fudan" || prefix == "hf lto" {
            let content: Option<(String, Vec<u8>, String)> = match prefix {
                "hf topaz" => app
                    .hf
                    .fam
                    .topaz
                    .as_ref()
                    .filter(|x| !x.blocks.is_empty())
                    .map(|x| (format!("hf-topaz-{}-dump.json", hex(&x.uid)), x.blocks.iter().flat_map(|b| b.0.clone()).collect(), x.to_json())),
                "hf fudan" => app.hf.fam.fudan.as_ref().filter(|x| !x.blocks.is_empty()).map(|x| (format!("hf-fudan-{}-dump.json", hex(&x.uid)), x.blocks.concat(), x.to_json())),
                _ => (!app.hf.fam.lto.is_empty()).then(|| {
                    let data: Vec<u8> = app.hf.fam.lto.iter().flat_map(|x| x.1.clone()).collect();
                    ("hf-lto-dump.json".to_string(), data.clone(), crate::hf::small::lto_to_json(&data))
                }),
            };
            if let Some((name, bin, json)) = content
                && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
            {
                let filters: Vec<(&str, &str)> = if prefix == "hf topaz" { vec![("JSON", "json")] } else { vec![("JSON", "json"), ("bin", "bin")] }; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), &name, &filters, move |ext| Ok(if ext == "bin" { bin.clone() } else { json.clone().into_bytes() }));
            }
            view::flipper_note(ui, &t, crate::hf::Flipper::None);
        } else if prefix == "hf 14b" {
            if let Some(d) = app.hf.fam.sr.clone()
                && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
            {
                let filters = [("bin", "bin"), ("JSON", "json"), ("EML", "eml")]; // i18n-ok: formatos
                view::save_file(app, ui.ctx(), "hf-14b-dump.bin", &filters, move |ext| {
                    Ok(match ext {
                        "json" => d.to_json().into_bytes(),
                        "eml" => d.to_eml().into_bytes(),
                        _ => d.to_bin(),
                    })
                });
            }
            view::flipper_note(ui, &t, crate::hf::Flipper::None);
        } else if let Some(d) = app.hf.fam.d15.clone()
            && ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("save-as"))).clicked()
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
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let text = || String::from_utf8_lossy(&b).to_string();
    if app.hf.fam.open_for == "hf mfdes" {
        let r = crate::hf::desfire::Report::from_json(&text())?;
        app.hf.cards.insert("hf mfdes".into(), r.info.card());
        app.hf.fam.des = Some(r.info);
        app.hf.fam.des_apps = r.apps;
        return Ok(());
    }
    if app.hf.fam.open_for == "hf felica" {
        let d = if ext == "nfc" { crate::hf::felica::LiteDump::from_flipper(&text())? } else { crate::hf::felica::LiteDump::from_json(&text())? };
        app.hf.mems.insert("hf felica".into(), lite_mem(&d));
        app.hf.fam.fl_dump = Some(d);
        return Ok(());
    }
    if app.hf.fam.open_for == "hf legic" {
        let data = match ext.as_str() {
            "json" => crate::hf::legic::from_json(&text())?,
            "eml" => crate::hf::legic::from_eml(&text())?,
            _ => b.clone(),
        };
        let mut c = app.hf.cards.remove("hf legic").unwrap_or_default();
        set_legic(app, data, &mut c);
        app.hf.cards.insert("hf legic".into(), c);
        return Ok(());
    }
    match app.hf.fam.open_for.as_str() {
        "hf topaz" => {
            let tz = crate::hf::small::Topaz::from_json(&text())?;
            app.hf.mems.insert("hf topaz".into(), tz.mem());
            app.hf.cards.insert("hf topaz".into(), tz.card());
            app.hf.fam.topaz = Some(tz);
            return Ok(());
        }
        "hf fudan" => {
            let f = if ext == "json" { crate::hf::small::Fudan::from_json(&text())? } else { crate::hf::small::Fudan { blocks: b.chunks(4).map(<[u8]>::to_vec).collect(), ..Default::default() } };
            app.hf.mems.insert("hf fudan".into(), f.mem());
            app.hf.fam.fudan = Some(f);
            return Ok(());
        }
        "hf lto" => {
            let data = if ext == "json" { crate::hf::small::lto_from_json(&text())? } else { b.clone() };
            app.hf.fam.lto = data.chunks(32).enumerate().map(|(i, c)| (i, c.to_vec())).collect();
            let rows: Vec<(usize, Vec<u8>, bool)> = app.hf.fam.lto.iter().map(|(n, d)| (*n, d.clone(), false)).collect();
            app.hf.mems.insert("hf lto".into(), crate::hf::Mem::from_rows(32, &rows));
            return Ok(());
        }
        _ => {}
    }
    if app.hf.fam.open_for == "hf 14b" {
        let mut d = match ext.as_str() {
            "json" => crate::hf::iso14b::SrDump::from_json(&text())?,
            "eml" => crate::hf::iso14b::SrDump::from_eml(&text())?,
            _ => crate::hf::iso14b::SrDump::from_bin(&b)?,
        };
        d.chip = app.hf.fam.b14.as_ref().and_then(|i| i.chip);
        app.hf.mems.insert("hf 14b".into(), d.mem());
        app.hf.fam.sr = Some(d);
        return Ok(());
    }
    if app.hf.fam.open_for == "hf iclass" {
        let d = match ext.as_str() {
            "json" => iclass::Dump::from_json(&text())?,
            "eml" => iclass::Dump::from_eml(&text())?,
            "picopass" => iclass::Dump::from_picopass(&text())?,
            _ => iclass::Dump::from_bin(&b)?,
        };
        let mut c = app.hf.cards.remove("hf iclass").unwrap_or_else(|| Card { title: Some("iCLASS / Picopass".into()), found: true, ..Default::default() }); // i18n-ok: producto
        set_iclass(app, d, &mut c);
        app.hf.cards.insert("hf iclass".into(), c);
    } else {
        let d = match ext.as_str() {
            "json" => iso15::Dump::from_json(&text())?,
            "nfc" => iso15::Dump::from_flipper(&text())?,
            _ => iso15::Dump::from_bin(&b, app.hf.fam.i15.as_ref().and_then(|i| i.block_size).unwrap_or(4)),
        };
        app.hf.mems.insert("hf 15".into(), d.mem());
        app.hf.fam.d15 = Some(d);
    }
    Ok(())
}

/// Verificación local de mensajes SUN (NTAG 424 DNA y DESFire EV2/EV3/Light con SDM).
fn sun_verify(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-sun-title"));
        let n = &mut app.hf.fam.n424;
        ui.add(egui::TextEdit::singleline(&mut n.url).hint_text(tr!("hf-sun-url")).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        let p = crate::hf::ntag424::parse_sun_url(&n.url);
        if !n.url.is_empty() {
            let (txt, col) = if p.is_sun() { (tr!("hf-sun-is"), t.secondary) } else { (tr!("hf-sun-not"), t.muted) };
            ui.label(RichText::new(txt).small().color(col));
        }
        egui::Grid::new("sunkeys").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new(tr!("hf-sun-meta-key")).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut n.meta_key).font(egui::TextStyle::Monospace).hint_text(tr!("hf-aes-hint")).desired_width(300.0));
            ui.end_row();
            ui.label(RichText::new(tr!("hf-sun-file-key")).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut n.file_key).font(egui::TextStyle::Monospace).hint_text(tr!("hf-aes-hint")).desired_width(300.0));
            ui.end_row();
        });
        let keys = (key16(&n.meta_key), key16(&n.file_key));
        if ui.add_enabled(p.is_sun() && keys.0.is_some() && keys.1.is_some(), egui::Button::new(format!("{}  {}", ic::SEAL_CHECK, tr!("hf-sun-verify")))).clicked()
            && let (Some(m), Some(f)) = keys
        {
            n.result = Some(crate::hf::ntag424::verify_sun(&m, &f, &p));
        }
        match &n.result {
            Some(Ok(r)) => {
                let (txt, col) = if r.mac_ok { (tr!("hf-sun-valid"), t.success) } else { (tr!("hf-sun-invalid"), t.danger) };
                ui.label(RichText::new(txt).strong().color(col));
                w::kv(ui, &t, "UID", &hex(&r.uid), true); // i18n-ok: término técnico
                w::kv(ui, &t, &tr!("hf-sun-ctr"), &r.ctr.to_string(), true);
                if let Some(d) = &r.file_data {
                    w::kv(ui, &t, &tr!("hf-sun-file-data"), &String::from_utf8_lossy(d), true);
                }
            }
            Some(Err(e)) => {
                ui.label(RichText::new(tr!(e)).color(t.danger));
            }
            None => {}
        }
    });
    ui.add_space(8.0);
}

fn key16(s: &str) -> Option<[u8; 16]> {
    unhex(s.trim()).and_then(|b| b.try_into().ok())
}

fn ntag424(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    // Ajustes de los tres ficheros estándar y prueba de la clave de fábrica.
    ui.horizontal_wrapped(|ui| {
        for n in 1..=3 {
            view::run_btn(app, ui, &tr!("hf-n424-getfs", n = n), &format!("hf ntag424 getfs --fileno {n}"), "hf ntag424", "getfs");
        }
        view::run_btn(app, ui, &tr!("hf-n424-read-ndef"), "hf ntag424 read --fileno 2 -l 128 -m plain", "hf ntag424", "read");
        view::run_btn(app, ui, &tr!("hf-n424-try-factory"), &format!("hf ntag424 auth --keyno 0 -k {ZERO_KEY}"), "hf ntag424", "auth");
        view::spinner_if(app, ui, "hf ntag424");
    });
    if app.hf.fam.n424.factory == Some(true) {
        ui.label(RichText::new(tr!("hf-n424-factory-body")).color(t.warning));
    }
    ui.add_space(8.0);

    sun_verify(app, ui);
    let t = app.t.clone();

    // Asistente "Configurar SUN".
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width());
        w::subheading(ui, &t, &tr!("hf-sunw-title"));
        ui.label(RichText::new(tr!("hf-sunw-hint")).color(t.muted));
        let n = &mut app.hf.fam.n424;
        ui.add(egui::TextEdit::singleline(&mut n.tpl).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        egui::Grid::new("sunw").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new(tr!("hf-sunw-auth")).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut n.auth_key).font(egui::TextStyle::Monospace).hint_text(tr!("hf-aes-hint")).desired_width(300.0));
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
            (Ok(l), Some(k)) => {
                ui.label(RichText::new(tr!("hf-sunw-offsets", picc = l.picc_offset, mac = l.mac_offset)).monospace().color(t.text));
                Some(crate::hf::ntag424::sun_commands(l, &hex(&k), n.meta_no, n.file_no))
            }
            (Err(e), _) => {
                ui.label(RichText::new(tr!(e)).color(t.danger));
                None
            }
            _ => None,
        };
        if let Some(c) = &cmds {
            w::mono_block(ui, &t, &c.iter().map(|l| format!("pm3 --> {l}")).collect::<Vec<_>>().join("\n"));
        }
        let ok = app.connected() && !app.busy() && cmds.is_some();
        if w::danger(ui, &t, &format!("{}  {}", ic::PENCIL_SIMPLE, tr!("hf-sunw-apply")), ok).clicked()
            && let Some(c) = cmds
        {
            if app.settings.dry_run {
                for l in &c {
                    app.push_console_text(&format!("pm3 --> {l}\n{}\n", tr!("dry-run-skipped")));
                }
                app.toast(tr!("dry-run-skipped"), ToastKind::Info);
            } else {
                let jobs = vec![
                    (c[0].clone(), Job::HfX(HfJob { fam: "hf ntag424".into(), step: "write:hf ntag424 write".into() })), // i18n-ok: paso interno
                    (c[1].clone(), Job::HfX(HfJob { fam: "hf ntag424".into(), step: "write:hf ntag424 changefs".into() })), // i18n-ok: paso interno
                ];
                app.hf.pending_write.insert("hf ntag424 changefs".into(), c[1].clone());
                app.ask_confirm(tr!("hf-sunw-confirm-title"), format!("{}\n\npm3 --> {}\npm3 --> {}", tr!("hf-sunw-confirm"), c[0], c[1]), jobs, None);
            }
        }
    });
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_sun_key_is_normalized() {
        let k = key16(" 00:11 22-33 44556677 8899AABBCCDDEEFF ").unwrap();
        assert_eq!(hex(&k), "00112233445566778899AABBCCDDEEFF");
        assert!(key16("00112233445566778899AABBCCDDEE").is_none());
    }
}
