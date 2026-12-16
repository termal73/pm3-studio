//! Diferencias entre Windows y Linux: rutas de datos, ubicación del cliente,
//! variables de entorno y creación de procesos sin ventana.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const IS_WINDOWS: bool = cfg!(windows);

/// `%LOCALAPPDATA%\pm3gui` en Windows, `~/.local/share/pm3gui` en Linux.
pub fn data_dir() -> PathBuf {
    // Las pruebas nunca escriben en la carpeta real del usuario.
    #[cfg(test)]
    {
        let d = std::env::temp_dir().join("pm3gui-test-data");
        let _ = std::fs::create_dir_all(&d);
        d
    }
    #[cfg(not(test))]
    {
        // Carpeta alternativa (pruebas e2e, instalaciones portables).
        if let Some(d) = std::env::var_os("PM3GUI_DATA_DIR") {
            let d = PathBuf::from(d);
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
        let base = directories::BaseDirs::new()
            .map(|b| b.data_local_dir().to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join("pm3gui");
        let _ = std::fs::create_dir_all(&d);
        d
    }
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
                .filter(|e| e.path().is_dir())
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
