//! One per-user broker. Only the broker reads the key or writes to Indigo.
use crate::{
    Command, Config, Item, Snapshot, model, runtime,
    transport::{self, Event},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::OpenOptionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command as Process,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn config_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("Missing home directory")?;
    Ok(std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(home).join(".config"))
        .join("indigo-desktop"))
}
fn key(endpoint: &str) -> Result<String> {
    ensure!(
        transport::feed_url(endpoint).is_some(),
        "Check server URL in Settings → Connection"
    );
    let r = Process::new("secret-tool")
        .args([
            "lookup",
            "application",
            "indigo-desktop",
            "server",
            endpoint,
        ])
        .output()
        .context("Install secret-tool")?;
    ensure!(
        r.status.success() && !r.stdout.is_empty(),
        "Unlock your keyring or enter an API key in Settings → Connection"
    );
    Ok(String::from_utf8(r.stdout)?.trim().to_owned())
}
type Pins = BTreeMap<String, BTreeSet<u64>>;
fn pin(path: &Path, endpoint: &str, id: u64) -> Result<bool> {
    let mut all: Pins = if path.try_exists()? {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        Pins::new()
    };
    let set = all.entry(endpoint.to_owned()).or_default();
    let pinned = set.insert(id);
    if !pinned {
        set.remove(&id);
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("new");
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    serde_json::to_writer(&mut f, &all)?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    Ok(pinned)
}
pub fn validated(snapshot: &Snapshot, cmd: &Command) -> Option<Value> {
    if !snapshot.online {
        return None;
    }
    let find = |id, kind: &str| snapshot.items.iter().find(|d| d.id == id && d.kind == kind);
    let control = |id| find(id, "Device").filter(|d| d.controllable && d.enabled != Some(false));
    match *cmd {
        Command::Power { id, on } => {
            let d = control(id)?;
            let message = if on {
                "indigo.device.turnOn"
            } else {
                "indigo.device.turnOff"
            };
            (d.power.is_some() && matches!(d.category.as_str(), "Light" | "Switch" | "Relay"))
                .then(|| json!({"message":message,"objectId":id}))
        }
        Command::Brightness { id, value } => {
            let d = control(id)?;
            (d.category=="Light" && d.brightness.is_some() && (1..=100).contains(&value))
                .then(||json!({"message":"indigo.dimmer.setBrightness","objectId":id,"parameters":{"value":value}}))
        }
        Command::Color {
            id,
            red,
            green,
            blue,
        } => {
            let d = control(id)?;
            (d.category == "Light"
                && d.rgb.is_some()
                && [red, green, blue].into_iter().all(|v| v <= 100))
            .then(|| {
                json!({"message":"indigo.dimmer.setColorLevels","objectId":id,
                    "parameters":{"redLevel":red,"greenLevel":green,"blueLevel":blue}})
            })
        }
        Command::Schedule { id, enabled } | Command::DeviceEnabled { id, enabled } => {
            let (kind, message) = if matches!(cmd, Command::Schedule { .. }) {
                ("Schedule", "indigo.schedule.enable")
            } else {
                ("Device", "indigo.device.enable")
            };
            let d = find(id, kind)?;
            let allowed = if kind == "Device" {
                d.can_enable && d.category != "Sensor"
            } else {
                d.controllable
            };
            (allowed && d.enabled == Some(!enabled))
                .then(|| json!({"message":message,"objectId":id,"parameters":{"value":enabled}}))
        }
        Command::Tag { id, ref tag, add } => {
            let d = find(id, "Device")?;
            // Do not create tags, remove protection or accept names absent
            // from the current connection's tag library.
            let message = if add {
                "indigo.device.add_tag"
            } else {
                "indigo.device.remove_tag"
            };
            (d.can_tag
                && d.category != "Sensor"
                && !model::protected_tag(tag)
                && snapshot.tags.contains(tag)
                && d.tags.contains(tag) != add)
                .then(|| json!({"message":message,"objectId":id,"parameters":{"tag":tag}}))
        }
        Command::Execute { id } => find(id, "ActionGroup")
            .filter(|d| d.controllable)
            .map(|_| json!({"message":"indigo.actionGroup.execute","objectId":id})),
        Command::Pin { .. } => None,
    }
}
fn simulate(state: &mut Snapshot, cmd: Command) {
    let (id, kind) = match cmd {
        Command::Power { id, .. }
        | Command::Brightness { id, .. }
        | Command::DeviceEnabled { id, .. }
        | Command::Color { id, .. }
        | Command::Tag { id, .. } => (id, "Device"),
        Command::Schedule { id, .. } => (id, "Schedule"),
        Command::Execute { id } => (id, "ActionGroup"),
        Command::Pin { .. } => return,
    };
    let Some(d) = state
        .items
        .iter_mut()
        .find(|d| d.id == id && d.kind == kind)
    else {
        return;
    };
    match cmd {
        Command::Power { on, .. } => {
            d.power = Some(on);
            if on && d.brightness == Some(0) {
                d.brightness = Some(100)
            }
        }
        Command::Brightness { value, .. } => {
            d.power = Some(true);
            d.brightness = Some(value)
        }
        Command::Color {
            red, green, blue, ..
        } => {
            d.rgb = Some([red, green, blue]);
            for (key, level) in [
                ("redLevel", red),
                ("greenLevel", green),
                ("blueLevel", blue),
            ] {
                d.states.insert(key.into(), json!(level));
            }
        }
        Command::Schedule { enabled, .. } => {
            d.enabled = Some(enabled);
            d.value = if enabled { "Enabled" } else { "Disabled" }.into();
        }
        Command::DeviceEnabled { enabled, .. } => {
            d.enabled = Some(enabled);
            d.controllable = enabled && d.power.is_some();
        }
        Command::Tag { tag, add, .. } => {
            if add {
                d.tags.push(tag);
            } else {
                d.tags.retain(|t| t != &tag);
            }
            model::assign_location(d, &Config::default());
        }
        _ => {}
    }
    if let Some(level) = d.brightness {
        d.states.insert(
            "brightnessLevel".into(),
            json!(if d.power == Some(true) { level } else { 0 }),
        );
    }
    if let Some(on) = d.power {
        d.states.insert("onOffState".into(), json!(on));
        d.value = if d.enabled == Some(false) {
            "Disabled".into()
        } else if on {
            d.brightness.map(|v| format!("{v}%")).unwrap_or("On".into())
        } else {
            "Off".into()
        }
    }
    state
        .logs
        .push(format!("Demo  {}  {}  {}", d.kind, d.name, d.value));
}

#[derive(Default)]
struct Cache {
    items: BTreeMap<(String, u64), (Item, u64)>,
    folders: BTreeMap<(String, u64), String>,
}
impl Cache {
    fn update(&mut self, e: Event, cfg: &Config, state: &mut Snapshot) {
        match e {
            Event::Connected => {
                *self = Self::default();
                *state = Snapshot {
                    online: true,
                    status: "Connected".into(),
                    ..Default::default()
                }
            }
            Event::Offline(reason) => {
                state.online = false;
                state.status = reason
            }
            Event::Error(reason) => state.status = reason,
            Event::Log(line) => state.logs.push(line),
            Event::Tags(tags) => state.tags = tags,
            Event::Remove(k, id) => {
                self.folders.remove(&(k.clone(), id));
                self.items.remove(&(k, id));
            }
            Event::Upsert(k, obj) => {
                if let Some(id) = obj["id"].as_u64() {
                    let key = (k.clone(), id);
                    if k.ends_with("Folder") {
                        self.folders
                            .insert(key, obj["name"].as_str().unwrap_or_default().to_string());
                    } else if let Some(item) = model::item(&k, &obj, cfg) {
                        self.items
                            .insert(key, (item, obj["folderId"].as_u64().unwrap_or_default()));
                    } else {
                        self.items.remove(&key);
                    }
                }
            }
        }
    }
    fn snapshot(&self, pins: &BTreeSet<u64>) -> Vec<Item> {
        self.items
            .values()
            .map(|(item, folder)| {
                let mut d = item.clone();
                d.folder = self
                    .folders
                    .get(&(format!("{}Folder", d.kind), *folder))
                    .cloned()
                    .unwrap_or_default();
                d.pinned = d.kind == "Device" && pins.contains(&d.id);
                d
            })
            .collect()
    }
}
enum Input {
    Request(Command),
    Closed(u64),
}
fn read_client(socket: UnixStream, id: u64, tx: mpsc::Sender<Input>) {
    for line in BufReader::new(socket).lines().map_while(Result::ok) {
        if let Ok(cmd) = serde_json::from_str(&line)
            && tx.send(Input::Request(cmd)).is_err()
        {
            break;
        }
    }
    let _ = tx.send(Input::Closed(id));
}
fn start(path: &Path, events: mpsc::Sender<Event>, cmd: mpsc::Receiver<Value>) -> Result<Config> {
    let cfg: Config = serde_json::from_slice(
        &fs::read(path).context("Open Settings → Connection to set up Indigo")?,
    )
    .context("Invalid Indigo configuration")?;
    let secret = key(&cfg.endpoint)?;
    let endpoint = cfg.endpoint.clone();
    thread::spawn(move || transport::run(endpoint, secret, events, cmd));
    Ok(cfg)
}

pub fn idle_expired(config: &Config, demo: bool, idle: Duration) -> bool {
    (demo || !config.stay_connected) && idle >= Duration::from_secs(60)
}

pub fn run(demo: bool) -> Result<()> {
    let path = runtime(demo)?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    if fs2::FileExt::try_lock_exclusive(&guard).is_err() {
        return Ok(());
    }
    if path.try_exists()? {
        fs::remove_file(&path)?
    }
    let listener = UnixListener::bind(&path)?;
    listener.set_nonblocking(true)?;
    let cfg_path = config_dir()?.join("config.json");
    let pins_path = config_dir()?.join("pins.json");
    let (tx, rx) = mpsc::channel();
    let mut clients = BTreeMap::new();
    let mut next_id = 0;
    let mut idle = Instant::now();
    let modified = || cfg_path.metadata().and_then(|m| m.modified()).ok();
    'reload: loop {
        let version = modified();
        let (events, feed) = mpsc::channel();
        let (commands, wire) = mpsc::channel();
        let mut state = Snapshot {
            status: "Connecting…".into(),
            ..Default::default()
        };
        let mut cache = Cache::default();
        let cfg = if demo {
            state = crate::demo::snapshot();
            Config::default()
        } else {
            start(&cfg_path, events, wire).unwrap_or_else(|e| {
                state.status = e.to_string();
                // An unconfigured or locked session has no live feed to retain.
                Config {
                    stay_connected: false,
                    ..Config::default()
                }
            })
        };
        let mut pins = fs::read(&pins_path)
            .ok()
            .and_then(|s| serde_json::from_slice::<Pins>(&s).ok())
            .and_then(|mut p| p.remove(&cfg.endpoint))
            .unwrap_or_default();
        let mut dirty = true;
        loop {
            if !demo && version != modified() {
                continue 'reload;
            }
            while let Ok((socket, _)) = listener.accept() {
                socket.set_write_timeout(Some(Duration::from_secs(2)))?;
                let read = socket.try_clone()?;
                next_id += 1;
                let id = next_id;
                let sender = tx.clone();
                thread::spawn(move || read_client(read, id, sender));
                clients.insert(id, socket);
                dirty = true;
            }
            if !clients.is_empty() {
                idle = Instant::now()
            } else if idle_expired(&cfg, demo, idle.elapsed()) {
                break 'reload;
            }
            let mut update = false;
            for event in feed.try_iter().take(10000) {
                cache.update(event, &cfg, &mut state);
                update = true
            }
            if update {
                state.items = cache.snapshot(&pins);
                dirty = true
            }
            for input in rx.try_iter().take(100) {
                let cmd = match input {
                    Input::Closed(id) => {
                        clients.remove(&id);
                        continue;
                    }
                    Input::Request(c) => c,
                };
                if let Command::Pin { id } = cmd {
                    if let Some(d) = state
                        .items
                        .iter_mut()
                        .find(|d| d.id == id && d.kind == "Device")
                    {
                        if demo {
                            d.pinned = !d.pinned
                        } else {
                            match pin(&pins_path, &cfg.endpoint, id) {
                                Ok(on) => {
                                    d.pinned = on;
                                    if on {
                                        pins.insert(id);
                                    } else {
                                        pins.remove(&id);
                                    }
                                }
                                Err(_) => state.status = "Could not save pins".into(),
                            }
                        }
                        dirty = true;
                    }
                } else if let Some(mut msg) = validated(&state, &cmd) {
                    if demo {
                        simulate(&mut state, cmd);
                        dirty = true
                    } else {
                        next_id += 1;
                        msg["id"] = json!(format!("ui-{next_id}"));
                        if commands.send(msg).is_err() {
                            state.online = false;
                            state.status = "Disconnected".into();
                            dirty = true
                        }
                    }
                }
            }
            if dirty {
                if state.logs.len() > 500 {
                    state.logs.drain(..state.logs.len() - 500);
                }
                let mut buf = serde_json::to_vec(&state)?;
                buf.push(b'\n');
                clients.retain(|_, s| s.write_all(&buf).is_ok());
                dirty = false;
            }
            thread::sleep(Duration::from_millis(125));
        }
    }
    fs::remove_file(path)?;
    Ok(())
}
