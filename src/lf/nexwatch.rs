//! NexWatch / Quadrakey / Nexkey / Honeywell (PSK1 RF/32, 96 bits). `cmdlfnexwatch.c`.

use super::bits::*;
use super::*;

pub struct NexWatch;

const FIELDS: &[Field] = &[
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 4_294_967_295), "--cn", "0"),
    Field::new("mode", "lf-f-mode", FieldKind::Dec(0, 15), "--mode", "1"),
    Field::new("kind", "lf-f-nexwatch-kind", FieldKind::Choice(&["qc", "nc", "hc"]), "", "qc"),
];

const HEX_2_ID: [u8; 32] = [31, 27, 23, 19, 15, 11, 7, 3, 30, 26, 22, 18, 14, 10, 6, 2, 29, 25, 21, 17, 13, 9, 5, 1, 28, 24, 20, 16, 12, 8, 4, 0];

pub fn scramble(id: u32) -> u32 {
    (0..32).fold(0, |s, i| s | (((id >> i) & 1) << (31 - HEX_2_ID[i] as u32)))
}

pub fn descramble(s: u32) -> u32 {
    (0..32).fold(0, |id, i| id | (((s >> HEX_2_ID[i]) & 1) << (31 - i)))
}

fn parity(hex5: &[u8]) -> u8 {
    let p = hex5.iter().fold(0u8, |p, b| p ^ (b >> 4) ^ (b & 0xF));
    ((p >> 3) & 1) | (((p >> 1) & 1) << 1) | (((p >> 2) & 1) << 2) | ((p & 1) << 3)
}

fn checksum(magic: u8, id: u32, parity: u8) -> u8 {
    let a = ((id >> 24) as u8).wrapping_sub((id >> 16) as u8).wrapping_sub((id >> 8) as u8).wrapping_sub(id as u8).wrapping_sub(magic).wrapping_sub(reflect8(parity) >> 4);
    reflect8(a)
}

pub fn magic_of(kind: &str) -> u8 {
    match kind {
        "nc" => 0x88,
        "hc" => 0x86,
        _ => 0xBE,
    }
}

pub fn raw(cn: u32, mode: u8, magic: u8) -> [u8; 12] {
    let mut r = [0u8; 12];
    r[0] = 0x56;
    r[5..9].copy_from_slice(&scramble(cn).to_be_bytes());
    r[9] |= (mode & 0xF) << 4;
    let p = parity(&r[5..10]) & 0xF;
    r[9] |= p;
    r[10] |= checksum(magic, cn, p);
    r
}

fn values_of(r: &[u8]) -> Option<Values> {
    if r.len() < 12 || r[0] != 0x56 {
        return None;
    }
    let cn = descramble(u32::from_be_bytes([r[5], r[6], r[7], r[8]]));
    let mode = r[9] >> 4;
    let kind = ["qc", "nc", "hc"].into_iter().find(|k| raw(cn, mode, magic_of(k))[..] == r[..12])?;
    Some(vals(&[("cn", cn.to_string()), ("mode", mode.to_string()), ("kind", kind.into())]))
}

impl LfProtocol for NexWatch {
    fn prefix(&self) -> &'static str {
        "lf nexwatch"
    }
    fn name(&self) -> &'static str {
        "NexWatch"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Quadrakey", "Nexkey", "Honeywell"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-nexwatch"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = raw(num(v, "cn") as u32, num(v, "mode") as u8, magic_of(v.get("kind").map(String::as_str).unwrap_or("qc")));
        Ok(Encoded { raw: hex(&r), blocks: blocks_of(&from_bytes(&r)), printed: vec![("lf-p-88bit".into(), format!("{} (0x{:08x})", num(v, "cn"), num(v, "cn")))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "88bit id :")?;
        let cn = after_num(l, "88bit id :")?;
        let mode = line_with(lines, "mode :").and_then(|m| after(m, "mode :")).and_then(|m| u8::from_str_radix(&m, 16).ok()).unwrap_or(1);
        let fp = line_with(lines, "fingerprint :").and_then(|f| after(f, "fingerprint :"));
        let kind = match fp.as_deref() {
            Some("Nexkey") => "nc",
            Some("Honeywell") => "hc",
            _ => "qc",
        };
        let mut d = Decoded {
            id: cn.to_string(),
            fields: vec![("lf-f-cn".into(), cn.to_string()), ("lf-f-mode".into(), mode.to_string())],
            raw: line_with(lines, "Raw :").and_then(|r| after(r, "Raw :")),
            values: vals(&[("cn", cn.to_string()), ("mode", mode.to_string()), ("kind", kind.into())]),
            ..Default::default()
        };
        if let Some(f) = fp {
            d.fields.push(("lf-f-nexwatch-kind".into(), f));
        }
        Some(d)
    }
    fn args(&self, v: &Values) -> String {
        format!("--cn {} --mode {} --{}", num(v, "cn"), num(v, "mode"), v.get("kind").map(String::as_str).unwrap_or("qc"))
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Nexwatch")
    }
    /// Flipper guarda los 8 últimos bytes (bits 32..96).
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        let r = raw(num(v, "cn") as u32, num(v, "mode") as u8, magic_of(v.get("kind").map(String::as_str).unwrap_or("qc")));
        Some(r[4..].to_vec())
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        if d.len() != 8 {
            return None;
        }
        let mut r = vec![0x56, 0, 0, 0];
        r.extend_from_slice(d);
        values_of(&r)
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        values_of(&to_bytes(&bits_of_blocks(b.get(..3)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: "Raw : 5600000000213C9F8F150C00" y "88bit id : 521512301 (0x1f15a56d)"
        let expect = parse_hex("5600000000213C9F8F150C00").unwrap();
        let v = values_of(&expect).expect("una de las tres variantes");
        assert_eq!(num(&v, "cn"), 521_512_301);
        assert_eq!(num(&v, "mode"), 1);
        assert_eq!(hex(&raw(521_512_301, 1, magic_of(&v["kind"]))), "5600000000213C9F8F150C00");
        assert_eq!(descramble(scramble(0x1f15a56d)), 0x1f15a56d);
        let e = NexWatch.encode(&v).unwrap();
        assert_eq!(NexWatch.values_from_blocks(&e.blocks).unwrap(), v);
        assert_eq!(NexWatch.values_from_flipper(&NexWatch.to_flipper(&v).unwrap()).unwrap(), v);
        assert!(NexWatch.args(&v).starts_with("--cn 521512301 --mode 1 --"));
    }
}
