//! Hitag 1/2, Hitag S (82xx) y Hitag µ (8265): lectura de la salida de
//! `lf hitag`, `lf hitag hts` y `lf hitag htu` (`cmdlfhitag*.c`, da509461b).

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chip {
    /// Hitag 1 / Hitag 2 (`lf hitag`).
    H2,
    /// Hitag S / 8211 / 8268 / 8310 (`lf hitag hts`).
    S,
    /// Hitag µ / 8265 (`lf hitag htu`).
    Mu,
}

impl Chip {
    pub const ALL: [Chip; 3] = [Chip::H2, Chip::S, Chip::Mu];

    pub fn prefix(self) -> &'static str {
        match self {
            Chip::H2 => "lf hitag",
            Chip::S => "lf hitag hts",
            Chip::Mu => "lf hitag htu",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Chip::H2 => "Hitag 1 / 2",
            Chip::S => "Hitag S (82xx)",
            Chip::Mu => "Hitag µ (8265)",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Chip::H2 => "lf-ht-h2",
            Chip::S => "lf-ht-s",
            Chip::Mu => "lf-ht-mu",
        }
    }
}

/// Contraseña de fábrica de Hitag 2 ("MIKR"), documentada por el cliente.
pub const HITAG2_DEFAULT_PWD: &str = "4D494B52";

/// Resultado de `reader`/`info`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub uid: String,
    pub kind: String,
    pub config: Option<String>,
    /// Líneas "clave....... valor" de la configuración.
    pub fields: Vec<(String, String)>,
}

pub fn parse_info(lines: &[String]) -> Option<Info> {
    let uid_line = lines.iter().find(|l| l.contains("UID..."))?;
    let uid = uid_line.split("UID").nth(1)?.trim_start_matches(['.', ' ']).split_whitespace().next()?.to_string();
    let kind = lines.iter().find(|l| l.contains("TYPE...")).and_then(|l| l.split("TYPE").nth(1)).map(|x| x.trim_start_matches(['.', ' ']).trim().to_string()).unwrap_or_default();
    let config = lines.iter().find(|l| l.contains("Config...")).and_then(|l| l.split("Config").nth(1)).map(|x| x.trim_start_matches(['.', ' ']).trim().to_string());
    let mut fields = Vec::new();
    for l in lines {
        let t = l.trim_start_matches(|c: char| "[+=] ".contains(c));
        if let Some((k, v)) = t.split_once("..") {
            let k = k.trim();
            if !k.is_empty() && !["UID", "TYPE", "Config"].contains(&k) && k.len() < 30 {
                fields.push((k.to_string(), v.trim_start_matches(['.', ' ']).trim().to_string()));
            }
        }
    }
    Some(Info { uid, kind, config, fields })
}

/// Fila de volcado `"  4 | 01 02 03 04  | ....  | RW   | info"` o `"4/0x04 | ..."`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub addr: u32,
    pub data: String,
    pub perm: String,
    pub info: String,
}

pub fn parse_pages(lines: &[String]) -> Vec<Page> {
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim_start_matches(|c: char| "[+=] ".contains(c));
        let cols: Vec<&str> = t.split('|').map(str::trim).collect();
        if cols.len() < 4 {
            continue;
        }
        let addr_s = cols[0].split('/').next().unwrap_or("");
        let Ok(addr) = addr_s.trim().parse::<u32>() else { continue };
        let data = cols[1].to_string();
        if !data.chars().all(|c| c.is_ascii_hexdigit() || c == ' ' || c == '-') {
            continue;
        }
        out.push(Page { addr, data, perm: cols.get(3).map(|s| s.to_string()).unwrap_or_default(), info: cols.get(4).map(|s| s.to_string()).unwrap_or_default() });
    }
    out
}

/// `found valid key [ … ]` de `lf hitag chk`.
pub fn parse_found_key(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|l| {
        let i = l.find("found valid key")?;
        Some(l[i..].split('[').nth(1)?.split(']').next()?.trim().to_string())
    })
}

/// Flipper no tiene Hitag en el firmware oficial; algunos firmwares guardan un
/// `Hitag1` con el UID (4 bytes). Solo se importa el UID (no es clonable).
pub fn flipper_hitag1_uid(key_type: &str, data: &[u8]) -> Option<String> {
    (key_type.eq_ignore_ascii_case("Hitag1") && data.len() == 4).then(|| bits::hex(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_outputs() {
        let lines: Vec<String> = ["[+] UID...... 1A2B3C4D", "[+] TYPE..... Hitag 2", "[+] Config... 0x06"].iter().map(|s| s.to_string()).collect();
        let i = parse_info(&lines).unwrap();
        assert_eq!((i.uid.as_str(), i.kind.as_str(), i.config.as_deref()), ("1A2B3C4D", "Hitag 2", Some("0x06")));
        let pages: Vec<String> = ["[=]   #      | data        | ascii | lck | Info", "[=]  0/0x00 | 1A 2B 3C 4D | .+<M  | RO  | UID", "[+]   4 | 01 02 03 04  | ....  | RW   | User"].iter().map(|s| s.to_string()).collect();
        let p = parse_pages(&pages);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].addr, 0);
        assert_eq!(p[1].perm, "RW");
        assert_eq!(parse_found_key(&["[+] found valid key [ 4D494B52 ]".to_string()]).as_deref(), Some("4D494B52"));
        assert_eq!(flipper_hitag1_uid("Hitag1", &[1, 2, 3, 4]).as_deref(), Some("01020304"));
    }
}
