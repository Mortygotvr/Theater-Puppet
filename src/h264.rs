//! An H.264 decoder: FFmpeg's, from the DLLs OBS ships beside obs64.exe
//! (avcodec-NN.dll, avutil-NN.dll), found at run time like libobs's
//! functions. Nothing extra shipped, no import libraries.
//!
//! Only FFmpeg's functions are used, and three structure fields that have
//! stayed in place for over ten years: AVPacket's data (after buf, pts,
//! dts) and AVFrame's data[8], linesize[8], width, height and format.

use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

type P = *mut c_void;

/// AV_CODEC_ID_H264
const CODEC_H264: c_int = 27;
/// AVERROR(EAGAIN): the decoder wants more input
const EAGAIN: c_int = -11;
/// AV_PIX_FMT_YUV420P, and its full-range twin AV_PIX_FMT_YUVJ420P
const YUV420P: c_int = 0;
const YUVJ420P: c_int = 12;

/// AVPacket: data after buf (8), pts (8), dts (8)
const PACKET_DATA: usize = 24;
/// AVFrame: data[8] (64), linesize[8] (32), extended_data (8), width, height, nb_samples, format
const FRAME_LINESIZE: usize = 64;
const FRAME_WIDTH: usize = 104;
const FRAME_HEIGHT: usize = 108;
const FRAME_FORMAT: usize = 116;

struct Av {
    find_decoder: unsafe extern "C" fn(c_int) -> P,
    alloc_context3: unsafe extern "C" fn(P) -> P,
    open2: unsafe extern "C" fn(P, P, *mut P) -> c_int,
    free_context: unsafe extern "C" fn(*mut P),
    send_packet: unsafe extern "C" fn(P, P) -> c_int,
    receive_frame: unsafe extern "C" fn(P, P) -> c_int,
    packet_alloc: unsafe extern "C" fn() -> P,
    packet_free: unsafe extern "C" fn(*mut P),
    new_packet: unsafe extern "C" fn(P, c_int) -> c_int,
    packet_unref: unsafe extern "C" fn(P),
    frame_alloc: unsafe extern "C" fn() -> P,
    frame_free: unsafe extern "C" fn(*mut P),
    opt_set: unsafe extern "C" fn(P, *const c_char, *const c_char, c_int) -> c_int,
}
unsafe impl Send for Av {}
unsafe impl Sync for Av {}

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> P;
    fn GetProcAddress(module: P, name: *const c_char) -> P;
}

/// The newest of `prefix`-NN.dll that loads (OBS's own folder is searched first)
#[cfg(target_os = "windows")]
fn library(prefix: &str, versions: std::ops::RangeInclusive<u32>) -> Option<P> {
    versions.rev().find_map(|v| {
        let name: Vec<u16> = format!("{prefix}-{v}.dll").encode_utf16().chain(Some(0)).collect();
        let m = unsafe { LoadLibraryW(name.as_ptr()) };
        (!m.is_null()).then_some(m)
    })
}

#[cfg(target_os = "windows")]
fn load() -> Result<Av, String> {
    let codec = library("avcodec", 58..=70).ok_or("OBS's avcodec DLL wasn't found")?;
    let util = library("avutil", 56..=66).ok_or("OBS's avutil DLL wasn't found")?;
    fn f<T>(module: P, name: &str) -> Result<T, String> {
        let c = std::ffi::CString::new(name).unwrap();
        let p = unsafe { GetProcAddress(module, c.as_ptr()) };
        if p.is_null() {
            return Err(format!("FFmpeg has no {name}"));
        }
        // SAFETY: T is the function pointer type of the export `name`
        Ok(unsafe { std::mem::transmute_copy(&p) })
    }
    Ok(Av {
        find_decoder: f(codec, "avcodec_find_decoder")?,
        alloc_context3: f(codec, "avcodec_alloc_context3")?,
        open2: f(codec, "avcodec_open2")?,
        free_context: f(codec, "avcodec_free_context")?,
        send_packet: f(codec, "avcodec_send_packet")?,
        receive_frame: f(codec, "avcodec_receive_frame")?,
        packet_alloc: f(codec, "av_packet_alloc")?,
        packet_free: f(codec, "av_packet_free")?,
        new_packet: f(codec, "av_new_packet")?,
        packet_unref: f(codec, "av_packet_unref")?,
        frame_alloc: f(util, "av_frame_alloc")?,
        frame_free: f(util, "av_frame_free")?,
        opt_set: f(util, "av_opt_set")?,
    })
}

#[cfg(not(target_os = "windows"))]
fn load() -> Result<Av, String> {
    Err("the H.264 decoder is only looked for on Windows".into())
}

fn av() -> Result<&'static Av, String> {
    static AV: OnceLock<Result<Av, String>> = OnceLock::new();
    AV.get_or_init(load).as_ref().map_err(|e| e.clone())
}

/// A decoded picture: its Y, U and V planes (U and V at half size), each
/// with its row length in bytes
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// YUVJ420P: the stream said full range
    pub full_range: bool,
    pub planes: [Vec<u8>; 3],
    pub strides: [u32; 3],
}

pub struct Decoder {
    ctx: P,
    packet: P,
    frame: P,
}

// Used by one thread at a time (the phone source's receiving thread)
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        let av = av()?;
        unsafe {
            let codec = (av.find_decoder)(CODEC_H264);
            if codec.is_null() {
                return Err("FFmpeg has no H.264 decoder".into());
            }
            let mut ctx = (av.alloc_context3)(codec);
            if ctx.is_null() {
                return Err("FFmpeg couldn't make a decoder".into());
            }
            // Each frame out as soon as it's in: no frame threads (they hold
            // frames back), slices decoded in parallel when the stream has them
            (av.opt_set)(ctx, c"flags".as_ptr(), c"+low_delay".as_ptr(), 0);
            (av.opt_set)(ctx, c"thread_type".as_ptr(), c"slice".as_ptr(), 0);
            (av.opt_set)(ctx, c"threads".as_ptr(), c"auto".as_ptr(), 0);
            if (av.open2)(ctx, codec, std::ptr::null_mut()) < 0 {
                (av.free_context)(&mut ctx);
                return Err("FFmpeg couldn't open its H.264 decoder".into());
            }
            Ok(Decoder { ctx, packet: (av.packet_alloc)(), frame: (av.frame_alloc)() })
        }
    }

    /// One frame's data (Annex B: start codes, SPS and PPS with key frames):
    /// its picture, None while the decoder waits for more
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Frame>, String> {
        let av = av()?;
        unsafe {
            if (av.new_packet)(self.packet, data.len() as c_int) < 0 {
                return Err("out of memory".into());
            }
            let dst = *((self.packet as *mut u8).add(PACKET_DATA) as *mut *mut u8);
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            let sent = (av.send_packet)(self.ctx, self.packet);
            (av.packet_unref)(self.packet);
            if sent < 0 && sent != EAGAIN {
                return Err(format!("the video couldn't be decoded (FFmpeg error {sent})"));
            }
            let mut out = None;
            while (av.receive_frame)(self.ctx, self.frame) >= 0 {
                out = Some(self.read_frame()?);
            }
            Ok(out)
        }
    }

    unsafe fn read_frame(&self) -> Result<Frame, String> {
        let f = self.frame as *const u8;
        unsafe {
            let at = |offset: usize| *(f.add(offset) as *const c_int);
            let (width, height, format) = (at(FRAME_WIDTH), at(FRAME_HEIGHT), at(FRAME_FORMAT));
            if format != YUV420P && format != YUVJ420P {
                return Err(format!("the video's pixel format ({format}) isn't 4:2:0"));
            }
            let data = f as *const *const u8;
            let mut planes: [Vec<u8>; 3] = Default::default();
            let mut strides = [0u32; 3];
            for i in 0..3 {
                let stride = at(FRAME_LINESIZE + 4 * i);
                if stride <= 0 {
                    return Err("the decoder gave an upside-down picture".into());
                }
                let rows = if i == 0 { height } else { (height + 1) / 2 };
                planes[i] = std::slice::from_raw_parts(*data.add(i), (stride * rows) as usize).to_vec();
                strides[i] = stride as u32;
            }
            Ok(Frame { width: width as u32, height: height as u32, full_range: format == YUVJ420P, planes, strides })
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        if let Ok(av) = av() {
            unsafe {
                (av.frame_free)(&mut self.frame);
                (av.packet_free)(&mut self.packet);
                (av.free_context)(&mut self.ctx);
            }
        }
    }
}
