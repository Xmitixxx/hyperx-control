use hyperx_control::config::Profile;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_hyperx-control")
}

#[test]
fn saved_language_applies_to_cli_help_and_new_profiles() {
    let temp = tempfile::tempdir().unwrap();
    let pref = temp.path().join("hyperx-control/language.json");
    hyperx_control::i18n::save_at(&pref, hyperx_control::i18n::Language::English).unwrap();
    let output = Command::new(bin())
        .arg("--help")
        .env("XDG_CONFIG_HOME", temp.path())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stdout).contains("HyperX headset control for Linux"));
    let profile = temp.path().join("english.json");
    let output = Command::new(bin())
        .args(["profile", "create"])
        .arg(&profile)
        .env("XDG_CONFIG_HOME", temp.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Profile created:"));
    assert_eq!(Profile::load(&profile).unwrap().name, "My profile");
}

#[test]
fn cli_validates_profiles_and_does_not_invoke_a_shell() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profile.json");
    assert!(
        Command::new(bin())
            .args(["profile", "create"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut profile = Profile::load(&path).unwrap();
    let marker = temp.path().join("must-not-exist");
    let sink = format!("sink;$(touch {})", marker.display());
    profile.sink = Some(sink.clone());
    profile.volume = 42;
    profile.save(&path).unwrap();
    let endpoints = serde_json::json!([{"index":1,"name":sink,"volume":{"left":{"value":32768}}}]);
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --format=json ]; then\ncat <<'JSON'\n{endpoints}\nJSON\nelse\nprintf '%s\\n' \"$@\" > \"$TEST_LOG\"\nfi\n"
    );
    let pactl = temp.path().join("pactl");
    fs::write(&pactl, script).unwrap();
    fs::set_permissions(&pactl, fs::Permissions::from_mode(0o755)).unwrap();
    let log = temp.path().join("command.log");
    let output = Command::new(bin())
        .args(["profile", "apply-audio"])
        .arg(&path)
        .env("PATH", format!("{}:/usr/bin:/bin", temp.path().display()))
        .env("TEST_LOG", &log)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        format!("set-sink-volume\n{sink}\n42%\n")
    );
    assert!(!marker.exists());
    profile.volume = 101;
    fs::write(&path, serde_json::to_string(&profile).unwrap()).unwrap();
    assert!(
        !Command::new(bin())
            .args(["profile", "check"])
            .arg(&path)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn disappeared_target_prevents_all_audio_profile_writes() {
    let temp = tempfile::tempdir().unwrap();
    let profile = Profile {
        sink: Some("headphones".into()),
        source: Some("unplugged-mic".into()),
        ..Default::default()
    };
    let path = temp.path().join("profile.json");
    profile.save(&path).unwrap();
    let script = "#!/bin/sh\nif [ \"$1\" = --format=json ]; then\nprintf '%s\\n' '[{\"index\":1,\"name\":\"headphones\"}]'\nelse\ntouch \"$TEST_LOG\"\nfi\n";
    let pactl = temp.path().join("pactl");
    fs::write(&pactl, script).unwrap();
    fs::set_permissions(&pactl, fs::Permissions::from_mode(0o755)).unwrap();
    let log = temp.path().join("must-not-exist");
    let result = Command::new(bin())
        .args(["profile", "apply-audio"])
        .arg(path)
        .env("PATH", format!("{}:/usr/bin:/bin", temp.path().display()))
        .env("TEST_LOG", &log)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!log.exists());
}
