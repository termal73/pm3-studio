//! Respuestas simuladas de las órdenes HF del paquete A (`PM3GUI_MOCK=1` y
//! capturas e2e). Reproducen el formato del cliente da509461b con datos
//! sintéticos: UID inventados, PAN de prueba público 4111…, nada real.

/// ¿Tiene respuesta simulada propia?
pub fn handles(name: &str) -> bool {
    respond_name(name, "").is_some()
}

pub fn respond(cmd: &str) -> (String, u64) {
    let name: String = cmd.split_whitespace().take_while(|w| !w.starts_with('-')).collect::<Vec<_>>().join(" ");
    respond_name(&name, cmd).unwrap_or_default()
}

fn lines(v: &[&str]) -> String {
    v.iter().map(|l| format!("{l}\r\n")).collect()
}

fn respond_name(name: &str, cmd: &str) -> Option<(String, u64)> {
    Some(match name {
        "hf mf info" => (
            lines(&[
                "[=] --- ISO14443-a Information -----------------------------",
                "[+]  UID: 3A F7 35 01 ",
                "[+] ATQA: 00 04",
                "[+]  SAK: 08 [2]",
                "[=] --- Keys Information",
                "[+] Sector 0 key A... FFFFFFFFFFFF",
                "[+] Block 0.......... 3AF73501F90804006263646566676869 | bcdefghi",
                "[=] --- Fingerprint",
                "[+] NXP MF1ICS5004",
                "[=] --- Magic Tag Information",
                "[+] Magic capabilities... Gen 1a",
                "[=] --- PRNG Information",
                "[+] Prng....... weak",
            ]),
            700,
        ),
        "hf mfu info" => (super::mfu::INFO_NTAG215.replace('\n', "\r\n"), 600),
        "hf mfu dump" => {
            let mut v = vec!["[=] MFU dump file information".to_string(), "[=] ---------------------------------------".to_string(), "[=] block#   | data        |lck| ascii".to_string(), "[=] ---------+-------------+---+------".to_string()];
            let pages: [[u8; 4]; 8] = [[0x04, 0xB2, 0xA7, 0x99], [0xAA, 0x3F, 0x4F, 0x80], [0x5A, 0x48, 0x00, 0x00], [0xE1, 0x10, 0x3E, 0x00], [0x03, 0x0C, 0xD1, 0x01], [0x08, 0x55, 0x04, 0x65], [0x78, 0x2E, 0x6F, 0x72], [0x67, 0xFE, 0x00, 0x00]];
            for i in 0..135usize {
                let p = pages.get(i).copied().unwrap_or(match i {
                    130 => [0x00, 0x00, 0x00, 0xBD],
                    131 => [0x04, 0x00, 0x00, 0xFF],
                    132 => [0x00, 0x05, 0x00, 0x00],
                    _ => [0; 4],
                });
                v.push(format!("[=] {i:3}/0x{i:02X} | {} | 0 | {}", super::hex_spaced(&p), super::ascii(&p)));
            }
            (v.iter().map(|l| format!("{l}\r\n")).collect(), 1800)
        }
        "hf mfu pwdgen" => (std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/hf/mfu_pwdgen.ansi.txt")).unwrap_or_default(), 100),
        "hf 14a apdu" => {
            // SELECT PPSE → FCI sintética (Visa, AID de prueba pública).
            let req = cmd.split("-d").nth(1).map(|x| x.trim().to_string()).unwrap_or_default();
            (lines(&[&format!("[+] >>> {req}"), "[+] <<< 6F29840E325041592E5359532E4444463031A517BF0C1461124F07A0000000031010500456495341870101 | o)..2PAY.SYS.DDF01", "[+] <<< status: 90 00 - Command successfully executed (OK)."]), 400)
        }
        "emv pse" => (lines(&["[+] >>>> 00 A4 04 00 0E 32 50 41 59 2E 53 59 53 2E 44 44 46 30 31 00", "[+] <<<< 6F 29 84 0E 32 50 41 59 2E 53 59 53 2E 44 44 46 30 31 A5 17 BF 0C 14 61 12 4F 07 A0 00 00 00 03 10 10 50 04 56 49 53 41 87 01 01 90 00", "[+] A0000000031010"]), 600),
        "emv select" => (lines(&["[+] >>>> 00 A4 04 00 07 A0 00 00 00 03 10 10 00", "[+] <<<< 6F 1E 84 07 A0 00 00 00 03 10 10 A5 13 50 04 56 49 53 41 9F 38 03 9F 66 04 5F 2D 02 65 73 87 01 01 90 00"]), 400),
        "emv gpo" => (lines(&["[+] >>>> 80 A8 00 00 06 83 04 00 00 00 00 00", "[+] <<<< 77 12 82 02 39 80 94 04 08 01 02 00 9F 07 02 FF 00 5F 28 02 07 24 90 00"]), 500),
        "emv readrec" => {
            let rec = if cmd.ends_with("0102") {
                "[+] <<<< 70 0E 8E 0C 00 00 00 00 00 00 00 00 42 03 1F 03 90 00"
            } else {
                "[+] <<<< 70 30 57 11 41 11 11 11 11 11 11 11 D2 51 22 01 12 34 56 78 9F 5F 20 0A 44 4F 45 2F 4A 4F 48 4E 20 20 5F 24 03 25 12 31 5F 28 02 07 24 9F 42 02 09 78 90 00"
            };
            (lines(&["[+] >>>> 00 B2 01 0C 00", rec]), 400)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mocks_parse() {
        let pl = |s: String| crate::ansi::to_plain_lines(&s);
        let i = super::super::mfc::parse_info(&pl(respond("hf mf info").0));
        assert_eq!(i.uid.as_deref(), Some("3AF73501"));
        let u = super::super::mfu::parse_info(&pl(respond("hf mfu info").0));
        assert_eq!(u.model, super::super::mfu::Model::Ntag215);
        let rows = super::super::parse_block_table(&pl(respond("hf mfu dump").0));
        assert_eq!(rows.len(), 135);
        assert!(handles("emv pse") && !handles("hf mf wrbl"));
        let mut r = super::super::emv::Read::default();
        r.absorb("pse", &pl(respond("emv pse -s -k -a").0));
        assert_eq!(r.aids.len(), 1);
    }
}
