//! MIFARE Ultralight / NTAG (`hf mfu`): modelos, mapa de páginas con roles,
//! bits de bloqueo, contenedor de capacidades (CC), configuración, volcados
//! (cabecera `mfu_dump_t` de 56 bytes de `include/mifare.h`) y `pwdgen`.
//!
//! Los mapas de memoria salen de las hojas de datos de NXP (NTAG213/215/216,
//! NTAG210/212, MF0ULx1, MF0ICU1, MF0ICU2) y de `cmdhfmfu.c` @da509461b.

use super::{Card, Field, Mem, Role, Tone};
use crate::ansi::strip_level;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Model {
    Ul,
    UlC,
    UlEv1_48,
    UlEv1_128,
    UlAes,
    UlNano,
    Ntag203,
    Ntag210,
    Ntag212,
    Ntag213,
    Ntag215,
    Ntag216,
    NtagI2c,
    #[default]
    Unknown,
}

/// Distribución de páginas. `cfg` = primera página de configuración (CFG0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub pages: usize,
    pub user: (usize, usize),
    pub dyn_lock: Option<usize>,
    pub cfg: Option<usize>,
    /// Páginas protegidas por bit de bloqueo dinámico.
    pub dyn_granularity: usize,
}

impl Model {
    pub fn from_type(s: &str) -> Model {
        let s = s.to_uppercase();
        if s.contains("ULTRALIGHT C") {
            Model::UlC
        } else if s.contains("ULTRALIGHT AES") {
            Model::UlAes
        } else if s.contains("EV1 48") || s.contains("MF0UL11") {
            Model::UlEv1_48
        } else if s.contains("EV1 128") || s.contains("MF0UL21") {
            Model::UlEv1_128
        } else if s.contains("NANO") {
            Model::UlNano
        } else if s.contains("NTAG 203") {
            Model::Ntag203
        } else if s.contains("NTAG 210") {
            Model::Ntag210
        } else if s.contains("NTAG 212") {
            Model::Ntag212
        } else if s.contains("NTAG 213") || s.contains("NTAG 223") {
            Model::Ntag213
        } else if s.contains("NTAG 215") {
            Model::Ntag215
        } else if s.contains("NTAG 216") {
            Model::Ntag216
        } else if s.contains("NTAG I2C") {
            Model::NtagI2c
        } else if s.contains("MIFARE ULTRALIGHT") {
            Model::Ul
        } else {
            Model::Unknown
        }
    }

    /// Modelo por GET_VERSION (8 bytes): tabla de `GetHF14AMfU_Type()`.
    pub fn from_version(v: &[u8]) -> Model {
        if v.len() < 7 {
            return Model::Unknown;
        }
        match (v[2], v[6]) {
            (0x03, 0x0B) => Model::UlEv1_48,
            (0x03, 0x0E) => Model::UlEv1_128,
            (0x03, 0x0F) if v[4] == 0x04 => Model::UlAes,
            (0x04, 0x0B) => Model::Ntag210,
            (0x04, 0x0E) => Model::Ntag212,
            (0x04, 0x0F) => Model::Ntag213,
            (0x04, 0x11) => Model::Ntag215,
            (0x04, 0x13) => Model::Ntag216,
            (0x05, _) => Model::NtagI2c,
            _ => Model::Unknown,
        }
    }

    pub fn from_pages(n: usize) -> Model {
        match n {
            16 => Model::Ul,
            20 => Model::UlEv1_48,
            41 => Model::UlEv1_128,
            42 => Model::Ntag203,
            44 | 48 => Model::UlC,
            45 => Model::Ntag213,
            135 => Model::Ntag215,
            231 => Model::Ntag216,
            _ => Model::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Model::Ul => "MIFARE Ultralight",
            Model::UlC => "MIFARE Ultralight C",
            Model::UlEv1_48 => "Ultralight EV1 (48 B)",
            Model::UlEv1_128 => "Ultralight EV1 (128 B)",
            Model::UlAes => "MIFARE Ultralight AES",
            Model::UlNano => "Ultralight Nano",
            Model::Ntag203 => "NTAG203",
            Model::Ntag210 => "NTAG210",
            Model::Ntag212 => "NTAG212",
            Model::Ntag213 => "NTAG213",
            Model::Ntag215 => "NTAG215",
            Model::Ntag216 => "NTAG216",
            Model::NtagI2c => "NTAG I2C",
            Model::Unknown => "Ultralight / NTAG",
        }
    }

    pub fn layout(self) -> Layout {
        let l = |pages, ue, dl: Option<usize>, cfg: Option<usize>, g| Layout { pages, user: (4, ue), dyn_lock: dl, cfg, dyn_granularity: g };
        match self {
            Model::Ul => l(16, 15, None, None, 0),
            Model::UlC => l(48, 0x27, Some(0x28), None, 4),
            Model::UlEv1_48 => l(20, 0x0F, None, Some(0x10), 0),
            Model::UlEv1_128 => l(41, 0x23, Some(0x24), Some(0x25), 2),
            Model::UlAes => l(60, 0x2F, Some(0x30), Some(0x29), 2),
            Model::UlNano => l(10, 9, None, None, 0),
            Model::Ntag203 => l(42, 0x27, Some(0x28), None, 2),
            Model::Ntag210 => l(20, 0x0F, None, Some(0x10), 0),
            Model::Ntag212 => l(41, 0x23, Some(0x24), Some(0x25), 2),
            Model::Ntag213 => l(45, 0x27, Some(0x28), Some(0x29), 2),
            Model::Ntag215 => l(135, 0x81, Some(0x82), Some(0x83), 16),
            Model::Ntag216 => l(231, 0xE1, Some(0xE2), Some(0xE3), 16),
            Model::NtagI2c => l(231, 0xE1, Some(0xE2), None, 16),
            Model::Unknown => l(16, 15, None, None, 0),
        }
    }

    /// Bytes de memoria de usuario (capacidad para NDEF).
    pub fn user_bytes(self) -> usize {
        let l = self.layout();
        (l.user.1 + 1 - l.user.0) * 4
    }

    /// `hf mfu sim -t`: 2 = Ultralight, 7 = EV1/NTAG (versión desde la memoria
    /// del emulador), 13 = UL-C, 14 = UL-AES (ayuda de `hf mfu sim` y `hf 14a sim`).
    pub fn sim_type(self) -> Option<u8> {
        Some(match self {
            Model::Ul | Model::UlNano => 2,
            Model::UlC => 13,
            Model::UlAes => 14,
            Model::UlEv1_48 | Model::UlEv1_128 | Model::Ntag210 | Model::Ntag212 | Model::Ntag213 | Model::Ntag215 | Model::Ntag216 => 7,
            _ => return None,
        })
    }

    pub fn has_pwd(self) -> bool {
        self.layout().cfg.is_some() && self != Model::UlAes
    }
}

/// Roles de página para el visor.
pub fn roles(model: Model, n: usize) -> Vec<Role> {
    let lay = model.layout();
    let mut r = vec![Role::Data; n];
    let mut set = |a: usize, b: usize, role: Role| {
        for x in r.iter_mut().take(b + 1).skip(a) {
            *x = role;
        }
    };
    set(0, 1.min(n.saturating_sub(1)), Role::Uid);
    if n > 2 {
        set(2, 2, Role::Lock);
    }
    if n > 3 {
        set(3, 3, if model == Model::Ul || model == Model::UlC || model == Model::UlNano { Role::Otp } else { Role::Cc });
    }
    if let Some(d) = lay.dyn_lock
        && d < n
    {
        set(d, d, Role::Lock);
    }
    if model == Model::UlC {
        set(0x29, 0x29, Role::Counter);
        set(0x2A, 0x2B, Role::Config);
        set(0x2C, 0x2F, Role::Key);
    } else if let Some(c) = lay.cfg {
        set(c, c + 1, Role::Config);
        if model.has_pwd() {
            set(c + 2, c + 2, Role::Password);
            set(c + 3, c + 3, Role::Password);
        }
    }
    if model == Model::Ntag203 {
        set(0x29, 0x29, Role::Counter);
    }
    r.truncate(n);
    r
}

/// Páginas bloqueadas por los bits de bloqueo estáticos (página 2, bytes 2-3) y
/// dinámicos (página de bloqueo dinámico, bytes 0-1).
pub fn locked_pages(model: Model, mem: &Mem) -> Vec<bool> {
    let n = mem.len();
    let mut out = vec![false; n];
    if let Some(Some(p2)) = mem.blocks.get(2) {
        let (b2, b3) = (p2[2], p2[3]);
        if b2 & 0x08 != 0 && n > 3 {
            out[3] = true;
        }
        for bit in 4..8 {
            if b2 & (1 << bit) != 0 && bit < n {
                out[bit] = true;
            }
        }
        for bit in 0..8 {
            if b3 & (1 << bit) != 0 && 8 + bit < n {
                out[8 + bit] = true;
            }
        }
    }
    let lay = model.layout();
    if let Some(d) = lay.dyn_lock
        && lay.dyn_granularity > 0
        && let Some(Some(p)) = mem.blocks.get(d)
    {
        let bits = (p[0] as u32) | ((p[1] as u32) << 8);
        for bit in 0..16 {
            if bits & (1 << bit) != 0 {
                let start = 16 + bit * lay.dyn_granularity;
                for pg in start..(start + lay.dyn_granularity).min(lay.user.1 + 1) {
                    if pg < n {
                        out[pg] = true;
                    }
                }
            }
        }
    }
    out
}

/// Contenedor de capacidades de tipo 2 (página 3): magia E1, versión, tamaño y acceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cc {
    pub version: (u8, u8),
    pub size: usize,
    pub read_free: bool,
    pub write_free: bool,
}

pub fn parse_cc(p3: &[u8]) -> Option<Cc> {
    if p3.len() < 4 || p3[0] != 0xE1 {
        return None;
    }
    Some(Cc { version: (p3[1] >> 4, p3[1] & 0x0F), size: p3[2] as usize * 8, read_free: p3[3] >> 4 == 0, write_free: p3[3] & 0x0F == 0 })
}

/// Configuración NTAG21x / UL EV1 (CFG0, CFG1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub auth0: u8,
    pub prot_read: bool,
    pub cfglck: bool,
    pub authlim: u8,
    pub nfc_cnt: bool,
}

pub fn parse_cfg(cfg0: &[u8], cfg1: &[u8]) -> Option<Config> {
    if cfg0.len() < 4 || cfg1.is_empty() {
        return None;
    }
    let a = cfg1[0];
    Some(Config { auth0: cfg0[3], prot_read: a & 0x80 != 0, cfglck: a & 0x40 != 0, nfc_cnt: a & 0x10 != 0, authlim: a & 0x07 })
}

/// Datos analizados de `hf mfu info`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub model: Model,
    pub type_line: String,
    pub uid: Option<String>,
    pub magic: Vec<String>,
    pub signature_ok: Option<bool>,
    pub signer: Option<String>,
    pub cc: Option<String>,
    pub lock: Option<String>,
    pub otp: Option<String>,
    pub auth0: Option<String>,
    pub prot: Option<String>,
    pub found_pwd: Option<(String, String)>,
    pub ulc_key: Option<String>,
    pub locked_hint: bool,
}

/// Resultado de la verificación de firma de originalidad (`originality.c`).
pub fn parse_signature(lines: &[String]) -> (Option<bool>, Option<String>) {
    let mut ok = None;
    let mut name = None;
    for l in lines {
        let s = strip_level(l).trim();
        if let Some(r) = s.strip_prefix("Signature verification:") {
            ok = Some(r.contains("successful"));
        }
        if let Some(r) = s.strip_prefix("IC signature public key name:") {
            name = Some(r.trim().to_string());
        }
    }
    (ok, name)
}

pub fn parse_info(lines: &[String]) -> Info {
    let mut i = Info::default();
    let mut in_pw = false;
    for raw in lines {
        let s = strip_level(raw).trim();
        if let Some(t) = s.strip_prefix("TYPE:") {
            let t = t.trim();
            i.type_line = t.to_string();
            i.model = Model::from_type(t);
            if let (Some(a), Some(b)) = (t.find(" ( "), t.rfind(" )")) {
                for m in ["Gen 1a", "Gen 1b", "Gen 2 / CUID", "USCUID-UL", "NTAG CUID", "NTAG21x"] {
                    if t[a..b].contains(m) {
                        i.magic.push(m.to_string());
                    }
                }
            }
            continue;
        }
        if s.starts_with("Known EV1/NTAG passwords") || s.contains("Known EV1/NTAG passwords") {
            in_pw = true;
        }
        if in_pw && let Some(r) = s.strip_prefix("Password...") {
            let mut it = r.split("pack...");
            let pwd = it.next().unwrap_or("").trim().to_string();
            let pack = it.next().unwrap_or("").trim().to_string();
            i.found_pwd = Some((pwd, pack));
        }
        if s.contains("Tag appears to be locked") {
            i.locked_hint = true;
        }
        if let Some((k, v)) = crate::parse::kv(s) {
            match k.as_str() {
                "UID" if i.uid.is_none() => i.uid = Some(super::hex_spaced(&super::leading_hex(&v))),
                "Lock" => i.lock = Some(v.split(" - ").next().unwrap_or("").trim().to_string()),
                "OTP" => i.otp = Some(v.split(" - ").next().unwrap_or("").trim().to_string()),
                "Capability Container" => i.cc = Some(v.trim().to_string()),
                _ => {}
            }
        }
        if s.contains("Auth0") && s.starts_with("42 / 0x2A") {
            i.auth0 = Some(s.split('|').nth(1).unwrap_or("").trim().to_string());
        }
        if s.starts_with("- ") && s.contains("access requires authentication") || s.contains("access is protected with password") {
            i.prot = Some(s.trim_start_matches("- ").to_string());
        }
        if s.starts_with("deskey") {
            i.ulc_key = Some(s.to_string());
        }
    }
    let (ok, name) = parse_signature(lines);
    i.signature_ok = ok;
    i.signer = name;
    i
}

impl Info {
    pub fn card(&self) -> Card {
        let mut c = Card { title: Some(if self.type_line.is_empty() { self.model.label().to_string() } else { self.type_line.split(" (").next().unwrap_or("").to_string() }), found: self.uid.is_some(), ..Default::default() };
        if let Some(u) = &self.uid {
            c.push(Field::hex("hf-f-uid", u.clone()));
        }
        c.push(Field::key("hf-f-model", self.model.label()));
        if self.model != Model::Unknown {
            c.push(Field::key("hf-f-user-mem", crate::tr!("hf-bytes", n = self.model.user_bytes())));
        }
        if let Some(cc) = &self.cc {
            let d = super::unhex(cc).and_then(|b| parse_cc(&b));
            let v = match d {
                Some(cc2) => crate::tr!("hf-cc-desc", hex = cc.clone(), maj = cc2.version.0 as u32, min = cc2.version.1 as u32, size = cc2.size),
                None => cc.clone(),
            };
            c.push(Field::key("hf-f-cc", v).mono());
        }
        if let Some(l) = &self.lock {
            c.push(Field::hex("hf-f-lock", l.clone()));
        }
        if let Some(o) = &self.otp {
            c.push(Field::hex("hf-f-otp", o.clone()));
        }
        if let Some(a) = &self.auth0 {
            c.push(Field::raw("AUTH0", a.clone()).mono());
        }
        if let Some(p) = &self.prot {
            c.push(Field::key("hf-f-protection", p.clone()).tone(Tone::Warn));
        }
        match self.signature_ok {
            Some(true) => c.badge("hf-sig-ok", Tone::Good),
            Some(false) => c.badge("hf-sig-bad", Tone::Bad),
            None => {}
        }
        if let Some(n) = &self.signer {
            c.push(Field::key("hf-f-signer", n.clone()));
        }
        for m in &self.magic {
            c.badge_raw(format!("magic · {m}"), Tone::Accent);
        }
        if let Some((p, k)) = &self.found_pwd {
            c.push(Field::key("hf-f-found-pwd", format!("{p} · PACK {k}")).mono().tone(Tone::Good));
        }
        if self.locked_hint {
            c.notes.push("hf-mfu-locked-hint");
        }
        if self.model == Model::UlC {
            c.notes.push("hf-ulc-keys-hidden");
        }
        c
    }
}

// ---------------------------------------------------------------------------
// Volcado (`mfu_dump_t`)
// ---------------------------------------------------------------------------

pub const HEADER: usize = 56;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dump {
    pub version: [u8; 8],
    pub tbo: [u8; 2],
    pub tbo1: u8,
    pub signature: [u8; 32],
    /// 3 contadores de 3 bytes + 1 byte de "tearing".
    pub counters: [[u8; 4]; 3],
    pub pages: Vec<Option<[u8; 4]>>,
}

impl Dump {
    pub fn new(pages: usize) -> Dump {
        Dump { version: [0; 8], tbo: [0; 2], tbo1: 0, signature: [0; 32], counters: [[0; 4]; 3], pages: vec![None; pages] }
    }

    pub fn model(&self) -> Model {
        let m = Model::from_version(&self.version);
        if m == Model::Unknown { Model::from_pages(self.pages.len()) } else { m }
    }

    pub fn uid(&self) -> String {
        match (self.pages.first().copied().flatten(), self.pages.get(1).copied().flatten()) {
            (Some(a), Some(b)) => super::hex(&[a[0], a[1], a[2], b[0], b[1], b[2], b[3]]),
            _ => String::new(),
        }
    }

    pub fn mem(&self) -> Mem {
        let mut m = Mem::new(4, self.pages.len());
        m.blocks = self.pages.iter().map(|p| p.map(|x| x.to_vec())).collect();
        let model = self.model();
        m.roles = roles(model, self.pages.len());
        m.locked = locked_pages(model, &m);
        m
    }

    /// `.bin` del cliente: cabecera de 56 bytes + páginas.
    pub fn to_bin(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(HEADER + self.pages.len() * 4);
        v.extend_from_slice(&self.version);
        v.extend_from_slice(&self.tbo);
        v.push(self.tbo1);
        v.push(self.pages.len().saturating_sub(1) as u8);
        v.extend_from_slice(&self.signature);
        for c in &self.counters {
            v.extend_from_slice(c);
        }
        for p in &self.pages {
            v.extend_from_slice(&p.unwrap_or([0; 4]));
        }
        v
    }

    pub fn from_bin(b: &[u8]) -> Result<Dump, String> {
        if b.len() < HEADER + 16 || (b.len() - HEADER) % 4 != 0 {
            return Err(crate::tr!("hf-mfu-bad-bin"));
        }
        let mut d = Dump::new((b.len() - HEADER) / 4);
        d.version.copy_from_slice(&b[0..8]);
        d.tbo.copy_from_slice(&b[8..10]);
        d.tbo1 = b[10];
        d.signature.copy_from_slice(&b[12..44]);
        for i in 0..3 {
            d.counters[i].copy_from_slice(&b[44 + i * 4..48 + i * 4]);
        }
        for (i, c) in b[HEADER..].chunks(4).enumerate() {
            d.pages[i] = Some([c[0], c[1], c[2], c[3]]);
        }
        Ok(d)
    }

    pub fn to_blocks(&self) -> super::dumpfmt::Blocks {
        let h = super::hex;
        let mut card = vec![
            ("UID".to_string(), self.uid()),
            ("Version".to_string(), h(&self.version)),
            ("TBO_0".to_string(), h(&self.tbo)),
            ("TBO_1".to_string(), h(&[self.tbo1])),
            ("Signature".to_string(), h(&self.signature)),
        ];
        for (i, c) in self.counters.iter().enumerate() {
            card.push((format!("Counter{i}"), h(&c[..3])));
            card.push((format!("Tearing{i}"), h(&c[3..])));
        }
        super::dumpfmt::Blocks { file_type: "mfu".into(), card, block_size: 4, blocks: self.pages.iter().map(|p| p.map(|x| x.to_vec())).collect() }
    }

    pub fn to_json(&self) -> String {
        self.to_blocks().to_json()
    }

    pub fn from_json(text: &str) -> Result<Dump, String> {
        let b = super::dumpfmt::Blocks::from_json(text)?;
        if b.file_type != "mfu" {
            return Err(crate::tr!("hf-json-wrong-type", t = b.file_type.clone()));
        }
        let mut d = Dump::new(b.blocks.len());
        let cp = |dst: &mut [u8], k: &str| {
            if let Some(v) = b.card_bytes(k)
                && v.len() == dst.len()
            {
                dst.copy_from_slice(&v);
            }
        };
        cp(&mut d.version, "Version");
        cp(&mut d.tbo, "TBO_0");
        let mut t1 = [0u8; 1];
        cp(&mut t1, "TBO_1");
        d.tbo1 = t1[0];
        cp(&mut d.signature, "Signature");
        for i in 0..3 {
            cp(&mut d.counters[i][..3], &format!("Counter{i}"));
            cp(&mut d.counters[i][3..], &format!("Tearing{i}"));
        }
        for (i, p) in b.blocks.iter().enumerate() {
            d.pages[i] = p.as_ref().filter(|x| x.len() == 4).map(|x| [x[0], x[1], x[2], x[3]]);
        }
        Ok(d)
    }

    /// `.eml`: una página por línea, sin cabecera.
    pub fn to_eml(&self) -> String {
        self.to_blocks().to_eml()
    }

    pub fn from_eml(text: &str) -> Result<Dump, String> {
        let b = super::dumpfmt::Blocks::from_eml(text, 4)?;
        let mut d = Dump::new(b.blocks.len());
        for (i, p) in b.blocks.iter().enumerate() {
            d.pages[i] = p.as_ref().map(|x| [x[0], x[1], x[2], x[3]]);
        }
        Ok(d)
    }

    /// Área de datos de usuario (TLV NDEF de tipo 2), desde la página 4.
    pub fn user_area(&self) -> Vec<u8> {
        let lay = self.model().layout();
        let end = lay.user.1.min(self.pages.len().saturating_sub(1));
        self.pages.iter().take(end + 1).skip(4).flat_map(|p| p.unwrap_or([0; 4])).collect()
    }

    /// Mensaje NDEF dentro del área TLV (TLV 0x03). Devuelve los bytes del mensaje.
    pub fn ndef_message(&self) -> Option<Vec<u8>> {
        ndef_from_tlv(&self.user_area())
    }

    /// Volcado desde una lectura en pantalla (`hf mfu dump` sin fichero).
    pub fn from_mem(m: &Mem) -> Dump {
        let mut d = Dump::new(m.len());
        for (i, b) in m.blocks.iter().enumerate() {
            d.pages[i] = b.as_ref().filter(|x| x.len() == 4).map(|x| [x[0], x[1], x[2], x[3]]);
        }
        d
    }
}

/// Recorre TLVs de tipo 1/2 (NFC Forum T2T §2.3): 00 NULL, 01 Lock Control,
/// 02 Memory Control, 03 NDEF, FD propietario, FE Terminator.
pub fn ndef_from_tlv(area: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0;
    while i < area.len() {
        let t = area[i];
        match t {
            0x00 => {
                i += 1;
                continue;
            }
            0xFE => return None,
            _ => {}
        }
        let (len, hdr) = match *area.get(i + 1)? {
            0xFF => (((*area.get(i + 2)? as usize) << 8) | *area.get(i + 3)? as usize, 4),
            l => (l as usize, 2),
        };
        if t == 0x03 {
            return area.get(i + hdr..i + hdr + len).map(<[u8]>::to_vec);
        }
        i += hdr + len;
    }
    None
}

/// Filas de `hf mfu pwdgen`: (algoritmo, pwd, pack).
pub fn parse_pwdgen(lines: &[String]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for l in lines {
        let s = strip_level(l).trim();
        let Some((left, pack)) = s.split_once('|') else { continue };
        let pack = pack.trim();
        let Some(dot) = left.find("..") else { continue };
        let name = left[..dot].trim();
        let pwd = left[dot..].trim_start_matches('.').trim();
        if pwd.len() == 8 && pwd.chars().all(|c| c.is_ascii_hexdigit()) && pack.len() == 4 {
            out.push((name.to_string(), pwd.to_string(), pack.to_string()));
        }
    }
    out
}

/// Derivación Amiibo (NTAG215 de Nintendo): la misma que `ul_ev1_pwdgenB`.
pub fn amiibo_pwd(uid: &[u8; 7]) -> [u8; 4] {
    [uid[1] ^ uid[3] ^ 0xAA, uid[2] ^ uid[4] ^ 0x55, uid[3] ^ uid[5] ^ 0xAA, uid[4] ^ uid[6] ^ 0x55]
}

/// Claves 3DES por defecto de UL-C, en el orden de `default_3des_keys[]` de
/// `cmdhfmfu.c` (la primera es la de fábrica "BREAKMEIFYOUCAN!").
pub const ULC_DEFAULT_KEYS: [&str; 8] = [
    "425245414B4D454946594F5543414E21",
    "00000000000000000000000000000000",
    "49454D4B41455242214E4143554F5946",
    "000102030405060708090A0B0C0D0E0F",
    "01010101010101010101010101010101",
    "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
    "00112233445566778899AABBCCDDEEFF",
    "47454D5850524553534F53414D504C45",
];

// ---------------------------------------------------------------------------
// Flipper Zero `.nfc` (Device type NTAG/Ultralight, formato de datos 2)
// ---------------------------------------------------------------------------

/// Nombre del tipo en Flipper (lib/nfc/protocols/mf_ultralight).
pub fn flipper_type(m: Model) -> &'static str {
    match m {
        Model::Ul | Model::Unknown => "Mifare Ultralight",
        Model::UlC => "Mifare Ultralight C",
        Model::UlEv1_48 => "Mifare Ultralight 11",
        Model::UlEv1_128 => "Mifare Ultralight 21",
        Model::UlAes => "Mifare Ultralight AES",
        Model::UlNano => "Mifare Ultralight Nano",
        Model::Ntag203 => "NTAG203",
        Model::Ntag210 => "NTAG210",
        Model::Ntag212 => "NTAG212",
        Model::Ntag213 => "NTAG213",
        Model::Ntag215 => "NTAG215",
        Model::Ntag216 => "NTAG216",
        Model::NtagI2c => "NTAG I2C 1K",
    }
}

fn model_from_flipper(t: &str) -> Model {
    match t {
        "Mifare Ultralight C" => Model::UlC,
        "Mifare Ultralight 11" => Model::UlEv1_48,
        "Mifare Ultralight 21" => Model::UlEv1_128,
        "Mifare Ultralight AES" => Model::UlAes,
        "NTAG203" => Model::Ntag203,
        "NTAG210" => Model::Ntag210,
        "NTAG212" => Model::Ntag212,
        "NTAG213" => Model::Ntag213,
        "NTAG215" => Model::Ntag215,
        "NTAG216" => Model::Ntag216,
        t if t.starts_with("NTAG I2C") => Model::NtagI2c,
        _ => Model::Ul,
    }
}

impl Dump {
    pub fn to_flipper(&self) -> String {
        let sp = super::hex_spaced;
        let uid = super::unhex(&self.uid()).unwrap_or_default();
        let read = self.pages.iter().take_while(|p| p.is_some()).count();
        let mut s = String::from("Filetype: Flipper NFC device\nVersion: 4\n# Device type can be ISO14443-3A, ISO14443-3B, ISO14443-4A, NTAG/Ultralight, Mifare Classic, Mifare DESFire\nDevice type: NTAG/Ultralight\n# UID is common for all formats\n");
        s += &format!("UID: {}\n# ISO14443-3A specific data\nATQA: 00 44\nSAK: 00\n# NTAG/Ultralight specific data\nData format version: 2\n", sp(&uid));
        s += &format!("NTAG/Ultralight type: {}\n", flipper_type(self.model()));
        s += &format!("Signature: {}\nMifare version: {}\n", sp(&self.signature), sp(&self.version));
        for (i, c) in self.counters.iter().enumerate() {
            s += &format!("Counter {i}: {}\nTearing {i}: {:02X}\n", u32::from_le_bytes([c[0], c[1], c[2], 0]), c[3]);
        }
        s += &format!("Pages total: {}\nPages read: {read}\n", self.pages.len());
        for (i, p) in self.pages.iter().enumerate() {
            s += &format!("Page {i}: {}\n", p.map(|x| sp(&x)).unwrap_or_else(|| "?? ?? ?? ??".into()));
        }
        s += "Failed authentication attempts: 0\n";
        s
    }

    pub fn from_flipper(text: &str) -> Result<Dump, String> {
        let mut device = String::new();
        let mut total = 0usize;
        let mut ty = String::new();
        let mut d = Dump::new(0);
        let mut pages: Vec<(usize, Option<[u8; 4]>)> = Vec::new();
        for line in text.lines() {
            let Some((k, v)) = line.split_once(':') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let bytes = || super::unhex(v).unwrap_or_default();
            match k {
                "Device type" => device = v.to_string(),
                "NTAG/Ultralight type" => ty = v.to_string(),
                "Pages total" => total = v.parse().unwrap_or(0),
                "Signature" => {
                    let b = bytes();
                    if b.len() == 32 {
                        d.signature.copy_from_slice(&b);
                    }
                }
                "Mifare version" => {
                    let b = bytes();
                    if b.len() == 8 {
                        d.version.copy_from_slice(&b);
                    }
                }
                k if k.starts_with("Counter ") => {
                    if let (Ok(i), Ok(n)) = (k[8..].parse::<usize>(), v.parse::<u32>())
                        && i < 3
                    {
                        d.counters[i][..3].copy_from_slice(&n.to_le_bytes()[..3]);
                    }
                }
                k if k.starts_with("Tearing ") => {
                    if let (Ok(i), Ok(n)) = (k[8..].parse::<usize>(), u8::from_str_radix(v, 16))
                        && i < 3
                    {
                        d.counters[i][3] = n;
                    }
                }
                k if k.starts_with("Page ") => {
                    let n: usize = k[5..].parse().map_err(|_| crate::tr!("hf-flipper-bad"))?;
                    let p = super::unhex(v).filter(|b| b.len() == 4).map(|b| [b[0], b[1], b[2], b[3]]);
                    pages.push((n, p));
                }
                _ => {}
            }
        }
        if device != "NTAG/Ultralight" {
            return Err(crate::tr!("hf-flipper-wrong", device = device));
        }
        let n = total.max(pages.iter().map(|p| p.0 + 1).max().unwrap_or(0));
        d.pages = vec![None; n];
        for (i, p) in pages {
            d.pages[i] = p;
        }
        if d.version == [0; 8] && !ty.is_empty() {
            // Sin versión, el tipo de Flipper fija el modelo por número de páginas.
            let m = model_from_flipper(&ty);
            if m.layout().pages != d.pages.len() && m.layout().pages > 0 {
                d.pages.resize(m.layout().pages, None);
            }
        }
        Ok(d)
    }
}

/// Salida de `hf mfu info` de una NTAG215 reproducida del formato del cliente
/// (cmdhfmfu.c da509461b) con UID/firma sintéticos; la usan pruebas y el modo simulado.
pub const INFO_NTAG215: &str = "[=] --- Tag Information --------------------------\n\
[+]       TYPE: NTAG 215 504bytes (NT2H1511G0DU)\n\
[+]        UID: 04 B2 A7 AA 3F 4F 80 \n\
[+]     UID[0]: 04, NXP Semiconductors Germany\n\
[+]       BCC0: 99 ( ok )\n\
[+]       BCC1: 5A ( ok )\n\
[+]       Lock: 00 00 - 0000000000000000\n\
[+]        OTP: E1 10 3E 00 - 11100001000100000011111000000000\n\
\n\
[=] --- Tag Counter\n\
[=]        [02]: 00 00 00 \n\
[=] --- Tag Signature\n\
[=]  IC signature public key name: NXP NTAG21x (2013)\n\
[=] IC signature public key value: 04494E1A386D3D3CFE3DC10E5DE68A49\n\
[=]     Elliptic curve parameters: NID_secp128r1\n\
[=]              TAG IC Signature: 1F1E2D3C4B5A69788796A5B4C3D2E1F0\n\
[+]        Signature verification: successful\n\
[=] --- Tag Version\n\
[=]        Raw bytes: 00 04 04 02 01 00 11 03 \n\
[=]        Vendor ID: 04, NXP Semiconductors Germany\n\
[=]     Product type: NTAG\n";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    // Salida real del cliente en modo offline (`hf mfu pwdgen -u 04B2A7AA3F4F80`).
    const PWDGEN: &str = include_str!("../../tests/samples/hf/mfu_pwdgen.ansi.txt");

    #[test]
    fn pwdgen_real_output() {
        let rows = parse_pwdgen(&to_plain_lines(PWDGEN));
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[1], ("Amiibo".into(), "B2CD4FEA".into(), "8080".into()));
        assert_eq!(rows[4].0, "Xiaomi purifier");
        let uid = [0x04, 0xB2, 0xA7, 0xAA, 0x3F, 0x4F, 0x80];
        assert_eq!(super::super::hex(&amiibo_pwd(&uid)), "B2CD4FEA");
    }

    // Formato de `ul_print_type`, `ulev1_print_*` y `originality_check_print` @da509461b.

    #[test]
    fn info_ntag215() {
        let i = parse_info(&INFO_NTAG215.lines().map(str::to_string).collect::<Vec<_>>());
        assert_eq!(i.model, Model::Ntag215);
        assert_eq!(i.uid.as_deref(), Some("04 B2 A7 AA 3F 4F 80"));
        assert_eq!(i.signature_ok, Some(true));
        assert_eq!(i.signer.as_deref(), Some("NXP NTAG21x (2013)"));
        assert_eq!(i.lock.as_deref(), Some("00 00"));
        assert_eq!(i.model.sim_type(), Some(7));
        assert_eq!(i.model.user_bytes(), 504);
        let c = i.card();
        assert!(c.found);
        assert_eq!(c.title.as_deref(), Some("NTAG 215 504bytes"));
    }

    #[test]
    fn info_magic_ulc() {
        let s = "[+]       TYPE: MIFARE Ultralight C (MF0ULC) ( Gen 1a )\n[+]        UID: 04 11 22 33 44 55 66\n[=] 42 / 0x2A | 30 00 00 00 Auth0 default\n";
        let i = parse_info(&s.lines().map(str::to_string).collect::<Vec<_>>());
        assert_eq!(i.model, Model::UlC);
        assert_eq!(i.magic, vec!["Gen 1a".to_string()]);
        assert_eq!(i.auth0.as_deref(), Some("30 00 00 00 Auth0 default"));
        assert_eq!(i.model.sim_type(), Some(13));
    }

    #[test]
    fn layouts_and_roles() {
        assert_eq!(Model::Ntag213.user_bytes(), 144);
        assert_eq!(Model::Ntag216.user_bytes(), 888);
        assert_eq!(Model::UlC.layout().pages, 48);
        let r = roles(Model::Ntag215, 135);
        assert_eq!(r[0], Role::Uid);
        assert_eq!(r[2], Role::Lock);
        assert_eq!(r[3], Role::Cc);
        assert_eq!(r[0x82], Role::Lock);
        assert_eq!(r[0x83], Role::Config);
        assert_eq!(r[0x85], Role::Password);
        let r = roles(Model::UlC, 48);
        assert_eq!(r[0x29], Role::Counter);
        assert_eq!(r[0x2A], Role::Config);
        assert_eq!(r[0x2F], Role::Key);
        assert_eq!(r[3], Role::Otp);
        assert_eq!(Model::from_version(&[0, 4, 4, 2, 1, 0, 0x0F, 3]), Model::Ntag213);
        assert_eq!(parse_cc(&[0xE1, 0x10, 0x3E, 0x00]), Some(Cc { version: (1, 0), size: 496, read_free: true, write_free: true }));
        let c = parse_cfg(&[0x04, 0, 0, 0x10], &[0x80, 0, 0, 0]).unwrap();
        assert_eq!(c.auth0, 0x10);
        assert!(c.prot_read && !c.cfglck);
    }

    #[test]
    fn lock_bits() {
        let mut m = Mem::new(4, 45);
        m.blocks[2] = Some(vec![0x5A, 0x48, 0b1001_0000, 0b0000_0001]);
        m.blocks[0x28] = Some(vec![0b0000_0001, 0, 0, 0xBD]);
        let l = locked_pages(Model::Ntag213, &m);
        assert!(l[4] && l[7] && l[8] && !l[5] && !l[3]);
        assert!(l[16] && l[17] && !l[18]);
    }

    fn sample_dump() -> Dump {
        let mut d = Dump::new(45);
        d.version = [0, 4, 4, 2, 1, 0, 0x0F, 3];
        d.signature[0] = 0xAB;
        d.counters[2] = [0, 0, 5, 0xBD];
        d.pages[0] = Some([0x04, 0xB2, 0xA7, 0x99]);
        d.pages[1] = Some([0xAA, 0x3F, 0x4F, 0x80]);
        d.pages[2] = Some([0x5A, 0x48, 0, 0]);
        d.pages[3] = Some([0xE1, 0x10, 0x12, 0]);
        // TLV NDEF con un registro URI "https://www." + "x.es".
        let ndef = [0x03, 0x09, 0xD1, 0x01, 0x05, 0x55, 0x02, b'x', b'.', b'e', b's', 0xFE, 0, 0];
        for (i, c) in ndef.chunks(4).enumerate() {
            let mut p = [0u8; 4];
            p[..c.len()].copy_from_slice(c);
            d.pages[4 + i] = Some(p);
        }
        for p in d.pages.iter_mut().skip(8) {
            *p = Some([0; 4]);
        }
        d
    }

    #[test]
    fn dump_round_trips() {
        let d = sample_dump();
        assert_eq!(d.model(), Model::Ntag213);
        assert_eq!(d.uid(), "04B2A7AA3F4F80");
        let bin = d.to_bin();
        assert_eq!(bin.len(), 56 + 45 * 4);
        assert_eq!(bin[11], 44);
        assert_eq!(Dump::from_bin(&bin).unwrap(), d);
        assert_eq!(Dump::from_json(&d.to_json()).unwrap(), d);
        let e = Dump::from_eml(&d.to_eml()).unwrap();
        assert_eq!(e.pages, d.pages);
        assert_eq!(d.ndef_message().unwrap(), vec![0xD1, 0x01, 0x05, 0x55, 0x02, b'x', b'.', b'e', b's']);
        let m = d.mem();
        assert_eq!(m.roles[3], Role::Cc);
        assert!(Dump::from_bin(&[0; 10]).is_err());
    }

    #[test]
    fn flipper_round_trip() {
        let mut d = Dump::new(135);
        d.version = [0x00, 0x04, 0x04, 0x02, 0x01, 0x00, 0x11, 0x03];
        for (i, p) in d.pages.iter_mut().enumerate() {
            *p = Some([i as u8, 1, 2, 3]);
        }
        d.counters[2] = [5, 0, 0, 0xBD];
        d.signature[0] = 0xAA;
        let f = d.to_flipper();
        assert!(f.contains("NTAG/Ultralight type: NTAG215"));
        assert!(f.contains("Pages total: 135"));
        assert!(f.contains("Counter 2: 5"));
        assert_eq!(Dump::from_flipper(&f).unwrap(), d);
        assert!(Dump::from_flipper("Device type: Mifare Classic").is_err());
    }
}
