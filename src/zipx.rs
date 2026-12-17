//! Exportación de varios ficheros en un solo `.zip` (opcionalmente cifrado
//! con age como las copias de seguridad). Las rutas internas conservan las
//! carpetas de la biblioteca y se validan con [`crate::backup::safe_rel`].

use std::collections::HashSet;
use std::io::Write;

/// `a/b.ext` → `a/b (2).ext` si el nombre ya está (sin distinguir mayúsculas).
fn unique(name: &str, used: &mut HashSet<String>) -> String {
    let (dir, file) = name.rsplit_once('/').map(|(d, f)| (format!("{d}/"), f)).unwrap_or((String::new(), name));
    let (stem, ext) = file.split_once('.').map(|(s, e)| (s, format!(".{e}"))).unwrap_or((file, String::new()));
    let mut out = name.to_string();
    let mut n = 2;
    while !used.insert(out.to_lowercase()) {
        out = format!("{dir}{stem} ({n}){ext}");
        n += 1;
    }
    out
}

/// Zip con `(ruta relativa, bytes)`; rechaza cualquier ruta insegura.
pub fn build(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut used = HashSet::new();
    for (name, bytes) in files {
        crate::backup::safe_rel(name).map_err(|_| format!("unsafe path: {name}"))?;
        z.start_file(unique(name, &mut used), opt).map_err(|e| e.to_string())?;
        z.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Cifra el zip con contraseña (`.zip.age`).
pub fn encrypt(zip: &[u8], pw: &str) -> Result<Vec<u8>, String> {
    crate::backup::encrypt_bytes(zip, pw).map_err(|e| e.key().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(z: &[u8]) -> Vec<String> {
        let a = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
        a.file_names().map(|n| n.unwrap().to_string()).collect::<Vec<_>>()
    }

    #[test]
    fn layout_and_unsafe_paths() {
        let z = build(&[("a.json".into(), b"1".to_vec()), ("Oficina/b.eml".into(), b"2".to_vec()), ("Oficina/B.eml".into(), b"3".to_vec()), ("x/y/c.bin".into(), vec![0; 10])]).unwrap();
        let mut n = names(&z);
        n.sort();
        assert_eq!(n, ["Oficina/B (2).eml", "Oficina/b.eml", "a.json", "x/y/c.bin"]);
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(&z)).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut a.by_name("Oficina/b.eml").unwrap(), &mut s).unwrap();
        assert_eq!(s, "2");
        for bad in ["../x", "/abs", "C:/x", "a\\b", "a//b", ""] {
            assert!(build(&[(bad.into(), vec![])]).is_err(), "{bad}");
        }
    }

    #[test]
    fn encrypted_roundtrip() {
        let z = build(&[("d/a.bin".into(), vec![7; 100])]).unwrap();
        let e = encrypt(&z, "clave segura").unwrap();
        assert!(e.starts_with(b"age-encryption.org/v1"));
        assert_eq!(crate::backup::decrypt_bytes(&e, "clave segura").unwrap(), z);
        assert!(matches!(crate::backup::decrypt_bytes(&e, "otra"), Err(crate::backup::Error::WrongPassword)));
    }
}
