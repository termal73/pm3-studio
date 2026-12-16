//! Diálogos de fichero no bloqueantes para los paneles del paquete B.
//!
//! El diálogo nativo se abre en un hilo; el resultado vuelve por un canal y se
//! recoge en un fotograma posterior con [`take`]. Cancelar devuelve una lista
//! vacía, que quien llama trata como "no hacer nada". Así el bucle de egui
//! nunca queda dentro de un diálogo modal.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Open,
    OpenMany,
    Save,
    Folder,
}

static PENDING: Mutex<Option<HashMap<String, Receiver<Vec<PathBuf>>>>> = Mutex::new(None);

/// Abre el diálogo `key` si no hay otro abierto con la misma clave.
pub fn open(ctx: &eframe::egui::Context, key: &str, mode: Pick, dlg: rfd::FileDialog) {
    let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    if map.contains_key(key) {
        return;
    }
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("pm3gui-file-dialog".into()).spawn(move || {
        let r: Vec<PathBuf> = match mode {
            Pick::Open => dlg.pick_file().into_iter().collect(),
            Pick::OpenMany => dlg.pick_files().unwrap_or_default(),
            Pick::Save => dlg.save_file().into_iter().collect(),
            Pick::Folder => dlg.pick_folder().into_iter().collect(),
        };
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    if spawned.is_ok() {
        map.insert(key.to_string(), rx);
    }
}

/// `Some(rutas)` cuando el diálogo `key` ha terminado (vacío = cancelado).
pub fn take(key: &str) -> Option<Vec<PathBuf>> {
    let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.as_mut()?;
    let r = match map.get(key)?.try_recv() {
        Ok(v) => v,
        // El hilo terminó sin responder: equivale a cancelar.
        Err(TryRecvError::Disconnected) => Vec::new(),
        Err(TryRecvError::Empty) => return None,
    };
    map.remove(key);
    Some(r)
}

pub fn is_open(key: &str) -> bool {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(key))
}

#[cfg(test)]
pub fn inject(key: &str, paths: Vec<PathBuf>) {
    let (tx, rx) = channel();
    let _ = tx.send(paths);
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key.to_string(), rx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_is_a_no_op_and_consumed_once() {
        assert!(take("dlg-test").is_none());
        inject("dlg-test", vec![]);
        assert!(is_open("dlg-test"));
        assert_eq!(take("dlg-test"), Some(vec![]));
        assert!(take("dlg-test").is_none());
        assert!(!is_open("dlg-test"));
    }
}
