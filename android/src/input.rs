//! The keyboard, mouse and controller from OBS's computer, on the stream's
//! connection the other way (Puppet's src/phone.rs, send_input): each
//! message's length (u32, little-endian), then `{"desk": Desk?, "pad": Pad?}`,
//! Theater Puppet Sender's message. Kept as it came for the avatar, which
//! will read it as Puppet's own Desk and Pad once it's drawn here.

use std::io::Read;
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The newest message, and when it came
static LATEST: Mutex<Option<(serde_json::Value, Instant)>> = Mutex::new(None);

/// A message older than this is stale (OBS sends one at least 5 times a second)
const FRESH: Duration = Duration::from_millis(500);

/// The keyboard and mouse (`"desk"`) and controller (`"pad"`) now, while they come
#[allow(dead_code)]
pub fn latest() -> Option<serde_json::Value> {
    LATEST.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < FRESH).map(|(v, _)| v.clone())
}

/// Reads the messages until the connection ends
pub fn receive(mut stream: TcpStream) {
    let mut announced = false;
    loop {
        let mut len = [0u8; 4];
        if stream.read_exact(&mut len).is_err() {
            return;
        }
        let len = u32::from_le_bytes(len) as usize;
        if len > 1 << 20 {
            log::warn!("input from OBS: a message too large ({len} bytes), stopped reading");
            return;
        }
        let mut buf = vec![0u8; len];
        if stream.read_exact(&mut buf).is_err() {
            return;
        }
        match serde_json::from_slice::<serde_json::Value>(&buf) {
            Ok(v) => {
                if !announced {
                    let what: Vec<&str> = [("desk", "keyboard and mouse"), ("pad", "controller")]
                        .into_iter()
                        .filter(|(k, _)| !v[*k].is_null())
                        .map(|(_, n)| n)
                        .collect();
                    log::info!("input from OBS: {}", what.join(", "));
                    announced = true;
                }
                *LATEST.lock().unwrap() = Some((v, Instant::now()));
            }
            Err(e) => log::warn!("input from OBS: {e}"),
        }
    }
}
