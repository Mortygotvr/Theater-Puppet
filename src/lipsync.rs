//! The microphone: the avatars' mouths open to it, by how loud it is and,
//! with vowels on, in the shape of the vowel heard (A, I, U, E, O, from the
//! voice's first two formants).
//!
//! Set in Puppet Configuration → 🎤 Microphone (tracking.json's
//! `microphone`): an audio source of OBS's, listened to directly (OBS's
//! audio capture callback: the source needs nothing on it). The older way,
//! the "🎤 Puppet Lipsync" audio filter on the microphone's source, still
//! works for setups that have it.
//!
//! The settings: intensity, noise gate, smoothing, vowels, the shape key
//! each vowel opens (empty: VRoid's Fcl_MTH_A… when the avatar has them, else
//! ARKit's mouth shapes), and how it goes with a tracked face (motion.rs
//! reads `mouth()`).

use std::ffi::{CStr, c_char};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::obs::{self, Ptr};

const ID: &CStr = c"theater_puppet_lipsync_filter";
const NAME: &CStr = c"\u{1F3A4} Puppet Lipsync (older: Puppet Configuration \u{2192} Microphone)";

const S_INTENSITY: &CStr = c"intensity";
const S_GATE: &CStr = c"gate_db";
const S_SMOOTHING: &CStr = c"smoothing";
const S_VOWELS: &CStr = c"vowels";
const S_MODE: &CStr = c"mode";
/// Each vowel's shape key (A, I, U, E, O)
const S_KEYS: [&CStr; 5] = [c"key_a", c"key_i", c"key_u", c"key_e", c"key_o"];
const VOWEL_NAMES: [&str; 5] = ["A", "I", "U", "E", "O"];
/// Which shapes the vowels open: VRM's vowel keys, or ARKit's mouth
const S_SHAPES: &CStr = c"shapes";

/// The shapes the vowels open
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shapes {
    /// Each vowel its VRM shape key (Fcl_MTH_A… or the filter's own name)
    #[default]
    Vrm,
    /// Each vowel a mix of ARKit's mouth shapes
    Arkit,
}

/// How the microphone's mouth goes with a face that's tracked
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The more open of the two
    #[default]
    Add,
    /// The microphone's mouth only (the face app keeps the eyes, brows…)
    Replace,
    /// Only when no face is tracked
    Fallback,
}

/// The mouth the microphone hears: how open (0–1, intensity in), which
/// vowel (A, I, U, E, O weights, summing to 1), each vowel's shape key (""
/// for the automatic one)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mouth {
    pub open: f32,
    pub vowels: [f32; 5],
    pub mode: Mode,
    pub shapes: Shapes,
    pub keys: [String; 5],
}

/// The newest mouth, and when (from whichever Lipsync filter heard last)
static LATEST: Mutex<Option<(Mouth, Instant)>> = Mutex::new(None);

// The tests' mouth: each test's own (tests run side by side, one per thread;
// a shared one opened the jaw of another test's avatar)
#[cfg(test)]
thread_local! {
    static HEARD: std::cell::RefCell<Option<(Mouth, Instant)>> = const { std::cell::RefCell::new(None) };
}

/// What a Lipsync filter hears (the tests: as if heard now, on this thread)
#[cfg(test)]
pub fn hear(mouth: Mouth) {
    HEARD.with(|h| *h.borrow_mut() = Some((mouth, Instant::now())));
}

/// The mouth now; None when no Lipsync filter is hearing anything
pub fn mouth() -> Option<Mouth> {
    #[cfg(test)]
    let latest = HEARD.with(|h| h.borrow().clone());
    #[cfg(not(test))]
    let latest = LATEST.lock().unwrap().clone();
    latest.filter(|(_, at)| at.elapsed() < Duration::from_millis(300)).map(|(m, _)| m)
}

#[derive(Clone)]
struct Settings {
    intensity: f32,
    gate_db: f32,
    smoothing: f32,
    vowels: bool,
    mode: Mode,
    shapes: Shapes,
    keys: [String; 5],
}

/// One filter: its settings, the last samples heard, its smoothed mouth
struct Filter {
    settings: Mutex<Settings>,
    state: Mutex<State>,
}

struct State {
    samples: Vec<f32>,
    open: f32,
    vowels: [f32; 5],
    /// How loud, the last look (dB)
    level: f32,
}

/// How many samples a look takes (about 20 ms at 48 kHz)
const WINDOW: usize = 1024;

// ---------------------------------------------------------------------------
// The sound

/// The loudness of `x`, decibels
pub fn level_db(x: &[f32]) -> f32 {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    20.0 * rms.max(1e-9).log10()
}

/// The strength of frequency `hz` in `x` (Goertzel), `rate` samples a second
fn power(x: &[f32], hz: f32, rate: f32) -> f32 {
    let w = std::f32::consts::TAU * hz / rate;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for (i, &v) in x.iter().enumerate() {
        // A Hann window: the edges don't smear the peaks
        let h = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (x.len() as f32 - 1.0)).cos();
        let s = v * h + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    s1 * s1 + s2 * s2 - c * s1 * s2
}

/// The strongest frequency between `lo` and `hi` Hz
fn peak(x: &[f32], lo: f32, hi: f32, rate: f32) -> f32 {
    let mut best = (lo, 0.0);
    let mut hz = lo;
    while hz <= hi {
        let p = power(x, hz, rate);
        if p > best.1 {
            best = (hz, p);
        }
        hz += 40.0;
    }
    best.0
}

/// The vowel heard (A, I, U, E, O weights) from the first two formants:
/// the nearest of each vowel's typical pair weighs most
pub fn vowels(x: &[f32], rate: f32) -> [f32; 5] {
    let f1 = peak(x, 250.0, 950.0, rate);
    let f2 = peak(x, 700.0, 2600.0, rate).max(f1 + 150.0);
    // (F1, F2), Hz: A, I, U, E, O
    const VOWEL: [(f32, f32); 5] = [(750.0, 1250.0), (300.0, 2250.0), (330.0, 850.0), (480.0, 1850.0), (520.0, 900.0)];
    let near: Vec<f32> = VOWEL
        .iter()
        .map(|(v1, v2)| {
            // F1 counts more (F2 is wider apart between vowels)
            let d = ((f1 - v1) / 150.0).powi(2) + ((f2 - v2) / 400.0).powi(2);
            (-d).exp()
        })
        .collect();
    let sum: f32 = near.iter().sum::<f32>().max(1e-6);
    std::array::from_fn(|i| near[i] / sum)
}

/// How open the mouth is for a loudness: closed at the gate, wide open 30 dB
/// above it
fn openness(db: f32, gate_db: f32) -> f32 {
    ((db - gate_db) / 30.0).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// The filter

/// libobs's obs_audio_data: planes of float samples
#[repr(C)]
pub struct AudioData {
    data: [*mut u8; 8],
    frames: u32,
    timestamp: u64,
}

/// libobs's obs_audio_info
#[repr(C)]
struct AudioInfo {
    samples_per_sec: u32,
    speakers: u32,
}

/// obs_source_info up to filter_audio (it follows video_render)
#[repr(C)]
struct AudioFilterInfo {
    base: obs::SourceInfo,
    filter_video: Option<unsafe extern "C" fn(Ptr, Ptr) -> Ptr>,
    filter_audio: Option<unsafe extern "C" fn(Ptr, *mut AudioData) -> *mut AudioData>,
}
unsafe impl Sync for AudioFilterInfo {}

/// OBS's sample rate
fn rate() -> f32 {
    type GetAudioInfo = unsafe extern "C" fn(*mut AudioInfo) -> bool;
    static RATE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *RATE.get_or_init(|| {
        let get = crate::tracking::obs_function::<GetAudioInfo>(c"obs_get_audio_info");
        let mut info = AudioInfo { samples_per_sec: 0, speakers: 0 };
        match get {
            Some(f) if unsafe { f(&mut info) } && info.samples_per_sec > 0 => info.samples_per_sec as f32,
            _ => 48000.0,
        }
    })
}

pub fn register() {
    static INFO: AudioFilterInfo = AudioFilterInfo {
        base: obs::SourceInfo {
            id: ID.as_ptr(),
            type_: obs::OBS_SOURCE_TYPE_FILTER,
            output_flags: obs::OBS_SOURCE_AUDIO,
            get_name: Some(get_name),
            create: Some(create),
            destroy: Some(destroy),
            get_width: None,
            get_height: None,
            get_defaults: Some(get_defaults),
            get_properties: Some(get_properties),
            update: Some(update),
            activate: None,
            deactivate: None,
            show: None,
            hide: None,
            video_tick: None,
            video_render: None,
        },
        filter_video: None,
        filter_audio: Some(filter_audio),
    };
    unsafe { (obs::api().obs_register_source_s)(&INFO.base, std::mem::size_of::<AudioFilterInfo>()) };
}

unsafe extern "C" fn get_name(_: Ptr) -> *const c_char {
    NAME.as_ptr()
}

unsafe extern "C" fn get_defaults(settings: Ptr) {
    let api = obs::api();
    unsafe {
        (api.obs_data_set_default_double)(settings, S_INTENSITY.as_ptr(), 1.0);
        (api.obs_data_set_default_double)(settings, S_GATE.as_ptr(), -45.0);
        (api.obs_data_set_default_double)(settings, S_SMOOTHING.as_ptr(), 0.5);
        (api.obs_data_set_default_bool)(settings, S_VOWELS.as_ptr(), true);
        (api.obs_data_set_default_string)(settings, S_MODE.as_ptr(), c"add".as_ptr());
        (api.obs_data_set_default_string)(settings, S_SHAPES.as_ptr(), c"vrm".as_ptr());
    }
}

unsafe extern "C" fn get_properties(_: Ptr) -> Ptr {
    let api = obs::api();
    unsafe {
        let props = (api.obs_properties_create)();
        (api.obs_properties_add_float_slider)(props, S_INTENSITY.as_ptr(), c"Intensity (how wide the mouth opens)".as_ptr(), 0.0, 3.0, 0.05);
        (api.obs_properties_add_float_slider)(props, S_GATE.as_ptr(), c"Noise gate (dB): quieter than this, the mouth stays shut".as_ptr(), -80.0, -10.0, 1.0);
        (api.obs_properties_add_float_slider)(props, S_SMOOTHING.as_ptr(), c"Smoothing (0 = jumpy, 1 = soft)".as_ptr(), 0.0, 1.0, 0.05);
        (api.obs_properties_add_bool)(props, S_VOWELS.as_ptr(), c"Vowels (A, I, U, E, O shapes; off: it only opens)".as_ptr());
        let list = (api.obs_properties_add_list)(props, S_MODE.as_ptr(), c"With a tracked face (iFacialMocap…)".as_ptr(), obs::OBS_COMBO_TYPE_LIST, obs::OBS_COMBO_FORMAT_STRING);
        for (label, value) in [
            (c"Add (the more open of the two)", c"add"),
            (c"Replace the mouth (the face keeps eyes, brows…)", c"replace"),
            (c"Only when no face is tracked", c"fallback"),
        ] {
            (api.obs_property_list_add_string)(list, label.as_ptr(), value.as_ptr());
        }
        let shapes = (api.obs_properties_add_list)(props, S_SHAPES.as_ptr(), c"Vowel shapes".as_ptr(), obs::OBS_COMBO_TYPE_LIST, obs::OBS_COMBO_FORMAT_STRING);
        (api.obs_property_list_add_string)(shapes, c"VRM (Fcl_MTH_A, I, U, E, O, or the keys below)".as_ptr(), c"vrm".as_ptr());
        (api.obs_property_list_add_string)(shapes, c"ARKit (jawOpen, mouthFunnel, mouthPucker…)".as_ptr(), c"arkit".as_ptr());
        for (i, key) in S_KEYS.iter().enumerate() {
            let label = std::ffi::CString::new(format!("VRM: shape key for {} (empty: Fcl_MTH_{})", VOWEL_NAMES[i], VOWEL_NAMES[i])).unwrap_or_default();
            (api.obs_properties_add_text)(props, key.as_ptr(), label.as_ptr(), obs::OBS_TEXT_DEFAULT);
        }
        (api.obs_properties_add_text)(props, c"lipsync_info".as_ptr(), c"Every Theater Puppet hears it. The sound goes through untouched. Simpler: Puppet Configuration \u{2192} \u{1F3A4} Microphone (no filter needed).".as_ptr(), obs::OBS_TEXT_INFO);
        props
    }
}

fn read(settings: Ptr) -> Settings {
    let api = obs::api();
    let mode = {
        let p = unsafe { (api.obs_data_get_string)(settings, S_MODE.as_ptr()) };
        let s = if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() };
        match s.as_str() {
            "replace" => Mode::Replace,
            "fallback" => Mode::Fallback,
            _ => Mode::Add,
        }
    };
    unsafe {
        Settings {
            intensity: (api.obs_data_get_double)(settings, S_INTENSITY.as_ptr()) as f32,
            gate_db: (api.obs_data_get_double)(settings, S_GATE.as_ptr()) as f32,
            smoothing: (api.obs_data_get_double)(settings, S_SMOOTHING.as_ptr()) as f32,
            vowels: (api.obs_data_get_bool)(settings, S_VOWELS.as_ptr()),
            mode,
            shapes: {
                let p = (api.obs_data_get_string)(settings, S_SHAPES.as_ptr());
                if !p.is_null() && CStr::from_ptr(p).to_bytes() == b"arkit" { Shapes::Arkit } else { Shapes::Vrm }
            },
            keys: S_KEYS.map(|k| {
                let p = (api.obs_data_get_string)(settings, k.as_ptr());
                if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().trim().to_string() }
            }),
        }
    }
}

unsafe extern "C" fn create(settings: Ptr, _source: Ptr) -> Ptr {
    let filter = Box::new(Filter {
        settings: Mutex::new(read(settings)),
        state: Mutex::new(new_state()),
    });
    Box::into_raw(filter) as Ptr
}

unsafe extern "C" fn destroy(data: Ptr) {
    drop(unsafe { Box::from_raw(data as *mut Filter) });
}

unsafe extern "C" fn update(data: Ptr, settings: Ptr) {
    let filter = unsafe { &*(data as *const Filter) };
    *filter.settings.lock().unwrap() = read(settings);
}

/// The sound going through: heard, let through as it is
unsafe extern "C" fn filter_audio(data: Ptr, audio: *mut AudioData) -> *mut AudioData {
    if data.is_null() || audio.is_null() {
        return audio;
    }
    let filter = unsafe { &*(data as *const Filter) };
    let a = unsafe { &*audio };
    let plane = a.data[0] as *const f32;
    if plane.is_null() || a.frames == 0 {
        return audio;
    }
    let samples = unsafe { std::slice::from_raw_parts(plane, a.frames as usize) };
    let settings = filter.settings.lock().unwrap().clone();
    let mut state = filter.state.lock().unwrap();
    if let Some(mouth) = listen(&settings, &mut state, samples) {
        *LATEST.lock().unwrap() = Some((mouth, Instant::now()));
    }
    audio
}

/// `samples` heard (the newest, one channel): the mouth now, once enough is heard
fn listen(settings: &Settings, state: &mut State, samples: &[f32]) -> Option<Mouth> {
    state.samples.extend_from_slice(samples);
    let excess = state.samples.len().saturating_sub(WINDOW);
    state.samples.drain(..excess);
    if state.samples.len() < WINDOW / 2 {
        return None;
    }
    let dt = samples.len() as f32 / rate();
    state.level = level_db(&state.samples);
    let target = openness(state.level, settings.gate_db);
    // Opens fast, closes a little slower; smoothing slows both
    let speed = if target > state.open { 30.0 } else { 15.0 } * (1.0 - settings.smoothing.clamp(0.0, 0.95));
    let k = (dt * speed).min(1.0);
    state.open += (target - state.open) * k;
    if settings.vowels && target > 0.0 {
        let heard = vowels(&state.samples, rate());
        for i in 0..5 {
            state.vowels[i] += (heard[i] - state.vowels[i]) * k;
        }
    } else if !settings.vowels {
        state.vowels = [1.0, 0.0, 0.0, 0.0, 0.0];
    }
    Some(Mouth { open: (state.open * settings.intensity).clamp(0.0, 1.0), vowels: state.vowels, mode: settings.mode, shapes: settings.shapes.clone(), keys: settings.keys.clone() })
}

// ---------------------------------------------------------------------------
// The microphone of Puppet Configuration: a source listened to directly

/// Its settings (tracking.json's `microphone`)
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MicSettings {
    pub enabled: bool,
    /// The audio source's name in OBS ("Mic/Aux", a capture device…)
    pub source: String,
    pub intensity: f32,
    pub gate_db: f32,
    pub smoothing: f32,
    pub vowels: bool,
    /// With a tracked face: "add", "replace" (the mouth) or "fallback" (only without one)
    pub mode: String,
    /// "vrm" (each vowel its key) or "arkit" (ARKit's mouth shapes)
    pub shapes: String,
    /// Each vowel's shape key (A, I, U, E, O; empty: Fcl_MTH_<vowel>)
    pub keys: [String; 5],
}

impl Default for MicSettings {
    fn default() -> Self {
        MicSettings {
            enabled: false,
            source: String::new(),
            intensity: 1.0,
            gate_db: -45.0,
            smoothing: 0.5,
            vowels: true,
            mode: "add".into(),
            shapes: "vrm".into(),
            keys: Default::default(),
        }
    }
}

impl MicSettings {
    fn settings(&self) -> Settings {
        Settings {
            intensity: self.intensity,
            gate_db: self.gate_db,
            smoothing: self.smoothing,
            vowels: self.vowels,
            mode: match self.mode.as_str() {
                "replace" => Mode::Replace,
                "fallback" => Mode::Fallback,
                _ => Mode::Add,
            },
            shapes: if self.shapes == "arkit" { Shapes::Arkit } else { Shapes::Vrm },
            keys: self.keys.clone().map(|k| k.trim().to_string()),
        }
    }
}

/// The microphone's settings, and what it heard (its own, not the filter's)
struct Mic {
    settings: MicSettings,
    state: State,
    heard: Option<Instant>,
}

static MIC: Mutex<Option<Mic>> = Mutex::new(None);

/// The sources listened to: the microphone, and the Discord app's sound (discord.rs)
const EAR_MIC: usize = 0;
const EAR_DISCORD: usize = 1;
/// Each one's source (its pointer, holding a reference), 0 none
static ATTACHED: [std::sync::atomic::AtomicUsize; 2] = [std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0)];
/// One attach / detach at a time, each (never held by the audio callback: OBS
/// holds its own lock around it)
static ATTACHING: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];

/// What the Discord sound was last heard as (the microphone's settings, its
/// intensity left to each avatar's own), and when
struct DiscordEar {
    state: State,
    heard: Option<Instant>,
}
static DISCORD_EAR: Mutex<Option<DiscordEar>> = Mutex::new(None);
static DISCORD_LATEST: Mutex<Option<(Mouth, Instant)>> = Mutex::new(None);

type CaptureCallback = unsafe extern "C" fn(Ptr, Ptr, *const AudioData, bool);
type AddCapture = unsafe extern "C" fn(Ptr, CaptureCallback, Ptr);
type GetFlags = unsafe extern "C" fn(Ptr) -> u32;
type SignalCallback = unsafe extern "C" fn(Ptr, Ptr);
type GetSignals = unsafe extern "C" fn(Ptr) -> Ptr;
type Connect = unsafe extern "C" fn(Ptr, *const std::ffi::c_char, SignalCallback, Ptr);
type Removed = unsafe extern "C" fn(Ptr) -> bool;
const OBS_SOURCE_AUDIO_FLAG: u32 = 1 << 1;

/// New settings (the inputs restarted): kept, and the source listened to (or not)
pub fn restart(cfg: &MicSettings) {
    {
        let mut mic = MIC.lock().unwrap();
        match mic.as_mut() {
            Some(m) => m.settings = cfg.clone(),
            None => *mic = Some(Mic { settings: cfg.clone(), state: new_state(), heard: None }),
        }
    }
    ensure();
}

fn new_state() -> State {
    State { samples: Vec::with_capacity(WINDOW * 2), open: 0.0, vowels: [1.0, 0.0, 0.0, 0.0, 0.0], level: -120.0 }
}

/// Listening to the source its settings name, if it's there (looked at again
/// now and then: OBS loads its sources after the plugins; one renamed or added later)
pub fn ensure() {
    let (enabled, name) = MIC.lock().unwrap().as_ref().map_or((false, String::new()), |m| (m.settings.enabled, m.settings.source.trim().to_string()));
    ensure_ear(EAR_MIC, enabled, name);
    let discord = crate::discord::settings();
    ensure_ear(EAR_DISCORD, discord.enabled, discord.source.trim().to_string());
}

/// One of them (`ear`) listening to `name`'s source, when on and it's there
fn ensure_ear(ear: usize, enabled: bool, name: String) {
    let Ok(_one) = ATTACHING[ear].try_lock() else { return };
    if !enabled || name.is_empty() {
        detach_now(ear);
        return;
    }
    let api = obs::api();
    let Ok(cname) = std::ffi::CString::new(name) else { return };
    let mut found = unsafe { (api.obs_get_source_by_name)(cname.as_ptr()) };
    // A removed one (OBS closing, or deleted) isn't listened to: held, it
    // would outlive OBS's audio and crash it on exit
    if !found.is_null() && crate::tracking::obs_function::<Removed>(c"obs_source_removed").is_some_and(|f| unsafe { f(found) }) {
        unsafe { (api.obs_source_release)(found) };
        found = std::ptr::null_mut();
    }
    let attached = ATTACHED[ear].load(std::sync::atomic::Ordering::Acquire);
    if !found.is_null() && found as usize == attached {
        unsafe { (api.obs_source_release)(found) };
        return;
    }
    detach_now(ear);
    if found.is_null() {
        return;
    }
    let Some(add) = crate::tracking::obs_function::<AddCapture>(c"obs_source_add_audio_capture_callback") else {
        unsafe { (api.obs_source_release)(found) };
        return;
    };
    // Its reference kept while listened to (the callback told which by its param)
    ATTACHED[ear].store(found as usize, std::sync::atomic::Ordering::Release);
    unsafe { add(found, captured, ear as Ptr) };
    // Let go the moment OBS removes it (OBS closing removes every source
    // before it unloads the plugins: held till then, the mic was destroyed
    // during shutdown, its audio still coming, and OBS crashed)
    signal(found, c"signal_handler_connect", ear);
}

/// Connects (or disconnects, by `how`) `removed` to `source`'s "remove" signal
fn signal(source: Ptr, how: &std::ffi::CStr, ear: usize) {
    let (Some(get), Some(f)) = (crate::tracking::obs_function::<GetSignals>(c"obs_source_get_signal_handler"), crate::tracking::obs_function::<Connect>(how)) else { return };
    let handler = unsafe { get(source) };
    if !handler.is_null() {
        unsafe { f(handler, c"remove".as_ptr(), removed, ear as Ptr) };
    }
}

/// A source listened to was removed: let go of it now
unsafe extern "C" fn removed(data: Ptr, _calldata: Ptr) {
    let ear = (data as usize).min(1);
    let what = if ear == EAR_DISCORD { "Discord sound" } else { "microphone" };
    // (Not while an attach / detach runs: it lets go itself, or `ensure`
    // drops a removed source next time)
    let Ok(_one) = ATTACHING[ear].try_lock() else {
        crate::log(&format!("[Puppet] lip sync: its {what} source removed while busy, let go later"));
        return;
    };
    detach_now(ear);
    crate::log(&format!("[Puppet] lip sync: its {what} source removed, let go"));
}

/// Not listening any more (OBS unloading the plugin)
pub fn detach() {
    for ear in [EAR_MIC, EAR_DISCORD] {
        let _one = ATTACHING[ear].lock().unwrap();
        detach_now(ear);
    }
}

fn detach_now(ear: usize) {
    let attached = ATTACHED[ear].swap(0, std::sync::atomic::Ordering::AcqRel);
    if attached == 0 {
        return;
    }
    let source = attached as Ptr;
    signal(source, c"signal_handler_disconnect", ear);
    if let Some(remove) = crate::tracking::obs_function::<AddCapture>(c"obs_source_remove_audio_capture_callback") {
        unsafe { remove(source, captured, ear as Ptr) };
    }
    unsafe { (obs::api().obs_source_release)(source) };
}

/// A source's sound (OBS's audio thread): heard; muted, silence
unsafe extern "C" fn captured(param: Ptr, _source: Ptr, audio: *const AudioData, muted: bool) {
    if audio.is_null() {
        return;
    }
    let a = unsafe { &*audio };
    let plane = a.data[0] as *const f32;
    if plane.is_null() || a.frames == 0 {
        return;
    }
    let silence;
    let samples: &[f32] = if muted {
        silence = vec![0.0f32; a.frames as usize];
        &silence
    } else {
        unsafe { std::slice::from_raw_parts(plane, a.frames as usize) }
    };
    if param as usize == EAR_DISCORD {
        heard_discord(samples);
        return;
    }
    let mut mic = MIC.lock().unwrap();
    let Some(m) = mic.as_mut() else { return };
    if !m.settings.enabled {
        return;
    }
    let settings = m.settings.settings();
    if let Some(mouth) = listen(&settings, &mut m.state, samples) {
        m.heard = Some(Instant::now());
        *LATEST.lock().unwrap() = Some((mouth, Instant::now()));
    }
}

/// The microphone's status, for the Configuration window
pub fn status() -> String {
    let mic = MIC.lock().unwrap();
    let Some(m) = mic.as_ref() else { return "off".into() };
    if !m.settings.enabled {
        return "off".into();
    }
    if m.settings.source.trim().is_empty() {
        return "pick the microphone's source below".into();
    }
    if ATTACHED[EAR_MIC].load(std::sync::atomic::Ordering::Acquire) == 0 {
        return format!("no source called \"{}\" in OBS", m.settings.source.trim());
    }
    match m.heard {
        Some(at) if at.elapsed() < Duration::from_millis(500) => {
            let open = (m.state.open * m.settings.intensity).clamp(0.0, 1.0);
            format!("hearing {}: {:.0} dB, mouth {:.0}% open", m.settings.source.trim(), m.state.level, open * 100.0)
        }
        _ => format!("listening to {}: no sound coming (is it on, not muted?)", m.settings.source.trim()),
    }
}

// ---------------------------------------------------------------------------
// Discord: its app's sound, and each avatar's own voice

/// The microphone's settings, as the Discord sound is heard by them: the
/// gate, smoothing, vowels, shapes and mode the same; the intensity each
/// avatar's own (its source's Voice intensity)
fn discord_settings() -> Settings {
    let mut s = MIC.lock().unwrap().as_ref().map(|m| m.settings.settings()).unwrap_or_else(|| MicSettings::default().settings());
    s.intensity = 1.0;
    s
}

/// The Discord app's sound (OBS's audio thread)
fn heard_discord(samples: &[f32]) {
    if !crate::discord::settings().enabled {
        return;
    }
    let settings = discord_settings();
    let mut ear = DISCORD_EAR.lock().unwrap();
    let e = ear.get_or_insert_with(|| DiscordEar { state: new_state(), heard: None });
    if let Some(mouth) = listen(&settings, &mut e.state, samples) {
        e.heard = Some(Instant::now());
        *DISCORD_LATEST.lock().unwrap() = Some((mouth, Instant::now()));
    }
}

/// The Discord sound's status, for the Configuration window
pub fn discord_status() -> String {
    let d = crate::discord::settings();
    if !d.enabled {
        return "off".into();
    }
    let name = d.source.trim();
    if name.is_empty() {
        return "no audio source picked: mouths only flap while their person talks".into();
    }
    if ATTACHED[EAR_DISCORD].load(std::sync::atomic::Ordering::Acquire) == 0 {
        return format!("no source called \"{name}\" in OBS");
    }
    let ear = DISCORD_EAR.lock().unwrap();
    match ear.as_ref() {
        Some(e) if e.heard.is_some_and(|at| at.elapsed() < Duration::from_millis(500)) => format!("hearing {name}: {:.0} dB", e.state.level),
        _ => format!("listening to {name}: no sound coming (is it on, not muted?)"),
    }
}

/// An avatar's voice (its source's 🎤 Voice): "" the microphone, "none",
/// or "discord:<user id>"
pub const VOICE_NONE: &str = "none";
pub const VOICE_DISCORD: &str = "discord:";
/// A Character moved by a friend (link.rs): their own microphone's mouth
pub const VOICE_LINK: &str = "link";

/// An avatar's lip sync type (its source's 🎤 Voice): "" as the 🎤
/// Microphone tab says, "vrm" or "arkit" vowels, "jaw" the jaw only
pub const LIPS_VRM: &str = "vrm";
pub const LIPS_ARKIT: &str = "arkit";
pub const LIPS_JAW: &str = "jaw";

/// A mouth as an avatar's lip sync type makes it
pub fn lip_type(mut mouth: Mouth, lips: &str) -> Mouth {
    match lips {
        LIPS_VRM => mouth.shapes = Shapes::Vrm,
        LIPS_ARKIT => mouth.shapes = Shapes::Arkit,
        // (its A, the open jaw: Fcl_MTH_A, or ARKit's jawOpen)
        LIPS_JAW => mouth.vowels = [1.0, 0.0, 0.0, 0.0, 0.0],
        _ => {}
    }
    mouth
}

/// A mouth this open with these vowels, in the shapes and mode of this
/// PC's microphone settings (a friend's mouth, sent: link.rs)
pub fn shaped(open: f32, vowels: [f32; 5]) -> Mouth {
    let s = discord_settings();
    Mouth { open: open.clamp(0.0, 1.0), vowels, mode: s.mode, shapes: s.shapes, keys: s.keys }
}

/// The mouth of an avatar whose voice is `voice`, `intensity` times as
/// open; `time` (seconds) flaps the jaw
pub fn mouth_for(voice: &str, intensity: f32, time: f32) -> Option<Mouth> {
    let mut mouth = match voice {
        "" => mouth(),
        VOICE_NONE => None,
        v => v.strip_prefix(VOICE_DISCORD).and_then(|id| discord_mouth(id, time)),
    }?;
    mouth.open = (mouth.open * intensity.max(0.0)).clamp(0.0, 1.0);
    Some(mouth)
}

/// A Discord person's mouth: shut unless they're talking; talking alone,
/// the Discord sound's; with others at once (or no Discord sound), a jaw
fn discord_mouth(id: &str, time: f32) -> Option<Mouth> {
    if !crate::discord::talking(id) {
        return None;
    }
    let alone = crate::discord::talking_count() <= 1;
    if alone {
        let heard = DISCORD_LATEST.lock().unwrap().clone().filter(|(_, at)| at.elapsed() < Duration::from_millis(300)).map(|(m, _)| m);
        if heard.is_some() {
            return heard;
        }
    }
    let s = discord_settings();
    // (each person's own phase: two jaws don't flap as one)
    let phase = id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as f32 * 0.618;
    Some(Mouth { open: jaw(&crate::discord::settings().together, time, phase), vowels: [1.0, 0.0, 0.0, 0.0, 0.0], mode: s.mode, shapes: s.shapes, keys: s.keys })
}

/// The simple jaw: "hold" open, else flapping about four times a second
fn jaw(together: &str, time: f32, phase: f32) -> f32 {
    if together == "hold" {
        0.6
    } else {
        0.35 * (1.0 - (std::f32::consts::TAU * 4.0 * time + phase).cos())
    }
}

/// OBS's sources that have sound (the microphone's list)
pub fn audio_sources() -> Vec<String> {
    let api = obs::api();
    let Some(flags) = crate::tracking::obs_function::<GetFlags>(c"obs_source_get_output_flags") else { return Vec::new() };
    struct Found {
        names: Vec<String>,
        flags: GetFlags,
    }
    unsafe extern "C" fn each(param: Ptr, source: Ptr) -> bool {
        let found = unsafe { &mut *(param as *mut Found) };
        if unsafe { (found.flags)(source) } & OBS_SOURCE_AUDIO_FLAG != 0 {
            let p = unsafe { (obs::api().obs_source_get_name)(source) };
            if !p.is_null() {
                found.names.push(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
            }
        }
        true
    }
    let mut found = Found { names: Vec::new(), flags };
    unsafe { (api.obs_enum_sources)(each, &mut found as *mut Found as Ptr) };
    found.names.sort();
    found.names.dedup();
    found.names
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vowel-like sound: a voice at `pitch` with peaks at f1 and f2
    fn voice(f1: f32, f2: f32) -> Vec<f32> {
        let rate = 48000.0;
        (0..WINDOW)
            .map(|i| {
                let t = i as f32 / rate;
                let tone = |hz: f32, a: f32| a * (std::f32::consts::TAU * hz * t).sin();
                tone(140.0, 0.05) + tone(f1, 0.3) + tone(f2, 0.2)
            })
            .collect()
    }

    #[test]
    fn vowels_are_told_apart() {
        let best = |w: [f32; 5]| w.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(best(vowels(&voice(750.0, 1250.0), 48000.0)), 0, "A");
        assert_eq!(best(vowels(&voice(300.0, 2250.0), 48000.0)), 1, "I");
        assert_eq!(best(vowels(&voice(330.0, 850.0), 48000.0)), 2, "U");
        assert_eq!(best(vowels(&voice(480.0, 1850.0), 48000.0)), 3, "E");
        assert_eq!(best(vowels(&voice(560.0, 950.0), 48000.0)), 4, "O");
    }

    /// The Configuration's microphone: its settings read from tracking.json
    /// (missing ones: the defaults), turned into the filter's, and a voice heard
    #[test]
    fn the_microphone_settings_and_a_voice_heard() {
        let m: MicSettings = serde_json::from_str(r#"{"enabled": true, "source": "Mic/Aux", "mode": "replace", "shapes": "arkit"}"#).unwrap();
        assert_eq!((m.enabled, m.source.as_str(), m.gate_db, m.intensity), (true, "Mic/Aux", -45.0, 1.0));
        let s = m.settings();
        assert_eq!((s.mode, s.shapes), (Mode::Replace, Shapes::Arkit));
        let mut state = new_state();
        let loud = voice(750.0, 1250.0);
        let mut mouth = None;
        for _ in 0..20 {
            mouth = listen(&s, &mut state, &loud[..480]).or(mouth);
        }
        let mouth = mouth.expect("nothing heard");
        assert!(mouth.open > 0.3 && mouth.mode == Mode::Replace, "{mouth:?}");
        assert!(state.level > -30.0, "level {}", state.level);
    }

    /// An avatar's voice: the microphone's mouth (times its intensity), none,
    /// or a Discord person not talking (shut)
    #[test]
    fn each_avatar_has_its_own_voice() {
        hear(Mouth { open: 0.4, vowels: [1.0, 0.0, 0.0, 0.0, 0.0], ..Default::default() });
        let open = mouth_for("", 2.0, 0.0).map(|m| m.open);
        assert!(open.is_some_and(|o| (o - 0.8).abs() < 1e-5), "{open:?}");
        assert!(mouth_for(VOICE_NONE, 1.0, 0.0).is_none());
        assert!(mouth_for("discord:123", 1.0, 0.0).is_none(), "not talking: shut");
    }

    /// The jaw while several talk: held open, or flapping between shut and open
    #[test]
    fn the_jaw_flaps_or_holds() {
        assert_eq!(jaw("hold", 0.3, 0.0), 0.6);
        let flaps: Vec<f32> = (0..50).map(|i| jaw("flap", i as f32 / 100.0, 0.0)).collect();
        assert!(flaps.iter().any(|v| *v < 0.05) && flaps.iter().any(|v| *v > 0.6), "{flaps:?}");
    }

    /// The Configuration window's script parses (a mistake there leaves the
    /// whole window blank)
    #[test]
    fn the_configuration_script_parses() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("theater-scripts").join("puppet_configuration.rhai");
        let text = std::fs::read_to_string(&path).unwrap();
        // Release builds' limits, as OBS runs it (debug builds allow less nesting)
        let mut engine = rhai::Engine::new();
        engine.set_max_expr_depths(64, 32);
        if let Err(e) = engine.compile(&text) {
            panic!("{}: {e}", path.display());
        }
    }

    #[test]
    fn loudness_opens_the_mouth_above_the_gate() {
        let quiet = vec![0.0005f32; WINDOW];
        let loud = voice(750.0, 1250.0);
        assert_eq!(openness(level_db(&quiet), -45.0), 0.0);
        assert!(openness(level_db(&loud), -45.0) > 0.5);
    }
}
