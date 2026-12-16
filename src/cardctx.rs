//! Contexto de la última tarjeta leída (contrato C8): lo alimentan las
//! pantallas de lectura (paquetes A y B) y, mientras tanto, se deduce de
//! `app.hf.search`, `app.lf.search` y `app.hf.dump`. El explorador de órdenes
//! lo usa para "Cargar valores de la última tarjeta leída": rellena UID,
//! claves y bloques solo en los campos cuyo nombre coincide.

use crate::commands::{Command, FormState};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardContext {
    pub uid: Option<String>,
    pub atqa: Option<String>,
    pub sak: Option<String>,
    /// (nombre del campo sin guiones, valor): `key`, `keya`, `keyb`…
    pub keys: Vec<(String, String)>,
    /// (bloque, hex).
    pub blocks: Vec<(usize, String)>,
    pub lf_id: Option<String>,
    /// Protocolo o familia (`em 410x`, `hid`, `mf`, `mfu`…).
    pub proto: Option<String>,
}

fn clean_hex(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_uppercase()
}

impl CardContext {
    pub fn is_empty(&self) -> bool {
        self.uid.is_none() && self.keys.is_empty() && self.blocks.is_empty() && self.lf_id.is_none()
    }

    /// Datos de `hf search` y, si lo hay, del volcado MIFARE Classic abierto.
    pub fn update_from_hf(
        &mut self,
        search: Option<&crate::parse::hf::HfSearch>,
        dump: Option<&crate::mifare::Dump>,
    ) {
        if let Some(s) = search {
            if let Some(u) = &s.uid {
                self.uid = Some(clean_hex(u));
            }
            self.atqa = s.atqa.as_deref().map(clean_hex);
            self.sak = s.sak.as_deref().map(clean_hex);
            if s.is_mifare_classic() {
                self.proto = Some("mf".into());
            }
        }
        if let Some(d) = dump {
            self.uid = Some(d.uid());
            self.keys = vec![
                ("keya".into(), crate::transit::hex(&d.key_a(0))),
                ("keyb".into(), crate::transit::hex(&d.key_b(0))),
            ];
            self.blocks = d
                .blocks
                .iter()
                .enumerate()
                .take(4)
                .map(|(i, b)| (i, crate::transit::hex(b)))
                .collect();
            self.proto = Some("mf".into());
        }
    }

    /// Primera etiqueta de `lf search`.
    pub fn update_from_lf(&mut self, search: Option<&crate::parse::lf::LfSearch>) {
        if let Some(t) = search.and_then(|s| s.tags.first()) {
            self.lf_id = t
                .raw
                .clone()
                .or_else(|| t.id.clone())
                .map(|v| clean_hex(&v))
                .filter(|v| !v.is_empty());
            self.proto = Some(
                t.kind
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_lowercase(),
            );
        }
    }

    fn key(&self, name: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Valor para una opción según su nombre; `None` si no coincide nada.
    fn value_for(&self, c: &Command, names: &[String]) -> Option<String> {
        let has = |n: &str| names.iter().any(|x| x == n);
        if has("uid") || has("u") {
            return self.uid.clone();
        }
        if has("atqa") {
            return self.atqa.clone();
        }
        if has("sak") {
            return self.sak.clone();
        }
        for n in names {
            if let Some(v) = self.key(n) {
                return Some(v.to_string());
            }
        }
        if has("key") || has("k") {
            return self
                .key("key")
                .or_else(|| self.key("keya"))
                .map(str::to_string);
        }
        if (has("blk") || has("block") || has("b")) && self.fits(c) {
            return self.block_for(c).map(|b| b.0.to_string());
        }
        if (has("data") || has("d")) && c.name.contains(" wrbl") && self.fits(c) {
            return self.block_for(c).map(|b| b.1.clone());
        }
        if (has("id") || has("raw")) && c.name.starts_with("lf ") {
            let p = self.proto.as_deref().unwrap_or("");
            if !p.is_empty() && c.name.replace(' ', "").contains(&p.replace(' ', "")) {
                return self.lf_id.clone();
            }
        }
        None
    }

    /// Bloque de referencia: en las escrituras nunca el 0 (fabricante), sino el 1.
    fn block_for(&self, c: &Command) -> Option<&(usize, String)> {
        let min = if c.name.contains(" wrbl") { 1 } else { 0 };
        self.blocks.iter().find(|b| b.0 >= min)
    }

    /// Resumen para la ayuda del botón de precarga.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(u) = &self.uid {
            parts.push(format!("UID {u}"));
        }
        if let Some(p) = &self.proto {
            parts.push(p.clone());
        }
        if let Some(id) = &self.lf_id {
            parts.push(format!("ID {id}"));
        }
        if !self.keys.is_empty() {
            parts.push(
                self.keys
                    .iter()
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        parts.join("  ")
    }

    /// Los bloques del contexto son de MIFARE Classic: solo valen para `hf mf`.
    fn fits(&self, c: &Command) -> bool {
        self.proto.as_deref() == Some("mf") && c.name.starts_with("hf mf ")
    }

    /// Rellena los campos que coinciden. Devuelve cuántos ha rellenado.
    pub fn prefill(&self, c: &Command, st: &mut FormState) -> usize {
        let mut n = 0;
        for (i, o) in c.options.iter().enumerate() {
            if o.is_flag() || o.positional {
                continue;
            }
            let names: Vec<String> = [&o.short, &o.long]
                .into_iter()
                .flatten()
                .map(|s| s.trim_start_matches('-').to_lowercase())
                .collect();
            if let Some(v) = self.value_for(c, &names)
                && let Some(slot) = st.values.get_mut(i)
            {
                *slot = v;
                if let Some(ch) = st.checked.get_mut(i) {
                    *ch = true;
                }
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::OptSpec;

    fn opt(short: Option<&str>, long: Option<&str>) -> OptSpec {
        OptSpec {
            short: short.map(str::to_string),
            long: long.map(str::to_string),
            placeholder: Some("hex".into()),
            kind: None,
            choices: Vec::new(),
            description: String::new(),
            required: false,
            repeatable: false,
            positional: false,
            hex_len: None,
        }
    }

    fn cmd(name: &str, options: Vec<OptSpec>) -> Command {
        Command {
            name: name.into(),
            description: String::new(),
            notes: Vec::new(),
            offline: false,
            options,
            usage: String::new(),
            destructive: false,
        }
    }

    #[test]
    fn prefills_matching_fields() {
        let ctx = CardContext {
            uid: Some("01020304".into()),
            keys: vec![("keya".into(), "A0A1A2A3A4A5".into())],
            blocks: vec![(0, "0102030404080400".into())],
            proto: Some("mf".into()),
            ..Default::default()
        };
        let c = cmd(
            "hf mf rdbl",
            vec![
                opt(Some("-k"), Some("--key")),
                opt(None, Some("--blk")),
                opt(Some("-u"), Some("--uid")),
                opt(None, Some("--foo")),
            ],
        );
        let mut st = FormState::for_command(&c);
        assert_eq!(ctx.prefill(&c, &mut st), 3);
        assert_eq!(st.values, vec!["A0A1A2A3A4A5", "0", "01020304", ""]);
        // Otra familia: no se rellenan bloques de MIFARE Classic.
        let c = cmd(
            "hf mfu wrbl",
            vec![
                opt(Some("-b"), Some("--block")),
                opt(Some("-d"), Some("--data")),
            ],
        );
        let mut st = FormState::for_command(&c);
        assert_eq!(ctx.prefill(&c, &mut st), 0);
    }

    #[test]
    fn lf_id_only_for_same_protocol() {
        let ctx = CardContext {
            lf_id: Some("0102030405".into()),
            proto: Some("em".into()),
            ..Default::default()
        };
        let c = cmd("lf em 410x clone", vec![opt(None, Some("--id"))]);
        let mut st = FormState::for_command(&c);
        assert_eq!(ctx.prefill(&c, &mut st), 1);
        let c = cmd("lf hid clone", vec![opt(Some("-r"), Some("--raw"))]);
        let mut st = FormState::for_command(&c);
        assert_eq!(ctx.prefill(&c, &mut st), 0);
        assert!(!ctx.is_empty());
        assert!(CardContext::default().is_empty());
    }
}
