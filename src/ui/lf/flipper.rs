//! Importar de Flipper Zero: ficheros o carpetas enteras (`lfrfid/`, `nfc/`,
//! `picopass/`, diccionarios), por diálogo o arrastrando a la ventana. Cada
//! fichero sale con su resultado (importado, parcial o no compatible y por
//! qué) y sus acciones: escribir, emular, exportar o abrir donde corresponda.

use super::super::widgets as w;
use super::super::{App, Section, ToastKind};
use super::Tab;
use crate::flipper::{self, FileKind};
use crate::icons as ic;
use crate::keystore::Family;
use crate::lf::Values;
use crate::tr;
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};

pub const KEY: &str = "flipper";
/// Límite de ficheros por importación (una tarjeta SD entera cabe de sobra).
const MAX_FILES: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Ok,
    Partial(String),
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    /// Tarjeta LF con su protocolo y campos.
    Lf { prefix: String, values: Values },
    /// Hitag1 de firmwares modificados: solo el UID.
    HitagUid(String),
    /// `.nfc`: tipo y UID (MIFARE Classic se abre en Volcados).
    Nfc { device: String, uid: String, classic: bool, sim_type: Option<u8> },
    Picopass { csn: String, blocks: usize },
    Keys(Vec<String>),
    None,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub status: Status,
    pub summary: String,
    /// Detalle técnico del error del analizador (en el tooltip).
    pub detail: String,
    pub payload: Payload,
}

#[derive(Default)]
pub struct FlipperState {
    pub items: Vec<Item>,
    pub selected: Option<usize>,
}

/// Ficheros a importar dentro de `paths` (las carpetas, recursivamente).
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if out.len() >= MAX_FILES || depth > 8 {
            return;
        }
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            entries.sort();
            for e in entries {
                walk(&e, out, depth + 1);
            }
        } else if p.extension().is_some_and(|x| ["rfid", "nfc", "picopass", "dic", "txt"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
            out.push(p.to_path_buf());
        }
    }
    let mut out = Vec::new();
    for p in paths {
        walk(p, &mut out, 0);
    }
    out
}

/// Analiza un fichero de Flipper sin tocar nada del estado de la app.
pub fn inspect(path: &Path, text: &str) -> Item {
    let kind = flipper::detect(text);
    let mut it = Item { path: path.to_path_buf(), status: Status::Unsupported(tr!("flp-unknown")), summary: String::new(), detail: String::new(), payload: Payload::None };
    match kind {
        FileKind::Rfid => match flipper::rfid::parse(text) {
            Ok(f) => {
                if let Some(uid) = crate::lf::hitag::flipper_hitag1_uid(&f.key_type, &f.data) {
                    it.summary = format!("Hitag1  UID {uid}");
                    it.status = Status::Partial(tr!("flp-hitag1"));
                    it.payload = Payload::HitagUid(uid);
                } else if let Some(p) = crate::lf::by_flipper(&f.key_type) {
                    match p.values_from_flipper_typed(&f.key_type, &f.data) {
                        Some(v) => {
                            it.summary = format!("{}  {}", p.name(), summary(p, &v));
                            it.status = Status::Ok;
                            it.payload = Payload::Lf { prefix: p.prefix().to_string(), values: v };
                        }
                        None => it.status = Status::Unsupported(tr!("flp-bad-data", kind = f.key_type.clone())),
                    }
                } else {
                    it.status = Status::Unsupported(tr!("flp-no-proto", kind = f.key_type.clone()));
                }
            }
            Err(e) => {
                it.status = Status::Unsupported(tr!("flp-damaged"));
                it.detail = e;
            }
        },
        FileKind::Nfc => match flipper::nfc::parse(text) {
            Ok(f) => {
                let uid = flipper::spaced_hex(&f.uid).replace(' ', "");
                let k = f.kind();
                let classic = k == flipper::nfc::DeviceKind::MifareClassic;
                let sim_type = match k {
                    flipper::nfc::DeviceKind::MifareClassic => Some(if f.blocks.len() > 64 { 8 } else { 1 }),
                    flipper::nfc::DeviceKind::NtagUltralight => Some(if f.ultralight_type().is_some_and(|x| x.contains("215")) { 7 } else { 2 }),
                    flipper::nfc::DeviceKind::Iso14443_4a => Some(4),
                    _ => None,
                };
                it.summary = format!("{}  UID {uid}", f.device_type);
                it.status = if classic { Status::Ok } else if k.info_only() { Status::Partial(tr!("flp-nfc-info")) } else { Status::Partial(tr!("flp-nfc-hf")) };
                it.payload = Payload::Nfc { device: f.device_type.clone(), uid, classic, sim_type };
            }
            Err(e) => {
                it.status = Status::Unsupported(tr!("flp-damaged"));
                it.detail = e;
            }
        },
        FileKind::Picopass => match flipper::picopass::parse(text) {
            Ok(f) => {
                let csn = f.csn().map(|c| flipper::spaced_hex(&c).replace(' ', "")).unwrap_or_default();
                it.summary = format!("Picopass  CSN {csn}");
                it.status = Status::Partial(tr!("flp-picopass"));
                it.payload = Payload::Picopass { csn, blocks: f.blocks.iter().filter(|b| b.is_some()).count() };
            }
            Err(e) => {
                it.status = Status::Unsupported(tr!("flp-damaged"));
                it.detail = e;
            }
        },
        FileKind::KeyList => {
            let keys: Vec<String> = text.lines().map(|l| l.split('#').next().unwrap_or("").trim().to_uppercase()).filter(|l| !l.is_empty()).collect();
            it.summary = tr!("flp-keys", n = keys.len());
            it.status = Status::Ok;
            it.payload = Payload::Keys(keys);
        }
        FileKind::Unknown => {}
    }
    it
}

/// Valores del protocolo en una línea: `FC 118  CN 1603`, `0F0368568B`…
fn summary(p: &dyn crate::lf::LfProtocol, v: &Values) -> String {
    // El primer campo siempre; el resto solo si no es el valor por defecto.
    let parts: Vec<String> = p
        .fields()
        .iter()
        .enumerate()
        .filter(|(_, f)| f.kind != crate::lf::FieldKind::Flag)
        .filter_map(|(i, f)| v.get(f.id).filter(|x| !x.is_empty() && (i == 0 || x.as_str() != f.default)).map(|x| (f, x)))
        .map(|(f, x)| if matches!(f.kind, crate::lf::FieldKind::Hex(..)) { x.to_uppercase() } else { format!("{} {}", f.id.to_uppercase(), x) })
        .collect();
    parts.join("  ")
}

fn import(app: &mut App, paths: Vec<PathBuf>) {
    let files = collect(&paths);
    if files.is_empty() {
        app.toast(tr!("flp-nothing"), ToastKind::Error);
        return;
    }
    let mut items = Vec::new();
    for f in files {
        match std::fs::read_to_string(&f) {
            Ok(text) => items.push(inspect(&f, &text)),
            Err(e) => items.push(Item { path: f, status: Status::Unsupported(tr!("flp-unreadable")), summary: String::new(), detail: e.to_string(), payload: Payload::None }),
        }
    }
    app.lf.flipper.items = items;
    app.lf.flipper.selected = None;
}

fn open_lf(app: &mut App, prefix: &str, values: &Values, tab: Tab) {
    app.lf.enc.insert(prefix.to_string(), values.clone());
    app.lf.tab.insert(prefix.to_string(), tab);
    app.lf.clone_check.remove(prefix);
    app.lf.proto = Some(prefix.to_string());
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(RichText::new(tr!("flp-title")).size(20.0).family(t.heading_family()).color(t.text));
    ui.label(RichText::new(tr!("flp-sub")).color(t.muted));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &format!("{}  {}", ic::FOLDER_OPEN, tr!("flp-pick-folder")), !crate::filedlg::is_open_keyed("flpdir")).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), "flpdir", crate::filedlg::Pick::Folder, rfd::FileDialog::new());
        }
        if ui.add_enabled(!crate::filedlg::is_open_keyed("flpfiles"), egui::Button::new(tr!("flp-pick-files"))).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), "flpfiles", crate::filedlg::Pick::OpenMany, rfd::FileDialog::new().add_filter("Flipper", &["rfid", "nfc", "picopass", "dic", "txt"]));
        }
        ui.label(RichText::new(tr!("flp-drop")).color(t.muted));
    });
    for key in ["flpdir", "flpfiles"] {
        if let Some(p) = crate::filedlg::take_keyed(key)
            && !p.is_empty()
        {
            import(app, p);
        }
    }
    let dropped: Vec<PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    if !dropped.is_empty() {
        import(app, dropped);
    }
    ui.add_space(12.0);
    let items = app.lf.flipper.items.clone();
    if items.is_empty() {
        ui.label(RichText::new(tr!("flp-empty")).color(t.muted));
        return;
    }
    let ok = items.iter().filter(|i| i.status == Status::Ok).count();
    let partial = items.iter().filter(|i| matches!(i.status, Status::Partial(_))).count();
    ui.label(RichText::new(tr!("flp-summary", ok = ok, partial = partial, bad = items.len() - ok - partial)).strong().color(t.text));
    ui.add_space(6.0);
    let mut action: Option<(usize, &'static str)> = None;
    egui::Grid::new("flpitems").num_columns(4).striped(true).spacing([16.0, 5.0]).show(ui, |ui| {
        for h in [tr!("flp-col-file"), tr!("flp-col-result"), tr!("flp-col-content"), String::new()] {
            ui.label(RichText::new(h).small().color(t.muted));
        }
        ui.end_row();
        for (i, it) in items.iter().enumerate() {
            let name = it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            ui.label(RichText::new(name).monospace().color(t.text)).on_hover_text(it.path.to_string_lossy());
            let (txt, col, why) = match &it.status {
                Status::Ok => (tr!("flp-ok"), t.success, None),
                Status::Partial(r) => (tr!("flp-partial"), t.warning, Some(r)),
                Status::Unsupported(r) => (tr!("flp-unsupported"), t.danger, Some(r)),
            };
            let r = ui.label(RichText::new(txt).color(col));
            if !it.detail.is_empty() {
                r.on_hover_text(&it.detail);
            }
            ui.vertical(|ui| {
                if !it.summary.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&it.summary).monospace().color(t.secondary)).extend());
                }
                if let Some(w) = why {
                    ui.add(egui::Label::new(RichText::new(w).small().color(t.muted)).extend());
                }
            });
            ui.horizontal(|ui| match &it.payload {
                Payload::Lf { .. } => {
                    for (k, a) in [("flp-act-write", "write"), ("flp-act-sim", "sim"), ("flp-act-export", "export")] {
                        if ui.small_button(tr!(k)).clicked() {
                            action = Some((i, a));
                        }
                    }
                }
                Payload::Nfc { classic, sim_type, .. } => {
                    if *classic && ui.small_button(tr!("flp-act-dumps")).clicked() {
                        action = Some((i, "dumps"));
                    }
                    if sim_type.is_some() && ui.small_button(tr!("flp-act-sim-uid")).clicked() {
                        action = Some((i, "sim14a"));
                    }
                }
                Payload::Keys(_)
                    if ui.small_button(tr!("flp-act-keys")).clicked() => {
                        action = Some((i, "keys"));
                    }
                _ => {}
            });
            ui.end_row();
        }
    });
    if let Some((i, a)) = action {
        let it = items[i].clone();
        match (&it.payload, a) {
            (Payload::Lf { prefix, values }, "write") => open_lf(app, prefix, values, Tab::Clone),
            (Payload::Lf { prefix, values }, "sim") => open_lf(app, prefix, values, Tab::Emulate),
            (Payload::Lf { prefix, values }, _) => open_lf(app, prefix, values, Tab::Flipper),
            (Payload::Nfc { .. }, "dumps") => {
                super::super::dumps::import_paths(app, vec![it.path.clone()]);
                app.set_section(Section::Dumps);
            }
            (Payload::Nfc { uid, sim_type: Some(ty), .. }, _) => {
                app.sim.prefill_14a(uid, *ty);
                app.set_section(Section::Simulate);
            }
            (Payload::Keys(keys), _) => {
                let (added, bad, dropped) = app.keys.import_list(Family::MfClassic, &keys.join("\n"), &it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                if dropped > 0 {
                    app.toast(format!("{}\n{}", tr!("kst-imported", n = added, skipped = bad), tr!("kst-import-capped", n = dropped, max = crate::export::MAX_IMPORT_KEYS)), ToastKind::Error);
                } else {
                    app.toast(tr!("kst-imported", n = added, skipped = bad), ToastKind::Ok);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_import_reports_each_file() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/flipper");
        let files = collect(&[dir]);
        assert!(files.len() >= 5, "{files:?}");
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            let it = inspect(f, &text);
            assert_ne!(it.status, Status::Unsupported(tr!("flp-unknown")), "{f:?}");
        }
    }

    #[test]
    fn rfid_maps_to_panel_values() {
        let dir = std::env::temp_dir().join(format!("pm3-studio-flp-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("lfrfid/sub")).unwrap();
        let em = flipper::rfid::to_string(&flipper::rfid::RfidFile::new("EM4100", &[0x0F, 0x03, 0x68, 0x56, 0x8B]));
        std::fs::write(dir.join("lfrfid/em.rfid"), &em).unwrap();
        std::fs::write(dir.join("lfrfid/sub/h1.rfid"), "Filetype: Flipper RFID key\nVersion: 1\nKey type: Hitag1\nData: 01 02 03 04\n").unwrap();
        std::fs::write(dir.join("lfrfid/sub/bad.rfid"), "Filetype: Flipper RFID key\nVersion: 1\nKey type: EM4100\nData: 01\n").unwrap();
        std::fs::write(dir.join("lfrfid/notes.md"), "x").unwrap();
        let files = collect(std::slice::from_ref(&dir));
        assert_eq!(files.len(), 3, "{files:?}");
        let items: Vec<Item> = files.iter().map(|f| inspect(f, &std::fs::read_to_string(f).unwrap())).collect();
        let by = |n: &str| items.iter().find(|i| i.path.ends_with(n)).unwrap().clone();
        let e = by("em.rfid");
        assert_eq!(e.status, Status::Ok);
        let Payload::Lf { prefix, values } = &e.payload else { panic!("{:?}", e.payload) };
        assert_eq!(prefix, "lf em 410x");
        assert_eq!(values.get("id").map(|s| s.to_uppercase()), Some("0F0368568B".into()));
        let h = by("h1.rfid");
        assert_eq!(h.payload, Payload::HitagUid("01020304".into()));
        assert!(matches!(h.status, Status::Partial(_)));
        assert!(matches!(by("bad.rfid").status, Status::Unsupported(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
