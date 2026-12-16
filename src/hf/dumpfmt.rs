//! Formatos de volcado por bloques que comparten las familias HF.
//!
//! El JSON sigue `prepareJSON()` de `client/src/fileutils.c` (commit
//! da509461b): `{"Created":"proxmark3","FileType":…,"Card":{…},"blocks":{"0":"…"}}`
//! con hex en mayúsculas sin espacios. `.eml` es una línea hex por bloque y
//! `.bin` los bytes seguidos (con la cabecera propia de la familia, si la tiene).

use serde_json::{Map, Value};

/// Volcado neutro: tipo Iceman, campos de cabecera `Card` en orden y bloques.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blocks {
    pub file_type: String,
    pub card: Vec<(String, String)>,
    pub block_size: usize,
    pub blocks: Vec<Option<Vec<u8>>>,
}

impl Blocks {
    pub fn card(&self, k: &str) -> Option<&str> {
        self.card.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn card_bytes(&self, k: &str) -> Option<Vec<u8>> {
        self.card(k).and_then(super::unhex)
    }

    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        root.insert("Created".into(), Value::String("proxmark3".into()));
        root.insert("FileType".into(), Value::String(self.file_type.clone()));
        if !self.card.is_empty() {
            let mut c = Map::new();
            for (k, v) in &self.card {
                c.insert(k.clone(), Value::String(v.clone()));
            }
            root.insert("Card".into(), Value::Object(c));
        }
        let mut b = Map::new();
        for (i, blk) in self.blocks.iter().enumerate() {
            // Los bloques desconocidos se escriben con "??" para no confundirlos con ceros.
            let s = match blk {
                Some(d) => super::hex(d),
                None => "??".repeat(self.block_size),
            };
            b.insert(i.to_string(), Value::String(s));
        }
        root.insert("blocks".into(), Value::Object(b));
        // serde_json con `preserve_order` no está activado: se ordena a mano.
        ordered_json(&root, &self.card, self.blocks.len())
    }

    pub fn from_json(text: &str) -> Result<Blocks, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let file_type = v.get("FileType").and_then(Value::as_str).unwrap_or("").to_string();
        let mut card = Vec::new();
        if let Some(c) = v.get("Card").and_then(Value::as_object) {
            for (k, val) in c {
                if let Some(s) = val.as_str() {
                    card.push((k.clone(), s.to_string()));
                }
            }
        }
        let obj = v.get("blocks").and_then(Value::as_object).ok_or_else(|| crate::tr!("hf-json-noblocks"))?;
        let n = obj.keys().filter_map(|k| k.parse::<usize>().ok()).max().map(|m| m + 1).unwrap_or(0);
        let mut blocks = vec![None; n];
        let mut size = 0;
        for (k, val) in obj {
            let Ok(i) = k.parse::<usize>() else { continue };
            let s = val.as_str().unwrap_or("");
            size = size.max(s.len() / 2);
            blocks[i] = super::unhex(s);
        }
        Ok(Blocks { file_type, card, block_size: size, blocks })
    }

    pub fn to_eml(&self) -> String {
        self.blocks.iter().map(|b| b.as_ref().map(|d| super::hex(d).to_lowercase()).unwrap_or_else(|| "??".repeat(self.block_size))).collect::<Vec<_>>().join("\n") + "\n"
    }

    pub fn from_eml(text: &str, block_size: usize) -> Result<Blocks, String> {
        let mut blocks = Vec::new();
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if l.chars().all(|c| c == '?') {
                blocks.push(None);
                continue;
            }
            let b = super::unhex(l).ok_or_else(|| crate::tr!("hf-eml-bad"))?;
            if b.len() != block_size {
                return Err(crate::tr!("hf-eml-bad"));
            }
            blocks.push(Some(b));
        }
        Ok(Blocks { file_type: String::new(), card: Vec::new(), block_size, blocks })
    }

    pub fn data(&self) -> Vec<u8> {
        self.blocks.iter().flat_map(|b| b.clone().unwrap_or_else(|| vec![0; self.block_size])).collect()
    }

    pub fn from_data(file_type: &str, block_size: usize, data: &[u8]) -> Blocks {
        Blocks { file_type: file_type.into(), card: Vec::new(), block_size, blocks: data.chunks(block_size).map(|c| Some(c.to_vec())).collect() }
    }

    pub fn to_mem(&self) -> super::Mem {
        let mut m = super::Mem::new(self.block_size, self.blocks.len());
        m.blocks = self.blocks.clone();
        m
    }
}

/// JSON con el orden de claves que escribe el cliente (Created, FileType, Card, blocks).
fn ordered_json(root: &Map<String, Value>, card: &[(String, String)], n: usize) -> String {
    let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
    let mut out = String::from("{\n");
    out += &format!("  \"Created\": {},\n", q(root["Created"].as_str().unwrap_or("")));
    out += &format!("  \"FileType\": {},\n", q(root["FileType"].as_str().unwrap_or("")));
    if !card.is_empty() {
        out += "  \"Card\": {\n";
        let rows: Vec<String> = card.iter().map(|(k, v)| format!("    {}: {}", q(k), q(v))).collect();
        out += &rows.join(",\n");
        out += "\n  },\n";
    }
    out += "  \"blocks\": {\n";
    let blocks = root["blocks"].as_object().cloned().unwrap_or_default();
    let rows: Vec<String> = (0..n).map(|i| format!("    \"{i}\": {}", q(blocks.get(&i.to_string()).and_then(Value::as_str).unwrap_or("")))).collect();
    out += &rows.join(",\n");
    out += "\n  }\n}\n";
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_with_unknown() {
        let b = Blocks {
            file_type: "14b v2".into(),
            card: vec![("UID".into(), "D00233000A1B2C3D".into())],
            block_size: 4,
            blocks: vec![Some(vec![1, 2, 3, 4]), None, Some(vec![0xFF, 0, 0xAB, 0xCD])],
        };
        let j = b.to_json();
        assert!(j.starts_with("{\n  \"Created\": \"proxmark3\",\n  \"FileType\": \"14b v2\""));
        assert!(j.contains("\"2\": \"FF00ABCD\""));
        assert_eq!(Blocks::from_json(&j).unwrap(), b);
        let e = b.to_eml();
        let back = Blocks::from_eml(&e, 4).unwrap();
        assert_eq!(back.blocks, b.blocks);
        assert!(Blocks::from_eml("0102\n", 4).is_err());
    }
}
