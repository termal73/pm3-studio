//! Builds de proxmarkbuilds.org: comprobación de la última versión, descarga,
//! extracción y comparación con lo instalado (cliente, bootrom y OS).

use crate::parse::hw::{HwVersion, version_sha};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const LATEST_URL: &str = "https://www.proxmarkbuilds.org/latest/rrg_other.php";
pub const LISTING_URL: &str = "https://u533973-sub1.your-storagebox.de/rrg_other/";
pub const AUTH_USER: &str = "u533973-sub1";
pub const AUTH_PASS: &str = "publicAccess1!";
pub const BUNDLED_SHA: &str = "da509461b734a61994f8e430e3151e9084bf9718";
pub const CACHE_SECS: u64 = 6 * 3600;
/// Tope de descarga de un build (los reales pesan decenas de MB).
pub const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

/// Un archivo `rrg_other-YYYYMMDD-<sha>.7z`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BuildRef {
    pub name: String,
    pub date: (i32, u32, u32),
    pub sha: String,
}

impl BuildRef {
    pub fn parse(file: &str) -> Option<BuildRef> {
        let base = file.rsplit('/').next()?.trim_end_matches(".7z");
        let rest = base.strip_prefix("rrg_other-")?;
        let (d, sha) = rest.split_once('-')?;
        if d.len() != 8 || !d.chars().all(|c| c.is_ascii_digit()) || sha.len() < 7 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(BuildRef {
            name: base.to_string(),
            date: (d[0..4].parse().ok()?, d[4..6].parse().ok()?, d[6..8].parse().ok()?),
            sha: sha.to_lowercase(),
        })
    }
    /// `name` y `sha` coinciden con el patrón `rrg_other-YYYYMMDD-<hex>` (se usan en rutas y URLs).
    pub fn is_valid(&self) -> bool {
        BuildRef::parse(&self.name).is_some_and(|b| b.name == self.name && b.sha == self.sha && self.sha.len() <= 40)
    }
    pub fn short_sha(&self) -> &str {
        &self.sha[..self.sha.len().min(9)]
    }
    pub fn date_str(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.date.0, self.date.1, self.date.2)
    }
    pub fn url(&self) -> String {
        format!("{LISTING_URL}{}.7z", self.name)
    }
}

/// Días desde 1970 (calendario gregoriano proléptico) para restar fechas.
pub fn days(d: (i32, u32, u32)) -> i64 {
    let (y, m, dd) = (d.0 as i64, d.1 as i64, d.2 as i64);
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + dd - 719469
}

/// Versión leída de un texto tipo `Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:13:45 567cf9c5f`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    pub sha: Option<String>,
    pub date: Option<(i32, u32, u32)>,
    pub iceman: bool,
}

pub fn parse_version(s: &str) -> VersionInfo {
    let date = s.split_whitespace().find_map(|w| {
        let p: Vec<&str> = w.split('-').collect();
        (p.len() == 3 && p[0].len() == 4 && p.iter().all(|x| x.chars().all(|c| c.is_ascii_digit())))
            .then(|| Some((p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?)))
            .flatten()
    });
    VersionInfo { sha: version_sha(s), date, iceman: s.contains("Iceman") || s.contains("RRG") }
}

fn sha_eq(a: &str, b: &str) -> bool {
    let n = a.len().min(b.len());
    n >= 7 && a[..n].eq_ignore_ascii_case(&b[..n])
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mismatch {
    BootromVsOs,
    ClientVsFirmware,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    UpToDate,
    Available { current_sha: Option<String>, current_date: Option<(i32, u32, u32)>, latest: BuildRef, days_newer: Option<i64>, notes: Vec<Mismatch> },
    Mismatch(Vec<Mismatch>),
    /// Firmware no Iceman, ilegible, o equipo 2D2D:504D.
    Unknown,
    Offline { cached: Option<BuildRef>, checked_at: Option<u64> },
}

impl UpdateState {
    pub fn compare_url(old: &str, new: &str) -> String {
        format!("https://github.com/RfidResearchGroup/proxmark3/compare/{old}...{new}")
    }
}

/// Decide el estado de actualización.
/// - `device`: `hw version` del equipo conectado (si lo hay).
/// - `legacy`: el equipo enumera como 2D2D:504D (firmware antiguo).
/// - `client`: cadena de versión del cliente local.
pub fn evaluate(device: Option<&HwVersion>, legacy: bool, client: Option<&str>, latest: Option<&BuildRef>) -> UpdateState {
    if legacy {
        return UpdateState::Unknown;
    }
    let os = device.and_then(|d| d.os.as_deref()).map(parse_version);
    let boot = device.and_then(|d| d.bootrom.as_deref()).map(parse_version);
    let cli = client.map(parse_version);
    if device.is_some() && os.as_ref().and_then(|v| v.sha.as_ref()).is_none() {
        return UpdateState::Unknown;
    }
    let mut notes = Vec::new();
    if let (Some(b), Some(o)) = (&boot, &os) {
        match (&b.sha, &o.sha) {
            (Some(bs), Some(os_)) if !sha_eq(bs, os_) => notes.push(Mismatch::BootromVsOs),
            (None, Some(_)) => notes.push(Mismatch::BootromVsOs),
            _ => {}
        }
    }
    if let (Some(c), Some(o)) = (&cli, &os)
        && let (Some(cs), Some(os_)) = (&c.sha, &o.sha)
        && !sha_eq(cs, os_)
    {
        notes.push(Mismatch::ClientVsFirmware);
    }
    let Some(latest) = latest else {
        return if notes.is_empty() { UpdateState::Offline { cached: None, checked_at: None } } else { UpdateState::Mismatch(notes) };
    };
    // Lo que se compara con la última: el firmware si hay equipo, si no el cliente.
    let current = os.clone().or(cli.clone());
    let Some(cur) = current else { return UpdateState::Unknown };
    let matches_latest = |v: &VersionInfo| v.sha.as_deref().is_some_and(|s| sha_eq(s, &latest.sha));
    let all_latest = matches_latest(&cur)
        && boot.as_ref().is_none_or(matches_latest)
        && cli.as_ref().is_none_or(matches_latest);
    if all_latest {
        return UpdateState::UpToDate;
    }
    let newer = match cur.date {
        Some(d) => days(latest.date) - days(d),
        None => 1,
    };
    if !matches_latest(&cur) && newer > 0 {
        return UpdateState::Available {
            current_sha: cur.sha.clone(),
            current_date: cur.date,
            latest: latest.clone(),
            days_newer: cur.date.map(|_| newer),
            notes,
        };
    }
    if !notes.is_empty() {
        return UpdateState::Mismatch(notes);
    }
    // El cliente va por detrás del firmware (o al revés) aunque el firmware sea el último.
    if cli.as_ref().is_some_and(|c| !matches_latest(c)) && device.is_some() {
        return UpdateState::Mismatch(vec![Mismatch::ClientVsFirmware]);
    }
    UpdateState::UpToDate
}

// ---------------------------------------------------------------------------
// Red
// ---------------------------------------------------------------------------

fn agent(redirects: u32) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(redirects)
        .https_only(true)
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(60))
        .user_agent("pm3-studio")
        .build()
}

fn basic_auth() -> String {
    use base64::Engine;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{AUTH_USER}:{AUTH_PASS}")))
}

/// Lee la redirección de `latest/rrg_other.php`; si falla, lista el directorio.
pub fn fetch_latest() -> Result<BuildRef, String> {
    let via_redirect = || -> Option<BuildRef> {
        let r = match agent(0).get(LATEST_URL).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(_) => return None,
        };
        r.header("location").and_then(BuildRef::parse)
    };
    if let Some(b) = via_redirect() {
        return Ok(b);
    }
    let body = agent(5)
        .get(LISTING_URL)
        .set("Authorization", &basic_auth())
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    latest_from_listing(&body).ok_or_else(|| "listing".into())
}

pub fn latest_from_listing(html: &str) -> Option<BuildRef> {
    html.split(['"', '\'', '>', '<'])
        .filter(|s| s.starts_with("rrg_other-") && s.ends_with(".7z"))
        .filter_map(BuildRef::parse)
        .max_by(|a, b| a.date.cmp(&b.date).then(a.name.cmp(&b.name)))
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct UpdateCache {
    pub checked_at: u64,
    pub latest: Option<BuildRef>,
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cache_path() -> PathBuf {
    crate::platform::data_dir().join("update_cache.json")
}

pub fn load_cache() -> UpdateCache {
    let mut c: UpdateCache = std::fs::read_to_string(cache_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    // La caché está en disco: no se fía de un nombre que acabaría en una ruta.
    if c.latest.as_ref().is_some_and(|b| !b.is_valid()) {
        c.latest = None;
    }
    c
}

pub fn save_cache(c: &UpdateCache) {
    if let Ok(s) = serde_json::to_string(c) {
        let _ = std::fs::write(cache_path(), s);
    }
}

/// Consulta con caché de 6 h (`force` la ignora). Devuelve (build, consultado_en, desde_red).
pub fn latest_cached(force: bool) -> (Option<BuildRef>, u64, bool) {
    let cache = load_cache();
    if !force && cache.latest.is_some() && now_secs().saturating_sub(cache.checked_at) < CACHE_SECS {
        return (cache.latest, cache.checked_at, false);
    }
    match fetch_latest() {
        Ok(b) => {
            let c = UpdateCache { checked_at: now_secs(), latest: Some(b.clone()) };
            save_cache(&c);
            (Some(b), c.checked_at, true)
        }
        Err(_) => (cache.latest, cache.checked_at, false),
    }
}

/// Progreso de una descarga/extracción (0..1) y texto.
pub type ProgressFn<'a> = &'a dyn Fn(f32, &str);

pub fn download(build: &BuildRef, dest: &Path, cancel: &Arc<AtomicBool>, progress: ProgressFn) -> Result<(), String> {
    if !build.is_valid() {
        return Err("invalid build name".into());
    }
    let resp = agent(5)
        .get(&build.url())
        .set("Authorization", &basic_auth())
        .call()
        .map_err(|e| e.to_string())?;
    let total: Option<u64> = resp.header("content-length").and_then(|s| s.parse().ok());
    if total.is_some_and(|t| t > MAX_DOWNLOAD) {
        return Err("download too large".into());
    }
    let tmp = dest.with_extension("part");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut r = resp.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err("cancel".into());
        }
        let n = r.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > MAX_DOWNLOAD {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err("download too large".into());
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        let mb = format!("{:.1} MB", got as f64 / 1_048_576.0);
        progress(total.map(|t| got as f32 / t as f32).unwrap_or(0.0), &mb);
    }
    drop(f);
    if total.is_some_and(|t| t != got) {
        let _ = std::fs::remove_file(&tmp);
        return Err("truncated download".into());
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Extrae el .7z en `out` (carpeta versionada). Se extrae en `<out>.partial` y solo al terminar pasa a
/// llamarse `out`: una extracción fallida o cancelada no deja un build que parezca instalado.
pub fn extract(archive: &Path, out: &Path, cancel: &Arc<AtomicBool>, progress: ProgressFn) -> Result<(), String> {
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(PARTIAL);
    let tmp = PathBuf::from(tmp);
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|e| e.to_string())?;
    }
    let r = extract_into(archive, &tmp, cancel, progress).and_then(|()| {
        // Resto incompleto de una versión anterior.
        if out.exists() {
            std::fs::remove_dir_all(out).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, out).map_err(|e| e.to_string())
    });
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

/// Sufijo de la carpeta de una extracción a medias (también queda si la aplicación se cierra).
pub const PARTIAL: &str = ".partial";

fn extract_into(archive: &Path, out: &Path, cancel: &Arc<AtomicBool>, progress: ProgressFn) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let total = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(1).max(1) as f32;
    let mut done = 0f32;
    let cancel = cancel.clone();
    // Sin límites la librería descomprime lo que declare el fichero (bomba de compresión).
    let limits = sevenz_rust2::ExtractLimits::new().max_total_size(4 << 30).max_entries(100_000).max_memory_kb(1 << 20);
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    sevenz_rust2::decompress_with_extract_fn_password_and_limits(file, out, sevenz_rust2::Password::empty(), limits, |entry, reader, dest| {
        if cancel.load(Ordering::SeqCst) {
            return Ok(false);
        }
        done += entry.compressed_size as f32;
        progress((done / total).min(1.0), entry.name());
        sevenz_rust2::default_entry_extract_fn(entry, reader, dest)
    })
    .map_err(|e| e.to_string())?;
    if cancel.load(Ordering::SeqCst) {
        return Err("cancel".into());
    }
    Ok(())
}

/// commands.json del commit del build (para el explorador de órdenes).
pub fn fetch_commands_json(sha: &str, out: &Path) -> Result<(), String> {
    if !crate::linux_setup::valid_sha(sha) {
        return Err("invalid sha".into());
    }
    let url = format!("https://raw.githubusercontent.com/RfidResearchGroup/proxmark3/{sha}/doc/commands.json");
    let body = agent(5).get(&url).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    std::fs::write(out.join("commands.json"), body).map_err(|e| e.to_string())
}

/// Carpeta de un build ya extraído.
pub fn build_dir(b: &BuildRef) -> PathBuf {
    crate::platform::builds_dir().join(&b.name)
}

/// Un build cuenta como instalado si tiene las dos imágenes y el cliente (los builds son de Windows):
/// las versiones anteriores podían dejar una carpeta a medias.
pub fn is_installed(dir: &Path) -> bool {
    crate::platform::firmware_in(dir).is_some() && [dir.to_path_buf(), dir.join("client")].iter().any(|d| d.join("proxmark3.exe").is_file())
}

/// Lee el SHA del nombre de una carpeta de build (`rrg_other-YYYYMMDD-<sha>`).
#[cfg(test)]
pub fn sha_of_dir(dir: &Path) -> Option<String> {
    let mut p = Some(dir);
    while let Some(d) = p {
        if let Some(b) = d.file_name().and_then(|n| n.to_str()).and_then(BuildRef::parse) {
            return Some(b.sha);
        }
        p = d.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;
    use crate::parse::hw::parse_hw_version;

    const CUR: &str = "Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:13:45 567cf9c5f";
    const OLD: &str = "Iceman/master/v4.20469-121-g3f5e8b2a1 2025-03-14 10:02:11 1a2b3c4d5";

    fn latest() -> BuildRef {
        BuildRef::parse("https://u533973-sub1:publicAccess1%21@u533973-sub1.your-storagebox.de/rrg_other/rrg_other-20260802-da509461b734a61994f8e430e3151e9084bf9718.7z").unwrap()
    }

    fn dev(boot: &str, os: &str) -> HwVersion {
        HwVersion { bootrom: Some(boot.into()), os: Some(os.into()), ..Default::default() }
    }

    #[test]
    fn parse_build_names() {
        let b = latest();
        assert_eq!(b.date, (2026, 8, 2));
        assert_eq!(b.short_sha(), "da509461b");
        assert_eq!(b.url(), "https://u533973-sub1.your-storagebox.de/rrg_other/rrg_other-20260802-da509461b734a61994f8e430e3151e9084bf9718.7z");
        assert!(BuildRef::parse("pm3-bootrom.7z").is_none());
        let html = "<a href=\"rrg_other-20260701-aaaaaaa1111.7z\">x</a><a href=\"rrg_other-20260802-da509461b734a61994f8e430e3151e9084bf9718.7z\">y</a>";
        assert_eq!(latest_from_listing(html).unwrap().date, (2026, 8, 2));
    }

    #[test]
    fn version_parsing() {
        let v = parse_version(CUR);
        assert_eq!(v.sha.as_deref(), Some("da509461b"));
        assert_eq!(v.date, Some((2026, 8, 2)));
        assert!(v.iceman);
        let l = parse_version("Proxmark3 RFID instrument v2.3.0 (2016-11-24)");
        assert_eq!(l.sha, None);
        assert!(!l.iceman);
        assert_eq!(days((2026, 8, 2)) - days((2025, 3, 14)), 506);
    }

    #[test]
    fn up_to_date_with_real_hw_version() {
        let v = parse_hw_version(&to_plain_lines(include_str!("../tests/samples/hw_version.ansi.txt"))).unwrap();
        assert_eq!(evaluate(Some(&v), false, v.client.as_deref(), Some(&latest())), UpdateState::UpToDate);
    }

    #[test]
    fn older_build_offers_update() {
        let d = dev(OLD, OLD);
        match evaluate(Some(&d), false, Some(OLD), Some(&latest())) {
            UpdateState::Available { days_newer, current_sha, notes, .. } => {
                assert_eq!(days_newer, Some(506));
                assert_eq!(current_sha.as_deref(), Some("3f5e8b2a1"));
                assert!(notes.is_empty());
            }
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn bootrom_differs_from_os() {
        let d = dev(OLD, CUR);
        assert_eq!(evaluate(Some(&d), false, Some(CUR), Some(&latest())), UpdateState::Mismatch(vec![Mismatch::BootromVsOs]));
        // Sin red también se detecta.
        assert_eq!(evaluate(Some(&d), false, Some(CUR), None), UpdateState::Mismatch(vec![Mismatch::BootromVsOs]));
    }

    #[test]
    fn client_differs_from_firmware() {
        let d = dev(CUR, CUR);
        assert_eq!(evaluate(Some(&d), false, Some(OLD), Some(&latest())), UpdateState::Mismatch(vec![Mismatch::ClientVsFirmware]));
    }

    #[test]
    fn legacy_and_unparseable() {
        assert_eq!(evaluate(None, true, Some(CUR), Some(&latest())), UpdateState::Unknown);
        let d = dev("bootrom: r1/2014", "os: r2 2014-05-12");
        assert_eq!(evaluate(Some(&d), false, Some(CUR), Some(&latest())), UpdateState::Unknown);
    }

    #[test]
    fn client_only_and_offline() {
        assert_eq!(evaluate(None, false, Some(CUR), Some(&latest())), UpdateState::UpToDate);
        assert!(matches!(evaluate(None, false, Some(OLD), Some(&latest())), UpdateState::Available { .. }));
        assert!(matches!(evaluate(None, false, Some(CUR), None), UpdateState::Offline { .. }));
        assert_eq!(UpdateState::compare_url("3f5e8b2a1", "da509461b"), "https://github.com/RfidResearchGroup/proxmark3/compare/3f5e8b2a1...da509461b");
    }

    #[test]
    fn sec_failed_extraction_is_not_installed() {
        let dir = std::env::temp_dir().join(format!("pm3partial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (archive, out, partial) = (dir.join("b.7z"), dir.join("b"), dir.join("b.partial"));
        {
            let mut w = sevenz_rust2::ArchiveWriter::create(&archive).unwrap();
            for name in ["client/a.txt", "client/b.txt"] {
                w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(&b"x"[..])).unwrap();
            }
            w.finish().unwrap();
        }
        // Cancelada tras el primer fichero.
        let cancel = Arc::new(AtomicBool::new(false));
        let r = extract(&archive, &out, &cancel, &|_, _| cancel.store(true, Ordering::SeqCst));
        assert_eq!(r, Err("cancel".into()));
        assert!(!out.exists() && !partial.exists());
        // Archivo dañado.
        let good = std::fs::read(&archive).unwrap();
        std::fs::write(&archive, &good[..good.len() - 4]).unwrap();
        let go = Arc::new(AtomicBool::new(false));
        assert!(extract(&archive, &out, &go, &|_, _| {}).is_err());
        assert!(!out.exists() && !partial.exists());
        // Restos de un cierre a medias: se descartan y el build queda completo.
        std::fs::create_dir_all(&partial).unwrap();
        std::fs::write(partial.join("viejo.txt"), "x").unwrap();
        std::fs::write(&archive, &good).unwrap();
        extract(&archive, &out, &go, &|_, _| {}).unwrap();
        assert!(out.join("client/a.txt").is_file() && out.join("client/b.txt").is_file());
        assert!(!out.join("viejo.txt").exists() && !partial.exists());
        // Una carpeta a medias de una versión anterior no cuenta y se sustituye.
        assert!(!is_installed(&out));
        std::fs::write(out.join("viejo.txt"), "x").unwrap();
        extract(&archive, &out, &go, &|_, _| {}).unwrap();
        assert!(!out.join("viejo.txt").exists());
        for f in ["bootrom.elf", "fullimage.elf", "proxmark3.exe"] {
            assert!(!is_installed(&out), "{f}");
            std::fs::write(out.join("client").join(f), "x").unwrap();
        }
        assert!(is_installed(&out));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha_from_build_dir() {
        let p = Path::new("/x/builds/rrg_other-20260802-da509461b734a61994f8e430e3151e9084bf9718/client");
        assert_eq!(sha_of_dir(p).as_deref(), Some(BUNDLED_SHA));
    }

    #[test]
    fn sec_build_ref_rejects_path_tricks() {
        let ok = latest();
        assert!(ok.is_valid());
        let mut bad = ok.clone();
        bad.name = "../../x".into();
        assert!(!bad.is_valid());
        let mut bad2 = ok.clone();
        bad2.sha = "da509461b".into();
        assert!(!bad2.is_valid());
        assert!(BuildRef::parse("rrg_other-20260802-../../etc").is_none());
        assert!(download(&bad, Path::new("x"), &Arc::new(AtomicBool::new(false)), &|_, _| {}).is_err());
    }

    #[test]
    fn sec_credentials_not_in_url_or_errors() {
        let u = latest().url();
        assert!(!u.contains(AUTH_PASS) && !u.contains('@'));
        assert!(LISTING_URL.starts_with("https://") && LATEST_URL.starts_with("https://"));
    }
}
