//! HSL (Helsinki) y Waltti (otras ciudades de Finlandia), MIFARE DESFire.
//!
//! Sigue Metrodroid `transit/hsl/HSLTransitData.kt`, `HSLArvo.kt`,
//! `HSLKausi.kt`, `HSLRefill.kt`, `HSLTransaction.kt` y `HSLLookup.kt`, y la
//! tabla `data/waltti/regions.csv` (commit b910c1806fd86aa545223baf1d21fc5afe68eee2,
//! GPL-3.0-or-later). Generaciones: HSL v1 (`0x1120EF`), HSL v2 (`0x1420EF`) y
//! Waltti (`0x10AB`). Ficheros: 8 (aplicación y serie), 2 (monedero), 4
//! (historial), 3 (valor, "arvo") y 1 (periodo, "kausi"). Fechas EN 1545 en
//! hora de Helsinki, importes en céntimos de euro.

use super::en1545::{self as e, F, Parsed, container, date, int, time_local};
use super::{DesApp, Kind, Mode, Pass, TransitView, Trip, bits, hex};
use crate::tr;

/// En el orden del cliente.
pub const AID_V1: u32 = 0xEF2011;
pub const AID_V2: u32 = 0xEF2014;
pub const AID_WALTTI: u32 = 0xAB1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gen {
    V1,
    V2,
    Waltti,
}

const AREAS: &[((u64, u64), &str)] = &[
    ((0, 1), "Helsinki"),
    ((0, 2), "Espoo"),
    ((0, 4), "Vantaa"),
    ((0, 5), "Seutu (HEL+ESP-VAN)"),
    ((0, 6), "Kirkkonummi-Siuntio"),
    ((0, 7), "Vihti"),
    ((0, 8), "Nurmijärvi"),
    ((0, 9), "Kerava-Sipoo-Tuusula"),
    ((0, 10), "Sipoo"),
    ((0, 14), "Lähiseutu 2"),
    ((0, 15), "Lähiseutu 3"),
    ((1, 1), "Bussi"),
    ((1, 2), "Bussi 2"),
    ((1, 3), "Bussi 3"),
    ((1, 4), "Bussi 4"),
    ((1, 5), "Raitiovaunu"),
    ((1, 6), "Metro"),
    ((1, 7), "Juna"),
    ((1, 8), "Lautta"),
    ((1, 9), "U-linja"),
];

const WALTTI_REGIONS: &[(u64, &str)] = &[
    (101, "Uudenmaan ELY-keskus"),
    (102, "Varsinais-Suomen ELY-keskus"),
    (105, "Pirkanmaan ELY-keskus"),
    (106, "Kaakkois-Suomen ELY-keskus"),
    (108, "Pohjois-Savon ELY-keskus"),
    (110, "Keski-Suomen ELY-keskus"),
    (111, "Etelä-Pohjanmaan ELY-keskus"),
    (113, "Pohjois-Pohjanmaan ELY-keskus"),
    (115, "Lapin ELY-keskus"),
    (151, "HSL"),
    (152, "Liikenteen turvallisuusvirasto, Trafi"),
    (181, "POSELY-IISALMI"),
    (182, "POSELY-KUOPIO"),
    (183, "POSELY-JOENSUU"),
    (184, "POSELY- MIKKELI"),
    (201, "Hyvinkää"),
    (203, "Hämeenlinna"),
    (205, "Imatra"),
    (207, "Joensuu"),
    (209, "Jyväskylä"),
    (211, "Kajaani"),
    (213, "Merilappi"),
    (215, "Kokkola"),
    (217, "Kotka"),
    (219, "Kouvola"),
    (221, "Kuopio"),
    (223, "Lahti"),
    (225, "Lappeenranta"),
    (227, "Mikkeli"),
    (229, "Oulu"),
    (231, "Pori"),
    (233, "Rauma"),
    (235, "Riihimäki"),
    (237, "Rovaniemi"),
    (239, "Salo"),
    (241, "Savonlinna"),
    (243, "Seinajoki"),
    (245, "Tampere"),
    (247, "Turku"),
    (249, "Vaasa"),
];

fn letter(i: u64) -> char {
    (b'A' + i as u8) as char
}

/// Zonas Waltti de validez: 0 nada, 1..10 una zona, 11.. pares (inicio, fin).
fn waltti_split(z: u64) -> Option<(u64, u64)> {
    if z == 0 {
        return None;
    }
    if z <= 10 {
        return Some((z, z));
    }
    let mut i = 11;
    for s in 1..=10 {
        for en in s + 1..=10 {
            if i == z {
                return Some((s, en));
            }
            i += 1;
        }
    }
    None
}

/// `HSLLookup.getArea`.
fn area(p: &Parsed, prefix: &str, validity: bool, region: Option<u64>) -> Option<String> {
    if p.int(&format!("{prefix}Area")).is_none()
        && let Some(zone) = p.int(&format!("{prefix}WalttiZone"))
    {
        let r = region.or(p.int(&format!("{prefix}WalttiRegion")))?;
        let rname = WALTTI_REGIONS
            .iter()
            .find(|x| x.0 == r)
            .map(|x| x.1.to_string())
            .unwrap_or_else(|| format!("0x{r:x}"));
        if zone == 0 {
            return None;
        }
        if !validity && zone <= 10 {
            return Some(format!("{rname}, {} {}", tr!("tr-zone"), letter(zone - 1)));
        }
        let (s, en) = waltti_split(zone)?;
        return Some(format!(
            "{rname}, {} {}-{}",
            tr!("tr-zones"),
            letter(s - 1),
            letter(en - 1)
        ));
    }
    let ty = p.int(&format!("{prefix}AreaType"))?;
    let val = p.int(&format!("{prefix}Area"))?;
    if ty <= 1 && val == 0 {
        return None;
    }
    if ty == 2 {
        let to = val & 7;
        if validity {
            let from = val >> 3;
            let z: String = (from..=to).map(letter).collect();
            return Some(format!(
                "{} {z}",
                tr!(if z.len() == 1 { "tr-zone" } else { "tr-zones" })
            ));
        }
        return Some(format!("{} {}", tr!("tr-zone"), letter(to)));
    }
    Some(
        AREAS
            .iter()
            .find(|x| x.0 == (ty, val))
            .map(|x| x.1.to_string())
            .unwrap_or_else(|| format!("{ty}/{val}")),
    )
}

fn embed_fields(g: Gen, arvo: bool) -> F {
    let mut v = vec![
        date("Event"),
        time_local("Event"),
        int("EventVehicleId", 14),
    ];
    match (g, arvo) {
        (Gen::V1, _) => v.extend([
            int("BoardingLocationNumberType", 2),
            int("BoardingLocationNumber", 14),
            int("BoardingDirection", 1),
            int("EventBoardingArea", 4),
            int("Reserved", 4),
        ]),
        (Gen::V2, _) => v.extend([
            int("BoardingLocationNumberType", 2),
            int("BoardingLocationNumber", 14),
            int("BoardingDirection", 1),
            int("EventBoardingAreaType", 2),
            int("EventBoardingArea", 6),
        ]),
        (Gen::Waltti, true) => v.extend([
            int("BoardingDirection", 1),
            int("EventBoardingWalttiZone", 4),
        ]),
        (Gen::Waltti, false) => v.extend([
            int("EventBoardingWalttiRegion", 8),
            int("BoardingDirection", 1),
            int("EventBoardingWalttiZone", 4),
        ]),
    }
    container(v)
}

fn location_mode(n: Option<u64>) -> Mode {
    match n {
        None => Mode::Bus,
        Some(1300) => Mode::Metro,
        Some(1019) => Mode::Ferry,
        Some(1000..=1010) => Mode::Tram,
        Some(3000..=3999) => Mode::Train,
        _ => Mode::Bus,
    }
}

fn embed_trip(data: &[u8], off: usize, g: Gen, arvo: bool, region: Option<u64>) -> Option<Trip> {
    let mut p = Parsed::default();
    e::parse_into(data, off, &embed_fields(g, arvo), "", &mut p);
    let when = p.stamp("Event")?;
    let loc = p.int("BoardingLocationNumber");
    let mut t = Trip::new(location_mode(loc), data);
    t.when = Some(when);
    t.what = Some(tr!("tr-boarding"));
    t.route = loc.map(|l| (l % 1000).to_string());
    t.vehicle = p.int_nz("EventVehicleId").map(|v| v.to_string());
    t.from = area(&p, "EventBoarding", false, region);
    Some(t)
}

fn arvo_fields(g: Gen) -> F {
    match g {
        Gen::V1 => container(vec![
            int("ProductCode", 14),
            int("Child", 1),
            int("LanguageCode", 2),
            int("ContractPeriodUnits", 2),
            int("ContractPeriod", 8),
            int("ContractAreaType", 1),
            int("ContractArea", 4),
            date("ContractSale"),
            int("ContractSaleHour", 5),
            int("SaleDeviceType", 3),
            int("ContractSaleDevice", 14),
            int("ContractPriceAmount", 14),
            int("ContractPassengerTotal", 5),
            int("SaleStatus", 1),
            date("ContractStart"),
            time_local("ContractStart"),
            date("ContractEnd"),
            time_local("ContractEnd"),
            int("ReservedA", 5),
            int("ValidityStatus", 1),
        ]),
        Gen::V2 => container(vec![
            int("ProductCodeType", 1),
            int("ProductCode", 14),
            int("ProductCodeGroup", 14),
            int("CustomerProfile", 5),
            int("CustomerProfileGroup", 5),
            int("LanguageCode", 2),
            int("ContractPeriodUnits", 2),
            int("ContractPeriod", 8),
            int("ValidityLengthTypeGroup", 2),
            int("ValidityLengthGroup", 8),
            int("ContractAreaType", 2),
            int("ContractArea", 6),
            date("ContractSale"),
            int("ContractSaleHour", 5),
            int("SaleDeviceType", 3),
            int("SaleDeviceNumber", 14),
            int("ContractPriceAmount", 14),
            int("TicketFareGroup", 14),
            int("ContractPassengerTotal", 6),
            int("ExtraZone", 1),
            int("PeriodPassValidityArea", 6),
            int("ExtensionProductCode", 14),
            int("Extension1ValidityArea", 6),
            int("Extension1Fare", 14),
            int("Extension2ValidityArea", 6),
            int("Extension2Fare", 14),
            int("SaleStatus", 1),
            int("ReservedA", 4),
            date("ContractStart"),
            time_local("ContractStart"),
            date("ContractEnd"),
            time_local("ContractEnd"),
            int("ValidityEndDateGroup", 14),
            int("ValidityEndTimeGroup", 11),
            int("ReservedB", 5),
            int("ValidityStatus", 1),
        ]),
        Gen::Waltti => container(vec![
            int("ContractWalttiRegion", 8),
            int("ProductCode", 14),
            int("CustomerProfile", 5),
            int("CustomerProfileGroup", 5),
            int("LanguageCode", 2),
            int("ContractPeriodUnits", 2),
            int("ContractPeriod", 8),
            int("ContractWalttiZone", 6),
            date("ContractSale"),
            int("ContractSaleHour", 5),
            int("SaleDeviceType", 3),
            int("ContractSaleDevice", 14),
            int("ContractPriceAmount", 14),
            int("ContractPassengerTotal", 6),
            int("SaleStatus", 1),
            int("ContractUnknownA", 5),
            date("ContractStart"),
            time_local("ContractStart"),
            date("ContractEnd"),
            time_local("ContractEnd"),
            int("ReservedA", 5),
            int("ValidityStatus", 1),
        ]),
    }
}

fn period_text(units: Option<u64>, period: Option<u64>) -> Option<String> {
    let p = period?;
    Some(match units? {
        0 => tr!("tr-minutes", n = p as i64),
        1 => tr!("tr-hours", n = p as i64),
        2 => tr!("tr-days24", n = p as i64),
        _ => tr!("tr-days", n = p as i64),
    })
}

fn arvo(data: &[u8], g: Gen) -> Option<(Pass, Option<Trip>)> {
    if data.iter().all(|b| *b == 0) {
        return None;
    }
    let p = e::parse(data, &arvo_fields(g));
    let region = p.int("ContractWalttiRegion");
    let zone = area(&p, "Contract", true, region);
    let mut detail = Vec::new();
    if let Some(s) = period_text(p.int("ContractPeriodUnits"), p.int("ContractPeriod")) {
        detail.push((tr!("tr-duration"), s));
    }
    let profile = match p.int("CustomerProfile") {
        Some(1) => tr!("tr-adult"),
        Some(n) => tr!("tr-profile-n", n = n as i64),
        None => tr!(if p.int("Child") == Some(1) {
            "tr-child"
        } else {
            "tr-adult"
        }),
    };
    detail.push((tr!("tr-profile"), profile));
    if let Some(s) = p.stamp("ContractSale") {
        detail.push((tr!("tr-sold-on"), s.text()));
    }
    if let Some(n) = p.int_nz("ContractPassengerTotal") {
        detail.push((tr!("tr-passengers"), n.to_string()));
    }
    let pass = Pass {
        name: tr!("tr-hsl-arvo"),
        from: p.stamp("ContractStart"),
        to: p.stamp("ContractEnd"),
        zones: zone,
        price: p.int("ContractPriceAmount").map(|v| v as i64),
        detail,
        raw: hex(data),
    };
    let off = match g {
        Gen::V1 => 144,
        Gen::V2 => 286,
        Gen::Waltti => 168,
    };
    Some((pass, embed_trip(data, off, g, true, region)))
}

fn kausi(data: &[u8], g: Gen) -> (Vec<Pass>, Option<Trip>) {
    if data.iter().all(|b| *b == 0) {
        return (Vec::new(), None);
    }
    let (slots, load_off, embed_off): (&[(usize, usize)], usize, usize) = match g {
        Gen::V1 => (&[(0, 6), (6, 6)], 96, 192),
        Gen::V2 => (&[(0, 7), (7, 7)], 112, 208),
        Gen::Waltti => (&[(0, 10), (10, 10)], 160, 280),
    };
    let product = match g {
        Gen::V1 => container(vec![
            int("ProductCode1", 14),
            int("ContractAreaType", 1),
            int("ContractArea", 4),
            date("ContractStart"),
            date("ContractEnd"),
            int("Reserved", 1),
        ]),
        Gen::V2 => container(vec![
            int("ProductCodeType1", 1),
            int("ProductCode1", 14),
            int("ContractAreaType", 2),
            int("ContractArea", 6),
            date("ContractStart"),
            date("ContractEnd"),
            int("Reserved", 5),
        ]),
        Gen::Waltti => container(vec![
            int("ContractWalttiRegion", 8),
            int("ProductCodeType1", 4),
            int("ProductCode1", 14),
            int("Invoicable", 1),
            int("ContractWalttiZone", 6),
            date("ContractStart"),
            date("ContractEnd"),
            int("Reserved", 1),
        ]),
    };
    let load = match g {
        Gen::V1 => container(vec![
            int("ProductCode", 14),
            date("ContractSale"),
            time_local("ContractSale"),
            int("ContractPeriodDays", 9),
            int("ContractPriceAmount", 20),
            int("LoadingOrganisationID", 14),
            int("ContractSaleDevice", 14),
        ]),
        Gen::V2 => container(vec![
            int("ProductCodeType", 1),
            int("ProductCode", 14),
            date("ContractSale"),
            time_local("ContractSale"),
            int("ContractPeriodDays", 9),
            int("ContractPriceAmount", 20),
            int("LoadingOrganisationID", 14),
            int("ContractSaleDevice", 13),
        ]),
        Gen::Waltti => container(vec![
            int("ProductCode", 14),
            date("ContractSale"),
            time_local("ContractSale"),
            int("ContractPeriodDays", 9),
            int("ContractPriceAmount", 20),
            int("LoadingOrganisationID", 14),
            int("ContractSaleDevice", 13),
            int("LoadedPass", 1),
        ]),
    };
    let mut lp = Parsed::default();
    e::parse_into(data, load_off, &load, "", &mut lp);
    let embed = embed_trip(data, embed_off, g, false, None);
    let mk = |p: &Parsed, raw: &[u8]| {
        let mut detail = Vec::new();
        if let Some(d) = lp.int_nz("ContractPeriodDays") {
            detail.push((tr!("tr-duration"), tr!("tr-days", n = d as i64)));
        }
        if let Some(s) = lp.stamp("ContractSale") {
            detail.push((tr!("tr-sold-on"), s.text()));
        }
        Pass {
            name: tr!("tr-hsl-kausi"),
            from: p.stamp("ContractStart"),
            to: p.stamp("ContractEnd"),
            zones: area(p, "Contract", true, None),
            price: lp.int("ContractPriceAmount").map(|v| v as i64),
            detail,
            raw: hex(raw),
        }
    };
    let mut passes = Vec::new();
    for (o, l) in slots {
        let Some(slot) = data.get(*o..o + l) else {
            continue;
        };
        if slot.iter().all(|b| *b == 0) {
            continue;
        }
        let p = e::parse(slot, &product);
        if g == Gen::Waltti
            && p.int("ContractStartDate") == Some(999)
            && p.int("ContractEndDate") == Some(0)
        {
            continue;
        }
        passes.push(mk(&p, slot));
    }
    if passes.is_empty() && !(g == Gen::Waltti && lp.int("ContractPeriodDays") == Some(511)) {
        passes.push(mk(&lp, data));
    }
    (passes, embed)
}

fn log_trip(r: &[u8], g: Gen) -> Option<Trip> {
    if r.iter().all(|b| *b == 0) {
        return None;
    }
    let (pc, rv) = if g == Gen::V2 { (6, 71) } else { (5, 70) };
    let f = container(vec![
        int("IsArvo", 1),
        date("Event"),
        time_local("Event"),
        date("TransferEnd"),
        time_local("TransferEnd"),
        int("EventPriceAmount", 14),
        int("EventPassengerCount", pc),
        int("RemainingValue", 20),
    ]);
    let p = e::parse(r, &f);
    let _ = rv;
    let mut t = Trip::new(Mode::Bus, r);
    t.when = p.stamp("Event");
    t.fare = p.int("EventPriceAmount").map(|v| v as i64);
    t.balance_after = p.int("RemainingValue").map(|v| v as i64);
    if p.int("IsArvo") == Some(1) {
        let mins = match (
            p.int("EventDate"),
            p.int("EventTimeLocal"),
            p.int("TransferEndDate"),
            p.int("TransferEndTimeLocal"),
        ) {
            (Some(d1), Some(t1), Some(d2), Some(t2)) => {
                (d2 * 1440 + t2).saturating_sub(d1 * 1440 + t1)
            }
            _ => 0,
        };
        t.what = Some(tr!("tr-hsl-value-ticket", n = mins as i64));
    }
    Some(t)
}

pub fn decode(app: &DesApp) -> Option<TransitView> {
    let g = match app.aid {
        AID_V1 => Gen::V1,
        AID_V2 => Gen::V2,
        AID_WALTTI => Gen::Waltti,
        _ => return None,
    };
    let info = app.data(8)?;
    let mut v = TransitView::new(
        if g == Gen::Waltti {
            Kind::Waltti
        } else {
            Kind::Hsl
        },
        super::Currency::Eur,
        "tr-tz-helsinki",
    );
    v.source_credits = vec![super::SRC_METRODROID];
    v.approximate = true;
    let h = hex(info);
    if let Some(s) = h.get(2..20) {
        v.serial = Some(format!(
            "{} {} {} {}",
            &s[..6],
            &s[6..10],
            &s[10..14],
            &s[14..]
        ));
    }
    v.info.push((
        tr!("tr-generation"),
        match g {
            Gen::V1 => "HSL v1".into(),
            Gen::V2 => "HSL v2".into(),
            Gen::Waltti => "Waltti".into(),
        },
    ));
    if let (Some(a), Some(k)) = (bits(info, 0, 4), bits(info, 4, 4)) {
        v.info.push((tr!("tr-app-version"), format!("{a} / {k}")));
    }
    if let Some(purse) = app.data(2) {
        v.balance = bits(purse, 0, 20).map(|b| b as i64);
        let rf = container(vec![
            int("CurrentValue", 20),
            date("Event"),
            time_local("Event"),
            int("EventPriceAmount", 20),
            int("LoadingOrganisationID", 14),
            int("EventDeviceId", 14),
        ]);
        let p = e::parse(purse, &rf);
        if p.int_nz("EventDate").is_some() {
            let mut t = Trip::new(Mode::TicketMachine, purse);
            t.when = p.stamp("Event");
            t.what = Some(tr!("tr-topup"));
            t.fare = p.int("EventPriceAmount").map(|a| -(a as i64));
            v.trips.push(t);
        }
    }
    let mut embeds = Vec::new();
    if let Some(d) = app.data(3)
        && let Some((pass, emb)) = arvo(d, g)
    {
        v.passes.push(pass);
        embeds.extend(emb);
    }
    if let Some(d) = app.data(1) {
        let (passes, emb) = kausi(d, g);
        v.passes.extend(passes);
        embeds.extend(emb);
    }
    let size = app
        .file(4)
        .and_then(|f| f.records.first().map(|r| r.len()))
        .unwrap_or(16);
    let mut log: Vec<Trip> = app
        .records(4, size)
        .iter()
        .filter_map(|r| log_trip(r, g))
        .collect();
    // Una validación incrustada con la misma hora que un registro del historial se fusiona.
    for em in embeds {
        if let Some(t) = log.iter_mut().find(|t| t.when == em.when) {
            t.mode = em.mode;
            t.route = em.route.or(t.route.take());
            t.vehicle = em.vehicle.or(t.vehicle.take());
            t.from = em.from.or(t.from.take());
        } else {
            log.push(em);
        }
    }
    v.trips.extend(log);
    v.trips.sort_by_key(|t| std::cmp::Reverse(t.when));
    v.raw = app.raw();
    Some(v)
}

/// Aplicación HSL v2 sintética.
pub fn sample_app() -> DesApp {
    let mut info = vec![0u8; 11];
    info[0] = 0x21;
    info[1..10].copy_from_slice(&[0x92, 0x46, 0x21, 0x00, 0x12, 0x34, 0x56, 0x78, 0x90]);
    let mut w = e::BitWriter::default();
    w.put(1550, 20)
        .put(10_000, 14)
        .put(9 * 60, 11)
        .put(2000, 20)
        .put(1, 14)
        .put(7, 14);
    let purse = w.bytes(16);
    let mut a = e::BitWriter::default();
    // Arvo v2: tipo 0, producto, grupo, perfil 1, … zona AB (tipo 2, valor 0b000_001).
    a.put(0, 1)
        .put(1, 14)
        .put(0, 14)
        .put(1, 5)
        .put(0, 5)
        .put(0, 2)
        .put(0, 2)
        .put(80, 8)
        .put(0, 2)
        .put(0, 8)
        .put(2, 2)
        .put(0b000_001, 6);
    a.put(10_001, 14)
        .put(7, 5)
        .put(0, 3)
        .put(0, 14)
        .put(320, 14)
        .put(0, 14)
        .put(1, 6)
        .put(0, 1)
        .put(0, 6)
        .put(0, 14)
        .put(0, 6)
        .put(0, 14)
        .put(0, 6)
        .put(0, 14);
    a.put(0, 1)
        .put(0, 4)
        .put(10_001, 14)
        .put(7 * 60 + 5, 11)
        .put(10_001, 14)
        .put(8 * 60 + 25, 11)
        .put(0, 14)
        .put(0, 11)
        .put(0, 5)
        .put(1, 1);
    // Validación incrustada a partir del bit 286: metro (1300).
    a.put(10_001, 14)
        .put(7 * 60 + 10, 11)
        .put(123, 14)
        .put(1, 2)
        .put(1300, 14)
        .put(0, 1)
        .put(2, 2)
        .put(0b000_001, 6);
    let arvo = a.bytes(48);
    let mut l = e::BitWriter::default();
    l.put(1, 1)
        .put(10_001, 14)
        .put(7 * 60 + 10, 11)
        .put(10_001, 14)
        .put(8 * 60 + 30, 11)
        .put(320, 14)
        .put(1, 6)
        .put(1230, 20);
    let log = l.bytes(12);
    let f = |id, ftype, data: Vec<u8>, records: Vec<Vec<u8>>| super::DesFile {
        id,
        ftype: Some(ftype),
        data,
        records,
        ..Default::default()
    };
    DesApp {
        aid: AID_V2,
        files: vec![
            f(8, 0, info, vec![]),
            f(2, 1, purse, vec![]),
            f(3, 0, arvo, vec![]),
            f(4, 4, vec![], vec![log]),
        ],
        failed: false,
    }
}

pub fn sample_view() -> Option<TransitView> {
    decode(&sample_app())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_v2() {
        let v = sample_view().unwrap();
        assert_eq!(v.kind, Kind::Hsl);
        assert_eq!(v.serial.as_deref(), Some("924621 0012 3456 7890"));
        assert_eq!(v.balance, Some(1550));
        assert_eq!(v.passes.len(), 1);
        let p = &v.passes[0];
        assert_eq!(p.price, Some(320));
        assert_eq!(p.from.unwrap().text(), "2024-05-20 07:05");
        assert!(p.zones.as_deref().unwrap().ends_with("AB"));
        // El registro del historial y la validación incrustada se fusionan.
        let metro = v.trips.iter().find(|t| t.mode == Mode::Metro).unwrap();
        assert_eq!(metro.fare, Some(320));
        assert_eq!(metro.route.as_deref(), Some("300"));
        assert!(metro.what.is_some());
        assert!(v.trips.iter().any(|t| t.fare == Some(-2000)));
    }

    #[test]
    fn waltti_zones() {
        assert_eq!(waltti_split(3), Some((3, 3)));
        assert_eq!(waltti_split(11), Some((1, 2)));
        assert_eq!(waltti_split(19), Some((1, 10)));
        assert_eq!(waltti_split(20), Some((2, 3)));
        assert_eq!(waltti_split(55), Some((9, 10)));
        assert_eq!(waltti_split(56), None);
        assert_eq!(location_mode(Some(1005)), Mode::Tram);
        assert_eq!(location_mode(Some(3100)), Mode::Train);
    }
}
