//! Conexión con el cliente `proxmark3`.
//!
//! Modo por defecto: **un proceso persistente** por conexión al que se le envían
//! órdenes por stdin. El fin de cada orden se detecta enviando a continuación
//! `rem PM3STUDIO_<n>`: el cliente procesa stdin en orden, así que cuando imprime
//! `remark: PM3STUDIO_<n>` la orden anterior ha terminado. Medido en este equipo:
//! `hw version` tarda ~140 ms en sesión persistente frente a ~920 ms lanzando un
//! proceso por orden (que además reabre el puerto cada vez).
//!
//! Alternativa configurable: un proceso por orden (`-c`). Y un modo simulado para
//! pruebas sin hardware (`PM3STUDIO_MOCK=1`).

use crate::platform::ClientConfig;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum Backend {
    #[default]
    Persistent,
    Spawn,
    Mock,
}

impl Backend {
    pub fn label(self) -> String {
        match self {
            Backend::Persistent => crate::tr!("backend-persistent"),
            Backend::Spawn => crate::tr!("backend-spawn"),
            Backend::Mock => crate::tr!("backend-mock"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub client: ClientConfig,
    pub port: Option<String>,
    pub backend: Backend,
    pub dump_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Ok,
    Cancelled,
    /// El cliente terminó inesperadamente durante la orden.
    Lost,
}

#[derive(Debug)]
pub enum SessionEvent {
    /// Cliente listo. `offline` si se arrancó sin puerto.
    Ready { offline: bool },
    Output { job: u64, bytes: Vec<u8> },
    Done { job: u64, output: String, status: JobStatus, elapsed: Duration },
    /// El cliente no arrancó o se cerró; `output` incluye lo que imprimió.
    Exited { reason: String, output: String },
}

enum Ctrl {
    Run { id: u64, cmd: String },
    Shutdown,
}

pub struct Session {
    ctrl: Sender<Ctrl>,
    pub events: Receiver<SessionEvent>,
    next_id: AtomicU64,
    child: Arc<Mutex<Option<Child>>>,
    cancel_flag: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    /// Para informar de las órdenes rechazadas sin pasar por el hilo de la sesión.
    ev_tx: Sender<SessionEvent>,
    backend: Backend,
}

pub const MARK: &str = "PM3STUDIO_";

impl Session {
    pub fn start(config: SessionConfig, repaint: Arc<dyn Fn() + Send + Sync>) -> Session {
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(AtomicBool::new(false));
        let w = Worker {
            cfg: config.clone(),
            ev: ev_tx.clone(),
            repaint,
            child: child.clone(),
            cancel: cancel_flag.clone(),
            busy: busy.clone(),
        };
        thread::Builder::new()
            .name("pm3-session".into())
            .spawn(move || w.run(ctrl_rx))
            .ok();
        Session { ctrl: ctrl_tx, events: ev_rx, next_id: AtomicU64::new(1), child, cancel_flag, busy, ev_tx, backend: config.backend }
    }

    /// Encola una orden. Devuelve su identificador. Único punto de entrada hacia el
    /// stdin del cliente: una orden con caracteres de control (o con `;` en el modo
    /// `-c`, donde el cliente separa órdenes con `;`) se rechaza sin enviarse.
    pub fn submit(&self, cmd: &str) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        if let Err(why) = check_line(cmd, self.backend == Backend::Spawn) {
            let _ = self.ev_tx.send(SessionEvent::Done {
                job: id,
                output: format!("[!!] Orden rechazada: {why}\n"),
                status: JobStatus::Cancelled,
                elapsed: Duration::ZERO,
            });
            return id;
        }
        let _ = self.ctrl.send(Ctrl::Run { id, cmd: cmd.to_string() });
        id
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    /// Cancela la orden en curso matando el proceso del cliente; la sesión se
    /// relanza sola a continuación.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        if let Ok(mut g) = self.child.lock()
            && let Some(c) = g.as_mut()
        {
            let _ = c.kill();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.ctrl.send(Ctrl::Shutdown);
        if let Ok(mut g) = self.child.lock()
            && let Some(mut c) = g.take()
        {
            if let Some(stdin) = c.stdin.as_mut() {
                let _ = stdin.write_all(b"quit\n");
            }
            let deadline = Instant::now() + Duration::from_millis(1500);
            loop {
                match c.try_wait() {
                    Ok(Some(_)) => break,
                    _ if Instant::now() > deadline => {
                        let _ = c.kill();
                        let _ = c.wait();
                        break;
                    }
                    _ => thread::sleep(Duration::from_millis(30)),
                }
            }
        }
    }
}

struct Worker {
    cfg: SessionConfig,
    ev: Sender<SessionEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    child: Arc<Mutex<Option<Child>>>,
    cancel: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
}

/// Valida una orden antes de enviarla al cliente: una sola línea, sin caracteres de
/// control. `spawn` (`-c`): el cliente parte la cadena por `;`, así que se prohíbe.
pub fn check_line(cmd: &str, spawn: bool) -> Result<(), String> {
    if cmd.chars().any(|c| c.is_control() && c != '\t') {
        return Err("contiene saltos de línea o caracteres de control.".into());
    }
    if spawn && cmd.contains(';') {
        return Err("contiene `;` (separador de órdenes del cliente en modo `-c`).".into());
    }
    Ok(())
}

/// ¿Es seguro pasar `p` como ruta entre comillas? Sin comillas (no hay forma de
/// escaparlas en el cliente), `;` ni caracteres de control.
pub fn path_is_safe(p: &str) -> bool {
    !p.chars().any(|c| c.is_control() || c == '"' || c == ';')
}

/// Entrecomilla una ruta para una orden. Si no es segura devuelve una cadena con un
/// carácter NUL, que `check_line` rechaza al enviar (así se rechaza, no se altera).
pub fn quote_path(p: &str) -> String {
    if path_is_safe(p) { format!("\"{p}\"") } else { format!("\"\0{}\"", p.len()) }
}

/// Órdenes de preparación al arrancar el cliente (no se guardan en sus preferencias:
/// se arranca con `--incognito`). Si la carpeta de volcados no es segura se omite.
pub fn init_commands(dump_dir: &std::path::Path) -> Vec<String> {
    let d = dump_dir.to_string_lossy();
    let mut v = vec!["prefs set color --ansi".to_string()];
    if path_is_safe(&d) {
        v.push(format!("prefs set savepaths -c --dump \"{d}\" --def \"{d}\""));
    }
    v
}

/// Quita del texto las líneas de control (`rem PM3STUDIO_n` y su `remark:`).
pub fn clean_output(raw: &str) -> String {
    raw.split_inclusive('\n')
        .filter(|l| !l.contains(MARK))
        .collect::<String>()
}

impl Worker {
    fn send(&self, e: SessionEvent) {
        let _ = self.ev.send(e);
        (self.repaint)();
    }

    fn run(self, ctrl: Receiver<Ctrl>) {
        match self.cfg.backend {
            Backend::Persistent => self.run_persistent(ctrl),
            Backend::Spawn => self.run_spawn(ctrl),
            Backend::Mock => self.run_mock(ctrl),
        }
    }

    fn spawn_child(&self, extra: &[String]) -> std::io::Result<(Child, Receiver<Vec<u8>>)> {
        let mut cmd = self.cfg.client.command();
        if let Some(p) = &self.cfg.port {
            cmd.arg(p);
        }
        cmd.arg("-f").arg("--incognito");
        cmd.args(extra);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        for mut src in [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
            child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tx = tx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match src.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
        Ok((child, rx))
    }

    fn write_stdin(&self, s: &str) -> bool {
        if let Ok(mut g) = self.child.lock()
            && let Some(c) = g.as_mut()
            && let Some(stdin) = c.stdin.as_mut()
        {
            return stdin.write_all(s.as_bytes()).and_then(|_| stdin.flush()).is_ok();
        }
        false
    }

    /// Arranca el cliente y espera a que procese las órdenes de preparación.
    fn boot(&self) -> Option<Receiver<Vec<u8>>> {
        let (child, rx) = match self.spawn_child(&[]) {
            Ok(v) => v,
            Err(e) => {
                self.send(SessionEvent::Exited {
                    reason: format!("No se pudo ejecutar {}: {e}", self.cfg.client.exe.display()),
                    output: String::new(),
                });
                return None;
            }
        };
        *self.child.lock().ok()? = Some(child);
        let mut script = init_commands(&self.cfg.dump_dir).join("\n");
        script.push_str(&format!("\nrem {MARK}READY\n"));
        if !self.write_stdin(&script) {
            self.send(SessionEvent::Exited { reason: "El cliente cerró la entrada estándar.".into(), output: String::new() });
            return None;
        }
        let mut acc = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(25);
        let needle = format!("remark: {MARK}READY");
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(b) => {
                    acc.extend_from_slice(&b);
                    if String::from_utf8_lossy(&acc).contains(&needle) {
                        self.send(SessionEvent::Ready { offline: self.cfg.port.is_none() });
                        return Some(rx);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if Instant::now() > deadline {
                        self.kill_child();
                        self.send(SessionEvent::Exited {
                            reason: "El cliente no respondió a tiempo.".into(),
                            output: String::from_utf8_lossy(&acc).to_string(),
                        });
                        return None;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.reap();
                    self.send(SessionEvent::Exited {
                        reason: "El cliente se cerró al arrancar.".into(),
                        output: String::from_utf8_lossy(&acc).to_string(),
                    });
                    return None;
                }
            }
        }
    }

    fn kill_child(&self) {
        if let Ok(mut g) = self.child.lock()
            && let Some(mut c) = g.take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn reap(&self) {
        if let Ok(mut g) = self.child.lock()
            && let Some(mut c) = g.take()
        {
            let _ = c.wait();
        }
    }

    fn run_persistent(self, ctrl: Receiver<Ctrl>) {
        let Some(mut rx) = self.boot() else { return };
        loop {
            let (id, cmd) = match ctrl.recv() {
                Ok(Ctrl::Run { id, cmd }) => (id, cmd),
                Ok(Ctrl::Shutdown) | Err(_) => return,
            };
            self.busy.store(true, Ordering::Relaxed);
            self.cancel.store(false, Ordering::SeqCst);
            let started = Instant::now();
            let mut script = format!("{cmd}\n");
            // `hw tune` abre la ventana de gráficas Qt: se cierra en cuanto acaba.
            if cmd.trim_start().starts_with("hw tune") {
                script.push_str("data hide\n");
            }
            script.push_str(&format!("rem {MARK}{id}\n"));
            let needle = format!("remark: {MARK}{id}");
            let mut acc: Vec<u8> = Vec::new();
            let status = if !self.write_stdin(&script) {
                JobStatus::Lost
            } else {
                loop {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(b) => {
                            acc.extend_from_slice(&b);
                            self.send(SessionEvent::Output { job: id, bytes: b });
                            if String::from_utf8_lossy(&acc).contains(&needle) {
                                break JobStatus::Ok;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            if let Ok(mut g) = self.child.lock()
                                && let Some(c) = g.as_mut()
                                && let Ok(Some(_)) = c.try_wait()
                            {
                                // Proceso muerto: quedan datos por drenar en el canal.
                                drop(g);
                                while let Ok(b) = rx.recv_timeout(Duration::from_millis(50)) {
                                    acc.extend_from_slice(&b);
                                }
                                break if self.cancel.load(Ordering::SeqCst) { JobStatus::Cancelled } else { JobStatus::Lost };
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            break if self.cancel.load(Ordering::SeqCst) { JobStatus::Cancelled } else { JobStatus::Lost };
                        }
                    }
                }
            };
            let output = clean_output(&String::from_utf8_lossy(&acc));
            self.busy.store(false, Ordering::Relaxed);
            self.send(SessionEvent::Done { job: id, output: output.clone(), status, elapsed: started.elapsed() });
            match status {
                JobStatus::Ok => {}
                JobStatus::Cancelled => {
                    self.reap();
                    // Relanzar el cliente para seguir trabajando.
                    match self.boot() {
                        Some(r) => rx = r,
                        None => return,
                    }
                }
                JobStatus::Lost => {
                    self.reap();
                    self.send(SessionEvent::Exited { reason: "El cliente se cerró inesperadamente.".into(), output });
                    return;
                }
            }
        }
    }

    fn run_spawn(self, ctrl: Receiver<Ctrl>) {
        self.send(SessionEvent::Ready { offline: self.cfg.port.is_none() });
        loop {
            let (id, cmd) = match ctrl.recv() {
                Ok(Ctrl::Run { id, cmd }) => (id, cmd),
                Ok(Ctrl::Shutdown) | Err(_) => return,
            };
            self.busy.store(true, Ordering::Relaxed);
            self.cancel.store(false, Ordering::SeqCst);
            let started = Instant::now();
            let mut all = init_commands(&self.cfg.dump_dir);
            all.push(cmd.clone());
            if cmd.trim_start().starts_with("hw tune") {
                all.push("data hide".into());
            }
            let (child, rx) = match self.spawn_child(&["-c".into(), all.join("; ")]) {
                Ok(v) => v,
                Err(e) => {
                    self.busy.store(false, Ordering::Relaxed);
                    self.send(SessionEvent::Done {
                        job: id,
                        output: format!("[!!] No se pudo ejecutar el cliente: {e}\n"),
                        status: JobStatus::Lost,
                        elapsed: started.elapsed(),
                    });
                    continue;
                }
            };
            if let Ok(mut g) = self.child.lock() {
                *g = Some(child);
            }
            let mut acc = Vec::new();
            while let Ok(b) = rx.recv() {
                acc.extend_from_slice(&b);
                self.send(SessionEvent::Output { job: id, bytes: b });
            }
            self.reap();
            let status = if self.cancel.load(Ordering::SeqCst) { JobStatus::Cancelled } else { JobStatus::Ok };
            self.busy.store(false, Ordering::Relaxed);
            self.send(SessionEvent::Done {
                job: id,
                output: clean_output(&String::from_utf8_lossy(&acc)),
                status,
                elapsed: started.elapsed(),
            });
        }
    }

    fn run_mock(self, ctrl: Receiver<Ctrl>) {
        thread::sleep(Duration::from_millis(250));
        self.send(SessionEvent::Ready { offline: self.cfg.port.is_none() });
        loop {
            let (id, cmd) = match ctrl.recv() {
                Ok(Ctrl::Run { id, cmd }) => (id, cmd),
                Ok(Ctrl::Shutdown) | Err(_) => return,
            };
            self.busy.store(true, Ordering::Relaxed);
            self.cancel.store(false, Ordering::SeqCst);
            let started = Instant::now();
            let (text, delay_ms) = crate::mock::respond(&cmd);
            let echo = format!("[\x1b[1;32musb\x1b[0m|\x1b[32mscript\x1b[0m] pm3 --> {cmd}\r\n");
            let mut acc = echo.clone().into_bytes();
            self.send(SessionEvent::Output { job: id, bytes: echo.into_bytes() });
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            let per_line = if lines.is_empty() { 0 } else { delay_ms / lines.len() as u64 };
            let mut status = JobStatus::Ok;
            for l in lines {
                if self.cancel.load(Ordering::SeqCst) {
                    status = JobStatus::Cancelled;
                    break;
                }
                thread::sleep(Duration::from_millis(per_line));
                acc.extend_from_slice(l.as_bytes());
                self.send(SessionEvent::Output { job: id, bytes: l.as_bytes().to_vec() });
            }
            self.busy.store(false, Ordering::Relaxed);
            self.send(SessionEvent::Done {
                job: id,
                output: String::from_utf8_lossy(&acc).to_string(),
                status,
                elapsed: started.elapsed(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_removes_markers() {
        let raw = "[usb|script] pm3 --> hw ping\r\n[+] Ping sent\r\n[usb|script] pm3 --> rem PM3STUDIO_4\r\n[+] 2026-12-15T23:19:47Z remark: PM3STUDIO_4\r\n";
        assert_eq!(clean_output(raw), "[usb|script] pm3 --> hw ping\r\n[+] Ping sent\r\n");
    }

    #[test]
    fn init_sets_color_and_paths() {
        let c = init_commands(std::path::Path::new("C:\\data\\dumps"));
        assert_eq!(c[0], "prefs set color --ansi");
        assert!(c[1].contains("--dump \"C:\\data\\dumps\""));
    }

    #[test]
    fn sec_check_line_rejects_control_chars() {
        assert!(check_line("hw version", false).is_ok());
        assert!(check_line("hw version\nhw tune", false).is_err());
        assert!(check_line("hw version\rquit", false).is_err());
        assert!(check_line("a\u{1b}b", false).is_err());
        assert!(check_line("a\0b", false).is_err());
        assert!(check_line("data plot; hw tune", true).is_err());
        assert!(check_line("data plot; hw tune", false).is_ok());
    }

    #[test]
    fn sec_quote_path_rejects_quotes_and_newlines() {
        assert_eq!(quote_path("C:\\d\\a b.bin"), "\"C:\\d\\a b.bin\"");
        for bad in ["a\" --force \"b", "a\nb", "a;b"] {
            let line = format!("hf mf eload -f {}", quote_path(bad));
            assert!(check_line(&line, false).is_err(), "{bad}");
        }
    }

    #[test]
    fn sec_init_skips_unsafe_dump_dir() {
        let c = init_commands(std::path::Path::new("C:\\x\" --def \"y"));
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn sec_submit_rejects_multiline() {
        let cfg = SessionConfig {
            client: ClientConfig::from_exe(PathBuf::from("none")),
            port: Some("COM9".into()),
            backend: Backend::Mock,
            dump_dir: std::env::temp_dir(),
        };
        let s = Session::start(cfg, Arc::new(|| {}));
        let id = s.submit("hw version\nhw tune");
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(SessionEvent::Done { job, output, status, .. }) = s.events.recv_timeout(Duration::from_millis(200))
                && job == id
            {
                assert_eq!(status, JobStatus::Cancelled);
                assert!(output.contains("rechazada"));
                return;
            }
        }
        panic!("sin evento");
    }

    #[test]
    fn mock_session_roundtrip() {
        let cfg = SessionConfig {
            client: ClientConfig::from_exe(PathBuf::from("none")),
            port: Some("COM9".into()),
            backend: Backend::Mock,
            dump_dir: std::env::temp_dir(),
        };
        let s = Session::start(cfg, Arc::new(|| {}));
        let id = s.submit("hw version");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut done = None;
        while Instant::now() < deadline {
            if let Ok(SessionEvent::Done { job, output, status, .. }) = s.events.recv_timeout(Duration::from_millis(200))
                && job == id
            {
                done = Some((output, status));
                break;
            }
        }
        let (out, st) = done.expect("done");
        assert_eq!(st, JobStatus::Ok);
        let v = crate::parse::hw::parse_hw_version(&crate::ansi::to_plain_lines(&out)).unwrap();
        assert_eq!(v.flash_kb, Some(512));
    }
}
