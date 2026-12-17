//! Tokens de diseño por tema (Claro, Oscuro, Cyberpunk), fuentes y utilidades de dibujo.

use crate::ansi::Tone;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Pos2, Rect, Shape, Stroke, TextStyle, Vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
    Cyber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Light,
    Dark,
    Cyber,
}

impl ThemePref {
    pub fn resolve(self, os_dark: Option<bool>) -> ThemeKind {
        match self {
            ThemePref::Light => ThemeKind::Light,
            ThemePref::Dark => ThemeKind::Dark,
            ThemePref::Cyber => ThemeKind::Cyber,
            ThemePref::System => {
                if os_dark.unwrap_or(true) {
                    ThemeKind::Dark
                } else {
                    ThemeKind::Light
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tokens {
    pub kind: ThemeKind,
    pub bg: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    /// Texto sobre el color de acento.
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub secondary: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    // Editor hex
    pub hex_uid: Color32,
    pub hex_trailer: Color32,
    pub hex_key_a: Color32,
    pub hex_key_b: Color32,
    pub hex_access: Color32,
    pub hex_modified: Color32,
    pub hex_unknown: Color32,
    pub titlebar: Color32,
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Tokens {
    pub fn for_kind(k: ThemeKind) -> Tokens {
        match k {
            // Oscuro: grafito frío con acento naranja señal.
            ThemeKind::Dark => Tokens {
                kind: k,
                bg: c(0x111317),
                surface: c(0x171A1F),
                raised: c(0x1F232A),
                border: c(0x2B3039),
                text: c(0xE7E9EC),
                muted: c(0x99A2AE),
                accent: c(0xF0884A),
                on_accent: c(0x1B0F06),
                accent_soft: Color32::from_rgba_unmultiplied(0xF0, 0x88, 0x4A, 34),
                secondary: c(0x6FB7D9),
                success: c(0x4CC48C),
                warning: c(0xE6C24F),
                danger: c(0xF0675F),
                hex_uid: c(0x6FB7D9),
                hex_trailer: Color32::from_rgba_unmultiplied(0xF0, 0x88, 0x4A, 26),
                hex_key_a: c(0xF0A06E),
                hex_key_b: c(0xC9A2F0),
                hex_access: c(0xE6C24F),
                hex_modified: c(0x4CC48C),
                hex_unknown: c(0x5B636E),
                titlebar: c(0x0D0F12),
            },
            // Claro: papel frío, mismo tono de acento oscurecido para AA.
            ThemeKind::Light => Tokens {
                kind: k,
                bg: c(0xECEEF1),
                surface: c(0xF7F8FA),
                raised: c(0xFDFDFE),
                border: c(0xD3D8DF),
                text: c(0x1B1F25),
                muted: c(0x56606C),
                accent: c(0xB9501A),
                on_accent: c(0xFFF8F3),
                accent_soft: Color32::from_rgba_unmultiplied(0xB9, 0x50, 0x1A, 28),
                secondary: c(0x1F6E93),
                success: c(0x1B7A4E),
                warning: c(0x8A6500),
                danger: c(0xB8352E),
                hex_uid: c(0x1F6E93),
                hex_trailer: Color32::from_rgba_unmultiplied(0xB9, 0x50, 0x1A, 22),
                hex_key_a: c(0xA2461A),
                hex_key_b: c(0x6B3FA0),
                hex_access: c(0x7A5A00),
                hex_modified: c(0x1B7A4E),
                hex_unknown: c(0x8E96A0),
                titlebar: c(0xE2E5E9),
            },
            // Cyberpunk: negro azulado, magenta + cian neón para acentos.
            ThemeKind::Cyber => Tokens {
                kind: k,
                bg: c(0x0A0914),
                surface: c(0x110F1F),
                raised: c(0x18152C),
                border: c(0x2E2852),
                text: c(0xE6E3F7),
                muted: c(0xA19CC9),
                accent: c(0xFF2E97),
                on_accent: c(0x14020B),
                accent_soft: Color32::from_rgba_unmultiplied(0xFF, 0x2E, 0x97, 30),
                secondary: c(0x22E4F0),
                success: c(0x3CF2A0),
                warning: c(0xE8F23A),
                danger: c(0xFF5468),
                hex_uid: c(0x22E4F0),
                hex_trailer: Color32::from_rgba_unmultiplied(0xFF, 0x2E, 0x97, 24),
                hex_key_a: c(0xFF6BB5),
                hex_key_b: c(0xB48CFF),
                hex_access: c(0xE8F23A),
                hex_modified: c(0x3CF2A0),
                hex_unknown: c(0x4D4770),
                titlebar: c(0x07060F),
            },
        }
    }

    /// Fondo de elementos seleccionados (pestañas, listas, texto).
    pub fn selection_fill(&self) -> Color32 {
        blend(self.raised, self.accent, if self.kind == ThemeKind::Light { 0.16 } else { 0.20 })
    }

    pub fn is_cyber(&self) -> bool {
        self.kind == ThemeKind::Cyber
    }

    /// Colores ANSI del cliente adaptados al tema.
    pub fn tone(&self, t: Tone) -> Color32 {
        match t {
            Tone::Normal | Tone::White => self.text,
            Tone::Dim => self.muted,
            Tone::Red => self.danger,
            Tone::Green => self.success,
            Tone::Yellow => self.warning,
            Tone::Blue => self.secondary,
            Tone::Magenta => self.hex_key_b,
            Tone::Cyan => self.secondary,
        }
    }

    pub fn radius(&self) -> CornerRadius {
        if self.is_cyber() { CornerRadius::ZERO } else { CornerRadius::same(8) }
    }

    pub fn small_radius(&self) -> CornerRadius {
        if self.is_cyber() { CornerRadius::ZERO } else { CornerRadius::same(6) }
    }

    pub fn heading_family(&self) -> FontFamily {
        FontFamily::Name(if self.is_cyber() { "heading_cyber".into() } else { "heading".into() })
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let t = self.clone();
        let dark = t.kind != ThemeKind::Light;
        ctx.all_styles_mut(|style| {
            let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            v.panel_fill = t.bg;
            v.window_fill = t.raised;
            v.extreme_bg_color = if dark { t.bg } else { t.raised };
            v.faint_bg_color = t.surface;
            v.window_stroke = Stroke::new(1.0, t.border);
            v.window_corner_radius = t.radius();
            v.menu_corner_radius = t.radius();
            v.hyperlink_color = t.secondary;
            // Selección: tinte discreto y texto legible; el acento puro queda para la acción principal.
            v.selection.bg_fill = t.selection_fill();
            v.selection.stroke = Stroke::new(1.0, t.text);
            v.override_text_color = Some(t.text);
            v.warn_fg_color = t.warning;
            v.error_fg_color = t.danger;
            v.text_cursor.stroke = Stroke::new(2.0, t.accent);
            let r = t.small_radius();
            let w = &mut v.widgets;
            w.noninteractive.bg_fill = t.surface;
            w.noninteractive.weak_bg_fill = t.surface;
            w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
            w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
            w.noninteractive.corner_radius = r;
            w.inactive.bg_fill = t.raised;
            w.inactive.weak_bg_fill = t.raised;
            w.inactive.bg_stroke = Stroke::new(1.0, t.border);
            w.inactive.fg_stroke = Stroke::new(1.0, t.text);
            w.inactive.corner_radius = r;
            w.hovered.bg_fill = t.raised;
            w.hovered.weak_bg_fill = blend(t.raised, t.accent, 0.10);
            w.hovered.bg_stroke = Stroke::new(1.0, blend(t.border, t.accent, 0.5));
            w.hovered.fg_stroke = Stroke::new(1.0, t.text);
            w.hovered.corner_radius = r;
            w.active.bg_fill = blend(t.raised, t.accent, 0.18);
            w.active.weak_bg_fill = blend(t.raised, t.accent, 0.18);
            w.active.bg_stroke = Stroke::new(1.0, t.accent);
            w.active.fg_stroke = Stroke::new(1.0, t.text);
            w.active.corner_radius = r;
            w.open = w.active;
            style.visuals = v;
            style.spacing.item_spacing = Vec2::new(8.0, 6.0);
            style.spacing.button_padding = Vec2::new(12.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.window_margin = Margin::same(16);
            style.spacing.menu_margin = Margin::same(8);
            style.spacing.scroll.bar_width = 8.0;
            style.text_styles = [
                (TextStyle::Heading, FontId::new(24.0, t.heading_family())),
                (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
                (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
            ]
            .into();
        });
    }
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Relación de contraste WCAG entre dos colores.
#[cfg(test)]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn lum(c: Color32) -> f32 {
        let ch = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

// ---------------------------------------------------------------------------
// Fuentes
// ---------------------------------------------------------------------------

pub(crate) const JB_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
const JB_BOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf");
const PHOSPHOR: &[u8] = include_bytes!("../assets/fonts/Phosphor.ttf");
const PHOSPHOR_FILL: &[u8] = include_bytes!("../assets/fonts/Phosphor-Fill.ttf");

fn first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, bytes: Vec<u8>| {
        f.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
    };
    add("jb", JB_REGULAR.to_vec());
    add("jb_bold", JB_BOLD.to_vec());
    add("ph", PHOSPHOR.to_vec());
    add("ph_fill", PHOSPHOR_FILL.to_vec());
    let body = if cfg!(windows) {
        first_existing(&["C:\\Windows\\Fonts\\segoeui.ttf"])
    } else {
        first_existing(&[
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
            "/usr/share/fonts/cantarell/Cantarell-VF.otf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ])
    };
    let head = if cfg!(windows) {
        first_existing(&["C:\\Windows\\Fonts\\seguisb.ttf"])
    } else {
        first_existing(&[
            "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ])
    };
    let symbols = if cfg!(windows) { first_existing(&["C:\\Windows\\Fonts\\seguisym.ttf"]) } else { None };
    let has_body = body.is_some();
    let has_head = head.is_some();
    if let Some(b) = body {
        add("body", b);
    }
    if let Some(h) = head {
        add("head", h);
    }
    let has_sym = symbols.is_some();
    if let Some(s) = symbols {
        add("sym", s);
    }
    let fam = |f: &mut FontDefinitions, family: FontFamily, mut first: Vec<&str>| {
        first.extend(["ph", "ph_fill"]);
        if has_sym {
            first.push("sym");
        }
        let entry = f.families.entry(family).or_default();
        let defaults = std::mem::take(entry);
        *entry = first.into_iter().map(str::to_owned).collect();
        entry.extend(defaults);
    };
    let mut prop = vec![];
    if has_body {
        prop.push("body");
    }
    fam(&mut f, FontFamily::Proportional, prop);
    fam(&mut f, FontFamily::Monospace, vec!["jb"]);
    let mut heading = vec![];
    if has_head {
        heading.push("head");
    } else if has_body {
        heading.push("body");
    }
    f.families.insert(FontFamily::Name("heading".into()), vec![]);
    fam(&mut f, FontFamily::Name("heading".into()), heading);
    f.families.insert(FontFamily::Name("heading_cyber".into()), vec![]);
    fam(&mut f, FontFamily::Name("heading_cyber".into()), vec!["jb_bold"]);
    f.families.insert(FontFamily::Name("mono_bold".into()), vec![]);
    fam(&mut f, FontFamily::Name("mono_bold".into()), vec!["jb_bold"]);
    // Las familias con nombre necesitan respaldo de las fuentes por defecto de egui.
    for name in ["heading", "heading_cyber", "mono_bold"] {
        let defaults = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        let e = f.families.entry(FontFamily::Name(name.into())).or_default();
        for d in defaults {
            if !e.contains(&d) {
                e.push(d);
            }
        }
    }
    ctx.set_fonts(f);
}

// ---------------------------------------------------------------------------
// Dibujo: paneles con esquinas cortadas, brillo neón, scanlines
// ---------------------------------------------------------------------------

/// Polígono de un rectángulo con dos esquinas recortadas (arriba-izq. y abajo-der.).
pub fn cut_corner_points(r: Rect, cut: f32) -> Vec<Pos2> {
    vec![
        Pos2::new(r.left() + cut, r.top()),
        r.right_top(),
        Pos2::new(r.right(), r.bottom() - cut),
        Pos2::new(r.right() - cut, r.bottom()),
        r.left_bottom(),
        Pos2::new(r.left(), r.top() + cut),
    ]
}

/// Fondo de panel según el tema. Devuelve la forma para pintarla detrás del contenido.
pub fn panel_shape(t: &Tokens, r: Rect, fill: Color32, stroke: Color32, glow: bool) -> Shape {
    if t.is_cyber() {
        let pts = cut_corner_points(r, 10.0);
        let mut shapes = vec![Shape::convex_polygon(pts.clone(), fill, Stroke::NONE)];
        if glow {
            for (w, a) in [(5.0, 18u8), (3.0, 36)] {
                let mut closed = pts.clone();
                closed.push(pts[0]);
                shapes.push(Shape::line(closed, Stroke::new(w, Color32::from_rgba_unmultiplied(stroke.r(), stroke.g(), stroke.b(), a))));
            }
        }
        let mut closed = pts.clone();
        closed.push(pts[0]);
        shapes.push(Shape::line(closed, Stroke::new(1.0, stroke)));
        Shape::Vec(shapes)
    } else if stroke == fill || stroke == t.border {
        // Claro y Oscuro: la superficie basta para separar; sin marco.
        Shape::rect_filled(r, t.radius(), fill)
    } else {
        Shape::rect_filled(r, t.radius(), fill).into_with_stroke(t, stroke)
    }
}

trait WithStroke {
    fn into_with_stroke(self, t: &Tokens, stroke: Color32) -> Shape;
}

impl WithStroke for Shape {
    fn into_with_stroke(self, t: &Tokens, stroke: Color32) -> Shape {
        let rect = self.visual_bounding_rect();
        Shape::Vec(vec![self, Shape::rect_stroke(rect, t.radius(), Stroke::new(1.0, stroke), egui::StrokeKind::Inside)])
    }
}

/// Muestra `add` dentro de un panel con el estilo del tema.
pub fn card<R>(ui: &mut egui::Ui, t: &Tokens, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    card_colored(ui, t, t.surface, t.border, false, add)
}

pub fn card_colored<R>(ui: &mut egui::Ui, t: &Tokens, fill: Color32, stroke: Color32, glow: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let where_ = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(Margin::same(16)).show(ui, add);
    let r = inner.response.rect;
    ui.painter().set(where_, panel_shape(t, r, fill, stroke, glow));
    egui::InnerResponse::new(inner.inner, inner.response)
}

/// Líneas de barrido muy tenues sobre toda la ventana (solo Cyberpunk, opcional).
pub fn paint_scanlines(ctx: &egui::Context) {
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("scanlines")));
    let col = Color32::from_rgba_unmultiplied(0, 0, 0, 38);
    let mut y = rect.top();
    while y < rect.bottom() {
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0, col));
        y += 3.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_text_meets_wcag_aa() {
        for k in [ThemeKind::Light, ThemeKind::Dark, ThemeKind::Cyber] {
            let t = Tokens::for_kind(k);
            for bg in [t.bg, t.surface, t.raised] {
                assert!(contrast(t.text, bg) >= 4.5, "{k:?} text");
                assert!(contrast(t.muted, bg) >= 4.5, "{k:?} muted {:.2}", contrast(t.muted, bg));
            }
            assert!(contrast(t.on_accent, t.accent) >= 4.5, "{k:?} on_accent {:.2}", contrast(t.on_accent, t.accent));
            for fg in [t.success, t.warning, t.danger, t.secondary, t.hex_uid, t.hex_key_a, t.hex_key_b, t.hex_access, t.hex_modified] {
                assert!(contrast(fg, t.surface) >= 4.5, "{k:?} {fg:?} {:.2}", contrast(fg, t.surface));
            }
            assert!(contrast(t.accent, t.surface) >= 3.0, "{k:?} accent");
            let sel = t.selection_fill();
            assert!(contrast(t.text, sel) >= 4.5, "{k:?} text on selection {:.2}", contrast(t.text, sel));
            assert!(contrast(t.accent, sel) >= 3.0, "{k:?} accent on selection {:.2}", contrast(t.accent, sel));
        }
    }

    #[test]
    fn system_pref_picks_light_or_dark_only() {
        assert_eq!(ThemePref::System.resolve(Some(true)), ThemeKind::Dark);
        assert_eq!(ThemePref::System.resolve(Some(false)), ThemeKind::Light);
        assert_eq!(ThemePref::Cyber.resolve(Some(false)), ThemeKind::Cyber);
    }

    #[test]
    fn cut_corners_polygon() {
        let p = cut_corner_points(Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 50.0)), 10.0);
        assert_eq!(p.len(), 6);
        assert_eq!(p[0], Pos2::new(10.0, 0.0));
    }
}
