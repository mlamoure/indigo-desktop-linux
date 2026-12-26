pub mod demo;
pub mod event_log;
pub mod model;
pub mod service;
pub mod transport;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    path::PathBuf,
    process::{Command as Process, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub endpoint: String,
    pub stay_connected: bool,
    pub rooms: BTreeMap<String, String>,
    pub levels: Vec<String>,
    pub switches: Vec<u64>,
    pub excluded: Vec<u64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            stay_connected: true,
            rooms: BTreeMap::new(),
            levels: Vec::new(),
            switches: Vec::new(),
            excluded: Vec::new(),
        }
    }
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub online: bool,
    pub status: String,
    pub items: Vec<Item>,
    pub logs: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub kind: String,
    pub name: String,
    pub category: String,
    pub room: String,
    pub level: String,
    pub folder: String,
    pub value: String,
    pub detail: String,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub can_enable: bool,
    #[serde(default)]
    pub can_tag: bool,
    #[serde(default)]
    pub rgb: Option<[u8; 3]>,
    pub power: Option<bool>,
    pub brightness: Option<u8>,
    pub pinned: bool,
    pub controllable: bool,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    Power {
        id: u64,
        on: bool,
    },
    Brightness {
        id: u64,
        value: u8,
    },
    Pin {
        id: u64,
    },
    Execute {
        id: u64,
    },
    Schedule {
        id: u64,
        enabled: bool,
    },
    DeviceEnabled {
        id: u64,
        enabled: bool,
    },
    Tag {
        id: u64,
        tag: String,
        add: bool,
    },
    Color {
        id: u64,
        red: u8,
        green: u8,
        blue: u8,
    },
}

pub fn runtime(demo: bool) -> Result<PathBuf> {
    let dir = PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR").context("Run from a Linux desktop session")?,
    )
    .join("indigo-desktop");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    Ok(dir.join(if demo { "demo.sock" } else { "live.sock" }))
}
pub fn session(demo: bool) -> Result<UnixStream> {
    let path = runtime(demo)?;
    if let Ok(s) = UnixStream::connect(&path) {
        return Ok(s);
    }
    let mut p = Process::new(std::env::current_exe()?);
    p.arg("--service");
    if demo {
        p.arg("--demo");
    }
    let mut child = p
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || child.wait());
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(30));
        if let Ok(s) = UnixStream::connect(&path) {
            return Ok(s);
        }
    }
    anyhow::bail!("Could not start Indigo session")
}
pub struct Client {
    socket: Mutex<UnixStream>,
    state: Arc<Mutex<Snapshot>>,
}
impl Client {
    pub fn connect(demo: bool) -> Result<Self> {
        let socket = session(demo)?;
        let reader = BufReader::new(socket.try_clone()?);
        let state = Arc::new(Mutex::new(Snapshot {
            status: "Connecting…".into(),
            ..Default::default()
        }));
        let shared = state.clone();
        thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(snapshot) = serde_json::from_str(&line) {
                    *shared.lock().unwrap() = snapshot;
                }
            }
            let mut s = shared.lock().unwrap();
            s.online = false;
            s.status = "Service disconnected · Reopen Indigo".into();
        });
        Ok(Self {
            socket: Mutex::new(socket),
            state,
        })
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }
    pub fn send(&self, cmd: Command) -> Result<()> {
        writeln!(
            self.socket.lock().unwrap(),
            "{}",
            serde_json::to_string(&cmd)?
        )?;
        Ok(())
    }
}
