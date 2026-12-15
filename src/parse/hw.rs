//! `hw version` y `hw tune`.

use super::{first_number, kv};
use crate::ansi::strip_level;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HwVersion {
    pub client: Option<String>,
    pub client_platform: Option<String>,
    pub client_compiler: Option<String>,
    pub model: Option<String>,
    pub bootrom: Option<String>,
    pub os: Option<String>,
    pub arm_compiler: Option<String>,
    pub chip: Option<String>,
    pub flash_kb: Option<u32>,
    pub flash_used_pct: Option<u32>,
    pub sram_kb: Option<u32>,
    pub fpga: Vec<String>,
    pub features: Vec<(String, String)>,
}

impl HwVersion {
    /// Commit corto del firmware (OS) instalado en el dispositivo, p. ej. `da509461b`.
    pub fn os_sha(&self) -> Option<String> {
        self.os.as_deref().and_then(version_sha)
    }
    pub fn client_sha(&self) -> Option<String> {
        self.client.as_deref().and_then(version_sha)
    }
    /// ¿Coinciden cliente y firmware? (si no, el cliente avisa y algunas órdenes fallan)
    pub fn firmware_matches_client(&self) -> Option<bool> {
        Some(self.os_sha()? == self.client_sha()?)
    }
}

/// `Iceman/master/v4.21611-636-gda509461b-suspect 2026-...` → `v4.21611-636-gda509461b`.
pub fn version_tag(s: &str) -> Option<String> {
    let first = s.split_whitespace().next()?;
    let tag = first.rsplit('/').next()?;
    Some(tag.trim_end_matches("-suspect").trim_end_matches("-dirty").to_string())
}

/// Commit corto tras `-g` en la etiqueta de versión.
pub fn version_sha(s: &str) -> Option<String> {
    let tag = version_tag(s)?;
    let pos = tag.rfind("-g")?;
    let sha: String = tag[pos + 2..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (sha.len() >= 7).then_some(sha)
}

pub fn parse_hw_version(lines: &[String]) -> Option<HwVersion> {
    let mut v = HwVersion::default();
    let mut section = String::new();
    let mut seen_any = false;
    for raw in lines {
        let line = strip_level(raw);
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && !t.contains("pm3 -->") {
            section = t.trim_matches(|c| c == '[' || c == ']' || c == ' ').to_string();
            seen_any = true;
            continue;
        }
        if t.is_empty() || t.contains("pm3 -->") {
            continue;
        }
        match section.as_str() {
            "Client" => {
                if v.client.is_none() && t.contains('/') && !t.contains("..") {
                    v.client = Some(t.to_string());
                } else if let Some((k, val)) = kv(t) {
                    match k.as_str() {
                        "Compiler" => v.client_compiler = Some(val),
                        "Platform" => v.client_platform = Some(val),
                        _ => v.features.push((k, val)),
                    }
                }
            }
            "Model" => {
                if let Some((k, val)) = kv(t)
                    && k == "Firmware"
                {
                    v.model = Some(val);
                }
            }
            "ARM" => {
                if let Some((k, val)) = kv(t) {
                    match k.as_str() {
                        "Bootrom" => v.bootrom = Some(val),
                        "OS" => v.os = Some(val),
                        "Compiler" => v.arm_compiler = Some(val),
                        _ => {}
                    }
                }
            }
            "FPGA" => {
                if t.contains(".ncd") || t.contains("image") {
                    v.fpga.push(t.to_string());
                }
            }
            "Hardware" => {
                let t2 = t.trim_start_matches("--=").trim();
                if let Some(rest) = t2.strip_prefix("uC:") {
                    v.chip = Some(rest.trim().to_string());
                } else if t2.starts_with("Embedded flash memory") {
                    v.flash_kb = first_number(t2).map(|n| n as u32);
                    if let Some(p) = t2.find('(') {
                        v.flash_used_pct = first_number(&t2[p..]).map(|n| n as u32);
                    }
                } else if t2.starts_with("Internal SRAM size") {
                    v.sram_kb = first_number(t2).map(|n| n as u32);
                }
            }
            _ => {}
        }
    }
    (seen_any && (v.client.is_some() || v.os.is_some())).then_some(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    Good,
    Acceptable,
    Weak,
}

impl Rating {
    pub fn from_volts(v: f32) -> Rating {
        if v >= 30.0 {
            Rating::Good
        } else if v >= 20.0 {
            Rating::Acceptable
        } else {
            Rating::Weak
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Rating::Good => "Buena",
            Rating::Acceptable => "Aceptable",
            Rating::Weak => "Floja",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuning {
    Tuned,
    Shifted,
    Detuned,
}

impl Tuning {
    pub fn from_optimal_khz(f: f32) -> Tuning {
        let d = (f - 125.0).abs();
        if d <= 2.0 {
            Tuning::Tuned
        } else if d <= 5.0 {
            Tuning::Shifted
        } else {
            Tuning::Detuned
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Tuning::Tuned => "Bien sintonizada",
            Tuning::Shifted => "Algo desviada",
            Tuning::Detuned => "Desintonizada",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HwTune {
    pub lf_125_v: Option<f32>,
    pub lf_134_v: Option<f32>,
    pub lf_opt_khz: Option<f32>,
    pub lf_opt_v: Option<f32>,
    pub lf_status: Option<String>,
    pub lf_q_bandwidth: Option<f32>,
    pub hf_v: Option<f32>,
    pub hf_status: Option<String>,
    /// El aviso conocido "PM3GENERIC firmware on a RDV4" (falso positivo en la Easy).
    pub rdv4_false_positive: bool,
    pub warnings: Vec<String>,
}

impl HwTune {
    pub fn lf_rating(&self) -> Option<Rating> {
        self.lf_125_v.or(self.lf_opt_v).map(Rating::from_volts)
    }
    pub fn hf_rating(&self) -> Option<Rating> {
        self.hf_v.map(Rating::from_volts)
    }
    pub fn lf_tuning(&self) -> Option<Tuning> {
        self.lf_opt_khz.map(Tuning::from_optimal_khz)
    }
    /// Resumen en una frase para la tarjeta de estado.
    pub fn verdict(&self) -> String {
        let lf = self.lf_rating();
        let hf = self.hf_rating();
        let tune = self.lf_tuning();
        match (lf, hf) {
            (Some(Rating::Weak), _) | (_, Some(Rating::Weak)) => {
                "Alguna antena da poca tensión: revisa conexiones o que no haya metal cerca.".into()
            }
            (Some(_), Some(_)) if tune == Some(Tuning::Detuned) => {
                "Antenas operativas, pero la LF está desintonizada respecto a 125 kHz.".into()
            }
            (Some(Rating::Good), Some(Rating::Good)) => "Ambas antenas en buen estado.".into(),
            (Some(_), Some(_)) => "Antenas operativas; el alcance puede ser algo menor.".into(),
            _ => "No se pudieron medir las antenas.".into(),
        }
    }
}

pub fn parse_hw_tune(lines: &[String]) -> Option<HwTune> {
    let mut t = HwTune::default();
    let mut section = "";
    let mut any = false;
    for raw in lines {
        let is_warn = raw.trim_start().starts_with("[!]") || raw.trim_start().starts_with("[!!]");
        let s = strip_level(raw).trim().to_string();
        if s.contains("LF Antenna") {
            section = "lf";
            continue;
        }
        if s.contains("HF Antenna") {
            section = "hf";
            continue;
        }
        if s.contains("LF tuning graph") {
            section = "graph";
            continue;
        }
        if s.contains("PM3GENERIC firmware on a RDV4") {
            t.rdv4_false_positive = true;
            continue;
        }
        if s.starts_with("False positives is possible") {
            continue;
        }
        if is_warn && !s.is_empty() {
            t.warnings.push(s.clone());
            continue;
        }
        let volts = |s: &str| -> Option<f32> {
            let tail = s.rsplit("..").next()?.trim();
            first_number(tail)
        };
        match section {
            "lf" => {
                if s.starts_with("125.00 kHz") && !s.contains("optimal") {
                    t.lf_125_v = volts(&s);
                    any = true;
                } else if s.contains("kHz optimal") {
                    t.lf_opt_khz = first_number(&s);
                    t.lf_opt_v = volts(&s);
                } else if s.starts_with("134") && s.contains("kHz") {
                    t.lf_134_v = volts(&s);
                } else if s.starts_with("LF antenna") {
                    t.lf_status = kv(&s).map(|(_, v)| v);
                } else if s.starts_with("Frequency bandwidth") {
                    t.lf_q_bandwidth = kv(&s).and_then(|(_, v)| first_number(&v));
                }
            }
            "hf" => {
                if s.starts_with("13.56 MHz") {
                    t.hf_v = volts(&s);
                    any = true;
                } else if s.starts_with("HF antenna") {
                    t.hf_status = s
                        .find('(')
                        .map(|p| s[p + 1..].trim_end_matches(')').trim().to_string());
                }
            }
            _ => {}
        }
    }
    any.then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::to_plain_lines;

    const VERSION_ANSI: &str = include_str!("../../tests/samples/hw_version.ansi.txt");
    const TUNE_ANSI: &str = include_str!("../../tests/samples/hw_tune.ansi.txt");
    const LOG: &str = include_str!("../../tests/samples/hw_version_tune_log.txt");

    #[test]
    fn hw_version_real() {
        let v = parse_hw_version(&to_plain_lines(VERSION_ANSI)).expect("parse");
        assert_eq!(v.model.as_deref(), Some("PM3 GENERIC"));
        assert_eq!(v.chip.as_deref(), Some("AT91SAM7S512 Rev B"));
        assert_eq!(v.flash_kb, Some(512));
        assert_eq!(v.flash_used_pct, Some(74));
        assert_eq!(v.sram_kb, Some(64));
        assert_eq!(v.os_sha().as_deref(), Some("da509461b"));
        assert_eq!(v.client_sha().as_deref(), Some("da509461b"));
        assert_eq!(v.firmware_matches_client(), Some(true));
        assert!(v.bootrom.unwrap().contains("v4.21611-636"));
        assert_eq!(v.fpga.len(), 4);
        assert_eq!(v.client_platform.as_deref(), Some("Windows (64b) / x86_64"));
        assert!(v.features.iter().any(|(k, val)| k == "Lua script support" && val.starts_with("present")));
    }

    #[test]
    fn hw_tune_real() {
        let t = parse_hw_tune(&to_plain_lines(TUNE_ANSI)).expect("parse");
        assert_eq!(t.lf_125_v, Some(40.98));
        assert_eq!(t.lf_134_v, Some(32.78));
        assert_eq!(t.lf_opt_khz, Some(125.0));
        assert_eq!(t.hf_v, Some(32.30));
        assert_eq!(t.lf_status.as_deref(), Some("ok"));
        assert_eq!(t.hf_status.as_deref(), Some("ok"));
        assert!(t.rdv4_false_positive);
        assert!(t.warnings.is_empty(), "{:?}", t.warnings);
        assert_eq!(t.lf_rating(), Some(Rating::Good));
        assert_eq!(t.lf_tuning(), Some(Tuning::Tuned));
        assert_eq!(t.verdict(), "Ambas antenas en buen estado.");
    }

    #[test]
    fn hw_tune_log_with_shifted_optimal() {
        // Segunda captura real (log de sesión): óptimo a 126.32 kHz.
        let lines: Vec<String> = LOG.lines().map(|l| l.trim_end_matches('\r').to_string()).collect();
        let t = parse_hw_tune(&lines).expect("parse");
        assert_eq!(t.lf_opt_khz, Some(126.32));
        assert_eq!(t.lf_opt_v, Some(41.28));
        assert_eq!(t.lf_tuning(), Some(Tuning::Tuned));
        let v = parse_hw_version(&lines).expect("version");
        assert_eq!(v.chip.as_deref(), Some("AT91SAM7S512 Rev B"));
    }

    #[test]
    fn ratings() {
        assert_eq!(Rating::from_volts(31.0), Rating::Good);
        assert_eq!(Rating::from_volts(25.0), Rating::Acceptable);
        assert_eq!(Rating::from_volts(12.0), Rating::Weak);
        assert_eq!(Tuning::from_optimal_khz(119.0), Tuning::Detuned);
        assert_eq!(Tuning::from_optimal_khz(128.5), Tuning::Shifted);
    }

    #[test]
    fn sha_extraction() {
        assert_eq!(
            version_sha("Iceman/master/v4.21611-636-gda509461b-suspect 2026-08-02 01:13:45 567cf9c5f").as_deref(),
            Some("da509461b")
        );
        assert_eq!(version_sha("garbage"), None);
    }
}
