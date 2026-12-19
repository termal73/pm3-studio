//! Aplicación: estado, ventana sin marco, navegación y diálogos comunes.

mod backup;
mod sync;
mod chrome;
mod commands;
mod console;
mod device;
mod dumps;
mod firmware;
mod hf;
mod home;
mod insights;
mod learn;
mod map;
mod lf;
mod settings;
mod share;
mod nas_share;
/// Abre «Compartir» para un volcado de la biblioteca (desde el editor).
pub fn share_open(app: &mut App, p: &std::path::Path) {
    share::open(app, p);
}
mod setup;
mod simulate;
mod widgets;
/// Panel contextual de acciones compartido por HF y LF.
pub mod context;
pub mod batch;
pub mod keystore;
pub mod ndef;
pub mod trace;
pub mod transit;

use crate::ansi::{Line, Terminal};
use crate::builds::{BuildRef, UpdateState};
use crate::commands::Catalog;
use crate::device::PortInfo;
use crate::i18n::{self, LangPref};
use crate::parse::hw::{HwTune, HwVersion};
use crate::session::{Backend, JobStatus, Session, SessionConfig, SessionEvent};
use crate::settings::Settings;
use crate::theme::{ThemeKind, Tokens};
use crate::tr;
use eframe::egui::{self, Color32};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// Inicio orientado a tareas.
    Home,
    Device,
    Lf,
    Hf,
    Dumps,
    Simulate,
    Commands,
    Console,
    Firmware,
    Settings,
    Setup,
    Trace,
    /// Aprender: tutorial, explicaciones y glosario.
    Learn,
}

impl Section {
    pub const MAIN: [Section; 11] = [
        Section::Home,
        Section::Device,
        Section::Lf,
        Section::Hf,
        Section::Dumps,
        Section::Simulate,
        Section::Commands,
        Section::Console,
        Section::Trace,
        Section::Firmware,
        Section::Settings,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Section::Home => "nav-home",
            Section::Device => "nav-device",
            Section::Lf => "nav-lf",
            Section::Hf => "nav-hf",
            Section::Dumps => "nav-dumps",
            Section::Simulate => "nav-sim",
            Section::Commands => "nav-commands",
            Section::Console => "nav-console",
            Section::Firmware => "nav-firmware",
            Section::Settings => "nav-settings",
            Section::Setup => "nav-setup",
            Section::Trace => "trace-nav",
            Section::Learn => "nav-learn",
        }
    }
    pub fn icon(self) -> &'static str {
        use crate::icons as i;
        match self {
            Section::Home => i::HOUSE,
            Section::Device => i::CPU,
            Section::Lf => i::WAVE_SINE,
            Section::Hf => i::CONTACTLESS_PAYMENT,
            Section::Dumps => i::ARCHIVE,
            Section::Simulate => i::BROADCAST,
            Section::Commands => i::LIST_MAGNIFYING_GLASS,
            Section::Console => i::TERMINAL_WINDOW,
            Section::Firmware => i::LIGHTNING,
            Section::Settings => i::GEAR_SIX,
            Section::Setup => i::WRENCH,
            Section::Trace => i::WAVEFORM,
            Section::Learn => i::GRADUATION_CAP,
        }
    }
}

/// Para qué se lanzó cada orden: decide cómo se interpreta su salida.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Console,
    HwVersion,
    HwTune,
    LfSearch,
    LfRead(String),
    T55Detect,
    T55Dump,
    HfSearch,
    Autopwn,
    MagicProbe,
    Explorer,
    Sim,
    /// Escritura confirmada: el resultado se interpreta y se notifica.
    Write(String),
    Quiet,
    /// Trabajo de un panel HF: familia y paso (`crate::hf::HfJob`).
    HfX(crate::hf::HfJob),
    /// Órdenes de los paneles LF (protocolos, chips, T5577).
    LfX(crate::lf::LfJob),
    Tr(crate::transit::TrJob),
}

pub struct Confirm {
    pub title: String,
    pub body: String,
    pub commands: Vec<(String, Job)>,
    /// Palabra que hay que escribir para confirmar (acciones irreversibles).
    pub typed: Option<String>,
    pub input: String,
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Error,
}

#[derive(Default)]
pub struct DeviceState {
    pub version: Option<HwVersion>,
    pub tune: Option<HwTune>,
    pub version_busy: bool,
    pub tune_busy: bool,
    pub error: Option<String>,
    /// Problemas de permisos/udev detectados en Linux (vacío en Windows).
    pub linux_issues: Vec<crate::device::LinuxIssue>,
    /// Revisión del chip ("Rev B") de cada equipo, por identificador estable.
    pub revs: HashMap<String, String>,
}

pub struct UpdateInfo {
    pub latest: Option<BuildRef>,
    pub checked_at: u64,
    pub checking: bool,
    pub online: bool,
    pub client_version: Option<String>,
}

pub enum BgMsg {
    Latest { build: Option<BuildRef>, at: u64, online: bool },
    ClientVersion(String),
    Download(firmware::DlMsg),
}

pub struct App {
    pub t: Tokens,
    pub settings: Settings,
    pub catalog: Catalog,
    pub session: Option<Session>,
    pub session_ready: bool,
    pub session_error: Option<String>,
    pub ports: Vec<PortInfo>,
    pub port: Option<String>,
    last_scan: Instant,
    pub section: Section,
    pub jobs: HashMap<u64, Job>,
    pub running: HashMap<u64, Instant>,
    pub term: Terminal,
    pub console_lines: Vec<Line>,
    pub console: console::ConsoleState,
    pub device: DeviceState,
    pub lf: lf::LfState,
    pub hf: hf::HfState,
    pub dumps: dumps::DumpsState,
    pub sync: sync::SyncUi,
    pub sim: simulate::SimState,
    pub cmds: commands::ExplorerState,
    pub palette: commands::PaletteState,
    pub fw: firmware::FwState,
    pub setup: setup::SetupState,
    pub update: UpdateInfo,
    pub confirm: Option<Confirm>,
    pub toasts: Vec<Toast>,
    pub os_dark: Option<bool>,
    last_os_poll: Instant,
    pub reduced_motion: bool,
    pub bg_tx: Sender<BgMsg>,
    bg_rx: Receiver<BgMsg>,
    pub e2e: Option<chrome::E2e>,
    pub keys: crate::keystore::Store,
    pub kst: keystore::KeystoreUi,
    pub repaint: Arc<dyn Fn() + Send + Sync>,
    pub trace: trace::TraceState,
    pub transit: transit::TransitState,
    pub ndefw: ndef::NdefWriter,
    pub card: crate::cardctx::CardContext,
    /// Últimos volcados leídos o abiertos (pre-relleno de ficheros).
    pub recent: crate::dumpctx::DumpHistory,
    /// Volcado rellenado en cada formulario (por orden), para la nota bajo el campo.
    pub dump_fill: HashMap<String, crate::dumpctx::DumpRef>,
    /// Tutorial en curso y estado de la página Aprender.
    pub tut: crate::tutorial::Tutorial,
    pub learn: learn::LearnUi,
    pub home: home::HomeState,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let e2e = chrome::E2e::from_env();
        let mut settings = Settings::load();
        // PM3STUDIO_E2E_REAL=1: capturas contra el dispositivo real (solo órdenes de lectura).
        if e2e.is_some() {
            crate::platform::set_neutral_paths(true);
            let real = crate::platform::env_flag("E2E_REAL");
            settings.backend = if real { Backend::Persistent } else { Backend::Mock };
        } else if crate::platform::env_flag("MOCK") {
            // PM3STUDIO_MOCK=1: sin hardware, con respuestas simuladas.
            settings.backend = Backend::Mock;
        }
        i18n::set_lang(i18n::resolve(settings.lang));
        let os_dark = crate::sysinfo::os_prefers_dark();
        let t = Tokens::for_kind(settings.theme.resolve(os_dark));
        crate::theme::install_fonts(&ctx);
        t.apply(&ctx);
        let c2 = ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c2.request_repaint());
        let (bg_tx, bg_rx) = std::sync::mpsc::channel();
        let _ = std::fs::create_dir_all(crate::platform::dumps_dir());
        let mut app = App {
            t,
            catalog: Catalog::bundled(),
            session: None,
            session_ready: false,
            session_error: None,
            ports: Vec::new(),
            port: None,
            last_scan: Instant::now() - Duration::from_secs(10),
            section: Section::Home,
            jobs: HashMap::new(),
            running: HashMap::new(),
            term: Terminal::new(),
            console_lines: Vec::new(),
            console: console::ConsoleState::default(),
            device: DeviceState::default(),
            lf: lf::LfState::default(),
            hf: hf::HfState::default(),
            dumps: dumps::DumpsState::new(),
            sync: Default::default(),
            sim: simulate::SimState::default(),
            cmds: commands::ExplorerState::default(),
            palette: commands::PaletteState::default(),
            fw: firmware::FwState::default(),
            setup: setup::SetupState::default(),
            update: UpdateInfo { latest: None, checked_at: 0, checking: false, online: false, client_version: None },
            confirm: None,
            toasts: Vec::new(),
            os_dark,
            last_os_poll: Instant::now(),
            reduced_motion: crate::sysinfo::reduced_motion(),
            bg_tx,
            bg_rx,
            e2e,
            keys: crate::keystore::Store::load(),
            kst: keystore::KeystoreUi::default(),
            repaint,
            trace: Default::default(),
            transit: Default::default(),
            ndefw: Default::default(),
            card: Default::default(),
            recent: Default::default(),
            dump_fill: HashMap::new(),
            tut: Default::default(),
            learn: Default::default(),
            home: Default::default(),
            settings,
        };
        app.load_build_catalog();
        if app.e2e.is_none() {
            app.check_updates(false);
        } else {
            app.update.latest = BuildRef::parse(&format!("rrg_other-20260802-{}", crate::builds::BUNDLED_SHA));
            app.update.online = true;
            app.update.checked_at = crate::builds::now_secs();
        }
        app.query_client_version();
        // Abierto desde un enlace pm3studio:// (argumento ya validado).
        if app.e2e.is_none()
            && let Some(l) = crate::share::from_args(std::env::args_os().map(|a| a.to_string_lossy().into_owned()))
        {
            app.section = Section::Dumps;
            share::open_import(&mut app, Some(l));
        }
        if cfg!(not(windows)) && !app.settings.setup_done && app.client().is_none() && app.e2e.is_none() {
            app.section = Section::Setup;
        }
        app
    }

    pub fn client(&self) -> Option<crate::platform::ClientConfig> {
        crate::platform::detect_client(self.settings.client_path.as_deref())
    }

    /// Carga el commands.json del build en uso si se descargó junto a él.
    pub fn load_build_catalog(&mut self) {
        if let Some(c) = self.client() {
            for dir in [c.dir.clone(), c.dir.join(".."), c.dir.join("../doc")] {
                let p = dir.join("commands.json");
                if let Ok(s) = std::fs::read_to_string(&p)
                    && let Ok(cat) = Catalog::from_json(&s, &p.to_string_lossy())
                {
                    self.catalog = cat;
                    return;
                }
            }
        }
        self.catalog = Catalog::bundled();
    }

    pub fn query_client_version(&mut self) {
        let Some(c) = self.client() else { return };
        if self.settings.backend == Backend::Mock {
            self.update.client_version = Some("Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:15:35".into());
            return;
        }
        let tx = self.bg_tx.clone();
        let rp = self.repaint.clone();
        std::thread::spawn(move || {
            let mut cmd = c.command();
            cmd.arg("--version").stdin(std::process::Stdio::null());
            if let Ok(o) = cmd.output() {
                let text = crate::ansi::to_plain_lines(&String::from_utf8_lossy(&o.stdout)).join("\n");
                if let Some(l) = text.lines().find(|l| l.contains("Iceman") || l.contains("RRG")) {
                    let v = l.split_once(':').map(|x| x.1).unwrap_or(l).trim().to_string();
                    let _ = tx.send(BgMsg::ClientVersion(v));
                    rp();
                }
            }
        });
    }

    pub fn check_updates(&mut self, force: bool) {
        if self.update.checking {
            return;
        }
        self.update.checking = true;
        let tx = self.bg_tx.clone();
        let rp = self.repaint.clone();
        std::thread::spawn(move || {
            let (b, at, online) = crate::builds::latest_cached(force);
            let _ = tx.send(BgMsg::Latest { build: b, at, online });
            rp();
        });
    }

    pub fn update_state(&self) -> UpdateState {
        let legacy = self.ports.iter().any(|p| Some(&p.name) == self.port.as_ref() && p.kind == crate::device::DeviceKind::Legacy);
        let st = crate::builds::evaluate(self.device.version.as_ref(), legacy, self.update.client_version.as_deref(), self.update.latest.as_ref());
        match st {
            UpdateState::Offline { .. } if self.update.latest.is_none() => UpdateState::Offline { cached: None, checked_at: None },
            UpdateState::UpToDate | UpdateState::Available { .. } if !self.update.online && self.update.latest.is_some() && self.update.checked_at == 0 => {
                UpdateState::Offline { cached: self.update.latest.clone(), checked_at: Some(self.update.checked_at) }
            }
            s => s,
        }
    }

    // ---------------------------------------------------------------------
    // Sesión
    // ---------------------------------------------------------------------

    pub fn restart_session(&mut self) {
        self.session = None;
        self.session_ready = false;
        self.jobs.clear();
        self.running.clear();
        self.device = DeviceState::default();
        self.sim.active = None;
        let Some(client) = self.client() else {
            self.session_error = Some(tr!("err-no-client"));
            return;
        };
        if self.settings.backend != Backend::Mock && self.port.is_none() {
            return;
        }
        self.session_error = None;
        let cfg = SessionConfig {
            client,
            port: self.port.clone().or_else(|| Some("COM-SIM".into())),
            backend: self.settings.backend,
            dump_dir: crate::platform::dumps_dir(),
        };
        self.session = Some(Session::start(cfg, self.repaint.clone()));
    }

    pub fn busy(&self) -> bool {
        !self.running.is_empty() || self.sim.active.is_some() || self.session.as_ref().is_some_and(|s| s.is_busy())
    }

    pub fn connected(&self) -> bool {
        self.session.is_some() && self.session_ready
    }

    /// Lanza una orden. Las destructivas en modo simulación no se envían.
    pub fn run(&mut self, cmd: &str, job: Job) -> Option<u64> {
        let session = self.session.as_ref()?;
        if self.settings.dry_run && crate::commands::raw_line_is_destructive(cmd) && !matches!(job, Job::Sim) {
            self.push_console_text(&format!("pm3 --> {cmd}\n{}\n", tr!("dry-run-skipped")));
            self.toast(tr!("dry-run-skipped"), ToastKind::Info);
            return None;
        }
        let id = session.submit(cmd);
        match job {
            Job::Console => self.tut_event(crate::tutorial::Event::ConsoleCommand),
            Job::Sim => self.tut_event(crate::tutorial::Event::SimStarted),
            _ => {}
        }
        self.jobs.insert(id, job);
        self.running.insert(id, Instant::now());
        if !cmd.starts_with("data hide") {
            self.settings.push_history(cmd);
        }
        Some(id)
    }

    pub fn ask_confirm(&mut self, title: String, body: String, commands: Vec<(String, Job)>, typed: Option<String>) {
        self.confirm = Some(Confirm { title, body, commands, typed, input: String::new() });
    }

    pub fn toast(&mut self, text: String, kind: ToastKind) {
        self.toasts.push(Toast { text, kind, until: Instant::now() + Duration::from_secs(5) });
    }

    pub fn push_console_text(&mut self, s: &str) {
        self.term.feed_str(&crate::platform::shown(s));
        self.drain_term();
    }

    fn drain_term(&mut self) {
        let mut l = self.term.take_lines();
        self.console_lines.append(&mut l);
        let n = self.console_lines.len();
        if n > 6000 {
            self.console_lines.drain(..n - 6000);
        }
    }

    fn poll_session(&mut self) {
        let mut events = Vec::new();
        if let Some(s) = &self.session {
            while let Ok(e) = s.events.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                SessionEvent::Ready { offline } => {
                    self.session_ready = true;
                    if !offline && self.device.version.is_none() {
                        self.device.version_busy = true;
                        self.run("hw version", Job::HwVersion);
                    }
                }
                SessionEvent::Output { job, bytes } => {
                    // En modo capturas, sin rutas reales en la consola.
                    match std::str::from_utf8(&bytes).map(|s| (s, crate::platform::shown(s))) {
                        Ok((s, n)) if n != s => self.term.feed_str(&n),
                        _ => self.term.feed(&bytes),
                    }
                    self.drain_term();
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    match self.jobs.get(&job) {
                        Some(Job::Autopwn) => self.hf.on_autopwn_chunk(&text),
                        Some(Job::Sim) => self.sim.on_chunk(&text),
                        Some(Job::HfX(j)) => {
                            let j = j.clone();
                            hf::on_chunk(self, &j, &text);
                        }
                        Some(Job::LfX(j)) => lf::on_chunk(&mut self.lf, j, &text),
                        _ => {}
                    }
                }
                SessionEvent::Done { job, output, status, elapsed } => {
                    self.running.remove(&job);
                    let kind = self.jobs.remove(&job).unwrap_or(Job::Quiet);
                    self.on_done(kind, output, status, elapsed);
                }
                SessionEvent::Exited { reason, output } => {
                    self.push_console_text(&output);
                    self.session_ready = false;
                    self.session = None;
                    self.running.clear();
                    self.jobs.clear();
                    self.sim.active = None;
                    self.session_error = Some(reason);
                }
            }
        }
    }

    fn on_done(&mut self, kind: Job, output: String, status: JobStatus, elapsed: Duration) {
        let lines = crate::ansi::to_plain_lines(&output);
        // Volcados que el cliente acaba de guardar: pasan a ser el volcado actual.
        for p in crate::dumpctx::saved_paths(&lines) {
            let p = if p.is_absolute() { p } else { crate::platform::dumps_dir().join(p.file_name().unwrap_or_default()) };
            self.recent.note_saved(&p);
        }
        {
            use crate::tutorial::Event as E;
            let ev = match &kind {
                Job::HwTune if status != JobStatus::Cancelled => Some(E::TuneDone),
                Job::LfSearch if status != JobStatus::Cancelled => Some(E::LfSearch),
                Job::HfSearch if status != JobStatus::Cancelled => Some(E::HfSearch),
                Job::Autopwn if status != JobStatus::Cancelled => Some(E::Autopwn),
                Job::MagicProbe if status != JobStatus::Cancelled => Some(E::MagicProbed),
                Job::Sim => Some(E::SimStopped),
                _ => None,
            };
            if let Some(ev) = ev {
                self.tut_event(ev);
            }
        }
        if status == JobStatus::Cancelled {
            if kind == Job::Sim {
                self.sim.finish(true);
            }
            self.toast(tr!("cancelled"), ToastKind::Info);
            return;
        }
        match kind {
            Job::HwVersion => {
                self.device.version_busy = false;
                self.device.version = crate::parse::hw::parse_hw_version(&lines);
                if self.device.version.is_none() {
                    self.device.error = Some(tr!("err-hw-version"));
                }
            }
            Job::HwTune => {
                self.device.tune_busy = false;
                self.device.tune = crate::parse::hw::parse_hw_tune(&lines);
            }
            Job::LfSearch | Job::LfRead(_) | Job::T55Detect | Job::T55Dump => self.lf.on_done(&kind, &lines),
            Job::HfSearch | Job::Autopwn | Job::MagicProbe => {
                let msg = self.hf.on_done(&kind, &lines);
                if kind == Job::Autopwn {
                    self.dumps.refresh();
                }
                if let Some((m, k)) = msg {
                    self.toast(m, k);
                }
            }
            Job::Explorer => self.cmds.on_done(lines, elapsed),
            Job::Sim => self.sim.finish(false),
            Job::Write(what) => {
                let failed = lines.iter().any(|l| {
                    let l = l.to_lowercase();
                    l.contains("failed") || l.contains("error") || l.contains("can't") || l.contains("fail ")
                });
                if failed {
                    self.toast(tr!("write-failed", what = what), ToastKind::Error);
                } else {
                    self.toast(tr!("write-ok", what = what), ToastKind::Ok);
                }
            }
            Job::Console | Job::Quiet => {}
            Job::HfX(j) => hf::on_job(self, j, lines),
            Job::LfX(j) => lf::on_done(self, j, &lines),
            Job::Tr(j) => transit::on_done(self, j, &lines),
        }
    }

    fn poll_background(&mut self) {
        while let Ok(m) = self.bg_rx.try_recv() {
            match m {
                BgMsg::Latest { build, at, online } => {
                    self.update.checking = false;
                    self.update.latest = build;
                    self.update.checked_at = at;
                    self.update.online = online || self.update.latest.is_some() && crate::builds::now_secs().saturating_sub(at) < crate::builds::CACHE_SECS;
                }
                BgMsg::ClientVersion(v) => self.update.client_version = Some(v),
                BgMsg::Download(d) => self.fw.on_download(d),
            }
        }
    }

    fn scan_ports(&mut self) {
        if self.last_scan.elapsed() < Duration::from_millis(1500) || self.fw.flashing() {
            return;
        }
        self.last_scan = Instant::now();
        let ports = if self.settings.backend == Backend::Mock {
            vec![PortInfo { name: "COM6".into(), kind: crate::device::DeviceKind::Iceman, vid: 0x9AC4, pid: 0x4B8F, serial: Some("ICEMAN".into()), product: None, by_id: None }]
        } else {
            crate::device::scan()
        };
        // Forzado manual del puerto (Ajustes, desactivado por defecto).
        let ports = crate::device::apply_override(ports, self.settings.port_override_on.then_some(self.settings.port_override.as_str()));
        let had = self.port.clone();
        if cfg!(target_os = "linux") && self.settings.backend != Backend::Mock {
            let facts = crate::device::gather_linux_facts(ports.first().map(|p| p.name.as_str()));
            self.device.linux_issues = crate::device::diagnose(&facts);
        }
        // Sigue al mismo equipo (serie USB) si cambia el número de puerto.
        self.port = crate::device::pick_port_tracking(&self.ports, &ports, had.as_deref(), self.settings.preferred_port.as_deref());
        self.ports = ports;
        if self.port != had || (self.session.is_none() && self.session_error.is_none() && (self.port.is_some() || self.settings.backend == Backend::Mock)) {
            self.restart_session();
            if self.port.is_some() && had.is_none() && self.e2e.is_none() {
                // Al conectar un equipo se vuelve a mirar si hay firmware nuevo.
                self.check_updates(false);
            }
        }
    }

    fn follow_os(&mut self, ctx: &egui::Context) {
        if self.last_os_poll.elapsed() < Duration::from_secs(3) {
            return;
        }
        self.last_os_poll = Instant::now();
        if self.settings.theme == crate::theme::ThemePref::System {
            let d = crate::sysinfo::os_prefers_dark();
            if d != self.os_dark {
                self.os_dark = d;
                self.apply_theme(ctx);
            }
        }
        if self.settings.lang == LangPref::System {
            i18n::set_lang(i18n::resolve(LangPref::System));
        }
    }

    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        self.t = Tokens::for_kind(self.settings.theme.resolve(self.os_dark));
        self.t.apply(ctx);
        if self.reduced_motion {
            // Movimiento reducido del sistema: sin animaciones de egui.
            ctx.all_styles_mut(|s| s.animation_time = 0.0);
        }
    }

    /// El volcado abierto en el editor (MIFARE Classic o Ultralight) pasa a ser
    /// el actual en cuanto cambia su ruta (abrir, biblioteca, autopwn, guardar).
    fn sync_recent_dump(&mut self) {
        if self.hf.dump_path != self.recent.seen_mf {
            self.recent.seen_mf = self.hf.dump_path.clone();
            if let (Some(p), Some(d)) = (self.hf.dump_path.clone(), self.hf.dump.as_ref())
                && p.exists()
            {
                self.recent.note(&p, "hf mf", Some(d.uid()), Some(d.size));
            }
        }
        if self.hf.mfu.dump_path != self.recent.seen_mfu {
            self.recent.seen_mfu = self.hf.mfu.dump_path.clone();
            if let Some(p) = self.hf.mfu.dump_path.clone().filter(|p| p.exists()) {
                let uid = self.hf.mfu.info.as_ref().and_then(|i| i.uid.clone());
                self.recent.note(&p, "hf mfu", uid, None);
            }
        }
    }

    pub fn set_section(&mut self, s: Section) {
        self.section = s;
        if s == Section::Dumps {
            self.dumps.refresh();
        }
    }

    pub fn status_color(&self) -> Color32 {
        if self.connected() {
            self.t.success
        } else if self.session.is_some() {
            self.t.warning
        } else {
            self.t.muted
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_session();
        self.poll_background();
        dumps::tick(self);
        self.fw.poll();
        self.setup.poll();
        self.scan_ports();
        self.follow_os(ctx);
        self.toasts.retain(|t| t.until > Instant::now());
        chrome::handle_resize(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            self.palette.open = !self.palette.open;
            self.palette.query.clear();
        }
        let tick = if self.busy() || self.fw.flashing() { 250 } else { 1000 };
        ctx.request_repaint_after(Duration::from_millis(tick));
        trace::tick(self);
        self.card.update_from_hf(self.hf.search.as_ref(), self.hf.dump.as_ref());
        self.card.update_from_lf(self.lf.search.as_ref());
        self.sync_recent_dump();
        self.tut_watch();
        home::tick(self);
        if let Some(mut e) = self.e2e.take() {
            e.step(self, ctx);
            self.e2e = Some(e);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        chrome::title_bar(self, ui);
        chrome::sidebar(self, ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(self.t.bg).inner_margin(egui::Margin { left: 28, right: 28, top: 20, bottom: 16 }))
            .show(ui, |ui| {
                chrome::update_banner(self, ui);
                match self.section {
                    Section::Device => device::show(self, ui),
                    Section::Lf => lf::show(self, ui),
                    Section::Hf => hf::show(self, ui),
                    Section::Dumps => dumps::show(self, ui),
                    Section::Simulate => simulate::show(self, ui),
                    Section::Commands => commands::show(self, ui),
                    Section::Console => console::show(self, ui),
                    Section::Firmware => firmware::show(self, ui),
                    Section::Settings => settings::show(self, ui),
                    Section::Setup => setup::show(self, ui),
                    Section::Trace => trace::show(self, ui),
                    Section::Learn => learn::show(self, ui),
                    Section::Home => home::show(self, ui),
                }
            });
        chrome::confirm_dialog(self, &ctx);
        commands::palette(self, &ctx);
        firmware::wizard_dialog(self, &ctx);
        learn::coach(self, &ctx);
        chrome::toasts(self, &ctx);
        if self.t.kind == ThemeKind::Cyber && self.settings.cyber_scanlines {
            crate::theme::paint_scanlines(&ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        dumps::finalize_pending(self);
        sync::on_exit(self);
        backup::on_exit(self);
        self.settings.save();
        self.session = None;
    }
}

/// Icono de la ventana y de la barra de tareas (en Windows el .exe lleva además `assets/icon.ico`).
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png")).unwrap_or_default()
}

pub fn run() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PM3 Studio")
            .with_decorations(false)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(std::sync::Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native("PM3 Studio", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
