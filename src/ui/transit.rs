//! Panel "Transporte" (contrato C2–C5): lectura de tarjetas DESFire, FeliCa y
//! Calypso de transporte con sus decodificadores, siempre en solo lectura.
//! También reparte las respuestas de `Job::Tr` (traza y NDEF incluidas).

use super::{App, Job, ToastKind};
use crate::icons as ic;
use crate::theme::Tokens;
use crate::tr;
use crate::transit::{self as tr_, DesApp, Kind, Stamp, TrJob, TransitView, suica};
use crate::ui::widgets;
use eframe::egui::{self, Align, Layout, RichText};

/// Lo que escribe el cliente al guardar el volcado Calypso ("Saved to json file `...`").
const SAVED_JSON: &str = "json file"; // i18n-ok: salida del cliente

#[derive(Default)]
pub struct TransitState {
    pub view: Option<TransitView>,
    pub busy: bool,
    pub error: Option<String>,
    pub show_holder: bool,
    /// Protocolo de `trace list` de la última lectura.
    pub proto: Option<&'static str>,
    /// DESFire: AID presentes, tarjeta detectada, volcados pendientes y recibidos.
    aids: Vec<u32>,
    kind: Option<Kind>,
    pending: usize,
    apps: Vec<DesApp>,
    /// FeliCa: servicios y bloques leídos.
    services: Vec<u16>,
    history: Vec<(u8, [u8; 16])>,
    inout: Vec<(u8, [u8; 16])>,
}

impl TransitState {
    fn reset(&mut self) {
        *self = TransitState::default();
        self.busy = true;
    }

    /// Demo sintética para el modo e2e.
    pub fn load_demo(&mut self, which: &str) {
        self.busy = false;
        self.error = None;
        self.show_holder = false;
        self.proto = Some(match which {
            "suica" => "felica",
            "calypso" => "calypso",
            _ => "des",
        });
        self.view = match which {
            "suica" => Some(suica::sample_view()),
            "calypso" => tr_::calypso::sample_view(),
            "hsl" => tr_::hsl::sample_view(),
            "orca" => tr_::orca::sample_view(),
            "opal" => tr_::opal::sample_view(),
            "myki" => tr_::myki::sample_view(),
            "oyster" => Some(tr_::oyster::view(&[0x4F5931])),
            _ => tr_::clipper::sample_view(),
        };
    }
}

fn start(app: &mut App, cmd: &str, job: TrJob) {
    app.transit.reset();
    app.transit.proto = Some(match job {
        TrJob::FelSystems => "felica",
        TrJob::Calypso => "calypso",
        _ => "des",
    });
    if app.run(cmd, Job::Tr(job)).is_none() {
        app.transit.busy = false;
    }
}

fn queue(app: &mut App, cmd: String, job: TrJob) {
    if app.run(&cmd, Job::Tr(job)).is_some() {
        app.transit.pending += 1;
    }
}

fn fail(app: &mut App, key: &str) {
    app.transit.busy = false;
    app.transit.error = Some(tr!(key));
}

/// Reparte el final de cada `Job::Tr`.
pub fn on_done(app: &mut App, job: TrJob, lines: &[String]) {
    match &job {
        TrJob::TraceList | TrJob::TraceSave(_) | TrJob::TraceLoad(_) => {
            crate::ui::trace::on_done(app, &job, lines)
        }
        TrJob::NdefWrite { .. }
        | TrJob::NdefVerify
        | TrJob::NdefVerify15(_)
        | TrJob::NdefFormat
        | TrJob::NdefRead
        | TrJob::NdefRead15 { .. } => crate::ui::ndef::on_done(app, &job, lines),
        TrJob::DesAids => {
            let aids = tr_::parse_aids(lines);
            let kind = tr_::detect_desfire(&aids);
            app.transit.aids = aids.clone();
            app.transit.kind = kind;
            match kind {
                None => fail(
                    app,
                    if aids.is_empty() {
                        "tr-err-no-aids"
                    } else {
                        "tr-err-unknown-card"
                    },
                ),
                Some(Kind::Oyster) => {
                    app.transit.busy = false;
                    app.transit.view = Some(tr_::oyster::view(&aids));
                }
                Some(k) => {
                    for aid in k.dump_aids(&aids) {
                        queue(
                            app,
                            format!("hf mfdes dump --aid {aid:06X} --no-auth"),
                            TrJob::DesDump(aid),
                        );
                    }
                    if app.transit.pending == 0 {
                        fail(app, "tr-err-read");
                    }
                }
            }
        }
        TrJob::DesDump(aid) => {
            app.transit.apps.push(tr_::parse_mfdes_dump(*aid, lines));
            app.transit.pending = app.transit.pending.saturating_sub(1);
            if app.transit.pending == 0 {
                finish_desfire(app);
            }
        }
        TrJob::FelSystems => {
            let codes = tr_::parse_felica_systems(lines);
            if tr_::detect_felica(&codes).is_none() {
                return fail(app, "tr-err-not-jp");
            }
            queue(app, "hf felica scsvcode".into(), TrJob::FelServices);
            for b in 0..suica::HISTORY_BLOCKS {
                queue(
                    app,
                    tr_::felica_rdbl_cmd(suica::SERVICE_HISTORY, b),
                    TrJob::FelBlock {
                        service: suica::SERVICE_HISTORY,
                        block: b,
                    },
                );
            }
            for b in 0..suica::INOUT_BLOCKS {
                queue(
                    app,
                    tr_::felica_rdbl_cmd(suica::SERVICE_INOUT, b),
                    TrJob::FelBlock {
                        service: suica::SERVICE_INOUT,
                        block: b,
                    },
                );
            }
        }
        TrJob::FelServices => {
            app.transit.services = tr_::parse_felica_services(lines);
            felica_step(app);
        }
        TrJob::FelBlock { service, block } => {
            if let Some((_, Some(d))) = tr_::parse_felica_blocks(lines).into_iter().next() {
                let list = if *service == suica::SERVICE_HISTORY {
                    &mut app.transit.history
                } else {
                    &mut app.transit.inout
                };
                list.push((*block, d));
            }
            felica_step(app);
        }
        TrJob::Calypso => {
            app.transit.busy = false;
            let Some(path) = tr_::saved_path(lines, SAVED_JSON) else {
                return fail(app, "tr-err-calypso");
            };
            let text = std::fs::read_to_string(&path);
            // El volcado lleva datos personales: no se deja en disco sin que el usuario lo pida.
            let _ = std::fs::remove_file(&path);
            match text
                .map_err(|e| e.to_string())
                .and_then(|t| tr_::calypso::parse_dump(&t))
            {
                Ok(d) => app.transit.view = Some(tr_::calypso::decode(&d)),
                Err(e) => app.transit.error = Some(e),
            }
        }
    }
}

fn felica_step(app: &mut App) {
    let st = &mut app.transit;
    st.pending = st.pending.saturating_sub(1);
    if st.pending > 0 {
        return;
    }
    st.busy = false;
    st.history.sort_by_key(|x| x.0);
    st.inout.sort_by_key(|x| x.0);
    let h: Vec<[u8; 16]> = st.history.iter().map(|x| x.1).collect();
    let io: Vec<[u8; 16]> = st.inout.iter().map(|x| x.1).collect();
    if h.is_empty() {
        st.error = Some(tr!("tr-err-read"));
    } else {
        st.view = Some(suica::decode(&st.services, &h, &io));
    }
}

fn finish_desfire(app: &mut App) {
    let st = &mut app.transit;
    st.busy = false;
    let get = |aid: u32| st.apps.iter().find(|a| a.aid == aid && !a.failed);
    let view = match st.kind {
        Some(Kind::Clipper) => get(tr_::clipper::AID_CARD)
            .or(get(tr_::clipper::AID_MOBILE))
            .and_then(tr_::clipper::decode),
        Some(Kind::Orca) => {
            get(tr_::orca::AID).and_then(|a| tr_::orca::decode(a, get(tr_::orca::AID_SERIAL)))
        }
        Some(Kind::Opal) => get(tr_::opal::AID).and_then(tr_::opal::decode),
        Some(Kind::Myki) => get(tr_::myki::AID).and_then(tr_::myki::decode),
        Some(Kind::Hsl) | Some(Kind::Waltti) => {
            [tr_::hsl::AID_V2, tr_::hsl::AID_V1, tr_::hsl::AID_WALTTI]
                .into_iter()
                .find_map(|a| get(a).and_then(tr_::hsl::decode))
        }
        _ => None,
    };
    match view {
        Some(v) => st.view = Some(v),
        None => st.error = Some(tr!("tr-err-decode")),
    }
}

// ---------------------------------------------------------------------------
// Interfaz
// ---------------------------------------------------------------------------

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    ui.label(
        RichText::new(tr!("tr-title"))
            .size(20.0)
            .family(t.heading_family())
            .color(t.text),
    );
    ui.add_space(4.0);
    ui.label(RichText::new(format!("{}  {}", ic::LOCK_SIMPLE, tr!("tr-readonly"))).color(t.muted));
    ui.add_space(10.0);
    crate::ui::learn::intro(app, ui, "transit");
    let can = app.connected() && !app.busy();
    ui.horizontal(|ui| {
        let reads: [(&str, &str, TrJob); 3] = [
            (
                "tr-read-desfire",
                "hf mfdes getaids --no-auth",
                TrJob::DesAids,
            ),
            ("tr-read-felica", "hf felica rqsyscode", TrJob::FelSystems),
            (
                "tr-read-calypso",
                "hf calypso dump -f pm3-studio-calypso",
                TrJob::Calypso,
            ),
        ];
        for (i, (key, cmd, job)) in reads.into_iter().enumerate() {
            let avail = crate::commands::line_is_valid(&app.catalog, cmd);
            let label = tr!(key);
            let resp = if i == 0 {
                widgets::primary(ui, &t, &label, can && avail)
            } else {
                ui.add_enabled(
                    can && avail,
                    egui::Button::new(label).min_size(egui::vec2(0.0, 32.0)),
                )
            };
            let resp = if avail {
                resp.on_hover_text(cmd)
            } else {
                resp.on_disabled_hover_text(tr!("tr-not-in-build"))
            };
            if resp.clicked() {
                start(app, cmd, job);
            }
        }
    });
    ui.add_space(14.0);
    if app.transit.busy {
        widgets::spinner_label(ui, &t, &tr!("tr-reading"));
        return;
    }
    if let Some(e) = app.transit.error.clone() {
        ui.label(RichText::new(format!("{}  {e}", ic::WARNING_CIRCLE)).color(t.warning));
        if !app.transit.aids.is_empty() {
            ui.label(
                RichText::new(tr!(
                    "tr-aids-found",
                    list = app
                        .transit
                        .aids
                        .iter()
                        .map(|a| format!("{a:06X}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ))
                .monospace()
                .color(t.muted),
            );
        }
        return;
    }
    let Some(v) = app.transit.view.clone() else {
        ui.label(RichText::new(tr!("tr-empty")).color(t.muted));
        return;
    };
    card(app, ui, &t, &v);
}

fn card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, v: &TransitView) {
    // Cabecera: nombre y número a la izquierda, saldo a la derecha.
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&v.card_name)
                    .size(22.0)
                    .strong()
                    .color(t.text),
            );
            if let Some(s) = &v.serial {
                ui.label(RichText::new(s).monospace().size(14.0).color(t.muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.label(RichText::new(tr!("tr-balance")).small().color(t.muted));
                    let bal = v
                        .balance
                        .map(|b| v.money(b))
                        .unwrap_or_else(|| tr!("tr-balance-unreadable"));
                    let col = if v.balance.is_some_and(|b| b < 0) {
                        t.danger
                    } else {
                        t.text
                    };
                    ui.label(
                        RichText::new(bal)
                            .monospace()
                            .size(if v.balance.is_some() { 24.0 } else { 14.0 })
                            .color(col),
                    );
                });
            });
        });
    });
    ui.add_space(8.0);
    for n in &v.notes {
        ui.label(RichText::new(n).color(t.muted));
    }
    if v.approximate {
        ui.label(RichText::new(tr!("tr-approximate")).color(t.warning));
    }
    ui.add_space(10.0);
    if !v.info.is_empty() || !v.holder.is_empty() {
        egui::Grid::new("tr-info")
            .num_columns(2)
            .spacing([18.0, 5.0])
            .show(ui, |ui| {
                for (k, val) in &v.info {
                    widgets::kv(ui, t, k, val, val.chars().any(|c| c.is_ascii_digit()));
                }
                for (i, (k, val)) in v.holder.iter().enumerate() {
                    ui.label(RichText::new(k).color(t.muted));
                    ui.horizontal(|ui| {
                        let shown = if app.transit.show_holder {
                            val.clone()
                        } else {
                            tr_::mask(val)
                        };
                        ui.label(RichText::new(shown).color(t.text));
                        if i == 0 {
                            let b = if app.transit.show_holder {
                                tr!("ndef-hide")
                            } else {
                                tr!("ndef-show")
                            };
                            if ui.small_button(b).clicked() {
                                app.transit.show_holder = !app.transit.show_holder;
                            }
                        }
                    });
                    ui.end_row();
                }
            });
        ui.add_space(14.0);
    }
    if !v.passes.is_empty() {
        section_title(ui, t, &tr!("tr-passes"));
        for (i, p) in v.passes.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.name).strong().color(t.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(18.0);
                    if let Some(price) = p.price {
                        ui.label(RichText::new(v.money(price)).monospace().color(t.text));
                    }
                });
            });
            let range = match (p.from, p.to) {
                (Some(a), Some(b)) => format!("{} → {}", a.text(), b.text()),
                (Some(a), None) => tr!("tr-from-date", d = a.text()),
                (None, Some(b)) => tr!("tr-until-date", d = b.text()),
                (None, None) => String::new(),
            };
            let mut line = vec![range];
            if let Some(z) = &p.zones {
                line.push(z.clone());
            }
            ui.label(
                RichText::new(
                    line.into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("   "),
                )
                .monospace()
                .color(t.muted),
            );
            if !p.detail.is_empty() {
                egui::CollapsingHeader::new(
                    RichText::new(tr!("tr-details")).small().color(t.muted),
                )
                .id_salt(("tr-pass", i))
                .show(ui, |ui| {
                    egui::Grid::new(("tr-pass-g", i))
                        .num_columns(2)
                        .spacing([14.0, 3.0])
                        .show(ui, |ui| {
                            for (k, val) in &p.detail {
                                widgets::kv(ui, t, k, val, false);
                            }
                            widgets::kv(ui, t, &tr!("tr-raw"), &p.raw, true);
                        });
                });
            }
            ui.add_space(6.0);
        }
        ui.add_space(8.0);
    }
    if !v.trips.is_empty() {
        section_title(ui, t, &tr!("tr-trips-tz", tz = tr!(v.tz_key)));
        statement(ui, t, v);
        ui.add_space(12.0);
    }
    egui::CollapsingHeader::new(RichText::new(tr!("tr-raw-files")).color(t.muted))
        .id_salt("tr-raw")
        .show(ui, |ui| {
            let text = v
                .raw
                .iter()
                .map(|(k, h)| format!("{k:<12} {h}"))
                .collect::<Vec<_>>()
                .join("\n");
            widgets::mono_block(ui, t, &text);
        });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui
            .button(format!("{}  {}", ic::FLOPPY_DISK, tr!("tr-save-report")))
            .on_hover_text(tr!("tr-save-report-tip"))
            .clicked()
        {
            match save_report(v) {
                Ok(name) => {
                    app.toast(tr!("tr-saved", name = name), ToastKind::Ok);
                    app.dumps.refresh();
                }
                Err(e) => app.toast(e, ToastKind::Error),
            }
        }
        if let Some(p) = app.transit.proto
            && ui
                .button(format!("{}  {}", ic::WAVEFORM, tr!("tr-view-trace")))
                .on_hover_text(format!("trace list -t {p}"))
                .clicked()
        {
            app.trace.open(p);
        }
        ui.label(
            RichText::new(tr!("tr-source-line", src = v.source_credits.join(", ")))
                .small()
                .color(t.muted),
        );
    });
}

fn section_title(ui: &mut egui::Ui, t: &Tokens, s: &str) {
    ui.label(RichText::new(s).size(15.0).strong().color(t.text));
    ui.add_space(4.0);
}

/// Historial como un extracto: fecha una vez por día, importes alineados a la derecha.
fn statement(ui: &mut egui::Ui, t: &Tokens, v: &TransitView) {
    const W_DATE: f32 = 92.0;
    const W_TIME: f32 = 96.0;
    const W_WHAT: f32 = 210.0;
    const W_MONEY: f32 = 84.0;
    let mono = |s: String| RichText::new(s).monospace().size(13.0);
    let has_bal = v.trips.iter().any(|x| x.balance_after.is_some());
    let money_cols = if has_bal { 2.0 } else { 1.0 };
    let gap = 14.0;
    let w_place = (ui.available_width()
        - W_DATE
        - W_TIME
        - W_WHAT
        - W_MONEY * money_cols
        - gap * (3.0 + money_cols)
        - 18.0)
        .max(160.0);
    // Celda de ancho fijo; las de texto pueden partir línea, los importes van a la derecha.
    let cell = |ui: &mut egui::Ui, w: f32, right: bool, add: &mut dyn FnMut(&mut egui::Ui)| {
        let layout = if right {
            Layout::top_down(Align::Max)
        } else {
            Layout::top_down(Align::Min)
        };
        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), layout, |ui| {
            ui.set_width(w);
            add(ui);
        });
    };
    let head = |ui: &mut egui::Ui, k: &str| {
        ui.label(RichText::new(tr!(k)).small().color(t.muted));
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        cell(ui, W_DATE, false, &mut |ui| head(ui, "tr-col-date"));
        cell(ui, W_TIME, false, &mut |ui| head(ui, "tr-col-time"));
        cell(ui, W_WHAT, false, &mut |ui| head(ui, "tr-col-what"));
        cell(ui, w_place, false, &mut |ui| head(ui, "tr-col-where"));
        cell(ui, W_MONEY, true, &mut |ui| head(ui, "tr-col-amount"));
        if has_bal {
            cell(ui, W_MONEY, true, &mut |ui| head(ui, "tr-col-balance"));
        }
    });
    ui.add_space(2.0);
    let mut last_day: Option<(i32, u32, u32)> = None;
    for trip in &v.trips {
        let day = trip.when.map(|s| (s.y, s.mo, s.d));
        // La fecha solo aparece en el primer movimiento de cada día, como en un extracto.
        if day != last_day && last_day.is_some() {
            ui.add_space(4.0);
            ui.separator();
        }
        let date = match trip.when {
            Some(s) if day != last_day => Stamp { hm: None, ..s }.text(),
            Some(_) => String::new(),
            None => "-".into(),
        };
        last_day = day.or(last_day);
        let time = match (trip.when.and_then(|s| s.hm), trip.end.and_then(|s| s.hm)) {
            (Some((h, m)), Some((h2, m2))) => format!("{h:02}:{m:02}-{h2:02}:{m2:02}"),
            (Some((h, m)), None) => format!("{h:02}:{m:02}"),
            _ => String::new(),
        };
        let what = [
            Some(tr!(trip.mode.key())),
            trip.agency.clone(),
            trip.route.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ");
        let place = match (&trip.from, &trip.to) {
            (Some(a), Some(b)) => format!("{a} → {b}"),
            (Some(a), None) => a.clone(),
            (None, Some(b)) => format!("→ {b}"),
            _ => trip
                .vehicle
                .clone()
                .map(|x| tr!("tr-vehicle", n = x))
                .unwrap_or_default(),
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            cell(ui, W_DATE, false, &mut |ui| {
                ui.label(mono(date.clone()).color(t.text));
            });
            cell(ui, W_TIME, false, &mut |ui| {
                ui.label(mono(time.clone()).color(t.muted));
            });
            cell(ui, W_WHAT, false, &mut |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(&what).color(t.text));
                if let Some(w) = &trip.what {
                    ui.label(RichText::new(w).small().color(t.muted));
                }
            });
            cell(ui, w_place, false, &mut |ui| {
                ui.label(mono(place.clone()).color(t.muted));
            });
            cell(ui, W_MONEY, true, &mut |ui| {
                if let Some(f) = trip.fare {
                    // Cargo en positivo; las recargas (negativas) se muestran como abono.
                    let (s, c) = if f < 0 {
                        (format!("+{}", v.money(-f)), t.success)
                    } else {
                        (v.money(f), t.text)
                    };
                    ui.label(mono(s).color(c));
                }
            });
            if has_bal {
                cell(ui, W_MONEY, true, &mut |ui| {
                    if let Some(b) = trip.balance_after {
                        ui.label(mono(v.money(b)).color(t.muted));
                    }
                });
            }
        });
        ui.add_space(4.0);
    }
}

/// Guarda el informe enmascarado (JSON + HTML) en la carpeta de volcados. Solo a petición.
fn save_report(v: &TransitView) -> Result<String, String> {
    let dir = crate::platform::dumps_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let slug: String = v
        .card_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let base = format!("transit-{}-{}", slug.trim_matches('-'), secs);
    std::fs::write(dir.join(format!("{base}.json")), tr_::report_json(v))
        .map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{base}.html")), tr_::report_html(v))
        .map_err(|e| e.to_string())?;
    Ok(format!("{base}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_commands_are_in_the_catalog() {
        let cat = crate::commands::Catalog::bundled();
        for l in [
            "hf mfdes getaids --no-auth",
            "hf mfdes dump --aid F21190 --no-auth",
            "hf felica rqsyscode",
            "hf felica scsvcode",
            "hf calypso dump -f pm3-studio-calypso",
            &tr_::felica_rdbl_cmd(0x090F, 1),
        ] {
            assert!(crate::commands::line_is_valid(&cat, l), "{l}");
        }
    }

    #[test]
    fn demos_decode() {
        let mut st = TransitState::default();
        for d in [
            "clipper", "suica", "calypso", "hsl", "orca", "opal", "myki", "oyster",
        ] {
            st.load_demo(d);
            assert!(st.view.is_some(), "{d}");
        }
    }
}
