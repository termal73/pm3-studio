//! Traducciones con Fluent.
//!
//! Un fichero por área y por idioma para que cada paquete de trabajo toque solo
//! el suyo: `locales/es.ftl`/`en.ftl` (núcleo) y `locales/<área>/es.ftl`/`en.ftl`
//! (`hf`, `lf`, `transit`). Todas se cargan en el mismo bundle; una clave no
//! puede repetirse entre áreas (lo comprueba una prueba). Para añadir un área:
//! crear sus dos ficheros y añadir una línea a `AREAS`.
//!
//! `tr!("clave")` o `tr!("clave", n = 3, puerto = "COM6")`. El idioma activo es
//! global y se puede cambiar en caliente.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, Ordering};

/// (área, español, inglés).
pub const AREAS: &[(&str, &str, &str)] = &[
    ("core", include_str!("../locales/es.ftl"), include_str!("../locales/en.ftl")),
    ("hf", include_str!("../locales/hf/es.ftl"), include_str!("../locales/hf/en.ftl")),
    ("lf", include_str!("../locales/lf/es.ftl"), include_str!("../locales/lf/en.ftl")),
    ("transit", include_str!("../locales/transit/es.ftl"), include_str!("../locales/transit/en.ftl")),
    ("learn", include_str!("../locales/learn/es.ftl"), include_str!("../locales/learn/en.ftl")),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum Lang {
    #[default]
    Es,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum LangPref {
    #[default]
    System,
    Es,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(l as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Es }
}

/// `es*` → español; cualquier otra cosa → inglés.
pub fn lang_from_locale(locale: &str) -> Lang {
    if locale.trim().to_lowercase().starts_with("es") { Lang::Es } else { Lang::En }
}

pub fn resolve(p: LangPref) -> Lang {
    match p {
        LangPref::Es => Lang::Es,
        LangPref::En => Lang::En,
        LangPref::System => lang_from_locale(&crate::sysinfo::os_locale()),
    }
}

fn make_bundle(en: bool, id: &str) -> FluentBundle<FluentResource> {
    let mut b = FluentBundle::new(vec![id.parse().unwrap_or_default()]);
    b.set_use_isolating(false);
    for (_, es_src, en_src) in AREAS {
        let src = if en { en_src } else { es_src };
        let res = FluentResource::try_new(src.to_string()).unwrap_or_else(|(r, _)| r);
        let _ = b.add_resource(res);
    }
    b
}

thread_local! {
    static BUNDLES: RefCell<Option<(FluentBundle<FluentResource>, FluentBundle<FluentResource>)>> = const { RefCell::new(None) };
}

pub enum Arg {
    Str(String),
    Num(f64),
}

impl From<&str> for Arg {
    fn from(s: &str) -> Self {
        Arg::Str(s.to_string())
    }
}
impl From<String> for Arg {
    fn from(s: String) -> Self {
        Arg::Str(s)
    }
}
impl From<&String> for Arg {
    fn from(s: &String) -> Self {
        Arg::Str(s.clone())
    }
}
macro_rules! num_arg {
    ($($t:ty),*) => { $(impl From<$t> for Arg { fn from(n: $t) -> Self { Arg::Num(n as f64) } })* };
}
num_arg!(i32, i64, u32, u64, usize, f32, f64, u8, u16);

pub fn translate(key: &str, args: &[(&str, Arg)]) -> String {
    translate_in(lang(), key, args)
}

pub fn translate_in(l: Lang, key: &str, args: &[(&str, Arg)]) -> String {
    BUNDLES.with(|cell| {
        let mut slot = cell.borrow_mut();
        let (es, en) = slot.get_or_insert_with(|| (make_bundle(false, "es"), make_bundle(true, "en")));
        let b = if l == Lang::En { &*en } else { &*es };
        let Some(msg) = b.get_message(key).and_then(|m| m.value()) else {
            return key.to_string();
        };
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            match v {
                Arg::Str(s) => fa.set(*k, FluentValue::from(s.clone())),
                Arg::Num(n) => fa.set(*k, FluentValue::from(*n)),
            }
        }
        let mut errs = Vec::new();
        b.format_pattern(msg, if args.is_empty() { None } else { Some(&fa) }, &mut errs).to_string()
    })
}

#[macro_export]
macro_rules! tr {
    ($key:expr) => { $crate::i18n::translate($key, &[]) };
    ($key:expr, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::translate($key, &[$((stringify!($k), $crate::i18n::Arg::from($v))),+])
    };
}

/// Identificadores de mensaje de un fichero .ftl.
#[cfg(test)]
pub fn message_ids(src: &str) -> Vec<String> {
    let mut v: Vec<String> = src
        .lines()
        .filter(|l| !l.starts_with(' ') && !l.starts_with('#') && !l.starts_with('[') && !l.starts_with('*'))
        .filter_map(|l| l.split_once(" =").map(|(k, _)| k.trim().to_string()))
        .filter(|k| !k.is_empty())
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Todas las claves en español de todas las áreas.
    fn all_es_ids() -> Vec<String> {
        let mut v: Vec<String> = AREAS.iter().flat_map(|(_, es, _)| message_ids(es)).collect();
        v.sort();
        v
    }

    #[test]
    fn locales_have_same_keys() {
        for (area, es_src, en_src) in AREAS {
            let es = message_ids(es_src);
            let en = message_ids(en_src);
            let only_es: Vec<_> = es.iter().filter(|k| !en.contains(k)).collect();
            let only_en: Vec<_> = en.iter().filter(|k| !es.contains(k)).collect();
            assert!(only_es.is_empty() && only_en.is_empty(), "{area}: solo es: {only_es:?}\nsolo en: {only_en:?}");
        }
        // Ninguna clave repetida, ni dentro de un área ni entre áreas.
        let all = all_es_ids();
        let mut d = all.clone();
        d.dedup();
        assert_eq!(d.len(), all.len(), "claves duplicadas");
    }

    /// Cada clave de cada área se resuelve en el bundle combinado (las áreas se cargan).
    #[test]
    fn every_area_key_resolves() {
        // Una clave ausente devuelve la propia clave en los dos idiomas.
        for id in all_es_ids() {
            let es = translate_in(Lang::Es, &id, &[("n", Arg::Num(1.0))]);
            let en = translate_in(Lang::En, &id, &[("n", Arg::Num(1.0))]);
            assert!(es != id || en != id, "{id} no se carga");
        }
    }

    #[test]
    fn locales_parse_cleanly() {
        for src in AREAS.iter().flat_map(|(_, es, en)| [*es, *en]) {
            if let Err((_, errs)) = FluentResource::try_new(src.to_string()) {
                panic!("{errs:?}");
            }
        }
    }

    #[test]
    fn plurals() {
        let one = translate_in(Lang::Es, "days-ago", &[("n", Arg::Num(1.0))]);
        let many = translate_in(Lang::Es, "days-ago", &[("n", Arg::Num(3.0))]);
        assert_eq!(one, "hace 1 día");
        assert_eq!(many, "hace 3 días");
        assert_eq!(translate_in(Lang::En, "days-ago", &[("n", Arg::Num(1.0))]), "1 day ago");
        assert_eq!(translate_in(Lang::En, "days-ago", &[("n", Arg::Num(3.0))]), "3 days ago");
    }

    #[test]
    fn locale_detection() {
        assert_eq!(lang_from_locale("es-ES"), Lang::Es);
        assert_eq!(lang_from_locale("es_AR.UTF-8"), Lang::Es);
        assert_eq!(lang_from_locale("en_US.UTF-8"), Lang::En);
        assert_eq!(lang_from_locale("ca-ES"), Lang::En);
        assert_eq!(lang_from_locale(""), Lang::En);
    }

    /// Ninguna cadena visible escrita a mano en el código de interfaz: todo pasa por `tr!`.
    /// Heurística: literales con dos o más palabras de letras fuera de `tr!(`; se
    /// permiten órdenes del cliente (empiezan por un comando conocido) y líneas
    /// marcadas con `// i18n-ok`.
    #[test]
    fn no_hardcoded_ui_strings() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui");
        let prefixes = ["hw ", "lf ", "hf ", "data ", "mem ", "script ", "trace ", "wiegand ", "nfc ", "smart ", "prefs ", "rem ", "emv ", "analyse ", "usart ", "piv ", "mad "];
        let mut offenders = Vec::new();
        for e in std::fs::read_dir(&dir).expect("src/ui").flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            for (n, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("#[cfg(test)]") {
                    break;
                }
                if t.starts_with("//") || t.contains("i18n-ok") || t.starts_with("#[") {
                    continue;
                }
                let mut rest = t;
                while let Some(a) = rest.find('"') {
                    let after = &rest[a + 1..];
                    let Some(b) = after.find('"') else { break };
                    let lit = &after[..b];
                    let before = &rest[..a];
                    let in_tr = before.ends_with("tr!(") || before.ends_with("translate(");
                    let words = lit.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3).count();
                    if !in_tr && words >= 2 && !prefixes.iter().any(|p| lit.starts_with(p)) && !lit.contains('{') {
                        offenders.push(format!("{}:{}: \"{lit}\"", e.file_name().to_string_lossy(), n + 1));
                    }
                    rest = &after[b + 1..];
                }
            }
        }
        assert!(offenders.is_empty(), "cadenas sin traducir:\n{}", offenders.join("\n"));
    }
    /// Toda clave usada con `tr!("...")` en el código existe en es.ftl (y por paridad en en.ftl).
    #[test]
    fn every_used_key_is_defined() {
        let ids: std::collections::HashSet<String> = all_es_ids().into_iter().collect();
        let mut missing = Vec::new();
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (i, _) in text.match_indices("tr!(\"") {
                let rest = &text[i + 5..];
                let key: String = rest.chars().take_while(|c| *c != '"').collect();
                if key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !key.is_empty() && !ids.contains(&key) && key != "clave" {
                    missing.push(format!("{}: {key}", f.display()));
                }
            }
        }
        assert!(missing.is_empty(), "claves sin definir:\n{}", missing.join("\n"));
    }
}
