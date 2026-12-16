//! Visor y compositor NDEF (contrato §4.4): lo usan los paneles HF de A y el
//! explorador de órdenes (`ndefread`/`ndefwrite`, `nfc decode`).

use crate::icons as ic;
use crate::ndef::{self, Decoded, Draft, DraftKind, Record, WifiAuth};
use crate::theme::{Tokens, blend};
use crate::tr;
use crate::ui::widgets;
use eframe::egui::{self, Color32, RichText};

/// Muestra los registros de un mensaje NDEF ya analizado: primero el
/// contenido, después (plegados) los bytes.
pub fn show(ui: &mut egui::Ui, t: &Tokens, records: &[Record]) {
    if records.is_empty() {
        ui.label(RichText::new(tr!("ndef-empty")).color(t.muted));
        return;
    }
    let total = records.len();
    for (i, r) in records.iter().enumerate() {
        if i > 0 {
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
        }
        record(ui, t, r, ui.scope_id().with(("ndef-rec", i)), i + 1, total);
    }
}

fn kind_label(d: &Decoded) -> String {
    tr!(match d {
        Decoded::Empty => "ndef-rec-empty",
        Decoded::Uri(_) => "ndef-rec-uri",
        Decoded::Text { .. } => "ndef-rec-text",
        Decoded::SmartPoster { .. } => "ndef-rec-sp",
        Decoded::Wifi(_) => "ndef-rec-wifi",
        Decoded::VCard(_) => "ndef-rec-vcard",
        Decoded::Aar(_) => "ndef-rec-aar",
        Decoded::Mime { .. } => "ndef-rec-mime",
        Decoded::External { .. } => "ndef-rec-external",
        Decoded::Unknown => "ndef-rec-unknown",
    })
}

fn record(ui: &mut egui::Ui, t: &Tokens, r: &Record, id: egui::Id, n: usize, total: usize) {
    let d = r.decode();
    let mut head = kind_label(&d);
    if total > 1 {
        head = format!("{n}/{total}  {head}");
    }
    ui.label(RichText::new(head).small().color(t.muted));
    ui.add_space(2.0);
    lead(ui, t, &d);
    ui.add_space(4.0);
    egui::Grid::new(id.with("g"))
        .num_columns(2)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            if !r.id.is_empty() {
                widgets::kv(
                    ui,
                    t,
                    &tr!("ndef-id"),
                    &String::from_utf8_lossy(&r.id),
                    true,
                );
            }
            decoded(ui, t, &d, id);
        });
    let raw_title = tr!(
        "ndef-raw",
        n = r.payload.len(),
        tnf = r.tnf as u32,
        rtype = r.type_str()
    );
    egui::CollapsingHeader::new(RichText::new(raw_title).small().color(t.muted))
        .id_salt(id.with("raw"))
        .show(ui, |ui| {
            widgets::mono_block(ui, t, &hex_lines(&r.payload));
        });
}

/// La línea principal del registro, en grande.
fn lead(ui: &mut egui::Ui, t: &Tokens, d: &Decoded) {
    let big = |s: &str| RichText::new(s).size(16.0).color(t.text);
    match d {
        Decoded::Uri(u) => {
            ui.hyperlink_to(RichText::new(u).size(16.0).color(t.accent), u)
                .on_hover_text(tr!("ndef-open-link"));
        }
        Decoded::SmartPoster { uri: Some(u), .. } => {
            ui.hyperlink_to(RichText::new(u).size(16.0).color(t.accent), u)
                .on_hover_text(tr!("ndef-open-link"));
        }
        Decoded::Text { text, .. } => {
            ui.label(big(text));
        }
        Decoded::Wifi(w) => {
            ui.label(big(&w.ssid).monospace());
        }
        Decoded::VCard(v) => {
            ui.label(big(&v.name));
        }
        Decoded::Aar(p) => {
            ui.label(big(p).monospace());
        }
        Decoded::Mime { mime, .. } => {
            ui.label(big(mime).monospace());
        }
        Decoded::External { name, .. } => {
            ui.label(big(name).monospace());
        }
        Decoded::Empty | Decoded::Unknown | Decoded::SmartPoster { uri: None, .. } => {}
    }
}

fn link(ui: &mut egui::Ui, t: &Tokens, k: &str, uri: &str) {
    ui.label(RichText::new(k).color(t.muted));
    ui.hyperlink_to(RichText::new(uri).monospace().color(t.accent), uri)
        .on_hover_text(tr!("ndef-open-link"));
    ui.end_row();
}

fn decoded(ui: &mut egui::Ui, t: &Tokens, d: &Decoded, id: egui::Id) {
    match d {
        Decoded::Empty => widgets::kv(ui, t, &tr!("ndef-content"), &tr!("ndef-rec-empty"), false),
        Decoded::Uri(_) => {}
        Decoded::Text { lang, utf16, .. } => {
            widgets::kv(
                ui,
                t,
                &tr!("ndef-lang"),
                &format!("{lang}, {}", if *utf16 { "UTF-16" } else { "UTF-8" }),
                true,
            );
        }
        Decoded::SmartPoster {
            records,
            titles,
            action,
            ..
        } => {
            for (lang, title) in titles {
                widgets::kv(
                    ui,
                    t,
                    &tr!("ndef-title", lang = lang.as_str()),
                    title,
                    false,
                );
            }
            if let Some(a) = action {
                let s = match a {
                    0 => tr!("ndef-act-do"),
                    1 => tr!("ndef-act-save"),
                    2 => tr!("ndef-act-edit"),
                    _ => format!("0x{a:02X}"),
                };
                widgets::kv(ui, t, &tr!("ndef-action"), &s, false);
            }
            widgets::kv(
                ui,
                t,
                &tr!("ndef-subrecords"),
                &records.len().to_string(),
                false,
            );
        }
        Decoded::Wifi(w) => {
            let auth = w
                .auth
                .map(|a| {
                    ndef::wifi_auth_name(a)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("0x{a:04X}"))
                })
                .unwrap_or_else(|| "-".into());
            widgets::kv(ui, t, &tr!("ndef-auth"), &auth, false);
            let enc = w
                .encryption
                .map(|e| {
                    ndef::wifi_encryption_name(e)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("0x{e:04X}"))
                })
                .unwrap_or_else(|| "-".into());
            widgets::kv(ui, t, &tr!("ndef-encryption"), &enc, false);
            ui.label(RichText::new(tr!("ndef-password")).color(t.muted));
            ui.horizontal(|ui| {
                let key = id.with("pw");
                let mut shown = ui.data(|m| m.get_temp::<bool>(key)).unwrap_or(false);
                if w.key.is_empty() {
                    ui.label(RichText::new(tr!("ndef-no-password")).color(t.muted));
                } else {
                    let txt = if shown {
                        w.key.clone()
                    } else {
                        "•".repeat(w.key.chars().count().min(16))
                    };
                    ui.label(RichText::new(txt).monospace().color(t.text));
                    let b = if shown {
                        tr!("ndef-hide")
                    } else {
                        tr!("ndef-show")
                    };
                    if ui
                        .small_button(format!(
                            "{}  {b}",
                            if shown { ic::EYE_SLASH } else { ic::EYE }
                        ))
                        .clicked()
                    {
                        shown = !shown;
                        ui.data_mut(|m| m.insert_temp(key, shown));
                    }
                }
            });
            ui.end_row();
            if let Some(m) = w.mac.filter(|m| m != &[0xFF; 6]) {
                let s = m
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(":");
                widgets::kv(ui, t, &tr!("ndef-mac"), &s, true);
            }
        }
        Decoded::VCard(v) => {
            if !v.org.is_empty() {
                widgets::kv(ui, t, &tr!("ndef-org"), &v.org, false);
            }
            for p in &v.tel {
                link(ui, t, &tr!("ndef-phone"), &format!("tel:{p}"));
            }
            for e in &v.email {
                link(ui, t, &tr!("ndef-email"), &format!("mailto:{e}"));
            }
            for u in &v.url {
                link(ui, t, &tr!("ndef-web"), u);
            }
            for a in &v.adr {
                widgets::kv(ui, t, &tr!("ndef-address"), a, false);
            }
        }
        Decoded::Aar(p) => {
            link(
                ui,
                t,
                &tr!("ndef-store"),
                &format!("https://play.google.com/store/apps/details?id={p}"),
            );
        }
        Decoded::Mime { payload, .. } => {
            if let Some(s) = printable(payload) {
                widgets::kv(ui, t, &tr!("ndef-content"), &s, false);
            }
        }
        Decoded::External { payload, .. } => {
            if let Some(s) = printable(payload) {
                widgets::kv(ui, t, &tr!("ndef-content"), &s, false);
            }
        }
        Decoded::Unknown => widgets::kv(
            ui,
            t,
            &tr!("ndef-content"),
            &tr!("ndef-unknown-hint"),
            false,
        ),
    }
}

/// Texto si la carga es UTF-8 imprimible; si no, solo se ve en hex.
fn printable(p: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(p).ok()?;
    (!s.is_empty()
        && s.chars()
            .all(|c| !c.is_control() || c == '\n' || c == '\r' || c == '\t'))
    .then(|| s.chars().take(400).collect())
}

fn hex_lines(p: &[u8]) -> String {
    if p.is_empty() {
        return "-".into();
    }
    p.chunks(16)
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{:04X}  {}",
                i * 16,
                ndef::hex(c)
                    .as_bytes()
                    .chunks(2)
                    .map(|x| String::from_utf8_lossy(x).to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Editor de un mensaje NDEF con medidor de capacidad. `capacidad` es el área
/// de datos útil en bytes (0 = desconocida). Devuelve los bytes TLV (mensaje +
/// terminador) cuando el usuario pulsa "Usar".
pub fn composer(ui: &mut egui::Ui, t: &Tokens, d: &mut Draft, capacidad: usize) -> Option<Vec<u8>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        for k in DraftKind::ALL {
            ui.selectable_value(&mut d.kind, k, tr!(k.key()));
        }
    });
    ui.add_space(10.0);
    let field = |ui: &mut egui::Ui, label: String, v: &mut String, hint: &str, mono: bool| {
        ui.label(RichText::new(label).color(t.muted));
        let mut te = egui::TextEdit::singleline(v)
            .hint_text(hint)
            .desired_width(320.0);
        if mono {
            te = te.font(egui::TextStyle::Monospace);
        }
        ui.add(te);
        ui.end_row();
    };
    egui::Grid::new(ui.scope_id().with("ndef-comp"))
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| match d.kind {
            DraftKind::Url => field(ui, tr!("ndef-uri"), &mut d.url, "https://example.org", true), // i18n-ok
            DraftKind::Text => {
                if d.lang.is_empty() {
                    d.lang = if crate::i18n::lang() == crate::i18n::Lang::En {
                        "en"
                    } else {
                        "es"
                    }
                    .into();
                }
                field(ui, tr!("ndef-lang"), &mut d.lang, "es", true);
                ui.label(RichText::new(tr!("ndef-text")).color(t.muted));
                ui.add(
                    egui::TextEdit::multiline(&mut d.text)
                        .desired_rows(3)
                        .desired_width(320.0),
                );
                ui.end_row();
            }
            DraftKind::Wifi => {
                field(ui, tr!("ndef-ssid"), &mut d.ssid, "", false);
                ui.label(RichText::new(tr!("ndef-auth")).color(t.muted));
                egui::ComboBox::from_id_salt("ndef-wifi-auth")
                    .selected_text(d.wifi_auth.label())
                    .show_ui(ui, |ui| {
                        for a in WifiAuth::ALL {
                            ui.selectable_value(&mut d.wifi_auth, a, a.label());
                        }
                    });
                ui.end_row();
                if d.wifi_auth != WifiAuth::Open {
                    ui.label(RichText::new(tr!("ndef-password")).color(t.muted));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut d.password)
                                .password(!d.show_password)
                                .desired_width(260.0),
                        );
                        let b = if d.show_password {
                            tr!("ndef-hide")
                        } else {
                            tr!("ndef-show")
                        };
                        if ui.small_button(b).clicked() {
                            d.show_password = !d.show_password;
                        }
                    });
                    ui.end_row();
                }
            }
            DraftKind::VCard => {
                field(ui, tr!("ndef-name"), &mut d.name, "", false);
                field(ui, tr!("ndef-org"), &mut d.org, "", false);
                field(ui, tr!("ndef-phone"), &mut d.phone, "+34 600 000 000", true);
                field(
                    ui,
                    tr!("ndef-email"),
                    &mut d.email,
                    "nombre@example.org",
                    false,
                );
                field(ui, tr!("ndef-web"), &mut d.url, "https://", true);
            }
            DraftKind::Phone => field(ui, tr!("ndef-phone"), &mut d.phone, "+34 600 000 000", true),
            DraftKind::Email => {
                field(
                    ui,
                    tr!("ndef-email"),
                    &mut d.email,
                    "nombre@example.org",
                    false,
                );
                field(ui, tr!("ndef-subject"), &mut d.subject, "", false);
                field(ui, tr!("ndef-body"), &mut d.body, "", false);
            }
            DraftKind::Sms => {
                field(ui, tr!("ndef-phone"), &mut d.phone, "+34 600 000 000", true);
                field(ui, tr!("ndef-body"), &mut d.body, "", false);
            }
            DraftKind::Geo => {
                field(ui, tr!("ndef-lat"), &mut d.lat, "41.3874", true);
                field(ui, tr!("ndef-lon"), &mut d.lon, "2.1686", true);
            }
            DraftKind::App => {
                field(
                    ui,
                    tr!("ndef-package"),
                    &mut d.package,
                    "org.example.app",
                    true,
                );
                field(ui, tr!("ndef-app-uri"), &mut d.url, "https://", true);
            }
        });
    ui.add_space(10.0);
    match d.tlv() {
        Ok(bytes) => {
            let fits = capacity_meter(ui, t, bytes.len(), capacidad);
            ui.add_space(6.0);
            egui::CollapsingHeader::new(RichText::new(tr!("ndef-preview")).small().color(t.muted))
                .id_salt(ui.scope_id().with("ndef-prev"))
                .show(ui, |ui| {
                    widgets::mono_block(ui, t, &hex_lines(&bytes));
                });
            ui.add_space(6.0);
            if widgets::primary(ui, t, &format!("{}  {}", ic::CHECK, tr!("ndef-use")), fits)
                .clicked()
            {
                out = Some(bytes);
            }
        }
        Err(e) => {
            ui.label(RichText::new(format!("{}  {e}", ic::WARNING_CIRCLE)).color(t.warning));
        }
    }
    out
}

/// Barra de ocupación. Devuelve si cabe.
fn capacity_meter(ui: &mut egui::Ui, t: &Tokens, used: usize, cap: usize) -> bool {
    if cap == 0 {
        ui.label(RichText::new(tr!("ndef-size-only", n = used)).color(t.muted));
        return true;
    }
    let f = used as f32 / cap as f32;
    let color: Color32 = if f > 1.0 {
        t.danger
    } else if f > 0.9 {
        t.warning
    } else {
        t.success
    };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(260.0, 10.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, t.small_radius(), blend(t.raised, t.border, 0.4));
        let mut fill = rect;
        fill.set_width(rect.width() * f.min(1.0));
        p.rect_filled(fill, t.small_radius(), color);
        ui.label(
            RichText::new(tr!("ndef-capacity", used = used, cap = cap))
                .monospace()
                .color(color),
        );
    });
    if f > 1.0 {
        ui.label(RichText::new(tr!("ndef-too-big", over = used - cap)).color(t.danger));
    }
    f <= 1.0
}

// ---------------------------------------------------------------------------
// Escritor NDEF: todos los tipos de etiqueta que escribe el cliente, con
// confirmación y relectura.
// ---------------------------------------------------------------------------

use crate::ndef::write::{self as nw, Mfc, Options, Plan, T2, Target};
use crate::transit::TrJob;
use crate::ui::{App, Job, ToastKind};

/// Ficheros temporales de lectura (sin ruta: el cliente los deja en la carpeta de volcados).
const VERIFY_FILE: &str = "pm3-studio-ndef-verify";
const READ_FILE: &str = "pm3-studio-ndef-read";
const DEMO_TITLE: &str = "Documentación del taller"; // i18n-ok: dato sintético de la demo

#[derive(Clone, Debug, PartialEq)]
pub enum WriteStatus {
    Idle,
    Writing,
    Verifying,
    Verified,
    Mismatch,
    Failed(String),
}

/// Registros y TLV leídos de la etiqueta, o el error.
pub type ReadResult = Result<(Vec<Record>, Vec<ndef::Tlv>), String>;

pub struct NdefWriter {
    pub target: Target,
    pub opts: Options,
    pub draft: Draft,
    pub plan: Option<Plan>,
    pub status: WriteStatus,
    t5_ok: usize,
    /// Último contenido leído de la etiqueta: registros y TLV de la zona de datos.
    pub read: Option<ReadResult>,
    pub reading: bool,
    read15: Vec<u8>,
}

impl NdefWriter {
    /// Demo sintética para el modo e2e: un Smart Poster y una red Wi-Fi leídos de una NTAG215.
    pub fn load_demo(&mut self) {
        let poster = ndef::encode_message(&[
            Record::uri("https://github.com/RfidResearchGroup/proxmark3"),
            Record::text("es", DEMO_TITLE),
        ]);
        let wifi = Draft {
            kind: DraftKind::Wifi,
            ssid: "Taller-5G".into(),
            password: "cobre-ambar-71".into(),
            ..Default::default()
        };
        let mut recs = vec![Record::well_known("Sp", poster)];
        recs.extend(wifi.records().unwrap_or_default());
        self.target = Target::Type2(T2::Ntag215);
        self.read = Some(Ok((
            recs,
            vec![ndef::Tlv {
                tag: ndef::TLV_LOCK_CONTROL,
                value: vec![0xA0, 0x0C, 0x34],
            }],
        )));
        self.draft = Draft {
            kind: DraftKind::Url,
            url: "https://proxmark.org".into(),
            ..Default::default()
        };
    }
}

impl Default for NdefWriter {
    fn default() -> Self {
        NdefWriter {
            target: Target::Type2(T2::Ntag215),
            opts: Options::default(),
            draft: Draft::default(),
            plan: None,
            status: WriteStatus::Idle,
            t5_ok: 0,
            read: None,
            reading: false,
            read15: Vec::new(),
        }
    }
}

fn failed_line(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let l = l.to_lowercase();
        l.contains("[-]")
            || l.contains("[!!]")
            || l.contains("failed")
            || l.contains("error")
            || l.contains("can't")
    })
}

/// Final de los trabajos NDEF (`Job::Tr`).
pub fn on_done(app: &mut App, job: &TrJob, lines: &[String]) {
    match job {
        TrJob::NdefWrite { n, total } => {
            if failed_line(lines) {
                app.ndefw.status =
                    WriteStatus::Failed(tr!("ndef-write-step-failed", n = *n, total = *total));
                return;
            }
            if *n == 1 {
                app.ndefw.status = WriteStatus::Writing;
            }
            if n == total && app.ndefw.status == WriteStatus::Writing {
                start_verify(app);
            }
        }
        TrJob::NdefVerify => {
            let Some(plan) = app.ndefw.plan.clone() else {
                return;
            };
            let path = nw::saved_binary_path(lines);
            let ok = path
                .as_ref()
                .and_then(|p| std::fs::read(p).ok())
                .is_some_and(|b| nw::verify_bytes(app.ndefw.target, &b, &plan.message));
            if let Some(p) = path {
                let _ = std::fs::remove_file(&p);
                let _ = std::fs::remove_file(std::path::Path::new(&p).with_extension("json"));
            }
            app.ndefw.status = if ok {
                WriteStatus::Verified
            } else {
                WriteStatus::Mismatch
            };
        }
        TrJob::NdefVerify15(b) => {
            let Some(plan) = app.ndefw.plan.clone() else {
                return;
            };
            let want = plan.expect_blocks.iter().find(|x| x.0 == *b).map(|x| x.1);
            if want.is_some() && nw::parse_15_rdbl(lines) == want {
                app.ndefw.t5_ok += 1;
            }
            if plan.expect_blocks.last().map(|x| x.0) == Some(*b) {
                app.ndefw.status = if app.ndefw.t5_ok == plan.expect_blocks.len() {
                    WriteStatus::Verified
                } else {
                    WriteStatus::Mismatch
                };
            }
        }
        TrJob::NdefRead => {
            app.ndefw.reading = false;
            let path = nw::saved_binary_path(lines);
            let data = path.as_ref().and_then(|p| std::fs::read(p).ok());
            if let Some(p) = &path {
                let _ = std::fs::remove_file(p);
                let _ = std::fs::remove_file(std::path::Path::new(p).with_extension("json"));
            }
            app.ndefw.read = Some(match data {
                Some(d) => nw::extract(app.ndefw.target, &d),
                None => Err(tr!("ndef-read-failed")),
            });
        }
        TrJob::NdefRead15 { block, last } => {
            match nw::parse_15_rdbl(lines) {
                Some(b) if app.ndefw.reading => app.ndefw.read15.extend(b),
                _ => app.ndefw.reading = false,
            }
            if block == last || !app.ndefw.reading {
                let ok = app.ndefw.reading;
                app.ndefw.reading = false;
                let buf = std::mem::take(&mut app.ndefw.read15);
                app.ndefw.read = Some(if ok {
                    nw::extract(Target::Type5, &buf)
                } else {
                    Err(tr!("ndef-read-failed"))
                });
            }
        }
        TrJob::NdefFormat => {
            if failed_line(lines) {
                app.toast(tr!("ndef-format-failed"), ToastKind::Error);
            } else {
                app.toast(tr!("ndef-format-ok"), ToastKind::Ok);
            }
        }
        _ => {}
    }
}

fn start_verify(app: &mut App) {
    let target = app.ndefw.target;
    app.ndefw.status = WriteStatus::Verifying;
    if let Some(cmd) = target.verify_read(VERIFY_FILE) {
        app.run(&cmd, Job::Tr(TrJob::NdefVerify));
    } else if let Some(plan) = app.ndefw.plan.clone() {
        app.ndefw.t5_ok = 0;
        for (b, _) in &plan.expect_blocks {
            app.run(
                &format!("hf 15 rdbl -* -b {b}"),
                Job::Tr(TrJob::NdefVerify15(*b)),
            );
        }
    }
}

fn start_read(app: &mut App) {
    let target = app.ndefw.target;
    app.ndefw.read = None;
    app.ndefw.reading = true;
    app.ndefw.read15.clear();
    if let Some(cmd) = target.verify_read(READ_FILE) {
        if app.run(&cmd, Job::Tr(TrJob::NdefRead)).is_none() {
            app.ndefw.reading = false;
        }
    } else {
        let last = (app.ndefw.opts.t5_blocks.clamp(2, 256) - 1) as u8;
        for b in 0..=last {
            app.run(
                &format!("hf 15 rdbl -* -b {b}"),
                Job::Tr(TrJob::NdefRead15 { block: b, last }),
            );
        }
    }
}

fn family_label(t: Target) -> String {
    tr!(t.key())
}

/// Panel del escritor NDEF (entrada "NDEF" de HF).
pub fn writer(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(
        RichText::new(tr!("ndef-writer-title"))
            .size(20.0)
            .family(t.heading_family())
            .color(t.text),
    );
    ui.add_space(8.0);
    // Destino.
    ui.horizontal_wrapped(|ui| {
        for k in Target::KINDS {
            let sel = app.ndefw.target.same_family(k);
            if ui.selectable_label(sel, family_label(k)).clicked() && !sel {
                app.ndefw.target = k;
                app.ndefw.status = WriteStatus::Idle;
            }
        }
    });
    ui.add_space(6.0);
    target_options(app, ui, &t);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let can = app.connected() && !app.busy();
        let probe = app
            .ndefw
            .target
            .verify_read(READ_FILE)
            .unwrap_or_else(|| "hf 15 rdbl -* -b 0".into());
        let avail = crate::commands::line_is_valid(&app.catalog, &probe);
        let r = ui.add_enabled(
            can && avail,
            egui::Button::new(format!("{}  {}", ic::DOWNLOAD_SIMPLE, tr!("ndef-read")))
                .min_size(egui::vec2(0.0, 30.0)),
        );
        let r = if avail {
            r.on_hover_text(probe)
        } else {
            r.on_disabled_hover_text(tr!("tr-not-in-build"))
        };
        if r.clicked() {
            start_read(app);
        }
        if app.ndefw.reading {
            ui.spinner();
        }
        if app.ndefw.read.is_some() || app.ndefw.status != WriteStatus::Idle {
            let p = app.ndefw.target.trace_proto();
            if ui
                .button(format!("{}  {}", ic::WAVEFORM, tr!("tr-view-trace")))
                .on_hover_text(format!("trace list -t {p}"))
                .clicked()
            {
                app.trace.open(p);
            }
        }
    });
    if let Some(res) = &app.ndefw.read {
        ui.add_space(8.0);
        match res {
            Ok((recs, tlvs)) => {
                ui.label(RichText::new(tr!("ndef-on-tag")).strong().color(t.text));
                ui.add_space(4.0);
                show(ui, &t, recs);
                let areas: Vec<String> = tlvs
                    .iter()
                    .filter_map(|x| x.control_area().map(|a| (x.tag, a)))
                    .map(|(tag, a)| match a.bytes_per_bit {
                        Some(bpb) => tr!(
                            "ndef-lock-area",
                            addr = a.byte_addr,
                            bits = a.size,
                            bpb = bpb
                        ),
                        None => tr!(
                            "ndef-mem-area",
                            addr = a.byte_addr,
                            n = a.size,
                            tag = tag as u32
                        ),
                    })
                    .collect();
                for a in areas {
                    ui.label(RichText::new(a).small().color(t.muted));
                }
            }
            Err(e) => {
                ui.label(RichText::new(format!("{}  {e}", ic::WARNING_CIRCLE)).color(t.warning));
            }
        }
    }
    ui.add_space(14.0);
    ui.separator();
    ui.add_space(10.0);
    let cap = app
        .ndefw
        .target
        .capacity(app.ndefw.opts.t5_blocks)
        .unwrap_or(0);
    let mut draft = std::mem::take(&mut app.ndefw.draft);
    let use_bytes = composer(ui, &t, &mut draft, cap);
    app.ndefw.draft = draft;
    if use_bytes.is_some() {
        confirm_write(app);
    }
    ui.add_space(10.0);
    status_line(ui, &t, &app.ndefw.status);
}

fn target_options(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut format_cmd: Option<String> = None;
    let w = &mut app.ndefw;
    let hint = |ui: &mut egui::Ui, k: &str| {
        ui.label(RichText::new(tr!(k)).color(t.muted));
    };
    match &mut w.target {
        Target::Type2(v) => {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("ndef-t2")
                    .selected_text(v.name())
                    .show_ui(ui, |ui| {
                        for x in T2::ALL {
                            ui.selectable_value(v, x, x.name());
                        }
                    });
                ui.label(RichText::new(tr!("ndef-key-opt")).color(t.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut w.opts.t2_key)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("FFFFFFFF")
                        .desired_width(160.0),
                ); // i18n-ok
            });
            hint(ui, "ndef-t2-hint");
        }
        Target::Classic(m) => {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("ndef-mfc")
                    .selected_text(m.name())
                    .show_ui(ui, |ui| {
                        for x in Mfc::ALL {
                            ui.selectable_value(m, x, x.name());
                        }
                    });
                let flag = m.flag();
                if ui
                    .button(tr!("ndef-format"))
                    .on_hover_text(tr!("ndef-format-tip"))
                    .clicked()
                {
                    format_cmd = Some(format!("hf mf ndefformat {flag}"));
                }
            });
            hint(ui, "ndef-mfc-hint");
        }
        Target::Plus => {
            if ui
                .button(tr!("ndef-format"))
                .on_hover_text(tr!("ndef-format-tip"))
                .clicked()
            {
                format_cmd = Some("hf mfp ndefformat".into());
            }
            hint(ui, "ndef-mfp-hint");
        }
        Target::Type4 => {
            if ui
                .button(tr!("ndef-format"))
                .on_hover_text(tr!("ndef-format-tip"))
                .clicked()
            {
                format_cmd = Some("hf 14a ndefformat".into());
            }
            hint(ui, "ndef-t4-hint");
        }
        Target::Ntag424 => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("ndef-keyno")).color(t.muted));
                ui.add(egui::DragValue::new(&mut w.opts.n424_keyno).range(0..=4));
                ui.label(RichText::new(tr!("ndef-aes-key")).color(t.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut w.opts.n424_key)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(280.0),
                );
                egui::ComboBox::from_id_salt("ndef-424m")
                    .selected_text(w.opts.n424_mode)
                    .show_ui(ui, |ui| {
                        for m in ["plain", "mac", "encrypt"] {
                            ui.selectable_value(&mut w.opts.n424_mode, m, m);
                        }
                    });
            });
            hint(ui, "ndef-t424-hint");
        }
        Target::Type5 => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("ndef-t5-blocks")).color(t.muted));
                ui.add(egui::DragValue::new(&mut w.opts.t5_blocks).range(2..=256));
            });
            hint(ui, "ndef-t5-hint");
        }
        Target::Type1 => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("ndef-t1-cc")).color(t.muted));
                let mut cc = ndef::hex(&w.opts.t1_cc);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut cc)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(110.0),
                    )
                    .changed()
                    && let Some(b) =
                        ndef::unhex(&cc).and_then(|b| <[u8; 4]>::try_from(b.as_slice()).ok())
                {
                    w.opts.t1_cc = b;
                }
            });
            hint(ui, "ndef-t1-hint");
        }
    }
    if let Some(cmd) = format_cmd {
        app.ask_confirm(
            tr!("ndef-format-title"),
            tr!("ndef-format-body"),
            vec![(cmd, Job::Tr(TrJob::NdefFormat))],
            None,
        );
    }
}

fn confirm_write(app: &mut App) {
    let records = match app.ndefw.draft.records() {
        Ok(r) => r,
        Err(e) => return app.toast(tr!(&e), ToastKind::Error),
    };
    let plan = match nw::plan(app.ndefw.target, &records, &app.ndefw.opts) {
        Ok(p) => p,
        Err(e) => return app.toast(tr!(&e), ToastKind::Error),
    };
    if let Some(bad) = plan
        .writes
        .iter()
        .find(|w| !crate::commands::line_is_valid(&app.catalog, w))
    {
        return app.toast(
            tr!("ndef-not-in-build", cmd = bad.as_str()),
            ToastKind::Error,
        );
    }
    let total = plan.writes.len();
    let cmds: Vec<(String, Job)> = plan
        .writes
        .iter()
        .enumerate()
        .map(|(i, w)| (w.clone(), Job::Tr(TrJob::NdefWrite { n: i + 1, total })))
        .collect();
    let body = tr!(
        "ndef-confirm-body",
        target = family_label(app.ndefw.target),
        n = total,
        bytes = plan.message.len()
    );
    app.ndefw.plan = Some(plan);
    app.ndefw.status = WriteStatus::Idle;
    app.ask_confirm(tr!("ndef-confirm-title"), body, cmds, None);
}

fn status_line(ui: &mut egui::Ui, t: &Tokens, s: &WriteStatus) {
    let (text, color) = match s {
        WriteStatus::Idle => return,
        WriteStatus::Writing => (tr!("ndef-st-writing"), t.muted),
        WriteStatus::Verifying => (tr!("ndef-st-verifying"), t.muted),
        WriteStatus::Verified => (
            format!("{}  {}", ic::CHECK, tr!("ndef-st-verified")),
            t.success,
        ),
        WriteStatus::Mismatch => (
            format!("{}  {}", ic::WARNING_CIRCLE, tr!("ndef-st-mismatch")),
            t.danger,
        ),
        WriteStatus::Failed(e) => (format!("{}  {e}", ic::WARNING_CIRCLE), t.danger),
    };
    ui.label(RichText::new(text).color(color));
}
