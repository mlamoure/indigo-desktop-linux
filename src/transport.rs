//! Indigo WebSocket v3. No HTTP redirects, query-string keys or session cookies.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{TcpStream, ToSocketAddrs},
    sync::mpsc::{Receiver, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{
    Error, HandshakeError, Message, WebSocket,
    client::IntoClientRequest,
    client_tls,
    http::{HeaderValue, header::AUTHORIZATION},
    stream::MaybeTlsStream,
};
use url::Url;

#[derive(Debug, PartialEq)]
pub enum Event {
    Connected,
    Offline(String),
    Upsert(String, Value),
    Remove(String, u64),
    Log(String),
    Tags(Vec<String>),
    Error(String),
}

const ROUTE: &str = "/v3/api/ws/full-feed";
const TYPES: [&str; 6] = [
    "indigo.Device",
    "indigo.Variable",
    "indigo.ActionGroup",
    "indigo.Trigger",
    "indigo.Schedule",
    "indigo.LogEvent",
];

/// Accept a TLS origin or the full feed URL. Keep credentials out of URLs and errors.
pub fn feed_url(endpoint: &str) -> Option<Url> {
    let mut url = Url::parse(endpoint.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "wss")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/" | ROUTE)
        || url.host().is_none()
    {
        return None;
    }
    url.set_scheme("wss").ok()?;
    url.set_path(ROUTE);
    Some(url)
}

// dictdiffer uses a dotted string for ordinary keys and arrays for mixed
// key/index paths (including tag changes and literal keys containing dots).
fn target<'a>(mut obj: &'a mut Value, path: &Value) -> Option<&'a mut Value> {
    match path {
        Value::String(path) if !path.is_empty() => {
            for key in path.split('.') {
                obj = obj.get_mut(key)?;
            }
        }
        Value::String(_) => {}
        Value::Array(parts) => {
            for part in parts {
                obj = match part {
                    Value::String(key) => obj.get_mut(key.as_str())?,
                    _ => obj.get_mut(usize::try_from(part.as_u64()?).ok()?)?,
                };
            }
        }
        _ => return None,
    }
    Some(obj)
}

fn apply_delta(obj: &mut Value, delta: &Value) -> Option<()> {
    for op in delta.as_array()? {
        let [action, path, payload] = op.as_array()?.as_slice() else {
            return None;
        };
        let dest = target(obj, path)?;
        match action.as_str()? {
            "change" => *dest = payload.as_array()?.get(1)?.clone(),
            action @ ("add" | "remove") => {
                for change in payload.as_array()? {
                    let [key, value] = change.as_array()?.as_slice() else {
                        return None;
                    };
                    match &mut *dest {
                        Value::Object(map) => {
                            if action == "add" {
                                map.insert(key.as_str()?.to_owned(), value.clone());
                            } else {
                                map.remove(key.as_str()?);
                            }
                        }
                        Value::Array(list) => {
                            let index = usize::try_from(key.as_u64()?).ok()?;
                            if action == "add" && index <= list.len() {
                                list.insert(index, value.clone());
                            } else if action == "remove" && index < list.len() {
                                list.remove(index);
                            } else {
                                return None;
                            }
                        }
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
    }
    Some(())
}

#[derive(Default)]
pub struct Feed {
    objects: HashMap<String, HashMap<u64, Value>>,
    tags: std::collections::BTreeSet<String>,
}

impl Feed {
    /// An invalid delta invalidates our local generation. Reconnect for a full
    /// snapshot instead of publishing partially patched controls.
    pub fn ingest(&mut self, frame: &Value) -> Option<Vec<Event>> {
        if frame.get("error").is_some() {
            // Server errors can echo arbitrary input. Do not forward raw frames.
            return Some(vec![Event::Error("Indigo rejected the request".into())]);
        }
        let Some(wire) = frame["objectType"].as_str() else {
            return Some(vec![]);
        };
        // The initial library arrives independently of devices. Indigo
        // represents a rename as deletion and addition of name-based keys.
        match (wire, frame["message"].as_str()) {
            ("indigo.server.tags", Some("refresh")) => {
                self.tags = frame["tags"].as_object()?.keys().cloned().collect();
            }
            ("indigo.Tag", Some("add")) => {
                self.tags
                    .insert(frame["objectDict"]["name"].as_str()?.to_owned());
            }
            ("indigo.Tag", Some("delete")) => {
                self.tags.remove(frame["objectId"].as_str()?);
            }
            _ => {}
        }
        if matches!(wire, "indigo.Tag" | "indigo.server.tags") {
            return Some(vec![Event::Tags(self.tags.iter().cloned().collect())]);
        }
        let base = wire.strip_suffix(".Folder").unwrap_or(wire);
        if !TYPES.contains(&base) {
            return Some(vec![]);
        }
        let kind = wire.strip_prefix("indigo.")?.replace('.', "");
        let mut events = Vec::new();
        let items = self.objects.entry(kind.clone()).or_default();
        match frame["message"].as_str()? {
            "refresh" | "add" => {
                let rows = if let Some(list) = frame.get("list") {
                    list.as_array()?.as_slice()
                } else {
                    std::slice::from_ref(frame.get("objectDict").or_else(|| frame.get("folder"))?)
                };
                let mut old = if frame.get("list").is_some() {
                    std::mem::take(items)
                } else {
                    HashMap::new()
                };
                for row in rows {
                    if kind == "LogEvent" {
                        let time = row["timeStamp"].as_str().unwrap_or("");
                        let source = row["typeStr"].as_str().unwrap_or("");
                        let msg = row["message"].as_str().or_else(|| row.as_str())?;
                        events.push(Event::Log(format!("{time}  {source}  {msg}")));
                    } else {
                        let id = row["id"].as_u64()?;
                        old.remove(&id);
                        items.insert(id, row.clone());
                        events.push(Event::Upsert(kind.clone(), row.clone()));
                    }
                }
                events.extend(old.into_keys().map(|id| Event::Remove(kind.clone(), id)));
            }
            "delete" => {
                let id = frame["objectId"].as_u64()?;
                items.remove(&id);
                events.push(Event::Remove(kind, id));
            }
            "patch" => {
                let id = frame["objectId"].as_u64()?;
                let mut row = items.get(&id)?.clone();
                apply_delta(&mut row, &frame["patch"])?;
                if row["id"].as_u64()? != id {
                    return None;
                }
                items.insert(id, row.clone());
                events.push(Event::Upsert(kind, row));
            }
            _ => {}
        }
        Some(events)
    }
}

enum Stop {
    Auth,
    Retry(&'static str),
    Exit,
}
type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
const LOST: Stop = Stop::Retry("Connection lost");
const INVALID: Stop = Stop::Retry("Unexpected Indigo response");

fn open(url: &Url, key: &HeaderValue) -> Result<Socket, Stop> {
    let mut req = url.as_str().into_client_request().map_err(|_| INVALID)?;
    req.headers_mut().insert(AUTHORIZATION, key.clone());
    let timeout = Duration::from_secs(8);
    let tcp = (
        url.host_str().ok_or(INVALID)?.trim_matches(['[', ']']),
        url.port_or_known_default().ok_or(INVALID)?,
    )
        .to_socket_addrs()
        .map_err(|_| Stop::Retry("Server name lookup failed"))?
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
        .ok_or(Stop::Retry("Cannot reach Indigo server"))?;
    tcp.set_read_timeout(Some(timeout)).map_err(|_| LOST)?;
    tcp.set_write_timeout(Some(timeout)).map_err(|_| LOST)?;
    let (mut socket, _) = client_tls(req, tcp).map_err(|e| match e {
        HandshakeError::Failure(Error::Http(res)) if matches!(res.status().as_u16(), 401 | 403) => {
            Stop::Auth
        }
        _ => Stop::Retry(
            "Secure WebSocket handshake failed. Check the server address and certificate",
        ),
    })?;
    let MaybeTlsStream::Rustls(tls) = socket.get_mut() else {
        return Err(INVALID);
    };
    tls.sock
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|_| LOST)?;
    Ok(socket)
}

fn send(socket: &mut Socket, msg: &Value) -> Result<(), Stop> {
    socket
        .send(Message::Text(msg.to_string().into()))
        .map_err(|_| LOST)
}

fn session(
    mut socket: Socket,
    events: &Sender<Event>,
    commands: &Receiver<Value>,
    delay: &mut u64,
) -> Result<(), Stop> {
    let mut feed = Feed::default();
    let mut authenticated = false;
    let mut subscribed = false;
    let mut last_rx = Instant::now();
    let started = last_rx;
    let mut probing = false;
    loop {
        if !subscribed && started.elapsed().as_secs() > 15 {
            return Err(Stop::Retry("Timed out waiting for Indigo v3"));
        }
        if subscribed {
            match commands.try_recv() {
                Ok(cmd) => send(&mut socket, &cmd)?,
                Err(TryRecvError::Disconnected) => return Err(Stop::Exit),
                Err(TryRecvError::Empty) => {}
            }
        }
        if last_rx.elapsed().as_secs() >= 40 {
            return Err(LOST);
        }
        if !probing && last_rx.elapsed().as_secs() >= 30 {
            send(&mut socket, &json!({"message":"ping","id":"probe"}))?;
            probing = true;
        }
        let message = match socket.read() {
            Ok(m) => m,
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(_) => return Err(LOST),
        };
        last_rx = Instant::now();
        probing = false;
        let text = match message {
            Message::Close(Some(c)) if u16::from(c.code) == 4401 => return Err(Stop::Auth),
            Message::Close(_) => return Err(LOST),
            Message::Text(text) => text,
            _ => continue,
        };
        let frame: Value = serde_json::from_str(text.as_str()).map_err(|_| INVALID)?;
        if !authenticated {
            if frame["message"] != "hello" || frame["protocol"] != 3 {
                return Err(INVALID);
            }
            *delay = 1;
            authenticated = true;
            send(
                &mut socket,
                &json!({"id":"initial","message":"subscribe","objectTypes":TYPES,"lineCount":250}),
            )?;
            continue;
        }
        if !subscribed {
            if frame.get("error").is_some()
                || frame["message"] != "reply"
                || !frame["subscribed"].as_array().is_some_and(|list| {
                    TYPES
                        .iter()
                        .all(|t| list.iter().any(|v| v.as_str() == Some(*t)))
                })
            {
                return Err(Stop::Retry("Indigo did not accept subscriptions"));
            }
            // Drop any pending requests from a previous connection. A new
            // generation starts empty, so no stale controls can be replayed.
            while commands.try_recv().is_ok() {}
            events.send(Event::Connected).map_err(|_| Stop::Exit)?;
            subscribed = true;
            continue;
        }
        let failure = match frame["message"].as_str() {
            Some("patch") => Stop::Retry("Device changes out of sync"),
            Some("refresh") => Stop::Retry("Invalid server inventory"),
            Some("add") => Stop::Retry("Invalid new item"),
            _ => INVALID,
        };
        for event in feed.ingest(&frame).ok_or(failure)? {
            events.send(event).map_err(|_| Stop::Exit)?;
        }
    }
}

pub fn run(endpoint: String, key: String, events: Sender<Event>, commands: Receiver<Value>) {
    let Some(url) = feed_url(&endpoint) else {
        let _ = events.send(Event::Offline(
            "Enter a secure https:// or wss:// server address".into(),
        ));
        return;
    };
    let Ok(mut auth) = HeaderValue::from_str(&format!("Bearer {}", key.trim())) else {
        let _ = events.send(Event::Offline("Invalid API key".into()));
        return;
    };
    if key.trim().is_empty() {
        let _ = events.send(Event::Offline("Missing API key".into()));
        return;
    }
    auth.set_sensitive(true);
    // The manifest enables only ring. rustls selects that provider automatically.
    let mut delay = 1;
    loop {
        match open(&url, &auth).and_then(|s| session(s, &events, &commands, &mut delay)) {
            Err(Stop::Auth) => {
                let _ = events.send(Event::Offline(
                    "Authentication failed. Check the API key".into(),
                ));
                return;
            }
            Err(Stop::Retry(reason)) => {
                if events
                    .send(Event::Offline(format!("{reason}. Retrying in {delay}s")))
                    .is_err()
                {
                    return;
                }
                thread::sleep(Duration::from_secs(delay));
                delay = (delay * 2).min(30);
            }
            _ => return,
        }
    }
}
