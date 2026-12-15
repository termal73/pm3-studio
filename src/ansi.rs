//! Procesado de la salida del cliente: secuencias ANSI, retornos de carro de los
//! "spinners" (`[/] 59`) y conversión a líneas con estilo o a texto plano.

/// Color lógico (independiente del tema) que el cliente pide vía ANSI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    Dim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Tone,
    pub bg: Option<Tone>,
    pub bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub spans: Vec<Span>,
}

impl Line {
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn push(&mut self, c: char, style: Style) {
        match self.spans.last_mut() {
            Some(last) if last.style == style => last.text.push(c),
            _ => self.spans.push(Span { text: c.to_string(), style }),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.spans.iter().all(|s| s.text.is_empty())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EscState {
    Text,
    Esc,
    Csi,
}

/// Terminal mínimo: interpreta SGR, `\r` y `\n`. Las secuencias CSI distintas de
/// SGR (borrado de línea, cursor) se descartan sin imprimir.
pub struct Terminal {
    lines: Vec<Line>,
    current: Line,
    style: Style,
    cr_pending: bool,
    state: EscState,
    csi: String,
    pending_utf8: Vec<u8>,
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new()
    }
}

impl Terminal {
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            current: Line::default(),
            style: Style::default(),
            cr_pending: false,
            state: EscState::Text,
            csi: String::new(),
            pending_utf8: Vec::new(),
        }
    }

    /// Alimenta bytes crudos (UTF-8 con posibles bytes sueltos de Latin-1).
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut buf = std::mem::take(&mut self.pending_utf8);
        buf.extend_from_slice(bytes);
        let mut i = 0;
        while i < buf.len() {
            match std::str::from_utf8(&buf[i..]) {
                Ok(s) => {
                    let s = s.to_owned();
                    self.feed_str(&s);
                    i = buf.len();
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    let s = std::str::from_utf8(&buf[i..i + valid]).unwrap_or_default().to_owned();
                    self.feed_str(&s);
                    i += valid;
                    match e.error_len() {
                        Some(n) => {
                            // Byte inválido: se interpreta como Latin-1 (el cliente imprime
                            // algunos textos en la página de códigos de Windows).
                            for b in &buf[i..i + n] {
                                self.feed_char(char::from(*b));
                            }
                            i += n;
                        }
                        None => {
                            // Secuencia UTF-8 incompleta al final: esperar al siguiente bloque.
                            self.pending_utf8 = buf[i..].to_vec();
                            return;
                        }
                    }
                }
            }
        }
    }

    pub fn feed_str(&mut self, s: &str) {
        for c in s.chars() {
            self.feed_char(c);
        }
    }

    fn feed_char(&mut self, c: char) {
        match self.state {
            EscState::Esc => {
                if c == '[' {
                    self.state = EscState::Csi;
                    self.csi.clear();
                } else {
                    self.state = EscState::Text;
                }
            }
            EscState::Csi => {
                if c.is_ascii_alphabetic() || c == '@' || c == '~' {
                    if c == 'm' {
                        self.apply_sgr();
                    } else if c == 'K' && self.cr_pending {
                        // `\r\x1b[K`: borrar la línea actual.
                        self.current = Line::default();
                        self.cr_pending = false;
                    }
                    self.state = EscState::Text;
                } else {
                    self.csi.push(c);
                }
            }
            EscState::Text => match c {
                '\x1b' => self.state = EscState::Esc,
                '\n' => {
                    self.cr_pending = false;
                    let line = std::mem::take(&mut self.current);
                    self.lines.push(line);
                }
                '\r' => self.cr_pending = true,
                '\x07' | '\x08' | '\0' => {}
                _ => {
                    if self.cr_pending {
                        self.current = Line::default();
                        self.cr_pending = false;
                    }
                    let c = if c == '\t' { ' ' } else { c };
                    self.current.push(c, self.style);
                }
            },
        }
    }

    fn apply_sgr(&mut self) {
        let params: Vec<u32> = if self.csi.is_empty() {
            vec![0]
        } else {
            self.csi.split(';').map(|p| p.parse().unwrap_or(0)).collect()
        };
        for p in params {
            match p {
                0 => self.style = Style::default(),
                1 => self.style.bold = true,
                2 => self.style.fg = Tone::Dim,
                22 => self.style.bold = false,
                30 | 90 => self.style.fg = Tone::Dim,
                31 | 91 => self.style.fg = Tone::Red,
                32 | 92 => self.style.fg = Tone::Green,
                33 | 93 => self.style.fg = Tone::Yellow,
                34 | 94 => self.style.fg = Tone::Blue,
                35 | 95 => self.style.fg = Tone::Magenta,
                36 | 96 => self.style.fg = Tone::Cyan,
                37 | 97 => self.style.fg = Tone::White,
                39 => self.style.fg = Tone::Normal,
                41 => self.style.bg = Some(Tone::Red),
                42 => self.style.bg = Some(Tone::Green),
                43 => self.style.bg = Some(Tone::Yellow),
                44 => self.style.bg = Some(Tone::Blue),
                45 => self.style.bg = Some(Tone::Magenta),
                46 => self.style.bg = Some(Tone::Cyan),
                49 => self.style.bg = None,
                _ => {}
            }
        }
    }

    /// Líneas completas (terminadas en `\n`), sin las líneas de spinner.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Línea en curso (p. ej. el texto de un spinner "Searching for ...").
    pub fn partial(&self) -> &Line {
        &self.current
    }

    /// Extrae las líneas completas acumuladas, descartando spinners.
    pub fn take_lines(&mut self) -> Vec<Line> {
        std::mem::take(&mut self.lines)
            .into_iter()
            .filter(|l| !is_spinner_line(&l.plain()))
            .collect()
    }
}

/// `[/] 59`, `[|] Searching...`, `[-]` solos: restos de animaciones.
pub fn is_spinner_line(s: &str) -> bool {
    let t = s.trim_start();
    let b = t.as_bytes();
    if b.len() >= 3 && b[0] == b'[' && b[2] == b']' && matches!(b[1], b'/' | b'|' | b'\\' | b'-') {
        let rest = t[3..].trim();
        // "[-] <texto>" también es el prefijo de FAILED; solo se descartan los que
        // son un contador numérico o vacío, o las búsquedas animadas.
        return rest.is_empty()
            || rest.chars().all(|c| c.is_ascii_digit() || c == ' ')
            || (b[1] != b'-' && rest.starts_with("Searching for"))
            || (rest.starts_with("Searching for") && rest.ends_with("..."));
    }
    false
}

/// Convierte salida cruda en líneas de texto plano (sin ANSI, CR resueltos).
pub fn to_plain_lines(raw: &str) -> Vec<String> {
    to_styled_lines(raw).into_iter().map(|l| l.plain()).collect()
}

/// Igual que [`to_plain_lines`] pero conservando estilos.
pub fn to_styled_lines(raw: &str) -> Vec<Line> {
    let mut t = Terminal::new();
    t.feed_str(raw);
    if !t.partial().is_empty() {
        t.feed_str("\n");
    }
    t.take_lines()
}

/// Quita el prefijo de nivel `[+] `, `[=] `, `[!] `, `[-] `, `[?] `, `[#] `, `[!!] `.
pub fn strip_level(s: &str) -> &str {
    let t = s.trim_start();
    for p in ["[+] ", "[=] ", "[!] ", "[-] ", "[?] ", "[#] ", "[!!] ", "[+]", "[=]", "[!]", "[-]", "[!!]"] {
        if let Some(r) = t.strip_prefix(p) {
            return r;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_and_spinner() {
        let raw = "[\x1b[32m+\x1b[0m] 125.00 kHz ........... \x1b[33m40.98\x1b[0m V\r\n\r\x1b[33m[\\]\x1b[0m 20\r\x1b[33m[|]\x1b[0m 19\r\n";
        let lines = to_styled_lines(raw);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].plain(), "[+] 125.00 kHz ........... 40.98 V");
        assert_eq!(lines[0].spans[1].style.fg, Tone::Green);
        assert!(lines[0].spans.iter().any(|s| s.text == "40.98" && s.style.fg == Tone::Yellow));
    }

    #[test]
    fn cr_overwrite_keeps_last() {
        let lines = to_plain_lines("\r[|] Searching for Topaz tag...\r[!] No known/supported 13.56 MHz tags found\r\n");
        assert_eq!(lines, vec!["[!] No known/supported 13.56 MHz tags found".to_string()]);
    }

    #[test]
    fn utf8_split_across_chunks() {
        let mut t = Terminal::new();
        let s = "µ\n".as_bytes();
        t.feed(&s[..1]);
        t.feed(&s[1..]);
        assert_eq!(t.take_lines()[0].plain(), "µ");
    }

    #[test]
    fn latin1_fallback() {
        let mut t = Terminal::new();
        t.feed(b"Hitag \xb5/8265\n");
        assert_eq!(t.take_lines()[0].plain(), "Hitag µ/8265");
    }

    #[test]
    fn failed_prefix_not_spinner() {
        assert!(!is_spinner_line("[-] No known 125/134 kHz tags found!"));
        assert!(is_spinner_line("[-]  9"));
        assert!(is_spinner_line("[/] 59"));
    }

    #[test]
    fn strip_levels() {
        assert_eq!(strip_level("[+] UID: 01 02"), "UID: 01 02");
        assert_eq!(strip_level("[!!] Note"), "Note");
    }
}
