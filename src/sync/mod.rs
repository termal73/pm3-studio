//! Sincronización en dos sentidos de la biblioteca (árbol de volcados + índice)
//! con una carpeta (recurso SMB o ruta montada) o un servidor WebDAV.
//!
//! El destino guarda `dumps/…` y `library.json` (índice con rutas relativas).
//! El estado del último sincronizado (huella, tamaño y fecha por fichero) vive
//! en la carpeta de datos, uno por destino, y decide quién cambió:
//! - cambio en un lado: se copia al otro;
//! - borrado en un lado: el otro lo manda a la papelera (nunca se borra del todo);
//! - cambio en los dos: se guardan los dos; la versión remota pasa a
//!   «nombre (conflicto AAAA-MM-DD)» en ambos lados.
//!
//! Escrituras atómicas (temporal + renombrado), rutas confinadas en los dos
//! lados, topes de tamaño y de número de ficheros.

pub mod crypt;
pub mod dsm;
pub mod webdav;

use crate::backup::{self as bk, Paths};
use crate::library::{Entry, Library};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Prefijo de las rutas del árbol de volcados en el destino.
pub const DUMPS: &str = "dumps/";
/// Índice en el destino.
pub const INDEX: &str = "library.json";
/// Papelera del destino (las carpetas con punto no se sincronizan).
pub const REMOTE_TRASH: &str = ".pm3-trash";
/// Tope por fichero y de número de ficheros (los mismos que las copias).
pub const MAX_FILE_BYTES: u64 = bk::MAX_ENTRY_BYTES;
pub const MAX_FILES: usize = bk::MAX_FILES;
/// Más borrados que esto en una sincronización automática piden confirmación.
pub const AUTO_MAX_DELETES: usize = 5;
const STATE_VERSION: u32 = 1;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// No se pudo conectar (DNS, red, TLS, tiempo agotado).
    Net(String),
    /// 401/403.
    Auth,
    /// Otra respuesta HTTP inesperada.
    Http(u16),
    /// Respuesta mal formada o demasiado grande.
    BadResponse,
    UnsafePath(String),
    TooBig(String),
    NotConfigured,
    NeedPassword,
    /// Cifrado activado sin frase de paso guardada en el sistema.
    NeedPassphrase,
    /// La frase de paso no abre la clave del destino.
    BadPassphrase,
    /// El destino tiene ficheros cifrados pero no su clave.
    CryptKeyMissing,
    /// Un fichero cifrado (o la clave) no se pudo descifrar: dañado o de otra clave.
    CryptDamaged(String),
    /// Cifrado desactivado y el destino está cifrado.
    RemoteEncrypted,
    /// El índice del destino no se puede leer (dañado o de una versión más nueva).
    BadIndex,
}

impl Error {
    pub fn key(&self) -> &'static str {
        match self {
            Error::Io(_) => "sy-err-io",
            Error::Net(_) => "sy-err-net",
            Error::Auth => "sy-err-auth",
            Error::Http(_) => "sy-err-http",
            Error::BadResponse => "sy-err-bad",
            Error::UnsafePath(_) => "sy-err-path",
            Error::TooBig(_) => "sy-err-big",
            Error::NotConfigured => "sy-err-config",
            Error::NeedPassword => "sy-err-needpass",
            Error::NeedPassphrase => "sy-err-needphrase",
            Error::BadPassphrase => "sy-err-badphrase",
            Error::CryptKeyMissing => "sy-err-nokey",
            Error::CryptDamaged(_) => "sy-err-damaged",
            Error::RemoteEncrypted => "sy-err-remote-enc",
            Error::BadIndex => "sy-err-index",
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Fichero visto en el destino. `stamp` cambia cuando cambia el contenido
/// (ETag o fecha de WebDAV; fecha en nanosegundos en una carpeta).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub rel: String,
    pub size: u64,
    pub stamp: String,
}

/// Un destino. `rel` siempre llega validado con `bk::safe_rel`.
pub trait Remote {
    /// Todos los ficheros (sin carpetas ni nombres con punto), con tope.
    fn list(&mut self) -> Result<Vec<RemoteFile>, Error>;
    fn get(&mut self, rel: &str) -> Result<Vec<u8>, Error>;
    /// Escritura atómica: temporal y renombrado.
    fn put(&mut self, rel: &str, data: &[u8]) -> Result<(), Error>;
    /// Renombra sin pisar (el destino no existe).
    fn rename(&mut self, from: &str, to: &str) -> Result<(), Error>;
    /// Aparta a `.pm3-trash/<sello>/rel`.
    fn trash(&mut self, rel: &str, stamp: &str) -> Result<(), Error>;
    /// Comprueba que se puede leer y escribir.
    fn test(&mut self) -> Result<(), Error>;
    /// ¿Cifra lo que guarda? (ver [`crypt`]).
    fn encrypted(&self) -> bool {
        false
    }
    /// Borra un fichero (sin papelera). Solo para originales en claro ya
    /// cifrados y para limpiar una subida que no llegó a compartirse.
    fn delete(&mut self, rel: &str) -> Result<(), Error> {
        Err(Error::UnsafePath(rel.to_string()))
    }
    /// Crea `rel` solo si no existe. `Ok(false)`: ya existía (no se toca).
    fn put_new(&mut self, rel: &str, _data: &[u8]) -> Result<bool, Error> {
        Err(Error::UnsafePath(rel.to_string()))
    }
    /// Ficheros en claro que se conocen del último sincronizado (ruta, tamaño,
    /// sello): con el destino ya cifrado, son los únicos en claro que se aceptan.
    fn trust_plain(&mut self, _known: BTreeSet<(String, u64, String)>) {}
    /// Ficheros en claro rechazados en el último listado (destino ya cifrado).
    fn foreign(&self) -> Vec<String> {
        Vec::new()
    }
    /// Destino cifrado con ficheros en claro de antes: los cifra, comprueba la
    /// copia cifrada y borra el original. Solo se llama cuando la sincronización
    /// se aplica. Devuelve cuántos originales en claro se borraron.
    fn migrate(&mut self) -> Result<usize, Error> {
        Ok(0)
    }
}

fn check_rel(rel: &str) -> Result<PathBuf, Error> {
    bk::safe_rel(rel).map_err(|_| Error::UnsafePath(rel.to_string()))
}

/// ¿Está la ruta (o su primer antecesor que existe) dentro de `root`?
fn confined(target: &Path, root: &Path) -> bool {
    let Ok(root) = root.canonicalize() else { return false };
    let mut cur = Some(target);
    while let Some(p) = cur {
        if p.exists() {
            return p.canonicalize().is_ok_and(|c| c.starts_with(&root));
        }
        cur = p.parent();
    }
    false
}

/// Ruta local segura bajo `root` para `rel`.
fn local_path(root: &Path, rel: &str) -> Result<PathBuf, Error> {
    let p = root.join(check_rel(rel)?);
    if !confined(&p, root) {
        return Err(Error::UnsafePath(rel.to_string()));
    }
    Ok(p)
}

/// Sufijo único para temporales: proceso, hora y contador (no se reutiliza
/// un nombre que otro pudiera haber dejado preparado en el destino).
pub(crate) fn tmp_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{nanos:x}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// Crea un fichero nuevo; nunca abre uno que ya exista (ni sigue un enlace simbólico).
fn create_new(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(p)
}

/// Escribe en un temporal oculto junto al destino y renombra.
fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = p.parent().ok_or_else(|| std::io::Error::other("no parent"))?;
    std::fs::create_dir_all(dir)?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    write_via(&dir.join(format!(".{name}.pm3sync-{}", tmp_suffix())), p, data)
}

/// Escribe `data` en `tmp` (que debe no existir) y lo renombra a `p`.
fn write_via(tmp: &Path, p: &Path, data: &[u8]) -> std::io::Result<()> {
    // Si el temporal ya existe no es nuestro: ni se escribe ni se borra.
    let f = create_new(tmp)?;
    let res = (|| {
        use std::io::Write;
        let mut f = f;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(tmp, p)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    res
}

fn read_capped(p: &Path, rel: &str) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(p)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::TooBig(rel.to_string()));
    }
    Ok(buf)
}

fn mtime_nanos(m: &std::fs::Metadata) -> u128 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

/// Destino carpeta: recurso SMB (`\\nas\share\pm3-studio`) o ruta montada.
pub struct Folder {
    pub root: PathBuf,
}

impl Remote for Folder {
    fn list(&mut self) -> Result<Vec<RemoteFile>, Error> {
        if !self.root.is_dir() {
            return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "sync folder unreachable")));
        }
        let mut out = Vec::new();
        let mut stack = vec![(self.root.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            for e in std::fs::read_dir(&dir)?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let Ok(ft) = e.file_type() else { continue };
                if name.starts_with('.') || ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() && depth <= crate::library::MAX_DEPTH {
                    stack.push((e.path(), depth + 1));
                } else if ft.is_file() {
                    let Some(rel) = bk::rel_name(&e.path(), &self.root) else { continue };
                    if check_rel(&rel).is_err() {
                        continue;
                    }
                    let m = e.metadata()?;
                    out.push(RemoteFile { rel, size: m.len(), stamp: mtime_nanos(&m).to_string() });
                    if out.len() > MAX_FILES + 1 {
                        return Err(Error::TooBig(self.root.display().to_string()));
                    }
                }
            }
        }
        Ok(out)
    }
    fn get(&mut self, rel: &str) -> Result<Vec<u8>, Error> {
        read_capped(&local_path(&self.root, rel)?, rel)
    }
    fn put(&mut self, rel: &str, data: &[u8]) -> Result<(), Error> {
        Ok(write_atomic(&local_path(&self.root, rel)?, data)?)
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let (a, b) = (local_path(&self.root, from)?, local_path(&self.root, to)?);
        if b.exists() {
            return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::AlreadyExists, to.to_string())));
        }
        Ok(std::fs::rename(a, b)?)
    }
    fn trash(&mut self, rel: &str, stamp: &str) -> Result<(), Error> {
        let a = local_path(&self.root, rel)?;
        let b = self.root.join(REMOTE_TRASH).join(stamp).join(check_rel(rel)?);
        std::fs::create_dir_all(b.parent().unwrap_or(&self.root))?;
        Ok(std::fs::rename(a, b)?)
    }
    fn delete(&mut self, rel: &str) -> Result<(), Error> {
        Ok(std::fs::remove_file(local_path(&self.root, rel)?)?)
    }
    fn put_new(&mut self, rel: &str, data: &[u8]) -> Result<bool, Error> {
        let p = local_path(&self.root, rel)?;
        std::fs::create_dir_all(p.parent().unwrap_or(&self.root))?;
        let mut f = match create_new(&p) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let res = std::io::Write::write_all(&mut f, data).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = res {
            let _ = std::fs::remove_file(&p);
            return Err(e.into());
        }
        Ok(true)
    }
    fn test(&mut self) -> Result<(), Error> {
        self.list()?;
        let p = self.root.join(format!(".pm3-studio-test-{}", tmp_suffix()));
        let mut f = create_new(&p)?;
        let res = std::io::Write::write_all(&mut f, b"ok");
        drop(f);
        std::fs::remove_file(&p)?;
        Ok(res?)
    }
}

/// Dónde van los ficheros locales que se borraron en el otro lado.
#[derive(Clone, Debug)]
pub enum Trash {
    /// Papelera del sistema (la de la app).
    Os,
    /// Una carpeta (pruebas).
    #[cfg_attr(not(test), allow(dead_code))]
    Dir(PathBuf),
}

impl Trash {
    fn send(&self, p: &Path, rel: &str, stamp: &str) -> Result<(), Error> {
        match self {
            Trash::Os => crate::platform::to_trash(&[p.to_path_buf()]).map_err(|e| Error::Io(std::io::Error::other(e))),
            Trash::Dir(d) => {
                let to = d.join(stamp).join(check_rel(rel)?);
                std::fs::create_dir_all(to.parent().unwrap_or(d))?;
                Ok(std::fs::rename(p, to)?)
            }
        }
    }
}

/// Lo que se recordó de cada fichero en la última sincronización correcta.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileState {
    pub hash: String,
    pub size: u64,
    /// Fecha local (ns) con que se calculó la huella.
    pub mtime: String,
    /// Sello remoto.
    pub stamp: String,
}

/// Datos editables de una entrada del índice, tal como quedaron al sincronizar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub label: String,
    pub notes: String,
    pub fav: bool,
    pub edited: u64,
    /// Estado de trabajo (ausente en instantáneas anteriores a 0.4: no cuenta como cambio).
    #[serde(default)]
    pub status: Option<crate::library::Status>,
}

impl Meta {
    fn of(e: &Entry, edited: u64) -> Meta {
        Meta { label: e.label.clone(), notes: e.notes.clone(), fav: e.fav, edited, status: Some(e.status) }
    }
    fn same(&self, e: &Entry) -> bool {
        self.label == e.label && self.notes == e.notes && self.fav == e.fav && self.status.is_none_or(|s| s == e.status)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: u32,
    pub files: BTreeMap<String, FileState>,
    pub meta: BTreeMap<String, Meta>,
    pub last: u64,
}

impl State {
    pub fn load(p: &Path) -> State {
        std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save(&mut self, p: &Path) -> std::io::Result<()> {
        self.version = STATE_VERSION;
        write_atomic(p, &serde_json::to_vec(self).map_err(std::io::Error::other)?)
    }
}

/// Fichero local con su huella.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalFile {
    pub size: u64,
    pub mtime: String,
    pub hash: String,
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// Recorre el árbol de volcados; reutiliza la huella del estado si no cambió
/// ni tamaño ni fecha. Devuelve también si se llegó al tope.
pub fn scan_local(root: &Path, state: &State) -> Result<(BTreeMap<String, LocalFile>, bool), Error> {
    let (files, _, truncated) = bk::walk(root);
    let mut out = BTreeMap::new();
    for p in files {
        let Some(r) = bk::rel_name(&p, root) else { continue };
        let rel = format!("{DUMPS}{r}");
        if check_rel(&rel).is_err() {
            continue;
        }
        let m = std::fs::metadata(&p)?;
        let mtime = mtime_nanos(&m).to_string();
        let hash = match state.files.get(&rel) {
            Some(s) if s.size == m.len() && s.mtime == mtime => s.hash.clone(),
            _ => sha(&read_capped(&p, &rel)?),
        };
        out.insert(rel, LocalFile { size: m.len(), mtime, hash });
    }
    Ok((out, truncated))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Upload(String),
    Download(String),
    /// Presente en los dos lados con cambios en los dos (o sin estado):
    /// se compara el contenido; si difiere, conflicto.
    Verify(String),
    TrashLocal(String),
    TrashRemote(String),
    /// Ya no está en ningún lado: se olvida del estado.
    Forget(String),
}

/// Resumen para la vista previa: «Se subirán 5, se bajarán 2, 1 conflicto, 0 borrados».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub up: usize,
    pub down: usize,
    /// Conflictos probables (cambiado en los dos lados con distinto tamaño).
    pub conflicts: usize,
    /// Ficheros a comprobar (pueden acabar en conflicto).
    pub verify: usize,
    pub deletes: usize,
}

/// Decide qué hacer con cada ruta. Función pura: el corazón de la sincronización.
pub fn plan(local: &BTreeMap<String, LocalFile>, remote: &BTreeMap<String, RemoteFile>, state: &State) -> Vec<Action> {
    let keys: BTreeSet<&String> = local.keys().chain(remote.keys()).chain(state.files.keys().filter(|k| k.starts_with(DUMPS))).collect();
    let mut out = Vec::new();
    for k in keys {
        let s = state.files.get(k);
        let lchg = |l: &LocalFile| s.is_none_or(|s| s.hash != l.hash);
        let rchg = |r: &RemoteFile| s.is_none_or(|s| s.stamp != r.stamp || s.size != r.size);
        let a = match (local.get(k), remote.get(k), s) {
            (Some(l), Some(r), _) => match (lchg(l), rchg(r)) {
                (false, false) => continue,
                (true, false) => Action::Upload(k.clone()),
                (false, true) => Action::Download(k.clone()),
                (true, true) => Action::Verify(k.clone()),
            },
            (Some(_), None, None) => Action::Upload(k.clone()),
            // Editado aquí y borrado allí: gana la edición.
            (Some(l), None, Some(_)) => if lchg(l) { Action::Upload(k.clone()) } else { Action::TrashLocal(k.clone()) },
            (None, Some(_), None) => Action::Download(k.clone()),
            (None, Some(r), Some(_)) => if rchg(r) { Action::Download(k.clone()) } else { Action::TrashRemote(k.clone()) },
            (None, None, _) => Action::Forget(k.clone()),
        };
        out.push(a);
    }
    out
}

pub fn summarize(actions: &[Action], local: &BTreeMap<String, LocalFile>, remote: &BTreeMap<String, RemoteFile>) -> Summary {
    let mut s = Summary::default();
    for a in actions {
        match a {
            Action::Upload(_) => s.up += 1,
            Action::Download(_) => s.down += 1,
            Action::Verify(k) => {
                if local.get(k).map(|l| l.size) != remote.get(k).map(|r| r.size) {
                    s.conflicts += 1
                } else {
                    s.verify += 1
                }
            }
            Action::TrashLocal(_) | Action::TrashRemote(_) => s.deletes += 1,
            Action::Forget(_) => {}
        }
    }
    s
}

/// `a/X-dump.bin` → `a/X (conflicto 2026-12-17)-dump.bin`: el sufijo va
/// antes de `-dump`/`-key` para que los hermanos sigan juntos.
pub fn conflict_name(rel: &str, date: &str, n: usize) -> String {
    let (dir, file) = rel.rsplit_once('/').map_or(("", rel), |(d, f)| (d, f));
    let (stem, ext) = file.rsplit_once('.').map_or((file, ""), |(s, e)| (s, e));
    // Comparación byte a byte solo en ASCII: `to_lowercase` cambia longitudes
    // (p. ej. «\u{212A}» → «k») y el corte caería dentro de un carácter.
    let ends = |t: &str| stem.len() >= t.len() && stem.is_char_boundary(stem.len() - t.len()) && stem.as_bytes()[stem.len() - t.len()..].eq_ignore_ascii_case(t.as_bytes());
    let cut = ["-dump", "-key"].iter().find(|t| ends(t)).map_or(stem.len(), |t| stem.len() - t.len());
    let word = crate::tr!("sy-conflict-word");
    let tag = if n > 1 { format!(" ({word} {date} {n})") } else { format!(" ({word} {date})") };
    let name = format!("{}{tag}{}{}{ext}", &stem[..cut], &stem[cut..], if ext.is_empty() { "" } else { "." });
    if dir.is_empty() { name } else { format!("{dir}/{name}") }
}

/// Fusiona dos índices con rutas relativas. Etiquetas: unión. Nombre, notas,
/// favorito y estado: el lado que cambió desde la última vez; si cambiaron los dos,
/// el más reciente (`edited`). Actividad: unión por (hora, suceso, nombre) con tope.
pub fn merge_index(local: &Library, remote: &Library, snap: &BTreeMap<String, Meta>, now: u64) -> (Library, BTreeMap<String, Meta>) {
    let key = |e: &Entry| e.path.to_string_lossy().replace('\\', "/");
    let rmap: BTreeMap<String, &Entry> = remote.entries.iter().map(|e| (key(e), e)).collect();
    let mut out = Library { version: crate::library::INDEX_VERSION, entries: Vec::new(), log: Vec::new() };
    let mut meta = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for l in &local.entries {
        let k = key(l);
        if !seen.insert(k.clone()) {
            continue;
        }
        let mut e = l.clone();
        let base = snap.get(&k);
        let base_ed = base.map_or(0, |b| b.edited);
        let lchg = base.is_none_or(|b| !b.same(l));
        // Sin sello de la interfaz: el cambio se fecha al sincronizar.
        let l_ed = if lchg && base.is_some() && l.edited <= base_ed { now } else { l.edited };
        e.edited = l_ed;
        if let Some(r) = rmap.get(&k) {
            let rchg = base.is_none_or(|b| !b.same(r));
            let blank = l.label.is_empty() && l.notes.is_empty() && !l.fav;
            let take_remote = match (lchg, rchg) {
                (_, false) => false,
                (false, true) => true,
                (true, true) if base.is_none() && blank => true,
                (true, true) => r.edited > l_ed,
            };
            if take_remote {
                e.label = r.label.clone();
                e.notes = r.notes.clone();
                e.fav = r.fav;
                e.status = r.status;
                e.edited = r.edited;
            }
            for t in &r.tags {
                if !e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    e.tags.push(t.clone());
                }
            }
        }
        meta.insert(k, Meta::of(&e, e.edited));
        out.entries.push(e);
    }
    for r in &remote.entries {
        let k = key(r);
        if seen.insert(k.clone()) {
            meta.insert(k, Meta::of(r, r.edited));
            out.entries.push(r.clone());
        }
    }
    let mut log: Vec<crate::activity::Event> = local.log.clone();
    for ev in &remote.log {
        if !log.contains(ev) {
            log.push(ev.clone());
        }
    }
    log.sort_by(|a, b| (a.ts, &a.name).cmp(&(b.ts, &b.name)));
    if log.len() > crate::activity::MAX_EVENTS {
        log.drain(..log.len() - crate::activity::MAX_EVENTS);
    }
    out.log = log;
    out.entries.sort_by_key(|a| std::cmp::Reverse(a.created));
    (out, meta)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Solo calcula el plan.
    Preview,
    /// Automática: no hace nada (pide confirmación) en la primera vez o con más de `AUTO_MAX_DELETES` borrados.
    Auto,
    /// Confirmada por el usuario tras la vista previa: acepta hasta `n` borrados.
    Confirmed(usize),
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub summary: Summary,
    /// Se calculó el plan pero no se aplicó: hay que confirmarlo.
    pub needs_confirm: bool,
    pub applied: bool,
    /// (original, copia «(conflicto …)») creadas, relativas al árbol de volcados.
    pub conflicts: Vec<(String, String)>,
    /// Índice fusionado con rutas absolutas (solo si se aplicó).
    pub index: Option<Library>,
    /// El árbol local supera `MAX_FILES` y no todo se sincroniza.
    pub truncated: bool,
    /// Ficheros que fallaron (el resto sí se sincronizó); se reintentan la próxima vez.
    pub failed: Vec<(String, String)>,
    /// Originales en claro del destino que se cifraron y se borraron.
    pub migrated: usize,
}

/// `AAAA-MM-DD` en hora local.
pub fn date(now: u64) -> String {
    let (y, m, d) = crate::library::civil((now as i64 + crate::platform::utc_offset()).div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02}")
}

fn free_conflict(rel: &str, date: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut n = 1;
    loop {
        let c = conflict_name(rel, date, n);
        if !taken(&c) {
            return c;
        }
        n += 1;
    }
}

/// Una sincronización completa (o su vista previa).
pub fn run(remote: &mut dyn Remote, paths: &Paths, index: &Library, state_path: &Path, trash: &Trash, mode: Mode, now: u64) -> Result<Report, Error> {
    let mut state = State::load(state_path);
    let (local, truncated) = scan_local(&paths.dumps, &state)?;
    if remote.encrypted() {
        remote.trust_plain(state.files.iter().map(|(k, f)| (k.clone(), f.size, f.stamp.clone())).collect());
    }
    let listed = remote.list()?;
    let foreign = remote.foreign();
    // Sin cifrado, un destino cifrado no se toca (se bajarían ficheros ilegibles).
    if !remote.encrypted() && listed.iter().any(|f| crypt::is_encrypted_name(&f.rel)) {
        return Err(Error::RemoteEncrypted);
    }
    let remote_index = listed.iter().find(|f| f.rel == INDEX).cloned();
    let mut rmap: BTreeMap<String, RemoteFile> = listed.into_iter().filter(|f| f.rel.starts_with(DUMPS)).map(|f| (f.rel.clone(), f)).collect();
    // Nombres que solo difieren en mayúsculas pisarían el mismo fichero en
    // Windows/macOS: se dejan fuera (y se avisa) en vez de alternarlos.
    let mut seen_ci: BTreeMap<String, usize> = BTreeMap::new();
    for k in rmap.keys().chain(local.keys()) {
        *seen_ci.entry(k.to_lowercase()).or_default() += 1;
    }
    let clash: Vec<String> = rmap.keys().filter(|k| seen_ci[&k.to_lowercase()] > 1 + usize::from(local.contains_key(*k))).cloned().collect();
    for k in &clash {
        rmap.remove(k);
    }
    let mut actions = plan(&local, &rmap, &state);
    if truncated {
        drop_unscanned(&mut actions, &local, &paths.dumps);
    }
    let mut summary = summarize(&actions, &local, &rmap);
    if remote.encrypted() {
        // Cifrado: el tamaño remoto no es el del contenido; se sabrá al comparar.
        summary.verify += std::mem::take(&mut summary.conflicts);
    }
    let mut rep = Report { summary, truncated, ..Default::default() };
    rep.failed.extend(clash.into_iter().map(|k| (k, crate::tr!("sy-err-case"))));
    rep.failed.extend(foreign.into_iter().map(|k| (k, crate::tr!("sy-err-foreign"))));
    let first = state.files.is_empty() && state.last == 0;
    let confirm = match mode {
        Mode::Preview => true,
        Mode::Auto => first || summary.deletes > AUTO_MAX_DELETES,
        Mode::Confirmed(n) => summary.deletes > n,
    };
    if confirm {
        rep.needs_confirm = mode != Mode::Preview;
        return Ok(rep);
    }
    let day = date(now);
    let stamp = format!("{day}-{now}");
    let root = &paths.dumps;
    let mut taken: BTreeSet<String> = local.keys().chain(rmap.keys()).cloned().collect();
    rep.migrated = remote.migrate()?;
    for a in &actions {
        let r = apply(a, remote, root, &local, &mut state, trash, &stamp, &day, &mut taken, &mut rep.conflicts);
        if let Err(e) = r {
            let rel = match a {
                Action::Upload(k) | Action::Download(k) | Action::Verify(k) | Action::TrashLocal(k) | Action::TrashRemote(k) | Action::Forget(k) => k.clone(),
            };
            // Un destino caído corta aquí; un fichero problemático no.
            if matches!(e, Error::Net(_) | Error::Auth | Error::BadPassphrase | Error::CryptKeyMissing) {
                state.save(state_path)?;
                return Err(e);
            }
            rep.failed.push((rel, crate::tr!(e.key())));
        }
    }
    // Sellos remotos de lo que se escribió (PUT/MOVE no siempre los devuelven).
    for f in remote.list()? {
        if let Some(s) = state.files.get_mut(&f.rel)
            && s.stamp.is_empty()
        {
            s.stamp = f.stamp;
            s.size = f.size;
        }
    }
    state.files.retain(|_, s| !s.stamp.is_empty());
    // Índice.
    let mut rindex = Library::default();
    if remote_index.as_ref().is_some_and(|f| f.size <= MAX_FILE_BYTES) {
        // Ilegible (dañado o de una versión más nueva): no se pisa con uno vacío.
        match serde_json::from_slice(&remote.get(INDEX)?) {
            Ok(l) => rindex = l,
            Err(_) => {
                state.save(state_path)?;
                return Err(Error::BadIndex);
            }
        }
    }
    sanitize_index(&mut rindex, now);
    let mut lindex = bk::portable_index(index, root);
    for e in &mut lindex.entries {
        e.path = PathBuf::from(format!("{DUMPS}{}", e.path.to_string_lossy().replace('\\', "/")));
        // La ubicación (modo mapa) se queda en este equipo: no sube al NAS.
        e.location = None;
    }
    let (mut merged, meta) = merge_index(&lindex, &rindex, &state.meta, now);
    // Solo entradas de ficheros que existen ya en local.
    merged.entries.retain(|e| state.files.contains_key(&e.path.to_string_lossy().to_string()) || local.contains_key(&e.path.to_string_lossy().to_string()));
    let bytes = serde_json::to_vec_pretty(&merged).map_err(std::io::Error::other)?;
    remote.put(INDEX, &bytes)?;
    state.meta = meta.into_iter().filter(|(k, _)| merged.entries.iter().any(|e| e.path.to_string_lossy() == k.as_str())).collect();
    state.last = now;
    state.save(state_path)?;
    let mut abs = merged;
    abs.entries = abs
        .entries
        .into_iter()
        .filter_map(|mut e| {
            let rel = e.path.to_string_lossy().strip_prefix(DUMPS)?.to_string();
            e.path = root.join(bk::safe_rel(&rel).ok()?);
            e.hash = None;
            e.path.exists().then_some(e)
        })
        .collect();
    rep.index = Some(abs);
    rep.applied = true;
    rep.conflicts = rep.conflicts.iter().filter_map(|(a, c)| Some((a.strip_prefix(DUMPS)?.to_string(), c.strip_prefix(DUMPS)?.to_string()))).collect();
    Ok(rep)
}

/// Con el árbol local truncado, lo que no se recorrió no se sabe si existe:
/// no se borra allí ni se pisa aquí un fichero local que sí está.
fn drop_unscanned(actions: &mut Vec<Action>, local: &BTreeMap<String, LocalFile>, root: &Path) {
    actions.retain(|a| match a {
        Action::Download(k) | Action::TrashRemote(k) if !local.contains_key(k) => {
            !local_path(root, k.strip_prefix(DUMPS).unwrap_or(k)).is_ok_and(|p| p.symlink_metadata().is_ok())
        }
        _ => true,
    });
}

/// El índice remoto es entrada no fiable: rutas validadas, textos recortados.
fn sanitize_index(l: &mut Library, now: u64) {
    l.entries.retain(|e| {
        let p = e.path.to_string_lossy();
        p.starts_with(DUMPS) && bk::safe_rel(&p).is_ok()
    });
    l.entries.truncate(MAX_FILES);
    let clip = |s: &mut String, n: usize| {
        if s.chars().count() > n {
            *s = s.chars().take(n).collect();
        }
    };
    for e in &mut l.entries {
        // Un índice remoto no trae ubicaciones (ni se aceptan si las trae).
        e.location = None;
        clip(&mut e.label, 200);
        clip(&mut e.notes, 4000);
        clip(&mut e.card, 200);
        if let Some(u) = e.uid.as_mut() {
            clip(u, 64);
        }
        e.tags.truncate(32);
        e.tags.iter_mut().for_each(|t| clip(t, 64));
    }
    l.log.truncate(crate::activity::MAX_EVENTS);
    // Sucesos con el mismo filtro que los locales y sin fechas del futuro.
    for ev in &mut l.log {
        ev.name = crate::activity::clean_name(&ev.name);
        ev.ts = ev.ts.min(now.saturating_add(86400));
    }
}

#[allow(clippy::too_many_arguments)]
fn apply(a: &Action, remote: &mut dyn Remote, root: &Path, local: &BTreeMap<String, LocalFile>, state: &mut State, trash: &Trash, stamp: &str, day: &str, taken: &mut BTreeSet<String>, conflicts: &mut Vec<(String, String)>) -> Result<(), Error> {
    let lpath = |rel: &str| local_path(root, rel.strip_prefix(DUMPS).unwrap_or(rel));
    let record = |state: &mut State, rel: &str, p: &Path, hash: String| -> Result<(), Error> {
        let m = std::fs::metadata(p)?;
        state.files.insert(rel.to_string(), FileState { hash, size: m.len(), mtime: mtime_nanos(&m).to_string(), stamp: String::new() });
        Ok(())
    };
    match a {
        Action::Upload(k) => {
            let p = lpath(k)?;
            let data = read_capped(&p, k)?;
            remote.put(k, &data)?;
            record(state, k, &p, sha(&data))?;
        }
        Action::Download(k) => {
            let data = remote.get(k)?;
            let p = lpath(k)?;
            write_atomic(&p, &data)?;
            record(state, k, &p, sha(&data))?;
        }
        Action::Verify(k) => {
            let data = remote.get(k)?;
            let p = lpath(k)?;
            let h = sha(&data);
            if local.get(k).is_some_and(|l| l.hash == h) {
                record(state, k, &p, h)?;
                return Ok(());
            }
            // Conflicto: la versión remota se queda en los dos lados con otro nombre.
            let c = free_conflict(k, day, &|c| taken.contains(c));
            taken.insert(c.clone());
            let cp = lpath(&c)?;
            write_atomic(&cp, &data)?;
            remote.rename(k, &c)?;
            record(state, &c, &cp, h)?;
            let mine = read_capped(&p, k)?;
            remote.put(k, &mine)?;
            record(state, k, &p, sha(&mine))?;
            conflicts.push((k.clone(), c));
        }
        Action::TrashLocal(k) => {
            let p = lpath(k)?;
            if p.exists() {
                trash.send(&p, k.strip_prefix(DUMPS).unwrap_or(k), stamp)?;
            }
            state.files.remove(k);
        }
        Action::TrashRemote(k) => {
            remote.trash(k, stamp)?;
            state.files.remove(k);
        }
        Action::Forget(k) => {
            state.files.remove(k);
        }
    }
    Ok(())
}

/// Tipo de destino.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Folder,
    WebDav,
}

/// Ajustes de la sincronización (desactivada por defecto).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub enabled: bool,
    pub kind: Kind,
    pub folder: Option<PathBuf>,
    /// Nunca se guarda con credenciales dentro (`usuario:contraseña@`).
    #[serde(serialize_with = "ser_url")]
    pub url: String,
    pub user: String,
    /// Permite `http://` (sin cifrar) tras un aviso explícito.
    pub allow_http: bool,
    /// La contraseña está en el almacén de credenciales del sistema (opt-in).
    pub remember: bool,
    pub on_start: bool,
    pub on_close: bool,
    /// Cada cuántos minutos (0 = nunca).
    pub every_min: u32,
    /// Última sincronización correcta (segundos UNIX).
    pub last: u64,
    /// Enlaces de descarga de Synology DSM (la contraseña, solo en el almacén del sistema).
    pub dsm: dsm::Prefs,
    /// Cifra los ficheros en el destino con age (la frase, solo en el almacén del sistema).
    pub encrypt: bool,
}

fn ser_url<S: serde::Serializer>(url: &str, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&webdav::strip_userinfo(url))
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { enabled: false, kind: Kind::Folder, folder: None, url: String::new(), user: String::new(), allow_http: false, remember: false, on_start: false, on_close: false, every_min: 0, last: 0, dsm: dsm::Prefs::default(), encrypt: false }
    }
}

impl Prefs {
    /// Identifica el destino (para el fichero de estado y la credencial).
    pub fn target_id(&self) -> String {
        let desc = match self.kind {
            Kind::Folder => format!("folder|{}", self.folder.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
            Kind::WebDav => format!("webdav|{}|{}", self.url.trim().trim_end_matches('/'), self.user.trim()),
        };
        sha(desc.as_bytes())[..16].to_string()
    }
    pub fn state_path(&self, data: &Path) -> PathBuf {
        data.join(format!("sync-state-{}.json", self.target_id()))
    }
    pub fn configured(&self) -> bool {
        match self.kind {
            Kind::Folder => self.folder.is_some(),
            Kind::WebDav => webdav::parse_url(self.url.trim(), self.allow_http).is_ok(),
        }
    }
    pub fn due(&self, now: u64) -> bool {
        self.enabled && self.configured() && self.every_min > 0 && now.saturating_sub(self.last) >= self.every_min as u64 * 60
    }
    /// Abre el destino. `password` solo para WebDAV. Con cifrado, la frase de
    /// paso sale del almacén del sistema.
    pub fn open(&self, password: Option<&str>) -> Result<Box<dyn Remote + Send>, Error> {
        let inner = self.open_plain(password)?;
        if !self.encrypt {
            return Ok(inner);
        }
        let pass = crypt::keyring_get(&self.target_id()).ok_or(Error::NeedPassphrase)?;
        Ok(Box::new(crypt::Crypt::new(inner, pass)))
    }
    /// Abre el destino sin cifrado (enlaces de DSM: quien descarga necesita el fichero en claro).
    pub fn open_plain(&self, password: Option<&str>) -> Result<Box<dyn Remote + Send>, Error> {
        match self.kind {
            Kind::Folder => Ok(Box::new(Folder { root: self.folder.clone().ok_or(Error::NotConfigured)? })),
            Kind::WebDav => {
                let pw = match password {
                    Some(p) => Some(p.to_string()),
                    None if !self.user.trim().is_empty() => return Err(Error::NeedPassword),
                    None => None,
                };
                Ok(Box::new(webdav::WebDav::new(self.url.trim(), self.user.trim(), pw, self.allow_http)?))
            }
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn keyring_entry(id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("pm3-studio", &format!("sync-{id}")).ok()
}

/// Guarda la contraseña del destino en el almacén del sistema.
pub fn keyring_set(id: &str, pw: &str) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry(id).is_some_and(|e| e.set_password(pw).is_ok());
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (id, pw);
        false
    }
}

pub fn keyring_get(id: &str) -> Option<String> {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry(id)?.get_password().ok();
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = id;
        None
    }
}

pub fn keyring_forget(id: &str) {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(e) = keyring_entry(id) {
        let _ = e.delete_credential();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = id;
}

#[cfg(test)]
mod tests;
