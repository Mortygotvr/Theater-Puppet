//! Long distance: a friend's own Puppet sends their tracking (face, head,
//! hands… and their microphone's mouth) over the internet to a Puppet
//! Character of yours, which moves by it.
//!
//! Finding each other: a meeting point, a Google Apps Script web app
//! (meeting-point/Code.gs, deployed from Google Drive). Each side asks a STUN
//! server (Google's) what address the internet sees it at, and leaves it at
//! the meeting point under a join code: the Character's side makes the code,
//! the friend's side types it. Then both send to each other at once (UDP
//! hole punching): most home routers let that through, and from then on it
//! goes PC to PC, the meeting point no longer used (its entry gone).
//!
//! Or directly, without the meeting point (Tailscale, a forwarded port): the
//! Character listens on a port and makes its own code; the friend types
//! "<address>:<port> <code>".
//!
//! Every packet carries the session's token (from the meeting point, or the
//! code): anything else is dropped. Their IP address is told before it's
//! sent (the consent in the properties), never shown on screen.
//!
//! The HTTPS calls go through Windows' own curl.exe (no TLS library here).

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use serde_json::Value;

use crate::tracking::desk::Desk;
use crate::tracking::gamepad::Pad;
use crate::tracking::{EYE_SHAPES, Hand, Snapshot, Target};

/// The meeting point used when a source names none: the one Theater Puppet
/// ships with (meeting-point/Code.gs, deployed from the maintainer's Google Drive)
pub const DEFAULT_MEETING_POINT: &str = "https://script.google.com/macros/s/AKfycbzaMDo-3CPmXV9_NGdjFC3x74zP3eY9WykcXmjF--3tMOzpFVrL58clT9RsiH4JpUFbhg/exec";

/// The meeting point a source's setting names (its own, else the default)
pub fn meeting_point(own: &str) -> String {
    let own = own.trim();
    if own.is_empty() { DEFAULT_MEETING_POINT.to_string() } else { own.to_string() }
}

// ---------------------------------------------------------------------------
// What's sent: the tracking, packed

/// Every packet starts with this, then the token, the kind, the sequence
const MAGIC: &[u8; 4] = b"TPL1";
const HEADER: usize = 4 + 8 + 1 + 4;
const KIND_HELLO: u8 = 1;
const KIND_FRAME: u8 = 2;
const KIND_KEEP: u8 = 3;
const KIND_BYE: u8 = 4;

/// A friend's tracking as it arrives: what their Puppet tracks, their
/// microphone's mouth (how open, the vowels), their height and mirror
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub snapshot: Snapshot,
    pub mouth: Option<(f32, [f32; 5])>,
    pub user_height: f32,
    pub mirror: bool,
    /// How their avatar holds the controller and sits at the desk (their
    /// source's Motion settings), for a Character to hold it the same
    pub hold: Option<Hold>,
    /// Their avatar's pose as it ends up (tracking, animations, redeems):
    /// a Character copies it bone by bone (None: an older Puppet, tracking only)
    pub pose: Option<LinkPose>,
}

/// The humanoid bones a pose carries (Theater Rig's Mixamo names), in order
pub const POSE_BONES: [&str; 54] = [
    "Hips", "Spine", "Spine1", "Spine2", "Neck", "Head", "LeftEye", "RightEye",
    "LeftShoulder", "LeftArm", "LeftForeArm", "LeftHand", "RightShoulder", "RightArm", "RightForeArm", "RightHand",
    "LeftUpLeg", "LeftLeg", "LeftFoot", "LeftToeBase", "RightUpLeg", "RightLeg", "RightFoot", "RightToeBase",
    "LeftHandThumb1", "LeftHandThumb2", "LeftHandThumb3", "LeftHandIndex1", "LeftHandIndex2", "LeftHandIndex3",
    "LeftHandMiddle1", "LeftHandMiddle2", "LeftHandMiddle3", "LeftHandRing1", "LeftHandRing2", "LeftHandRing3",
    "LeftHandPinky1", "LeftHandPinky2", "LeftHandPinky3",
    "RightHandThumb1", "RightHandThumb2", "RightHandThumb3", "RightHandIndex1", "RightHandIndex2", "RightHandIndex3",
    "RightHandMiddle1", "RightHandMiddle2", "RightHandMiddle3", "RightHandRing1", "RightHandRing2", "RightHandRing3",
    "RightHandPinky1", "RightHandPinky2", "RightHandPinky3",
];
/// The most shape keys a pose carries (the strongest), and the longest name
pub const POSE_SHAPES: usize = 24;
const POSE_NAME: usize = 40;
/// The most a frame's body may take (one packet over the internet, with the
/// header and the controller settings after the pose): shape keys stop there
const FRAME_BUDGET: usize = 1400;

/// An avatar's pose as sent: each bone's turn from its rest (POSE_BONES'
/// index; local, as an Also-draw GLB copies it), the hips moved from rest
/// and their height at rest (for an avatar of another size), its shape keys
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkPose {
    pub bones: Vec<(usize, Quat)>,
    pub hips_move: Vec3,
    pub hips_height: f32,
    pub shapes: Vec<(String, f32)>,
}

/// The sending Puppet's pose now, and when (its video tick keeps it)
static POSE: Mutex<Option<(LinkPose, Instant)>> = Mutex::new(None);

/// The sending Theater Puppet's pose, sent with its tracking
pub fn set_pose(pose: LinkPose) {
    *POSE.lock().unwrap() = Some((pose, Instant::now()));
}

/// A Puppet's controller and desk settings, as its friend's Characters use them
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    pub controller_offset: [f32; 2],
    pub hand_offset: [f32; 2],
    pub hand_roll: f32,
    pub hand_forward: f32,
    pub thumb_lift: f32,
    pub desk_offset: [f32; 2],
    /// How much it holds the controller (or sits at the desk) now: 0 put
    /// away (a clip playing has both arms), 1 in its hands (None: an older Puppet)
    pub held: Option<f32>,
}

/// The sending Puppet's Hold now (its video tick keeps it)
static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

/// The sending Theater Puppet's controller and desk settings, sent with its tracking
pub fn set_hold(hold: Hold) {
    *HOLD.lock().unwrap() = Some(hold);
}

/// Whether `source` is the Theater Puppet whose tracking is sent
pub fn is_sending(source: usize) -> bool {
    SENDING_AS.load(Ordering::SeqCst) == source
}

struct Writer(Vec<u8>);

impl Writer {
    /// A turn in 6 bytes: x, y, z of the one with w ≥ 0 (w made again from them)
    fn small_quat(&mut self, q: Quat) {
        let q = q.normalize();
        let q = if q.w < 0.0 { -q } else { q };
        for v in [q.x, q.y, q.z] {
            self.0.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
        }
    }
    fn link_pose(&mut self, p: &LinkPose) {
        let mut mask = 0u64;
        for (i, _) in &p.bones {
            mask |= 1 << i;
        }
        self.0.extend_from_slice(&mask.to_le_bytes());
        // (in POSE_BONES' order, each once)
        for i in 0..POSE_BONES.len() {
            if let Some((_, q)) = p.bones.iter().find(|(b, _)| *b == i) {
                self.small_quat(*q);
            }
        }
        self.vec(p.hips_move);
        self.f(p.hips_height);
        // (the strongest first, as many as the frame has room for)
        let count_at = self.0.len();
        self.0.push(0);
        let mut count = 0u8;
        for (name, w) in p.shapes.iter().filter(|(n, _)| !n.is_empty() && n.len() <= POSE_NAME).take(POSE_SHAPES) {
            if self.0.len() + 3 + name.len() + 40 > FRAME_BUDGET {
                break;
            }
            self.0.push(name.len() as u8);
            self.0.extend_from_slice(name.as_bytes());
            self.0.extend_from_slice(&((w.clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes());
            count += 1;
        }
        self.0[count_at] = count;
    }
    fn f(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn fs(&mut self, v: &[f32]) {
        v.iter().for_each(|x| self.f(*x));
    }
    fn quat(&mut self, q: Quat) {
        self.fs(&q.to_array());
    }
    fn vec(&mut self, v: Vec3) {
        self.fs(&v.to_array());
    }
    fn target(&mut self, t: Target) {
        self.vec(t.position);
        self.quat(t.rotation);
    }
    fn hand(&mut self, h: Hand) {
        h.bend.iter().for_each(|b| self.fs(b));
        self.fs(&h.spread);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn pad(&mut self, p: Pad) {
        self.u32(p.buttons);
        self.f(p.left_trigger);
        self.f(p.right_trigger);
        self.fs(&p.left_stick);
        self.fs(&p.right_stick);
    }
    fn desk(&mut self, d: Desk) {
        d.keys.iter().for_each(|k| self.u64(*k));
        self.u32(d.presses);
        self.fs(&d.mouse);
        self.0.push(d.buttons);
        self.f(d.mouse_idle);
        self.f(d.keys_idle);
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn small_quat(&mut self) -> Option<Quat> {
        let mut v = [0.0f32; 3];
        for x in &mut v {
            *x = i16::from_le_bytes(self.bytes::<2>()?) as f32 / 32767.0;
        }
        let w = (1.0 - v[0] * v[0] - v[1] * v[1] - v[2] * v[2]).max(0.0).sqrt();
        Some(Quat::from_xyzw(v[0], v[1], v[2], w).normalize())
    }
    fn link_pose(&mut self) -> Option<LinkPose> {
        let mask = u64::from_le_bytes(self.bytes::<8>()?);
        let mut bones = Vec::new();
        for i in 0..POSE_BONES.len() {
            if mask & (1 << i) != 0 {
                bones.push((i, self.small_quat()?));
            }
        }
        let hips_move = self.vec()?;
        let hips_height = self.f()?;
        let count = self.bytes::<1>()?[0] as usize;
        let mut shapes = Vec::with_capacity(count);
        for _ in 0..count {
            let len = self.bytes::<1>()?[0] as usize;
            let (name, rest) = (self.0.get(..len)?, self.0.get(len..)?);
            let name = std::str::from_utf8(name).ok()?.to_string();
            self.0 = rest;
            shapes.push((name, u16::from_le_bytes(self.bytes::<2>()?) as f32 / 65535.0));
        }
        Some(LinkPose { bones, hips_move, hips_height, shapes })
    }
    fn f(&mut self) -> Option<f32> {
        let (head, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(f32::from_le_bytes(*head)).filter(|v| v.is_finite())
    }
    fn fs<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f()?;
        }
        Some(out)
    }
    fn quat(&mut self) -> Option<Quat> {
        Some(Quat::from_array(self.fs::<4>()?).normalize())
    }
    fn vec(&mut self) -> Option<Vec3> {
        Some(Vec3::from_array(self.fs::<3>()?))
    }
    fn target(&mut self) -> Option<Target> {
        Some(Target { position: self.vec()?, rotation: self.quat()? })
    }
    fn hand(&mut self) -> Option<Hand> {
        let mut bend = [[0.0; 3]; 5];
        for b in &mut bend {
            *b = self.fs::<3>()?;
        }
        Some(Hand { bend, spread: self.fs::<5>()? })
    }
    fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*head))
    }
    fn u64(&mut self) -> Option<u64> {
        let (head, rest) = self.0.split_first_chunk::<8>()?;
        self.0 = rest;
        Some(u64::from_le_bytes(*head))
    }
    fn u8(&mut self) -> Option<u8> {
        let (head, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*head)
    }
    fn pad(&mut self) -> Option<Pad> {
        Some(Pad { buttons: self.u32()?, left_trigger: self.f()?, right_trigger: self.f()?, left_stick: self.fs::<2>()?, right_stick: self.fs::<2>()? })
    }
    fn desk(&mut self) -> Option<Desk> {
        let keys = [self.u64()?, self.u64()?, self.u64()?, self.u64()?];
        Some(Desk { keys, presses: self.u32()?, mouse: self.fs::<2>()?, buttons: self.u8()?, mouse_idle: self.f()?, keys_idle: self.f()? })
    }
}

/// Which parts a frame has (its first word's bits). New parts go at the end,
/// their values after all the others': an older Puppet reads what it knows
/// and leaves the rest
const HAS: [&str; 20] = [
    "shapes", "eyes", "eye_shapes", "head_turn", "head_position", "left_hand", "right_hand", "left_elbow", "right_elbow", "left_fingers", "right_fingers", "hips", "left_foot", "right_foot", "mouth", "mirror",
    // The controller held, the keyboard and mouse (Arms on them)
    "controller", "desk",
    // How it holds them (its Motion settings)
    "hold",
    // Its pose as it ends up
    "pose",
];

fn bit(name: &str) -> u32 {
    1 << HAS.iter().position(|n| *n == name).unwrap()
}

/// A frame packed (after the header)
pub fn pack(frame: &Frame) -> Vec<u8> {
    let s = &frame.snapshot;
    let mut has = 0u32;
    let mut w = Writer(Vec::with_capacity(800));
    w.0.extend_from_slice(&[0; 4]);
    w.f(frame.user_height);
    if let Some(v) = s.shapes {
        has |= bit("shapes");
        w.fs(&v);
    }
    if let Some([l, r]) = s.eyes {
        has |= bit("eyes");
        w.quat(l);
        w.quat(r);
    }
    if let Some(v) = s.eye_shapes {
        has |= bit("eye_shapes");
        w.fs(&v);
    }
    if let Some(q) = s.head_turn {
        has |= bit("head_turn");
        w.quat(q);
    }
    if let Some(v) = s.head_position {
        has |= bit("head_position");
        w.vec(v);
    }
    for (name, t) in [("left_hand", s.left_hand), ("right_hand", s.right_hand)] {
        if let Some(t) = t {
            has |= bit(name);
            w.target(t);
        }
    }
    for (name, v) in [("left_elbow", s.left_elbow), ("right_elbow", s.right_elbow)] {
        if let Some(v) = v {
            has |= bit(name);
            w.vec(v);
        }
    }
    for (name, h) in [("left_fingers", s.left_fingers), ("right_fingers", s.right_fingers)] {
        if let Some(h) = h {
            has |= bit(name);
            w.hand(h);
        }
    }
    for (name, t) in [("hips", s.hips), ("left_foot", s.left_foot), ("right_foot", s.right_foot)] {
        if let Some(t) = t {
            has |= bit(name);
            w.target(t);
        }
    }
    if let Some((open, vowels)) = frame.mouth {
        has |= bit("mouth");
        w.f(open);
        w.fs(&vowels);
    }
    if frame.mirror {
        has |= bit("mirror");
    }
    if let Some(p) = s.controller {
        has |= bit("controller");
        w.pad(p);
    }
    if let Some(d) = s.desk {
        has |= bit("desk");
        w.desk(d);
    }
    if let Some(p) = &frame.pose {
        has |= bit("pose");
        w.link_pose(p);
    }
    if let Some(h) = frame.hold {
        has |= bit("hold");
        w.fs(&[h.controller_offset[0], h.controller_offset[1], h.hand_offset[0], h.hand_offset[1], h.hand_roll, h.hand_forward, h.thumb_lift, h.desk_offset[0], h.desk_offset[1]]);
        // (after the nine an older Puppet reads: the frame's last value)
        w.f(h.held.unwrap_or(1.0));
    }
    w.0[..4].copy_from_slice(&has.to_le_bytes());
    w.0
}

/// A packed frame read back (None: cut short or broken)
pub fn unpack(bytes: &[u8]) -> Option<Frame> {
    let (head, rest) = bytes.split_first_chunk::<4>()?;
    let has = u32::from_le_bytes(*head);
    let on = |name: &str| has & bit(name) != 0;
    let mut r = Reader(rest);
    let mut s = Snapshot::default();
    let user_height = r.f()?;
    if on("shapes") {
        s.shapes = Some(r.fs::<52>()?);
    }
    if on("eyes") {
        s.eyes = Some([r.quat()?, r.quat()?]);
    }
    if on("eye_shapes") {
        s.eye_shapes = Some(r.fs::<EYE_SHAPES>()?);
    }
    if on("head_turn") {
        s.head_turn = Some(r.quat()?);
    }
    if on("head_position") {
        s.head_position = Some(r.vec()?);
    }
    if on("left_hand") {
        s.left_hand = Some(r.target()?);
    }
    if on("right_hand") {
        s.right_hand = Some(r.target()?);
    }
    if on("left_elbow") {
        s.left_elbow = Some(r.vec()?);
    }
    if on("right_elbow") {
        s.right_elbow = Some(r.vec()?);
    }
    if on("left_fingers") {
        s.left_fingers = Some(r.hand()?);
    }
    if on("right_fingers") {
        s.right_fingers = Some(r.hand()?);
    }
    if on("hips") {
        s.hips = Some(r.target()?);
    }
    if on("left_foot") {
        s.left_foot = Some(r.target()?);
    }
    if on("right_foot") {
        s.right_foot = Some(r.target()?);
    }
    let mouth = if on("mouth") { Some((r.f()?, r.fs::<5>()?)) } else { None };
    if on("controller") {
        s.controller = Some(r.pad()?);
    }
    if on("desk") {
        s.desk = Some(r.desk()?);
    }
    let pose = if on("pose") { Some(r.link_pose()?) } else { None };
    let hold = if on("hold") {
        let v = r.fs::<9>()?;
        // (an older Puppet sends nine)
        let held = r.f().map(|w| w.clamp(0.0, 1.0));
        Some(Hold { controller_offset: [v[0], v[1]], hand_offset: [v[2], v[3]], hand_roll: v[4], hand_forward: v[5], thumb_lift: v[6], desk_offset: [v[7], v[8]], held })
    } else {
        None
    };
    Some(Frame { snapshot: s, mouth, user_height, mirror: on("mirror"), hold, pose })
}

fn packet(token: u64, kind: u8, seq: u32, body: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(HEADER + body.len());
    p.extend_from_slice(MAGIC);
    p.extend_from_slice(&token.to_le_bytes());
    p.push(kind);
    p.extend_from_slice(&seq.to_le_bytes());
    p.extend_from_slice(body);
    p
}

/// A packet's kind, sequence and body, when it's ours with this token
fn open_packet(bytes: &[u8], token: u64) -> Option<(u8, u32, &[u8])> {
    if bytes.len() < HEADER || &bytes[..4] != MAGIC || u64::from_le_bytes(bytes[4..12].try_into().ok()?) != token {
        return None;
    }
    Some((bytes[12], u32::from_le_bytes(bytes[13..17].try_into().ok()?), &bytes[HEADER..]))
}

// ---------------------------------------------------------------------------
// Where the internet sees us: STUN (RFC 5389's binding request)

const STUN_SERVERS: [&str; 2] = ["stun.l.google.com:19302", "stun1.l.google.com:19302"];
const STUN_MAGIC: u32 = 0x2112_A442;

fn stun_request(id: [u8; 12]) -> Vec<u8> {
    let mut p = vec![0x00, 0x01, 0x00, 0x00];
    p.extend_from_slice(&STUN_MAGIC.to_be_bytes());
    p.extend_from_slice(&id);
    p
}

/// The address a STUN answer says we're seen at
fn stun_answer(bytes: &[u8], id: [u8; 12]) -> Option<SocketAddrV4> {
    if bytes.len() < 20 || bytes[0..2] != [0x01, 0x01] || bytes[8..20] != id {
        return None;
    }
    let len = u16::from_be_bytes([bytes[2], bytes[3]]) as usize;
    let mut at = 20;
    let end = (20 + len).min(bytes.len());
    let mut plain = None;
    while at + 4 <= end {
        let kind = u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let size = u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
        let v = bytes.get(at + 4..at + 4 + size)?;
        if v.len() >= 8 && v[1] == 1 {
            let port = u16::from_be_bytes([v[2], v[3]]);
            let ip = u32::from_be_bytes([v[4], v[5], v[6], v[7]]);
            match kind {
                // XOR-MAPPED-ADDRESS
                0x0020 => return Some(SocketAddrV4::new(Ipv4Addr::from(ip ^ STUN_MAGIC), port ^ (STUN_MAGIC >> 16) as u16)),
                // MAPPED-ADDRESS (old servers)
                0x0001 => plain = Some(SocketAddrV4::new(Ipv4Addr::from(ip), port)),
                _ => {}
            }
        }
        at += 4 + size.div_ceil(4) * 4;
    }
    plain
}

/// Where `socket` is seen from the internet, by each STUN server that answered
fn public_addresses(socket: &UdpSocket) -> Vec<SocketAddrV4> {
    let mut out = Vec::new();
    for server in STUN_SERVERS {
        let Some(addr) = server.to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())) else { continue };
        let id: [u8; 12] = std::array::from_fn(|_| fastrand_u8());
        for _ in 0..3 {
            if socket.send_to(&stun_request(id), addr).is_err() {
                break;
            }
            let until = Instant::now() + Duration::from_millis(700);
            let mut buf = [0u8; 512];
            let mut got = None;
            while Instant::now() < until {
                match socket.recv_from(&mut buf) {
                    Ok((n, from)) if from == addr => {
                        got = stun_answer(&buf[..n], id);
                        if got.is_some() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
            if let Some(a) = got {
                out.push(a);
                break;
            }
        }
    }
    out
}

/// This PC's address on its own network (the friend may be behind the same router)
fn local_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // (no packet goes out: connect only picks the route)
    s.connect("8.8.8.8:80").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V4(a) => Some(*a.ip()),
        _ => None,
    }
}

fn fastrand_u8() -> u8 {
    (random_u64() & 0xFF) as u8
}

/// A random number (the clock, the thread and an address, mixed)
fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let here = &h as *const _ as usize;
    h.write_usize(here);
    h.finish()
}

// ---------------------------------------------------------------------------
// The meeting point: a Google Apps Script web app, asked through curl.exe

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Asks the meeting point `action` with `params`: its JSON answer (an error
/// when it says ok: false, or can't be reached)
fn ask(url: &str, action: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    if !url.starts_with("https://") {
        return Err("the meeting point's link should start with https://".into());
    }
    let mut full = format!("{url}{}action={}", if url.contains('?') { '&' } else { '?' }, encode(action));
    for (k, v) in params {
        full.push_str(&format!("&{k}={}", encode(v)));
    }
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-s", "-L", "--max-time", "20", &full]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // (no console window popping up over OBS)
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("couldn't run curl.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!("the meeting point didn't answer (curl: {})", out.status));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "the meeting point's answer isn't what Puppet expects (is the link the web app's /exec link, deployed for Anyone?)".to_string())?;
    if v["ok"].as_bool() == Some(true) {
        Ok(v)
    } else {
        Err(v["error"].as_str().unwrap_or("the meeting point said no").to_string())
    }
}

/// Who runs each meeting point (its link → its owner's name, or why not known)
/// (None: being asked now)
static OWNERS: Mutex<Option<HashMap<String, Option<Result<String, String>>>>> = Mutex::new(None);

/// Who runs the meeting point at `url` (the consent names them): None while
/// it's being asked (asked once, in the background)
pub fn owner(url: &str) -> Option<Result<String, String>> {
    let url = url.trim().to_string();
    if url.is_empty() {
        return Some(Err("no meeting point".into()));
    }
    let mut owners = OWNERS.lock().unwrap();
    let map = owners.get_or_insert_with(HashMap::new);
    if let Some(known) = map.get(&url) {
        return known.clone();
    }
    map.insert(url.clone(), None);
    drop(owners);
    let asked = url.clone();
    thread::spawn(move || {
        let found = ask(&asked, "hello", &[]).map(|v| v["owner"].as_str().unwrap_or("(unnamed)").to_string());
        if let Some(map) = OWNERS.lock().unwrap().as_mut() {
            map.insert(asked, Some(found));
        }
    });
    None
}

/// Forgets who runs `url` (asked again next time: after it failed)
pub fn forget_owner(url: &str) {
    if let Some(map) = OWNERS.lock().unwrap().as_mut() {
        map.remove(url.trim());
    }
}

// ---------------------------------------------------------------------------
// The sessions: a Character's (hosting, receiving) and the friend's (joining, sending)

/// How long without a packet before it's lost, and a frame stays fresh
const LOST: Duration = Duration::from_secs(15);
const FRESH: Duration = Duration::from_millis(800);
/// How long a join code waits for the friend
const WAIT: Duration = Duration::from_secs(300);

struct Session {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    /// The friend's latest frame and when (a Character's)
    frame: Arc<Mutex<Option<(Frame, Instant)>>>,
    connected: Arc<AtomicBool>,
    /// What one connecting by itself was started with ("" one from a code)
    params: String,
}

impl Session {
    fn new(status: &str) -> Session {
        Session { stop: Arc::new(AtomicBool::new(false)), status: Arc::new(Mutex::new(status.into())), frame: Arc::new(Mutex::new(None)), connected: Arc::new(AtomicBool::new(false)), params: String::new() }
    }
}

/// One streamer the friend sends to: by a join code (its name the code), or
/// by itself ("tag:<their Character's tag>", from the Puppet source `owner`)
struct Join {
    name: String,
    owner: usize,
    session: Session,
    /// (by itself: the secret tags are made with, to name the streamer)
    tags: [u8; 32],
}

impl Join {
    /// As shown: the code, or the streamer's Discord name (the one in the
    /// call whose tag it is)
    fn label(&self) -> String {
        match self.name.strip_prefix("tag:") {
            Some(tag) => crate::discord::people().into_iter().find(|(id, _)| receiver_tag(&self.tags, id) == tag).map(|(_, n)| n).unwrap_or_else(|| "a streamer".into()),
            None => self.name.clone(),
        }
    }
}

/// Each Character's session (by its source), and the friend's: one per
/// streamer they send to (by the join code, without the address: never shown)
static HOSTS: Mutex<Option<HashMap<usize, Session>>> = Mutex::new(None);
static JOINS: Mutex<Vec<Join>> = Mutex::new(Vec::new());
/// How many streamers one Puppet sends to at once
pub const MAX_JOINS: usize = 8;

fn set(status: &Mutex<String>, text: impl Into<String>) {
    let text = text.into();
    let mut s = status.lock().unwrap();
    if *s != text {
        crate::log(&format!("[Puppet] 🌍 {text}"));
        *s = text;
    }
}

/// A Character starts waiting for its friend: through the meeting point at
/// `url`, or directly on `port` (0: through the meeting point)
pub fn host_start(key: usize, url: String, port: u16) {
    host_stop(key);
    let session = Session::new("starting…");
    let (stop, status, frame, connected) = (session.stop.clone(), session.status.clone(), session.frame.clone(), session.connected.clone());
    HOSTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, session);
    thread::Builder::new()
        .name("puppet link host".into())
        .spawn(move || {
            if let Err(e) = host_run(&url, port, &stop, &status, &frame, &connected) {
                set(&status, format!("⚠️ {e}"));
            }
            connected.store(false, Ordering::SeqCst);
        })
        .ok();
}

pub fn host_stop(key: usize) {
    if let Some(s) = HOSTS.lock().unwrap().as_mut().and_then(|m| m.remove(&key)) {
        s.stop.store(true, Ordering::SeqCst);
    }
}

/// A Character's session's status ("" none)
pub fn host_status(key: usize) -> String {
    HOSTS.lock().unwrap().as_ref().and_then(|m| m.get(&key)).map(|s| s.status.lock().unwrap().clone()).unwrap_or_default()
}

pub fn host_connected(key: usize) -> bool {
    HOSTS.lock().unwrap().as_ref().and_then(|m| m.get(&key)).is_some_and(|s| s.connected.load(Ordering::SeqCst))
}

/// A Character's friend's latest frame, while fresh
pub fn host_frame(key: usize) -> Option<Frame> {
    let hosts = HOSTS.lock().unwrap();
    let s = hosts.as_ref()?.get(&key)?;
    let f = s.frame.lock().unwrap();
    f.as_ref().filter(|(_, at)| at.elapsed() < FRESH).map(|(f, _)| f.clone())
}

/// A join code as shown: its code alone ("<address>:<port> <code>"'s last
/// word: the address is never shown), upper case
fn shown_code(code: &str) -> String {
    code.split_whitespace().last().unwrap_or("").to_ascii_uppercase()
}

/// The friend starts sending to one more Character: `code` from the meeting
/// point at `url`, or "<address>:<port> <code>" directly. The same code again
/// starts over; those that ended make room. Err: already sending to as many
/// as it can
pub fn join_start(url: String, code: String) -> Result<(), String> {
    let name = shown_code(&code);
    let session = Session::new("starting…");
    let (stop, status, connected) = (session.stop.clone(), session.status.clone(), session.connected.clone());
    {
        let mut joins = JOINS.lock().unwrap();
        joins.retain(|j| {
            let keep = j.name != name && !j.session.stop.load(Ordering::SeqCst);
            if !keep {
                j.session.stop.store(true, Ordering::SeqCst);
            }
            keep
        });
        if joins.len() >= MAX_JOINS {
            return Err(format!("already sending to {MAX_JOINS} streamers: stop first"));
        }
        joins.push(Join { name, owner: 0, session, tags: [0; 32] });
    }
    let ended = stop.clone();
    thread::Builder::new()
        .name("puppet link join".into())
        .spawn(move || {
            if let Err(e) = join_run(&url, &code, &stop, &status, &connected) {
                set(&status, format!("⚠️ {e}"));
            }
            connected.store(false, Ordering::SeqCst);
            // (ended: its status stays shown, its place free for another)
            ended.store(true, Ordering::SeqCst);
        })
        .ok();
    Ok(())
}

/// Every streamer this Puppet sends to: stopped
pub fn join_stop() {
    for j in JOINS.lock().unwrap().drain(..) {
        j.session.stop.store(true, Ordering::SeqCst);
    }
}

/// The friend's sessions' status ("" none): one alone as it is, several a
/// line each with its code
pub fn join_status() -> String {
    let joins = JOINS.lock().unwrap();
    match joins.as_slice() {
        [] => String::new(),
        [j] => j.session.status.lock().unwrap().clone(),
        all => all.iter().map(|j| format!("{}: {}", j.label(), j.session.status.lock().unwrap())).collect::<Vec<_>>().join("\n"),
    }
}

/// How many streamers it's sending to now
pub fn join_connected() -> usize {
    JOINS.lock().unwrap().iter().filter(|j| j.session.connected.load(Ordering::SeqCst)).count()
}

/// OBS unloading the plugin: every session told to stop
pub fn stop_all() {
    for x in SENDERS.lock().unwrap().drain(..) {
        x.stop.store(true, Ordering::SeqCst);
    }
    join_stop();
    if let Some(m) = HOSTS.lock().unwrap().as_mut() {
        for (_, s) in m.drain() {
            s.stop.store(true, Ordering::SeqCst);
        }
    }
}

// ---------------------------------------------------------------------------
// By Discord and a password: no code. The friend sending gives only a
// password: their Puppet sends to every Character that names them (their
// Discord id) with that password, as many as come. A Character waits at the
// meeting point (every ROOM_EVERY) while its friend is in the Discord call,
// and lists itself in its friend's "sender room" (made from the friend's id
// and the password) under a tag of its own; the friend's Puppet reads that
// list and meets each tag in a room of its own (the tag, the friend's id,
// the password), as before. The meeting point sees only rooms and tags made
// from those, stretched: never an id or the password, and it can't make a
// session's token (from a secret it never sees, and both sides' nonces)

/// How often a side waiting asks the meeting point (it runs on its owner's
/// free Google allowance)
const ROOM_EVERY: Duration = Duration::from_secs(10);
/// The shortest password
pub const MIN_PASSWORD: usize = 8;
const OLD_MEETING_POINT: &str = "this meeting point is older than this Puppet: its owner deploys meeting-point/Code.gs again (Deploy → Manage deployments → Edit → New version)";

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    use hmac::{Hmac, Mac};
    let mut m = <Hmac<sha2::Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key");
    m.update(data);
    m.finalize().into_bytes().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The streamer's and friend's Discord ids and their password made into
/// (the room the meeting point knows them by, the secret it never sees)
fn room_keys(streamer: &str, friend: &str, password: &str) -> (String, [u8; 32]) {
    use sha2::{Digest, Sha256};
    let mut base: [u8; 32] = Sha256::digest(format!("theater-puppet-room-v1\0{streamer}\0{friend}\0{password}")).into();
    // (Stretched: a password can't be tried fast against a room)
    for _ in 0..100_000 {
        base = Sha256::digest(base).into();
    }
    (hex(&hmac(&base, b"room")), hmac(&base, b"secret"))
}

/// A sender's Discord id and password made into (their sender room, where
/// Characters list themselves; the secret their tags are made with)
fn sender_keys(sender: &str, password: &str) -> (String, [u8; 32]) {
    use sha2::{Digest, Sha256};
    let mut base: [u8; 32] = Sha256::digest(format!("theater-puppet-sender-v1\0{sender}\0{password}")).into();
    for _ in 0..100_000 {
        base = Sha256::digest(base).into();
    }
    (hex(&hmac(&base, b"sender room")), hmac(&base, b"tags"))
}

/// A Character's tag in its friend's sender room: from this PC's Discord id
/// (the meeting point never sees it), 32 hex digits
fn receiver_tag(tags: &[u8; 32], me: &str) -> String {
    hex(&hmac(tags, format!("tag\0{me}").as_bytes()))[..32].to_string()
}

/// A session's token: from the secret and both sides' nonces
fn room_token(secret: &[u8; 32], host_nonce: &str, friend_nonce: &str) -> u64 {
    let h = hmac(secret, format!("token\0{host_nonce}\0{friend_nonce}").as_bytes());
    u64::from_le_bytes(h[..8].try_into().unwrap())
}

fn nonce() -> String {
    format!("{:016x}", random_u64())
}

/// Sleeps `d`, or less when stopped: whether it was
fn stopped_during(stop: &AtomicBool, d: Duration) -> bool {
    let until = Instant::now() + d;
    while Instant::now() < until {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    stop.load(Ordering::SeqCst)
}

/// Waits until Discord says who this PC is and `other` is in the call: (our
/// id, their name); None when stopped
fn wait_for_call(other: &str, stop: &AtomicBool, status: &Mutex<String>) -> Option<(String, String)> {
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        let name = crate::discord::name(other).unwrap_or_else(|| format!("Discord user {other}"));
        match crate::discord::me() {
            None => set(status, "waiting for Discord: turn on 💬 Discord voice in Puppet Configuration with your call's channel id (and keep the Discord app open)"),
            Some(_) if !crate::discord::online(other) => set(status, format!("waiting for {name} to join your Discord call")),
            Some(me) => return Some((me, name)),
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// The meeting point's answer for a room: the other side's (address, its
/// own network's, nonce), asked every ROOM_EVERY while `present` (the other
/// side in the call, or still listed). None: they left, or stopped
fn room_wait(url: &str, action: &str, params: &[(&str, &str)], present: &dyn Fn() -> bool, stop: &AtomicBool, status: &Mutex<String>, waiting: &str) -> Result<Option<(String, String, String)>, String> {
    let (addr, local, their_nonce) = if action == "room_host" { ("friend", "friend_local", "friend_nonce") } else { ("host", "host_local", "host_nonce") };
    let mut last = Instant::now() - ROOM_EVERY;
    loop {
        if stop.load(Ordering::SeqCst) || !present() {
            return Ok(None);
        }
        if last.elapsed() >= ROOM_EVERY {
            last = Instant::now();
            match ask(url, action, params) {
                Ok(v) => {
                    let a = v[addr].as_str().unwrap_or("");
                    if !a.is_empty() {
                        let get = |k: &str| v[k].as_str().unwrap_or("").to_string();
                        return Ok(Some((a.to_string(), get(local), get(their_nonce))));
                    }
                    set(status, waiting);
                }
                Err(e) if e.contains("unknown action") => return Err(OLD_MEETING_POINT.into()),
                // (Their Puppet isn't there yet)
                Err(e) if e.contains("not there") => set(status, waiting),
                Err(e) => set(status, format!("⚠️ {e} (trying again)")),
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// A Character's side: waits for its friend while they're in the call,
/// connects, and again after a drop, until stopped
fn room_host_run(url: &str, friend: &str, password: &str, stop: &AtomicBool, status: &Mutex<String>, frame: &Mutex<Option<(Frame, Instant)>>, connected: &AtomicBool) -> Result<(), String> {
    // (their sender room: the same whoever this PC is)
    let (sender_room, tags) = sender_keys(friend, password);
    let mut keys: Option<(String, String, String, [u8; 32])> = None;
    loop {
        let Some((me, name)) = wait_for_call(friend, stop, status) else { return Ok(()) };
        if keys.as_ref().is_none_or(|(m, ..)| *m != me) {
            let tag = receiver_tag(&tags, &me);
            let (room, secret) = room_keys(&tag, friend, password);
            keys = Some((me.clone(), tag, room, secret));
        }
        let (_, tag, room, secret) = keys.clone().unwrap();
        let socket = bind(0).map_err(|e| e.to_string())?;
        set(status, "asking where this PC is on the internet…");
        let (public, local) = match where_we_are(&socket) {
            Ok(a) => a,
            Err(e) => {
                set(status, format!("⚠️ {e}"));
                if stopped_during(stop, ROOM_EVERY) {
                    return Ok(());
                }
                continue;
            }
        };
        let mine = nonce();
        let waiting = format!("{name} is in your call: waiting for their Puppet (the same password on both sides?)");
        set(status, waiting.as_str());
        let found = room_wait(url, "room_host", &[("room", &room), ("addr", &public), ("local", &local), ("nonce", &mine), ("sender", &sender_room), ("tag", &tag)], &|| crate::discord::online(friend), stop, status, &waiting)?;
        let Some((f, f_local, f_nonce)) = found else {
            let _ = ask(url, "room_done", &[("room", &room), ("nonce", &mine)]);
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            continue;
        };
        let token = room_token(&secret, &mine, &f_nonce);
        let reached = punch(&socket, token, &addresses(&[&f, &f_local]), stop, status, Duration::from_secs(30));
        let _ = ask(url, "room_done", &[("room", &room), ("nonce", &mine)]);
        match reached {
            Ok(addr) => {
                connected.store(true, Ordering::SeqCst);
                set(status, format!("✅ connected: {name}'s tracking moves this character"));
                let lost = receive(&socket, token, addr, stop, status, frame).is_err();
                connected.store(false, Ordering::SeqCst);
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                if lost {
                    set(status, format!("lost {name}: connecting again while they're in your call"));
                }
            }
            Err(_) if stop.load(Ordering::SeqCst) => return Ok(()),
            Err(e) => set(status, format!("⚠️ {e}")),
        }
        if stopped_during(stop, Duration::from_secs(3)) {
            return Ok(());
        }
    }
}

/// The friend's side, for one Character listed in their sender room (its
/// `tag`): meets it while it's listed, connects and sends, and again after
/// a drop, until stopped or no longer listed
fn room_join_run(url: &str, tag: &str, password: &str, listed: &dyn Fn() -> bool, stop: &AtomicBool, status: &Mutex<String>, connected: &AtomicBool) -> Result<(), String> {
    let mut keys: Option<(String, String, [u8; 32])> = None;
    loop {
        if stop.load(Ordering::SeqCst) || !listed() {
            return Ok(());
        }
        let Some(me) = crate::discord::me() else {
            set(status, "waiting for Discord: turn on 💬 Discord voice in Puppet Configuration (and keep the Discord app open)");
            if stopped_during(stop, Duration::from_secs(1)) {
                return Ok(());
            }
            continue;
        };
        if keys.as_ref().is_none_or(|(m, ..)| *m != me) {
            let (room, secret) = room_keys(tag, &me, password);
            keys = Some((me.clone(), room, secret));
        }
        let (_, room, secret) = keys.clone().unwrap();
        let socket = bind(0).map_err(|e| e.to_string())?;
        set(status, "asking where this PC is on the internet…");
        let (public, local) = match where_we_are(&socket) {
            Ok(a) => a,
            Err(e) => {
                set(status, format!("⚠️ {e}"));
                if stopped_during(stop, ROOM_EVERY) {
                    return Ok(());
                }
                continue;
            }
        };
        let mine = nonce();
        let waiting = "a streamer's Character is waiting: meeting it…";
        set(status, waiting);
        let found = room_wait(url, "room_join", &[("room", &room), ("addr", &public), ("local", &local), ("nonce", &mine)], listed, stop, status, waiting)?;
        let Some((h, h_local, h_nonce)) = found else {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            continue;
        };
        let token = room_token(&secret, &h_nonce, &mine);
        match punch(&socket, token, &addresses(&[&h, &h_local]), stop, status, Duration::from_secs(30)) {
            Ok(addr) => {
                connected.store(true, Ordering::SeqCst);
                set(status, "✅ connected: sending your tracking");
                let lost = send(&socket, token, addr, stop, status).is_err();
                connected.store(false, Ordering::SeqCst);
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                if lost {
                    set(status, "lost: connecting again while their Character waits");
                }
            }
            Err(_) if stop.load(Ordering::SeqCst) => return Ok(()),
            Err(e) => set(status, format!("⚠️ {e}")),
        }
        if stopped_during(stop, Duration::from_secs(3)) {
            return Ok(());
        }
    }
}

/// Whether a password is long enough
pub fn password_ok(password: &str) -> bool {
    password.chars().count() >= MIN_PASSWORD
}

/// A Character connects by itself with its friend (their Discord id, the
/// password) while they're in the call; the same one already running stays
pub fn host_auto(key: usize, url: String, friend: String, password: String) {
    let params = format!("{url}\0{friend}\0{password}");
    if HOSTS.lock().unwrap().as_ref().and_then(|m| m.get(&key)).is_some_and(|s| s.params == params && !s.stop.load(Ordering::SeqCst)) {
        return;
    }
    host_stop(key);
    let mut session = Session::new("starting…");
    session.params = params;
    let (stop, status, frame, connected) = (session.stop.clone(), session.status.clone(), session.frame.clone(), session.connected.clone());
    HOSTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, session);
    thread::Builder::new()
        .name("puppet link host by itself".into())
        .spawn(move || {
            if let Err(e) = room_host_run(&url, &friend, &password, &stop, &status, &frame, &connected) {
                set(&status, format!("⚠️ {e}"));
            }
            connected.store(false, Ordering::SeqCst);
        })
        .ok();
}

/// Whether a Character's session is one connecting by itself
pub fn host_is_auto(key: usize) -> bool {
    HOSTS.lock().unwrap().as_ref().and_then(|m| m.get(&key)).is_some_and(|s| !s.params.is_empty())
}

/// A Puppet source sending by itself (its password): its sender room read
/// every ROOM_EVERY, a session for each Character listed there
struct Sender {
    owner: usize,
    params: String,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
}
static SENDERS: Mutex<Vec<Sender>> = Mutex::new(Vec::new());

/// A Puppet source (`owner`) sends by itself to every Character naming this
/// PC's Discord id with `password` ("" stops it); the same one running stays
pub fn send_auto(owner: usize, url: &str, password: &str) {
    let params = format!("{url}\0{password}");
    {
        let mut senders = SENDERS.lock().unwrap();
        if senders.iter().any(|x| x.owner == owner && x.params == params && !x.stop.load(Ordering::SeqCst)) {
            return;
        }
        senders.retain(|x| {
            if x.owner == owner {
                x.stop.store(true, Ordering::SeqCst);
            }
            x.owner != owner
        });
    }
    // (its sessions end with it)
    JOINS.lock().unwrap().retain(|j| {
        if j.owner == owner {
            j.session.stop.store(true, Ordering::SeqCst);
        }
        j.owner != owner
    });
    if password.is_empty() || url.is_empty() {
        return;
    }
    let sender = Sender { owner, params, stop: Arc::new(AtomicBool::new(false)), status: Arc::new(Mutex::new("starting…".into())) };
    let (stop, status) = (sender.stop.clone(), sender.status.clone());
    SENDERS.lock().unwrap().push(sender);
    let (url, password) = (url.to_string(), password.to_string());
    thread::Builder::new()
        .name("puppet link sender".into())
        .spawn(move || {
            if let Err(e) = sender_run(owner, &url, &password, &stop, &status) {
                set(&status, format!("⚠️ {e}"));
            }
        })
        .ok();
}

/// The Characters listed in the sender room now (by tag), shared with each one's session
type Listed = Arc<Mutex<Vec<String>>>;

fn sender_run(owner: usize, url: &str, password: &str, stop: &AtomicBool, status: &Mutex<String>) -> Result<(), String> {
    let listed: Listed = Arc::new(Mutex::new(Vec::new()));
    let mut keys: Option<(String, String, [u8; 32])> = None;
    let mut last = Instant::now() - ROOM_EVERY;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let Some(me) = crate::discord::me() else {
            set(status, "waiting for Discord: turn on 💬 Discord voice in Puppet Configuration (and keep the Discord app open)");
            thread::sleep(Duration::from_millis(250));
            continue;
        };
        if keys.as_ref().is_none_or(|(m, ..)| *m != me) {
            let (room, tags) = sender_keys(&me, password);
            keys = Some((me.clone(), room, tags));
        }
        let (_, room, tags) = keys.clone().unwrap();
        if last.elapsed() >= ROOM_EVERY {
            last = Instant::now();
            match ask(url, "listeners", &[("sender", &room)]) {
                Ok(v) => {
                    let now: Vec<String> = v["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect();
                    *listed.lock().unwrap() = now.clone();
                    start_joins(owner, url, password, &now, &tags, &listed);
                    let sending = JOINS.lock().unwrap().iter().filter(|j| j.owner == owner && j.session.connected.load(Ordering::SeqCst)).count();
                    set(status, match sending {
                        0 => "ready: sending to any streamer's Character that names your Discord ID with this password".to_string(),
                        n => format!("sending to {n} streamer(s)"),
                    });
                }
                Err(e) if e.contains("unknown action") => return Err(OLD_MEETING_POINT.into()),
                Err(e) => set(status, format!("⚠️ {e} (trying again)")),
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// A session for each tag listed that has none (those ended let go)
fn start_joins(owner: usize, url: &str, password: &str, now: &[String], tags: &[u8; 32], listed: &Listed) {
    let mut joins = JOINS.lock().unwrap();
    joins.retain(|j| !(j.owner == owner && j.session.stop.load(Ordering::SeqCst)));
    for tag in now {
        let name = format!("tag:{tag}");
        if joins.iter().any(|j| j.owner == owner && j.name == name) {
            continue;
        }
        if joins.len() >= MAX_JOINS {
            break;
        }
        let mut session = Session::new("starting…");
        session.params = tag.clone();
        let (stop, status, connected) = (session.stop.clone(), session.status.clone(), session.connected.clone());
        joins.push(Join { name, owner, session, tags: *tags });
        let (url, tag, password, listed) = (url.to_string(), tag.clone(), password.to_string(), listed.clone());
        let ended = stop.clone();
        thread::Builder::new()
            .name("puppet link send".into())
            .spawn(move || {
                let still = || listed.lock().unwrap().contains(&tag);
                if let Err(e) = room_join_run(&url, &tag, &password, &still, &stop, &status, &connected) {
                    set(&status, format!("⚠️ {e}"));
                }
                connected.store(false, Ordering::SeqCst);
                ended.store(true, Ordering::SeqCst);
            })
            .ok();
    }
}

/// A Puppet source's 🌍 status: sending by itself, and each streamer's
/// session (a line each)
pub fn send_status(owner: usize) -> String {
    [sender_status(owner), join_status()].into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// A Puppet source's sending status ("" not sending by itself)
pub fn sender_status(owner: usize) -> String {
    SENDERS.lock().unwrap().iter().find(|x| x.owner == owner).map(|x| x.status.lock().unwrap().clone()).unwrap_or_default()
}

/// A join code: four letters and four digits (no letters that look alike)
pub fn make_code() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ";
    let r = random_u64();
    let letters: String = (0..4).map(|i| LETTERS[((r >> (i * 8)) % LETTERS.len() as u64) as usize] as char).collect();
    format!("{letters}-{:04}", (r >> 32) % 10000)
}

/// A direct session's token, from its code (both sides type the same)
pub fn code_token(code: &str) -> u64 {
    // FNV-1a over the code, upper case, without spaces or dashes
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3))
}

fn bind(port: u16) -> io::Result<UdpSocket> {
    let s = UdpSocket::bind(("0.0.0.0", port))?;
    s.set_read_timeout(Some(Duration::from_millis(50)))?;
    Ok(s)
}

/// The addresses (public, and on its own network) a side leaves at the meeting point
fn where_we_are(socket: &UdpSocket) -> Result<(String, String), String> {
    let port = socket.local_addr().map_err(|e| e.to_string())?.port();
    let public = public_addresses(socket);
    let first = public.first().ok_or("couldn't learn this PC's internet address (no answer from Google's STUN servers: no internet, or UDP blocked)")?;
    if public.len() > 1 && public.iter().any(|a| a.port() != first.port()) {
        crate::log("[Puppet] 🌍 ⚠️ this router gives each destination its own port (symmetric NAT): a direct connection may not get through; Tailscale or a forwarded port does");
    }
    let local = local_ip().map(|ip| format!("{ip}:{port}")).unwrap_or_default();
    Ok((first.to_string(), local))
}

/// Both sides send hellos to each other's addresses until one comes back:
/// the address it came from
fn punch(socket: &UdpSocket, token: u64, to: &[SocketAddr], stop: &AtomicBool, status: &Mutex<String>, wait: Duration) -> Result<SocketAddr, String> {
    set(status, "reaching each other…");
    let until = Instant::now() + wait;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut buf = [0u8; 2048];
    while Instant::now() < until {
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        if last.elapsed() >= Duration::from_millis(200) {
            last = Instant::now();
            for addr in to {
                let _ = socket.send_to(&packet(token, KIND_HELLO, 0, &[]), addr);
            }
        }
        if let Ok((n, from)) = socket.recv_from(&mut buf) {
            if open_packet(&buf[..n], token).is_some() {
                // (one more, so the other side hears back too)
                let _ = socket.send_to(&packet(token, KIND_HELLO, 0, &[]), from);
                return Ok(from);
            }
        }
    }
    Err("couldn't get through to each other (a strict router on one side: try Tailscale, or a forwarded port and a direct code)".into())
}

fn addresses(list: &[&str]) -> Vec<SocketAddr> {
    let mut out: Vec<SocketAddr> = list.iter().filter_map(|a| a.trim().parse().ok()).collect();
    out.dedup();
    out
}

fn host_run(url: &str, port: u16, stop: &AtomicBool, status: &Mutex<String>, frame: &Mutex<Option<(Frame, Instant)>>, connected: &AtomicBool) -> Result<(), String> {
    let socket = bind(port).map_err(|e| format!("couldn't open port {port}: {e}"))?;
    let (token, friend) = if port != 0 {
        // Directly: our own code, the friend types our address with it
        let code = make_code();
        set(status, format!("waiting for your friend. Direct: they type <this PC's address>:{port} {code}"));
        let token = code_token(&code);
        let mut buf = [0u8; 2048];
        let started = Instant::now();
        let from = loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            if started.elapsed() > WAIT * 12 {
                return Err("nobody came (an hour): make a new code".into());
            }
            if let Ok((n, from)) = socket.recv_from(&mut buf) {
                if open_packet(&buf[..n], token).is_some() {
                    let _ = socket.send_to(&packet(token, KIND_HELLO, 0, &[]), from);
                    break from;
                }
            }
        };
        (token, from)
    } else {
        set(status, "asking where this PC is on the internet…");
        let (public, local) = where_we_are(&socket)?;
        let v = ask(url, "host", &[("addr", &public), ("local", &local)])?;
        let code = v["code"].as_str().ok_or("the meeting point gave no code")?.to_string();
        let token = u64::from_str_radix(v["token"].as_str().unwrap_or(""), 16).map_err(|_| "the meeting point gave no token")?;
        set(status, format!("join code: {code}   (your friend types it in their Theater Puppet → 🌍 Send my tracking; it lasts 5 minutes)"));
        // Waiting for the friend to join
        let started = Instant::now();
        let mut last_poll = Instant::now() - Duration::from_secs(10);
        let (friend, friend_local) = loop {
            if stop.load(Ordering::SeqCst) {
                let _ = ask(url, "done", &[("code", &code), ("token", &format!("{token:016x}"))]);
                return Ok(());
            }
            if started.elapsed() > WAIT {
                return Err("nobody joined in 5 minutes: make a new code".into());
            }
            if last_poll.elapsed() >= Duration::from_secs(2) {
                last_poll = Instant::now();
                if let Ok(v) = ask(url, "poll", &[("code", &code), ("token", &format!("{token:016x}"))]) {
                    let f = v["friend"].as_str().unwrap_or("");
                    if !f.is_empty() {
                        break (f.to_string(), v["friend_local"].as_str().unwrap_or("").to_string());
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        };
        let reached = punch(&socket, token, &addresses(&[&friend, &friend_local]), stop, status, Duration::from_secs(30));
        let _ = ask(url, "done", &[("code", &code), ("token", &format!("{token:016x}"))]);
        (token, reached?)
    };
    connected.store(true, Ordering::SeqCst);
    set(status, "✅ connected: your friend's tracking moves this character");
    receive(&socket, token, friend, stop, status, frame)
}

/// A Character's side, connected: frames in, a keepalive out each second
fn receive(socket: &UdpSocket, token: u64, friend: SocketAddr, stop: &AtomicBool, status: &Mutex<String>, frame: &Mutex<Option<(Frame, Instant)>>) -> Result<(), String> {
    let mut buf = [0u8; 2048];
    let mut heard = Instant::now();
    let mut kept = Instant::now();
    let mut last_seq = 0u32;
    // (what the frames hold, said in the status when it changes; the
    // status's first part kept)
    let base = status.lock().unwrap().clone();
    let mut said = String::new();
    let mut looked = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        if kept.elapsed() >= Duration::from_secs(1) {
            kept = Instant::now();
            let _ = socket.send_to(&packet(token, KIND_KEEP, 0, &[]), friend);
        }
        if heard.elapsed() > LOST {
            return Err("lost your friend (nothing for 15 seconds): make a new code".into());
        }
        let Ok((n, from)) = socket.recv_from(&mut buf) else { continue };
        let Some((kind, seq, body)) = open_packet(&buf[..n], token) else { continue };
        if from != friend {
            continue;
        }
        heard = Instant::now();
        match kind {
            KIND_FRAME if seq > last_seq || last_seq.wrapping_sub(seq) > u32::MAX / 2 => {
                last_seq = seq;
                if let Some(f) = unpack(body) {
                    if looked.elapsed() >= Duration::from_secs(1) {
                        looked = Instant::now();
                        let now = holds(&f);
                        if now != said {
                            set(status, format!("{base} (receiving: {now})"));
                            said = now;
                        }
                    }
                    *frame.lock().unwrap() = Some((f, Instant::now()));
                }
            }
            KIND_BYE => {
                set(status, "your friend stopped sending");
                return Ok(());
            }
            _ => {}
        }
    }
    let _ = socket.send_to(&packet(token, KIND_BYE, 0, &[]), friend);
    Ok(())
}

fn join_run(url: &str, code: &str, stop: &AtomicBool, status: &Mutex<String>, connected: &AtomicBool) -> Result<(), String> {
    let code = code.trim();
    let socket = bind(0).map_err(|e| e.to_string())?;
    // "<address>:<port> <code>": directly
    let (token, host) = if let Some((addr, direct_code)) = code.split_once(char::is_whitespace) {
        let to: SocketAddr = addr.trim().to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())).ok_or_else(|| format!("couldn't find {addr}"))?;
        let token = code_token(direct_code);
        (token, punch(&socket, token, &[to], stop, status, Duration::from_secs(30))?)
    } else {
        set(status, "asking where this PC is on the internet…");
        let (public, local) = where_we_are(&socket)?;
        let v = ask(url, "join", &[("code", code), ("addr", &public), ("local", &local)])?;
        let token = u64::from_str_radix(v["token"].as_str().unwrap_or(""), 16).map_err(|_| "the meeting point gave no token")?;
        let host = v["host"].as_str().unwrap_or("").to_string();
        let host_local = v["host_local"].as_str().unwrap_or("").to_string();
        (token, punch(&socket, token, &addresses(&[&host, &host_local]), stop, status, Duration::from_secs(30))?)
    };
    connected.store(true, Ordering::SeqCst);
    set(status, "✅ connected: sending your tracking");
    send(&socket, token, host, stop, status)
}

/// The Theater Puppet source sending (its address): its own input picks
/// choose what's sent, as they choose what moves it
static SENDING_AS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The Theater Puppet source whose tracking is sent
pub fn send_as(source: usize) {
    SENDING_AS.store(source, Ordering::SeqCst);
}

/// What's in a frame, as the Character's "Now" says it ("nothing" when empty)
fn holds(f: &Frame) -> String {
    let s = &f.snapshot;
    let mut parts = Vec::new();
    if f.pose.is_some() {
        parts.push("pose (their animations too)");
    }
    if s.shapes.is_some() || s.eye_shapes.is_some() {
        parts.push("face");
    }
    if s.head_turn.is_some() || s.head_position.is_some() {
        parts.push("head");
    }
    if s.left_hand.is_some() || s.right_hand.is_some() || s.controller.is_some() || s.desk.is_some() {
        parts.push("hands");
    }
    if s.hips.is_some() || s.left_foot.is_some() || s.right_foot.is_some() {
        parts.push("body");
    }
    if f.mouth.is_some_and(|(open, _)| open > 0.0) {
        parts.push("voice");
    }
    if parts.is_empty() { "nothing yet: is their tracking on?".into() } else { parts.join(", ") }
}

/// The friend's side, connected: what this Puppet tracks, 30 times a second
fn send(socket: &UdpSocket, token: u64, to: SocketAddr, stop: &AtomicBool, status: &Mutex<String>) -> Result<(), String> {
    let mut seq = 1u32;
    let mut buf = [0u8; 2048];
    let mut heard = Instant::now();
    let every = Duration::from_millis(33);
    let mut next = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        if Instant::now() >= next {
            next += every;
            if next < Instant::now() {
                next = Instant::now() + every;
            }
            let config = crate::tracking::config::get();
            // (as the sending Puppet's own picks say, over every Puppet's)
            let assign = crate::tracking::config::own(SENDING_AS.load(Ordering::SeqCst)).over(&config.assign);
            let frame = Frame {
                snapshot: crate::tracking::snapshot(&assign),
                mouth: crate::lipsync::mouth().map(|m| (m.open, m.vowels)),
                user_height: config.user_height,
                mirror: config.mirror,
                hold: *HOLD.lock().unwrap(),
                // (while the sending Puppet keeps it: its source shown)
                pose: POSE.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < Duration::from_millis(500)).map(|(p, _)| p.clone()),
            };
            let _ = socket.send_to(&packet(token, KIND_FRAME, seq, &pack(&frame)), to);
            seq = seq.wrapping_add(1).max(1);
        }
        if heard.elapsed() > LOST {
            return Err("lost the connection (nothing back for 15 seconds): join again with a new code".into());
        }
        if let Ok((n, from)) = socket.recv_from(&mut buf) {
            if from == to {
                if let Some((kind, ..)) = open_packet(&buf[..n], token) {
                    heard = Instant::now();
                    if kind == KIND_BYE {
                        set(status, "the other side stopped");
                        return Ok(());
                    }
                }
            }
        }
    }
    let _ = socket.send_to(&packet(token, KIND_BYE, 0, &[]), to);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame packed and read back is the same (and fits one packet)
    #[test]
    fn a_frame_goes_and_comes_back() {
        let mut s = Snapshot::default();
        let mut shapes = [0.0; 52];
        shapes[17] = 0.75;
        s.shapes = Some(shapes);
        s.head_turn = Some(Quat::from_rotation_y(0.4));
        s.head_position = Some(Vec3::new(0.0, 1.6, 0.1));
        s.right_hand = Some(Target { position: Vec3::new(0.3, 1.2, 0.2), rotation: Quat::from_rotation_x(0.2) });
        s.left_fingers = Some(Hand { bend: [[0.1, 0.2, 0.3]; 5], spread: [0.05; 5] });
        s.eye_shapes = Some([0.5; EYE_SHAPES]);
        let frame = Frame { snapshot: s, mouth: Some((0.6, [0.0, 1.0, 0.0, 0.0, 0.0])), user_height: 1.72, mirror: true, hold: Some(Hold { hand_roll: 12.0, desk_offset: [0.1, -0.2], held: Some(0.25), ..Default::default() }), pose: None };
        let bytes = pack(&frame);
        assert!(bytes.len() + HEADER < 1200, "{} bytes", bytes.len());
        let back = unpack(&bytes).unwrap();
        assert_eq!(back.snapshot.shapes.unwrap()[17], 0.75);
        assert_eq!(back.hold, frame.hold, "how it holds the controller");
        assert!(back.snapshot.head_turn.unwrap().abs_diff_eq(Quat::from_rotation_y(0.4), 1e-6));
        assert_eq!(back.snapshot.head_position, Some(Vec3::new(0.0, 1.6, 0.1)));
        assert_eq!(back.snapshot.right_hand.unwrap().position, Vec3::new(0.3, 1.2, 0.2));
        assert!(back.snapshot.left_hand.is_none() && back.snapshot.hips.is_none());
        assert_eq!(back.snapshot.left_fingers.unwrap().bend[4], [0.1, 0.2, 0.3]);
        assert_eq!(back.mouth, Some((0.6, [0.0, 1.0, 0.0, 0.0, 0.0])));
        assert_eq!((back.user_height, back.mirror), (1.72, true));
        // Cut short (into what must be there; the held value last may be missing): nothing
        assert!(unpack(&bytes[..bytes.len() - 7]).is_none());
        // An older Puppet's frame, without it: read, held not known
        assert_eq!(unpack(&bytes[..bytes.len() - 4]).unwrap().hold.unwrap().held, None);
        assert_eq!(back.hold.unwrap().held, Some(0.25));
        // The fullest frame still fits one packet
        let full = Snapshot {
            shapes: Some([1.0; 52]),
            eyes: Some([Quat::IDENTITY; 2]),
            eye_shapes: Some([1.0; EYE_SHAPES]),
            head_turn: Some(Quat::IDENTITY),
            head_position: Some(Vec3::ONE),
            left_hand: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            right_hand: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            left_elbow: Some(Vec3::ONE),
            right_elbow: Some(Vec3::ONE),
            left_fingers: Some(Hand::default()),
            right_fingers: Some(Hand::default()),
            hips: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            left_foot: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            right_foot: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            ..Default::default()
        };
        let bytes = pack(&Frame { snapshot: full, mouth: Some((1.0, [0.2; 5])), user_height: 1.7, mirror: false, hold: None, pose: None });
        assert!(bytes.len() + HEADER < 1200, "{} bytes", bytes.len());
        assert!(unpack(&bytes).unwrap().snapshot.right_foot.is_some());
    }

    /// A pose goes and comes back (each turn within the 6-byte form's
    /// precision), and the fullest frame with the fullest pose still fits
    #[test]
    fn a_pose_goes_and_comes_back() {
        let turn = |i: usize| Quat::from_euler(glam::EulerRot::YXZ, i as f32 * 0.05 - 1.3, 0.4 - i as f32 * 0.02, 0.1);
        let pose = LinkPose {
            bones: (0..POSE_BONES.len()).filter(|i| i % 7 != 3).map(|i| (i, turn(i))).collect(),
            hips_move: Vec3::new(0.01, -0.05, 0.2),
            hips_height: 0.98,
            shapes: vec![("Fcl_MTH_A".into(), 0.8), ("jawOpen".into(), 0.25)],
        };
        let frame = Frame { pose: Some(pose.clone()), user_height: 1.6, ..Default::default() };
        let back = unpack(&pack(&frame)).unwrap().pose.unwrap();
        assert_eq!(back.bones.len(), pose.bones.len());
        for ((i, a), (j, b)) in pose.bones.iter().zip(&back.bones) {
            assert_eq!(i, j);
            assert!(a.dot(*b).abs() > 0.99999, "bone {i}: {a} {b}");
        }
        assert_eq!((back.hips_move, back.hips_height), (pose.hips_move, pose.hips_height));
        assert_eq!(back.shapes.len(), 2);
        assert_eq!(back.shapes[0].0, "Fcl_MTH_A");
        assert!((back.shapes[0].1 - 0.8).abs() < 1e-4);
        // The fullest: every part tracked, every bone, many long shape keys
        let full = Snapshot {
            shapes: Some([1.0; 52]),
            eyes: Some([Quat::IDENTITY; 2]),
            eye_shapes: Some([1.0; EYE_SHAPES]),
            head_turn: Some(Quat::IDENTITY),
            head_position: Some(Vec3::ONE),
            left_hand: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            right_hand: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            left_elbow: Some(Vec3::ONE),
            right_elbow: Some(Vec3::ONE),
            left_fingers: Some(Hand::default()),
            right_fingers: Some(Hand::default()),
            hips: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            left_foot: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            right_foot: Some(Target { position: Vec3::ONE, rotation: Quat::IDENTITY }),
            controller: Some(Pad::default()),
            ..Default::default()
        };
        let all = LinkPose {
            bones: (0..POSE_BONES.len()).map(|i| (i, turn(i))).collect(),
            shapes: (0..POSE_SHAPES).map(|i| (format!("a_rather_long_shape_key_name_number_{i:02}"), 0.5)).collect(),
            ..pose
        };
        let bytes = pack(&Frame { snapshot: full, mouth: Some((1.0, [0.2; 5])), user_height: 1.7, mirror: false, hold: Some(Hold::default()), pose: Some(all) });
        assert!(bytes.len() + HEADER <= 1472, "{} bytes", bytes.len());
        let back = unpack(&bytes).unwrap();
        assert!(back.hold.is_some() && back.pose.as_ref().is_some_and(|p| p.bones.len() == POSE_BONES.len() && !p.shapes.is_empty()));
    }

    /// The controller held and the keyboard and mouse go too
    #[test]
    fn the_controller_and_the_desk_go() {
        let pad = Pad { buttons: 0x1004, left_trigger: 0.5, right_trigger: 1.0, left_stick: [-0.25, 0.75], right_stick: [1.0, -1.0] };
        let mut desk = Desk { presses: 42, mouse: [0.03, -0.01], buttons: 5, mouse_idle: 0.2, keys_idle: 1.5, ..Default::default() };
        desk.press(b'W');
        desk.press(0xA0);
        let frame = Frame { snapshot: Snapshot { controller: Some(pad), desk: Some(desk), ..Default::default() }, mouth: Some((0.3, [0.2; 5])), user_height: 1.6, mirror: false, hold: None, pose: None };
        let bytes = pack(&frame);
        let back = unpack(&bytes).unwrap();
        assert_eq!(back.snapshot.controller, Some(pad));
        assert_eq!(back.snapshot.desk, Some(desk));
        assert_eq!(back.mouth, Some((0.3, [0.2; 5])));
        assert!(unpack(&bytes[..bytes.len() - 1]).is_none());
        // Neither: none comes back
        let back = unpack(&pack(&Frame::default())).unwrap();
        assert!(back.snapshot.controller.is_none() && back.snapshot.desk.is_none());
    }

    /// Only packets with the session's token are opened
    #[test]
    fn packets_need_the_token() {
        let p = packet(42, KIND_FRAME, 7, b"abc");
        assert_eq!(open_packet(&p, 42), Some((KIND_FRAME, 7, &b"abc"[..])));
        assert!(open_packet(&p, 43).is_none());
        assert!(open_packet(b"TPL1short", 42).is_none());
    }

    /// A STUN answer's XOR-MAPPED-ADDRESS read (RFC 5769's sample: 192.0.2.1:32853)
    #[test]
    fn stun_answers_are_read() {
        let id = [0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae];
        let mut a = vec![0x01, 0x01, 0x00, 0x0c];
        a.extend_from_slice(&STUN_MAGIC.to_be_bytes());
        a.extend_from_slice(&id);
        a.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        assert_eq!(stun_answer(&a, id), Some("192.0.2.1:32853".parse().unwrap()));
        assert!(stun_answer(&a, [0; 12]).is_none(), "another request's answer");
        assert_eq!(&stun_request(id)[..2], &[0x00, 0x01]);
    }

    /// Google's STUN servers say where this PC is (needs the internet: run by hand)
    #[test]
    #[ignore]
    fn stun_from_here() {
        let s = bind(0).unwrap();
        let found = public_addresses(&s);
        assert!(!found.is_empty(), "no STUN answer");
        println!("seen as {} address(es); same port each: {}", found.len(), found.windows(2).all(|w| w[0].port() == w[1].port()));
    }

    /// The meeting point's sender rooms, live (needs the internet and the
    /// meeting point deployed: run by hand): a Character lists its tag and
    /// waits in its room, the sender finds the tag, meets it, both reach each other
    #[test]
    #[ignore]
    fn a_sender_finds_a_character_at_the_meeting_point() {
        let url = DEFAULT_MEETING_POINT.to_string();
        let (sender, receiver, password) = (format!("9{}", random_u64()), format!("1{}", random_u64()), "test-password".to_string());
        let (sender_room, tags) = sender_keys(&sender, &password);
        let tag = receiver_tag(&tags, &receiver);
        let (room, secret) = room_keys(&tag, &sender, &password);
        let character = {
            let (url, room, sender_room, tag) = (url.clone(), room.clone(), sender_room.clone(), tag.clone());
            thread::spawn(move || -> Result<SocketAddr, String> {
                let (stop, status) = (AtomicBool::new(false), Mutex::new(String::new()));
                let socket = bind(0).map_err(|e| e.to_string())?;
                let (public, local) = where_we_are(&socket)?;
                let mine = nonce();
                let found = room_wait(&url, "room_host", &[("room", &room), ("addr", &public), ("local", &local), ("nonce", &mine), ("sender", &sender_room), ("tag", &tag)], &|| true, &stop, &status, "waiting")?;
                let (f, f_local, f_nonce) = found.ok_or("no friend")?;
                let reached = punch(&socket, room_token(&secret, &mine, &f_nonce), &addresses(&[&f, &f_local]), &stop, &status, Duration::from_secs(30));
                let _ = ask(&url, "room_done", &[("room", &room), ("nonce", &mine)]);
                reached
            })
        };
        // The sender: the tag listed, then its room
        let mut listed = false;
        for _ in 0..6 {
            let v = ask(&url, "listeners", &[("sender", &sender_room)]).expect("listeners (meeting point redeployed?)");
            if v["tags"].as_array().is_some_and(|t| t.iter().any(|x| x.as_str() == Some(tag.as_str()))) {
                listed = true;
                break;
            }
            thread::sleep(Duration::from_secs(3));
        }
        assert!(listed, "the Character's tag never listed");
        let (stop, status) = (AtomicBool::new(false), Mutex::new(String::new()));
        let socket = bind(0).unwrap();
        let (public, local) = where_we_are(&socket).unwrap();
        let mine = nonce();
        let found = room_wait(&url, "room_join", &[("room", &room), ("addr", &public), ("local", &local), ("nonce", &mine)], &|| true, &stop, &status, "waiting").unwrap();
        let (h, h_local, h_nonce) = found.expect("the Character's room");
        let sent = punch(&socket, room_token(&secret, &h_nonce, &mine), &addresses(&[&h, &h_local]), &stop, &status, Duration::from_secs(30));
        let got = character.join().unwrap();
        assert!(sent.is_ok() && got.is_ok(), "sender {sent:?}, character {got:?}");
    }

    /// Join codes: four letters, four digits; a direct code's token ignores case and dashes
    #[test]
    fn codes_and_tokens() {
        let c = make_code();
        assert_eq!(c.len(), 9, "{c}");
        assert!(c[..4].chars().all(|ch| ch.is_ascii_uppercase()) && c[5..].chars().all(|ch| ch.is_ascii_digit()), "{c}");
        assert_eq!(code_token("abcd-1234"), code_token("ABCD 1234"));
        assert_ne!(code_token("ABCD-1234"), code_token("ABCD-1235"));
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }

    /// A session over this PC's own network: the friend's side sends, the
    /// Character's side receives (directly, no meeting point)
    #[test]
    fn a_direct_session_carries_frames() {
        let _one = SENDING.lock().unwrap_or_else(|e| e.into_inner());
        let port = 49_871;
        let key = 0x5eed;
        host_start(key, String::new(), port);
        // (the host's code is in its status)
        let mut code = String::new();
        for _ in 0..100 {
            let s = host_status(key);
            if let Some(c) = s.split_whitespace().last().filter(|c| c.len() == 9 && c.contains('-')) {
                code = c.to_string();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!code.is_empty(), "no code: {}", host_status(key));
        join_start(String::new(), format!("127.0.0.1:{port} {code}")).unwrap();
        let mut got = None;
        for _ in 0..200 {
            got = host_frame(key);
            if got.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let status = (host_status(key), join_status());
        join_stop();
        host_stop(key);
        assert!(got.is_some(), "no frame came: {status:?}");
        assert!(status.0.contains("connected") && status.1.contains("connected"), "{status:?}");
    }

    /// Both sides make the same room and secret; another password, another room
    #[test]
    fn rooms_from_ids_and_a_password() {
        let (room, secret) = room_keys("111", "222", "hunter22");
        let (room2, secret2) = room_keys("111", "222", "hunter22");
        assert_eq!((room.as_str(), secret), (room2.as_str(), secret2));
        assert_eq!(room.len(), 64);
        assert!(room.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(room_keys("111", "222", "hunter23").0, room);
        // (Who's the streamer matters)
        assert_ne!(room_keys("222", "111", "hunter22").0, room);
        // The room says nothing of the secret
        assert!(!room.contains(&hex(&secret)[..16]));
        let t = room_token(&secret, "aa", "bb");
        assert_eq!(t, room_token(&secret, "aa", "bb"));
        assert_ne!(t, room_token(&secret, "aa", "bc"));
        assert!(password_ok("12345678") && !password_ok("1234567"));
    }

    /// One sender room per sender and password; each Character its own tag
    /// in it (the same each time, the meeting point's 32 hex digits), and so
    /// a room of its own with the sender
    #[test]
    fn a_sender_room_lists_each_character() {
        let (room, tags) = sender_keys("999", "hunter22");
        assert_eq!(sender_keys("999", "hunter22").0, room);
        assert_eq!(room.len(), 64);
        assert_ne!(sender_keys("999", "hunter23").0, room);
        let (a, b) = (receiver_tag(&tags, "111"), receiver_tag(&tags, "222"));
        assert_eq!(a, receiver_tag(&tags, "111"));
        assert_ne!(a, b);
        assert!(a.len() == 32 && a.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!a.contains("111"));
        assert_ne!(room_keys(&a, "999", "hunter22").0, room_keys(&b, "999", "hunter22").0);
    }

    /// (The friend's sessions are every Puppet's: one test at a time uses them)
    static SENDING: Mutex<()> = Mutex::new(());

    /// One Puppet sends to two streamers' Characters at once
    #[test]
    fn one_puppet_sends_to_two_streamers() {
        let _one = SENDING.lock().unwrap_or_else(|e| e.into_inner());
        let hosts = [(0x5eed_0001usize, 49_873u16), (0x5eed_0002, 49_874)];
        let mut codes = Vec::new();
        for (key, port) in hosts {
            host_start(key, String::new(), port);
            let mut code = String::new();
            for _ in 0..100 {
                if let Some(c) = host_status(key).split_whitespace().last().filter(|c| c.len() == 9 && c.contains('-')) {
                    code = c.to_string();
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            assert!(!code.is_empty(), "no code: {}", host_status(key));
            codes.push(code);
        }
        for ((_, port), code) in hosts.iter().zip(&codes) {
            join_start(String::new(), format!("127.0.0.1:{port} {code}")).unwrap();
        }
        let mut both = false;
        for _ in 0..200 {
            if hosts.iter().all(|(key, _)| host_frame(*key).is_some()) {
                both = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let (status, connected) = (join_status(), join_connected());
        join_stop();
        for (key, _) in hosts {
            host_stop(key);
        }
        assert!(both, "not both got frames: {status}");
        assert_eq!(connected, 2, "{status}");
        // A line per streamer, by its code, no address
        assert!(codes.iter().all(|c| status.contains(c.as_str())) && !status.contains("127.0.0.1"), "{status}");
    }
}
