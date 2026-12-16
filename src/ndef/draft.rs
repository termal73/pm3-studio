//! Borrador del compositor NDEF: el formulario editable y su conversión a registros.

use super::{AAR_TYPE, MIME_WSC, Record};
use crate::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DraftKind {
    #[default]
    Url,
    Text,
    Wifi,
    VCard,
    Phone,
    Email,
    Sms,
    Geo,
    App,
}

impl DraftKind {
    pub const ALL: [DraftKind; 9] = [
        DraftKind::Url,
        DraftKind::Text,
        DraftKind::Wifi,
        DraftKind::VCard,
        DraftKind::Phone,
        DraftKind::Email,
        DraftKind::Sms,
        DraftKind::Geo,
        DraftKind::App,
    ];
    pub fn key(self) -> &'static str {
        match self {
            DraftKind::Url => "ndef-kind-url",
            DraftKind::Text => "ndef-kind-text",
            DraftKind::Wifi => "ndef-kind-wifi",
            DraftKind::VCard => "ndef-kind-vcard",
            DraftKind::Phone => "ndef-kind-phone",
            DraftKind::Email => "ndef-kind-email",
            DraftKind::Sms => "ndef-kind-sms",
            DraftKind::Geo => "ndef-kind-geo",
            DraftKind::App => "ndef-kind-app",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WifiAuth {
    Open,
    WpaPersonal,
    #[default]
    Wpa2Personal,
    WpaWpa2Personal,
}

impl WifiAuth {
    pub const ALL: [WifiAuth; 4] = [
        WifiAuth::Open,
        WifiAuth::WpaPersonal,
        WifiAuth::Wpa2Personal,
        WifiAuth::WpaWpa2Personal,
    ];
    /// (tipo de autenticación, tipo de cifrado) de Wi-Fi Simple Configuration.
    pub fn codes(self) -> (u16, u16) {
        match self {
            WifiAuth::Open => (0x0001, 0x0001),
            WifiAuth::WpaPersonal => (0x0002, 0x0004),
            WifiAuth::Wpa2Personal => (0x0020, 0x0008),
            WifiAuth::WpaWpa2Personal => (0x0022, 0x000C),
        }
    }
    pub fn label(self) -> &'static str {
        super::wifi_auth_name(self.codes().0).unwrap_or("")
    }
}

/// Formulario del compositor. Solo se usan los campos del tipo elegido.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub kind: DraftKind,
    pub url: String,
    pub text: String,
    pub lang: String,
    pub ssid: String,
    pub password: String,
    pub wifi_auth: WifiAuth,
    pub show_password: bool,
    pub name: String,
    pub org: String,
    pub phone: String,
    pub email: String,
    pub subject: String,
    pub body: String,
    pub lat: String,
    pub lon: String,
    pub package: String,
}

/// Codificación de porcentaje para los parámetros de `mailto:` y `sms:` (RFC 3986).
fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn wsc_tlv(out: &mut Vec<u8>, t: u16, v: &[u8]) {
    out.extend_from_slice(&t.to_be_bytes());
    out.extend_from_slice(&(v.len() as u16).to_be_bytes());
    out.extend_from_slice(v);
}

fn phone_ok(p: &str) -> bool {
    let p = p.trim();
    !p.is_empty()
        && p.chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || (i == 0 && c == '+') || c == ' ' || c == '-')
}

fn clean_phone(p: &str) -> String {
    p.chars().filter(|c| !matches!(c, ' ' | '-')).collect()
}

impl Draft {
    /// Registros del borrador o un error legible si falta o sobra algo.
    pub fn records(&self) -> Result<Vec<Record>, String> {
        match self.kind {
            DraftKind::Url => {
                let u = self.url.trim();
                if u.is_empty() || u.contains(' ') {
                    return Err(tr!("ndef-err-url"));
                }
                let u = if u.contains(':') {
                    u.to_string()
                } else {
                    format!("https://{u}")
                };
                Ok(vec![Record::uri(&u)])
            }
            DraftKind::Text => {
                if self.text.is_empty() {
                    return Err(tr!("ndef-err-empty"));
                }
                let lang = if self.lang.trim().is_empty() {
                    "es"
                } else {
                    self.lang.trim()
                };
                if lang.len() > 63 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                    return Err(tr!("ndef-err-lang"));
                }
                Ok(vec![Record::text(lang, &self.text)])
            }
            DraftKind::Wifi => {
                if self.ssid.is_empty() || self.ssid.len() > 32 {
                    return Err(tr!("ndef-err-ssid"));
                }
                let open = self.wifi_auth == WifiAuth::Open;
                if !open
                    && !(8..=63).contains(&self.password.len())
                    && !(self.password.len() == 64
                        && self.password.chars().all(|c| c.is_ascii_hexdigit()))
                {
                    return Err(tr!("ndef-err-psk"));
                }
                let (auth, enc) = self.wifi_auth.codes();
                let mut cred = Vec::new();
                wsc_tlv(&mut cred, super::WSC_NETWORK_INDEX, &[1]);
                wsc_tlv(&mut cred, super::WSC_SSID, self.ssid.as_bytes());
                wsc_tlv(&mut cred, super::WSC_AUTH_TYPE, &auth.to_be_bytes());
                wsc_tlv(&mut cred, super::WSC_ENCRYPTION_TYPE, &enc.to_be_bytes());
                wsc_tlv(
                    &mut cred,
                    super::WSC_NETWORK_KEY,
                    if open { b"" } else { self.password.as_bytes() },
                );
                wsc_tlv(&mut cred, super::WSC_MAC_ADDRESS, &[0xFF; 6]);
                let mut payload = Vec::new();
                // Versión 1.0 (0x104A) para lectores antiguos, credencial y extensión WFA "Version2 = 2.0".
                wsc_tlv(&mut payload, 0x104A, &[0x10]);
                wsc_tlv(&mut payload, super::WSC_CREDENTIAL, &cred);
                wsc_tlv(&mut payload, 0x1049, &[0x00, 0x37, 0x2A, 0x00, 0x01, 0x20]);
                Ok(vec![Record::mime(MIME_WSC, payload)])
            }
            DraftKind::VCard => {
                if self.name.trim().is_empty() {
                    return Err(tr!("ndef-err-name"));
                }
                let esc = |s: &str| {
                    s.replace('\\', "\\\\")
                        .replace(',', "\\,")
                        .replace(';', "\\;")
                };
                let name = self.name.trim();
                let mut v = format!(
                    "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;{};;;\r\nFN:{}\r\n",
                    esc(name),
                    esc(name)
                );
                if !self.org.trim().is_empty() {
                    v += &format!("ORG:{}\r\n", esc(self.org.trim()));
                }
                if !self.phone.trim().is_empty() {
                    if !phone_ok(&self.phone) {
                        return Err(tr!("ndef-err-phone"));
                    }
                    v += &format!("TEL:{}\r\n", clean_phone(&self.phone));
                }
                if !self.email.trim().is_empty() {
                    if !self.email.contains('@') {
                        return Err(tr!("ndef-err-email"));
                    }
                    v += &format!("EMAIL:{}\r\n", self.email.trim());
                }
                if !self.url.trim().is_empty() {
                    v += &format!("URL:{}\r\n", self.url.trim());
                }
                v += "END:VCARD\r\n";
                Ok(vec![Record::mime("text/vcard", v.into_bytes())])
            }
            DraftKind::Phone => {
                if !phone_ok(&self.phone) {
                    return Err(tr!("ndef-err-phone"));
                }
                Ok(vec![Record::uri(&format!(
                    "tel:{}",
                    clean_phone(&self.phone)
                ))])
            }
            DraftKind::Email => {
                let to = self.email.trim();
                if !to.contains('@') || to.contains(' ') {
                    return Err(tr!("ndef-err-email"));
                }
                let mut q = Vec::new();
                if !self.subject.is_empty() {
                    q.push(format!("subject={}", pct(&self.subject)));
                }
                if !self.body.is_empty() {
                    q.push(format!("body={}", pct(&self.body)));
                }
                let qs = if q.is_empty() {
                    String::new()
                } else {
                    format!("?{}", q.join("&"))
                };
                Ok(vec![Record::uri(&format!("mailto:{to}{qs}"))])
            }
            DraftKind::Sms => {
                if !phone_ok(&self.phone) {
                    return Err(tr!("ndef-err-phone"));
                }
                let qs = if self.body.is_empty() {
                    String::new()
                } else {
                    format!("?body={}", pct(&self.body))
                };
                Ok(vec![Record::uri(&format!(
                    "sms:{}{qs}",
                    clean_phone(&self.phone)
                ))])
            }
            DraftKind::Geo => {
                let lat: f64 = self
                    .lat
                    .trim()
                    .replace(',', ".")
                    .parse()
                    .map_err(|_| tr!("ndef-err-geo"))?;
                let lon: f64 = self
                    .lon
                    .trim()
                    .replace(',', ".")
                    .parse()
                    .map_err(|_| tr!("ndef-err-geo"))?;
                if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                    return Err(tr!("ndef-err-geo"));
                }
                Ok(vec![Record::uri(&format!("geo:{lat},{lon}"))])
            }
            DraftKind::App => {
                let p = self.package.trim();
                let valid = p.split('.').count() >= 2
                    && p.split('.').all(|s| {
                        !s.is_empty()
                            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                            && !s.starts_with(|c: char| c.is_ascii_digit())
                    });
                if !valid {
                    return Err(tr!("ndef-err-package"));
                }
                let mut v = Vec::new();
                // Con URL, Android abre la URL en la app; el AAR va al final.
                if !self.url.trim().is_empty() {
                    v.push(Record::uri(self.url.trim()));
                }
                v.push(Record::external(AAR_TYPE, p.as_bytes().to_vec()));
                Ok(v)
            }
        }
    }

    /// Bytes TLV listos para escribir (mensaje + terminador).
    pub fn tlv(&self) -> Result<Vec<u8>, String> {
        Ok(super::wrap_tlv(&super::encode_message(&self.records()?)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Decoded, parse_message};
    use super::*;

    fn roundtrip(d: &Draft) -> Vec<Decoded> {
        let msg = super::super::encode_message(&d.records().unwrap());
        parse_message(&msg)
            .unwrap()
            .iter()
            .map(|r| r.decode())
            .collect()
    }

    #[test]
    fn each_kind_encodes() {
        let d = Draft {
            kind: DraftKind::Url,
            url: "example.org".into(),
            ..Default::default()
        };
        assert_eq!(
            roundtrip(&d),
            vec![Decoded::Uri("https://example.org".into())]
        );
        let d = Draft {
            kind: DraftKind::Email,
            email: "a@b.es".into(),
            subject: "Hola mundo".into(),
            ..Default::default()
        };
        assert_eq!(
            roundtrip(&d),
            vec![Decoded::Uri("mailto:a@b.es?subject=Hola%20mundo".into())]
        );
        let d = Draft {
            kind: DraftKind::Sms,
            phone: "+34 600 000 000".into(),
            body: "hola".into(),
            ..Default::default()
        };
        assert_eq!(
            roundtrip(&d),
            vec![Decoded::Uri("sms:+34600000000?body=hola".into())]
        );
        let d = Draft {
            kind: DraftKind::Geo,
            lat: "41,56".into(),
            lon: "2.01".into(),
            ..Default::default()
        };
        assert_eq!(roundtrip(&d), vec![Decoded::Uri("geo:41.56,2.01".into())]);
        let d = Draft {
            kind: DraftKind::App,
            package: "com.example.app".into(),
            ..Default::default()
        };
        assert_eq!(roundtrip(&d), vec![Decoded::Aar("com.example.app".into())]);
        let d = Draft {
            kind: DraftKind::VCard,
            name: "Ana Pérez".into(),
            phone: "+34600000000".into(),
            ..Default::default()
        };
        match &roundtrip(&d)[0] {
            Decoded::VCard(v) => assert_eq!(v.name, "Ana Pérez"),
            x => panic!("{x:?}"),
        }
        let d = Draft {
            kind: DraftKind::Text,
            text: "Hola".into(),
            ..Default::default()
        };
        assert!(matches!(&roundtrip(&d)[0], Decoded::Text { lang, .. } if lang == "es"));
    }

    #[test]
    fn validation_errors() {
        assert!(
            Draft {
                kind: DraftKind::Wifi,
                ssid: "x".into(),
                password: "corta".into(),
                ..Default::default()
            }
            .records()
            .is_err()
        );
        assert!(
            Draft {
                kind: DraftKind::Wifi,
                ssid: "x".into(),
                wifi_auth: WifiAuth::Open,
                ..Default::default()
            }
            .records()
            .is_ok()
        );
        assert!(
            Draft {
                kind: DraftKind::Geo,
                lat: "91".into(),
                lon: "0".into(),
                ..Default::default()
            }
            .records()
            .is_err()
        );
        assert!(
            Draft {
                kind: DraftKind::App,
                package: "noespaquete".into(),
                ..Default::default()
            }
            .records()
            .is_err()
        );
        assert!(
            Draft {
                kind: DraftKind::Phone,
                phone: "abc".into(),
                ..Default::default()
            }
            .records()
            .is_err()
        );
    }
}
