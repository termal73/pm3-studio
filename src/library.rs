//! Biblioteca de volcados: índice pequeño (`library.json`) con etiqueta y notas
//! sobre los ficheros de la carpeta de volcados.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    MifareClassic,
    T55xx,
    Keys,
    HfDump,
    Other,
    Trace,
    Transit,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::MifareClassic => "kind-mfc",
            Kind::T55xx => "kind-t55",
            Kind::Keys => "kind-keys",
            Kind::HfDump => "hf-kind-dump",
            Kind::Other => "kind-other",
            Kind::Trace => "trace-kind",
            Kind::Transit => "tr-kind",
        }
    }
}

/// De dónde salió un volcado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    #[default]
    Proxmark,
    Flipper,
    Import,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub uid: Option<String>,
    pub card: String,
    pub created: u64,
    pub label: String,
    pub notes: String,
    #[serde(default)]
    pub fav: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: Source,
    /// Tamaño del fichero en bytes.
    #[serde(default)]
    pub size: u64,
    /// Huella del contenido (FNV-1a 64) con el tamaño y la fecha con que se calculó.
    #[serde(default)]
    pub hash: Option<(u64, u64, u64)>,
    /// Última edición de nombre, notas o favorito (segundos UNIX; 0 = desconocida).
    /// La sincronización lo usa para decidir qué cambio gana.
    #[serde(default)]
    pub edited: u64,
    /// Estado de trabajo (tablero Kanban). Se infiere al añadir o migrar.
    #[serde(default)]
    pub status: Status,
    /// Ubicación opcional (modo mapa). Solo vive en el índice local: no viaja en
    /// enlaces compartidos ni en la sincronización con el NAS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
}

/// Longitud máxima del nombre del lugar y de la dirección.
pub const PLACE_MAX: usize = 120;
pub const ADDRESS_MAX: usize = 300;

/// Dónde se leyó o se usa una tarjeta: un nombre de lugar escrito a mano
/// («Oficina», «Garaje»), una dirección y, si se conocen, coordenadas.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Location {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// (latitud, longitud) en grados WGS84.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coords: Option<(f64, f64)>,
}

impl Location {
    /// Ubicación limpia (sin controles, recortada, coordenadas válidas) o
    /// `None` si queda vacía.
    pub fn new(place: &str, address: &str, coords: Option<(f64, f64)>) -> Option<Location> {
        let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>().trim().to_string();
        let l = Location { place: clean(place, PLACE_MAX), address: clean(address, ADDRESS_MAX), coords: coords.filter(|&(a, b)| valid_coords(a, b)) };
        (!l.place.is_empty() || !l.address.is_empty() || l.coords.is_some()).then_some(l)
    }

    pub fn sanitized(&self) -> Option<Location> {
        Location::new(&self.place, &self.address, self.coords)
    }

    /// Lo que se muestra: el lugar; si no hay, la dirección; si no, las coordenadas.
    pub fn title(&self) -> String {
        if !self.place.is_empty() {
            self.place.clone()
        } else if !self.address.is_empty() {
            self.address.clone()
        } else {
            self.coords.map(|(a, b)| format!("{a:.5}, {b:.5}")).unwrap_or_default()
        }
    }
}

pub fn valid_coords(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// «41.5633, 2.0089» (también con `;` o espacios) a (lat, lon).
pub fn parse_coords(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split([',', ';', ' ']).filter(|x| !x.is_empty()).map(|x| x.trim().parse::<f64>());
    let (a, b) = (it.next()?.ok()?, it.next()?.ok()?);
    (it.next().is_none() && valid_coords(a, b)).then_some((a, b))
}

/// Grupo de volcados en un mismo sitio (marcador del mapa o fila de la lista).
#[derive(Clone, Debug, PartialEq)]
pub struct MapPlace {
    pub title: String,
    pub coords: Option<(f64, f64)>,
    pub rows: Vec<usize>,
}

/// Agrupa las filas visibles por lugar: (con coordenadas, sin coordenadas,
/// cuántas no tienen ubicación). Mismo nombre (sin mayúsculas) y mismo punto
/// (a ~1 m) van juntos; sin coordenadas, por nombre.
pub fn map_places(entries: &[Entry], rows: &[usize]) -> (Vec<MapPlace>, Vec<MapPlace>, usize) {
    use std::collections::BTreeMap;
    let mut on: BTreeMap<(String, i64, i64), MapPlace> = BTreeMap::new();
    let mut off: BTreeMap<String, MapPlace> = BTreeMap::new();
    let mut none = 0;
    for &i in rows {
        let Some(l) = entries[i].location.as_ref() else {
            none += 1;
            continue;
        };
        let title = l.title();
        let k = title.to_lowercase();
        let slot = match l.coords {
            Some((a, b)) => on.entry((k, (a * 1e5).round() as i64, (b * 1e5).round() as i64)).or_insert_with(|| MapPlace { title, coords: Some((a, b)), rows: vec![] }),
            None => off.entry(k).or_insert_with(|| MapPlace { title, coords: None, rows: vec![] }),
        };
        slot.rows.push(i);
    }
    (on.into_values().collect(), off.into_values().collect(), none)
}

/// Lugares ya usados (para autocompletar), sin repetir, por nombre.
pub fn known_places(entries: &[Entry]) -> Vec<Location> {
    let mut v: Vec<Location> = Vec::new();
    for l in entries.iter().filter_map(|e| e.location.as_ref()).filter(|l| !l.place.is_empty()) {
        match v.iter_mut().find(|x| x.place.eq_ignore_ascii_case(&l.place)) {
            Some(x) if x.coords.is_none() && l.coords.is_some() => *x = l.clone(),
            Some(_) => {}
            None => v.push(l.clone()),
        }
    }
    v.sort_by_key(|l| l.place.to_lowercase());
    v
}

/// Estado de trabajo de un volcado (columnas del tablero).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub enum Status {
    #[default]
    Analyze,
    NeedKeys,
    Ready,
    Cloned,
}

/// Un estado que no se conoce (de una versión más nueva) se lee como el de
/// por defecto: el índice (local o del NAS) se sigue leyendo en vez de fallar entero.
impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "NeedKeys" => Status::NeedKeys,
            "Ready" => Status::Ready,
            "Cloned" => Status::Cloned,
            _ => Status::Analyze,
        })
    }
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Analyze, Status::NeedKeys, Status::Ready, Status::Cloned];
    pub fn key(self) -> &'static str {
        match self {
            Status::Analyze => "lib-st-analyze",
            Status::NeedKeys => "lib-st-needkeys",
            Status::Ready => "lib-st-ready",
            Status::Cloned => "lib-st-cloned",
        }
    }
    /// Clave estable (columna del tablero, sincronización).
    pub fn id(self) -> &'static str {
        match self {
            Status::Analyze => "analyze",
            Status::NeedKeys => "needkeys",
            Status::Ready => "ready",
            Status::Cloned => "cloned",
        }
    }
    pub fn from_id(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|x| x.id() == s)
    }
}

/// Estado inicial: si faltan claves, «Faltan claves»; si no, «Por analizar».
pub fn infer_status(missing_keys: bool) -> Status {
    if missing_keys { Status::NeedKeys } else { Status::Analyze }
}

/// ¿Le faltan claves a este volcado? (solo MIFARE Classic: algún sector sin A o B).
pub fn missing_keys(pv: &crate::preview::Preview) -> bool {
    use crate::preview::KeyState::Unknown;
    pv.sectors.iter().any(|s| s.a == Unknown || s.b == Unknown)
}

/// Versión del índice: 0 = sin campo (formato 0.1.0), 1 = favoritos, etiquetas,
/// origen y huella, 2 = estado de trabajo, 3 = ubicación (modo mapa).
pub const INDEX_VERSION: u32 = 3;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub version: u32,
    pub entries: Vec<Entry>,
    /// Registro de actividad (sin claves ni datos de tarjetas, con tope).
    #[serde(default)]
    pub log: Vec<crate::activity::Event>,
}

fn index_path() -> PathBuf {
    crate::platform::data_dir().join("library.json")
}

/// Mira un fichero y deduce tipo, UID y descripción.
pub fn inspect(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let data = std::fs::read(path).ok()?;
    let created = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let size = data.len() as u64;
    let mk = |kind, uid: Option<String>, card: String| Entry {
        path: path.to_path_buf(),
        kind,
        uid,
        card,
        created,
        label: String::new(),
        notes: String::new(),
        fav: false,
        tags: Vec::new(),
        source: Source::Proxmark,
        size,
        hash: None,
        edited: 0,
        status: Status::Analyze,
        location: None,
    };
    if name.starts_with("lf-t55xx") || name.contains("t55") {
        return Some(mk(Kind::T55xx, None, "T55xx".into()));
    }
    if name.ends_with(".trace") {
        return Some(mk(Kind::Trace, None, crate::tr!("trace-kind")));
    }
    if let Some(card) = crate::transit::library_card(&data) {
        return Some(mk(Kind::Transit, None, card));
    }
    if let Some((card, uid)) = crate::hf::inspect_dump(&data, &name) {
        return Some(mk(Kind::HfDump, uid, card));
    }
    match crate::export::import_bytes(&data, &name) {
        Ok(crate::export::Imported::Mfc(d, _)) => {
            let mut e = mk(Kind::MifareClassic, Some(d.uid()), format!("MIFARE Classic {}", d.size.label()));
            e.status = infer_status(missing_keys(&crate::preview::of_bytes(&data, &name)));
            Some(e)
        }
        Ok(crate::export::Imported::Keys(k)) => Some(mk(Kind::Keys, None, format!("{} keys", k.len()))),
        Ok(crate::export::Imported::Unsupported(t)) => Some(mk(Kind::Other, None, t)),
        Err(_) => None,
    }
}

impl Library {
    pub fn load() -> Library {
        let mut l: Library = std::fs::read_to_string(index_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        l.migrate();
        l
    }

    /// Migra un índice antiguo: los campos nuevos llegan por defecto; se
    /// rellena el tamaño que faltaba y se marca la versión.
    pub fn migrate(&mut self) {
        if self.version < 1 {
            for e in &mut self.entries {
                if e.size == 0 {
                    e.size = std::fs::metadata(&e.path).map(|m| m.len()).unwrap_or(0);
                }
            }
        }
        if self.version < 2 {
            for e in &mut self.entries {
                if e.kind == Kind::MifareClassic {
                    e.status = infer_status(missing_keys(&crate::preview::of_file(&e.path)));
                }
            }
        }
        // v3: la ubicación llega vacía; las que haya (índice editado a mano,
        // copia restaurada) se limpian siempre al cargar.
        for e in &mut self.entries {
            e.location = e.location.take().and_then(|l| l.sanitized());
        }
        self.version = INDEX_VERSION;
    }

    pub fn save(&self) {
        let _ = self.save_to(&index_path());
    }

    /// Guarda de forma atómica: fichero temporal nuevo en la misma carpeta y
    /// `rename` encima (puede haber dos instancias abiertas a la vez).
    fn save_to(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let s = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let tmp = path.with_file_name(format!(".{name}.{}-{nanos}.tmp", std::process::id()));
        let res = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).and_then(|mut f| {
            f.write_all(s.as_bytes())?;
            f.sync_all()
        });
        match res.and_then(|_| std::fs::rename(&tmp, path)) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    /// Añade los ficheros nuevos de la carpeta de volcados (y sus subcarpetas,
    /// con límites) y olvida los borrados.
    pub fn refresh(&mut self, dir: &Path) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.path.exists());
        let mut changed = before != self.entries.len();
        for p in scan_files(dir) {
            if self.entries.iter().any(|e| e.path == p) || is_companion(&p) {
                continue;
            }
            if let Some(e) = inspect(&p) {
                crate::activity::push(&mut self.log, e.created, crate::activity::Kind::Added, &display_name(&e));
                self.entries.push(e);
                changed = true;
            }
        }
        self.entries.sort_by_key(|a| std::cmp::Reverse(a.created));
        changed
    }

    /// Anota un suceso con la hora actual.
    pub fn note(&mut self, kind: crate::activity::Kind, name: &str) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        crate::activity::push(&mut self.log, now, kind, name);
    }

    pub fn add(&mut self, e: Entry) {
        self.entries.retain(|x| x.path != e.path);
        self.entries.insert(0, e);
    }

    /// Etiquetas en uso, ordenadas, para autocompletar y filtrar.
    pub fn all_tags(&self) -> Vec<String> {
        let mut v: Vec<String> = self.entries.iter().flat_map(|e| e.tags.iter().cloned()).collect();
        v.sort_by_key(|t| t.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// Calcula (o reutiliza) la huella de cada volcado; se invalida si cambian tamaño o fecha.
    pub fn ensure_hashes(&mut self) {
        for e in &mut self.entries {
            let Ok(m) = std::fs::metadata(&e.path) else { continue };
            let mt = mtime(&m);
            if e.hash.is_some_and(|(_, sz, t)| sz == m.len() && t == mt) {
                continue;
            }
            if let Ok(b) = std::fs::read(&e.path) {
                e.hash = Some((fnv64(&b), m.len(), mt));
                e.size = m.len();
            }
        }
    }

    /// Grupos de duplicados exactos (misma huella) y de mismo UID con contenido distinto.
    pub fn duplicates(&self) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
        let mut by_hash: std::collections::BTreeMap<u64, Vec<usize>> = Default::default();
        let mut by_uid: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
        for (i, e) in self.entries.iter().enumerate() {
            if let Some((h, _, _)) = e.hash {
                by_hash.entry(h).or_default().push(i);
            }
            if let Some(u) = e.uid.as_deref().filter(|u| !u.is_empty()) {
                by_uid.entry(norm_uid(u)).or_default().push(i);
            }
        }
        let exact: Vec<Vec<usize>> = by_hash.into_values().filter(|v| v.len() > 1).collect();
        let same_uid = by_uid
            .into_values()
            .filter(|v| v.len() > 1)
            .filter(|v| {
                // Solo si hay al menos dos contenidos distintos con ese UID.
                let mut hs: Vec<Option<u64>> = v.iter().map(|&i| self.entries[i].hash.map(|h| h.0)).collect();
                hs.sort();
                hs.dedup();
                hs.len() > 1
            })
            .collect();
        (exact, same_uid)
    }
}

fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// FNV-1a de 64 bits: huella rápida para detectar duplicados (se confirma comparando bytes).
pub fn fnv64(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub const EXTS: [&str; 9] = ["bin", "eml", "json", "nfc", "mct", "dic", "trace", "picopass", "rfid"];
/// Límites del recorrido de carpetas (biblioteca e importación).
pub const MAX_DEPTH: usize = 4;
pub const MAX_FILES: usize = 5000;
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Ficheros de volcado bajo `dir`, recorriendo subcarpetas con límites.
pub fn scan_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for f in rd.flatten() {
            let p = f.path();
            let Ok(ft) = f.file_type() else { continue };
            if ft.is_dir() {
                let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
                if depth < MAX_DEPTH && !hidden {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if EXTS.contains(&ext.as_str()) && f.metadata().is_ok_and(|m| m.len() <= MAX_FILE_BYTES) {
                    out.push(p);
                    if out.len() >= MAX_FILES {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Ficheros que acompañan a otro y no son entradas propias: el `-key.bin`
/// de autopwn y las copias `.eml`/`.json` de un `-dump.bin` que existe.
pub fn is_companion(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let lower = name.to_lowercase();
    if lower.ends_with("-key.bin") {
        return true;
    }
    for ext in [".eml", ".json"] {
        if let Some(stem) = lower.strip_suffix(ext)
            && stem.ends_with("-dump")
        {
            let bin = p.with_file_name(format!("{}.bin", &name[..stem.len()]));
            if bin.exists() {
                return true;
            }
        }
    }
    false
}

/// El volcado y sus ficheros hermanos que existen (otras extensiones y el de claves).
pub fn siblings(p: &Path) -> Vec<PathBuf> {
    let mut v = vec![p.to_path_buf()];
    let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else { return v };
    let base = stem.strip_suffix("-dump").unwrap_or(&stem).to_string();
    let mut cands: Vec<String> = ["bin", "eml", "json"].iter().map(|e| format!("{stem}.{e}")).collect();
    cands.push(format!("{base}-key.bin"));
    for c in cands {
        let q = p.with_file_name(&c);
        // Solo ficheros normales: un enlace simbólico plantado como hermano no
        // se arrastra a la papelera, al renombrado ni al movimiento.
        if q != p && q.symlink_metadata().is_ok_and(|m| m.file_type().is_file()) && !v.contains(&q) {
            v.push(q);
        }
    }
    v
}

/// UID normalizado para comparar: sin espacios, dos puntos ni guiones, en mayúsculas.
pub fn norm_uid(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_hexdigit()).map(|c| c.to_ascii_uppercase()).collect()
}

/// ¿Coincide la entrada con la búsqueda? UID tolerante (formato y parcial),
/// nombre, etiqueta, tipo, etiquetas y nombre de fichero.
pub fn matches(e: &Entry, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let file = e.path.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let nq = norm_uid(&q);
    let hexish = !nq.is_empty() && q.chars().all(|c| c.is_ascii_hexdigit() || " :-".contains(c));
    (hexish && e.uid.as_deref().is_some_and(|u| norm_uid(u).contains(&nq)))
        || e.label.to_lowercase().contains(&q)
        || e.notes.to_lowercase().contains(&q)
        || e.card.to_lowercase().contains(&q)
        || file.contains(&q)
        || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
        || e.location.as_ref().is_some_and(|l| l.place.to_lowercase().contains(&q) || l.address.to_lowercase().contains(&q))
}

/// Tramos (inicio, fin en bytes) de `text` donde aparece `q`, sin distinguir mayúsculas.
pub fn highlight(text: &str, q: &str) -> Vec<(usize, usize)> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return vec![];
    }
    lower.match_indices(&q).map(|(i, m)| (i, i + m.len())).collect()
}

/// Nombre visible: la etiqueta o, si no hay, el nombre del fichero.
pub fn display_name(e: &Entry) -> String {
    if e.label.trim().is_empty() { e.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() } else { e.label.clone() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    #[default]
    Date,
    Name,
    Type,
    Uid,
    Size,
}

impl SortKey {
    pub const ALL: [SortKey; 5] = [SortKey::Date, SortKey::Name, SortKey::Type, SortKey::Uid, SortKey::Size];
    pub fn key(self) -> &'static str {
        match self {
            SortKey::Date => "lib-sort-date",
            SortKey::Name => "lib-sort-name",
            SortKey::Type => "lib-sort-type",
            SortKey::Uid => "lib-sort-uid",
            SortKey::Size => "lib-sort-size",
        }
    }
}

/// Ordena las filas; los favoritos fijados van primero si `pin_favs`.
pub fn sort_rows(entries: &[Entry], rows: &mut [usize], key: SortKey, desc: bool, pin_favs: bool) {
    rows.sort_by(|&a, &b| {
        let (x, y) = (&entries[a], &entries[b]);
        let ord = match key {
            SortKey::Date => x.created.cmp(&y.created),
            SortKey::Name => display_name(x).to_lowercase().cmp(&display_name(y).to_lowercase()),
            SortKey::Type => x.card.to_lowercase().cmp(&y.card.to_lowercase()),
            SortKey::Uid => norm_uid(x.uid.as_deref().unwrap_or("")).cmp(&norm_uid(y.uid.as_deref().unwrap_or(""))),
            SortKey::Size => x.size.cmp(&y.size),
        };
        let ord = if desc { ord.reverse() } else { ord };
        let fav = if pin_favs { y.fav.cmp(&x.fav) } else { std::cmp::Ordering::Equal };
        fav.then(ord).then_with(|| y.created.cmp(&x.created))
    });
}

/// Agrupación por fecha relativa al día local.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateGroup {
    Today,
    Yesterday,
    ThisWeek,
    Earlier,
}

impl DateGroup {
    pub fn key(self) -> &'static str {
        match self {
            DateGroup::Today => "lib-today",
            DateGroup::Yesterday => "lib-day-yesterday",
            DateGroup::ThisWeek => "lib-this-week",
            DateGroup::Earlier => "lib-earlier",
        }
    }
}

/// Día local (días desde 1970) de un instante, con el desfase UTC dado en segundos.
pub fn local_day(secs: u64, offset: i64) -> i64 {
    (secs as i64 + offset).div_euclid(86400)
}

pub fn date_group(secs: u64, now: u64, offset: i64) -> DateGroup {
    let (d, today) = (local_day(secs, offset), local_day(now, offset));
    match today - d {
        i64::MIN..=0 => DateGroup::Today,
        1 => DateGroup::Yesterday,
        2..=6 => DateGroup::ThisWeek,
        _ => DateGroup::Earlier,
    }
}

/// (año, mes, día) de un día civil (días desde 1970).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Fecha para personas: "hace 5 min", "hace 3 h", "ayer 14:30" o "12 dic 2026 14:30".
/// `months` son las abreviaturas del idioma; `words` = (ahora, min, h, ayer).
pub fn human_date(secs: u64, now: u64, offset: i64, months: &[String; 12], words: (&str, &str, &str, &str)) -> String {
    let local = secs as i64 + offset;
    let hm = format!("{:02}:{:02}", local.rem_euclid(86400) / 3600, local.rem_euclid(3600) / 60);
    let age = now.saturating_sub(secs);
    if age < 60 {
        return words.0.to_string();
    }
    if age < 3600 {
        return words.1.replace("{n}", &(age / 60).to_string());
    }
    match date_group(secs, now, offset) {
        DateGroup::Today => words.2.replace("{n}", &(age / 3600).to_string()),
        DateGroup::Yesterday => format!("{} {hm}", words.3),
        _ => {
            let (y, m, d) = civil(local_day(secs, offset));
            format!("{d} {} {y} {hm}", months[(m - 1) as usize])
        }
    }
}

/// Valida un nombre nuevo para un volcado (sin extensión). Devuelve la clave del error.
pub fn validate_name(name: &str) -> Result<String, &'static str> {
    let n = name.trim();
    if n.is_empty() || n == "." || n == ".." {
        return Err("lib-name-empty");
    }
    if n.chars().count() > 120 {
        return Err("lib-name-long");
    }
    if n.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("lib-name-chars");
    }
    if n.ends_with('.') || n.ends_with(' ') {
        return Err("lib-name-end");
    }
    let stem = n.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit() && stem.as_bytes()[3] != b'0');
    if reserved {
        return Err("lib-name-reserved");
    }
    Ok(n.to_string())
}

/// Nombre de fichero seguro a partir de una etiqueta libre (exportación).
pub fn sanitize(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    match validate_name(&s) {
        Ok(v) => v,
        Err(_) if s.is_empty() => "dump".into(),
        Err(_) => format!("_{s}"),
    }
}

/// Primer nombre libre: `base.ext`, `base (2).ext`, `base (3).ext`…
pub fn free_name(dir: &Path, base: &str, ext: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while taken(&p) {
        p = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// ¿Está `p` dentro de `root`? (tras resolver `..` y enlaces).
pub fn confined(p: &Path, root: &Path) -> bool {
    match (p.canonicalize(), root.canonicalize()) {
        (Ok(a), Ok(b)) => a.starts_with(&b) && a != b,
        _ => false,
    }
}

/// Renombra un volcado y sus hermanos: el nombre nuevo sustituye a la raíz
/// común (`X-dump.bin` y `X-key.bin` pasan a `Nuevo-dump.bin` y `Nuevo-key.bin`).
/// Comprueba antes que ningún destino existe. Devuelve (viejo, nuevo) por fichero.
pub fn rename_plan(p: &Path, new_name: &str) -> Result<Vec<(PathBuf, PathBuf)>, &'static str> {
    let new = validate_name(new_name)?;
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).ok_or("lib-name-empty")?;
    let base = stem.strip_suffix("-dump").unwrap_or(&stem).to_string();
    let new_base = new.strip_suffix("-dump").unwrap_or(&new).to_string();
    let mut plan = Vec::new();
    for s in siblings(p) {
        let name = s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let renamed = if let Some(rest) = name.strip_prefix(&base) { format!("{new_base}{rest}") } else { continue };
        plan.push((s.clone(), s.with_file_name(renamed)));
    }
    if plan.iter().all(|(a, b)| a == b) {
        return Err("lib-name-same");
    }
    for (a, b) in &plan {
        // Un cambio solo de mayúsculas es válido si el destino es el mismo
        // fichero (sistema que no distingue); si es otro, no se pisa.
        if a != b && b.symlink_metadata().is_ok() && !same_file(a, b) {
            return Err("lib-name-taken");
        }
    }
    Ok(plan)
}

/// ¿Son `a` y `b` el mismo fichero en disco (sin seguir enlaces)?
#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (a.symlink_metadata(), b.symlink_metadata()) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Lee un fichero de como mucho `MAX_FILE_BYTES`; si es mayor, error sin
/// cargarlo entero en memoria.
pub fn read_capped(p: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(p)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut b)?;
    if b.len() as u64 > MAX_FILE_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too large"));
    }
    Ok(b)
}

/// Aplica un plan de renombrado; si un paso falla, deshace los anteriores.
pub fn apply_moves(plan: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    for (i, (a, b)) in plan.iter().enumerate() {
        if let Err(e) = std::fs::rename(a, b) {
            for (x, y) in plan[..i].iter().rev() {
                let _ = std::fs::rename(y, x);
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Plan para duplicar con sufijo " (copia)" (o el texto dado), con los hermanos.
pub fn duplicate_plan(p: &Path, suffix: &str) -> Vec<(PathBuf, PathBuf)> {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let base = stem.strip_suffix("-dump").unwrap_or(&stem).to_string();
    let mut n = 1;
    loop {
        let tag = if n == 1 { format!(" ({suffix})") } else { format!(" ({suffix} {n})") };
        let new_base = format!("{base}{tag}");
        let plan: Vec<(PathBuf, PathBuf)> = siblings(p)
            .into_iter()
            .filter_map(|s| {
                let name = s.file_name()?.to_string_lossy().to_string();
                let rest = name.strip_prefix(&base)?.to_string();
                Some((s.clone(), s.with_file_name(format!("{new_base}{rest}"))))
            })
            .collect();
        if plan.iter().all(|(_, b)| !b.exists()) {
            return plan;
        }
        n += 1;
    }
}

/// Mueve un volcado y sus hermanos a otra carpeta (sin pisar nada).
pub fn move_plan(p: &Path, dest: &Path) -> Result<Vec<(PathBuf, PathBuf)>, &'static str> {
    let plan: Vec<(PathBuf, PathBuf)> = siblings(p).into_iter().filter_map(|s| Some((s.clone(), dest.join(s.file_name()?)))).collect();
    if plan.iter().any(|(a, b)| a != b && b.exists()) {
        return Err("lib-name-taken");
    }
    Ok(plan)
}

/// Aparta ficheros a una carpeta de espera (para poder deshacer un borrado).
/// Si algo falla, devuelve los ya movidos a su sitio.
pub fn hold(paths: &[PathBuf], hold_dir: &Path) -> std::io::Result<Vec<(PathBuf, PathBuf)>> {
    let mut n = 0;
    let mut slot = hold_dir.join(format!("{}", std::process::id()));
    while slot.exists() {
        n += 1;
        slot = hold_dir.join(format!("{}-{n}", std::process::id()));
    }
    std::fs::create_dir_all(&slot)?;
    let plan: Vec<(PathBuf, PathBuf)> = paths.iter().filter_map(|p| Some((p.clone(), slot.join(p.file_name()?)))).collect();
    apply_moves(&plan)?;
    Ok(plan)
}

/// Deshace `hold`: cada fichero vuelve a su ruta original.
pub fn restore(items: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    let back: Vec<(PathBuf, PathBuf)> = items.iter().map(|(a, b)| (b.clone(), a.clone())).collect();
    apply_moves(&back)?;
    if let Some(dir) = items.first().and_then(|x| x.1.parent()) {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

/// Ficheros a importar desde lo soltado o elegido: carpetas recorridas con
/// límites de profundidad, número y tamaño. Devuelve también lo descartado.
pub fn collect_import(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<(String, &'static str)>) {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for p in paths {
        if p.is_dir() {
            files.extend(scan_files(p));
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            skipped.push((name(p), "lib-import-zip"));
        } else if std::fs::metadata(p).is_ok_and(|m| m.len() > MAX_FILE_BYTES) {
            skipped.push((name(p), "lib-import-big"));
        } else if p.is_file() {
            files.push(p.clone());
        }
        if files.len() >= MAX_FILES {
            files.truncate(MAX_FILES);
            skipped.push((String::new(), "lib-import-cap"));
            break;
        }
    }
    (files, skipped)
}

/// ¿Ya hay en la biblioteca un volcado con exactamente estos bytes?
pub fn find_same(entries: &[Entry], bytes: &[u8]) -> Option<usize> {
    let h = fnv64(bytes);
    entries.iter().position(|e| e.hash.is_some_and(|x| x.0 == h) && std::fs::read(&e.path).is_ok_and(|b| b == bytes))
}

/// Nombre de exportación para una entrada: su etiqueta saneada (o el nombre
/// del fichero), sin repetir ninguno de `used`.
pub fn export_name(e: &Entry, ext: &str, used: &mut std::collections::HashSet<String>) -> String {
    let base = if e.label.trim().is_empty() { e.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "dump".into()) } else { sanitize(&e.label) };
    let mut name = format!("{base}.{ext}");
    let mut n = 2;
    while !used.insert(name.to_lowercase()) {
        name = format!("{base} ({n}).{ext}");
        n += 1;
    }
    name
}

/// Carpetas bajo la de volcados (rutas relativas), con el número de volcados de cada una.
pub fn folder_counts(entries: &[Entry], root: &Path) -> Vec<(PathBuf, usize)> {
    let mut m: std::collections::BTreeMap<PathBuf, usize> = Default::default();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for f in rd.flatten() {
                let p = f.path();
                if f.file_type().is_ok_and(|t| t.is_dir()) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) && depth < MAX_DEPTH {
                    if let Ok(rel) = p.strip_prefix(root) {
                        m.entry(rel.to_path_buf()).or_insert(0);
                    }
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    for e in entries {
        if let Some(parent) = e.path.parent().and_then(|x| x.strip_prefix(root).ok())
            && !parent.as_os_str().is_empty()
        {
            *m.entry(parent.to_path_buf()).or_insert(0) += 1;
        }
    }
    m.into_iter().collect()
}

/// Carpeta (relativa) de una entrada; vacía si está en la raíz.
pub fn folder_of(e: &Entry, root: &Path) -> PathBuf {
    e.path.parent().and_then(|x| x.strip_prefix(root).ok()).map(Path::to_path_buf).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    #[default]
    List,
    Table,
    Grid,
    Kanban,
    Tree,
    Map,
}

/// De dónde salen las columnas del tablero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KanbanBy {
    #[default]
    Status,
    Tag,
    Folder,
}

/// Preferencias de la biblioteca que se recuerdan (en `config.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub view: View,
    pub compact: bool,
    pub sort: SortKey,
    pub desc: bool,
    pub group: GroupBy,
    pub pin_favs: bool,
    /// Tamaño de tesela de la cuadrícula: 0 = S, 1 = M, 2 = L.
    pub tile: u8,
    /// Columnas ocultas de la tabla (por clave).
    pub hidden_cols: Vec<String>,
    /// Columnas del tablero Kanban.
    pub kanban_by: KanbanBy,
    /// Nodos desplegados del árbol (por clave).
    pub tree_open: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { view: View::List, compact: false, sort: SortKey::Date, desc: true, group: GroupBy::None, pin_favs: true, tile: 1, hidden_cols: vec!["source".into(), "folder".into(), "status".into()], kanban_by: KanbanBy::Status, tree_open: Vec::new() }
    }
}

/// Columnas de la tabla: (clave, clave i18n de la cabecera, ¿se puede ocultar?).
pub const COLUMNS: [(&str, &str, bool); 12] = [
    ("fav", "lib-col-fav", false),
    ("name", "lib-col-name", false),
    ("type", "lib-col-type", true),
    ("uid", "col-uid", true),
    ("size", "lib-col-size", true),
    ("date", "col-date", true),
    ("folder", "lib-col-folder", true),
    ("tags", "lib-col-tags", true),
    ("source", "lib-col-source", true),
    ("keys", "lib-col-keys", true),
    ("dup", "lib-col-dup", true),
    ("status", "lib-col-status", true),
];

/// Clave de orden asociada a una columna (para ordenar pulsando la cabecera).
pub fn column_sort(col: &str) -> Option<SortKey> {
    Some(match col {
        "name" => SortKey::Name,
        "type" => SortKey::Type,
        "uid" => SortKey::Uid,
        "size" => SortKey::Size,
        "date" => SortKey::Date,
        _ => return None,
    })
}

/// Agrupar la lista por un criterio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupBy {
    #[default]
    None,
    Date,
    Type,
    Folder,
    Tag,
    Uid,
}

impl GroupBy {
    pub const ALL: [GroupBy; 6] = [GroupBy::None, GroupBy::Date, GroupBy::Type, GroupBy::Folder, GroupBy::Tag, GroupBy::Uid];
    pub fn key(self) -> &'static str {
        match self {
            GroupBy::None => "lib-group-none",
            GroupBy::Date => "lib-group-date",
            GroupBy::Type => "lib-group-type",
            GroupBy::Folder => "lib-group-folder",
            GroupBy::Tag => "lib-group-tag",
            GroupBy::Uid => "lib-group-uid",
        }
    }
}

/// Clave de grupo de una entrada. Las de fecha empiezan por un dígito de
/// orden para que Hoy vaya antes que Ayer; las de tipo, por LF/HF.
pub fn group_keys(e: &Entry, by: GroupBy, root: &Path, now: u64, offset: i64) -> Vec<String> {
    match by {
        GroupBy::None => vec![String::new()],
        GroupBy::Date => vec![format!("{}", date_group(e.created, now, offset) as u8)],
        GroupBy::Type => {
            let band = if is_lf(e) { "LF" } else { "HF" };
            vec![format!("{band} / {}", e.card)]
        }
        GroupBy::Folder => vec![folder_of(e, root).to_string_lossy().to_string()],
        GroupBy::Tag if e.tags.is_empty() => vec![String::new()],
        GroupBy::Tag => e.tags.clone(),
        GroupBy::Uid => vec![e.uid.as_deref().map(norm_uid).unwrap_or_default()],
    }
}

/// ¿Es una tarjeta de baja frecuencia (125/134 kHz)?
pub fn is_lf(e: &Entry) -> bool {
    let c = e.card.to_lowercase();
    matches!(e.kind, Kind::T55xx) || ["lf", "em4", "em410", "hid prox", "t55", "indala", "awid", "fdx", "hitag", "ioprox", "125 khz", "134 khz", ".rfid"].iter().any(|k| c.contains(k))
}

/// Agrupa filas ya ordenadas, conservando el orden dentro de cada grupo.
/// Los grupos se ordenan por su clave (vacía al final).
pub fn group_rows(entries: &[Entry], rows: &[usize], by: GroupBy, root: &Path, now: u64, offset: i64) -> Vec<(String, Vec<usize>)> {
    let mut m: std::collections::BTreeMap<(bool, String), Vec<usize>> = Default::default();
    for &i in rows {
        for k in group_keys(&entries[i], by, root, now, offset) {
            m.entry((k.is_empty(), k)).or_default().push(i);
        }
    }
    m.into_iter().map(|((_, k), v)| (k, v)).collect()
}

/// Columnas de una cuadrícula para un ancho y lado de tesela dados.
pub fn grid_columns(width: f32, tile: f32, gap: f32) -> usize {
    (((width + gap) / (tile + gap)).floor() as usize).max(1)
}

/// Columnas del tablero: (clave, filas). Estado: las cuatro fijas. Etiqueta:
/// todas las etiquetas de la biblioteca y «sin etiqueta» al final (un volcado
/// con varias etiquetas sale en varias). Carpeta: raíz y todas las carpetas.
pub fn kanban_columns(entries: &[Entry], rows: &[usize], by: KanbanBy, root: &Path, tags: &[String], folders: &[PathBuf]) -> Vec<(String, Vec<usize>)> {
    let mut cols: Vec<(String, Vec<usize>)> = match by {
        KanbanBy::Status => Status::ALL.iter().map(|s| (s.id().to_string(), vec![])).collect(),
        KanbanBy::Tag => tags.iter().cloned().chain(std::iter::once(String::new())).map(|k| (k, vec![])).collect(),
        KanbanBy::Folder => std::iter::once(String::new()).chain(folders.iter().map(|f| f.to_string_lossy().to_string())).map(|k| (k, vec![])).collect(),
    };
    for &i in rows {
        let e = &entries[i];
        let keys: Vec<String> = match by {
            KanbanBy::Status => vec![e.status.id().to_string()],
            KanbanBy::Tag if e.tags.is_empty() => vec![String::new()],
            KanbanBy::Tag => e.tags.clone(),
            KanbanBy::Folder => vec![folder_of(e, root).to_string_lossy().to_string()],
        };
        for k in keys {
            match cols.iter_mut().find(|c| if by == KanbanBy::Tag { c.0.eq_ignore_ascii_case(&k) } else { c.0 == k }) {
                Some(c) => c.1.push(i),
                None => cols.push((k, vec![i])),
            }
        }
    }
    cols
}

/// Soltar tarjetas de la columna `from` en la `to`. Estado y etiqueta se
/// cambian aquí (y se fecha la edición); para carpeta devuelve el destino
/// (relativo) y el movimiento lo hace la vista con el traslado seguro.
pub fn kanban_drop(entries: &mut [Entry], paths: &[PathBuf], by: KanbanBy, from: &str, to: &str, now: u64) -> Option<PathBuf> {
    if from == to {
        return None;
    }
    match by {
        KanbanBy::Folder => return Some(PathBuf::from(to)),
        KanbanBy::Status => {
            let st = Status::from_id(to)?;
            for e in entries.iter_mut().filter(|e| paths.contains(&e.path) && e.status != st) {
                e.status = st;
                e.edited = now;
            }
        }
        KanbanBy::Tag => {
            for e in entries.iter_mut().filter(|e| paths.contains(&e.path)) {
                if !from.is_empty() {
                    e.tags.retain(|t| !t.eq_ignore_ascii_case(from));
                }
                if !to.is_empty() && !e.tags.iter().any(|t| t.eq_ignore_ascii_case(to)) {
                    e.tags.push(to.to_string());
                }
            }
        }
    }
    None
}

/// Nodo del árbol Carpeta → tipo → UID → volcado.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeNode {
    /// Clave única (para desplegar y navegar).
    pub key: String,
    /// Texto (vacío = raíz / sin UID).
    pub label: String,
    /// 0 carpeta, 1 tipo, 2 UID, 3 volcado.
    pub level: u8,
    /// Volcados debajo (1 en las hojas).
    pub count: usize,
    /// Fila del volcado (solo hojas).
    pub row: Option<usize>,
    pub children: Vec<TreeNode>,
}

/// Construye el árbol con las filas ya filtradas y ordenadas (el orden se
/// conserva dentro de cada UID; carpetas, tipos y UID van por nombre).
pub fn build_tree(entries: &[Entry], rows: &[usize], root: &Path) -> Vec<TreeNode> {
    use std::collections::BTreeMap;
    type Uids = BTreeMap<(bool, String), Vec<usize>>;
    let mut m: BTreeMap<String, BTreeMap<String, Uids>> = BTreeMap::new();
    for &i in rows {
        let e = &entries[i];
        let f = folder_of(e, root).to_string_lossy().replace('\\', "/");
        let u = e.uid.as_deref().map(norm_uid).unwrap_or_default();
        m.entry(f).or_default().entry(e.card.clone()).or_default().entry((u.is_empty(), u)).or_default().push(i);
    }
    let node = |key: String, label: String, level: u8, children: Vec<TreeNode>| TreeNode { count: children.iter().map(|c| c.count).sum(), key, label, level, row: None, children };
    m.into_iter()
        .map(|(f, types)| {
            let fk = format!("f:{f}");
            let tn = types
                .into_iter()
                .map(|(card, uids)| {
                    let tk = format!("{fk}|t:{card}");
                    let un = uids
                        .into_iter()
                        .map(|((_, u), ix)| {
                            let uk = format!("{tk}|u:{u}");
                            let leaves = ix.iter().map(|&i| TreeNode { key: format!("d:{}", entries[i].path.display()), label: display_name(&entries[i]), level: 3, count: 1, row: Some(i), children: vec![] }).collect();
                            node(uk, u, 2, leaves)
                        })
                        .collect();
                    node(tk, card, 1, un)
                })
                .collect();
            node(fk, f, 0, tn)
        })
        .collect()
}

/// Nodos visibles en orden con los desplegados en `open`.
pub fn flatten_tree<'a>(nodes: &'a [TreeNode], open: &[String], out: &mut Vec<&'a TreeNode>) {
    for n in nodes {
        out.push(n);
        if !n.children.is_empty() && open.contains(&n.key) {
            flatten_tree(&n.children, open, out);
        }
    }
}

/// Filas de todos los volcados bajo un nodo.
pub fn tree_rows(n: &TreeNode, out: &mut Vec<usize>) {
    if let Some(r) = n.row {
        out.push(r);
    }
    for c in &n.children {
        tree_rows(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_and_filters() {
        let dir = std::env::temp_dir().join(format!("pm3-studio-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = crate::mock::mock_dump();
        std::fs::write(dir.join("hf-mf-3AF73501-dump.bin"), d.to_bin()).unwrap();
        std::fs::write(dir.join("keys.dic"), "FFFFFFFFFFFF\n").unwrap();
        std::fs::write(dir.join("junk.bin"), [1u8, 2, 3]).unwrap();
        let mut lib = Library::default();
        assert!(lib.refresh(&dir));
        assert_eq!(lib.entries.len(), 2);
        let mfc = lib.entries.iter().position(|e| e.kind == Kind::MifareClassic).unwrap();
        assert_eq!(lib.entries[mfc].uid.as_deref(), Some("3AF73501"));
        lib.entries[mfc].label = "Portal".into();
        assert!(matches(&lib.entries[mfc], "portal"));
        assert_eq!(lib.entries.iter().filter(|e| matches(e, "3af7")).count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3-studio-libt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn entry(path: &str, card: &str, uid: Option<&str>, created: u64) -> Entry {
        Entry {
            path: PathBuf::from(path),
            kind: Kind::MifareClassic,
            uid: uid.map(Into::into),
            card: card.into(),
            created,
            label: String::new(),
            notes: String::new(),
            fav: false,
            tags: vec![],
            source: Source::Proxmark,
            size: 1024,
            hash: None,
            edited: 0,
            status: Default::default(),
            location: None,
        }
    }

    #[test]
    fn names_are_validated() {
        assert_eq!(validate_name("  Portal casa "), Ok("Portal casa".into()));
        for (bad, why) in [("", "lib-name-empty"), ("a/b", "lib-name-chars"), ("a\\b", "lib-name-chars"), ("x:y", "lib-name-chars"), ("q?", "lib-name-chars"), ("dot.", "lib-name-end"), ("CON", "lib-name-reserved"), ("nul.txt", "lib-name-reserved"), ("com3", "lib-name-reserved"), ("LPT9", "lib-name-reserved")] {
            assert_eq!(validate_name(bad), Err(why), "{bad}");
        }
        assert!(validate_name("COM0").is_ok() && validate_name("console").is_ok());
        assert!(validate_name(&"x".repeat(121)).is_err());
        assert_eq!(sanitize("Portal: casa/1"), "Portal_ casa_1");
        assert_eq!(sanitize("   "), "dump");
        assert_eq!(sanitize("CON"), "_CON");
    }

    #[test]
    fn rename_moves_siblings_and_refuses_collisions() {
        let d = tmp("ren");
        for f in ["hf-mf-AA-dump.bin", "hf-mf-AA-dump.eml", "hf-mf-AA-dump.json", "hf-mf-AA-key.bin", "other.bin"] {
            std::fs::write(d.join(f), [1u8]).unwrap();
        }
        let p = d.join("hf-mf-AA-dump.bin");
        assert_eq!(siblings(&p).len(), 4);
        assert!(is_companion(&d.join("hf-mf-AA-key.bin")) && is_companion(&d.join("hf-mf-AA-dump.eml")));
        assert!(!is_companion(&p));
        std::fs::write(d.join("other-key.bin"), [1u8]).unwrap();
        assert_eq!(rename_plan(&p, "other"), Err("lib-name-taken"));
        let plan = rename_plan(&p, "Portal").unwrap();
        apply_moves(&plan).unwrap();
        for f in ["Portal-dump.bin", "Portal-dump.eml", "Portal-dump.json", "Portal-key.bin"] {
            assert!(d.join(f).exists(), "{f}");
        }
        assert!(!p.exists());
        assert_eq!(rename_plan(&d.join("Portal-dump.bin"), "Portal"), Err("lib-name-same"));
        assert_eq!(rename_plan(&d.join("Portal-dump.bin"), "a|b"), Err("lib-name-chars"));
        // Duplicar: "(copia)" con los hermanos, y numerado si ya existe.
        let dup = duplicate_plan(&d.join("Portal-dump.bin"), "copia");
        assert_eq!(dup.len(), 4);
        assert!(dup.iter().any(|(_, b)| b.ends_with("Portal (copia)-key.bin")));
        for (a, b) in &dup {
            std::fs::copy(a, b).unwrap();
        }
        assert!(duplicate_plan(&d.join("Portal-dump.bin"), "copia").iter().all(|(_, b)| b.to_string_lossy().contains("(copia 2)")));
        // Mover a una subcarpeta.
        let sub = d.join("Casa");
        std::fs::create_dir_all(&sub).unwrap();
        let mv = move_plan(&d.join("Portal-dump.bin"), &sub).unwrap();
        apply_moves(&mv).unwrap();
        assert!(sub.join("Portal-key.bin").exists());
        assert!(confined(&sub.join("Portal-dump.bin"), &d));
        assert!(!confined(&d, &d));
        assert!(!confined(&std::env::temp_dir(), &d));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sort_keys_and_favourites() {
        let mut es = vec![entry("b.bin", "NTAG215", Some("04:AA"), 30), entry("a.bin", "MIFARE Classic 1K", Some("3A F7"), 10), entry("c.bin", "EM4100", None, 20)];
        es[2].size = 5;
        es[0].fav = true;
        let mut rows = vec![0, 1, 2];
        sort_rows(&es, &mut rows, SortKey::Date, true, false);
        assert_eq!(rows, vec![0, 2, 1]);
        sort_rows(&es, &mut rows, SortKey::Name, false, false);
        assert_eq!(rows, vec![1, 0, 2]);
        sort_rows(&es, &mut rows, SortKey::Type, false, false);
        assert_eq!(rows, vec![2, 1, 0]);
        sort_rows(&es, &mut rows, SortKey::Size, false, false);
        assert_eq!(rows[0], 2);
        sort_rows(&es, &mut rows, SortKey::Uid, false, false);
        assert_eq!(rows, vec![2, 0, 1], "UID normalizado: vacío, 04AA, 3AF7");
        sort_rows(&es, &mut rows, SortKey::Date, false, true);
        assert_eq!(rows[0], 0, "favorito fijado arriba");
    }

    #[test]
    fn search_is_forgiving_with_uids() {
        let mut e = entry("C:/d/hf-mf-3AF73501-dump.bin", "MIFARE Classic 1K", Some("3AF73501"), 0);
        e.label = "Portal casa".into();
        e.tags = vec!["oficina".into()];
        for q in ["3af7", "3A:F7:35", "3a-f7 35 01", "F735", "portal", "CASA", "classic", "dump.bin", "ofi", ""] {
            assert!(matches(&e, q), "{q}");
        }
        for q in ["3B", "ntag", "garaje"] {
            assert!(!matches(&e, q), "{q}");
        }
        assert_eq!(highlight("Portal casa", "CASA"), vec![(7, 11)]);
        assert!(highlight("x", "").is_empty());
    }

    #[test]
    fn dates_and_groups() {
        let months: [String; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"].map(String::from);
        let w = ("ahora", "hace {n} min", "hace {n} h", "ayer");
        // 2026-12-17 12:00 UTC; local UTC+1.
        let now = 1_797_508_800;
        assert_eq!(civil(local_day(now, 0)), (2026, 12, 17));
        assert_eq!(human_date(now - 30, now, 3600, &months, w), "ahora");
        assert_eq!(human_date(now - 300, now, 3600, &months, w), "hace 5 min");
        assert_eq!(human_date(now - 3 * 3600, now, 3600, &months, w), "hace 3 h");
        assert_eq!(human_date(now - 86400, now, 3600, &months, w), "ayer 13:00");
        assert_eq!(human_date(now - 5 * 86400, now, 3600, &months, w), "12 dic 2026 13:00");
        assert_eq!(date_group(now - 3600, now, 3600), DateGroup::Today);
        assert_eq!(date_group(now - 86400, now, 3600), DateGroup::Yesterday);
        assert_eq!(date_group(now - 4 * 86400, now, 3600), DateGroup::ThisWeek);
        assert_eq!(date_group(now - 30 * 86400, now, 3600), DateGroup::Earlier);
        // El desfase cambia el día local: 23:30 UTC del 16 es ya el 17 en UTC+1.
        let late = 1_797_463_800; // 2026-12-16 23:30 UTC
        assert_eq!(civil(local_day(late, 0)), (2026, 12, 16));
        assert_eq!(civil(local_day(late, 3600)), (2026, 12, 17));
        assert_eq!(civil(local_day(951_782_400, 0)), (2000, 2, 29), "bisiesto");
    }

    #[test]
    fn grouping_keeps_order_inside_groups() {
        let root = PathBuf::from("/d");
        let now = 1_797_508_800;
        let mut es = vec![entry("/d/a.bin", "MIFARE Classic 1K", Some("AA"), now - 60), entry("/d/Casa/b.bin", "EM4100", Some("aa"), now - 86400), entry("/d/c.bin", "MIFARE Classic 1K", None, now - 40 * 86400)];
        es[0].tags = vec!["casa".into(), "llaves".into()];
        let rows = vec![2, 0, 1];
        let g = group_rows(&es, &rows, GroupBy::Date, &root, now, 0);
        assert_eq!(g.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1], vec![2]]);
        let g = group_rows(&es, &rows, GroupBy::Type, &root, now, 0);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].1, vec![2, 0], "orden conservado dentro del grupo");
        let g = group_rows(&es, &rows, GroupBy::Tag, &root, now, 0);
        assert_eq!(g.last().unwrap().0, "", "sin etiqueta al final");
        assert_eq!(g.len(), 3);
        let g = group_rows(&es, &rows, GroupBy::Uid, &root, now, 0);
        assert_eq!(g[0].1, vec![0, 1], "UID sin distinguir mayúsculas");
        let g = group_rows(&es, &rows, GroupBy::Folder, &root, now, 0);
        assert_eq!(g.len(), 2);
        assert_eq!(group_rows(&es, &rows, GroupBy::None, &root, now, 0)[0].1, rows);
    }

    #[test]
    fn duplicates_and_hash_cache() {
        let d = tmp("dup");
        std::fs::write(d.join("a.bin"), [1u8, 2, 3]).unwrap();
        std::fs::write(d.join("b.bin"), [1u8, 2, 3]).unwrap();
        std::fs::write(d.join("c.bin"), [9u8]).unwrap();
        let mut lib = Library { version: 1, log: vec![], entries: vec![entry("", "x", Some("AA"), 0), entry("", "x", Some("aa"), 0), entry("", "x", Some("AA"), 0)] };
        for (e, f) in lib.entries.iter_mut().zip(["a.bin", "b.bin", "c.bin"]) {
            e.path = d.join(f);
        }
        lib.ensure_hashes();
        let (exact, uid) = lib.duplicates();
        assert_eq!(exact, vec![vec![0, 1]]);
        assert_eq!(uid, vec![vec![0, 1, 2]]);
        // La huella se recalcula si cambia el tamaño.
        let h = lib.entries[2].hash.unwrap();
        std::fs::write(d.join("c.bin"), [9u8, 9]).unwrap();
        lib.ensure_hashes();
        assert_ne!(lib.entries[2].hash.unwrap().0, h.0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn status_is_inferred_and_old_index_migrates() {
        assert_eq!(infer_status(true), Status::NeedKeys);
        assert_eq!(infer_status(false), Status::Analyze);
        let d = tmp("status");
        let full = d.join("full.json");
        let mut partial = crate::mock::mock_dump();
        std::fs::write(&full, partial.to_json()).unwrap();
        partial.unknown[crate::mifare::trailer_of(3)] = [true; 16];
        let part = d.join("part.json");
        std::fs::write(&part, partial.to_json()).unwrap();
        // Al añadir: se infiere.
        assert_eq!(inspect(&part).unwrap().status, Status::NeedKeys);
        assert_eq!(inspect(&full).unwrap().status, Status::Analyze);
        // Índice v1 sin estado: la migración lo rellena y marca v2.
        let esc = |p: &Path| p.to_string_lossy().replace('\\', "\\\\");
        let old = format!(r#"{{"version":1,"entries":[{{"path":"{}","kind":"MifareClassic","uid":"AA","card":"c","created":1,"label":"","notes":""}},{{"path":"{}","kind":"MifareClassic","uid":"BB","card":"c","created":1,"label":"","notes":""}}]}}"#, esc(&full), esc(&part));
        let mut l: Library = serde_json::from_str(&old).unwrap();
        assert!(l.entries.iter().all(|e| e.status == Status::Analyze));
        l.migrate();
        assert_eq!(l.version, INDEX_VERSION);
        assert_eq!((l.entries[0].status, l.entries[1].status), (Status::Analyze, Status::NeedKeys));
        // Un estado elegido a mano sobrevive a cargar de nuevo (ya es v2).
        l.entries[1].status = Status::Cloned;
        let mut back: Library = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        back.migrate();
        assert_eq!(back.entries[1].status, Status::Cloned);
        assert_eq!(Status::ALL.iter().map(|s| Status::from_id(s.id())).collect::<Vec<_>>(), Status::ALL.map(Some));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn kanban_columns_and_drops() {
        let root = Path::new("/r");
        let mut es = vec![entry("/r/a.bin", "X", Some("01"), 3), entry("/r/Of/b.bin", "X", Some("02"), 2), entry("/r/c.bin", "Y", None, 1)];
        es[0].tags = vec!["casa".into(), "trabajo".into()];
        es[1].status = Status::NeedKeys;
        let rows = [0, 1, 2];
        let cols = kanban_columns(&es, &rows, KanbanBy::Status, root, &[], &[]);
        assert_eq!(cols.iter().map(|c| (c.0.as_str(), c.1.len())).collect::<Vec<_>>(), [("analyze", 2), ("needkeys", 1), ("ready", 0), ("cloned", 0)]);
        // Por etiqueta: un volcado con dos etiquetas sale en las dos; sin etiqueta al final.
        let tags = vec!["casa".to_string(), "trabajo".to_string()];
        let cols = kanban_columns(&es, &rows, KanbanBy::Tag, root, &tags, &[]);
        assert_eq!(cols.iter().map(|c| (c.0.as_str(), c.1.clone())).collect::<Vec<_>>(), [("casa", vec![0]), ("trabajo", vec![0]), ("", vec![1, 2])]);
        // Respeta el filtro (solo las filas dadas).
        let cols = kanban_columns(&es, &[1], KanbanBy::Folder, root, &[], &[PathBuf::from("Of")]);
        assert_eq!(cols.iter().map(|c| (c.0.as_str(), c.1.len())).collect::<Vec<_>>(), [("", 0), ("Of", 1)]);
        // Arrastrar a otra columna de estado lo cambia y fecha la edición.
        let ps = vec![PathBuf::from("/r/a.bin"), PathBuf::from("/r/c.bin")];
        assert_eq!(kanban_drop(&mut es, &ps, KanbanBy::Status, "analyze", "ready", 99), None);
        assert_eq!((es[0].status, es[0].edited, es[2].status, es[1].status), (Status::Ready, 99, Status::Ready, Status::NeedKeys));
        // Misma columna o destino desconocido: nada.
        assert_eq!(kanban_drop(&mut es, &ps, KanbanBy::Status, "ready", "ready", 120), None);
        kanban_drop(&mut es, &ps, KanbanBy::Status, "ready", "bogus", 130);
        assert_eq!((es[0].status, es[0].edited), (Status::Ready, 99));
        // Etiqueta: sale de la de origen y entra en la de destino; a «sin etiqueta», solo sale.
        kanban_drop(&mut es, &ps[..1], KanbanBy::Tag, "casa", "garaje", 0);
        assert_eq!(es[0].tags, ["trabajo", "garaje"]);
        kanban_drop(&mut es, &ps[..1], KanbanBy::Tag, "trabajo", "", 0);
        assert_eq!(es[0].tags, ["garaje"]);
        // Carpeta: devuelve el destino para el traslado seguro.
        assert_eq!(kanban_drop(&mut es, &ps, KanbanBy::Folder, "", "Of", 0), Some(PathBuf::from("Of")));
    }

    #[test]
    fn tree_levels_counts_and_filters() {
        let root = Path::new("/r");
        let es = vec![entry("/r/a.bin", "MFC 1K", Some("01 02"), 4), entry("/r/b.bin", "MFC 1K", Some("0102"), 3), entry("/r/c.bin", "MFC 4K", None, 2), entry("/r/Of/d.bin", "MFC 1K", Some("09"), 1)];
        let t = build_tree(&es, &[0, 1, 2, 3], root);
        assert_eq!(t.iter().map(|n| (n.label.as_str(), n.count)).collect::<Vec<_>>(), [("", 3), ("Of", 1)]);
        let types = &t[0].children;
        assert_eq!(types.iter().map(|n| (n.label.as_str(), n.count, n.level)).collect::<Vec<_>>(), [("MFC 1K", 2, 1), ("MFC 4K", 1, 1)]);
        // El UID se normaliza: «01 02» y «0102» van juntos.
        assert_eq!(types[0].children.len(), 1);
        assert_eq!((types[0].children[0].label.as_str(), types[0].children[0].count), ("0102", 2));
        assert_eq!(types[0].children[0].children.iter().map(|n| (n.row, n.level)).collect::<Vec<_>>(), [(Some(0), 3), (Some(1), 3)]);
        assert_eq!(types[1].children[0].label, "");
        // Plegado: solo se ven los nodos desplegados.
        let mut flat = Vec::new();
        flatten_tree(&t, &[], &mut flat);
        assert_eq!(flat.len(), 2);
        let mut flat = Vec::new();
        flatten_tree(&t, &[t[0].key.clone(), types[0].key.clone()], &mut flat);
        assert_eq!(flat.iter().map(|n| n.level).collect::<Vec<_>>(), [0, 1, 2, 1, 0]);
        let mut rs = Vec::new();
        tree_rows(&t[0], &mut rs);
        assert_eq!(rs, [0, 1, 2]);
        // Filtro: solo las filas visibles.
        let t = build_tree(&es, &[3], root);
        assert_eq!((t.len(), t[0].label.as_str(), t[0].count), (1, "Of", 1));
    }

    #[test]
    fn location_index_v3_migration_and_round_trip() {
        // Índice v2 (sin ubicación): carga, migra a v3 y no escribe el campo.
        let v2 = r#"{"version":2,"entries":[{"path":"x.bin","kind":"Other","uid":null,"card":"c","created":1,"label":"L","notes":"","status":"Ready"}]}"#;
        let mut l: Library = serde_json::from_str(v2).unwrap();
        assert!(l.entries[0].location.is_none());
        l.migrate();
        assert_eq!((l.version, l.entries[0].status), (3, Status::Ready));
        assert!(!serde_json::to_string(&l).unwrap().contains("location"));
        // Ida y vuelta con lugar, dirección y coordenadas.
        l.entries[0].location = Location::new("  Oficina\n", "Carrer Major 1, Terrassa", Some((41.5633, 2.0089)));
        let back: Library = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        let loc = back.entries[0].location.clone().unwrap();
        assert_eq!((loc.place.as_str(), loc.address.as_str(), loc.coords), ("Oficina", "Carrer Major 1, Terrassa", Some((41.5633, 2.0089))));
        // Solo el lugar: sin dirección ni coordenadas en el JSON.
        l.entries[0].location = Location::new("Garaje", "", None);
        let js = serde_json::to_string(&l).unwrap();
        assert!(js.contains(r#""location":{"place":"Garaje"}"#), "{js}");
        // Un índice editado a mano con coordenadas imposibles o vacío se limpia al cargar.
        let bad = r#"{"version":3,"entries":[{"path":"a","kind":"Other","uid":null,"card":"c","created":1,"label":"","notes":"","location":{"place":"X","coords":[123.0,2.0]}},{"path":"b","kind":"Other","uid":null,"card":"c","created":1,"label":"","notes":"","location":{"place":"  "}}]}"#;
        let mut l: Library = serde_json::from_str(bad).unwrap();
        l.migrate();
        assert_eq!(l.entries[0].location, Some(Location { place: "X".into(), address: String::new(), coords: None }));
        assert_eq!(l.entries[1].location, None);
        // Recortes y coordenadas escritas a mano.
        assert_eq!(Location::new(&"a".repeat(500), "", None).unwrap().place.chars().count(), PLACE_MAX);
        assert_eq!(Location::new("", "", Some((f64::NAN, 1.0))), None);
        assert_eq!(parse_coords("41.5633, 2.0089"), Some((41.5633, 2.0089)));
        assert_eq!(parse_coords("41.5;-3"), Some((41.5, -3.0)));
        assert_eq!(parse_coords("91, 0"), None);
        assert_eq!(parse_coords("1, 2, 3"), None);
        assert_eq!(parse_coords("abc"), None);
    }

    #[test]
    fn map_places_group_and_filter() {
        let mut es = vec![entry("/r/a", "X", None, 1), entry("/r/b", "X", None, 2), entry("/r/c", "X", None, 3), entry("/r/d", "X", None, 4), entry("/r/e", "X", None, 5)];
        es[0].location = Location::new("Oficina", "", Some((41.56, 2.01)));
        es[1].location = Location::new("oficina", "", Some((41.560001, 2.010001)));
        es[2].location = Location::new("Garaje", "Calle Falsa 123", None);
        es[3].location = Location::new("", "Calle Falsa 123", None);
        let (on, off, none) = map_places(&es, &[0, 1, 2, 3, 4]);
        assert_eq!(on.len(), 1);
        assert_eq!((on[0].title.as_str(), on[0].rows.clone()), ("Oficina", vec![0, 1]));
        assert_eq!(off.iter().map(|p| (p.title.as_str(), p.rows.len())).collect::<Vec<_>>(), [("Calle Falsa 123", 1), ("Garaje", 1)]);
        assert_eq!(none, 1);
        // Solo las filas visibles (búsqueda y filtros).
        let (on, off, none) = map_places(&es, &[1, 4]);
        assert_eq!((on[0].rows.clone(), off.len(), none), (vec![1], 0, 1));
        // La búsqueda encuentra el lugar y la dirección.
        assert!(matches(&es[2], "garaje") && matches(&es[3], "falsa") && !matches(&es[4], "garaje"));
        let k = known_places(&es);
        assert_eq!(k.iter().map(|l| l.place.as_str()).collect::<Vec<_>>(), ["Garaje", "Oficina"]);
    }

    #[test]
    fn old_index_migrates() {
        let old = r#"{"entries":[{"path":"x.bin","kind":"MifareClassic","uid":"AA","card":"c","created":1,"label":"L","notes":""}]}"#;
        let mut l: Library = serde_json::from_str(old).unwrap();
        assert_eq!(l.version, 0);
        l.migrate();
        assert_eq!(l.version, INDEX_VERSION);
        assert!(!l.entries[0].fav && l.entries[0].tags.is_empty() && l.entries[0].source == Source::Proxmark);
        assert_eq!(l.entries[0].label, "L");
    }

    #[test]
    fn prefs_and_columns_persist() {
        let mut p = Prefs::default();
        assert!(p.hidden_cols.contains(&"source".to_string()));
        p.hidden_cols.retain(|c| c != "source");
        p.hidden_cols.push("size".into());
        p.view = View::Table;
        p.sort = SortKey::Uid;
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        let old: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Prefs::default());
        assert_eq!(column_sort("uid"), Some(SortKey::Uid));
        assert_eq!(column_sort("tags"), None);
        assert!(COLUMNS.iter().filter(|c| !c.2).all(|c| ["fav", "name"].contains(&c.0)));
    }

    #[test]
    fn grid_math() {
        assert_eq!(grid_columns(1000.0, 180.0, 12.0), 5);
        assert_eq!(grid_columns(100.0, 180.0, 12.0), 1);
    }

    #[test]
    fn scan_respects_limits_and_companions() {
        let d = tmp("scan");
        std::fs::create_dir_all(d.join("Casa/Sub")).unwrap();
        std::fs::create_dir_all(d.join(".trash-pending")).unwrap();
        let dump = crate::mock::mock_dump().to_bin();
        std::fs::write(d.join("Casa/hf-mf-3AF73501-dump.bin"), &dump).unwrap();
        std::fs::write(d.join("Casa/hf-mf-3AF73501-key.bin"), [0u8; 12]).unwrap();
        std::fs::write(d.join(".trash-pending/x.bin"), &dump).unwrap();
        std::fs::write(d.join("big.bin"), vec![0u8; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let mut lib = Library::default();
        lib.refresh(&d);
        assert_eq!(lib.entries.len(), 1, "{:?}", lib.entries.iter().map(|e| &e.path).collect::<Vec<_>>());
        assert_eq!(folder_of(&lib.entries[0], &d), PathBuf::from("Casa"));
        let fc = folder_counts(&lib.entries, &d);
        assert!(fc.contains(&(PathBuf::from("Casa"), 1)));
        assert!(fc.iter().any(|(p, n)| p.ends_with("Sub") && *n == 0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn delete_can_be_undone() {
        let d = tmp("hold");
        std::fs::write(d.join("x-dump.bin"), [1u8]).unwrap();
        std::fs::write(d.join("x-key.bin"), [2u8]).unwrap();
        let items = hold(&siblings(&d.join("x-dump.bin")), &d.join(".trash-pending")).unwrap();
        assert_eq!(items.len(), 2);
        assert!(!d.join("x-dump.bin").exists() && !d.join("x-key.bin").exists());
        restore(&items).unwrap();
        assert!(d.join("x-dump.bin").exists() && d.join("x-key.bin").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn import_collects_with_limits_and_dedupes() {
        let d = tmp("imp");
        std::fs::create_dir_all(d.join("in/sub")).unwrap();
        std::fs::write(d.join("in/a.bin"), [1u8]).unwrap();
        std::fs::write(d.join("in/sub/b.eml"), "00").unwrap();
        std::fs::write(d.join("in/readme.txt"), "x").unwrap();
        std::fs::write(d.join("x.zip"), "PK").unwrap();
        let (files, skipped) = collect_import(&[d.join("in"), d.join("x.zip")]);
        assert_eq!(files.len(), 2);
        assert_eq!(skipped, vec![("x.zip".to_string(), "lib-import-zip")]);
        let mut e = entry("", "x", None, 0);
        e.path = d.join("in/a.bin");
        e.hash = Some((fnv64(&[1u8]), 1, 0));
        assert_eq!(find_same(&[e.clone()], &[1u8]), Some(0));
        assert_eq!(find_same(&[e], &[2u8]), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn export_names_from_labels() {
        let mut used = std::collections::HashSet::new();
        let mut a = entry("/d/hf-mf-AA-dump.bin", "x", None, 0);
        assert_eq!(export_name(&a, "nfc", &mut used), "hf-mf-AA-dump.nfc");
        a.label = "Portal: casa".into();
        assert_eq!(export_name(&a, "nfc", &mut used), "Portal_ casa.nfc");
        assert_eq!(export_name(&a, "nfc", &mut used), "Portal_ casa (2).nfc");
    }

    #[test]
    #[cfg(unix)]
    fn sec_siblings_skip_symlinks() {
        let d = tmp("symsib");
        let outside = tmp("symsib-out").join("secret.json");
        std::fs::write(&outside, b"x").unwrap();
        let p = d.join("hf-mf-AA-dump.bin");
        std::fs::write(&p, [1u8]).unwrap();
        std::fs::write(d.join("hf-mf-AA-dump.eml"), [1u8]).unwrap();
        std::os::unix::fs::symlink(&outside, d.join("hf-mf-AA-dump.json")).unwrap();
        let v = siblings(&p);
        assert_eq!(v.len(), 2);
        assert!(!v.iter().any(|q| q.ends_with("hf-mf-AA-dump.json")));
        // Tampoco se renombra (ni se pisa) el enlace.
        assert!(rename_plan(&p, "X").unwrap().iter().all(|(a, _)| !a.ends_with("hf-mf-AA-dump.json")));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(outside.parent().unwrap());
    }

    #[test]
    fn sec_rename_case_only_does_not_overwrite_other_file() {
        let d = tmp("case");
        let a = d.join("card-dump.bin");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(d.join("CARD-dump.bin"), b"B").unwrap();
        let distinct = std::fs::read(&a).unwrap() == b"a";
        let r = rename_plan(&a, "CARD");
        if distinct {
            // Sistema que distingue mayúsculas: son dos ficheros, no se pisa.
            assert_eq!(r, Err("lib-name-taken"));
        } else {
            // No distingue: es el mismo fichero y el cambio de mayúsculas vale.
            assert!(r.is_ok());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sec_library_save_is_atomic() {
        let d = tmp("save");
        let idx = d.join("library.json");
        std::fs::write(&idx, b"old").unwrap();
        let mut l = Library::default();
        l.entries.push(inspect_or_default(&d));
        l.save_to(&idx).unwrap();
        let back: Library = serde_json::from_str(&std::fs::read_to_string(&idx).unwrap()).unwrap();
        assert_eq!(back.entries.len(), 1);
        // Sin restos del temporal.
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn inspect_or_default(d: &Path) -> Entry {
        let p = d.join("hf-mf-3AF73501-dump.bin");
        std::fs::write(&p, crate::mock::mock_dump().to_bin()).unwrap();
        let e = inspect(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        e
    }

    #[test]
    fn sec_read_capped_refuses_big_files() {
        let d = tmp("cap");
        std::fs::write(d.join("ok.bin"), [7u8; 16]).unwrap();
        std::fs::write(d.join("big.bin"), vec![0u8; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        assert_eq!(read_capped(&d.join("ok.bin")).unwrap(), [7u8; 16]);
        assert!(read_capped(&d.join("big.bin")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
