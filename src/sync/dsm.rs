//! Enlaces de descarga de Synology DSM (File Station) para volcados subidos
//! por WebDAV al NAS.
//!
//! Flujo: `SYNO.API.Info` (descubre rutas y versiones) → `SYNO.API.Auth`
//! login (`format=sid`, código OTP opcional) → subida (WebDAV) →
//! `SYNO.FileStation.Sharing` create → logout (siempre tras un login correcto).
//!
//! Todas las peticiones van por POST (la contraseña y el sid nunca en una URL,
//! que acaba en registros de proxies y servidores). La contraseña y el sid
//! son `SecretString`: no salen en `Debug`, en los errores ni en el registro.
//! HTTPS por defecto; `http://` solo con permiso explícito. Sin redirecciones.

use super::webdav::{pct_decode, pct_encode};
use age::secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::Duration;

/// Tope de una respuesta JSON de la API.
pub const MAX_RESP: u64 = 1024 * 1024;
/// Longitud máxima de la contraseña de un enlace (límite de DSM).
pub const MAX_LINK_PW: usize = 16;
/// Versión de `SYNO.API.Auth` preferida (6: `format=sid` y `otp_code`).
const AUTH_VERSION: u32 = 6;
/// Versión de `SYNO.FileStation.Sharing` preferida.
const SHARE_VERSION: u32 = 3;
const SESSION: &str = "FileStation";
const MAX_URL: usize = 2048;

/// En qué paso falló (los códigos de DSM se repiten entre APIs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Info,
    Auth,
    Share,
}

/// Errores del cliente DSM. Nunca llevan la contraseña, el sid ni el cuerpo
/// de una petición.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Host o puerto no válidos, o `http://` sin permiso.
    BadHost,
    /// No se pudo conectar (DNS, red, TLS, tiempo agotado).
    Net(String),
    /// Respuesta HTTP que no es 200.
    Http(u16),
    /// JSON roto, demasiado grande o sin los campos esperados.
    BadResponse,
    /// El NAS no ofrece la API (DSM antiguo o File Station sin instalar).
    NoApi(&'static str),
    /// Código de error de la API de DSM.
    Api { stage: Stage, code: i64 },
    /// Falta la contraseña de DSM en el almacén del sistema.
    NeedPassword,
}

impl Error {
    /// Clave de traducción (todas aceptan `$code`).
    pub fn key(&self) -> &'static str {
        match self {
            Error::BadHost => "dsm-err-host",
            Error::Net(_) => "dsm-err-net",
            Error::Http(_) => "dsm-err-http",
            Error::BadResponse => "dsm-err-bad",
            Error::NoApi(_) => "dsm-err-noapi",
            Error::NeedPassword => "dsm-err-needpass",
            Error::Api { stage, code } => api_key(*stage, *code),
        }
    }
    /// Detalle de un fallo de red (tipo de error, sin URL ni datos).
    pub fn detail(&self) -> String {
        match self {
            Error::Net(m) => m.clone(),
            _ => String::new(),
        }
    }
    /// Código numérico que acompaña al mensaje (0 si no hay).
    pub fn code(&self) -> i64 {
        match self {
            Error::Http(c) => *c as i64,
            Error::Api { code, .. } => *code,
            _ => 0,
        }
    }
    /// ¿Pide el código de verificación en dos pasos?
    pub fn needs_otp(&self) -> bool {
        matches!(self, Error::Api { stage: Stage::Auth, code: 403 | 404 | 406 })
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.key(), self.code())
    }
}

/// Códigos de DSM → mensaje. Los comunes (100-119) valen para todas las APIs;
/// 400-410 significan cosas distintas en `Auth` y en `FileStation`.
pub fn api_key(stage: Stage, code: i64) -> &'static str {
    match (stage, code) {
        (_, 102..=104) => "dsm-err-noapi",
        (_, 105) => "dsm-err-perm",
        (_, 106 | 107 | 119) => "dsm-err-session",
        (Stage::Auth, 400) => "dsm-err-login",
        (Stage::Auth, 401) => "dsm-err-disabled",
        (Stage::Auth, 402) => "dsm-err-denied",
        (Stage::Auth, 403) => "dsm-err-otp-needed",
        (Stage::Auth, 404) => "dsm-err-otp-bad",
        (Stage::Auth, 406) => "dsm-err-otp-enforce",
        (Stage::Auth, 407) => "dsm-err-blocked",
        (Stage::Auth, 408..=410) => "dsm-err-expired",
        (Stage::Share, 402) => "dsm-err-busy",
        (Stage::Share, 403..=407) => "dsm-err-perm",
        (Stage::Share, 408) => "dsm-err-nofile",
        (Stage::Share, 412 | 413 | 418..=420) => "dsm-err-name",
        (Stage::Share, 2000) => "dsm-err-share-missing",
        (Stage::Share, 2001) => "dsm-err-share-limit",
        (Stage::Share, 2002) => "dsm-err-share-access",
        _ => "dsm-err-code",
    }
}

/// Ajustes de DSM (dentro de los de sincronización). La contraseña nunca va
/// aquí: solo en el almacén de credenciales del sistema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Nombre o IP del NAS, sin esquema ni ruta.
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Usar `http://` (sin cifrar).
    pub http: bool,
    /// Confirmación explícita del aviso de `http://`.
    pub allow_http: bool,
    /// Carpeta (relativa a la URL WebDAV) donde se suben los volcados compartidos.
    pub folder: String,
    /// Caducidad por defecto de los enlaces, en días (0 = sin caducidad).
    pub expire_days: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { host: String::new(), port: 5001, user: String::new(), http: false, allow_http: false, folder: "pm3-share".into(), expire_days: 7 }
    }
}

/// Nombre o IP razonable: sin esquema, usuario, ruta, consulta ni espacios.
/// IPv6 entre corchetes.
pub fn valid_host(h: &str) -> bool {
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    if let Some(inner) = h.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return !inner.is_empty() && inner.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
    }
    h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !h.starts_with(['-', '.'])
}

impl Prefs {
    /// `https://host:puerto` (o `http://` si se permitió).
    pub fn base_url(&self) -> Result<String, Error> {
        let host = self.host.trim();
        if !valid_host(host) || self.port == 0 || (self.http && !self.allow_http) {
            return Err(Error::BadHost);
        }
        Ok(format!("{}://{host}:{}", if self.http { "http" } else { "https" }, self.port))
    }
    pub fn configured(&self) -> bool {
        self.base_url().is_ok() && !self.user.trim().is_empty() && folder_rel(&self.folder).is_some()
    }
    /// Identifica la credencial en el almacén del sistema.
    pub fn id(&self) -> String {
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(format!("dsm|{}|{}|{}", self.host.trim().to_ascii_lowercase(), self.port, self.user.trim()).as_bytes());
        d.iter().take(8).map(|x| format!("{x:02x}")).collect()
    }
    fn keyring_name(&self) -> String {
        format!("dsm-{}", self.id())
    }
    pub fn keyring_set(&self, pw: &str) -> bool {
        super::keyring_set(&self.keyring_name(), pw)
    }
    pub fn keyring_get(&self) -> Option<SecretString> {
        super::keyring_get(&self.keyring_name()).map(SecretString::from)
    }
    pub fn keyring_forget(&self) {
        super::keyring_forget(&self.keyring_name())
    }
}

/// Carpeta de subida normalizada (`a/b`), validada como ruta relativa segura.
/// `""` = la raíz de la URL WebDAV.
pub fn folder_rel(f: &str) -> Option<String> {
    let f = f.trim().trim_matches('/');
    // Ni la raíz ni nada de lo sincronizado: un .zip con claves acabaría en
    // las bibliotecas de todos los equipos (o mezclado con el índice/la clave).
    let first = f.split('/').next().unwrap_or_default().to_lowercase();
    let reserved = ["dumps", super::INDEX, super::REMOTE_TRASH, super::crypt::KEY_FILE].iter().any(|r| first == *r || first == format!("{r}{}", super::crypt::EXT));
    if f.is_empty() || reserved {
        return None;
    }
    (crate::backup::safe_rel(f).is_ok() && !f.contains(',') && !f.split('/').any(|s| s.starts_with('.'))).then(|| f.to_string())
}

/// Ruta en File Station del fichero subido: la ruta base de la URL WebDAV
/// (en Synology, la carpeta compartida) + carpeta + nombre.
pub fn station_path(webdav_base: &str, rel: &str) -> Option<String> {
    let base = pct_decode(webdav_base)?;
    let p = format!("{}/{}", base.trim_end_matches('/'), rel.trim_start_matches('/'));
    // Raíz de la URL = raíz del NAS: no es una carpeta compartida.
    (!base.trim_matches('/').is_empty() && !p.contains(',')).then_some(p)
}

/// Transporte de la API: POST de un formulario a `/webapi/<ruta>`.
pub trait Transport {
    fn post(&mut self, path: &str, form: &[(&str, &str)]) -> Result<(u16, Vec<u8>), Error>;
}

/// Transporte real sobre `ureq`, como el cliente WebDAV: TLS por defecto
/// (certificados del sistema/webpki), sin redirecciones, tiempos acotados.
pub struct Ureq {
    base: String,
    agent: ureq::Agent,
}

impl Ureq {
    pub fn new(p: &Prefs) -> Result<Ureq, Error> {
        let base = p.base_url()?;
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(60)).redirects(0).user_agent(concat!("pm3-studio/", env!("CARGO_PKG_VERSION"))).build();
        Ok(Ureq { base, agent })
    }
}

impl Transport for Ureq {
    fn post(&mut self, path: &str, form: &[(&str, &str)]) -> Result<(u16, Vec<u8>), Error> {
        let url = format!("{}/webapi/{}", self.base, path.split('/').map(pct_encode).collect::<Vec<_>>().join("/"));
        let resp = match self.agent.post(&url).send_form(form) {
            Ok(r) => r,
            Err(ureq::Error::Status(c, _)) => return Err(Error::Http(c)),
            // Solo el tipo de fallo: el mensaje completo podría llevar la URL.
            Err(ureq::Error::Transport(t)) => return Err(Error::Net(t.kind().to_string())),
        };
        let status = resp.status();
        let mut buf = Vec::new();
        resp.into_reader().take(MAX_RESP + 1).read_to_end(&mut buf).map_err(|e| Error::Net(e.kind().to_string()))?;
        if buf.len() as u64 > MAX_RESP {
            return Err(Error::BadResponse);
        }
        Ok((status, buf))
    }
}

/// Una API descubierta: ruta CGI y versión elegida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Api {
    pub path: String,
    pub version: u32,
}

/// Rutas de API que acepta el cliente (no se sigue cualquier cosa que diga el servidor).
fn valid_cgi(p: &str) -> bool {
    !p.is_empty() && p.len() <= 64 && !p.contains("..") && !p.starts_with('/') && p.ends_with(".cgi") && p.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

/// `{success, data|error}` → `data`, o el código de error en `stage`.
fn call(t: &mut dyn Transport, stage: Stage, path: &str, form: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
    let (status, body) = t.post(path, form)?;
    if status != 200 {
        return Err(Error::Http(status));
    }
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|_| Error::BadResponse)?;
    match v.get("success").and_then(|s| s.as_bool()) {
        Some(true) => Ok(v.get("data").cloned().unwrap_or(serde_json::Value::Null)),
        Some(false) => Err(Error::Api { stage, code: v.pointer("/error/code").and_then(|c| c.as_i64()).unwrap_or(100) }),
        None => Err(Error::BadResponse),
    }
}

fn pick(data: &serde_json::Value, name: &'static str, want: u32) -> Result<Api, Error> {
    let a = data.get(name).ok_or(Error::NoApi(name))?;
    let path = a.get("path").and_then(|p| p.as_str()).ok_or(Error::BadResponse)?;
    let min = a.get("minVersion").and_then(|v| v.as_u64()).ok_or(Error::BadResponse)? as u32;
    let max = a.get("maxVersion").and_then(|v| v.as_u64()).ok_or(Error::BadResponse)? as u32;
    if !valid_cgi(path) || min > max {
        return Err(Error::BadResponse);
    }
    let version = want.min(max);
    if version < min || version < 2 {
        return Err(Error::NoApi(name));
    }
    Ok(Api { path: path.to_string(), version })
}

/// `SYNO.API.Info`: rutas y versiones de `Auth` y `FileStation.Sharing`.
pub fn discover(t: &mut dyn Transport) -> Result<(Api, Api), Error> {
    let data = call(t, Stage::Info, "query.cgi", &[("api", "SYNO.API.Info"), ("version", "1"), ("method", "query"), ("query", "SYNO.API.Auth,SYNO.FileStation.Sharing")])?;
    Ok((pick(&data, "SYNO.API.Auth", AUTH_VERSION)?, pick(&data, "SYNO.FileStation.Sharing", SHARE_VERSION)?))
}

/// Inicia sesión y devuelve el sid. `otp` = código de verificación en dos pasos.
pub fn login(t: &mut dyn Transport, auth: &Api, user: &str, pw: &SecretString, otp: Option<&str>) -> Result<SecretString, Error> {
    let v = auth.version.to_string();
    let mut form = vec![("api", "SYNO.API.Auth"), ("version", v.as_str()), ("method", "login"), ("account", user), ("passwd", pw.expose_secret()), ("session", SESSION), ("format", "sid")];
    let otp = otp.map(str::trim).filter(|o| !o.is_empty());
    if let Some(o) = otp {
        form.push(("otp_code", o));
    }
    let data = call(t, Stage::Auth, &auth.path, &form)?;
    let sid = data.get("sid").and_then(|s| s.as_str()).filter(|s| !s.is_empty() && s.len() <= 512).ok_or(Error::BadResponse)?;
    Ok(SecretString::from(sid.to_string()))
}

/// Cierra la sesión (mejor esfuerzo).
pub fn logout(t: &mut dyn Transport, auth: &Api, sid: &SecretString) -> Result<(), Error> {
    let v = auth.version.to_string();
    call(t, Stage::Auth, &auth.path, &[("api", "SYNO.API.Auth"), ("version", v.as_str()), ("method", "logout"), ("session", SESSION), ("_sid", sid.expose_secret())]).map(|_| ())
}

/// Opciones del enlace.
#[derive(Clone, Debug, Default)]
pub struct LinkOpts {
    /// Contraseña del enlace (como mucho `MAX_LINK_PW` caracteres).
    pub password: Option<SecretString>,
    /// Caducidad `AAAA-MM-DD`.
    pub expires: Option<String>,
}

fn valid_date(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Solo `http(s)://` sin espacios ni caracteres de control, con tope.
pub fn valid_link(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    // Sin caracteres invisibles ni de dirección (un enlace que se lee distinto de lo que abre).
    let hidden = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
    (l.starts_with("https://") || l.starts_with("http://")) && u.len() <= MAX_URL && !u.chars().any(|c| c.is_control() || c.is_whitespace() || hidden(c) || c == '"' || c == '<' || c == '>')
}

/// ¿El enlace va cifrado? (DSM puede devolver `http://`: se avisa).
pub fn is_https(u: &str) -> bool {
    u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

/// `SYNO.FileStation.Sharing` create para una ruta; devuelve la URL.
pub fn create_link(t: &mut dyn Transport, share: &Api, sid: &SecretString, path: &str, o: &LinkOpts) -> Result<String, Error> {
    if path.contains(',') || !path.starts_with('/') {
        return Err(Error::Api { stage: Stage::Share, code: 418 });
    }
    let v = share.version.to_string();
    let mut form = vec![("api", "SYNO.FileStation.Sharing"), ("version", v.as_str()), ("method", "create"), ("path", path), ("_sid", sid.expose_secret())];
    if let Some(pw) = o.password.as_ref().filter(|p| !p.expose_secret().is_empty()) {
        if pw.expose_secret().chars().count() > MAX_LINK_PW {
            return Err(Error::Api { stage: Stage::Share, code: 400 });
        }
        form.push(("password", pw.expose_secret()));
    }
    if let Some(d) = o.expires.as_deref() {
        if !valid_date(d) {
            return Err(Error::Api { stage: Stage::Share, code: 400 });
        }
        form.push(("date_expired", d));
    }
    let data = call(t, Stage::Share, &share.path, &form)?;
    let link = data.get("links").and_then(|l| l.as_array()).and_then(|l| l.first()).ok_or(Error::BadResponse)?;
    if let Some(code) = link.get("error").and_then(|c| c.as_i64()).filter(|c| *c != 0) {
        return Err(Error::Api { stage: Stage::Share, code });
    }
    let url = link.get("url").and_then(|u| u.as_str()).ok_or(Error::BadResponse)?;
    if !valid_link(url) {
        return Err(Error::BadResponse);
    }
    Ok(url.to_string())
}

/// Fallo del flujo completo: en la subida (WebDAV) o en DSM.
#[derive(Debug)]
pub enum Fail {
    Upload(super::Error),
    Dsm(Error),
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail::Dsm(e)
    }
}

/// Flujo completo: descubrir, iniciar sesión, `upload` (devuelve la ruta en
/// File Station), crear el enlace y cerrar sesión. Se inicia sesión antes de
/// subir: una contraseña mala o un OTP pendiente no dejan ficheros en el NAS.
pub fn share(t: &mut dyn Transport, user: &str, pw: &SecretString, otp: Option<&str>, opts: &LinkOpts, upload: impl FnOnce() -> Result<String, super::Error>) -> Result<String, Fail> {
    let (auth, sh) = discover(t)?;
    let sid = login(t, &auth, user, pw, otp)?;
    let res = match upload() {
        Ok(path) => create_link(t, &sh, &sid, &path, opts).map_err(Fail::Dsm),
        Err(e) => Err(Fail::Upload(e)),
    };
    let _ = logout(t, &auth, &sid);
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    const PW: &str = "Sup3r-s3cr3t-pw!";
    const SID: &str = "sid-0123456789abcdef";

    #[derive(Default)]
    struct Mock {
        replies: VecDeque<Result<(u16, String), Error>>,
        calls: Vec<(String, Vec<(String, String)>)>,
    }

    impl Mock {
        fn with(r: &[&str]) -> Mock {
            Mock { replies: r.iter().map(|s| Ok((200, s.to_string()))).collect(), ..Default::default() }
        }
        fn field(&self, i: usize, k: &str) -> Option<String> {
            self.calls[i].1.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone())
        }
        fn method(&self, i: usize) -> String {
            self.field(i, "method").unwrap_or_default()
        }
    }

    impl Transport for Mock {
        fn post(&mut self, path: &str, form: &[(&str, &str)]) -> Result<(u16, Vec<u8>), Error> {
            self.calls.push((path.to_string(), form.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()));
            self.replies.pop_front().unwrap_or(Err(Error::Net("no reply".into()))).map(|(c, s)| (c, s.into_bytes()))
        }
    }

    const INFO: &str = r#"{"data":{"SYNO.API.Auth":{"maxVersion":7,"minVersion":1,"path":"entry.cgi"},"SYNO.FileStation.Sharing":{"maxVersion":3,"minVersion":1,"path":"entry.cgi","requestFormat":"JSON"}},"success":true}"#;
    const INFO_DSM6: &str = r#"{"data":{"SYNO.API.Auth":{"maxVersion":6,"minVersion":1,"path":"auth.cgi"},"SYNO.FileStation.Sharing":{"maxVersion":2,"minVersion":1,"path":"FileStation/file_sharing.cgi"}},"success":true}"#;
    const LOGIN_OK: &str = r#"{"data":{"sid":"sid-0123456789abcdef"},"success":true}"#;
    const OK: &str = r#"{"success":true}"#;
    const LINK: &str = r#"{"data":{"links":[{"error":0,"has_password":true,"id":"AbCdEf","path":"/pm3/pm3-share/a.zip","url":"https://nas.example:5001/sharing/AbCdEf"}]},"success":true}"#;

    fn fail(code: i64) -> String {
        format!(r#"{{"error":{{"code":{code}}},"success":false}}"#)
    }

    fn pw() -> SecretString {
        SecretString::from(PW.to_string())
    }

    #[test]
    fn dsm_discovery_picks_paths_and_versions() {
        let mut m = Mock::with(&[INFO]);
        let (a, s) = discover(&mut m).unwrap();
        assert_eq!(a, Api { path: "entry.cgi".into(), version: 6 });
        assert_eq!(s, Api { path: "entry.cgi".into(), version: 3 });
        assert_eq!(m.calls[0].0, "query.cgi");
        assert_eq!(m.field(0, "api").as_deref(), Some("SYNO.API.Info"));
        assert!(m.field(0, "query").unwrap().contains("SYNO.FileStation.Sharing"));
        // DSM 6: otras rutas y versiones más bajas.
        let (a, s) = discover(&mut Mock::with(&[INFO_DSM6])).unwrap();
        assert_eq!((a.path.as_str(), a.version, s.path.as_str(), s.version), ("auth.cgi", 6, "FileStation/file_sharing.cgi", 2));
    }

    #[test]
    fn dsm_discovery_rejects_missing_or_hostile_apis() {
        let no_share = r#"{"data":{"SYNO.API.Auth":{"maxVersion":7,"minVersion":1,"path":"entry.cgi"}},"success":true}"#;
        assert_eq!(discover(&mut Mock::with(&[no_share])), Err(Error::NoApi("SYNO.FileStation.Sharing")));
        for bad in ["../../etc/passwd.cgi", "/abs.cgi", "http://otro/x.cgi", "entry.php"] {
            let j = INFO.replacen("\"path\":\"entry.cgi\"", &format!("\"path\":{}", serde_json::to_string(bad).unwrap()), 1);
            assert_eq!(discover(&mut Mock::with(&[&j])), Err(Error::BadResponse), "{bad}");
        }
        let old = r#"{"data":{"SYNO.API.Auth":{"maxVersion":1,"minVersion":1,"path":"auth.cgi"},"SYNO.FileStation.Sharing":{"maxVersion":3,"minVersion":1,"path":"entry.cgi"}},"success":true}"#;
        assert_eq!(discover(&mut Mock::with(&[old])), Err(Error::NoApi("SYNO.API.Auth")));
        assert_eq!(discover(&mut Mock::with(&["<html>"])), Err(Error::BadResponse));
        let mut m = Mock { replies: VecDeque::from([Ok((502, String::new()))]), ..Default::default() };
        assert_eq!(discover(&mut m), Err(Error::Http(502)));
    }

    #[test]
    fn dsm_login_success_and_failures() {
        let auth = Api { path: "entry.cgi".into(), version: 6 };
        let mut m = Mock::with(&[LOGIN_OK]);
        let sid = login(&mut m, &auth, "ana", &pw(), None).unwrap();
        assert_eq!(sid.expose_secret(), SID);
        assert_eq!(m.field(0, "format").as_deref(), Some("sid"));
        assert_eq!(m.field(0, "session").as_deref(), Some("FileStation"));
        assert_eq!(m.field(0, "account").as_deref(), Some("ana"));
        assert_eq!(m.field(0, "passwd").as_deref(), Some(PW));
        assert_eq!(m.field(0, "otp_code"), None);
        // Con OTP.
        let mut m = Mock::with(&[LOGIN_OK]);
        login(&mut m, &auth, "ana", &pw(), Some(" 123456 ")).unwrap();
        assert_eq!(m.field(0, "otp_code").as_deref(), Some("123456"));
        // Contraseña mala, 2FA pedido, OTP malo.
        let e = login(&mut Mock::with(&[&fail(400)]), &auth, "ana", &pw(), None).unwrap_err();
        assert_eq!((e.key(), e.needs_otp()), ("dsm-err-login", false));
        let e = login(&mut Mock::with(&[&fail(403)]), &auth, "ana", &pw(), None).unwrap_err();
        assert_eq!((e.key(), e.needs_otp()), ("dsm-err-otp-needed", true));
        let e = login(&mut Mock::with(&[&fail(404)]), &auth, "ana", &pw(), Some("000000")).unwrap_err();
        assert_eq!((e.key(), e.needs_otp()), ("dsm-err-otp-bad", true));
        // Éxito sin sid: respuesta no válida.
        assert_eq!(login(&mut Mock::with(&[OK]), &auth, "ana", &pw(), None).unwrap_err(), Error::BadResponse);
    }

    #[test]
    fn dsm_share_with_password_and_expiry() {
        let share = Api { path: "entry.cgi".into(), version: 3 };
        let sid = SecretString::from(SID.to_string());
        let mut m = Mock::with(&[LINK]);
        let o = LinkOpts { password: Some(SecretString::from("abc12345".to_string())), expires: Some("2026-12-31".into()) };
        let url = create_link(&mut m, &share, &sid, "/pm3/pm3-share/a.zip", &o).unwrap();
        assert_eq!(url, "https://nas.example:5001/sharing/AbCdEf");
        assert_eq!(m.method(0), "create");
        assert_eq!(m.field(0, "api").as_deref(), Some("SYNO.FileStation.Sharing"));
        assert_eq!(m.field(0, "path").as_deref(), Some("/pm3/pm3-share/a.zip"));
        assert_eq!(m.field(0, "password").as_deref(), Some("abc12345"));
        assert_eq!(m.field(0, "date_expired").as_deref(), Some("2026-12-31"));
        assert_eq!(m.field(0, "_sid").as_deref(), Some(SID));
        // Sin opciones: ni contraseña ni caducidad.
        let mut m = Mock::with(&[LINK]);
        create_link(&mut m, &share, &sid, "/pm3/a.bin", &LinkOpts::default()).unwrap();
        assert_eq!((m.field(0, "password"), m.field(0, "date_expired")), (None, None));
        // Validación local: contraseña larga, fecha mala, coma en la ruta; sin petición.
        let long = LinkOpts { password: Some(SecretString::from("x".repeat(MAX_LINK_PW + 1))), expires: None };
        let mut m = Mock::with(&[LINK]);
        assert!(create_link(&mut m, &share, &sid, "/pm3/a.bin", &long).is_err());
        assert!(create_link(&mut m, &share, &sid, "/pm3/a.bin", &LinkOpts { password: None, expires: Some("31/12/2026".into()) }).is_err());
        assert!(create_link(&mut m, &share, &sid, "/pm3/a,b.bin", &LinkOpts::default()).is_err());
        assert!(m.calls.is_empty());
        // Error por enlace y URL hostil.
        let per_link = r#"{"data":{"links":[{"error":408,"url":""}]},"success":true}"#;
        assert_eq!(create_link(&mut Mock::with(&[per_link]), &share, &sid, "/x/a.bin", &LinkOpts::default()).unwrap_err().key(), "dsm-err-nofile");
        let js = r#"{"data":{"links":[{"url":"javascript:alert(1)"}]},"success":true}"#;
        assert_eq!(create_link(&mut Mock::with(&[js]), &share, &sid, "/x/a.bin", &LinkOpts::default()), Err(Error::BadResponse));
        assert_eq!(create_link(&mut Mock::with(&[&fail(2001)]), &share, &sid, "/x/a.bin", &LinkOpts::default()).unwrap_err().key(), "dsm-err-share-limit");
    }

    #[test]
    fn dsm_full_flow_logs_out_and_uploads_after_login() {
        let mut m = Mock::with(&[INFO, LOGIN_OK, LINK, OK]);
        let o = LinkOpts { password: None, expires: Some("2027-01-01".into()) };
        let mut uploaded = false;
        let url = share(&mut m, "ana", &pw(), None, &o, || {
            uploaded = true;
            Ok("/pm3/pm3-share/a.zip".into())
        })
        .unwrap();
        assert!(uploaded && url.ends_with("/AbCdEf"));
        assert_eq!(m.calls.iter().map(|(_, f)| f.iter().find(|(k, _)| k == "method").map(|x| x.1.clone()).unwrap_or_default()).collect::<Vec<_>>(), ["query", "login", "create", "logout"]);
        assert_eq!(m.field(3, "_sid").as_deref(), Some(SID));
        // Login fallido (2FA): ni subida ni logout.
        let mut m = Mock::with(&[INFO, &fail(403)]);
        let mut uploaded = false;
        let r = share(&mut m, "ana", &pw(), None, &o, || {
            uploaded = true;
            Ok("/x".into())
        });
        assert!(matches!(r, Err(Fail::Dsm(ref e)) if e.needs_otp()));
        assert!(!uploaded && m.calls.len() == 2);
        // Subida fallida o enlace fallido: se cierra sesión igualmente.
        let mut m = Mock::with(&[INFO, LOGIN_OK, OK]);
        let r = share(&mut m, "ana", &pw(), None, &o, || Err(crate::sync::Error::Auth));
        assert!(matches!(r, Err(Fail::Upload(crate::sync::Error::Auth))));
        assert_eq!(m.method(2), "logout");
        let mut m = Mock::with(&[INFO, LOGIN_OK, &fail(408), OK]);
        let r = share(&mut m, "ana", &pw(), None, &o, || Ok("/pm3/a.bin".into()));
        assert!(matches!(r, Err(Fail::Dsm(Error::Api { stage: Stage::Share, code: 408 }))));
        assert_eq!(m.method(3), "logout");
    }

    #[test]
    fn dsm_error_mapping() {
        use Stage::*;
        let cases = [
            (Auth, 400, "dsm-err-login"),
            (Auth, 401, "dsm-err-disabled"),
            (Auth, 402, "dsm-err-denied"),
            (Auth, 403, "dsm-err-otp-needed"),
            (Auth, 404, "dsm-err-otp-bad"),
            (Auth, 406, "dsm-err-otp-enforce"),
            (Auth, 407, "dsm-err-blocked"),
            (Auth, 408, "dsm-err-expired"),
            (Auth, 105, "dsm-err-perm"),
            (Share, 106, "dsm-err-session"),
            (Info, 104, "dsm-err-noapi"),
            (Share, 400, "dsm-err-code"),
            (Share, 407, "dsm-err-perm"),
            (Share, 408, "dsm-err-nofile"),
            (Share, 418, "dsm-err-name"),
            (Share, 2000, "dsm-err-share-missing"),
            (Share, 2001, "dsm-err-share-limit"),
            (Share, 2002, "dsm-err-share-access"),
            (Share, 9999, "dsm-err-code"),
        ];
        for (s, c, k) in cases {
            assert_eq!(api_key(s, c), k, "{s:?} {c}");
            // Cada clave existe en los dos idiomas.
            for lang in [crate::i18n::Lang::Es, crate::i18n::Lang::En] {
                let t = crate::i18n::translate_in(lang, k, &[("code", crate::i18n::Arg::Num(c as f64))]);
                assert_ne!(t, k, "{k} sin traducir");
            }
        }
        // El mismo código cambia de sentido según la API.
        assert_ne!(api_key(Auth, 408), api_key(Share, 408));
    }

    #[test]
    fn sec_dsm_password_never_in_debug_or_errors() {
        let mut errs: Vec<String> = Vec::new();
        for replies in [vec![INFO.to_string(), fail(400)], vec![INFO.to_string(), LOGIN_OK.to_string(), fail(2002), OK.to_string()], vec!["{}".to_string()]] {
            let mut m = Mock { replies: replies.into_iter().map(|s| Ok((200, s))).collect(), ..Default::default() };
            let o = LinkOpts { password: Some(SecretString::from("linkpw99".to_string())), expires: None };
            let r = share(&mut m, "ana", &pw(), Some("123456"), &o, || Ok("/pm3/a.bin".into()));
            let e = r.unwrap_err();
            errs.push(format!("{e:?}"));
            if let Fail::Dsm(d) = &e {
                errs.push(d.to_string());
            }
            errs.push(format!("{o:?}"));
        }
        let sid = login(&mut Mock::with(&[LOGIN_OK]), &Api { path: "entry.cgi".into(), version: 6 }, "ana", &pw(), None).unwrap();
        errs.push(format!("{sid:?}"));
        errs.push(format!("{:?}", pw()));
        let p = Prefs { host: "nas.example".into(), user: "ana".into(), ..Default::default() };
        errs.push(format!("{p:?}"));
        errs.push(serde_json::to_string(&p).unwrap());
        for s in &errs {
            assert!(!s.contains(PW) && !s.contains("linkpw99") && !s.contains(SID), "{s}");
        }
    }

    #[test]
    fn dsm_prefs_host_and_paths() {
        let mut p = Prefs { host: "nas.example".into(), user: "ana".into(), ..Default::default() };
        assert_eq!(p.base_url().unwrap(), "https://nas.example:5001");
        assert!(p.configured());
        p.http = true;
        p.port = 5000;
        assert_eq!(p.base_url(), Err(Error::BadHost), "http sin permiso");
        p.allow_http = true;
        assert_eq!(p.base_url().unwrap(), "http://nas.example:5000");
        for bad in ["", "https://nas", "nas/x", "ana@nas", "nas example", "nas?x", "-nas", "[]"] {
            assert!(!valid_host(bad), "{bad}");
        }
        assert!(valid_host("[fe80::1]") && valid_host("nas-1.lan"));
        assert_eq!(folder_rel(" /pm3-share/ ").as_deref(), Some("pm3-share"));
        for reserved in ["", "/", "dumps", "Dumps/x", "library.json", "library.json.age", "pm3-studio-key.age", ".pm3-trash/a"] {
            assert_eq!(folder_rel(reserved), None, "{reserved}");
        }
        assert_eq!(folder_rel("compartir/dumps").as_deref(), Some("compartir/dumps"));
        for bad in ["../x", "a/../b", ".oculto", "a,b", "C:/x"] {
            assert_eq!(folder_rel(bad), None, "{bad}");
        }
        assert_eq!(station_path("/pm3/", "pm3-share/a.zip").as_deref(), Some("/pm3/pm3-share/a.zip"));
        assert_eq!(station_path("/PM3%20Studio/", "a.bin").as_deref(), Some("/PM3 Studio/a.bin"));
        assert_eq!(station_path("/", "a.bin"), None, "la raíz no es una carpeta compartida");
        // Credencial distinta por host/usuario; ajustes antiguos sin `dsm` cargan con valores por defecto.
        let q = Prefs { user: "otro".into(), ..p.clone() };
        assert_ne!(p.id(), q.id());
        let old: crate::sync::Prefs = serde_json::from_str(r#"{"enabled":true,"kind":"WebDav","url":"https://nas.example/pm3"}"#).unwrap();
        assert_eq!(old.dsm, Prefs::default());
        assert!(valid_link("https://nas.example/sharing/x") && !valid_link("ftp://x") && !valid_link("https://x/a b"));
        for bad in ["https://nas.example/\u{202E}nib.exe", "https://nas\u{200B}.example/x", "https://x/\u{2066}y", "https://x/\u{FEFF}"] {
            assert!(!valid_link(bad), "{bad:?}");
        }
        assert!(is_https("HTTPS://nas/x") && !is_https("http://nas/x") && !is_https("h"));
    }
}
