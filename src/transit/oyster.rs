//! Oyster (Transport for London). Solo reconocimiento: el AID `4F5931` aparece
//! en `client/resources/aid_desfire.json` del cliente RRG (da509461b) como
//! "Oyster Card (LCY)". Los datos están protegidos con las claves de TfL y no
//! se decodifican. Las Oyster antiguas (MIFARE Classic 1K) tienen un formato
//! no documentado: no se inventa ninguna interpretación.

use super::{Kind, TransitView};
use crate::tr;

/// AID públicos de Oyster en la tabla del cliente.
pub const AIDS: &[u32] = &[0x4F5931];

/// Vista de una Oyster DESFire: solo información pública y los límites.
pub fn view(aids: &[u32]) -> TransitView {
    let mut v = TransitView::new(Kind::Oyster, super::Currency::Gbp, "tr-tz-london");
    v.source_credits = vec![super::SRC_RRG];
    v.info.push((
        tr!("tr-aids"),
        aids.iter()
            .map(|a| format!("{a:06X}"))
            .collect::<Vec<_>>()
            .join(", "),
    ));
    v.notes.push(tr!("tr-oyster-limit"));
    v.notes.push(tr!("tr-oyster-account"));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oyster_has_no_balance() {
        let v = view(&[0x4F5931]);
        assert!(v.balance.is_none() && v.trips.is_empty());
        assert_eq!(v.notes.len(), 2);
    }
}
