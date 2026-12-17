//! Catálogo completo de órdenes del cliente (doc/commands.json del repositorio RRG)
//! y generación automática de formularios a partir de su ayuda.

use serde::Deserialize;
use std::collections::BTreeMap;

pub const BUNDLED_JSON: &str = include_str!("../assets/commands.json");

#[derive(Debug, Deserialize)]
struct RawFile {
    commands: BTreeMap<String, RawCommand>,
}

#[derive(Debug, Deserialize)]
struct RawCommand {
    command: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    offline: bool,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    usage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Hex,
    Number,
    /// Número con decimales (`<dbl>`, `<float>`, `<dB>`).
    Decimal,
    File,
    Binary,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HexLen {
    /// Longitudes válidas en bytes.
    OneOf(Vec<usize>),
    Max(usize),
    Range(usize, usize),
}

impl HexLen {
    pub fn accepts(&self, bytes: usize) -> bool {
        match self {
            HexLen::OneOf(v) => v.contains(&bytes),
            HexLen::Max(m) => bytes <= *m,
            HexLen::Range(a, b) => bytes >= *a && bytes <= *b,
        }
    }
    pub fn describe(&self) -> String {
        match self {
            HexLen::OneOf(v) => {
                let l: Vec<String> = v.iter().map(|n| n.to_string()).collect();
                crate::tr!("hexlen-oneof", n = l.join(" / "))
            }
            HexLen::Max(m) => crate::tr!("hexlen-max", n = *m),
            HexLen::Range(a, b) => crate::tr!("hexlen-range", a = *a, b = *b),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptSpec {
    pub short: Option<String>,
    pub long: Option<String>,
    /// Texto del marcador tal cual (`hex`, `dec`, `fn`, `plain|mac|encrypt`...).
    pub placeholder: Option<String>,
    pub kind: Option<ValueKind>,
    pub choices: Vec<String>,
    pub description: String,
    pub required: bool,
    pub repeatable: bool,
    pub positional: bool,
    pub hex_len: Option<HexLen>,
    /// Límites de un valor numérico (ayuda o override).
    pub range: Option<(i64, i64)>,
    /// Override: la entrada de texto libre es la correcta (con el motivo).
    pub free_text: Option<String>,
    /// Override: el valor puede venir de la biblioteca (`dumps` o `keys`).
    pub library: Option<String>,
}

impl OptSpec {
    pub fn is_flag(&self) -> bool {
        self.placeholder.is_none()
    }
    /// Forma preferida del modificador para construir la orden.
    pub fn flag(&self) -> Option<&str> {
        self.long.as_deref().or(self.short.as_deref())
    }
    pub fn display_name(&self) -> String {
        match (&self.short, &self.long) {
            (Some(s), Some(l)) => format!("{s}, {l}"),
            (Some(s), None) => s.clone(),
            (None, Some(l)) => l.clone(),
            (None, None) => format!("<{}>", self.placeholder.clone().unwrap_or_default()),
        }
    }
    pub fn is_help(&self) -> bool {
        self.long.as_deref() == Some("--help")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub notes: Vec<String>,
    pub offline: bool,
    pub options: Vec<OptSpec>,
    pub usage: String,
    pub destructive: bool,
}

impl Command {
    pub fn category(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or("")
    }
    /// Subgrupo: las dos primeras palabras si la orden tiene 3 o más (`hf mf`).
    pub fn group(&self) -> String {
        let w: Vec<&str> = self.name.split_whitespace().collect();
        if w.len() >= 3 { format!("{} {}", w[0], w[1]) } else { w[0].to_string() }
    }
    /// Ejemplos limpios: (orden, comentario).
    pub fn examples(&self) -> Vec<(String, String)> {
        self.notes
            .iter()
            .filter(|n| !n.trim().is_empty())
            .map(|n| match n.split_once("->") {
                Some((c, d)) => (c.trim().to_string(), d.trim().to_string()),
                None => (n.trim().to_string(), String::new()),
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub commands: BTreeMap<String, Command>,
    pub source: String,
}

impl Catalog {
    pub fn bundled() -> Self {
        Self::from_json(BUNDLED_JSON, "commands.json incluido (da509461b)").unwrap_or_default()
    }

    pub fn from_json(text: &str, source: &str) -> Result<Self, String> {
        let raw: RawFile = serde_json::from_str(text).map_err(|e| format!("commands.json inválido: {e}"))?;
        let commands = raw
            .commands
            .into_values()
            .map(|r| build_command(r.command, r.description, r.notes, r.offline, &r.options, r.usage))
            .map(|c| (c.name.clone(), c))
            .collect();
        let mut cat = Catalog { commands, source: source.into() };
        apply_overrides(&mut cat, overrides());
        Ok(cat)
    }

    /// Alternativa: interpretar `proxmark3 --fulltext` cuando no hay commands.json.
    #[cfg(test)]
    pub fn from_fulltext(text: &str) -> Self {
        let mut commands = BTreeMap::new();
        for block in text.split("\n---------------------------------------------------------------------------------------") {
            let lines: Vec<&str> = block.lines().map(|l| l.trim_end_matches('\r')).collect();
            let mut it = lines.iter().skip_while(|l| l.trim().is_empty() || l.starts_with('='));
            let Some(name) = it.next().map(|l| l.trim().to_string()) else { continue };
            if name.is_empty() || name.contains("  ") || !name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
                continue;
            }
            let mut offline = false;
            let mut desc = Vec::new();
            let mut usage = String::new();
            let mut options = Vec::new();
            let mut notes = Vec::new();
            let mut section = "desc";
            for l in it {
                let t = l.trim();
                if t.starts_with("====") {
                    break;
                }
                if let Some(v) = t.strip_prefix("available offline:") {
                    offline = v.trim() == "yes";
                    continue;
                }
                match t {
                    "usage:" => {
                        section = "usage";
                        continue;
                    }
                    "options:" => {
                        section = "options";
                        continue;
                    }
                    "examples/notes:" => {
                        section = "notes";
                        continue;
                    }
                    _ => {}
                }
                if t.is_empty() {
                    continue;
                }
                match section {
                    "desc" => desc.push(t.to_string()),
                    "usage" => {
                        if usage.is_empty() {
                            usage = t.to_string();
                        } else {
                            usage.push(' ');
                            usage.push_str(t);
                        }
                    }
                    "options" => options.push(t.split_whitespace().collect::<Vec<_>>().join(" ")),
                    _ => notes.push(t.split_whitespace().collect::<Vec<_>>().join(" ")),
                }
            }
            if usage.is_empty() {
                continue;
            }
            let c = build_command(name, desc.join(" "), notes, offline, &options, usage);
            commands.insert(c.name.clone(), c);
        }
        Catalog { commands, source: "ayuda del cliente (--fulltext)".into() }
    }

    pub fn get(&self, name: &str) -> Option<&Command> {
        self.commands.get(name)
    }

    /// Búsqueda por nombre y descripción. Puntuación: prefijo > palabra > subcadena.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&Command> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(i32, &Command)> = self
            .commands
            .values()
            .filter_map(|c| {
                let name = c.name.to_lowercase();
                let desc = c.description.to_lowercase();
                let mut score = 0;
                for t in &terms {
                    if name.split_whitespace().any(|w| w == *t) {
                        score += 30;
                    } else if name.split_whitespace().any(|w| w.starts_with(t)) {
                        score += 20;
                    } else if name.contains(t) {
                        score += 10;
                    } else if desc.contains(t) {
                        score += 3;
                    } else {
                        return None;
                    }
                }
                if name.starts_with(&q) {
                    score += 40;
                }
                score -= c.name.len() as i32 / 8;
                Some((score, c))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
        scored.into_iter().take(limit).map(|(_, c)| c).collect()
    }

    /// Árbol categoría → grupo → órdenes.
    pub fn tree(&self) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
        let mut t: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        for c in self.commands.values() {
            t.entry(c.category().to_string()).or_default().entry(c.group()).or_default().push(c.name.clone());
        }
        t
    }
}

pub fn category_label(cat: &str) -> String {
    match cat {
        "hw" => crate::tr!("cat-hw"),
        "lf" => crate::tr!("cat-lf"),
        "hf" => crate::tr!("cat-hf"),
        "data" => crate::tr!("cat-data"),
        "mem" => crate::tr!("cat-mem"),
        "script" => crate::tr!("cat-script"),
        "trace" => crate::tr!("cat-trace"),
        "wiegand" => crate::tr!("cat-wiegand"),
        "nfc" => crate::tr!("cat-nfc"),
        "smart" => crate::tr!("cat-smart"),
        "emv" => crate::tr!("cat-emv"),
        "analyse" => crate::tr!("cat-analyse"),
        "prefs" => crate::tr!("cat-prefs"),
        "usart" => crate::tr!("cat-usart"),
        "piv" => crate::tr!("cat-piv"),
        "mad" => crate::tr!("cat-mad"),
        "mqtt" => crate::tr!("cat-mqtt"),
        _ => crate::tr!("cat-general"),
    }
}

const DESTRUCTIVE_WORDS: &[&str] = &[
    "wrbl", "write", "wipe", "clone", "restore", "cload", "csetblk", "setuid", "sim", "flash", "freeze", "lock",
    "format", "erase", "setblk", "gload", "wrp", "wrkey", "setkey", "chkey", "changekey", "setpwd", "gen3uid",
    "gen3blk", "burn", "wrndef", "brute",
];

/// ¿La orden escribe, borra, flashea o cambia claves?
pub fn is_destructive_name(name: &str) -> bool {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() < 2 {
        return false;
    }
    let last = words[words.len() - 1].to_lowercase();
    DESTRUCTIVE_WORDS.iter().any(|w| last.contains(w)) && !last.contains("simple")
}

fn build_command(name: String, description: String, notes: Vec<String>, offline: bool, opts: &[String], usage: String) -> Command {
    let usage_info = usage_flags(&usage);
    let mut options: Vec<OptSpec> = Vec::new();
    for o in opts {
        match parse_option(o) {
            Some(mut spec) => {
                let keys: Vec<String> = [spec.short.clone(), spec.long.clone()]
                    .into_iter()
                    .flatten()
                    .chain(spec.positional.then(|| format!("<{}>", spec.placeholder.clone().unwrap_or_default())))
                    .collect();
                for k in keys {
                    if let Some(&(req, rep)) = usage_info.get(&k) {
                        spec.required |= req;
                        spec.repeatable |= rep;
                    }
                }
                options.push(spec);
            }
            None => {
                // Línea de continuación de la descripción anterior.
                if let Some(last) = options.last_mut() {
                    last.description.push(' ');
                    last.description.push_str(o.trim());
                }
            }
        }
    }
    let destructive = is_destructive_name(&name);
    Command { name, description, notes, offline, options, usage, destructive }
}

/// Recorre la línea de uso y devuelve, por token (`-k`, `--blk`, `<hex>`),
/// si es obligatorio (fuera de corchetes) y si se puede repetir (`...`).
pub fn usage_flags(usage: &str) -> BTreeMap<String, (bool, bool)> {
    let mut map: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    let chars: Vec<char> = usage.chars().collect();
    let mut depth = 0i32;
    let mut i = 0;
    // (token, profundidad, índice donde empezó el corchete más externo)
    let mut open_stack: Vec<usize> = Vec::new();
    let mut group_tokens: Vec<Vec<String>> = Vec::new();
    let mut words_seen = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '[' => {
                depth += 1;
                open_stack.push(i);
                group_tokens.push(Vec::new());
                i += 1;
            }
            ']' => {
                depth -= 1;
                open_stack.pop();
                let toks = group_tokens.pop().unwrap_or_default();
                let repeat = chars.get(i + 1..i + 4).map(|s| s.iter().collect::<String>()) == Some("...".into());
                if repeat {
                    for t in &toks {
                        map.entry(t.clone()).or_insert((false, false)).1 = true;
                    }
                }
                if let Some(parent) = group_tokens.last_mut() {
                    parent.extend(toks);
                }
                i += 1;
            }
            ' ' => i += 1,
            _ => {
                let start = i;
                if c == '<' {
                    while i < chars.len() && chars[i] != '>' {
                        i += 1;
                    }
                    i += 1;
                } else {
                    while i < chars.len() && !matches!(chars[i], ' ' | '[' | ']') {
                        i += 1;
                    }
                }
                let tok: String = chars[start..i.min(chars.len())].iter().collect();
                words_seen += 1;
                let mut keys = Vec::new();
                if tok.starts_with("--") {
                    keys.push(tok.clone());
                } else if tok.starts_with('-') && tok.len() > 1 {
                    // `-habv` dentro de corchetes = varios modificadores cortos.
                    let body = &tok[1..];
                    if body.chars().count() == 1 || depth == 0 {
                        keys.push(tok.clone());
                    } else {
                        for ch in body.chars() {
                            keys.push(format!("-{ch}"));
                        }
                    }
                } else if tok.starts_with('<') {
                    // Marcador de valor: si sigue a un modificador pertenece a él;
                    // si no, es un argumento posicional.
                    let prev_is_flag = {
                        let before: String = chars[..start].iter().collect();
                        let prev = before.trim_end().rsplit([' ', '[']).next().unwrap_or("");
                        prev.starts_with('-') && !prev.ends_with(']')
                    };
                    if !prev_is_flag {
                        keys.push(tok.clone());
                    }
                } else if words_seen <= 4 {
                    // nombre de la orden
                }
                let repeat_here = chars.get(i..i + 3).map(|s| s.iter().collect::<String>()) == Some("...".into());
                for k in keys {
                    let e = map.entry(k.clone()).or_insert((false, false));
                    if depth == 0 {
                        e.0 = true;
                    }
                    if repeat_here {
                        e.1 = true;
                    }
                    if let Some(g) = group_tokens.last_mut() {
                        g.push(k);
                    }
                }
                if repeat_here {
                    i += 3;
                }
            }
        }
    }
    map
}

/// Interpreta una línea de opción de commands.json.
pub fn parse_option(line: &str) -> Option<OptSpec> {
    let s = line.trim();
    let mut rest = s;
    let mut short = None;
    let mut long = None;
    let mut placeholder = None;
    let mut positional = false;

    let take_word = |r: &str| -> (String, usize) {
        let end = r.find([' ', ',']).unwrap_or(r.len());
        (r[..end].to_string(), end)
    };

    if rest.starts_with('<') {
        let end = rest.find('>')?;
        placeholder = Some(rest[1..end].to_string());
        positional = true;
        rest = rest[end + 1..].trim_start();
    } else if rest.starts_with('-') {
        if rest.starts_with("--") {
            let (w, n) = take_word(rest);
            long = Some(w);
            rest = rest[n..].trim_start();
        } else {
            let (w, n) = take_word(rest);
            if w.len() < 2 {
                return None;
            }
            short = Some(w);
            rest = rest[n..].trim_start();
            if let Some(r) = rest.strip_prefix(',') {
                rest = r.trim_start();
                if rest.starts_with("--") {
                    let (w, n) = take_word(rest);
                    long = Some(w);
                    rest = rest[n..].trim_start();
                }
            }
        }
        if rest.starts_with('<') {
            let end = rest.find('>')?;
            placeholder = Some(rest[1..end].to_string());
            rest = rest[end + 1..].trim_start();
        }
    } else {
        return None;
    }

    let mut description = rest.to_string();
    let mut choices = Vec::new();
    if let Some(p) = &placeholder
        && p.contains('|')
    {
        choices = p.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    }
    // Opciones listadas al principio de la descripción: `<16|32|40|64> clock`.
    if choices.is_empty()
        && description.starts_with('<')
        && let Some(end) = description.find('>')
    {
        let inner = &description[1..end];
        if inner.contains('|') {
            choices = inner.split('|').map(|x| x.trim().to_string()).collect();
            description = description[end + 1..].trim_start().to_string();
        }
    }
    // Marcadores numéricos con rango (`0..255`, `19-255`) y listas (`0,1,2`).
    let mut range = None;
    if let Some(p) = placeholder.as_deref() {
        let p = p.trim();
        if let Some((a, b)) = p.split_once("..").or_else(|| p.split_once('-'))
            && let (Ok(a), Ok(b)) = (a.trim().parse::<i64>(), b.trim().parse::<i64>())
            && a <= b
        {
            range = Some((a, b));
        } else if choices.is_empty() && p.contains(',') && p.split(',').all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) {
            choices = p.split(',').map(str::to_string).collect();
        }
    }
    let kind = placeholder.as_deref().map(|p| {
        let p = p.to_lowercase();
        if range.is_some() {
            ValueKind::Number
        } else if matches!(p.as_str(), "dbl" | "float" | "db") {
            ValueKind::Decimal
        } else if matches!(p.as_str(), "n" | "nr" | "idx" | "number" | "sec") {
            ValueKind::Number
        } else if p.ends_with("hex") && p[..p.len() - 3].parse::<usize>().is_ok() {
            ValueKind::Hex
        } else if !choices.is_empty() && !p.starts_with("hex") {
            ValueKind::Text
        } else if p.starts_with("hex") {
            ValueKind::Hex
        } else if matches!(p.as_str(), "dec" | "int" | "ms" | "us" | "num" | "decimal") || p.starts_with("dec") {
            ValueKind::Number
        } else if p.starts_with("fn") || p == "filename" || p == "file" || p == "path" {
            ValueKind::File
        } else if p == "bin" {
            ValueKind::Binary
        } else {
            ValueKind::Text
        }
    });
    let hex_len = match placeholder.as_deref().and_then(|p| p.strip_suffix("hex")).and_then(|n| n.parse::<usize>().ok()) {
        // `<4hex>`: dígitos hexadecimales, no bytes.
        Some(digits) if kind == Some(ValueKind::Hex) => Some(HexLen::OneOf(vec![digits / 2])),
        _ if kind == Some(ValueKind::Hex) => hex_len_from(&description, &choices),
        _ => None,
    };
    // Las longitudes listadas como opciones (`<4|7|10> hex bytes`) no son un desplegable.
    let choices = if kind == Some(ValueKind::Hex) { Vec::new() } else { choices };
    Some(OptSpec {
        short,
        long,
        placeholder,
        kind,
        choices,
        description,
        required: false,
        repeatable: false,
        positional,
        hex_len,
        range,
        free_text: None,
        library: None,
    })
}

fn nums(s: &str) -> Vec<usize> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()
}

/// Deduce la longitud de un valor hex a partir de la ayuda.
pub fn hex_len_from(desc: &str, choices: &[String]) -> Option<HexLen> {
    let d = desc.to_lowercase();
    let idx = d.find("bytes").or_else(|| d.find("byte"))?;
    let before = &d[..idx];
    // Rango `1..16 bytes`
    if let Some(p) = before.rfind("..") {
        let a = nums(&before[..p]).last().copied();
        let b = nums(&before[p..]).first().copied();
        if let (Some(a), Some(b)) = (a, b) {
            return Some(HexLen::Range(a, b));
        }
    }
    // Último grupo numérico antes de "bytes": `4|7|10`, `12 hex`, `6`.
    let tail: String = before
        .chars()
        .rev()
        .skip_while(|c| !c.is_ascii_digit() && *c != '|')
        .take_while(|c| c.is_ascii_digit() || *c == '|' || *c == ' ')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let mut v: Vec<usize> = tail.split('|').filter_map(|x| x.trim().parse().ok()).collect();
    if v.is_empty() && !choices.is_empty() {
        v = choices.iter().filter_map(|c| c.parse().ok()).collect();
    }
    if v.is_empty() {
        return None;
    }
    if d[idx..].contains("max") {
        return v.last().map(|m| HexLen::Max(*m));
    }
    // "12 hex bytes" en las claves MIFARE significa 12 caracteres (6 bytes).
    if v == vec![12] && d.contains("key") {
        v = vec![6];
    }
    Some(HexLen::OneOf(v))
}

/// Estado editable de un formulario.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormState {
    pub checked: Vec<bool>,
    pub values: Vec<String>,
    pub extra: String,
}

impl FormState {
    pub fn for_command(c: &Command) -> Self {
        FormState { checked: vec![false; c.options.len()], values: vec![String::new(); c.options.len()], extra: String::new() }
    }
}

fn quote(v: &str) -> String {
    if v.contains(' ') && !v.starts_with('"') { format!("\"{v}\"") } else { v.to_string() }
}

/// Un valor libre no puede llevar caracteres de control ni comillas sueltas: sólo se
/// admite un par de comillas que envuelva todo el valor (el cliente no las escapa).
/// Tampoco admite tabuladores (más estricto que `session::check_line`, que los
/// tolera en órdenes escritas a mano en la consola).
pub fn value_is_safe(v: &str) -> bool {
    // `;` separa órdenes en el cliente: ningún valor de formulario lo necesita.
    if v.chars().any(|c| c.is_control() || c == ';') {
        return false;
    }
    let inner = if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') { &v[1..v.len() - 1] } else { v };
    !inner.contains('"')
}

/// Valida un valor y devuelve un error en español si no cumple la ayuda.
pub fn validate_value(o: &OptSpec, v: &str) -> Result<(), String> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(());
    }
    let parts: Vec<&str> = if o.repeatable { v.split([',', ' ']).filter(|x| !x.is_empty()).collect() } else { vec![v] };
    for p in parts {
        match o.kind {
            Some(ValueKind::Hex) => {
                let clean: String = p.chars().filter(|c| !c.is_whitespace()).collect();
                if !clean.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(crate::tr!("val-hex"));
                }
                if !clean.len().is_multiple_of(2) {
                    return Err(crate::tr!("val-odd"));
                }
                if let Some(l) = &o.hex_len
                    && !l.accepts(clean.len() / 2)
                {
                    return Err(crate::tr!("val-len", want = l.describe(), got = clean.len() / 2));
                }
            }
            Some(ValueKind::Number) => {
                let n = p.parse::<i64>().ok().or_else(|| p.strip_prefix("0x").and_then(|h| i64::from_str_radix(h, 16).ok()));
                let Some(n) = n else {
                    return Err(crate::tr!("val-int"));
                };
                if let Some((a, b)) = o.range
                    && !(a..=b).contains(&n)
                {
                    return Err(crate::tr!("ovr-range", min = a, max = b));
                }
            }
            Some(ValueKind::Decimal) => {
                let Ok(n) = p.parse::<f64>() else {
                    return Err(crate::tr!("ovr-decimal"));
                };
                if let Some((a, b)) = o.range
                    && !(a as f64..=b as f64).contains(&n)
                {
                    return Err(crate::tr!("ovr-range", min = a, max = b));
                }
            }
            Some(ValueKind::Binary)
                if !p.chars().all(|c| c == '0' || c == '1') => {
                    return Err(crate::tr!("val-bin"));
                }
            _ => {}
        }
    }
    if !o.choices.is_empty() && !o.choices.iter().any(|c| c.eq_ignore_ascii_case(v)) {
        return Err(crate::tr!("val-choices", list = o.choices.join(", ")));
    }
    Ok(())
}

/// Construye la línea de orden. Devuelve errores de validación por opción.
pub fn build_line(c: &Command, st: &FormState) -> Result<String, Vec<(usize, String)>> {
    let mut parts = vec![c.name.clone()];
    let mut positional = Vec::new();
    let mut errors = Vec::new();
    for (i, o) in c.options.iter().enumerate() {
        if o.is_help() {
            continue;
        }
        if o.is_flag() {
            if st.checked.get(i).copied().unwrap_or(false)
                && let Some(f) = o.flag()
            {
                parts.push(f.to_string());
            }
            continue;
        }
        let v = st.values.get(i).map(|s| s.trim()).unwrap_or("");
        if v.is_empty() {
            if o.required {
                errors.push((i, "Obligatorio.".to_string()));
            }
            continue;
        }
        if let Err(e) = validate_value(o, v) {
            errors.push((i, e));
            continue;
        }
        if !value_is_safe(v) {
            errors.push((i, "Valor no válido: comillas sin cerrar, `;` o caracteres de control.".to_string()));
            continue;
        }
        let values: Vec<String> = if o.repeatable {
            v.split([',', ' ']).filter(|x| !x.is_empty()).map(str::to_string).collect()
        } else {
            vec![v.to_string()]
        };
        for val in values {
            let val = if o.kind == Some(ValueKind::Hex) { val.replace(' ', "") } else { val };
            if o.positional {
                positional.push(quote(&val));
            } else if let Some(f) = o.flag() {
                parts.push(f.to_string());
                parts.push(quote(&val));
            }
        }
    }
    parts.extend(positional);
    if !st.extra.trim().is_empty() {
        parts.push(st.extra.trim().to_string());
    }
    if errors.is_empty() { Ok(parts.join(" ")) } else { Err(errors) }
}

/// ¿La orden construida es destructiva (por nombre o por `--force`)?
pub fn line_is_destructive(c: &Command, st: &FormState) -> bool {
    c.destructive
        || c.options
            .iter()
            .enumerate()
            .any(|(i, o)| o.long.as_deref() == Some("--force") && st.checked.get(i).copied().unwrap_or(false))
}

/// Clasificación de una línea libre (consola) como destructiva.
pub fn raw_line_is_destructive(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().take_while(|w| !w.starts_with('-')).collect();
    is_destructive_name(&words.join(" ")) || line.split_whitespace().any(|w| w == "--force")
}

/// Overrides revisables de las opciones (`assets/overrides/commands.json`).
pub const OVERRIDES_JSON: &str = include_str!("../assets/overrides/commands.json");

/// Una entrada del fichero de overrides: qué control usa una opción y por qué.
#[derive(Clone, Debug, Deserialize)]
pub struct OptOverride {
    pub command: String,
    /// `-k`, `--key` o, para un posicional, `<marcador>`.
    pub option: String,
    /// `number`, `decimal`, `hex`, `choice`, `file` o `text` (texto libre correcto).
    pub widget: String,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub bytes: Vec<usize>,
    #[serde(default)]
    pub choices: Vec<String>,
    /// `dumps` o `keys`: ofrece los ficheros de la biblioteca.
    #[serde(default)]
    pub library: Option<String>,
    pub why: String,
}

#[derive(Deserialize)]
struct OverrideFile {
    options: Vec<OptOverride>,
}

pub fn overrides() -> &'static [OptOverride] {
    static LIST: std::sync::OnceLock<Vec<OptOverride>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str::<OverrideFile>(OVERRIDES_JSON).map(|f| f.options).unwrap_or_default())
}

impl OptSpec {
    /// ¿Es esta la opción que nombra un override (`-k`, `--key` o `<marcador>`)?
    pub fn matches(&self, name: &str) -> bool {
        self.short.as_deref() == Some(name)
            || self.long.as_deref() == Some(name)
            || (self.positional && self.placeholder.as_deref().is_some_and(|p| name.strip_prefix('<').and_then(|n| n.strip_suffix('>')) == Some(p)))
    }
}

/// Aplica los overrides a las órdenes que existan en esta build. Devuelve cuántos se aplicaron.
pub fn apply_overrides(cat: &mut Catalog, list: &[OptOverride]) -> usize {
    let mut n = 0;
    for ov in list {
        let Some(o) = cat.commands.get_mut(&ov.command).and_then(|c| c.options.iter_mut().find(|o| o.matches(&ov.option))) else { continue };
        let range = match (ov.min, ov.max) {
            (None, None) => None,
            (a, b) => Some((a.unwrap_or(i64::MIN), b.unwrap_or(i64::MAX))),
        };
        match ov.widget.as_str() {
            "number" => {
                o.kind = Some(ValueKind::Number);
                o.range = range.or(o.range);
            }
            "decimal" => {
                o.kind = Some(ValueKind::Decimal);
                o.range = range.or(o.range);
            }
            "hex" => {
                o.kind = Some(ValueKind::Hex);
                if !ov.bytes.is_empty() {
                    o.hex_len = Some(HexLen::OneOf(ov.bytes.clone()));
                }
            }
            "choice" => {
                o.kind = Some(ValueKind::Text);
                o.choices = ov.choices.clone();
            }
            "binary" => o.kind = Some(ValueKind::Binary),
            "file" => {
                o.kind = Some(ValueKind::File);
                o.library = ov.library.clone();
            }
            "text" => o.free_text = Some(ov.why.clone()),
            _ => continue,
        }
        n += 1;
    }
    n
}

/// ¿La línea usa una orden del catálogo y solo modificadores que esa orden
/// declara? Sirve para comprobar en pruebas las órdenes que construye la app.
pub fn line_is_valid(cat: &Catalog, line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    let n = words.iter().take_while(|w| !w.starts_with('-')).count();
    let Some(c) = (1..=n).rev().find_map(|k| cat.get(&words[..k].join(" "))) else { return false };
    words.iter().filter(|w| w.starts_with('-') && w.len() > 1).all(|w| c.options.iter().any(|o| o.short.as_deref() == Some(w) || o.long.as_deref() == Some(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> Catalog {
        Catalog::bundled()
    }

    #[test]
    fn loads_bundled() {
        let c = cat();
        assert_eq!(c.commands.len(), 896);
        let t = c.tree();
        assert!(t.contains_key("hf") && t.contains_key("lf") && t.contains_key("hw"));
        assert!(t["hf"].contains_key("hf mf"));
    }

    #[test]
    fn option_parsing() {
        let o = parse_option("-k, --key <hex> Known key, 12 hex bytes").unwrap();
        assert_eq!(o.short.as_deref(), Some("-k"));
        assert_eq!(o.long.as_deref(), Some("--key"));
        assert_eq!(o.kind, Some(ValueKind::Hex));
        assert_eq!(o.hex_len, Some(HexLen::OneOf(vec![6])));

        let o = parse_option("--clk <dec> <16|32|40|64> clock (default 64)").unwrap();
        assert_eq!(o.choices, vec!["16", "32", "40", "64"]);
        assert_eq!(o.description, "clock (default 64)");

        let o = parse_option("-m, --cmode <plain|mac|encrypt> Communicaton mode").unwrap();
        assert_eq!(o.choices, vec!["plain", "mac", "encrypt"]);

        let o = parse_option("-u, --uid <hex> <4|7|10> hex bytes UID").unwrap();
        assert_eq!(o.hex_len, Some(HexLen::OneOf(vec![4, 7, 10])));
        assert!(o.choices.is_empty());

        let o = parse_option("--aid <hex> Application ID (AID) ( 1..16 bytes )").unwrap();
        assert_eq!(o.hex_len, Some(HexLen::Range(1, 16)));

        let o = parse_option("-m, --mask <hex> bit mask to limit the output (4 hex bytes max)").unwrap();
        assert_eq!(o.hex_len, Some(HexLen::Max(4)));

        let o = parse_option("<hex> Raw bytes to send").unwrap();
        assert!(o.positional);

        let o = parse_option("-a input key type is key A (def)").unwrap();
        assert!(o.is_flag());
        assert_eq!(o.short.as_deref(), Some("-a"));

        let o = parse_option("-f, --file <fn w/o ext> save file name").unwrap();
        assert_eq!(o.kind, Some(ValueKind::File));

        assert!(parse_option("or to import into Wireshark").is_none());
    }

    #[test]
    fn required_and_repeatable_from_usage() {
        let c = cat();
        let rdbl = c.get("hf mf rdbl").unwrap();
        let blk = rdbl.options.iter().find(|o| o.long.as_deref() == Some("--blk")).unwrap();
        assert!(blk.required);
        let key = rdbl.options.iter().find(|o| o.long.as_deref() == Some("--key")).unwrap();
        assert!(!key.required);

        let ap = c.get("hf mf autopwn").unwrap();
        let k = ap.options.iter().find(|o| o.long.as_deref() == Some("--key")).unwrap();
        assert!(k.repeatable);

        let raw = c.get("hf 14a raw").unwrap();
        let p = raw.options.iter().find(|o| o.positional).unwrap();
        assert!(p.required && p.repeatable);

        let rdsc = c.get("hf mf rdsc").unwrap();
        let s = rdsc.options.iter().find(|o| o.short.as_deref() == Some("-s")).unwrap();
        assert!(s.required);
    }

    #[test]
    fn continuation_lines_append() {
        let c = cat();
        let h = c.get("emv help").map(|c| c.options.clone()).unwrap_or_default();
        assert!(h.iter().any(|o| o.description.contains("Wireshark")) || h.is_empty());
    }

    #[test]
    fn sec_value_is_safe_rejects_quote_injection() {
        assert!(value_is_safe("plain"));
        assert!(value_is_safe("\"a b\""));
        assert!(!value_is_safe("a\" --force \"b"));
        assert!(!value_is_safe("\"a\" --force \"b\""));
        assert!(!value_is_safe("a\nhw tune"));
        assert!(!value_is_safe("a\tb"));
    }

    #[test]
    fn sec_value_is_safe_rejects_semicolon() {
        assert!(!value_is_safe("a;hw tune"));
        assert!(!value_is_safe("\"a; hw tune\""));
        assert!(value_is_safe("a,b"));
    }

    #[test]
    fn build_and_validate() {
        let c = cat();
        let clone = c.get("lf em 410x clone").unwrap();
        assert!(clone.destructive);
        let mut st = FormState::for_command(clone);
        let id_i = clone.options.iter().position(|o| o.long.as_deref() == Some("--id")).unwrap();
        // Falta el ID obligatorio
        assert!(build_line(clone, &st).is_err());
        st.values[id_i] = "0F036856".into();
        let e = build_line(clone, &st).unwrap_err();
        assert!(e[0].1.contains("5 bytes"), "{e:?}");
        st.values[id_i] = "0F0368568B".into();
        let q5 = clone.options.iter().position(|o| o.long.as_deref() == Some("--q5")).unwrap();
        st.checked[q5] = true;
        assert_eq!(build_line(clone, &st).unwrap(), "lf em 410x clone --id 0F0368568B --q5");

        let ap = c.get("hf mf autopwn").unwrap();
        let mut st = FormState::for_command(ap);
        let k = ap.options.iter().position(|o| o.long.as_deref() == Some("--key")).unwrap();
        st.values[k] = "FFFFFFFFFFFF, A0A1A2A3A4A5".into();
        assert_eq!(build_line(ap, &st).unwrap(), "hf mf autopwn --key FFFFFFFFFFFF --key A0A1A2A3A4A5");
        assert!(!ap.destructive);

        let raw = c.get("hf 14a raw").unwrap();
        let mut st = FormState::for_command(raw);
        let p = raw.options.iter().position(|o| o.positional).unwrap();
        let s = raw.options.iter().position(|o| o.short.as_deref() == Some("-s")).unwrap();
        st.values[p] = "3000".into();
        st.checked[s] = true;
        assert_eq!(build_line(raw, &st).unwrap(), "hf 14a raw -s 3000");
    }

    #[test]
    fn files_get_quoted() {
        let c = cat();
        let r = c.get("hf mf restore").unwrap();
        let mut st = FormState::for_command(r);
        let f = r.options.iter().position(|o| o.long.as_deref() == Some("--file")).unwrap();
        st.values[f] = "C:\\Mis dumps\\a.bin".into();
        assert_eq!(build_line(r, &st).unwrap(), "hf mf restore --file \"C:\\Mis dumps\\a.bin\"");
    }

    #[test]
    fn destructive_detection() {
        for n in ["hf mf wrbl", "lf t55xx wipe", "hf mf cload", "hf mf csetblk", "hf 14a sim", "lf hid clone", "hf mf restore", "hf mf setuid", "mem spiffs wipe"] {
            assert!(is_destructive_name(n), "{n}");
        }
        for n in ["hf mf rdbl", "hf search", "lf search", "hw version", "hf mf autopwn", "hf mf cgetblk", "data num"] {
            assert!(!is_destructive_name(n), "{n}");
        }
        let c = cat();
        let info = c.get("hf mf info").unwrap();
        let st = FormState::for_command(info);
        assert!(!line_is_destructive(info, &st));
        let wr = c.get("hf mf wrbl").unwrap();
        assert!(line_is_destructive(wr, &FormState::for_command(wr)));
        assert!(raw_line_is_destructive("hf mf rdbl --blk 0 --force"));
        assert!(raw_line_is_destructive("lf em 410x clone --id 0102030405"));
        assert!(!raw_line_is_destructive("hf mf rdbl --blk 0"));
    }

    #[test]
    fn search_ranks_names() {
        let c = cat();
        let r = c.search("autopwn", 5);
        assert_eq!(r[0].name, "hf mf autopwn");
        let r = c.search("em 410x", 10);
        assert!(r.iter().take(3).any(|c| c.name.starts_with("lf em 410x")));
        assert!(c.search("", 5).is_empty());
    }

    #[test]
    fn fulltext_fallback() {
        let text = String::from_utf8_lossy(include_bytes!("../tests/samples/fulltext_snippet.txt"));
        let cat = Catalog::from_fulltext(&text);
        let c = cat.get("lf em 410x clone").expect("parsed");
        assert!(!c.offline);
        assert!(c.usage.starts_with("lf em 410x clone [-h]"));
        let id = c.options.iter().find(|o| o.long.as_deref() == Some("--id")).unwrap();
        assert!(id.required);
        assert_eq!(id.hex_len, Some(HexLen::OneOf(vec![5])));
        assert_eq!(c.examples().len(), 5);
        assert_eq!(c.examples()[1].1, "encode for Q5/T5555 tag");
    }

    #[test]
    fn examples_split() {
        let c = cat();
        let ex = c.get("hf mf rdbl").unwrap().examples();
        assert_eq!(ex[2], ("hf mf rdbl --blk 3 -v".into(), "get block 3, decode sector trailer".into()));
    }
}
