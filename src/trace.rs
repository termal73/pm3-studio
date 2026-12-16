//! Análisis de la salida de `trace list` (cliente RRG, `client/src/cmdtrace.c`
//! en el commit da509461b): una fila por trama con tiempos, origen, bytes,
//! estado del CRC y anotación. Las tramas largas ocupan varias líneas (18 bytes
//! por línea) y las de MIFARE descifradas llevan `*` en la columna de origen.

/// Origen de la trama.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src {
    Reader,
    Tag,
    /// Datos descifrados por el cliente (crypto1) bajo la trama anterior.
    Decrypted,
}

/// Columna CRC tal como la imprime el cliente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crc {
    None,
    Ok,
    Fail,
    /// "A ok"/"B ok" (iClass y similares).
    PartOk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceRow {
    /// Inicio y fin (o hueco y duración con `-r`), en la unidad de la lista.
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub src: Src,
    pub bytes: Vec<u8>,
    /// Texto original de la columna de datos (con `!` de paridad, `(7)` de bits…).
    pub data: String,
    pub crc: Crc,
    pub annotation: String,
    /// Algún byte con error de paridad (`!`).
    pub parity_error: bool,
}

impl TraceRow {
    pub fn hex(&self) -> String {
        self.bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn parse_crc(s: &str) -> Crc {
    match s.trim() {
        "ok" => Crc::Ok,
        "!!" => Crc::Fail,
        "A ok" | "B ok" => Crc::PartOk,
        _ => Crc::None,
    }
}

/// Bytes de la columna de datos. Ignora marcas de paridad, bits cortos y los
/// corchetes que el cliente pone en el CRC cuando no hay colores.
fn data_bytes(s: &str) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut parity = false;
    for tok in s.split_whitespace() {
        // Hitag: "26: 18" lleva delante el número de bits.
        if tok.ends_with(':') {
            continue;
        }
        let t = tok.trim_matches(|c| c == '[' || c == ']');
        if t.contains('!') {
            parity = true;
        }
        let hex: String = t.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() == 2
            && let Ok(b) = u8::from_str_radix(&hex, 16)
        {
            out.push(b);
        }
    }
    (out, parity)
}

fn is_separator(l: &str) -> bool {
    l.starts_with("------------+")
}

/// Convierte las líneas de `trace list` (ya sin ANSI) en filas.
pub fn parse_trace_list(lines: &[String]) -> Vec<TraceRow> {
    let mut rows: Vec<TraceRow> = Vec::new();
    let mut in_table = false;
    for raw in lines {
        let l = crate::ansi::strip_level(raw).trim_end();
        if is_separator(l.trim_start()) {
            in_table = true;
            continue;
        }
        if !in_table {
            continue;
        }
        let cols: Vec<&str> = l.split('|').collect();
        if cols.len() < 6 {
            // La tabla termina con una línea vacía o un mensaje del cliente.
            if !l.trim().is_empty() {
                in_table = false;
            }
            continue;
        }
        let (start, end, src, data, crc) = (
            cols[0].trim(),
            cols[1].trim(),
            cols[2].trim(),
            cols[3],
            cols[4],
        );
        let annotation = cols[5..].join("|").trim().to_string();
        let (bytes, parity) = data_bytes(data);
        if src.is_empty() && start.is_empty() {
            // Continuación de la trama anterior (más de 18 bytes).
            if let Some(last) = rows.last_mut() {
                last.bytes.extend(bytes);
                last.data.push(' ');
                last.data.push_str(data.trim());
                last.parity_error |= parity;
                if parse_crc(crc) != Crc::None {
                    last.crc = parse_crc(crc);
                }
                if !annotation.is_empty() {
                    if !last.annotation.is_empty() {
                        last.annotation.push(' ');
                    }
                    last.annotation.push_str(&annotation);
                }
            }
            continue;
        }
        let src = match src {
            "Rdr" => Src::Reader,
            "Tag" => Src::Tag,
            "*" => Src::Decrypted,
            _ => continue,
        };
        rows.push(TraceRow {
            start: start.parse().ok(),
            end: end.parse().ok(),
            src,
            bytes,
            data: data.trim().to_string(),
            crc: parse_crc(crc),
            annotation,
            parity_error: parity,
        });
    }
    rows
}

/// Protocolos que acepta `trace list -t`, sacados de los ejemplos del catálogo
/// (`trace list -t 14a -> interpret as ISO14443-A`). (código, descripción)
pub fn protocols(cat: &crate::commands::Catalog) -> Vec<(String, String)> {
    let Some(c) = cat.get("trace list") else {
        return Vec::new();
    };
    let mut v: Vec<(String, String)> = Vec::new();
    for (line, desc) in c.examples() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w.len() == 4
            && w[2] == "-t"
            && desc.starts_with("interpret as")
            && !v.iter().any(|(p, _)| p == w[3])
        {
            v.push((
                w[3].to_string(),
                desc.trim_start_matches("interpret as").trim().to_string(),
            ));
        } else if w.len() == 4
            && w[2] == "-t"
            && w[3] == "raw"
            && !v.iter().any(|(p, _)| p == "raw")
        {
            v.insert(0, ("raw".into(), desc));
        }
    }
    v
}

/// Filtro de la tabla.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub text: String,
    pub reader: bool,
    pub tag: bool,
    pub only_crc_fail: bool,
}

impl Filter {
    pub fn all() -> Filter {
        Filter {
            text: String::new(),
            reader: true,
            tag: true,
            only_crc_fail: false,
        }
    }
    pub fn accepts(&self, r: &TraceRow) -> bool {
        let src_ok = match r.src {
            Src::Reader => self.reader,
            Src::Tag | Src::Decrypted => self.tag,
        };
        if !src_ok || (self.only_crc_fail && r.crc != Crc::Fail && !r.parity_error) {
            return false;
        }
        let q = self.text.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        let compact_q: String = q.chars().filter(|c| !c.is_whitespace()).collect();
        let compact_hex: String = r
            .hex()
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        r.annotation.to_lowercase().contains(&q) || compact_hex.contains(&compact_q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        crate::ansi::to_plain_lines(s)
    }

    /// Formato exacto de `trace list -t 14a` (anchuras de cmdtrace.c: 10 dígitos,
    /// datos rellenos a 72, CRC de 4 caracteres) con colores ANSI como en la sesión.
    const SAMPLE_14A: &str = "\x1b[32m[+]\x1b[0m Recorded activity ( \x1b[33m151\x1b[0m bytes )\r\n\
[=] start = start of start frame. end = end of frame. src = source of transfer.\r\n\
\r\n\
      Start |        End | Src | Data (! denotes parity error)                                           | CRC | Annotation\r\n\
------------+------------+-----+-------------------------------------------------------------------------+-----+--------------------\r\n\
\x1b[33m          0\x1b[0m | \x1b[33m      1056\x1b[0m | \x1b[33mRdr\x1b[0m |\x1b[33m26(7)                                                                   \x1b[0m | \x1b[33m    \x1b[0m| \x1b[33mREQA\x1b[0m\r\n\
       2228 |       4596 | Tag |04  00                                                                    |     | \r\n\
\x1b[33m       7040\x1b[0m | \x1b[33m      9504\x1b[0m | \x1b[33mRdr\x1b[0m |\x1b[33m93  20                                                                  \x1b[0m | \x1b[33m    \x1b[0m| \x1b[33mANTICOLL\x1b[0m\r\n\
      10676 |      16564 | Tag |3A  F7  35  01  F9                                                      |     | \r\n\
\x1b[33m      18048\x1b[0m | \x1b[33m      28512\x1b[0m | \x1b[33mRdr\x1b[0m |\x1b[33m93  70  3A  F7  35  01  F9 \x1b[32m 6E  C3\x1b[0m                                     \x1b[0m | \x1b[33m\x1b[32m ok \x1b[0m\x1b[0m| \x1b[33mSELECT_UID\x1b[0m\r\n\
      29684 |      33268 | Tag |08 \x1b[32m B6  DD\x1b[0m                                                              | \x1b[32m ok \x1b[0m| \r\n\
\x1b[33m      34560\x1b[0m | \x1b[33m      39264\x1b[0m | \x1b[33mRdr\x1b[0m |\x1b[33m60  00  F5  7B                                                          \x1b[0m | \x1b[33m\x1b[32m ok \x1b[0m\x1b[0m| \x1b[33mAUTH-A(0)\x1b[0m\r\n\
      40500 |      45172 | Tag |A2! 3B  6F  1D                                                         | \x1b[31m !! \x1b[0m| \r\n\
      50000 |      70000 | Tag |00  01  02  03  04  05  06  07  08  09  0A  0B  0C  0D  0E  0F  10  11  |     | \r\n\
            |            |     |12  13                                                                  | \x1b[32m ok \x1b[0m| \r\n\
            |            |  *  |00  01  02  03                                                          |  ok | READBLOCK(4)\r\n\
\r\n\
\x1b[32m[+]\x1b[0m done\r\n";

    #[test]
    fn parses_14a_trace() {
        let rows = parse_trace_list(&lines(SAMPLE_14A));
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0].src, Src::Reader);
        assert_eq!(rows[0].bytes, vec![0x26]);
        assert_eq!(rows[0].annotation, "REQA");
        assert_eq!(rows[0].start, Some(0.0));
        assert_eq!(rows[0].end, Some(1056.0));
        assert_eq!(rows[1].src, Src::Tag);
        assert_eq!(rows[1].hex(), "04 00");
        assert_eq!(rows[4].crc, Crc::Ok);
        assert_eq!(rows[4].bytes.len(), 9);
        assert_eq!(rows[6].annotation, "AUTH-A(0)");
        assert!(rows[7].parity_error);
        assert_eq!(rows[7].crc, Crc::Fail);
        // Trama de 20 bytes repartida en dos líneas.
        assert_eq!(rows[8].bytes.len(), 20);
        assert_eq!(rows[8].crc, Crc::Ok);
        assert_eq!(rows[9].src, Src::Decrypted);
        assert_eq!(rows[9].annotation, "READBLOCK(4)");
    }

    #[test]
    fn microsecond_times_and_no_color_crc() {
        let s = "      Start |        End | Src | Data (! denotes parity error)                                           | CRC | Annotation\n\
------------+------------+-----+-------------------------------------------------------------------------+-----+--------------------\n\
        0.0 |       77.9 | Rdr |0A  00 [00  A0]                                                          |  ok | I-BLOCK\n\
      100.5 |      200.0 | Tag |0A  00 [90  00]                                                          |  !! | \n";
        let rows = parse_trace_list(&lines(s));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].bytes, vec![0x0A, 0x00, 0x00, 0xA0]);
        assert_eq!(rows[1].start, Some(100.5));
        assert_eq!(rows[1].crc, Crc::Fail);
    }

    #[test]
    fn empty_trace_and_garbage() {
        assert!(parse_trace_list(&lines("[!] trace buffer is empty\n")).is_empty());
        assert!(parse_trace_list(&[]).is_empty());
    }

    #[test]
    fn filter_rows() {
        let rows = parse_trace_list(&lines(SAMPLE_14A));
        let mut f = Filter::all();
        assert_eq!(rows.iter().filter(|r| f.accepts(r)).count(), 10);
        f.reader = false;
        assert_eq!(rows.iter().filter(|r| f.accepts(r)).count(), 6);
        f = Filter::all();
        f.text = "select".into();
        assert_eq!(rows.iter().filter(|r| f.accepts(r)).count(), 1);
        f.text = "3af7".into();
        assert_eq!(rows.iter().filter(|r| f.accepts(r)).count(), 2);
        f = Filter::all();
        f.only_crc_fail = true;
        assert_eq!(rows.iter().filter(|r| f.accepts(r)).count(), 1);
    }

    #[test]
    fn protocols_from_catalog() {
        let p = protocols(&crate::commands::Catalog::bundled());
        let codes: Vec<&str> = p.iter().map(|(c, _)| c.as_str()).collect();
        for want in [
            "raw", "14a", "14b", "15", "7816", "calypso", "des", "felica", "iclass", "legic", "mf",
            "topaz",
        ] {
            assert!(codes.contains(&want), "{want}: {codes:?}");
        }
    }
}
