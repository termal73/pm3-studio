//! "Todas las órdenes" de un panel LF: cada orden del catálogo bajo el prefijo
//! del protocolo o chip, con su formulario y la protección que le toca según
//! lo que hace (lectura, emulación, ataque, escritura, cambio de clave o
//! escritura irreversible) y lectura de comprobación tras escribir.

use super::super::widgets as w;
use super::super::{App, Job, Section};
use crate::commands::{Catalog, Command, FormState};
use crate::lf::LfJob;
use crate::tr;
use eframe::egui::{self, RichText};

/// Qué hace una orden, de menos a más peligrosa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Risk {
    Read,
    Offline,
    Sim,
    Attack,
    Write,
    Secret,
    Irreversible,
}

impl Risk {
    pub fn is_write(self) -> bool {
        matches!(self, Risk::Write | Risk::Secret | Risk::Irreversible)
    }
}

/// Grupo en el que se muestra la orden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Intent {
    Read,
    Write,
    Emulate,
    Reader,
    Tools,
}

impl Intent {
    pub const ALL: [Intent; 5] = [Intent::Read, Intent::Write, Intent::Emulate, Intent::Reader, Intent::Tools];

    pub fn key(self) -> &'static str {
        match self {
            Intent::Read => "lf-int-read",
            Intent::Write => "lf-int-write",
            Intent::Emulate => "lf-int-emulate",
            Intent::Reader => "lf-int-reader",
            Intent::Tools => "lf-int-tools",
        }
    }
}

const OFFLINE: &[&str] = &["calc", "lookup", "test", "view", "eview", "esave"];

/// Riesgo de una orden por su nombre (sin mirar argumentos).
pub fn risk(name: &str) -> Risk {
    let last = name.rsplit(' ').next().unwrap_or("");
    match last {
        "dangerraw" => Risk::Irreversible,
        "protect" | "setkey" | "setpin" | "wrpwd" => Risk::Secret,
        "wipe" | "write" | "wrbl" | "clone" | "restore" | "deviceconfig" => Risk::Write,
        "brute" | "bruteforce" | "chk" | "recoverpw" | "crack2" | "autorecover" | "recover" | "cc" => Risk::Attack,
        "unlock" if name.contains("4x05") => Risk::Attack,
        "sim" | "spoof" | "eload" => Risk::Sim,
        "config" if name.contains("t55xx") || name.contains("pcf7931") || name.contains("4x05") => Risk::Offline,
        l if OFFLINE.contains(&l) => Risk::Offline,
        _ => Risk::Read,
    }
}

/// Valor del primer argumento con alguno de esos nombres en una línea.
pub fn arg(line: &str, names: &[&str]) -> Option<String> {
    let w: Vec<&str> = line.split_whitespace().collect();
    w.iter().position(|x| names.contains(x)).and_then(|i| w.get(i + 1)).map(|s| s.to_string())
}

pub fn has(line: &str, names: &[&str]) -> bool {
    line.split_whitespace().any(|x| names.contains(&x))
}

fn num_arg(line: &str, names: &[&str]) -> Option<u32> {
    let v = arg(line, names)?;
    v.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| v.parse().ok())
}

/// Riesgo de una línea concreta: sube según el bloque o los indicadores.
pub fn line_risk(name: &str, line: &str) -> Risk {
    let base = risk(name);
    let blk = num_arg(line, &["-b", "--blk", "--block"]);
    let page = num_arg(line, &["-p", "--page"]);
    match name {
        "lf t55xx write" => {
            if has(line, &["-t", "--tm"]) {
                return Risk::Irreversible;
            }
            let pg1 = has(line, &["--pg1"]);
            if !pg1 && blk == Some(0) {
                let d = arg(line, &["-d", "--data"]).and_then(|d| u32::from_str_radix(&d, 16).ok()).unwrap_or(0);
                let c = crate::lf::t55xx::Block0::decode(d);
                if c.otp {
                    return Risk::Irreversible;
                }
                if c.pwd {
                    return Risk::Secret;
                }
            }
            if !pg1 && blk == Some(7) {
                return Risk::Secret;
            }
            base
        }
        "lf em 4x05 write" => {
            if has(line, &["--po"]) {
                Risk::Irreversible
            } else if num_arg(line, &["-a", "--addr"]) == Some(2) {
                Risk::Secret
            } else {
                base
            }
        }
        "lf em 4x50 wrbl" => match blk {
            Some(1) | Some(2) => Risk::Irreversible,
            Some(0) => Risk::Secret,
            _ => base,
        },
        "lf hitag wrbl" => match page {
            Some(3) => Risk::Irreversible,
            Some(1) | Some(2) => Risk::Secret,
            _ => base,
        },
        "lf hitag hts wrbl" => match page {
            Some(1) => Risk::Irreversible,
            Some(2) | Some(3) => Risk::Secret,
            _ => base,
        },
        _ => base,
    }
}

pub fn intent(name: &str) -> Intent {
    match risk(name) {
        Risk::Read => Intent::Read,
        Risk::Write | Risk::Secret | Risk::Irreversible => Intent::Write,
        Risk::Sim => Intent::Emulate,
        Risk::Attack => Intent::Reader,
        Risk::Offline => Intent::Tools,
    }
}

/// Órdenes del catálogo cuyo prefijo es exactamente `prefix` (sin `help`).
pub fn commands_for(cat: &Catalog, prefix: &str) -> Vec<String> {
    cat.commands.keys().filter(|n| n.rsplit_once(' ').is_some_and(|(p, l)| p == prefix && l != "help")).cloned().collect()
}

/// Órdenes que se ejecutan como emulación (sección Simular, con Detener):
/// las que mantienen el campo emitiendo hasta que se paran.
pub fn runs_as_sim(name: &str) -> bool {
    let last = name.rsplit(' ').next().unwrap_or("");
    matches!(last, "sim" | "spoof") || (last == "brute" && !name.contains("4x05"))
}

/// Secreto nuevo que fija la línea (para mostrarlo antes de escribir).
pub fn new_secret(name: &str, line: &str) -> Option<String> {
    match name.rsplit(' ').next().unwrap_or("") {
        "protect" | "wrpwd" => arg(line, &["-n", "--new"]),
        "setkey" => arg(line, &["-k", "--key"]),
        "setpin" => arg(line, &["-p", "--pin"]),
        _ => arg(line, &["-d", "--data"]),
    }
}

/// Lectura de comprobación tras una escritura: orden y dato esperado.
pub fn readback(name: &str, line: &str) -> Option<(String, Option<String>)> {
    let data = arg(line, &["-d", "--data"]).map(|d| d.to_uppercase());
    let keep = |names: &[&str]| -> String {
        let mut out = String::new();
        let w: Vec<&str> = line.split_whitespace().collect();
        let mut i = 0;
        while i < w.len() {
            if names.contains(&w[i]) {
                out.push(' ');
                out.push_str(w[i]);
                if let Some(v) = w.get(i + 1).filter(|v| !v.starts_with('-')) {
                    out.push(' ');
                    out.push_str(v);
                    i += 1;
                }
            }
            i += 1;
        }
        out
    };
    match name {
        "lf t55xx write" => Some((format!("lf t55xx read{}", keep(&["-b", "--blk", "-p", "--pwd", "--pg1", "--r0", "--r1", "--r2", "--r3"])), data)),
        "lf em 4x05 write" => Some((format!("lf em 4x05 read{}", keep(&["-a", "--addr", "-p", "--pwd"])), data)),
        "lf em 4x50 wrbl" => Some((format!("lf em 4x50 rdbl{}", keep(&["-b", "--block", "-p", "--pwd"])), data)),
        "lf hitag wrbl" => Some((format!("lf hitag read{}", keep(&["-2", "--ht2", "--pwd", "--nrar", "--crypto", "-k", "--key"])), data)),
        "lf hitag hts wrbl" => Some((format!("lf hitag hts rdbl{}", keep(&["-8", "--82xx", "--nrar", "--crypto", "-k", "--key", "-m", "--mode", "-p", "--page"])), data)),
        "lf hitag htu wrbl" => Some((format!("lf hitag htu rdbl{}", keep(&["-8", "--82xx", "-k", "--key", "-p", "--page"])), data)),
        "lf ti write" => Some(("lf ti reader".into(), arg(line, &["-r", "--raw"]).map(|d| d.to_uppercase()))),
        "lf pcf7931 write" => None,
        n if n.ends_with(" wipe") || n.ends_with(" restore") => {
            let p = n.rsplit_once(' ')?.0;
            let read = if p == "lf t55xx" { "lf t55xx detect" } else if p == "lf em 4x05" || p == "lf em 4x50" { return Some((format!("{p} info"), None)) } else { return None };
            Some((read.into(), None))
        }
        _ => None,
    }
}

/// ¿La salida de la lectura contiene el dato esperado?
pub fn readback_ok(lines: &[String], expected: &str) -> bool {
    let e = expected.replace(' ', "").to_uppercase();
    lines.iter().any(|l| l.replace(' ', "").to_uppercase().contains(&e))
}

/// Lanza una línea con la protección que le corresponde. `ack` es la casilla
/// de "He guardado la clave" (cambios de clave) o "Entiendo" (ataques).
pub fn launch(app: &mut App, name: &str, line: String, owner: &str) {
    let r = line_risk(name, &line);
    if runs_as_sim(name) {
        app.sim.start(line.clone(), name.to_string());
        app.run(&line, Job::Sim);
        app.set_section(Section::Simulate);
        return;
    }
    let job = Job::LfX(LfJob::Cmd { owner: owner.to_string(), name: name.to_string() });
    let mut cmds = vec![(line.clone(), job)];
    if r.is_write()
        && let Some((rb, expected)) = readback(name, &line)
    {
        cmds.push((rb, Job::LfX(LfJob::Readback { owner: owner.to_string(), name: name.to_string(), expected })));
    }
    match r {
        Risk::Read | Risk::Offline | Risk::Attack => {
            for (l, j) in cmds {
                app.run(&l, j);
            }
        }
        Risk::Sim | Risk::Write => app.ask_confirm(tr!("lf-confirm-write-title"), tr!("lf-confirm-write-body"), cmds, None),
        Risk::Secret => app.ask_confirm(tr!("lf-confirm-secret-title"), tr!("lf-confirm-secret-body", secret = new_secret(name, &line).unwrap_or_default()), cmds, None),
        Risk::Irreversible => app.ask_confirm(tr!("lf-confirm-irrev-title"), tr!("lf-confirm-irrev-body"), cmds, Some("IRREVERSIBLE".into())),
    }
}

/// Formulario de una orden con su botón y la protección que le toca.
pub fn form(app: &mut App, ui: &mut egui::Ui, cmd: &Command, owner: &str, prefill: &[(&str, String)]) {
    let t = app.t.clone();
    let key = format!("{owner}|{}", cmd.name);
    if !app.lf.forms.contains_key(&key) {
        let mut st = FormState::for_command(cmd);
        for (flag, v) in prefill {
            if let Some(i) = cmd.options.iter().position(|o| o.long.as_deref() == Some(flag) || o.short.as_deref() == Some(flag)) {
                if cmd.options[i].is_flag() {
                    st.checked[i] = v == "1";
                } else {
                    st.values[i] = v.clone();
                }
            }
        }
        app.lf.forms.insert(key.clone(), st);
    }
    ui.label(RichText::new(&cmd.description).color(t.muted));
    ui.add_space(8.0);
    let st = app.lf.forms.get_mut(&key).expect("formulario recién creado");
    let line = w::command_form(ui, &t, cmd, st, &key);
    ui.add_space(8.0);
    match line {
        Ok(l) => {
            let r = line_risk(&cmd.name, &l);
            ui.label(RichText::new(format!("pm3 --> {l}")).monospace().color(t.secondary));
            ui.add_space(6.0);
            let ready = app.connected() && !app.busy();
            let mut allowed = true;
            match r {
                Risk::Secret => {
                    let s = new_secret(&cmd.name, &l).unwrap_or_default();
                    ui.label(RichText::new(tr!("lf-secret-warn")).color(t.danger));
                    ui.label(RichText::new(s).monospace().size(16.0).color(t.danger));
                    let ack = app.lf.secret_ack.contains(&key);
                    let mut a = ack;
                    ui.checkbox(&mut a, tr!("lf-secret-ack"));
                    if a != ack {
                        if a {
                            app.lf.secret_ack.insert(key.clone());
                        } else {
                            app.lf.secret_ack.remove(&key);
                        }
                    }
                    allowed = a;
                }
                Risk::Irreversible => {
                    ui.label(RichText::new(tr!("lf-irrev-warn")).color(t.danger));
                }
                Risk::Attack => {
                    ui.label(RichText::new(tr!("lf-attack-notice")).color(t.warning));
                    ui.checkbox(&mut app.lf.brute_ack, tr!("brute-ack"));
                    allowed = app.lf.brute_ack;
                }
                _ => {}
            }
            let label = match r {
                Risk::Read | Risk::Offline => tr!("lf-run"),
                Risk::Sim => tr!("start-sim"),
                Risk::Attack => tr!("lf-run-attack"),
                _ => tr!("lf-run-write"),
            };
            let enabled = allowed && (ready || r == Risk::Offline && app.session.is_some());
            let resp = if r.is_write() { w::danger(ui, &t, &label, enabled) } else { w::primary(ui, &t, &label, enabled) };
            if resp.clicked() {
                launch(app, &cmd.name, l, owner);
            }
        }
        Err(errs) => {
            for (i, e) in errs {
                let n = cmd.options.get(i).map(|o| o.display_name()).unwrap_or_default();
                ui.label(RichText::new(format!("{n}: {e}")).small().color(t.danger));
            }
        }
    }
}

/// Lista agrupada + detalle con todas las órdenes de `prefix`.
pub fn section(app: &mut App, ui: &mut egui::Ui, prefix: &str, prefill: &[(&str, String)]) {
    let t = app.t.clone();
    let names = commands_for(&app.catalog, prefix);
    let sel = app.lf.cmd_sel.get(prefix).cloned().filter(|s| names.contains(s)).or_else(|| names.first().cloned());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(190.0);
            for g in Intent::ALL {
                let items: Vec<&String> = names.iter().filter(|n| intent(n) == g).collect();
                if items.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                ui.label(RichText::new(tr!(g.key())).small().strong().color(t.muted));
                for n in items {
                    let last = n.rsplit(' ').next().unwrap_or(n);
                    let r = risk(n);
                    let col = match r {
                        Risk::Irreversible | Risk::Secret => t.danger,
                        Risk::Write => t.warning,
                        _ => t.text,
                    };
                    let on = sel.as_deref() == Some(n.as_str());
                    if ui.selectable_label(on, RichText::new(last).monospace().color(if on { t.accent } else { col })).clicked() {
                        app.lf.cmd_sel.insert(prefix.to_string(), n.clone());
                    }
                }
            }
        });
        ui.add_space(14.0);
        ui.vertical(|ui| {
            let Some(name) = sel else { return };
            let Some(cmd) = app.catalog.get(&name).cloned() else { return };
            ui.label(RichText::new(&cmd.name).monospace().strong().color(t.text));
            form(app, ui, &cmd, prefix, prefill);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(risk("lf t55xx dump"), Risk::Read);
        assert_eq!(risk("lf hid clone"), Risk::Write);
        assert_eq!(risk("lf t55xx protect"), Risk::Secret);
        assert_eq!(risk("lf t55xx dangerraw"), Risk::Irreversible);
        assert_eq!(risk("lf hitag crack2"), Risk::Attack);
        assert_eq!(line_risk("lf t55xx write", "lf t55xx write -b 1 -d 00000000"), Risk::Write);
        assert_eq!(line_risk("lf t55xx write", "lf t55xx write -b 7 -d 11223344"), Risk::Secret);
        assert_eq!(line_risk("lf t55xx write", "lf t55xx write -b 0 -d 000881E8"), Risk::Irreversible);
        assert_eq!(line_risk("lf t55xx write", "lf t55xx write -b 0 -d 000880F8"), Risk::Secret);
        assert_eq!(line_risk("lf em 4x05 write", "lf em 4x05 write -a 5 -d 01020304 --po"), Risk::Irreversible);
        assert_eq!(line_risk("lf hitag hts wrbl", "lf hitag hts wrbl -p 1 -d 01020304"), Risk::Irreversible);
        let (rb, exp) = readback("lf t55xx write", "lf t55xx write -b 3 -d 11223344 -p 51243648 --pg1").unwrap();
        assert_eq!(rb, "lf t55xx read -b 3 -p 51243648 --pg1");
        assert_eq!(exp.as_deref(), Some("11223344"));
        assert!(readback_ok(&["[+]  03 | 11223344 | ...".to_string()], "11223344"));
        assert!(runs_as_sim("lf hid brute") && !runs_as_sim("lf em 4x05 brute"));
    }

    /// Cada orden de escritura LF del catálogo se alcanza desde un panel
    /// propio (sección "Todas las órdenes" de su protocolo o chip) o está en
    /// la lista "solo en Órdenes" con su motivo.
    #[test]
    fn every_lf_write_is_reachable_from_a_curated_panel() {
        let cat = Catalog::bundled();
        let panels = super::super::panel_prefixes(&cat);
        let mut writes = 0;
        let mut curated = 0;
        let mut only = 0;
        for n in cat.commands.keys().filter(|n| n.starts_with("lf ")) {
            let r = risk(n);
            if !(r.is_write() || r == Risk::Sim || r == Risk::Attack) {
                continue;
            }
            writes += 1;
            if panels.iter().any(|p| commands_for(&cat, p).contains(n)) {
                curated += 1;
            } else {
                let why = super::super::ONLY_IN_ORDENES.iter().find(|(c, _)| c == n);
                assert!(why.is_some(), "{n} no está en ningún panel ni en la lista con motivo");
                only += 1;
            }
        }
        assert!(writes > 60 && curated + only == writes, "{writes} {curated} {only}");
        println!("órdenes LF que escriben, emulan o atacan: {writes}; en paneles: {curated}; solo en Órdenes: {only}");
    }
}
