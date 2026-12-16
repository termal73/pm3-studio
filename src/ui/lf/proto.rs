//! Panel destacado de un protocolo LF: lectura con campos y formatos impresos,
//! codificador validado, clonado con comprobación previa y lectura posterior,
//! emulación, prueba de lector, lote, Flipper y el resto de órdenes.

use super::super::widgets as w;
use super::super::{App, Job, Section, ToastKind};
use super::{LfState, Verify, allcmds};
use crate::icons as ic;
use crate::lf::t55xx::{self, Detect};
use crate::lf::{Decoded, Field, FieldKind, LfJob, LfProtocol, Modulation, Values};
use crate::tr;
use eframe::egui::{self, RichText};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Read,
    Clone,
    Emulate,
    Reader,
    Batch,
    Flipper,
    All,
}

impl Tab {
    fn key(self) -> &'static str {
        match self {
            Tab::Read => "lf-tab-read",
            Tab::Clone => "lf-tab-clone",
            Tab::Emulate => "lf-tab-emulate",
            Tab::Reader => "lf-tab-reader",
            Tab::Batch => "lf-tab-batch",
            Tab::Flipper => "lf-tab-flipper",
            Tab::All => "lf-tab-all",
        }
    }
}

/// Chip de destino del clonado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Target {
    #[default]
    T5577,
    Q5,
    Em4305,
}

impl Target {
    pub fn flag(self) -> &'static str {
        match self {
            Target::T5577 => "",
            Target::Q5 => "--q5",
            Target::Em4305 => "--em",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Target::T5577 => "T5577 / T55x7",
            Target::Q5 => "Q5 / T5555",
            Target::Em4305 => "EM4305 / EM4469",
        }
    }

    /// Orden con la que se comprueba qué hay en la antena antes de escribir.
    pub fn detect_cmd(self) -> &'static str {
        match self {
            Target::Em4305 => "lf em 4x05 info",
            _ => "lf t55xx detect",
        }
    }
}

/// Lo que respondió la comprobación previa al clonado.
#[derive(Clone, Debug, PartialEq)]
pub enum CloneCheck {
    T55(Detect),
    Em(String),
    Nothing,
}

impl CloneCheck {
    pub fn from_output(lines: &[String]) -> CloneCheck {
        if let Some(d) = t55xx::parse_detect(lines) {
            return CloneCheck::T55(d);
        }
        if let Some(l) = lines.iter().find(|l| l.contains("Chip type")) {
            return CloneCheck::Em(l.split("Chip type").nth(1).unwrap_or("").trim_start_matches(['.', ' ']).trim().to_string());
        }
        CloneCheck::Nothing
    }

    /// ¿Vale como destino para `target`?
    pub fn fits(&self, target: Target) -> bool {
        match (self, target) {
            (CloneCheck::T55(d), Target::Q5) => d.is_q5(),
            (CloneCheck::T55(d), Target::T5577) => !d.is_q5(),
            (CloneCheck::Em(_), Target::Em4305) => true,
            _ => false,
        }
    }
}

/// Destinos que admite el `clone` de este protocolo en el catálogo.
pub fn targets(app: &App, p: &dyn LfProtocol) -> Vec<Target> {
    let Some(c) = app.catalog.get(&format!("{} clone", p.prefix())) else { return vec![] };
    let mut v = vec![Target::T5577];
    for t in [Target::Q5, Target::Em4305] {
        if c.options.iter().any(|o| o.long.as_deref() == Some(t.flag())) {
            v.push(t);
        }
    }
    v
}

fn has_cmd(app: &App, p: &dyn LfProtocol, last: &str) -> bool {
    app.catalog.get(&format!("{} {last}", p.prefix())).is_some()
}

fn tabs(app: &App, p: &dyn LfProtocol) -> Vec<Tab> {
    let mut v = vec![Tab::Read];
    if has_cmd(app, p, "clone") && !p.fields().is_empty() {
        v.push(Tab::Clone);
    }
    if has_cmd(app, p, "sim") && !p.fields().is_empty() {
        v.push(Tab::Emulate);
    }
    if has_cmd(app, p, "brute") {
        v.push(Tab::Reader);
    }
    v.push(Tab::Batch);
    if p.flipper().is_some() {
        v.push(Tab::Flipper);
    }
    v.push(Tab::All);
    v
}

/// Valores del codificador: lo escrito o el valor por defecto de cada campo.
pub fn enc_values(lf: &LfState, p: &dyn LfProtocol) -> Values {
    let cur = lf.enc.get(p.prefix());
    p.fields().iter().map(|f| (f.id.to_string(), cur.and_then(|c| c.get(f.id)).cloned().unwrap_or_else(|| f.default.to_string()))).collect()
}

/// Etiqueta de un campo o formato: clave i18n o texto técnico literal.
pub fn label(s: &str) -> String {
    if s.starts_with("lf-") { tr!(s) } else { s.to_string() }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let prefix = p.prefix();
    ui.horizontal(|ui| {
        ui.label(RichText::new(p.name()).size(20.0).family(t.heading_family()).color(t.text));
        let m = match p.modulation() {
            Modulation::Ask => "ASK",
            Modulation::Fsk => "FSK",
            Modulation::Psk => "PSK",
            Modulation::Biphase => "Biphase",
            Modulation::Nrz => "NRZ",
            Modulation::Hdx => "HDX",
            Modulation::Other => "",
        };
        ui.label(RichText::new(format!("{} kHz  {m}", p.freq_khz())).monospace().color(t.muted));
    });
    ui.label(RichText::new(tr!(p.desc())).color(t.muted));
    if !p.aliases().is_empty() {
        ui.label(RichText::new(tr!("lf-aka", names = p.aliases().join(", "))).small().color(t.muted));
    }
    for n in p.notes() {
        ui.label(RichText::new(tr!(n)).color(t.warning));
    }
    if p.freq_khz() != 125 {
        antenna_hint(app, ui);
    }
    ui.add_space(10.0);

    let tabs = tabs(app, p);
    let mut cur = app.lf.tab.get(prefix).copied().unwrap_or_default();
    if !tabs.contains(&cur) {
        cur = Tab::Read;
    }
    ui.horizontal(|ui| {
        for tb in &tabs {
            if ui.selectable_label(cur == *tb, RichText::new(tr!(tb.key())).color(if cur == *tb { t.accent } else { t.text })).clicked() {
                cur = *tb;
            }
        }
    });
    app.lf.tab.insert(prefix.to_string(), cur);
    ui.separator();
    ui.add_space(8.0);
    match cur {
        Tab::Read => read_tab(app, ui, p),
        Tab::Clone => clone_tab(app, ui, p),
        Tab::Emulate => emulate_tab(app, ui, p),
        Tab::Reader => reader_tab(app, ui, p),
        Tab::Batch => batch_tab(app, ui, p),
        Tab::Flipper => flipper_tab(app, ui, p),
        Tab::All => {
            let v = enc_values(&app.lf, p);
            let prefill: Vec<(&str, String)> = p.fields().iter().filter(|f| !f.flag.is_empty()).filter_map(|f| v.get(f.id).map(|x| (f.flag, x.clone()))).collect();
            allcmds::section(app, ui, prefix, &prefill);
            ui.add_space(8.0);
            super::last_output(app, ui, prefix);
        }
    }
}

/// Pista de antena para 134 kHz (FDX-B, TI, COTAG) con el último `hw tune`.
pub fn antenna_hint(app: &App, ui: &mut egui::Ui) {
    let t = &app.t;
    match app.device.tune.as_ref().and_then(|x| x.lf_134_v) {
        Some(v) => {
            let low = v < 10.0;
            ui.label(RichText::new(tr!("lf-ant-134", v = format!("{v:.1}"))).color(if low { t.warning } else { t.muted }));
            if low {
                ui.label(RichText::new(tr!("lf-ant-134-low")).color(t.warning));
            }
        }
        None => {
            ui.label(RichText::new(tr!("lf-ant-134-none")).color(t.muted));
        }
    }
}

fn decoded_view(app: &App, ui: &mut egui::Ui, d: &Decoded, id: &str) {
    let t = &app.t;
    ui.label(RichText::new(&d.id).monospace().size(22.0).color(t.text));
    ui.add_space(6.0);
    egui::Grid::new(("lfdec", id)).num_columns(2).spacing([20.0, 5.0]).show(ui, |ui| {
        for (k, v) in &d.fields {
            ui.label(RichText::new(label(k)).color(t.muted));
            ui.label(RichText::new(v).monospace().color(t.text));
            ui.end_row();
        }
        for (k, ok) in &d.checks {
            ui.label(RichText::new(label(k)).color(t.muted));
            ui.label(RichText::new(if *ok { tr!("lf-check-ok") } else { tr!("lf-check-bad") }).color(if *ok { t.success } else { t.danger }));
            ui.end_row();
        }
        if let Some(r) = &d.raw {
            ui.label(RichText::new(tr!("lf-f-raw")).color(t.muted));
            ui.label(RichText::new(r).monospace().color(t.secondary));
            ui.end_row();
        }
    });
    if !d.printed.is_empty() {
        ui.add_space(10.0);
        ui.label(RichText::new(tr!("lf-printed")).strong().color(t.text));
        ui.label(RichText::new(tr!("lf-printed-hint")).small().color(t.muted));
        egui::Grid::new(("lfprint", id)).num_columns(2).spacing([20.0, 4.0]).striped(true).show(ui, |ui| {
            for (k, v) in &d.printed {
                ui.label(RichText::new(label(k)).color(t.muted));
                ui.label(RichText::new(v).monospace().color(t.text));
                ui.end_row();
            }
        });
    }
}

fn read_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let prefix = p.prefix();
    let cmd = format!("{prefix} reader");
    let reading = app.lf.reading.as_deref() == Some(prefix);
    ui.horizontal(|ui| {
        if w::primary(ui, &t, &format!("{}  {}", ic::WAVE_SINE, tr!("read-card")), app.connected() && !app.busy()).clicked() {
            app.lf.reading = Some(prefix.to_string());
            app.run(&cmd, Job::LfRead(prefix.to_string()));
        }
        ui.label(RichText::new(&cmd).monospace().color(t.muted));
        if reading {
            ui.add(egui::Spinner::new().color(t.accent));
        }
    });
    ui.add_space(12.0);
    match app.lf.decoded.get(prefix).cloned() {
        Some(d) => {
            decoded_view(app, ui, &d, prefix);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if has_cmd(app, p, "clone") && !p.fields().is_empty() && ui.button(tr!("lf-use-clone")).clicked() {
                    app.lf.enc.insert(prefix.to_string(), d.values.clone());
                    app.lf.tab.insert(prefix.to_string(), Tab::Clone);
                }
                if has_cmd(app, p, "sim") && !p.fields().is_empty() && ui.button(tr!("lf-use-sim")).clicked() {
                    app.lf.enc.insert(prefix.to_string(), d.values.clone());
                    app.lf.tab.insert(prefix.to_string(), Tab::Emulate);
                }
            });
        }
        None => {
            if let Some(lines) = app.lf.raw.get(prefix).cloned() {
                ui.label(RichText::new(tr!("lf-no-decode")).color(t.warning));
                let help = match p.modulation() {
                    Modulation::Psk => tr!("lf-demod-psk"),
                    Modulation::Fsk => tr!("lf-demod-fsk"),
                    _ => tr!("lf-demod-ask"),
                };
                ui.label(RichText::new(help).color(t.muted));
                egui::CollapsingHeader::new(tr!("raw-output")).id_salt(("lfraw", prefix)).show(ui, |ui| w::mono_block(ui, &t, &lines.join("\n")));
            } else {
                ui.label(RichText::new(tr!("lf-read-hint")).color(t.muted));
            }
        }
    }
}

/// Formulario del codificador; devuelve los valores validados o los errores.
fn encoder(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) -> Result<Values, Vec<(String, String)>> {
    let t = app.t.clone();
    let prefix = p.prefix();
    let mut v = enc_values(&app.lf, p);
    let checked = crate::lf::validate(p.fields(), &v);
    let errs: Vec<(String, String)> = checked.as_ref().err().cloned().unwrap_or_default();
    egui::Grid::new(("lfenc", prefix)).num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        for f in p.fields() {
            field_input(ui, &t, f, &mut v, prefix);
            if let Some((_, e)) = errs.iter().find(|(id, _)| id == f.id) {
                ui.label("");
                ui.label(RichText::new(e).small().color(t.danger));
                ui.end_row();
            }
        }
    });
    app.lf.enc.insert(prefix.to_string(), v.clone());
    let checked = crate::lf::validate(p.fields(), &v);
    match checked {
        Ok(ok) => match p.encode(&ok) {
            Ok(_) => Ok(ok),
            Err(e) => Err(vec![(String::new(), e)]),
        },
        Err(e) => Err(e),
    }
}

fn field_input(ui: &mut egui::Ui, t: &crate::theme::Tokens, f: &Field, v: &mut Values, prefix: &str) {
    ui.label(RichText::new(label(f.label)).color(t.text));
    let cur = v.entry(f.id.to_string()).or_insert_with(|| f.default.to_string());
    match f.kind {
        FieldKind::Choice(opts) => {
            egui::ComboBox::from_id_salt(("lfch", prefix, f.id)).selected_text(RichText::new(cur.as_str()).monospace()).width(200.0).show_ui(ui, |ui| {
                for o in opts {
                    ui.selectable_value(cur, o.to_string(), RichText::new(*o).monospace());
                }
            });
        }
        FieldKind::Flag => {
            let mut on = cur == "1";
            if ui.checkbox(&mut on, "").changed() {
                *cur = if on { "1".into() } else { "0".into() };
            }
        }
        FieldKind::Dec(min, max) => {
            ui.add(egui::TextEdit::singleline(cur).font(egui::TextStyle::Monospace).desired_width(200.0).hint_text(format!("{min}-{max}")));
        }
        FieldKind::Hex(a, b) => {
            let hint = if a == b { format!("hex, {a} B") } else { format!("hex, {a}-{b} B") };
            ui.add(egui::TextEdit::singleline(cur).font(egui::TextStyle::Monospace).desired_width(260.0).hint_text(hint));
        }
        FieldKind::Text(_) => {
            ui.add(egui::TextEdit::singleline(cur).font(egui::TextStyle::Monospace).desired_width(200.0));
        }
    }
    ui.end_row();
}

fn encoded_preview(app: &App, ui: &mut egui::Ui, p: &dyn LfProtocol, v: &Values) {
    let t = &app.t;
    let Ok(e) = p.encode(v) else { return };
    egui::Grid::new(("lfprev", p.prefix())).num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
        if !e.raw.is_empty() {
            ui.label(RichText::new(tr!("lf-f-raw")).color(t.muted));
            ui.label(RichText::new(&e.raw).monospace().color(t.secondary));
            ui.end_row();
        }
        if !e.blocks.is_empty() {
            ui.label(RichText::new(tr!("lf-blocks")).color(t.muted));
            ui.label(RichText::new(e.blocks.iter().map(|b| format!("{b:08X}")).collect::<Vec<_>>().join(" ")).monospace().color(t.text));
            ui.end_row();
        }
        for (k, x) in &e.printed {
            ui.label(RichText::new(label(k)).color(t.muted));
            ui.label(RichText::new(x).monospace().color(t.text));
            ui.end_row();
        }
    });
}

/// Línea `clone` para los valores y el destino.
pub fn clone_line(p: &dyn LfProtocol, v: &Values, target: Target) -> String {
    let args = p.args(v);
    let mut l = format!("{} clone", p.prefix());
    if !args.is_empty() {
        l.push(' ');
        l.push_str(&args);
    }
    if !target.flag().is_empty() {
        l.push(' ');
        l.push_str(target.flag());
    }
    l
}

fn clone_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let prefix = p.prefix();
    let ok = encoder(app, ui, p);
    ui.add_space(10.0);
    let v = match ok {
        Ok(v) => {
            encoded_preview(app, ui, p, &v);
            v
        }
        Err(e) => {
            for (id, msg) in e.iter().filter(|(id, _)| id.is_empty()) {
                let _ = id;
                ui.label(RichText::new(msg).color(t.danger));
            }
            return;
        }
    };
    ui.add_space(14.0);
    ui.label(RichText::new(tr!("lf-clone-target")).strong().color(t.text));
    let tg = targets(app, p);
    let mut target = app.lf.target.get(prefix).copied().unwrap_or_default();
    ui.horizontal(|ui| {
        for x in &tg {
            if ui.radio(target == *x, x.label()).clicked() {
                target = *x;
                app.lf.clone_check.remove(prefix);
            }
        }
    });
    app.lf.target.insert(prefix.to_string(), target);
    ui.add_space(8.0);

    // 1. Comprobar qué hay en la antena.
    let ready = app.connected() && !app.busy();
    ui.horizontal(|ui| {
        if ui.add_enabled(ready, egui::Button::new(format!("1.  {}", tr!("lf-clone-detect")))).clicked() {
            app.lf.clone_check.remove(prefix);
            app.lf.reading = Some(prefix.to_string());
            app.run(target.detect_cmd(), Job::LfX(LfJob::CloneDetect { prefix: prefix.to_string() }));
        }
        ui.label(RichText::new(target.detect_cmd()).monospace().color(t.muted));
    });
    let check = app.lf.clone_check.get(prefix).cloned();
    let fits = check.as_ref().is_some_and(|c| c.fits(target));
    if let Some(c) = &check {
        let (txt, col) = match c {
            CloneCheck::T55(d) => {
                let what = d.block0.and_then(t55xx::preset_name).map(|n| tr!("lf-clone-holds", what = n)).unwrap_or_default();
                let pw = if d.password_set { tr!("lf-clone-pwd") } else { String::new() };
                (format!("{} {} {what} {pw}", tr!("lf-clone-found", chip = d.chip.clone()), d.block0.map(|b| format!("{b:08X}")).unwrap_or_default()), if fits && !d.password_set { t.success } else { t.warning })
            }
            CloneCheck::Em(chip) => (tr!("lf-clone-found", chip = chip.clone()), if fits { t.success } else { t.warning }),
            CloneCheck::Nothing => (tr!("lf-clone-none"), t.warning),
        };
        ui.label(RichText::new(txt).color(col));
        if !fits {
            ui.label(RichText::new(tr!("lf-clone-mismatch", target = target.label())).color(t.warning));
        }
    }
    ui.add_space(8.0);

    // 2. Escribir y leer de nuevo.
    let line = clone_line(p, &v, target);
    ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
    ui.add_space(4.0);
    let mut force = app.lf.secret_ack.contains(&format!("{prefix}|force"));
    if check.is_some() && !fits
        && ui.checkbox(&mut force, tr!("lf-clone-force")).changed() {
            if force {
                app.lf.secret_ack.insert(format!("{prefix}|force"));
            } else {
                app.lf.secret_ack.remove(&format!("{prefix}|force"));
            }
        }
    let can = ready && check.is_some() && (fits || force);
    if w::danger(ui, &t, &format!("2.  {}", tr!("lf-clone-write")), can).clicked() {
        app.lf.verify.remove(prefix);
        let read = format!("{prefix} reader");
        app.ask_confirm(
            tr!("lf-confirm-write-title"),
            tr!("lf-clone-confirm", target = target.label()),
            vec![(line, Job::LfX(LfJob::Cmd { owner: prefix.to_string(), name: format!("{prefix} clone") })), (read, Job::LfX(LfJob::Verify { prefix: prefix.to_string(), expected: v.clone() }))],
            None,
        );
    }
    if check.is_none() {
        ui.label(RichText::new(tr!("lf-clone-detect-first")).small().color(t.muted));
    }
    match app.lf.verify.get(prefix) {
        Some(Verify::Ok(got)) => {
            ui.label(RichText::new(tr!("lf-verify-ok")).color(t.success));
            ui.label(RichText::new(summary(got)).monospace().color(t.text));
        }
        Some(Verify::Mismatch { expected, got }) => {
            ui.label(RichText::new(tr!("lf-verify-bad")).color(t.danger));
            ui.label(RichText::new(tr!("lf-verify-expected", v = summary(expected))).monospace().color(t.text));
            ui.label(RichText::new(tr!("lf-verify-got", v = got.as_ref().map(summary).unwrap_or_else(|| tr!("lf-verify-nothing")))).monospace().color(t.danger));
        }
        None => {}
    }
    ui.add_space(6.0);
    super::last_output(app, ui, prefix);
}

fn summary(v: &Values) -> String {
    v.iter().filter(|(_, x)| !x.is_empty()).map(|(k, x)| format!("{k}={x}")).collect::<Vec<_>>().join("  ")
}

fn emulate_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let Ok(v) = encoder(app, ui, p) else { return };
    ui.add_space(10.0);
    let args = p.sim_args(&v);
    let line = format!("{} sim{}{args}", p.prefix(), if args.is_empty() { "" } else { " " });
    ui.label(RichText::new(format!("pm3 --> {line}")).monospace().color(t.secondary));
    ui.label(RichText::new(tr!("lf-sim-note")).small().color(t.muted));
    ui.add_space(6.0);
    if w::primary(ui, &t, &format!("{}  {}", ic::BROADCAST, tr!("start-sim")), app.connected() && !app.busy()).clicked() {
        app.sim.start(line.clone(), format!("{} sim", p.prefix()));
        app.run(&line, Job::Sim);
        app.set_section(Section::Simulate);
    }
}

fn reader_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let name = format!("{} brute", p.prefix());
    let Some(cmd) = app.catalog.get(&name).cloned() else { return };
    ui.label(RichText::new(tr!("lf-reader-title")).strong().color(t.warning));
    ui.label(RichText::new(tr!("brute-notice")).color(t.warning));
    ui.checkbox(&mut app.lf.brute_ack, tr!("brute-ack"));
    if !app.lf.brute_ack {
        return;
    }
    ui.add_space(8.0);
    let v = enc_values(&app.lf, p);
    let prefill: Vec<(&str, String)> = ["--fc", "--fmt", "--cn", "-w", "--wiegand"]
        .iter()
        .filter_map(|f| p.fields().iter().find(|x| x.flag == *f || (*f == "-w" && x.flag == "--wiegand")).and_then(|x| v.get(x.id)).map(|x| (*f, x.clone())))
        .collect();
    allcmds::form(app, ui, &cmd, p.prefix(), &prefill);
}

/// Añade una fila al lote; devuelve si hay que seguir leyendo.
pub fn batch_row(lf: &mut LfState, prefix: &str, d: Option<Decoded>) -> bool {
    let Some(b) = lf.batches.get_mut(prefix) else { return false };
    if let Some(d) = d {
        let mut cells = vec![d.id.clone()];
        cells.extend(b.columns.iter().skip(1).map(|c| d.values.get(&c.id).cloned().unwrap_or_default()));
        b.push(cells);
    }
    b.running
}

fn batch_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let prefix = p.prefix();
    if !app.lf.batches.contains_key(prefix) {
        let mut cols = vec![crate::batch::Column::new("id", &tr!("lf-f-id"))];
        cols.extend(p.fields().iter().filter(|f| f.kind != FieldKind::Flag).map(|f| crate::batch::Column::new(f.id, &label(f.label))));
        app.lf.batches.insert(prefix.to_string(), crate::batch::Batch::new(p.name(), cols));
    }
    ui.label(RichText::new(tr!("lf-batch-hint")).color(t.muted));
    ui.add_space(6.0);
    let running = app.lf.batches.get(prefix).is_some_and(|b| b.running);
    if !running && w::primary(ui, &t, &format!("{}  {}", ic::PLAY, tr!("lf-batch-start")), app.connected() && !app.busy()).clicked() {
        if let Some(b) = app.lf.batches.get_mut(prefix) {
            b.running = true;
        }
        app.run(&format!("{prefix} reader"), Job::LfX(LfJob::Batch { prefix: prefix.to_string() }));
    }
    ui.add_space(8.0);
    if let Some(mut b) = app.lf.batches.remove(prefix) {
        super::super::batch::show(app, ui, &mut b);
        app.lf.batches.insert(prefix.to_string(), b);
    }
}

fn flipper_tab(app: &mut App, ui: &mut egui::Ui, p: &'static dyn LfProtocol) {
    let t = app.t.clone();
    let prefix = p.prefix();
    let Ok(v) = encoder(app, ui, p) else { return };
    ui.add_space(10.0);
    let file = match (p.flipper_type(&v), p.to_flipper(&v)) {
        (Some(kt), Some(data)) => Some(crate::flipper::rfid::RfidFile { key_type: kt.to_string(), data }),
        _ => None,
    };
    let Some(file) = file else {
        ui.label(RichText::new(tr!("flp-no-export")).color(t.warning));
        return;
    };
    let text = crate::flipper::rfid::to_string(&file);
    w::mono_block(ui, &t, &text);
    ui.add_space(6.0);
    let key = format!("flp-save|{prefix}");
    ui.horizontal(|ui| {
        if ui.button(format!("{}  {}", ic::FLOPPY_DISK, tr!("flp-save"))).clicked() {
            let name = format!("{}.rfid", p.name().replace([' ', '/'], "_"));
            crate::filedlg::open_keyed(ui.ctx(), &key, crate::filedlg::Pick::Save, rfd::FileDialog::new().add_filter("Flipper RFID", &["rfid"]).set_file_name(name));
        }
        if ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("flp-load"))).clicked() {
            crate::filedlg::open_keyed(ui.ctx(), &format!("flp-load|{prefix}"), crate::filedlg::Pick::Open, rfd::FileDialog::new().add_filter("Flipper RFID", &["rfid"]));
        }
    });
    if let Some(paths) = crate::filedlg::take_keyed(&key)
        && let Some(path) = paths.first()
    {
        match std::fs::write(path, &text) {
            Ok(()) => app.toast(tr!("saved", file = path.to_string_lossy().to_string()), ToastKind::Ok),
            Err(e) => app.toast(e.to_string(), ToastKind::Error),
        }
    }
    if let Some(paths) = crate::filedlg::take_keyed(&format!("flp-load|{prefix}"))
        && let Some(path) = paths.first()
    {
        let res = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|s| crate::flipper::rfid::parse(&s));
        match res.map(|f| crate::lf::by_flipper(&f.key_type).filter(|q| q.prefix() == prefix).and_then(|q| q.values_from_flipper_typed(&f.key_type, &f.data))) {
            Ok(Some(vals)) => {
                app.lf.enc.insert(prefix.to_string(), vals);
                app.toast(tr!("flp-loaded"), ToastKind::Ok);
            }
            Ok(None) => app.toast(tr!("flp-other-proto"), ToastKind::Error),
            Err(e) => app.toast(e, ToastKind::Error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Catalog;

    /// Las líneas `clone` y `sim` que genera cada codificador solo usan
    /// opciones que existen en el catálogo.
    #[test]
    fn generated_lines_use_catalog_flags() {
        let cat = Catalog::bundled();
        for p in crate::lf::all() {
            let v = crate::lf::validate(p.fields(), &Values::new());
            let Ok(v) = v else { continue };
            if p.encode(&v).is_err() {
                continue;
            }
            for (cmd, args) in [(format!("{} clone", p.prefix()), p.args(&v)), (format!("{} sim", p.prefix()), p.sim_args(&v))] {
                let Some(c) = cat.get(&cmd) else { continue };
                for a in args.split_whitespace().filter(|a| a.starts_with('-')) {
                    assert!(c.options.iter().any(|o| o.long.as_deref() == Some(a) || o.short.as_deref() == Some(a)), "{cmd}: {a}");
                }
            }
        }
    }

    #[test]
    fn clone_check_and_targets() {
        let lines: Vec<String> = ["[=]  Chip type......... Q5/T5555", "[=]  Block0............ 6001F004"].iter().map(|s| s.to_string()).collect();
        let c = CloneCheck::from_output(&lines);
        assert!(c.fits(Target::Q5) && !c.fits(Target::T5577));
        let em = CloneCheck::from_output(&["[+] Chip type..... EM4305".to_string()]);
        assert!(em.fits(Target::Em4305));
        let p = crate::lf::by_prefix("lf em 410x").unwrap();
        let v = crate::lf::validate(p.fields(), &crate::lf::vals(&[("id", "0F0368568B".into())])).unwrap();
        assert_eq!(clone_line(p, &v, Target::Q5), "lf em 410x clone --id 0F0368568B --clk 64 --q5");
    }
}
