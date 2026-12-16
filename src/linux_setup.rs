//! Asistente de instalación para Linux: dependencias, código fuente en el commit
//! del build elegido, compilación del cliente, permisos USB y prueba del equipo.
//!
//! Todo lo privilegiado se agrupa en una sola llamada a `pkexec` (diálogo gráfico
//! de contraseña del sistema); la aplicación nunca pide ni guarda la contraseña.
//! Sin polkit se abre un emulador de terminal con `sudo`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const RRG_GIT: &str = "https://github.com/RfidResearchGroup/proxmark3.git";

// ---------------------------------------------------------------------------
// Sistema
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OsRelease {
    pub id: String,
    pub id_like: String,
    pub pretty: String,
    pub version_id: String,
}

impl OsRelease {
    pub fn parse(text: &str) -> Self {
        let mut o = OsRelease::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().trim_matches('"').trim_matches('\'').to_string();
            match k.trim() {
                "ID" => o.id = v.to_lowercase(),
                "ID_LIKE" => o.id_like = v.to_lowercase(),
                "PRETTY_NAME" => o.pretty = v,
                "VERSION_ID" => o.version_id = v,
                _ => {}
            }
        }
        o
    }
    pub fn read() -> Self {
        Self::parse(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PkgManager {
    Apt,
    Pacman,
    Dnf,
    Zypper,
    Unknown,
}

impl PkgManager {
    pub fn detect(os: &OsRelease) -> Self {
        let ids = format!("{} {}", os.id, os.id_like);
        let has = |names: &[&str]| ids.split_whitespace().any(|w| names.contains(&w) || names.iter().any(|n| w.starts_with(n) && n.ends_with('-')));
        if has(&["debian", "ubuntu", "linuxmint", "pop", "raspbian", "kali", "parrot", "elementary", "zorin", "neon"]) {
            PkgManager::Apt
        } else if has(&["arch", "manjaro", "endeavouros", "artix", "garuda"]) {
            PkgManager::Pacman
        } else if has(&["fedora", "rhel", "centos", "rocky", "almalinux", "nobara"]) {
            PkgManager::Dnf
        } else if has(&["opensuse", "suse", "sles", "opensuse-leap", "opensuse-tumbleweed"]) || os.id.starts_with("opensuse") {
            PkgManager::Zypper
        } else {
            PkgManager::Unknown
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PkgManager::Apt => "apt",
            PkgManager::Pacman => "pacman",
            PkgManager::Dnf => "dnf",
            PkgManager::Zypper => "zypper",
            PkgManager::Unknown => "desconocido",
        }
    }
}

/// Paquetes según la guía oficial de RRG (doc/md/Installation_Instructions).
pub fn packages(pm: PkgManager, firmware: bool, qt: bool) -> Vec<&'static str> {
    let (base, fw, qtp): (&[&str], &[&str], &[&str]) = match pm {
        PkgManager::Apt => (
            &["git", "ca-certificates", "build-essential", "pkg-config", "libreadline-dev", "libbz2-dev", "liblz4-dev", "zlib1g-dev", "libbluetooth-dev", "libpython3-dev", "libssl-dev", "libgd-dev"],
            &["gcc-arm-none-eabi", "libnewlib-dev"],
            &["qt6-base-dev"],
        ),
        PkgManager::Pacman => (
            &["git", "base-devel", "readline", "bzip2", "lz4", "zlib", "bluez", "python", "gd"],
            &["arm-none-eabi-gcc", "arm-none-eabi-newlib"],
            &["qt6-base"],
        ),
        PkgManager::Dnf => (
            &["git", "make", "gcc", "gcc-c++", "readline-devel", "bzip2-devel", "lz4-devel", "zlib-ng-compat-devel", "bluez-libs-devel", "python3-devel", "libatomic", "openssl-devel", "gd-devel"],
            &["arm-none-eabi-gcc-cs", "arm-none-eabi-newlib"],
            &["qt6-qtbase-devel"],
        ),
        PkgManager::Zypper => (
            &["git", "patterns-devel-base-devel_basis", "gcc-c++", "readline-devel", "libbz2-devel", "liblz4-devel", "zlib-devel", "bluez-devel", "python3-devel", "libopenssl-devel", "gd-devel"],
            &["cross-arm-none-gcc12", "cross-arm-none-newlib-devel"],
            &["qt6-core-devel", "qt6-widgets-devel"],
        ),
        PkgManager::Unknown => (
            &["git", "make", "gcc", "g++", "pkg-config", "readline (dev)", "bzip2 (dev)", "lz4 (dev)", "zlib (dev)"],
            &["arm-none-eabi-gcc", "arm-none-eabi-newlib"],
            &["qt6 base (dev)"],
        ),
    };
    let mut v: Vec<&str> = base.to_vec();
    if firmware {
        v.extend_from_slice(fw);
    }
    if qt {
        v.extend_from_slice(qtp);
    }
    v
}

/// Script (shell) que instala los paquetes de forma no interactiva.
pub fn install_script(pm: PkgManager, pkgs: &[&str]) -> Option<String> {
    let list = pkgs.join(" ");
    Some(match pm {
        PkgManager::Apt => format!("apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {list}"),
        PkgManager::Pacman => format!("pacman -S --needed --noconfirm {list}"),
        PkgManager::Dnf => format!("dnf install -y {list}"),
        PkgManager::Zypper => format!("zypper --non-interactive install {list}"),
        PkgManager::Unknown => return None,
    })
}

/// Comprueba qué falta para compilar. Devuelve descripciones legibles.
pub fn missing_build_deps(firmware: bool, include_dirs: &[&Path], path_has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut miss = Vec::new();
    if !path_has("git") && !(path_has("curl") && path_has("tar")) {
        miss.push("git (o curl + tar)".into());
    }
    for tool in ["make", "gcc", "g++", "pkg-config"] {
        if !path_has(tool) {
            miss.push(tool.to_string());
        }
    }
    for h in ["readline/readline.h", "bzlib.h", "lz4frame.h", "zlib.h"] {
        if !include_dirs.iter().any(|d| d.join(h).is_file()) {
            miss.push(format!("cabecera {h}"));
        }
    }
    if firmware && !path_has("arm-none-eabi-gcc") {
        miss.push("arm-none-eabi-gcc".into());
    }
    miss
}

pub fn system_missing_deps(firmware: bool) -> Vec<String> {
    let inc = [Path::new("/usr/include"), Path::new("/usr/local/include")];
    missing_build_deps(firmware, &inc, &|t| crate::platform::which(t).is_some())
}

/// Traduce errores típicos de compilación a una pista con el paquete que falta.
pub fn error_hint(line: &str, pm: PkgManager) -> Option<String> {
    let l = line.to_lowercase();
    let pkg = |apt: &str, pac: &str, dnf: &str, zyp: &str| match pm {
        PkgManager::Apt => apt.to_string(),
        PkgManager::Pacman => pac.to_string(),
        PkgManager::Dnf => dnf.to_string(),
        PkgManager::Zypper => zyp.to_string(),
        PkgManager::Unknown => apt.to_string(),
    };
    let (what, p) = if l.contains("readline/readline.h") {
        ("readline", pkg("libreadline-dev", "readline", "readline-devel", "readline-devel"))
    } else if l.contains("bzlib.h") {
        ("bzip2", pkg("libbz2-dev", "bzip2", "bzip2-devel", "libbz2-devel"))
    } else if l.contains("lz4frame.h") || l.contains("lz4.h") {
        ("lz4", pkg("liblz4-dev", "lz4", "lz4-devel", "liblz4-devel"))
    } else if l.contains("zlib.h") {
        ("zlib", pkg("zlib1g-dev", "zlib", "zlib-ng-compat-devel", "zlib-devel"))
    } else if l.contains("python.h") {
        ("Python", pkg("libpython3-dev", "python", "python3-devel", "python3-devel"))
    } else if l.contains("bluetooth/bluetooth.h") {
        ("Bluetooth", pkg("libbluetooth-dev", "bluez", "bluez-libs-devel", "bluez-devel"))
    } else if l.contains("openssl/") {
        ("OpenSSL", pkg("libssl-dev", "openssl", "openssl-devel", "libopenssl-devel"))
    } else if l.contains("gd.h") {
        ("libgd", pkg("libgd-dev", "gd", "gd-devel", "gd-devel"))
    } else if l.contains("arm-none-eabi-gcc") && (l.contains("not found") || l.contains("no such file")) {
        ("la toolchain ARM", pkg("gcc-arm-none-eabi libnewlib-dev", "arm-none-eabi-gcc arm-none-eabi-newlib", "arm-none-eabi-gcc-cs arm-none-eabi-newlib", "cross-arm-none-gcc12"))
    } else if (l.contains("g++") || l.contains("c++")) && l.contains("not found") {
        ("el compilador C++", pkg("build-essential", "base-devel", "gcc-c++", "gcc-c++"))
    } else if l.contains("make: not found") || l.contains("make: command not found") {
        ("make", pkg("build-essential", "base-devel", "make", "make"))
    } else {
        return None;
    };
    Some(format!("Falta {what}: instala el paquete «{p}» (paso «Instalar dependencias»)."))
}

// ---------------------------------------------------------------------------
// Órdenes de los pasos
// ---------------------------------------------------------------------------

/// SHA de commit válido (7..=40 hex): entra en scripts de shell y rutas.
pub fn valid_sha(sha: &str) -> bool {
    (7..=40).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit())
}

/// SHA ficticio de pruebas: `mock` + alfanuméricos ASCII (nunca llega a un shell ni a una URL).
fn valid_mock_sha(sha: &str) -> bool {
    sha.starts_with("mock") && sha.len() <= 40 && sha.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn source_dir_for(sha: &str) -> PathBuf {
    let short: String = sha.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect();
    crate::platform::sources_dir().join(format!("proxmark3-{short}"))
}

/// `git` sin historia completa, solo el commit pedido.
pub fn git_fetch_script(sha: &str) -> String {
    format!(
        "git init -q . && (git remote add origin {RRG_GIT} 2>/dev/null || git remote set-url origin {RRG_GIT}) && git fetch --depth 1 origin {sha} && git checkout -q --force FETCH_HEAD"
    )
}

pub fn tarball_script(sha: &str) -> String {
    format!("curl -fsSL https://codeload.github.com/RfidResearchGroup/proxmark3/tar.gz/{sha} | tar xz --strip-components=1")
}

pub fn make_args(jobs: usize, firmware: bool, qt: bool) -> Vec<String> {
    let mut v = vec![format!("-j{jobs}"), "PLATFORM=PM3GENERIC".into()];
    if !qt {
        v.push("SKIPQT=1".into());
    }
    v.push("client".into());
    if firmware {
        v.push("bootrom".into());
        v.push("fullimage".into());
    }
    v
}

/// ¿Es una línea de compilación de un objeto? (para estimar el progreso)
pub fn is_compile_line(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("[=] CC ") || t.starts_with("[=] CXX ") || t.starts_with("[-] CC ") || t.starts_with("[-] CXX ") || t.starts_with("CC ") || t.starts_with("CXX ") || t.starts_with("[CC]")
}

/// Número aproximado de objetos a compilar: ficheros .c/.cpp bajo `client/` (y
/// firmware si procede).
pub fn estimate_objects(src: &Path, firmware: bool) -> usize {
    fn walk(d: &Path, n: &mut usize) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name != "obj" && name != ".git" && name != "tests" && name != "experimental_lib" {
                        walk(&p, n);
                    }
                } else if matches!(p.extension().and_then(|x| x.to_str()), Some("c" | "cpp")) {
                    *n += 1;
                }
            }
        }
    }
    let mut n = 0;
    walk(&src.join("client"), &mut n);
    if firmware {
        walk(&src.join("armsrc"), &mut n);
        walk(&src.join("bootrom"), &mut n);
    }
    n.max(1)
}

/// Script privilegiado del paso de permisos (todo en un único `pkexec`).
pub fn permissions_script(rule_text: &str, uaccess_text: &str, group: &str, user: &str, add_group: bool, disable_mm: bool) -> String {
    // El contenido va en línea (no se instala un fichero del usuario como root: TOCTOU).
    let put = |text: &str, name: &str| {
        let dst = shell_quote(&format!("/etc/udev/rules.d/{name}"));
        format!("(printf '%s' {} > {dst} && chmod 0644 {dst})", shell_quote(text))
    };
    let mut parts = vec![put(rule_text, crate::device::UDEV_RULE_NAME), put(uaccess_text, crate::device::UACCESS_RULE_NAME)];
    if add_group {
        let g = shell_quote(group);
        parts.push(format!("(getent group {g} >/dev/null || groupadd {g})"));
        parts.push(format!("usermod -aG {g} {}", shell_quote(user)));
    }
    if disable_mm {
        parts.push("(systemctl stop ModemManager 2>/dev/null; systemctl disable ModemManager 2>/dev/null; true)".into());
    }
    parts.push("udevadm control --reload-rules".into());
    parts.push("udevadm trigger --subsystem-match=tty --action=change".into());
    parts.join(" && ")
}

/// Cómo elevar privilegios.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Elevation {
    Pkexec,
    Terminal(String),
    None,
}

pub const TERMINALS: &[&str] = &["x-terminal-emulator", "gnome-terminal", "konsole", "xfce4-terminal", "mate-terminal", "tilix", "alacritty", "kitty", "xterm"];

pub fn detect_elevation(has: &dyn Fn(&str) -> bool) -> Elevation {
    if has("pkexec") {
        return Elevation::Pkexec;
    }
    TERMINALS.iter().find(|t| has(t)).map(|t| Elevation::Terminal(t.to_string())).unwrap_or(Elevation::None)
}

/// argv para ejecutar `script` como root.
pub fn elevated_argv(e: &Elevation, script: &str) -> Option<Vec<String>> {
    match e {
        Elevation::Pkexec => Some(vec!["pkexec".into(), "sh".into(), "-c".into(), script.into()]),
        Elevation::Terminal(t) => {
            let inner = format!(
                "echo 'PM3 Studio necesita permisos de administrador para:'; echo; echo {q}; echo; sudo sh -c {q}; echo; read -p 'Pulsa Intro para cerrar...' x",
                q = shell_quote(script)
            );
            let mut v = vec![t.clone()];
            match t.as_str() {
                "gnome-terminal" | "mate-terminal" => v.extend(["--wait".into(), "--".into(), "sh".into(), "-c".into(), inner]),
                "xfce4-terminal" => v.extend(["--disable-server".into(), "-x".into(), "sh".into(), "-c".into(), inner]),
                "kitty" => v.extend(["sh".into(), "-c".into(), inner]),
                _ => v.extend(["-e".into(), "sh".into(), "-c".into(), inner]),
            }
            Some(v)
        }
        Elevation::None => None,
    }
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

// ---------------------------------------------------------------------------
// Ejecución de pasos
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepId {
    System,
    Deps,
    Source,
    Build,
    Permissions,
    Device,
}

impl StepId {
    pub const ALL: [StepId; 6] = [StepId::System, StepId::Deps, StepId::Source, StepId::Build, StepId::Permissions, StepId::Device];
    pub fn title(self) -> String {
        match self {
            StepId::System => crate::tr!("step-system"),
            StepId::Deps => crate::tr!("step-deps"),
            StepId::Source => crate::tr!("step-source"),
            StepId::Build => crate::tr!("step-build"),
            StepId::Permissions => crate::tr!("step-perms"),
            StepId::Device => crate::tr!("step-device"),
        }
    }
    pub fn explanation(self) -> String {
        match self {
            StepId::System => crate::tr!("step-system-x"),
            StepId::Deps => crate::tr!("step-deps-x"),
            StepId::Source => crate::tr!("step-source-x"),
            StepId::Build => crate::tr!("step-build-x"),
            StepId::Permissions => crate::tr!("step-perms-x"),
            StepId::Device => crate::tr!("step-device-x"),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            StepId::System => "system",
            StepId::Deps => "deps",
            StepId::Source => "source",
            StepId::Build => "build",
            StepId::Permissions => "permissions",
            StepId::Device => "device",
        }
    }
    pub fn from_key(k: &str) -> Option<StepId> {
        StepId::ALL.into_iter().find(|s| s.key() == k)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StepStatus {
    Pending,
    Running,
    Ok(String),
    Skipped(String),
    Error(String),
}

impl StepStatus {
    pub fn label(&self) -> &'static str {
        match self {
            StepStatus::Pending => "pendiente",
            StepStatus::Running => "en curso",
            StepStatus::Ok(_) | StepStatus::Skipped(_) => "ok",
            StepStatus::Error(_) => "error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SetupOptions {
    pub sha: String,
    pub firmware: bool,
    pub qt: bool,
    pub disable_mm: bool,
    pub mock: bool,
    /// Forzar recompilación (Reintentar tras error hace `make clean`).
    pub clean: bool,
}

#[derive(Debug)]
pub enum SetupMsg {
    Log(StepId, String),
    Progress(StepId, f32),
    Status(StepId, StepStatus),
    /// Cliente compilado/encontrado listo para usar.
    ClientReady(PathBuf),
    /// Paso Device: puerto y versión detectados.
    DeviceFound { port: String, version: Option<Box<crate::parse::hw::HwVersion>> },
}

pub struct StepCtx {
    pub tx: Sender<SetupMsg>,
    pub cancel: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<Child>>>,
    pub repaint: Arc<dyn Fn() + Send + Sync>,
}

impl StepCtx {
    fn log(&self, step: StepId, s: impl Into<String>) {
        let _ = self.tx.send(SetupMsg::Log(step, s.into()));
        (self.repaint)();
    }
    fn progress(&self, step: StepId, p: f32) {
        let _ = self.tx.send(SetupMsg::Progress(step, p));
        (self.repaint)();
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Ejecuta un proceso, emite cada línea al log y devuelve si terminó bien.
    fn run(&self, step: StepId, argv: &[String], cwd: Option<&Path>, mut on_line: impl FnMut(&str)) -> Result<(), String> {
        self.log(step, format!("$ {}", argv.join(" ")));
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(d) = cwd {
            c.current_dir(d);
        }
        let mut child = c.spawn().map_err(|e| format!("No se pudo ejecutar {}: {e}", argv[0]))?;
        let out = child.stdout.take();
        let err = child.stderr.take();
        *self.child.lock().map_err(|_| "bloqueo")? = Some(child);
        let (ltx, lrx) = std::sync::mpsc::channel::<String>();
        let mut handles = Vec::new();
        if let Some(o) = out {
            let t = ltx.clone();
            handles.push(std::thread::spawn(move || {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    let _ = t.send(l);
                }
            }));
        }
        if let Some(e) = err {
            let t = ltx.clone();
            handles.push(std::thread::spawn(move || {
                for l in BufReader::new(e).lines().map_while(Result::ok) {
                    let _ = t.send(l);
                }
            }));
        }
        drop(ltx);
        for l in lrx {
            on_line(&l);
            self.log(step, l);
        }
        for h in handles {
            let _ = h.join();
        }
        let status = self.child.lock().ok().and_then(|mut g| g.take()).and_then(|mut c| c.wait().ok());
        if self.cancelled() {
            return Err("Cancelado".into());
        }
        match status {
            Some(s) if s.success() => Ok(()),
            Some(s) => Err(format!("{} terminó con código {}", argv[0], s.code().unwrap_or(-1))),
            None => Err("El proceso no terminó correctamente".into()),
        }
    }

    fn sh(&self, step: StepId, script: &str, cwd: Option<&Path>, on_line: impl FnMut(&str)) -> Result<(), String> {
        self.run(step, &["sh".into(), "-c".into(), script.into()], cwd, on_line)
    }

    /// Ejecuta `script` como root con un único diálogo de contraseña.
    fn elevated(&self, step: StepId, script: &str, mock: bool) -> Result<(), String> {
        let elev = detect_elevation(&|t| crate::platform::which(t).is_some());
        let argv = elevated_argv(&elev, script).ok_or_else(|| {
            format!("No hay pkexec ni emulador de terminal. Ejecuta tú mismo:\n  sudo sh -c {}", shell_quote(script))
        })?;
        if mock {
            self.log(step, format!("(simulado) {}", argv.join(" ")));
            std::thread::sleep(Duration::from_millis(400));
            return Ok(());
        }
        if let Elevation::Terminal(t) = &elev {
            self.log(step, format!("polkit no disponible: abro {t} para que escribas tu contraseña de sudo."));
        }
        self.run(step, &argv, None, |_| {}).map_err(|e| {
            if e.contains("código 126") || e.contains("código 127") {
                "Has cancelado el diálogo de contraseña o no tienes permisos de administrador.".into()
            } else {
                e
            }
        })
    }
}

/// Estado simulado para `mock` (qué está "instalado").
static MOCK_DEPS_DONE: AtomicBool = AtomicBool::new(false);
static MOCK_PERMS_DONE: AtomicBool = AtomicBool::new(false);

pub fn client_path_in(src: &Path) -> PathBuf {
    src.join("client").join("proxmark3")
}

/// ¿El cliente compilado corresponde al commit pedido?
pub fn client_matches_sha(exe: &Path, sha: &str) -> bool {
    if !exe.is_file() {
        return false;
    }
    let out = Command::new(exe).arg("--version").output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
            s.contains(&sha[..sha.len().min(9)])
        }
        Err(_) => false,
    }
}

pub fn run_step(step: StepId, opts: &SetupOptions, ctx: &StepCtx) -> StepStatus {
    let r = match step {
        StepId::System => step_system(ctx),
        StepId::Deps => step_deps(opts, ctx),
        StepId::Source => step_source(opts, ctx),
        StepId::Build => step_build(opts, ctx),
        StepId::Permissions => step_permissions(opts, ctx),
        StepId::Device => step_device(opts, ctx),
    };
    match r {
        Ok(s) => s,
        Err(e) => StepStatus::Error(e),
    }
}

fn step_system(ctx: &StepCtx) -> Result<StepStatus, String> {
    let os = OsRelease::read();
    let pm = PkgManager::detect(&os);
    ctx.log(StepId::System, format!("Sistema: {} (ID={}, ID_LIKE={})", if os.pretty.is_empty() { "desconocido" } else { &os.pretty }, os.id, os.id_like));
    ctx.log(StepId::System, format!("Gestor de paquetes: {}", pm.name()));
    let glibc = Command::new("ldd").arg("--version").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string());
    if let Some(g) = glibc {
        ctx.log(StepId::System, format!("glibc: {g}"));
    }
    if pm == PkgManager::Unknown {
        ctx.log(StepId::System, format!("No reconozco la distribución. Instala a mano estos paquetes (nombres orientativos): {}", packages(pm, false, false).join(", ")));
        return Ok(StepStatus::Ok("Distribución no reconocida: revisa la lista de paquetes".into()));
    }
    Ok(StepStatus::Ok(format!("{} · {}", if os.pretty.is_empty() { &os.id } else { &os.pretty }, pm.name())))
}

fn step_deps(opts: &SetupOptions, ctx: &StepCtx) -> Result<StepStatus, String> {
    let missing = if opts.mock {
        if MOCK_DEPS_DONE.load(Ordering::SeqCst) { vec![] } else { vec!["cabecera readline/readline.h".into(), "cabecera lz4frame.h".into()] }
    } else {
        system_missing_deps(opts.firmware)
    };
    if missing.is_empty() {
        return Ok(StepStatus::Skipped("Ya está todo instalado".into()));
    }
    ctx.log(StepId::Deps, format!("Falta: {}", missing.join(", ")));
    let os = OsRelease::read();
    let pm = PkgManager::detect(&os);
    let pkgs = packages(pm, opts.firmware, opts.qt);
    let script = install_script(pm, &pkgs).ok_or_else(|| format!("Distribución no reconocida. Instala: {}", pkgs.join(" ")))?;
    ctx.elevated(StepId::Deps, &script, opts.mock)?;
    if opts.mock {
        MOCK_DEPS_DONE.store(true, Ordering::SeqCst);
    }
    let still = if opts.mock { vec![] } else { system_missing_deps(opts.firmware) };
    if still.is_empty() {
        Ok(StepStatus::Ok("Dependencias instaladas".into()))
    } else {
        Err(format!("Siguen faltando: {}", still.join(", ")))
    }
}

fn step_source(opts: &SetupOptions, ctx: &StepCtx) -> Result<StepStatus, String> {
    if !(valid_sha(&opts.sha) || opts.mock && valid_mock_sha(&opts.sha)) {
        return Err("SHA de commit no válido".into());
    }
    let dir = source_dir_for(&opts.sha);
    let marker = dir.join(".pm3-studio-sha");
    if std::fs::read_to_string(&marker).map(|s| s.trim() == opts.sha).unwrap_or(false) && dir.join("Makefile").is_file() {
        return Ok(StepStatus::Skipped(format!("Código ya descargado en {}", dir.display())));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear {}: {e}", dir.display()))?;
    ctx.log(StepId::Source, format!("Destino: {}", dir.display()));
    if opts.mock && valid_mock_sha(&opts.sha) {
        std::fs::write(dir.join("Makefile"), "all:\n").map_err(|e| e.to_string())?;
    } else if crate::platform::which("git").is_some() {
        ctx.sh(StepId::Source, &git_fetch_script(&opts.sha), Some(&dir), |_| {})?;
    } else {
        ctx.log(StepId::Source, "git no está instalado: descargo el tarball del commit.");
        ctx.sh(StepId::Source, &tarball_script(&opts.sha), Some(&dir), |_| {})?;
    }
    if !dir.join("Makefile").is_file() {
        return Err("La descarga no contiene el Makefile del proyecto".into());
    }
    std::fs::write(&marker, &opts.sha).map_err(|e| e.to_string())?;
    Ok(StepStatus::Ok(format!("Commit {} descargado", &opts.sha[..opts.sha.len().min(9)])))
}

fn step_build(opts: &SetupOptions, ctx: &StepCtx) -> Result<StepStatus, String> {
    let dir = source_dir_for(&opts.sha);
    let exe = client_path_in(&dir);
    let fw_ok = !opts.firmware || (dir.join("armsrc/obj/fullimage.elf").is_file() && dir.join("bootrom/obj/bootrom.elf").is_file());
    if !opts.clean && fw_ok && (client_matches_sha(&exe, &opts.sha) || (opts.mock && exe.is_file())) {
        let _ = ctx.tx.send(SetupMsg::ClientReady(exe.clone()));
        return Ok(StepStatus::Skipped(format!("Cliente ya compilado: {}", exe.display())));
    }
    if opts.mock && valid_mock_sha(&opts.sha) {
        for i in 0..=10 {
            ctx.progress(StepId::Build, i as f32 / 10.0);
            ctx.log(StepId::Build, format!("[=] CC src/obj/simulado{i}.o"));
            std::thread::sleep(Duration::from_millis(120));
        }
        std::fs::create_dir_all(exe.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
        std::fs::write(&exe, "#!/bin/sh\necho simulado\n").map_err(|e| e.to_string())?;
        let _ = ctx.tx.send(SetupMsg::ClientReady(exe));
        return Ok(StepStatus::Ok("Compilación simulada".into()));
    }
    if !dir.join("Makefile").is_file() {
        return Err("Primero hay que descargar el código (paso anterior)".into());
    }
    let pm = PkgManager::detect(&OsRelease::read());
    if opts.clean {
        let _ = ctx.run(StepId::Build, &["make".into(), "clean".into()], Some(&dir), |_| {});
    }
    let total = estimate_objects(&dir, opts.firmware) as f32;
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let mut argv = vec!["make".to_string()];
    argv.extend(make_args(jobs, opts.firmware, opts.qt));
    let mut done = 0f32;
    let mut hints: Vec<String> = Vec::new();
    let started = Instant::now();
    let res = ctx.run(StepId::Build, &argv, Some(&dir), |l| {
        if is_compile_line(l) {
            done += 1.0;
            ctx.progress(StepId::Build, (done / total).min(0.99));
        }
        if let Some(h) = error_hint(l, pm)
            && !hints.contains(&h)
        {
            hints.push(h);
        }
    });
    for h in &hints {
        ctx.log(StepId::Build, format!("PISTA: {h}"));
    }
    if let Err(e) = res {
        return Err(if hints.is_empty() { e } else { format!("{e}. {}", hints.join(" ")) });
    }
    if !exe.is_file() {
        return Err("make terminó pero no se encuentra client/proxmark3".into());
    }
    ctx.progress(StepId::Build, 1.0);
    let _ = ctx.tx.send(SetupMsg::ClientReady(exe.clone()));
    Ok(StepStatus::Ok(format!("Compilado en {} s", started.elapsed().as_secs())))
}

fn step_permissions(opts: &SetupOptions, ctx: &StepCtx) -> Result<StepStatus, String> {
    let os = OsRelease::read();
    let group = crate::device::serial_group_for(&os.id, &os.id_like);
    let user = crate::device::current_user();
    let facts = crate::device::gather_linux_facts(None);
    let in_group = facts.groups.iter().any(|g| g == group);
    let uaccess = Path::new("/etc/udev/rules.d").join(crate::device::UACCESS_RULE_NAME).is_file();
    let satisfied = if opts.mock { MOCK_PERMS_DONE.load(Ordering::SeqCst) } else { facts.udev_rule && uaccess && in_group && !(opts.disable_mm && facts.modemmanager_active) };
    if satisfied {
        return Ok(StepStatus::Skipped(format!("Regla udev instalada y usuario en «{group}»")));
    }
    let rule_text = if group == "uucp" { crate::device::UDEV_RULE_UUCP } else { crate::device::UDEV_RULE_DIALOUT };
    let script = permissions_script(rule_text, crate::device::UACCESS_RULE, group, &user, !in_group, opts.disable_mm);
    ctx.elevated(StepId::Permissions, &script, opts.mock)?;
    if opts.mock {
        MOCK_PERMS_DONE.store(true, Ordering::SeqCst);
    }
    let mut msg = "Regla udev instalada".to_string();
    if !in_group {
        msg.push_str(&format!(". Añadido a «{group}»: el grupo se aplica al volver a iniciar sesión; mientras, la regla uaccess da acceso a esta sesión"));
    }
    Ok(StepStatus::Ok(msg))
}

fn step_device(opts: &SetupOptions, ctx: &StepCtx) -> Result<StepStatus, String> {
    ctx.log(StepId::Device, "Esperando un Proxmark3 en el USB (hasta 2 minutos)...");
    let deadline = Instant::now() + Duration::from_secs(120);
    let port = loop {
        if ctx.cancelled() {
            return Err("Cancelado".into());
        }
        if opts.mock {
            std::thread::sleep(Duration::from_millis(600));
            break "/dev/ttyACM0".to_string();
        }
        if let Some(p) = crate::device::scan().into_iter().next() {
            ctx.log(StepId::Device, format!("Detectado {} ({})", p.name, p.kind.label()));
            if p.kind == crate::device::DeviceKind::Legacy {
                let _ = ctx.tx.send(SetupMsg::DeviceFound { port: p.name.clone(), version: None });
                return Ok(StepStatus::Ok("Firmware antiguo: usa el asistente de flasheo".into()));
            }
            break p.name;
        }
        if Instant::now() > deadline {
            return Err("No se ha detectado ningún Proxmark3. Comprueba el cable (de datos, no solo de carga).".into());
        }
        std::thread::sleep(Duration::from_millis(700));
    };
    if !opts.mock {
        match crate::device::check_port_access(&port) {
            crate::device::PortAccess::Ok => ctx.log(StepId::Device, format!("{port}: acceso de lectura/escritura correcto")),
            crate::device::PortAccess::Denied => {
                return Err(format!("Sin permiso sobre {port}. Repite «Permisos USB» o cierra sesión y vuelve a entrar."));
            }
            crate::device::PortAccess::Busy => return Err(format!("{port} está ocupado por otro programa.")),
            crate::device::PortAccess::Missing => return Err(format!("{port} ha desaparecido.")),
        }
    }
    let text = if opts.mock {
        crate::mock::respond("hw version").0
    } else {
        let exe = client_path_in(&source_dir_for(&opts.sha));
        let client = if exe.is_file() { crate::platform::ClientConfig::from_exe(exe) } else {
            crate::platform::detect_client(None).ok_or("No hay cliente compilado todavía")?
        };
        let out = client.command().arg(&port).arg("--incognito").arg("-c").arg("hw version").output().map_err(|e| e.to_string())?;
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)
    };
    let lines = crate::ansi::to_plain_lines(&text);
    let v = crate::parse::hw::parse_hw_version(&lines);
    let _ = ctx.tx.send(SetupMsg::DeviceFound { port: port.clone(), version: v.clone().map(Box::new) });
    match v {
        Some(v) => {
            ctx.log(StepId::Device, format!("Firmware: {}", v.os.clone().unwrap_or_default()));
            match v.firmware_matches_client() {
                Some(true) => Ok(StepStatus::Ok(format!("{port}: cliente y firmware coinciden"))),
                _ => Ok(StepStatus::Ok(format!("{port}: el firmware no coincide con el cliente, actualízalo en Firmware"))),
            }
        }
        None => Ok(StepStatus::Ok(format!("{port}: responde, pero no reconozco su versión. Flashea el firmware."))),
    }
}

/// Modo línea de órdenes: `pm3-studio --linux-setup [--mock] [--sha <sha>] [--steps a,b] [--firmware]`.
pub fn run_cli(args: &[String]) -> i32 {
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let mock = args.iter().any(|a| a == "--mock");
    let sha = get("--sha").unwrap_or_else(|| crate::builds::BUNDLED_SHA.to_string());
    let steps: Vec<StepId> = get("--steps")
        .map(|s| s.split(',').filter_map(StepId::from_key).collect())
        .unwrap_or_else(|| StepId::ALL.to_vec());
    let opts = SetupOptions { sha, firmware: args.iter().any(|a| a == "--firmware"), qt: false, disable_mm: false, mock, clean: false };
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = StepCtx { tx, cancel: Arc::new(AtomicBool::new(false)), child: Arc::new(Mutex::new(None)), repaint: Arc::new(|| {}) };
    let printer = std::thread::spawn(move || {
        for m in rx {
            match m {
                SetupMsg::Log(s, l) => println!("[{}] {l}", s.key()),
                SetupMsg::Progress(s, p) => {
                    if ((p * 100.0) as u32).is_multiple_of(10) {
                        println!("[{}] progreso {:.0}%", s.key(), p * 100.0)
                    }
                }
                SetupMsg::Status(..) => {}
                SetupMsg::ClientReady(p) => println!("[cliente] listo: {}", p.display()),
                SetupMsg::DeviceFound { port, .. } => println!("[dispositivo] {port}"),
            }
        }
    });
    let mut code = 0;
    for s in steps {
        println!("== {} ==", s.title());
        let st = run_step(s, &opts, &ctx);
        println!("== {}: {} {:?}", s.title(), st.label(), st);
        if matches!(st, StepStatus::Error(_)) {
            code = 1;
            break;
        }
    }
    drop(ctx);
    let _ = printer.join();
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_and_pm() {
        let u = OsRelease::parse("NAME=\"Ubuntu\"\nVERSION_ID=\"22.04\"\nID=ubuntu\nID_LIKE=debian\nPRETTY_NAME=\"Ubuntu 22.04.5 LTS\"\n");
        assert_eq!(u.id, "ubuntu");
        assert_eq!(u.pretty, "Ubuntu 22.04.5 LTS");
        assert_eq!(PkgManager::detect(&u), PkgManager::Apt);
        let a = OsRelease::parse("ID=arch\n");
        assert_eq!(PkgManager::detect(&a), PkgManager::Pacman);
        let m = OsRelease::parse("ID=manjaro\nID_LIKE=arch\n");
        assert_eq!(PkgManager::detect(&m), PkgManager::Pacman);
        let f = OsRelease::parse("ID=fedora\n");
        assert_eq!(PkgManager::detect(&f), PkgManager::Dnf);
        let r = OsRelease::parse("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n");
        assert_eq!(PkgManager::detect(&r), PkgManager::Dnf);
        let s = OsRelease::parse("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n");
        assert_eq!(PkgManager::detect(&s), PkgManager::Zypper);
        let mint = OsRelease::parse("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n");
        assert_eq!(PkgManager::detect(&mint), PkgManager::Apt);
        assert_eq!(PkgManager::detect(&OsRelease::parse("ID=gentoo\n")), PkgManager::Unknown);
    }

    #[test]
    fn package_lists() {
        let p = packages(PkgManager::Apt, false, false);
        assert!(p.contains(&"libreadline-dev") && !p.contains(&"gcc-arm-none-eabi") && !p.contains(&"qt6-base-dev"));
        let p = packages(PkgManager::Apt, true, true);
        assert!(p.contains(&"gcc-arm-none-eabi") && p.contains(&"qt6-base-dev"));
        assert_eq!(
            install_script(PkgManager::Pacman, &["git", "lz4"]).unwrap(),
            "pacman -S --needed --noconfirm git lz4"
        );
        assert!(install_script(PkgManager::Apt, &["git"]).unwrap().starts_with("apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y"));
        assert_eq!(install_script(PkgManager::Dnf, &["git"]).unwrap(), "dnf install -y git");
        assert_eq!(install_script(PkgManager::Zypper, &["git"]).unwrap(), "zypper --non-interactive install git");
        assert!(install_script(PkgManager::Unknown, &["git"]).is_none());
    }

    #[test]
    fn deps_check_with_fake_fs() {
        let dir = std::env::temp_dir().join(format!("pm3-studio-inc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("readline")).unwrap();
        std::fs::write(dir.join("readline/readline.h"), "").unwrap();
        std::fs::write(dir.join("bzlib.h"), "").unwrap();
        let have = |t: &str| ["git", "make", "gcc", "g++"].contains(&t);
        let miss = missing_build_deps(true, &[&dir], &have);
        assert_eq!(miss, vec!["pkg-config", "cabecera lz4frame.h", "cabecera zlib.h", "arm-none-eabi-gcc"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn elevation_commands() {
        assert_eq!(detect_elevation(&|t| t == "pkexec" || t == "xterm"), Elevation::Pkexec);
        assert_eq!(detect_elevation(&|t| t == "konsole"), Elevation::Terminal("konsole".into()));
        assert_eq!(detect_elevation(&|_| false), Elevation::None);
        let a = elevated_argv(&Elevation::Pkexec, "echo hi").unwrap();
        assert_eq!(a, vec!["pkexec", "sh", "-c", "echo hi"]);
        let g = elevated_argv(&Elevation::Terminal("gnome-terminal".into()), "echo 'x'").unwrap();
        assert_eq!(&g[..5], &["gnome-terminal", "--wait", "--", "sh", "-c"]);
        assert!(g[5].contains("sudo sh -c 'echo '\\''x'\\'''"));
        let x = elevated_argv(&Elevation::Terminal("xterm".into()), "id").unwrap();
        assert_eq!(&x[..4], &["xterm", "-e", "sh", "-c"]);
    }

    #[test]
    fn permissions_script_single_call() {
        let s = permissions_script("RULE a\n", "RULE b\n", "dialout", "cris", true, false);
        assert!(s.contains("printf '%s' 'RULE a\n' > '/etc/udev/rules.d/77-pm3-usb-device-blacklist.rules'"));
        assert!(s.contains("/etc/udev/rules.d/70-pm3-studio-uaccess.rules"));
        assert!(s.contains("usermod -aG 'dialout' 'cris'"));
        assert!(!s.contains("ModemManager"));
        assert!(s.ends_with("udevadm trigger --subsystem-match=tty --action=change"));
        let s2 = permissions_script("a", "b", "uucp", "cris", false, true);
        assert!(!s2.contains("usermod"));
        assert!(s2.contains("systemctl disable ModemManager"));
    }

    #[test]
    fn sec_permissions_script_quotes_user_and_group() {
        let s = permissions_script("r", "u", "dial'out", "o'brien; rm -rf /", true, false);
        assert!(s.contains("usermod -aG 'dial'\\''out' 'o'\\''brien; rm -rf /'"));
        assert!(!s.contains("usermod -aG dial"));
    }

    #[test]
    fn sec_sha_validation() {
        assert!(valid_sha(crate::builds::BUNDLED_SHA));
        assert!(!valid_sha("abc"));
        assert!(!valid_sha("da509461b; rm -rf ~"));
        assert!(!valid_sha("ñññññññññññññ"));
    }

    #[test]
    fn sec_mock_sha_is_ascii_alnum_and_dir_is_char_safe() {
        assert!(valid_mock_sha("mock1234"));
        assert!(!valid_mock_sha("mock; rm -rf ~"));
        assert!(!valid_mock_sha("mockñññññññññññññ"));
        assert!(!valid_mock_sha("notmock"));
        // No debe entrar en pánico al truncar en mitad de un carácter multibyte.
        let d = source_dir_for("mockñññññññññññññ");
        assert!(d.to_string_lossy().contains("proxmark3-mock"));
    }

    #[test]
    fn source_and_make() {
        let sha = "da509461b734a61994f8e430e3151e9084bf9718";
        assert!(git_fetch_script(sha).contains("git fetch --depth 1 origin da509461b734a61994f8e430e3151e9084bf9718"));
        assert!(tarball_script(sha).contains("codeload.github.com/RfidResearchGroup/proxmark3/tar.gz/da509461b734"));
        assert!(source_dir_for(sha).ends_with("proxmark3-da509461b734"));
        assert_eq!(make_args(8, false, false), vec!["-j8", "PLATFORM=PM3GENERIC", "SKIPQT=1", "client"]);
        assert_eq!(make_args(4, true, true), vec!["-j4", "PLATFORM=PM3GENERIC", "client", "bootrom", "fullimage"]);
    }

    #[test]
    fn compile_progress_and_hints() {
        assert!(is_compile_line("[-] CC src/cmdhf14a.c"));
        assert!(is_compile_line("[=] CXX src/proxguiqt.cpp"));
        assert!(!is_compile_line("[=] LD proxmark3"));
        let h = error_hint("src/ui.c:23:10: fatal error: readline/readline.h: No such file or directory", PkgManager::Apt).unwrap();
        assert!(h.contains("libreadline-dev"));
        let h = error_hint("fatal error: lz4frame.h: No such file or directory", PkgManager::Pacman).unwrap();
        assert!(h.contains("«lz4»"));
        let h = error_hint("make[1]: arm-none-eabi-gcc: No such file or directory", PkgManager::Dnf).unwrap();
        assert!(h.contains("arm-none-eabi-gcc-cs"));
        assert!(error_hint("[=] CC src/x.c", PkgManager::Apt).is_none());
    }

    #[test]
    fn shell_quoting() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }
}
