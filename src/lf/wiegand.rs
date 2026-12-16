//! Formatos Wiegand del cliente (`client/src/wiegand_formats.c`, commit
//! da509461b734a61994f8e430e3151e9084bf9718): la misma tabla (nombres,
//! longitudes, campos y máximos) y el mismo empaquetado bit a bit, para el
//! codificador, el diagrama de bits y la decodificación con paridad.
//! El cliente de esta build no tiene `wiegand list`, por eso la tabla va aquí.

/// Fila de `FormatTable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub name: &'static str,
    pub desc: &'static str,
    pub bits: u8,
    pub cn: bool,
    pub fc: bool,
    pub il: bool,
    pub oem: bool,
    pub parity: bool,
    pub max_fc: u64,
    pub max_cn: u64,
    pub max_il: u64,
    pub max_oem: u64,
}

pub const FORMATS: &[Format] = &[
    Format { name: "H10301", desc: "HID H10301 26-bit", bits: 26, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "ind26", desc: "Indala 26-bit", bits: 26, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x00000FFF, max_cn: 0x0000000000000FFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "ind27", desc: "Indala 27-bit", bits: 27, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00001FFF, max_cn: 0x0000000000003FFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "indasc27", desc: "Indala ASC 27-bit", bits: 27, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00001FFF, max_cn: 0x0000000000003FFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Tecom27", desc: "Tecom 27-bit", bits: 27, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x000007FF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "2804W", desc: "2804 Wiegand 28-bit", bits: 28, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x0000000000007FFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "ind29", desc: "Indala 29-bit", bits: 29, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00001FFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "ATSW30", desc: "ATS Wiegand 30-bit", bits: 30, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x00000FFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "ADT31", desc: "HID ADT 31-bit", bits: 31, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x0000000F, max_cn: 0x00000000007FFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "HCP32", desc: "HID Check Point 32-bit", bits: 32, cn: true, fc: false, il: false, oem: false, parity: false, max_fc: 0x00000000, max_cn: 0x0000000000003FFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "HPP32", desc: "HID Hewlett-Packard 32-bit", bits: 32, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00000FFF, max_cn: 0x000000001FFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Kastle", desc: "Kastle 32-bit", bits: 32, cn: true, fc: true, il: true, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x000000000000FFFF, max_il: 0x0000001F, max_oem: 0x00000000 },
    Format { name: "Kantech", desc: "Indala/Kantech KFS 32-bit", bits: 32, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x000000FF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "WIE32", desc: "Wiegand 32-bit", bits: 32, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00000FFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "D10202", desc: "HID D10202 33-bit", bits: 33, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000007F, max_cn: 0x0000000000FFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "H10306", desc: "HID H10306 34-bit", bits: 34, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000FFFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "N10002", desc: "Honeywell/Northern N10002 34-bit", bits: 34, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000FFFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Optus34", desc: "Indala Optus 34-bit", bits: 34, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x000003FF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "SMP34", desc: "Cardkey Smartpass 34-bit", bits: 34, cn: true, fc: true, il: true, oem: false, parity: false, max_fc: 0x000003FF, max_cn: 0x000000000000FFFF, max_il: 0x00000007, max_oem: 0x00000000 },
    Format { name: "BQT34", desc: "BQT 34-bit", bits: 34, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x0000000000FFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "C1k35s", desc: "HID Corporate 1000 35-bit std", bits: 35, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x00000FFF, max_cn: 0x00000000000FFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "C15001", desc: "HID KeyScan 36-bit", bits: 36, cn: true, fc: true, il: false, oem: true, parity: true, max_fc: 0x000000FF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x000003FF },
    Format { name: "S12906", desc: "HID Simplex 36-bit", bits: 36, cn: true, fc: true, il: true, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x0000000000FFFFFF, max_il: 0x00000003, max_oem: 0x00000000 },
    Format { name: "S12906b", desc: "HID Simplex Grinnell 36-bit", bits: 36, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000000FF, max_cn: 0x0000000000FFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Sie36", desc: "HID 36-bit Siemens", bits: 36, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0003FFFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "H10320", desc: "HID H10320 37-bit BCD", bits: 37, cn: true, fc: false, il: false, oem: false, parity: true, max_fc: 0x00000000, max_cn: 99999999, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "H10302", desc: "HID H10302 37-bit huge ID", bits: 37, cn: true, fc: false, il: false, oem: false, parity: true, max_fc: 0x00000000, max_cn: 0x00000007FFFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "H10304", desc: "HID H10304 37-bit", bits: 37, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000FFFF, max_cn: 0x000000000007FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "P10004", desc: "HID P10004 37-bit PCSC", bits: 37, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00001FFF, max_cn: 0x000000000003FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "HGen37", desc: "HID Generic 37-bit", bits: 37, cn: true, fc: false, il: false, oem: false, parity: true, max_fc: 0x00000000, max_cn: 0x000000000007FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "MDI37", desc: "PointGuard MDI 37-bit", bits: 37, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000000F, max_cn: 0x000000001FFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "BQT38", desc: "BQT 38-bit", bits: 38, cn: true, fc: true, il: true, oem: false, parity: true, max_fc: 0x00000FFF, max_cn: 0x000000000003FFFF, max_il: 0x00000007, max_oem: 0x00000000 },
    Format { name: "ISCS", desc: "ISCS 38-bit", bits: 38, cn: true, fc: true, il: false, oem: true, parity: true, max_fc: 0x000003FF, max_cn: 0x0000000000FFFFFF, max_il: 0x00000000, max_oem: 0x00000007 },
    Format { name: "PW39", desc: "Pyramid 39-bit wiegand format", bits: 39, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x0000FFFF, max_cn: 0x00000000000FFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "P10001", desc: "HID P10001 Honeywell 40-bit", bits: 40, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00000FFF, max_cn: 0x000000000000FFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Casi40", desc: "Casi-Rusco 40-bit", bits: 40, cn: true, fc: false, il: false, oem: false, parity: false, max_fc: 0x00000000, max_cn: 0x000000FFFFFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Verkada40", desc: "Verkada 40-bit", bits: 40, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000003FF, max_cn: 0x000000000FFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "BC40", desc: "Bundy TimeClock 40-bit", bits: 40, cn: true, fc: true, il: false, oem: true, parity: true, max_fc: 0x00000FFF, max_cn: 0x00000000000FFFFF, max_il: 0x00000000, max_oem: 0x0000007F },
    Format { name: "Defcon32", desc: "Custom Defcon RFCTF 42-bit", bits: 42, cn: true, fc: true, il: true, oem: false, parity: true, max_fc: 0x0000FFFF, max_cn: 0x00000000000FFFFF, max_il: 0x0000000F, max_oem: 0x00000000 },
    Format { name: "H800002", desc: "HID H800002 46-bit", bits: 46, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x00003FFF, max_cn: 0x000000003FFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "C1k48s", desc: "HID Corporate 1000 48-bit std", bits: 48, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x003FFFFF, max_cn: 0x00000000007FFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "Avig56", desc: "Avigilon 56-bit", bits: 56, cn: true, fc: true, il: false, oem: false, parity: true, max_fc: 0x000FFFFF, max_cn: 0x00000003FFFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
    Format { name: "IR56", desc: "Inner Range 56-bit", bits: 56, cn: true, fc: true, il: false, oem: false, parity: false, max_fc: 0x00FFFFFF, max_cn: 0x00000000FFFFFFFF, max_il: 0x00000000, max_oem: 0x00000000 },
];

/// Valores de una credencial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub fc: u64,
    pub cn: u64,
    pub il: u64,
    pub oem: u64,
}

/// Mensaje Wiegand: `len` bits; la posición 0 es el primer bit transmitido
/// (el más significativo de `v`), como `get_bit_by_position`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Msg {
    pub v: u128,
    pub len: u8,
}

impl Msg {
    pub fn new(len: u8) -> Msg {
        Msg { v: 0, len }
    }
    pub fn get(&self, pos: u8) -> u64 {
        if pos >= self.len {
            return 0;
        }
        ((self.v >> (self.len - 1 - pos)) & 1) as u64
    }
    pub fn set(&mut self, pos: u8, b: u64) {
        if pos >= self.len {
            return;
        }
        let m = 1u128 << (self.len - 1 - pos);
        if b & 1 == 1 {
            self.v |= m;
        } else {
            self.v &= !m;
        }
    }
    fn lin(&self, first: u8, n: u8) -> u64 {
        (0..n).fold(0, |a, i| (a << 1) | self.get(first + i))
    }
    fn set_lin(&mut self, value: u64, first: u8, n: u8) {
        for i in 0..n {
            self.set(first + i, value >> (n - 1 - i));
        }
    }
    fn nonlin(&self, pos: &[u8]) -> u64 {
        pos.iter().fold(0, |a, p| (a << 1) | self.get(*p))
    }
    fn set_nonlin(&mut self, value: u64, pos: &[u8]) {
        let n = pos.len();
        for (i, p) in pos.iter().enumerate() {
            self.set(*p, value >> (n - 1 - i));
        }
    }
    fn bot(&self) -> u32 {
        self.v as u32
    }
    fn mid(&self) -> u32 {
        (self.v >> 32) as u32
    }
    fn or_bot(&mut self, x: u32) {
        self.v |= x as u128;
    }
    fn or_mid(&mut self, x: u32) {
        self.v |= (x as u128) << 32;
    }
    /// Bits como texto `0101…`.
    pub fn bin(&self) -> String {
        (0..self.len).map(|p| if self.get(p) == 1 { '1' } else { '0' }).collect()
    }
    /// Hex sin la cabecera, con los dígitos justos para `len` bits.
    pub fn hex(&self) -> String {
        let digits = (self.len as usize).div_ceil(4);
        format!("{:0width$X}", self.v, width = digits)
    }
}

/// `evenparity32`: 1 si el número de unos es impar.
fn ep(x: u64) -> u64 {
    ((x as u32).count_ones() & 1) as u64
}
/// `oddparity32`.
fn op(x: u64) -> u64 {
    ep(x) ^ 1
}

/// `step_parity_check`.
fn step_parity(m: &Msg, start: u8, len: u8, even: bool) -> bool {
    let mut p = even;
    let mut i = start;
    while i < start + len {
        p ^= (m.get(i) ^ m.get(i + 1)) == 1;
        i += 2;
    }
    p
}

const S12906B_ODD0: [u8; 22] = [1, 2, 4, 5, 7, 8, 12, 13, 15, 16, 18, 19, 21, 22, 24, 25, 27, 28, 30, 31, 33, 34];
const S12906B_EVEN9: [u8; 22] = [2, 3, 5, 6, 8, 11, 13, 14, 16, 17, 19, 20, 22, 23, 25, 26, 28, 29, 31, 32, 34, 35];
const S12906B_EVEN10: [u8; 22] = [1, 3, 4, 6, 7, 11, 12, 14, 15, 17, 18, 20, 21, 23, 24, 26, 27, 29, 30, 32, 33, 35];

pub fn find(name: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// `validate_card_limit`.
pub fn validate(f: &Format, c: &Card) -> Result<(), String> {
    for (has, v, max, n) in [(f.cn, c.cn, f.max_cn, "CN"), (f.fc, c.fc, f.max_fc, "FC"), (f.il, c.il, f.max_il, "IL"), (f.oem, c.oem, f.max_oem, "OEM")] {
        if !has && v != 0 {
            return Err(format!("{n}: {}", crate::tr!("lf-err-unsupported")));
        }
        if has && v > max {
            return Err(format!("{n} ≤ {max}"));
        }
    }
    Ok(())
}

/// Empaqueta una credencial como `Pack_<formato>` (sin la cabecera HID).
pub fn pack(f: &Format, c: &Card) -> Result<Msg, String> {
    validate(f, c)?;
    let mut m = Msg::new(f.bits);
    let (fc, cn, il, oem) = (c.fc, c.cn, c.il, c.oem);
    match f.name {
        "Defcon32" => {
            m.set_lin(cn, 21, 20);
            m.set_lin(il, 17, 4);
            m.set_lin(fc, 1, 16);
            m.set(0, ep(m.nonlin(&[2, 4, 6, 8, 10, 12, 14, 16, 18, 20])));
            m.set(41, op(m.nonlin(&[21, 23, 25, 27, 29, 31, 33, 35, 37, 39])));
        }
        "H10301" => {
            m.or_bot(((cn & 0xFFFF) << 1) as u32);
            m.or_bot(((fc & 0xFF) << 17) as u32);
            let b = m.bot() as u64;
            m.or_bot(op((b >> 1) & 0xFFF) as u32);
            let b = m.bot() as u64;
            m.or_bot((ep((b >> 13) & 0xFFF) << 25) as u32);
        }
        "ind26" => {
            m.set_lin(fc, 1, 12);
            m.set_lin(cn, 13, 12);
            m.set(0, ep(m.lin(1, 12)));
            m.set(25, op(m.lin(13, 12)));
        }
        "Tecom27" => {
            m.set_nonlin(fc, &[15, 19, 24, 23, 22, 18, 6, 10, 14, 3, 2]);
            m.set_nonlin(cn, &[0, 1, 13, 12, 9, 26, 20, 16, 17, 21, 25, 7, 8, 11, 4, 5]);
        }
        "ind27" => {
            m.set_lin(fc, 0, 13);
            m.set_lin(cn, 13, 14);
        }
        "indasc27" => {
            m.set_nonlin(fc, &[9, 4, 6, 5, 0, 7, 19, 8, 10, 16, 24, 12, 22]);
            m.set_nonlin(cn, &[26, 1, 3, 15, 14, 17, 20, 13, 25, 2, 18, 21, 11, 23]);
        }
        "2804W" => {
            m.set_lin(fc, 4, 8);
            m.set_lin(cn, 12, 15);
            m.set(2, op(m.nonlin(&[4, 5, 7, 8, 10, 11, 13, 14, 16, 17, 19, 20, 22, 23, 25, 26])));
            m.set(0, ep(m.lin(1, 13)));
            m.set(27, op(m.lin(0, 27)));
        }
        "ind29" => {
            m.set_lin(fc, 0, 13);
            m.set_lin(cn, 13, 16);
        }
        "ATSW30" => {
            m.set_lin(fc, 1, 12);
            m.set_lin(cn, 13, 16);
            m.set(0, ep(m.lin(1, 12)));
            m.set(29, op(m.lin(13, 16)));
        }
        "ADT31" => {
            m.set_lin(fc, 1, 4);
            m.set_lin(cn, 5, 23);
        }
        "HCP32" => m.set_lin(cn, 1, 24),
        "HPP32" => {
            m.set_lin(fc, 1, 12);
            m.set_lin(cn, 13, 29);
        }
        "WIE32" => {
            m.set_lin(fc, 4, 12);
            m.set_lin(cn, 16, 16);
        }
        "Kastle" => {
            m.set(1, 1);
            m.set_lin(il, 2, 5);
            m.set_lin(fc, 7, 8);
            m.set_lin(cn, 15, 16);
            m.set(0, ep(m.lin(1, 16)));
            m.set(31, op(m.lin(14, 17)));
        }
        "Kantech" => {
            m.set_lin(fc, 7, 8);
            m.set_lin(cn, 15, 16);
        }
        "D10202" => {
            m.set_lin(fc, 1, 7);
            m.set_lin(cn, 8, 24);
            m.set(0, ep(m.lin(1, 16)));
            m.set(32, op(m.lin(16, 16)));
        }
        "H10306" => {
            m.or_bot(((cn & 0xFFFF) << 1) as u32);
            m.or_bot(((fc & 0x7FFF) << 17) as u32);
            m.or_mid(((fc & 0x8000) >> 15) as u32);
            let x = (m.mid() & 1) ^ (m.bot() & 0xFFFE_0000);
            m.or_mid((ep(x as u64) << 1) as u32);
            let x = m.bot() & 0x0001_FFFE;
            m.or_bot(op(x as u64) as u32);
        }
        "N10002" => {
            m.set_lin(fc, 1, 16);
            m.set_lin(cn, 17, 16);
            m.set(0, ep(m.lin(1, 16)));
            m.set(33, op(m.lin(17, 16)));
        }
        "C1k35s" => {
            m.or_bot(((cn & 0x000F_FFFF) << 1) as u32);
            m.or_bot(((fc & 0x0000_07FF) << 21) as u32);
            m.or_mid(((fc & 0x0000_0800) >> 11) as u32);
            let x = (m.mid() & 0x1) ^ (m.bot() & 0xB6DB_6DB6);
            m.or_mid((ep(x as u64) << 1) as u32);
            let x = (m.mid() & 0x3) ^ (m.bot() & 0x6DB6_DB6C);
            m.or_bot(op(x as u64) as u32);
            let x = (m.mid() & 0x3) ^ m.bot();
            m.or_mid((op(x as u64) << 2) as u32);
        }
        "H10320" => {
            m.set(0, 1);
            for idx in 0..8u32 {
                m.set_lin((cn / 10u64.pow(7 - idx)) % 10, (idx * 4) as u8, 4);
            }
            m.set(32, ep(m.nonlin(&[0, 4, 8, 12, 16, 20, 24, 28])));
            m.set(33, op(m.nonlin(&[1, 5, 9, 13, 17, 21, 25, 29])));
            m.set(34, ep(m.nonlin(&[2, 6, 10, 14, 18, 22, 28, 30])));
            m.set(35, ep(m.nonlin(&[3, 7, 11, 15, 19, 23, 29, 31])));
        }
        "S12906" => {
            m.set_lin(fc, 1, 8);
            m.set_lin(il, 9, 2);
            m.set_lin(cn, 11, 24);
            m.set(0, op(m.lin(1, 17)));
            m.set(35, op(m.lin(17, 18)));
        }
        "S12906b" => {
            if fc != 217 {
                return Err("FC = 217".into());
            }
            m.set_lin(fc, 1, 8);
            m.set_lin(cn, 11, 24);
            m.set(0, op(m.nonlin(&S12906B_ODD0)));
            m.set(9, ep(m.nonlin(&S12906B_EVEN9)));
            m.set(10, ep(m.nonlin(&S12906B_EVEN10)));
        }
        "Sie36" => {
            m.set_lin(fc, 1, 18);
            m.set_lin(cn, 19, 16);
            m.set(0, op(m.nonlin(&[1, 3, 4, 6, 7, 9, 10, 12, 13, 15, 16, 18, 19, 21, 22, 24, 25, 27, 28, 30, 31, 33, 34])));
            m.set(35, ep(m.nonlin(&[1, 2, 4, 5, 7, 8, 10, 11, 13, 14, 16, 17, 19, 20, 22, 23, 25, 26, 28, 29, 31, 32, 34])));
        }
        "C15001" => {
            let oem = if oem == 0 { 900 } else { oem };
            m.set_lin(oem, 1, 10);
            m.set_lin(fc, 11, 8);
            m.set_lin(cn, 19, 16);
            m.set(0, ep(m.lin(1, 17)));
            m.set(35, op(m.lin(18, 17)));
        }
        "H10302" => {
            m.set_lin(cn, 1, 35);
            m.set(0, ep(m.lin(1, 18)));
            m.set(36, op(m.lin(18, 18)));
        }
        "P10004" => {
            m.set_lin(fc, 1, 13);
            m.set_lin(cn, 14, 18);
        }
        "H10304" => {
            m.set_lin(fc, 1, 16);
            m.set_lin(cn, 17, 19);
            m.set(0, ep(m.lin(1, 18)));
            m.set(36, op(m.lin(18, 18)));
        }
        "HGen37" => {
            m.set_lin(cn, 4, 32);
            m.set(36, 1);
            m.set(0, ep(m.nonlin(&[4, 8, 12, 16, 20, 24, 28, 32])));
            m.set(2, op(m.nonlin(&[6, 10, 14, 18, 22, 26, 30, 34])));
            m.set(3, ep(m.nonlin(&[7, 11, 15, 19, 23, 27, 31, 35])));
        }
        "MDI37" => {
            m.set_lin(fc, 3, 4);
            m.set_lin(cn, 7, 29);
            m.set(0, ep(m.lin(1, 18)));
            m.set(36, op(m.lin(18, 18)));
        }
        "BQT38" => {
            m.set_lin(fc, 24, 13);
            m.set_lin(cn, 1, 19);
            m.set_lin(il, 20, 4);
            m.set(0, ep(m.lin(1, 18)));
            m.set(37, op(m.lin(19, 18)));
        }
        "ISCS" => {
            m.set_lin(fc, 5, 10);
            m.set_lin(cn, 15, 22);
            m.set_lin(oem, 1, 4);
            m.set(0, ep(m.lin(1, 18)));
            m.set(37, op(m.lin(19, 18)));
        }
        "PW39" => {
            m.set_lin(fc, 1, 17);
            m.set_lin(cn, 18, 20);
            m.set(0, ep(m.lin(1, 18)));
            m.set(38, op(m.lin(19, 19)));
        }
        "P10001" => {
            m.set_lin(0xF, 0, 4);
            m.set_lin(fc, 4, 12);
            m.set_lin(cn, 16, 16);
            let x = m.lin(0, 8) ^ m.lin(8, 8) ^ m.lin(16, 8) ^ m.lin(24, 8);
            m.set_lin(x, 32, 8);
        }
        "Casi40" => m.set_lin(cn, 1, 38),
        "Verkada40" => {
            m.set_lin(fc, 1, 10);
            m.set_lin(cn, 11, 28);
            m.set(0, ep(m.lin(1, 10)));
            m.set(39, ep(m.lin(11, 28)));
        }
        "BC40" => {
            m.set_lin(oem, 0, 7);
            m.set_lin(fc, 7, 12);
            m.set_lin(cn, 19, 19);
            m.set(39, op(m.lin(19, 19)));
        }
        "H800002" => {
            m.set_lin(fc, 1, 14);
            m.set_lin(cn, 15, 30);
            let p = ep(((m.bot() >> 1) ^ (m.mid() & 0x1fff)) as u64);
            m.set(0, p);
            m.set(45, p ^ 1);
        }
        "C1k48s" => {
            m.or_bot(((cn & 0x007F_FFFF) << 1) as u32);
            m.or_bot(((fc & 0x0000_00FF) << 24) as u32);
            m.or_mid(((fc & 0x003F_FF00) >> 8) as u32);
            let x = (m.mid() & 0x0000_1B6D) ^ (m.bot() & 0xB6DB_6DB6);
            m.or_mid((ep(x as u64) << 14) as u32);
            let x = (m.mid() & 0x0000_36DB) ^ (m.bot() & 0x6DB6_DB6C);
            m.or_bot(op(x as u64) as u32);
            let x = (m.mid() & 0x0000_7FFF) ^ m.bot();
            m.or_mid((op(x as u64) << 15) as u32);
        }
        "Avig56" => {
            m.set_lin(fc, 1, 20);
            m.set_lin(cn, 21, 34);
            let e = step_parity(&m, 0, 28, true);
            m.set(0, (!e) as u64);
            let o = step_parity(&m, 28, 28, false);
            m.set(55, (!o) as u64);
        }
        "IR56" => {
            m.v = ((fc as u32 as u128) << 32) | (cn as u32 as u128);
        }
        "Optus34" => {
            m.set_lin(cn, 1, 16);
            m.set_lin(fc, 22, 11);
        }
        "SMP34" => {
            m.set_lin(fc, 1, 13);
            m.set_lin(il, 14, 3);
            m.set_lin(cn, 17, 16);
        }
        "BQT34" => {
            m.set_lin(fc, 1, 8);
            m.set_lin(cn, 9, 24);
            m.set(0, ep(m.lin(1, 16)));
            m.set(33, op(m.lin(17, 16)));
        }
        other => return Err(format!("{other}?")),
    }
    Ok(m)
}

/// `add_HID_header`: la cabecera y el bit de arranque que `lf hid clone -w`
/// y `wiegand encode --pre` añaden. Devuelve el valor completo.
pub fn with_header(m: &Msg) -> Option<u128> {
    let l = m.len as u32;
    if l > 84 || l == 0 {
        return None;
    }
    let mut v = m.v;
    if l == 48 {
        v |= 1u128 << l;
    } else if l >= 64 {
        v |= 0x09e0_0000u128 << 64;
        v |= 1u128 << l;
    } else if l > 37 {
        v |= 0x09e0_0000u128 << 64;
        v |= 1u128 << l;
    } else if l == 37 {
    } else {
        v |= 0x20u128 << 32;
        v |= 1u128 << l;
    }
    Some(v)
}

/// Hex de la credencial con cabecera, como `lf hid clone -r` / `wiegand encode --pre`.
pub fn header_hex(m: &Msg) -> Option<String> {
    with_header(m).map(|v| format!("{v:X}"))
}

/// Papel de cada bit del formato, deducido empaquetando valores de un solo bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Parity,
    Fc,
    Cn,
    Il,
    Oem,
    Fixed,
    Unused,
}

/// Distribución de los campos: por bit, su papel y su peso dentro del campo.
/// Se deduce del propio empaquetado: un bit es el bit `k` de un campo si sigue
/// el valor de ese bit con varios valores de prueba; el resto de bits que
/// cambian son paridades o sumas.
pub fn layout(f: &Format) -> Vec<(Role, u8)> {
    let base_card = Card { fc: if f.name == "S12906b" { 217 } else { 0 }, ..Default::default() };
    let Ok(base) = pack(f, &base_card) else { return vec![(Role::Unused, 0); f.bits as usize] };
    let mut roles = vec![(Role::Unused, 0u8); f.bits as usize];
    let fields: [(bool, u64, Role); 4] = [(f.fc && f.name != "S12906b", f.max_fc, Role::Fc), (f.cn, f.max_cn, Role::Cn), (f.il, f.max_il, Role::Il), (f.oem && f.name != "C15001", f.max_oem, Role::Oem)];
    let with = |role: Role, v: u64| {
        let mut c = base_card;
        match role {
            Role::Fc => c.fc = v,
            Role::Cn => c.cn = v,
            Role::Il => c.il = v,
            _ => c.oem = v,
        }
        pack(f, &c).ok()
    };
    for (has, max, role) in fields {
        if !has {
            continue;
        }
        // Valores de prueba: patrones fijos y pseudoaleatorios (una paridad no
        // puede coincidir por casualidad con un bit de datos en todos ellos).
        let mut tests: Vec<u64> = vec![max, 0x5555_5555_5555_5555 & max, 0xAAAA_AAAA_AAAA_AAAA & max, 0x3333_3333_3333_3333 & max, 0x0F0F_0F0F_0F0F_0F0F & max, 1];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..24 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            tests.push((x >> 7) & max);
        }
        for k in 0..64u8 {
            let bit = 1u64 << k;
            if bit > max {
                break;
            }
            let Some(m) = with(role, bit) else { continue };
            let diff = m.v ^ base.v;
            for p in 0..f.bits {
                let mask = 1u128 << (f.bits - 1 - p);
                if diff & mask == 0 || roles[p as usize].0 != Role::Unused && roles[p as usize].0 != Role::Parity {
                    continue;
                }
                let follows = m.get(p) == 1 && tests.iter().all(|v| with(role, *v).is_some_and(|t| t.get(p) == (v >> k) & 1) && with(role, v ^ bit).is_none_or(|t| t.get(p) == ((v ^ bit) >> k) & 1));
                roles[p as usize] = if follows { (role, k) } else { (Role::Parity, 0) };
            }
        }
    }
    if f.name == "C15001" {
        // OEM 0 se sustituye por 900 al empaquetar: posiciones fijas 1..=10.
        for i in 0..10u8 {
            roles[1 + i as usize] = (Role::Oem, 9 - i);
        }
    }
    for p in 0..f.bits {
        if roles[p as usize].0 == Role::Unused && base.get(p) == 1 {
            roles[p as usize] = (Role::Fixed, 0);
        }
    }
    roles
}

/// Decodifica un mensaje con un formato: lee los campos según la
/// distribución y comprueba la paridad reempaquetando.
pub fn unpack(f: &Format, m: &Msg) -> Option<(Card, bool)> {
    if m.len != f.bits {
        return None;
    }
    let lay = layout(f);
    let mut c = Card::default();
    for (p, (role, w)) in lay.iter().enumerate() {
        let b = m.get(p as u8) << w;
        match role {
            Role::Fc => c.fc |= b,
            Role::Cn => c.cn |= b,
            Role::Il => c.il |= b,
            Role::Oem => c.oem |= b,
            _ => {}
        }
    }
    if f.name == "S12906b" {
        c.fc = m.lin(1, 8);
    }
    if f.name == "H10320" {
        let mut cn = 0;
        for i in 0..8 {
            let d = m.lin(i * 4, 4);
            if d > 9 {
                return None;
            }
            cn = cn * 10 + d;
        }
        c.cn = cn;
    }
    let ok = pack(f, &c).map(|r| r.v == m.v).unwrap_or(false);
    Some((c, ok))
}

/// Todas las interpretaciones de un mensaje (formatos de su longitud), las de
/// paridad correcta primero.
pub fn decode_all(m: &Msg) -> Vec<(&'static Format, Card, bool)> {
    let mut v: Vec<_> = FORMATS.iter().filter(|f| f.bits == m.len).filter_map(|f| unpack(f, m).map(|(c, ok)| (f, c, ok))).collect();
    v.sort_by_key(|(f, _, ok)| (!ok, !f.parity));
    v
}

/// Mensaje desde el valor con cabecera de HID (`raw` de `lf hid reader`):
/// longitud según la cabecera (`get_length_from_header`).
pub fn from_header(raw: u128) -> Option<Msg> {
    let hdr = 0x09e0_0000u128 << 64;
    let (rest, len) = if raw & hdr == hdr {
        let rest = raw & !hdr;
        (rest, 127 - rest.leading_zeros())
    } else if raw >> 38 == 0 && raw & (1u128 << 37) != 0 {
        let rest = raw & ((1u128 << 37) - 1);
        (rest, 127u32.saturating_sub(rest.leading_zeros()))
    } else if raw >> 48 == 1 {
        (raw, 48)
    } else if raw >> 37 == 0 {
        (raw, 37)
    } else {
        return None;
    };
    if len == 0 || len > 84 {
        return None;
    }
    Some(Msg { v: rest & ((1u128 << len) - 1), len: len as u8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(name: &str, fc: u64, cn: u64) -> Msg {
        pack(find(name).unwrap(), &Card { fc, cn, ..Default::default() }).unwrap()
    }

    #[test]
    fn table_matches_client() {
        assert_eq!(FORMATS.len(), 43);
        assert!(FORMATS.iter().all(|f| pack(f, &Card { fc: if f.name == "S12906b" { 217 } else { 0 }, ..Default::default() }).is_ok()));
    }

    /// Vectores de `tools/pm3_tests.sh` (mismo commit).
    #[test]
    fn client_vectors() {
        // wiegand encode -w H10301 --fc 123 --cn 4567 → decode --raw 2006F623AE
        let m = enc("H10301", 123, 4567);
        assert_eq!(header_hex(&m).unwrap(), "2006F623AE");
        assert_eq!(enc("Verkada40", 50, 1001).hex(), "86400007D3");
        assert_eq!(enc("Verkada40", 50, 1004).hex(), "86400007D9");
        assert_eq!(enc("Verkada40", 81, 5008).hex(), "8A20002721");
        let ir = enc("IR56", 123, 123);
        assert_eq!(header_hex(&ir).unwrap(), "9E000000100007B0000007B");
        // AWID 26: "Wiegand: 3c00a73" (FC 224, CN 1337).
        assert_eq!(format!("{:x}", enc("H10301", 224, 1337).v), "3c00a73");
        // Pyramid 26: "Wiegand: 2f657ae" (FC 123, CN 11223).
        assert_eq!(format!("{:x}", enc("H10301", 123, 11223).v), "2f657ae");
        // HID demod: FC 118 CN 1603.
        let h = enc("H10301", 118, 1603);
        let back = from_header(with_header(&h).unwrap()).unwrap();
        assert_eq!(back, h);
    }

    #[test]
    fn unpack_roundtrip_all_formats() {
        for f in FORMATS {
            let c = Card {
                fc: if f.name == "S12906b" { 217 } else if f.fc { f.max_fc / 3 } else { 0 },
                cn: if f.cn { f.max_cn / 5 } else { 0 },
                il: if f.il { f.max_il / 2 } else { 0 },
                oem: if f.oem { f.max_oem / 2 } else { 0 },
            };
            let c = if f.name == "C15001" && c.oem == 0 { Card { oem: 900, ..c } } else { c };
            let m = pack(f, &c).unwrap();
            let (d, ok) = unpack(f, &m).unwrap();
            assert!(ok, "{} parity", f.name);
            // HPP32 coloca 29 bits de CN desde la posición 13 de 32: el cliente
            // pierde los bits que no caben; lo que cuenta es que reempaquetar coincida.
            assert_eq!(pack(f, &d).unwrap(), m, "{}", f.name);
            if f.name != "HPP32" {
                assert_eq!(d, c, "{}", f.name);
            }
            // Un bit cambiado rompe la paridad en los formatos que la tienen.
            if f.parity {
                let bad = Msg { v: m.v ^ 1, len: m.len };
                let r = unpack(f, &bad);
                assert!(r.is_none_or(|(d2, ok)| !ok || d2 != c), "{}", f.name);
            }
        }
    }

    #[test]
    fn layout_of_h10301() {
        let l = layout(find("H10301").unwrap());
        assert_eq!(l[0].0, Role::Parity);
        assert_eq!(l[25].0, Role::Parity);
        assert_eq!(l[1], (Role::Fc, 7));
        assert_eq!(l[8], (Role::Fc, 0));
        assert_eq!(l[9], (Role::Cn, 15));
        assert_eq!(l[24], (Role::Cn, 0));
        let d = decode_all(&enc("H10301", 118, 1603));
        assert_eq!(d[0].0.name, "H10301");
        assert_eq!((d[0].1.fc, d[0].1.cn, d[0].2), (118, 1603, true));
    }
}
