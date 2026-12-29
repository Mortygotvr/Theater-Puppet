//! The "📱 Puppet from Phone" source: the picture of a Puppet drawn on an
//! Android phone, sent over its USB cable. The phone does everything (its
//! camera's tracking, the avatar); OBS only shows the video.
//!
//! The cable: adb's port forwarding (`adb forward tcp:N tcp:N`, run by the
//! source itself), so the phone's app listens on port N and this source
//! connects to 127.0.0.1:N. Puppet Phone Test Sender (phone-test-sender/)
//! listens on the same port on this computer, to try it without a phone.
//!
//! The stream (TCP), once: "TPPH", version 1, matrix (0 BT.601, 1 BT.709),
//! range (0 limited, 1 full), layout (0: colour on top, its transparency
//! below as grey). Then each frame: its length (u32, little-endian), when
//! the sender drew it (u64, microseconds since 1970), its H.264 (Annex B).
//! The colour is premultiplied (black where it's transparent).
//!
//! The other way, on the same connection: the keyboard, mouse and
//! controller Puppet reads here, for the phone's avatar (send_input).
//!
//! The video is decoded with OBS's own FFmpeg (h264.rs) on the source's
//! thread; its Y, U and V planes go to three textures, and a shader turns
//! them back into colour and transparency.

use std::ffi::{CStr, CString, c_char};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::h264::{Decoder, Frame};
use crate::obs::{self, Ptr};

const ID: &CStr = c"theater_puppet_phone_source";
const NAME: &CStr = c"\u{1F4F1} Puppet from Phone";

const S_PORT: &CStr = c"port";
const S_ADB: &CStr = c"adb";
const S_SEND_DESK: &CStr = c"send_desk";
const S_SEND_PAD: &CStr = c"send_pad";

pub const DEFAULT_PORT: u16 = 28140;
pub const MAGIC: &[u8; 4] = b"TPPH";
pub const VERSION: u8 = 1;
/// A frame larger than this is a broken stream
const MAX_FRAME: usize = 32 << 20;
/// Nothing for this long: the phone's gone
const SILENT: Duration = Duration::from_secs(10);

const EFFECT: &str = r#"
uniform float4x4 ViewProj;
uniform texture2d tex_y;
uniform texture2d tex_u;
uniform texture2d tex_v;
uniform float4 row_r;
uniform float4 row_g;
uniform float4 row_b;
uniform float2 luma;
uniform float edge;
sampler_state lin { Filter = Linear; AddressU = Clamp; AddressV = Clamp; };
struct VertData { float4 pos : POSITION; float2 uv : TEXCOORD0; };
VertData VSDefault(VertData v) { VertData o; o.pos = mul(float4(v.pos.xyz, 1.0), ViewProj); o.uv = v.uv; return o; }
float4 PSPhone(VertData v) : TARGET
{
	// Colour from the top half, transparency from the bottom; never sampled
	// across the middle (the other half would bleed in)
	float2 c = float2(v.uv.x, clamp(v.uv.y * 0.5, edge, 0.5 - edge));
	float2 m = float2(v.uv.x, clamp(0.5 + v.uv.y * 0.5, 0.5 + edge, 1.0 - edge));
	float4 p = float4(tex_y.Sample(lin, c).r, tex_u.Sample(lin, c).r, tex_v.Sample(lin, c).r, 1.0);
	float3 rgb = saturate(float3(dot(row_r, p), dot(row_g, p), dot(row_b, p)));
	float a = saturate((tex_y.Sample(lin, m).r - luma.x) * luma.y);
	// Premultiplied (compression can leave colour brighter than its alpha)
	return float4(min(rgb, float3(a, a, a)), a);
}
technique Draw { pass { vertex_shader = VSDefault(v); pixel_shader = PSPhone(v); } }
"#;

/// What the stream's header said
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stream {
    bt709: bool,
    full_range: bool,
}

/// Between the receiving thread and OBS's
struct Shared {
    port: AtomicU32,
    adb: AtomicBool,
    /// This computer's keyboard and mouse, its controller, sent to the phone
    send_desk: AtomicBool,
    send_pad: AtomicBool,
    /// Bumped when the port changes: the connection is dropped and made again
    generation: AtomicU64,
    stop: AtomicBool,
    /// The newest picture, not drawn yet
    frame: Mutex<Option<(Frame, Stream)>>,
    /// Its size in OBS (the colour's half), kept after the phone goes
    size: Mutex<(u32, u32)>,
    status: Mutex<String>,
}

struct Gpu {
    effect: Ptr,
    /// Y, U, V, and the size they were made for
    textures: [Ptr; 3],
    made: (u32, u32),
    stream: Option<Stream>,
}

struct Phone {
    shared: Arc<Shared>,
    gpu: Mutex<Gpu>,
}

pub fn register() {
    static INFO: obs::SourceInfo = obs::SourceInfo {
        id: ID.as_ptr(),
        type_: obs::OBS_SOURCE_TYPE_INPUT,
        output_flags: obs::OBS_SOURCE_VIDEO | obs::OBS_SOURCE_CUSTOM_DRAW,
        get_name: Some(get_name),
        create: Some(create),
        destroy: Some(destroy),
        get_width: Some(get_width),
        get_height: Some(get_height),
        get_defaults: Some(get_defaults),
        get_properties: Some(get_properties),
        update: Some(update),
        activate: None,
        deactivate: None,
        show: None,
        hide: None,
        video_tick: None,
        video_render: Some(video_render),
    };
    unsafe { (obs::api().obs_register_source_s)(&INFO, std::mem::size_of::<obs::SourceInfo>()) };
}

unsafe extern "C" fn get_name(_: Ptr) -> *const c_char {
    NAME.as_ptr()
}

unsafe extern "C" fn get_defaults(settings: Ptr) {
    let api = obs::api();
    unsafe {
        (api.obs_data_set_default_int)(settings, S_PORT.as_ptr(), DEFAULT_PORT as i64);
        (api.obs_data_set_default_bool)(settings, S_ADB.as_ptr(), true);
        (api.obs_data_set_default_bool)(settings, S_SEND_DESK.as_ptr(), true);
        (api.obs_data_set_default_bool)(settings, S_SEND_PAD.as_ptr(), true);
    }
}

unsafe extern "C" fn get_properties(data: Ptr) -> Ptr {
    let api = obs::api();
    let status = if data.is_null() {
        String::new()
    } else {
        unsafe { &*(data as *const Phone) }.shared.status.lock().unwrap().clone()
    };
    let status = CString::new(status).unwrap_or_default();
    unsafe {
        let props = (api.obs_properties_create)();
        (api.obs_properties_add_int)(props, S_PORT.as_ptr(), c"Port".as_ptr(), 1024, 65535, 1);
        (api.obs_properties_add_bool)(props, S_ADB.as_ptr(), c"Through the USB cable (adb forward)".as_ptr());
        (api.obs_properties_add_bool)(props, S_SEND_DESK.as_ptr(), c"Send the keyboard and mouse to the phone".as_ptr());
        (api.obs_properties_add_bool)(props, S_SEND_PAD.as_ptr(), c"Send the controller to the phone".as_ptr());
        (api.obs_properties_add_text)(
            props,
            c"phone_input_info".as_ptr(),
            c"What Puppet's own Keyboard & mouse and Controller inputs read (Puppet Configuration: they must be on), a Theater Puppet Sender's too, sent to the phone's avatar.".as_ptr(),
            obs::OBS_TEXT_INFO,
        );
        (api.obs_properties_add_text)(
            props,
            c"phone_info".as_ptr(),
            c"The phone's Theater Puppet app draws the avatar and sends its picture. Plug the phone in with USB debugging on; the same port on both sides.".as_ptr(),
            obs::OBS_TEXT_INFO,
        );
        (api.obs_properties_add_text)(props, c"phone_status".as_ptr(), status.as_ptr(), obs::OBS_TEXT_INFO);
        props
    }
}

unsafe extern "C" fn create(settings: Ptr, _source: Ptr) -> Ptr {
    let shared = Arc::new(Shared {
        port: AtomicU32::new(DEFAULT_PORT as u32),
        adb: AtomicBool::new(true),
        send_desk: AtomicBool::new(true),
        send_pad: AtomicBool::new(true),
        generation: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        frame: Mutex::new(None),
        size: Mutex::new((1280, 720)),
        status: Mutex::new("Waiting for the phone…".into()),
    });
    let phone = Box::new(Phone {
        shared: shared.clone(),
        gpu: Mutex::new(Gpu { effect: std::ptr::null_mut(), textures: [std::ptr::null_mut(); 3], made: (0, 0), stream: None }),
    });
    let data = Box::into_raw(phone) as Ptr;
    unsafe { update(data, settings) };
    let _ = std::thread::Builder::new().name("puppet phone".into()).spawn(move || receive_loop(shared));
    data
}

unsafe extern "C" fn destroy(data: Ptr) {
    let phone = unsafe { Box::from_raw(data as *mut Phone) };
    phone.shared.stop.store(true, Ordering::SeqCst);
    let gpu = phone.gpu.lock().unwrap();
    let api = obs::api();
    unsafe {
        (api.obs_enter_graphics)();
        for t in gpu.textures {
            if !t.is_null() {
                (api.gs_texture_destroy)(t);
            }
        }
        if !gpu.effect.is_null() {
            (api.gs_effect_destroy)(gpu.effect);
        }
        (api.obs_leave_graphics)();
    }
}

unsafe extern "C" fn update(data: Ptr, settings: Ptr) {
    let phone = unsafe { &*(data as *const Phone) };
    let api = obs::api();
    let port = unsafe { (api.obs_data_get_int)(settings, S_PORT.as_ptr()) }.clamp(1024, 65535) as u32;
    let adb = unsafe { (api.obs_data_get_bool)(settings, S_ADB.as_ptr()) };
    let s = &phone.shared;
    s.send_desk.store(unsafe { (api.obs_data_get_bool)(settings, S_SEND_DESK.as_ptr()) }, Ordering::SeqCst);
    s.send_pad.store(unsafe { (api.obs_data_get_bool)(settings, S_SEND_PAD.as_ptr()) }, Ordering::SeqCst);
    if s.port.swap(port, Ordering::SeqCst) != port || s.adb.swap(adb, Ordering::SeqCst) != adb {
        s.generation.fetch_add(1, Ordering::SeqCst);
    }
}

unsafe extern "C" fn get_width(data: Ptr) -> u32 {
    unsafe { &*(data as *const Phone) }.shared.size.lock().unwrap().0
}

unsafe extern "C" fn get_height(data: Ptr) -> u32 {
    unsafe { &*(data as *const Phone) }.shared.size.lock().unwrap().1
}

unsafe extern "C" fn video_render(data: Ptr, _effect: Ptr) {
    let phone = unsafe { &*(data as *const Phone) };
    let mut gpu = phone.gpu.lock().unwrap();
    let api = obs::api();
    if gpu.effect.is_null() {
        let mut error: *mut c_char = std::ptr::null_mut();
        let code = CString::new(EFFECT).unwrap();
        gpu.effect = unsafe { (api.gs_effect_create)(code.as_ptr(), c"puppet_phone".as_ptr(), &mut error) };
        if !error.is_null() {
            let e = unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned();
            unsafe { (api.bfree)(error as *mut _) };
            crate::log(&format!("[Puppet] ⚠️ phone shader: {e}"));
        }
        if gpu.effect.is_null() {
            return;
        }
    }
    // The newest picture into the textures
    if let Some((frame, stream)) = phone.shared.frame.lock().unwrap().take() {
        let (w, h) = (frame.width, frame.height);
        if gpu.made != (w, h) {
            for t in &mut gpu.textures {
                if !t.is_null() {
                    unsafe { (api.gs_texture_destroy)(*t) };
                }
                *t = std::ptr::null_mut();
            }
            let sizes = [(w, h), (w.div_ceil(2), h.div_ceil(2)), (w.div_ceil(2), h.div_ceil(2))];
            for (t, (tw, th)) in gpu.textures.iter_mut().zip(sizes) {
                *t = unsafe { (api.gs_texture_create)(tw, th, obs::GS_R8, 1, std::ptr::null(), obs::GS_DYNAMIC) };
            }
            gpu.made = (w, h);
        }
        for i in 0..3 {
            if !gpu.textures[i].is_null() {
                unsafe { (api.gs_texture_set_image)(gpu.textures[i], frame.planes[i].as_ptr(), frame.strides[i], false) };
            }
        }
        gpu.stream = Some(Stream { full_range: stream.full_range || frame.full_range, ..stream });
    }
    let Some(stream) = gpu.stream else { return };
    if gpu.textures.iter().any(|t| t.is_null()) {
        return;
    }
    let (w, h) = gpu.made;
    let (rows, luma) = conversion(stream);
    let effect = gpu.effect;
    let param = |n: &CStr| unsafe { (api.gs_effect_get_param_by_name)(effect, n.as_ptr()) };
    unsafe {
        (api.gs_effect_set_texture)(param(c"tex_y"), gpu.textures[0]);
        (api.gs_effect_set_texture)(param(c"tex_u"), gpu.textures[1]);
        (api.gs_effect_set_texture)(param(c"tex_v"), gpu.textures[2]);
        (api.gs_effect_set_vec4)(param(c"row_r"), &rows[0]);
        (api.gs_effect_set_vec4)(param(c"row_g"), &rows[1]);
        (api.gs_effect_set_vec4)(param(c"row_b"), &rows[2]);
        (api.gs_effect_set_vec2)(param(c"luma"), &luma);
        // Half a chroma pixel, in the whole picture's height
        (api.gs_effect_set_float)(param(c"edge"), 1.0 / h as f32);
        (api.gs_blend_state_push)();
        (api.gs_enable_blending)(true);
        (api.gs_blend_function)(obs::GS_BLEND_ONE, obs::GS_BLEND_INVSRCALPHA);
        while (api.gs_effect_loop)(effect, c"Draw".as_ptr()) {
            (api.gs_draw_sprite)(gpu.textures[0], 0, w, h / 2);
        }
        (api.gs_blend_state_pop)();
    }
}

/// YUV to RGB, as three rows taking (Y, U, V, 1); and the grey's offset and
/// scale (the transparency's Y to 0..1)
fn conversion(stream: Stream) -> ([[f32; 4]; 3], [f32; 2]) {
    let (kr, kb) = if stream.bt709 { (0.2126, 0.0722) } else { (0.299, 0.114) };
    let kg = 1.0 - kr - kb;
    let (y_off, y_scale, c_scale) = if stream.full_range { (0.0, 1.0, 1.0) } else { (16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0) };
    // R = Y' + rv V'; G = Y' + gu U' + gv V'; B = Y' + bu U' (U', V' around 0)
    let rv = 2.0 * (1.0 - kr);
    let bu = 2.0 * (1.0 - kb);
    let gu = -2.0 * kb * (1.0 - kb) / kg;
    let gv = -2.0 * kr * (1.0 - kr) / kg;
    let row = |u: f32, v: f32| {
        let (u, v) = (u * c_scale, v * c_scale);
        [y_scale, u, v, -y_off * y_scale - 0.5 * (u + v)]
    };
    ([row(0.0, rv), row(gu, gv), row(bu, 0.0)], [y_off, y_scale])
}

// ---------------------------------------------------------------------------
// Receiving (its own thread)

fn set_status(shared: &Shared, s: impl Into<String>) {
    let s = s.into();
    let mut status = shared.status.lock().unwrap();
    if *status != s {
        crate::log(&format!("[Puppet] 📱 {s}"));
        *status = s;
    }
}

fn receive_loop(shared: Arc<Shared>) {
    let mut last_forward: Option<(Instant, u32)> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        let port = shared.port.load(Ordering::SeqCst);
        let generation = shared.generation.load(Ordering::SeqCst);
        // adb forward again now and then (the phone may have been plugged in since)
        if shared.adb.load(Ordering::SeqCst)
            && last_forward.is_none_or(|(at, p)| p != port || at.elapsed() > Duration::from_secs(3))
        {
            last_forward = Some((Instant::now(), port));
            if let Err(e) = adb_forward(port) {
                set_status(&shared, format!("Waiting for the phone (adb: {e})"));
            }
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], port as u16));
        match TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
            Ok(stream) => match receive(&shared, stream, generation) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {}
                Err(e) => set_status(&shared, format!("The phone's stream stopped: {e}")),
            },
            Err(_) => {}
        }
        // A second between tries (stop and port changes still seen)
        for _ in 0..10 {
            if shared.stop.load(Ordering::SeqCst) || shared.generation.load(Ordering::SeqCst) != generation {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Reads all of `buf`; gives up when the source goes, its port changes or
/// nothing comes for SILENT
fn read_full(shared: &Shared, stream: &mut TcpStream, buf: &mut [u8], generation: u64) -> io::Result<()> {
    let mut done = 0;
    let mut since = Instant::now();
    while done < buf.len() {
        if shared.stop.load(Ordering::SeqCst) || shared.generation.load(Ordering::SeqCst) != generation {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }
        match stream.read(&mut buf[done..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                done += n;
                since = Instant::now();
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                if since.elapsed() > SILENT {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "nothing came for 10 seconds"));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn now_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0)
}

fn receive(shared: &Arc<Shared>, mut stream: TcpStream, generation: u64) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    let _ = stream.set_nodelay(true);
    let mut header = [0u8; 8];
    // adb accepts on the computer's side even with no app listening on the
    // phone, then closes: that's an end of stream here, tried again quietly
    read_full(shared, &mut stream, &mut header, generation)?;
    if &header[..4] != MAGIC {
        return Err(io::Error::other("that port isn't a Theater Puppet phone"));
    }
    if header[4] != VERSION || header[7] != 0 {
        return Err(io::Error::other(format!("the phone's app sends version {}, this source reads {VERSION}: update one", header[4])));
    }
    let info = Stream { bt709: header[5] == 1, full_range: header[6] == 1 };
    let mut decoder = Decoder::new().map_err(io::Error::other)?;
    set_status(shared, "Connected, waiting for the first picture…");
    // The keyboard, mouse and controller the other way, while this connection lasts
    let ended = Arc::new(AtomicBool::new(false));
    let _ended = Ended(ended.clone());
    if let Ok(out) = stream.try_clone() {
        let shared = shared.clone();
        let _ = std::thread::Builder::new().name("puppet phone input".into()).spawn(move || send_input(&shared, out, &ended));
    }
    let mut stats = Stats::new();
    let mut buf = Vec::new();
    loop {
        let mut head = [0u8; 12];
        read_full(shared, &mut stream, &mut head, generation)?;
        let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        let sent = u64::from_le_bytes(head[4..].try_into().unwrap());
        if len > MAX_FRAME {
            return Err(io::Error::other("a frame was too large: the stream is broken"));
        }
        buf.resize(len, 0);
        read_full(shared, &mut stream, &mut buf, generation)?;
        let start = Instant::now();
        let Some(frame) = decoder.decode(&buf).map_err(io::Error::other)? else { continue };
        if frame.width < 2 || frame.height < 4 {
            continue;
        }
        let decode = start.elapsed();
        *shared.size.lock().unwrap() = (frame.width, frame.height / 2);
        stats.add(decode, now_us().checked_sub(sent), (frame.width, frame.height / 2));
        *shared.frame.lock().unwrap() = Some((frame, info));
        if let Some(line) = stats.report() {
            set_status(shared, line);
        }
    }
}

/// Marks its connection over when receive() returns (the input stops too)
struct Ended(Arc<AtomicBool>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// To the phone, about 60 times a second while something changes (5 a
/// second while nothing does): `{"desk": Desk?, "pad": Pad?}`, Theater
/// Puppet Sender's message (tracking/network.rs), each with its length
/// before it (u32, little-endian). What Puppet's Keyboard & mouse and
/// Controller inputs read now: this computer's, or a Sender's
fn send_input(shared: &Shared, mut out: TcpStream, ended: &AtomicBool) {
    let mut last = String::new();
    let mut last_at = Instant::now();
    while !ended.load(Ordering::SeqCst) && !shared.stop.load(Ordering::SeqCst) {
        let desk = if shared.send_desk.load(Ordering::SeqCst) { crate::tracking::desk::latest() } else { None };
        let pad = if shared.send_pad.load(Ordering::SeqCst) { crate::tracking::gamepad::latest() } else { None };
        if desk.is_some() || pad.is_some() {
            let json = serde_json::json!({ "desk": desk, "pad": pad }).to_string();
            if json != last || last_at.elapsed() >= Duration::from_millis(200) {
                let sent = out.write_all(&(json.len() as u32).to_le_bytes()).and_then(|_| out.write_all(json.as_bytes()));
                if sent.is_err() {
                    return;
                }
                last = json;
                last_at = Instant::now();
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
}

/// Every few seconds: frames a second, decoding time, and how long since
/// the sender drew them (when its clock agrees with this computer's)
struct Stats {
    since: Instant,
    frames: u32,
    decode: Duration,
    delays: Vec<u64>,
    size: (u32, u32),
    first: bool,
}

impl Stats {
    fn new() -> Stats {
        Stats { since: Instant::now(), frames: 0, decode: Duration::ZERO, delays: Vec::new(), size: (0, 0), first: true }
    }

    fn add(&mut self, decode: Duration, delay: Option<u64>, size: (u32, u32)) {
        self.frames += 1;
        self.decode += decode;
        self.size = size;
        // More than two seconds: the clocks differ, not the video
        if let Some(d) = delay.filter(|d| *d < 2_000_000) {
            self.delays.push(d);
        }
    }

    fn report(&mut self) -> Option<String> {
        let elapsed = self.since.elapsed();
        if !self.first && elapsed < Duration::from_secs(5) {
            return None;
        }
        let fps = self.frames as f64 / elapsed.as_secs_f64().max(0.001);
        let decode = self.decode.as_secs_f64() * 1000.0 / self.frames.max(1) as f64;
        let mut line = format!("Connected: {}×{}, {fps:.0} fps, {decode:.1} ms decoding", self.size.0, self.size.1);
        if self.first {
            line = format!("Connected: {}×{}", self.size.0, self.size.1);
        } else if !self.delays.is_empty() {
            self.delays.sort_unstable();
            let median = self.delays[self.delays.len() / 2] as f64 / 1000.0;
            line += &format!(", {median:.0} ms from drawn to here");
        }
        *self = Stats { first: false, ..Stats::new() };
        Some(line)
    }
}

// ---------------------------------------------------------------------------
// adb

/// adb.exe: the Android SDK's (ANDROID_HOME, or its usual folder), else the
/// one Theater Installer downloaded (its phone section), else PATH's
fn adb_path() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let tools = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .chain(local.as_ref().map(|l| l.join("Android").join("Sdk")))
        .map(|sdk| sdk.join("platform-tools"))
        .chain(local.map(|l| l.join("Theater-Installer").join("platform-tools")));
    for dir in tools {
        let adb = dir.join(if cfg!(windows) { "adb.exe" } else { "adb" });
        if adb.is_file() {
            return adb;
        }
    }
    PathBuf::from("adb")
}

/// This computer's 127.0.0.1:port to the phone's port
fn adb_forward(port: u32) -> Result<(), String> {
    let mut cmd = std::process::Command::new(adb_path());
    cmd.args(["forward", &format!("tcp:{port}"), &format!("tcp:{port}")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up over OBS
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|_| "adb wasn't found (Android SDK platform-tools)".to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let err = err.trim().trim_start_matches("adb: error: ").trim_start_matches("error: ");
    Err(if err.is_empty() { "it failed".into() } else { err.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(rows: &[[f32; 4]; 3], y: f32, u: f32, v: f32) -> [f32; 3] {
        let p = [y, u, v, 1.0];
        rows.map(|r| r.iter().zip(p).map(|(a, b)| a * b).sum())
    }

    #[test]
    fn limited_range_white_black_and_red_come_back() {
        let (rows, luma) = conversion(Stream { bt709: true, full_range: false });
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        assert!(close(apply(&rows, 235.0 / 255.0, 0.5, 0.5), [1.0, 1.0, 1.0]));
        assert!(close(apply(&rows, 16.0 / 255.0, 0.5, 0.5), [0.0, 0.0, 0.0]));
        // BT.709 limited red: Y 63, U 102, V 240
        assert!(close(apply(&rows, 63.0 / 255.0, 102.0 / 255.0, 240.0 / 255.0), [1.0, 0.0, 0.0]));
        assert!(((235.0 / 255.0 - luma[0]) * luma[1] - 1.0).abs() < 0.001);
    }

    #[test]
    fn full_range_601_grey_is_grey() {
        let (rows, _) = conversion(Stream { bt709: false, full_range: true });
        let g = apply(&rows, 0.5, 0.5, 0.5);
        assert!(g.iter().all(|c| (c - 0.5).abs() < 0.001));
    }
}
