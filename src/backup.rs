//! Copias de seguridad de la biblioteca de volcados: un `.zip` con el árbol de
//! volcados, sus ficheros hermanos, el índice (`library.json`) y, si se pide,
//! el almacén de claves. Opcionalmente cifrado con `age` (frase de paso, scrypt):
//! el `.zip.age` se abre también con la orden `age -d`.
//!
//! Restaurar nunca escribe nada hasta haber descifrado, autenticado y
//! comprobado entero el archivo (hashes SHA-256 del manifiesto, rutas
//! confinadas, topes de tamaño y de entradas).

use crate::library::{self as lib, Entry, Library};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

pub const PREFIX: &str = "pm3-studio-backup-";
pub const FORMAT: &str = "pm3-studio-backup";
/// Versión del formato del manifiesto; una copia de una versión mayor se rechaza.
pub const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const INDEX: &str = "library.json";
const DUMPS: &str = "dumps/";
const KEYS: &str = "keys/";
/// Topes al restaurar (una copia real es mucho menor).
pub const MAX_ENTRIES: usize = 20_000;
pub const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
/// Carpeta de espera para las copias de seguridad previas a «Reemplazar».
pub const SAFETY_DIR: &str = "backups-safety";
const KEYRING_SERVICE: &str = "pm3-studio";
const KEYRING_USER: &str = "auto-backup";
/// Tope de ficheros del árbol de volcados que entran en una copia.
pub const MAX_FILES: usize = MAX_ENTRIES / 2;
/// Un `.part` sin tocar desde hace este tiempo es resto de un cierre brusco.
const STALE_PART_SECS: u64 = 15 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileSum {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    pub created: u64,
    pub dumps: usize,
    pub siblings: usize,
    pub folders: usize,
    pub keys: usize,
    pub files: Vec<FileSum>,
    /// La copia se cortó en `MAX_FILES` ficheros: faltan volcados.
    #[serde(default)]
    pub truncated: bool,
}

/// Lo que se ve antes de restaurar.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub manifest: Manifest,
    pub encrypted: bool,
    pub has_keys: bool,
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    WrongPassword,
    NeedPassword,
    /// Cifrado dañado, manipulado o truncado.
    Corrupt,
    /// Zip ilegible o sin manifiesto.
    NotBackup,
    NewerVersion(u32),
    UnsafePath(String),
    Hash(String),
    TooBig,
}

impl Error {
    /// Clave de traducción del mensaje.
    pub fn key(&self) -> &'static str {
        match self {
            Error::Io(_) => "bk-err-io",
            Error::WrongPassword => "bk-err-pass",
            Error::NeedPassword => "bk-err-needpass",
            Error::Corrupt => "bk-err-corrupt",
            Error::NotBackup => "bk-err-notbackup",
            Error::NewerVersion(_) => "bk-err-version",
            Error::UnsafePath(_) => "bk-err-path",
            Error::Hash(_) => "bk-err-hash",
            Error::TooBig => "bk-err-big",
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::Io(e) => Error::Io(e),
            _ => Error::NotBackup,
        }
    }
}

/// Dónde vive cada cosa (en la app, `data_dir()`; en pruebas, una carpeta temporal).
#[derive(Clone, Debug)]
pub struct Paths {
    pub dumps: PathBuf,
    pub data: PathBuf,
}

impl Paths {
    pub fn app() -> Paths {
        Paths { dumps: crate::platform::dumps_dir(), data: crate::platform::data_dir() }
    }
    fn index(&self) -> PathBuf {
        self.data.join(INDEX)
    }
    fn keys(&self) -> PathBuf {
        self.data.join("keys")
    }
}

pub struct Options<'a> {
    pub include_keys: bool,
    pub password: Option<&'a str>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `pm3-studio-backup-YYYY-MM-DD-HHMM` en hora local.
pub fn archive_stem(secs: u64, offset: i64) -> String {
    let local = secs as i64 + offset;
    let (y, m, d) = lib::civil(local.div_euclid(86400));
    let mins = local.rem_euclid(86400) / 60;
    format!("{PREFIX}{y:04}-{m:02}-{d:02}-{:02}{:02}", mins / 60, mins % 60)
}

/// ¿Es un archivo creado por esta app? (`retention` solo borra estos.)
pub fn is_own_archive(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(PREFIX) else { return false };
    let Some(stem) = rest.strip_suffix(".zip.age").or_else(|| rest.strip_suffix(".zip")) else { return false };
    let (date, n) = match stem.get(15..) {
        Some("") => (stem, None),
        Some(s) => (&stem[..15], s.strip_prefix('-')),
        None => return false,
    };
    let b = date.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    b.len() == 15 && digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10) && b[10] == b'-' && digits(11..15) && n.is_none_or(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|c| c.is_ascii_digit()))
}

/// Ruta interna `a/b/c` de un fichero bajo `root`, o `None` si no se puede representar.
pub(crate) fn rel_name(p: &Path, root: &Path) -> Option<String> {
    let rel = p.strip_prefix(root).ok()?;
    let parts: Vec<&str> = rel.components().map(|c| if let Component::Normal(s) = c { s.to_str() } else { None }).collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Valida una ruta del archivo: relativa, sin `..`, sin unidad, sin `\`, sin vacíos.
pub fn safe_rel(name: &str) -> Result<PathBuf, Error> {
    let bad = || Error::UnsafePath(name.to_string());
    if name.is_empty() || name.contains('\\') || name.contains('\0') || name.starts_with('/') || name.contains(':') {
        return Err(bad());
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.ends_with('.') || part.ends_with(' ') || part.chars().any(|c| c.is_control() || "<>\"|?*".contains(c)) {
            return Err(bad());
        }
        // Nombres de dispositivo de Windows (`CON`, `NUL.json`, `COM1.bin`, `COM¹`,
        // `CON .json`...): Windows ignora los espacios finales de la raíz del nombre.
        let stem = part.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
        let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|n| {
            let mut c = n.chars();
            c.next().is_some_and(|d| d.is_ascii_digit() || matches!(d, '¹' | '²' | '³')) && c.next().is_none()
        });
        if port || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || is_short_alias(part) {
            return Err(bad());
        }
        out.push(part);
    }
    if out.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(bad());
    }
    Ok(out)
}

/// ¿Parece un nombre corto 8.3 de Windows (`PROGRA~1`, `ABCDEF~12.TXT`)? Puede
/// apuntar a otro fichero o carpeta del mismo directorio.
fn is_short_alias(part: &str) -> bool {
    let (base, ext) = part.split_once('.').unwrap_or((part, ""));
    let Some((head, num)) = base.split_once('~') else { return false };
    let head_len = head.chars().count();
    (1..=6).contains(&head_len) && !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) && ext.chars().count() <= 3 && !ext.contains('.')
}

/// Todos los ficheros del árbol de volcados (sin la papelera de espera ni ocultos).
/// El `bool` dice si se llegó al tope de `MAX_FILES` y quedaron ficheros fuera.
pub(crate) fn walk(root: &Path) -> (Vec<PathBuf>, usize, bool) {
    walk_capped(root, MAX_FILES)
}

fn walk_capped(root: &Path, cap: usize) -> (Vec<PathBuf>, usize, bool) {
    let mut files = Vec::new();
    let mut folders = 0;
    let mut truncated = false;
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if name.starts_with('.') || ft.is_symlink() {
                continue;
            }
            if ft.is_dir() && depth < lib::MAX_DEPTH {
                folders += 1;
                stack.push((e.path(), depth + 1));
            } else if ft.is_file() {
                if files.len() < cap {
                    files.push(e.path());
                } else {
                    truncated = true;
                }
            }
        }
    }
    files.sort();
    (files, folders, truncated)
}

/// Índice con rutas relativas a la carpeta de volcados (portable entre equipos).
pub(crate) fn portable_index(index: &Library, root: &Path) -> Library {
    let mut l = index.clone();
    l.entries = l.entries.into_iter().filter_map(|mut e| {
        e.path = PathBuf::from(rel_name(&e.path, root)?);
        Some(e)
    }).collect();
    l
}

/// Escribe el zip en `w` (sin `Seek`: sirve también dentro del cifrado).
fn write_zip<W: Write>(w: W, paths: &Paths, index: &Library, include_keys: bool, now: u64) -> Result<Manifest, Error> {
    use zip::write::SimpleFileOptions;
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(0o600);
    let mut zw = zip::ZipWriter::new_stream(w);
    let mut m = Manifest { format: FORMAT.into(), version: FORMAT_VERSION, app_version: env!("CARGO_PKG_VERSION").into(), created: now, ..Default::default() };
    let add = |zw: &mut zip::ZipWriter<_>, name: String, data: &[u8], m: &mut Manifest| -> Result<(), Error> {
        zw.start_file(name.as_str(), opts)?;
        zw.write_all(data)?;
        m.files.push(FileSum { path: name, size: data.len() as u64, sha256: hex(&Sha256::digest(data)) });
        Ok(())
    };
    let (files, folders, truncated) = walk(&paths.dumps);
    m.folders = folders;
    m.truncated = truncated;
    for p in &files {
        let Some(rel) = rel_name(p, &paths.dumps) else { continue };
        let data = std::fs::read(p)?;
        if lib::is_companion(p) || !lib::EXTS.iter().any(|x| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x))) {
            m.siblings += 1;
        } else {
            m.dumps += 1;
        }
        add(&mut zw, format!("{DUMPS}{rel}"), &data, &mut m)?;
    }
    let idx = serde_json::to_vec_pretty(&portable_index(index, &paths.dumps)).map_err(std::io::Error::other)?;
    add(&mut zw, INDEX.into(), &idx, &mut m)?;
    if include_keys && let Ok(rd) = std::fs::read_dir(paths.keys()) {
        let mut ks: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json")).collect();
        ks.sort();
        for p in ks {
            let Some(n) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
            let data = std::fs::read(&p)?;
            m.keys += serde_json::from_slice::<Vec<crate::keystore::KeyEntry>>(&data).map(|v| v.len()).unwrap_or(0);
            add(&mut zw, format!("{KEYS}{n}"), &data, &mut m)?;
        }
    }
    let man = serde_json::to_vec_pretty(&m).map_err(std::io::Error::other)?;
    zw.start_file(MANIFEST, opts)?;
    zw.write_all(&man)?;
    zw.finish()?;
    Ok(m)
}

/// Factor de trabajo scrypt (N = 2^n) de las copias nuevas: fijo (1 GiB),
/// para que se abran en cualquier equipo sin pasar de [`MAX_WORK_FACTOR`].
const WORK_FACTOR: u8 = 20;
/// Tope al abrir. Las copias anteriores usaban el calibrado de age (~1 s en el
/// equipo que las creó: 18-20 en equipos normales, 21 en los muy rápidos); un
/// fichero que pida más (hasta 2^24 aceptaba age, 16 GiB) se rechaza.
const MAX_WORK_FACTOR: u8 = 21;

fn work_factor() -> Option<u8> {
    // Las pruebas usan un factor bajo para ir rápido.
    Some(if cfg!(test) { 10 } else { WORK_FACTOR })
}

/// Identidad age por contraseña, con el factor de trabajo acotado.
fn identity(pw: &str) -> age::scrypt::Identity {
    let mut id = age::scrypt::Identity::new(age::secrecy::SecretString::from(pw.to_string()));
    id.set_max_work_factor(MAX_WORK_FACTOR);
    id
}

/// Destinatario age por contraseña (scrypt).
fn recipient(pw: &str) -> age::scrypt::Recipient {
    let mut r = age::scrypt::Recipient::new(age::secrecy::SecretString::from(pw.to_string()));
    if let Some(wf) = work_factor() {
        r.set_work_factor(wf);
    }
    r
}

/// Cifra en memoria con contraseña (mismo formato que las copias `.zip.age`).
pub(crate) fn encrypt_bytes(data: &[u8], pw: &str) -> Result<Vec<u8>, Error> {
    let r = recipient(pw);
    let enc = age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient)).map_err(|_| Error::Corrupt)?;
    let mut out = Vec::new();
    let mut w = enc.wrap_output(&mut out)?;
    w.write_all(data)?;
    w.finish()?;
    Ok(out)
}

/// Descifra en memoria lo cifrado por [`encrypt_bytes`].
#[cfg(test)]
pub(crate) fn decrypt_bytes(data: &[u8], pw: &str) -> Result<Vec<u8>, Error> {
    let dec = age::Decryptor::new(data).map_err(|_| Error::Corrupt)?;
    let id = identity(pw);
    let mut r = dec.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(|e| match e {
        age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => Error::WrongPassword,
        _ => Error::Corrupt,
    })?;
    let mut out = Vec::new();
    r.read_to_end(&mut out).map_err(|_| Error::Corrupt)?;
    Ok(out)
}

/// Crea la copia en `dest_dir`. Escribe primero un `.part` y lo renombra al
/// terminar: nunca queda un archivo a medias con el nombre final.
pub fn create(dest_dir: &Path, paths: &Paths, index: &Library, o: &Options, now: u64) -> Result<(PathBuf, Manifest), Error> {
    std::fs::create_dir_all(dest_dir)?;
    clean_parts(dest_dir, now);
    let ext = if o.password.is_some() { "zip.age" } else { "zip" };
    let stem = archive_stem(now, crate::platform::utc_offset());
    let part_of = |d: &Path| d.with_extension(format!("{}.part", d.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let mut dest = dest_dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while dest.exists() || part_of(&dest).exists() {
        dest = dest_dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    let part = part_of(&dest);
    // Nuevo y privado (0600 en Unix): nunca reutiliza ni sigue un fichero ya existente.
    let f = tempfile_private(&part)?;
    let res = (|| {
        let f = std::io::BufWriter::new(f);
        let m = match o.password {
            Some(pw) => {
                let r = recipient(pw);
                let enc = age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient)).map_err(|_| Error::Corrupt)?;
                let mut sw = enc.wrap_output(f)?;
                let m = write_zip(&mut sw, paths, index, o.include_keys, now)?;
                sw.finish()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
                m
            }
            None => {
                let mut f = f;
                let m = write_zip(&mut f, paths, index, o.include_keys, now)?;
                f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
                m
            }
        };
        std::fs::rename(&part, &dest)?;
        Ok(m)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    res.map(|m| (dest, m))
}

/// ¿Es un `.part` de una copia de esta app (`pm3-studio-backup-….zip[.age].part`)?
pub fn is_own_part(name: &str) -> bool {
    name.strip_suffix(".part").is_some_and(is_own_archive)
}

/// Borra los `.part` propios abandonados en `dir` (cierre brusco a media copia).
/// Solo nombres de `is_own_part` y sin escribir desde hace `STALE_PART_SECS`,
/// para no tocar una copia que otro hilo esté escribiendo. Devuelve cuántos borró.
pub fn clean_parts(dir: &Path, now: u64) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_string) else { continue };
        let Ok(m) = e.metadata() else { continue };
        let age = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| now.saturating_sub(d.as_secs()));
        if is_own_part(&name) && m.is_file() && age >= STALE_PART_SECS && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Borra las copias propias más antiguas de `dir` y deja las `keep` más recientes.
/// Devuelve cuántas borró. Solo toca nombres de `is_own_archive`.
pub fn retention(dir: &Path, keep: usize) -> std::io::Result<usize> {
    let mut own: Vec<(String, PathBuf)> = std::fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            is_own_archive(&n).then(|| (sort_key(&n), e.path()))
        })
        .collect();
    own.sort();
    let extra = own.len().saturating_sub(keep.max(1));
    for (_, p) in &own[..extra] {
        std::fs::remove_file(p)?;
    }
    Ok(extra)
}

/// `dumps-<segundos>` o `dumps-<segundos>-<n>`: las carpetas que aparta
/// «Sustituir». Devuelve (segundos, n) para ordenarlas; cualquier otro nombre, `None`.
fn safety_folder_stamp(name: &str) -> Option<(u64, u32)> {
    let rest = name.strip_prefix("dumps-")?;
    let (ts, n) = match rest.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(ts) || n.is_some_and(|n| !digits(n) || n.len() > 9) {
        return None;
    }
    Some((ts.parse().ok()?, n.map_or(Some(1), |n| n.parse().ok())?))
}

/// Limpia las carpetas `dumps-<ts>` de `backups-safety`: se borra una solo si
/// no está entre las `keep` más recientes (al menos una) **y** tiene más de
/// `max_days` días. Nunca `protect` (la que se acaba de crear), nunca nada que
/// no sea una carpeta con ese nombre exacto ni un enlace simbólico (ni la
/// propia carpeta si es un enlace). Devuelve cuántas se borraron.
pub fn clean_safety(dir: &Path, keep: usize, max_days: u32, now: u64, protect: Option<&Path>) -> std::io::Result<usize> {
    match dir.symlink_metadata() {
        Ok(m) if m.file_type().is_dir() => {}
        Ok(_) => return Ok(0),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    }
    let mut own: Vec<((u64, u32), PathBuf)> = std::fs::read_dir(dir)?
        .flatten()
        // `file_type` de la entrada no sigue enlaces (ni uniones de Windows).
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .filter_map(|e| Some((safety_folder_stamp(e.file_name().to_str()?)?, e.path())))
        .collect();
    own.sort_by_key(|a| std::cmp::Reverse(a.0));
    let max_age = u64::from(max_days) * 86400;
    let mut removed = 0;
    for ((ts, _), p) in own.into_iter().skip(keep.max(1)) {
        if now.saturating_sub(ts) <= max_age || protect.is_some_and(|x| x == p) {
            continue;
        }
        // Se vuelve a comprobar justo antes: sigue siendo una carpeta real.
        if p.symlink_metadata().is_ok_and(|m| m.file_type().is_dir()) {
            std::fs::remove_dir_all(&p)?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Fecha + número de repetición con ceros, para ordenar `-2` antes que `-10`.
fn sort_key(name: &str) -> String {
    let rest = &name[PREFIX.len()..];
    let stem = rest.split('.').next().unwrap_or("");
    let n: u32 = stem.get(16..).and_then(|s| s.parse().ok()).unwrap_or(1);
    format!("{}-{n:04}", &stem[..15.min(stem.len())])
}

pub fn is_encrypted(p: &Path) -> std::io::Result<bool> {
    let mut head = [0u8; 21];
    let mut f = std::fs::File::open(p)?;
    let n = f.read(&mut head)?;
    Ok(head[..n].starts_with(b"age-encryption.org/v1"))
}

/// Archivo en claro listo para leer: el original o una copia descifrada temporal.
struct Opened {
    zip: zip::ZipArchive<std::fs::File>,
    tmp: Option<PathBuf>,
    encrypted: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some(t) = &self.tmp {
            let _ = std::fs::remove_file(t);
        }
    }
}

/// Descifra a un fichero temporal privado en `work` (en streaming, con tope de
/// tamaño). age autentica cada trozo y detecta el corte del final: cualquier
/// fallo borra el temporal y no deja nada escrito.
fn open(p: &Path, password: Option<&str>, work: &Path) -> Result<Opened, Error> {
    if !is_encrypted(p)? {
        let zip = zip::ZipArchive::new(std::fs::File::open(p)?)?;
        return Ok(Opened { zip, tmp: None, encrypted: false });
    }
    let pw = password.ok_or(Error::NeedPassword)?;
    let dec = age::Decryptor::new_buffered(std::io::BufReader::new(std::fs::File::open(p)?)).map_err(|_| Error::Corrupt)?;
    if !dec.is_scrypt() {
        return Err(Error::NotBackup);
    }
    let id = identity(pw);
    let mut r = dec.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(|e| match e {
        age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => Error::WrongPassword,
        _ => Error::Corrupt,
    })?;
    std::fs::create_dir_all(work)?;
    // Restos de un cierre brusco anterior: nunca se dejan en claro.
    for e in std::fs::read_dir(work)?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(".restore-") && n.ends_with(".zip") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let tmp = work.join(format!(".restore-{}.zip", unique_suffix()));
    let res = (|| {
        let mut f = tempfile_private(&tmp)?;
        let n = std::io::copy(&mut (&mut r).take(MAX_TOTAL_BYTES + 1), &mut f).map_err(|_| Error::Corrupt)?;
        if n > MAX_TOTAL_BYTES {
            return Err(Error::TooBig);
        }
        // Lee hasta el final para que age compruebe el último trozo (truncado).
        if r.read(&mut [0u8; 1]).map_err(|_| Error::Corrupt)? != 0 {
            return Err(Error::TooBig);
        }
        f.flush()?;
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(0))?;
        Ok(zip::ZipArchive::new(f)?)
    })();
    match res {
        Ok(zip) => Ok(Opened { zip, tmp: Some(tmp), encrypted: true }),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Sufijo único para temporales: proceso, reloj y contador (no adivinable de antemano).
fn unique_suffix() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{nanos:x}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Crea un fichero nuevo (falla si ya existe, también si es un enlace), 0600 en Unix.
fn tempfile_private(p: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(p)
}

/// Fichero comprobado del archivo: nombre interno y ruta relativa segura.
struct Item {
    name: String,
    rel: PathBuf,
}

fn read_entry(z: &mut zip::ZipArchive<std::fs::File>, i: usize) -> Result<(String, Vec<u8>), Error> {
    let f = z.by_index(i)?;
    let name = f.name().map_err(|_| Error::NotBackup)?.to_string();
    if f.size() > MAX_ENTRY_BYTES {
        return Err(Error::TooBig);
    }
    let mut buf = Vec::with_capacity(f.size() as usize);
    // El tamaño declarado puede mentir: el tope se aplica también a lo leído.
    f.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut buf).map_err(|_| Error::NotBackup)?;
    if buf.len() as u64 > MAX_ENTRY_BYTES {
        return Err(Error::TooBig);
    }
    Ok((name, buf))
}

/// Lee el manifiesto y comprueba todas las entradas: rutas, topes y SHA-256.
fn verify(o: &mut Opened) -> Result<(Manifest, Vec<Item>), Error> {
    let z = &mut o.zip;
    if z.len() > MAX_ENTRIES {
        return Err(Error::TooBig);
    }
    let mi = z.index_for_name(MANIFEST).ok_or(Error::NotBackup)?;
    let m: Manifest = serde_json::from_slice(&read_entry(z, mi)?.1).map_err(|_| Error::NotBackup)?;
    if m.format != FORMAT {
        return Err(Error::NotBackup);
    }
    if m.version > FORMAT_VERSION || m.version == 0 {
        return Err(Error::NewerVersion(m.version));
    }
    let want: std::collections::HashMap<&str, &FileSum> = m.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    let mut items = Vec::new();
    for i in 0..z.len() {
        if i == mi {
            continue;
        }
        let (name, data) = read_entry(z, i)?;
        if name.ends_with('/') {
            safe_rel(name.trim_end_matches('/'))?;
            // Una carpeta no lleva datos: si los lleva, se saltaría los topes de tamaño.
            if !data.is_empty() {
                return Err(Error::Hash(name));
            }
            continue;
        }
        let rel = safe_rel(&name)?;
        if !(name.starts_with(DUMPS) || name.starts_with(KEYS) || name == INDEX) || (name.starts_with(KEYS) && name[KEYS.len()..].contains('/')) {
            return Err(Error::UnsafePath(name));
        }
        total += data.len() as u64;
        if total > MAX_TOTAL_BYTES {
            return Err(Error::TooBig);
        }
        let f = want.get(name.as_str()).ok_or_else(|| Error::Hash(name.clone()))?;
        if f.size != data.len() as u64 || f.sha256 != hex(&Sha256::digest(&data)) || !seen.insert(name.to_lowercase()) {
            return Err(Error::Hash(name));
        }
        items.push(Item { name, rel });
    }
    if let Some(miss) = m.files.iter().find(|f| !seen.contains(&f.path.to_lowercase())) {
        return Err(Error::Hash(miss.path.clone()));
    }
    // Un fichero que es a la vez carpeta de otro (`dumps/a` y `dumps/a/b.json`)
    // no se puede escribir: fallaría a mitad de restaurar.
    for it in &items {
        let mut prefix = it.name.as_str();
        while let Some((parent, _)) = prefix.rsplit_once('/') {
            if seen.contains(&parent.to_lowercase()) {
                return Err(Error::UnsafePath(it.name.clone()));
            }
            prefix = parent;
        }
    }
    Ok((m, items))
}

/// Abre y comprueba la copia sin escribir nada (salvo el temporal descifrado, que se borra).
pub fn preview(p: &Path, password: Option<&str>, work: &Path) -> Result<Preview, Error> {
    let mut o = open(p, password, work)?;
    let (mut manifest, items) = verify(&mut o)?;
    // Los recuentos del manifiesto no están firmados: se recalculan con lo comprobado.
    let (mut dumps, mut siblings, mut keys) = (0, 0, 0);
    let mut folders = std::collections::HashSet::new();
    for it in &items {
        if let Some(rel) = it.name.strip_prefix(DUMPS) {
            if is_dump(Path::new(rel)) { dumps += 1 } else { siblings += 1 }
            let mut p = rel;
            while let Some((parent, _)) = p.rsplit_once('/') {
                folders.insert(parent.to_lowercase());
                p = parent;
            }
        } else if it.name.starts_with(KEYS) && let Some(i) = o.zip.index_for_name(&it.name) {
            keys += serde_json::from_slice::<Vec<crate::keystore::KeyEntry>>(&read_entry(&mut o.zip, i)?.1).map(|v| v.len()).unwrap_or(0);
        }
    }
    (manifest.dumps, manifest.siblings, manifest.folders, manifest.keys) = (dumps, siblings, folders.len(), keys);
    Ok(Preview { encrypted: o.encrypted, has_keys: items.iter().any(|i| i.name.starts_with(KEYS)), manifest })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Añade lo que falta; los volcados idénticos (mismo contenido) se omiten.
    Merge,
    /// Sustituye la biblioteca; antes guarda la actual como copia de seguridad.
    Replace,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub added: usize,
    pub skipped: usize,
    pub keys: usize,
    pub safety: Option<PathBuf>,
    /// Carpeta de volcados anterior, apartada entera al reemplazar.
    pub previous: Option<PathBuf>,
}

fn load_index(p: &Path) -> Library {
    let mut l: Library = std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    l.migrate();
    l
}

fn is_dump(p: &Path) -> bool {
    !lib::is_companion(p) && lib::EXTS.iter().any(|x| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x)))
}

/// ¿Queda `p` dentro de `root` (ya canónica)? Se resuelve el antepasado existente
/// más profundo, para que un enlace en cualquier nivel no saque la escritura fuera.
fn within(root: &Path, p: &Path) -> bool {
    let mut a = p;
    while a.symlink_metadata().is_err() {
        match a.parent() {
            Some(up) => a = up,
            None => return false,
        }
    }
    a.canonicalize().is_ok_and(|c| c.starts_with(root))
}

/// Crea la carpeta (y la deja en 0700 en Unix): copias con la biblioteca en claro.
fn private_dir(d: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if d.symlink_metadata()?.file_type().is_symlink() {
            return Err(std::io::Error::other("safety folder is a symlink"));
        }
        std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Restaura la copia `p`. Todo se comprueba antes de tocar la biblioteca.
pub fn restore(p: &Path, password: Option<&str>, mode: Mode, paths: &Paths, now: u64) -> Result<Outcome, Error> {
    let mut o = open(p, password, &paths.data)?;
    let (_, items) = verify(&mut o)?;
    let mut out = Outcome::default();
    let backup_index: Library = match o.zip.index_for_name(INDEX) {
        Some(i) => serde_json::from_slice(&read_entry(&mut o.zip, i)?.1).map_err(|_| Error::NotBackup)?,
        None => Library::default(),
    };
    let mut cur = load_index(&paths.index());
    if mode == Mode::Replace {
        let cur_idx = cur.clone();
        let safety_dir = paths.data.join(SAFETY_DIR);
        private_dir(&safety_dir)?;
        let (safe, sm) = create(&safety_dir, paths, &cur_idx, &Options { include_keys: true, password: None }, now)?;
        let _ = retention(&safety_dir, 3);
        out.safety = Some(safe);
        // La copia previa no lo recoge todo (ocultos, nombres no UTF-8, demasiada
        // profundidad, tope de ficheros): la carpeta actual se aparta entera, sin borrar.
        let mut old = safety_dir.join(format!("dumps-{now}"));
        let mut n = 2;
        while old.symlink_metadata().is_ok() {
            old = safety_dir.join(format!("dumps-{now}-{n}"));
            n += 1;
        }
        if std::fs::rename(&paths.dumps, &old).is_ok() {
            std::fs::create_dir_all(&paths.dumps)?;
            // Lo oculto de la raíz (papelera de espera...) es de la app: vuelve a su sitio.
            for e in std::fs::read_dir(&old)?.flatten() {
                if e.file_name().to_string_lossy().starts_with('.') {
                    let _ = std::fs::rename(e.path(), paths.dumps.join(e.file_name()));
                }
            }
            out.previous = Some(old);
        } else if sm.truncated {
            // Sin poder apartarla y con una copia previa incompleta, no se borra nada.
            return Err(Error::Io(std::io::Error::other("library could not be set aside")));
        } else {
            for e in std::fs::read_dir(&paths.dumps)?.flatten() {
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let ft = e.file_type()?;
                if ft.is_dir() { std::fs::remove_dir_all(e.path())? } else { std::fs::remove_file(e.path())? }
            }
        }
        if items.iter().any(|i| i.name.starts_with(KEYS)) {
            for e in std::fs::read_dir(paths.keys()).into_iter().flatten().flatten() {
                if e.path().extension().is_some_and(|x| x == "json") {
                    std::fs::remove_file(e.path())?;
                }
            }
        }
        cur = Library { version: lib::INDEX_VERSION, entries: Vec::new(), log: backup_index.log.clone() };
    } else {
        cur.ensure_hashes();
        for ev in &backup_index.log {
            if !cur.log.contains(ev) {
                cur.log.push(ev.clone());
            }
        }
        cur.log.sort_by_key(|e| e.ts);
    }
    let mut store = crate::keystore::Store::load_from(&paths.keys());
    std::fs::create_dir_all(&paths.dumps)?;
    let root = paths.dumps.canonicalize()?;
    for it in &items {
        let Some(i) = o.zip.index_for_name(&it.name) else { continue };
        let (_, data) = read_entry(&mut o.zip, i)?;
        if let Some(n) = it.name.strip_prefix(KEYS) {
            let Ok(list) = serde_json::from_slice::<Vec<crate::keystore::KeyEntry>>(&data) else { continue };
            let fam = crate::keystore::Family::from_slug(n.trim_end_matches(".json"));
            for k in list {
                if store.add(fam.clone(), k).is_ok() {
                    out.keys += 1;
                }
            }
            continue;
        }
        let Ok(rel) = it.rel.strip_prefix("dumps") else { continue };
        let mut target = paths.dumps.join(rel);
        // Las rutas ya están validadas; esto cubre carpetas existentes (a cualquier
        // nivel) que sean enlaces fuera de la raíz, y un enlace con el nombre final.
        let unsafe_path = || Error::UnsafePath(it.name.clone());
        if !target.parent().is_some_and(|p| within(&root, p)) || target.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(unsafe_path());
        }
        let dump = is_dump(&target);
        if dump && lib::find_same(&cur.entries, &data).is_some() {
            out.skipped += 1;
            continue;
        }
        if target.exists() {
            if !dump || std::fs::read(&target).is_ok_and(|b| b == data) {
                out.skipped += 1;
                continue;
            }
            let base = target.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ext = target.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            target = lib::free_name(target.parent().unwrap_or(&paths.dumps), &base, &ext, &|p: &Path| p.exists());
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
            // Otra vez tras crear las carpetas: nada se ha colado entre medias.
            if !parent.canonicalize().is_ok_and(|p| p.starts_with(&root)) {
                return Err(unsafe_path());
            }
        }
        std::fs::write(&target, &data)?;
        if dump {
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            let entry = backup_index.entries.iter().find(|e| e.path.to_string_lossy().replace('\\', "/") == rel_s).cloned().map(|mut e: Entry| {
                e.path = target.clone();
                e.hash = None;
                e
            });
            if let Some(e) = entry.or_else(|| lib::inspect(&target)) {
                cur.entries.retain(|x| x.path != e.path);
                cur.entries.push(e);
            }
            cur.ensure_hashes();
            out.added += 1;
        }
    }
    let s = serde_json::to_vec_pretty(&cur).map_err(std::io::Error::other)?;
    let tmp = paths.index().with_extension("tmp");
    std::fs::write(&tmp, s)?;
    std::fs::rename(&tmp, paths.index())?;
    Ok(out)
}

/// Ajustes de las copias automáticas (desactivadas por defecto).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub auto: bool,
    pub dir: Option<PathBuf>,
    pub on_close: bool,
    /// Cada cuántos días (0 = solo al cerrar).
    pub every_days: u32,
    pub keep: u32,
    pub include_keys: bool,
    pub encrypt: bool,
    /// La contraseña está en el almacén de credenciales del sistema (opt-in).
    pub remember: bool,
    /// Última copia automática correcta (segundos UNIX).
    pub last: u64,
    /// Carpetas apartadas por «Sustituir» (`backups-safety/dumps-<ts>`): se
    /// conservan siempre las últimas `safety_keep` y las de menos de `safety_days` días.
    pub safety_keep: u32,
    pub safety_days: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { auto: false, dir: None, on_close: true, every_days: 7, keep: 5, include_keys: false, encrypt: false, remember: false, last: 0, safety_keep: 5, safety_days: 30 }
    }
}

impl Prefs {
    /// Limpia `backups-safety` según los ajustes (al arrancar y tras «Sustituir»).
    pub fn clean_safety(&self, data: &Path, now: u64, protect: Option<&Path>) -> std::io::Result<usize> {
        clean_safety(&data.join(SAFETY_DIR), self.safety_keep as usize, self.safety_days, now, protect)
    }
}

impl Prefs {
    /// ¿Toca copia periódica?
    pub fn due(&self, now: u64) -> bool {
        self.auto && self.dir.is_some() && self.every_days > 0 && now.saturating_sub(self.last) >= self.every_days as u64 * 86400
    }
}

/// Copia automática: crea, aplica la retención y devuelve la ruta. Si pide
/// cifrado y no hay contraseña guardada, no hace nada (`NeedPassword`).
pub fn run_auto(p: &Prefs, paths: &Paths, index: &Library, now: u64) -> Result<(PathBuf, Manifest), Error> {
    let dir = p.dir.clone().ok_or(Error::NotBackup)?;
    if !dir.is_dir() {
        return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "backup folder unreachable")));
    }
    let pw = if p.encrypt { Some(age::secrecy::SecretString::from(keyring_get().ok_or(Error::NeedPassword)?)) } else { None };
    let out = create(&dir, paths, index, &Options { include_keys: p.include_keys, password: pw.as_ref().map(age::secrecy::ExposeSecret::expose_secret) }, now)?;
    retention(&dir, p.keep as usize)?;
    Ok(out)
}

#[cfg(any(windows, target_os = "linux"))]
fn keyring_entry() -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).ok()
}

/// Guarda la contraseña de las copias automáticas en el almacén del sistema.
pub fn keyring_set(pw: &str) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry().is_some_and(|e| e.set_password(pw).is_ok());
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = pw;
        false
    }
}

pub fn keyring_get() -> Option<String> {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry()?.get_password().ok();
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

pub fn keyring_forget() {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(e) = keyring_entry() {
        let _ = e.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pm3-bk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn dump(n: u8) -> Vec<u8> {
        let mut d = crate::mock::mock_dump();
        let _ = d.set_block_hex(1, &format!("{n:02X}").repeat(16));
        d.to_json().into_bytes()
    }

    /// Biblioteca de prueba: dos volcados (uno en subcarpeta), un hermano y una clave.
    fn setup(name: &str) -> (PathBuf, Paths, Library) {
        let base = tmp(name);
        let paths = Paths { dumps: base.join("data/dumps"), data: base.join("data") };
        std::fs::create_dir_all(paths.dumps.join("Oficina")).unwrap();
        std::fs::create_dir_all(paths.keys()).unwrap();
        std::fs::write(paths.dumps.join("a.json"), dump(1)).unwrap();
        std::fs::write(paths.dumps.join("Oficina/b.json"), dump(2)).unwrap();
        std::fs::write(paths.dumps.join("Oficina/b.notes.txt"), b"nota").unwrap();
        let k = crate::keystore::KeyEntry::new("FFFFFFFFFFFF", "Crypto1", "por defecto");
        std::fs::write(paths.keys().join("mfc.json"), serde_json::to_vec(&vec![k]).unwrap()).unwrap();
        let mut l = Library::default();
        for p in [paths.dumps.join("a.json"), paths.dumps.join("Oficina/b.json")] {
            let mut e = lib::inspect(&p).unwrap_or_else(|| panic!("inspect {p:?}"));
            e.label = "Portal".into();
            e.tags = vec!["trabajo".into()];
            l.entries.push(e);
        }
        std::fs::write(paths.index(), serde_json::to_vec(&l).unwrap()).unwrap();
        (base, paths, l)
    }

    /// Reescribe un zip en claro cambiando entradas (para simular manipulación).
    fn rewrite(src: &Path, dst: &Path, f: impl Fn(&str, Vec<u8>) -> Option<(String, Vec<u8>)>, extra: &[(&str, &[u8])]) {
        let mut z = zip::ZipArchive::new(std::fs::File::open(src).unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(dst).unwrap());
        for i in 0..z.len() {
            let mut e = z.by_index(i).unwrap();
            let name = e.name().unwrap().to_string();
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            if let Some((n, b)) = f(&name, b) {
                w.start_file(n.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(&b).unwrap();
            }
        }
        for (n, b) in extra {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn names_and_ownership() {
        assert_eq!(archive_stem(0, 0), "pm3-studio-backup-1970-01-01-0000");
        assert_eq!(archive_stem(86400 + 3600 * 13 + 60 * 7, 3600), "pm3-studio-backup-1970-01-02-1407");
        assert!(is_own_archive("pm3-studio-backup-2026-12-17-0930.zip"));
        assert!(is_own_archive("pm3-studio-backup-2026-12-17-0930-2.zip.age"));
        for bad in ["pm3-studio-backup-2026-12-17-0930.zip.part", "pm3-studio-backup-x.zip", "mis-fotos.zip", "pm3-studio-backup-2026-12-17-0930-.zip", "pm3-studio-backup-2026-12-17-0930.txt"] {
            assert!(!is_own_archive(bad), "{bad}");
        }
    }

    #[test]
    fn safe_paths() {
        assert!(safe_rel("dumps/Oficina/a.json").is_ok());
        for bad in ["../x", "dumps/../../x", "/etc/passwd", "C:/Windows/x", "dumps\\..\\x", "dumps//a", "dumps/./a", "", "dumps/con.", "a\0b", "dumps/CON.json", "dumps/nul", "dumps/com1.bin", "dumps/a?.bin", "dumps/a|b", "dumps/COM¹.bin", "dumps/lpt².txt", "dumps/com³", "dumps/CON .json", "dumps/nul  .bin", "dumps/PROGRA~1", "dumps/abcdef~12.txt", "dumps/Ab~1.j", "x~3/a.json"] {
            assert!(matches!(safe_rel(bad), Err(Error::UnsafePath(_))), "{bad}");
        }
        for ok in ["dumps/COM10.bin", "dumps/console.json", "dumps/a~b.json", "dumps/abcdefg~1.txt", "dumps/x~1.json", "dumps/~1.bin", "dumps/a~.bin"] {
            assert!(safe_rel(ok).is_ok(), "{ok}");
        }
    }

    /// Copia `arc` en `out` añadiendo entradas que también figuran en el manifiesto.
    fn inject(arc: &Path, out: &Path, extra: &[(&str, &[u8])]) {
        let sums: Vec<FileSum> = extra.iter().filter(|(n, _)| !n.ends_with('/')).map(|(n, b)| FileSum { path: n.to_string(), size: b.len() as u64, sha256: hex(&Sha256::digest(b)) }).collect();
        rewrite(arc, out, |n, b| {
            if n == MANIFEST {
                let mut m: Manifest = serde_json::from_slice(&b).unwrap();
                m.files.extend(sums.iter().cloned());
                Some((n.into(), serde_json::to_vec(&m).unwrap()))
            } else {
                Some((n.into(), b))
            }
        }, extra);
    }

    #[test]
    fn sec_replace_rejects_file_dir_prefix_conflict() {
        let (base, paths, l) = setup("prefix");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 5).unwrap();
        let evil = base.join("evil.zip");
        inject(&arc, &evil, &[("dumps/z", b"x"), ("dumps/z/b.json", b"y")]);
        assert!(matches!(preview(&evil, None, &base), Err(Error::UnsafePath(n)) if n == "dumps/z/b.json"));
        // También con otra capitalización (sistemas que no distinguen mayúsculas).
        inject(&arc, &evil, &[("dumps/Q", b"x"), ("dumps/q/b.json", b"y")]);
        assert!(matches!(restore(&evil, None, Mode::Replace, &paths, 6), Err(Error::UnsafePath(_))));
        assert!(paths.dumps.join("a.json").exists() && !paths.data.join(SAFETY_DIR).exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sec_replace_preserves_unbacked_files() {
        let (base, paths, l) = setup("unbacked");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 5).unwrap();
        let deep = paths.dumps.join("1/2/3/4/5");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.json"), dump(4)).unwrap();
        std::fs::create_dir_all(paths.dumps.join("sub")).unwrap();
        std::fs::write(paths.dumps.join("sub/.hidden"), b"oculto").unwrap();
        std::fs::create_dir_all(paths.dumps.join(".trash-pending")).unwrap();
        std::fs::write(paths.dumps.join(".trash-pending/x.bin"), b"t").unwrap();
        let o = restore(&arc, None, Mode::Replace, &paths, 6).unwrap();
        let prev = o.previous.expect("carpeta anterior apartada");
        assert!(prev.starts_with(paths.data.join(SAFETY_DIR)));
        assert_eq!(std::fs::read(prev.join("1/2/3/4/5/deep.json")).unwrap(), dump(4));
        assert_eq!(std::fs::read(prev.join("sub/.hidden")).unwrap(), b"oculto");
        assert!(!paths.dumps.join("1").exists() && !paths.dumps.join("sub").exists());
        assert!(paths.dumps.join(".trash-pending/x.bin").exists(), "lo oculto de la raíz sigue en su sitio");
        assert_eq!(std::fs::read(paths.dumps.join("a.json")).unwrap(), dump(1));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sec_dir_entry_with_data_rejected() {
        let (base, paths, l) = setup("direntry");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 5).unwrap();
        let evil = base.join("evil.zip");
        inject(&arc, &evil, &[("dumps/d/", &[0u8; 4096])]);
        assert!(matches!(preview(&evil, None, &base), Err(Error::Hash(n)) if n == "dumps/d/"));
        // Una carpeta vacía sigue siendo válida.
        inject(&arc, &evil, &[("dumps/d/", b"")]);
        assert!(preview(&evil, None, &base).is_ok());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sec_preview_counts_from_entries() {
        let (base, paths, l) = setup("counts");
        let (arc, m) = create(&base.join("out"), &paths, &l, &Options { include_keys: true, password: None }, 5).unwrap();
        let liar = base.join("liar.zip");
        rewrite(&arc, &liar, |n, b| {
            if n == MANIFEST {
                let mut m: Manifest = serde_json::from_slice(&b).unwrap();
                (m.dumps, m.siblings, m.folders, m.keys) = (999, 77, 55, 12345);
                Some((n.into(), serde_json::to_vec(&m).unwrap()))
            } else {
                Some((n.into(), b))
            }
        }, &[]);
        let pv = preview(&liar, None, &base).unwrap();
        assert_eq!((pv.manifest.dumps, pv.manifest.siblings, pv.manifest.folders, pv.manifest.keys), (m.dumps, m.siblings, m.folders, m.keys));
        assert_eq!((m.dumps, m.siblings, m.folders, m.keys), (2, 1, 1, 1));
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn sec_restore_ancestor_symlink() {
        let (base, paths, l) = setup("ancestor");
        std::fs::create_dir_all(paths.dumps.join("link/sub")).unwrap();
        std::fs::write(paths.dumps.join("link/sub/x.json"), dump(5)).unwrap();
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 5).unwrap();
        std::fs::remove_dir_all(paths.dumps.join("link")).unwrap();
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, paths.dumps.join("link")).unwrap();
        assert!(matches!(restore(&arc, None, Mode::Merge, &paths, 6), Err(Error::UnsafePath(_))));
        assert!(!outside.join("sub").exists(), "nada escrito fuera de la biblioteca");
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn sec_backup_file_perms() {
        use std::os::unix::fs::PermissionsExt;
        let (base, paths, l) = setup("perms");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: true, password: None }, 5).unwrap();
        assert_eq!(std::fs::metadata(&arc).unwrap().permissions().mode() & 0o777, 0o600);
        let o = restore(&arc, None, Mode::Replace, &paths, 6).unwrap();
        assert_eq!(std::fs::metadata(paths.data.join(SAFETY_DIR)).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(o.safety.unwrap()).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sec_tempfile_private_never_reuses() {
        let d = tmp("tempfile");
        let p = d.join("x.part");
        std::fs::write(&p, b"ajeno").unwrap();
        assert!(tempfile_private(&p).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"ajeno", "no se trunca un fichero existente");
        assert_ne!(unique_suffix(), unique_suffix());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn manifest_and_integrity() {
        let (base, paths, l) = setup("manifest");
        let (arc, m) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 1_000_000).unwrap();
        assert!(is_own_archive(arc.file_name().unwrap().to_str().unwrap()));
        assert_eq!((m.dumps, m.siblings, m.keys, m.folders), (2, 1, 0, 1));
        assert_eq!(m.app_version, env!("CARGO_PKG_VERSION"));
        assert!(m.files.iter().all(|f| f.sha256.len() == 64));
        let pv = preview(&arc, None, &base).unwrap();
        assert!(!pv.encrypted && !pv.has_keys);
        assert_eq!(pv.manifest, m);
        // Con claves
        let (arc2, m2) = create(&base.join("out"), &paths, &l, &Options { include_keys: true, password: None }, 1_000_000).unwrap();
        assert_ne!(arc, arc2);
        assert_eq!(m2.keys, 1);
        assert!(preview(&arc2, None, &base).unwrap().has_keys);
        // Contenido cambiado con el mismo manifiesto
        let bad = base.join("tampered.zip");
        rewrite(&arc, &bad, |n, b| Some((n.to_string(), if n == "dumps/a.json" { dump(9) } else { b })), &[]);
        assert!(matches!(preview(&bad, None, &base), Err(Error::Hash(n)) if n == "dumps/a.json"));
        // Fichero que falta / sobra
        rewrite(&arc, &bad, |n, b| (n != "dumps/a.json").then(|| (n.to_string(), b)), &[]);
        assert!(matches!(preview(&bad, None, &base), Err(Error::Hash(_))));
        rewrite(&arc, &bad, |n, b| Some((n.to_string(), b)), &[("dumps/extra.json", b"x")]);
        assert!(matches!(preview(&bad, None, &base), Err(Error::Hash(_))));
        // Versión de formato futura
        rewrite(&arc, &bad, |n, b| Some((n.to_string(), if n == MANIFEST { String::from_utf8(b).unwrap().replace("\"version\": 1", "\"version\": 99").into_bytes() } else { b })), &[]);
        assert!(matches!(preview(&bad, None, &base), Err(Error::NewerVersion(99))));
        // No es una copia
        std::fs::write(&bad, b"hola").unwrap();
        assert!(matches!(preview(&bad, None, &base), Err(Error::NotBackup)));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn zip_slip_rejected_and_nothing_written() {
        let (base, paths, l) = setup("slip");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: false, password: None }, 5).unwrap();
        let evil = base.join("evil.zip");
        for name in ["dumps/../../evil.bin", "/abs.bin", "C:/evil.bin", "dumps\\..\\evil.bin", "otra/cosa.json", "keys/../x.json"] {
            let payload = b"pwn".to_vec();
            let sum = FileSum { path: name.into(), size: 3, sha256: hex(&Sha256::digest(&payload)) };
            rewrite(&arc, &evil, |n, b| {
                if n == MANIFEST {
                    let mut m: Manifest = serde_json::from_slice(&b).unwrap();
                    m.files.push(sum.clone());
                    Some((n.into(), serde_json::to_vec(&m).unwrap()))
                } else {
                    Some((n.into(), b))
                }
            }, &[(name, &payload)]);
            let r = restore(&evil, None, Mode::Replace, &paths, 6);
            assert!(matches!(r, Err(Error::UnsafePath(_))), "{name}: {r:?}");
        }
        assert!(!base.join("evil.bin").exists() && !base.join("data/evil.bin").exists());
        assert!(paths.dumps.join("a.json").exists());
        assert!(!paths.data.join(SAFETY_DIR).exists(), "nada escrito antes de validar");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn merge_and_replace() {
        let (base, paths, l) = setup("restore");
        let (arc, _) = create(&base.join("out"), &paths, &l, &Options { include_keys: true, password: None }, 10).unwrap();
        // Merge sobre la misma biblioteca: todo duplicado.
        let o = restore(&arc, None, Mode::Merge, &paths, 11).unwrap();
        assert_eq!((o.added, o.safety.is_none()), (0, true));
        assert!(o.skipped >= 2);
        // Se cambia la biblioteca: b.json borrado, c.json nuevo, a.json con otro contenido.
        std::fs::remove_file(paths.dumps.join("Oficina/b.json")).unwrap();
        std::fs::write(paths.dumps.join("c.json"), dump(3)).unwrap();
        std::fs::write(paths.dumps.join("a.json"), dump(7)).unwrap();
        let mut cur = l.clone();
        cur.entries.retain(|e| e.path.ends_with("a.json"));
        cur.entries.push(lib::inspect(&paths.dumps.join("c.json")).unwrap());
        std::fs::write(paths.index(), serde_json::to_vec(&cur).unwrap()).unwrap();
        let o = restore(&arc, None, Mode::Merge, &paths, 12).unwrap();
        assert_eq!(o.added, 2, "b.json vuelve y a.json original se añade con otro nombre");
        assert!(paths.dumps.join("Oficina/b.json").exists() && paths.dumps.join("a (2).json").exists() && paths.dumps.join("c.json").exists());
        let idx = load_index(&paths.index());
        let b = idx.entries.iter().find(|e| e.path.ends_with("b.json")).unwrap();
        assert_eq!((b.label.as_str(), b.tags.clone()), ("Portal", vec!["trabajo".to_string()]));
        assert_eq!(idx.entries.len(), 4);
        // Replace: deja exactamente lo de la copia y guarda antes una copia de seguridad.
        let o = restore(&arc, None, Mode::Replace, &paths, 13).unwrap();
        let safety = o.safety.unwrap();
        assert!(safety.starts_with(paths.data.join(SAFETY_DIR)) && safety.exists());
        assert!(!paths.dumps.join("c.json").exists() && !paths.dumps.join("a (2).json").exists());
        assert_eq!(std::fs::read(paths.dumps.join("a.json")).unwrap(), dump(1));
        assert!(paths.dumps.join("Oficina/b.notes.txt").exists());
        let idx = load_index(&paths.index());
        assert_eq!(idx.entries.len(), 2);
        assert!(idx.entries.iter().all(|e| e.path.starts_with(&paths.dumps)));
        assert_eq!(crate::keystore::Store::load_from(&paths.keys()).count(), 1);
        // La copia de seguridad previa contiene la biblioteca reemplazada (c.json).
        assert!(preview(&safety, None, &base).unwrap().manifest.files.iter().any(|f| f.path == "dumps/c.json"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn stale_parts_and_truncation() {
        let d = tmp("parts");
        let own = "pm3-studio-backup-2026-12-15-1930.zip.part";
        for n in [own, "pm3-studio-backup-2026-12-15-1930-2.zip.age.part", "otro.zip.part", "pm3-studio-backup-x.zip.part", "pm3-studio-backup-2026-12-15-1930.zip"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        assert!(is_own_part(own) && !is_own_part("otro.zip.part") && !is_own_part("pm3-studio-backup-2026-12-15-1930.zip"));
        let now = crate::builds::now_secs();
        // Recién escritos: podrían ser de una copia en curso.
        assert_eq!(clean_parts(&d, now), 0);
        assert_eq!(clean_parts(&d, now + STALE_PART_SECS + 5), 2);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["otro.zip.part", "pm3-studio-backup-2026-12-15-1930.zip", "pm3-studio-backup-x.zip.part"]);
        let t = d.join("tree");
        std::fs::create_dir_all(&t).unwrap();
        for i in 0..5 {
            std::fs::write(t.join(format!("{i}.bin")), b"x").unwrap();
        }
        assert!(!walk_capped(&t, 5).2);
        let (files, _, cut) = walk_capped(&t, 4);
        assert!(cut && files.len() == 4);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn retention_keeps_newest_own_only() {
        let d = tmp("retention");
        let names = ["pm3-studio-backup-2026-01-01-0000.zip", "pm3-studio-backup-2026-01-02-0000.zip.age", "pm3-studio-backup-2026-01-03-0000.zip", "pm3-studio-backup-2026-01-03-0000-2.zip", "pm3-studio-backup-2026-01-03-0000-10.zip", "pm3-studio-backup-2026-01-04-0000.zip", "fotos.zip", "pm3-studio-backup-notes.txt"];
        for n in names {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        assert_eq!(retention(&d, 3).unwrap(), 3);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, vec!["fotos.zip", "pm3-studio-backup-2026-01-03-0000-10.zip", "pm3-studio-backup-2026-01-03-0000-2.zip", "pm3-studio-backup-2026-01-04-0000.zip", "pm3-studio-backup-notes.txt"]);
        assert_eq!(retention(&d, 0).unwrap(), 2, "keep 0 se trata como 1");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn safety_folder_names() {
        assert_eq!(safety_folder_stamp("dumps-1700000000"), Some((1_700_000_000, 1)));
        assert_eq!(safety_folder_stamp("dumps-1700000000-12"), Some((1_700_000_000, 12)));
        for bad in ["dumps-", "dumps-12a", "dumps-1-", "dumps-1-2-3", "dumps-1-x", "Dumps-1", "xdumps-1", "dumps-+1", "dumps-1700000000.zip", "dumps-١٢"] {
            assert_eq!(safety_folder_stamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn sec_clean_safety_keeps_recent_and_protected() {
        let d = tmp("safety-clean");
        let day = 86400;
        let now = 1000 * day;
        let mk = |n: &str| {
            std::fs::create_dir_all(d.join(n).join("sub")).unwrap();
            std::fs::write(d.join(n).join("sub").join("a.json"), b"x").unwrap();
        };
        // 7 viejas (de 100 a 106 días), una reciente, la recién creada (vieja por su nombre) y extrañas.
        for i in 0..7u64 {
            mk(&format!("dumps-{}", now - (100 + i) * day));
        }
        mk(&format!("dumps-{}-2", now - 100 * day));
        mk(&format!("dumps-{}", now - 2 * day));
        let just = d.join(format!("dumps-{}", now - 500 * day));
        mk(&format!("dumps-{}", now - 500 * day));
        mk("dumps-mias");
        mk("otra-carpeta");
        std::fs::write(d.join(format!("dumps-{}", now - 900 * day)), b"fichero, no carpeta").unwrap();
        std::fs::write(d.join("pm3-studio-backup-2020-01-01-0000.zip"), b"x").unwrap();
        // Se quedan: las 5 más recientes (la de hace 2 días, la -2 y las de 100, 101, 102 días),
        // la protegida y todo lo que no es una carpeta `dumps-<ts>`.
        assert_eq!(clean_safety(&d, 5, 30, now, Some(&just)).unwrap(), 4);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        let mut want = vec![format!("dumps-{}", now - 2 * day), format!("dumps-{}", now - 100 * day), format!("dumps-{}-2", now - 100 * day), format!("dumps-{}", now - 101 * day), format!("dumps-{}", now - 102 * day), format!("dumps-{}", now - 500 * day), format!("dumps-{}", now - 900 * day), "dumps-mias".into(), "otra-carpeta".into(), "pm3-studio-backup-2020-01-01-0000.zip".into()];
        want.sort();
        assert_eq!(left, want);
        // Con 0 se conserva al menos la más reciente; las de menos de N días, siempre.
        assert_eq!(clean_safety(&d, 0, 1, now, None).unwrap(), 5);
        assert_eq!(clean_safety(&d, 0, 1, now, None).unwrap(), 0);
        assert!(d.join(format!("dumps-{}", now - 2 * day)).exists());
        // Carpeta inexistente: nada.
        assert_eq!(clean_safety(&d.join("no"), 5, 30, now, None).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn sec_clean_safety_never_follows_symlinks() {
        let d = tmp("safety-link");
        let outside = d.join("fuera");
        std::fs::create_dir_all(outside.join("dentro")).unwrap();
        std::fs::write(outside.join("dentro").join("x"), b"x").unwrap();
        let safety = d.join("backups-safety");
        std::fs::create_dir_all(&safety).unwrap();
        std::os::unix::fs::symlink(&outside, safety.join("dumps-1")).unwrap();
        std::fs::create_dir_all(safety.join("dumps-2")).unwrap();
        std::os::unix::fs::symlink(outside.join("dentro"), safety.join("dumps-2").join("enlace")).unwrap();
        std::fs::create_dir_all(safety.join("dumps-3")).unwrap();
        assert_eq!(clean_safety(&safety, 1, 0, 10_000_000, None).unwrap(), 1);
        assert!(outside.join("dentro").join("x").exists(), "nada fuera se toca");
        assert!(safety.join("dumps-1").symlink_metadata().is_ok(), "el enlace no se borra");
        assert!(!safety.join("dumps-2").exists());
        // La propia carpeta como enlace: no se recorre.
        let link = d.join("safety-link");
        std::os::unix::fs::symlink(&safety, &link).unwrap();
        assert_eq!(clean_safety(&link, 0, 0, 10_000_000, None).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sec_backup_scrypt_work_factor_capped() {
        const { assert!(WORK_FACTOR <= MAX_WORK_FACTOR) };
        let enc = encrypt_bytes(b"hola", "pw").unwrap();
        assert_eq!(decrypt_bytes(&enc, "pw").unwrap(), b"hola");
        // Cabecera que exige 2^(tope+1): se rechaza sin calcular scrypt.
        let at = enc.windows(10).position(|w| w == b"-> scrypt ").unwrap();
        let end = at + enc[at..].iter().position(|&b| b == b'\n').unwrap();
        let sp = at + enc[at..end].iter().rposition(|&b| b == b' ').unwrap();
        let mut bad = enc.clone();
        bad.splice(sp + 1..end, (MAX_WORK_FACTOR + 1).to_string().into_bytes());
        let start = std::time::Instant::now();
        assert!(decrypt_bytes(&bad, "pw").is_err());
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn encrypted_round_trip_and_failures() {
        let (base, paths, l) = setup("crypt");
        let pw = "correcto caballo pila grapa";
        let (arc, m) = create(&base.join("out"), &paths, &l, &Options { include_keys: true, password: Some(pw) }, 20).unwrap();
        assert!(arc.to_string_lossy().ends_with(".zip.age"));
        let raw = std::fs::read(&arc).unwrap();
        assert!(raw.starts_with(b"age-encryption.org/v1\n-> scrypt "), "cabecera age v1 con scrypt");
        assert!(!raw.windows(13).any(|w| w == b"manifest.json"), "nada en claro");
        let pv = preview(&arc, Some(pw), &base).unwrap();
        assert!(pv.encrypted && pv.has_keys);
        assert_eq!(pv.manifest, m);
        let leftovers = |d: &Path| std::fs::read_dir(d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".restore-"));
        assert!(!leftovers(&paths.data) && !leftovers(&base));
        assert!(matches!(preview(&arc, None, &base), Err(Error::NeedPassword)));
        assert!(matches!(preview(&arc, Some("otra"), &base), Err(Error::WrongPassword)));
        // Manipulado en mitad del cuerpo
        let bad = base.join("bad.zip.age");
        let mut t = raw.clone();
        let mid = t.len() - 40;
        t[mid] ^= 1;
        std::fs::write(&bad, &t).unwrap();
        assert!(matches!(preview(&bad, Some(pw), &base), Err(Error::Corrupt)));
        // Cabecera manipulada (MAC de cabecera)
        let mut h = raw.clone();
        h[30] ^= 1;
        std::fs::write(&bad, &h).unwrap();
        assert!(preview(&bad, Some(pw), &base).is_err());
        // Truncado
        std::fs::write(&bad, &raw[..raw.len() - 10]).unwrap();
        assert!(matches!(preview(&bad, Some(pw), &base), Err(Error::Corrupt)));
        // Contraseña errónea al restaurar: nada cambia.
        std::fs::write(paths.dumps.join("c.json"), dump(3)).unwrap();
        assert!(matches!(restore(&arc, Some("mal"), Mode::Replace, &paths, 21), Err(Error::WrongPassword)));
        assert!(matches!(restore(&bad, Some(pw), Mode::Replace, &paths, 21), Err(Error::Corrupt)));
        assert!(paths.dumps.join("c.json").exists() && !paths.data.join(SAFETY_DIR).exists());
        assert!(!leftovers(&paths.data));
        // Restaurar con la buena
        let o = restore(&arc, Some(pw), Mode::Replace, &paths, 22).unwrap();
        assert!(o.safety.is_some() && !paths.dumps.join("c.json").exists());
        assert!(!leftovers(&paths.data));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn auto_due_and_skip_without_password() {
        let mut p = Prefs::default();
        assert!(!p.auto && p.keep == 5 && !p.include_keys && !p.encrypt && !p.remember);
        assert!(!p.due(10 * 86400));
        p.auto = true;
        p.dir = Some(PathBuf::from("x"));
        p.last = 86400;
        assert!(!p.due(2 * 86400) && p.due(8 * 86400));
        let (base, paths, l) = setup("auto");
        p.dir = Some(base.join("nas-missing"));
        assert!(matches!(run_auto(&p, &paths, &l, 1), Err(Error::Io(_))));
        std::fs::create_dir_all(base.join("nas")).unwrap();
        p.dir = Some(base.join("nas"));
        let (got, m) = run_auto(&p, &paths, &l, 1).unwrap();
        assert!(!m.truncated);
        assert!(got.exists() && is_own_archive(got.file_name().unwrap().to_str().unwrap()));
        let _ = std::fs::remove_dir_all(base);
    }
}
