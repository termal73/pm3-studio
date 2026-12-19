//! Modo mapa de la biblioteca: proyección Web Mercator, teselas de
//! OpenStreetMap con caché en disco y búsqueda de direcciones con Nominatim.
//!
//! Todo lo que sale a la red pasa por [`TileSource`] y [`Geocoder`] (se
//! sustituyen en pruebas) y solo se crea con el modo mapa activado; con él
//! desactivado, en modo demostración o en las pruebas e2e no hay ninguna
//! petición. Política de uso de OSM: User-Agent propio sin datos personales,
//! solo las teselas visibles (sin precarga), dos conexiones como mucho,
//! caché en disco con tope y atribución visible en la vista.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub const TILE: f64 = 256.0;
pub const MIN_ZOOM: u8 = 2;
pub const MAX_ZOOM: u8 = 19;
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors"; // i18n-ok: atribución exigida por la licencia ODbL
pub const COPYRIGHT_URL: &str = "https://www.openstreetmap.org/copyright";
const TILE_URL: &str = "https://tile.openstreetmap.org";
const NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org/search";
/// Tope de la caché de teselas en disco.
pub const CACHE_CAP: u64 = 64 * 1024 * 1024;
/// Una tesela en caché más antigua que esto se vuelve a pedir (si se ve).
const CACHE_MAX_AGE: Duration = Duration::from_secs(7 * 86400);
/// Tamaño máximo de una tesela o de una respuesta de Nominatim.
const MAX_BODY: u64 = 1024 * 1024;
/// Conexiones simultáneas con el servidor de teselas (la política pide pocas).
const WORKERS: usize = 2;
/// Nominatim: una petición por segundo como mucho.
pub const GEOCODE_INTERVAL: Duration = Duration::from_secs(1);
/// Tras un fallo, la tesela no se vuelve a pedir hasta pasado este tiempo.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// User-Agent de todas las peticiones del mapa (sin datos del usuario).
pub fn user_agent() -> String {
    format!("PM3-Studio/{}", env!("CARGO_PKG_VERSION"))
}

// ------------------------------------------------------------------ proyección

/// Píxel global (a zoom `z`) de una coordenada.
pub fn project(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = TILE * f64::from(1u32 << z);
    let lat = lat.clamp(-85.051_128, 85.051_128).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

/// Coordenada de un píxel global a zoom `z`.
pub fn unproject(x: f64, y: f64, z: u8) -> (f64, f64) {
    let n = TILE * f64::from(1u32 << z);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon.clamp(-180.0, 180.0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    pub fn valid(&self) -> bool {
        self.z <= MAX_ZOOM && self.x < (1u32 << self.z) && self.y < (1u32 << self.z)
    }
    /// Ruta relativa en la caché (solo números: no hay nada que escapar).
    fn rel(&self) -> PathBuf {
        PathBuf::from(self.z.to_string()).join(self.x.to_string()).join(format!("{}.png", self.y))
    }
}

/// Teselas que cubren una vista de `size` píxeles centrada en el píxel global
/// `center`, de la más cercana al centro a la más lejana (sin repetir el mundo).
pub fn visible_tiles(center: (f64, f64), z: u8, size: (f64, f64)) -> Vec<TileId> {
    let n = 1i64 << z;
    let (x0, y0) = (center.0 - size.0 / 2.0, center.1 - size.1 / 2.0);
    let tx = |v: f64| (v / TILE).floor() as i64;
    let mut v = Vec::new();
    for ty in tx(y0).max(0)..=tx(y0 + size.1).min(n - 1) {
        for txx in tx(x0).max(0)..=tx(x0 + size.0).min(n - 1) {
            v.push(TileId { z, x: txx as u32, y: ty as u32 });
        }
    }
    let d = |t: &TileId| {
        let (cx, cy) = ((t.x as f64 + 0.5) * TILE - center.0, (t.y as f64 + 0.5) * TILE - center.1);
        cx * cx + cy * cy
    };
    v.sort_by(|a, b| d(a).total_cmp(&d(b)));
    v
}

/// Zoom máximo del encuadre automático: al abrir el mapa se descargan las
/// teselas de la zona sin que nadie pulse nada; a nivel de ciudad no señalan
/// una calle (el detalle llega solo si el usuario acerca).
pub const FIT_MAX_ZOOM: u8 = 10;

/// Centro y zoom para que todos los puntos quepan en la vista (con margen).
pub fn fit(points: &[(f64, f64)], size: (f64, f64)) -> ((f64, f64), u8) {
    if points.is_empty() {
        // España peninsular.
        return ((40.2, -3.7), 5);
    }
    let (mut a0, mut a1, mut o0, mut o1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &(a, o) in points {
        a0 = a0.min(a);
        a1 = a1.max(a);
        o0 = o0.min(o);
        o1 = o1.max(o);
    }
    let center = ((a0 + a1) / 2.0, (o0 + o1) / 2.0);
    let (w, h) = ((size.0 - 80.0).max(64.0), (size.1 - 80.0).max(64.0));
    let mut z = FIT_MAX_ZOOM;
    while z > MIN_ZOOM {
        let (xa, ya) = project(a1, o0, z);
        let (xb, yb) = project(a0, o1, z);
        if (xb - xa).abs() <= w && (yb - ya).abs() <= h {
            break;
        }
        z -= 1;
    }
    (center, z)
}

// ------------------------------------------------------------------ caché

/// Caché de teselas en disco (`<datos>/tile-cache/osm/z/x/y.png`) con tope de tamaño.
#[derive(Clone)]
pub struct DiskCache {
    dir: PathBuf,
    cap: u64,
    /// Tamaño aproximado (se recalcula al podar); `u64::MAX` = aún sin medir.
    used: Arc<AtomicU64>,
}

impl DiskCache {
    pub fn new(dir: PathBuf, cap: u64) -> DiskCache {
        DiskCache { dir, cap, used: Arc::new(AtomicU64::new(u64::MAX)) }
    }

    pub fn default_dir() -> PathBuf {
        crate::platform::data_dir().join("tile-cache").join("osm")
    }

    /// La tesela si está y no ha caducado.
    pub fn get(&self, t: TileId) -> Option<Vec<u8>> {
        let p = self.dir.join(t.rel());
        let age = std::fs::metadata(&p).ok()?.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).unwrap_or_default();
        (age < CACHE_MAX_AGE).then(|| std::fs::read(&p).ok()).flatten()
    }

    /// La tesela aunque haya caducado (si la red falla).
    fn get_stale(&self, t: TileId) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(t.rel())).ok()
    }

    pub fn put(&self, t: TileId, data: &[u8]) {
        if !t.valid() {
            return;
        }
        let p = self.dir.join(t.rel());
        let Some(parent) = p.parent() else { return };
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
        let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, &p)).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
        let mut used = self.used.load(Ordering::Relaxed);
        if used == u64::MAX {
            used = dir_size(&self.dir);
        } else {
            used += data.len() as u64;
        }
        if used > self.cap {
            used = prune(&self.dir, self.cap);
        }
        self.used.store(used, Ordering::Relaxed);
    }

    pub fn size(&self) -> u64 {
        dir_size(&self.dir)
    }

    pub fn clear(&self) -> u64 {
        let n = self.size();
        let _ = std::fs::remove_dir_all(&self.dir);
        self.used.store(0, Ordering::Relaxed);
        n
    }
}

fn cache_files(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else if m.is_file() {
                out.push((e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    out
}

fn dir_size(dir: &Path) -> u64 {
    cache_files(dir).iter().map(|f| f.1).sum()
}

/// Borra las teselas más antiguas hasta quedar en el 90 % del tope. Devuelve el tamaño final.
pub fn prune(dir: &Path, cap: u64) -> u64 {
    let mut files = cache_files(dir);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= cap {
        return total;
    }
    files.sort_by_key(|f| f.2);
    let goal = cap / 10 * 9;
    for (p, n, _) in files {
        if total <= goal {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= n;
        }
    }
    total
}

// ------------------------------------------------------------------ red

/// De dónde salen las teselas (OSM de verdad o una simulada en pruebas).
pub trait TileSource: Send + Sync {
    fn fetch(&self, t: TileId) -> Result<Vec<u8>, String>;
}

/// Teselas estándar de tile.openstreetmap.org.
pub struct OsmTiles {
    agent: ureq::Agent,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().https_only(true).redirects(2).timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(20)).user_agent(&user_agent()).build()
}

fn read_capped(r: ureq::Response) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    r.into_reader().take(MAX_BODY + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_BODY {
        return Err("too big".into());
    }
    Ok(b)
}

impl OsmTiles {
    pub fn new() -> OsmTiles {
        OsmTiles { agent: agent() }
    }
}

impl TileSource for OsmTiles {
    fn fetch(&self, t: TileId) -> Result<Vec<u8>, String> {
        if !t.valid() {
            return Err("tile".into());
        }
        let r = self.agent.get(&format!("{TILE_URL}/{}/{}/{}.png", t.z, t.x, t.y)).call().map_err(|e| e.to_string())?;
        read_capped(r)
    }
}

/// Imagen RGBA decodificada (ancho, alto, píxeles).
pub type Rgba = (usize, usize, Vec<u8>);

/// Decodifica una tesela con límites antes de reservar memoria: una respuesta
/// hostil (cabecera de 30000×30000) se rechaza sin descomprimirla.
fn decode(b: &[u8]) -> Option<Rgba> {
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(b), image::ImageFormat::Png);
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(512);
    lim.max_image_height = Some(512);
    lim.max_alloc = Some(4 * 1024 * 1024);
    r.limits(lim);
    let img = r.decode().ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    (w <= 512 && h <= 512).then(|| (w as usize, h as usize, img.into_raw()))
}

struct Shared {
    queue: Mutex<Vec<TileId>>,
    inflight: Mutex<HashSet<TileId>>,
    stop: AtomicBool,
}

/// Pide las teselas visibles en segundo plano (caché primero, luego la red).
/// Cada `request` sustituye la cola: lo que ya no se ve no se descarga.
pub struct TileLoader {
    source: Arc<dyn TileSource>,
    cache: Option<DiskCache>,
    enabled: bool,
    wake: Arc<dyn Fn() + Send + Sync>,
    shared: Arc<Shared>,
    tx: Sender<(TileId, Option<Rgba>)>,
    rx: Receiver<(TileId, Option<Rgba>)>,
    started: bool,
    failed: HashMap<TileId, Instant>,
}

impl TileLoader {
    pub fn new(source: Arc<dyn TileSource>, cache: Option<DiskCache>, enabled: bool, wake: Arc<dyn Fn() + Send + Sync>) -> TileLoader {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared { queue: Mutex::new(Vec::new()), inflight: Mutex::new(HashSet::new()), stop: AtomicBool::new(false) });
        TileLoader { source, cache, enabled, wake, shared, tx, rx, started: false, failed: HashMap::new() }
    }

    /// Las teselas que hacen falta ahora (las que ya están se filtran fuera).
    /// Con el modo mapa desactivado no hace nada.
    pub fn request(&mut self, tiles: &[TileId]) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        self.failed.retain(|_, t| now.duration_since(*t) < RETRY_AFTER);
        let busy = self.shared.inflight.lock().map(|s| s.clone()).unwrap_or_default();
        let want: Vec<TileId> = tiles.iter().copied().filter(|t| t.valid() && !busy.contains(t) && !self.failed.contains_key(t)).take(64).collect();
        if let Ok(mut q) = self.shared.queue.lock() {
            *q = want;
            // Se sacan con `pop`: la más cercana al centro, al final.
            q.reverse();
        }
        if !self.started && !tiles.is_empty() {
            self.started = true;
            for _ in 0..WORKERS {
                let (sh, src, cache, tx, wake) = (self.shared.clone(), self.source.clone(), self.cache.clone(), self.tx.clone(), self.wake.clone());
                std::thread::spawn(move || worker(&sh, src.as_ref(), cache.as_ref(), &tx, wake.as_ref()));
            }
        }
    }

    /// Teselas terminadas desde la última llamada (`None` = falló).
    pub fn poll(&mut self) -> Vec<(TileId, Option<Rgba>)> {
        let v: Vec<_> = self.rx.try_iter().collect();
        for (t, r) in &v {
            if r.is_none() {
                self.failed.insert(*t, Instant::now());
            }
        }
        v
    }
}

impl Drop for TileLoader {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }
}

fn worker(sh: &Shared, src: &dyn TileSource, cache: Option<&DiskCache>, tx: &Sender<(TileId, Option<Rgba>)>, wake: &(dyn Fn() + Send + Sync)) {
    while !sh.stop.load(Ordering::SeqCst) {
        let next = sh.queue.lock().ok().and_then(|mut q| q.pop());
        let Some(t) = next else {
            std::thread::sleep(Duration::from_millis(40));
            continue;
        };
        if !sh.inflight.lock().map(|mut s| s.insert(t)).unwrap_or(false) {
            continue;
        }
        // Una sola decodificación por tesela (también para decidir si se guarda en caché).
        let img = match cache.and_then(|c| c.get(t)) {
            Some(b) => decode(&b),
            None => match src.fetch(t).ok().and_then(|b| decode(&b).map(|i| (b, i))) {
                Some((b, i)) => {
                    if let Some(c) = cache {
                        c.put(t, &b);
                    }
                    Some(i)
                }
                None => cache.and_then(|c| c.get_stale(t)).as_deref().and_then(decode),
            },
        };
        if let Ok(mut s) = sh.inflight.lock() {
            s.remove(&t);
        }
        if tx.send((t, img)).is_err() {
            break;
        }
        wake();
    }
}

// ------------------------------------------------------------------ geocodificación

#[derive(Clone, Debug, PartialEq)]
pub struct GeoHit {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Busca una dirección (Nominatim de verdad o uno simulado en pruebas).
pub trait Geocoder: Send + Sync {
    fn search(&self, query: &str, lang: &str) -> Result<Vec<GeoHit>, String>;
}

pub struct Nominatim {
    agent: ureq::Agent,
}

impl Nominatim {
    pub fn new() -> Nominatim {
        Nominatim { agent: agent() }
    }
}

impl Geocoder for Nominatim {
    fn search(&self, query: &str, lang: &str) -> Result<Vec<GeoHit>, String> {
        let r = self.agent.get(NOMINATIM_URL).query("q", query).query("format", "jsonv2").query("limit", "5").query("accept-language", lang).call().map_err(|e| e.to_string())?;
        parse_geocode(&String::from_utf8_lossy(&read_capped(r)?))
    }
}

/// Lee la respuesta JSON de Nominatim (entrada no fiable): nombre recortado,
/// coordenadas válidas, cinco resultados como mucho.
pub fn parse_geocode(body: &str) -> Result<Vec<GeoHit>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let arr = v.as_array().ok_or("not an array")?;
    let num = |x: Option<&serde_json::Value>| -> Option<f64> {
        match x? {
            serde_json::Value::String(s) => s.trim().parse().ok(),
            serde_json::Value::Number(n) => n.as_f64(),
            _ => None,
        }
    };
    Ok(arr
        .iter()
        .filter_map(|h| {
            let (lat, lon) = (num(h.get("lat"))?, num(h.get("lon"))?);
            if !crate::library::valid_coords(lat, lon) {
                return None;
            }
            let name: String = h.get("display_name").and_then(|n| n.as_str()).unwrap_or_default().chars().filter(|c| !c.is_control()).take(crate::library::ADDRESS_MAX).collect();
            Some(GeoHit { name, lat, lon })
        })
        .take(5)
        .collect())
}

/// Una petición cada `min` como mucho.
pub struct RateLimit {
    min: Duration,
    last: Option<Instant>,
}

impl RateLimit {
    pub fn new(min: Duration) -> RateLimit {
        RateLimit { min, last: None }
    }
    pub fn try_take(&mut self, now: Instant) -> bool {
        if self.last.is_some_and(|l| now.duration_since(l) < self.min) {
            return false;
        }
        self.last = Some(now);
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeoRefused {
    Disabled,
    Empty,
    TooSoon,
    Busy,
}

/// Búsquedas de direcciones, solo a petición, en segundo plano y con el límite de Nominatim.
pub struct GeocodeClient {
    geocoder: Arc<dyn Geocoder>,
    enabled: bool,
    limit: RateLimit,
    rx: Option<Receiver<Result<Vec<GeoHit>, String>>>,
}

impl GeocodeClient {
    pub fn new(geocoder: Arc<dyn Geocoder>, enabled: bool) -> GeocodeClient {
        GeocodeClient { geocoder, enabled, limit: RateLimit::new(GEOCODE_INTERVAL), rx: None }
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub fn search(&mut self, query: &str, lang: &str, now: Instant) -> Result<(), GeoRefused> {
        let q: String = query.chars().filter(|c| !c.is_control()).take(crate::library::ADDRESS_MAX).collect::<String>().trim().to_string();
        if !self.enabled {
            return Err(GeoRefused::Disabled);
        }
        if q.is_empty() {
            return Err(GeoRefused::Empty);
        }
        if self.busy() {
            return Err(GeoRefused::Busy);
        }
        if !self.limit.try_take(now) {
            return Err(GeoRefused::TooSoon);
        }
        let (tx, rx) = channel();
        let (g, lang) = (self.geocoder.clone(), lang.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(g.search(&q, &lang));
        });
        self.rx = Some(rx);
        Ok(())
    }

    pub fn poll(&mut self) -> Option<Result<Vec<GeoHit>, String>> {
        let r = self.rx.as_ref()?.try_recv();
        match r {
            Ok(v) => {
                self.rx = None;
                Some(v)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                Some(Err("geocoder".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[derive(Default)]
    struct CountTiles(AtomicUsize);
    impl TileSource for CountTiles {
        fn fetch(&self, _t: TileId) -> Result<Vec<u8>, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(png())
        }
    }

    #[derive(Default)]
    struct CountGeo(AtomicUsize);
    impl Geocoder for CountGeo {
        fn search(&self, _q: &str, _l: &str) -> Result<Vec<GeoHit>, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![GeoHit { name: "X".into(), lat: 1.0, lon: 2.0 }])
        }
    }

    fn png() -> Vec<u8> {
        let mut b = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
        b
    }

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3-studio-map-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait<F: FnMut() -> bool>(mut f: F) -> bool {
        for _ in 0..200 {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn projection_round_trip_and_tiles() {
        for &(a, o) in &[(41.5633, 2.0089), (-33.86, 151.2), (0.0, 0.0), (70.0, -170.0)] {
            for z in [2u8, 10, 19] {
                let (x, y) = project(a, o, z);
                let (a2, o2) = unproject(x, y, z);
                assert!((a - a2).abs() < 1e-6 && (o - o2).abs() < 1e-6, "{a},{o} z{z}");
            }
        }
        assert_eq!(project(0.0, 0.0, 1), (256.0, 256.0));
        // Centro de una tesela: la primera es esa; nunca fuera del mundo.
        let c = (TILE * 2.5, TILE * 1.5);
        let v = visible_tiles(c, 3, (600.0, 400.0));
        assert_eq!(v[0], TileId { z: 3, x: 2, y: 1 });
        assert!(v.iter().all(|t| t.valid()));
        assert!(visible_tiles((10.0, 10.0), 2, (800.0, 800.0)).iter().all(|t| t.x < 4 && t.y < 4));
        assert!(!TileId { z: 2, x: 4, y: 0 }.valid());
        // Ajuste: dos puntos cercanos dan un zoom alto, lejanos uno bajo; sin puntos, España.
        let (_, zc) = fit(&[(41.56, 2.00), (41.57, 2.01)], (800.0, 500.0));
        let (_, zf) = fit(&[(41.56, 2.00), (36.7, -4.4)], (800.0, 500.0));
        assert!(zc > zf && zc <= FIT_MAX_ZOOM && zf >= MIN_ZOOM);
        assert_eq!(fit(&[], (800.0, 500.0)).1, 5);
        // Un solo lugar guardado: el encuadre automático no baja a nivel de calle.
        assert_eq!(fit(&[(41.56, 2.00)], (800.0, 500.0)).1, FIT_MAX_ZOOM);
        assert!(user_agent().starts_with("PM3-Studio/") && !user_agent().contains(' '));
    }

    #[test]
    fn disabled_map_never_touches_the_network() {
        let src = Arc::new(CountTiles::default());
        let mut l = TileLoader::new(src.clone(), None, false, Arc::new(|| {}));
        let tiles = visible_tiles((1000.0, 1000.0), 4, (800.0, 600.0));
        l.request(&tiles);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(src.0.load(Ordering::SeqCst), 0);
        assert!(l.poll().is_empty() && !l.started);
        let geo = Arc::new(CountGeo::default());
        let mut g = GeocodeClient::new(geo.clone(), false);
        assert_eq!(g.search("Carrer Major 1", "es", Instant::now()), Err(GeoRefused::Disabled));
        assert_eq!(geo.0.load(Ordering::SeqCst), 0);
        // Activado: solo las pedidas, sin precarga.
        let mut l = TileLoader::new(src.clone(), None, true, Arc::new(|| {}));
        l.request(&tiles[..3]);
        let mut got = Vec::new();
        assert!(wait(|| {
            got.extend(l.poll());
            got.len() == 3
        }));
        assert_eq!(src.0.load(Ordering::SeqCst), 3);
        assert!(got.iter().all(|(_, r)| r.as_ref().is_some_and(|i| i.0 == 4 && i.2.len() == 64)));
    }

    #[test]
    fn tiles_come_from_disk_cache_first_and_cache_is_capped() {
        let d = tmp("cache");
        let cache = DiskCache::new(d.clone(), 10_000);
        let t = TileId { z: 5, x: 3, y: 7 };
        cache.put(t, &png());
        assert!(d.join("5").join("3").join("7.png").is_file());
        let src = Arc::new(CountTiles::default());
        let mut l = TileLoader::new(src.clone(), Some(cache.clone()), true, Arc::new(|| {}));
        l.request(&[t]);
        let mut got = Vec::new();
        assert!(wait(|| {
            got.extend(l.poll());
            !got.is_empty()
        }));
        assert_eq!(src.0.load(Ordering::SeqCst), 0, "servida desde la caché");
        assert!(got[0].1.is_some());
        // Inválidas: ni se guardan.
        cache.put(TileId { z: 1, x: 9, y: 0 }, b"x");
        assert!(!d.join("1").exists());
        // Tope: se borran las más antiguas hasta el 90 %.
        for i in 0..20 {
            std::fs::create_dir_all(d.join("9").join("0")).unwrap();
            std::fs::write(d.join("9").join("0").join(format!("{i}.png")), vec![0u8; 1000]).unwrap();
        }
        let left = prune(&d, 10_000);
        assert!(left <= 9_000, "{left}");
        assert!(cache.size() <= 9_000);
        cache.clear();
        assert_eq!(cache.size(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn geocode_parsing_and_rate_limit() {
        let body = r#"[
            {"place_id":1,"lat":"41.5633","lon":"2.0089","display_name":"Carrer Major, 1, Terrassa\n, Barcelona"},
            {"lat":"95","lon":"2","display_name":"fuera"},
            {"lat":41.0,"lon":2.5,"display_name":"número"},
            {"lat":"x","lon":"2","display_name":"malo"},
            {"display_name":"sin coordenadas"}
        ]"#;
        let v = parse_geocode(body).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], GeoHit { name: "Carrer Major, 1, Terrassa, Barcelona".into(), lat: 41.5633, lon: 2.0089 });
        assert_eq!((v[1].lat, v[1].lon), (41.0, 2.5));
        assert!(parse_geocode("{}").is_err() && parse_geocode("no json").is_err());
        assert_eq!(parse_geocode("[]").unwrap(), vec![]);
        let many = format!("[{}]", [r#"{"lat":"1","lon":"1","display_name":"a"}"#; 12].join(","));
        assert_eq!(parse_geocode(&many).unwrap().len(), 5);
        // Una por segundo como mucho y solo con texto.
        let geo = Arc::new(CountGeo::default());
        let mut g = GeocodeClient::new(geo.clone(), true);
        let t0 = Instant::now();
        assert_eq!(g.search("   ", "es", t0), Err(GeoRefused::Empty));
        assert_eq!(g.search("Terrassa", "es", t0), Ok(()));
        assert_eq!(g.search("Terrassa", "es", t0), Err(GeoRefused::Busy));
        let mut res = None;
        assert!(wait(|| {
            res = res.take().or_else(|| g.poll());
            res.is_some()
        }));
        assert_eq!(res.unwrap().unwrap().len(), 1);
        assert_eq!(g.search("Terrassa", "es", t0 + Duration::from_millis(500)), Err(GeoRefused::TooSoon));
        assert_eq!(g.search("Terrassa", "es", t0 + Duration::from_millis(1001)), Ok(()));
        assert!(wait(|| g.poll().is_some()));
        assert_eq!(geo.0.load(Ordering::SeqCst), 2);
    }
    fn png_of(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::new(w, h).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn sec_map_tile_decode_limits() {
        assert!(decode(&png_of(256, 256)).is_some_and(|(w, h, px)| w == 256 && h == 256 && px.len() == 256 * 256 * 4));
        assert!(decode(&png_of(513, 1)).is_none());
        // Cabecera que anuncia 30000×30000 (CRC correcto): se rechaza sin reservar ~3,6 GB.
        let mut b = png_of(1, 1);
        b[16..20].copy_from_slice(&30000u32.to_be_bytes());
        b[20..24].copy_from_slice(&30000u32.to_be_bytes());
        let crc = b[12..29].iter().fold(!0u32, |mut c, &x| {
            c ^= x as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
            c
        });
        b[29..33].copy_from_slice(&(!crc).to_be_bytes());
        assert!(decode(&b).is_none());
        assert!(decode(b"not a png").is_none());
    }
}
