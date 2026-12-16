//! Enmascarado de datos de pago (R-25, §2.4): PAN, pista 2 equivalente
//! (57/9F6B), pista 1 (56) y titular (5F20).
//!
//! `redact` se aplica a cualquier texto que se muestre o copie: salida del
//! cliente, consola, traza y portapapeles. Detecta:
//! - números de 13–19 dígitos que pasan Luhn (con o sin espacios/guiones);
//! - objetos TLV 5A/57/9F6B/56/5F20 dentro de secuencias hex (APDU en bruto);
//! - el árbol TLV que imprime el cliente (`--5a[08] '…':` y sus líneas de valor);
//! - las líneas `PAN…`, `CardHolder…`, `CVV / iCvv…` y `Trailing…` de `emv`.

const MASK: char = '•';

/// Etiquetas sensibles en el volcado TLV del cliente (`--5a[08] '…'`).
const SENSITIVE_TAGS: [&str; 5] = ["5a", "57", "9f6b", "56", "5f20"];

pub fn luhn_ok(digits: &str) -> bool {
    let d: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if d.len() < 12 {
        return false;
    }
    let sum: u32 = d.iter().rev().enumerate().map(|(i, &x)| if i % 2 == 1 { if x * 2 > 9 { x * 2 - 9 } else { x * 2 } } else { x }).sum();
    sum.is_multiple_of(10)
}

/// `•••• •••• •••• 1234` a partir de un PAN.
pub fn mask_pan(pan: &str) -> String {
    let d: String = pan.chars().filter(char::is_ascii_digit).collect();
    if d.len() < 4 {
        return "••••".into();
    }
    let groups = d.len().div_ceil(4);
    let mut out: Vec<String> = (0..groups - 1).map(|_| "••••".to_string()).collect();
    out.push(d[d.len() - 4..].to_string());
    out.join(" ")
}

/// Redacta un texto de varias líneas.
pub fn redact(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_sensitive: Option<usize> = None;
    for line in text.split('\n') {
        let low = line.to_lowercase();
        // Cabecera de nodo TLV del cliente: `--5a[08] 'Application Primary…':`.
        if let Some(p) = low.find("--") {
            let rest = &low[p + 2..];
            let tag: String = rest.trim_start().chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if !tag.is_empty() && rest.trim_start()[tag.len()..].starts_with('[') {
                if SENSITIVE_TAGS.contains(&tag.as_str()) {
                    in_sensitive = Some(p);
                    // La cabecera puede llevar el valor detrás (`String value '…'`).
                    out.push(mask_after(line, line.find(':').map(|x| x + 1).unwrap_or(line.len())));
                    continue;
                }
                in_sensitive = None;
            } else if let Some(indent) = in_sensitive
                && leading_ws_after_prefix(line) > indent
            {
                out.push(mask_after(line, value_start(line)));
                continue;
            } else {
                in_sensitive = None;
            }
        } else if let Some(indent) = in_sensitive {
            if leading_ws_after_prefix(line) > indent && !line.trim().is_empty() {
                out.push(mask_after(line, value_start(line)));
                continue;
            }
            in_sensitive = None;
        }
        out.push(redact_line(line));
    }
    out.join("\n")
}

/// Posición del primer carácter tras el prefijo `[=] ` y la sangría.
fn value_start(line: &str) -> usize {
    let base = prefix_len(line);
    base + line[base..].len() - line[base..].trim_start().len()
}

fn prefix_len(line: &str) -> usize {
    let t = line.trim_start();
    let off = line.len() - t.len();
    if t.starts_with('[')
        && let Some(e) = t.find(']')
        && e <= 10
    {
        return off + e + 1;
    }
    off
}

fn leading_ws_after_prefix(line: &str) -> usize {
    value_start(line)
}

fn mask_after(line: &str, from: usize) -> String {
    let from = from.min(line.len());
    let (a, b) = line.split_at(from);
    let masked: String = b.chars().map(|c| if c.is_whitespace() || c == '\r' { c } else { MASK }).collect();
    format!("{a}{masked}")
}

/// Filtro de la consola: enmascara salvo que el usuario haya pulsado
/// "Mostrar" en el panel EMV (solo dura la sesión).
pub fn console(reveal: bool, text: &str) -> std::borrow::Cow<'_, str> {
    if reveal {
        std::borrow::Cow::Borrowed(text)
    } else if text.contains('\n') {
        std::borrow::Cow::Owned(redact(text))
    } else {
        std::borrow::Cow::Owned(redact_line(text))
    }
}

/// Una línea suelta: campos con nombre, Luhn y TLV dentro del hex.
pub fn redact_line(line: &str) -> String {
    let t = crate::ansi::strip_level(line).trim_start();
    for (name, keep4) in [("PAN.", true), ("CardHolder.", false), ("CVV / iCvv", false), ("Trailing.", false), ("Cardholder name", false)] {
        if t.starts_with(name) {
            let p = line.find(name).unwrap_or(0) + name.len();
            let after = &line[p..];
            let vstart = p + after.find(|c: char| c != '.' && c != ' ' && c != ':').unwrap_or(after.len());
            if keep4 {
                let v = &line[vstart..];
                return format!("{}{}", &line[..vstart], mask_pan(v));
            }
            return mask_after(line, vstart);
        }
    }
    let l = mask_luhn(line);
    mask_hex_tlv(&l)
}

/// Sustituye secuencias de 13–19 dígitos (agrupadas o no) que pasan Luhn.
fn mask_luhn(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() && (i == 0 || !chars[i - 1].is_ascii_alphanumeric()) {
            // Avanza por dígitos con separadores simples ' ' o '-'.
            let mut j = i;
            let mut digits = String::new();
            let mut last_digit = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || ((chars[j] == ' ' || chars[j] == '-') && j + 1 < chars.len() && chars[j + 1].is_ascii_digit() && !digits.is_empty())) {
                if chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                    last_digit = j;
                }
                j += 1;
                if digits.len() > 19 {
                    break;
                }
            }
            let end_ok = last_digit + 1 >= chars.len() || !chars[last_digit + 1].is_ascii_alphanumeric();
            if (13..=19).contains(&digits.len()) && end_ok && luhn_ok(&digits) {
                out.push_str(&mask_pan(&digits));
                i = last_digit + 1;
                continue;
            }
            // No es un PAN: copia el primer dígito y sigue.
            out.push(chars[i]);
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Dentro de secuencias hex (con o sin espacios) busca 5A/57/9F6B/56/5F20
/// con una longitud plausible y tapa el valor.
fn mask_hex_tlv(s: &str) -> String {
    // Posiciones (en la cadena) de cada nibble hex de una racha.
    let chars: Vec<char> = s.chars().collect();
    let mut out = chars.clone();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let mut pos = Vec::new();
        let mut j = i;
        while j < chars.len() && (chars[j].is_ascii_hexdigit() || (chars[j] == ' ' && j + 1 < chars.len() && chars[j + 1].is_ascii_hexdigit())) {
            if chars[j].is_ascii_hexdigit() {
                pos.push(j);
            }
            j += 1;
        }
        if pos.len() >= 12 && pos.len() % 2 == 0 {
            let nib: String = pos.iter().map(|&p| chars[p]).collect();
            if let Some(bytes) = super::unhex(&nib) {
                for (start, len) in sensitive_spans(&bytes) {
                    for k in start * 2..(start + len) * 2 {
                        if let Some(&p) = pos.get(k) {
                            out[p] = MASK;
                        }
                    }
                }
            }
        }
        i = j.max(i + 1);
    }
    out.into_iter().collect()
}

/// (inicio, longitud) en bytes de los valores sensibles de un buffer.
pub fn sensitive_spans(b: &[u8]) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut i = 0;
    while i + 2 < b.len() {
        let (tag_len, kind) = match (b[i], b.get(i + 1).copied().unwrap_or(0)) {
            (0x9F, 0x6B) => (2, 57u16),
            (0x5F, 0x20) => (2, 0x5F20),
            (0x5A, _) => (1, 0x5A),
            (0x57, _) => (1, 57),
            (0x56, _) => (1, 0x56),
            _ => {
                i += 1;
                continue;
            }
        };
        let len = b[i + tag_len] as usize;
        let start = i + tag_len + 1;
        let Some(val) = b.get(start..start + len) else {
            i += 1;
            continue;
        };
        let bcd = |x: &[u8]| x.iter().all(|y| (y >> 4) <= 9 || (y >> 4) == 0xD || (y >> 4) == 0xF) && x.iter().all(|y| (y & 0xF) <= 9 || (y & 0xF) == 0xD || (y & 0xF) == 0xF);
        let ok = match kind {
            0x5A => (6..=10).contains(&len) && bcd(val),
            57 => (8..=19).contains(&len) && bcd(val) && val.iter().any(|y| y >> 4 == 0xD || y & 0xF == 0xD),
            0x56 => (10..=76).contains(&len) && val.first() == Some(&b'B'),
            _ => (2..=26).contains(&len) && val.iter().all(|c| (0x20..0x7F).contains(c)),
        };
        if ok {
            v.push((start, len));
            i = start + len;
        } else {
            i += 1;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    // Todos los PAN de estas pruebas son números de prueba públicos (Visa 4111…).
    #[test]
    fn console_filter() {
        let l = "[=] PAN...................... 4111 1111 1111 1111";
        assert_eq!(console(true, l), l);
        assert!(console(false, l).ends_with("•••• •••• •••• 1111"));
        assert!(!console(false, &format!("{l}\n[=] otra")).contains("4111 1111 1111 1111"));
    }

    #[test]
    fn luhn_and_pan() {
        assert!(luhn_ok("4111111111111111"));
        assert!(!luhn_ok("4111111111111112"));
        assert_eq!(mask_pan("4111 1111 1111 1111"), "•••• •••• •••• 1111");
        assert_eq!(redact_line("PAN 4111111111111111 found"), "PAN •••• •••• •••• 1111 found");
        assert_eq!(redact_line("card 4111-1111-1111-1111."), "card •••• •••• •••• 1111.");
        // Números largos que no pasan Luhn (UID, contadores) no se tocan.
        assert_eq!(redact_line("serial 1234567890123456"), "serial 1234567890123456");
    }

    #[test]
    fn client_summary_lines() {
        assert_eq!(redact_line("[=] PAN...................... 4111 1111 1111 1111"), "[=] PAN...................... •••• •••• •••• 1111");
        assert_eq!(redact_line("[=] CardHolder............... DOE/JOHN"), "[=] CardHolder............... ••••••••");
        assert_eq!(redact_line("[=] CVV / iCvv............... 123"), "[=] CVV / iCvv............... •••");
        assert_eq!(redact_line("[=] Expiry date.............. 2512 ( 12/25 )"), "[=] Expiry date.............. 2512 ( 12/25 )");
    }

    #[test]
    fn raw_apdu_hex() {
        // READ RECORD con 57 (pista 2) y 5F20 (titular) en hex seguido y con espacios.
        let rec = "<<< 702057114111111111111111D2512201123456789F5F200A444F452F4A4F484E20209000";
        let r = redact_line(rec);
        assert!(!r.contains("4111111111111111"));
        assert!(!r.contains("444F452F4A4F484E"));
        assert!(r.starts_with("<<< 70205711•"));
        assert!(r.contains("5F200A•"));
        assert!(r.ends_with("9000"));
        let spaced = "5A 08 41 11 11 11 11 11 11 11 5F 24 03 25 12 31";
        let r = redact_line(spaced);
        assert!(r.starts_with("5A 08 ••"));
        assert!(r.ends_with("5F 24 03 25 12 31"));
    }

    #[test]
    fn tlv_tree_from_client() {
        let tree = "[=] -------------------- TLV decoded --------------------\n\
[=]     --70[2b] 'Record Template (EMV Proprietary)':\n\
[=]         --57[13] 'Track 2 Equivalent Data':\n\
[=]             41 11 11 11 11 11 11 11 D2 51 22 01 12 34 56 78 | A.......\n\
[=]             90 0F                                           | ..\n\
[=]         --5f20[0a] 'Cardholder Name': String value '444F452F4A4F484E2020'\n\
[=]             44 4F 45 2F 4A 4F 48 4E 20 20 | DOE/JOHN\n\
[=]         --5f24[03] 'Application Expiration Date':\n\
[=]             25 12 31 | %.1";
        let r = redact(tree);
        assert!(!r.contains("41 11 11"));
        assert!(!r.contains("DOE/JOHN"));
        assert!(!r.contains("444F452F"));
        assert!(r.contains("--57[13] 'Track 2 Equivalent Data':"));
        assert!(r.contains("25 12 31 | %.1"));
        assert!(r.contains("--70[2b]"));
    }
}
