//! Puppet Phone Test Sender: does what the phone's app will do, on this
//! computer. Listens on 127.0.0.1:PORT (OBS's "Puppet from Phone" source
//! connects), draws a moving test picture with transparency, encodes it
//! and sends it in the phone's stream format (Puppet's src/phone.rs).
//!
//! Usage: puppet-phone-test-sender [port] [width]x[height] [fps]
//! (defaults: 28140 1280x720 30)
//!
//! Close the "Through the USB cable" setting's adb first, or a phone's
//! adb forward, if one holds the same port.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openh264::OpenH264API;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, QpRange, RateControlMode, UsageType};
use openh264::formats::YUVBuffer;

// The stream's header (as src/phone.rs reads it): magic, version, BT.709,
// limited range, colour on top with its transparency below
const HEADER: [u8; 8] = [b'T', b'P', b'P', b'H', 1, 1, 0, 0];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(28140);
    let (w, h) = args
        .get(2)
        .and_then(|a| a.split_once('x'))
        .and_then(|(w, h)| Some((w.parse::<usize>().ok()?, h.parse::<usize>().ok()?)))
        .unwrap_or((1280, 720));
    let fps: f32 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(30.0);
    // Even sizes (4:2:0), the colour's height too (the halves split on a chroma row)
    let (w, h) = (w & !1, h & !1);

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Port {port} is taken ({e}). Is adb forwarding it? Try: adb forward --remove tcp:{port}");
            std::process::exit(1);
        }
    };
    println!("Puppet Phone Test Sender: {w}x{h} at {fps} fps on 127.0.0.1:{port}");
    println!("In OBS: add \"Puppet from Phone\", same port. Ctrl+C to stop.");
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        println!("OBS connected");
        match send(stream, w, h, fps) {
            Ok(()) => {}
            Err(e) => println!("OBS went: {e}"),
        }
    }
}

fn send(mut stream: TcpStream, w: usize, h: usize, fps: f32) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    // A fresh encoder per connection: its first frame is a key frame with
    // SPS and PPS, which the decoder needs first
    let config = EncoderConfig::new()
        .usage_type(UsageType::CameraVideoRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .bitrate(BitRate::from_bps(8_000_000))
        .max_frame_rate(FrameRate::from_hz(fps))
        .intra_frame_period(IntraFramePeriod::from_num_frames((fps * 2.0) as u32))
        // Never coarser than this (left alone, it drops to blotches on smooth colour)
        .qp(QpRange::new(10, 28))
        .skip_frames(false);
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config).map_err(std::io::Error::other)?;
    stream.write_all(&HEADER)?;
    // OBS's keyboard, mouse and controller, coming back (printed when they change)
    if let Ok(back) = stream.try_clone() {
        std::thread::spawn(move || print_input(back));
    }

    let frame_time = Duration::from_secs_f32(1.0 / fps);
    let start = Instant::now();
    let mut next = start;
    let mut n = 0u64;
    let (mut encode_total, mut bytes_total, mut since) = (Duration::ZERO, 0usize, Instant::now());
    loop {
        let t = start.elapsed().as_secs_f32();
        let yuv = draw(w, h, t);
        // Once drawn (the phone draws on its GPU: this CPU test picture's
        // drawing time isn't counted)
        let drawn_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros() as u64;
        let e = Instant::now();
        let data = encoder.encode(&yuv).map_err(std::io::Error::other)?.to_vec();
        encode_total += e.elapsed();
        if !data.is_empty() {
            let mut head = [0u8; 12];
            head[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
            head[4..].copy_from_slice(&drawn_at.to_le_bytes());
            stream.write_all(&head)?;
            stream.write_all(&data)?;
            bytes_total += data.len();
        }
        n += 1;
        if since.elapsed() >= Duration::from_secs(5) {
            let frames = (fps * since.elapsed().as_secs_f32()).max(1.0);
            println!(
                "{n} frames; {:.1} ms encoding, {:.1} Mbit/s",
                encode_total.as_secs_f64() * 1000.0 / frames as f64,
                bytes_total as f64 * 8.0 / since.elapsed().as_secs_f64() / 1e6
            );
            (encode_total, bytes_total, since) = (Duration::ZERO, 0, Instant::now());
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

/// The input messages (each one's length, u32 LE, then its JSON): a line
/// for each that differs from the one before
fn print_input(mut stream: TcpStream) {
    use std::io::Read;
    let mut last = Vec::new();
    loop {
        let mut len = [0u8; 4];
        if stream.read_exact(&mut len).is_err() {
            return;
        }
        let mut buf = vec![0u8; u32::from_le_bytes(len) as usize];
        if stream.read_exact(&mut buf).is_err() {
            return;
        }
        if buf != last {
            println!("input: {}", String::from_utf8_lossy(&buf));
            last = buf;
        }
    }
}

/// BT.709, limited range: (Y, U, V) of an RGB in 0..1
fn yuv709(r: f32, g: f32, b: f32) -> (u8, u8, u8) {
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let u = (b - y) / 1.8556;
    let v = (r - y) / 1.5748;
    let q = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    (q(16.0 + 219.0 * y), q(128.0 + 224.0 * u), q(128.0 + 224.0 * v))
}

fn hue(h: f32) -> (f32, f32, f32) {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        1.0 - (k.min(4.0 - k).clamp(0.0, 1.0))
    };
    (f(5.0), f(3.0), f(1.0))
}

/// The test picture at time `t`, premultiplied, as one 4:2:0 picture twice
/// as tall: its colour on top, its transparency below
fn draw(w: usize, h: usize, t: f32) -> YUVBuffer {
    // RGBA (premultiplied)
    let mut rgba = vec![[0f32; 4]; w * h];
    let (cx, cy) = (w as f32 * (0.5 + 0.35 * (t * 0.8).sin()), h as f32 * (0.5 + 0.2 * (t * 1.3).cos()));
    let radius = h as f32 * 0.3;
    let (r0, g0, b0) = hue((t * 0.1).fract());
    for y in 0..h {
        for x in 0..w {
            let p = &mut rgba[y * w + x];
            // A soft-edged ball, a ring of light at its rim
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let a = ((radius - d) / 3.0).clamp(0.0, 1.0);
            if a > 0.0 {
                let shade = 0.55 + 0.45 * (1.0 - d / radius);
                *p = [r0 * shade * a, g0 * shade * a, b0 * shade * a, a];
            }
            // A half-transparent white bar along the bottom, with a gap that moves
            let gap = (x as f32 / w as f32 - (t * 0.25).fract()).abs() < 0.05;
            if y > h * 85 / 100 && y < h * 92 / 100 && !gap {
                let a2 = 0.5;
                *p = [p[0] * (1.0 - a2) + a2, p[1] * (1.0 - a2) + a2, p[2] * (1.0 - a2) + a2, p[3] * (1.0 - a2) + a2];
            }
            // A small solid square going round: frame by frame movement
            let (sx, sy) = (w as f32 * (0.1 + 0.05 * (t * 4.0).cos()), h as f32 * (0.15 + 0.08 * (t * 4.0).sin()));
            if (x as f32 - sx).abs() < 20.0 && (y as f32 - sy).abs() < 20.0 {
                *p = [1.0, 1.0, 1.0, 1.0];
            }
        }
    }
    // Y for the colour (rows 0..h) and the transparency (h..2h); U and V
    // at half size, neutral below
    let total_h = h * 2;
    let (cw, ch) = (w / 2, total_h / 2);
    let mut out = vec![0u8; w * total_h + 2 * cw * ch];
    let (ys, uv) = out.split_at_mut(w * total_h);
    let (us, vs) = uv.split_at_mut(cw * ch);
    for y in 0..h {
        for x in 0..w {
            let p = rgba[y * w + x];
            ys[y * w + x] = yuv709(p[0], p[1], p[2]).0;
            ys[(h + y) * w + x] = (16.0 + 219.0 * p[3]).round() as u8;
        }
    }
    for y in 0..h / 2 {
        for x in 0..cw {
            let mut c = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = rgba[(y * 2 + dy) * w + x * 2 + dx];
                for i in 0..3 {
                    c[i] += p[i] * 0.25;
                }
            }
            let (_, u, v) = yuv709(c[0], c[1], c[2]);
            us[y * cw + x] = u;
            vs[y * cw + x] = v;
            us[(h / 2 + y) * cw + x] = 128;
            vs[(h / 2 + y) * cw + x] = 128;
        }
    }
    YUVBuffer::from_vec(out, w, total_h)
}
