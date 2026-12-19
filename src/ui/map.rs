//! Vista Mapa de la biblioteca (marcadores por lugar sobre OpenStreetMap) y
//! diálogo de ubicación de uno o varios volcados. La red solo se usa con el
//! modo mapa activado en Ajustes y nunca en modo demostración ni en e2e
//! (allí se pinta una cuadrícula en lugar de teselas).

use super::widgets as w;
use super::{App, ToastKind};
use crate::icons as ic;
use crate::library::{self as lib, Location, View};
use crate::map::{self as m, TileId};
use crate::theme::blend;
use crate::tr;
use eframe::egui::{self, RichText};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Teselas en memoria de vídeo como mucho.
const MAX_TEXTURES: usize = 256;

#[derive(Default)]
pub struct MapUi {
    /// Centro (lat, lon); `None` = ajustar a los marcadores en el próximo fotograma.
    center: Option<(f64, f64)>,
    zoom: u8,
    loader: Option<m::TileLoader>,
    textures: HashMap<TileId, egui::TextureHandle>,
    order: VecDeque<TileId>,
    geo: Option<m::GeocodeClient>,
    pub dlg: Option<LocDlg>,
    /// Eligiendo el punto con un clic en el mapa: el diálogo espera aquí.
    picking: Option<LocDlg>,
    scroll: f32,
}

/// Diálogo de ubicación.
#[derive(Clone, Default)]
pub struct LocDlg {
    paths: Vec<PathBuf>,
    place: String,
    address: String,
    coords: String,
    hits: Vec<m::GeoHit>,
    /// (texto, ¿es un error?)
    msg: Option<(String, bool)>,
    /// Algún volcado ya tenía ubicación (se ofrece quitarla).
    had: bool,
}

/// Sin red: modo demostración o capturas e2e.
pub fn offline(app: &App) -> bool {
    app.settings.backend == crate::session::Backend::Mock || crate::platform::env_flag("E2E")
}

/// Se desactivó el modo mapa: se cierran cargador y geocodificador.
pub fn disable(app: &mut App) {
    let s = &mut app.dumps.map;
    s.loader = None;
    s.geo = None;
    s.textures.clear();
    s.order.clear();
    if let Some(d) = s.picking.take() {
        s.dlg = Some(d);
    }
}

/// Vuelve a ajustar el mapa a los marcadores la próxima vez.
pub fn refit(app: &mut App) {
    app.dumps.map.center = None;
}

fn coords_text(c: (f64, f64)) -> String {
    format!("{:.6}, {:.6}", c.0, c.1)
}

/// Abre el diálogo para estos volcados (con los datos del primero si todos coinciden).
pub fn open_dialog(app: &mut App, paths: Vec<PathBuf>) {
    let locs: Vec<Option<Location>> = app.dumps.lib.entries.iter().filter(|e| paths.contains(&e.path)).map(|e| e.location.clone()).collect();
    let same = locs.windows(2).all(|w| w[0] == w[1]);
    let first = if same { locs.first().cloned().flatten() } else { None };
    let mut d = LocDlg { paths, had: locs.iter().any(Option::is_some), ..Default::default() };
    if let Some(l) = first {
        d.place = l.place;
        d.address = l.address;
        d.coords = l.coords.map(coords_text).unwrap_or_default();
    }
    app.dumps.map.dlg = Some(d);
}

/// Guarda (o quita, con `None`) la ubicación. No toca `edited`: la ubicación no se sincroniza.
fn save_location(app: &mut App, paths: &[PathBuf], loc: Option<Location>) {
    for e in app.dumps.lib.entries.iter_mut().filter(|e| paths.contains(&e.path)) {
        e.location = loc.clone();
    }
    app.dumps.lib.save();
    refit(app);
}

fn place_paths(app: &App, rows: &[usize]) -> Vec<PathBuf> {
    rows.iter().map(|&i| app.dumps.lib.entries[i].path.clone()).collect()
}

/// La vista. Devuelve los volcados a seleccionar si se pulsó un marcador o un lugar.
pub fn view(app: &mut App, ui: &mut egui::Ui, rows: &[usize]) -> Option<Vec<PathBuf>> {
    let t = app.t.clone();
    if !app.settings.map_enabled {
        off_card(app, ui);
        return None;
    }
    let (on, off, none) = lib::map_places(&app.dumps.lib.entries, rows);
    let offline = offline(app);
    let mut pick: Option<Vec<PathBuf>> = None;
    let mut zoom_by: i32 = 0;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("map-summary", places = on.len(), n = on.iter().map(|p| p.rows.len()).sum::<usize>())).small().color(t.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(format!("{}  {}", ic::CROSSHAIR, tr!("map-fit"))).on_hover_text(tr!("map-fit-tip")).clicked() {
                app.dumps.map.center = None;
            }
            if ui.button(ic::PLUS).on_hover_text(tr!("map-zoom-in")).clicked() {
                zoom_by = 1;
            }
            if ui.button(ic::MINUS).on_hover_text(tr!("map-zoom-out")).clicked() {
                zoom_by = -1;
            }
        });
    });
    if let Some(d) = &app.dumps.map.picking {
        let name = if d.place.is_empty() { tr!("loc-this", n = d.paths.len()) } else { d.place.clone() };
        let mut cancel = false;
        egui::Frame::new().fill(blend(t.surface, t.accent, 0.10)).corner_radius(t.small_radius()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  {}", ic::MAP_PIN, tr!("map-pick-banner", place = name))).color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| cancel = ui.small_button(tr!("cancel")).clicked());
            });
        });
        if cancel {
            let s = &mut app.dumps.map;
            s.dlg = s.picking.take();
        }
    }
    ui.add_space(4.0);
    let side = !off.is_empty() || none > 0;
    ui.horizontal_top(|ui| {
        let side_w = if side { 200.0 } else { 0.0 };
        let map_w = (ui.available_width() - side_w - if side { 10.0 } else { 0.0 }).max(240.0);
        let map_h = (ui.available_height() - 4.0).max(280.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(map_w, map_h), egui::Sense::click_and_drag());
        if let Some(p) = draw_map(app, ui, rect, &resp, &on, offline, zoom_by) {
            pick = Some(p);
        }
        if side {
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(side_w);
                ui.label(RichText::new(tr!("map-unplaced")).strong().color(t.text));
                ui.label(RichText::new(tr!("map-unplaced-tip")).small().color(t.muted));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("map-side").max_height(map_h - 60.0).show(ui, |ui| {
                    for p in &off {
                        let any_sel = p.rows.iter().any(|&i| app.dumps.sel.contains(&app.dumps.lib.entries[i].path));
                        let txt = RichText::new(format!("{}  {}  ({})", ic::MAP_PIN, p.title, p.rows.len())).color(if any_sel { t.accent } else { t.text });
                        if ui.add(egui::Button::new(txt).frame(false).truncate()).on_hover_text(tr!("map-unplaced-row-tip")).clicked() {
                            pick = Some(place_paths(app, &p.rows));
                        }
                    }
                    if none > 0 {
                        ui.add_space(6.0);
                        ui.label(RichText::new(tr!("map-no-location", n = none)).small().color(t.muted));
                    }
                });
            });
        }
    });
    pick
}

/// Explicación con el modo mapa desactivado (y nada de red).
fn off_card(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    crate::theme::card(ui, &t, |ui| {
        ui.set_width(ui.available_width().min(640.0));
        w::subheading(ui, &t, &format!("{}  {}", ic::MAP_TRIFOLD, tr!("map-off-title")));
        ui.label(RichText::new(tr!("map-off-body")).color(t.text));
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("map-privacy")).small().color(t.muted));
        ui.add_space(8.0);
        if w::primary(ui, &t, &tr!("map-enable"), true).clicked() {
            app.settings.map_enabled = true;
            app.settings.save();
            refit(app);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("map-off-local")).small().color(t.muted));
    });
}

/// Pinta teselas (o la cuadrícula sin conexión), marcadores y atribución, y
/// atiende arrastre, rueda, clics y la elección de un punto.
fn draw_map(app: &mut App, ui: &mut egui::Ui, rect: egui::Rect, resp: &egui::Response, on: &[lib::MapPlace], offline: bool, zoom_by: i32) -> Option<Vec<PathBuf>> {
    let t = app.t.clone();
    let size = (rect.width() as f64, rect.height() as f64);
    if app.dumps.map.center.is_none() {
        let pts: Vec<(f64, f64)> = on.iter().filter_map(|p| p.coords).collect();
        let (c, z) = m::fit(&pts, size);
        app.dumps.map.center = Some(c);
        app.dumps.map.zoom = z;
    }
    let st = &mut app.dumps.map;
    let mut center = st.center.unwrap_or((40.2, -3.7));
    let mut z = st.zoom.clamp(m::MIN_ZOOM, m::MAX_ZOOM);
    let mid = rect.center();
    // Zoom manteniendo fijo el punto bajo `at` (pantalla).
    let zoom_at = |center: (f64, f64), z: u8, nz: u8, at: egui::Pos2| -> (f64, f64) {
        let off = ((at.x - mid.x) as f64, (at.y - mid.y) as f64);
        let c = m::project(center.0, center.1, z);
        let p = m::unproject(c.0 + off.0, c.1 + off.1, z);
        let c2 = m::project(p.0, p.1, nz);
        m::unproject(c2.0 - off.0, c2.1 - off.1, nz)
    };
    // Entrada: arrastrar mueve, rueda o doble clic acercan, botones +/-.
    if resp.dragged() {
        let d = resp.drag_delta();
        let c = m::project(center.0, center.1, z);
        let n = m::TILE * f64::from(1u32 << z);
        center = m::unproject((c.0 - d.x as f64).clamp(0.0, n), (c.1 - d.y as f64).clamp(0.0, n), z);
    }
    let mut step = zoom_by;
    let mut at = mid;
    if resp.hovered() {
        let (s, zd) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        st.scroll += s + (zd - 1.0) * 300.0;
        if st.scroll.abs() >= 50.0 {
            step = st.scroll.signum() as i32;
            st.scroll = 0.0;
            at = resp.hover_pos().unwrap_or(mid);
        }
        if s != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
    }
    if resp.double_clicked() && st.picking.is_none() {
        step = 1;
        at = resp.interact_pointer_pos().unwrap_or(mid);
    }
    if step != 0 {
        let nz = (z as i32 + step).clamp(m::MIN_ZOOM as i32, m::MAX_ZOOM as i32) as u8;
        if nz != z {
            center = zoom_at(center, z, nz, at);
            z = nz;
        }
    }
    st.center = Some(center);
    st.zoom = z;
    let c = m::project(center.0, center.1, z);
    let origin = (c.0 - size.0 / 2.0, c.1 - size.1 / 2.0);
    let to_screen = |x: f64, y: f64| egui::pos2(rect.min.x + (x - origin.0) as f32, rect.min.y + (y - origin.1) as f32);
    let painter = ui.painter_at(rect);
    let land = blend(t.bg, t.text, 0.04);
    painter.rect_filled(rect, t.small_radius(), blend(t.bg, t.text, 0.08));
    let tiles = m::visible_tiles(c, z, size);
    if !offline {
        if st.loader.is_none() {
            let ctx = ui.ctx().clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
            st.loader = Some(m::TileLoader::new(Arc::new(m::OsmTiles::new()), Some(m::DiskCache::new(m::DiskCache::default_dir(), m::CACHE_CAP)), true, wake));
        }
        if let Some(l) = st.loader.as_mut() {
            for (id, img) in l.poll() {
                if let Some((w_, h_, px)) = img {
                    let tex = ui.ctx().load_texture(format!("osm-{}-{}-{}", id.z, id.x, id.y), egui::ColorImage::from_rgba_unmultiplied([w_, h_], &px), egui::TextureOptions::LINEAR);
                    st.textures.insert(id, tex);
                    st.order.push_back(id);
                    while st.order.len() > MAX_TEXTURES {
                        if let Some(old) = st.order.pop_front() {
                            st.textures.remove(&old);
                        }
                    }
                }
            }
            let missing: Vec<TileId> = tiles.iter().copied().filter(|t| !st.textures.contains_key(t)).collect();
            l.request(&missing);
        }
    }
    let grid = blend(t.bg, t.border, 0.7);
    for id in &tiles {
        let r = egui::Rect::from_min_size(to_screen(id.x as f64 * m::TILE, id.y as f64 * m::TILE), egui::vec2(m::TILE as f32, m::TILE as f32));
        match st.textures.get(id) {
            Some(tex) => {
                painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                painter.rect_filled(r, 0.0, land);
                // Cuadrícula fina (cuatro divisiones por tesela) y borde.
                for k in 1..4 {
                    let f = k as f32 * r.width() / 4.0;
                    painter.line_segment([egui::pos2(r.left() + f, r.top()), egui::pos2(r.left() + f, r.bottom())], egui::Stroke::new(0.5, blend(land, grid, 0.5)));
                    painter.line_segment([egui::pos2(r.left(), r.top() + f), egui::pos2(r.right(), r.top() + f)], egui::Stroke::new(0.5, blend(land, grid, 0.5)));
                }
                painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, grid), egui::StrokeKind::Inside);
            }
        }
    }
    // Marcadores agrupados por lugar, con la cuenta dentro.
    let hover = resp.hover_pos();
    let mut hit: Option<usize> = None;
    let font = egui::FontId::proportional(11.5);
    for (k, p) in on.iter().enumerate() {
        let Some((a, o)) = p.coords else { continue };
        let (x, y) = m::project(a, o, z);
        let pos = to_screen(x, y);
        if !rect.expand(24.0).contains(pos) {
            continue;
        }
        let n = p.rows.len();
        let r = 10.0 + (n as f32).ln().min(3.0) * 2.5;
        let sel = p.rows.iter().any(|&i| app.dumps.sel.contains(&app.dumps.lib.entries[i].path));
        let over = hover.is_some_and(|h| h.distance(pos) <= r + 2.0);
        if over {
            hit = Some(k);
        }
        let fill = if sel { t.accent } else { t.surface };
        let stroke = egui::Stroke::new(if over || sel { 2.5 } else { 2.0 }, if sel { t.on_accent } else { t.accent });
        painter.circle_filled(pos + egui::vec2(0.0, 1.5), r + 1.0, egui::Color32::from_black_alpha(60));
        painter.circle_filled(pos, r, fill);
        painter.circle_stroke(pos, r, stroke);
        painter.text(pos, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(11.0), if sel { t.on_accent } else { t.text });
        // Nombre del lugar a la derecha, sobre un fondo legible.
        let g = painter.layout_no_wrap(p.title.clone(), font.clone(), t.text);
        let lr = egui::Rect::from_min_size(pos + egui::vec2(r + 4.0, -g.size().y / 2.0 - 2.0), g.size() + egui::vec2(8.0, 4.0));
        painter.rect_filled(lr, 3.0, blend(t.surface, t.bg, 0.1).gamma_multiply(0.9));
        painter.galley(lr.min + egui::vec2(4.0, 2.0), g, t.text);
    }
    let st = &mut app.dumps.map;
    let picking = st.picking.is_some();
    if picking && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    } else if let Some(k) = hit {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        resp.show_tooltip_text(format!("{}\n{}", on[k].title, tr!("map-n-dumps", n = on[k].rows.len())));
    } else if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    // Atribución (obligatoria) abajo a la derecha; enlaza a la página de copyright.
    let g = painter.layout_no_wrap(m::ATTRIBUTION.to_string(), egui::FontId::proportional(11.0), t.text);
    let ar = egui::Rect::from_min_size(rect.right_bottom() - g.size() - egui::vec2(10.0, 6.0), g.size() + egui::vec2(10.0, 6.0));
    painter.rect_filled(ar, 3.0, t.surface.gamma_multiply(0.92));
    painter.galley(ar.min + egui::vec2(5.0, 3.0), g, t.text);
    let attr = ui.interact(ar, egui::Id::unique("map-attr"), egui::Sense::click()).on_hover_text(m::COPYRIGHT_URL);
    if attr.clicked() {
        crate::platform::open_external(m::COPYRIGHT_URL);
    }
    if offline {
        let g = painter.layout_no_wrap(tr!("map-offline"), egui::FontId::proportional(11.0), t.muted);
        let br = egui::Rect::from_min_size(rect.left_top() + egui::vec2(6.0, 6.0), g.size() + egui::vec2(10.0, 6.0));
        painter.rect_filled(br, 3.0, t.surface.gamma_multiply(0.92));
        painter.galley(br.min + egui::vec2(5.0, 3.0), g, t.muted);
    }
    painter.rect_stroke(rect, t.small_radius(), egui::Stroke::new(1.0, blend(t.bg, t.border, 0.8)), egui::StrokeKind::Inside);
    if resp.clicked() && !attr.hovered() {
        let pos = resp.interact_pointer_pos().unwrap_or(mid);
        if picking {
            let p = m::unproject(origin.0 + (pos.x - rect.min.x) as f64, origin.1 + (pos.y - rect.min.y) as f64, z);
            let st = &mut app.dumps.map;
            if let Some(mut d) = st.picking.take() {
                d.coords = coords_text(p);
                d.msg = None;
                st.dlg = Some(d);
            }
        } else if let Some(k) = hit {
            return Some(place_paths(app, &on[k].rows));
        }
    }
    None
}

/// Diálogo de ubicación (lugar, dirección, coordenadas). La búsqueda de la
/// dirección solo sale a la red al pulsar el botón y con el modo mapa activado.
pub fn dialog(app: &mut App, ctx: &egui::Context) {
    if app.dumps.map.dlg.is_none() {
        return;
    }
    let t = app.t.clone();
    let enabled = app.settings.map_enabled;
    let offline = offline(app);
    let known = lib::known_places(&app.dumps.lib.entries);
    // Resultado de una búsqueda en curso.
    if let Some(g) = app.dumps.map.geo.as_mut()
        && let Some(r) = g.poll()
        && let Some(d) = app.dumps.map.dlg.as_mut()
    {
        match r {
            Ok(h) if h.is_empty() => d.msg = Some((tr!("map-geo-none"), true)),
            Ok(h) => {
                d.hits = h;
                d.msg = None;
            }
            Err(_) => d.msg = Some((tr!("map-geo-error"), true)),
        }
    }
    let busy = app.dumps.map.geo.as_ref().is_some_and(|g| g.busy());
    if busy {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let Some(mut d) = app.dumps.map.dlg.take() else { return };
    let mut done: Option<Option<Option<Location>>> = None;
    let mut search = false;
    let mut pick_on_map = false;
    egui::Modal::new(egui::Id::unique("lib-loc")).show(ctx, |ui| {
        ui.set_width(500.0);
        ui.label(RichText::new(format!("{}  {}", ic::MAP_PIN, tr!("loc-title", n = d.paths.len()))).size(16.0).strong());
        ui.label(RichText::new(tr!("map-privacy")).small().color(t.muted));
        ui.add_space(8.0);
        egui::Grid::new("loc-grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label(tr!("loc-place"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut d.place).hint_text(tr!("loc-place-hint")).char_limit(lib::PLACE_MAX).desired_width(300.0));
                if !known.is_empty() {
                    ui.menu_button(ic::CARET_DOWN, |ui| {
                        for l in &known {
                            if ui.button(&l.place).clicked() {
                                d.place = l.place.clone();
                                d.address = l.address.clone();
                                d.coords = l.coords.map(coords_text).unwrap_or_default();
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr!("loc-known"));
                }
            });
            ui.end_row();
            ui.label(tr!("loc-address"));
            ui.add(egui::TextEdit::singleline(&mut d.address).hint_text(tr!("loc-address-hint")).char_limit(lib::ADDRESS_MAX).desired_width(330.0));
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                let can = enabled && !offline && !busy && !d.address.trim().is_empty();
                let r = ui.add_enabled(can, egui::Button::new(format!("{}  {}", ic::MAGNIFYING_GLASS, tr!("map-geo-search"))));
                let r = if !enabled {
                    r.on_disabled_hover_text(tr!("map-needs-enable"))
                } else if offline {
                    r.on_disabled_hover_text(tr!("map-offline"))
                } else {
                    r.on_hover_text(tr!("map-geo-tip"))
                };
                search = r.clicked();
                if busy {
                    w::spinner_label(ui, &t, &tr!("map-geo-busy"));
                }
            });
            ui.end_row();
            if !d.hits.is_empty() {
                ui.label("");
                ui.vertical(|ui| {
                    for h in d.hits.clone() {
                        if ui.add(egui::Button::new(RichText::new(&h.name).small()).wrap()).on_hover_text(coords_text((h.lat, h.lon))).clicked() {
                            d.coords = coords_text((h.lat, h.lon));
                            if d.address.trim().is_empty() {
                                d.address = h.name.clone();
                            }
                            d.hits.clear();
                        }
                    }
                });
                ui.end_row();
            }
            ui.label(tr!("loc-coords"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut d.coords).hint_text("41.563300, 2.008900").desired_width(200.0)); // i18n-ok: ejemplo de coordenadas
                let r = ui.add_enabled(enabled, egui::Button::new(format!("{}  {}", ic::CROSSHAIR, tr!("map-pick"))));
                pick_on_map = r.on_disabled_hover_text(tr!("map-needs-enable")).on_hover_text(tr!("map-pick-tip")).clicked();
            });
            ui.end_row();
        });
        let bad = !d.coords.trim().is_empty() && lib::parse_coords(&d.coords).is_none();
        if bad {
            ui.label(RichText::new(tr!("loc-coords-bad")).small().color(t.danger));
        }
        if let Some((m_, err)) = &d.msg {
            ui.label(RichText::new(m_).small().color(if *err { t.warning } else { t.muted }));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if w::primary(ui, &t, &tr!("loc-save"), !bad).clicked() {
                done = Some(Some(Location::new(&d.place, &d.address, lib::parse_coords(&d.coords))));
            }
            if d.had && ui.button(RichText::new(tr!("loc-remove")).color(t.danger)).clicked() {
                done = Some(Some(None));
            }
            if ui.button(tr!("cancel")).clicked() {
                done = Some(None);
            }
        });
    });
    if search {
        if app.dumps.map.geo.is_none() {
            app.dumps.map.geo = Some(m::GeocodeClient::new(Arc::new(m::Nominatim::new()), enabled && !offline));
        }
        let lang = if crate::i18n::lang() == crate::i18n::Lang::En { "en" } else { "es" };
        if let Some(g) = app.dumps.map.geo.as_mut() {
            d.hits.clear();
            d.msg = match g.search(&d.address, lang, Instant::now()) {
                Ok(()) => None,
                Err(m::GeoRefused::TooSoon) => Some((tr!("map-geo-wait"), false)),
                Err(_) => None,
            };
        }
    }
    match done {
        Some(Some(loc)) => {
            let n = d.paths.len();
            save_location(app, &d.paths, loc.clone());
            app.toast(if loc.is_some() { tr!("loc-saved", n = n) } else { tr!("loc-removed", n = n) }, ToastKind::Ok);
        }
        Some(None) => {}
        None if pick_on_map => {
            // Se elige el punto en el mapa: el diálogo espera y se vuelve a abrir al hacer clic.
            app.dumps.map.picking = Some(d);
            app.settings.library.view = View::Map;
            app.settings.save();
            if matches!(app.dumps.scope, super::dumps::Scope::Stats | super::dumps::Scope::Activity | super::dumps::Scope::Flipper) {
                app.dumps.scope = super::dumps::Scope::All;
            }
        }
        None => app.dumps.map.dlg = Some(d),
    }
}

/// e2e: ubicaciones de ejemplo y el mapa encuadrado.
pub fn e2e_seed(app: &mut App) {
    type Spot<'a> = (&'a str, &'a str, &'a str, Option<(f64, f64)>);
    let spots: [Spot; 4] = [
        ("Portal", "Oficina", "Carrer de la Font Vella 10, Terrassa", Some((41.5636, 2.0101))), // i18n-ok: datos de ejemplo
        ("Taquilla", "Oficina", "Carrer de la Font Vella 10, Terrassa", Some((41.5636, 2.0101))), // i18n-ok: datos de ejemplo
        ("Garaje", "Garaje", "", Some((41.5597, 2.0153))),
        ("Gimnasio", "Gimnasio", "Rambla d'Ègara 200, Terrassa", None), // i18n-ok: datos de ejemplo
    ];
    for e in &mut app.dumps.lib.entries {
        if let Some((_, p, a, c)) = spots.iter().find(|s| e.label.starts_with(s.0)) {
            e.location = Location::new(p, a, *c);
        }
    }
    app.settings.map_enabled = true;
    let s = &mut app.dumps.map;
    s.center = None;
    s.dlg = None;
    s.picking = None;
}
