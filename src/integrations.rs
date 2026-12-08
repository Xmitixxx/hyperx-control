//! Optional, capability-driven adapters. No raw command entry field is exposed.
use crate::{
    devices::{Device, is_hyperx_headset},
    process,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Headset {
    pub id: String,
    pub name: String,
    pub capabilities: Vec<String>,
    pub data: Value,
}

#[derive(Clone, Copy, Debug)]
pub struct HeadsetOption {
    pub capability: &'static str,
    pub flag: &'static str,
    pub label: &'static str,
    pub min: u16,
    pub max: u16,
}

pub const HEADSET_OPTIONS: &[HeadsetOption] = &[
    HeadsetOption {
        capability: "CAP_SIDETONE",
        flag: "--sidetone",
        label: "Retour micro",
        min: 0,
        max: 128,
    },
    HeadsetOption {
        capability: "CAP_INACTIVE_TIME",
        flag: "--inactive-time",
        label: "Veille (minutes)",
        min: 0,
        max: 90,
    },
    HeadsetOption {
        capability: "CAP_VOICE_PROMPTS",
        flag: "--voice-prompt",
        label: "Annonces vocales (0/1)",
        min: 0,
        max: 1,
    },
    HeadsetOption {
        capability: "CAP_LIGHTS",
        flag: "--light",
        label: "Éclairage (0/1)",
        min: 0,
        max: 1,
    },
    HeadsetOption {
        capability: "CAP_ROTATE_TO_MUTE",
        flag: "--rotate-to-mute",
        label: "Couper le micro en le relevant (0/1)",
        min: 0,
        max: 1,
    },
    HeadsetOption {
        capability: "CAP_EQUALIZER_PRESET",
        flag: "--equalizer-preset",
        label: "Préréglage EQ matériel (index)",
        min: 0,
        max: 255,
    },
    HeadsetOption {
        capability: "CAP_MICROPHONE_VOLUME",
        flag: "--microphone-volume",
        label: "Volume micro matériel",
        min: 0,
        max: 128,
    },
    HeadsetOption {
        capability: "CAP_MICROPHONE_MUTE_LED_BRIGHTNESS",
        flag: "--microphone-mute-led-brightness",
        label: "LED de sourdine",
        min: 0,
        max: 3,
    },
    HeadsetOption {
        capability: "CAP_VOLUME_LIMITER",
        flag: "--volume-limiter",
        label: "Limiteur de volume (0/1)",
        min: 0,
        max: 1,
    },
    HeadsetOption {
        capability: "CAP_BLUETOOTH_WHEN_POWERED_ON",
        flag: "--bt-when-powered-on",
        label: "Bluetooth au démarrage (0/1)",
        min: 0,
        max: 1,
    },
    HeadsetOption {
        capability: "CAP_BLUETOOTH_CALL_VOLUME",
        flag: "--bt-call-volume",
        label: "Volume des appels Bluetooth",
        min: 0,
        max: 255,
    },
    HeadsetOption {
        capability: "CAP_MICROPHONE_NOISE_FILTER",
        flag: "--noise-filter",
        label: "Filtre du micro",
        min: 0,
        max: 2,
    },
    HeadsetOption {
        capability: "CAP_ANC",
        flag: "--anc",
        label: "ANC (0 arrêt / 1 ANC / 2 ambiant)",
        min: 0,
        max: 2,
    },
];

pub fn parse_headsets(data: Value) -> Vec<Headset> {
    data["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let name = d["device"].as_str().or_else(|| d["name"].as_str())?;
            if !is_hyperx_headset(name) {
                return None;
            }
            let vid = d["id_vendor"]
                .as_str()
                .or_else(|| d["vendor_id"].as_str())?;
            let pid = d["id_product"]
                .as_str()
                .or_else(|| d["product_id"].as_str())?;
            let vid = u16::from_str_radix(vid.trim_start_matches("0x"), 16).ok()?;
            let pid = u16::from_str_radix(pid.trim_start_matches("0x"), 16).ok()?;
            Some(Headset {
                id: format!("{vid:04x}:{pid:04x}"),
                name: name.into(),
                capabilities: d["capabilities"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.as_str().map(str::to_owned))
                    .collect(),
                data: d.clone(),
            })
        })
        .collect()
}

pub fn headsets(devices: &[Device]) -> Result<Vec<Headset>> {
    let pairs: BTreeSet<_> = devices
        .iter()
        .filter(|d| !d.native_alpha && is_hyperx_headset(&d.name))
        .map(|d| format!("{:04x}:{:04x}", d.vendor_id, d.product_id))
        .collect();
    let mut list = Vec::new();
    let mut last_error = None;
    for pair in pairs {
        // The native Alpha is handled exclusively by the Rust driver.
        if pair == "03f0:098d" {
            continue;
        }
        let result =
            process::run("headsetcontrol", &["-d", &pair, "-o", "json"]).and_then(|data| {
                serde_json::from_str(&data)
                    .context("HeadsetControl doit proposer la sortie -o json.")
            });
        match result {
            Ok(data) => list.extend(parse_headsets(data)),
            Err(error) => last_error = Some(error),
        }
    }
    if list.is_empty()
        && let Some(error) = last_error
    {
        return Err(error);
    }
    Ok(list)
}

pub fn headset_set(headset: &Headset, flag: &str, value: u16) -> Result<String> {
    let option = HEADSET_OPTIONS
        .iter()
        .find(|o| o.flag == flag)
        .context("Option HeadsetControl inconnue")?;
    ensure!(
        headset.capabilities.iter().any(|c| c == option.capability),
        "Fonction non annoncée par ce casque."
    );
    ensure!(
        (option.min..=option.max).contains(&value),
        "Valeur hors limites."
    );
    if flag == "--equalizer-preset"
        && let Some(count) = headset.data["equalizer_presets_count"].as_u64()
    {
        ensure!(u64::from(value) < count, "Préréglage absent.");
    }
    let current = process::run("headsetcontrol", &["-d", &headset.id, "-o", "json"])?;
    let fresh = parse_headsets(serde_json::from_str(&current)?);
    ensure!(
        fresh.iter().any(|h| h.id == headset.id
            && h.name == headset.name
            && h.capabilities.contains(&option.capability.to_owned())),
        "Casque retiré ou capacités modifiées."
    );
    let output = process::run(
        "headsetcontrol",
        &["-d", &headset.id, flag, &value.to_string(), "-o", "json"],
    )?;
    let data: Value = serde_json::from_str(&output)?;
    for action in data["actions"].as_array().into_iter().flatten() {
        ensure!(
            action["status"]
                .as_str()
                .is_none_or(|s| !s.eq_ignore_ascii_case("error")),
            "HeadsetControl : {}",
            action
        );
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_headset_hex_identifiers() {
        let h = parse_headsets(
            serde_json::json!({"devices":[{"device":"HyperX Cloud II", "id_vendor":"0x0951", "id_product":"0x1718", "capabilities":["CAP_SIDETONE"]}]}),
        );
        assert_eq!(h[0].id, "0951:1718");
    }
}
