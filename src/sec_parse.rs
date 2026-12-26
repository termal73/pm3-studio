//! Pruebas de seguridad de los parsers de ficheros no confiables:
//! regresiones `sec_*` y fuzz determinista (sin dependencias, xorshift).

use crate::{export, flipper, mifare, ndef, transit};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, max: usize) -> Vec<u8> {
        let n = (self.next() as usize) % (max + 1);
        (0..n).map(|_| self.next() as u8).collect()
    }
}

#[test]
fn sec_picopass_huge_block_index_rejected() {
    let t = "Filetype: Flipper Picopass device\nVersion: 1\nBlock 99999999999999: 00 00 00 00 00 00 00 00\n";
    assert!(flipper::picopass::parse(t).is_err());
}

#[test]
fn sec_nfc_huge_page_block_index_rejected() {
    let h = "Filetype: Flipper NFC device\nVersion: 4\nDevice type: NTAG216\n";
    assert!(flipper::nfc::parse(&format!("{h}Page 99999999999999: 00 00 00 00\n")).is_err());
    assert!(flipper::nfc::parse(&format!("{h}Block 99999999999999: 00\n")).is_err());
    assert!(flipper::nfc::parse(&format!("{h}Block 18446744073709551615: 00\n")).is_err());
}

#[test]
fn sec_mifare_json_huge_block_index_rejected() {
    assert!(mifare::Dump::from_json(r#"{"blocks":{"99999999999999":"00"}}"#).is_err());
    assert!(mifare::Dump::from_json(r#"{"blocks":{"18446744073709551615":"00"}}"#).is_err());
}

#[test]
fn sec_eml_non_ascii_no_panic() {
    // 32 bytes pero con un carácter multibyte: el corte por índice caía en mitad del carácter.
    let l = format!("{}é{}", "0".repeat(15), "0".repeat(15));
    assert_eq!(l.len(), 32);
    assert!(mifare::Dump::from_eml(&l).is_err());
    assert!(export::from_mct(&format!("+Sector: 0\n{l}\n")).is_err());
}

#[test]
fn sec_parse_hex_non_ascii_no_panic() {
    assert!(mifare::parse_hex("aé").is_err());
    assert!(mifare::parse_hex("éé").is_err());
}

#[test]
fn sec_mct_out_of_range_no_panic() {
    let z = "0".repeat(32);
    assert!(export::from_mct(&format!("+Sector: 99999999999\n{z}\n")).is_err());
    assert!(export::from_mct(&format!("+Sector: 39\n{z}\n")).is_ok());
    // Sector 39 con 17 líneas: se sale de los 256 bloques.
    let many = format!("{z}\n").repeat(17);
    assert!(export::from_mct(&format!("+Sector: 39\n{many}")).is_err());
}

#[test]
fn sec_7z_garbage_and_traversal_rejected() {
    use std::sync::{Arc, atomic::AtomicBool};
    let dir = std::env::temp_dir().join(format!("pm3sec7z-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("x.7z");
    let mut r = Rng(0x1234_5678_9abc_def1);
    let cancel = Arc::new(AtomicBool::new(false));
    for i in 0..50 {
        let mut d = vec![b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, 0, 4];
        d.extend(r.bytes(200));
        if i % 2 == 0 {
            d.truncate(d.len().min(32));
        }
        std::fs::write(&a, &d).unwrap();
        let _ = crate::builds::extract(&a, &dir.join("out"), &cancel, &|_, _| {});
    }
    // Ni restos ni un build a medias: solo queda el propio archivo.
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names, ["x.7z"], "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sec_7z_path_traversal_entry_does_not_escape() {
    use std::sync::{Arc, atomic::AtomicBool};
    let base = std::env::temp_dir().join(format!("pm3sec7zt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let out = base.join("sub").join("out");
    std::fs::create_dir_all(&base).unwrap();
    // Archivo real con una entrada `../evil.txt` además de otra normal.
    let a = base.join("t.7z");
    {
        let mut w = sevenz_rust2::ArchiveWriter::create(&a).unwrap();
        for name in ["../evil.txt", "..\\evil2.txt", "ok.txt"] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(&b"x"[..])).unwrap();
        }
        w.finish().unwrap();
    }
    let res = crate::builds::extract(&a, &out, &Arc::new(AtomicBool::new(false)), &|_, _| {});
    eprintln!("7z traversal extract result: {res:?}");
    assert!(res.is_err() || out.join("ok.txt").is_file(), "el archivo de prueba no es un 7z válido: {res:?}");
    assert!(!base.join("sub").join("evil.txt").exists(), "escapó de la carpeta de extracción");
    assert!(!base.join("sub").join("evil2.txt").exists());
    assert!(!base.join("evil.txt").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sec_fuzz_parsers_no_panic() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let seeds: [&str; 6] = [
        "Filetype: Flipper NFC device\nVersion: 4\nDevice type: Mifare Classic\nUID: 04 AA BB CC\nMifare Classic type: 1K\nBlock 0: 00 11 22 33 44 55 66 77 88 99 AA BB CC DD EE FF\nPage 0: 01 02 03 04\n",
        "Filetype: Flipper Picopass device\nVersion: 1\nCredential: 00 00 00 00 00 00 00 00\nBlock 0: 2A D4 C8 01 1F 00 12 E0\nBlock 5: ?? ?? ?? ?? ?? ?? ?? ??\n",
        "Filetype: Flipper RFID key\nVersion: 1\nKey type: EM4100\nData: 01 02 03 04 05\n",
        "+Sector: 0\n00112233445566778899AABBCCDDEEFF\n--------------------------------\n",
        "{\"blocks\":{\"0\":\"00112233445566778899AABBCCDDEEFF\",\"1\":\"--\"}}",
        "0A1B2C3D4E5F\nFFFFFFFFFFFF\n",
    ];
    for it in 0..3000 {
        let raw = if it % 3 == 0 {
            r.bytes(600)
        } else {
            // Semilla mutada y/o truncada.
            let mut b = seeds[it % seeds.len()].as_bytes().to_vec();
            for _ in 0..(r.next() % 6) {
                if b.is_empty() {
                    break;
                }
                let i = (r.next() as usize) % b.len();
                b[i] = r.next() as u8;
            }
            let cut = (r.next() as usize) % (b.len() + 1);
            b.truncate(cut);
            b
        };
        let text = String::from_utf8_lossy(&raw).into_owned();
        let _ = flipper::detect(&text);
        let _ = flipper::nfc::parse(&text);
        let _ = flipper::picopass::parse(&text);
        let _ = flipper::rfid::parse(&text);
        let _ = flipper::parse_hex_tokens(&text);
        let _ = mifare::Dump::from_bin(&raw);
        let _ = mifare::Dump::from_eml(&text);
        let _ = mifare::Dump::from_json(&text);
        let _ = mifare::parse_hex(&text);
        let _ = export::from_flipper(&text);
        let _ = export::from_mct(&text);
        let _ = export::parse_key_list(&text);
        let _ = export::import_bytes(&raw, "dump.bin");
        let _ = export::import_bytes(&raw, "keys.bin");
        let _ = ndef::parse_message(&raw);
        let _ = ndef::parse_any(&raw);
        let _ = ndef::parse_tlv_area(&raw);
        let _ = ndef::message_from_tlv_area(&raw);
        let _ = ndef::decode_wifi(&raw);
        let _ = ndef::decode_text(&raw);
        let _ = ndef::decode_uri(&raw);
        let _ = ndef::decode_vcard(&text);
        let _ = ndef::unhex(&text);
        let _ = crate::hf::inspect_dump(&raw, "x.bin");
        let _ = crate::hf::inspect_dump(&raw, "x.json");
        let _ = transit::library_card(&raw);
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let _ = crate::trace::parse_trace_list(&lines);
        let _ = transit::parse_aids(&lines);
        let _ = transit::parse_mfdes_dump(0x123456, &lines);
        let _ = transit::parse_felica_systems(&lines);
        let _ = transit::parse_felica_services(&lines);
        let _ = transit::parse_felica_blocks(&lines);
        let _ = transit::bits(&raw, (r.next() % 64) as usize, (r.next() % 70) as usize);
        let _ = transit::be(&raw, (r.next() % 64) as usize, (r.next() % 10) as usize);
        let _ = transit::le(&raw, (r.next() % 64) as usize, (r.next() % 10) as usize);
    }
}
