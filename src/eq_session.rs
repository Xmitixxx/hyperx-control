use crate::{
    audio::{self, Equalizer},
    config::{self, EqGains},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, MetadataExt},
            net::{UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
pub enum Request {
    Status,
    Enable { sink: String, gains: EqGains },
    Disable,
}

#[derive(Serialize, Deserialize)]
pub struct Active {
    pub sink: String,
    pub master: String,
    pub gains: EqGains,
}

type Reply = std::result::Result<Option<Active>, String>;
const UNAVAILABLE: &str = "Service de l’égaliseur indisponible.";

fn directory() -> Result<PathBuf> {
    let config_dir = config::config_dir()?;
    let dir = if let Some(runtime) =
        directories::BaseDirs::new().and_then(|base| base.runtime_dir().map(PathBuf::from))
    {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        config_dir.hash(&mut hash);
        runtime.join(format!("hyperx-eq-{:016x}", hash.finish()))
    } else {
        config_dir.join("eq-session")
    };
    fs::create_dir_all(dir.parent().context(UNAVAILABLE)?)?;
    match DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let metadata = fs::symlink_metadata(&dir)?;
    // The local socket accepts control commands only from this user's directory.
    ensure!(
        metadata.is_dir()
            && metadata.mode() & 0o077 == 0
            && metadata.uid() == unsafe { libc::geteuid() },
        "{UNAVAILABLE}"
    );
    Ok(dir)
}

fn send<T: Serialize>(stream: &mut UnixStream, message: &T) -> Result<()> {
    serde_json::to_writer(&mut *stream, message)?;
    stream.write_all(b"\n")?;
    Ok(())
}

fn receive<T: DeserializeOwned>(stream: &UnixStream) -> Result<T> {
    let mut line = Vec::new();
    BufReader::new(stream)
        .take(16_384)
        .read_until(b'\n', &mut line)?;
    Ok(serde_json::from_slice(&line)?)
}

pub fn request(request: Request) -> Result<Option<Active>> {
    let socket = directory()?.join("control.sock");
    let start = || -> Result<()> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("eq-session")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe and detaches the helper from this terminal.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let mut child = command.spawn().context(UNAVAILABLE)?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    };
    let mut stream = match UnixStream::connect(&socket) {
        Ok(stream) => stream,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            if !matches!(request, Request::Enable { .. }) {
                return Ok(None);
            }
            start()?;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match UnixStream::connect(&socket) {
                    Ok(stream) => break stream,
                    Err(e) if Instant::now() >= deadline => return Err(e).context(UNAVAILABLE),
                    Err(_) => thread::sleep(Duration::from_millis(30)),
                }
            }
        }
        Err(e) => return Err(e).context(UNAVAILABLE),
    };
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    send(&mut stream, &request).context(UNAVAILABLE)?;
    receive::<Reply>(&stream)
        .context(UNAVAILABLE)?
        .map_err(anyhow::Error::msg)
}

pub fn serve() -> Result<()> {
    let dir = directory()?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))?;
    // Hold the lock until the audio graph and socket are both cleaned up.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            return Ok(());
        }
        return Err(error.into());
    }
    let socket = dir.join("control.sock");
    match fs::remove_file(&socket) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(&socket)?;
    let result = run(&listener);
    let _ = fs::remove_file(socket);
    result
}

fn run(listener: &UnixListener) -> Result<()> {
    listener.set_nonblocking(true)?;
    let mut eq = None;
    let mut last_request = Instant::now();
    let mut last_check = Instant::now();
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                last_request = Instant::now();
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                stream.set_write_timeout(Some(Duration::from_secs(2)))?;
                let reply = receive(&stream)
                    .and_then(|request| handle(&mut eq, request))
                    .map_err(|e| format!("{e:#}"));
                let _ = send(&mut stream, &reply);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if eq.is_none() && last_request.elapsed() >= Duration::from_secs(20) {
                    return Ok(());
                }
                if let Some(active) = &eq
                    && last_check.elapsed() >= Duration::from_secs(5)
                {
                    last_check = Instant::now();
                    if !audio::scan().is_ok_and(|state| {
                        state.sinks.iter().any(|sink| sink.name == active.name())
                    }) {
                        return Ok(());
                    }
                }
                thread::sleep(Duration::from_millis(30));
            }
            Err(e) => bail!(e),
        }
    }
}

fn handle(eq: &mut Option<Equalizer>, request: Request) -> Result<Option<Active>> {
    match request {
        Request::Enable { sink, gains } => {
            if let Some(active) = eq {
                active.disable()?;
            }
            *eq = None;
            *eq = Some(Equalizer::activate(&sink, gains)?);
        }
        Request::Disable => {
            if let Some(active) = eq {
                active.disable()?;
            }
            *eq = None;
        }
        Request::Status => {}
    }
    Ok(eq.as_ref().map(|active| Active {
        sink: active.name().into(),
        master: active.master().into(),
        gains: active.gains(),
    }))
}
