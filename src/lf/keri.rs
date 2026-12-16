//! KERI (PSK1 RF/32, 64 bits). `CmdKeriMSScramble` y `CmdKeriClone` de `cmdlfkeri.c`.

use super::*;

pub struct Keri;

const FIELDS: &[Field] = &[
    Field::new("type", "lf-f-keri-type", FieldKind::Choice(&["i", "m"]), "--type", "i"),
    Field::new("fc", "lf-f-fc", FieldKind::Dec(0, 31), "--fc", "0"),
    Field::new("cn", "lf-f-cn", FieldKind::Dec(0, 2_147_483_647), "--cn", "0"),
];

const CARD_TO_ID: [u8; 32] = [255, 255, 255, 255, 13, 12, 20, 5, 16, 6, 21, 17, 8, 255, 0, 7, 10, 15, 255, 11, 4, 1, 255, 18, 255, 19, 2, 14, 3, 9, 255, 255];
const CARD_TO_FC: [u8; 32] = [255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 255, 255, 255, 255, 2, 255, 255, 255, 3, 255, 4, 255, 255, 255, 255, 255, 1, 255];

/// Formato MS: FC y tarjeta → identificador interno (con el bit 31).
pub fn ms_scramble(fc: u32, id: u32) -> u32 {
    let mut card = 0u32;
    for idx in 0..32 {
        if CARD_TO_ID[idx] < 32 && id & (1 << CARD_TO_ID[idx]) != 0 {
            card |= 1 << idx;
        }
        if CARD_TO_FC[idx] < 32 && fc & (1 << CARD_TO_FC[idx]) != 0 {
            card |= 1 << idx;
        }
    }
    card |= 1 << 3;
    let mut parity = 1u32;
    let mut idx = 4;
    while idx <= 31 {
        // El cliente usa `& 11` (decimal): se reproduce tal cual.
        parity ^= (card >> idx) & 11;
        idx += 2;
    }
    card |= parity;
    card | (1 << 31)
}

pub fn ms_descramble(card: u32) -> (u32, u32) {
    let (mut fc, mut id) = (0, 0);
    for idx in 0..32 {
        let b = (card >> idx) & 1;
        if CARD_TO_ID[idx] < 32 {
            id |= b << CARD_TO_ID[idx];
        }
        if CARD_TO_FC[idx] < 32 {
            fc |= b << CARD_TO_FC[idx];
        }
    }
    (fc, id)
}

/// Identificador interno con el bit 31 puesto.
fn internal(v: &Values) -> u32 {
    if v.get("type").is_some_and(|t| t == "m") { ms_scramble(num(v, "fc") as u32, num(v, "cn") as u32) } else { (num(v, "cn") as u32) | 0x8000_0000 }
}

impl LfProtocol for Keri {
    fn prefix(&self) -> &'static str {
        "lf keri"
    }
    fn name(&self) -> &'static str {
        "KERI"
    }
    fn desc(&self) -> &'static str {
        "lf-desc-keri"
    }
    fn modulation(&self) -> Modulation {
        Modulation::Psk
    }
    fn fields(&self) -> &'static [Field] {
        FIELDS
    }
    fn encode(&self, v: &Values) -> Result<Encoded, String> {
        let id = internal(v);
        let data = ((id as u64) << 3) + 7;
        let (fc, cn) = ms_descramble(id);
        Ok(Encoded { raw: format!("E0000000{id:08X}"), blocks: vec![(data >> 32) as u32, data as u32], printed: vec![("lf-p-internal".into(), (id & 0x7FFF_FFFF).to_string()), ("lf-p-ms".into(), format!("FC {fc} · {cn}"))] })
    }
    fn parse(&self, lines: &[String]) -> Option<Decoded> {
        let l = line_with(lines, "KERI - Internal ID:")?;
        let id = after_num(l, "Internal ID:")?;
        let mut d = Decoded { id: id.to_string(), fields: vec![("lf-p-internal".into(), id.to_string())], raw: after(l, "Raw:"), values: vals(&[("type", "i".into()), ("fc", "0".into()), ("cn", id.to_string())]), ..Default::default() };
        if let Some(m) = line_with(lines, "Descrambled MS")
            && let (Some(fc), Some(cn)) = (after_num(m, "FC:"), after_num(m, "Card:")) {
                d.printed.push(("lf-p-ms".into(), format!("FC {fc} · {cn}")));
            }
        Some(d)
    }
    /// `sim` solo acepta el identificador interno.
    fn sim_args(&self, v: &Values) -> String {
        sim_args(v)
    }
    fn flipper(&self) -> Option<&'static str> {
        Some("Keri")
    }
    fn to_flipper(&self, v: &Values) -> Option<Vec<u8>> {
        Some(internal(v).to_be_bytes().to_vec())
    }
    fn values_from_flipper(&self, d: &[u8]) -> Option<Values> {
        let id = u32::from_be_bytes(d.try_into().ok()?) & 0x7FFF_FFFF;
        Some(vals(&[("type", "i".into()), ("fc", "0".into()), ("cn", id.to_string())]))
    }
    fn values_from_blocks(&self, b: &[u32]) -> Option<Values> {
        let data = ((*b.first()? as u64) << 32) | *b.get(1)? as u64;
        if data & 7 != 7 || data >> 35 != 0 {
            return None;
        }
        let id = ((data >> 3) as u32) & 0x7FFF_FFFF;
        Some(vals(&[("type", "i".into()), ("fc", "0".into()), ("cn", id.to_string())]))
    }
}

/// Argumentos de `lf keri sim` (`--id` interno).
pub fn sim_args(v: &Values) -> String {
    format!("--id {}", internal(v) & 0x7FFF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_vectors() {
        // pm3_tests.sh: "KERI - Internal ID: 112233, Raw: E00000008001B669"
        let v = vals(&[("type", "i".into()), ("fc", "0".into()), ("cn", "112233".into())]);
        assert_eq!(Keri.encode(&v).unwrap().raw, "E00000008001B669");
        // "KERI - Internal ID: 12345, Raw: E000000080003039"
        let v2 = vals(&[("type", "i".into()), ("fc", "0".into()), ("cn", "12345".into())]);
        let e = Keri.encode(&v2).unwrap();
        assert_eq!(e.raw, "E000000080003039");
        assert_eq!(Keri.values_from_blocks(&e.blocks).unwrap(), v2);
        // "Descrambled MS - FC: 6 Card: 12345" (lf keri clone -t m --fc 6 --cn 12345)
        let ms = ms_scramble(6, 12345);
        assert_eq!(ms_descramble(ms), (6, 12345));
        assert_eq!(Keri.values_from_flipper(&Keri.to_flipper(&v).unwrap()).unwrap(), v);
        assert_eq!(sim_args(&v), "--id 112233");
    }
}
