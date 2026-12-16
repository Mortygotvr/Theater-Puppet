//! iFacialMocap (iPhone): ARKit's shapes and the head's turn over UDP.
//!
//! The phone sends text to this PC's port 49983, once it's been asked by a
//! start message to its own port 49983 (so the phone's address is needed,
//! unless the app is given this PC's):
//!
//! ```text
//! mouthSmile_R-0|eyeLookOut_L-0|…|jawOpen-12|=head#rx,ry,rz,tx,ty,tz|rightEye#rx,ry,rz|leftEye#rx,ry,rz|
//! ```
//!
//! Shapes are ARKit's with `_L` / `_R` for Left / Right, 0–100 (a newer
//! format writes `name&value`); the turns are Unity's, in degrees; the head's
//! tx, ty, tz its place from the phone, metres (Unity's axes, mirrored like
//! the turns). A packet whose trackingStatus is 0 (the phone lost the face)
//! counts as nothing. That place is the head's middle, above the neck: a nod or a
//! tilt swings it, so the neck's place is worked out from it and the head's
//! turn (else every nod would lean the whole spine), steadied, and moved
//! from its first place (the head at rest; the dock's "Re-centre head" takes
//! the next one).

use std::net::UdpSocket;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use glam::Vec3;

use super::mediapipe::Steady;
use super::{Body, Face, Source, Target, config::Config};

/// From the neck's pivot to the place iFacialMocap gives (the head's middle),
/// the head looking ahead: up, a little forward (metres)
const NECK_TO_HEAD: Vec3 = Vec3::new(0.0, 0.08, 0.01);

/// Where the neck is, from where the head's middle is and how it's turned
pub fn neck(head_middle: Vec3, turn: glam::Quat) -> Vec3 {
    head_middle - turn * NECK_TO_HEAD
}

const START: &[u8] = b"iFacialMocap_sahuasouryya9218sauhuiayeta91555dy3719";

/// `mouthSmile_R` -> the place of mouthSmileRight in ARKIT
fn shape_index(name: &str) -> Option<usize> {
    let arkit = match name.rsplit_once('_') {
        Some((base, "L")) => format!("{base}Left"),
        Some((base, "R")) => format!("{base}Right"),
        _ => name.to_string(),
    };
    super::arkit_index(&arkit)
}

fn numbers(text: &str) -> Vec<f32> {
    text.split(',').filter_map(|v| v.trim().parse().ok()).collect()
}

/// A packet's face, or None if it isn't one
pub fn parse(text: &str) -> Option<Face> {
    parse_with_place(text).map(|(face, _)| face)
}

/// A packet's face, and where the head is (the avatar's axes: X its left,
/// Y up, Z toward the phone; metres) when the packet says
pub fn parse_with_place(text: &str) -> Option<(Face, Option<Vec3>)> {
    let (shapes, rest) = text.split_once('=').unwrap_or((text, ""));
    let mut face = Face::default();
    let mut found = 0;
    for item in shapes.split('|') {
        // name&value, or name-value (the name has no '-')
        let Some((name, value)) = item.split_once('&').or_else(|| item.rsplit_once('-')) else { continue };
        // The phone still sending, but it lost the face (newer versions say
        // so): as if nothing came, so the face counts as lost (the
        // microphone's "only when no face" mouth takes over)
        if name.trim() == "trackingStatus" && value.trim().parse::<f32>().is_ok_and(|v| v == 0.0) {
            return None;
        }
        let (Some(i), Ok(v)) = (shape_index(name.trim()), value.trim().parse::<f32>()) else { continue };
        face.shapes[i] = (v / 100.0).clamp(0.0, 1.0);
        found += 1;
    }
    if found == 0 {
        return None;
    }
    let (mut left, mut right) = (None, None);
    let mut place = None;
    for part in rest.split('|') {
        let Some((key, values)) = part.split_once('#') else { continue };
        let v = numbers(values);
        if v.len() < 3 {
            continue;
        }
        let turn = super::from_unity_euler(v[0], v[1], v[2]);
        match key.trim() {
            "head" => {
                face.head = turn;
                if v.len() >= 6 {
                    // Mirrored across X, like the turn
                    place = Some(Vec3::new(-v[3], v[4], v[5]));
                }
            }
            "leftEye" => left = Some(turn),
            "rightEye" => right = Some(turn),
            _ => {}
        }
    }
    if let (Some(l), Some(r)) = (left, right) {
        face.eyes = Some([l, r]);
    }
    Some((face, place.filter(|p: &Vec3| p.is_finite())))
}

/// `amount` of the smile taken off (0 none .. 1 all): a smile up to it is
/// none, the rest spread back over 0..1, so a resting face the phone sees
/// smiling is still and a full smile is still a full one
fn remove_smile(face: &mut Face, amount: f32) {
    let amount = amount.clamp(0.0, 1.0);
    if amount <= 0.0 {
        return;
    }
    for name in ["mouthSmileLeft", "mouthSmileRight"] {
        if let Some(i) = super::arkit_index(name) {
            face.shapes[i] = ((face.shapes[i] - amount) / (1.0 - amount).max(1e-3)).clamp(0.0, 1.0);
        }
    }
}

/// Port `port` for this program alone. Windows lets a program share a UDP
/// port it opened with another that asks to (VMagicMirror does), and then
/// only one of them gets the phone's packets: Puppet listened and got
/// nothing. Asking for it alone (SO_EXCLUSIVEADDRUSE) makes a shared port
/// an error, said in the tab, and keeps others off it while Puppet has it
#[cfg(windows)]
fn bind_alone(port: u16) -> std::io::Result<UdpSocket> {
    bind_with(port, !4) // SO_EXCLUSIVEADDRUSE
}

/// Port `port` with a socket option set to 1 before it's taken
#[cfg(windows)]
fn bind_with(port: u16, option: i32) -> std::io::Result<UdpSocket> {
    use std::os::windows::io::FromRawSocket;
    #[repr(C)]
    struct SockaddrIn {
        family: u16,
        port: u16,
        addr: u32,
        zero: [u8; 8],
    }
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn WSAStartup(version: u16, data: *mut u8) -> i32;
        fn socket(af: i32, kind: i32, protocol: i32) -> usize;
        fn setsockopt(s: usize, level: i32, name: i32, value: *const i32, len: i32) -> i32;
        fn bind(s: usize, addr: *const SockaddrIn, len: i32) -> i32;
        fn closesocket(s: usize) -> i32;
        fn WSAGetLastError() -> i32;
    }
    const INVALID_SOCKET: usize = !0;
    const SOL_SOCKET: i32 = 0xffff;
    unsafe {
        // Winsock started (counted: as many starts as wanted)
        let mut data = [0u8; 512];
        WSAStartup(0x0202, data.as_mut_ptr());
        let s = socket(2, 2, 17); // AF_INET, SOCK_DGRAM, IPPROTO_UDP
        if s == INVALID_SOCKET {
            return Err(std::io::Error::from_raw_os_error(WSAGetLastError()));
        }
        let on: i32 = 1;
        let addr = SockaddrIn { family: 2, port: port.to_be(), addr: 0, zero: [0; 8] };
        // A 1 MB receive buffer, as the Unity receiver has: 60 packets a
        // second never overflow it while the thread is busy (best effort)
        let big: i32 = 1 << 20;
        setsockopt(s, SOL_SOCKET, 0x1002, &big, 4); // SO_RCVBUF
        if setsockopt(s, SOL_SOCKET, option, &on, 4) != 0 || bind(s, &addr, std::mem::size_of::<SockaddrIn>() as i32) != 0 {
            let e = std::io::Error::from_raw_os_error(WSAGetLastError());
            closesocket(s);
            return Err(e);
        }
        Ok(UdpSocket::from_raw_socket(s as _))
    }
}

#[cfg(not(windows))]
fn bind_alone(port: u16) -> std::io::Result<UdpSocket> {
    UdpSocket::bind(("0.0.0.0", port))
}

/// The phone's address as typed, as an address: "http://192.168.1.20:49983/"
/// -> "192.168.1.20" (people copy it with its port, or from a browser)
pub fn host(typed: &str) -> &str {
    let mut h = typed.trim();
    if let Some((_, rest)) = h.split_once("://") {
        h = rest;
    }
    h = h.trim_end_matches('/');
    // An IPv4 address or a name with its port (an IPv6 one has several ':')
    if h.matches(':').count() == 1 {
        h = h.split_once(':').map(|(a, _)| a).unwrap_or(h);
    }
    h.trim()
}

/// Which of this PC's addresses reaches `phone` (no packet is sent: the
/// system only picks the route), to say in the status: a VPN's address there
/// means the phone is asked through the VPN, not the Wi-Fi
fn route_to(phone: std::net::SocketAddr) -> Option<std::net::IpAddr> {
    let probe = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    probe.connect(phone).ok()?;
    probe.local_addr().ok().map(|a| a.ip())
}

/// What happened lately, for the log under the iFacialMocap tab (newest last)
static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const LOG_LINES: usize = 60;

/// A line in the tab's log (with the time of day) and in theater_puppet.log
fn note(msg: &str) {
    crate::log(&format!("[Puppet] 📱 iFacialMocap: {msg}"));
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if log.len() >= LOG_LINES {
        log.pop_front();
    }
    log.push_back(format!("{} {msg}", clock()));
}

/// The tab's log, oldest first
pub fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

pub fn clear_log() {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The time of day, HH:MM:SS (the PC's clock)
fn clock() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            weekday: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            ms: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        let mut t = SystemTime::default();
        unsafe { GetLocalTime(&mut t) };
        format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("{:02}:{:02}:{:02} UTC", secs / 3600 % 24, secs / 60 % 60, secs % 60)
    }
}

/// The status while no face comes: what's known to be wrong, else what to check
fn waiting(ip: &str, target: Option<std::net::SocketAddr>, from: Option<std::net::IpAddr>, problem: Option<&str>, had: bool, port: u16) -> String {
    if let Some(p) = problem {
        return p.to_string();
    }
    if ip.is_empty() {
        // This PC's address on the network (the route out picked; nothing is sent)
        let here = route_to(std::net::SocketAddr::from(([192, 168, 0, 1], 9))).map(|a| a.to_string()).unwrap_or("this PC's address".into());
        return format!(
            "listening on port {port}, nothing yet. Either type the phone's address below (iFacialMocap shows it), or on the phone set iFacialMocap → Settings → Destination Setting → Destination IP Address to {here}"
        );
    }
    let phone = target.map(|t| t.ip().to_string()).unwrap_or(ip.to_string());
    let via = from.map(|f| format!(" (from this PC's {f})")).unwrap_or_default();
    if had {
        return format!("the phone at {phone} stopped sending: is iFacialMocap still open, the screen on?");
    }
    format!(
        "asking the phone at {phone}{via}, nothing back yet. Check: iFacialMocap open on the phone; phone and PC on the same network (a VPN on, or a guest Wi-Fi, keeps them apart); OBS let through Windows Firewall (below) or another antivirus' firewall; no other app (VSeeFace, VNyan, Warudo…) asking the phone at the same time"
    )
}

/// The next place seen is the head at rest again (the dock's "Re-centre head")
static RECENTRE: AtomicBool = AtomicBool::new(false);

pub fn recentre() {
    RECENTRE.store(true, Ordering::SeqCst);
}

/// Bumped at each restart: a listener stops when it's no longer its own
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn restart(config: &Config) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let phone = config.ifacialmocap.clone();
    if !phone.enabled {
        return;
    }
    let _ = std::thread::Builder::new().name("theater-puppet-ifacialmocap".into()).spawn(move || {
        let port = if phone.port == 0 { 49983 } else { phone.port };
        // Another program on the port: tried again and again, so it starts
        // as soon as that one closes. The listener this one replaces lets go
        // within a quarter second: only a longer wait is another program
        let tried = Instant::now();
        let mut told = false;
        let socket = loop {
            match bind_alone(port) {
                Ok(s) => break s,
                Err(e) => {
                    if tried.elapsed() > Duration::from_millis(1500) {
                        super::set_status(Source::IFacialMocap, format!("port {port} is in use by another program (VMagicMirror, VSeeFace, VNyan, Warudo, VRCFaceTracking…): close it fully, from the tray too"));
                        if !told {
                            told = true;
                            note(&format!("⚠️ can't listen on UDP port {port} ({e}): another program has it (VMagicMirror, VSeeFace, VNyan, Warudo, VRCFaceTracking, iFacialMocap's PC app…); trying again every second"));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                    if GENERATION.load(Ordering::SeqCst) != generation {
                        return;
                    }
                }
            }
        };
        let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));
        super::set_status(Source::IFacialMocap, format!("listening on port {port}"));
        note(&format!("listening on UDP port {port}; phone's address: \"{}\"", phone.ip.trim()));
        let started = Instant::now();
        let mut asked: Option<Instant> = None;
        let mut received = false;
        // A UDP packet can be up to 64 KB: a smaller buffer makes Windows
        // drop a bigger one with an error, not cut it
        let mut buf = vec![0u8; 65536];
        // Receive errors already said (each kind once), and packets so far
        let mut said_errors: Vec<String> = Vec::new();
        let mut packets: u64 = 0;
        // The neck at rest; the neck's place steadied, and when it last came
        let mut neutral: Option<Vec3> = None;
        let mut steady = [Steady::default(); 3];
        let mut last: Option<Instant> = None;
        // When the last face came; what's wrong, said once in the log
        let mut last_face: Option<Instant> = None;
        let mut said_unread = false;
        let mut said_refused = false;
        let mut said_route = false;
        let ip = host(&phone.ip).to_string();
        // Where the phone is and which of this PC's addresses asks it, once read
        let mut target: Option<std::net::SocketAddr> = None;
        let mut from: Option<std::net::IpAddr> = None;
        // What to say while nothing comes: the last problem seen
        let mut problem: Option<String> = None;
        // The last state put in the log
        let mut said = String::new();
        while GENERATION.load(Ordering::SeqCst) == generation {
            // The phone sends once asked; asked again now and then, in case the app restarted
            if !ip.is_empty() && asked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                asked = Some(Instant::now());
                use std::net::ToSocketAddrs;
                match (ip.as_str(), port).to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())) {
                    None => problem = Some(format!("\"{}\" isn't an address: type the numbers iFacialMocap shows on the phone, like 192.168.1.20", phone.ip.trim())),
                    Some(to) => {
                        if target != Some(to) {
                            target = Some(to);
                            from = route_to(to);
                        }
                        if from == Some(to.ip()) {
                            problem = Some(format!("{} is this PC's address: type the phone's (iFacialMocap shows it on the phone)", to.ip()));
                        } else if let Err(e) = socket.send_to(START, to) {
                            problem = Some(format!("can't send to the phone at {}: {e}", to.ip()));
                        }
                        if !said_route {
                            said_route = true;
                            let via = from.map(|f| f.to_string()).unwrap_or("?".into());
                            note(&format!("asking the phone at {to} to send, from this PC's {via}"));
                        }
                    }
                }
            }
            let quiet = last_face.map_or(started.elapsed(), |t| t.elapsed());
            if quiet > Duration::from_secs(4) {
                let now = waiting(&ip, target, from, problem.as_deref(), last_face.is_some(), port);
                // Each new state in the log, once
                if now != said {
                    note(&format!("⚠️ {now}"));
                    said = now.clone();
                    received = false;
                }
                super::set_status(Source::IFacialMocap, now);
            }
            let (len, sender) = match socket.recv_from(&mut buf) {
                Ok(got) => got,
                // Windows: the phone's address answered that nothing listens
                // on its port (iFacialMocap closed, or not the phone)
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {
                    problem = Some(format!("{ip} answered that iFacialMocap isn't listening: open the app on the phone (in front, screen on), or check the address"));
                    if !said_refused {
                        said_refused = true;
                        note(&format!("⚠️ {ip} refused the start message (the app isn't open there, or it isn't the phone)"));
                    }
                    continue;
                }
                // The wait timing out: nothing came, as expected while waiting
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                // Anything else: a packet lost, said once per kind (it was silent)
                Err(e) => {
                    let what = format!("{:?} (os error {})", e.kind(), e.raw_os_error().unwrap_or(0));
                    if !said_errors.contains(&what) {
                        note(&format!("⚠️ receiving failed: {e} [{what}]"));
                        said_errors.push(what);
                    }
                    problem = Some(format!("packets come but receiving them fails: {e}"));
                    continue;
                }
            };
            packets += 1;
            if packets == 1 {
                note(&format!("first packet: {len} bytes from {sender}"));
            }
            let text = String::from_utf8_lossy(&buf[..len]);
            let Some((mut face, place)) = parse_with_place(&text) else {
                // Our own start message (the address is this PC's), or a face
                // lost: not a problem; anything else is said once
                if &buf[..len] != START && !text.contains("trackingStatus") {
                    problem = Some(format!("data comes from {} but can't be read (said in the log)", sender.ip()));
                    if !said_unread {
                        said_unread = true;
                        let head: String = text.chars().take(200).collect();
                        note(&format!("⚠️ from {sender}, {len} bytes not understood: {head:?}"));
                    }
                } else if text.contains("trackingStatus") {
                    last_face = Some(Instant::now());
                    let now = "receiving, but the phone doesn't see a face";
                    if said != now {
                        note(&format!("connected to {}, but the phone doesn't see a face", sender.ip()));
                        said = now.to_string();
                        received = false;
                    }
                    super::set_status(Source::IFacialMocap, now);
                }
                continue;
            };
            last_face = Some(Instant::now());
            problem = None;
            // Where the head is: standing at the user's eye height, moved as it moved from rest
            if let Some(at) = place {
                // The neck, not the head's middle (a nod isn't a lean), steadied:
                // still at rest, quick on a real move
                let dt = last.map(|t| t.elapsed().as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(0.001, 0.1);
                last = Some(Instant::now());
                let raw = neck(at, face.head);
                let at = Vec3::from(std::array::from_fn(|i| steady[i].step(raw[i], dt, 1.0, 10.0)));
                if RECENTRE.swap(false, Ordering::SeqCst) {
                    neutral = None;
                }
                let rest = *neutral.get_or_insert(at);
                let height = super::config::get().user_height.clamp(0.5, 2.5);
                let head = Target { position: Vec3::new(0.0, height * 0.93, 0.0) + (at - rest), rotation: face.head };
                super::set_body(Source::IFacialMocap, Body { head: Some(head), ..Default::default() });
            }
            // (Read at each packet: the slider works while it moves)
            remove_smile(&mut face, super::config::get().ifacialmocap_remove_smile);
            super::set_face(Source::IFacialMocap, face);
            super::set_status(Source::IFacialMocap, "receiving");
            if !received {
                received = true;
                said.clear();
                note(&format!("✅ receiving the face from {}", sender.ip()));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::arkit_index;

    const SAMPLE: &str = "mouthSmile_R-0|eyeLookOut_L-0|mouthUpperUp_L-11|eyeWide_R-0|mouthClose-8|mouthPucker-4|mouthRollLower-9|eyeBlink_R-7|eyeLookDown_L-17|cheekSquint_R-11|eyeBlink_L-70|tongueOut-0|jawRight-0|eyeLookIn_R-6|cheekSquint_L-11|mouthDimple_L-10|mouthPress_L-4|eyeSquint_L-11|mouthRight-0|mouthShrugLower-9|eyeLookUp_R-0|eyeLookOut_R-0|mouthPress_R-5|cheekPuff-2|jawForward-11|mouthLowerDown_L-9|mouthFrown_L-6|mouthShrugUpper-26|browOuterUp_L-4|browInnerUp-20|mouthDimple_R-10|browDown_R-0|mouthUpperUp_R-10|mouthRollUpper-8|mouthFunnel-12|mouthStretch_R-21|mouthFrown_R-13|eyeLookDown_R-17|jawOpen-12|jawLeft-0|browDown_L-0|mouthSmile_L-0|noseSneer_R-18|mouthLowerDown_R-8|noseSneer_L-21|eyeWide_L-0|mouthStretch_L-21|browOuterUp_R-4|eyeLookIn_L-4|eyeSquint_R-11|eyeLookUp_L-0|mouthLeft-1|=head#-21.488958,-6.038993,-6.6019735,-0.030653415,-0.10287084,-0.6584072|rightEye#6.0297494,2.4403017,0.25649446|leftEye#6.034996,-1.6660284,-0.17520553|";

    #[test]
    fn a_resting_smile_is_removed_and_a_full_one_kept() {
        let after = |smile: f32, amount: f32| {
            let mut f = Face::default();
            let at = |n: &str| crate::tracking::arkit_index(n).unwrap();
            f.shapes[at("mouthSmileLeft")] = smile;
            f.shapes[at("mouthSmileRight")] = smile;
            f.shapes[at("jawOpen")] = 0.5;
            remove_smile(&mut f, amount);
            assert_eq!(f.shapes[at("jawOpen")], 0.5, "only the smile");
            assert_eq!(f.shapes[at("mouthSmileLeft")], f.shapes[at("mouthSmileRight")]);
            f.shapes[at("mouthSmileLeft")]
        };
        assert_eq!(after(0.3, 0.0), 0.3);
        assert_eq!(after(0.3, 0.3), 0.0);
        assert!((after(0.65, 0.3) - 0.5).abs() < 1e-5);
        assert!((after(1.0, 0.3) - 1.0).abs() < 1e-5);
        assert_eq!(after(1.0, 1.0), 0.0);
    }

    #[test]
    fn a_packet_is_read() {
        let face = parse(SAMPLE).unwrap();
        let at = |name: &str| face.shapes[arkit_index(name).unwrap()];
        assert_eq!(at("eyeBlinkLeft"), 0.70);
        assert_eq!(at("eyeBlinkRight"), 0.07);
        assert_eq!(at("jawOpen"), 0.12);
        assert_eq!(at("browInnerUp"), 0.20);
        assert_eq!(at("mouthStretchRight"), 0.21);
        // Head: nodding up (Unity -X): the forward axis rises
        let forward = face.head * glam::Vec3::Z;
        assert!(forward.y > 0.3, "{forward:?}");
        assert!(face.eyes.is_some());
        // The head's place: tx mirrored, metres
        let (_, place) = parse_with_place(SAMPLE).unwrap();
        let p = place.unwrap();
        assert!((p - Vec3::new(0.030653415, -0.10287084, -0.6584072)).length() < 1e-6, "{p:?}");
        assert!(parse_with_place("jawOpen-12|=head#0,0,0|").unwrap().1.is_none());
    }

    #[test]
    fn a_nod_moves_the_head_not_the_neck() {
        let rest = Vec3::new(0.0, 0.0, -1.0);
        let still = neck(rest, glam::Quat::IDENTITY);
        // Nodding 20° down about the neck: the head's middle swings forward and down
        let nod = glam::Quat::from_rotation_x(0.35);
        let middle = still + nod * NECK_TO_HEAD;
        assert!((middle - rest).length() > 0.02, "the middle moved {:?}", middle - rest);
        assert!((neck(middle, nod) - still).length() < 1e-6, "the neck stays");
    }

    #[test]
    fn the_newer_format_and_junk() {
        let face = parse("trackingStatus-1|eyeBlink_L&50|jawOpen&25|=head#0,10,0,0,0,0|").unwrap();
        assert_eq!(face.shapes[arkit_index("eyeBlinkLeft").unwrap()], 0.5);
        assert_eq!(face.shapes[arkit_index("jawOpen").unwrap()], 0.25);
        assert!(parse("hello").is_none());
        // It lost the face: nothing
        assert!(parse("trackingStatus-0|eyeBlink_L&50|jawOpen&25|=head#0,10,0,0,0,0|").is_none());
        assert!(parse("trackingStatus&0|eyeBlink_L&50|=head#0,10,0,0,0,0|").is_none());
        assert!(parse("").is_none());
    }

    #[test]
    fn the_address_as_people_type_it() {
        assert_eq!(host(" 192.168.1.20 "), "192.168.1.20");
        assert_eq!(host("192.168.1.20:49983"), "192.168.1.20");
        assert_eq!(host("http://192.168.1.20:49983/"), "192.168.1.20");
        assert_eq!(host("iphone.local"), "iphone.local");
        assert_eq!(host(""), "");
    }

    /// Port taken alone: a second program can't share it, even asking to
    #[test]
    fn the_port_is_ours_alone() {
        let ours = bind_alone(0).unwrap();
        let port = ours.local_addr().unwrap().port();
        assert_ne!(port, 0);
        assert!(bind_alone(port).is_err());
        assert!(UdpSocket::bind(("0.0.0.0", port)).is_err());
        // It receives
        let to = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        to.send_to(b"hi", ("127.0.0.1", port)).unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(ours.recv_from(&mut buf).unwrap().0, 2);
        drop(ours);
        // Free again once let go
        assert!(bind_alone(port).is_ok());
    }

    /// Another program that opened the port first, asking to share it (as
    /// VMagicMirror does): said as taken, not shared without a word
    #[test]
    #[cfg(windows)]
    fn a_shared_port_is_said_taken() {
        let other = bind_with(0, 4).unwrap(); // SO_REUSEADDR
        let port = other.local_addr().unwrap().port();
        assert!(bind_with(port, 4).is_ok(), "two sharing programs both get it");
        assert!(bind_alone(port).is_err(), "Puppet doesn't share it");
    }
}
