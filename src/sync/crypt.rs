//! Cifrado en reposo en el NAS (opcional, desactivado por defecto).
//!
//! Con el cifrado activado, cada fichero del destino (volcados e índice) se
//! guarda como `<nombre>.age` y el nombre lógico (sin `.age`) es el que ve la
//! sincronización: las huellas, las comparaciones y la fusión del índice van
//! siempre sobre el contenido en claro.
//!
//! La frase de paso no cifra cada fichero (scrypt cuesta ~1 s por fichero):
//! protege, con age scrypt, una clave age aleatoria (híbrida post-cuántica)
//! que vive en el destino como [`KEY_FILE`]; los ficheros se cifran con esa
//! clave. Cualquier equipo con la misma frase la abre. La frase solo está en
//! el almacén de credenciales del sistema; nunca en disco ni en los registros.
//!
//! Destino mixto (ficheros en claro de antes de activar el cifrado): se ven
//! con su nombre y, en la primera sincronización que se aplica, se cifran, se
//! comprueba la copia cifrada y se borra el original ([`super::Remote::migrate`]).
//! Una vez la clave está en el destino, un fichero en claro solo se acepta si es
//! uno que este equipo ya sincronizó así (migración interrumpida); cualquier otro
//! lo pudo dejar alguien con escritura en el NAS sin la frase y se rechaza.

use super::{DUMPS, Error, INDEX, MAX_FILE_BYTES, Remote, RemoteFile};
use age::secrecy::{ExposeSecret, SecretString};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

/// Extensión de los ficheros cifrados en el destino.
pub const EXT: &str = ".age";
/// Clave de los ficheros, cifrada con la frase de paso (scrypt).
pub const KEY_FILE: &str = "pm3-studio-key.age";
/// Cabecera del contenido de [`KEY_FILE`] (en claro, dentro del cifrado).
const KEY_MAGIC: &str = "pm3-studio-sync-key v1\n";
/// Factor de trabajo scrypt (N = 2^n) de la clave: fijo, y también es el tope
/// al abrirla (una clave con un factor mayor no la escribió esta app).
const WORK_FACTOR: u8 = 18;

/// ¿Es una ruta que solo existe en un destino cifrado?
pub fn is_encrypted_name(rel: &str) -> bool {
    rel == KEY_FILE || (rel.ends_with(EXT) && (rel.starts_with(DUMPS) || rel == format!("{INDEX}{EXT}")))
}

/// Ruta sincronizable en claro (lo que antes de cifrar había en el destino).
fn is_plain_name(rel: &str) -> bool {
    rel == INDEX || (rel.starts_with(DUMPS) && !rel.ends_with(EXT))
}

fn scrypt_recipient(pass: &SecretString) -> age::scrypt::Recipient {
    let mut r = age::scrypt::Recipient::new(pass.clone());
    // Las pruebas usan un factor bajo para ir rápido.
    r.set_work_factor(if cfg!(test) { 10 } else { WORK_FACTOR });
    r
}

fn encrypt(r: &dyn age::Recipient, data: &[u8]) -> Result<Vec<u8>, Error> {
    let enc = age::Encryptor::with_recipients(std::iter::once(r)).map_err(|_| Error::BadResponse)?;
    let mut out = Vec::with_capacity(data.len() + 2048);
    let mut w = enc.wrap_output(&mut out)?;
    w.write_all(data)?;
    w.finish()?;
    Ok(out)
}

/// Descifra con tope de tamaño. `None` si la clave no vale o el fichero está dañado.
fn decrypt(id: &dyn age::Identity, data: &[u8]) -> Option<Vec<u8>> {
    let dec = age::Decryptor::new(data).ok()?;
    let mut out = Vec::new();
    let r = dec.decrypt(std::iter::once(id)).ok()?.take(MAX_FILE_BYTES + 1).read_to_end(&mut out);
    (r.is_ok() && out.len() as u64 <= MAX_FILE_BYTES).then_some(out)
}

/// Clave de los ficheros, recién creada o leída del destino.
struct Key {
    id: age::pq::Identity,
    to: age::pq::Recipient,
    /// Aún no está en el destino: se escribe antes del primer fichero cifrado.
    pending: bool,
}

/// Destino cifrado: envuelve otro destino (carpeta o WebDAV).
pub struct Crypt {
    inner: Box<dyn Remote + Send>,
    pass: SecretString,
    key: Option<Key>,
    /// Nombres lógicos guardados cifrados / en claro en el destino (del último listado).
    enc: BTreeSet<String>,
    plain: BTreeMap<String, RemoteFile>,
    /// (ruta, tamaño, sello) en claro del último sincronizado de este equipo.
    known: BTreeSet<(String, u64, String)>,
    /// En claro con la clave ya en el destino y desconocidos: no se tocan.
    foreign: Vec<String>,
}

impl Crypt {
    pub fn new(inner: Box<dyn Remote + Send>, pass: SecretString) -> Crypt {
        Crypt { inner, pass, key: None, enc: BTreeSet::new(), plain: BTreeMap::new(), known: BTreeSet::new(), foreign: Vec::new() }
    }

    /// Abre la clave del destino con la frase de paso.
    fn open_key(&self, blob: &[u8]) -> Result<Key, Error> {
        let dec = age::Decryptor::new(blob).map_err(|_| Error::CryptDamaged(KEY_FILE.into()))?;
        if !dec.is_scrypt() {
            return Err(Error::CryptDamaged(KEY_FILE.into()));
        }
        let mut id = age::scrypt::Identity::new(self.pass.clone());
        id.set_max_work_factor(WORK_FACTOR);
        let mut text = String::new();
        let ok = match dec.decrypt(std::iter::once(&id as &dyn age::Identity)) {
            Ok(r) => r.take(16 * 1024).read_to_string(&mut text).is_ok(),
            Err(age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys) => return Err(Error::BadPassphrase),
            Err(_) => false,
        };
        let parsed = text.strip_prefix(KEY_MAGIC).filter(|_| ok).and_then(|k| k.trim().parse::<age::pq::Identity>().ok());
        zeroize::Zeroize::zeroize(&mut text);
        let id = parsed.ok_or_else(|| Error::CryptDamaged(KEY_FILE.into()))?;
        let to = id.to_public();
        Ok(Key { id, to, pending: false })
    }

    /// Escribe la clave en el destino si aún no está (sin pisar nunca una que
    /// exista). Si otro equipo la creó mientras tanto, se usa la suya.
    fn ensure_key(&mut self) -> Result<(), Error> {
        if self.key.as_ref().is_some_and(|k| !k.pending) {
            return Ok(());
        }
        match self.inner.get(KEY_FILE) {
            Ok(blob) => {
                self.key = Some(self.open_key(&blob)?);
                return Ok(());
            }
            // Solo si de verdad no existe; un fallo de red no puede acabar en otra clave.
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(Error::Http(404)) => {}
            Err(e) => return Err(e),
        }
        let key = self.key.get_or_insert_with(|| {
            let id = age::pq::Identity::generate();
            let to = id.to_public();
            Key { id, to, pending: true }
        });
        let mut secret = format!("{KEY_MAGIC}{}\n", key.id.to_string().expose_secret());
        let blob = encrypt(&scrypt_recipient(&self.pass), secret.as_bytes());
        zeroize::Zeroize::zeroize(&mut secret);
        if !self.inner.put_new(KEY_FILE, &blob?)? {
            // Ya estaba (otro equipo ganó la carrera): aún no se cifró nada con la nuestra.
            let theirs = self.inner.get(KEY_FILE)?;
            self.key = Some(self.open_key(&theirs)?);
            return Ok(());
        }
        if let Some(k) = self.key.as_mut() {
            k.pending = false;
        }
        Ok(())
    }

    fn key(&self) -> Result<&Key, Error> {
        self.key.as_ref().ok_or(Error::CryptKeyMissing)
    }
}

impl Remote for Crypt {
    fn list(&mut self) -> Result<Vec<RemoteFile>, Error> {
        let raw = self.inner.list()?;
        let has_key = raw.iter().any(|f| f.rel == KEY_FILE);
        let any_enc = raw.iter().any(|f| f.rel != KEY_FILE && is_encrypted_name(&f.rel));
        if has_key {
            if self.key.as_ref().is_none_or(|k| k.pending) {
                let blob = self.inner.get(KEY_FILE)?;
                self.key = Some(self.open_key(&blob)?);
            }
        } else if any_enc {
            // Ficheros cifrados sin su clave: no se pueden leer ni se debe crear otra.
            return Err(Error::CryptKeyMissing);
        }
        self.enc.clear();
        self.plain.clear();
        self.foreign.clear();
        let mut out = Vec::new();
        for f in &raw {
            if f.rel != KEY_FILE
                && is_encrypted_name(&f.rel)
                && let Some(name) = f.rel.strip_suffix(EXT)
            {
                self.enc.insert(name.to_string());
                out.push(RemoteFile { rel: name.to_string(), size: f.size, stamp: f.stamp.clone() });
            }
        }
        for f in raw {
            if !is_plain_name(&f.rel) {
                continue;
            }
            // Una copia en claro junto a la cifrada nunca se lee: la migración la borra.
            let shadowed = self.enc.contains(&f.rel);
            // Con la clave ya en el destino, solo lo que este equipo sincronizó en claro
            // (migración a medias); lo demás pudo meterlo cualquiera sin la frase.
            if has_key && !shadowed && !self.known.contains(&(f.rel.clone(), f.size, f.stamp.clone())) {
                self.foreign.push(f.rel);
                continue;
            }
            if !shadowed {
                out.push(f.clone());
            }
            self.plain.insert(f.rel.clone(), f);
        }
        Ok(out)
    }

    fn get(&mut self, rel: &str) -> Result<Vec<u8>, Error> {
        if !self.enc.contains(rel) && self.plain.contains_key(rel) {
            return self.inner.get(rel);
        }
        let blob = self.inner.get(&format!("{rel}{EXT}"))?;
        decrypt(&self.key()?.id, &blob).ok_or_else(|| Error::CryptDamaged(rel.to_string()))
    }

    fn put(&mut self, rel: &str, data: &[u8]) -> Result<(), Error> {
        self.ensure_key()?;
        let blob = encrypt(&self.key()?.to, data)?;
        // El otro lado no aceptaría al bajarlo un fichero por encima del tope.
        if blob.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::TooBig(rel.to_string()));
        }
        self.inner.put(&format!("{rel}{EXT}"), &blob)?;
        self.enc.insert(rel.to_string());
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Error> {
        if !self.enc.contains(from) && self.plain.contains_key(from) {
            self.inner.rename(from, to)?;
            if let Some(mut f) = self.plain.remove(from) {
                f.rel = to.to_string();
                self.plain.insert(to.to_string(), f);
            }
            return Ok(());
        }
        self.inner.rename(&format!("{from}{EXT}"), &format!("{to}{EXT}"))?;
        self.enc.remove(from);
        self.enc.insert(to.to_string());
        Ok(())
    }

    fn trash(&mut self, rel: &str, stamp: &str) -> Result<(), Error> {
        if self.enc.remove(rel) {
            self.inner.trash(&format!("{rel}{EXT}"), stamp)?;
        }
        if self.plain.remove(rel).is_some() {
            self.inner.trash(rel, stamp)?;
        }
        Ok(())
    }

    fn test(&mut self) -> Result<(), Error> {
        self.inner.test()?;
        // Comprueba también la frase de paso (si el destino ya tiene clave).
        self.list().map(|_| ())
    }

    fn encrypted(&self) -> bool {
        true
    }

    fn trust_plain(&mut self, known: BTreeSet<(String, u64, String)>) {
        self.known = known;
    }

    fn foreign(&self) -> Vec<String> {
        self.foreign.clone()
    }

    fn migrate(&mut self) -> Result<usize, Error> {
        let plain = std::mem::take(&mut self.plain);
        let mut n = 0;
        for (rel, f) in &plain {
            if !self.enc.contains(rel) {
                let data = self.inner.get(rel)?;
                if data.len() as u64 != f.size && f.size != 0 {
                    // Cambió mientras tanto: se deja para la próxima vez.
                    self.plain.insert(rel.clone(), f.clone());
                    continue;
                }
                self.put(rel, &data)?;
                // Antes de borrar el original, la copia cifrada tiene que leerse igual.
                let back = self.inner.get(&format!("{rel}{EXT}"))?;
                if decrypt(&self.key()?.id, &back).as_deref() != Some(&data[..]) {
                    return Err(Error::CryptDamaged(rel.clone()));
                }
            }
            // Borrado de verdad: en la papelera del destino seguiría en claro.
            self.inner.delete(rel)?;
            n += 1;
        }
        Ok(n)
    }
}

/// Frase de paso del cifrado en el almacén de credenciales del sistema.
#[cfg(any(windows, target_os = "linux"))]
fn keyring_entry(id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("pm3-studio", &format!("sync-crypt-{id}")).ok()
}

pub fn keyring_set(id: &str, pass: &str) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry(id).is_some_and(|e| e.set_password(pass).is_ok());
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (id, pass);
        false
    }
}

pub fn keyring_get(id: &str) -> Option<SecretString> {
    #[cfg(any(windows, target_os = "linux"))]
    return keyring_entry(id)?.get_password().ok().map(SecretString::from);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = id;
        None
    }
}

pub fn keyring_forget(id: &str) {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(e) = keyring_entry(id) {
        let _ = e.delete_credential();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = id;
}
