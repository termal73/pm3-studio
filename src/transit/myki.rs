//! myki (Melbourne, Victoria), MIFARE DESFire.
//!
//! Sigue el plugin de Flipper `applications/main/nfc/plugins/supported_cards/myki.c`
//! (commit 430e9978c6e744e58a19f50d28df90b85cf31612, GPL-3.0): aplicación
//! `00 11 F2`, fichero 0x0F; los primeros 8 bytes son dos `uint32` little
//! endian (`top` = 308425 y `bottom` de 8 cifras). El número es
//! `top·10⁹ + bottom·10` más el dígito de Luhn, en grupos 1-5-4-4-1.
//! Saldo y viajes están cifrados: ninguna de las fuentes públicas los lee.

use super::{DesApp, Kind, TransitView, le};
use crate::tr;

/// Bytes `00 11 F2` en el orden del cliente.
pub const AID: u32 = 0xF21100;
/// Otra aplicación de myki listada en `aid_desfire.json` (solo reconocimiento).
pub const AID_EXTRA: u32 = 0xF210F0;
const FILE: u8 = 0x0F;

/// Dígito de control de Luhn sobre el número sin su último dígito (como `myki_calculate_luhn`).
pub fn luhn(number: u64) -> u8 {
    let mut payload = number / 10;
    let mut sum = 0u64;
    let mut pos = 0;
    while payload > 0 {
        let mut d = payload % 10;
        if pos % 2 == 0 {
            d *= 2;
        }
        if d > 9 {
            d = d / 10 + d % 10;
        }
        sum += d;
        payload /= 10;
        pos += 1;
    }
    ((10 - sum % 10) % 10) as u8
}

/// Comprueba un número completo (con su dígito de control).
pub fn luhn_ok(number: u64) -> bool {
    luhn(number) as u64 == number % 10
}

pub fn card_number(file: &[u8]) -> Option<u64> {
    let top = le(file, 0, 4)?;
    let bottom = le(file, 4, 4)?;
    if top != 308_425 || !(10_000_000..100_000_000).contains(&bottom) {
        return None;
    }
    let n = top * 1_000_000_000 + bottom * 10;
    Some(n + luhn(n) as u64)
}

pub fn format(n: u64) -> String {
    let s = n.to_string();
    let mut out = Vec::new();
    let mut k = 0;
    for g in [1usize, 5, 4, 4, 1] {
        if let Some(p) = s.get(k..k + g) {
            out.push(p.to_string());
        }
        k += g;
    }
    out.join(" ")
}

pub fn decode(app: &DesApp) -> Option<TransitView> {
    let n = card_number(app.data(FILE)?)?;
    let mut v = TransitView::new(Kind::Myki, super::Currency::Aud, "tr-tz-melbourne");
    v.source_credits = vec![super::SRC_FLIPPER];
    v.serial = Some(format(n));
    v.info.push((
        tr!("tr-check-digit"),
        tr!(if luhn_ok(n) { "tr-valid" } else { "tr-invalid" }),
    ));
    v.notes.push(tr!("tr-encrypted-limit"));
    v.raw = app.raw();
    Some(v)
}

pub fn sample_file() -> Vec<u8> {
    let mut f = vec![0u8; 16];
    f[..4].copy_from_slice(&308_425u32.to_le_bytes());
    f[4..8].copy_from_slice(&12_345_678u32.to_le_bytes());
    f
}

pub fn sample_view() -> Option<TransitView> {
    let files = vec![super::DesFile {
        id: FILE,
        ftype: Some(0),
        data: sample_file(),
        ..Default::default()
    }];
    decode(&DesApp {
        aid: AID,
        files,
        failed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_and_check_digit() {
        let n = card_number(&sample_file()).unwrap();
        // 308425 123456780 + Luhn.
        assert_eq!(n / 10, 30_842_512_345_678);
        assert!(luhn_ok(n));
        assert!(!luhn_ok(n + 1 - if n % 10 == 9 { 10 } else { 0 }));
        assert_eq!(
            format(n).split(' ').map(str::len).collect::<Vec<_>>(),
            vec![1, 5, 4, 4, 1]
        );
        // Vector clásico de Luhn: 79927398713.
        assert!(luhn_ok(79_927_398_713));
        let mut bad = sample_file();
        bad[0] = 0;
        assert!(card_number(&bad).is_none());
        let v = sample_view().unwrap();
        assert!(v.balance.is_none());
        assert!(!v.notes.is_empty());
    }
}
