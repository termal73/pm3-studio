//! Flipper Zero por su CLI de USB (puerto serie, indicador `>: `), en un hilo
//! propio y sin tocar nunca la sesión del Proxmark3.
//!
//! Órdenes y formatos según `applications/services/storage/storage_cli.c` de
//! flipperdevices/flipperzero-firmware (rama `dev`):
//! - `storage list <ruta>`: `\t[D] nombre` y `\t[F] nombre 123b`, o `\tEmpty`.
//! - `storage read <ruta>`: `Size: N\r\n`, los N bytes y `\r\n`.
//! - `storage write_chunk <ruta> <N>`: `Ready\r\n`, lee N bytes y los añade.
//! - `storage remove <ruta>`, `storage stat <ruta>` (`File, size: Nb`).
//! - Errores: `Storage error: ...`.
//!
//! Seguridad: solo se usan esas órdenes, solo bajo las carpetas de tarjetas de
//! `/ext`, con nombres validados, tamaños limitados y la respuesta tratada como
//! datos no fiables. Nunca firmware, ajustes ni `factory_reset`. Escribir pide
//! activarlo en Ajustes y confirmar. Sin probar todavía con un Flipper real.

use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// VID/PID del Flipper Zero (CDC de STMicroelectronics), distinto del Proxmark3.
pub const VID: u16 = 0x0483;
pub const PID: u16 = 0x5740;
/// Carpetas que se pueden ver (y, con permiso, escribir).
pub const ROOTS: [&str; 3] = ["/ext/nfc", "/ext/lfrfid", "/ext/picopass"];
/// Tamaño máximo de un fichero que se lee o se envía.
pub const MAX_FILE: usize = 256 * 1024;
/// Entradas máximas de un listado.
pub const MAX_ITEMS: usize = 2000;
const PROMPT: &[u8] = b">: ";
const CHUNK: usize = 512;
/// Silencio que se considera "el Flipper ha terminado de enviar".
const IDLE: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

/// Puertos con un Flipper Zero conectado.
pub fn scan() -> Vec<String> {
    let Ok(ports) = serialport::available_ports() else { return vec![] };
    let mut v: Vec<String> = ports
        .into_iter()
        .filter(|p| matches!(&p.port_type, serialport::SerialPortType::UsbPort(u) if u.vid == VID && u.pid == PID))
        .map(|p| p.port_name)
        .filter(|n| !n.starts_with("/dev/tty."))
        .collect();
    v.sort();
    v
}

/// Nombre de fichero aceptable en el Flipper (sin rutas, comillas ni control).
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 120 && n != "." && n != ".." && !n.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '"'))
}

/// Ruta confinada a una de las carpetas de tarjetas, sin `..`.
pub fn confined(path: &str) -> bool {
    ROOTS.iter().any(|r| path == *r || path.strip_prefix(r).is_some_and(|rest| rest.starts_with('/') && rest[1..].split('/').all(valid_name)))
}

/// Salida de `storage list` → entradas (lo que no encaja se ignora).
pub fn parse_list(out: &str) -> Vec<Item> {
    let mut v = Vec::new();
    for l in out.lines() {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("[D] ") {
            if valid_name(n) {
                v.push(Item { name: n.to_string(), dir: true, size: 0 });
            }
        } else if let Some(rest) = l.strip_prefix("[F] ")
            && let Some((n, sz)) = rest.rsplit_once(' ')
            && let Some(sz) = sz.strip_suffix('b').and_then(|s| s.parse().ok())
            && valid_name(n)
        {
            v.push(Item { name: n.to_string(), dir: false, size: sz });
        }
        if v.len() >= MAX_ITEMS {
            break;
        }
    }
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

fn storage_error(out: &str) -> Option<String> {
    out.lines().find_map(|l| l.trim().strip_prefix("Storage error: ").map(|e| e.chars().filter(|c| !c.is_control()).take(80).collect()))
}

/// Conversación con la CLI sobre cualquier canal (puerto serie o simulado).
pub struct Cli<T: Read + Write> {
    io: T,
    timeout: Duration,
    /// Una respuesta se dejó a medias (error, tope o tiempo agotado): lo que
    /// queda por llegar se descarta antes de la siguiente orden.
    desync: bool,
}

impl<T: Read + Write> Cli<T> {
    pub fn new(io: T) -> Self {
        Cli { io, timeout: Duration::from_secs(5), desync: false }
    }

    /// Espera el primer indicador (el Flipper saluda al abrir el puerto).
    pub fn hello(&mut self) -> Result<(), String> {
        self.io.write_all(b"\r").map_err(|e| e.to_string())?;
        self.read_until(|b| b.ends_with(PROMPT)).map(|_| ())
    }

    fn read_until(&mut self, done: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>, String> {
        let r = self.read_until_inner(done);
        if r.is_err() {
            self.desync = true;
        }
        r
    }

    fn read_until_inner(&mut self, done: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>, String> {
        let start = Instant::now();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !done(&buf) {
            if start.elapsed() > self.timeout {
                return Err("timeout".into());
            }
            if buf.len() > MAX_FILE + 4096 {
                return Err("too large".into());
            }
            match self.io.read(&mut chunk) {
                Ok(0) => std::thread::sleep(Duration::from_millis(5)),
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(buf)
    }

    /// Descarta lo que llegue hasta que haya un rato de silencio (con tope).
    fn drain(&mut self) {
        let start = Instant::now();
        let mut last = Instant::now();
        let mut chunk = [0u8; 1024];
        while last.elapsed() < IDLE && start.elapsed() < self.timeout * 4 {
            match self.io.read(&mut chunk) {
                Ok(0) => std::thread::sleep(Duration::from_millis(5)),
                Ok(_) => last = Instant::now(),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => break,
            }
        }
    }

    /// Vuelve a un indicador limpio tras una respuesta abandonada.
    fn resync(&mut self) -> Result<(), String> {
        self.drain();
        self.io.write_all(b"\r").map_err(|e| e.to_string())?;
        self.read_until_inner(|b| b.ends_with(PROMPT))?;
        self.desync = false;
        Ok(())
    }

    fn send(&mut self, cmd: &str) -> Result<(), String> {
        if self.desync {
            self.resync()?;
        }
        self.io.write_all(cmd.as_bytes()).and_then(|_| self.io.write_all(b"\r")).map_err(|e| e.to_string())
    }

    fn run(&mut self, cmd: &str) -> Result<String, String> {
        self.send(cmd)?;
        let out = self.read_until(|b| b.ends_with(PROMPT))?;
        let s = String::from_utf8_lossy(&out[..out.len() - PROMPT.len()]).to_string();
        // Fuera el eco de la orden.
        let s = s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default();
        match storage_error(&s) {
            Some(e) => Err(e),
            None => Ok(s),
        }
    }

    pub fn list(&mut self, dir: &str) -> Result<Vec<Item>, String> {
        if !confined(dir) {
            return Err("path".into());
        }
        self.run(&format!("storage list \"{dir}\"")).map(|o| parse_list(&o))
    }

    /// Lee un fichero: exactamente los bytes que anuncia `Size:` (con tope).
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        if !confined(path) {
            return Err("path".into());
        }
        self.send(&format!("storage read \"{path}\""))?;
        let head_end = |b: &[u8]| -> Option<(usize, usize)> {
            // Tras el eco de la orden (la ruta podría contener el texto buscado).
            let skip = b.iter().position(|&c| c == b'\n')? + 1;
            let i = b[skip..].windows(6).position(|w| w == b"Size: ")? + skip;
            let nl = b[i..].iter().position(|&c| c == b'\n')? + i;
            let n: usize = std::str::from_utf8(&b[i + 6..nl]).ok()?.trim().parse().ok()?;
            Some((nl + 1, n))
        };
        let out = self.read_until(|b| {
            let err = String::from_utf8_lossy(b).contains("Storage error: ");
            match head_end(b) {
                // Tras los datos llegan `\r\n` y el indicador: si el contenido
                // acaba en `>: ` no se confunde con el final.
                Some((s, n)) => n > MAX_FILE || (b.len() >= s + n + 2 + PROMPT.len() && b.ends_with(PROMPT)),
                None => err && b.ends_with(PROMPT),
            }
        })?;
        let Some((s, n)) = head_end(&out) else {
            return Err(storage_error(&String::from_utf8_lossy(&out)).unwrap_or_else(|| "?".into()));
        };
        if n > MAX_FILE {
            // El Flipper sigue enviando el fichero: se descarta antes de seguir.
            self.desync = true;
            return Err("too large".into());
        }
        Ok(out[s..s + n].to_vec())
    }

    pub fn exists(&mut self, path: &str) -> Result<bool, String> {
        if !confined(path) {
            return Err("path".into());
        }
        self.send(&format!("storage stat \"{path}\""))?;
        let out = String::from_utf8_lossy(&self.read_until(|b| b.ends_with(PROMPT))?).to_string();
        Ok(out.split_once('\n').is_some_and(|(_, body)| body.contains("File, size:")))
    }

    /// Escribe un fichero nuevo (borra antes el anterior solo si `overwrite`).
    pub fn write(&mut self, path: &str, data: &[u8], overwrite: bool) -> Result<(), String> {
        if !confined(path) || ROOTS.contains(&path) {
            return Err("path".into());
        }
        if data.len() > MAX_FILE {
            return Err("too large".into());
        }
        if self.exists(path)? {
            if !overwrite {
                return Err("exists".into());
            }
            self.run(&format!("storage remove \"{path}\""))?;
        }
        for c in data.chunks(CHUNK) {
            self.send(&format!("storage write_chunk \"{path}\" {}", c.len()))?;
            let out = self.read_until(|b| b.ends_with(b"Ready\r\n") || (b.ends_with(PROMPT) && String::from_utf8_lossy(b).contains("error")))?;
            if !out.ends_with(b"Ready\r\n") {
                return Err(storage_error(&String::from_utf8_lossy(&out)).unwrap_or_else(|| "?".into()));
            }
            self.io.write_all(c).map_err(|e| e.to_string())?;
            let out = self.read_until(|b| b.ends_with(PROMPT))?;
            if let Some(e) = storage_error(&String::from_utf8_lossy(&out)) {
                return Err(e);
            }
        }
        Ok(())
    }
}

/// Peticiones al hilo del Flipper.
pub enum Req {
    List(String),
    Read(String),
    Write { path: String, data: Vec<u8>, overwrite: bool },
}

pub enum Resp {
    Connected(String),
    Listed(String, Vec<Item>),
    Read(String, Vec<u8>),
    Written(String),
    Error(String),
    Closed,
}

/// Conexión en segundo plano: un hilo dueño del puerto; la interfaz nunca espera.
pub struct Conn {
    pub tx: Sender<Req>,
    pub rx: Receiver<Resp>,
}

impl Conn {
    /// `port` = `None` para el Flipper simulado (modo demostración y pruebas).
    pub fn open(port: Option<String>) -> Conn {
        let (tx, req_rx) = channel::<Req>();
        let (resp_tx, rx) = channel::<Resp>();
        std::thread::spawn(move || {
            let name = port.clone().unwrap_or_else(|| "demo".into());
            let io: Box<dyn ReadWrite> = match port {
                Some(p) => match serialport::new(&p, 230_400).timeout(Duration::from_millis(100)).open() {
                    Ok(s) => Box::new(s),
                    Err(e) => {
                        let _ = resp_tx.send(Resp::Error(e.to_string()));
                        let _ = resp_tx.send(Resp::Closed);
                        return;
                    }
                },
                None => Box::new(Mock::demo()),
            };
            let mut cli = Cli::new(io);
            if let Err(e) = cli.hello() {
                let _ = resp_tx.send(Resp::Error(e));
                let _ = resp_tx.send(Resp::Closed);
                return;
            }
            let _ = resp_tx.send(Resp::Connected(name));
            for r in req_rx {
                let msg = match r {
                    Req::List(d) => cli.list(&d).map(|v| Resp::Listed(d, v)),
                    Req::Read(p) => cli.read(&p).map(|b| Resp::Read(p, b)),
                    Req::Write { path, data, overwrite } => cli.write(&path, &data, overwrite).map(|_| Resp::Written(path)),
                };
                if resp_tx.send(msg.unwrap_or_else(Resp::Error)).is_err() {
                    break;
                }
            }
        });
        Conn { tx, rx }
    }
}

pub trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

/// Flipper simulado: entiende las mismas órdenes con un sistema de ficheros en memoria.
pub struct Mock {
    files: std::collections::BTreeMap<String, Vec<u8>>,
    out: std::collections::VecDeque<u8>,
    line: Vec<u8>,
    /// Bytes que faltan de un `write_chunk` en curso (ruta, quedan).
    pending: Option<(String, usize)>,
}

impl Mock {
    pub fn new() -> Mock {
        let mut m = Mock { files: Default::default(), out: Default::default(), line: vec![], pending: None };
        m.out.extend(b"\r\n    Welcome to Flipper Zero Command Line Interface!\r\n\r\n>: ");
        m
    }

    pub fn demo() -> Mock {
        let mut m = Mock::new();
        let mfc = crate::export::export(&crate::mock::mock_dump(), crate::export::Format::Flipper);
        m.files.insert("/ext/nfc/Portal.nfc".into(), mfc);
        m.files.insert("/ext/nfc/Saved/Gym.nfc".into(), b"Filetype: Flipper NFC device\nVersion: 4\nDevice type: NTAG/Ultralight\nUID: 04 A1 B2 9F 3C 5D 80\n".to_vec());
        m.files.insert("/ext/lfrfid/Garage.rfid".into(), b"Filetype: Flipper RFID key\nVersion: 1\nKey type: H10301\nData: 2A 30 39\n".to_vec());
        m.files.insert("/ext/picopass/.keep".into(), vec![]);
        m
    }

    fn arg(s: &str) -> (String, &str) {
        let s = s.trim_start();
        if let Some(r) = s.strip_prefix('"') {
            let (a, b) = r.split_once('"').unwrap_or((r, ""));
            (a.to_string(), b.trim())
        } else {
            let (a, b) = s.split_once(' ').unwrap_or((s, ""));
            (a.to_string(), b.trim())
        }
    }

    fn exec(&mut self, cmd: &str) {
        let mut reply: Vec<u8> = Vec::new();
        let (verb, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        let (sub, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let (path, args) = Mock::arg(rest);
        let is_dir = |m: &Mock, p: &str| m.files.keys().any(|k| k.starts_with(&format!("{p}/")));
        match (verb, sub) {
            ("storage", "list") => {
                let mut names = std::collections::BTreeSet::new();
                for (k, v) in &self.files {
                    if let Some(r) = k.strip_prefix(&format!("{path}/")) {
                        match r.split_once('/') {
                            Some((d, _)) => names.insert(format!("\t[D] {d}\r\n")),
                            None => names.insert(format!("\t[F] {r} {}b\r\n", v.len())),
                        };
                    }
                }
                if names.is_empty() {
                    reply.extend(b"\tEmpty\r\n");
                }
                for n in names {
                    reply.extend(n.as_bytes());
                }
            }
            ("storage", "read") => match self.files.get(&path) {
                Some(d) => {
                    reply.extend(format!("Size: {}\r\n", d.len()).as_bytes());
                    reply.extend(d);
                    reply.extend(b"\r\n");
                }
                None => reply.extend(b"Storage error: file/dir not exist\r\n"),
            },
            ("storage", "stat") => match self.files.get(&path) {
                Some(d) => reply.extend(format!("File, size: {}b\r\n", d.len()).as_bytes()),
                None if is_dir(self, &path) => reply.extend(b"Directory\r\n"),
                None => reply.extend(b"Storage error: file/dir not exist\r\n"),
            },
            ("storage", "remove") => {
                if self.files.remove(&path).is_none() {
                    reply.extend(b"Storage error: file/dir not exist\r\n");
                }
            }
            ("storage", "write_chunk") => {
                if let Ok(n) = args.parse::<usize>() {
                    self.files.entry(path.clone()).or_default();
                    self.pending = Some((path, n));
                    self.out.extend(b"Ready\r\n");
                    return;
                }
                reply.extend(b"Usage:\r\n");
            }
            ("", "") => {}
            _ => reply.extend(format!("`{verb}` command not found\r\n").as_bytes()),
        }
        self.out.extend(reply);
        self.out.extend(b"\r\n>: ");
    }
}

impl Default for Mock {
    fn default() -> Self {
        Mock::new()
    }
}

impl Read for Mock {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(self.out.len());
        for b in buf.iter_mut().take(n) {
            *b = self.out.pop_front().unwrap_or(0);
        }
        Ok(n)
    }
}

impl Write for Mock {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        for &c in data {
            if let Some((p, left)) = self.pending.as_mut() {
                self.files.entry(p.clone()).or_default().push(c);
                *left -= 1;
                if *left == 0 {
                    self.pending = None;
                    self.out.extend(b">: ");
                }
                continue;
            }
            if c == b'\r' {
                let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).to_string();
                self.out.extend(line.as_bytes());
                self.out.extend(b"\r\n");
                self.exec(line.trim());
            } else {
                self.line.push(c);
            }
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli() -> Cli<Mock> {
        let mut c = Cli::new(Mock::demo());
        c.hello().unwrap();
        c
    }

    #[test]
    fn paths_are_confined() {
        assert!(confined("/ext/nfc"));
        assert!(confined("/ext/nfc/Saved/a b.nfc"));
        assert!(!confined("/ext/nfc/../subghz/x"));
        assert!(!confined("/ext/nfcx/a"));
        assert!(!confined("/int/nfc/a"));
        assert!(!confined("/ext/nfc/a\"; storage format /ext"));
        assert!(!confined("/ext/apps/x.fap"));
        assert!(!valid_name("a\r\nstorage remove /ext"));
    }

    #[test]
    fn list_and_read_round_trip() {
        let mut c = cli();
        let v = c.list("/ext/nfc").unwrap();
        assert_eq!(v[0], Item { name: "Saved".into(), dir: true, size: 0 });
        assert!(v.iter().any(|i| i.name == "Portal.nfc" && !i.dir && i.size > 100));
        let b = c.read("/ext/nfc/Portal.nfc").unwrap();
        assert!(String::from_utf8_lossy(&b).starts_with("Filetype: Flipper NFC device"));
        assert!(matches!(crate::export::import_bytes(&b, "Portal.nfc"), Ok(crate::export::Imported::Mfc(..))));
        assert!(c.read("/ext/nfc/none.nfc").is_err());
        assert!(c.read("/ext/subghz/x.sub").is_err());
    }

    #[test]
    fn content_with_prompt_inside_is_read_whole() {
        let mut m = Mock::new();
        m.files.insert("/ext/nfc/odd.nfc".into(), b"a\r\n>: b".to_vec());
        let mut c = Cli::new(m);
        c.hello().unwrap();
        assert_eq!(c.read("/ext/nfc/odd.nfc").unwrap(), b"a\r\n>: b");
    }

    /// Canal que entrega un byte por lectura (como un puerto lento).
    struct Slow(Mock);
    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(1);
            self.0.read(&mut buf[..n])
        }
    }
    impl Write for Slow {
        fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
            self.0.write(d)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn sec_flipper_content_ending_in_prompt_keeps_sync() {
        let mut m = Mock::demo();
        m.files.insert("/ext/nfc/p.nfc".into(), b"abc\r\n>: ".to_vec());
        let mut c = Cli::new(Slow(m));
        c.hello().unwrap();
        assert_eq!(c.read("/ext/nfc/p.nfc").unwrap(), b"abc\r\n>: ");
        let v = c.list("/ext/lfrfid").unwrap();
        assert_eq!(v, vec![Item { name: "Garage.rfid".into(), dir: false, size: 70 }]);
    }

    #[test]
    fn sec_flipper_resyncs_after_oversize_read() {
        let mut m = Mock::demo();
        let evil = b"\t[F] evil.rfid 1b\r\n>: ".repeat(MAX_FILE / 20 + 10);
        m.files.insert("/ext/nfc/big.nfc".into(), evil);
        let mut c = Cli::new(m);
        c.hello().unwrap();
        assert_eq!(c.read("/ext/nfc/big.nfc"), Err("too large".into()));
        let v = c.list("/ext/lfrfid").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Garage.rfid");
        assert!(String::from_utf8_lossy(&c.read("/ext/nfc/Saved/Gym.nfc").unwrap()).starts_with("Filetype: Flipper NFC device"));
    }

    #[test]
    fn write_needs_overwrite_for_existing_files() {
        let mut c = cli();
        let data = vec![b'x'; 1300];
        c.write("/ext/nfc/new.nfc", &data, false).unwrap();
        assert_eq!(c.read("/ext/nfc/new.nfc").unwrap(), data);
        assert_eq!(c.write("/ext/nfc/new.nfc", b"y", false), Err("exists".into()));
        c.write("/ext/nfc/new.nfc", b"y", true).unwrap();
        assert_eq!(c.read("/ext/nfc/new.nfc").unwrap(), b"y");
        assert!(c.write("/ext/nfc", b"y", true).is_err());
        assert!(c.write("/ext/nfc/big.nfc", &vec![0; MAX_FILE + 1], true).is_err());
    }

    #[test]
    fn listing_ignores_hostile_names() {
        let v = parse_list("\t[F] ok.nfc 10b\r\n\t[F] bad\"name.nfc 3b\r\n\t[D] ..\r\n\t[F] nosize.nfc\r\n\tEmpty\r\n");
        assert_eq!(v, vec![Item { name: "ok.nfc".into(), dir: false, size: 10 }]);
    }

    #[test]
    fn worker_thread_with_mock() {
        let c = Conn::open(None);
        assert!(matches!(c.rx.recv_timeout(Duration::from_secs(5)), Ok(Resp::Connected(_))));
        c.tx.send(Req::List("/ext/lfrfid".into())).unwrap();
        match c.rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Resp::Listed(d, v)) => {
                assert_eq!(d, "/ext/lfrfid");
                assert_eq!(v[0].name, "Garage.rfid");
            }
            _ => panic!("no listing"),
        }
    }
}
