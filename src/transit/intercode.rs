//! Estructuras EN 1545 de las redes Calypso: Intercode (Francia), MOBIB
//! (Bruselas) y Lisboa Viva. Interpretación aproximada: los campos siguen los
//! módulos de Metrodroid `transit/intercode/*.kt`, `transit/mobib/*.kt` y
//! `transit/lisboaviva/*.kt` (commit b910c1806fd86aa545223baf1d21fc5afe68eee2,
//! GPL-3.0-or-later). Las estaciones se muestran con su código en bruto: no se
//! incluye ninguna base de estaciones.

use super::en1545::{
    self as e, F, Parsed, bitmap, container, date, date_bcd, date_time_local, hexf, int, repeat,
    string, time_local,
};
use super::{Mode, Pass, Stamp, Trip, hex};
use crate::tr;

pub const NETWORK_NAVIGO: u64 = 0x250901;
pub const MOBIB_NETWORK: u64 = 0x56001;
pub const COUNTRY_PORTUGAL: u64 = 0x131;

/// Redes Intercode conocidas (`IntercodeTransitData.NETWORKS`).
pub const NETWORKS: &[(u64, &str, &str)] = &[
    (0x250000, "Pass Pass", "Hauts-de-France"),
    (0x250064, "TaM", "Montpellier"),
    (0x250502, "OùRA", "Grenoble"),
    (0x250901, "Navigo", "Paris"),
    (0x250908, "KorriGo", "Bretagne"),
    (0x250916, "Pastel", "Toulouse"),
    (0x250920, "Envibus", "Sophia Antipolis"),
    (0x250921, "TransGironde", "Gironde"),
];

/// Abonos de Navigo (`IntercodeLookupNavigo`); los nombres se dejan en francés.
const NAVIGO_TARIFFS: &[(u64, &str)] = &[
    (0, "Forfait mois"),
    (1, "Forfait semaine"),
    (2, "Forfait annuel"),
    (3, "Forfait jour"),
    (4096, "Forfait Liberté"),
    (5, "Forfait Imagine R étudiant"),
    (16384, "Forfait mois 75"),
    (16385, "Forfait semaine 75"),
    (20480, "Ticket t+"),
    (20488, "Métro-train-RER"),
    (32771, "Forfait solidarité gratuité"),
];

pub fn network_name(net: u64) -> String {
    NETWORKS
        .iter()
        .find(|n| n.0 == net)
        .map(|n| format!("{} ({})", n.1, n.2))
        .unwrap_or_else(|| {
            if net >> 12 == 0x250 {
                format!("Intercode-France-{:X}", net & 0xFFF)
            } else {
                format!("Intercode-{net:X}")
            }
        })
}

pub fn is_intercode(net: u64) -> bool {
    NETWORKS.iter().any(|n| n.0 == net) || net >> 12 == 0x250
}

fn env_holder() -> F {
    let env = container(vec![
        int("EnvVersionNumber", 6),
        bitmap(vec![
            int("EnvNetworkId", 24),
            int("EnvApplicationIssuerId", 8),
            date("EnvApplicationValidityEnd"),
            int("EnvPayMethod", 11),
            int("EnvAuthenticator", 16),
            int("EnvSelectList", 32),
            container(vec![int("EnvCardStatus", 1), int("EnvExtra", 0)]),
        ]),
    ]);
    let holder = bitmap(vec![
        bitmap(vec![
            string("HolderSurname", 85),
            string("HolderForename", 85),
        ]),
        bitmap(vec![
            date_bcd("HolderBirth"),
            string("HolderBirthPlace", 115),
        ]),
        string("HolderBirthName", 85),
        int("HolderIdNumber", 32),
        int("HolderCountryAlpha", 24),
        int("HolderCompany", 32),
        repeat(
            2,
            bitmap(vec![
                int("HolderProfileNetworkId", 24),
                int("HolderProfileNumber", 8),
                date("HolderProfile"),
            ]),
        ),
        bitmap(vec![
            int("HolderDataCardStatus", 4),
            int("HolderDataTeleReglement", 4),
            int("HolderDataResidence", 17),
            int("HolderDataCommercialID", 6),
            int("HolderDataWorkPlace", 17),
            int("HolderDataStudyPlace", 17),
            int("HolderDataSaleDevice", 16),
            int("HolderDataAuthenticator", 16),
            date("HolderDataProfileStart1"),
            date("HolderDataProfileStart2"),
            date("HolderDataProfileStart3"),
            date("HolderDataProfileStart4"),
        ]),
    ]);
    container(vec![env, holder])
}

fn contract_list() -> F {
    repeat(
        4,
        bitmap(vec![
            int("ContractsNetworkId", 24),
            int("ContractsTariff", 16),
            int("ContractsPointer", 5),
        ]),
    )
}

fn sub_ff() -> F {
    bitmap(vec![
        int("ContractNetworkId", 24),
        int("ContractProvider", 8),
        int("ContractTariff", 16),
        int("ContractSerialNumber", 32),
        bitmap(vec![
            int("ContractCustomerProfile", 6),
            int("ContractCustomerNumber", 32),
        ]),
        bitmap(vec![
            int("ContractPassengerClass", 8),
            int("ContractPassengerTotal", 8),
        ]),
        int("ContractVehiculeClassAllowed", 6),
        int("ContractPaymentPointer", 32),
        int("ContractPayMethod", 11),
        int("ContractServices", 16),
        int("ContractPriceAmount", 16),
        int("ContractPriceUnit", 16),
        bitmap(vec![
            time_local("ContractRestrictStart"),
            time_local("ContractRestrictEnd"),
            int("ContractRestrictDay", 8),
            int("ContractRestrictTimeCode", 8),
            int("ContractRestrictCode", 8),
            int("ContractRestrictProduct", 16),
            int("ContractRestrictLocation", 16),
        ]),
        bitmap(vec![
            date("ContractStart"),
            time_local("ContractStart"),
            date("ContractEnd"),
            time_local("ContractEnd"),
            int("ContractDuration", 8),
            date("ContractLimit"),
            int("ContractZones", 8),
            int("ContractJourneys", 16),
            int("ContractPeriodJourneys", 16),
        ]),
        bitmap(vec![
            int("ContractOrigin1", 16),
            int("ContractDestination1", 16),
            int("ContractRouteNumbers", 16),
            int("ContractRouteVariants", 8),
            int("ContractRun", 16),
            int("ContractVia1", 16),
            int("ContractDistance", 16),
            int("ContractInterchange", 8),
        ]),
        bitmap(vec![
            date("ContractSale"),
            time_local("ContractSale"),
            int("ContractSaleAgent", 8),
            int("ContractSaleDevice", 16),
        ]),
        int("ContractStatus", 8),
        int("ContractLoyaltyPoints", 16),
        int("ContractAuthenticator", 16),
        int("ContractExtra", 0),
    ])
}

fn common_extra(with_46: bool) -> F {
    let mut v = vec![
        container(vec![
            int("ContractOrigin1", 16),
            int("ContractVia1", 16),
            int("ContractDestination1", 16),
        ]),
        container(vec![
            int("ContractOrigin2", 16),
            int("ContractDestination2", 16),
        ]),
        int("ContractZones", 16),
        container(vec![
            date("ContractSale"),
            int("ContractSaleDevice", 16),
            int("ContractSaleAgent", 8),
        ]),
        container(vec![
            int("ContractPayMethod", 11),
            int("ContractPriceAmount", 16),
            int("ContractReceiptDelivered", 1),
        ]),
        int("ContractPassengerTotal", 6),
        container(vec![
            int("ContractEndPeriod", 14),
            int("ContractSoldPeriod", 6),
        ]),
        container(vec![int("ContractSold", 8), int("ContractDebitSold", 5)]),
        int("ContractVehiculeClassAllowed", 4),
        int("LinkedContract", 5),
    ];
    if with_46 {
        v.extend([
            time_local("ContractStart"),
            time_local("ContractEnd"),
            date("ContractDataEndInhibition"),
            date("ContractDataValidityLimit"),
            int("ContractDataGeoLine", 28),
            int("ContractJourneys", 16),
            int("ContractDataSaleSecureDevice", 32),
        ]);
    }
    bitmap(v)
}

fn sub_common(extra: F) -> F {
    bitmap(vec![
        int("ContractProvider", 8),
        int("ContractTariff", 16),
        int("ContractSerialNumber", 32),
        int("ContractPassengerClass", 8),
        bitmap(vec![date("ContractStart"), date("ContractEnd")]),
        int("ContractStatus", 8),
        extra,
    ])
}

fn sub_fields(ty: u64) -> F {
    match ty {
        0xFF => sub_ff(),
        0x20 => sub_common(common_extra(false)),
        0x46 => sub_common(common_extra(true)),
        _ => sub_common(int("ContractData", 0)),
    }
}

fn event_fields() -> F {
    container(vec![
        date("Event"),
        time_local("Event"),
        bitmap(vec![
            int("EventDisplayData", 8),
            int("EventNetworkId", 24),
            int("EventCode", 8),
            int("EventResult", 8),
            int("EventServiceProvider", 8),
            int("EventNotOkCounter", 8),
            int("EventSerialNumber", 24),
            int("EventDestination", 16),
            int("EventLocationId", 16),
            int("EventLocationGate", 8),
            int("EventDevice", 16),
            int("EventRouteNumber", 16),
            int("EventRouteVariant", 8),
            int("EventJourneyRun", 16),
            int("EventVehicleId", 16),
            int("EventVehiculeClass", 8),
            int("EventLocationType", 5),
            string("EventEmployee", 240),
            int("EventLocationReference", 16),
            int("EventJourneyInterchanges", 8),
            int("EventPeriodJourneys", 16),
            int("EventTotalJourneys", 16),
            int("EventJourneyDistance", 16),
            int("EventPriceAmount", 16),
            int("EventPriceUnit", 16),
            int("EventContractPointer", 5),
            int("EventAuthenticator", 16),
            bitmap(vec![
                date("EventFirstStamp"),
                time_local("EventFirstStamp"),
                int("EventDataSimulation", 1),
                int("EventDataTrip", 2),
                int("EventDataRouteDirection", 2),
            ]),
        ]),
    ])
}

/// Medio según `EventCode` (nibble alto) y tipo de evento (nibble bajo), `En1545Transaction`.
pub fn event_mode(code: u64) -> Mode {
    if code & 0xF == 13 {
        return Mode::TicketMachine;
    }
    match code >> 4 {
        1 | 2 => Mode::Bus,
        3 => Mode::Metro,
        4 => Mode::Tram,
        5 => Mode::Train,
        6 => Mode::Ferry,
        0 => Mode::Unknown,
        11 => Mode::TicketMachine,
        _ => Mode::Other,
    }
}

pub fn event_kind(code: u64) -> String {
    tr!(match code & 0xF {
        1 => "tr-tap-on",
        2 => "tr-tap-off",
        6 => "tr-transfer-on",
        7 => "tr-transfer-off",
        9 => "tr-cancelled",
        13 => "tr-topup",
        _ => "tr-event",
    })
}

/// Entrada común a los decodificadores: registros por fichero (LID).
pub struct Files<'a> {
    pub get: &'a dyn Fn(u16) -> Vec<Vec<u8>>,
}

fn nonzero(r: &[u8]) -> bool {
    r.iter().any(|b| *b != 0)
}

/// Contador asociado a un contrato (1..4): 2069 o 202A..202D.
fn counter(f: &Files, n: usize) -> Option<u64> {
    if !(1..=4).contains(&n) {
        return None;
    }
    if let Some(r) = (f.get)(0x2069).first() {
        return super::be(r, 3 * (n - 1), 3);
    }
    (f.get)(0x202A + n as u16 - 1)
        .first()
        .and_then(|r| super::be(r, 0, 3))
}

fn holder_text(p: &Parsed, out: &mut Vec<(String, String)>) {
    let s = |k: &str| p.str(k).filter(|v| !v.is_empty());
    if let Some(v) = s("HolderSurname") {
        out.push((tr!("tr-holder-surname"), v));
    }
    if let Some(v) = s("HolderForename") {
        out.push((tr!("tr-holder-forename"), v));
    }
    if let Some(v) = p.stamp("HolderBirth") {
        out.push((tr!("tr-holder-birth"), v.text()));
    }
    if let Some(v) = s("HolderBirthPlace") {
        out.push((tr!("tr-holder-birthplace"), v));
    }
    if let Some(v) = s("HolderBirthName") {
        out.push((tr!("tr-holder-birthname"), v));
    }
    if let Some(v) = p.int_nz("HolderIdNumber") {
        out.push((tr!("tr-holder-id"), v.to_string()));
    }
    for k in [
        "HolderDataResidence",
        "HolderDataWorkPlace",
        "HolderDataStudyPlace",
        "HolderCompany",
    ] {
        if let Some(v) = p.int_nz(k) {
            out.push((k.to_string(), format!("0x{v:X}")));
        }
    }
}

fn pass_from(p: &Parsed, name: String, raw: &[u8], counter: Option<u64>, navigo: bool) -> Pass {
    let mut detail = Vec::new();
    if let Some(v) = p.int("ContractProvider") {
        detail.push((tr!("tr-provider"), v.to_string()));
    }
    if let Some(v) = p.int("ContractTariff") {
        detail.push((tr!("tr-tariff"), format!("{v} (0x{v:04X})")));
    }
    if let Some(v) = p.int_nz("ContractSerialNumber") {
        detail.push((tr!("tr-contract-serial"), v.to_string()));
    }
    if let Some(s) = p.stamp("ContractSale") {
        detail.push((tr!("tr-sold-on"), s.text()));
    }
    if let Some(v) = p.int("ContractStatus") {
        detail.push((
            tr!("tr-status"),
            tr!(match v {
                0 => "tr-status-unused",
                1 => "tr-status-started",
                0xFF => "tr-status-expired",
                _ => "tr-status-unknown",
            }),
        ));
    }
    let sold = p.int_nz("ContractSold");
    let debit = p.int_nz("ContractDebitSold");
    let journeys = p.int_nz("ContractJourneys");
    let remaining = match (sold, debit, journeys, counter) {
        (Some(_), Some(d), _, Some(c)) => Some(c / d),
        (_, _, Some(_), Some(c)) if navigo => Some(c >> 18),
        (_, _, Some(_), Some(c)) => Some(c),
        _ => None,
    };
    if let Some(r) = remaining {
        detail.push((tr!("tr-trips-left"), r.to_string()));
    }
    if let Some(c) = counter {
        detail.push((tr!("tr-counter"), format!("0x{c:06X}")));
    }
    let zones = p.int_nz("ContractZones").map(|z| {
        (0..16)
            .filter(|i| z & (1 << i) != 0)
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    });
    Pass {
        name,
        from: p.stamp("ContractStart"),
        to: p.stamp("ContractEnd"),
        zones,
        price: p.int_nz("ContractPriceAmount").map(|v| v as i64),
        detail,
        raw: hex(raw),
    }
}

/// Intercode: entorno, titular, contratos y eventos.
pub fn decode_intercode(f: &Files, v: &mut super::TransitView) {
    let env: Vec<u8> = (f.get)(0x2001).concat();
    let p = e::parse(&env, &env_holder());
    let net = super::bits(&env, 13, 24).unwrap_or(0);
    let navigo = net == NETWORK_NAVIGO;
    v.card_name = if navigo && p.int("HolderDataCardStatus") == Some(1) {
        "Navigo découverte".into()
    } else {
        network_name(net)
    };
    v.info.push((
        tr!("tr-network"),
        format!("{} (0x{net:06X})", network_name(net)),
    ));
    if let Some(i) = p.int("EnvApplicationIssuerId") {
        v.info.push((tr!("tr-issuer"), i.to_string()));
    }
    if let Some(s) = p.stamp("EnvApplicationValidityEnd") {
        v.info.push((tr!("tr-valid-until"), s.text()));
    }
    v.info.push((
        tr!("tr-card-type"),
        tr!(match p.int("HolderDataCardStatus") {
            Some(0) => "tr-card-anonymous",
            Some(1) => "tr-card-declarative",
            Some(2) => "tr-card-personal",
            _ => "tr-card-provider",
        }),
    ));
    holder_text(&p, &mut v.holder);
    // Contratos a través de la lista de contratos (2050).
    let contracts: Vec<Vec<u8>> = [(f.get)(0x2020), (f.get)(0x2030)].concat();
    if let Some(list) = (f.get)(0x2050).first() {
        let l = e::parse(list, &contract_list());
        for i in 0..16 {
            let Some(ptr) = l.int_nz(&format!("{i}/ContractsPointer")) else {
                continue;
            };
            let Some(rec) = contracts.get(ptr as usize - 1) else {
                continue;
            };
            if !nonzero(rec) {
                continue;
            }
            let tariff = l.int(&format!("{i}/ContractsTariff")).unwrap_or(0);
            let ty = (tariff >> 4) & 0xFF;
            let cp = e::parse(rec, &sub_fields(ty));
            let t = cp.int("ContractTariff").unwrap_or(0);
            let name = if navigo {
                NAVIGO_TARIFFS
                    .iter()
                    .find(|x| x.0 == t)
                    .map(|x| x.1.to_string())
            } else {
                None
            }
            .unwrap_or_else(|| tr!("tr-contract-n", n = t as i64));
            v.passes
                .push(pass_from(&cp, name, rec, counter(f, ptr as usize), navigo));
        }
    }
    for rec in [(f.get)(0x2010), (f.get)(0x2040)].concat() {
        if !nonzero(&rec) {
            continue;
        }
        let ep = e::parse(&rec, &event_fields());
        let code = ep.int("EventCode");
        let mut t = Trip::new(code.map(event_mode).unwrap_or(Mode::Unknown), &rec);
        t.when = ep.stamp("Event");
        t.what = code.map(event_kind);
        if ep.int_nz("EventResult").is_some() {
            t.what = Some(tr!("tr-rejected"));
        }
        t.agency = ep.int_nz("EventServiceProvider").map(|a| a.to_string());
        t.route = ep
            .int_nz("EventRouteNumber")
            .map(|r| format!("{r}/{}", ep.int("EventRouteVariant").unwrap_or(0)));
        t.from = ep.int_nz("EventLocationId").map(|l| {
            if navigo {
                format!("{}/{} (0x{l:04X})", l >> 9, (l >> 4) & 0x1F)
            } else {
                format!("0x{l:04X}")
            }
        });
        t.vehicle = ep.int_nz("EventVehicleId").map(|x| x.to_string());
        t.fare = ep.int_nz("EventPriceAmount").map(|x| x as i64);
        v.trips.push(t);
    }
}

/// MOBIB (Bruselas).
pub fn decode_mobib(f: &Files, v: &mut super::TransitView) {
    let env: Vec<u8> = (f.get)(0x2001).concat();
    let ver = super::bits(&env, 0, 6).unwrap_or(0);
    let fields = container(vec![
        int("EnvVersionNumber", 6),
        int("EnvUnknownA", 7),
        int("EnvNetworkId", 24),
        int("EnvUnknownB", if ver <= 2 { 9 } else { 5 }),
        date("EnvApplicationValidityEnd"),
        int("EnvUnknownC", if ver <= 2 { 6 } else { 10 }),
        date_bcd("HolderBirth"),
        hexf("EnvCardSerial", 76),
        int("EnvUnknownD", 5),
        int("HolderIntPostalCode", 14),
        hexf("EnvUnknownE", 34),
    ]);
    let p = e::parse(&env, &fields);
    v.card_name = "MOBIB".into();
    v.tz_key = "tr-tz-brussels";
    let b = |s, l| super::bits(&env, s, l).and_then(|x| super::bcd(x, l / 4));
    if let (Some(a), Some(c), Some(d), Some(g), Some(h)) =
        (b(98, 24), b(122, 24), b(146, 16), b(162, 8), b(170, 4))
    {
        v.serial = Some(format!("{a:06} / {c:06}{d:04}{g:02} / {h}"));
    }
    if let Some(s) = p.stamp("EnvApplicationValidityEnd") {
        v.info.push((tr!("tr-valid-until"), s.text()));
    }
    if let Some(s) = p.stamp("HolderBirth") {
        v.holder.push((tr!("tr-holder-birth"), s.text()));
    }
    if let Some(pc) = p.int_nz("HolderIntPostalCode") {
        v.holder.push((tr!("tr-holder-postcode"), pc.to_string()));
    }
    let ext: Vec<u8> = (f.get)(0x3F1C)
        .into_iter()
        .take(2)
        .collect::<Vec<_>>()
        .concat();
    if !ext.is_empty() {
        let xp = e::parse(
            &ext,
            &container(vec![
                int("A", 18),
                hexf("ExtHolderCardSerial", 76),
                int("B", 16),
                hexf("C", 58),
                int("ExtHolderDateOfBirth", 32),
                int("ExtHolderGender", 2),
                int("D", 3),
                string("ExtHolderName", 259),
            ]),
        );
        match xp.int("ExtHolderGender") {
            Some(0) | None => v.info.push((tr!("tr-card-type"), tr!("tr-card-anonymous"))),
            Some(g) => {
                v.info.push((tr!("tr-card-type"), tr!("tr-card-personal")));
                if let Some(n) = xp.str("ExtHolderName").filter(|s| !s.is_empty()) {
                    v.holder.push((tr!("tr-holder-name"), n));
                }
                v.holder.push((
                    tr!("tr-holder-gender"),
                    tr!(if g == 1 {
                        "tr-gender-m"
                    } else if g == 2 {
                        "tr-gender-f"
                    } else {
                        "tr-unknown"
                    }),
                ));
            }
        }
    }
    for (i, rec) in (f.get)(0x2020).into_iter().take(7).enumerate() {
        if !nonzero(&rec) {
            continue;
        }
        let cv = super::bits(&rec, 0, 6).unwrap_or(0);
        let fields = if cv <= 3 {
            container(vec![
                int("ContractVersion", 6),
                int("U", 21),
                int("ContractTariff", 14),
                date("ContractSale"),
                hexf("C", 48),
                int("ContractPriceAmount", 16),
                hexf("D", 113),
            ])
        } else {
            container(vec![
                int("ContractVersion", 6),
                int("U", 19),
                int("ContractTariff", 14),
                hexf("B", 50),
                int("ContractPriceAmount", 16),
                int("C", 6),
                bitmap(vec![
                    int("N0", 5),
                    int("N1", 5),
                    date("ContractSale"),
                    container(vec![int("DurationUnits", 2), int("ContractDuration", 8)]),
                    int("N4", 8),
                ]),
                int("D", 24),
            ])
        };
        let cp = e::parse(&rec, &fields);
        let t = cp.int("ContractTariff").unwrap_or(0);
        let name = match t {
            0x2801 => "JUMP 1 trip".to_string(),
            0x2803 => "JUMP 10 trips".to_string(),
            0x0805 => "Airport bus".to_string(),
            0x303d => "JUMP 24h bus airport".to_string(),
            _ => tr!("tr-contract-n", n = t as i64),
        };
        let ctr = if (t >> 10) & 7 == 4 {
            None
        } else {
            counter(f, i + 1)
        };
        v.passes.push(pass_from(&cp, name, &rec, ctr, false));
    }
    for rec in (f.get)(0x2010) {
        if !nonzero(&rec) {
            continue;
        }
        let ev = super::bits(&rec, 0, 6).unwrap_or(0);
        let fields = if ev <= 2 {
            container(vec![
                int("EventVersion", 6),
                date("Event"),
                time_local("Event"),
                int("B", 21),
                int("EventPassengerCount", 5),
                int("C", 14),
                int("EventLocationIdBus", 12),
                int("EventRouteNumber", 16),
                int("EventServiceProvider", 5),
                int("EventLocationId", 17),
                int("E", 10),
                int("F", 7),
                int("EventSerialNumber", 24),
                int("EventTransferNumber", 24),
                date("EventFirstStamp"),
                time_local("EventFirstStamp"),
                int("G", 21),
            ])
        } else {
            container(vec![
                int("EventVersion", 6),
                date("Event"),
                time_local("Event"),
                int("B1", 31),
                bitmap(vec![
                    container(vec![int("B2", 4), int("EventLocationIdBus", 12)]),
                    int("EventRouteNumber", 16),
                    int("N2", 16),
                    int("N3", 16),
                    container(vec![
                        int("EventServiceProvider", 5),
                        int("EventLocationId", 17),
                        int("E1", 10),
                    ]),
                ]),
                bitmap(vec![
                    int("EventSerialNumber", 24),
                    int("F", 16),
                    int("EventTransferNumber", 8),
                    int("A3", 16),
                    container(vec![date("EventFirstStamp"), time_local("EventFirstStamp")]),
                    int("A5", 16),
                ]),
                int("G", 21),
            ])
        };
        let ep = e::parse(&rec, &fields);
        let agency = ep.int("EventServiceProvider");
        let mut t = Trip::new(
            match agency {
                Some(0x0F) => Mode::Bus,
                Some(0x16) => Mode::Tram,
                _ => Mode::Unknown,
            },
            &rec,
        );
        t.when = ep.stamp("Event");
        t.agency = agency.map(|a| a.to_string());
        t.route = ep.int_nz("EventRouteNumber").map(|r| r.to_string());
        t.from = ep
            .int_nz("EventLocationId")
            .or(ep.int_nz("EventLocationIdBus"))
            .map(|l| format!("0x{l:X}"));
        v.trips.push(t);
    }
}

/// Lisboa Viva.
pub fn decode_lisboa(f: &Files, v: &mut super::TransitView) {
    let env: Vec<u8> = (f.get)(0x2001).concat();
    let fields = container(vec![
        int("A", 13),
        int("EnvNetworkCountry", 12),
        int("B", 5),
        int("CardSerialPrefix", 8),
        int("EnvCardSerial", 24),
        date("EnvApplicationIssue"),
        date("EnvApplicationValidityEnd"),
        int("C", 15),
        date_bcd("HolderBirth"),
        hexf("D", 95),
    ]);
    let p = e::parse(&env, &fields);
    v.card_name = "Lisboa Viva".into();
    v.tz_key = "tr-tz-lisbon";
    if let (Some(a), Some(b)) = (p.int("CardSerialPrefix"), p.int("EnvCardSerial")) {
        v.serial = Some(format!("{a:03} {b:09}"));
    }
    if let Some(s) = p.stamp("EnvApplicationIssue") {
        v.info.push((tr!("tr-issued-on"), s.text()));
    }
    if let Some(s) = p.stamp("EnvApplicationValidityEnd") {
        v.info.push((tr!("tr-valid-until"), s.text()));
    }
    if let Some(s) = p.stamp("HolderBirth") {
        v.holder.push((tr!("tr-holder-birth"), s.text()));
    }
    if let Some(r) = (f.get)(0x0003).first() {
        let name: String = r.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
        if !name.trim().is_empty() {
            v.holder
                .push((tr!("tr-holder-name"), name.trim().to_string()));
        }
    }
    let sub = container(vec![
        int("ContractProvider", 7),
        int("ContractTariff", 16),
        int("A", 2),
        date("ContractStart"),
        int("ContractSaleAgent", 5),
        int("B", 19),
        int("ContractPeriodUnits", 16),
        date("ContractEnd"),
        int("ContractPeriod", 7),
        hexf("C", 38),
    ]);
    for (i, rec) in [(f.get)(0x2020), (f.get)(0x2030)]
        .concat()
        .into_iter()
        .enumerate()
    {
        if !nonzero(&rec) {
            continue;
        }
        let cp = e::parse(&rec, &sub);
        let t = cp.int("ContractTariff").unwrap_or(0);
        let prov = cp.int("ContractProvider").unwrap_or(0);
        let ctr = counter(f, i + 1);
        let mut pass = pass_from(&cp, tr!("tr-contract-n", n = t as i64), &rec, None, false);
        // Fin de validez por periodo (días o meses naturales).
        if let (Some(start), Some(units), Some(period)) = (
            cp.int("ContractStartDate"),
            cp.int("ContractPeriodUnits"),
            cp.int_nz("ContractPeriod"),
        ) {
            if units == 0x109 {
                pass.to = Some(Stamp::date(start as i64 + period as i64 - 1, e::EPOCH));
            } else if units == 0x10a {
                let s = Stamp::date(start as i64, e::EPOCH);
                let months = s.y as i64 * 12 + s.mo as i64 - 1 + period as i64;
                let first =
                    super::days_from_civil((months / 12) as i32, (months % 12) as u32 + 1, 1);
                let (y, m, d) = super::civil_from_days(first - 1);
                pass.to = Some(Stamp {
                    y,
                    mo: m,
                    d,
                    hm: None,
                });
            }
        }
        if t == 33592 && prov == 31 {
            v.balance = ctr.map(|c| c as i64);
        }
        v.passes.push(pass);
    }
    let ev = container(vec![
        date_time_local("Event"),
        int("A", 3),
        date_time_local("EventFirstStamp"),
        int("B", 5),
        int("ContractsUsedBitmap", 4),
        hexf("C", 29),
        int("Transition", 3),
        int("EventServiceProvider", 5),
        int("EventVehicleId", 16),
        int("D", 4),
        int("EventDeviceId", 16),
        int("EventRouteNumber", 16),
        int("EventLocationId", 8),
        hexf("E", 63),
    ]);
    for rec in (f.get)(0x2010) {
        if !nonzero(&rec) {
            continue;
        }
        let ep = e::parse(&rec, &ev);
        let agency = ep.int("EventServiceProvider").unwrap_or(0);
        let mut t = Trip::new(
            match agency {
                1 => Mode::Bus,
                2 => Mode::Metro,
                3 => Mode::Train,
                _ => Mode::Unknown,
            },
            &rec,
        );
        t.when = ep.stamp("Event");
        t.what = Some(tr!(match ep.int("Transition") {
            Some(1) => "tr-tap-on",
            Some(3) => "tr-transfer-on",
            Some(4) => "tr-tap-off",
            _ => "tr-event",
        }));
        t.agency = Some(agency.to_string());
        t.route = ep.int_nz("EventRouteNumber").map(|r| r.to_string());
        t.from = ep.int_nz("EventLocationId").map(|l| l.to_string());
        t.vehicle = ep.int_nz("EventVehicleId").map(|x| x.to_string());
        v.trips.push(t);
    }
}

/// Registros sintéticos de Navigo: (entorno+titular, lista de contratos, contrato, evento).
pub fn sample_navigo() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut w = e::BitWriter::default();
    // Entorno: versión 1, mapa con red (bit0), emisor (bit1) y fin de validez (bit2).
    w.put(1, 6)
        .put(0b0000111, 7)
        .put(NETWORK_NAVIGO, 24)
        .put(4, 8)
        .put(10_957, 14);
    // Titular: apellido+nombre (bit0), nacimiento (bit1) y datos (bit7: estado = personal).
    w.put(0b1000_0011, 8);
    w.put(0b11, 2).put_str("DUPONT", 85).put_str("JEAN", 85);
    w.put(0b01, 2).put(0x1980_0101, 32);
    w.put(0b0000_0000_0001, 12).put(2, 4);
    let env = w.bytes(58);
    let mut l = e::BitWriter::default();
    l.put(1, 4)
        .put(0b111, 3)
        .put(NETWORK_NAVIGO, 24)
        .put(0x00FF << 4, 16)
        .put(1, 5);
    let list = l.bytes(29);
    // Contrato tipo FF: tarifa (bit2) y validez (bit13: inicio y fin).
    let mut c = e::BitWriter::default();
    c.put((1 << 2) | (1 << 13), 20)
        .put(0, 16)
        .put(0b101, 9)
        .put(10_000, 14)
        .put(10_030, 14);
    let contract = c.bytes(29);
    let mut ev = e::BitWriter::default();
    // Evento: código (bit2) = metro (3) + entrada (1), proveedor (bit4) = 3, lugar (bit8).
    ev.put(10_000, 14)
        .put(8 * 60 + 12, 11)
        .put((1 << 2) | (1 << 4) | (1 << 8), 28)
        .put(0x31, 8)
        .put(3, 8)
        .put(0x1234, 16);
    let event = ev.bytes(29);
    (env, list, contract, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transit::{Currency, Kind, TransitView};

    #[test]
    fn navigo_synthetic() {
        let (env, list, contract, event) = sample_navigo();
        let get = move |lid: u16| match lid {
            0x2001 => vec![env.clone()],
            0x2050 => vec![list.clone()],
            0x2020 => vec![contract.clone()],
            0x2010 => vec![event.clone()],
            0x2069 => vec![vec![0, 0, 0x0A]],
            _ => Vec::new(),
        };
        let f = Files { get: &get };
        let mut v = TransitView::new(Kind::Calypso, Currency::Eur, "tr-tz-paris");
        decode_intercode(&f, &mut v);
        assert_eq!(v.card_name, "Navigo (Paris)");
        assert!(v.holder.iter().any(|(_, x)| x == "DUPONT"));
        assert!(v.holder.iter().any(|(_, x)| x == "1980-01-01"));
        assert_eq!(v.passes.len(), 1);
        assert_eq!(v.passes[0].name, "Forfait mois");
        assert_eq!(v.passes[0].from.unwrap().text(), "2024-05-19");
        assert_eq!(v.trips.len(), 1);
        let t = &v.trips[0];
        assert_eq!(t.mode, Mode::Metro);
        assert_eq!(t.when.unwrap().text(), "2024-05-19 08:12");
        assert_eq!(t.from.as_deref(), Some("9/3 (0x1234)"));
    }

    #[test]
    fn network_names() {
        assert_eq!(network_name(0x250502), "OùRA (Grenoble)");
        assert_eq!(network_name(0x250777), "Intercode-France-777");
        assert!(is_intercode(0x250123));
        assert!(!is_intercode(MOBIB_NETWORK));
        assert_eq!(event_mode(0x31), Mode::Metro);
        assert_eq!(event_mode(0x1D), Mode::TicketMachine);
    }
}
