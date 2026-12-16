//! Securakey / Radio Key (ASK/Manchester RF/40, 96 bits). El cliente decodifica
//! longitud, FC y tarjeta (`cmdlfsecurakey.c`) pero no conoce la suma de control:
//! solo clona en bruto. La conversión con el `.rfid` de Flipper sigue
//! `protocol_securakey.c` (que copia las sumas tal cual).

use super::bits::*;
use super::*;

pub struct Securakey;

const FIELDS: &[Field] = &[Field::new("raw", "lf-f-raw", FieldKind::Hex(12, 12), "--raw", "")];

/// (longitud, FC, tarjeta, paridad ok) como `demodSecurakey`.
pub fn decode(raw: &[u8]) -> Option<(u64, u64, u64, bool)> {
    let b = from_bytes(raw);
    if b.len() < 96 || to_num(&b[..11]) != 0b011_1111_1110 {
        return None;
    }
    let ns = remove_parity(&b[11..96], 9, 3)?;
    let len = to_num(&ns[2..8]);
    if !(18..=40).contains(&len) {
        return None;
    }
    let l = len as usize;
    let lw = to_num(&ns[48 - l..48 - l + l / 2]);
    let rw = to_num(&ns[48 - l + l / 2..48]);
    let fc = to_num(&ns[49 - l..49 - l + l - 18]);
    let cn = to_num(&ns[31..47]);
    let ok = (lw as u32).count_ones().is_multiple_of(2) && (rw as u32).count_ones() % 2 == 1;
    Some((len, fc, cn, ok))
}

/// Bytes del `.rfid` de Flipper desde la trama.
pub fn flipper_of(raw: &[u8]) -> Option<Vec<u8>> {
    let e = from_bytes(raw);
    let mut d = vec![0u8; 48];
    match to_num(&e[13..19]) {
        26 => {
            d[8] = e[36];
            d[9..16].copy_from_slice(&e[38..45]);
        }
        32 => {
            d[2..9].copy_from_slice(&e[30..37]);
            d[9..16].copy_from_slice(&e[38..45]);
        }
        _ => return None,
    }
    d[16] = e[45];
    d[17..25].copy_from_slice(&e[47..55]);
    d[25..32].copy_from_slice(&e[56..63]);
    d[32..40].copy_from_slice(&e[65..73]);
    d[40..48].copy_from_slice(&e[74..82]);
    Some(to_bytes(&d))
}

/// Trama desde el `.rfid` (como `protocol_securakey_encoder_start`, formato RKKT).
pub fn raw_of_flipper(data: &[u8]) -> Option<Vec<u8>> {
    let d = from_bytes(data);
    if to_num(&d[..16]) == 0 {
        // RKKTH (texto plano de 64 bits): el cliente solo clona tramas de 96 bits.
        return None;
    }
    let mut e = vec![0u8; 96];
    put(&mut e, 0, &num_bits(0b0111_1111, 8));
    put(&mut e, 8, &num_bits(0b11001, 5));
    if to_num(&d[..8]) == 0 {
        put(&mut e, 13, &num_bits(26, 6));
        if ones(&d[8..20]) % 2 == 1 {
            e[35] = 1;
        }
        if ones(&d[20..32]).is_multiple_of(2) {
            e[63] = 1;
        }
        e[36] = d[8];
        e[38..45].copy_from_slice(&d[9..16]);
    } else {
        put(&mut e, 13, &num_bits(32, 6));
        if ones(&d[2..17]) % 2 == 1 {
            e[29] = 1;
        }
        if ones(&d[17..32]).is_multiple_of(2) {
            e[63] = 1;
        }
        e[30..37].copy_from_slice(&d[2..9]);
        e[38..45].copy_from_slice(&d[3..10]);
    }
    e[45] = d[16];
    e[47..55].copy_from_slice(&d[17..25]);
    e[56..63].copy_from_slice(&d[25..32]);
    e[65..73].copy_from_slice(&d[32..40]);
    e[74..82].copy_from_slice(&d[40..48]);
    Some(to_bytes(&e))
}

impl LfProtocol for Securakey {
    fn prefix(&self) -> &'static str {
        "lf securakey"
    }
    fn name(&self) -> &'static str {
        "Securakey"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["Radio Key", "RKKT"]
    }
    fn desc(&self) -> &'static str {
        "lf-desc-securakey"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Ask
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let r = hexv(v, "raw");
        let (len, fc, cn, _) = decode(&r).ok_or_else(|| crate::tr!("lf-err-securakey"))?;
        Ok(Encoded { raw: hex(&r), blocks: blocks_of(&from_bytes(&r)), printed: vec![("lf-f-bits".into(), len.to_string()), ("lf-p-fc-cn".into(), format!("0x{fc:X}:{cn}"))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "Securakey - len:")?;
        let raw = after(l, "Raw:")?;
        let len = after_num(l, "len:")?;
        let fc = after(l, "FC:")?;
        let cn = after_num(l, "Card:")?;
        let mut d = Decoded {
            id: format!("{fc}:{cn}"),
            fields: vec![("lf-f-bits".into(), len.to_string()), ("lf-f-fc".into(), fc), ("lf-f-cn".into(), cn.to_string())],
            raw: Some(raw.clone()),
            values: vals(&[("raw", raw)]),
            ..Default::default()
        };
        if let Some(w) = line_with(lines, "Wiegand:")
            && let Some(ok) = status_ok(w) {
                d.checks.push(("lf-chk-parity".into(), ok));
            }
        Some(d)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Securakey")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        flipper_of(&hexv(v, "raw"))
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        (d.len() == 6).then(|| raw_of_flipper(d).map(|r| vals(&[("raw", hex(&r))])))?
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let r = to_bytes(&bits_of_blocks(b.get(..3)?));
        decode(&r).map(|_| vals(&[("raw", hex(&r))]))
    }
    fn notes(&self) -> &'static [&'static str] {
        &["lf-note-securakey"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vector() {
        // pm3_tests.sh: "Securakey - len: 26 FC: 0x35 Card: 64169, Raw: 7FCB400001ADEA5344300000"
        let r = parse_hex("7FCB400001ADEA5344300000").unwrap();
        assert_eq!(decode(&r), Some((26, 0x35, 64169, true)));
        let v = vals(&[("raw", hex(&r))]);
        let f = Securakey.to_flipper(&v).unwrap();
        assert_eq!(f.len(), 6);
        assert_eq!(Securakey.values_from_flipper(&f).unwrap(), v);
        let e = Securakey.encode(&v).unwrap();
        assert_eq!(Securakey.values_from_blocks(&e.blocks).unwrap(), v);
    }
}
