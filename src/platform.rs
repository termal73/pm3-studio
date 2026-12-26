//! Diferencias entre Windows y Linux: rutas de datos, ubicación del cliente,
//! variables de entorno y creación de procesos sin ventana.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const IS_WINDOWS: bool = cfg!(windows);

/// Nombre de la carpeta de datos.
pub const DATA_DIR_NAME: &str = "pm3-studio";
/// Nombre anterior de la carpeta de datos (la app se llamaba pm3gui).
const LEGACY_DATA_DIR_NAME: &str = "pm3gui";

/// Lee `PM3STUDIO_<name>`; si no está, acepta el nombre antiguo `PM3GUI_<name>`.
pub fn env_var(name: &str) -> Option<String> {
    std::env::var(format!("PM3STUDIO_{name}")).or_else(|_| std::env::var(format!("PM3GUI_{name}"))).ok()
}

/// `env_var(name) == "1"`.
pub fn env_flag(name: &str) -> bool {
    env_var(name).as_deref() == Some("1")
}

/// `%LOCALAPPDATA%\pm3-studio` en Windows, `~/.local/share/pm3-studio` en Linux.
pub fn data_dir() -> PathBuf {
    // Las pruebas nunca escriben en la carpeta real del usuario.
    #[cfg(test)]
    {
        let d = std::env::temp_dir().join("pm3-studio-test-data");
        let _ = std::fs::create_dir_all(&d);
        d
    }
    #[cfg(not(test))]
    {
        // Carpeta alternativa (pruebas e2e, instalaciones portables).
        if let Some(d) = env_var("DATA_DIR") {
            let d = PathBuf::from(d);
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
        let base = directories::BaseDirs::new()
            .map(|b| b.data_local_dir().to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(DATA_DIR_NAME);
        migrate_legacy_dir(&base.join(LEGACY_DATA_DIR_NAME), &d);
        let _ = std::fs::create_dir_all(&d);
        d
    }
}

/// Si `new` no existe y `old` sí, mueve los datos de `old` a `new`: primero
/// intenta renombrar; si falla (otro volumen, permisos), copia y renombra
/// `old` a `old.migrated`. Corrige en `config.json` las rutas que apuntaban
/// a `old` (p. ej. el cliente dentro de `builds/`). Devuelve `true` si migró.
pub fn migrate_legacy_dir(old: &Path, new: &Path) -> bool {
    if new.exists() || !old.is_dir() {
        return false;
    }
    if std::fs::rename(old, new).is_err() {
        if copy_dir(old, new).is_err() {
            let _ = std::fs::remove_dir_all(new);
            return false;
        }
        let mut done = old.as_os_str().to_owned();
        done.push(".migrated");
        let _ = std::fs::rename(old, PathBuf::from(done));
    }
    let cfg = new.join("config.json");
    if let (Ok(text), Some(o), Some(n)) = (std::fs::read_to_string(&cfg), old.to_str(), new.to_str()) {
        let esc = |s: &str| serde_json::to_string(s).unwrap_or_default().trim_matches('"').to_string();
        let fixed = text.replace(&esc(o), &esc(n));
        if fixed != text {
            let _ = std::fs::write(&cfg, fixed);
        }
    }
    true
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dst)?;
        } else {
            std::fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

static NEUTRAL_PATHS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Modo capturas (e2e): a partir de aquí `shown` oculta las rutas reales.
pub fn set_neutral_paths(on: bool) {
    NEUTRAL_PATHS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Texto tal como se muestra en pantalla. En modo capturas sustituye la
/// carpeta de datos, la temporal, la personal y el nombre de usuario por
/// equivalentes neutros, para que ninguna captura enseñe rutas reales.
pub fn shown(s: &str) -> String {
    if !NEUTRAL_PATHS.load(std::sync::atomic::Ordering::Relaxed) {
        return s.to_string();
    }
    let (data, tmp, home) = if IS_WINDOWS {
        (r"%LOCALAPPDATA%\pm3-studio", "%TEMP%", "C:")
    } else {
        ("~/.local/share/pm3-studio", "/tmp", "~")
    };
    let mut pairs: Vec<(String, String)> = Vec::new();
    let trim = |p: PathBuf| p.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    pairs.push((trim(data_dir()), data.into()));
    pairs.push((trim(std::env::temp_dir()), tmp.into()));
    if let Some(h) = home_dir() {
        pairs.push((trim(h), home.into()));
    }
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
    neutralize(s, &pairs, &user)
}

fn neutralize(s: &str, pairs: &[(String, String)], user: &str) -> String {
    let mut out = s.to_string();
    for (from, to) in pairs.iter().filter(|(f, _)| f.len() > 3) {
        out = out.replace(from.as_str(), to);
        let alt = from.replace('\\', "/");
        if alt != *from {
            out = out.replace(&alt, &to.replace('\\', "/"));
        }
    }
    if user.len() >= 3 {
        out = out.replace(user, "user");
    }
    out
}

pub fn builds_dir() -> PathBuf {
    let d = data_dir().join("builds");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn dumps_dir() -> PathBuf {
    let d = data_dir().join("dumps");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn sources_dir() -> PathBuf {
    data_dir().join("src")
}

pub fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
}

pub fn client_exe_name() -> &'static str {
    if IS_WINDOWS { "proxmark3.exe" } else { "proxmark3" }
}

/// Cómo lanzar el cliente `proxmark3`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientConfig {
    pub exe: PathBuf,
    /// Carpeta de trabajo: en Windows la carpeta `client\` de proxmarkbuilds.
    pub dir: PathBuf,
}

impl ClientConfig {
    pub fn from_exe(exe: PathBuf) -> Self {
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        ClientConfig { exe, dir }
    }

    /// `Command` con entorno y banderas correctos para la plataforma.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.exe);
        c.current_dir(&self.dir);
        apply_client_env(&mut c, &self.dir);
        no_window(&mut c);
        c
    }

    /// Imágenes de firmware junto al cliente (paquetes de proxmarkbuilds).
    pub fn bundled_firmware(&self) -> Option<(PathBuf, PathBuf)> {
        firmware_in(&self.dir)
    }
}

/// Busca `bootrom.elf` y `fullimage.elf` en una carpeta de build.
pub fn firmware_in(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    for d in [dir.to_path_buf(), dir.join("client"), dir.join("firmware")] {
        let b = d.join("bootrom.elf");
        let f = d.join("fullimage.elf");
        if b.is_file() && f.is_file() {
            return Some((b, f));
        }
    }
    None
}

/// Variables que necesita el cliente de proxmarkbuilds en Windows (Qt y MSYS2).
pub fn windows_client_env(dir: &Path, current_path: &str) -> Vec<(String, String)> {
    let d = dir.to_string_lossy().trim_end_matches('\\').to_string();
    vec![
        ("HOME".into(), format!("{d}\\")),
        ("QT_PLUGIN_PATH".into(), format!("{d}\\libs\\")),
        ("QT_QPA_PLATFORM_PLUGIN_PATH".into(), format!("{d}\\libs\\")),
        ("PATH".into(), format!("{d}\\libs\\;{d}\\libs\\shell\\;{current_path}")),
        ("MSYSTEM".into(), "MINGW64".into()),
    ]
}

fn apply_client_env(c: &mut Command, dir: &Path) {
    if IS_WINDOWS {
        let path = std::env::var("PATH").unwrap_or_default();
        for (k, v) in windows_client_env(dir, &path) {
            c.env(k, v);
        }
    } else {
        // En Linux el cliente es nativo; solo evitamos que abra ventanas Qt si no hay display.
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            c.env("QT_QPA_PLATFORM", "offscreen");
        }
    }
}

#[cfg(windows)]
pub fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn no_window(_c: &mut Command) {}

/// Candidatos de cliente por orden de preferencia.
pub fn client_candidates(configured: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = configured {
        if p.is_dir() {
            v.push(p.join(client_exe_name()));
        } else {
            v.push(p.to_path_buf());
        }
    }
    if IS_WINDOWS {
        if let Some(h) = home_dir() {
            v.push(h.join("Tools").join("proxmark3").join("rrg_other").join("client").join("proxmark3.exe"));
        }
        // Builds descargados por la propia aplicación (el más reciente primero).
        for b in installed_builds() {
            v.push(b.path.join("client").join("proxmark3.exe"));
        }
    } else {
        // Cliente compilado por el asistente de instalación.
        if let Ok(rd) = std::fs::read_dir(sources_dir()) {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            dirs.sort();
            dirs.reverse();
            for d in dirs {
                v.push(d.join("client").join("proxmark3"));
            }
        }
        if let Some(p) = which("proxmark3") {
            v.push(p);
        }
        v.push(PathBuf::from("/usr/local/bin/proxmark3"));
        v.push(PathBuf::from("/usr/bin/proxmark3"));
        if let Some(h) = home_dir() {
            v.push(h.join("proxmark3").join("client").join("proxmark3"));
        }
    }
    v
}

pub fn detect_client(configured: Option<&Path>) -> Option<ClientConfig> {
    client_candidates(configured).into_iter().find(|p| p.is_file()).map(ClientConfig::from_exe)
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Build de proxmarkbuilds descomprimido en la carpeta de datos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledBuild {
    pub name: String,
    pub path: PathBuf,
}

pub fn installed_builds() -> Vec<InstalledBuild> {
    let mut v: Vec<InstalledBuild> = std::fs::read_dir(builds_dir())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().ends_with(crate::builds::PARTIAL))
                .map(|e| InstalledBuild { name: e.file_name().to_string_lossy().to_string(), path: e.path() })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.name.cmp(&a.name));
    v
}

/// Abre una URL o carpeta con el programa por defecto del sistema.
pub fn open_external(target: &str) {
    let mut c = if IS_WINDOWS {
        let mut c = Command::new("explorer");
        c.arg(target);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    };
    let _ = c.spawn();
}


/// Desfase de la hora local respecto a UTC, en segundos (se calcula una vez).
pub fn utc_offset() -> i64 {
    static OFF: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFF.get_or_init(local_offset)
}

#[cfg(windows)]
fn local_offset() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: estructura POD que la llamada rellena.
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    // UTC = local + Bias (minutos); en horario de verano se suma DaylightBias.
    let bias = tz.Bias as i64 + if r == 2 { tz.DaylightBias as i64 } else { tz.StandardBias as i64 };
    -bias * 60
}

#[cfg(not(windows))]
fn local_offset() -> i64 {
    // `date +%z` da "+0100"; sin él, UTC.
    std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            let s = s.trim();
            let sign = if s.starts_with('-') { -1 } else { 1 };
            let d = s.trim_start_matches(['+', '-']);
            let h: i64 = d.get(..2)?.parse().ok()?;
            let m: i64 = d.get(2..4)?.parse().ok()?;
            Some(sign * (h * 3600 + m * 60))
        })
        .unwrap_or(0)
}

/// Ruta absoluta de lo que se envía a la papelera: se resuelve solo la carpeta
/// y se le añade el nombre, así un enlace simbólico va él mismo a la papelera
/// y no el fichero al que apunta (que puede estar fuera de la biblioteca).
fn trash_path(p: &Path) -> Result<PathBuf, String> {
    let name = p.file_name().ok_or("sin nombre")?;
    p.symlink_metadata().map_err(|e| e.to_string())?;
    let parent = match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    Ok(parent.canonicalize().map_err(|e| e.to_string())?.join(name))
}

/// Envía ficheros a la papelera del sistema (Papelera de reciclaje en
/// Windows, Trash de freedesktop en Linux). No borra nada si falla.
#[cfg(windows)]
pub fn to_trash(paths: &[PathBuf]) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    if paths.is_empty() {
        return Ok(());
    }
    // Lista de rutas absolutas separadas por NUL y terminada en doble NUL.
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        let abs = trash_path(p)?;
        let s = abs.to_string_lossy();
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        from.extend(s.encode_utf16());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `from` vive hasta después de la llamada y está doblemente terminado.
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && op.fAnyOperationsAborted == 0 { Ok(()) } else { Err(format!("SHFileOperation {r}")) }
}

#[cfg(not(windows))]
pub fn to_trash(paths: &[PathBuf]) -> Result<(), String> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).ok_or("no HOME")?;
    let (files, info) = (base.join("Trash/files"), base.join("Trash/info"));
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    for p in paths {
        let abs = trash_path(p)?;
        let name = abs.file_name().ok_or("sin nombre")?.to_string_lossy().to_string();
        let mut target = files.join(&name);
        let mut n = 2;
        while target.exists() || info.join(format!("{}.trashinfo", target.file_name().unwrap_or_default().to_string_lossy())).exists() {
            target = files.join(format!("{n}.{name}"));
            n += 1;
        }
        let tname = target.file_name().unwrap_or_default().to_string_lossy().to_string();
        let enc: String = abs.to_string_lossy().bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64 + utc_offset();
        let (y, mo, d) = crate::library::civil(secs.div_euclid(86400));
        let t = secs.rem_euclid(86400);
        let date = format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60);
        std::fs::write(info.join(format!("{tname}.trashinfo")), format!("[Trash Info]\nPath={enc}\nDeletionDate={date}\n")).map_err(|e| e.to_string())?;
        if std::fs::rename(&abs, &target).is_err() {
            std::fs::copy(&abs, &target).map_err(|e| e.to_string())?;
            std::fs::remove_file(&abs).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}


#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Escribe un valor de cadena bajo HKCU (crea la clave si falta). `name` vacío = valor por defecto.
#[cfg(windows)]
pub fn reg_set_hkcu(key: &str, name: &str, value: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::*;
    let (k, n, v) = (wide(key), wide(name), wide(value));
    let mut h: HKEY = std::ptr::null_mut();
    // SAFETY: cadenas UTF-16 terminadas en cero que viven durante la llamada; se cierra la clave.
    unsafe {
        let r = RegCreateKeyW(HKEY_CURRENT_USER, k.as_ptr(), &mut h);
        if r != 0 {
            return Err(format!("RegCreateKeyW {r}"));
        }
        let r = RegSetValueExW(h, if name.is_empty() { std::ptr::null() } else { n.as_ptr() }, 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
        RegCloseKey(h);
        if r != 0 {
            return Err(format!("RegSetValueExW {r}"));
        }
    }
    Ok(())
}

/// Borra una clave de HKCU y todo lo que cuelga de ella (no falla si no existe).
#[cfg(windows)]
pub fn reg_delete_tree_hkcu(key: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::*;
    let k = wide(key);
    // SAFETY: cadena UTF-16 terminada en cero válida durante la llamada.
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
    if r == 0 || r == 2 { Ok(()) } else { Err(format!("RegDeleteTreeW {r}")) }
}

/// ¿Está registrado el esquema `pm3studio://` para el usuario?
pub fn scheme_registered() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::*;
        let k = wide(r"Software\Classes\pm3studio\shell\open\command");
        let mut h: HKEY = std::ptr::null_mut();
        // SAFETY: cadena válida; la clave abierta se cierra.
        unsafe {
            let ok = RegOpenKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, KEY_READ, &mut h) == 0;
            if ok {
                RegCloseKey(h);
            }
            ok
        }
    }
    #[cfg(not(windows))]
    {
        directories::BaseDirs::new().is_some_and(|b| b.data_local_dir().join("applications").join(crate::share::DESKTOP_FILE).exists())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn sec_trash_path_does_not_follow_symlink() {
        let d = std::env::temp_dir().join(format!("pm3-studio-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let outside = d.join("outside.bin");
        std::fs::write(&outside, b"x").unwrap();
        let link = d.join("lib").join("card-dump.json");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let t = trash_path(&link).unwrap();
        assert!(t.ends_with("lib/card-dump.json"));
        assert_ne!(t, outside.canonicalize().unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sec_trash_path_resolves_parent_only() {
        let d = std::env::temp_dir().join(format!("pm3-studio-trashp-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("x.bin"), b"x").unwrap();
        let t = trash_path(&d.join("x.bin")).unwrap();
        assert_eq!(t, d.canonicalize().unwrap().join("x.bin"));
        assert!(trash_path(&d.join("none.bin")).is_err());
        assert!(trash_path(Path::new("/")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn windows_env_matches_brief() {
        let env = windows_client_env(Path::new("C:\\pm3\\client"), "C:\\Windows");
        assert!(env.contains(&("HOME".into(), "C:\\pm3\\client\\".into())));
        assert!(env.contains(&("QT_PLUGIN_PATH".into(), "C:\\pm3\\client\\libs\\".into())));
        assert!(env.contains(&("QT_QPA_PLATFORM_PLUGIN_PATH".into(), "C:\\pm3\\client\\libs\\".into())));
        assert!(env.contains(&("PATH".into(), "C:\\pm3\\client\\libs\\;C:\\pm3\\client\\libs\\shell\\;C:\\Windows".into())));
        assert!(env.contains(&("MSYSTEM".into(), "MINGW64".into())));
    }

    #[test]
    fn configured_client_first() {
        let c = client_candidates(Some(Path::new("/opt/pm3/proxmark3")));
        assert_eq!(c[0], PathBuf::from("/opt/pm3/proxmark3"));
    }

    #[test]
    fn migrates_legacy_data_dir() {
        let root = std::env::temp_dir().join(format!("pm3-studio-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join(LEGACY_DATA_DIR_NAME);
        let new = root.join(DATA_DIR_NAME);
        std::fs::create_dir_all(old.join("dumps")).unwrap();
        std::fs::write(old.join("dumps").join("a.bin"), [1u8, 2, 3]).unwrap();
        let client = old.join("builds").join("proxmark3.exe");
        let cfg = serde_json::json!({ "client_path": client.to_str().unwrap() }).to_string();
        std::fs::write(old.join("config.json"), cfg).unwrap();

        assert!(migrate_legacy_dir(&old, &new));
        assert!(!old.exists());
        assert_eq!(std::fs::read(new.join("dumps").join("a.bin")).unwrap(), [1, 2, 3]);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(new.join("config.json")).unwrap()).unwrap();
        assert_eq!(v["client_path"].as_str().unwrap(), new.join("builds").join("proxmark3.exe").to_str().unwrap());

        // Ya migrado: no toca nada aunque reaparezca la carpeta antigua.
        std::fs::create_dir_all(&old).unwrap();
        assert!(!migrate_legacy_dir(&old, &new));
        assert!(old.exists());
        // Sin carpeta antigua: nada que hacer.
        let _ = std::fs::remove_dir_all(&root);
        assert!(!migrate_legacy_dir(&old, &new));
        assert!(!new.exists());
    }

    #[test]
    fn copy_dir_copies_tree() {
        let root = std::env::temp_dir().join(format!("pm3-studio-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a").join("b")).unwrap();
        std::fs::write(root.join("a").join("b").join("x"), "x").unwrap();
        copy_dir(&root.join("a"), &root.join("c")).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("c").join("b").join("x")).unwrap(), "x");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn neutralize_hides_real_paths() {
        let pairs = vec![
            (r"C:\Users\Jo\AppData\Local\pm3-studio".to_string(), r"%LOCALAPPDATA%\pm3-studio".to_string()),
            (r"C:\Users\Jo".to_string(), "C:".to_string()),
        ];
        let s = r"loaded `C:\Users\Jo\Tools\proxmark3\client\x` and C:/Users/Jo/AppData/Local/pm3-studio/dumps by jdoe";
        let out = neutralize(s, &pairs, "jdoe");
        assert_eq!(out, r"loaded `C:\Tools\proxmark3\client\x` and %LOCALAPPDATA%/pm3-studio/dumps by user");
        assert_eq!(shown("sin cambios"), "sin cambios");
    }
}
