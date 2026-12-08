use crate::{config, process};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub threshold: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 10,
        }
    }
}
impl Settings {
    pub fn load() -> Result<Self> {
        let path = config::config_dir()?.join("notifications.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let value: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            (6..=30).contains(&self.threshold),
            "Seuil de notification : 6 à 30 %."
        );
        Ok(())
    }
    pub fn save(&self) -> Result<()> {
        self.validate()?;
        config::atomic_write(
            &config::config_dir()?.join("notifications.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    band: u8,
    last_seen: u64,
    last_attempt: Option<u64>,
    samples: Vec<(u64, u8)>,
}

#[derive(Debug)]
pub struct Alert {
    pub level: u8,
    pub band: u8,
    pub remaining: Option<u64>,
}

impl Record {
    pub fn observe(
        &mut self,
        now: u64,
        level: Option<u8>,
        connected: bool,
        charging: Option<bool>,
        settings: &Settings,
    ) -> (Option<u64>, Option<Alert>) {
        let Some(level) = level.filter(|v| *v <= 100) else {
            self.samples.clear();
            return (None, None);
        };
        // A sleep, reconnect, clock jump or increasing gauge starts a new measurement.
        if now < self.last_seen
            || now.saturating_sub(self.last_seen) > 120
            || self.samples.last().is_some_and(|(_, p)| level > *p)
        {
            self.samples.clear();
        }
        self.last_seen = now;
        if level >= settings.threshold.saturating_add(5) {
            self.band = 0;
        }
        if !connected || charging != Some(false) {
            self.samples.clear();
            return (None, None);
        }
        if self.samples.last().is_none_or(|(_, p)| *p != level) {
            self.samples.push((now, level));
        }
        if self.samples.len() > 101 {
            self.samples.remove(0);
        }
        let remaining = self.samples.first().and_then(|(start, initial)| {
            let drop = initial.saturating_sub(level);
            let elapsed = now.saturating_sub(*start);
            if drop >= 3 && elapsed >= 1800 && level > 0 {
                Some((u64::from(level) * elapsed / u64::from(drop) / 60).max(1))
            } else {
                None
            }
        });
        let band = if level <= 2 {
            3
        } else if level <= 5 {
            2
        } else if level <= settings.threshold {
            1
        } else {
            0
        };
        let retry_ready = self
            .last_attempt
            .is_none_or(|t| now < t || now.saturating_sub(t) >= 60);
        let alert = if settings.enabled && band > self.band && retry_ready {
            self.last_attempt = Some(now);
            Some(Alert {
                level,
                band,
                remaining,
            })
        } else {
            None
        };
        (remaining, alert)
    }
    pub fn delivered(&mut self, alert: &Alert) {
        self.band = alert.band;
    }
}

pub fn duration_label(minutes: u64) -> String {
    if minutes < 60 {
        format!("{minutes} min")
    } else if minutes.is_multiple_of(60) {
        format!("{} h", minutes / 60)
    } else {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

fn notification_text(
    language: crate::i18n::Language,
    name: &str,
    alert: &Alert,
    test: bool,
) -> (String, String) {
    let t = |key: &str| crate::i18n::translate(language, key, 0);
    let title = format!(
        "{}{} % · {}",
        if test { t("Test — ") } else { String::new() },
        alert.level,
        t(if alert.band >= 2 {
            "Batterie très faible"
        } else {
            "Batterie faible"
        })
    );
    let estimate = alert
        .remaining
        .map(|m| {
            format!(
                "{} {}.",
                t("Temps restant estimé : environ"),
                duration_label(m)
            )
        })
        .unwrap_or_else(|| t("Temps restant : estimation en cours (mesures insuffisantes)."));
    let body = format!("{}\n{estimate}\n{}", t(name), t("Rechargez votre casque."));
    (title, body)
}

pub fn send(name: &str, alert: &Alert, test: bool) -> Result<()> {
    let (title, body) = notification_text(crate::i18n::current(), name, alert, test);
    process::run(
        "notify-send",
        &[
            "--app-name=HyperX Control",
            "--icon=battery-caution",
            "--category=device",
            if alert.band >= 2 {
                "--urgency=critical"
            } else {
                "--urgency=normal"
            },
            "--",
            &title,
            &body,
        ],
    )?;
    Ok(())
}

pub struct Monitor {
    pub settings: Settings,
    pub records: BTreeMap<String, Record>,
    path: Option<PathBuf>,
    saved_at: u64,
}
impl Monitor {
    pub fn load() -> Self {
        let path = config::config_dir()
            .ok()
            .map(|d| d.join("battery-history.json"));
        let records = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            settings: Settings::load().unwrap_or_default(),
            records,
            path,
            saved_at: 0,
        }
    }
    pub fn save(&mut self, now: u64, force: bool) -> Result<()> {
        if (force || now.saturating_sub(self.saved_at) >= 60)
            && let Some(path) = &self.path
        {
            config::atomic_write(path, &serde_json::to_vec(&self.records)?)?;
            self.saved_at = now;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_title_and_body_use_one_selected_language() {
        use crate::i18n::Language;
        let alert = Alert {
            level: 10,
            band: 1,
            remaining: Some(90),
        };
        let (title, body) = notification_text(
            Language::English,
            "HyperX Cloud Alpha Wireless",
            &alert,
            false,
        );
        assert_eq!(title, "10 % · Low battery");
        assert!(body.contains("Estimated time remaining: about 1 h 30 min."));
        assert!(body.contains("Please charge your headset."));
        assert!(!body.contains("Rechargez"));
        let (title, body) = notification_text(
            Language::French,
            "HyperX Cloud Alpha Wireless",
            &alert,
            false,
        );
        assert_eq!(title, "10 % · Batterie faible");
        assert!(body.contains("Temps restant estimé : environ 1 h 30 min."));
        let unknown = Alert {
            level: 2,
            band: 3,
            remaining: None,
        };
        let (title, body) =
            notification_text(Language::English, "Exemple de notification", &unknown, true);
        assert_eq!(title, "Test — 2 % · Very low battery");
        assert!(body.contains("Notification example"));
        assert!(body.contains("not enough measurements"));
    }
    #[test]
    fn alerts_once_per_band_and_rearms_after_recharge() {
        let mut r = Record::default();
        let settings = Settings::default();
        for (now, level, expected) in [
            (0, 10, true),
            (15, 10, false),
            (75, 9, false),
            (135, 5, true),
            (195, 2, true),
        ] {
            let (_, a) = r.observe(now, Some(level), true, Some(false), &settings);
            assert_eq!(a.is_some(), expected);
            if let Some(a) = a {
                r.delivered(&a);
            }
        }
        assert!(
            r.observe(210, Some(1), true, Some(true), &settings)
                .1
                .is_none()
        );
        r.observe(225, Some(20), true, Some(true), &settings);
        assert!(
            r.observe(300, Some(10), true, Some(false), &settings)
                .1
                .is_some()
        );
    }
    #[test]
    fn estimates_only_observed_discharge_and_resets_after_gaps() {
        let mut r = Record::default();
        let settings = Settings::default();
        assert_eq!(r.observe(0, Some(15), true, Some(false), &settings).0, None);
        let mut remaining = None;
        for t in (60..=3000).step_by(60) {
            remaining = r
                .observe(t, Some(15 - (t / 600) as u8), true, Some(false), &settings)
                .0;
        }
        assert_eq!(remaining, Some(100));
        assert_eq!(
            r.observe(4000, Some(9), true, Some(false), &settings).0,
            None
        );
        assert_eq!(
            r.observe(4015, Some(9), true, Some(true), &settings).0,
            None
        );
        assert!(
            r.observe(4030, Some(1), false, Some(false), &settings)
                .1
                .is_none()
        );
        assert!(r.observe(4045, Some(1), true, None, &settings).1.is_none());
    }
    #[test]
    fn persisted_alert_does_not_repeat_on_restart() {
        let mut r = Record::default();
        let settings = Settings::default();
        let a = r
            .observe(100, Some(9), true, Some(false), &settings)
            .1
            .unwrap();
        r.delivered(&a);
        let mut restored: Record =
            serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(
            restored
                .observe(1000, Some(9), true, Some(false), &settings)
                .1
                .is_none()
        );
        assert!(
            restored
                .observe(
                    1100,
                    Some(5),
                    true,
                    Some(false),
                    &Settings {
                        enabled: false,
                        threshold: 10
                    }
                )
                .1
                .is_none()
        );
    }
}
