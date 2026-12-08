//! Opt-in live check against an isolated null sink; never targets a physical output.
//! Requires pactl and PipeWire (pw-cli), or PulseAudio with the SWH mbeq plugin.
use anyhow::{Context, Result, ensure};
use hyperx_control::{
    audio::{self, Equalizer},
    process,
};
use std::{
    fs::File,
    io::Write,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct LiveChild(Child);
impl Drop for LiveChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn amplitudes(master: &str) -> Result<[[f64; 2]; 2]> {
    let output = tempfile::NamedTempFile::new()?;
    let recording = LiveChild(
        Command::new("parec")
            .args([
                "--raw",
                "--volume=65536",
                "--latency-msec=50",
                "--format=float32le",
                "--rate=48000",
                "--channels=2",
                &format!("--device={master}.monitor"),
            ])
            .stdout(output.reopen()?)
            .stderr(Stdio::null())
            .spawn()?,
    );
    std::thread::sleep(Duration::from_millis(1500));
    drop(recording);
    let bytes = std::fs::read(output.path())?;
    let samples: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|s| f32::from_le_bytes(*s) as f64)
        .collect();
    ensure!(
        samples.len() > 48000,
        "Pas assez de signal enregistré : {} échantillons",
        samples.len()
    );
    // Discard startup and end transients; measure both stereo channels separately.
    let frames: Vec<_> = samples
        .as_chunks::<2>()
        .0
        .iter()
        .skip(24000)
        .take(24000)
        .collect();
    let mut result = [[0.; 2]; 2];
    for (channel, bands) in result.iter_mut().enumerate() {
        for (band, frequency) in [50., 1000.].iter().enumerate() {
            let (mut re, mut im) = (0., 0.);
            for (i, frame) in frames.iter().enumerate() {
                let phase = std::f64::consts::TAU * frequency * i as f64 / 48000.;
                re += frame[channel] * phase.cos();
                im += frame[channel] * phase.sin();
            }
            bands[band] = 2. * re.hypot(im) / frames.len() as f64;
        }
    }
    Ok(result)
}

fn main() -> Result<()> {
    let original = process::run("pactl", &["get-default-sink"])?;
    let sink = format!("hyperx_control_test_{}", std::process::id());
    let module = process::run(
        "pactl",
        &[
            "load-module",
            "module-null-sink",
            &format!("sink_name={sink}"),
        ],
    )?;
    let test: Result<()> = (|| {
        process::run("pactl", &["set-sink-volume", &sink, "100%"])?;
        process::run(
            "pactl",
            &["set-source-volume", &format!("{sink}.monitor"), "100%"],
        )?;
        let mut signal = tempfile::NamedTempFile::new()?;
        for i in 0..(48000 * 20) {
            let t = std::f64::consts::TAU * i as f64 / 48000.;
            for channel in 0..2 {
                let sample = (0.02 * (50. * t).sin()
                    + 0.02 * (1000. * t + channel as f64 * 0.7).sin())
                    as f32;
                signal.write_all(&sample.to_le_bytes())?;
            }
        }
        signal.flush()?;
        // Start on the master first to verify rerouting of existing applications.
        let _playback = LiveChild(
            Command::new("pacat")
                .args([
                    "--playback",
                    "--raw",
                    "--volume=65536",
                    "--latency-msec=50",
                    "--format=float32le",
                    "--rate=48000",
                    "--channels=2",
                    &format!("--device={sink}"),
                ])
                .stdin(File::open(signal.path())?)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
        );
        std::thread::sleep(Duration::from_millis(300));
        let eq = Equalizer::activate(&sink, [0.; hyperx_control::config::EQ_BANDS])?;
        let name = eq.name().to_owned();
        ensure!(
            audio::scan()?.sinks.iter().any(|e| e.name == name),
            "La sortie EQ est absente"
        );
        ensure!(
            process::run("pactl", &["get-default-sink"])? == original,
            "La sortie par défaut a changé"
        );
        let flat = amplitudes(&sink)?;
        println!("Référence : {flat:?}");
        drop(eq);
        for _ in 0..15 {
            if !audio::scan()?.sinks.iter().any(|e| e.name == name) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        ensure!(
            !audio::scan()?.sinks.iter().any(|e| e.name == name),
            "Le module EQ n'a pas été retiré"
        );
        let mut gains = [0.; hyperx_control::config::EQ_BANDS];
        gains[5] = -12.;
        let cut = Equalizer::activate(&sink, gains)?;
        let filtered = amplitudes(&sink)?;
        println!("Atténué : {filtered:?}");
        for channel in 0..2 {
            ensure!(flat[channel][1] > 0.001, "Signal de référence absent");
            let db = 20. * (filtered[channel][1] / flat[channel][1]).log10();
            let bass_db = 20. * (filtered[channel][0] / flat[channel][0]).log10();
            ensure!(
                (-14. ..=-10.).contains(&db),
                "Gain à 1 kHz incorrect : {db:.2} dB"
            );
            ensure!(
                bass_db.abs() < 1.,
                "Gain à 50 Hz incorrect : {bass_db:.2} dB"
            );
            println!("Canal {channel} : 1 kHz {db:.2} dB ; 50 Hz {bass_db:.2} dB");
        }
        drop(cut);
        let balanced = Equalizer::activate(&sink, hyperx_control::config::NGENUITY_PRESETS[0].1)?;
        let boosted = amplitudes(&sink)?;
        for channel in 0..2 {
            // Compare spectral balance, independent of automatic headroom gain.
            let relative = 20.
                * ((boosted[channel][1] / boosted[channel][0])
                    / (flat[channel][1] / flat[channel][0]))
                    .log10();
            ensure!(
                (4. ..=6.).contains(&relative),
                "Balanced ne renforce pas 1 kHz : {relative:.2} dB"
            );
            println!("Balanced canal {channel} : 1 kHz / 50 Hz {relative:+.2} dB");
        }
        drop(balanced);
        for (name, gains) in hyperx_control::config::NGENUITY_PRESETS {
            let preset = Equalizer::activate(&sink, gains)?;
            ensure!(
                audio::scan()?.sinks.iter().any(|e| e.name == preset.name()),
                "Préréglage absent : {name}"
            );
            drop(preset);
        }
        // Changing many presets must not accumulate stream-volume attenuation
        // or restore a stale playback target from the session manager.
        let neutral = Equalizer::activate(&sink, [0.; hyperx_control::config::EQ_BANDS])?;
        let restored = amplitudes(&sink)?;
        for channel in 0..2 {
            for band in 0..2 {
                let drift = 20. * (restored[channel][band] / flat[channel][band]).log10();
                ensure!(
                    drift.abs() < 0.5,
                    "Volume modifié après changements de préréglages : {drift:.2} dB"
                );
            }
        }
        drop(neutral);
        Ok(())
    })();
    // Always clean up the test sink, including when activation fails.
    let cleanup = process::run("pactl", &["unload-module", &module]);
    let now = process::run("pactl", &["get-default-sink"])?;
    if now != original {
        process::run("pactl", &["set-default-sink", &original])?;
    }
    cleanup.context("Nettoyage de la sortie de test")?;
    test?;
    println!(
        "EQ réel créé puis retiré sur une sortie de test isolée ; sortie par défaut conservée."
    );
    Ok(())
}
