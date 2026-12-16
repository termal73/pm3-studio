//! NDEF (NFC Data Exchange Format): analizador y codificador de mensajes,
//! TLV de las etiquetas de tipo 1/2 y decodificadores de los registros
//! habituales (URI, Text, Smart Poster, Wi-Fi WSC, vCard, AAR, MIME).
//!
//! Contrato con el paquete A (§4.4 de docs/PENDING.md): `parse_message`,
//! `parse_tlv_area`, `encode_message`, `wrap_tlv`, `Record`, `Tlv` y `Draft`
//! (compositor). La escritura en tarjeta la orquesta el panel de cada familia.
//!
//! Referencias: NFC Forum "NFC Data Exchange Format" 1.0, "URI RTD" 1.0,
//! "Text RTD" 1.0, "Smart Poster RTD" 1.0 y "Type 2 Tag" (TLV). La tabla de
//! prefijos URI y los campos Wi-Fi siguen además el analizador NDEF del firmware
//! de Flipper Zero (`applications/main/nfc/plugins/supported_cards/ndef.c`,
//! commit 430e9978c6e744e58a19f50d28df90b85cf31612, GPL-3.0).

mod draft;
pub mod write;

pub use draft::{Draft, DraftKind, WifiAuth};

/// Tipos de nombre (TNF) de la cabecera de registro.
pub const TNF_EMPTY: u8 = 0;
pub const TNF_WELL_KNOWN: u8 = 1;
pub const TNF_MEDIA: u8 = 2;
pub const TNF_ABSOLUTE_URI: u8 = 3;
pub const TNF_EXTERNAL: u8 = 4;
pub const TNF_UNKNOWN: u8 = 5;
pub const TNF_UNCHANGED: u8 = 6;

const MB: u8 = 0x80;
const ME: u8 = 0x40;
const CF: u8 = 0x20;
const SR: u8 = 0x10;
const IL: u8 = 0x08;

/// Prefijos de la URI RTD (byte identificador 0x00–0x23).
pub const URI_PREFIXES: [&str; 36] = [
    "",
    "http://www.",
    "https://www.",
    "http://",
    "https://",
    "tel:",
    "mailto:",
    "ftp://anonymous:anonymous@",
    "ftp://ftp.",
    "ftps://",
    "sftp://",
    "smb://",
    "nfs://",
    "ftp://",
    "dav://",
    "news:",
    "telnet://",
    "imap:",
    "rtsp://",
    "urn:",
    "pop:",
    "sip:",
    "sips:",
    "tftp:",
    "btspp://",
    "btl2cap://",
    "btgoep://",
    "tcpobex://",
    "irdaobex://",
    "file://",
    "urn:epc:id:",
    "urn:epc:tag:",
    "urn:epc:pat:",
    "urn:epc:raw:",
    "urn:epc:",
    "urn:nfc:",
];

/// Un registro NDEF ya reensamblado (los fragmentos `CF` se unen al analizar).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Record {
    pub tnf: u8,
    pub rtype: Vec<u8>,
    pub id: Vec<u8>,
    pub payload: Vec<u8>,
}

/// Un TLV de la zona de datos de las etiquetas de tipo 1/2 (y MIFARE Classic NDEF).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tlv {
    pub tag: u8,
    pub value: Vec<u8>,
}

pub const TLV_NULL: u8 = 0x00;
pub const TLV_LOCK_CONTROL: u8 = 0x01;
pub const TLV_MEMORY_CONTROL: u8 = 0x02;
pub const TLV_NDEF: u8 = 0x03;
pub const TLV_TERMINATOR: u8 = 0xFE;

/// Zona descrita por un TLV Lock Control o Memory Control (Type 2 Tag §2.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlArea {
    /// Dirección del primer byte (página × tamaño de página + desplazamiento).
    pub byte_addr: usize,
    /// Tamaño: bits de bloqueo (Lock Control) o bytes reservados (Memory Control).
    pub size: usize,
    /// Bytes bloqueados por cada bit (solo Lock Control).
    pub bytes_per_bit: Option<usize>,
}

impl Tlv {
    /// Interpreta el valor de un TLV Lock/Memory Control.
    pub fn control_area(&self) -> Option<ControlArea> {
        if !matches!(self.tag, TLV_LOCK_CONTROL | TLV_MEMORY_CONTROL) || self.value.len() < 3 {
            return None;
        }
        let pages = (self.value[0] >> 4) as usize;
        let offset = (self.value[0] & 0x0F) as usize;
        let page_size = 1usize << (self.value[2] & 0x0F);
        let size = match self.value[1] {
            0 if self.tag == TLV_LOCK_CONTROL => 256,
            0 => 256,
            n => n as usize,
        };
        let bytes_per_bit = (self.tag == TLV_LOCK_CONTROL).then(|| 1usize << (self.value[2] >> 4));
        Some(ControlArea {
            byte_addr: pages * page_size + offset,
            size,
            bytes_per_bit,
        })
    }
}

/// Analiza un mensaje NDEF completo (sin TLV).
pub fn parse_message(data: &[u8]) -> Result<Vec<Record>, String> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<Record> = Vec::new();
    let mut i = 0usize;
    let mut chunk: Option<Record> = None;
    let mut first = true;
    loop {
        let hdr = *data
            .get(i)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))?;
        if first && hdr & MB == 0 {
            return Err(crate::tr!("ndef-err-no-mb"));
        }
        first = false;
        let tnf = hdr & 0x07;
        let type_len = *data
            .get(i + 1)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))? as usize;
        let mut p = i + 2;
        let payload_len = if hdr & SR != 0 {
            let v = *data
                .get(p)
                .ok_or_else(|| crate::tr!("ndef-err-truncated"))? as usize;
            p += 1;
            v
        } else {
            let b = data
                .get(p..p + 4)
                .ok_or_else(|| crate::tr!("ndef-err-truncated"))?;
            p += 4;
            u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
        };
        let id_len = if hdr & IL != 0 {
            let v = *data
                .get(p)
                .ok_or_else(|| crate::tr!("ndef-err-truncated"))? as usize;
            p += 1;
            v
        } else {
            0
        };
        let rtype = data
            .get(p..p + type_len)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))?
            .to_vec();
        p += type_len;
        let id = data
            .get(p..p + id_len)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))?
            .to_vec();
        p += id_len;
        let end = p
            .checked_add(payload_len)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))?;
        let payload = data
            .get(p..end)
            .ok_or_else(|| crate::tr!("ndef-err-truncated"))?;
        if tnf == 7 {
            return Err(crate::tr!("ndef-err-tnf"));
        }
        match chunk.as_mut() {
            Some(c) => {
                // Fragmento intermedio o final: TNF "sin cambios" y sin tipo.
                if tnf != TNF_UNCHANGED || type_len != 0 {
                    return Err(crate::tr!("ndef-err-chunk"));
                }
                c.payload.extend_from_slice(payload);
                if hdr & CF == 0 {
                    out.push(chunk.take().unwrap_or_default());
                }
            }
            None => {
                if tnf == TNF_UNCHANGED {
                    return Err(crate::tr!("ndef-err-chunk"));
                }
                let r = Record {
                    tnf,
                    rtype,
                    id,
                    payload: payload.to_vec(),
                };
                if hdr & CF != 0 {
                    chunk = Some(r);
                } else {
                    out.push(r);
                }
            }
        }
        i = end;
        if hdr & ME != 0 {
            break;
        }
        if i >= data.len() {
            return Err(crate::tr!("ndef-err-no-me"));
        }
    }
    if chunk.is_some() {
        return Err(crate::tr!("ndef-err-chunk"));
    }
    Ok(out)
}

/// Codifica una lista de registros (registros cortos cuando caben en 255 bytes).
pub fn encode_message(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = records.len();
    for (k, r) in records.iter().enumerate() {
        let mut hdr = r.tnf & 0x07;
        if k == 0 {
            hdr |= MB;
        }
        if k + 1 == n {
            hdr |= ME;
        }
        let short = r.payload.len() <= 255;
        if short {
            hdr |= SR;
        }
        if !r.id.is_empty() {
            hdr |= IL;
        }
        out.push(hdr);
        out.push(r.rtype.len() as u8);
        if short {
            out.push(r.payload.len() as u8);
        } else {
            out.extend_from_slice(&(r.payload.len() as u32).to_be_bytes());
        }
        if !r.id.is_empty() {
            out.push(r.id.len() as u8);
        }
        out.extend_from_slice(&r.rtype);
        out.extend_from_slice(&r.id);
        out.extend_from_slice(&r.payload);
    }
    out
}

/// Envuelve un mensaje en un TLV NDEF (0x03) y añade el terminador (0xFE).
pub fn wrap_tlv(message: &[u8]) -> Vec<u8> {
    let mut out = vec![TLV_NDEF];
    if message.len() < 0xFF {
        out.push(message.len() as u8);
    } else {
        out.push(0xFF);
        out.extend_from_slice(&(message.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(message);
    out.push(TLV_TERMINATOR);
    out
}

/// Recorre la zona de datos TLV hasta el terminador (o el final).
pub fn parse_tlv_area(data: &[u8]) -> Result<Vec<Tlv>, String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let tag = data[i];
        i += 1;
        match tag {
            TLV_NULL => continue,
            TLV_TERMINATOR => {
                out.push(Tlv {
                    tag,
                    value: Vec::new(),
                });
                break;
            }
            _ => {
                let first = *data.get(i).ok_or_else(|| crate::tr!("ndef-err-tlv"))?;
                i += 1;
                let len = if first == 0xFF {
                    let b = data
                        .get(i..i + 2)
                        .ok_or_else(|| crate::tr!("ndef-err-tlv"))?;
                    i += 2;
                    u16::from_be_bytes([b[0], b[1]]) as usize
                } else {
                    first as usize
                };
                let value = data
                    .get(i..i + len)
                    .ok_or_else(|| crate::tr!("ndef-err-tlv"))?
                    .to_vec();
                i += len;
                out.push(Tlv { tag, value });
            }
        }
    }
    Ok(out)
}

/// Primer mensaje NDEF de una zona TLV, si lo hay.
pub fn message_from_tlv_area(data: &[u8]) -> Result<Vec<Record>, String> {
    let tlvs = parse_tlv_area(data)?;
    match tlvs.iter().find(|t| t.tag == TLV_NDEF) {
        Some(t) => parse_message(&t.value),
        None => Err(crate::tr!("ndef-err-no-message")),
    }
}

/// Credencial Wi-Fi de un registro `application/vnd.wfa.wsc`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WifiCred {
    pub ssid: String,
    pub auth: Option<u16>,
    pub encryption: Option<u16>,
    pub key: String,
    pub mac: Option<[u8; 6]>,
}

/// Campos principales de una vCard.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct VCard {
    pub name: String,
    pub org: String,
    pub tel: Vec<String>,
    pub email: Vec<String>,
    pub url: Vec<String>,
    pub adr: Vec<String>,
    pub raw: String,
}

/// Contenido interpretado de un registro.
#[derive(Clone, Debug, PartialEq)]
pub enum Decoded {
    Empty,
    Uri(String),
    Text {
        lang: String,
        text: String,
        utf16: bool,
    },
    SmartPoster {
        records: Vec<Record>,
        uri: Option<String>,
        titles: Vec<(String, String)>,
        action: Option<u8>,
    },
    Wifi(WifiCred),
    VCard(VCard),
    /// Android Application Record: nombre del paquete.
    Aar(String),
    Mime {
        mime: String,
        payload: Vec<u8>,
    },
    External {
        name: String,
        payload: Vec<u8>,
    },
    Unknown,
}

pub const MIME_WSC: &str = "application/vnd.wfa.wsc";
pub const AAR_TYPE: &str = "android.com:pkg";

impl Record {
    pub fn well_known(rtype: &str, payload: Vec<u8>) -> Record {
        Record {
            tnf: TNF_WELL_KNOWN,
            rtype: rtype.as_bytes().to_vec(),
            id: Vec::new(),
            payload,
        }
    }
    pub fn mime(mime: &str, payload: Vec<u8>) -> Record {
        Record {
            tnf: TNF_MEDIA,
            rtype: mime.as_bytes().to_vec(),
            id: Vec::new(),
            payload,
        }
    }
    pub fn external(name: &str, payload: Vec<u8>) -> Record {
        Record {
            tnf: TNF_EXTERNAL,
            rtype: name.as_bytes().to_vec(),
            id: Vec::new(),
            payload,
        }
    }
    /// Registro URI con el prefijo más largo que encaje.
    pub fn uri(uri: &str) -> Record {
        let (code, rest) = URI_PREFIXES
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, p)| uri.to_ascii_lowercase().starts_with(*p))
            .max_by_key(|(_, p)| p.len())
            .map(|(i, p)| (i as u8, &uri[p.len()..]))
            .unwrap_or((0, uri));
        let mut payload = vec![code];
        payload.extend_from_slice(rest.as_bytes());
        Record::well_known("U", payload)
    }
    /// Registro Text en UTF-8.
    pub fn text(lang: &str, text: &str) -> Record {
        let lang = &lang.as_bytes()[..lang.len().min(63)];
        let mut payload = vec![lang.len() as u8];
        payload.extend_from_slice(lang);
        payload.extend_from_slice(text.as_bytes());
        Record::well_known("T", payload)
    }

    pub fn type_str(&self) -> String {
        String::from_utf8_lossy(&self.rtype).to_string()
    }

    pub fn decode(&self) -> Decoded {
        let t = self.rtype.as_slice();
        match self.tnf {
            TNF_EMPTY => Decoded::Empty,
            TNF_WELL_KNOWN if t == b"U" => decode_uri(&self.payload)
                .map(Decoded::Uri)
                .unwrap_or(Decoded::Unknown),
            TNF_WELL_KNOWN if t == b"T" => decode_text(&self.payload).unwrap_or(Decoded::Unknown),
            TNF_WELL_KNOWN if t == b"Sp" => {
                decode_smart_poster(&self.payload).unwrap_or(Decoded::Unknown)
            }
            TNF_ABSOLUTE_URI => Decoded::Uri(self.type_str()),
            TNF_MEDIA => {
                let mime = self.type_str();
                let low = mime.to_ascii_lowercase();
                if low == MIME_WSC {
                    decode_wifi(&self.payload)
                        .map(Decoded::Wifi)
                        .unwrap_or(Decoded::Mime {
                            mime,
                            payload: self.payload.clone(),
                        })
                } else if low == "text/vcard" || low == "text/x-vcard" {
                    Decoded::VCard(decode_vcard(&String::from_utf8_lossy(&self.payload)))
                } else {
                    Decoded::Mime {
                        mime,
                        payload: self.payload.clone(),
                    }
                }
            }
            TNF_EXTERNAL if t == AAR_TYPE.as_bytes() => {
                Decoded::Aar(String::from_utf8_lossy(&self.payload).to_string())
            }
            TNF_EXTERNAL => Decoded::External {
                name: self.type_str(),
                payload: self.payload.clone(),
            },
            // TNF_UNKNOWN, TNF_UNCHANGED (fuera de un troceado) y los reservados.
            TNF_UNKNOWN => Decoded::Unknown,
            _ => Decoded::Unknown,
        }
    }
}

pub fn decode_uri(payload: &[u8]) -> Option<String> {
    let (&code, rest) = payload.split_first()?;
    let prefix = URI_PREFIXES.get(code as usize).copied().unwrap_or("");
    Some(format!("{prefix}{}", String::from_utf8_lossy(rest)))
}

pub fn decode_text(payload: &[u8]) -> Option<Decoded> {
    let (&status, rest) = payload.split_first()?;
    let utf16 = status & 0x80 != 0;
    let lang_len = (status & 0x3F) as usize;
    let lang = String::from_utf8_lossy(rest.get(..lang_len)?).to_string();
    let body = rest.get(lang_len..)?;
    let text = if utf16 {
        // Con BOM se respeta; sin BOM, big endian (Text RTD §3.4).
        let (le, b) = match body {
            [0xFF, 0xFE, r @ ..] => (true, r),
            [0xFE, 0xFF, r @ ..] => (false, r),
            r => (false, r),
        };
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes(*c)
                } else {
                    u16::from_be_bytes(*c)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(body).to_string()
    };
    Some(Decoded::Text { lang, text, utf16 })
}

fn decode_smart_poster(payload: &[u8]) -> Option<Decoded> {
    let records = parse_message(payload).ok()?;
    let mut uri = None;
    let mut titles = Vec::new();
    let mut action = None;
    for r in &records {
        match r.decode() {
            Decoded::Uri(u) if uri.is_none() => uri = Some(u),
            Decoded::Text { lang, text, .. } => titles.push((lang, text)),
            _ if r.tnf == TNF_WELL_KNOWN && r.rtype == b"act" => {
                action = r.payload.first().copied()
            }
            _ => {}
        }
    }
    Some(Decoded::SmartPoster {
        records,
        uri,
        titles,
        action,
    })
}

/// TLV de Wi-Fi Simple Configuration (tipo y longitud de 2 bytes, big endian).
fn wsc_tlvs(data: &[u8]) -> Vec<(u16, &[u8])> {
    let mut v = Vec::new();
    let mut i = 0;
    while i + 4 <= data.len() {
        let t = u16::from_be_bytes([data[i], data[i + 1]]);
        let l = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        let Some(val) = data.get(i + 4..i + 4 + l) else {
            break;
        };
        v.push((t, val));
        i += 4 + l;
    }
    v
}

pub const WSC_CREDENTIAL: u16 = 0x100E;
pub const WSC_SSID: u16 = 0x1045;
pub const WSC_NETWORK_KEY: u16 = 0x1027;
pub const WSC_AUTH_TYPE: u16 = 0x1003;
pub const WSC_ENCRYPTION_TYPE: u16 = 0x100F;
pub const WSC_MAC_ADDRESS: u16 = 0x1020;
pub const WSC_NETWORK_INDEX: u16 = 0x1026;

pub fn decode_wifi(payload: &[u8]) -> Option<WifiCred> {
    let cred = wsc_tlvs(payload)
        .into_iter()
        .find(|(t, _)| *t == WSC_CREDENTIAL)?
        .1;
    let mut c = WifiCred::default();
    for (t, v) in wsc_tlvs(cred) {
        match t {
            WSC_SSID => c.ssid = String::from_utf8_lossy(v).to_string(),
            WSC_NETWORK_KEY => c.key = String::from_utf8_lossy(v).to_string(),
            WSC_AUTH_TYPE if v.len() == 2 => c.auth = Some(u16::from_be_bytes([v[0], v[1]])),
            WSC_ENCRYPTION_TYPE if v.len() == 2 => {
                c.encryption = Some(u16::from_be_bytes([v[0], v[1]]))
            }
            WSC_MAC_ADDRESS if v.len() == 6 => c.mac = v.try_into().ok(),
            _ => {}
        }
    }
    Some(c)
}

/// Nombre del tipo de autenticación WSC.
pub fn wifi_auth_name(a: u16) -> Option<&'static str> {
    Some(match a {
        0x0001 => "Open",
        0x0002 => "WPA Personal",
        0x0008 => "WPA Enterprise",
        0x0010 => "WPA2 Enterprise",
        0x0020 => "WPA2 Personal",
        0x0022 => "WPA/WPA2 Personal",
        _ => return None,
    })
}

/// Nombre del cifrado WSC (Wi-Fi Simple Configuration, atributo 0x100F).
pub fn wifi_encryption_name(e: u16) -> Option<&'static str> {
    Some(match e {
        0x0001 => "None",
        0x0002 => "WEP",
        0x0004 => "TKIP",
        0x0008 => "AES",
        0x000C => "AES/TKIP",
        _ => return None,
    })
}

/// vCard 2.1/3.0/4.0: líneas desplegadas y propiedades principales.
pub fn decode_vcard(src: &str) -> VCard {
    let mut lines: Vec<String> = Vec::new();
    for l in src.split('\n') {
        let l = l.trim_end_matches('\r');
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&l[1..]);
            }
        } else {
            lines.push(l.to_string());
        }
    }
    let mut v = VCard {
        raw: src.to_string(),
        ..Default::default()
    };
    let mut n_field = String::new();
    for l in &lines {
        let Some((k, val)) = l.split_once(':') else {
            continue;
        };
        let prop = k.split(';').next().unwrap_or("").to_ascii_uppercase();
        let prop = prop.rsplit('.').next().unwrap_or("").to_string();
        let val = val
            .replace("\\,", ",")
            .replace("\\;", ";")
            .replace("\\n", "\n");
        match prop.as_str() {
            "FN" => v.name = val,
            "N" => {
                n_field = val
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            "ORG" => v.org = val.replace(';', " "),
            "TEL" => v.tel.push(val),
            "EMAIL" => v.email.push(val),
            "URL" => v.url.push(val),
            "ADR" => v.adr.push(
                val.split(';')
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            _ => {}
        }
    }
    if v.name.is_empty() {
        v.name = n_field;
    }
    v
}

/// Hex compacto en mayúsculas.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Hex a bytes (admite espacios); `None` si no es hex par.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let c: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !c.len().is_multiple_of(2) || !c.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..c.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&c[i..i + 2], 16).ok())
        .collect()
}

/// Busca un mensaje NDEF en bytes arbitrarios: zona TLV, fichero NDEF de tipo 4
/// (NLEN de 2 bytes) o mensaje en bruto. Devuelve los registros si alguna
/// interpretación es válida.
pub fn parse_any(data: &[u8]) -> Result<Vec<Record>, String> {
    if let Ok(r) = message_from_tlv_area(data)
        && !r.is_empty()
    {
        return Ok(r);
    }
    if data.len() >= 2 {
        let nlen = u16::from_be_bytes([data[0], data[1]]) as usize;
        if nlen > 0
            && nlen + 2 <= data.len()
            && let Ok(r) = parse_message(&data[2..2 + nlen])
        {
            return Ok(r);
        }
    }
    parse_message(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(s: &str) -> Vec<u8> {
        unhex(s).unwrap()
    }

    /// NFC Forum URI RTD 1.0, ejemplo "http://www.nfc.com" (prefijo 0x01).
    #[test]
    fn uri_rtd_example() {
        let msg = h("D1010855016E66632E636F6D");
        let r = parse_message(&msg).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].decode(), Decoded::Uri("http://www.nfc.com".into()));
        assert_eq!(encode_message(&[Record::uri("http://www.nfc.com")]), msg);
    }

    /// NFC Forum Text RTD 1.0: "Hello, world" en inglés (UTF-8).
    #[test]
    fn text_rtd_example() {
        let msg = h("D1010F5402656E48656C6C6F2C20776F726C64");
        let r = parse_message(&msg).unwrap();
        assert_eq!(
            r[0].decode(),
            Decoded::Text {
                lang: "en".into(),
                text: "Hello, world".into(),
                utf16: false
            }
        );
        assert_eq!(encode_message(&[Record::text("en", "Hello, world")]), msg);
    }

    /// UTF-16 big endian sin BOM (Text RTD §3.4).
    #[test]
    fn text_utf16() {
        let msg = h("D101075482656E00480069");
        // estado 0x82: UTF-16, idioma de 2 bytes
        let r = parse_message(&msg).unwrap();
        match r[0].decode() {
            Decoded::Text { text, utf16, .. } => {
                assert!(utf16);
                assert_eq!(text, "Hi");
            }
            d => panic!("{d:?}"),
        }
    }

    /// Ejemplo de la ayuda de `nfc decode` del cliente: dos registros Text.
    #[test]
    fn two_text_records() {
        let r = parse_message(&h("9101085402656e48656c6c6f5101085402656e576f726c64")).unwrap();
        assert_eq!(r.len(), 2);
        assert!(matches!(&r[1].decode(), Decoded::Text { text, .. } if text == "World"));
    }

    /// Smart Poster de los ejemplos de `hf mf ndefwrite` (título + URI) con TLV.
    #[test]
    fn smart_poster_tlv() {
        let area = h(
            "033fd1023a53709101195405656e2d55534963656d616e2054776974746572206c696e6b5101195502747769747465722e636f6d2f686572726d616e6e31303031",
        );
        let tlvs = parse_tlv_area(&area).unwrap();
        assert_eq!(tlvs[0].tag, TLV_NDEF);
        let r = parse_message(&tlvs[0].value).unwrap();
        match r[0].decode() {
            Decoded::SmartPoster { uri, titles, .. } => {
                assert_eq!(uri.as_deref(), Some("https://www.twitter.com/herrmann1001"));
                assert_eq!(
                    titles,
                    vec![("en-US".to_string(), "Iceman Twitter link".to_string())]
                );
            }
            d => panic!("{d:?}"),
        }
        // Ida y vuelta: el mensaje reconstruido es idéntico.
        assert_eq!(encode_message(&r), tlvs[0].value);
        assert_eq!(wrap_tlv(&tlvs[0].value)[..area.len()], area[..]);
    }

    /// Ejemplo de `nfc decode`: Lock Control, Memory Control, NDEF vacío y terminador.
    #[test]
    fn control_tlvs() {
        let tlvs = parse_tlv_area(&h("0103d020240203e02c040300fe")).unwrap();
        assert_eq!(
            tlvs.iter().map(|t| t.tag).collect::<Vec<_>>(),
            vec![1, 2, 3, 0xFE]
        );
        let lock = tlvs[0].control_area().unwrap();
        // D0: página 13, desplazamiento 0; 0x20 = 32 bits; 0x24: 4 bytes por bit, páginas de 16 bytes.
        assert_eq!(
            lock,
            ControlArea {
                byte_addr: 13 * 16,
                size: 32,
                bytes_per_bit: Some(4)
            }
        );
        let mem = tlvs[1].control_area().unwrap();
        assert_eq!(
            mem,
            ControlArea {
                byte_addr: 14 * 16,
                size: 44,
                bytes_per_bit: None
            }
        );
        assert!(tlvs[2].value.is_empty());
        assert!(parse_message(&tlvs[2].value).unwrap().is_empty());
    }

    #[test]
    fn long_tlv_and_long_record() {
        let big = "x".repeat(300);
        let rec = Record::text("es", &big);
        let msg = encode_message(std::slice::from_ref(&rec));
        assert_eq!(msg[0] & SR, 0, "registro largo sin SR");
        let tlv = wrap_tlv(&msg);
        assert_eq!(tlv[1], 0xFF);
        assert_eq!(u16::from_be_bytes([tlv[2], tlv[3]]) as usize, msg.len());
        assert_eq!(*tlv.last().unwrap(), TLV_TERMINATOR);
        assert_eq!(message_from_tlv_area(&tlv).unwrap(), vec![rec]);
    }

    #[test]
    fn chunked_record_is_reassembled() {
        // Primer fragmento (MB, CF, SR, TNF media "text/plain"), luego dos fragmentos TNF 6.
        let mut m = vec![0x80 | CF | SR | TNF_MEDIA, 10, 3];
        m.extend_from_slice(b"text/plain");
        m.extend_from_slice(b"abc");
        m.extend_from_slice(&[CF | SR | TNF_UNCHANGED, 0, 2]);
        m.extend_from_slice(b"de");
        m.extend_from_slice(&[ME | SR | TNF_UNCHANGED, 0, 1]);
        m.extend_from_slice(b"f");
        let r = parse_message(&m).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].payload, b"abcdef");
    }

    #[test]
    fn errors_are_reported() {
        assert!(parse_message(&h("D10108")).is_err());
        assert!(parse_message(&h("110101")).is_err(), "sin MB");
        assert!(parse_tlv_area(&h("0310D1")).is_err());
    }

    /// Wi-Fi WSC tal como lo escribe Android (credencial con SSID, auth, cifrado, clave y MAC).
    #[test]
    fn wifi_wsc() {
        let r = Draft {
            kind: DraftKind::Wifi,
            ssid: "MiRed".into(),
            password: "secreto123".into(),
            wifi_auth: WifiAuth::Wpa2Personal,
            ..Default::default()
        }
        .records()
        .unwrap();
        assert_eq!(r[0].type_str(), MIME_WSC);
        let back = parse_message(&encode_message(&r)).unwrap();
        match back[0].decode() {
            Decoded::Wifi(c) => {
                assert_eq!(c.ssid, "MiRed");
                assert_eq!(c.key, "secreto123");
                assert_eq!(c.auth.and_then(wifi_auth_name), Some("WPA2 Personal"));
                assert_eq!(c.encryption.and_then(wifi_encryption_name), Some("AES"));
                assert_eq!(c.mac, Some([0xFF; 6]));
            }
            d => panic!("{d:?}"),
        }
    }

    #[test]
    fn vcard_and_aar() {
        let v = decode_vcard(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Pérez;Ana;;;\r\nTEL;TYPE=CELL:+34600000000\r\nEMAIL:ana@example.org\r\nEND:VCARD\r\n",
        );
        assert_eq!(v.name, "Ana Pérez");
        assert_eq!(v.tel, vec!["+34600000000"]);
        let aar = Record::external(AAR_TYPE, b"com.example.app".to_vec());
        assert_eq!(aar.decode(), Decoded::Aar("com.example.app".into()));
    }

    #[test]
    fn uri_prefix_choice() {
        assert_eq!(Record::uri("https://www.example.com").payload[0], 0x02);
        assert_eq!(Record::uri("tel:+3412").payload[0], 0x05);
        assert_eq!(Record::uri("geo:41.5,2.0").payload[0], 0x00);
        assert_eq!(
            decode_uri(&Record::uri("mailto:a@b.c?subject=x").payload).unwrap(),
            "mailto:a@b.c?subject=x"
        );
    }

    #[test]
    fn parse_any_variants() {
        let msg = encode_message(&[Record::uri("https://example.org")]);
        assert_eq!(parse_any(&wrap_tlv(&msg)).unwrap().len(), 1);
        let mut t4 = (msg.len() as u16).to_be_bytes().to_vec();
        t4.extend_from_slice(&msg);
        assert_eq!(parse_any(&t4).unwrap().len(), 1);
        assert_eq!(parse_any(&msg).unwrap().len(), 1);
    }
}
