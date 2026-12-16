//! Respuestas simuladas de LF para el modo sin hardware: el formato exacto que
//! imprime el cliente (da509461b), con los valores de `tools/pm3_tests.sh`.
//! Las órdenes de escritura no llegan aquí: el simulador general las bloquea.

fn ok(s: &str) -> String {
    format!("[\x1b[32m+\x1b[0m] {s}\r\n")
}

fn info(s: &str) -> String {
    format!("[\x1b[33m=\x1b[0m] {s}\r\n")
}

fn lines(v: &[String]) -> String {
    v.concat()
}

/// Salida simulada para una orden LF de lectura; `None` si no hay simulación propia.
pub fn respond(name: &str, line: &str) -> Option<(String, u64)> {
    let out = match name {
        "lf em 410x reader" | "lf em 410x demod" => ok("EM 410x ID 0F0368568B") + &ok("EM410x ( RF/64 )"),
        "lf hid reader" | "lf hid demod" => ok("[H10301  ] HID H10301 26-bit                FC: 118  CN: 1603  parity ( ok )") + &info("raw: 000000000000002006ec0c86"),
        "lf awid reader" | "lf awid demod" => ok("AWID - len: 26 FC: 224 Card: 1337 - Wiegand: 3c00a73, Raw: 2004800000000000000000"),
        "lf io reader" | "lf io demod" => ok("IO Prox - XSF(01)01:01337, Raw: 007840603059cf3f ( ok )"),
        "lf paradox reader" | "lf paradox demod" => ok("Paradox - ID: 004209dea FC: 96 Card: 40426, Checksum: b2, Raw: 0f55555695596a6a9999a59a"),
        "lf viking reader" | "lf viking demod" => ok("Viking - Card 0001A337, Raw: F200000001A337CF"),
        "lf visa2000 reader" | "lf visa2000 demod" => ok("Visa2000 - Card 112233, Raw: 564953320001B66900000183"),
        "lf pyramid reader" | "lf pyramid demod" => ok("Pyramid - len: 26, FC: 123 Card: 11223 - Wiegand: 2f657ae, Raw: 00010101010101010101016eb35e5da4"),
        "lf keri reader" | "lf keri demod" => ok("KERI - Internal ID: 112233, Raw: E00000008001B669") + &ok("Descrambled MS - FC: 6 Card: 12345"),
        "lf gallagher reader" | "lf gallagher demod" => lines(&[ok("GALLAGHER - Region: 1 Facility: 16640 Card No.: 201 Issue Level: 1"), ok("   Displayed: B16640"), ok("   Raw: 7FEA3E8B2D8D0D4BC32A0DD6"), ok("   CRC: 1E - 1E (ok)")]),
        "lf nexwatch reader" | "lf nexwatch demod" => lines(&[ok(" NexWatch raw id : 0x0fd5a9e6"), ok("     fingerprint : Quadrakey"), ok("        88bit id : 521512301 (0x1f15a56d)"), ok("            mode : 1"), ok(" Raw : 5600000000213C9F8F150C00")]),
        "lf pac reader" | "lf pac demod" => ok("PAC/Stanley - Card: CD4F5552, Raw: FF2049906D8511C593155B56D5B2649F"),
        "lf securakey reader" | "lf securakey demod" => ok("Securakey - len: 26 FC: 0x35 Card: 64169, Raw: 7FCB400001ADEA5344300000") + &ok("Wiegand: 006BF553 parity ( ok )"),
        "lf noralsy reader" | "lf noralsy demod" => ok("Noralsy - Card: 112233, Year: 2000, Raw: BB0214FF0110002233070000"),
        "lf jablotron reader" | "lf jablotron demod" => ok("Jablotron - Card: 1b669, Raw: FFFF000011223300") + &ok("Printed: 1410-00-0011-2233"),
        "lf presco reader" | "lf presco demod" => ok("Presco Site code: 30 User code: 8665 Full code: 1E8021D9 Raw: 10D0000000000000000000001E8021D9"),
        "lf gproxii reader" | "lf gproxii demod" => ok("G-Prox-II - Len: 26 FC: 123 Card: 11223 xor: 102, Raw: f98c7038c63356c7ac26398c"),
        "lf motorola reader" | "lf motorola demod" => ok("Motorola - fmt: 26 FC: 258 Card: 2, Raw: A0000000A0002021"),
        "lf nedap reader" | "lf nedap demod" => ok("NEDAP (64b) - ID: 12345 subtype: 1 customer code: 291 / 0x123 Raw: FF82246508209953"),
        "lf idteck reader" | "lf idteck demod" => ok("IDTECK Tag Found: Card ID 460626 ( 0x070752 ) Raw: 4944544B90370752  chksum 0x90 ( ok )"),
        "lf indala reader" | "lf indala demod" => lines(&[ok("Indala (len 64)  Raw: a0000000c2c436c1"), ok("Fmt 26 FC: 123 Card: 1337 Parity: 11"), info(""), ok("Possible de-scramble patterns"), ok("  Printed....... __1234__  ( 0x4D2 )"), ok("  Internal ID... 1120155329")]),
        "lf destron reader" | "lf destron demod" => ok("FDX-A FECAVA Destron: 0102030405"),
        "lf trovan reader" | "lf trovan demod" => ok("Trovan animal ID 01-2345-6789"),
        "lf cotag reader" | "lf cotag demod" => ok("COTAG - Card number 1234  ( 0x0004D2 )"),
        "lf fdxb reader" | "lf fdxb demod" => lines(&[
            ok("FDX-B / ISO 11784/5 Animal"),
            ok("Animal ID......... 999-000000112233"),
            ok("National Code..... 000000112233 ( 0x1B669 )"),
            ok("Country Code...... 999 - Test range"),
            ok("Reserved/RFU...... 0 (0x0000)"),
            ok("Animal bit set?... True"),
            ok("Data block?....... False  ( 0x0 )"),
            ok("CRC-16............ 0x1C0E ( ok )"),
        ]),
        "lf ti reader" | "lf ti demod" => info("Rewriteable TI tag detected.") + &info("Tag data = 0000000012345678  [ABCD] ( ok )"),
        "lf hitag reader" | "lf hitag info" => ok("UID...... 1A2B3C4D") + &ok("TYPE..... Hitag 2") + &ok("Config... 0x06"),
        "lf hitag hts reader" => ok("UID....... 1A2B3C4D") + &ok("TYPE...... Hitag S 2048"),
        "lf hitag htu reader" => ok("UID....... 1A2B3C4D5E6F"),
        "lf em 4x05 info" => lines(&[
            info("--- Tag Information ---------------------------"),
            ok("Chip type..... EM4305"),
            ok("ConfigWord: 0005FC80 (Word 4)"),
            ok("Serialno: 8A5D1F23"),
            ok("Protection Word: 00000000 (Word 15)"),
        ]),
        "lf t55xx chk" | "lf t55xx bruteforce" | "lf t55xx recoverpw" => ok("found valid password: [ 51243648 ]"),
        "lf t55xx info" => lines(&[
            info("--- T55x7 Configuration & Information ---------"),
            info(" Safer key                 : 0"),
            info(" Data bit rate             : 5 - RF/64"),
            info(" Modulation                : 8 - Manchester"),
            info(" Max block                 : 2"),
            info(" Password mode             : No"),
        ]),
        "lf zx reader" => return None,
        _ => return None,
    };
    let _ = line;
    Some((out, 400))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    /// Cada lector simulado se decodifica con su protocolo.
    #[test]
    fn every_mock_reader_parses() {
        for p in crate::lf::all() {
            let cmd = format!("{} reader", p.prefix());
            let (out, _) = respond(&cmd, &cmd).unwrap_or_else(|| panic!("{cmd} sin simulación"));
            let d = p.parse(&to_plain_lines(&out));
            assert!(d.is_some(), "{cmd}");
        }
    }
}
