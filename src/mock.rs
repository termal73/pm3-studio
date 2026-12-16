//! Respuestas simuladas para el modo sin hardware (`PM3STUDIO_MOCK=1` o backend
//! "Simulado"). `hw version` y `hw tune` son capturas reales; las de tarjeta
//! presente reproducen el formato que imprime el cliente en el commit da509461b.

use crate::mifare::Dump;
use crate::parse::hf::MfcSize;

const HW_VERSION: &str = include_str!("../tests/samples/hw_version.ansi.txt");
const HW_TUNE: &str = include_str!("../tests/samples/hw_tune.ansi.txt");

pub const MOCK_UID: &str = "3AF73501";

fn strip_echo(s: &str) -> String {
    s.split_inclusive('\n')
        .filter(|l| !l.contains("pm3 -->") && !l.contains("remark:"))
        .collect()
}

const G: &str = "\x1b[32m";
const Y: &str = "\x1b[33m";
const C: &str = "\x1b[36m";
const R: &str = "\x1b[31m";
const N: &str = "\x1b[0m";

fn ok(s: &str) -> String {
    format!("[{G}+{N}] {s}\r\n")
}
fn info(s: &str) -> String {
    format!("[{Y}={N}] {s}\r\n")
}

/// Devuelve (salida, duración total simulada en ms).
pub fn respond(cmd: &str) -> (String, u64) {
    let c = cmd.trim();
    let words: Vec<&str> = c.split_whitespace().collect();
    let name = words.iter().take_while(|w| !w.starts_with('-')).copied().collect::<Vec<_>>().join(" ");
    match name.as_str() {
        "hw version" => (strip_echo(HW_VERSION), 200),
        "hw tune" => (strip_echo(HW_TUNE), 1500),
        "hw ping" => (ok("Ping sent with payload len 32") + &ok(&format!("Ping response {G}received{N} and content ( {G}ok{N} )")), 100),
        "lf search" => (lf_search(), 900),
        "lf em 410x reader" => (ok(&format!("EM 410x ID {G}0F0368568B{N}")), 400),
        "lf hid reader" => (
            ok(&format!("[H10301  ] HID H10301 26-bit                FC: {G}118{N}  CN: {G}1603{N}  parity ( {G}ok{N} )"))
                + &info(&format!("raw: {G}000000000000002006ec0c86{N}")),
            400,
        ),
        "lf t55xx detect" => (
            [
                info(&format!(" Chip type......... {G}T55x7{N}")),
                info(&format!(" Modulation........ {G}ASK{N}")),
                info(" Bit rate.......... 5 - RF/64"),
                info(" Inverted.......... No"),
                info(" Offset............ 33"),
                info(" Seq. terminator... Yes"),
                info(" Block0............ 00148040 (auto detect)"),
                info(" Downlink mode..... default/fixed bit length"),
                info(&format!(" Password set...... {G}No{N}")),
            ]
            .concat(),
            700,
        ),
        "lf t55xx dump" => (
            [
                info("Reading Page 0:"),
                info("blk | hex data | binary                           | ascii"),
                info("----+----------+----------------------------------+-------"),
                ok(" 00 | 00148040 | 00000000000101001000000001000000 | ..@."),
                ok(" 01 | FF83C03A | 11111111100000111100000000111010 | ...:"),
                ok(" 02 | 0D028C9A | 00001101000000101000110010011010 | ...."),
                ok(" 03 | 00000000 | 00000000000000000000000000000000 | ...."),
                ok(" 04 | 00000000 | 00000000000000000000000000000000 | ...."),
                ok(" 05 | 00000000 | 00000000000000000000000000000000 | ...."),
                ok(" 06 | 00000000 | 00000000000000000000000000000000 | ...."),
                ok(" 07 | 00000000 | 00000000000000000000000000000000 | ...."),
                info("Reading Page 1:"),
                ok(" 00 | 00148040 | 00000000000101001000000001000000 | ..@."),
                ok(" 01 | E0150A48 | 11100000000101010000101001001000 | ...H"),
                ok(" 02 | 2D782308 | 00101101011110000010001100001000 | -x#."),
                ok(" 03 | 00000000 | 00000000000000000000000000000000 | ...."),
            ]
            .concat(),
            1200,
        ),
        "hf search" => (hf_search(), 1400),
        "hf 14a info" => (hf_search(), 600),
        "hf mf autopwn" => (autopwn(), 5000),
        "hf mf mad" => (mad(), 300),
        "hf mf cgetblk" => (
            info("  # | data                                            | ascii")
                + &info("----+-------------------------------------------------+-----------------")
                + &info("  0 | 3A F7 35 01 F9 08 04 00 62 63 64 65 66 67 68 69 | :.5.....bcdefghi"),
            300,
        ),
        n if crate::hf::mock::handles(n) => crate::hf::mock::respond(c),
        "data num" => (ok("dec... 255") + &ok("hex... 0xFF") + &ok("bin... 0b11111111"), 50),
        _ if crate::transit::mock::respond(c).is_some() => crate::transit::mock::respond(c).unwrap_or_default(),
        _ => {
            if let Some(r) = crate::lf::mock::respond(&name, c) {
                return r;
            }
            if crate::commands::raw_line_is_destructive(c) {
                (info(&format!("{Y}(simulado){N} la orden de escritura no se ha enviado a ninguna tarjeta")), 600)
            } else {
                (info(&format!("{Y}(simulado){N} orden recibida: {c}")), 150)
            }
        }
    }
}

/// `hf mf mad -f` sobre el volcado de demostración (formato del cliente).
fn mad() -> String {
    let mut s = info(&format!("--- {C}MIFARE App Directory Information{N} ----------------"));
    s += &info("-----------------------------------------------------");
    s += &ok(&format!("Loaded file `hf-mf-{MOCK_UID}-dump.bin`"));
    s += &info("");
    s += &info(&format!("--- {C}MAD v1 details{N} -------------------------------"));
    s += &ok(&format!("Version..... {G}0x01{N}"));
    s += &ok(&format!("CRC8........ 0x6A ( {G}ok{N} )"));
    s += &info("");
    s += &info(&format!("--- {C}Listing sectors{N} --------------------------------"));
    s += &info(" 00 MAD v1");
    s += &info(&format!(" 01 [{G}E103{N}] NFC Forum - NDEF"));
    for sec in 2..8 {
        s += &info(&format!(" {sec:02} [{Y}E103{N}] continuation"));
    }
    for sec in 8..16 {
        s += &info(&format!(" {sec:02} [{G}0000{N}] free"));
    }
    s
}

fn lf_search() -> String {
    [
        format!("\r\n[{Y}={N}] Note: False Positives {Y}ARE{N} possible\r\n"),
        info(""),
        info(&format!("{C}Checking for known tags...{N}")),
        info(""),
        ok(&format!("EM 410x ID {G}0F0368568B{N}")),
        ok("EM410x ( RF/64 )"),
        info(&format!("-------- {C}Possible de-scramble patterns{N} ---------")),
        ok("Unique TAG ID      : F0C0166AD1"),
        info("HoneyWell IdentKey"),
        ok("    DEZ 8          : 06837899"),
        ok("    DEZ 10         : 0057169547"),
        ok(""),
        format!("\r\n[{G}+{N}] Valid {G}EM410x ID{N} found!\r\n"),
        "\r\n".into(),
        info("Searching for auth LF and special cases..."),
        ok(&format!("Chipset... {G}T55xx{N}")),
        format!("[{C}?{N}] Hint: use `{Y}lf t55xx{N}` commands\r\n"),
    ]
    .concat()
}

fn hf_search() -> String {
    [
        "\r\n".to_string(),
        ok(&format!(" UID: {G}3A F7 35 01{N}   ( ONUID, re-used )")),
        ok(&format!("ATQA: {G}00 04{N}")),
        ok(&format!(" SAK: {G}08 [2]{N}")),
        ok("Possible types:"),
        ok(&format!("   {Y}MIFARE Classic 1K{N}")),
        info(""),
        info("Proprietary non iso14443-4 card found"),
        info("RATS not supported"),
        ok(&format!("Magic capabilities... {G}Gen 1a{N}")),
        ok(&format!("Prng detection..... {G}weak{N}")),
        format!("[{C}?{N}] Hint: Use `{Y}hf mf c*{N}` magic commands\r\n"),
        format!("\r\n[{G}+{N}] Valid {G}ISO 14443-A tag{N} found\r\n\r\n"),
    ]
    .concat()
}

/// Volcado de ejemplo usado por el autopwn simulado.
pub fn mock_dump() -> Dump {
    let mut d = Dump::new(MfcSize::K1);
    let _ = d.set_block_hex(0, "3AF73501F90804006263646566676869");
    let _ = d.set_block_hex(1, "6A0103E103E103E103E103E103E103E1");
    let _ = d.set_block_hex(4, "0003E103E103E103E103E103E103E103");
    let _ = d.set_block_hex(8, "D2760000850101000000000000000000");
    for s in 0..16 {
        let t = crate::mifare::trailer_of(s);
        let trailer = if s < 4 {
            "A0A1A2A3A4A5787788C1B0B1B2B3B4B5"
        } else if s == 7 {
            "FFFFFFFFFFFF7F078800FFFFFFFFFFFF"
        } else {
            "FFFFFFFFFFFFFF078069FFFFFFFFFFFF"
        };
        let _ = d.set_block_hex(t, trailer);
    }
    d
}

fn autopwn() -> String {
    let dir = crate::platform::dumps_dir();
    let bin = dir.join(format!("hf-mf-{MOCK_UID}-dump.bin"));
    let json = dir.join(format!("hf-mf-{MOCK_UID}-dump.json"));
    let d = mock_dump();
    let _ = d.save(&bin);
    let _ = d.save(&json);
    let mut s = String::new();
    s += &info("MIFARE Classic EV1 card detected");
    s += &info(&format!("{C}target sector 0 key type A{N}"));
    s += &info(&format!("--- {C}Running strategy 1{N}"));
    s += &ok(&format!("Loaded {G}5{N} hardcoded keys"));
    for sec in 0..16usize {
        let key = if sec < 4 { "A0A1A2A3A4A5" } else { "FFFFFFFFFFFF" };
        s += &ok(&format!("Target sector {G}{sec:3}{N} key type {G}A{N} -- found valid key [ {G}{key}{N} ]"));
    }
    s += &info(&format!("--- {C}Enter nested key recovery mode{N} -----------------------------"));
    s += &info(&format!("Sector {Y}  0{N} key type {Y}B{N}"));
    for sec in 0..16usize {
        let key = if sec < 4 { "B0B1B2B3B4B5" } else { "FFFFFFFFFFFF" };
        s += &ok(&format!("Target sector {G}{sec:3}{N} key type {G}B{N} -- found valid key [ {G}{key}{N} ]"));
    }
    s += "\r\n";
    s += &ok("-----+-----+--------------+---+--------------+----");
    s += &ok(" Sec | Blk | key A        |res| key B        |res");
    s += &ok("-----+-----+--------------+---+--------------+----");
    for sec in 0..16usize {
        let (a, b) = if sec < 4 { ("A0A1A2A3A4A5", "B0B1B2B3B4B5") } else { ("FFFFFFFFFFFF", "FFFFFFFFFFFF") };
        s += &ok(&format!(" {sec:03} | {:03} | {G}{a}{N} | D | {G}{b}{N} | N ", sec * 4 + 3));
    }
    s += &ok("-----+-----+--------------+---+--------------+----");
    s += &ok(&format!("( {R}D{N}:Dictionary / {G}N{N}:nested )"));
    s += &info("transferring keys to simulator memory ( ok )");
    s += &info("dumping card content to emulator memory (Cmd Error: 04 can occur)");
    s += &info("downloading card content from emulator memory");
    s += &ok(&format!("Saved {Y}1024{N} bytes to binary file `{Y}{}{N}`", bin.display()));
    s += &ok(&format!("Saved to json file {Y}{}{N}", json.display()));
    s += &info(&format!("Autopwn execution time: {Y}5{N} seconds"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    #[test]
    fn mock_outputs_parse() {
        let lf = crate::parse::lf::parse_lf_search(&to_plain_lines(&respond("lf search").0));
        assert_eq!(lf.tags[0].id.as_deref(), Some("0F0368568B"));
        let hf = crate::parse::hf::parse_hf_search(&to_plain_lines(&respond("hf search").0));
        assert_eq!(hf.uid.as_deref(), Some("3A F7 35 01"));
        assert!(mock_dump().access(0).is_ok());
        assert!(mock_dump().access(7).is_ok());
    }
}
