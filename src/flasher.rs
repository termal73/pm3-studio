//! Asistente de flasheo en dos pasos: bootrom → fullimage → `hw version`.
//!
//! Gotchas reales que cubre: un bootloader antiguo rechaza el flasheo combinado
//! (por eso siempre se hace en dos pasos), el puerto cambia tras el bootrom o
//! no aparece hasta reconectar con el botón pulsado, y las placas de 256 KB no
//! admiten la imagen `rrg_other`.

use crate::device::{self, DeviceKind};
use crate::platform::ClientConfig;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashStep {
    Bootrom,
    WaitPort,
    Fullimage,
    Verify,
}

#[derive(Debug)]
pub enum FlashMsg {
    Step(FlashStep),
    Log(String),
    /// Hay que reconectar el equipo con el botón pulsado.
    NeedReplug,
    Port(String),
    Done(Result<String, String>),
}

#[derive(Clone, Debug)]
pub struct FlashPlan {
    pub client: ClientConfig,
    pub port: String,
    pub bootrom: PathBuf,
    pub fullimage: PathBuf,
    pub dry_run: bool,
}

/// Clasifica una línea de salida del flasheo.
#[derive(Debug, PartialEq, Eq)]
pub enum LineKind {
    Normal,
    SmallMemory,
    OldBootloader,
    PhdrOutside,
    Failed,
    AllDone,
}

pub fn classify_line(l: &str) -> LineKind {
    if l.contains("Available memory on this board: 256K") || l.contains("Available memory on this board: 128K") {
        LineKind::SmallMemory
    } else if l.contains("does not understand the new CMD_BL_VERSION") {
        LineKind::OldBootloader
    } else if l.contains("PHDR is not contained in Flash") {
        LineKind::PhdrOutside
    } else if l.contains("flashing procedure failed") {
        LineKind::Failed
    } else if l.contains("All done") {
        LineKind::AllDone
    } else {
        LineKind::Normal
    }
}

/// `unlock` permite escribir en la zona del bootloader: solo para la imagen bootrom.
pub fn flash_args(port: &str, image: &std::path::Path, unlock: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![port.into(), "--flash".into()];
    if unlock {
        a.push("--unlock-bootloader".into());
    }
    a.extend(["--image".into(), image.to_string_lossy().into()]);
    a
}

pub struct Flasher {
    pub cancel: Arc<AtomicBool>,
    child: Arc<Mutex<Option<std::process::Child>>>,
}

impl Flasher {
    pub fn start(plan: FlashPlan, tx: Sender<FlashMsg>, repaint: Arc<dyn Fn() + Send + Sync>) -> Flasher {
        let cancel = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (c2, ch2) = (cancel.clone(), child.clone());
        std::thread::spawn(move || {
            let send = |m: FlashMsg| {
                let _ = tx.send(m);
                repaint();
            };
            let r = run(&plan, &send, &c2, &ch2);
            send(FlashMsg::Done(r));
        });
        Flasher { cancel, child }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut g) = self.child.lock()
            && let Some(c) = g.as_mut()
        {
            let _ = c.kill();
        }
    }
}

const MOCK_BOOTROM: &str = include_str!("../tests/samples/flash_bootrom_only_log.txt");
const MOCK_FULL: &str = include_str!("../tests/samples/flash_ok_log.txt");

fn run(plan: &FlashPlan, send: &dyn Fn(FlashMsg), cancel: &AtomicBool, child: &Mutex<Option<std::process::Child>>) -> Result<String, String> {
    send(FlashMsg::Step(FlashStep::Bootrom));
    flash_one(plan, &plan.port, &plan.bootrom, MOCK_BOOTROM, send, cancel, child)?;
    send(FlashMsg::Step(FlashStep::WaitPort));
    let port = if plan.dry_run {
        std::thread::sleep(Duration::from_millis(600));
        plan.port.clone()
    } else {
        wait_port(&plan.port, send, cancel)?
    };
    send(FlashMsg::Port(port.clone()));
    send(FlashMsg::Step(FlashStep::Fullimage));
    flash_one(plan, &port, &plan.fullimage, MOCK_FULL, send, cancel, child)?;
    send(FlashMsg::Step(FlashStep::Verify));
    if plan.dry_run {
        let (out, _) = crate::mock::respond("hw version");
        for l in out.lines() {
            send(FlashMsg::Log(l.to_string()));
        }
        return Ok(port);
    }
    let port = wait_port(&port, send, cancel)?;
    std::thread::sleep(Duration::from_millis(800));
    let mut c = plan.client.command();
    c.args([port.as_str(), "--incognito", "-c", "hw version"]).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let out = c.output().map_err(|e| e.to_string())?;
    let text = crate::ansi::to_plain_lines(&String::from_utf8_lossy(&out.stdout)).join("\n");
    for l in text.lines() {
        send(FlashMsg::Log(l.to_string()));
    }
    let v = crate::parse::hw::parse_hw_version(&text.lines().map(String::from).collect::<Vec<_>>()).ok_or("verify")?;
    if v.os.is_some() { Ok(port) } else { Err("verify".into()) }
}

fn flash_one(
    plan: &FlashPlan,
    port: &str,
    image: &std::path::Path,
    mock: &str,
    send: &dyn Fn(FlashMsg),
    cancel: &AtomicBool,
    child: &Mutex<Option<std::process::Child>>,
) -> Result<(), String> {
    let args = flash_args(port, image, image == plan.bootrom);
    if plan.dry_run {
        send(FlashMsg::Log(format!("(dry-run) {} {}", plan.client.exe.display(), args.join(" "))));
        for l in mock.lines() {
            if cancel.load(Ordering::SeqCst) {
                return Err("cancel".into());
            }
            send(FlashMsg::Log(crate::ansi::strip_level(l).to_string()));
            std::thread::sleep(Duration::from_millis(25));
        }
        return Ok(());
    }
    let mut c = plan.client.command();
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let mut ch = c.spawn().map_err(|e| e.to_string())?;
    let stdout = ch.stdout.take().ok_or("stdout")?;
    let stderr = ch.stderr.take();
    *child.lock().map_err(|_| "lock")? = Some(ch);
    if let Some(e) = stderr {
        std::thread::spawn(move || for _ in BufReader::new(e).lines() {});
    }
    let mut verdict = None;
    let mut ok = false;
    let mut old_bl = false;
    let mut term = crate::ansi::Terminal::default();
    let mut r = BufReader::new(stdout);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        term.feed(&buf);
        for line in term.take_lines() {
            let l = line.plain();
            match classify_line(&l) {
                LineKind::SmallMemory => {
                    // Se aborta ANTES de escribir nada.
                    if let Ok(mut g) = child.lock()
                        && let Some(c) = g.as_mut()
                    {
                        let _ = c.kill();
                    }
                    verdict = Some("small-memory".to_string());
                }
                LineKind::OldBootloader => old_bl = true,
                LineKind::PhdrOutside => verdict = Some("phdr".into()),
                LineKind::Failed => {
                    if verdict.is_none() {
                        verdict = Some(if old_bl { "old-bootloader".into() } else { "flash-failed".into() });
                    }
                }
                LineKind::AllDone => ok = true,
                LineKind::Normal => {}
            }
            send(FlashMsg::Log(crate::ansi::strip_level(&l).to_string()));
        }
    }
    let status = child.lock().ok().and_then(|mut g| g.take()).and_then(|mut c| c.wait().ok());
    if cancel.load(Ordering::SeqCst) {
        return Err("cancel".into());
    }
    if let Some(v) = verdict {
        return Err(v);
    }
    if ok || status.is_some_and(|s| s.success()) { Ok(()) } else { Err("flash-failed".into()) }
}

/// Espera a que vuelva a aparecer un Proxmark (puede ser otro COM).
fn wait_port(previous: &str, send: &dyn Fn(FlashMsg), cancel: &AtomicBool) -> Result<String, String> {
    let start = Instant::now();
    let mut asked = false;
    std::thread::sleep(Duration::from_millis(1500));
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancel".into());
        }
        let ports = device::scan();
        let pick = ports.iter().find(|p| p.name == previous).or_else(|| ports.iter().find(|p| p.kind == DeviceKind::Iceman)).or(ports.first());
        if let Some(p) = pick {
            return Ok(p.name.clone());
        }
        if !asked && start.elapsed() > Duration::from_secs(8) {
            asked = true;
            send(FlashMsg::NeedReplug);
        }
        if start.elapsed() > Duration::from_secs(180) {
            return Err("no-port".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_real_logs() {
        let old = include_str!("../tests/samples/flash_old_bootloader_log.txt");
        assert!(old.lines().any(|l| classify_line(l) == LineKind::OldBootloader));
        assert!(old.lines().any(|l| classify_line(l) == LineKind::PhdrOutside));
        assert!(old.lines().any(|l| classify_line(l) == LineKind::Failed));
        assert!(!MOCK_FULL.lines().any(|l| classify_line(l) == LineKind::Failed));
        assert!(MOCK_FULL.lines().any(|l| classify_line(l) == LineKind::AllDone));
        assert_eq!(classify_line("[=] Available memory on this board: 256K bytes"), LineKind::SmallMemory);
        assert_eq!(classify_line("[=] Available memory on this board: 512K bytes"), LineKind::Normal);
    }

    #[test]
    fn dry_run_flash_completes() {
        let (tx, rx) = std::sync::mpsc::channel();
        let plan = FlashPlan {
            client: ClientConfig::from_exe(PathBuf::from("proxmark3.exe")),
            port: "COM6".into(),
            bootrom: "bootrom.elf".into(),
            fullimage: "fullimage.elf".into(),
            dry_run: true,
        };
        let _f = Flasher::start(plan, tx, Arc::new(|| {}));
        let mut steps = vec![];
        let mut orders = vec![];
        loop {
            match rx.recv_timeout(Duration::from_secs(30)).unwrap() {
                FlashMsg::Step(s) => steps.push(s),
                FlashMsg::Log(l) if l.starts_with("(dry-run)") => orders.push(l),
                FlashMsg::Done(r) => {
                    assert_eq!(r, Ok("COM6".to_string()));
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(steps, vec![FlashStep::Bootrom, FlashStep::WaitPort, FlashStep::Fullimage, FlashStep::Verify]);
        // La zona del bootloader solo se desbloquea al escribir el bootrom.
        assert_eq!(
            orders,
            [
                "(dry-run) proxmark3.exe COM6 --flash --unlock-bootloader --image bootrom.elf",
                "(dry-run) proxmark3.exe COM6 --flash --image fullimage.elf"
            ]
        );
    }
}
