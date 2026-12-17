//! Compartir un volcado por enlace, sin servidor: todo va dentro del enlace.
//!
//! `pm3studio://import?d=<carga>[#k=<clave>]`, con la carga en base64url (sin
//! relleno) de `CABECERA || age(deflate(texto))`. La cabecera es `P3S`, la
//! versión y el modo (clave X25519 aleatoria o contraseña). El texto lleva un
//! JSON pequeño con los metadatos (tipo, UID, etiqueta, nombre original) y
//! detrás los bytes del volcado y, solo si se pide, los del fichero de claves.
//!
//! Nunca se registran cargas, claves ni enlaces.

use age::secrecy::{ExposeSecret, SecretString};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use zeroize::Zeroize;

pub const SCHEME: &str = "pm3studio";
pub const PREFIX: &str = "pm3studio://import?d=";
const MAGIC: &[u8; 3] = b"P3S";
pub const VERSION: u8 = 1;
/// Longitud máxima del enlace completo (con la clave si va dentro).
pub const MAX_LINK: usize = 8 * 1024;
/// Tope del texto descomprimido: frena las bombas de compresión.
pub const MAX_PLAIN: usize = 256 * 1024;
const MAX_META: usize = 2048;
const MAX_LABEL: usize = 200;
const MAX_NAME: usize = 128;
/// Un QR versión 40 con corrección L admite 2953 bytes binarios.
pub const MAX_QR: usize = 2953;
/// Factor de trabajo scrypt (N = 2^n) de los enlaces con contraseña: fijo, para
/// que cualquier equipo pueda abrirlos sin pasar del tope de abajo.
const WORK_FACTOR: u8 = 18;
/// Tope al abrir: un enlace ajeno no puede pedir más de 2^20 (1 GiB, pocos
/// segundos). Los enlaces de versiones anteriores usaban el calibrado de age
/// (~1 s, 18-20 en equipos normales).
const MAX_WORK_FACTOR: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Clave aleatoria por enlace; va tras `#k=` o se entrega aparte.
    Key = 0,
    /// Contraseña elegida por quien comparte (age scrypt).
    Password = 1,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// No es un enlace de PM3 Studio o tiene caracteres no válidos.
    BadLink,
    /// Versión de formato que esta app no conoce.
    Version(u8),
    /// Falta la clave o la contraseña.
    NeedSecret,
    /// Clave o contraseña incorrecta, o enlace manipulado.
    Auth,
    /// Enlace cortado o contenido dañado.
    Corrupt,
    /// El volcado no cabe en un enlace.
    TooBig(usize),
    /// Nombre, etiqueta o UID no válidos.
    Invalid,
}

impl Error {
    pub fn key(&self) -> &'static str {
        match self {
            Error::BadLink => "share-err-link",
            Error::Version(_) => "share-err-version",
            Error::NeedSecret => "share-err-need",
            Error::Auth => "share-err-auth",
            Error::Corrupt => "share-err-corrupt",
            Error::TooBig(_) => "share-err-big",
            Error::Invalid => "share-err-invalid",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub kind: String,
    pub uid: Option<String>,
    pub label: String,
    pub name: String,
    pub size: u32,
    pub key_name: Option<String>,
    pub key_size: u32,
}

/// Lo que viaja en el enlace.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    pub meta: Meta,
    pub data: Vec<u8>,
    pub key: Option<Vec<u8>>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.data.zeroize();
        if let Some(k) = self.key.as_mut() {
            k.zeroize();
        }
    }
}

/// Enlace generado: `link` es lo que se copia; `secret` es la clave cuando va
/// aparte (modo «enlace + clave»).
pub struct Link {
    pub link: SecretString,
    pub secret: Option<SecretString>,
}

/// Un nombre de fichero plano: sin rutas, sin `..`, sin caracteres de control
/// ni reservados, sin nombres de dispositivo de Windows (`CON`, `NUL`, `COM1`…)
/// ni espacios o puntos sobrantes, con extensión de la biblioteca.
pub fn valid_name(n: &str) -> bool {
    let ext_ok = n.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && crate::library::EXTS.contains(&ext.to_ascii_lowercase().as_str()));
    !n.is_empty()
        && n.len() <= MAX_NAME
        && !n.starts_with('.')
        && !n.contains("..")
        && n.chars().all(|c| !c.is_control() && !"/\\:*?\"<>|".contains(c))
        && ext_ok
        && crate::library::validate_name(n).is_ok_and(|v| v == n)
}

fn valid_meta(m: &Meta) -> bool {
    valid_name(&m.name)
        && m.key_name.as_deref().is_none_or(valid_name)
        && m.label.chars().count() <= MAX_LABEL
        && !m.label.chars().any(|c| c.is_control())
        && m.kind.len() <= 32
        && m.kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && m.uid.as_deref().is_none_or(|u| u.len() <= 64 && u.chars().all(|c| c.is_ascii_hexdigit()))
}

fn pack(s: &Shared) -> Result<Vec<u8>, Error> {
    let mut m = s.meta.clone();
    m.size = s.data.len() as u32;
    m.key_size = s.key.as_ref().map_or(0, |k| k.len() as u32);
    if !valid_meta(&m) || m.key_name.is_some() != s.key.is_some() {
        return Err(Error::Invalid);
    }
    let meta = serde_json::to_vec(&m).map_err(|_| Error::Invalid)?;
    if meta.len() > MAX_META {
        return Err(Error::Invalid);
    }
    let mut plain = Vec::with_capacity(2 + meta.len() + s.data.len());
    plain.extend_from_slice(&(meta.len() as u16).to_be_bytes());
    plain.extend_from_slice(&meta);
    plain.extend_from_slice(&s.data);
    if let Some(k) = &s.key {
        plain.extend_from_slice(k);
    }
    if plain.len() > MAX_PLAIN {
        let n = plain.len();
        plain.zeroize();
        return Err(Error::TooBig(n));
    }
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let r = z.write_all(&plain);
    plain.zeroize();
    r.map_err(|_| Error::Corrupt)?;
    z.finish().map_err(|_| Error::Corrupt)
}

fn unpack(mut z: Vec<u8>) -> Result<Shared, Error> {
    let mut plain = Vec::new();
    let r = flate2::read::DeflateDecoder::new(z.as_slice()).take(MAX_PLAIN as u64 + 1).read_to_end(&mut plain);
    z.zeroize();
    let out = (|| {
        r.map_err(|_| Error::Corrupt)?;
        if plain.len() > MAX_PLAIN || plain.len() < 2 {
            return Err(Error::Corrupt);
        }
        let ml = u16::from_be_bytes([plain[0], plain[1]]) as usize;
        if ml > MAX_META || plain.len() < 2 + ml {
            return Err(Error::Corrupt);
        }
        let m: Meta = serde_json::from_slice(&plain[2..2 + ml]).map_err(|_| Error::Corrupt)?;
        let rest = &plain[2 + ml..];
        if rest.len() != m.size as usize + m.key_size as usize || m.key_name.is_some() != (m.key_size > 0) {
            return Err(Error::Corrupt);
        }
        if !valid_meta(&m) || m.size == 0 {
            return Err(Error::Invalid);
        }
        let (d, k) = rest.split_at(m.size as usize);
        let key = (!k.is_empty()).then(|| k.to_vec());
        Ok(Shared { meta: m, data: d.to_vec(), key })
    })();
    plain.zeroize();
    out
}

fn scrypt_recipient(pw: &SecretString) -> age::scrypt::Recipient {
    let mut r = age::scrypt::Recipient::new(pw.clone());
    // Las pruebas usan un factor bajo para ir rápido.
    r.set_work_factor(if cfg!(test) { 10 } else { WORK_FACTOR });
    r
}

/// Crea el enlace. `password` = modo contraseña; si no, clave aleatoria, que
/// va dentro del enlace (`embed`) o se devuelve aparte.
pub fn encode(s: &Shared, password: Option<&SecretString>, embed: bool) -> Result<Link, Error> {
    let z = pack(s)?;
    let (mode, secret, recipient): (Mode, Option<SecretString>, Box<dyn age::Recipient>) = match password {
        Some(pw) => (Mode::Password, None, Box::new(scrypt_recipient(pw))),
        None => {
            // Una clave post-cuántica (ML-KEM) no cabe en un enlace: X25519 a propósito.
            #[allow(deprecated)]
            let id = age::x25519::Identity::generate();
            (Mode::Key, Some(id.to_string()), Box::new(id.to_public()))
        }
    };
    let enc = age::Encryptor::with_recipients(std::iter::once(recipient.as_ref())).map_err(|_| Error::Corrupt)?;
    let mut blob = vec![MAGIC[0], MAGIC[1], MAGIC[2], VERSION, mode as u8];
    let mut w = enc.wrap_output(&mut blob).map_err(|_| Error::Corrupt)?;
    w.write_all(&z).map_err(|_| Error::Corrupt)?;
    w.finish().map_err(|_| Error::Corrupt)?;
    let mut link = format!("{PREFIX}{}", B64.encode(&blob));
    let secret = match (secret, embed) {
        (Some(k), true) => {
            link.push_str("#k=");
            link.push_str(k.expose_secret());
            None
        }
        (k, _) => k,
    };
    if link.len() > MAX_LINK {
        let n = link.len();
        link.zeroize();
        return Err(Error::TooBig(n));
    }
    Ok(Link { link: SecretString::from(link), secret })
}

/// Enlace ya troceado: la carga y la clave si venía dentro.
#[derive(Debug)]
pub struct Parsed {
    #[allow(dead_code)] // solo para diagnóstico y pruebas
    pub version: u8,
    pub mode: Mode,
    blob: Vec<u8>,
    pub key: Option<SecretString>,
}

fn valid_key(k: &str) -> bool {
    k.len() == 74 && k.starts_with("AGE-SECRET-KEY-1") && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
}

/// Analiza el texto pegado (o el argumento de la línea de órdenes) con límites
/// estrictos. No descifra: dice qué hace falta (clave o contraseña).
pub fn parse(text: &str) -> Result<Parsed, Error> {
    let t = text.trim();
    if t.len() > MAX_LINK + 16 {
        return Err(Error::BadLink);
    }
    // El esquema no distingue mayúsculas; el resto sí (base64url).
    if t.len() < PREFIX.len() || !t.is_char_boundary(PREFIX.len()) || !t[..PREFIX.len()].eq_ignore_ascii_case(PREFIX) {
        return Err(Error::BadLink);
    }
    let rest = &t[PREFIX.len()..];
    let (d, frag) = match rest.split_once('#') {
        Some((d, f)) => (d, Some(f)),
        None => (rest, None),
    };
    // Algunos lanzadores añaden «/» al final.
    let d = d.strip_suffix('/').unwrap_or(d);
    if d.is_empty() || !d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(Error::BadLink);
    }
    let key = match frag {
        None => None,
        Some(f) => {
            let k = f.strip_prefix("k=").ok_or(Error::BadLink)?;
            if !valid_key(k) {
                return Err(Error::BadLink);
            }
            Some(SecretString::from(k.to_string()))
        }
    };
    let blob = B64.decode(d).map_err(|_| Error::BadLink)?;
    if blob.len() < 5 || &blob[..3] != MAGIC {
        return Err(Error::BadLink);
    }
    if blob[3] != VERSION {
        return Err(Error::Version(blob[3]));
    }
    let mode = match blob[4] {
        0 => Mode::Key,
        1 => Mode::Password,
        _ => return Err(Error::BadLink),
    };
    Ok(Parsed { version: blob[3], mode, blob, key })
}

/// Descifra. `secret` es la clave pegada aparte o la contraseña; si el enlace
/// ya traía la clave, se usa esa.
pub fn decode(p: &Parsed, secret: Option<&SecretString>) -> Result<Shared, Error> {
    let dec = age::Decryptor::new(&p.blob[5..]).map_err(|_| Error::Corrupt)?;
    let map = |e: age::DecryptError| match e {
        age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys | age::DecryptError::InvalidMac => Error::Auth,
        _ => Error::Corrupt,
    };
    let mut z = Vec::new();
    let r = match p.mode {
        Mode::Key => {
            let k = p.key.as_ref().or(secret).ok_or(Error::NeedSecret)?;
            let k = k.expose_secret().trim();
            if !valid_key(k) {
                return Err(Error::Auth);
            }
            if dec.is_scrypt() {
                return Err(Error::Corrupt);
            }
            let id: age::x25519::Identity = k.parse().map_err(|_| Error::Auth)?;
            dec.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(map)?.take(MAX_PLAIN as u64 + 1).read_to_end(&mut z)
        }
        Mode::Password => {
            let pw = secret.ok_or(Error::NeedSecret)?;
            if !dec.is_scrypt() {
                return Err(Error::Corrupt);
            }
            let mut id = age::scrypt::Identity::new(pw.clone());
            id.set_max_work_factor(MAX_WORK_FACTOR);
            dec.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(map)?.take(MAX_PLAIN as u64 + 1).read_to_end(&mut z)
        }
    };
    // Un fallo a mitad del flujo es un bloque manipulado o cortado.
    if r.is_err() || z.len() > MAX_PLAIN {
        z.zeroize();
        return Err(if r.is_err() { Error::Auth } else { Error::Corrupt });
    }
    unpack(z)
}

/// Argumentos de la línea de órdenes: el primer `pm3studio://` válido. Se
/// ignora cualquier otro argumento con ese esquema mal formado.
pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    args.into_iter().skip(1).take(8).find(|a| a.len() <= MAX_LINK + 16 && a.get(..SCHEME.len() + 3).is_some_and(|p| p.eq_ignore_ascii_case("pm3studio://")) && parse(a).is_ok())
}

/// Matriz del QR (true = módulo oscuro) o `None` si el enlace no cabe.
pub fn qr(link: &str) -> Option<(usize, Vec<bool>)> {
    if link.len() > MAX_QR {
        return None;
    }
    let code = qrcode::QrCode::with_error_correction_level(link.as_bytes(), qrcode::EcLevel::L).ok()?;
    let w = code.width();
    Some((w, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// Registro del esquema en Windows: (subclave bajo HKCU, nombre, valor).
#[cfg_attr(not(windows), allow(dead_code))] // solo Windows (y pruebas)
pub fn registry_entries(exe: &str) -> Vec<(String, String, String)> {
    let base = format!(r"Software\Classes\{SCHEME}");
    vec![
        (base.clone(), String::new(), "URL:PM3 Studio".into()),
        (base.clone(), "URL Protocol".into(), String::new()),
        (format!(r"{base}\DefaultIcon"), String::new(), format!("\"{exe}\",0")),
        (format!(r"{base}\shell\open\command"), String::new(), format!("\"{exe}\" \"%1\"")),
    ]
}

/// Fichero `.desktop` para Linux; `exe` va entre comillas según la especificación.
#[cfg_attr(windows, allow(dead_code))]
pub fn desktop_entry(exe: &str) -> String {
    let q = exe.replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$");
    format!(
        "[Desktop Entry]\nType=Application\nName=PM3 Studio\nExec=\"{q}\" %u\nNoDisplay=true\nTerminal=false\nMimeType=x-scheme-handler/{SCHEME};\n"
    )
}

#[cfg_attr(windows, allow(dead_code))]
pub const DESKTOP_FILE: &str = "pm3-studio-link.desktop";

/// Registra el esquema para el usuario actual.
pub fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        for (k, n, v) in registry_entries(&exe) {
            crate::platform::reg_set_hkcu(&k, &n, &v)?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let dir = directories::BaseDirs::new().ok_or("no home")?.data_local_dir().join("applications");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(DESKTOP_FILE), desktop_entry(&exe)).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("xdg-mime").args(["default", DESKTOP_FILE, &format!("x-scheme-handler/{SCHEME}")]).status();
        Ok(())
    }
}

/// Quita el registro del esquema.
pub fn unregister() -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::platform::reg_delete_tree_hkcu(&format!(r"Software\Classes\{SCHEME}"))
    }
    #[cfg(not(windows))]
    {
        let dir = directories::BaseDirs::new().ok_or("no home")?.data_local_dir().join("applications");
        match std::fs::remove_file(dir.join(DESKTOP_FILE)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(key: bool) -> Shared {
        Shared {
            meta: Meta {
                kind: "kind-mfc".into(),
                uid: Some("DEADBEEF".into()),
                label: "Portal 3ºB".into(),
                name: "hf-mf-DEADBEEF-dump.json".into(),
                key_name: key.then(|| "hf-mf-DEADBEEF-key.bin".into()),
                ..Default::default()
            },
            data: (0..1024u32).map(|i| (i * 7 % 251) as u8).collect(),
            key: key.then(|| vec![0xFF; 96]),
        }
    }

    fn pw(s: &str) -> SecretString {
        SecretString::from(s.to_string())
    }

    #[test]
    fn round_trip_embedded_and_separate_key() {
        for key in [false, true] {
            let s = sample(key);
            let l = encode(&s, None, true).unwrap();
            assert!(l.secret.is_none() && l.link.expose_secret().contains("#k=AGE-SECRET-KEY-1"));
            let got = decode(&parse(l.link.expose_secret()).unwrap(), None).unwrap();
            assert_eq!(got.data, s.data);
            assert_eq!(got.key, s.key);
            assert_eq!(got.meta.label, s.meta.label);
            assert_eq!(got.meta.size, 1024);
        }
        let s = sample(false);
        let l = encode(&s, None, false).unwrap();
        let p = parse(l.link.expose_secret()).unwrap();
        assert_eq!(decode(&p, None).unwrap_err(), Error::NeedSecret);
        assert_eq!(decode(&p, l.secret.as_ref()).unwrap().data, s.data);
    }

    #[test]
    fn password_round_trip_and_wrong_password() {
        let s = sample(true);
        let l = encode(&s, Some(&pw("correct horse")), true).unwrap();
        assert!(!l.link.expose_secret().contains('#') && l.secret.is_none());
        let p = parse(l.link.expose_secret()).unwrap();
        assert_eq!(p.mode, Mode::Password);
        assert_eq!(decode(&p, None).unwrap_err(), Error::NeedSecret);
        assert_eq!(decode(&p, Some(&pw("wrong"))).unwrap_err(), Error::Auth);
        assert_eq!(decode(&p, Some(&pw("correct horse"))).unwrap().key, s.key);
    }

    #[test]
    fn wrong_key_and_tamper_and_truncation() {
        let s = sample(false);
        let a = encode(&s, None, false).unwrap();
        let b = encode(&s, None, false).unwrap();
        let p = parse(a.link.expose_secret()).unwrap();
        assert_eq!(decode(&p, b.secret.as_ref()).unwrap_err(), Error::Auth);
        assert_eq!(decode(&p, Some(&pw("AGE-SECRET-KEY-1nope"))).unwrap_err(), Error::Auth);
        // Un byte cambiado en el cuerpo cifrado.
        let link = a.link.expose_secret().to_string();
        let mut blob = B64.decode(&link[PREFIX.len()..]).unwrap();
        let n = blob.len();
        blob[n - 20] ^= 1;
        let t = format!("{PREFIX}{}", B64.encode(&blob));
        assert_eq!(decode(&parse(&t).unwrap(), a.secret.as_ref()).unwrap_err(), Error::Auth);
        // Cortado.
        for cut in [10, 40, n - 5] {
            let t = format!("{PREFIX}{}", B64.encode(&B64.decode(&link[PREFIX.len()..]).unwrap()[..cut]));
            let r = parse(&t).and_then(|p| decode(&p, a.secret.as_ref()));
            assert!(matches!(r, Err(Error::Auth | Error::Corrupt | Error::BadLink)), "cut {cut}: {r:?}");
        }
    }

    #[test]
    fn version_and_size_limits() {
        let mut blob = b"P3S".to_vec();
        blob.extend([2, 0, 1, 2, 3]);
        assert_eq!(parse(&format!("{PREFIX}{}", B64.encode(&blob))).unwrap_err(), Error::Version(2));
        // Datos sin estructura no se comprimen: no caben en 8 KB.
        let mut x = 0x1234_5678u32;
        let noise: Vec<u8> = (0..16 * 1024)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        let mut s = sample(false);
        s.data = noise;
        assert!(matches!(encode(&s, None, true), Err(Error::TooBig(_))));
        let mut s = sample(false);
        s.data = vec![0; MAX_PLAIN + 1];
        assert!(matches!(encode(&s, None, true), Err(Error::TooBig(_))));
    }

    #[test]
    fn decompression_bomb_is_bounded() {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(&vec![0u8; MAX_PLAIN * 4]).unwrap();
        assert_eq!(unpack(z.finish().unwrap()).unwrap_err(), Error::Corrupt);
    }

    #[test]
    fn hostile_links_and_metadata_are_rejected() {
        for bad in [
            "",
            "pm3studio://import?d=",
            "pm3studio://import?x=AAAA",
            "http://import?d=AAAA",
            "pm3studio://import?d=AA AA",
            "pm3studio://import?d=AA%2FAA",
            "pm3studio://import?d=UDNT#x=1",
            "pm3studio://import?d=UDNTAQA#k=AGE-SECRET-KEY-1\"; rm -rf",
            "pm3studio://import?d=QUFBQUFB",
            "pm3studio://import?d=UDNTAQk",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse(&format!("{PREFIX}{}", "A".repeat(MAX_LINK + 100))).is_err());
        assert!(parse("  PM3STUDIO://IMPORT?d=UDNTAQA/ ").is_ok());
        for n in ["../x.bin", "a/b.bin", r"a\b.bin", "x.exe", ".bin", "con:.bin", "a\nb.bin", "a..bin"] {
            assert!(!valid_name(n), "{n}");
        }
        let mut s = sample(false);
        s.meta.name = "../../evil.bin".into();
        assert_eq!(encode(&s, None, true).err(), Some(Error::Invalid));
        let mut s = sample(false);
        s.meta.uid = Some("<script>".into());
        assert_eq!(encode(&s, None, true).err(), Some(Error::Invalid));
    }

    #[test]
    fn sec_share_rejects_device_names() {
        for n in ["CON.bin", "nul.json", "COM1.eml", "lpt9.nfc", "aux.dic", "Prn.mfd", "CON .bin", "a.bin ", " a.bin", "com1.dump.bin"] {
            assert!(!valid_name(n), "{n}");
        }
        for n in ["COM0.bin", "console.bin", "hf-mf-DEADBEEF-dump.json", "lpt.eml"] {
            assert!(valid_name(n), "{n}");
        }
        let mut s = sample(false);
        s.meta.name = "NUL.bin".into();
        assert_eq!(encode(&s, None, true).err(), Some(Error::Invalid));
    }

    /// Cambia el factor de trabajo escrito en la cabecera scrypt del enlace.
    fn with_work_factor(link: &str, n: u8) -> String {
        let mut blob = B64.decode(&link[PREFIX.len()..]).unwrap();
        let at = blob.windows(10).position(|w| w == b"-> scrypt ").unwrap();
        let end = at + blob[at..].iter().position(|&b| b == b'\n').unwrap();
        let sp = at + blob[at..end].iter().rposition(|&b| b == b' ').unwrap();
        blob.splice(sp + 1..end, n.to_string().into_bytes());
        format!("{PREFIX}{}", B64.encode(&blob))
    }

    #[test]
    fn sec_share_scrypt_work_factor_capped() {
        let l = encode(&sample(false), Some(&pw("correct horse")), true).unwrap();
        // El tope no puede quedar por debajo de lo que genera la app.
        const { assert!(WORK_FACTOR <= MAX_WORK_FACTOR) };
        // Un enlace que exige más trabajo del tope se rechaza sin calcular scrypt.
        let t = with_work_factor(l.link.expose_secret(), MAX_WORK_FACTOR + 1);
        let start = std::time::Instant::now();
        assert!(decode(&parse(&t).unwrap(), Some(&pw("correct horse"))).is_err());
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
        // El mismo enlace sin tocar se abre.
        assert!(decode(&parse(l.link.expose_secret()).unwrap(), Some(&pw("correct horse"))).is_ok());
    }

    #[test]
    fn qr_fits_short_links_only() {
        let l = encode(&sample(false), None, true).unwrap();
        let (w, m) = qr(l.link.expose_secret()).unwrap();
        assert_eq!(m.len(), w * w);
        assert!(qr(&"a".repeat(MAX_QR + 1)).is_none());
    }

    #[test]
    fn argv_takes_only_valid_links() {
        let l = encode(&sample(false), None, true).unwrap();
        let link = l.link.expose_secret().to_string();
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(from_args(args(&["exe", "--flag", &link])).as_deref(), Some(link.as_str()));
        assert_eq!(from_args(args(&[&link])), None, "argv[0] nunca cuenta");
        assert_eq!(from_args(args(&["exe", "pm3studio://import?d=../../x"])), None);
        assert_eq!(from_args(args(&["exe", "pm3studio://evil"])), None);
    }

    #[test]
    fn registration_content() {
        let r = registry_entries(r"C:\Apps\pm3-studio.exe");
        assert!(r.iter().all(|(k, _, _)| k.starts_with(r"Software\Classes\pm3studio")));
        assert!(r.iter().any(|(_, n, v)| n == "URL Protocol" && v.is_empty()));
        assert!(r.iter().any(|(k, _, v)| k.ends_with(r"shell\open\command") && v == "\"C:\\Apps\\pm3-studio.exe\" \"%1\""));
        let d = desktop_entry("/opt/pm3 \"studio\"/$bin");
        assert!(d.contains("MimeType=x-scheme-handler/pm3studio;"));
        assert!(d.contains(r#"Exec="/opt/pm3 \"studio\"/\$bin" %u"#));
    }
}
