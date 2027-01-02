//! Discord Rich Presence over Discord's local IPC (a Unix socket on Linux, a
//! named pipe on Windows). Runs on its own thread; every command is sent and
//! its reply read before the next one, so one blocking connection is enough.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::player::{allowed_image_url, PlayerState};

const APPLICATION_ID: &str = "1558206362809274408";
const FALLBACK_ART_KEY: &str = "yt-music-discord-rpc";
const PLAYING_ART_KEY: &str = "yt-music-playing";
const PAUSED_ART_KEY: &str = "yt-music-paused";
const POSITION_REFRESH: Duration = Duration::from_secs(5);
const RECONNECT: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 1024 * 1024;

trait Ipc: Read + Write + Send {}
impl<T: Read + Write + Send> Ipc for T {}

type Candidates = Box<dyn Fn() -> Vec<PathBuf> + Send>;

enum Msg {
    Update(PlayerState),
    Clear,
    Shutdown(Sender<()>),
}

pub struct Discord {
    tx: Sender<Msg>,
}

impl Discord {
    pub fn start() -> Self {
        Self::start_with(Box::new(ipc_candidates))
    }

    fn start_with(candidates: Candidates) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || Worker::new(candidates).run(rx))
            .expect("start Discord thread");
        Self { tx }
    }

    pub fn update(&self, state: PlayerState) {
        let _ = self.tx.send(Msg::Update(state));
    }

    pub fn clear(&self) {
        let _ = self.tx.send(Msg::Clear);
    }

    /// Clear the activity before the app exits. Waits at most a second.
    pub fn shutdown(&self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        if self.tx.send(Msg::Shutdown(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(Duration::from_secs(1));
        }
    }
}

struct Worker {
    candidates: Candidates,
    conn: Option<Box<dyn Ipc>>,
    enabled: bool,
    published: bool,
    desired: Option<Value>,
    last_key: String,
    last_update: Option<Instant>,
    last_position: f64,
    current_track_id: String,
    activity_started_at_ms: u64,
    next_attempt: Option<Instant>,
}

impl Worker {
    fn new(candidates: Candidates) -> Self {
        Self {
            candidates,
            conn: None,
            enabled: false,
            published: false,
            desired: None,
            last_key: String::new(),
            last_update: None,
            last_position: 0.0,
            current_track_id: String::new(),
            activity_started_at_ms: 0,
            next_attempt: None,
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            match rx.recv_timeout(RECONNECT) {
                Ok(Msg::Update(state)) => self.update(&state),
                Ok(Msg::Clear) => self.clear(),
                Ok(Msg::Shutdown(ack)) => {
                    self.clear();
                    let _ = ack.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.clear();
                    return;
                }
            }
            self.connect_if_needed();
        }
    }

    fn connect_if_needed(&mut self) {
        if !self.enabled || self.conn.is_some() {
            return;
        }
        if self.next_attempt.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.next_attempt = Some(Instant::now() + RECONNECT);
        for path in (self.candidates)() {
            let Some(mut conn) = open(&path) else { continue };
            match handshake(conn.as_mut()) {
                Ok(()) => {
                    crate::debug!("Discord: connected to {}", path.display());
                    self.conn = Some(conn);
                    self.published = false;
                    self.publish();
                    return;
                }
                Err(e) => crate::debug!("Discord: handshake on {} failed: {e}", path.display()),
            }
        }
    }

    fn disconnect(&mut self) {
        self.conn = None;
        self.published = false;
    }

    fn publish(&mut self) {
        if !self.enabled {
            return;
        }
        let Some(conn) = self.conn.as_mut() else { return };
        let request = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": self.desired.clone().unwrap_or(Value::Null),
            },
            "nonce": nonce(),
        });
        match send_command(conn.as_mut(), &request) {
            Ok(()) => self.published = self.desired.is_some(),
            Err(e) => {
                crate::debug!("Discord: connection lost: {e}");
                self.disconnect();
            }
        }
    }

    fn update(&mut self, player: &PlayerState) {
        if !player.discord_enabled {
            if self.enabled {
                self.clear();
            }
            return;
        }
        if !self.enabled {
            self.enabled = true;
            self.next_attempt = None;
        }
        let status = player.status.as_str();
        if player.id.is_empty() || status == "Stopped" {
            self.current_track_id.clear();
            self.activity_started_at_ms = 0;
        } else if player.id != self.current_track_id {
            self.current_track_id = player.id.clone();
            self.activity_started_at_ms = now_ms();
        }
        let next = self.activity(player);
        let key = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            player.id,
            status,
            player.title,
            player.artist,
            album_art(player).unwrap_or_default(),
            player.duration.round() as i64
        );
        let elapsed = match self.last_update {
            Some(t) if status == "Playing" => t.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        let expected = self.last_position + elapsed;
        let changed = key != self.last_key
            || (self.last_update.is_some() && (player.position - expected).abs() > 1.5)
            || (status == "Playing"
                && self.last_update.is_some_and(|t| t.elapsed() >= POSITION_REFRESH));
        if changed {
            self.last_key = key;
            self.last_position = player.position;
            self.last_update = Some(Instant::now());
            self.desired = next;
        }
        if self.conn.is_none() {
            // Publishes the desired activity once Discord is ready.
            self.connect_if_needed();
        } else if changed && (self.desired.is_some() || self.published) {
            self.publish();
        }
    }

    fn activity(&self, player: &PlayerState) -> Option<Value> {
        let title = player.title.trim();
        if player.id.is_empty() || title.is_empty() || player.status == "Stopped" {
            return None;
        }
        let (position, duration) = (player.position, player.duration);
        let valid_position = position.is_finite() && (0.0..1e9).contains(&position);
        let valid_duration = duration.is_finite() && duration > 0.0 && duration < 1e9;
        // A fixed start timestamp keeps Discord's own clock stable. The song
        // position is text because Discord can't pause its progress bar.
        if !valid_position || !valid_duration || position > duration {
            return None;
        }
        let artist = player.artist.trim();
        let artist = if artist.is_empty() { "Unknown artist" } else { artist };
        let progress = format!(" · {} / {}", track_time(position), track_time(duration));
        let room = 128usize.saturating_sub(progress.chars().count());
        let details = if title.chars().count() < 2 {
            "Unknown track".to_string()
        } else {
            left(title, 128)
        };
        Some(json!({
            "type": 2,
            "name": "YT Music",
            "details": details,
            "state": format!("{}{}", left(artist, room), progress),
            "details_url": format!("https://music.youtube.com/watch?v={}", player.id),
            "assets": {
                "large_image": album_art(player).unwrap_or_else(|| FALLBACK_ART_KEY.to_string()),
                "large_text": left(title, 128),
                "small_image": if player.status == "Playing" { PLAYING_ART_KEY } else { PAUSED_ART_KEY },
                "small_text": player.status,
            },
            "timestamps": { "start": self.activity_started_at_ms },
        }))
    }

    fn clear(&mut self) {
        if self.conn.is_some() && self.published {
            self.desired = None;
            self.publish();
        }
        self.enabled = false;
        self.disconnect();
        self.last_key.clear();
        self.last_update = None;
        self.current_track_id.clear();
        self.activity_started_at_ms = 0;
    }
}

fn album_art(player: &PlayerState) -> Option<String> {
    player
        .discord_artwork
        .iter()
        .find_map(|raw| allowed_image_url(raw))
        .map(|url| url.to_string())
}

fn track_time(value: f64) -> String {
    let seconds = value.floor() as i64;
    let (hours, minutes, rest) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{}:{rest:02}", seconds / 60)
    }
}

fn left(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn nonce() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

// ------------------------------------------------------------------ framing

fn write_frame(conn: &mut dyn Ipc, opcode: u32, payload: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(8 + payload.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    conn.write_all(&frame)?;
    conn.flush()
}

fn read_frame(conn: &mut dyn Ipc) -> io::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; 8];
    conn.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; length];
    conn.read_exact(&mut body)?;
    Ok((opcode, body))
}

/// Read until a normal message (opcode 1) arrives. Answers pings on the way.
fn read_message(conn: &mut dyn Ipc) -> io::Result<Value> {
    for _ in 0..16 {
        let (opcode, body) = read_frame(conn)?;
        match opcode {
            // Discord expects its ping payload returned unchanged.
            3 => write_frame(conn, 4, &body)?,
            2 => return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "closed by Discord")),
            1 => return Ok(serde_json::from_slice(&body).unwrap_or(Value::Null)),
            _ => {}
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "no reply"))
}

fn handshake(conn: &mut dyn Ipc) -> io::Result<()> {
    let hello = json!({ "v": 1, "client_id": APPLICATION_ID });
    write_frame(conn, 0, hello.to_string().as_bytes())?;
    for _ in 0..4 {
        if read_message(conn)?["evt"] == "READY" {
            return Ok(());
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "no READY"))
}

fn send_command(conn: &mut dyn Ipc, request: &Value) -> io::Result<()> {
    write_frame(conn, 1, request.to_string().as_bytes())?;
    read_message(conn).map(|_| ())
}

// ------------------------------------------------------------------ platform

#[cfg(unix)]
fn ipc_candidates() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    for name in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(value) = std::env::var_os(name).filter(|v| !v.is_empty()) {
            let path = PathBuf::from(value);
            if !bases.contains(&path) {
                bases.push(path);
            }
        }
    }
    bases.push(PathBuf::from("/tmp"));
    let mut found = Vec::new();
    for base in bases {
        // Plain Discord, then the Flatpak and Snap builds.
        for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
            for index in 0..10 {
                let path = base.join(sub).join(format!("discord-ipc-{index}"));
                if path.exists() {
                    found.push(path);
                }
            }
        }
    }
    found
}

#[cfg(windows)]
fn ipc_candidates() -> Vec<PathBuf> {
    (0..10)
        .map(|index| PathBuf::from(format!(r"\\.\pipe\discord-ipc-{index}")))
        .collect()
}

#[cfg(unix)]
fn open(path: &std::path::Path) -> Option<Box<dyn Ipc>> {
    let stream = std::os::unix::net::UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    Some(Box::new(stream))
}

#[cfg(windows)]
fn open(path: &std::path::Path) -> Option<Box<dyn Ipc>> {
    let pipe = std::fs::OpenOptions::new().read(true).write(true).open(path).ok()?;
    Some(Box::new(pipe))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn next_activity(client: &mut UnixStream) -> Value {
        let (opcode, body) = read_frame(client).expect("frame");
        assert_eq!(opcode, 1);
        let message: Value = serde_json::from_slice(&body).unwrap();
        // Reply like Discord does, so the worker moves on.
        let reply = json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": message["nonce"] });
        write_frame(client, 1, reply.to_string().as_bytes()).unwrap();
        message["args"]["activity"].clone()
    }

    #[test]
    fn presence_updates() {
        let dir = std::env::temp_dir().join(format!("ytmd-discord-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("discord-ipc-0");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let path = socket.clone();
        let presence = Discord::start_with(Box::new(move || vec![path.clone()]));

        let mut track = PlayerState {
            discord_enabled: true,
            id: "abcdefghijk".into(),
            title: "A test song".into(),
            artist: "Test artist".into(),
            status: "Playing".into(),
            position: 10.0,
            duration: 120.0,
            ..Default::default()
        };
        presence.update(track.clone());
        let (mut client, _) = listener.accept().unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();

        let (opcode, body) = read_frame(&mut client).unwrap();
        assert_eq!(opcode, 0);
        let hello: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(hello["client_id"], APPLICATION_ID);
        let ready = json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} });
        write_frame(&mut client, 1, ready.to_string().as_bytes()).unwrap();

        let playing = next_activity(&mut client);
        assert_eq!(playing["type"], 2);
        assert_eq!(playing["name"], "YT Music");
        assert_eq!(playing["details"], "A test song");
        assert_eq!(playing["state"], "Test artist · 0:10 / 2:00");
        assert_eq!(playing["assets"]["small_image"], "yt-music-playing");
        assert_eq!(playing["assets"]["small_text"], "Playing");
        assert_eq!(playing["assets"]["large_image"], "yt-music-discord-rpc");
        let start = playing["timestamps"]["start"].clone();
        assert!(start.as_f64().unwrap() > 1e12);
        assert!(playing["timestamps"].get("end").is_none());

        track.discord_artwork = vec!["https://lh3.googleusercontent.com/cover=w1200".into()];
        presence.update(track.clone());
        let with_art = next_activity(&mut client);
        assert_eq!(with_art["assets"]["large_image"], "https://lh3.googleusercontent.com/cover=w1200");

        track.duration = 0.0;
        presence.update(track.clone());
        assert!(next_activity(&mut client).is_null());

        track.duration = 120.0;
        presence.update(track.clone());
        assert_eq!(next_activity(&mut client)["timestamps"]["start"], start);

        track.position = 30.0;
        presence.update(track.clone());
        let seeked = next_activity(&mut client);
        assert_eq!(seeked["state"], "Test artist · 0:30 / 2:00");
        assert_eq!(seeked["timestamps"]["start"], start);

        track.status = "Paused".into();
        presence.update(track.clone());
        let paused = next_activity(&mut client);
        assert_eq!(paused["state"], "Test artist · 0:30 / 2:00");
        assert_eq!(paused["assets"]["small_image"], "yt-music-paused");
        assert_eq!(paused["assets"]["small_text"], "Paused");
        assert_eq!(paused["timestamps"]["start"], start);

        track.position = 75.0;
        presence.update(track.clone());
        assert_eq!(next_activity(&mut client)["state"], "Test artist · 1:15 / 2:00");

        track.status = "Playing".into();
        presence.update(track.clone());
        let resumed = next_activity(&mut client);
        assert_eq!(resumed["assets"]["small_image"], "yt-music-playing");
        assert_eq!(resumed["timestamps"]["start"], start);

        std::thread::sleep(Duration::from_millis(5100));
        track.position = 80.0;
        presence.update(track.clone());
        let advanced = next_activity(&mut client);
        assert_eq!(advanced["state"], "Test artist · 1:20 / 2:00");
        assert_eq!(advanced["timestamps"]["start"], start);

        track.discord_enabled = false;
        presence.update(track);
        assert!(next_activity(&mut client).is_null());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn times() {
        assert_eq!(track_time(0.0), "0:00");
        assert_eq!(track_time(75.9), "1:15");
        assert_eq!(track_time(3725.0), "1:02:05");
    }
}
