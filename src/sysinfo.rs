//! Preferencias del sistema operativo: tema claro/oscuro, idioma y animaciones reducidas.

/// `Some(true)` si el sistema prefiere tema oscuro.
pub fn os_prefers_dark() -> Option<bool> {
    imp::prefers_dark()
}

pub fn os_locale() -> String {
    imp::locale()
}

pub fn reduced_motion() -> bool {
    imp::reduced_motion()
}

/// Valor de `org.freedesktop.appearance color-scheme` en la salida de `gdbus`:
/// `(<<uint32 1>>,)` → 1 = oscuro, 2 = claro, 0 = sin preferencia.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_portal_color_scheme(out: &str) -> Option<bool> {
    let n: String = out.rsplit("uint32").next()?.chars().filter(|c| c.is_ascii_digit()).collect();
    match n.as_str() {
        "1" => Some(true),
        "2" => Some(false),
        _ => None,
    }
}

/// Pista por nombre del tema GTK (`'Adwaita-dark'`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gtk_theme_is_dark(name: &str) -> bool {
    name.to_lowercase().contains("dark")
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn prefers_dark() -> Option<bool> {
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let val = wide("AppsUseLightTheme");
        let mut data: u32 = 0;
        let mut size: u32 = 4;
        // SAFETY: punteros válidos a búferes locales del tamaño indicado.
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut _, &mut size)
        };
        (r == 0).then_some(data == 0)
    }

    pub fn locale() -> String {
        let mut buf = [0u16; 85];
        // SAFETY: búfer de LOCALE_NAME_MAX_LENGTH (85) caracteres.
        let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if n > 1 { String::from_utf16_lossy(&buf[..(n - 1) as usize]) } else { String::new() }
    }

    pub fn reduced_motion() -> bool {
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION escribe un BOOL en el puntero dado.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0) };
        ok != 0 && on == 0
    }
}

#[cfg(not(windows))]
mod imp {
    use std::process::Command;

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        let o = Command::new(cmd).args(args).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
    }

    pub fn prefers_dark() -> Option<bool> {
        let portal = run(
            "gdbus",
            &[
                "call", "--session", "--timeout", "1", "--dest", "org.freedesktop.portal.Desktop", "--object-path",
                "/org/freedesktop/portal/desktop", "--method", "org.freedesktop.portal.Settings.Read",
                "org.freedesktop.appearance", "color-scheme",
            ],
        )
        .and_then(|s| super::parse_portal_color_scheme(&s));
        if portal.is_some() {
            return portal;
        }
        if let Some(s) = run("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]) {
            if s.contains("dark") {
                return Some(true);
            }
            if s.contains("light") {
                return Some(false);
            }
        }
        run("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"])
            .map(|s| super::gtk_theme_is_dark(&s))
            .or_else(|| std::env::var("GTK_THEME").ok().map(|s| super::gtk_theme_is_dark(&s)))
    }

    pub fn locale() -> String {
        for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(k)
                && !v.is_empty()
                && v != "C"
                && v != "POSIX"
            {
                return v;
            }
        }
        String::new()
    }

    pub fn reduced_motion() -> bool {
        run("gsettings", &["get", "org.gnome.desktop.interface", "enable-animations"]).is_some_and(|s| s.trim() == "false")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_parsing() {
        assert_eq!(parse_portal_color_scheme("(<<uint32 1>>,)\n"), Some(true));
        assert_eq!(parse_portal_color_scheme("(<<uint32 2>>,)"), Some(false));
        assert_eq!(parse_portal_color_scheme("(<<uint32 0>>,)"), None);
        assert!(gtk_theme_is_dark("'Adwaita-dark'"));
        assert!(!gtk_theme_is_dark("'Yaru'"));
    }

    #[test]
    fn os_queries_do_not_panic() {
        let _ = os_prefers_dark();
        let _ = os_locale();
        let _ = reduced_motion();
    }
}
