//! Marco de la ventana: barra de título propia, barra lateral, bordes de
//! redimensionado, banner de actualización, diálogos, avisos y modo e2e.

use super::{App, Section, ToastKind};
use crate::builds::UpdateState;
use crate::i18n::{Lang, LangPref};
use crate::icons as ic;
use crate::theme::{ThemeKind, ThemePref, blend};
use crate::tr;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, ResizeDirection, RichText, Sense, Stroke, Vec2, ViewportCommand};

const TITLE_H: f32 = 40.0;

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

pub fn title_bar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    egui::Panel::top("titlebar")
        .exact_size(TITLE_H)
        .resizable(false)
        .frame(egui::Frame::new().fill(t.titlebar))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            let ctx = ui.ctx().clone();
            // Zona de arrastre: toda la barra menos los botones.
            let drag = ui.interact(rect, egui::Id::unique("title-drag"), Sense::click_and_drag());
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized(&ctx)));
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            let p = ui.painter();
            // Marca: un pequeño rombo con el acento y el nombre.
            let c = Pos2::new(rect.left() + 22.0, rect.center().y);
            let d = 6.0;
            p.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x, c.y - d), Pos2::new(c.x + d, c.y), Pos2::new(c.x, c.y + d), Pos2::new(c.x - d, c.y)],
                t.accent,
                Stroke::NONE,
            ));
            let title = p.text(Pos2::new(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, "PM3 Studio", FontId::new(13.5, t.heading_family()), t.text);
            let status = if app.connected() {
                tr!("port-connected", port = app.port.clone().unwrap_or_default())
            } else if app.session.is_some() {
                tr!("status-connecting")
            } else {
                tr!("status-disconnected")
            };
            let x0 = title.right() + 14.0;
            let dot = Pos2::new(x0, rect.center().y);
            p.circle_filled(dot, 3.5, app.status_color());
            p.text(Pos2::new(x0 + 10.0, rect.center().y), Align2::LEFT_CENTER, status, FontId::new(12.5, egui::FontFamily::Proportional), t.muted);
            if t.is_cyber() {
                p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, t.accent));
                p.line_segment([rect.left_bottom() + Vec2::new(0.0, -1.0), Pos2::new(rect.left() + rect.width() * 0.3, rect.bottom() - 1.0)], Stroke::new(1.0, t.secondary.gamma_multiply(0.6)));
            } else {
                p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, t.border));
            }
            // Botones de ventana a la derecha.
            let bw = 46.0;
            let mut x = rect.right() - bw;
            for kind in [Caption::Close, Caption::Max, Caption::Min] {
                let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(bw, TITLE_H));
                caption_button(ui, &app.t, r, kind);
                x -= bw;
            }
            // Conmutador de tema rápido.
            let r = Rect::from_min_size(Pos2::new(x - 4.0, rect.top() + 6.0), Vec2::new(32.0, 28.0));
            let icon = match t.kind {
                ThemeKind::Light => ic::MOON,
                ThemeKind::Dark => ic::SUN,
                ThemeKind::Cyber => ic::SPARKLE,
            };
            let resp = ui.interact(r, egui::Id::unique("theme-toggle"), Sense::click()).on_hover_text(tr!("theme-toggle"));
            if resp.hovered() {
                ui.painter().rect_filled(r, t.small_radius(), blend(t.titlebar, t.text, 0.08));
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::new(16.0, egui::FontFamily::Proportional), t.muted);
            if resp.clicked() {
                app.settings.theme = match t.kind {
                    ThemeKind::Light => ThemePref::Dark,
                    ThemeKind::Dark => ThemePref::Cyber,
                    ThemeKind::Cyber => ThemePref::Light,
                };
                app.settings.save();
                app.apply_theme(&ctx);
            }
            // Atajo a la paleta de órdenes.
            let r2 = Rect::from_min_size(Pos2::new(r.left() - 208.0, rect.top() + 7.0), Vec2::new(200.0, 26.0));
            let resp = ui.interact(r2, egui::Id::unique("palette-btn"), Sense::click());
            let fill = if resp.hovered() { blend(t.titlebar, t.text, 0.10) } else { blend(t.titlebar, t.text, 0.05) };
            ui.painter().rect(r2, t.small_radius(), fill, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            ui.painter().text(r2.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("palette-hint")), FontId::new(12.5, egui::FontFamily::Proportional), t.muted);
            ui.painter().text(r2.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, "Ctrl K", FontId::new(11.0, egui::FontFamily::Monospace), t.muted);
            app.tut_mark(crate::tutorial::Target::Palette, r2);
            if resp.clicked() {
                app.palette.open = true;
            }
        });
}

#[derive(Clone, Copy, PartialEq)]
enum Caption {
    Min,
    Max,
    Close,
}

fn caption_button(ui: &mut egui::Ui, t: &crate::theme::Tokens, r: Rect, kind: Caption) {
    let ctx = ui.ctx().clone();
    let resp = ui.interact(r, egui::Id::unique(("caption", kind as u8)), Sense::click());
    let windows = cfg!(windows);
    let (bg, fg) = if resp.hovered() {
        if kind == Caption::Close {
            (Color32::from_rgb(0xC4, 0x2B, 0x1C), Color32::WHITE)
        } else {
            (blend(t.titlebar, t.text, 0.10), t.text)
        }
    } else {
        (Color32::TRANSPARENT, t.muted)
    };
    let p = ui.painter();
    if windows {
        p.rect_filled(r, 0.0, bg);
    } else {
        // Linux: botones redondos, más acordes con GNOME/KDE.
        p.circle_filled(r.center(), 12.0, if resp.hovered() { bg } else { blend(t.titlebar, t.text, 0.06) });
    }
    let c = r.center();
    let s = Stroke::new(1.0, fg);
    let h = 5.0;
    match kind {
        Caption::Min => {
            p.line_segment([Pos2::new(c.x - h, c.y), Pos2::new(c.x + h, c.y)], s);
        }
        Caption::Max => {
            if maximized(&ctx) {
                p.rect_stroke(Rect::from_center_size(c + Vec2::new(-1.0, 1.0), Vec2::splat(8.0)), 1.0, s, egui::StrokeKind::Middle);
                p.line_segment([Pos2::new(c.x - 2.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y - 5.0)], s);
                p.line_segment([Pos2::new(c.x + 5.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y + 2.0)], s);
            } else {
                p.rect_stroke(Rect::from_center_size(c, Vec2::splat(10.0)), 1.0, s, egui::StrokeKind::Middle);
            }
        }
        Caption::Close => {
            p.line_segment([Pos2::new(c.x - h, c.y - h), Pos2::new(c.x + h, c.y + h)], s);
            p.line_segment([Pos2::new(c.x + h, c.y - h), Pos2::new(c.x - h, c.y + h)], s);
        }
    }
    if resp.clicked() {
        match kind {
            Caption::Min => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Caption::Max => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized(&ctx))),
            Caption::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }
    let tip = match kind {
        Caption::Min => tr!("win-min"),
        Caption::Max => tr!("win-max"),
        Caption::Close => tr!("win-close"),
    };
    resp.on_hover_text(tip);
}

/// Bordes de redimensionado (la ventana no tiene marco nativo).
pub fn handle_resize(ctx: &egui::Context) {
    if maximized(ctx) {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let r = ctx.content_rect();
    let m = 5.0;
    let (l, rr, t, b) = (pos.x - r.left() < m, r.right() - pos.x < m, pos.y - r.top() < m, r.bottom() - pos.y < m);
    let dir = match (l, rr, t, b) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast)),
        (true, ..) => Some((ResizeDirection::West, CursorIcon::ResizeWest)),
        (_, true, ..) => Some((ResizeDirection::East, CursorIcon::ResizeEast)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeNorth)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeSouth)),
        _ => None,
    };
    if let Some((d, cur)) = dir {
        ctx.set_cursor_icon(cur);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

pub fn sidebar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let update_badge = matches!(app.update_state(), UpdateState::Available { .. } | UpdateState::Mismatch(_) | UpdateState::Unknown);
    egui::Panel::left("sidebar")
        .exact_size(220.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(t.surface).inner_margin(egui::Margin { left: 12, right: 12, top: 18, bottom: 12 }))
        .show(ui, |ui| {
            let mut sections: Vec<Section> = Section::MAIN.to_vec();
            if cfg!(not(windows)) {
                sections.insert(9, Section::Setup);
            }
            for s in sections {
                if s == Section::Firmware || s == Section::Dumps || s == Section::Device {
                    ui.add_space(10.0);
                }
                let dot = if s == Section::Firmware && update_badge {
                    Some(t.accent)
                } else if s == Section::Simulate && app.sim.active.is_some() {
                    Some(t.secondary)
                } else {
                    None
                };
                nav_item(app, ui, s, dot);
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let mode = if app.settings.backend == crate::session::Backend::Mock {
                    Some(tr!("mode-mock"))
                } else if app.settings.dry_run {
                    Some(tr!("mode-dry"))
                } else {
                    None
                };
                if let Some(m) = mode {
                    ui.label(RichText::new(m).small().color(t.warning));
                }
                // Aprender: siempre a mano, abajo del todo.
                ui.add_space(6.0);
                nav_item(app, ui, Section::Learn, None);
            });
        });
}

/// Entrada de la barra lateral (icono, nombre y un punto opcional de estado).
fn nav_item(app: &mut App, ui: &mut egui::Ui, s: Section, dot: Option<egui::Color32>) {
    let t = app.t.clone();
    let selected = app.section == s;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    let p = ui.painter();
    if selected {
        let fill = t.accent_soft;
        if t.is_cyber() {
            p.add(crate::theme::panel_shape(&t, rect, fill, t.accent, app.settings.cyber_glow));
        } else {
            p.rect_filled(rect, t.small_radius(), fill);
        }
    } else if resp.hovered() {
        p.rect_filled(rect, t.small_radius(), blend(t.surface, t.text, 0.05));
    }
    let col = if selected { t.accent } else { t.muted };
    p.text(rect.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, s.icon(), FontId::new(17.0, egui::FontFamily::Proportional), col);
    p.text(
        rect.left_center() + Vec2::new(40.0, 0.0),
        Align2::LEFT_CENTER,
        tr!(s.key()),
        FontId::new(14.0, egui::FontFamily::Proportional),
        if selected { t.text } else { blend(t.muted, t.text, 0.45) },
    );
    if let Some(c) = dot {
        p.circle_filled(Pos2::new(rect.right() - 14.0, rect.center().y), 4.0, c);
    }
    app.tut_mark(crate::tutorial::Target::Nav(s), rect);
    if resp.clicked() {
        app.set_section(s);
    }
}

pub fn update_banner(app: &mut App, ui: &mut egui::Ui) {
    if app.section == Section::Setup || app.section == Section::Firmware {
        return;
    }
    let st = app.update_state();
    let t = app.t.clone();
    let (color, title, body) = match &st {
        UpdateState::Available { latest, days_newer, .. } => {
            if app.settings.skipped_build.as_deref() == Some(latest.name.as_str()) || crate::builds::now_secs() < app.settings.remind_after {
                return;
            }
            let body = match days_newer {
                Some(d) => tr!("upd-available-body", date = latest.date_str(), sha = latest.short_sha(), days = *d),
                None => tr!("upd-available-body-nodays", date = latest.date_str(), sha = latest.short_sha()),
            };
            (t.accent, tr!("upd-available"), body)
        }
        UpdateState::Mismatch(_) => (t.warning, tr!("upd-mismatch"), tr!("upd-mismatch-body")),
        UpdateState::Unknown if app.port.is_some() => (t.warning, tr!("upd-unknown"), tr!("upd-unknown-body")),
        _ => return,
    };
    super::widgets::banner(ui, &t, color, ic::LIGHTNING, &title, &body, |ui| {
        if ui.button(tr!("upd-view")).clicked() {
            app.set_section(Section::Firmware);
        }
        if let UpdateState::Available { latest, .. } = &st {
            if ui.button(tr!("upd-later")).clicked() {
                app.settings.remind_after = crate::builds::now_secs() + 24 * 3600;
                app.settings.save();
            }
            if ui.button(tr!("upd-skip")).clicked() {
                app.settings.skipped_build = Some(latest.name.clone());
                app.settings.save();
            }
        }
    });
    ui.add_space(12.0);
}

pub fn confirm_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.confirm.as_mut() else { return };
    let t = app.t.clone();
    let mut decision: Option<bool> = None;
    egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::WARNING).size(22.0).color(t.danger));
            ui.label(RichText::new(&c.title).heading().color(t.text));
        });
        ui.add_space(6.0);
        ui.label(&c.body);
        ui.add_space(8.0);
        egui::Frame::new().fill(t.bg).corner_radius(t.small_radius()).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (cmd, _) in &c.commands {
                // Rutas largas acortadas al nombre del fichero; la orden completa al pasar el ratón.
                let r = ui.add(egui::Label::new(RichText::new(format!("pm3 --> {}", short_cmd(cmd))).monospace().color(t.secondary)).sense(Sense::click()));
                if r.on_hover_text(format!("{}\n\n{}", crate::platform::shown(cmd), tr!("confirm-cmd-tip"))).clicked() {
                    ui.ctx().copy_text(cmd.clone());
                }
            }
        });
        if let Some(word) = &c.typed {
            ui.add_space(8.0);
            ui.label(RichText::new(tr!("confirm-type", word = word.as_str())).color(t.danger).strong());
            ui.add(egui::TextEdit::singleline(&mut c.input).desired_width(200.0));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let ok_enabled = c.typed.as_ref().is_none_or(|w| c.input.trim() == w);
            let ok = egui::Button::new(RichText::new(tr!("confirm-run")).color(Color32::WHITE)).fill(t.danger);
            if ui.add_enabled(ok_enabled, ok).clicked() {
                decision = Some(true);
            }
            if ui.button(tr!("cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                decision = Some(false);
            }
        });
    });
    match decision {
        Some(true) => {
            let c = app.confirm.take().expect("confirm");
            for (cmd, job) in c.commands {
                app.run(&cmd, job);
            }
        }
        Some(false) => app.confirm = None,
        None => {}
    }
}

/// La orden con cada ruta entre comillas reducida a su nombre de fichero.
pub fn short_cmd(cmd: &str) -> String {
    let mut out = String::new();
    let mut rest = cmd;
    while let Some(a) = rest.find('"') {
        let Some(b) = rest[a + 1..].find('"') else { break };
        let inner = &rest[a + 1..a + 1 + b];
        out.push_str(&rest[..a]);
        let name = inner.rsplit(['\\', '/']).next().unwrap_or(inner);
        out.push('"');
        out.push_str(name);
        out.push('"');
        rest = &rest[a + b + 2..];
    }
    out.push_str(rest);
    out
}

pub fn toasts(app: &mut App, ctx: &egui::Context) {
    let t = app.t.clone();
    let mut y = ctx.content_rect().bottom() - 20.0;
    for (i, toast) in app.toasts.iter().enumerate().rev() {
        let col = match toast.kind {
            ToastKind::Info => t.secondary,
            ToastKind::Ok => t.success,
            ToastKind::Error => t.danger,
        };
        let icon = match toast.kind {
            ToastKind::Info => ic::INFO,
            ToastKind::Ok => ic::CHECK_CIRCLE,
            ToastKind::Error => ic::X_CIRCLE,
        };
        let r = egui::Area::new(egui::Id::unique(("toast", i)))
            .order(egui::Order::Tooltip)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(Pos2::new(ctx.content_rect().right() - 20.0, y))
            .show(ctx, |ui| {
                egui::Frame::new().fill(t.raised).stroke(Stroke::new(1.0, col)).corner_radius(t.small_radius()).inner_margin(12).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).color(col).size(16.0));
                        ui.label(&toast.text);
                    });
                });
            });
        y -= r.response.rect.height() + 8.0;
    }
}

// ---------------------------------------------------------------------------
// Modo e2e: capturas de la propia ventana (nunca de la pantalla)
// ---------------------------------------------------------------------------

pub struct E2e {
    dir: std::path::PathBuf,
    steps: Vec<(Section, ThemePref, LangPref, &'static str)>,
    idx: usize,
    frames: u32,
    pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    prepared: bool,
}

impl E2e {
    pub fn from_env() -> Option<E2e> {
        if !crate::platform::env_flag("E2E") {
            return None;
        }
        let dir = crate::platform::env_var("E2E_DIR").map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("pm3-studio-e2e"));
        let _ = std::fs::create_dir_all(&dir);
        let only: Option<String> = crate::platform::env_var("E2E_ONLY");
        let mut steps = Vec::new();
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for s in Section::MAIN.iter().chain([Section::Setup].iter()) {
                steps.push((*s, theme, LangPref::Es, ""));
            }
        }
        for s in Section::MAIN {
            steps.push((s, ThemePref::Dark, LangPref::En, ""));
        }
        // Estados con datos: HF con volcado cargado, LF con resultado, confirmación.
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            steps.push((Section::Hf, theme, LangPref::Es, "hf-dump"));
            steps.push((Section::Lf, theme, LangPref::Es, "lf-search"));
        }
        steps.push((Section::Hf, ThemePref::Dark, LangPref::En, "hf-dump"));
        // estados del área HF
        for st in ["hf-actions", "hf-editor", "hf-clone", "hf-cload", "hf-mfu", "hf-mfdes", "hf-thinfilm"] {
            for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
                steps.push((Section::Hf, theme, LangPref::Es, st));
            }
            steps.push((Section::Hf, ThemePref::Dark, LangPref::En, st));
        }
        // Regresión v1: Identificar → MIFARE Classic → "Recuperar claves y
        // volcar" → "Abrir volcado" → Cancelar; la app debe seguir pintando.
        for st in ["hf-mfc-autopwn", "hf-mfc-open-cancel", "hf-mfc-after-cancel"] {
            steps.push((Section::Hf, ThemePref::Dark, LangPref::Es, st));
        }
        steps.push((Section::Lf, ThemePref::Dark, LangPref::Es, "confirm"));
        steps.push((Section::Firmware, ThemePref::Dark, LangPref::Es, "flash"));
        steps.push((Section::Simulate, ThemePref::Cyber, LangPref::Es, "sim"));
        steps.push((Section::Commands, ThemePref::Dark, LangPref::Es, "palette"));
        // Paneles LF, en los tres temas y en inglés.
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for st in ["lfb-hid-read", "lfb-hid-clone", "lfb-fdxb", "lfb-em-all", "lfb-ctx", "lfb-t55-blocks", "lfb-t55-config", "lfb-hitag", "lfb-zx", "lfb-flipper"] {
                steps.push((Section::Lf, theme, LangPref::Es, st));
            }
            steps.push((Section::Simulate, theme, LangPref::Es, ""));
        }
        for st in ["lfb-hid-clone", "lfb-t55-config", "lfb-flipper"] {
            steps.push((Section::Lf, ThemePref::Dark, LangPref::En, st));
        }
        // Traza, transporte y NDEF con datos sintéticos, en los tres temas y los dos idiomas.
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for lang in [LangPref::Es, LangPref::En] {
                for st in ["trace-demo", "tr-clipper", "tr-calypso", "tr-suica", "ndef-demo"] {
                    steps.push((if st == "trace-demo" { Section::Trace } else { Section::Hf }, theme, lang, st));
                }
            }
        }
        for st in ["tr-hsl", "tr-orca", "tr-opal", "tr-myki", "tr-oyster"] {
            steps.push((Section::Hf, ThemePref::Dark, LangPref::Es, st));
        }
        steps.push((Section::Commands, ThemePref::Dark, LangPref::Es, "ovr-cmd"));
        steps.push((Section::Commands, ThemePref::Light, LangPref::En, "ovr-cmd"));
        steps.push((Section::Commands, ThemePref::Cyber, LangPref::Es, "ovr-script"));
        steps.push((Section::Commands, ThemePref::Dark, LangPref::En, "ovr-cmdscript"));
        // Tutorial: oferta inicial, un paso con su objetivo resaltado, lección
        // terminada, la página Aprender y una explicación "¿Qué es esto?".
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for lang in [LangPref::Es, LangPref::En] {
                steps.push((Section::Device, theme, lang, "tut-offer"));
                steps.push((Section::Hf, theme, lang, "tut-step"));
                steps.push((Section::Lf, theme, lang, "tut-done"));
                steps.push((Section::Learn, theme, lang, "learn"));
                steps.push((Section::Learn, theme, lang, "learn-gl"));
            }
        }
        // Inicio: identificación terminada con una tarjeta LF y otra HF.
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for lang in [LangPref::Es, LangPref::En] {
                steps.push((Section::Home, theme, lang, "home-done"));
            }
        }
        // Biblioteca de volcados: vistas, búsqueda, selección y borrado.
        for theme in [ThemePref::Dark, ThemePref::Light, ThemePref::Cyber] {
            for lang in [LangPref::Es, LangPref::En] {
                for st in ["lib-list", "lib-compact", "lib-table", "lib-grid", "lib-kanban", "lib-kanban-tag", "lib-tree", "lib-map", "lib-map-off", "lib-search", "lib-folder", "lib-bulk", "lib-export", "lib-delete", "lib-ql", "lib-flipper", "lib-compare", "lib-stats", "lib-activity", "bk-create", "bk-restore", "bk-auto", "sy-settings", "sy-webdav", "sy-preview", "sh-share", "sh-import"] {
                    steps.push((Section::Dumps, theme, lang, st));
                }
            }
        }
        if let Some(o) = only {
            steps.retain(|s| format!("{:?}", s.0).to_lowercase().contains(&o) || s.3.contains(&o));
        }
        Some(E2e { dir, steps, idx: 0, frames: 0, pending: Default::default(), prepared: false })
    }

    pub fn step(&mut self, app: &mut App, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        ctx.request_repaint();
        if self.pending.load(Ordering::SeqCst) {
            return;
        }
        if !self.prepared {
            // Espera a que la sesión simulada responda a `hw version`.
            if app.device.version.is_none() && self.frames < 400 {
                self.frames += 1;
                return;
            }
            if app.device.tune.is_none() && !app.device.tune_busy {
                app.device.tune_busy = true;
                app.run("hw tune", super::Job::HwTune);
            }
            if app.device.tune.is_none() && self.frames < 4000 {
                self.frames += 1;
                return;
            }
            self.prepared = true;
            self.frames = 0;
        }
        let Some(&(section, theme, lang, state)) = self.steps.get(self.idx) else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        if self.frames == 0 {
            app.settings.theme = theme;
            app.settings.lang = lang;
            crate::i18n::set_lang(if lang == LangPref::En { Lang::En } else { Lang::Es });
            app.apply_theme(ctx);
            // Capturas sin fundidos a medias (diálogos y paneles a opacidad final).
            ctx.all_styles_mut(|s| s.animation_time = 0.0);
            app.set_section(section);
            app.palette.open = false;
            app.confirm = None;
            app.fw.wizard = None;
            app.hf.mfc.e2e_editor = false;
            app.tut.close();
            app.learn.offer_hidden = true;
            app.learn.query.clear();
            match state {
                "hf-dump" => app.hf.load_demo(),
                s if super::hf::e2e_prepare(app, s) => {}
                "lf-search" => app.lf.load_demo(),
                s if s.starts_with("lfb-") => {
                    super::lf::e2e_state(app, s);
                }
                "flash" => super::firmware::demo_wizard(app),
                "sim" => super::simulate::demo(app),
                "trace-demo" => app.trace.load_demo(),
                "ovr-script" => {
                    let mut s = crate::ui::commands::parse_lua_header("hf_mf_demo", E2E_LUA);
                    s.destructive = true;
                    app.cmds.script = Some(s);
                    app.cmds.form = None;
                }
                "ovr-cmdscript" => {
                    let mut s = crate::ui::commands::parse_lua_header("demo_clone", "");
                    s.kind = crate::ui::commands::ScriptKind::Cmd;
                    s.desc = E2E_CMD.to_string();
                    s.destructive = true;
                    app.cmds.script = Some(s);
                }
                "ovr-cmd" => {
                    app.card.uid = Some("04A1B29F".into());
                    app.card.proto = Some("mf".into());
                    let cat = app.catalog.clone();
                    app.cmds.select("hf mf ndefread", &cat);
                }
                "ndef-demo" => {
                    app.hf.family = Some("ndef".into());
                    app.ndefw.load_demo();
                }
                s if s.starts_with("tr-") => {
                    app.hf.family = Some("transit".into());
                    app.transit.load_demo(&s[3..]);
                }
                "tut-offer" => {
                    app.settings.learn.offered = false;
                    app.learn.offer_hidden = false;
                }
                "tut-step" => {
                    app.hf.load_demo();
                    app.hf.family = Some("hf mf".into());
                    app.tut.start(crate::tutorial::LessonId::Mifare);
                    app.tut.step = 1;
                }
                "tut-done" => app.tut.finished = Some(crate::tutorial::LessonId::Identify),
                "learn-gl" => {
                    app.learn.query = "clave".into();
                    app.learn.scroll_glossary = true;
                }
                "learn" => {
                    app.settings.learn.done = vec![crate::tutorial::LessonId::Intro, crate::tutorial::LessonId::Identify];
                    app.tut.start(crate::tutorial::LessonId::Mifare);
                    app.tut.minimized = true;
                    app.learn.query = "clon".into();
                }
                s if s.starts_with("lib-") => super::dumps::e2e_state(app, s),
                s if s.starts_with("sy-") => {
                    super::dumps::e2e_state(app, "lib-list");
                    super::sync::e2e_state(app, s);
                }
                s if s.starts_with("sh-") => {
                    super::dumps::e2e_state(app, "lib-list");
                    super::share::e2e_state(app, s);
                }
                s if s.starts_with("bk-") => {
                    super::dumps::e2e_state(app, "lib-list");
                    super::backup::e2e_state(app, s);
                }
                "home-done" => {
                    app.lf.load_demo();
                    let (out, _) = crate::mock::respond("hf search");
                    let lines = crate::ansi::to_plain_lines(&out);
                    app.hf.on_done(&super::Job::HfSearch, &lines);
                    app.home.stage = super::home::Stage::Done;
                }
                "palette" => {
                    app.palette.open = true;
                    app.palette.query = "mf auto".into();
                }
                _ => {}
            }
            if state == "confirm" {
                let (title, body, cmds) = super::lf::demo_confirm_parts();
                app.ask_confirm(title, body, cmds, None);
            }
        }
        self.frames += 1;
        if self.frames < 12 {
            return;
        }
        let name = format!(
            "{:02}-{:?}-{:?}-{:?}{}{}.png",
            self.idx,
            section,
            theme,
            lang,
            if state.is_empty() { "" } else { "-" },
            state
        )
        .to_lowercase();
        let path = self.dir.join(name);
        let pending = self.pending.clone();
        pending.store(true, Ordering::SeqCst);
        ctx.request_screenshot(move |img| {
            let _ = save_png(&path, &img);
            pending.store(false, Ordering::SeqCst);
        });
        self.idx += 1;
        self.frames = 0;
    }
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = img.resolution();
    let mut buf = Vec::with_capacity(w * h * 4);
    for p in img.pixels() {
        buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
    }
    image::save_buffer(path, &buf, w as u32, h as u32, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
}

// Cabecera Lua y .cmd sintéticos para las capturas e2e de los formularios de scripts.
const E2E_LUA: &str = "local author = 'PM3 Studio'\nlocal desc = [[\nFormats a MIFARE Classic tag with new keys (demo header).\n]]\nlocal arguments = [[\n    -h             this help\n    -k <key>       current six byte key (12 hexsymbols)\n    -n <key>       new key (12 hexsymbols)\n    -s <sector>    first sector in decimal\n    -f <file>      key file\n    -x             execute\n]]\n"; // i18n-ok: cabecera Lua de ejemplo
const E2E_CMD: &str = "rem demo: clone and read back\nlf t55xx wipe\nlf em 410x clone --id 0102030405\nlf em 410x reader\nlf search"; // i18n-ok: script .cmd de ejemplo

#[cfg(test)]
mod tests {
    #[test]
    fn short_paths_in_confirm() {
        assert_eq!(super::short_cmd("hf mf cload --1k -f \"C:\\Users\\x\\dumps\\a b.bin\""), "hf mf cload --1k -f \"a b.bin\"");
        assert_eq!(super::short_cmd("hf mf restore -f \"/home/u/d.bin\" -k \"/home/u/d-key.bin\" --force"), "hf mf restore -f \"d.bin\" -k \"d-key.bin\" --force");
        assert_eq!(super::short_cmd("hw version"), "hw version");
    }
}
