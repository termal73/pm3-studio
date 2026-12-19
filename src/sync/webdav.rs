//! Cliente WebDAV mínimo (PROPFIND, GET, PUT, MKCOL, MOVE, DELETE) sobre `ureq`.
//! HTTPS por defecto; `http://` solo si el usuario lo permite. Sin redirecciones
//! (no se reenvían credenciales a otro sitio). Las respuestas son entrada no
//! fiable: tamaño acotado, XML leído con un analizador propio sin DTD ni
//! entidades externas, rutas validadas y confinadas bajo la carpeta base.

use super::{Error, MAX_FILE_BYTES, MAX_FILES, REMOTE_TRASH, RemoteFile, check_rel};
use age::secrecy::{ExposeSecret, SecretString};
use std::collections::{BTreeSet, VecDeque};
use std::io::Read;
use std::time::Duration;

/// Tope de una respuesta PROPFIND.
pub const MAX_PROPFIND_BYTES: u64 = 8 * 1024 * 1024;
/// Tope de carpetas recorridas.
const MAX_DIRS: usize = 2000;
const MAX_XML_DEPTH: usize = 64;
/// Respuestas válidas a un PUT.
const PUT_OK: &[u16] = &[200, 201, 204];

/// URL troceada: `https://nas:5006/pm3/` → ("https", "nas:5006", "/pm3/").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub authority: String,
    /// Ruta base codificada, acabada en `/`.
    pub base: String,
}

pub fn parse_url(url: &str, allow_http: bool) -> Result<Url, Error> {
    let bad = || Error::UnsafePath(url.to_string());
    let (scheme, rest) = url.split_once("://").ok_or_else(bad)?;
    let scheme = scheme.to_ascii_lowercase();
    if !(scheme == "https" || (scheme == "http" && allow_http)) {
        return Err(bad());
    }
    let (authority, path) = rest.find('/').map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    // Sin usuario en la URL (va en el almacén), sin consulta ni fragmento.
    if authority.is_empty() || authority.contains(['@', '\\']) || url.contains(['?', '#']) || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(bad());
    }
    // Normaliza cada tramo (decodifica y vuelve a codificar) y rechaza `..`.
    let mut base = String::from("/");
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        let dec = pct_decode(seg).ok_or_else(bad)?;
        if dec == "." || dec == ".." || dec.contains('/') {
            return Err(bad());
        }
        base.push_str(&pct_encode(&dec));
        base.push('/');
    }
    Ok(Url { scheme, authority: authority.to_string(), base })
}

/// Quita `usuario:contraseña@` de la URL (no se guarda en los ajustes ni se muestra).
pub fn strip_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_string(),
    }
}

pub(crate) fn pct_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub(crate) fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

/// Una respuesta de PROPFIND.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prop {
    pub href: String,
    pub dir: bool,
    pub len: Option<u64>,
    pub modified: String,
    pub etag: String,
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let end = rest[i..].find(';')? + i;
        let ent = &rest[i + 1..end];
        let c = match ent {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16)).or_else(|| ent.strip_prefix('#').map(str::parse))?.ok()?;
                char::from_u32(n).filter(|c| *c != '\0')?
            }
        };
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Lee las respuestas de un multistatus. Tolera prefijos de espacio de nombres
/// cualesquiera; rechaza DTD, anidamiento excesivo y XML roto.
pub fn parse_propfind(xml: &str) -> Result<Vec<Prop>, Error> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut cur: Option<Prop> = None;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        rest = &rest[lt..];
        if !text.trim().is_empty() {
            let t = unescape(text).ok_or(Error::BadResponse)?;
            take_text(&mut cur, stack.last().map(String::as_str), t.trim());
        }
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let end = r.find("]]>").ok_or(Error::BadResponse)?;
            take_text(&mut cur, stack.last().map(String::as_str), r[..end].trim());
            rest = &r[end + 3..];
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = &r[r.find("-->").ok_or(Error::BadResponse)? + 3..];
            continue;
        }
        if rest.starts_with("<!") {
            // DOCTYPE/ENTITY: nada de eso en una respuesta legítima.
            return Err(Error::BadResponse);
        }
        if let Some(r) = rest.strip_prefix("<?") {
            rest = &r[r.find("?>").ok_or(Error::BadResponse)? + 2..];
            continue;
        }
        let gt = rest.find('>').ok_or(Error::BadResponse)?;
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        let (closing, body) = match tag.strip_prefix('/') {
            Some(b) => (true, b),
            None => (false, tag),
        };
        let empty = body.ends_with('/');
        let name = body.trim_end_matches('/').split(|c: char| c.is_whitespace()).next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or("").to_ascii_lowercase();
        if local.is_empty() {
            return Err(Error::BadResponse);
        }
        if closing {
            if stack.pop().as_deref() != Some(local.as_str()) {
                return Err(Error::BadResponse);
            }
            if local == "response"
                && let Some(p) = cur.take()
            {
                out.push(p);
                if out.len() > MAX_FILES + MAX_DIRS {
                    return Err(Error::BadResponse);
                }
            }
            continue;
        }
        if local == "response" {
            cur = Some(Prop::default());
        }
        if local == "collection"
            && let Some(p) = cur.as_mut()
        {
            p.dir = true;
        }
        if !empty {
            stack.push(local);
            if stack.len() > MAX_XML_DEPTH {
                return Err(Error::BadResponse);
            }
        }
    }
    if !stack.is_empty() {
        return Err(Error::BadResponse);
    }
    Ok(out)
}

fn take_text(cur: &mut Option<Prop>, el: Option<&str>, t: &str) {
    let (Some(p), Some(el)) = (cur.as_mut(), el) else { return };
    let t: String = t.chars().take(4096).collect();
    match el {
        "href" => p.href = t,
        "getcontentlength" => p.len = t.parse().ok(),
        "getlastmodified" => p.modified = t,
        "getetag" => p.etag = t,
        _ => {}
    }
}

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getlastmodified/><d:getetag/></d:prop></d:propfind>"#;

pub struct WebDav {
    url: Url,
    agent: ureq::Agent,
    /// Cabecera `Authorization` completa (se borra de memoria al soltarla).
    auth: Option<SecretString>,
    made: BTreeSet<String>,
}

impl WebDav {
    pub fn new(url: &str, user: &str, password: Option<String>, allow_http: bool) -> Result<WebDav, Error> {
        let url = parse_url(url, allow_http)?;
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(120)).redirects(0).user_agent(concat!("pm3-studio/", env!("CARGO_PKG_VERSION"))).build();
        let auth = password.map(|pw| {
            use base64::Engine;
            let mut raw = format!("{user}:{pw}");
            let s = SecretString::from(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw.as_bytes())));
            // Mejor esfuerzo: sobrescribe la copia en claro.
            raw.replace_range(.., &"\0".repeat(raw.len()));
            let mut pw = pw;
            pw.replace_range(.., &"\0".repeat(pw.len()));
            s
        });
        Ok(WebDav { url, agent, auth, made: BTreeSet::new() })
    }

    /// Ruta codificada (absoluta en el servidor) de `rel`.
    fn path(&self, rel: &str) -> String {
        let enc: Vec<String> = rel.split('/').filter(|s| !s.is_empty()).map(pct_encode).collect();
        format!("{}{}", self.url.base, enc.join("/"))
    }
    fn full(&self, rel: &str) -> String {
        format!("{}://{}{}", self.url.scheme, self.url.authority, self.path(rel))
    }

    fn req(&self, method: &str, rel: &str) -> ureq::Request {
        let r = self.agent.request(method, &self.full(rel));
        match &self.auth {
            Some(a) => r.set("Authorization", a.expose_secret()),
            None => r,
        }
    }

    fn send(r: ureq::Request, body: &[u8]) -> Result<ureq::Response, Error> {
        r.send_bytes(body).map_err(map_err)
    }

    /// Como `send`, pero solo acepta los códigos `ok`: sin redirecciones, un
    /// 3xx llega como respuesta normal y no significa que se hiciera nada.
    fn send_ok(r: ureq::Request, body: &[u8], ok: &[u16]) -> Result<ureq::Response, Error> {
        let resp = Self::send(r, body)?;
        if ok.contains(&resp.status()) { Ok(resp) } else { Err(Error::Http(resp.status())) }
    }

    fn propfind(&self, rel: &str, depth: &str) -> Result<Vec<Prop>, Error> {
        let r = self.req("PROPFIND", rel).set("Depth", depth).set("Content-Type", "application/xml; charset=utf-8");
        let resp = Self::send(r, PROPFIND_BODY.as_bytes())?;
        if resp.status() != 207 {
            return Err(Error::Http(resp.status()));
        }
        let mut buf = Vec::new();
        resp.into_reader().take(MAX_PROPFIND_BYTES + 1).read_to_end(&mut buf).map_err(|e| Error::Net(e.to_string()))?;
        if buf.len() as u64 > MAX_PROPFIND_BYTES {
            return Err(Error::BadResponse);
        }
        parse_propfind(std::str::from_utf8(&buf).map_err(|_| Error::BadResponse)?)
    }

    /// `href` del servidor → ruta relativa a la base (`None` si cae fuera).
    fn rel_of(&self, href: &str) -> Option<(String, bool)> {
        let path = if let Some(r) = href.strip_prefix("https://").or_else(|| href.strip_prefix("http://")) {
            let (auth, p) = r.split_at(r.find('/')?);
            if !auth.eq_ignore_ascii_case(&self.url.authority) {
                return None;
            }
            p
        } else {
            href
        };
        let dec = pct_decode(path)?;
        let base = pct_decode(&self.url.base)?;
        let rest = dec.strip_prefix(&base).or_else(|| (dec.clone() + "/").eq(&base).then_some(""))?;
        let dir = rest.ends_with('/') || rest.is_empty();
        Some((rest.trim_end_matches('/').to_string(), dir))
    }

    fn mkcols(&mut self, rel_dir: &str) -> Result<(), Error> {
        let mut acc = String::new();
        for seg in rel_dir.split('/').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            if self.made.contains(&acc) {
                continue;
            }
            match Self::send_ok(self.req("MKCOL", &acc), &[], &[201]) {
                Ok(_) | Err(Error::Http(405)) => {}
                Err(e) => return Err(e),
            }
            self.made.insert(acc.clone());
        }
        Ok(())
    }

    fn mv(&self, from: &str, to: &str, overwrite: bool) -> Result<(), Error> {
        let r = self.req("MOVE", from).set("Destination", &self.full(to)).set("Overwrite", if overwrite { "T" } else { "F" });
        Self::send_ok(r, &[], &[201, 204]).map(|_| ())
    }
}

fn map_err(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Status(401 | 403, _) => Error::Auth,
        ureq::Error::Status(c, _) => Error::Http(c),
        ureq::Error::Transport(t) => Error::Net(t.kind().to_string()),
    }
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(d, _)| d)
}

impl super::Remote for WebDav {
    fn list(&mut self) -> Result<Vec<RemoteFile>, Error> {
        let mut out = Vec::new();
        let mut queue = VecDeque::from([(String::new(), 0usize)]);
        let mut dirs = 0;
        while let Some((dir, depth)) = queue.pop_front() {
            dirs += 1;
            if dirs > MAX_DIRS {
                return Err(Error::TooBig(self.url.base.clone()));
            }
            for p in self.propfind(&dir, "1")? {
                let Some((rel, is_dir)) = self.rel_of(&p.href) else { continue };
                if rel == dir || rel.is_empty() {
                    continue;
                }
                // Solo hijos directos, sin ocultos (temporales, papelera) y con nombres seguros.
                if parent(&rel) != dir || rel.rsplit('/').next().is_some_and(|n| n.starts_with('.')) || check_rel(&rel).is_err() {
                    continue;
                }
                if p.dir || is_dir {
                    if depth <= crate::library::MAX_DEPTH {
                        queue.push_back((rel, depth + 1));
                    }
                } else {
                    let stamp = if p.etag.is_empty() { p.modified } else { p.etag };
                    out.push(RemoteFile { rel, size: p.len.unwrap_or(0), stamp });
                    if out.len() > MAX_FILES + 1 {
                        return Err(Error::TooBig(self.url.base.clone()));
                    }
                }
            }
        }
        Ok(out)
    }

    fn get(&mut self, rel: &str) -> Result<Vec<u8>, Error> {
        check_rel(rel)?;
        let resp = Self::send_ok(self.req("GET", rel), &[], &[200])?;
        if resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| n > MAX_FILE_BYTES) {
            return Err(Error::TooBig(rel.to_string()));
        }
        let mut buf = Vec::new();
        resp.into_reader().take(MAX_FILE_BYTES + 1).read_to_end(&mut buf).map_err(|e| Error::Net(e.to_string()))?;
        if buf.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::TooBig(rel.to_string()));
        }
        Ok(buf)
    }

    fn put(&mut self, rel: &str, data: &[u8]) -> Result<(), Error> {
        check_rel(rel)?;
        self.mkcols(parent(rel))?;
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let dir = parent(rel);
        let tmp_name = format!(".{name}.pm3sync-{}", super::tmp_suffix());
        let tmp = if dir.is_empty() { tmp_name } else { format!("{dir}/{tmp_name}") };
        Self::send_ok(self.req("PUT", &tmp).set("Content-Type", "application/octet-stream"), data, PUT_OK)?;
        if let Err(e) = self.mv(&tmp, rel, true) {
            let _ = Self::send(self.req("DELETE", &tmp), &[]);
            return Err(e);
        }
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Error> {
        check_rel(from)?;
        check_rel(to)?;
        self.mkcols(parent(to))?;
        self.mv(from, to, false)
    }

    fn trash(&mut self, rel: &str, stamp: &str) -> Result<(), Error> {
        check_rel(rel)?;
        let to = format!("{REMOTE_TRASH}/{stamp}/{rel}");
        self.mkcols(parent(&to))?;
        self.mv(rel, &to, false)
    }

    fn delete(&mut self, rel: &str) -> Result<(), Error> {
        check_rel(rel)?;
        Self::send_ok(self.req("DELETE", rel), &[], &[200, 204]).map(|_| ())
    }

    fn put_new(&mut self, rel: &str, data: &[u8]) -> Result<bool, Error> {
        check_rel(rel)?;
        self.mkcols(parent(rel))?;
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let dir = parent(rel);
        let tmp_name = format!(".{name}.pm3sync-{}", super::tmp_suffix());
        let tmp = if dir.is_empty() { tmp_name } else { format!("{dir}/{tmp_name}") };
        Self::send_ok(self.req("PUT", &tmp).set("Content-Type", "application/octet-stream"), data, PUT_OK)?;
        // MOVE sin pisar: 412 si otro equipo lo creó entre tanto.
        match self.mv(&tmp, rel, false) {
            Ok(()) => Ok(true),
            Err(e) => {
                let _ = Self::send(self.req("DELETE", &tmp), &[]);
                if matches!(e, Error::Http(412)) { Ok(false) } else { Err(e) }
            }
        }
    }

    fn test(&mut self) -> Result<(), Error> {
        self.propfind("", "0")?;
        let probe = format!(".pm3-studio-test-{}", super::tmp_suffix());
        Self::send_ok(self.req("PUT", &probe), b"ok", PUT_OK)?;
        Self::send_ok(self.req("DELETE", &probe), &[], &[200, 202, 204]).map(|_| ())
    }
}
