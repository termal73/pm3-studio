//! Marco de credenciales LF: una definición por protocolo (campos, lectura de
//! la salida del cliente, codificador validado, formato impreso y Flipper).
//! Las órdenes salen de `commands.json`; aquí solo está el conocimiento del
//! protocolo, portado del cliente RRG (da509461b) y comprobado con sus vectores.

pub mod bits;
pub mod em;
pub mod fdxb;
pub mod hitag;
pub mod mock;
pub mod t55xx;
pub mod wiegand;

pub mod awid;
pub mod cotag;
pub mod destron;
pub mod gallagher;
pub mod gproxii;
pub mod hid;
pub mod idteck;
pub mod indala;
pub mod io;
pub mod jablotron;
pub mod keri;
pub mod motorola;
pub mod nedap;
pub mod nexwatch;
pub mod noralsy;
pub mod pac;
pub mod paradox;
pub mod presco;
pub mod pyramid;
pub mod securakey;
pub mod ti;
pub mod trovan;
pub mod viking;
pub mod visa2000;

use std::collections::BTreeMap;

/// Valores del codificador, por identificador de campo.
pub type Values = BTreeMap<String, String>;

/// Para qué se lanzó una orden LF (variante `Job::LfX` de la interfaz).
#[derive(Clone, Debug, PartialEq)]
pub enum LfJob {
    /// `lf t55xx detect` / `lf em 4x05 info` antes de clonar.
    CloneDetect { prefix: String },
    /// Lectura tras clonar: compara con lo que se quería escribir.
    Verify { prefix: String, expected: Values },
    /// Lectura repetida del modo lote.
    Batch { prefix: String },
    /// Cualquier orden lanzada desde un panel: la salida queda en el panel `owner`.
    Cmd { owner: String, name: String },
    /// Lectura de comprobación tras una escritura (`expected`: dato que debe aparecer).
    Readback { owner: String, name: String, expected: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Decimal en `[min, max]`.
    Dec(u64, u64),
    /// Hex de entre `min` y `max` bytes.
    Hex(usize, usize),
    /// Una opción de la lista (el valor es el texto de la opción).
    Choice(&'static [&'static str]),
    /// Casilla (`"1"` marcada).
    Flag,
    /// Texto libre de longitud exacta (0 = cualquiera).
    Text(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub id: &'static str,
    /// Clave i18n de la etiqueta.
    pub label: &'static str,
    pub kind: FieldKind,
    /// Opción del cliente (`--fc`); vacía si no se pasa tal cual.
    pub flag: &'static str,
    pub default: &'static str,
}

impl Field {
    pub const fn new(id: &'static str, label: &'static str, kind: FieldKind, flag: &'static str, default: &'static str) -> Field {
        Field { id, label, kind, flag, default }
    }

    /// Valida un valor; `Ok(normalizado)`.
    pub fn check(&self, v: &str) -> Result<String, String> {
        let v = v.trim();
        match self.kind {
            FieldKind::Dec(min, max) => {
                let n: u64 = v.parse().map_err(|_| crate::tr!("lf-err-number"))?;
                if n < min || n > max {
                    return Err(crate::tr!("lf-err-range", min = min.to_string(), max = max.to_string()));
                }
                Ok(n.to_string())
            }
            FieldKind::Hex(min, max) => {
                let b = bits::parse_hex(v).ok_or_else(|| crate::tr!("lf-err-hex"))?;
                if b.len() < min || b.len() > max {
                    return Err(if min == max { crate::tr!("lf-err-bytes", n = min.to_string()) } else { crate::tr!("lf-err-bytes-range", min = min.to_string(), max = max.to_string()) });
                }
                Ok(bits::hex(&b))
            }
            FieldKind::Choice(opts) => opts.iter().find(|o| o.eq_ignore_ascii_case(v)).map(|o| o.to_string()).ok_or_else(|| crate::tr!("lf-err-choice")),
            FieldKind::Flag => Ok(if v == "1" || v == "true" { "1".into() } else { "0".into() }),
            FieldKind::Text(n) => {
                if n > 0 && v.chars().count() != n {
                    return Err(crate::tr!("lf-err-len", n = n.to_string()));
                }
                Ok(v.to_string())
            }
        }
    }
}

/// Resultado del codificador.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Encoded {
    /// Datos tal como el cliente imprime `Raw:` (hex en mayúsculas).
    pub raw: String,
    /// Bloques de datos del T5577 (sin el bloque 0).
    pub blocks: Vec<u32>,
    /// Interpretaciones impresas (etiqueta i18n, valor).
    pub printed: Vec<(String, String)>,
}

/// Lectura decodificada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decoded {
    /// Identificador corto (para lotes y para comparar tras clonar).
    pub id: String,
    /// (etiqueta i18n o texto, valor).
    pub fields: Vec<(String, String)>,
    pub raw: Option<String>,
    /// Comprobaciones (paridad, CRC…): (etiqueta i18n, ok).
    pub checks: Vec<(String, bool)>,
    /// Valores para el codificador (rellenar "clonar esta").
    pub values: Values,
    pub printed: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modulation {
    Ask,
    Fsk,
    Psk,
    Biphase,
    Nrz,
    Hdx,
    Other,
}

/// Un protocolo LF. Lo que no se implementa tiene un valor por defecto
/// honesto (sin Flipper, sin codificador…).
pub trait LfProtocol: Sync {
    /// Prefijo de órdenes (`lf awid`).
    fn prefix(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Otros nombres para la búsqueda (p. ej. "Guardall").
    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }
    /// Clave i18n de la descripción.
    fn desc(&self) -> &'static str;
    fn modulation(&self) -> Modulation;
    fn freq_khz(&self) -> u32 {
        125
    }
    /// Campos del codificador (vacío = sin codificador).
    fn fields(&self) -> &'static [Field] {
        &[]
    }
    fn encode(&self, _v: &Values) -> Result<Encoded, String> {
        Err(crate::tr!("lf-no-encoder"))
    }
    /// Lee la salida de `reader`/`demod`/`lf search`.
    fn parse(&self, lines: &[String]) -> Option<Decoded>;
    /// Argumentos de `clone`/`sim` para unos valores ya validados.
    fn args(&self, v: &Values) -> String {
        default_args(self.fields(), v)
    }
    /// Tipo de clave del `.rfid` de Flipper, si lo admite.
    fn flipper(&self) -> Option<&'static str> {
        None
    }
    fn to_flipper(&self, _v: &Values) -> Option<Vec<u8>> {
        None
    }
    fn values_from_flipper(&self, _data: &[u8]) -> Option<Values> {
        None
    }
    /// Tipo de `.rfid` para unos valores concretos (HID y EM tienen varios).
    fn flipper_type(&self, _v: &Values) -> Option<&'static str> {
        self.flipper()
    }
    /// Importa un `.rfid` sabiendo su tipo.
    fn values_from_flipper_typed(&self, _key_type: &str, data: &[u8]) -> Option<Values> {
        self.values_from_flipper(data)
    }
    /// Argumentos de `sim` (por defecto, los de `clone`).
    fn sim_args(&self, v: &Values) -> String {
        self.args(v)
    }
    /// Reconoce los bloques de datos de un T5577 (sin el bloque 0).
    fn values_from_blocks(&self, _blocks: &[u32]) -> Option<Values> {
        None
    }
    /// Claves i18n de notas y límites propios.
    fn notes(&self) -> &'static [&'static str] {
        &[]
    }
}

/// Construye `--flag valor` para cada campo con opción.
pub fn default_args(fields: &[Field], v: &Values) -> String {
    let mut out = Vec::new();
    for f in fields.iter().filter(|f| !f.flag.is_empty()) {
        let Some(val) = v.get(f.id) else { continue };
        match f.kind {
            FieldKind::Flag => {
                if val == "1" {
                    out.push(f.flag.to_string());
                }
            }
            _ if val.is_empty() => {}
            _ => out.push(format!("{} {}", f.flag, val)),
        }
    }
    out.join(" ")
}

/// Valida todos los campos; usa el valor por defecto si falta.
pub fn validate(fields: &[Field], v: &Values) -> Result<Values, Vec<(String, String)>> {
    let mut out = Values::new();
    let mut errs = Vec::new();
    for f in fields {
        let raw = v.get(f.id).map(String::as_str).unwrap_or(f.default);
        match f.check(raw) {
            Ok(x) => {
                out.insert(f.id.to_string(), x);
            }
            Err(e) => errs.push((f.id.to_string(), e)),
        }
    }
    if errs.is_empty() { Ok(out) } else { Err(errs) }
}

pub fn vals(pairs: &[(&str, String)]) -> Values {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

pub fn num(v: &Values, k: &str) -> u64 {
    v.get(k).and_then(|x| x.parse().ok()).unwrap_or(0)
}

pub fn hexv(v: &Values, k: &str) -> Vec<u8> {
    v.get(k).and_then(|x| bits::parse_hex(x)).unwrap_or_default()
}

/// 32 bits por bloque desde un bit array (relleno con ceros).
pub fn blocks_of(b: &[u8]) -> Vec<u32> {
    b.chunks(32).map(|c| (bits::to_num(c) << (32 - c.len())) as u32).collect()
}

pub fn blocks_hex(b: &[u32]) -> String {
    b.iter().map(|x| format!("{x:08X}")).collect()
}

/// Bits de unos bloques.
pub fn bits_of_blocks(b: &[u32]) -> Vec<u8> {
    b.iter().flat_map(|x| bits::num_bits(*x as u64, 32)).collect()
}

// --- Ayudas para leer la salida del cliente ---

/// Primera línea que contiene `needle`.
pub fn line_with<'a>(lines: &'a [String], needle: &str) -> Option<&'a str> {
    lines.iter().map(String::as_str).find(|l| l.contains(needle))
}

/// Token que sigue a `key` en la línea (sin comas ni paréntesis).
pub fn after(line: &str, key: &str) -> Option<String> {
    let i = line.find(key)? + key.len();
    let t = line[i..].trim_start_matches([' ', '.']).split([' ', ',']).next()?.trim();
    if t.is_empty() { None } else { Some(t.trim_matches(['(', ')']).to_string()) }
}

/// Número decimal después de `key`.
pub fn after_num(line: &str, key: &str) -> Option<u64> {
    after(line, key)?.parse().ok()
}

/// `( ok )` / `( fail )` en la línea.
pub fn status_ok(line: &str) -> Option<bool> {
    let l = line.to_lowercase();
    if l.contains("( ok )") || l.contains("(ok)") {
        Some(true)
    } else if l.contains("fail") {
        Some(false)
    } else {
        None
    }
}

/// Registro de protocolos con panel destacado.
pub fn all() -> &'static [&'static dyn LfProtocol] {
    &[
        &hid::Hid,
        &em::Em410x,
        &indala::Indala,
        &awid::Awid,
        &fdxb::Fdxb,
        &io::Io,
        &paradox::Paradox,
        &viking::Viking,
        &pyramid::Pyramid,
        &keri::Keri,
        &gallagher::Gallagher,
        &nexwatch::NexWatch,
        &pac::Pac,
        &securakey::Securakey,
        &noralsy::Noralsy,
        &jablotron::Jablotron,
        &presco::Presco,
        &gproxii::GProxII,
        &visa2000::Visa2000,
        &motorola::Motorola,
        &cotag::Cotag,
        &destron::Destron,
        &idteck::Idteck,
        &nedap::Nedap,
        &ti::Ti,
        &trovan::Trovan,
    ]
}

pub fn by_prefix(prefix: &str) -> Option<&'static dyn LfProtocol> {
    all().iter().copied().find(|p| p.prefix() == prefix)
}

pub fn by_flipper(key_type: &str) -> Option<&'static dyn LfProtocol> {
    let canon = crate::flipper::rfid::canonical(key_type).unwrap_or(key_type);
    match canon {
        "H10301" | "HIDProx" | "HIDExt" => Some(&hid::Hid),
        "EM4100" | "EM4100/32" | "EM4100/16" | "Electra" => Some(&em::Em410x),
        "Indala26" | "Indala224" => Some(&indala::Indala),
        "Pyramid" | "PyramidExt" => Some(&pyramid::Pyramid),
        "FDX-A" => Some(&destron::Destron),
        _ => all().iter().copied().find(|p| p.flipper() == Some(canon)),
    }
}

/// Protocolos que el cliente de esta build no tiene (`lf zx`…): se muestran
/// como "No disponible en esta build".
pub const ABSENT: &[(&str, &str, &str)] = &[("lf zx", "ZX8211", "lf-desc-zx8211")];

/// Primer protocolo que reconoce una salida (`lf search`, `reader`).
pub fn identify(lines: &[String]) -> Option<(&'static dyn LfProtocol, Decoded)> {
    all().iter().copied().find_map(|p| p.parse(lines).map(|d| (p, d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Los nombres de `Key type` son los del firmware oficial de Flipper.
    #[test]
    fn flipper_names_are_official() {
        for p in all() {
            if let Some(n) = p.flipper() {
                assert!(crate::flipper::rfid::canonical(n) == Some(n), "{}: {n}", p.prefix());
                assert!(by_flipper(n).is_some_and(|q| q.prefix() == p.prefix()), "{n}");
            }
        }
    }
    use crate::commands::Catalog;

    /// Cobertura: todo subárbol LF con `reader`/`demod`/`detect`/`info` tiene
    /// panel destacado, panel de chip propio o está documentado como ausente.
    #[test]
    fn every_lf_protocol_has_a_featured_panel() {
        let cat = Catalog::bundled();
        let chips = ["lf t55xx", "lf em 4x05", "lf em 4x50", "lf em 4x70", "lf hitag", "lf hitag hts", "lf hitag htu", "lf pcf7931"];
        let mut prefixes: Vec<String> = cat
            .commands
            .keys()
            .filter(|n| n.starts_with("lf ") && [" reader", " demod", " detect", " info", " clone", " sim"].iter().any(|s| n.ends_with(s)))
            .filter_map(|n| n.rsplit_once(' ').map(|(p, _)| p.to_string()))
            .filter(|p| p != "lf")
            .collect();
        prefixes.dedup();
        for p in &prefixes {
            assert!(by_prefix(p).is_some() || chips.contains(&p.as_str()), "{p} sin panel");
        }
        for p in all() {
            let has = cat.commands.keys().any(|n| n.starts_with(&format!("{} ", p.prefix())));
            assert!(has, "{} no existe en commands.json", p.prefix());
        }
        for (p, _, _) in ABSENT {
            assert!(!cat.commands.keys().any(|n| n.starts_with(&format!("{p} "))), "{p} ya existe: hazle panel");
        }
    }

    /// Las opciones de `clone`/`sim` que generan los codificadores existen en
    /// commands.json.
    #[test]
    fn encoder_flags_exist_in_catalog() {
        let cat = Catalog::bundled();
        for p in all() {
            for sub in ["clone", "sim"] {
                let Some(cmd) = cat.get(&format!("{} {sub}", p.prefix())) else { continue };
                for f in p.fields().iter().filter(|f| !f.flag.is_empty()) {
                    let ok = cmd.options.iter().any(|o| o.long.as_deref() == Some(f.flag) || o.short.as_deref() == Some(f.flag));
                    // `sim` de algunos protocolos tiene menos opciones: se avisa en la UI.
                    if sub == "clone" {
                        assert!(ok, "{} {sub} {}", p.prefix(), f.flag);
                    }
                }
            }
        }
    }

    #[test]
    fn field_validation() {
        let f = Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 255), "--fc", "0");
        assert_eq!(f.check(" 12 ").unwrap(), "12");
        assert!(f.check("256").is_err());
        let h = Field::new("id", "lf-f-id", FieldKind::Hex(5, 5), "--id", "");
        assert_eq!(h.check("0f 03 68 56 8b").unwrap(), "0F0368568B");
        assert!(h.check("0F03").is_err());
        assert_eq!(default_args(&[f, h], &vals(&[("fc", "1".into()), ("id", "AA".into())])), "--fc 1 --id AA");
        assert_eq!(after("AWID - len: 26 FC: 224 Card: 1337 - Wiegand", "FC:"), Some("224".into()));
    }
}
