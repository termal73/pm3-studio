//! NTAG 424 DNA (y TagTamper): ajustes de fichero (`hf ntag424 getfs`),
//! configuración SDM/SUN, verificación local de mensajes SUN (NXP AN12196:
//! descifrado de PICCData y CMAC truncado, AES-128 escrito aquí con CMAC
//! RFC 4493 sobre el crate `aes`) y construcción del NDEF del asistente
//! "Configurar SUN" con sus desplazamientos.

use aes::Aes128;
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

use super::{Card, Field, Tone, hex, leading_hex};
use crate::ansi::strip_level as strip;

// ---------------------------------------------------------------------------
// AES-128 y CMAC (RFC 4493)
// ---------------------------------------------------------------------------

fn enc(key: &[u8; 16], b: [u8; 16]) -> [u8; 16] {
    let c = Aes128::new(key.into());
    let mut blk = aes::Block::from(b);
    c.encrypt_block(&mut blk);
    blk.into()
}

fn dec(key: &[u8; 16], b: [u8; 16]) -> [u8; 16] {
    let c = Aes128::new(key.into());
    let mut blk = aes::Block::from(b);
    c.decrypt_block(&mut blk);
    blk.into()
}

fn dbl(b: [u8; 16]) -> [u8; 16] {
    let mut o = [0u8; 16];
    let mut carry = 0u8;
    for i in (0..16).rev() {
        o[i] = (b[i] << 1) | carry;
        carry = b[i] >> 7;
    }
    if carry == 1 {
        o[15] ^= 0x87;
    }
    o
}

fn xor(a: &mut [u8; 16], b: &[u8]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= y;
    }
}

/// AES-CMAC de `msg` con `key` (RFC 4493).
pub fn cmac(key: &[u8; 16], msg: &[u8]) -> [u8; 16] {
    let k1 = dbl(enc(key, [0; 16]));
    let k2 = dbl(k1);
    let n = msg.len().div_ceil(16).max(1);
    let complete = !msg.is_empty() && msg.len().is_multiple_of(16);
    let mut x = [0u8; 16];
    for i in 0..n - 1 {
        xor(&mut x, &msg[i * 16..i * 16 + 16]);
        x = enc(key, x);
    }
    let mut last = [0u8; 16];
    let tail = &msg[(n - 1) * 16..];
    last[..tail.len()].copy_from_slice(tail);
    if complete {
        xor(&mut last, &k1);
    } else {
        last[tail.len()] = 0x80;
        xor(&mut last, &k2);
    }
    xor(&mut x, &last);
    enc(key, x)
}

/// CMAC truncado de NXP: los bytes impares (1, 3, … 15).
pub fn truncate_mac(m: &[u8; 16]) -> [u8; 8] {
    let mut o = [0u8; 8];
    for (i, b) in o.iter_mut().enumerate() {
        *b = m[2 * i + 1];
    }
    o
}

// ---------------------------------------------------------------------------
// SUN (Secure Unique NFC)
// ---------------------------------------------------------------------------

/// Parámetros SUN de una URL: `picc_data`/`e` (PICCData cifrado),
/// `uid`/`ctr` en claro, `enc` (datos de fichero cifrados) y `cmac`/`c`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SunParams {
    pub picc: Option<[u8; 16]>,
    pub uid: Option<Vec<u8>>,
    pub ctr: Option<[u8; 3]>,
    pub enc: Option<Vec<u8>>,
    pub mac: Option<[u8; 8]>,
    /// Texto entre el inicio del mensaje MAC y el valor del CMAC (lo que el
    /// cliente pase como entrada del MAC; vacío si `MACInputOffset == MACOffset`).
    pub mac_input: Vec<u8>,
}

impl SunParams {
    pub fn is_sun(&self) -> bool {
        self.mac.is_some() && (self.picc.is_some() || self.uid.is_some())
    }
}

/// Analiza una URL SUN. Reconoce los nombres de parámetro más habituales.
pub fn parse_sun_url(url: &str) -> SunParams {
    let mut p = SunParams::default();
    let Some((_, query)) = url.split_once('?') else { return p };
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let b = super::unhex(v);
        match k.to_ascii_lowercase().as_str() {
            "picc_data" | "e" | "p" | "picc" => p.picc = b.and_then(|b| b.try_into().ok()),
            "uid" | "u" => p.uid = b.filter(|b| b.len() == 7),
            "ctr" | "n" => p.ctr = b.filter(|b| b.len() == 3).map(|b| [b[2], b[1], b[0]]),
            "enc" => p.enc = b.filter(|b| !b.is_empty() && b.len().is_multiple_of(16)),
            "cmac" | "c" | "m" => p.mac = b.and_then(|b| b.try_into().ok()),
            _ => {}
        }
    }
    // Con `enc`, la entrada del MAC es el texto desde `enc=` hasta `&cmac=`
    // incluido (AN12196 §3.4: datos desde SDMMACInputOffset hasta SDMMACOffset).
    if p.enc.is_some()
        && let (Some(a), Some(b)) = (url.find("enc="), url.rfind("cmac="))
        && a < b
    {
        p.mac_input = url.as_bytes()[a + 4..b + 5].to_vec();
    }
    p
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SunResult {
    pub uid: Vec<u8>,
    /// Contador de lecturas (SDMReadCtr).
    pub ctr: u32,
    pub mac_ok: bool,
    /// Datos de fichero descifrados (si había `enc`).
    pub file_data: Option<Vec<u8>>,
}

fn session_key(file_key: &[u8; 16], label: [u8; 2], uid: &[u8], ctr: [u8; 3]) -> [u8; 16] {
    let mut sv = Vec::with_capacity(16);
    sv.extend_from_slice(&label);
    sv.extend_from_slice(&[0x00, 0x01, 0x00, 0x80]);
    sv.extend_from_slice(uid);
    sv.extend_from_slice(&ctr);
    cmac(file_key, &sv)
}

/// Verifica un mensaje SUN. `meta_key` = SDMMetaReadKey (descifra PICCData),
/// `file_key` = SDMFileReadKey (MAC y datos cifrados).
pub fn verify_sun(meta_key: &[u8; 16], file_key: &[u8; 16], p: &SunParams) -> Result<SunResult, &'static str> {
    let (uid, ctr) = if let Some(c) = p.picc {
        let plain = dec(meta_key, c);
        if plain[0] & 0x80 == 0 || plain[0] & 0x0F != 0x07 {
            return Err("hf-sun-bad-picc");
        }
        let uid = plain[1..8].to_vec();
        let ctr = if plain[0] & 0x40 != 0 { [plain[8], plain[9], plain[10]] } else { [0; 3] };
        (uid, ctr)
    } else {
        (p.uid.clone().ok_or("hf-sun-no-uid")?, p.ctr.unwrap_or([0; 3]))
    };
    let mac = p.mac.ok_or("hf-sun-no-mac")?;
    let kmac = session_key(file_key, [0x3C, 0xC3], &uid, ctr);
    let ok = truncate_mac(&cmac(&kmac, &p.mac_input)) == mac;
    let file_data = p.enc.as_ref().map(|e| {
        let kenc = session_key(file_key, [0xC3, 0x3C], &uid, ctr);
        let mut ivb = [0u8; 16];
        ivb[..3].copy_from_slice(&ctr);
        let mut prev = enc(&kenc, ivb);
        let mut out = Vec::new();
        for ch in e.chunks(16) {
            let blk: [u8; 16] = ch.try_into().unwrap_or([0; 16]);
            let mut d = dec(&kenc, blk);
            xor(&mut d, &prev);
            out.extend_from_slice(&d);
            prev = blk;
        }
        out
    });
    Ok(SunResult { uid, ctr: u32::from(ctr[0]) | u32::from(ctr[1]) << 8 | u32::from(ctr[2]) << 16, mac_ok: ok, file_data })
}

// ---------------------------------------------------------------------------
// Ajustes de fichero (getfs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileSettings {
    pub file: u8,
    pub ftype: u8,
    pub options: u8,
    /// Bytes tal cual (RW<<4|C, R<<4|W).
    pub access: [u8; 2],
    pub size: u32,
    pub sdm: Option<Sdm>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sdm {
    pub options: u8,
    /// Bytes tal cual (F<<4|CtrRet, MetaRead<<4|FileRead).
    pub access: [u8; 2],
    /// Desplazamientos en el orden que devuelve la tarjeta.
    pub data: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comm {
    Plain,
    Mac,
    Full,
}

impl FileSettings {
    pub fn comm(&self) -> Comm {
        match self.options & 0x03 {
            1 => Comm::Mac,
            3 => Comm::Full,
            _ => Comm::Plain,
        }
    }
    pub fn rw(&self) -> u8 {
        self.access[0] >> 4
    }
    pub fn change(&self) -> u8 {
        self.access[0] & 0x0F
    }
    pub fn read(&self) -> u8 {
        self.access[1] >> 4
    }
    pub fn write(&self) -> u8 {
        self.access[1] & 0x0F
    }
}

impl Sdm {
    pub fn meta_read(&self) -> u8 {
        self.access[1] >> 4
    }
    pub fn file_read(&self) -> u8 {
        self.access[1] & 0x0F
    }
    pub fn ctr_ret(&self) -> u8 {
        self.access[0] & 0x0F
    }
    pub fn uid_mirror(&self) -> bool {
        self.options & 0x80 != 0
    }
    pub fn ctr_mirror(&self) -> bool {
        self.options & 0x40 != 0
    }
    pub fn ctr_limit(&self) -> bool {
        self.options & 0x20 != 0
    }
    pub fn enc_file(&self) -> bool {
        self.options & 0x10 != 0
    }
    pub fn ascii(&self) -> bool {
        self.options & 0x01 != 0
    }
    /// Nombre (clave i18n) de cada desplazamiento, en el orden de la tarjeta
    /// (AN12196 tabla 6 y `ntag424_build_file_settings_cmd` del cliente).
    pub fn offset_names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        let meta = self.meta_read();
        if self.uid_mirror() && meta == 0x0E {
            v.push("hf-sdm-uid-off");
        }
        if self.ctr_mirror() && meta == 0x0E {
            v.push("hf-sdm-ctr-off");
        }
        if meta <= 0x04 {
            v.push("hf-sdm-picc-off");
        }
        if self.file_read() != 0x0F {
            v.push("hf-sdm-macin-off");
            if self.enc_file() {
                v.push("hf-sdm-enc-off");
                v.push("hf-sdm-enc-len");
            }
            v.push("hf-sdm-mac-off");
        }
        if self.ctr_limit() {
            v.push("hf-sdm-ctr-limit");
        }
        v
    }
}

/// Derecho de acceso de un nibble: clave 0–4, libre (E) o nunca (F).
pub fn access_text(n: u8) -> String {
    match n {
        0x0E => crate::tr!("hf-acc-free"),
        0x0F => crate::tr!("hf-acc-never"),
        k => crate::tr!("hf-acc-key", n = k),
    }
}

/// Salida de `hf ntag424 getfs` (uno o varios ficheros).
pub fn parse_getfs(lines: &[String]) -> Vec<FileSettings> {
    let mut out: Vec<FileSettings> = Vec::new();
    let mut in_sdm = false;
    let mut in_data = false;
    for l in lines {
        let s = strip(l).trim();
        if let Some(r) = s.strip_prefix("--- File ") {
            let n = r.split_whitespace().next().unwrap_or("").parse().unwrap_or(0);
            out.push(FileSettings { file: n, ..Default::default() });
            in_sdm = false;
            in_data = false;
            continue;
        }
        let Some(f) = out.last_mut() else { continue };
        if s.starts_with("--- SDM settings") {
            in_sdm = true;
            f.sdm = Some(Sdm::default());
            continue;
        }
        if s.starts_with("--- SDM data") {
            in_data = true;
            continue;
        }
        let Some((k, v)) = s.split_once(':') else { continue };
        let k = k.trim();
        let b = leading_hex(v.trim());
        if in_data {
            if k.parse::<u8>().is_ok() && b.len() == 3 {
                let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
                if let Some(sd) = f.sdm.as_mut() {
                    sd.data.push(n);
                }
            }
            continue;
        }
        match (in_sdm, k) {
            (false, "type") => f.ftype = b.first().copied().unwrap_or(0),
            (false, "options") => f.options = b.first().copied().unwrap_or(0),
            (false, "access") if b.len() >= 2 => f.access = [b[0], b[1]],
            (false, "size") if b.len() == 3 => f.size = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]),
            (true, "options") => {
                if let Some(sd) = f.sdm.as_mut() {
                    sd.options = b.first().copied().unwrap_or(0);
                }
            }
            (true, "sdm access") if b.len() >= 2 => {
                if let Some(sd) = f.sdm.as_mut() {
                    sd.access = [b[0], b[1]];
                }
            }
            _ => {}
        }
    }
    out
}

/// Ficha con los ajustes decodificados.
pub fn card(files: &[FileSettings]) -> Card {
    let mut c = Card { title: Some("NTAG 424 DNA".into()), found: !files.is_empty(), ..Default::default() }; // i18n-ok: producto
    for f in files {
        let comm = match f.comm() {
            Comm::Plain => crate::tr!("hf-comm-plain"),
            Comm::Mac => crate::tr!("hf-comm-mac"),
            Comm::Full => crate::tr!("hf-comm-full"),
        };
        let name = match f.file {
            1 => "CC".to_string(), // i18n-ok: nombre de fichero
            2 => "NDEF".to_string(), // i18n-ok: nombre de fichero
            3 => crate::tr!("hf-ntag424-prop"),
            _ => String::new(),
        };
        c.fields.push(Field::raw(
            format!("{} {} {name}", crate::tr!("hf-file"), f.file),
            crate::tr!(
                "hf-ntag424-fs",
                size = f.size,
                comm = comm,
                r = access_text(f.read()),
                w = access_text(f.write()),
                rw = access_text(f.rw()),
                c = access_text(f.change())
            ),
        ));
        if let Some(s) = &f.sdm {
            c.badge("hf-sdm-on", Tone::Good);
            let mut flags = Vec::new();
            if s.uid_mirror() {
                flags.push(crate::tr!("hf-sdm-f-uid"));
            }
            if s.ctr_mirror() {
                flags.push(crate::tr!("hf-sdm-f-ctr"));
            }
            if s.ctr_limit() {
                flags.push(crate::tr!("hf-sdm-f-limit"));
            }
            if s.enc_file() {
                flags.push(crate::tr!("hf-sdm-f-enc"));
            }
            if s.meta_read() <= 4 {
                flags.push(crate::tr!("hf-sdm-f-picc"));
            }
            c.fields.push(Field::raw(crate::tr!("hf-sdm"), flags.join(", ")));
            c.fields.push(Field::raw(
                crate::tr!("hf-sdm-keys"),
                crate::tr!("hf-sdm-keys-v", meta = access_text(s.meta_read()), file = access_text(s.file_read()), ctr = access_text(s.ctr_ret())),
            ));
            for (n, v) in s.offset_names().into_iter().zip(&s.data) {
                c.fields.push(Field::raw(crate::tr!(n), format!("{v} (0x{v:02X})")));
            }
        }
    }
    c
}

// ---------------------------------------------------------------------------
// Asistente "Configurar SUN"
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SunLayout {
    /// Contenido del fichero NDEF (NLEN + registro URI).
    pub file: Vec<u8>,
    pub picc_offset: u32,
    pub mac_offset: u32,
}

const PICC_PH: &str = "{picc}";
const MAC_PH: &str = "{cmac}";

/// Construye el fichero NDEF para una plantilla de URL con `{picc}` y
/// `{cmac}` y calcula los desplazamientos (en bytes desde el inicio del
/// fichero, como pide ChangeFileSettings).
pub fn sun_layout(template: &str) -> Result<SunLayout, &'static str> {
    let (prefix, rest) = [("https://www.", 0x02u8), ("http://www.", 0x01), ("https://", 0x04), ("http://", 0x03)]
        .iter()
        .find_map(|(p, c)| template.strip_prefix(p).map(|r| (*c, r)))
        .unwrap_or((0x00, template));
    let pi = rest.find(PICC_PH).ok_or("hf-sun-need-picc")?;
    let mi = rest.find(MAC_PH).ok_or("hf-sun-need-cmac")?;
    if mi < pi {
        return Err("hf-sun-order");
    }
    let body = rest.replacen(PICC_PH, &"0".repeat(32), 1).replacen(MAC_PH, &"0".repeat(16), 1);
    let mi = mi - PICC_PH.len() + 32;
    let payload_len = body.len() + 1;
    if payload_len > 255 {
        return Err("hf-sun-too-long");
    }
    let mut rec = vec![0xD1, 0x01, payload_len as u8, 0x55, prefix];
    rec.extend_from_slice(body.as_bytes());
    let mut file = vec![(rec.len() >> 8) as u8, rec.len() as u8];
    file.extend_from_slice(&rec);
    let head = 2 + 5;
    Ok(SunLayout { file, picc_offset: (head + pi) as u32, mac_offset: (head + mi) as u32 })
}

/// 3 bytes LSB primero, como los espera `hf ntag424 changefs --dataN`.
pub fn le3(v: u32) -> String {
    hex(&[v as u8, (v >> 8) as u8, (v >> 16) as u8])
}

/// Órdenes del asistente: escribir el NDEF y activar SDM con PICCData
/// cifrado (UID + contador) y CMAC sobre entrada vacía. Claves: lectura
/// meta `meta`, lectura de fichero/MAC `file`, autenticación con `auth_key`
/// (clave 0).
pub fn sun_commands(l: &SunLayout, auth_key: &str, meta: u8, file: u8) -> [String; 2] {
    [
        format!("hf ntag424 write --fileno 2 --keyno 0 -k {auth_key} -o 0 -d {} -m plain", hex(&l.file)),
        format!(
            "hf ntag424 changefs --fileno 2 --keyno 0 -k {auth_key} -o 40 -a 00E0 -s C1 -c F{file:X}{meta:X}{file:X} --data1 {} --data2 {} --data3 {}",
            le3(l.picc_offset),
            le3(l.mac_offset),
            le3(l.mac_offset)
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> [u8; 16] {
        super::super::unhex(s).unwrap().try_into().unwrap()
    }

    /// RFC 4493 §4, ejemplos 1 y 2.
    #[test]
    fn cmac_rfc4493() {
        let key = k("2b7e151628aed2a6abf7158809cf4f3c");
        assert_eq!(hex(&cmac(&key, &[])), "BB1D6929E95937287FA37D129B756746");
        let m = super::super::unhex("6bc1bee22e409f96e93d7e117393172a").unwrap();
        assert_eq!(hex(&cmac(&key, &m)), "070A16B46B4D4144F79BDD9DD04A287C");
        let m40 = super::super::unhex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411").unwrap();
        assert_eq!(hex(&cmac(&key, &m40)), "DFA66747DE9AE63030CA32611497C827");
    }

    /// AN12196 §3.3 (claves de fábrica, todo ceros).
    #[test]
    fn an12196_sun() {
        let url = "https://choose.url.com/ntag424?picc_data=EF963FF7828658A599F3041510671E88&cmac=94EED9EE65337086";
        let p = parse_sun_url(url);
        assert!(p.is_sun());
        let r = verify_sun(&[0; 16], &[0; 16], &p).unwrap();
        assert_eq!(hex(&r.uid), "04DE5F1EACC040");
        assert_eq!(r.ctr, 61);
        assert!(r.mac_ok);
        let mut bad = p.clone();
        bad.mac = Some([0; 8]);
        assert!(!verify_sun(&[0; 16], &[0; 16], &bad).unwrap().mac_ok);
        // Con otra clave de metadatos, PICCData no descifra a una etiqueta válida.
        assert!(verify_sun(&[1; 16], &[0; 16], &p).is_err() || !verify_sun(&[1; 16], &[0; 16], &p).unwrap().mac_ok);
    }

    /// Salida real de `hf ntag424 getfs --fileno 2` (formato del cliente
    /// da509461b) con la configuración SUN de AN12196.
    #[test]
    fn getfs_sdm() {
        let out = "[+] --- File 2 settings:\n\
[+]        type: 00\n\
[+]     options: 40\n\
[+]      access: 00E0 (RW, C, R, W)\n\
[+]        size: 000100\n\
[+] --- SDM settings: \n\
[+]     options: C1\n\
[+]  sdm access: F121\n\
[+] --- SDM data: \n\
[+]           0: 000020\n\
[+]           1: 000043\n\
[+]           2: 000043\n";
        let lines: Vec<String> = out.lines().map(String::from).collect();
        let f = &parse_getfs(&lines)[0];
        assert_eq!((f.file, f.size, f.comm()), (2, 256, Comm::Plain));
        assert_eq!((f.read(), f.write(), f.rw(), f.change()), (0x0E, 0, 0, 0));
        let s = f.sdm.as_ref().unwrap();
        assert!(s.uid_mirror() && s.ctr_mirror() && s.ascii() && !s.enc_file());
        assert_eq!((s.meta_read(), s.file_read(), s.ctr_ret()), (2, 1, 1));
        assert_eq!(s.offset_names(), vec!["hf-sdm-picc-off", "hf-sdm-macin-off", "hf-sdm-mac-off"]);
        assert_eq!(s.data, vec![0x20, 0x43, 0x43]);
        assert!(card(&[f.clone()]).badges.iter().any(|b| b.tone == Tone::Good));
    }

    /// La plantilla de AN12196 da los desplazamientos 0x20 / 0x43 del ejemplo.
    #[test]
    fn sun_offsets() {
        let l = sun_layout("https://choose.url.com/ntag424?e={picc}&c={cmac}").unwrap();
        assert_eq!(l.picc_offset, 0x20);
        assert_eq!(l.mac_offset, 0x43);
        assert_eq!(&l.file[l.picc_offset as usize..l.picc_offset as usize + 32], "0".repeat(32).as_bytes());
        assert_eq!(le3(0x20), "200000");
        let cmds = sun_commands(&l, "00000000000000000000000000000000", 2, 1);
        assert!(cmds[1].contains("-c F121 --data1 200000 --data2 430000 --data3 430000"));
        assert_eq!(sun_layout("https://x/?c={cmac}&e={picc}"), Err("hf-sun-order"));
    }
}
