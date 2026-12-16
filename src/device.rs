//! Detección del Proxmark3 por VID/PID y diagnóstico de acceso al puerto en Linux.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    /// Firmware o bootloader Iceman/RRG (9AC4:4B8F).
    Iceman,
    /// Firmware antiguo (2D2D:504D): necesita el flasheo completo en dos pasos.
    Legacy,
    /// 502D:502D (variantes con USB-serie alternativo).
    Other,
}

impl DeviceKind {
    pub fn label(self) -> String {
        match self {
            DeviceKind::Iceman => crate::tr!("dev-iceman"),
            DeviceKind::Legacy => crate::tr!("dev-legacy"),
            DeviceKind::Other => crate::tr!("dev-other"),
        }
    }
}

pub fn classify(vid: u16, pid: u16) -> Option<DeviceKind> {
    match (vid, pid) {
        (0x9AC4, 0x4B8F) => Some(DeviceKind::Iceman),
        (0x2D2D, 0x504D) => Some(DeviceKind::Legacy),
        (0x502D, 0x502D) => Some(DeviceKind::Other),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    pub name: String,
    pub kind: DeviceKind,
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    pub product: Option<String>,
}

/// Elige el puerto tras un escaneo: se queda con el actual si sigue presente
/// (aunque haya otros), si no el preferido por el usuario, si no el primero.
/// Así un cambio COM5 → COM6 tras flashear se sigue sin preguntar.
pub fn pick_port(ports: &[PortInfo], current: Option<&str>, preferred: Option<&str>) -> Option<String> {
    if let Some(c) = current
        && ports.iter().any(|p| p.name == c)
    {
        return Some(c.to_string());
    }
    ports.iter().find(|p| Some(p.name.as_str()) == preferred).or(ports.first()).map(|p| p.name.clone())
}

/// Puertos con un Proxmark3 conectado.
pub fn scan() -> Vec<PortInfo> {
    let Ok(ports) = serialport::available_ports() else { return Vec::new() };
    let mut out: Vec<PortInfo> = ports
        .into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => classify(u.vid, u.pid).map(|kind| PortInfo {
                name: p.port_name,
                kind,
                vid: u.vid,
                pid: u.pid,
                serial: u.serial_number,
                product: u.product,
            }),
            _ => None,
        })
        // En macOS aparecen /dev/tty.* y /dev/cu.*; en Linux no, pero por si acaso.
        .filter(|p| !p.name.starts_with("/dev/tty."))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

// ---------------------------------------------------------------------------
// Linux: permisos, reglas udev y ModemManager
// ---------------------------------------------------------------------------

pub const UDEV_RULE_DIALOUT: &str = include_str!("../assets/77-pm3-usb-device-blacklist-dialout.rules");
pub const UDEV_RULE_UUCP: &str = include_str!("../assets/77-pm3-usb-device-blacklist-uucp.rules");
pub const UDEV_RULE_NAME: &str = "77-pm3-usb-device-blacklist.rules";
/// Regla adicional que concede acceso inmediato al usuario de la sesión activa
/// (systemd-logind), sin cerrar sesión. Debe ordenarse antes de 73-seat-late.rules.
pub const UACCESS_RULE_NAME: &str = "70-pm3gui-uaccess.rules";
pub const UACCESS_RULE: &str = "# pm3gui: acceso al Proxmark3 para el usuario de la sesión activa\n\
SUBSYSTEM==\"tty\", ATTRS{idVendor}==\"9ac4\", ATTRS{idProduct}==\"4b8f\", TAG+=\"uaccess\"\n\
SUBSYSTEM==\"tty\", ATTRS{idVendor}==\"2d2d\", ATTRS{idProduct}==\"504d\", TAG+=\"uaccess\"\n\
SUBSYSTEM==\"tty\", ATTRS{idVendor}==\"502d\", ATTRS{idProduct}==\"502d\", TAG+=\"uaccess\"\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinuxIssue {
    /// Abrir el puerto da EACCES y el usuario no está en el grupo.
    PermissionDenied { port: String, group: String },
    /// No existe la regla udev del proyecto RRG.
    MissingUdevRule,
    /// ModemManager está activo y puede quedarse el puerto los primeros segundos.
    ModemManagerActive,
    /// El puerto está ocupado por otro proceso.
    PortBusy { port: String },
}

impl LinuxIssue {
    pub fn title(&self) -> String {
        match self {
            LinuxIssue::PermissionDenied { port, .. } => crate::tr!("li-perm", port = port),
            LinuxIssue::MissingUdevRule => crate::tr!("li-udev"),
            LinuxIssue::ModemManagerActive => crate::tr!("li-mm"),
            LinuxIssue::PortBusy { port } => crate::tr!("li-busy", port = port),
        }
    }
    pub fn explanation(&self) -> String {
        match self {
            LinuxIssue::PermissionDenied { group, .. } => crate::tr!("li-perm-x", group = group.as_str()),
            LinuxIssue::MissingUdevRule => crate::tr!("li-udev-x"),
            LinuxIssue::ModemManagerActive => crate::tr!("li-mm-x"),
            LinuxIssue::PortBusy { .. } => {
                crate::tr!("li-busy-x")
            }
        }
    }
    /// Orden exacta para copiar y resolverlo a mano.
    pub fn fix_command(&self, user: &str) -> String {
        match self {
            LinuxIssue::PermissionDenied { group, .. } => format!("sudo usermod -aG {group} {user}"),
            LinuxIssue::MissingUdevRule => format!(
                "sudo curl -fsSL -o /etc/udev/rules.d/{UDEV_RULE_NAME} https://raw.githubusercontent.com/RfidResearchGroup/proxmark3/master/driver/77-pm3-usb-device-blacklist-dialout.rules && sudo udevadm control --reload-rules && sudo udevadm trigger"
            ),
            LinuxIssue::ModemManagerActive => "sudo systemctl stop ModemManager && sudo systemctl disable ModemManager".into(),
            LinuxIssue::PortBusy { port } => format!("fuser -v {port}"),
        }
    }
}

/// Grupo dueño de los puertos serie según la distribución.
pub fn serial_group_for(os_release_id: &str, os_like: &str) -> &'static str {
    let ids = format!("{os_release_id} {os_like}");
    if ids.split_whitespace().any(|w| matches!(w, "arch" | "manjaro" | "endeavouros" | "artix")) {
        "uucp"
    } else {
        "dialout"
    }
}

/// Grupos del usuario a partir de la salida de `id -Gn`.
pub fn parse_groups(id_output: &str) -> Vec<String> {
    id_output.split_whitespace().map(str::to_string).collect()
}

pub fn udev_rule_present(rules_dirs: &[&Path]) -> bool {
    rules_dirs.iter().any(|d| {
        std::fs::read_dir(d)
            .map(|rd| {
                rd.flatten().any(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.contains("pm3") && n.ends_with(".rules")
                })
            })
            .unwrap_or(false)
    })
}

/// Resultado de intentar abrir el puerto para lectura/escritura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortAccess {
    Ok,
    Denied,
    Busy,
    Missing,
}

pub fn check_port_access(port: &str) -> PortAccess {
    match std::fs::OpenOptions::new().read(true).write(true).open(port) {
        Ok(_) => PortAccess::Ok,
        Err(e) => match e.kind() {
            std::io::ErrorKind::PermissionDenied => PortAccess::Denied,
            std::io::ErrorKind::NotFound => PortAccess::Missing,
            _ if e.raw_os_error() == Some(16) => PortAccess::Busy,
            _ => PortAccess::Denied,
        },
    }
}

/// Entradas puras para el diagnóstico (testeable sin hardware).
#[derive(Clone, Debug, Default)]
pub struct LinuxFacts {
    pub os_id: String,
    pub os_like: String,
    pub groups: Vec<String>,
    pub port: Option<String>,
    pub access: Option<PortAccess>,
    pub udev_rule: bool,
    pub modemmanager_active: bool,
}

pub fn diagnose(f: &LinuxFacts) -> Vec<LinuxIssue> {
    let mut v = Vec::new();
    let group = serial_group_for(&f.os_id, &f.os_like).to_string();
    if let (Some(port), Some(acc)) = (&f.port, f.access) {
        match acc {
            PortAccess::Denied => v.push(LinuxIssue::PermissionDenied { port: port.clone(), group: group.clone() }),
            PortAccess::Busy => v.push(LinuxIssue::PortBusy { port: port.clone() }),
            _ => {}
        }
    } else if !f.groups.contains(&group) && !f.udev_rule {
        v.push(LinuxIssue::PermissionDenied { port: "/dev/ttyACM*".into(), group: group.clone() });
    }
    if !f.udev_rule {
        v.push(LinuxIssue::MissingUdevRule);
    }
    if f.modemmanager_active && !f.udev_rule {
        v.push(LinuxIssue::ModemManagerActive);
    }
    v
}

/// Recoge los datos reales del sistema (solo tiene sentido en Linux).
pub fn gather_linux_facts(port: Option<&str>) -> LinuxFacts {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let osr = crate::linux_setup::OsRelease::parse(&os);
    let groups = std::process::Command::new("id")
        .arg("-Gn")
        .output()
        .map(|o| parse_groups(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let mm = std::process::Command::new("systemctl")
        .args(["is-active", "ModemManager"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
        .unwrap_or(false);
    LinuxFacts {
        os_id: osr.id,
        os_like: osr.id_like,
        groups,
        port: port.map(str::to_string),
        access: port.map(check_port_access),
        udev_rule: udev_rule_present(&[Path::new("/etc/udev/rules.d"), Path::new("/usr/lib/udev/rules.d"), Path::new("/lib/udev/rules.d")]),
        modemmanager_active: mm,
    }
}

pub fn current_user() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "$USER".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_ids() {
        assert_eq!(classify(0x9AC4, 0x4B8F), Some(DeviceKind::Iceman));
        assert_eq!(classify(0x2D2D, 0x504D), Some(DeviceKind::Legacy));
        assert_eq!(classify(0x046D, 0xC08B), None);
    }

    #[test]
    fn group_per_distro() {
        assert_eq!(serial_group_for("ubuntu", "debian"), "dialout");
        assert_eq!(serial_group_for("arch", ""), "uucp");
        assert_eq!(serial_group_for("manjaro", "arch"), "uucp");
        assert_eq!(serial_group_for("fedora", ""), "dialout");
    }

    #[test]
    fn diagnose_permission_and_mm() {
        let f = LinuxFacts {
            os_id: "ubuntu".into(),
            os_like: "debian".into(),
            groups: parse_groups("cristian adm sudo\n"),
            port: Some("/dev/ttyACM0".into()),
            access: Some(PortAccess::Denied),
            udev_rule: false,
            modemmanager_active: true,
        };
        let d = diagnose(&f);
        assert_eq!(
            d,
            vec![
                LinuxIssue::PermissionDenied { port: "/dev/ttyACM0".into(), group: "dialout".into() },
                LinuxIssue::MissingUdevRule,
                LinuxIssue::ModemManagerActive
            ]
        );
        assert_eq!(d[0].fix_command("cristian"), "sudo usermod -aG dialout cristian");
        assert!(d[2].fix_command("x").contains("systemctl stop ModemManager"));
    }

    #[test]
    fn diagnose_all_good() {
        let f = LinuxFacts {
            os_id: "arch".into(),
            groups: vec!["uucp".into()],
            port: Some("/dev/ttyACM0".into()),
            access: Some(PortAccess::Ok),
            udev_rule: true,
            modemmanager_active: true,
            ..Default::default()
        };
        assert!(diagnose(&f).is_empty());
    }

    #[test]
    fn rules_are_rrg() {
        assert!(UDEV_RULE_DIALOUT.contains("ATTRS{idVendor}==\"9ac4\""));
        assert!(UDEV_RULE_UUCP.contains("GROUP=\"uucp\""));
        assert!(UACCESS_RULE.contains("TAG+=\"uaccess\""));
        assert!(UACCESS_RULE_NAME < "73-seat-late.rules");
    }

    #[test]
    fn rule_detection_in_dir() {
        let dir = std::env::temp_dir().join(format!("pm3gui-udev-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!udev_rule_present(&[&dir]));
        std::fs::write(dir.join(UDEV_RULE_NAME), UDEV_RULE_DIALOUT).unwrap();
        assert!(udev_rule_present(&[&dir]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn port(n: &str) -> PortInfo {
        PortInfo { name: n.into(), kind: DeviceKind::Iceman, vid: 0x9AC4, pid: 0x4B8F, serial: None, product: None }
    }

    #[test]
    fn vid_pid_matcher() {
        assert_eq!(classify(0x9AC4, 0x4B8F), Some(DeviceKind::Iceman));
        assert_eq!(classify(0x2D2D, 0x504D), Some(DeviceKind::Legacy));
        assert_eq!(classify(0x0403, 0x6001), None);
    }

    #[test]
    fn port_selection() {
        // Uno solo: se conecta sin preguntar.
        assert_eq!(pick_port(&[port("COM6")], None, None).as_deref(), Some("COM6"));
        // Varios: el recordado.
        assert_eq!(pick_port(&[port("COM5"), port("COM6")], None, Some("COM6")).as_deref(), Some("COM6"));
        // El actual sigue presente: no se cambia aunque aparezca otro.
        assert_eq!(pick_port(&[port("COM3"), port("COM6")], Some("COM6"), Some("COM3")).as_deref(), Some("COM6"));
        // Tras flashear cambia COM5 → COM6: se sigue al nuevo.
        assert_eq!(pick_port(&[port("COM6")], Some("COM5"), Some("COM5")).as_deref(), Some("COM6"));
        // Nada conectado.
        assert_eq!(pick_port(&[], Some("COM6"), None), None);
    }
}
