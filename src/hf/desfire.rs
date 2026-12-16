//! MIFARE DESFire (EV1/EV2/EV3/Light) y MIFARE Plus: GetVersion → producto
//! (tabla `getCardType` de cmdhfmfdes.c), ficha de `hf mfdes info`,
//! explorador de `lsapp` (aplicaciones → ficheros con ajustes y derechos
//! decodificados), `getfilesettings`, nombres de AID del `aid_desfire.json`
//! del cliente y ficha de `hf mfp info` con el nivel de seguridad.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Card, Field, Tone, after_colon as after, hex_spaced, leading_hex};
use crate::ansi::strip_level as strip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Mf3icd40,
    Ev1,
    Ev2,
    Ev2Xl,
    Ev3,
    Duox,
    Light,
    PlusEv1,
    PlusEv2,
    Ntag413,
    Ntag424,
    Unknown,
}

impl Product {
    pub fn name(self) -> &'static str {
        match self {
            Product::Mf3icd40 => "MIFARE DESFire MF3ICD40",
            Product::Ev1 => "MIFARE DESFire EV1",
            Product::Ev2 => "MIFARE DESFire EV2",
            Product::Ev2Xl => "MIFARE DESFire EV2 XL",
            Product::Ev3 => "MIFARE DESFire EV3",
            Product::Duox => "MIFARE DUOX",
            Product::Light => "MIFARE DESFire Light",
            Product::PlusEv1 => "MIFARE Plus EV1",
            Product::PlusEv2 => "MIFARE Plus EV2",
            Product::Ntag413 => "NTAG 413 DNA",
            Product::Ntag424 => "NTAG 424 DNA",
            Product::Unknown => "MIFARE DESFire",
        }
    }
}

/// `getCardType(type, major, minor)` de cmdhfmfdes.c (da509461b).
pub fn card_type(ty: u8, major: u8, minor: u8) -> Product {
    match (ty, major, minor) {
        (0x01, 0x00, 0x02) => Product::Mf3icd40,
        (0x01, 0x01, 0x00) => Product::Ev1,
        (0x01, 0x12, 0x00) | (0x81, 0x42, 0x00) | (0x91, 0x62, 0x00 | 0x01) => Product::Ev2,
        (0x01, 0x22, 0x00) => Product::Ev2Xl,
        (0x01, 0x33, 0x00) | (0x81, 0x43, 0x01) => Product::Ev3,
        (0x01, 0xA0, 0x00) => Product::Duox,
        (0x08, 0x30, 0x00) => Product::Light,
        (0x02, 0x11, 0x00) => Product::PlusEv1,
        (0x02, 0x22, 0x00) => Product::PlusEv2,
        (_, 0x10, 0x00) => Product::Ntag413,
        (0x04, 0x30, 0x00) => Product::Ntag424,
        _ => Product::Unknown,
    }
}

/// Tamaño de memoria del byte de GetVersion: 2^(n/2) bytes, "+" si el bit 0 está puesto.
pub fn storage(b: u8) -> String {
    let n = 1u32 << (b >> 1);
    let s = if n >= 1024 { format!("{} KB", n / 1024) } else { format!("{n} B") }; // i18n-ok: unidades
    if b & 1 != 0 { format!("> {s}") } else { s }
}

/// Bloque de versión (7 bytes): vendor, tipo, subtipo, mayor, menor, tamaño, protocolo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub hw: Vec<u8>,
    pub sw: Vec<u8>,
}

impl Version {
    pub fn product(&self) -> Product {
        if self.hw.len() < 5 {
            return Product::Unknown;
        }
        card_type(self.hw[1], self.hw[3], self.hw[4])
    }
}

/// DESFire Light tiene estructura fija (una aplicación, seis ficheros):
/// las órdenes que crean o borran aplicaciones/ficheros no aplican.
pub fn hidden_on_light(name: &str) -> bool {
    matches!(
        name.strip_prefix("hf mfdes ").unwrap_or(""),
        "createapp"
            | "createdelegateapp"
            | "deleteapp"
            | "createfile"
            | "createvaluefile"
            | "createrecordfile"
            | "createmacfile"
            | "createmfcmapping"
            | "deletefile"
            | "formatpicc"
            | "bruteaid"
            | "brutedamslot"
            | "getdelegateappinfo"
    )
}

/// Nombre de un derecho de acceso (nibble): clave N, libre o denegado.
pub fn right(n: u8) -> String {
    match n {
        0x0..=0xD => crate::tr!("hf-des-key", n = n),
        0xE => crate::tr!("hf-des-free"),
        _ => crate::tr!("hf-des-deny"),
    }
}

/// Derechos del campo de 16 bits impreso por el cliente (`%04x`):
/// lectura, escritura, lectura/escritura y cambio.
pub fn rights(v: u16) -> [u8; 4] {
    [((v >> 12) & 0xF) as u8, ((v >> 8) & 0xF) as u8, ((v >> 4) & 0xF) as u8, (v & 0xF) as u8]
}

pub fn rights_text(v: u16) -> String {
    let [r, w, rw, ch] = rights(v);
    crate::tr!("hf-des-rights", r = right(r), w = right(w), rw = right(rw), ch = right(ch))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub uid: Vec<u8>,
    pub batch: Vec<u8>,
    pub date: Option<(String, String)>,
    pub product_type: Option<String>,
    pub version: Version,
    pub caps: Option<String>,
    pub signature_ok: Option<bool>,
    pub aids: Vec<(String, String)>,
    pub apps: Option<u32>,
    pub picc_rights: Vec<(String, String)>,
    pub key_cnt: Option<u32>,
    pub key0_version: Option<String>,
    pub free_mem: Option<u32>,
    pub light: Vec<String>,
    /// El cliente indica que es otra familia (Plus / NTAG 424).
    #[serde(skip)]
    pub redirect: Option<&'static str>,
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    let mut section = "";
    for l in lines {
        let s = strip(l).trim();
        if s.starts_with("--- Hardware Information") {
            section = "hw";
        } else if s.starts_with("--- Software Information") {
            section = "sw";
        } else if s.starts_with("--- Desfire Light info") {
            section = "light";
        } else if s.starts_with("---") {
            section = "";
        }
        if let Some(v) = after(s, "UID").filter(|_| i.uid.is_empty()) {
            i.uid = leading_hex(v);
        } else if let Some(v) = after(s, "Batch number") {
            i.batch = leading_hex(v);
        } else if let Some(v) = after(s, "Production date") {
            // "week %02x / 20%02x"
            let p: Vec<&str> = v.split_whitespace().collect();
            if p.len() >= 4 {
                i.date = Some((p[1].to_string(), p[3].to_string()));
            }
        } else if let Some(v) = after(s, "Product type") {
            i.product_type = Some(v.to_string());
        } else if let Some(v) = after(s, "raw").or_else(|| after(s, "Raw")) {
            match section {
                "hw" => i.version.hw = leading_hex(v),
                "sw" => i.version.sw = leading_hex(v),
                _ => {}
            }
        } else if s.contains(" - ") && (s.contains("DESFire") || s.contains("DUOX")) && s.chars().next().is_some_and(|c| c.is_ascii_digit() || c == 'x') {
            i.caps = Some(s.to_string());
        } else if let Some(v) = after(s, "# applications") {
            i.apps = v.parse().ok();
        } else if s.starts_with('[') && s.contains("] ") && s.contains(':') {
            if let Some((k, v)) = s.split_once("] ").and_then(|(_, r)| r.split_once(':')) {
                i.picc_rights.push((k.trim().to_string(), v.trim().to_string()));
            }
        } else if let Some(v) = after(s, "Key cnt") {
            i.key_cnt = v.parse().ok();
        } else if let Some(v) = s.strip_prefix("PICC key 0 version:") {
            i.key0_version = Some(v.trim().to_string());
        } else if let Some(v) = after(s, "Available free memory on card") {
            i.free_mem = v.split_whitespace().next().and_then(|n| n.parse().ok());
        } else if s.starts_with("Card seems to be MIFARE Plus") {
            i.redirect = Some("hf mfp");
        } else if s.starts_with("Card seems to be NTAG 424") {
            i.redirect = Some("hf ntag424");
        } else if section == "light" && s.starts_with("Card ") {
            i.light.push(s.to_string());
        } else if s.len() > 8
            && s.as_bytes()[6] == b','
            && let Some((a, n)) = s.split_once(", ")
            && a.len() == 6
            && a.chars().all(|c| c.is_ascii_hexdigit())
        {
            i.aids.push((a.to_string(), n.to_string()));
        }
        if s.contains("Signature verification:") {
            i.signature_ok = Some(s.contains("successful"));
        }
    }
    i
}

impl Info {
    pub fn card(&self) -> Card {
        let p = self.version.product();
        let mut c = Card { title: Some(p.name().into()), found: !self.uid.is_empty(), ..Default::default() };
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        if let Some(t) = &self.product_type {
            c.push(Field::raw(crate::tr!("hf-f-product"), t.clone()));
        }
        if self.version.hw.len() == 7 {
            let h = &self.version.hw;
            c.push(Field::raw(crate::tr!("hf-f-hwver"), format!("{}.{} · {}", h[3], h[4], storage(h[5]))));
        }
        if self.version.sw.len() >= 5 {
            c.push(Field::raw(crate::tr!("hf-f-swver"), format!("{}.{}", self.version.sw[3], self.version.sw[4])));
        }
        if let Some((w, y)) = &self.date {
            c.push(Field::raw(crate::tr!("hf-f-proddate"), crate::tr!("hf-des-week", w = w.clone(), y = y.clone())));
        }
        if !self.batch.is_empty() {
            c.push(Field::raw(crate::tr!("hf-f-batch"), hex_spaced(&self.batch)).mono());
        }
        if let Some(m) = self.free_mem {
            c.push(Field::raw(crate::tr!("hf-f-freemem"), format!("{m} B"))); // i18n-ok: unidad
        }
        if let Some(n) = self.apps {
            c.push(Field::raw(crate::tr!("hf-f-apps"), n.to_string()));
        }
        if let Some(caps) = &self.caps {
            c.push(Field::raw(crate::tr!("hf-f-caps"), caps.clone()));
        }
        for (k, v) in &self.picc_rights {
            c.push(Field::raw(k.clone(), v.clone()));
        }
        if let Some(k) = self.key_cnt {
            c.push(Field::raw(crate::tr!("hf-f-keycnt"), k.to_string()));
        }
        if let Some(v) = &self.key0_version {
            c.push(Field::raw(crate::tr!("hf-f-key0ver"), v.clone()));
        }
        for l in &self.light {
            c.push(Field::raw("Light", l.clone())); // i18n-ok: producto
        }
        match self.signature_ok {
            Some(true) => c.badge("hf-sig-ok", Tone::Good),
            Some(false) => c.badge("hf-sig-bad", Tone::Bad),
            None => {}
        }
        if let Some(r) = self.redirect {
            c.notes.push(if r == "hf mfp" { "hf-des-is-mfp" } else { "hf-des-is-424" });
        }
        c
    }
}

// ---------------------------------------------------------------------------
// Aplicaciones y ficheros
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub id: u8,
    pub iso: Option<String>,
    pub ftype: String,
    pub comm: String,
    pub access: Option<u16>,
    /// Tamaño, límites, registros… tal como los imprime el cliente.
    pub extra: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub aid: String,
    pub iso: Option<String>,
    pub df_name: Option<String>,
    pub rights: Vec<(String, String)>,
    pub key_cnt: Option<u32>,
    pub files: Vec<File>,
}

fn file_kv(f: &mut File, k: &str, v: &str) {
    match k {
        "File type" => f.ftype = v.split('[').next().unwrap_or(v).trim().to_string(),
        "Comm mode" | "File comm mode" => f.comm = v.to_string(),
        "Access rights" => f.access = u16::from_str_radix(v.split_whitespace().next().unwrap_or(""), 16).ok(),
        "File ISO ID" => f.iso = Some(v.to_string()),
        _ if !v.is_empty() => f.extra.push((k.to_string(), v.to_string())),
        _ => {}
    }
}

/// `hf mfdes lsapp` (con `DesfirePrintAppList` / `DesfirePrintFileSettingsExtended`).
pub fn parse_lsapp(lines: &[String]) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for l in lines {
        let s = strip(l).trim();
        if let Some(v) = after(s, "Application ID") {
            apps.push(App { aid: v.trim_start_matches("0x").to_uppercase(), ..Default::default() });
            continue;
        }
        let Some(app) = apps.last_mut() else { continue };
        if let Some(v) = after(s, "ISO id") {
            app.iso = Some(v.to_string());
        } else if let Some(v) = after(s, "DF name") {
            app.df_name = Some(v.to_string());
        } else if s.starts_with('[') && s.contains("] ") && s.contains(':') {
            if let Some((k, v)) = s.split_once("] ").and_then(|(_, r)| r.split_once(':')) {
                app.rights.push((k.trim().to_string(), v.trim().to_string()));
            }
        } else if let Some(v) = after(s, "Key cnt") {
            app.key_cnt = v.parse().ok();
        } else if let Some(v) = s.strip_prefix("File ID").map(|r| r.trim().trim_start_matches(':').trim()) {
            if let Ok(id) = u8::from_str_radix(v, 16) {
                app.files.push(File { id, ..Default::default() });
            }
        } else if let Some(f) = app.files.last_mut()
            && let Some((k, v)) = s.split_once(" : ").or_else(|| s.split_once(": "))
        {
            file_kv(f, k.trim(), v.trim());
        }
    }
    apps
}

/// `hf mfdes getfilesettings` (`DesfirePrintFileSettings`).
pub fn parse_filesettings(lines: &[String]) -> Option<File> {
    let mut f = File::default();
    let mut seen = false;
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = s.strip_prefix("File type 0x") {
            seen = true;
            f.ftype = r.split_once(' ').map(|x| x.1.trim_start_matches('.').trim().to_string()).unwrap_or_default();
        } else if let Some((k, v)) = s.split_once("...") {
            let k = k.trim();
            let v = v.trim_start_matches('.').trim();
            match k {
                "File comm mode" => f.comm = v.to_string(),
                "Access rights" => f.access = u16::from_str_radix(v, 16).ok(),
                "read" | "write" | "read/write" | "change" => {}
                _ => f.extra.push((k.to_string(), v.to_string())),
            }
        }
    }
    seen.then_some(f)
}

/// Nombres de AID del `aid_desfire.json` del cliente (carpeta `resources`).
pub fn load_aid_names(path: &Path) -> HashMap<String, String> {
    let Ok(t) = std::fs::read_to_string(path) else { return HashMap::new() };
    let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(&t) else { return HashMap::new() };
    v.iter()
        .filter_map(|e| {
            let aid = e["AID"].as_str()?.to_uppercase();
            let name = e["Name"].as_str().unwrap_or("");
            let vendor = e["Vendor"].as_str().unwrap_or("");
            Some((aid, if vendor.is_empty() || name.contains(vendor) { name.to_string() } else { format!("{name} · {vendor}") }))
        })
        .collect()
}

/// Ruta del diccionario de AID junto al ejecutable del cliente.
pub fn aid_json_near(client_exe: &Path) -> Option<std::path::PathBuf> {
    let dir = client_exe.parent()?;
    [dir.join("resources").join("aid_desfire.json"), dir.join("..").join("share").join("proxmark3").join("resources").join("aid_desfire.json")].into_iter().find(|p| p.is_file())
}

// ---------------------------------------------------------------------------
// Informe estructurado (JSON propio de la app y TXT)
// ---------------------------------------------------------------------------

/// Tipo del JSON propio: no hay formato Iceman para la estructura de DESFire.
pub const REPORT_TYPE: &str = "pm3-studio desfire v1";
/// Tipo que escribían las versiones anteriores (pm3gui); se sigue aceptando.
pub const LEGACY_REPORT_TYPE: &str = "pm3gui desfire v1";

/// Informe de DESFire: ficha + aplicaciones → ficheros. Nunca lleva claves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    #[serde(rename = "FileType")]
    pub file_type: String,
    pub info: Info,
    pub apps: Vec<App>,
}

impl Report {
    pub fn new(info: Info, apps: Vec<App>) -> Report {
        Report { file_type: REPORT_TYPE.into(), info, apps }
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn from_json(t: &str) -> Result<Report, String> {
        let r: Report = serde_json::from_str(t).map_err(|e| e.to_string())?;
        if r.file_type != REPORT_TYPE && r.file_type != LEGACY_REPORT_TYPE {
            return Err(crate::tr!("hf-json-wrong-type"));
        }
        Ok(r)
    }
    /// Informe legible; `names` son los nombres de AID del cliente.
    pub fn to_txt(&self, names: &HashMap<String, String>) -> String {
        let i = &self.info;
        let mut out = format!("{}\nUID: {}\n", i.version.product().name(), hex_spaced(&i.uid));
        if let Some(t) = &i.product_type {
            out += &format!("{}: {t}\n", crate::tr!("hf-f-product"));
        }
        if let Some(m) = i.free_mem {
            out += &format!("{}: {m} B\n", crate::tr!("hf-f-freemem")); // i18n-ok: unidad
        }
        if let Some(ok) = i.signature_ok {
            out += &format!("{}\n", crate::tr!(if ok { "hf-sig-ok" } else { "hf-sig-bad" }));
        }
        for (k, v) in &i.picc_rights {
            out += &format!("{k}: {v}\n");
        }
        for a in &self.apps {
            out += &format!("\n== {} {}\n", a.aid, names.get(&a.aid).map(String::as_str).unwrap_or(""));
            for (k, v) in &a.rights {
                out += &format!("  {k}: {v}\n");
            }
            for f in &a.files {
                out += &format!("  {:02X}  {}  {}", f.id, f.ftype, f.comm);
                if let Some(v) = f.access {
                    out += &format!("  {}", rights_text(v));
                }
                out += "\n";
                for (k, v) in &f.extra {
                    out += &format!("      {k}: {v}\n");
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// MIFARE Plus
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plus {
    pub uid: Vec<u8>,
    pub version: Version,
    pub tech: Option<String>,
    pub size: Option<String>,
    pub sak: Option<String>,
    pub sl: Option<u8>,
    pub signature_ok: Option<bool>,
    pub is_desfire: bool,
}

pub fn parse_plus(lines: &[String]) -> Plus {
    let mut p = Plus::default();
    let mut section = "";
    for l in lines {
        let s = strip(l).trim();
        if s.starts_with("--- Hardware Information") {
            section = "hw";
        } else if s.starts_with("--- Software Information") {
            section = "sw";
        }
        if let Some(v) = after(s, "UID").filter(|_| p.uid.is_empty()) {
            p.uid = leading_hex(v);
        } else if let Some(v) = after(s, "Raw").or_else(|| after(s, "raw")) {
            match section {
                "hw" => p.version.hw = leading_hex(v),
                "sw" => p.version.sw = leading_hex(v),
                _ => {}
            }
        } else if let Some(v) = after(s, "Tech") {
            p.tech = Some(v.to_string());
        } else if let Some(v) = after(s, "Size") {
            p.size = Some(v.to_string());
        } else if let Some(v) = after(s, "SAK") {
            p.sak = Some(v.to_string());
        } else if let Some(v) = after(s, "SL mode") {
            p.sl = v.strip_prefix("SL").and_then(|n| n.trim().parse().ok());
        } else if s.starts_with("Result... MIFARE DESFire") || s.contains("Card seems to be MIFARE DESFire") {
            p.is_desfire = true;
        }
        if s.contains("Signature verification:") {
            p.signature_ok = Some(s.contains("successful"));
        }
    }
    p
}

impl Plus {
    pub fn card(&self) -> Card {
        let prod = self.version.product();
        let title = match prod {
            Product::PlusEv1 | Product::PlusEv2 => prod.name().to_string(),
            _ => self.tech.clone().unwrap_or_else(|| "MIFARE Plus".into()), // i18n-ok: producto
        };
        let mut c = Card { title: Some(title), found: !self.uid.is_empty(), ..Default::default() };
        c.push(Field::hex("hf-f-uid", hex_spaced(&self.uid)));
        if let Some(sl) = self.sl {
            c.badge_raw(format!("SL{sl}"), if sl == 3 { Tone::Warn } else { Tone::Accent });
            c.notes.push(match sl {
                0 => "hf-mfp-sl0",
                1 => "hf-mfp-sl1",
                2 => "hf-mfp-sl2",
                _ => "hf-mfp-sl3",
            });
        }
        if let Some(v) = &self.size {
            c.push(Field::raw(crate::tr!("hf-f-memory"), v.clone()));
        }
        if let Some(v) = &self.sak {
            c.push(Field::raw("SAK", v.clone())); // i18n-ok: término técnico
        }
        if self.version.hw.len() == 7 {
            let h = &self.version.hw;
            c.push(Field::raw(crate::tr!("hf-f-hwver"), format!("{}.{} · {}", h[3], h[4], storage(h[5]))));
        }
        match self.signature_ok {
            Some(true) => c.badge("hf-sig-ok", Tone::Good),
            Some(false) => c.badge("hf-sig-bad", Tone::Bad),
            None => {}
        }
        if self.is_desfire {
            c.notes.push("hf-mfp-is-desfire");
        }
        c
    }

    /// Variante para la tabla comparativa (S / X / SE / EV1 / EV2).
    pub fn variant(&self) -> Option<&'static str> {
        match self.version.product() {
            Product::PlusEv1 => return Some("EV1"),
            Product::PlusEv2 => return Some("EV2"),
            _ => {}
        }
        let t = self.tech.as_deref()?;
        if t.contains("SE") {
            Some("SE")
        } else if t.contains("EV1") {
            Some("EV1")
        } else if t.contains("EV2") {
            Some("EV2")
        } else if t.contains(" X") {
            Some("X")
        } else if t.contains(" S") {
            Some("S")
        } else {
            None
        }
    }
}

/// Formato de `hf mfdes info` (da509461b) para una EV2; UID inventado.
pub const DEMO_INFO: &str = "\n[=] ---------------------------------- Tag Information ----------------------------------\n\
[+]               UID: 04 2A 3B 4C 5D 6E 80\n\
[+]      Batch number: B9 5A 1C 23 50\n\
[+]   Production date: week 33 / 2021\n\
[+]      Product type: MIFARE DESFire native IC (physical card)\n\
[=] \n\
[=] --- Hardware Information\n\
[=]    raw: 04010112001A05\n\
[=]      Vendor Id: NXP Semiconductors Germany\n\
[=]           Type: 0x01\n\
[=] \n\
[=] --- Software Information\n\
[=]    raw: 04010102001A05\n\
[=] \n\
[=] --------------------------------- Card capabilities ---------------------------------\n\
[=] \t2.0 - DESFire Ev2, Originality check, proximity check, EAL5\n\
[=] \n\
[=] --- Tag Signature\n\
[=]  IC signature public key name: NXP DESFire EV2\n\
[+]        Signature verification: successful\n\
[=] \n\
[=] --- AID list ( 1 found )\n\
[+] F48120, Gallagher Card Application Directory\n\
[=] ------------------------------------ PICC level -------------------------------------\n\
[+] # applications....... 2\n\
[+] PICC level rights\n\
[+] [1...] CMK Configuration changeable               : YES\n\
[+] [.0..] CMK required for create/delete             : NO\n\
[+] Key cnt.... 1\n\
[+] PICC key 0 version: 0 (0x00)\n\
[=] --- Free memory\n\
[+]    Available free memory on card... 7456 bytes\n";

/// Formato de `hf mfdes lsapp --files` (da509461b); datos inventados.
pub const DEMO_LSAPP: &str = "[=] --------------------------------- Applications list ---------------------------------\n\
[+] Application ID....... 0x2081F4\n\
[+]    ISO id............ 0x0000\n\
[+]    DF name...........  (  )\n\
[+] Application level rights\n\
[+] [1...] AMK Configuration changeable               : YES\n\
[+] Key cnt.... 3\n\
[+] Application have 2 files\n\
[=] --------------------------------- File 00 ----------------------------------\n\
[+] File ID         : 00\n\
[+] File type       : Standard data  [0x00]\n\
[+] Comm mode       : Plain\n\
[+] File size       : 16 [0x10] bytes\n\
[+] Access rights   : e0f0  (r: free w: key0 rw: deny change: key0)\n\
[=] --------------------------------- File 01 ----------------------------------\n\
[+] File ID         : 01\n\
[+] File type       : Value  [0x02]\n\
[+] Comm mode       : Full\n\
[+] Lower limit     : 0 [0x0]\n\
[+] Access rights   : 1230\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn info_ev2() {
        let i = parse_info(&lines(DEMO_INFO));
        assert_eq!(i.version.product(), Product::Ev2);
        assert_eq!(storage(i.version.hw[5]), "8 KB");
        assert_eq!(i.date, Some(("33".into(), "2021".into())));
        assert_eq!(i.aids, vec![("F48120".into(), "Gallagher Card Application Directory".into())]);
        assert_eq!(i.free_mem, Some(7456));
        assert_eq!(i.picc_rights.len(), 2);
        assert_eq!(i.signature_ok, Some(true));
        assert!(i.caps.as_deref().unwrap().starts_with("2.0"));
        assert_eq!(card_type(0x08, 0x30, 0x00), Product::Light);
        assert_eq!(card_type(0x01, 0x33, 0x00), Product::Ev3);
        assert_eq!(storage(0x19), "> 4 KB");
        assert!(hidden_on_light("hf mfdes createapp") && !hidden_on_light("hf mfdes read"));
    }

    #[test]
    fn lsapp_and_rights() {
        let a = parse_lsapp(&lines(DEMO_LSAPP));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].aid, "2081F4");
        assert_eq!(a[0].key_cnt, Some(3));
        assert_eq!(a[0].files.len(), 2);
        let f = &a[0].files[0];
        assert_eq!((f.ftype.as_str(), f.comm.as_str(), f.access), ("Standard data", "Plain", Some(0xE0F0)));
        assert_eq!(f.extra[0], ("File size".into(), "16 [0x10] bytes".into()));
        assert_eq!(rights(0xE0F0), [0xE, 0x0, 0xF, 0x0]);
        let fs = parse_filesettings(&lines("[=] ---- File settings ----\n[+] File type 0x00 ..... Standard data file\n[+] File comm mode...... Plain\n[+] Access rights....... e0f0\n[+]   read......... free\n[+] File size (bytes)... 32 / 0x20\n")).unwrap();
        assert_eq!((fs.ftype.as_str(), fs.access), ("Standard data file", Some(0xE0F0)));
        assert_eq!(fs.extra, vec![("File size (bytes)".to_string(), "32 / 0x20".to_string())]);
    }

    #[test]
    fn plus_sl3_and_aid_json() {
        let p = parse_plus(&lines(
            "[=] --- Tag Information ---------------------------\n[+] UID: 04 11 22 33 44 55 66\n[=] --- Hardware Information\n[=]           Raw : 04 02 01 11 00 18 05\n[=] --- Fingerprint\n[+] Tech..... MIFARE Plus EV1\n[+] Size..... 4K (7 UID)\n[+] SAK...... MIFARE Plus SL0/SL3 or MIFARE DESFire\n[=] --- Security Level (SL)\n[+]        SL mode... SL3\n",
        ));
        assert_eq!(p.version.product(), Product::PlusEv1);
        assert_eq!((p.sl, p.variant()), (Some(3), Some("EV1")));
        let r = Report::new(parse_info(&lines(DEMO_INFO)), Vec::new());
        assert_eq!(Report::from_json(&r.to_json()).unwrap(), r);
        assert!(r.to_txt(&HashMap::new()).starts_with("MIFARE DESFire EV2\nUID: 04 2A"));
        let dir = std::env::temp_dir().join("pm3-studio-aidtest");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("aid_desfire.json");
        std::fs::write(&f, r#"[{"AID":"F48120","Vendor":"Gallagher","Country":"NZ","Name":"Gallagher Card Application Directory","Description":"","Type":"pacs"}]"#).unwrap();
        let m = load_aid_names(&f);
        assert_eq!(m.get("F48120").map(String::as_str), Some("Gallagher Card Application Directory"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
