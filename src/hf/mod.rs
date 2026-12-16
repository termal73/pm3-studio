//! Marco HF (13,56 MHz): registro de familias, modelo común de "ficha" y de
//! memoria por bloques, y utilidades que comparten los analizadores de cada
//! familia. Cada familia vive en su propio módulo con su modelo, su analizador
//! de la salida del cliente, sus decodificadores y sus pruebas.

pub mod actions;
pub mod apdu;
pub mod dumpfmt;
pub mod emv;
pub mod desfire;
pub mod felica;
pub mod iclass;
pub mod iso14b;
pub mod iso15;
pub mod legic;
pub mod mask;
pub mod mfc;
pub mod mfu;
pub mod mock;
pub mod ntag424;
pub mod small;

use crate::ansi::strip_level;

/// Trabajo HF en curso: familia (`hf mfu`) y paso (`info`, `dump`, …). Es lo
/// que lleva la variante `Job::HfX` para que el panel sepa qué analizar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HfJob {
    pub fam: String,
    pub step: String,
}

// ---------------------------------------------------------------------------
// Hex
// ---------------------------------------------------------------------------

/// Hex en mayúsculas sin separadores.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Valor tras la etiqueta `k` en `k....: valor` (puntos y `:` opcionales).
pub(crate) fn after_colon<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.strip_prefix(k).map(|r| r.trim_start().trim_start_matches('.').trim_start_matches(':').trim())
}

/// Valor tras la etiqueta `k` en `k.... valor`.
pub(crate) fn after_dots<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.strip_prefix(k).map(|r| r.trim_start_matches('.').trim())
}

pub fn hex_spaced(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

/// Hex con o sin espacios/dos puntos → bytes. `None` si no es hex par.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let c: String = s.chars().filter(|c| !c.is_whitespace() && *c != ':' && *c != '-').collect();
    if !c.len().is_multiple_of(2) || !c.chars().all(|x| x.is_ascii_hexdigit()) {
        return None;
    }
    (0..c.len()).step_by(2).map(|i| u8::from_str_radix(&c[i..i + 2], 16).ok()).collect()
}

/// Mensaje NDEF en la salida del cliente (`hf mfu ndefread`, `nfc … read`,
/// `hf ntag424 read`…): junta los bytes de las filas del volcado hex
/// (`  0/0x00 | 03 0F D1 … | ascii`) y los pasa por `crate::ndef::parse_any`.
/// `None` si no hay volcado o no contiene un mensaje NDEF válido.
pub fn ndef_records(lines: &[String]) -> Option<Vec<crate::ndef::Record>> {
    let mut bytes = Vec::new();
    for l in lines {
        let plain = crate::ansi::strip_level(l);
        let row = plain.split('|').find(|seg| {
            let toks: Vec<&str> = seg.split_whitespace().collect();
            !toks.is_empty() && toks.iter().all(|t| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit()))
        });
        if let Some(seg) = row {
            bytes.extend(leading_hex(seg));
        }
    }
    if bytes.is_empty() {
        return None;
    }
    crate::ndef::parse_any(&bytes).ok().filter(|r| !r.is_empty())
}

/// Bytes hex al principio de un texto (`04 A1 B2 | ...`), con espacios o seguidos.
pub fn leading_hex(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for tok in s.split_whitespace() {
        if tok.len() % 2 == 0 && !tok.is_empty() && tok.chars().all(|c| c.is_ascii_hexdigit()) {
            out.extend(unhex(tok).unwrap_or_default());
        } else {
            break;
        }
    }
    out
}

pub fn ascii(b: &[u8]) -> String {
    b.iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { '.' }).collect()
}

// ---------------------------------------------------------------------------
// Ficha analizada
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Good,
    Bad,
    Warn,
    Muted,
    Accent,
}

/// Etiqueta: clave i18n (se traduce al pintar) o texto literal del cliente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    Key(&'static str),
    Raw(String),
}

impl Label {
    pub fn text(&self) -> String {
        match self {
            Label::Key(k) => crate::tr!(k),
            Label::Raw(s) => s.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: Label,
    pub value: String,
    pub mono: bool,
    pub tone: Tone,
}

impl Field {
    pub fn key(k: &'static str, v: impl Into<String>) -> Field {
        Field { label: Label::Key(k), value: v.into(), mono: false, tone: Tone::Normal }
    }
    pub fn hex(k: &'static str, v: impl Into<String>) -> Field {
        Field { label: Label::Key(k), value: v.into(), mono: true, tone: Tone::Normal }
    }
    pub fn raw(k: impl Into<String>, v: impl Into<String>) -> Field {
        Field { label: Label::Raw(k.into()), value: v.into(), mono: false, tone: Tone::Normal }
    }
    pub fn tone(mut self, t: Tone) -> Field {
        self.tone = t;
        self
    }
    pub fn mono(mut self) -> Field {
        self.mono = true;
        self
    }
}

/// Distintivo de la ficha (tipo, nivel de seguridad, firma…).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub text: Label,
    pub tone: Tone,
}

/// Vista analizada de una orden de identificación (`info`/`reader`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub title: Option<String>,
    pub badges: Vec<Badge>,
    pub fields: Vec<Field>,
    /// Notas (claves i18n) que explican el resultado.
    pub notes: Vec<&'static str>,
    pub found: bool,
}

impl Card {
    pub fn push(&mut self, f: Field) {
        if !f.value.is_empty() {
            self.fields.push(f);
        }
    }
    pub fn badge(&mut self, k: &'static str, t: Tone) {
        self.badges.push(Badge { text: Label::Key(k), tone: t });
    }
    pub fn badge_raw(&mut self, s: impl Into<String>, t: Tone) {
        self.badges.push(Badge { text: Label::Raw(s.into()), tone: t });
    }
}

// ---------------------------------------------------------------------------
// Memoria por bloques/páginas con roles
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Role {
    Uid,
    Config,
    Key,
    Password,
    Lock,
    Otp,
    Counter,
    Cc,
    #[default]
    Data,
    System,
    Hidden,
    Signature,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Uid => "hf-role-uid",
            Role::Config => "hf-role-config",
            Role::Key => "hf-role-key",
            Role::Password => "hf-role-pwd",
            Role::Lock => "hf-role-lock",
            Role::Otp => "hf-role-otp",
            Role::Counter => "hf-role-counter",
            Role::Cc => "hf-role-cc",
            Role::Data => "hf-role-data",
            Role::System => "hf-role-system",
            Role::Hidden => "hf-role-hidden",
            Role::Signature => "hf-role-sig",
        }
    }
}

/// Memoria leída: bloques de tamaño fijo, `None` = no leído/desconocido.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mem {
    pub block_size: usize,
    pub blocks: Vec<Option<Vec<u8>>>,
    pub roles: Vec<Role>,
    pub locked: Vec<bool>,
}

impl Mem {
    pub fn new(block_size: usize, n: usize) -> Mem {
        Mem { block_size, blocks: vec![None; n], roles: vec![Role::Data; n], locked: vec![false; n] }
    }
    pub fn from_rows(block_size: usize, rows: &[(usize, Vec<u8>, bool)]) -> Mem {
        let n = rows.iter().map(|r| r.0 + 1).max().unwrap_or(0);
        let mut m = Mem::new(block_size, n);
        for (i, d, l) in rows {
            if d.len() == block_size {
                m.blocks[*i] = Some(d.clone());
                m.locked[*i] = *l;
            }
        }
        m
    }
    pub fn len(&self) -> usize {
        self.blocks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
    pub fn known(&self) -> usize {
        self.blocks.iter().filter(|b| b.is_some()).count()
    }
}

/// Tabla de bloques del cliente: `  0/0x00 | 04 A1 B2 C3 | 0 | ....` o
/// ` 12 | 00 00 00 00 | ....`. Devuelve (bloque, datos, bloqueado). La columna
/// de bloqueo se reconoce si es `0`/`1`/`L`/`-`.
pub fn parse_block_table(lines: &[String]) -> Vec<(usize, Vec<u8>, bool)> {
    let mut out = Vec::new();
    for l in lines {
        let s = strip_level(l).trim();
        let cols: Vec<&str> = s.split('|').map(str::trim).collect();
        if cols.len() < 2 {
            continue;
        }
        let num = cols[0].split('/').next().unwrap_or("").trim();
        let Ok(n) = num.parse::<usize>() else { continue };
        let data = leading_hex(cols[1]);
        if data.is_empty() || !cols[1].chars().all(|c| c.is_ascii_hexdigit() || c == ' ') {
            continue;
        }
        let lock = cols.get(2).is_some_and(|c| *c == "1" || c.eq_ignore_ascii_case("l") || c.contains("lock"));
        out.push((n, data, lock));
    }
    out
}

/// Pares `Clave..... valor` / `Clave: valor` de la salida.
pub fn kv_lines(lines: &[String]) -> Vec<(String, String)> {
    lines.iter().filter_map(|l| crate::parse::kv(strip_level(l))).filter(|(k, v)| !k.is_empty() && !v.is_empty() && k.len() < 48).collect()
}

/// UID en hex agrupado de una línea `UID: 04 A1 ...` (o seguido).
pub fn uid_from(lines: &[String]) -> Option<String> {
    for (k, v) in kv_lines(lines) {
        let kl = k.to_lowercase();
        if kl == "uid" || kl.ends_with(" uid") || kl == "csn" || kl == "idm" {
            let b = leading_hex(&v);
            if b.len() >= 4 {
                return Some(hex_spaced(&b));
            }
        }
    }
    None
}

pub fn any_line(lines: &[String], needle: &str) -> bool {
    let n = needle.to_lowercase();
    lines.iter().any(|l| l.to_lowercase().contains(&n))
}

/// Mensaje de "no hay tarjeta" en cualquiera de sus variantes.
pub fn no_tag(lines: &[String]) -> bool {
    ["no tag found", "no card", "can't select card", "timeout", "failed to select", "no tag detected", "not found", "card select failed", "iso14443-b card select failed"]
        .iter()
        .any(|n| any_line(lines, n))
        && !lines.iter().any(|l| l.to_lowercase().contains("uid"))
}

// ---------------------------------------------------------------------------
// Registro de familias
// ---------------------------------------------------------------------------

/// Panel específico que pinta cada familia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Mfc,
    Mfu,
    Desfire,
    Mfp,
    Iclass,
    Seos,
    Iso15,
    Iso14a,
    Iso14b,
    Felica,
    Legic,
    Topaz,
    St25ta,
    Cipurse,
    Fudan,
    Thinfilm,
    Texkom,
    Lto,
    Ntag424,
    Emv,
    Gallagher,
    Magic,
    Smart,
    Nfc,
    Generic,
}

/// Formato Flipper de la familia, según `documentation/file_formats/NfcFileFormats.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flipper {
    /// Flipper tiene formato de volcado completo.
    Full,
    /// Flipper solo guarda UID/información.
    InfoOnly,
    /// Flipper no admite este tipo.
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct FamilyDef {
    pub prefix: &'static str,
    /// Nombre de producto (no se traduce).
    pub label: &'static str,
    pub panel: Panel,
    pub pinned: bool,
    /// Clave i18n del panel de límites honestos.
    pub limits: Option<&'static str>,
    /// Protocolo de `trace list -t`.
    pub trace: Option<&'static str>,
    pub flipper: Flipper,
    /// ¿Lleva registro de UID por lotes? (prohibido en EMV, transporte y eMRTD).
    pub batch: bool,
    /// Palabras clave extra para el buscador de familias.
    pub search: &'static str,
}

const fn fam(prefix: &'static str, label: &'static str, panel: Panel) -> FamilyDef {
    FamilyDef { prefix, label, panel, pinned: false, limits: None, trace: None, flipper: Flipper::None, batch: true, search: "" }
}

impl FamilyDef {
    const fn pin(mut self) -> Self {
        self.pinned = true;
        self
    }
    const fn lim(mut self, k: &'static str) -> Self {
        self.limits = Some(k);
        self
    }
    const fn tr(mut self, t: &'static str) -> Self {
        self.trace = Some(t);
        self
    }
    const fn fl(mut self, f: Flipper) -> Self {
        self.flipper = f;
        self
    }
    const fn nobatch(mut self) -> Self {
        self.batch = false;
        self
    }
    const fn kw(mut self, s: &'static str) -> Self {
        self.search = s;
        self
    }
}

/// Todas las familias del marco HF. Las que no existan en el catálogo de la
/// build en uso se ocultan (ver [`available`]); las que existan en el catálogo
/// y no estén aquí las cubre la prueba de cobertura.
pub const FAMILIES: &[FamilyDef] = &[
    fam("hf mf", "MIFARE Classic", Panel::Mfc).pin().tr("mf").fl(Flipper::Full).kw("classic 1k 4k mini 2k ev1 fudan fm11rf08 autopwn"),
    fam("hf mfu", "NTAG / Ultralight", Panel::Mfu).pin().tr("14a").fl(Flipper::Full).kw("ntag213 ntag215 ntag216 ultralight ul-c amiibo ndef"),
    fam("hf iclass", "iCLASS / Picopass", Panel::Iclass).pin().lim("hf-limit-iclass").tr("iclass").fl(Flipper::Full).kw("hid picopass se sr elite"),
    fam("hf mfdes", "MIFARE DESFire", Panel::Desfire).pin().lim("hf-limit-desfire").tr("des").fl(Flipper::InfoOnly).kw("ev1 ev2 ev3 light"),
    fam("hf 15", "ISO 15693 / ICODE", Panel::Iso15).pin().tr("15").fl(Flipper::Full).kw("icode slix slix2 dna vicinity tag-it"),
    fam("magic", "Magic", Panel::Magic).pin().kw("magic gen1a gen2 cuid gen3 gen4 gtu gdm uscuid mágica magica"),
    fam("hf 14a", "ISO 14443-A", Panel::Iso14a).tr("14a").fl(Flipper::InfoOnly).kw("apdu raw 7816 fm1208 fm1216 cpu"),
    fam("hf 14b", "ISO 14443-B", Panel::Iso14b).tr("14b").kw("sri512 srix4k st25tb srt512 calypso"),
    fam("hf mfp", "MIFARE Plus", Panel::Mfp).lim("hf-limit-mfp").tr("mf").fl(Flipper::InfoOnly).kw("plus s x se ev1 ev2 aes sl1 sl3"),
    fam("hf ntag424", "NTAG 424 DNA", Panel::Ntag424).lim("hf-limit-ntag424").tr("14a").kw("sun sdm tagtamper"),
    fam("hf felica", "FeliCa", Panel::Felica).lim("hf-limit-felica").tr("felica").fl(Flipper::InfoOnly).kw("suica lite lite-s sony"),
    fam("hf legic", "LEGIC prime", Panel::Legic).lim("hf-limit-legic").tr("legic").kw("mim22 mim256 mim1024 advant"),
    fam("hf seos", "HID SEOS", Panel::Seos).lim("hf-limit-seos").tr("seos").kw("hid mobile access"),
    fam("hf topaz", "Topaz / Jewel", Panel::Topaz).tr("topaz").kw("type 1 innovision broadcom"),
    fam("hf st25ta", "ST25TA", Panel::St25ta).tr("14a").kw("type 4 st"),
    fam("hf cipurse", "CIPURSE", Panel::Cipurse).lim("hf-limit-cipurse").tr("cipurse").kw("ospt transit"),
    fam("hf fudan", "Fudan", Panel::Fudan).tr("14a").kw("fm11rf005 fm1208 fm11rf08s"),
    fam("hf thinfilm", "Thinfilm / NFC Barcode", Panel::Thinfilm).tr("thinfilm").kw("kovio barcode"),
    fam("hf texkom", "Texkom", Panel::Texkom).kw("tk13 tk15 domofon intercom"),
    fam("hf lto", "LTO-CM", Panel::Lto).tr("lto").kw("tape cartridge memory"),
    fam("emv", "EMV", Panel::Emv).lim("hf-limit-emv").tr("7816").nobatch().kw("visa mastercard bank payment pago"),
    fam("hf gallagher", "Gallagher", Panel::Gallagher).lim("hf-limit-desfire").tr("des").kw("cardax"),
    fam("hf emrtd", "eMRTD", Panel::Generic).lim("hf-limit-emrtd").tr("7816").nobatch().kw("passport pasaporte icao bac pace"),
    fam("hf aliro", "Aliro", Panel::Generic).tr("14a").kw("csa access"),
    fam("hf ksx6924", "KS X 6924 / T-money", Panel::Generic).tr("7816").nobatch().kw("tmoney korea"),
    fam("hf vas", "Apple VAS", Panel::Generic).tr("7816").nobatch().kw("wallet pass ecp"),
    fam("hf xerox", "Fuji Xerox", Panel::Generic).kw("toner"),
    fam("hf ict", "ICT", Panel::Generic).kw("protege"),
    fam("hf gst", "GST", Panel::Generic).kw("gst"),
    fam("hf calypso", "Calypso", Panel::Generic).nobatch().kw("navigo mobib lisboa"),
    fam("hf fmcos", "FMCOS (Fudan CPU)", Panel::Generic).kw("fudan cpu fm1208"),
    fam("hf epa", "nPA / ePA", Panel::Generic).nobatch().kw("german id"),
    fam("hf fido", "FIDO U2F / FIDO2", Panel::Generic).kw("webauthn"),
    fam("hf jooki", "Jooki", Panel::Generic).kw("ntag figure"),
    fam("hf saflok", "Saflok", Panel::Generic).kw("hotel dormakaba"),
    fam("hf secc", "SECC", Panel::Generic).kw("secc"),
    fam("hf tesla", "Tesla", Panel::Generic).kw("key card"),
    fam("hf waveshare", "Waveshare e-paper", Panel::Generic).kw("epaper eink"),
    fam("nfc", "NFC Forum", Panel::Nfc).kw("ndef type1 type2 type4 barcode"),
    fam("smart", "Smartcard (ISO 7816)", Panel::Smart).lim("hf-limit-smart").kw("sim sam contact"),
];

pub fn def(prefix: &str) -> Option<&'static FamilyDef> {
    FAMILIES.iter().find(|f| f.prefix == prefix)
}

/// Familias con órdenes en el catálogo (más los pseudo-paneles que se apoyan en
/// otras: "Tarjetas mágicas" depende de `hf mf`).
pub fn available(cat: &crate::commands::Catalog) -> Vec<&'static FamilyDef> {
    FAMILIES
        .iter()
        .filter(|f| {
            let p = if f.prefix == "magic" { "hf mf" } else { f.prefix };
            cat.commands.keys().any(|n| n.starts_with(&format!("{p} ")))
        })
        .collect()
}

/// Subárbol HF de una orden (`hf mf autopwn` → `hf mf`, `emv scan` → `emv`).
pub fn subtree(name: &str) -> Option<String> {
    let w: Vec<&str> = name.split_whitespace().collect();
    match w.first().copied() {
        Some("hf") if w.len() >= 3 => Some(format!("hf {}", w[1])),
        Some("emv" | "nfc" | "smart") if w.len() >= 2 => Some(w[0].to_string()),
        _ => None,
    }
}

/// Biblioteca: reconoce los volcados HF que escribe la app (JSON del
/// cliente o propio, Flipper `.nfc` que no sea MIFARE Classic, `.picopass`).
/// Devuelve (tarjeta, UID). MIFARE Classic lo sigue reconociendo `export`.
pub fn inspect_dump(data: &[u8], name: &str) -> Option<(String, Option<String>)> {
    let text = std::str::from_utf8(data).ok()?;
    if name.ends_with(".json") {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let ft = v["FileType"].as_str()?;
        let card = match ft {
            "mfu" => "NTAG / Ultralight",
            "iclass" => "iCLASS",
            "15693 v4" => "ISO 15693",
            "legic v2" => "LEGIC prime",
            "14b v2" => "ISO 14443-B (SRIX/ST25TB)",
            "topaz" => "Topaz",
            "fudan" => "Fudan",
            "lto" => "LTO-CM",
            "felica lite" => "FeliCa Lite",
            "pm3-studio emv summary" | "pm3-studio emv full" | "pm3gui emv summary" | "pm3gui emv full" => "EMV",
            desfire::REPORT_TYPE | desfire::LEGACY_REPORT_TYPE => "MIFARE DESFire",
            _ => return None,
        };
        let c = &v["Card"];
        let uid = match ft {
            desfire::REPORT_TYPE | desfire::LEGACY_REPORT_TYPE => v["info"]["uid"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| format!("{x:02X}")).collect::<String>()),
            "pm3-studio emv summary" | "pm3-studio emv full" | "pm3gui emv summary" | "pm3gui emv full" => None,
            _ => ["UID", "CSN", "IDm"].iter().find_map(|k| c[*k].as_str()).map(str::to_string),
        };
        return Some((card.to_string(), uid.filter(|u| !u.is_empty())));
    }
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|x| x.trim().to_string());
    if name.ends_with(".picopass") {
        return Some(("iCLASS (Flipper)".into(), None)); // i18n-ok: producto
    }
    if name.ends_with(".nfc") && text.starts_with("Filetype: Flipper NFC device") {
        let dev = get("Device type:")?;
        if dev == "Mifare Classic" {
            return None;
        }
        return Some((format!("{dev} (Flipper)"), get("UID:").map(|u| u.replace(' ', "")))); // i18n-ok: producto
    }
    None
}

/// Familia a la que saltar tras `hf search`, según lo que haya visto el cliente.
pub fn route_search(s: &crate::parse::hf::HfSearch, lines: &[String]) -> Option<&'static str> {
    let all = lines.join("\n").to_lowercase();
    let types = s.types.join(" ").to_lowercase();
    let valid = s.valid.join(" ").to_lowercase();
    let pick = if types.contains("desfire") || all.contains("desfire") {
        "hf mfdes"
    } else if types.contains("ntag 424") || all.contains("ntag 424") {
        "hf ntag424"
    } else if types.contains("mifare plus") && !s.is_mifare_classic_only() {
        "hf mfp"
    } else if types.contains("ultralight") || types.contains("ntag") || all.contains("mifare ultralight") {
        "hf mfu"
    } else if types.contains("st25ta") || all.contains("st25ta") {
        "hf st25ta"
    } else if all.contains("fm11rf005") || (valid.contains("14443-a") && all.contains("fudan") && !s.is_mifare_classic()) {
        "hf fudan"
    } else if s.is_mifare_classic() {
        "hf mf"
    } else if valid.contains("iclass") || all.contains("picopass") {
        "hf iclass"
    } else if valid.contains("15693") {
        "hf 15"
    } else if valid.contains("legic") {
        "hf legic"
    } else if valid.contains("felica") {
        "hf felica"
    } else if valid.contains("topaz") {
        "hf topaz"
    } else if valid.contains("lto") {
        "hf lto"
    } else if valid.contains("texkom") {
        "hf texkom"
    } else if valid.contains("xerox") {
        "hf xerox"
    } else if valid.contains("14443-b") {
        "hf 14b"
    } else if all.contains("seos") {
        "hf seos"
    } else if all.contains("emv") || all.contains("payment") {
        "emv"
    } else if valid.contains("14443-a") || s.uid.is_some() {
        "hf 14a"
    } else {
        return None;
    };
    Some(pick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndef_records_from_client_hexdump() {
        // TLV NDEF con un registro URI "https://www." + "x.es", como lo vuelca el cliente.
        let lines: Vec<String> = ["[=] --- NDEF raw", "[=]   0/0x00 | 03 09 D1 01 05 55 02 78 | .....U.x", "[=]   8/0x08 | 2E 65 73 FE | .es.", "[=] --- NDEF parsing"].iter().map(|s| s.to_string()).collect();
        let r = ndef_records(&lines).expect("ndef");
        assert_eq!(r.len(), 1);
        assert!(matches!(r[0].decode(), crate::ndef::Decoded::Uri(ref u) if u == "https://www.x.es"), "{:?}", r[0].decode());
        assert!(ndef_records(&["[+] UID: 04 A1 B2".to_string()]).is_none());
    }
    use crate::commands::Catalog;

    /// Cada subárbol `hf *` (y `emv`, `nfc`, `smart`) del catálogo tiene entrada
    /// en el marco, y cada familia con `info`/`reader` tiene un panel.
    #[test]
    fn library_inspect() {
        let j = super::iso14b::SrDump { chip: None, blocks: vec![vec![1, 2, 3, 4]; 16], system: vec![0; 4] }.to_json();
        assert_eq!(inspect_dump(j.as_bytes(), "x.json").map(|x| x.0), Some("ISO 14443-B (SRIX/ST25TB)".to_string()));
        assert_eq!(inspect_dump(b"Filetype: Flipper NFC device\nDevice type: Mifare Classic\n", "a.nfc"), None);
        assert_eq!(inspect_dump(b"Filetype: Flipper NFC device\nDevice type: FeliCa\nUID: 01 02\n", "a.nfc"), Some(("FeliCa (Flipper)".into(), Some("0102".into()))));
        assert_eq!(inspect_dump(br#"{"FileType":"mfc v2"}"#, "m.json"), None);
    }

    #[test]
    fn every_hf_subtree_has_a_family() {
        let cat = Catalog::bundled();
        let mut missing = Vec::new();
        for name in cat.commands.keys() {
            if let Some(p) = subtree(name)
                && def(&p).is_none()
                && !missing.contains(&p)
            {
                missing.push(p);
            }
        }
        assert!(missing.is_empty(), "subárboles HF sin familia: {missing:?}");
        let with_info: Vec<String> = cat.commands.keys().filter(|n| n.ends_with(" info") || n.ends_with(" reader")).filter_map(|n| subtree(n)).collect();
        for p in with_info {
            assert!(available(&cat).iter().any(|f| f.prefix == p), "{p}");
        }
        // Los fijados que pide R-20.
        let pinned: Vec<&str> = FAMILIES.iter().filter(|f| f.pinned).map(|f| f.prefix).collect();
        assert_eq!(pinned, vec!["hf mf", "hf mfu", "hf iclass", "hf mfdes", "hf 15", "magic"]);
        // Ningún prefijo repetido.
        let mut p: Vec<&str> = FAMILIES.iter().map(|f| f.prefix).collect();
        p.sort();
        p.dedup();
        assert_eq!(p.len(), FAMILIES.len());
        // EMV, eMRTD y transporte nunca tienen lotes.
        for f in ["emv", "hf emrtd", "hf calypso", "hf ksx6924"] {
            assert!(!def(f).unwrap().batch, "{f}");
        }
    }

    #[test]
    fn hex_helpers() {
        assert_eq!(unhex("04 a1:B2"), Some(vec![4, 0xA1, 0xB2]));
        assert_eq!(unhex("0"), None);
        assert_eq!(leading_hex("04 A1 B2 C3 | 0 | ...."), vec![4, 0xA1, 0xB2, 0xC3]);
        assert_eq!(leading_hex("04A1B2C3 rest"), vec![4, 0xA1, 0xB2, 0xC3]);
        assert_eq!(ascii(b"Ab\x00"), "Ab.");
    }

    // Formato de la tabla de `hf mfu dump` / `hf 15 dump` (cmdhfmfu.c, cmdhf15.c @da509461b).
    #[test]
    fn block_table() {
        let l: Vec<String> = [
            "[=] block#   | data        |lck| ascii",
            "[=] ---------+-------------+---+------",
            "[=]   0/0x00 | 04 51 7C A1 | 0 | .Q|.",
            "[=]   2/0x02 | 42 48 0F E0 | 1 | BH..",
            "[=]  12/0x0C | 03 00 FE 00 |   | ....",
            "[=] ----------------------------------",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let rows = parse_block_table(&l);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1], (2, vec![0x42, 0x48, 0x0F, 0xE0], true));
        let m = Mem::from_rows(4, &rows);
        assert_eq!(m.len(), 13);
        assert_eq!(m.known(), 3);
        assert!(m.locked[2]);
    }

    #[test]
    fn routing() {
        let s = crate::parse::hf::HfSearch { uid: Some("04 11".into()), types: vec!["NTAG 215".into()], valid: vec!["ISO 14443-A tag".into()], ..Default::default() };
        assert_eq!(route_search(&s, &[]), Some("hf mfu"));
        let s = crate::parse::hf::HfSearch { valid: vec!["ISO 15693 tag".into()], ..Default::default() };
        assert_eq!(route_search(&s, &[]), Some("hf 15"));
        let s = crate::parse::hf::HfSearch { sak: Some("08".into()), uid: Some("01".into()), ..Default::default() };
        assert_eq!(route_search(&s, &[]), Some("hf mf"));
    }
}
