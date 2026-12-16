//! Informe de fallos: un gancho de pánico escribe `crash-<marca>.log` en
//! `data_dir()/crash/` (versión, hilo, mensaje, ubicación y backtrace, con
//! los datos de pago enmascarados) y, en el siguiente arranque, un aviso
//! explica qué pasó y dónde está el informe para adjuntarlo.

use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    crate::platform::data_dir().join("crash")
}

/// Texto del informe (sin secretos: PAN/pistas/titular se enmascaran).
pub fn report(msg: &str, location: &str, thread: &str, backtrace: &str) -> String {
    let body = format!(
        "PM3 Studio {}\nos: {} {}\nthread: {thread}\nlocation: {location}\nmessage: {msg}\n\nbacktrace:\n{backtrace}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    crate::hf::mask::redact(&body)
}

fn write_report(dir: &Path, text: &str) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let p = dir.join(format!("crash-{ts}.log"));
    std::fs::write(&p, text).ok()?;
    Some(p)
}

pub fn install() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let _ = write_report(&dir(), &report(&msg, &loc, &thread, &bt));
        prev(info);
    }));
}

/// Informes aún no mostrados (se marcan como vistos al devolverlos).
pub fn take_unseen(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".log") && !n.ends_with(".seen.log")))
        .collect();
    v.sort();
    let mut out = Vec::new();
    for p in v {
        let seen = p.with_extension("seen.log");
        if std::fs::rename(&p, &seen).is_ok() {
            out.push(seen);
        }
    }
    out
}

/// Aviso nativo en el arranque si la última sesión terminó con un fallo.
/// Se muestra antes de abrir la ventana principal (no hay bucle de eventos).
pub fn notify_previous() {
    let found = take_unseen(&dir());
    let Some(last) = found.last() else { return };
    crate::i18n::set_lang(crate::i18n::resolve(crate::settings::Settings::load().lang));
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title(crate::tr!("hf-crash-title"))
        .set_description(crate::tr!("hf-crash-body", file = last.display().to_string()))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_is_masked_and_marked_seen() {
        let r = report("PAN 4111111111111111 in state", "src/x.rs:1", "main", "0: frame");
        assert!(!r.contains("4111111111111111"));
        assert!(r.contains("location: src/x.rs:1"));
        let d = std::env::temp_dir().join(format!("pm3-studio-crash-{}", std::process::id()));
        let p = write_report(&d, &r).unwrap();
        assert!(p.exists());
        let seen = take_unseen(&d);
        assert_eq!(seen.len(), 1);
        assert!(take_unseen(&d).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
