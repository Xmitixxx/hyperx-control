use crate::{
    config::{self, EQ_BANDS, EQ_FREQUENCIES, Profile},
    process,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Endpoint {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub volume: u8,
    pub muted: bool,
    pub hyperx: bool,
    pub product_name: String,
    pub usb_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AudioState {
    pub sinks: Vec<Endpoint>,
    pub sources: Vec<Endpoint>,
    pub default_sink: String,
    pub default_source: String,
    pub cards: Vec<AudioCard>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CardProfile {
    pub name: String,
    pub description: String,
    pub available: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AudioCard {
    pub name: String,
    pub description: String,
    pub active_profile: String,
    pub profiles: Vec<CardProfile>,
}

pub fn parse_cards(data: &Value) -> Vec<AudioCard> {
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = v["name"].as_str()?;
            let description = v["properties"]["device.description"]
                .as_str()
                .unwrap_or(name);
            if !format!("{name} {description}")
                .to_lowercase()
                .contains("hyperx")
            {
                return None;
            }
            Some(AudioCard {
                name: name.into(),
                description: description.into(),
                active_profile: v["active_profile"].as_str().unwrap_or("").into(),
                profiles: v["profiles"]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.iter())
                    .map(|(name, p)| CardProfile {
                        name: name.clone(),
                        description: p["description"].as_str().unwrap_or(name).into(),
                        available: p["available"]
                            .as_bool()
                            .unwrap_or_else(|| p["available"].as_str() != Some("no")),
                    })
                    .collect(),
            })
        })
        .collect()
}

pub fn set_card_profile(name: &str, profile: &str) -> Result<()> {
    let cards = parse_cards(&json_list("cards")?);
    let card = cards
        .iter()
        .find(|c| c.name == name)
        .context("Carte HyperX débranchée.")?;
    ensure!(
        card.profiles
            .iter()
            .any(|p| p.name == profile && p.available),
        "Profil de carte non disponible."
    );
    process::run("pactl", &["set-card-profile", name, profile])?;
    Ok(())
}

pub fn json_list(kind: &str) -> Result<Value> {
    serde_json::from_str(&process::run("pactl", &["--format=json", "list", kind])?)
        .context("Réponse JSON de pactl invalide")
}

pub fn parse_endpoints(data: &Value, sources: bool) -> Vec<Endpoint> {
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = v["name"].as_str()?;
            if sources
                && (name.ends_with(".monitor") || v["properties"]["device.class"] == "monitor")
            {
                return None;
            }
            let description = v["description"].as_str().unwrap_or(name);
            let channels: Vec<f64> = v["volume"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.values())
                .filter_map(|c| c["value"].as_f64())
                .collect();
            let volume = if channels.is_empty() {
                0
            } else {
                (channels.iter().sum::<f64>() / channels.len() as f64 / 65536. * 100.)
                    .round()
                    .clamp(0., 150.) as u8
            };
            let props = &v["properties"];
            let product_name = ["device.product.name", "device.description", "node.nick"]
                .iter()
                .filter_map(|key| props[*key].as_str())
                .find(|name| crate::devices::is_hyperx_headset(name))
                .unwrap_or(description);
            let usb_id = props["device.vendor.id"]
                .as_str()
                .zip(props["device.product.id"].as_str())
                .and_then(|(vid, pid)| {
                    let vid = u16::from_str_radix(vid.trim_start_matches("0x"), 16).ok()?;
                    let pid = u16::from_str_radix(pid.trim_start_matches("0x"), 16).ok()?;
                    Some(format!("{vid:04x}:{pid:04x}"))
                });
            Some(Endpoint {
                product_name: usb_id
                    .as_deref()
                    .and_then(crate::devices::headset_usb_name)
                    .unwrap_or(product_name)
                    .into(),
                usb_id,
                index: v["index"].as_u64()? as u32,
                name: name.into(),
                description: description.into(),
                volume,
                muted: v["mute"].as_bool().unwrap_or(false),
                hyperx: format!(
                    "{name} {description} {}",
                    v["properties"]["device.product.name"]
                )
                .to_lowercase()
                .contains("hyperx"),
            })
        })
        .collect()
}

pub fn scan() -> Result<AudioState> {
    Ok(AudioState {
        sinks: parse_endpoints(&json_list("sinks")?, false),
        sources: parse_endpoints(&json_list("sources")?, true),
        default_sink: process::run("pactl", &["get-default-sink"])?,
        default_source: process::run("pactl", &["get-default-source"])?,
        cards: parse_cards(&json_list("cards")?),
    })
}

fn validate_target(name: &str, source: bool) -> Result<Endpoint> {
    let data = json_list(if source { "sources" } else { "sinks" })?;
    parse_endpoints(&data, source)
        .into_iter()
        .find(|e| e.name == name)
        .context("Périphérique audio débranché ou sélection invalide. Actualisez la liste.")
}

pub fn set_volume(name: &str, source: bool, volume: u8) -> Result<()> {
    ensure!(volume <= 100, "Volume maximum : 100 %.");
    validate_target(name, source)?;
    process::run(
        "pactl",
        &[
            if source {
                "set-source-volume"
            } else {
                "set-sink-volume"
            },
            name,
            &format!("{volume}%"),
        ],
    )?;
    Ok(())
}

pub fn set_mute(name: &str, source: bool, mute: bool) -> Result<()> {
    validate_target(name, source)?;
    process::run(
        "pactl",
        &[
            if source {
                "set-source-mute"
            } else {
                "set-sink-mute"
            },
            name,
            if mute { "1" } else { "0" },
        ],
    )?;
    Ok(())
}

pub fn set_default(name: &str, source: bool) -> Result<()> {
    validate_target(name, source)?;
    process::run(
        "pactl",
        &[
            if source {
                "set-default-source"
            } else {
                "set-default-sink"
            },
            name,
        ],
    )?;
    Ok(())
}

pub fn ladspa_plugin() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("LADSPA_PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(
        [
            "/usr/lib/ladspa",
            "/usr/lib64/ladspa",
            "/usr/local/lib/ladspa",
            "/usr/lib/x86_64-linux-gnu/ladspa",
            "/usr/lib/aarch64-linux-gnu/ladspa",
        ]
        .map(PathBuf::from),
    );
    dirs.into_iter()
        .map(|p| p.join("mbeq_1197.so"))
        .find(|p| p.is_file())
}

pub fn equalizer_backend() -> Option<&'static str> {
    if process::available("pw-cli")
        && process::run("pactl", &["--format=json", "info"])
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .is_some_and(|v| {
                v["server_name"]
                    .as_str()
                    .is_some_and(|s| s.contains("PipeWire"))
            })
    {
        Some("PipeWire")
    } else if ladspa_plugin().is_some() {
        Some("LADSPA")
    } else {
        None
    }
}

fn filter_graph(sink: &str, master: &str, gains: config::EqGains) -> Value {
    let nodes: Vec<_> = gains
        .iter()
        .enumerate()
        .map(|(i, gain)| {
            json!({
                "type": "builtin", "name": format!("band{i}"), "label": "bq_peaking",
                "control": {"Freq": EQ_FREQUENCIES[i], "Q": 1.4, "Gain": gain}
            })
        })
        .collect();
    let links: Vec<_> = (0..EQ_BANDS - 1)
        .map(|i| {
            json!({
                "output": format!("band{i}:Out"), "input": format!("band{}:In", i + 1)
            })
        })
        .collect();
    json!({
        "node.description": "HyperX Control EQ", "media.name": "HyperX Control EQ",
        "audio.channels": 2, "audio.position": ["FL", "FR"],
        "filter.graph": {"nodes": nodes, "links": links},
        "capture.props": {
            "node.name": sink, "media.class": "Audio/Sink",
            "state.restore-props": false, "state.restore-target": false,
            "state.default-volume": 1.0
        },
        "playback.props": {
            "node.name": format!("{sink}_output"), "node.passive": true,
            "target.object": master, "node.dont-fallback": true, "node.dont-reconnect": true,
            "state.restore-props": false, "state.restore-target": false,
            "state.default-volume": 1.0
        }
    })
}

#[derive(Debug)]
enum EqBackend {
    Pulse(String),
    // Keep stdin open: pw-cli hosts this graph locally and EOF removes it.
    PipeWire {
        child: Child,
        errors: tempfile::NamedTempFile,
    },
    Stopped,
}

impl EqBackend {
    fn stop(&mut self) -> Result<()> {
        match self {
            Self::Pulse(module) => {
                process::run("pactl", &["unload-module", module])?;
            }
            Self::PipeWire { child, .. } => {
                if child.try_wait()?.is_none() {
                    child.kill()?;
                    child.wait()?;
                }
            }
            Self::Stopped => {}
        }
        *self = Self::Stopped;
        Ok(())
    }
}

impl Drop for EqBackend {
    fn drop(&mut self) {
        // Even a disconnected audio server must not leave our DSP process alive.
        if let Self::PipeWire { child, .. } = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Own only our DSP process or PulseAudio module. Restore routing only while it
/// still points at our unique sink, leaving unrelated modules and defaults alone.
#[derive(Debug)]
pub struct Equalizer {
    backend: EqBackend,
    sink: String,
    master: String,
    gains: config::EqGains,
}

impl Equalizer {
    pub fn activate(master: &str, gains: config::EqGains) -> Result<Self> {
        ensure!(
            gains
                .iter()
                .all(|v| v.is_finite() && (-12. ..=12.).contains(v)),
            "Gains EQ invalides."
        );
        validate_target(master, false)?;
        ensure!(
            master
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c)),
            "Nom audio non pris en charge par le module LADSPA."
        );
        let sink = format!(
            "hyperx_control_eq_{}_{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros()
        );
        // Headroom prevents clipping when positive bands are used. The output gain
        // is reduced at the virtual sink; the physical headphone volume is untouched.
        let control = config::resample_eq(&EQ_FREQUENCIES, &gains, &config::LEGACY_EQ_FREQUENCIES)
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",");
        // Capture existing stream identities before loading the module. Its own
        // downstream stream must never be routed back into the EQ (feedback loop).
        let before = json_list("sink-inputs")?;
        let backend = if equalizer_backend() == Some("PipeWire") {
            let errors = tempfile::NamedTempFile::new()?;
            let child = Command::new("pw-cli")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(errors.reopen()?)
                .spawn()
                .context("Démarrage des filtres PipeWire impossible.")?;
            let mut backend = EqBackend::PipeWire { child, errors };
            if let EqBackend::PipeWire { child, .. } = &mut backend {
                writeln!(
                    child
                        .stdin
                        .as_mut()
                        .context("Entrée PipeWire indisponible.")?,
                    "load-module libpipewire-module-filter-chain {}",
                    filter_graph(&sink, master, gains)
                )?;
            }
            backend
        } else {
            let plugin = ladspa_plugin().context("Plugin mbeq_1197.so absent. Installez les plugins SWH LADSPA (swh-plugins sur Arch/Debian, ladspa-swh-plugins sur Fedora).")?;
            let module = process::run(
            "pactl",
            &[
                "load-module",
                "module-ladspa-sink",
                &format!("sink_name={sink}"),
                &format!("master={master}"),
                &format!("plugin={}", plugin.display()),
                "label=mbeq",
                &format!("control={control}"),
                "sink_properties=device.description=HyperX_Control_EQ",
            ],
        ).context("Chargement du module EQ impossible. Le plugin doit être installé dans un chemin LADSPA autorisé par le serveur audio ; LADSPA_PATH de l'application seul ne suffit pas sur PipeWire récent.")?;
            ensure!(
                !module.is_empty() && module.chars().all(|c| c.is_ascii_digit()),
                "Identifiant de module pactl invalide."
            );
            EqBackend::Pulse(module)
        };
        let mut eq = Self {
            backend,
            sink,
            master: master.into(),
            gains,
        };
        if let Err(error) = eq.route(gains, &before) {
            let _ = eq.disable();
            return Err(error);
        }
        Ok(eq)
    }

    fn route(&mut self, gains: config::EqGains, before: &Value) -> Result<()> {
        let mut ready = false;
        for _ in 0..15 {
            if validate_target(&self.sink, false).is_ok() {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if !ready {
            let details = if let EqBackend::PipeWire { errors, .. } = &self.backend {
                std::fs::read_to_string(errors.path()).unwrap_or_default()
            } else {
                String::new()
            };
            bail!("La sortie de l'égaliseur n'est pas apparue. {details}");
        }
        let headroom = gains.into_iter().fold(0_f32, f32::max);
        process::run(
            "pactl",
            &["set-sink-volume", &self.sink, &format!("-{headroom}dB")],
        )?;
        let master_index = validate_target(&self.master, false)?.index;
        let inputs = json_list("sink-inputs")?;
        for input in inputs.as_array().into_iter().flatten() {
            if input["sink"].as_u64() == Some(u64::from(master_index))
                && before.as_array().into_iter().flatten().any(|old| {
                    old["index"] == input["index"]
                        && old["client"] == input["client"]
                        && old["owner_module"] == input["owner_module"]
                })
                && let Some(id) = input["index"].as_u64()
            {
                // A stream may finish while enumerating it; other streams can still move.
                let _ = process::run("pactl", &["move-sink-input", &id.to_string(), &self.sink]);
            }
        }
        if process::run("pactl", &["get-default-sink"])? == self.master {
            process::run("pactl", &["set-default-sink", &self.sink])?;
        }
        Ok(())
    }

    pub fn name(&self) -> &str {
        &self.sink
    }

    pub fn gains(&self) -> config::EqGains {
        self.gains
    }

    pub fn master(&self) -> &str {
        &self.master
    }

    pub fn disable(&mut self) -> Result<()> {
        // Verify both index and sink identity, since IDs can be reused after a server restart.
        // Some pactl versions omit indices in JSON module output. The short
        // listing retains them, so verify ID + module type + our unique sink.
        match &mut self.backend {
            EqBackend::Stopped => return Ok(()),
            EqBackend::Pulse(module) => {
                let modules = process::run("pactl", &["list", "short", "modules"])?;
                if !owns_module(&modules, module, &self.sink) {
                    self.backend = EqBackend::Stopped;
                    return Ok(());
                }
            }
            EqBackend::PipeWire { child, .. } => {
                if child.try_wait()?.is_some() {
                    self.backend = EqBackend::Stopped;
                    return Ok(());
                }
            }
        }
        let routing = self.restore_routing();
        let stopped = self.backend.stop();
        routing.and(stopped)
    }

    fn restore_routing(&self) -> Result<()> {
        if let Ok(endpoint) = validate_target(&self.sink, false) {
            let master_available = validate_target(&self.master, false).is_ok();
            if process::run("pactl", &["get-default-sink"])? == self.sink {
                if master_available {
                    process::run("pactl", &["set-default-sink", &self.master])?;
                } else if let Some(fallback) = parse_endpoints(&json_list("sinks")?, false)
                    .into_iter()
                    .find(|e| e.name != self.sink && !e.name.starts_with("hyperx_control_eq_"))
                {
                    // The headset may have been unplugged. Allow the server to
                    // choose a fallback rather than leaking our module on exit.
                    let _ = process::run("pactl", &["set-default-sink", &fallback.name]);
                }
            }
            for input in json_list("sink-inputs")?.as_array().into_iter().flatten() {
                if master_available
                    && input["sink"].as_u64() == Some(u64::from(endpoint.index))
                    && let Some(id) = input["index"].as_u64()
                {
                    let _ =
                        process::run("pactl", &["move-sink-input", &id.to_string(), &self.master]);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Equalizer {
    fn drop(&mut self) {
        let _ = self.disable();
    }
}

fn owns_module(list: &str, module: &str, sink: &str) -> bool {
    list.lines().any(|line| {
        let mut fields = line.split('\t');
        fields.next() == Some(module)
            && fields.next() == Some("module-ladspa-sink")
            && fields.next().is_some_and(|args| {
                args.split_whitespace()
                    .any(|a| a == format!("sink_name={sink}"))
            })
    })
}

pub fn apply_profile(p: &Profile) -> Result<()> {
    p.validate()?;
    // Validate every target before the first change to avoid a predictable partial apply.
    if let Some(s) = &p.sink {
        validate_target(s, false)?;
    }
    if let Some(s) = &p.source {
        validate_target(s, true)?;
    }
    if p.sink.is_none() && p.source.is_none() {
        bail!("Sélectionnez une sortie ou une entrée audio dans le profil.");
    }
    if let Some(s) = &p.sink {
        set_volume(s, false, p.volume)?;
    }
    if let Some(s) = &p.source {
        set_volume(s, true, p.mic_volume)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_unloads_reused_or_unrelated_module_ids() {
        let list =
            "536870913\tmodule-ladspa-sink\tsink_name=hyperx_control_eq_123 master=physical\t\n";
        assert!(owns_module(list, "536870913", "hyperx_control_eq_123"));
        assert!(!owns_module(list, "536870914", "hyperx_control_eq_123"));
        assert!(!owns_module(list, "536870913", "someone_else"));
        assert!(!owns_module(
            "536870913\tmodule-null-sink\tsink_name=hyperx_control_eq_123\n",
            "536870913",
            "hyperx_control_eq_123"
        ));
    }
    #[test]
    fn handles_localized_volume_and_excludes_monitor_inputs() {
        let data = serde_json::json!([
            {"index": 4, "name": "hyperx", "description":"HyperX", "volume":{"left":{"value":32768,"value_percent":"50 %"},"right":{"value":65536}}, "mute":true},
            {"index":5,"name":"hyperx.monitor"}
        ]);
        let e = parse_endpoints(&data, true);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].volume, 75);
        assert!(e[0].muted && e[0].hyperx);
    }
}
