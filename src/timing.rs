//! What Puppet costs, written to the log every 10 seconds: the CPU time of
//! its tick (pose, springs, skinning) and of its render (sending the draws),
//! and the GPU time of its render, measured by the GPU itself (libobs's
//! gs_timer: timestamp queries, read a few frames later).
//!
//! ```text
//! ⏱ Theater Puppet, per frame: tick 0.62 ms, render 0.18 ms (CPU); GPU 0.95 ms
//! ```

use std::ffi::{CStr, c_void};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}

type Ptr = *mut c_void;

/// libobs's GPU timers (None: this OBS hasn't them)
struct Timers {
    create: unsafe extern "C" fn() -> Ptr,
    begin: unsafe extern "C" fn(Ptr),
    end: unsafe extern "C" fn(Ptr),
    data: unsafe extern "C" fn(Ptr, *mut u64) -> bool,
    range_create: unsafe extern "C" fn() -> Ptr,
    range_begin: unsafe extern "C" fn(Ptr),
    range_end: unsafe extern "C" fn(Ptr),
    range_data: unsafe extern "C" fn(Ptr, *mut bool, *mut u64) -> bool,
}

#[cfg(not(target_os = "windows"))]
fn timers() -> Option<Timers> {
    None
}

#[cfg(target_os = "windows")]
fn timers() -> Option<Timers> {
    let module = unsafe { GetModuleHandleW("obs.dll\0".encode_utf16().collect::<Vec<u16>>().as_ptr()) };
    if module.is_null() {
        return None;
    }
    fn get<T>(module: *mut c_void, name: &CStr) -> Option<T> {
        let p = unsafe { GetProcAddress(module, name.as_ptr()) };
        (!p.is_null()).then(|| unsafe { std::mem::transmute_copy(&p) })
    }
    Some(Timers {
        create: get(module, c"gs_timer_create")?,
        begin: get(module, c"gs_timer_begin")?,
        end: get(module, c"gs_timer_end")?,
        data: get(module, c"gs_timer_get_data")?,
        range_create: get(module, c"gs_timer_range_create")?,
        range_begin: get(module, c"gs_timer_range_begin")?,
        range_end: get(module, c"gs_timer_range_end")?,
        range_data: get(module, c"gs_timer_range_get_data")?,
    })
}

/// A frame's GPU measure in flight: its range (the clock) and its timer,
/// and its parts' timers (gpu)
struct Pending {
    range: Ptr,
    timer: Ptr,
    sections: Vec<(&'static str, Ptr)>,
}

// Graphics objects, used on OBS's graphics thread only
unsafe impl Send for Pending {}

/// A spare timer (a graphics object, as Pending)
struct Spare(Ptr);

unsafe impl Send for Spare {}

#[derive(Default)]
struct State {
    since: Option<Instant>,
    frames: u32,
    tick: Duration,
    render: Duration,
    gpu_ns: f64,
    gpu_frames: u32,
    /// Frames being measured, oldest first (read once the GPU is done)
    pending: Vec<Pending>,
    /// Spare timer pairs (OBS has no way to free one outside the graphics thread; they're reused)
    spare: Vec<Pending>,
    /// Parts of the tick and the render, by name (section): their time
    sections: Vec<(&'static str, Duration)>,
    /// A render is being measured (between begin_render and end_render)
    open: bool,
    /// Spare timers for the parts (reused, as the pairs)
    spare_timers: Vec<Spare>,
    /// The parts' GPU time by name (ns, summed over gpu_frames)
    gpu_sections: Vec<(&'static str, f64)>,
}

/// A part of the render measured on the GPU until dropped (gpu)
pub struct GpuSection(Option<Ptr>);

impl Drop for GpuSection {
    fn drop(&mut self) {
        if let (Some(timer), Some(t)) = (self.0, TIMERS.get().and_then(|t| t.as_ref())) {
            unsafe { (t.end)(timer) };
        }
    }
}

/// Measures part `name` of the render on the GPU, until what this gives is
/// dropped (written with the averages: "GPU of which"). Graphics thread.
pub fn gpu(name: &'static str) -> GpuSection {
    let Some(t) = TIMERS.get().and_then(|t| t.as_ref()) else { return GpuSection(None) };
    with(|s| {
        if !s.open {
            return GpuSection(None);
        }
        let timer = s.spare_timers.pop().map(|Spare(t)| t).unwrap_or_else(|| unsafe { (t.create)() });
        if timer.is_null() {
            return GpuSection(None);
        }
        let Some(frame) = s.pending.last_mut() else {
            s.spare_timers.push(Spare(timer));
            return GpuSection(None);
        };
        unsafe { (t.begin)(timer) };
        frame.sections.push((name, timer));
        GpuSection(Some(timer))
    })
}

/// Part `name` of a tick or a render took `d` (written with the averages)
pub fn section(name: &'static str, d: Duration) {
    with(|s| match s.sections.iter_mut().find(|(n, _)| *n == name) {
        Some((_, t)) => *t += d,
        None => s.sections.push((name, d)),
    });
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static TIMERS: std::sync::OnceLock<Option<Timers>> = std::sync::OnceLock::new();

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(State::default))
}

/// The tick took `d`
pub fn tick(d: Duration) {
    with(|s| s.tick += d);
}

/// Starts measuring a render on the GPU (graphics thread); `end_render` ends it
pub fn begin_render() -> Option<Instant> {
    let t = TIMERS.get_or_init(timers).as_ref();
    if let Some(t) = t {
        with(|s| {
            let pair = s.spare.pop().unwrap_or_else(|| unsafe { Pending { range: (t.range_create)(), timer: (t.create)(), sections: Vec::new() } });
            if !pair.range.is_null() && !pair.timer.is_null() {
                unsafe {
                    (t.range_begin)(pair.range);
                    (t.begin)(pair.timer);
                }
                s.pending.push(pair);
                s.open = true;
            }
        });
    }
    Some(Instant::now())
}

/// Ends the render begun at `started`; reads the GPU's finished measures,
/// and writes the averages every 10 seconds
pub fn end_render(started: Option<Instant>) {
    let Some(started) = started else { return };
    let t = TIMERS.get_or_init(timers).as_ref();
    with(|s| {
        s.render += started.elapsed();
        s.frames += 1;
        if let (Some(t), Some(last), true) = (t, s.pending.last(), s.open) {
            unsafe {
                (t.end)(last.timer);
                (t.range_end)(last.range);
            }
        }
        s.open = false;
        // The GPU's measures of earlier frames, once ready (in order)
        if let Some(t) = t {
            while let Some(first) = s.pending.first() {
                // The newest stays at least a frame
                if s.pending.len() < 3 {
                    break;
                }
                let (mut ticks, mut disjoint, mut frequency) = (0u64, false, 0u64);
                let ready = unsafe { (t.range_data)(first.range, &mut disjoint, &mut frequency) && (t.data)(first.timer, &mut ticks) };
                if !ready {
                    break;
                }
                // Its parts, ready with it (ended before it)
                let mut parts = Vec::new();
                for &(name, timer) in &first.sections {
                    let mut part = 0u64;
                    if unsafe { (t.data)(timer, &mut part) } {
                        parts.push((name, part));
                    }
                }
                if !disjoint && frequency > 0 {
                    s.gpu_ns += ticks as f64 * 1e9 / frequency as f64;
                    s.gpu_frames += 1;
                    for (name, part) in parts {
                        let ns = part as f64 * 1e9 / frequency as f64;
                        match s.gpu_sections.iter_mut().find(|(n, _)| *n == name) {
                            Some((_, sum)) => *sum += ns,
                            None => s.gpu_sections.push((name, ns)),
                        }
                    }
                }
                let mut done = s.pending.remove(0);
                let timers: Vec<Spare> = done.sections.drain(..).map(|(_, timer)| Spare(timer)).collect();
                s.spare_timers.extend(timers);
                s.spare.push(done);
            }
        }
        let since = *s.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_secs(10) && s.frames > 0 {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0 / s.frames as f64;
            let gpu = if s.gpu_frames > 0 { format!("GPU {:.2} ms", s.gpu_ns / 1e6 / s.gpu_frames as f64) } else { "GPU not measured".into() };
            crate::log(&format!("[Puppet] ⏱ Theater Puppet, per frame ({} frames): tick {:.2} ms, render {:.2} ms (CPU); {gpu}", s.frames, ms(s.tick), ms(s.render)));
            if !s.sections.is_empty() {
                let parts: Vec<String> = s.sections.iter().map(|(n, d)| format!("{n} {:.2}", ms(*d))).collect();
                crate::log(&format!("[Puppet] ⏱    of which (ms per frame): {}", parts.join(", ")));
                s.sections.clear();
            }
            if !s.gpu_sections.is_empty() && s.gpu_frames > 0 {
                let frames = s.gpu_frames as f64;
                let parts: Vec<String> = s.gpu_sections.iter().map(|(n, ns)| format!("{n} {:.2}", ns / 1e6 / frames)).collect();
                crate::log(&format!("[Puppet] ⏱    GPU of which (ms per frame): {}", parts.join(", ")));
                s.gpu_sections.clear();
            }
            s.since = Some(Instant::now());
            s.frames = 0;
            s.tick = Duration::ZERO;
            s.render = Duration::ZERO;
            s.gpu_ns = 0.0;
            s.gpu_frames = 0;
        }
    });
}
