//! Discord voice: who in a Discord call is talking, so each avatar set to a
//! person in it (its source's 🎤 Voice) moves its mouth when they talk.
//!
//! Discord's local client, as Carouselle (repo/Carouselle, src/discord.rs)
//! reads it: over its named pipe (\\.\pipe\discord-ipc-N), with Discord
//! StreamKit's client id (no app, no authorization), it subscribes to the
//! voice channels' speaking and voice-state events. Carouselle only needs
//! who starts talking; a mouth also needs who stops (SPEAKING_STOP).
//!
//! Who's in the channels (joined, left) Discord only tells a client that's
//! logged in, as Dischord (repo/Dischord) did: AUTHORIZE (Discord's
//! Authorize window, clicked once), the code made a key (StreamKit's own
//! exchange: no secret), the key saved (plugin_config/theater-puppet/
//! discord_key.txt) and AUTHENTICATE with it each time after. Not authorized,
//! it still hears who talks.
//!
//! The sound itself is the Discord app's, captured in OBS (an Application
//! Audio Capture of Discord): lipsync.rs hears it. One person talking: their
//! avatar has that sound's mouth. Several at once: each of theirs a simple
//! jaw (flapping or held open, as set). Not talking: shut.
//!
//! Set in Puppet Configuration → 💬 Discord (the room; each source's 🎤 Voice: the person's user number) (tracking.json's
//! `discord`). Runs on its own thread; reconnects when the settings change
//! or Discord comes back.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(target_os = "windows")]
use std::os::windows::io::AsRawHandle;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// Discord StreamKit's client id (as Carouselle)
const CLIENT_ID: &str = "207646673902501888";
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

/// Its settings (tracking.json's `discord`)
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DiscordSettings {
    pub enabled: bool,
    /// The voice channels' ids, comma separated (Discord: Developer Mode on,
    /// right-click the channel → Copy Channel ID)
    pub channels: String,
    /// OBS's source with the Discord app's sound (an Application Audio Capture of Discord)
    pub source: String,
    /// Several talking at once: "flap" (each jaw opens and shuts) or "hold" (held open)
    pub together: String,
}

impl Default for DiscordSettings {
    fn default() -> Self {
        DiscordSettings { enabled: false, channels: String::new(), source: String::new(), together: "flap".into() }
    }
}

impl DiscordSettings {
    pub fn channel_list(&self) -> Vec<String> {
        self.channels.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect()
    }
}

/// What Discord said: who's in the channels (id → name), who's talking
#[derive(Default)]
struct Shared {
    settings: DiscordSettings,
    people: BTreeMap<String, String>,
    talking: BTreeSet<String>,
    /// Who's in the channels now (a Character "only when online" shows then)
    online: BTreeSet<String>,
    connected: bool,
    message: String,
    /// Who this PC's Discord app is logged in as (its user id), from the handshake
    me: Option<String>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(shared.get_or_insert_with(Shared::default))
}

/// New settings (the inputs restarted): kept, the thread started once
pub fn restart(cfg: &DiscordSettings) {
    with(|s| s.settings = cfg.clone());
    let mut thread = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if thread.is_none() {
        STOP.store(false, Ordering::SeqCst);
        *thread = thread::Builder::new().name("puppet discord".into()).spawn(run).ok();
    }
}

/// OBS unloading the plugin
pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
    let thread = THREAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(thread) = thread {
        let _ = thread.join();
    }
}

/// Whether this Discord user (id) is talking now
pub fn talking(id: &str) -> bool {
    with(|s| s.connected && s.talking.contains(id))
}

/// Whether this Discord user (id) is in the channels now
pub fn online(id: &str) -> bool {
    with(|s| s.connected && s.online.contains(id))
}

/// Whether it's listening to a call now (on, with a channel, Discord open)
pub fn listening() -> bool {
    with(|s| s.connected)
}

/// Who this PC's Discord app is logged in as (their user id), while listening
pub fn me() -> Option<String> {
    with(|s| if s.connected { s.me.clone() } else { None })
}

/// The name shown for a Discord user (id) seen in the channels
pub fn name(id: &str) -> Option<String> {
    with(|s| s.people.get(id).cloned())
}

/// How many are talking now
pub fn talking_count() -> usize {
    with(|s| if s.connected { s.talking.len() } else { 0 })
}

/// The settings now (lipsync.rs: the Discord sound's source, the jaw)
pub fn settings() -> DiscordSettings {
    with(|s| s.settings.clone())
}

/// Who's been in the channels since connecting: (id, name), by name
pub fn people() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = with(|s| s.people.iter().map(|(id, n)| (id.clone(), n.clone())).collect());
    list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    list
}

/// Its status, for the Configuration window
pub fn status() -> String {
    with(|s| {
        if !s.settings.enabled {
            "off".into()
        } else if s.settings.channel_list().is_empty() {
            "give the voice channel's id below".into()
        } else if s.connected && !s.talking.is_empty() {
            let names: Vec<String> = s.talking.iter().map(|id| s.people.get(id).cloned().unwrap_or_else(|| id.clone())).collect();
            format!("{} (talking: {})", s.message, names.join(", "))
        } else {
            s.message.clone()
        }
    })
}

fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// Sleeps up to `duration`, waking early when stopping
fn wait(duration: Duration) {
    let step = Duration::from_millis(50);
    let mut left = duration;
    while !stopped() && !left.is_zero() {
        let slice = left.min(step);
        thread::sleep(slice);
        left -= slice;
    }
}

fn set_status(connected: bool, message: impl Into<String>) {
    let message = message.into();
    with(|s| {
        if s.message != message {
            crate::log(&format!("[Puppet] Discord: {message}"));
        }
        s.connected = connected;
        if !connected {
            s.talking.clear();
            s.online.clear();
        }
        s.message = message;
    });
}

/// The channels to listen to, None while off
fn wanted() -> Option<Vec<String>> {
    with(|s| s.settings.enabled.then(|| s.settings.channel_list()).filter(|c| !c.is_empty()))
}

fn run() {
    while !stopped() {
        let Some(channels) = wanted() else {
            // (Turned off: asked to authorize again when turned on)
            NOT_AUTHORIZED.store(false, Ordering::SeqCst);
            set_status(false, "off");
            wait(Duration::from_secs(1));
            continue;
        };
        match listen(&channels) {
            // The channels or the switch changed: reconnect right away
            Ok(()) => {}
            Err(e) => {
                set_status(false, format!("not connected: {e} (trying again)"));
                wait(Duration::from_secs(5));
            }
        }
    }
    set_status(false, "stopped");
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn PeekNamedPipe(pipe: *mut c_void, buffer: *mut c_void, buffer_size: u32, bytes_read: *mut u32, total_available: *mut u32, left_this_message: *mut u32) -> i32;
}

struct Pipe(File);

impl Pipe {
    fn open() -> io::Result<Pipe> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(file) = OpenOptions::new().read(true).write(true).open(path) {
                return Ok(Pipe(file));
            }
        }
        Err(io::Error::new(io::ErrorKind::NotFound, "Discord isn't running"))
    }

    fn send(&mut self, op: u32, payload: &Value) -> io::Result<()> {
        let body = payload.to_string().into_bytes();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        self.0.write_all(&frame)
    }

    fn command(&mut self, cmd: &str, nonce: String, evt: Option<&str>, args: Value) -> io::Result<()> {
        let mut payload = json!({ "cmd": cmd, "nonce": nonce, "args": args });
        if let Some(evt) = evt {
            payload["evt"] = json!(evt);
        }
        self.send(OP_FRAME, &payload)
    }

    /// (Discord's pipe is Windows' only: elsewhere, nothing ever comes)
    #[cfg(not(target_os = "windows"))]
    fn available(&self) -> io::Result<u32> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Discord's pipe is on Windows only"))
    }

    #[cfg(target_os = "windows")]
    fn available(&self) -> io::Result<u32> {
        let mut available = 0u32;
        let ok = unsafe { PeekNamedPipe(self.0.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut available, std::ptr::null_mut()) };
        if ok == 0 { Err(io::Error::new(io::ErrorKind::BrokenPipe, "Discord closed the connection")) } else { Ok(available) }
    }

    /// Reads `n` bytes, polling so a stop is never stuck behind a read
    fn read_exactly(&mut self, n: usize) -> io::Result<Vec<u8>> {
        let mut buf = Vec::with_capacity(n);
        while buf.len() < n {
            if stopped() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "stopping"));
            }
            let available = self.available()? as usize;
            if available == 0 {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let mut chunk = vec![0; (n - buf.len()).min(available)];
            let read = self.0.read(&mut chunk)?;
            if read == 0 {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "Discord closed the connection"));
            }
            buf.extend_from_slice(&chunk[..read]);
        }
        Ok(buf)
    }

    fn recv(&mut self) -> io::Result<Value> {
        let header = self.read_exactly(8)?;
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = self.read_exactly(length)?;
        serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

fn nonce() -> String {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0).to_string()
}

const EVENTS: [&str; 5] = ["SPEAKING_START", "SPEAKING_STOP", "VOICE_STATE_CREATE", "VOICE_STATE_DELETE", "VOICE_STATE_UPDATE"];

/// Connects and handles events until the channels or the switch change (Ok)
/// or the connection fails (Err)
fn listen(channels: &[String]) -> io::Result<()> {
    let mut pipe = Pipe::open()?;
    pipe.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": CLIENT_ID }))?;
    // (Its READY answer says who's logged in)
    let ready = pipe.recv()?;
    let me = user_id(&ready["data"]["user"]["id"]);
    with(|s| s.me = me);
    // Logged in: who's in the channels too (else only who talks)
    let logged_in = login(&mut pipe)?;

    with(|s| {
        s.people.clear();
        s.talking.clear();
        s.online.clear();
    });
    for channel in channels {
        let args = json!({ "channel_id": channel });
        for evt in EVENTS {
            pipe.command("SUBSCRIBE", nonce(), Some(evt), args.clone())?;
        }
        pipe.command("GET_CHANNEL", format!("get_channel_{channel}"), None, args)?;
    }
    set_status(
        true,
        if logged_in {
            format!("listening to {} channel(s)", channels.len())
        } else {
            format!("listening to {} channel(s), who talks only: not authorized in Discord (turn 💬 Discord off and on to be asked again)", channels.len())
        },
    );

    loop {
        if stopped() || wanted().as_deref() != Some(channels) {
            return Ok(());
        }
        if pipe.available()? == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let message = pipe.recv()?;
        with(|s| handle(s, &message));
    }
}

// ---------------------------------------------------------------------------
// Logging in (as Dischord, repo/Dischord, with StreamKit's exchange)

/// The scopes StreamKit's overlay asks for (its voice widget lists who's in a channel)
const SCOPES: [&str; 3] = ["rpc", "messages.read", "rpc.notifications.read"];
/// StreamKit's exchange: an Authorize code made a key
const TOKEN_URL: &str = "https://streamkit.discord.com/overlay/token";
/// Asked and not authorized (declined, or the exchange failed): not asked
/// again until 💬 Discord is turned off and on (no window popping up every few seconds)
static NOT_AUTHORIZED: AtomicBool = AtomicBool::new(false);

fn key_file() -> std::path::PathBuf {
    crate::config_dir().join("discord_key.txt")
}

/// Logs in with the saved key, or asks Discord (its Authorize window) once:
/// whether logged in
fn login(pipe: &mut Pipe) -> io::Result<bool> {
    if let Some(key) = std::fs::read_to_string(key_file()).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        if authenticate(pipe, &key)? {
            return Ok(true);
        }
        // (Expired or withdrawn: asked again)
        let _ = std::fs::remove_file(key_file());
    }
    if NOT_AUTHORIZED.load(Ordering::SeqCst) {
        return Ok(false);
    }
    set_status(false, "click Authorize in the Discord app (once: lets Puppet see who's in the channels)");
    pipe.command("AUTHORIZE", "authorize".into(), None, json!({ "client_id": CLIENT_ID, "scopes": SCOPES }))?;
    let answer = reply(pipe, "authorize")?;
    let Some(code) = answer["data"]["code"].as_str().filter(|_| answer["evt"] != "ERROR") else {
        crate::log(&format!("[Puppet] Discord: not authorized ({})", answer["data"]["message"].as_str().unwrap_or("declined")));
        NOT_AUTHORIZED.store(true, Ordering::SeqCst);
        return Ok(false);
    };
    let key = match exchange(code) {
        Ok(k) => k,
        Err(e) => {
            crate::log(&format!("[Puppet] Discord: couldn't make the key: {e}"));
            NOT_AUTHORIZED.store(true, Ordering::SeqCst);
            return Ok(false);
        }
    };
    let _ = std::fs::write(key_file(), &key);
    let ok = authenticate(pipe, &key)?;
    if !ok {
        NOT_AUTHORIZED.store(true, Ordering::SeqCst);
    }
    Ok(ok)
}

/// AUTHENTICATE with a key: whether Discord took it
fn authenticate(pipe: &mut Pipe, key: &str) -> io::Result<bool> {
    pipe.command("AUTHENTICATE", "authenticate".into(), None, json!({ "access_token": key }))?;
    let answer = reply(pipe, "authenticate")?;
    let ok = answer["evt"] != "ERROR";
    crate::log(if ok { "[Puppet] Discord: logged in" } else { "[Puppet] Discord: the saved key was refused" });
    Ok(ok)
}

/// The answer to the command sent with `nonce` (others before it let go)
fn reply(pipe: &mut Pipe, nonce: &str) -> io::Result<Value> {
    loop {
        let m = pipe.recv()?;
        if m["nonce"].as_str() == Some(nonce) {
            return Ok(m);
        }
    }
}

/// An Authorize code made a key, at StreamKit's exchange (through curl.exe,
/// the code given on its input, not its command line)
fn exchange(code: &str) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-s", "--max-time", "20", "-X", "POST", "-H", "Content-Type: application/json", "--data-binary", "@-", TOKEN_URL]);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't run curl.exe: {e}"))?;
    child.stdin.take().ok_or("no input")?.write_all(json!({ "code": code }).to_string().as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "StreamKit's answer isn't what Puppet expects".to_string())?;
    v["access_token"].as_str().map(str::to_string).ok_or_else(|| "StreamKit gave no key".to_string())
}

fn user_id(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A voice state's person: (id, the name shown: their nickname, display
/// name or username)
fn person(state: &Value) -> Option<(String, String)> {
    let id = user_id(&state["user"]["id"])?;
    let name = [&state["nick"], &state["user"]["global_name"], &state["user"]["username"]]
        .into_iter()
        .filter_map(|v| v.as_str())
        .find(|n| !n.is_empty())
        .unwrap_or(&id)
        .to_string();
    Some((id, name))
}

fn handle(s: &mut Shared, message: &Value) {
    let evt = message["evt"].as_str().unwrap_or("");
    let nonce = message["nonce"].as_str().unwrap_or("");
    let data = &message["data"];

    if evt == "ERROR" {
        s.message = format!("Discord said: {}", data["message"].as_str().unwrap_or("error"));
        crate::log(&format!("[Puppet] Discord: {}", s.message));
    } else if nonce.starts_with("get_channel_") {
        for state in data["voice_states"].as_array().into_iter().flatten() {
            if let Some((id, name)) = person(state) {
                s.online.insert(id.clone());
                s.people.insert(id, name);
            }
        }
    } else if evt == "VOICE_STATE_CREATE" || evt == "VOICE_STATE_UPDATE" {
        if let Some((id, name)) = person(data) {
            s.online.insert(id.clone());
            s.people.insert(id, name);
        }
    } else if evt == "VOICE_STATE_DELETE" {
        if let Some(id) = user_id(&data["user"]["id"]) {
            s.talking.remove(&id);
            s.online.remove(&id);
        }
    } else if evt == "SPEAKING_START" {
        if let Some(id) = user_id(&data["user_id"]) {
            s.online.insert(id.clone());
            s.talking.insert(id);
        }
    } else if evt == "SPEAKING_STOP" {
        if let Some(id) = user_id(&data["user_id"]) {
            s.talking.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Discord's events: who's there (their name), who starts and stops talking
    #[test]
    fn talking_starts_and_stops() {
        let mut s = Shared { connected: true, ..Default::default() };
        handle(&mut s, &json!({ "nonce": "get_channel_1", "data": { "voice_states": [
            { "nick": "", "user": { "id": "11", "global_name": "Mia", "username": "mia_x" } },
            { "nick": "Bob", "user": { "id": 22, "username": "bobby" } },
        ] } }));
        assert_eq!(s.people.get("11").map(String::as_str), Some("Mia"));
        assert_eq!(s.people.get("22").map(String::as_str), Some("Bob"));
        handle(&mut s, &json!({ "evt": "SPEAKING_START", "data": { "user_id": "11" } }));
        handle(&mut s, &json!({ "evt": "SPEAKING_START", "data": { "user_id": "22" } }));
        assert_eq!(s.talking.len(), 2);
        handle(&mut s, &json!({ "evt": "SPEAKING_STOP", "data": { "user_id": "11" } }));
        assert!(!s.talking.contains("11") && s.talking.contains("22"));
        // Leaving the channel while talking: no longer talking
        assert!(s.online.contains("22"));
        handle(&mut s, &json!({ "evt": "VOICE_STATE_DELETE", "data": { "user": { "id": "22" } } }));
        assert!(s.talking.is_empty());
        // ...and offline (Mia, still there, online)
        assert!(!s.online.contains("22") && s.online.contains("11"));
    }

    #[test]
    fn channels_are_read_from_the_list() {
        let d = DiscordSettings { channels: " 123, ,456 ".into(), ..Default::default() };
        assert_eq!(d.channel_list(), vec!["123".to_string(), "456".to_string()]);
    }
}
