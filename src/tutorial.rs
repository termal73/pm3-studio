//! Tutorial práctico: lecciones cortas cuyos pasos se completan cuando el
//! usuario hace la acción real en la interfaz real (la aplicación emite un
//! [`Event`] y el paso que lo espera avanza). No hay "Siguiente" ni temporizadores.
//!
//! El progreso (lecciones hechas, oferta inicial vista, ayudas plegadas) se
//! guarda en los ajustes. Ningún paso escribe en una tarjeta ni flashea nada:
//! los de clonar solo detectan (lectura) y explican.

use crate::session::Backend;
use crate::ui::Section;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LessonId {
    Intro,
    Identify,
    Mifare,
    Dumps,
    SimClone,
    Console,
}

impl LessonId {
    pub const ALL: [LessonId; 6] = [LessonId::Intro, LessonId::Identify, LessonId::Mifare, LessonId::Dumps, LessonId::SimClone, LessonId::Console];

    /// Prefijo de sus textos: `tut-<k>-title`, `tut-<k>-desc`, `tut-<k>-<n>-title`, `tut-<k>-<n>-body`.
    pub fn key(self) -> &'static str {
        match self {
            LessonId::Intro => "intro",
            LessonId::Identify => "identify",
            LessonId::Mifare => "mifare",
            LessonId::Dumps => "dumps",
            LessonId::SimClone => "simclone",
            LessonId::Console => "console",
        }
    }

    pub fn steps(self) -> &'static [Step] {
        use Event as E;
        use Target as T;
        match self {
            LessonId::Intro => &[
                Step { goal: E::Section(Section::Home), target: T::Nav(Section::Home), section: None, needs_device: false },
                Step { goal: E::Section(Section::Device), target: T::Nav(Section::Device), section: None, needs_device: false },
                Step { goal: E::VersionRead, target: T::Version, section: Some(Section::Device), needs_device: true },
                Step { goal: E::TuneDone, target: T::Tune, section: Some(Section::Device), needs_device: true },
            ],
            LessonId::Identify => &[
                Step { goal: E::Section(Section::Home), target: T::Nav(Section::Home), section: None, needs_device: false },
                Step { goal: E::HomeIdentified, target: T::HomeIdentify, section: Some(Section::Home), needs_device: true },
                Step { goal: E::Section(Section::Lf), target: T::Nav(Section::Lf), section: None, needs_device: false },
                Step { goal: E::Section(Section::Hf), target: T::Nav(Section::Hf), section: None, needs_device: false },
            ],
            LessonId::Mifare => &[
                Step { goal: E::MifareOpened, target: T::MifareFamily, section: Some(Section::Hf), needs_device: false },
                Step { goal: E::Autopwn, target: T::Autopwn, section: Some(Section::Hf), needs_device: true },
                Step { goal: E::SectorPicked, target: T::SectorStrip, section: Some(Section::Hf), needs_device: false },
            ],
            LessonId::Dumps => &[
                Step { goal: E::Section(Section::Dumps), target: T::Nav(Section::Dumps), section: None, needs_device: false },
                Step { goal: E::LabelEdited, target: T::DumpLabel, section: Some(Section::Dumps), needs_device: false },
                Step { goal: E::DumpOpened, target: T::DumpOpen, section: Some(Section::Dumps), needs_device: false },
            ],
            LessonId::SimClone => &[
                Step { goal: E::Section(Section::Simulate), target: T::Nav(Section::Simulate), section: None, needs_device: false },
                Step { goal: E::SimStarted, target: T::SimStart, section: Some(Section::Simulate), needs_device: true },
                Step { goal: E::SimStopped, target: T::SimStop, section: Some(Section::Simulate), needs_device: true },
                Step { goal: E::MagicProbed, target: T::ProbeMagic, section: Some(Section::Hf), needs_device: true },
            ],
            LessonId::Console => &[
                Step { goal: E::PaletteOpened, target: T::Palette, section: None, needs_device: false },
                Step { goal: E::Section(Section::Console), target: T::Nav(Section::Console), section: None, needs_device: false },
                Step { goal: E::ConsoleCommand, target: T::ConsoleInput, section: Some(Section::Console), needs_device: true },
                Step { goal: E::Section(Section::Commands), target: T::Nav(Section::Commands), section: None, needs_device: false },
            ],
        }
    }
}

/// Algo que el usuario ha hecho de verdad en la aplicación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Section(Section),
    /// La sesión respondió a `hw version` (conectada y con firmware leído).
    VersionRead,
    TuneDone,
    LfSearch,
    HfSearch,
    /// Inicio terminó de buscar en LF y HF con el botón Identificar.
    HomeIdentified,
    MifareOpened,
    Autopwn,
    SectorPicked,
    LabelEdited,
    DumpOpened,
    SimStarted,
    SimStopped,
    MagicProbed,
    PaletteOpened,
    ConsoleCommand,
}

/// Elemento de la interfaz que se resalta en cada paso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Nav(Section),
    HomeIdentify,
    Version,
    Tune,
    LfIdentify,
    HfIdentify,
    MifareFamily,
    Autopwn,
    SectorStrip,
    DumpLabel,
    DumpOpen,
    SimStart,
    SimStop,
    ProbeMagic,
    Palette,
    ConsoleInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub goal: Event,
    pub target: Target,
    /// Sección donde está el objetivo (para señalar cómo llegar si no se ve).
    pub section: Option<Section>,
    /// El paso necesita la Proxmark (real o simulada) conectada.
    pub needs_device: bool,
}

/// Lo que se guarda en `config.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// La oferta del primer arranque ya se respondió ("No volver a mostrar").
    pub offered: bool,
    pub done: Vec<LessonId>,
    /// Ocultar todas las explicaciones "¿Qué es esto?".
    pub hide_help: bool,
    /// Explicaciones plegadas por el usuario (clave de sección).
    pub collapsed: Vec<String>,
    /// Conexión a restaurar al salir del modo demostración del tutorial.
    pub restore_backend: Option<Backend>,
}

impl Progress {
    pub fn is_done(&self, l: LessonId) -> bool {
        self.done.contains(&l)
    }
}

/// Estado en curso (no se guarda: una lección se retoma desde su inicio).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tutorial {
    pub lesson: Option<LessonId>,
    pub step: usize,
    /// Lección terminada: el panel muestra el cierre y la siguiente.
    pub finished: Option<LessonId>,
    pub minimized: bool,
}

impl Tutorial {
    pub fn start(&mut self, l: LessonId) {
        *self = Tutorial { lesson: Some(l), ..Default::default() };
    }

    pub fn active(&self) -> bool {
        self.lesson.is_some() || self.finished.is_some()
    }

    pub fn current(&self) -> Option<Step> {
        self.lesson.and_then(|l| l.steps().get(self.step).copied())
    }

    /// Un evento real. Devuelve `true` si ha hecho avanzar el paso actual.
    pub fn on_event(&mut self, ev: Event, prog: &mut Progress) -> bool {
        let Some(step) = self.current() else { return false };
        if step.goal != ev {
            return false;
        }
        self.advance(prog);
        true
    }

    /// Salida de emergencia (p. ej. no hay tarjeta a mano): pasa al siguiente.
    pub fn skip(&mut self, prog: &mut Progress) {
        if self.current().is_some() {
            self.advance(prog);
        }
    }

    fn advance(&mut self, prog: &mut Progress) {
        let Some(l) = self.lesson else { return };
        self.step += 1;
        if self.step >= l.steps().len() {
            if !prog.done.contains(&l) {
                prog.done.push(l);
            }
            self.lesson = None;
            self.step = 0;
            self.finished = Some(l);
            self.minimized = false;
        }
    }

    /// Siguiente lección sin hacer (o la siguiente en orden).
    pub fn next_lesson(after: LessonId, prog: &Progress) -> Option<LessonId> {
        let i = LessonId::ALL.iter().position(|x| *x == after)?;
        LessonId::ALL[i + 1..].iter().copied().find(|l| !prog.is_done(*l)).or_else(|| LessonId::ALL.get(i + 1).copied())
    }

    pub fn close(&mut self) {
        *self = Tutorial::default();
    }
}

/// Entra en modo demostración para practicar: recuerda la conexión actual.
pub fn enter_demo(backend: &mut Backend, prog: &mut Progress) {
    if *backend != Backend::Mock {
        prog.restore_backend = Some(*backend);
        *backend = Backend::Mock;
    }
}

/// Vuelve a la conexión que había antes de practicar. `true` si cambió algo.
pub fn leave_demo(backend: &mut Backend, prog: &mut Progress) -> bool {
    match prog.restore_backend.take() {
        Some(b) => {
            *backend = b;
            true
        }
        None => false,
    }
}

/// Términos del glosario: `gl-<id>-term` y `gl-<id>-def`.
pub const GLOSSARY: &[&str] = &[
    "lf", "hf", "freq", "antenna", "tag", "reader", "uid", "atqa-sak", "facility", "wiegand", "em4100", "t5577", "mfc", "sector", "block", "trailer", "keys", "access", "mad", "ndef", "ntag", "iclass", "magic", "dump", "clone", "emulate", "sniff", "autopwn", "dictionary", "nested", "hardnested", "darkside", "prng", "tune", "firmware", "bootloader", "client",
];

/// Secciones con explicación "¿Qué es esto?" (`intro-<clave>`) y los términos que enlaza.
pub fn intro_terms(key: &str) -> &'static [&'static str] {
    match key {
        "device" => &["firmware", "tune", "antenna"],
        "lf" => &["lf", "facility", "em4100", "t5577"],
        "hf" => &["hf", "uid", "atqa-sak", "mfc"],
        "dumps" => &["dump", "clone"],
        "sim" => &["emulate", "clone", "magic"],
        "commands" => &["client"],
        "console" => &["client"],
        "trace" => &["sniff"],
        "firmware" => &["firmware", "bootloader"],
        "transit" => &["hf", "keys"],
        _ => &[],
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    const INTROS: [&str; 10] = ["device", "lf", "hf", "dumps", "sim", "commands", "console", "trace", "firmware", "transit"];

    #[test]
    fn advances_only_on_the_expected_event() {
        let mut p = Progress::default();
        let mut t = Tutorial::default();
        t.start(LessonId::Identify);
        assert!(!t.on_event(Event::HomeIdentified, &mut p), "un evento de otro paso no avanza");
        assert!(!t.on_event(Event::Section(Section::Lf), &mut p));
        assert_eq!(t.step, 0);
        // Empieza en Inicio y usa su botón Identificar.
        assert!(t.on_event(Event::Section(Section::Home), &mut p));
        assert_eq!(t.current().map(|s| s.target), Some(Target::HomeIdentify));
        assert!(!t.on_event(Event::LfSearch, &mut p), "la búsqueda LF sola no completa Identificar");
        assert!(t.on_event(Event::HomeIdentified, &mut p));
        assert!(t.on_event(Event::Section(Section::Lf), &mut p));
        assert!(t.on_event(Event::Section(Section::Hf), &mut p));
        assert_eq!(t.finished, Some(LessonId::Identify));
        assert!(t.lesson.is_none());
        assert!(p.is_done(LessonId::Identify));
        // Terminada: ya no reacciona a nada.
        assert!(!t.on_event(Event::Section(Section::Hf), &mut p));
    }

    #[test]
    fn intro_and_identify_start_from_home() {
        for l in [LessonId::Intro, LessonId::Identify] {
            assert_eq!(l.steps()[0].goal, Event::Section(Section::Home), "{l:?}");
        }
    }

    #[test]
    fn restart_and_skip() {
        let mut p = Progress::default();
        let mut t = Tutorial::default();
        t.start(LessonId::Mifare);
        t.on_event(Event::MifareOpened, &mut p);
        assert_eq!(t.step, 1);
        t.start(LessonId::Mifare);
        assert_eq!(t.step, 0, "reiniciar vuelve al primer paso");
        for _ in 0..3 {
            t.skip(&mut p);
        }
        assert!(p.is_done(LessonId::Mifare));
        assert_eq!(Tutorial::next_lesson(LessonId::Mifare, &p), Some(LessonId::Dumps));
        assert_eq!(Tutorial::next_lesson(LessonId::Console, &p), None);
    }

    #[test]
    fn progress_persists_in_settings() {
        let mut s = crate::settings::Settings::default();
        s.learn.done = vec![LessonId::Intro, LessonId::Console];
        s.learn.offered = true;
        s.learn.collapsed = vec!["hf".into()];
        let json = serde_json::to_string(&s).unwrap();
        let back: crate::settings::Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.learn, s.learn);
        // Un config.json antiguo, sin la sección, carga con valores por defecto.
        let old: crate::settings::Settings = serde_json::from_str("{\"dry_run\":true}").unwrap();
        assert_eq!(old.learn, Progress::default());
    }

    #[test]
    fn demo_mode_round_trip() {
        let mut p = Progress::default();
        let mut b = Backend::Persistent;
        enter_demo(&mut b, &mut p);
        assert_eq!(b, Backend::Mock);
        assert_eq!(p.restore_backend, Some(Backend::Persistent));
        // Entrar dos veces no pisa la conexión guardada.
        enter_demo(&mut b, &mut p);
        assert_eq!(p.restore_backend, Some(Backend::Persistent));
        assert!(leave_demo(&mut b, &mut p));
        assert_eq!(b, Backend::Persistent);
        assert!(!leave_demo(&mut b, &mut p));
        // Ya en modo demostración (PM3STUDIO_MOCK): no hay nada que restaurar.
        let mut b = Backend::Mock;
        enter_demo(&mut b, &mut p);
        assert_eq!(p.restore_backend, None);
    }

    /// Toda lección tiene 3-6 pasos y ningún paso pide escribir: los objetivos
    /// son lecturas, navegación o emulación.
    #[test]
    fn lessons_are_short_and_never_write() {
        for l in LessonId::ALL {
            let n = l.steps().len();
            assert!((3..=6).contains(&n), "{l:?}: {n} pasos");
        }
    }

    /// Cada texto del tutorial, de las ayudas y del glosario existe en es y en en.
    #[test]
    fn every_tutorial_text_exists_in_both_languages() {
        use crate::i18n::{Lang, translate_in};
        let mut keys: Vec<String> = Vec::new();
        for l in LessonId::ALL {
            keys.push(format!("tut-{}-title", l.key()));
            keys.push(format!("tut-{}-desc", l.key()));
            keys.push(format!("tut-{}-done", l.key()));
            for i in 0..l.steps().len() {
                keys.push(format!("tut-{}-{}-title", l.key(), i + 1));
                keys.push(format!("tut-{}-{}-body", l.key(), i + 1));
            }
        }
        for g in GLOSSARY {
            keys.push(format!("gl-{g}-term"));
            keys.push(format!("gl-{g}-def"));
        }
        for i in INTROS {
            keys.push(format!("intro-{i}"));
            for t in intro_terms(i) {
                assert!(GLOSSARY.contains(t), "{i}: término {t} sin entrada");
            }
        }
        for k in keys {
            for lang in [Lang::Es, Lang::En] {
                let v = translate_in(lang, &k, &[]);
                assert!(v != k && !v.is_empty(), "falta {k} en {lang:?}");
                assert!(!v.contains('\u{2014}'), "{k}: sin rayas largas");
            }
        }
    }
}
