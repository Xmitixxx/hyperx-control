use crate::{
    audio::{self, AudioState},
    config::{self, Profile},
    devices::{self, Alpha, AlphaSetting, AlphaStatus, Device},
    eq_session::{self, Request},
    integrations::{self, Headset},
    notifications::{self, Monitor},
    process,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NativeState {
    pub device: Device,
    pub status: Option<AlphaStatus>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub timestamp: u64,
    pub devices: Vec<Device>,
    pub native: Vec<NativeState>,
    pub hid_error: Option<String>,
    pub audio: AudioState,
    pub audio_error: Option<String>,
    pub headsets: Vec<Headset>,
    pub headset_error: Option<String>,
    pub has_pactl: bool,
    pub has_headsetcontrol: bool,
    pub has_ladspa: bool,
    pub equalizer_backend: Option<String>,
    pub eq_sink: Option<String>,
    pub eq_gains: Option<config::EqGains>,
    pub eq_master: Option<String>,
    pub battery_remaining_minutes: std::collections::BTreeMap<String, u64>,
    pub notification_error: Option<String>,
}

fn check_batteries(snapshot: &mut Snapshot, monitor: &mut Monitor) {
    let now = snapshot.timestamp;
    let mut delivered = false;
    for (path, record) in &mut monitor.records {
        if !snapshot.native.iter().any(|n| &n.device.path == path) {
            record.observe(now, None, false, None, &monitor.settings);
        }
    }
    for native in &snapshot.native {
        let record = monitor
            .records
            .entry(native.device.path.clone())
            .or_default();
        let status = native.status.as_ref();
        let (remaining, alert) = record.observe(
            now,
            status.and_then(|s| s.battery),
            status.is_some_and(|s| s.connected == Some(true)),
            status.and_then(|s| s.charging),
            &monitor.settings,
        );
        if let Some(minutes) = remaining {
            snapshot
                .battery_remaining_minutes
                .insert(native.device.path.clone(), minutes);
        }
        if let Some(alert) = alert {
            match notifications::send(&native.device.name, &alert, false) {
                Ok(()) => {
                    record.delivered(&alert);
                    delivered = true;
                }
                Err(e) => {
                    snapshot.notification_error = Some(format!("Notification impossible : {e:#}"))
                }
            }
        }
    }
    if let Err(e) = monitor.save(now, delivered) {
        snapshot.notification_error = Some(format!("Historique de batterie : {e:#}"));
    }
}

pub fn gather() -> Snapshot {
    let mut s = Snapshot {
        timestamp: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        has_pactl: process::available("pactl"),
        has_headsetcontrol: process::available("headsetcontrol"),
        has_ladspa: audio::ladspa_plugin().is_some(),
        equalizer_backend: audio::equalizer_backend().map(str::to_owned),
        ..Default::default()
    };
    match devices::scan() {
        Ok(devices) => {
            for d in devices.iter().filter(|d| d.native_alpha) {
                let result = Alpha::open(&d.path).and_then(|mut a| a.refresh());
                let (status, error) = match result {
                    Ok(status) => (Some(status), None),
                    Err(e) => (None, Some(format!("{e:#}"))),
                };
                s.native.push(NativeState {
                    device: d.clone(),
                    status,
                    error,
                });
            }
            s.devices = devices;
        }
        Err(e) => s.hid_error = Some(format!("{e:#}")),
    }
    match audio::scan() {
        Ok(audio) => {
            if let Ok(Some(active)) = eq_session::request(Request::Status)
                && audio.sinks.iter().any(|sink| sink.name == active.sink)
            {
                s.eq_sink = Some(active.sink);
                s.eq_master = Some(active.master);
                s.eq_gains = Some(active.gains);
            }
            s.audio = audio;
        }
        Err(e) => s.audio_error = Some(format!("{e:#}")),
    }
    s
}

pub fn extras(s: &mut Snapshot) {
    if s.has_headsetcontrol {
        match integrations::headsets(&s.devices) {
            Ok(h) => {
                s.headsets = h;
                s.headset_error = None;
            }
            Err(e) => {
                s.headsets.clear();
                s.headset_error = Some(format!("{e:#}"));
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum AudioAction {
    CardProfile {
        name: String,
        profile: String,
    },
    Volume {
        name: String,
        source: bool,
        value: u8,
    },
    Mute {
        name: String,
        source: bool,
        muted: bool,
    },
    Default {
        name: String,
        source: bool,
    },
    Profile(Profile),
}

#[derive(Clone, Debug)]
pub enum Command {
    Notifications(notifications::Settings),
    TestNotification,
    Refresh,
    Extras,
    Native {
        path: String,
        setting: AlphaSetting,
    },
    Audio(AudioAction),
    EqEnable {
        sink: String,
        gains: config::EqGains,
    },
    EqDisable,
    Headset {
        device: Headset,
        flag: String,
        value: u16,
    },
    Stop,
}

pub enum Event {
    Snapshot(Box<Snapshot>),
    Finished(Result<String, String>),
}

pub struct Worker {
    tx: SyncSender<Command>,
    pub events: Receiver<Event>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::sync_channel(2);
        let (events_tx, events) = mpsc::channel();
        let join = thread::spawn(move || {
            let mut monitor = Monitor::load();
            let mut snapshot = gather();
            extras(&mut snapshot);
            check_batteries(&mut snapshot, &mut monitor);
            let _ = events_tx.send(Event::Snapshot(Box::new(snapshot.clone())));
            let mut next = Instant::now() + Duration::from_secs(15);
            loop {
                let command = match rx.recv_timeout(next.saturating_duration_since(Instant::now()))
                {
                    Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => Command::Refresh,
                };
                let probe = matches!(
                    command,
                    Command::Extras | Command::Refresh | Command::Headset { .. }
                );
                let result: Result<String> = (|| match command {
                    Command::Notifications(settings) => {
                        settings.save()?;
                        monitor.settings = settings;
                        Ok("Notifications enregistrées.".into())
                    }
                    Command::TestNotification => {
                        notifications::send(
                            "Exemple de notification",
                            &notifications::Alert {
                                level: 10,
                                band: 1,
                                remaining: Some(90),
                            },
                            true,
                        )?;
                        Ok("Notification de test envoyée.".into())
                    }
                    Command::Refresh => Ok("Périphériques et états actualisés.".into()),
                    Command::Extras => Ok("Recherche des casques terminée.".into()),
                    Command::Native { path, setting } => {
                        Alpha::open(&path)?.set(setting)?;
                        Ok("Réglage confirmé par le casque.".into())
                    }
                    Command::Audio(action) => {
                        match action {
                            AudioAction::CardProfile { name, profile } => {
                                audio::set_card_profile(&name, &profile)?
                            }
                            AudioAction::Volume {
                                name,
                                source,
                                value,
                            } => audio::set_volume(&name, source, value)?,
                            AudioAction::Mute {
                                name,
                                source,
                                muted,
                            } => audio::set_mute(&name, source, muted)?,
                            AudioAction::Default { name, source } => {
                                audio::set_default(&name, source)?
                            }
                            AudioAction::Profile(p) => audio::apply_profile(&p)?,
                        }
                        Ok("Réglage audio appliqué.".into())
                    }
                    Command::EqEnable { sink, gains } => {
                        eq_session::request(Request::Enable { sink, gains })?;
                        Ok("Égaliseur activé.".into())
                    }
                    Command::EqDisable => {
                        eq_session::request(Request::Disable)?;
                        Ok("Égaliseur désactivé ; routage restauré.".into())
                    }
                    Command::Headset {
                        device,
                        flag,
                        value,
                    } => {
                        integrations::headset_set(&device, &flag, value)?;
                        Ok("Réglage transmis par HeadsetControl.".into())
                    }
                    Command::Stop => unreachable!(),
                })();
                // Refresh real state after every action, preserving optional backend results.
                let mut fresh = gather();
                if probe
                    || fresh
                        .devices
                        .iter()
                        .map(|d| &d.path)
                        .ne(snapshot.devices.iter().map(|d| &d.path))
                {
                    extras(&mut fresh);
                } else {
                    fresh.headsets = snapshot.headsets;
                    fresh.headset_error = snapshot.headset_error;
                }
                check_batteries(&mut fresh, &mut monitor);
                snapshot = fresh;
                let _ = events_tx.send(Event::Snapshot(Box::new(snapshot.clone())));
                let _ = events_tx.send(Event::Finished(result.map_err(|e| format!("{e:#}"))));
                next = Instant::now() + Duration::from_secs(15);
            }
        });
        Self {
            tx,
            events,
            join: Some(join),
        }
    }

    pub fn send(&self, command: Command) -> Result<()> {
        self.tx
            .try_send(command)
            .context("Une opération est déjà en cours.")
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
