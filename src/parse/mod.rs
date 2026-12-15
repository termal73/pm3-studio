//! Intérpretes de la salida textual del cliente `proxmark3`.
//! Todos trabajan sobre líneas de texto plano (ver [`crate::ansi::to_plain_lines`]).

pub mod hf;
pub mod hw;
pub mod lf;

use crate::ansi::strip_level;

/// Separa `Clave....... valor` o `Clave: valor` en (clave, valor).
pub fn kv(line: &str) -> Option<(String, String)> {
    let s = strip_level(line).trim();
    let s = s.trim_start_matches("--=").trim();
    if let Some(pos) = s.find("..") {
        let key = s[..pos].trim();
        let rest = s[pos..].trim_start_matches('.').trim();
        if !key.is_empty() {
            return Some((key.to_string(), rest.to_string()));
        }
    }
    if let Some(pos) = s.find(": ") {
        let key = s[..pos].trim();
        if !key.is_empty() && key.len() < 40 {
            return Some((key.to_string(), s[pos + 2..].trim().to_string()));
        }
    }
    None
}

/// Extrae bytes hex de un texto tipo `01 02 0A FF` (tokens de 2 dígitos hex).
pub fn hex_tokens(s: &str) -> String {
    s.split_whitespace()
        .take_while(|t| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .collect::<Vec<_>>()
        .join("")
}

/// Primer número decimal (con punto) que aparece en `s`.
pub fn first_number(s: &str) -> Option<f32> {
    let mut start = None;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() {
            if start.is_none() {
                start = Some(i);
            }
        } else if c != '.' && start.is_some() {
            return s[start?..i].trim_end_matches('.').parse().ok();
        }
    }
    start.and_then(|st| s[st..].trim_end_matches('.').parse().ok())
}

/// Fragmento entre comillas invertidas `...` (rutas de ficheros guardados).
pub fn backticked(s: &str) -> Option<String> {
    let a = s.find('`')?;
    let b = s[a + 1..].find('`')?;
    Some(s[a + 1..a + 1 + b].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_variants() {
        assert_eq!(
            kv("  Compiler.................. MinGW-w64 16.1.0"),
            Some(("Compiler".into(), "MinGW-w64 16.1.0".into()))
        );
        assert_eq!(
            kv("  --= uC: AT91SAM7S512 Rev B"),
            Some(("uC".into(), "AT91SAM7S512 Rev B".into()))
        );
        assert_eq!(kv("[+]  UID: 01 02 03 04"), Some(("UID".into(), "01 02 03 04".into())));
    }

    #[test]
    fn numbers() {
        assert_eq!(first_number("125.00 kHz ........... 40.98 V"), Some(125.0));
        assert_eq!(first_number("x 40.98 V"), Some(40.98));
        assert_eq!(hex_tokens("01 0A FF  ( ONUID )"), "010AFF");
    }
}
