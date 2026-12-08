use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const EQ_BANDS: usize = 10;
pub type EqGains = [f32; EQ_BANDS];
pub const EQ_FREQUENCIES: [f32; EQ_BANDS] = [
    32., 64., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
pub const EQ_LABELS: [&str; EQ_BANDS] = [
    "32 Hz", "64 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];
// Read from the seven user-supplied NGENUITY screenshots, using the -10/+10 dB
// grid. Rounded to 0.1 dB; visual accuracy is approximately 0.2 dB. These are
// transcriptions of curves, not vendor-exported DSP coefficients.
pub const NGENUITY_PRESETS: [(&str, EqGains); 7] = [
    ("Balanced", [0., 0., 0., 0., 0., 4.4, 0., 4.4, 0., 0.]),
    ("Bass Boost", [4.1, 4.1, 1.8, 0., 0., 0., 0., 0., 0., 0.]),
    ("Bass Cut", [-3.8, -3.8, -1.6, 0., 0., 0., 0., 0., 0., 0.]),
    ("Treble Boost", [0., 0., 0., 0., 0., 0., 1.9, 4.6, 4.7, 2.3]),
    (
        "Treble Cut",
        [0., 0., 0., 0., 0., 0., -2.1, -4.9, -4.9, -2.5],
    ),
    (
        "Voice Chat",
        [-8.5, -4.5, -1.1, 4., 7.2, 10., 5.7, 1.4, -7.5, -8.9],
    ),
    (
        "Gaming",
        [1.1, -1.5, -1.5, 0.9, 2., 3.4, 4.3, 2.5, 0., -2.8],
    ),
];
pub const LEGACY_EQ_FREQUENCIES: [f32; 15] = [
    50., 100., 156., 220., 311., 440., 622., 880., 1250., 1750., 2500., 3500., 5000., 10000.,
    20000.,
];

/// Preserve the shape when converting between fixed graphic EQ grids.
/// Outside the previous grid, extend its endpoint rather than inventing a boost.
pub fn resample_eq<const N: usize>(
    frequencies: &[f32],
    gains: &[f32],
    targets: &[f32; N],
) -> [f32; N] {
    std::array::from_fn(|i| {
        let f = targets[i];
        if f <= frequencies[0] {
            return gains[0];
        }
        for j in 1..frequencies.len() {
            if f <= frequencies[j] {
                let t = (f / frequencies[j - 1]).ln() / (frequencies[j] / frequencies[j - 1]).ln();
                return gains[j - 1] + t * (gains[j] - gains[j - 1]);
            }
        }
        gains[gains.len() - 1]
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub name: String,
    pub sink: Option<String>,
    pub source: Option<String>,
    pub volume: u8,
    pub mic_volume: u8,
    pub sidetone: u8,
    pub sleep_minutes: u8,
    pub voice_prompts: bool,
    pub eq: EqGains,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            version: 2,
            name: crate::i18n::t("Mon profil").into(),
            sink: None,
            source: None,
            volume: 35,
            mic_volume: 75,
            sidetone: 0,
            sleep_minutes: 20,
            voice_prompts: true,
            eq: NGENUITY_PRESETS[0].1,
        }
    }
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 2,
            "Version du profil non prise en charge : {}",
            self.version
        );
        ensure!(
            !self.name.trim().is_empty() && self.name.chars().count() <= 80,
            "Nom requis (80 caractères maximum)."
        );
        ensure!(
            self.volume <= 100 && self.mic_volume <= 100,
            "Le volume doit être compris entre 0 et 100 %."
        );
        ensure!(
            self.sidetone <= 128,
            "Le retour micro doit être compris entre 0 et 128."
        );
        ensure!(
            matches!(self.sleep_minutes, 0 | 10 | 20 | 30),
            "Veille : 0, 10, 20 ou 30 minutes."
        );
        ensure!(
            self.eq
                .iter()
                .all(|v| v.is_finite() && (-12. ..=12.).contains(v)),
            "Égaliseur : gains finis compris entre -12 et +12 dB."
        );
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        ensure!(
            fs::metadata(path)?.len() <= 64 * 1024,
            "Profil trop volumineux."
        );
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(path)?).context("Profil JSON invalide")?;
        // Preserve existing headset profiles created before the scope was narrowed.
        if let Some(fields) = data.as_object_mut() {
            fields.remove("rgb_color");
            fields.remove("rgb_brightness");
            if fields.get("version").is_none_or(|v| v.as_u64() == Some(1)) {
                if let Some(values) = fields.get("eq") {
                    let old: [f32; 15] = serde_json::from_value(values.clone())
                        .context("Ancienne courbe EQ invalide")?;
                    ensure!(
                        old.iter()
                            .all(|v| v.is_finite() && (-12. ..=12.).contains(v)),
                        "Égaliseur : gains finis compris entre -12 et +12 dB."
                    );
                    fields.insert(
                        "eq".into(),
                        serde_json::to_value(resample_eq(
                            &LEGACY_EQ_FREQUENCIES,
                            &old,
                            &EQ_FREQUENCIES,
                        ))?,
                    );
                }
                fields.insert("version".into(), serde_json::json!(2));
            }
        }
        let p: Self = serde_json::from_value(data).context("Profil JSON invalide")?;
        p.validate()?;
        Ok(p)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        atomic_write(path, &serde_json::to_vec_pretty(self)?)
    }
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(ProjectDirs::from("io", "community", "hyperx-control")
        .context("Dossier de configuration introuvable")?
        .config_dir()
        .to_owned())
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqLibrary {
    pub version: u32,
    pub presets: std::collections::BTreeMap<String, EqGains>,
    #[serde(default)]
    pub last_curve: Option<EqGains>,
}

impl Default for EqLibrary {
    fn default() -> Self {
        Self {
            version: 1,
            presets: Default::default(),
            last_curve: None,
        }
    }
}

impl EqLibrary {
    pub fn get(&self, name: &str) -> Option<EqGains> {
        self.presets
            .get(name)
            .copied()
            .or_else(|| NGENUITY_PRESETS.iter().find(|p| p.0 == name).map(|p| p.1))
    }

    pub fn is_factory(name: &str) -> bool {
        NGENUITY_PRESETS.iter().any(|p| p.0 == name)
    }

    pub fn entries(&self) -> Vec<(String, EqGains)> {
        NGENUITY_PRESETS
            .iter()
            .map(|(name, gains)| {
                (
                    (*name).into(),
                    self.presets.get(*name).copied().unwrap_or(*gains),
                )
            })
            .chain(
                self.presets
                    .iter()
                    .filter(|(name, _)| !Self::is_factory(name))
                    .map(|(name, gains)| (name.clone(), *gains)),
            )
            .collect()
    }

    pub fn matching_name(&self, gains: EqGains) -> Option<String> {
        self.entries()
            .into_iter()
            .find(|p| p.1 == gains)
            .map(|p| p.0)
    }

    pub fn path() -> Result<PathBuf> {
        Ok(config_dir()?.join("eq-presets.json"))
    }

    pub fn load_at(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        ensure!(
            fs::metadata(path)?.len() <= 128 * 1024,
            "Bibliothèque EQ trop volumineuse."
        );
        let library: Self =
            serde_json::from_slice(&fs::read(path)?).context("Bibliothèque EQ invalide")?;
        library.validate()?;
        Ok(library)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1,
            "Version de bibliothèque EQ non prise en charge."
        );
        ensure!(self.presets.len() <= 64, "Maximum : 64 préréglages EQ.");
        ensure!(
            self.last_curve
                .iter()
                .flatten()
                .all(|v| v.is_finite() && (-12. ..=12.).contains(v)),
            "Égaliseur : gains finis compris entre -12 et +12 dB."
        );
        for (name, gains) in &self.presets {
            ensure!(
                !name.trim().is_empty() && name.chars().count() <= 80,
                "Nom requis (80 caractères maximum)."
            );
            ensure!(
                gains
                    .iter()
                    .all(|v| v.is_finite() && (-12. ..=12.).contains(v)),
                "Égaliseur : gains finis compris entre -12 et +12 dB."
            );
        }
        Ok(())
    }

    pub fn save_at(&self, path: &Path) -> Result<()> {
        self.validate()?;
        atomic_write(path, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ngenuity_factory_curves_survive_customization_and_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("eq-presets.json");
        let mut library = EqLibrary::load_at(&path).unwrap();
        assert_eq!(library.entries().len(), 7);
        // The supplied Balanced capture has two raised bands, not a flat line.
        assert_eq!(
            library.get("Balanced").unwrap(),
            [0., 0., 0., 0., 0., 4.4, 0., 4.4, 0., 0.]
        );
        assert_eq!(library.get("Voice Chat").unwrap()[5], 10.);
        assert!(
            library
                .entries()
                .iter()
                .all(|(_, gains)| gains.iter().all(|g| (-10. ..=10.).contains(g)))
        );
        library.presets.insert("Balanced".into(), [1.; EQ_BANDS]);
        library.last_curve = Some([1.; EQ_BANDS]);
        library.save_at(&path).unwrap();
        let mut reloaded = EqLibrary::load_at(&path).unwrap();
        assert_eq!(reloaded.get("Balanced"), Some([1.; EQ_BANDS]));
        assert_eq!(reloaded.last_curve, Some([1.; EQ_BANDS]));
        assert_eq!(reloaded.entries().len(), 7);
        reloaded.presets.remove("Balanced");
        reloaded.save_at(&path).unwrap();
        assert_eq!(
            EqLibrary::load_at(&path).unwrap().get("Balanced"),
            Some(NGENUITY_PRESETS[0].1)
        );
        assert_eq!(
            EqLibrary::load_at(&path).unwrap().get("Bass Cut").unwrap()[0],
            -3.8
        );
    }
    #[test]
    fn migrates_old_fifteen_band_profiles_without_touching_original() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("v1.json");
        let old = serde_json::json!({"version":1,"name":"Ancien", "eq":[
            -6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.,-6.]});
        let bytes = serde_json::to_vec(&old).unwrap();
        fs::write(&file, &bytes).unwrap();
        let migrated = Profile::load(&file).unwrap();
        assert_eq!(migrated.version, 2);
        assert_eq!(migrated.eq, [-6.; EQ_BANDS]);
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let mapped = resample_eq(&[100., 400.], &[0., 8.], &[32., 100., 200., 400., 16000.]);
        assert_eq!(mapped, [0., 0., 4., 8., 8.]);
        let mut invalid = old;
        invalid["eq"][3] = serde_json::json!(13.);
        fs::write(&file, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(Profile::load(&file).is_err());
    }

    #[test]
    fn custom_equalizer_presets_are_persistent_and_validated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("eq-presets.json");
        let mut library = EqLibrary::load_at(&path).unwrap();
        library.presets.insert("../Basses".into(), [3.5; EQ_BANDS]);
        library.save_at(&path).unwrap();
        assert_eq!(
            EqLibrary::load_at(&path).unwrap().presets["../Basses"],
            [3.5; EQ_BANDS]
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let original = fs::read(&path).unwrap();
        library.presets.insert("Invalide".into(), [13.; EQ_BANDS]);
        assert!(library.save_at(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        library.presets.remove("Invalide");
        library.presets.remove("../Basses");
        library.save_at(&path).unwrap();
        assert!(EqLibrary::load_at(&path).unwrap().presets.is_empty());
    }
    #[test]
    fn rejects_invalid_and_future_profiles() {
        let mut p = Profile {
            version: 3,
            ..Default::default()
        };
        assert!(p.validate().is_err());
        p.version = 2;
        p.eq[3] = f32::NAN;
        assert!(p.validate().is_err());
        p.eq[3] = 13.;
        assert!(p.validate().is_err());
        p.eq[3] = 12.;
        p.sleep_minutes = 2;
        assert!(p.validate().is_err());
    }
    #[test]
    fn atomic_profile_roundtrip_and_no_path_from_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("profile.json");
        let p = Profile {
            name: "../../un nom libre".into(),
            eq: [2.; EQ_BANDS],
            ..Default::default()
        };
        p.save(&file).unwrap();
        assert_eq!(Profile::load(&file).unwrap().eq, p.eq);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let mut legacy = serde_json::to_value(&p).unwrap();
        legacy["rgb_color"] = serde_json::json!([232, 48, 71]);
        legacy["rgb_brightness"] = serde_json::json!(75);
        fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let migrated = Profile::load(&file).unwrap();
        assert_eq!(migrated.eq, p.eq);
        migrated.save(&file).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert!(saved.get("rgb_color").is_none());
        assert!(saved.get("rgb_brightness").is_none());
        legacy["unexpected"] = serde_json::json!(true);
        fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(Profile::load(&file).is_err());
    }
}
