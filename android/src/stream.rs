//! The picture to OBS: listens on 127.0.0.1:PORT (OBS's "Puppet from
//! Phone" source reaches it through adb forward), and for each connection
//! runs the phone's H.264 encoder on a surface this thread draws into.
//!
//! The stream is Puppet's src/phone.rs's: "TPPH", version 1, BT.709,
//! limited range, colour on top; then each frame's length (u32 LE), when it
//! was drawn (u64, µs since 1970) and its H.264 (Annex B, the SPS and PPS
//! before each key frame).

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ndk::media::media_codec::{DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection};
use ndk::media::media_format::MediaFormat;

use crate::gles::{Egl, Renderer};

pub const PORT: u16 = 28140;
const HEADER: [u8; 8] = [b'T', b'P', b'P', b'H', 1, 1, 0, 0];

/// The colour's sizes tried in turn (the encoder gets twice the height)
const SIZES: [(i32, i32); 2] = [(1280, 720), (960, 540)];
const FPS: i32 = 30;
const BITRATE: i32 = 8_000_000;

// MediaFormat's keys and values (android.media.MediaFormat / MediaCodecInfo)
const COLOR_FORMAT_SURFACE: i32 = 0x7F00_0789;
const AVC_PROFILE_BASELINE: i32 = 1;
const COLOR_STANDARD_BT709: i32 = 1;
const COLOR_RANGE_LIMITED: i32 = 2;
const COLOR_TRANSFER_SDR: i32 = 3;
const FLAG_KEY_FRAME: u32 = 1;
const FLAG_CODEC_CONFIG: u32 = 2;

pub fn run() {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            log::error!("port {PORT} can't be listened on: {e}");
            return;
        }
    };
    log::info!("waiting for OBS on port {PORT} (adb forward tcp:{PORT} tcp:{PORT})");
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        log::info!("OBS connected");
        match session(stream) {
            Ok(()) => log::info!("OBS went"),
            Err(e) => log::warn!("the stream stopped: {e}"),
        }
    }
}

/// CLOCK_MONOTONIC in µs: the clock the encoder's timestamps are on
fn monotonic_us() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1_000_000 + ts.tv_nsec / 1000
}

fn wall_us() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as i64).unwrap_or(0)
}

fn encoder(width: i32, height: i32) -> Result<MediaCodec, String> {
    let codec = MediaCodec::from_encoder_type("video/avc").ok_or("this phone has no H.264 encoder")?;
    let mut f = MediaFormat::new();
    f.set_str("mime", "video/avc");
    f.set_i32("width", width);
    f.set_i32("height", height * 2);
    f.set_i32("color-format", COLOR_FORMAT_SURFACE);
    f.set_i32("bitrate", BITRATE);
    f.set_i32("frame-rate", FPS);
    f.set_i32("i-frame-interval", 2);
    // Live: each frame out as soon as it's in, none held back to look ahead
    f.set_i32("profile", AVC_PROFILE_BASELINE);
    f.set_i32("max-bframes", 0);
    f.set_i32("low-latency", 1);
    f.set_i32("priority", 0);
    // What the header tells OBS
    f.set_i32("color-standard", COLOR_STANDARD_BT709);
    f.set_i32("color-range", COLOR_RANGE_LIMITED);
    f.set_i32("color-transfer", COLOR_TRANSFER_SDR);
    codec
        .configure(&f, None, MediaCodecDirection::Encoder)
        .map_err(|e| format!("the encoder refused {width}×{}: {e:?}", height * 2))?;
    Ok(codec)
}

fn session(mut stream: TcpStream) -> Result<(), String> {
    let _ = stream.set_nodelay(true);
    let mut picked = Err(String::new());
    for (w, h) in SIZES {
        picked = encoder(w, h).map(|c| (c, w, h));
        match &picked {
            Ok(_) => break,
            Err(e) => log::warn!("{e}"),
        }
    }
    let (codec, width, height) = picked?;
    let window = codec.create_input_surface().map_err(|e| format!("the encoder's surface: {e:?}"))?;
    codec.start().map_err(|e| format!("the encoder didn't start: {e:?}"))?;
    log::info!("encoding {width}×{height} (sent as {width}×{}) at {FPS} fps", height * 2);

    let egl = Egl::new(true)?;
    let surface = egl.surface(window.ptr().as_ptr() as *mut _)?;
    egl.make_current(surface)?;
    let gl = egl.gl();
    let renderer = Renderer::new(&gl, width, height)?;

    stream.write_all(&HEADER).map_err(|e| e.to_string())?;
    // OBS's keyboard, mouse and controller, coming the other way
    if let Ok(back) = stream.try_clone() {
        let _ = std::thread::Builder::new().name("puppet input".into()).spawn(move || crate::input::receive(back));
    }
    let result = frames(&mut stream, &codec, &egl, surface, &gl, &renderer, width, height);
    drop(renderer);
    egl.destroy_surface(surface);
    let _ = codec.stop();
    result
}

#[allow(clippy::too_many_arguments)]
fn frames(
    stream: &mut TcpStream,
    codec: &MediaCodec,
    egl: &Egl,
    surface: crate::gles::Surface,
    gl: &glow::Context,
    renderer: &Renderer,
    width: i32,
    height: i32,
) -> Result<(), String> {
    let start = Instant::now();
    let frame_time = Duration::from_secs_f64(1.0 / FPS as f64);
    let mut next = Instant::now();
    let mut config: Vec<u8> = Vec::new();
    let mut packet = Vec::new();
    let (mut sent, mut bytes, mut since) = (0u32, 0usize, Instant::now());
    loop {
        renderer.draw(gl, start.elapsed().as_secs_f32());
        renderer.output(gl, (0, 0, width, height * 2), false);
        egl.swap(surface)?;

        // What the encoder has ready (a short wait for this frame's)
        let mut wait = Duration::from_millis(8);
        loop {
            match codec.dequeue_output_buffer(wait).map_err(|e| format!("encoder: {e:?}"))? {
                DequeuedOutputBufferInfoResult::Buffer(buf) => {
                    let info = buf.info();
                    let (flags, pts) = (info.flags(), info.presentation_time_us());
                    let data = buf.buffer();
                    if flags & FLAG_CODEC_CONFIG != 0 {
                        // SPS and PPS: sent again before each key frame
                        config = data.to_vec();
                    } else if !data.is_empty() {
                        packet.clear();
                        if flags & FLAG_KEY_FRAME != 0 {
                            packet.extend_from_slice(&config);
                        }
                        packet.extend_from_slice(data);
                        // When drawn, on the wall clock (the timestamp is
                        // the monotonic clock's at the swap)
                        let drawn = wall_us() - (monotonic_us() - pts);
                        let mut head = [0u8; 12];
                        head[..4].copy_from_slice(&(packet.len() as u32).to_le_bytes());
                        head[4..].copy_from_slice(&(drawn.max(0) as u64).to_le_bytes());
                        stream.write_all(&head).map_err(|e| e.to_string())?;
                        stream.write_all(&packet).map_err(|e| e.to_string())?;
                        sent += 1;
                        bytes += packet.len();
                    }
                    codec.release_output_buffer(buf, false).map_err(|e| format!("encoder: {e:?}"))?;
                    wait = Duration::ZERO;
                }
                DequeuedOutputBufferInfoResult::TryAgainLater => break,
                _ => wait = Duration::ZERO,
            }
        }

        if since.elapsed() >= Duration::from_secs(10) {
            let secs = since.elapsed().as_secs_f64();
            log::info!("{:.0} fps, {:.1} Mbit/s", sent as f64 / secs, bytes as f64 * 8.0 / secs / 1e6);
            (sent, bytes, since) = (0, 0, Instant::now());
        }
        next += frame_time;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
}
