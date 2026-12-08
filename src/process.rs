//! Execute optional system backends without a shell or an unbounded wait.
use anyhow::{Context, Result, bail};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn run(program: &str, args: &[&str]) -> Result<String> {
    run_timeout(program, args, Duration::from_secs(8))
}

pub fn run_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<String> {
    let mut child = Command::new(resolve_program(program))
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Impossible de lancer {program}. Vérifiez son installation."))?;
    // Drain both pipes concurrently: a verbose backend must not deadlock.
    let mut stdout = child.stdout.take().context("stdout absent")?;
    let mut stderr = child.stderr.take().context("stderr absent")?;
    let out = thread::spawn(move || {
        let mut b = Vec::new();
        stdout.read_to_end(&mut b).map(|_| b)
    });
    let err = thread::spawn(move || {
        let mut b = Vec::new();
        stderr.read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "{program} ne répond pas (délai de {} s).",
                timeout.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(20));
    };
    let out = out
        .join()
        .map_err(|_| anyhow::anyhow!("Lecture stdout interrompue"))??;
    let err = err
        .join()
        .map_err(|_| anyhow::anyhow!("Lecture stderr interrompue"))??;
    if !status.success() {
        let detail = if err.is_empty() { &out } else { &err };
        bail!(
            "{program} ({status}): {}",
            String::from_utf8_lossy(detail).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

fn resolve_program(program: &str) -> std::path::PathBuf {
    if program == "headsetcontrol"
        && let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
        && parent
            .join("../libexec/hyperx-control/headsetcontrol")
            .is_file()
    {
        return parent.join("../libexec/hyperx-control/headsetcontrol");
    }
    program.into()
}

pub fn available(program: &str) -> bool {
    if resolve_program(program).is_absolute() && resolve_program(program).is_file() {
        return true;
    }

    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|p| {
            let p = p.join(program);
            std::fs::metadata(p).is_ok_and(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passes_arguments_literally_and_bounds_execution() {
        let text = run("/usr/bin/printf", &["%s", "$(id); `echo unsafe` $HOME"]).unwrap();
        assert_eq!(text, "$(id); `echo unsafe` $HOME");
        let start = Instant::now();
        assert!(run_timeout("/usr/bin/sleep", &["5"], Duration::from_millis(50)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
