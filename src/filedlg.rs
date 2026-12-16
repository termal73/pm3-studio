//! Diálogos de fichero no bloqueantes.
//!
//! Abrir un diálogo nativo (`rfd::FileDialog::pick_file`) dentro de
//! `update()` bloquea el hilo de la interfaz y en Windows mete un bucle de
//! mensajes modal dentro del fotograma de egui: al cerrarlo, el estado de
//! puntero/foco de la ventana puede quedar desincronizado y la app deja de
//! responder a los clics (fallo informado tras "Abrir volcado" → Cancelar).
//! Aquí el diálogo se abre en un hilo aparte; el resultado vuelve por un
//! canal y se recoge en un fotograma posterior. Cancelar devuelve una lista
//! vacía, que quien lo usa trata como "no hacer nada".

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Open,
    OpenMany,
    Save,
    Folder,
}

#[derive(Default)]
pub struct FileDlg {
    pending: Option<(String, Receiver<Vec<PathBuf>>)>,
    done: Option<(String, Vec<PathBuf>)>,
}

impl FileDlg {
    /// Abre el diálogo `id` si no hay otro abierto. Devuelve `false` si ya
    /// había uno (el botón no debe abrir dos a la vez).
    pub fn open(&mut self, ctx: &eframe::egui::Context, id: &str, mode: Pick, dlg: rfd::FileDialog) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("file-dialog".into()).spawn(move || {
            let r: Vec<PathBuf> = match mode {
                Pick::Open => dlg.pick_file().into_iter().collect(),
                Pick::OpenMany => dlg.pick_files().unwrap_or_default(),
                Pick::Save => dlg.save_file().into_iter().collect(),
                Pick::Folder => dlg.pick_folder().into_iter().collect(),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            return false;
        }
        self.pending = Some((id.to_string(), rx));
        true
    }

    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    fn poll(&mut self) {
        let Some((id, rx)) = &self.pending else { return };
        match rx.try_recv() {
            Ok(v) => {
                self.done = Some((id.clone(), v));
                self.pending = None;
            }
            // El hilo terminó sin enviar (p. ej. pánico en el diálogo): como cancelar.
            Err(TryRecvError::Disconnected) => {
                self.done = Some((id.clone(), Vec::new()));
                self.pending = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Resultado del diálogo `id` cuando ha terminado: `Some(vec![])` si se
    /// canceló, `Some(rutas)` si se eligió algo, `None` si sigue abierto o es
    /// de otro `id`.
    pub fn take(&mut self, id: &str) -> Option<Vec<PathBuf>> {
        self.poll();
        if self.done.as_ref().is_some_and(|(d, _)| d == id) {
            return self.done.take().map(|(_, v)| v);
        }
        None
    }

    /// Simula el cierre de un diálogo (pruebas y modo e2e).
    pub fn inject(&mut self, id: &str, paths: Vec<PathBuf>) {
        self.pending = None;
        self.done = Some((id.to_string(), paths));
    }
}

/// Diálogos con clave global, para sitios sin estado propio donde guardar
/// un [`FileDlg`] (formularios, ajustes, biblioteca).
static GLOBAL: std::sync::Mutex<Option<std::collections::HashMap<String, FileDlg>>> = std::sync::Mutex::new(None);

/// Abre el diálogo `key` en segundo plano (si no hay ya uno con esa clave).
pub fn open_keyed(ctx: &eframe::egui::Context, key: &str, mode: Pick, dlg: rfd::FileDialog) {
    let mut g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Default::default).entry(key.to_string()).or_default().open(ctx, key, mode, dlg);
}

/// Resultado del diálogo `key` cuando termina (vacío = cancelado).
pub fn take_keyed(key: &str) -> Option<Vec<PathBuf>> {
    let mut g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.as_mut()?;
    let r = map.get_mut(key)?.take(key);
    if r.is_some() {
        map.remove(key);
    }
    r
}

/// Simula el cierre del diálogo `key` (pruebas).
#[cfg(test)]
pub fn inject_keyed(key: &str, paths: Vec<PathBuf>) {
    let mut g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Default::default).entry(key.to_string()).or_default().inject(key, paths);
}

pub fn is_open_keyed(key: &str) -> bool {
    GLOBAL.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.get(key).is_some_and(FileDlg::is_open))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_is_empty_and_consumed_once() {
        let mut d = FileDlg::default();
        assert!(d.take("open").is_none());
        d.inject("open", vec![]);
        assert!(d.take("other").is_none());
        assert_eq!(d.take("open"), Some(vec![]));
        assert!(d.take("open").is_none());
        assert!(!d.is_open());
    }

    #[test]
    fn keyed_unknown_is_none() {
        assert!(take_keyed("nada").is_none());
        assert!(!is_open_keyed("nada"));
    }

    #[test]
    fn keyed_cancel_is_a_no_op_and_consumed_once() {
        assert!(take_keyed("dlg-test").is_none());
        inject_keyed("dlg-test", vec![]);
        assert_eq!(take_keyed("dlg-test"), Some(vec![]));
        assert!(take_keyed("dlg-test").is_none());
        assert!(!is_open_keyed("dlg-test"));
    }

    #[test]
    fn disconnected_thread_counts_as_cancel() {
        let mut d = FileDlg::default();
        let (tx, rx) = channel::<Vec<PathBuf>>();
        drop(tx);
        d.pending = Some(("x".into(), rx));
        assert!(d.is_open());
        assert_eq!(d.take("x"), Some(vec![]));
        assert!(!d.is_open());
    }
}
