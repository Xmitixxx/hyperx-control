use crate::config;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "en")]
    English,
}
static LANGUAGE: AtomicU8 = AtomicU8::new(0);
static ENGLISH: OnceLock<BTreeMap<String, String>> = OnceLock::new();
fn catalog() -> &'static BTreeMap<String, String> {
    ENGLISH.get_or_init(|| {
        serde_json::from_str(include_str!("../locales/en.json")).expect("embedded English catalog")
    })
}
pub fn set_language(language: Language) {
    LANGUAGE.store(u8::from(language == Language::English), Ordering::SeqCst);
}
pub fn current() -> Language {
    if LANGUAGE.load(Ordering::SeqCst) == 1 {
        Language::English
    } else {
        Language::French
    }
}
pub fn t(key: &str) -> &str {
    if current() == Language::English {
        catalog().get(key).map(String::as_str).unwrap_or(key)
    } else {
        key
    }
}
pub fn load_at(path: &Path) -> Result<Option<Language>> {
    if !path.exists() {
        return Ok(None);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preference {
        version: u8,
        language: Language,
    }
    let preference: Preference = serde_json::from_slice(&std::fs::read(path)?)?;
    anyhow::ensure!(
        preference.version == 1,
        "Unsupported language preference version"
    );
    Ok(Some(preference.language))
}
pub fn load() -> Result<Option<Language>> {
    load_at(&config::config_dir()?.join("language.json"))
}
pub fn save_at(path: &Path, language: Language) -> Result<()> {
    config::atomic_write(
        path,
        &serde_json::to_vec_pretty(&serde_json::json!({"version":1,"language":language}))?,
    )
}
pub fn save(language: Language) -> Result<()> {
    save_at(&config::config_dir()?.join("language.json"), language)
}

// Translate formatted application messages while preserving USB names, paths,
// numeric values and raw errors from external programs.
pub fn message(text: &str) -> String {
    translate(current(), text, 0)
}
pub fn translate(language: Language, text: &str, depth: usize) -> String {
    if language == Language::French || depth > 8 {
        return text.into();
    }
    if let Some(value) = catalog().get(text) {
        return value.clone();
    }
    for (source, target) in catalog() {
        if !source.contains('{') {
            continue;
        }
        let mut rest = text;
        let mut template = source.as_str();
        let mut values = Vec::new();
        let mut matches = true;
        while let Some(open) = template.find('{') {
            let prefix = &template[..open];
            let Some(after_prefix) = rest.strip_prefix(prefix) else {
                matches = false;
                break;
            };
            let Some(close) = template[open..].find('}').map(|n| n + open) else {
                matches = false;
                break;
            };
            template = &template[close + 1..];
            let next_literal = template.split('{').next().unwrap_or("");
            let end = if next_literal.is_empty() {
                after_prefix.len()
            } else if let Some(end) = after_prefix.find(next_literal) {
                end
            } else {
                matches = false;
                break;
            };
            values.push(translate(language, &after_prefix[..end], depth + 1));
            rest = &after_prefix[end..];
        }
        if matches && rest == template {
            let mut result = String::new();
            let mut remaining = target.as_str();
            for value in values {
                let Some(open) = remaining.find('{') else {
                    break;
                };
                let Some(close) = remaining[open..].find('}').map(|n| n + open) else {
                    break;
                };
                result.push_str(&remaining[..open]);
                result.push_str(&value);
                remaining = &remaining[close + 1..];
            }
            result.push_str(remaining);
            return result;
        }
    }
    // Error chains produced by anyhow retain their external diagnostics.
    if let Some((context, detail)) = text.split_once(": ") {
        return format!(
            "{}: {}",
            translate(language, context, depth + 1),
            translate(language, detail, depth + 1)
        );
    }
    text.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_launch_and_language_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("language.json");
        assert_eq!(load_at(&path).unwrap(), None);
        save_at(&path, Language::English).unwrap();
        assert_eq!(load_at(&path).unwrap(), Some(Language::English));
        save_at(&path, Language::French).unwrap();
        assert_eq!(load_at(&path).unwrap(), Some(Language::French));
        std::fs::write(&path, r#"{"version":1,"language":"invalid"}"#).unwrap();
        assert!(load_at(&path).is_err());
    }
    #[test]
    fn translates_formatted_messages_and_preserves_device_values() {
        assert_eq!(translate(Language::English, "20 minutes", 0), "20 minutes");
        assert_eq!(
            translate(
                Language::English,
                "Version du profil non prise en charge : 3",
                0
            ),
            "Unsupported profile version: 3"
        );
        assert_eq!(
            translate(Language::English, "Réglage audio appliqué.", 0),
            "Audio setting applied."
        );
        assert_eq!(
            translate(Language::English, "HyperX Cloud Alpha Wireless", 0),
            "HyperX Cloud Alpha Wireless"
        );
        assert_eq!(
            translate(Language::French, "Batterie faible", 0),
            "Batterie faible"
        );
    }
}
