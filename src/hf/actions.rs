//! Clasificación de todas las órdenes HF del catálogo para los paneles:
//! lectura, escritura, cambio de clave, irreversible, emulador, simulación,
//! sniff y recuperación de claves. Cada panel de familia muestra TODAS las
//! órdenes de su subárbol agrupadas por tipo (con formulario, confirmación,
//! "He guardado la clave" o confirmación tecleada según el tipo), salvo las
//! de `ONLY_CONSOLE`, que quedan en Órdenes con su motivo.

use crate::commands::Catalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Read,
    Write,
    Key,
    Irreversible,
    Emulator,
    Sim,
    Sniff,
    Attack,
    /// Cálculo local sin tarjeta (codificar, descifrar, derivar…).
    Offline,
}

impl Kind {
    /// Escribe en la tarjeta (o en su configuración) y pasa por confirmación.
    pub fn writes(self) -> bool {
        matches!(self, Kind::Write | Kind::Key | Kind::Irreversible)
    }
}

/// Órdenes que escriben aunque su nombre no lo diga (complemento de
/// `commands::is_destructive_name`).
const EXTRA_WRITES: &[&str] = &[
    "hf 14a ndefformat",
    "hf 15 passprotectafi",
    "hf 15 passprotecteas",
    "hf 15 slixeasdisable",
    "hf 15 slixeasenable",
    "hf 15 slixprivacydisable",
    "hf 15 slixprivacyenable",
    "hf 15 slixprotectpage",
    "hf cipurse create",
    "hf cipurse delete",
    "hf felica resetmode",
    "hf fido reg",
    "hf fmcos append",
    "hf fmcos createdir",
    "hf fmcos createfile",
    "hf fmcos createkeyfile",
    "hf fmcos credit",
    "hf fmcos overdraft",
    "hf fmcos tidcreatebin",
    "hf fmcos tidcreatedf",
    "hf fmcos tidcreaterec",
    "hf fmcos tidprovision",
    "hf fmcos tidsetcard",
    "hf gallagher delete",
    "hf iclass configcard",
    "hf iclass creditepurse",
    "hf iclass encode",
    "hf ksx6924 init",
    "hf mf encodehid",
    "hf mf gdmsetcfg",
    "hf mf gdmsethidblk",
    "hf mf gdmsetsig",
    "hf mf ndefformat",
    "hf mf setmod",
    "hf mf value",
    "hf mfdes chfilesettings",
    "hf mfdes clearrecfile",
    "hf mfdes createapp",
    "hf mfdes createdelegateapp",
    "hf mfdes createfile",
    "hf mfdes createmacfile",
    "hf mfdes createmfcmapping",
    "hf mfdes createrecordfile",
    "hf mfdes createvaluefile",
    "hf mfdes deleteapp",
    "hf mfdes deletefile",
    "hf mfdes value",
    "hf mfp initp",
    "hf mfp ndefformat",
    "hf mfu incr",
    "hf mfu tamper",
    "hf ntag424 changefs",
    "hf saflok modify",
    "hf saflok provision",
    "hf st25ta protect",
];

/// Cambian claves o contraseñas: exigen "He guardado la clave".
const KEY_CHANGES: &[&str] = &[
    "hf cipurse updakey",
    "hf cipurse updkey",
    "hf fmcos key",
    "hf fmcos pinchange",
    "hf fmcos pinreset",
    "hf fmcos tidsetauth",
    "hf mf gchpwd",
    "hf mfdes changekey",
    "hf mfdes chkeysettings",
    "hf mfp chkey",
    "hf mfu setkey",
    "hf ntag424 changekey",
    "hf st25ta pwd",
    "hf 15 slixwritepwd",
    "hf seos managekeys",
];

/// Irreversibles: exigen teclear IRREVERSIBLE.
const IRREVERSIBLE: &[&str] = &[
    "hf mf gen3freeze",
    "hf mf personalize",
    "hf mfp commitp",
    "hf mfp chconf",
    "hf mfdes formatpicc",
    "hf mfdes setconfig",
    "hf cipurse formatall",
    "hf mf cwipe",
    "hf mf gdmwipe",
    "hf mf wipe",
    "hf mfu wipe",
    "hf 15 wipe",
    "hf legic wipe",
    "hf 15 passprotectafi",
    "hf 15 passprotecteas",
    "hf iclass blacktears",
    "hf mfu otptear",
    "hf mfu countertear",
    "hf iclass tear",
    "hf 14b tearoff",
];

const ATTACKS: &[&str] = &[
    "autopwn",
    "darkside",
    "nested",
    "hardnested",
    "staticnested",
    "chk",
    "fchk",
    "cchk",
    "aeschk",
    "legrec",
    "legbrute",
    "loclass",
    "brute",
    "bruteaid",
    "brutedamslot",
    "bruteisofid",
    "desbrute",
    "isen",
    "sen",
    "nack",
    "cuids",
    "apdufind",
    "antifuzz",
    "replay",
    "lookup",
];

const OFFLINE: &[&str] = &[
    "hf iclass calcnewkey",
    "hf iclass decrypt",
    "hf iclass encrypt",
    "hf iclass permutekey",
    "hf iclass unhash",
    "hf iclass managekeys",
    "hf gallagher decode",
    "hf gallagher encode",
    "hf gallagher diversifykey",
    "hf jooki decode",
    "hf jooki encode",
    "hf mf keygen",
    "hf mf decrypt",
    "hf mf acl",
    "hf mfu keygen",
    "hf mfu pwdgen",
    "hf mfu amiibo",
    "hf saflok cksum",
    "hf saflok decrypt",
    "hf saflok encode",
    "hf saflok encrypt",
    "hf saflok decode",
    "hf vas decrypt",
    "hf mfdes makemfclicense",
    "hf mfdes test",
    "emv test",
    "emv roca",
    "hf mf gdmparsecfg",
    "hf 15 demod",
    "hf 15 view",
    "hf 14b view",
    "hf mf view",
    "hf mfu view",
    "hf iclass view",
    "hf legic view",
    "hf topaz view",
    "hf fudan view",
    "hf xerox view",
    "hf ntag424 view",
    "hf legic crc",
    "hf gst test",
];

/// Órdenes que quedan solo en Órdenes, con la clave i18n del motivo.
pub const ONLY_CONSOLE: &[(&str, &str)] = &[
    ("hf 14a antifuzz", "hf-oc-fuzz"),
    ("hf 14a chaining", "hf-oc-internal"),
    ("hf mf cve", "hf-oc-internal"),
    ("hf iclass sam", "hf-oc-sam"),
    ("hf seos sam", "hf-oc-sam"),
    ("hf mfdes test", "hf-oc-internal"),
    ("hf gst test", "hf-oc-internal"),
    ("emv test", "hf-oc-internal"),
    ("emv exec", "hf-oc-emv"),
    ("emv genac", "hf-oc-emv"),
    ("emv intauth", "hf-oc-emv"),
    ("emv challenge", "hf-oc-emv"),
    ("emv smart2nfc", "hf-oc-emv"),
    ("emv scan", "hf-oc-emv"),
    ("hf epa replay", "hf-oc-relay"),
    ("hf epa sim", "hf-oc-relay"),
    ("smart brute", "hf-oc-smart"),
    ("smart info", "hf-oc-smart"),
    ("smart pcsc", "hf-oc-smart"),
    ("smart raw", "hf-oc-smart"),
    ("smart reader", "hf-oc-smart"),
    ("smart setclock", "hf-oc-smart"),
    ("smart upgrade", "hf-oc-smart"),
];

pub fn only_console(name: &str) -> Option<&'static str> {
    ONLY_CONSOLE.iter().find(|(n, _)| *n == name).map(|(_, r)| *r)
}

pub fn classify(name: &str) -> Kind {
    let last = name.rsplit(' ').next().unwrap_or("");
    if IRREVERSIBLE.contains(&name) {
        return Kind::Irreversible;
    }
    if KEY_CHANGES.contains(&name) || matches!(last, "changekey" | "chkey" | "setkey" | "setpwd" | "gchpwd" | "updkey") {
        return Kind::Key;
    }
    if OFFLINE.contains(&name) {
        return Kind::Offline;
    }
    if matches!(last, "sniff") {
        return Kind::Sniff;
    }
    if matches!(last, "sim" | "tagsim" | "litesim" | "simaid" | "barcode") {
        return Kind::Sim;
    }
    if matches!(last, "eload" | "esave" | "eview" | "ecfill" | "esetblk" | "eclr" | "egetblk" | "egetsc" | "ekeyprn" | "einfo") {
        return Kind::Emulator;
    }
    if ATTACKS.contains(&last) || last.ends_with("tear") || last.contains("brute") {
        return Kind::Attack;
    }
    if EXTRA_WRITES.contains(&name) || crate::commands::is_destructive_name(name) {
        return Kind::Write;
    }
    Kind::Read
}

/// ¿Pertenece la orden `name` a la familia `prefix`? HF usa el subárbol del
/// cliente (`hf mf`, `emv`…); LF, el prefijo de protocolo (`lf hid`).
pub fn in_family(name: &str, prefix: &str) -> bool {
    let p = if prefix == "magic" { "hf mf" } else { prefix };
    if p.starts_with("lf ") {
        return name.rsplit_once(' ').is_some_and(|(head, _)| head == p);
    }
    crate::hf::subtree(name).as_deref() == Some(p)
}

/// Todas las órdenes que el panel de la familia ofrece, con su tipo.
pub fn panel_actions(cat: &Catalog, prefix: &str) -> Vec<(String, Kind)> {
    let p = if prefix == "magic" { "hf mf" } else { prefix };
    let mut v: Vec<(String, Kind)> = cat
        .commands
        .keys()
        .filter(|n| n.starts_with(&format!("{p} ")) && !n.ends_with(" help") && in_family(n, p))
        .filter(|n| only_console(n).is_none())
        .map(|n| (n.clone(), classify(n)))
        .collect();
    if prefix == "magic" {
        v.retain(|(n, _)| magic_command(n));
    }
    v.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    v
}

/// Órdenes de tarjetas mágicas (gen1a/gen2/gen3/gen4 GTU/GDM).
pub fn magic_command(name: &str) -> bool {
    let last = name.rsplit(' ').next().unwrap_or("");
    name.starts_with("hf mf ")
        && (last.starts_with('c') && last != "chk"
            || last.starts_with('g')
            || last.starts_with("gen3")
            || last.starts_with("gdm")
            || last == "info"
            || last == "setmod"
            || last == "personalize"
            || last == "supercard")
}

/// Orden de relectura tras escribir: `wrbl` → `rdbl` con las mismas
/// opciones de direccionamiento y clave (solo las que existan en la lectura);
/// el resto de escrituras se verifica con `info`/`reader` si existe.
pub fn readback(cat: &Catalog, name: &str, line: &str) -> Option<String> {
    let last = name.rsplit(' ').next().unwrap_or("");
    let base = name.rsplit_once(' ').map(|x| x.0).unwrap_or(name);
    let target = match last {
        "wrbl" => format!("{base} rdbl"),
        "esetblk" => format!("{base} egetblk"),
        "csetblk" => format!("{base} cgetblk"),
        "gsetblk" => format!("{base} ggetblk"),
        "gdmsetblk" => format!("{base} gdmgetblk"),
        "gdmsethidblk" => format!("{base} gdmgethidblk"),
        "gdmsetcfg" => format!("{base} gdmgetcfg"),
        "changefs" => format!("{base} getfs"),
        _ => {
            for r in ["info", "reader"] {
                let n = format!("{base} {r}");
                if cat.get(&n).is_some() && !matches!(classify(name), Kind::Emulator | Kind::Sim | Kind::Offline | Kind::Attack) {
                    return Some(n);
                }
            }
            return None;
        }
    };
    let rc = cat.get(&target)?;
    // Copia los modificadores (y su valor) que la lectura también acepta.
    let toks = shell_words(line);
    let mut out = vec![target.clone()];
    let mut i = name.split_whitespace().count();
    while i < toks.len() {
        let t = &toks[i];
        if t.starts_with('-') {
            let known = rc.options.iter().find(|o| o.short.as_deref() == Some(t.as_str()) || o.long.as_deref() == Some(t.as_str()));
            let takes = known.map(|o| o.placeholder.is_some()).unwrap_or(false);
            if let Some(o) = known
                && !matches!(o.long.as_deref(), Some("--data") | Some("--force"))
            {
                out.push(t.clone());
                if takes && i + 1 < toks.len() {
                    out.push(toks[i + 1].clone());
                }
            }
            if takes {
                i += 1;
            }
        }
        i += 1;
    }
    Some(out.join(" "))
}

fn shell_words(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    for c in s.chars() {
        match c {
            '"' => {
                q = !q;
                cur.push(c);
            }
            ' ' if !q => {
                if !cur.is_empty() {
                    v.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        v.push(cur);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cobertura exigida: toda orden de escritura/clave/irreversible/emulador/
    /// simulación de cada familia HF es alcanzable desde su panel, o figura en
    /// `ONLY_CONSOLE` con un motivo.
    #[test]
    fn every_write_command_is_reachable() {
        let cat = Catalog::bundled();
        let mut total = 0;
        let mut in_panels = 0;
        let mut console = 0;
        for d in crate::hf::FAMILIES.iter().filter(|d| d.prefix != "magic") {
            let acts = panel_actions(&cat, d.prefix);
            for n in cat.commands.keys().filter(|n| crate::hf::subtree(n).as_deref() == Some(d.prefix) && !n.ends_with(" help")) {
                let k = classify(n);
                let writeish = k.writes() || matches!(k, Kind::Emulator | Kind::Sim) || crate::commands::is_destructive_name(n);
                if !writeish {
                    continue;
                }
                total += 1;
                if acts.iter().any(|(a, _)| a == n) {
                    in_panels += 1;
                } else {
                    let r = only_console(n).unwrap_or_else(|| panic!("{n} no está en ningún panel ni en ONLY_CONSOLE"));
                    assert!(!crate::tr!(r).is_empty());
                    console += 1;
                }
            }
        }
        assert_eq!(total, in_panels + console);
        assert!(in_panels > 150, "{in_panels}");
        eprintln!("cobertura de escritura HF: {total} órdenes, {in_panels} en paneles, {console} solo en Órdenes");
        // Todas las entradas de las listas existen en esta build (o se ignoran a sabiendas).
        for n in EXTRA_WRITES.iter().chain(KEY_CHANGES).chain(IRREVERSIBLE).chain(OFFLINE) {
            assert!(cat.get(n).is_some(), "{n} no existe en commands.json");
        }
    }

    #[test]
    fn classification() {
        assert_eq!(classify("hf mf wrbl"), Kind::Write);
        assert_eq!(classify("hf mfdes createapp"), Kind::Write);
        assert_eq!(classify("hf mfdes changekey"), Kind::Key);
        assert_eq!(classify("hf mfdes formatpicc"), Kind::Irreversible);
        assert_eq!(classify("hf mf eload"), Kind::Emulator);
        assert_eq!(classify("hf mf sim"), Kind::Sim);
        assert_eq!(classify("hf mf autopwn"), Kind::Attack);
        assert_eq!(classify("hf mfu info"), Kind::Read);
        assert_eq!(classify("hf iclass calcnewkey"), Kind::Offline);
        assert!(magic_command("hf mf gen3uid") && magic_command("hf mf csetuid") && !magic_command("hf mf chk"));
    }

    #[test]
    fn readbacks() {
        let cat = Catalog::bundled();
        assert_eq!(readback(&cat, "hf mf wrbl", "hf mf wrbl --blk 4 -k FFFFFFFFFFFF -d 00112233445566778899AABBCCDDEEFF").as_deref(), Some("hf mf rdbl --blk 4 -k FFFFFFFFFFFF"));
        assert_eq!(readback(&cat, "hf mfu wrbl", "hf mfu wrbl -b 5 -d 01020304").as_deref(), Some("hf mfu rdbl -b 5"));
        assert_eq!(readback(&cat, "hf mfu setuid", "hf mfu setuid -u 04112233445566").as_deref(), Some("hf mfu info"));
        assert_eq!(readback(&cat, "hf mf eload", "hf mf eload -f x.bin"), None);
    }
}
