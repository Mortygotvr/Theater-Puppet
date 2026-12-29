//! Theater Puppet for Android, standalone: the phone draws the picture and
//! sends it to OBS over its USB cable (stream.rs); the screen shows what's
//! sent (the preview, here).
//!
//! This first step draws a test picture (gles.rs's SCENE); the avatar
//! comes next, in its place.

mod gles;
mod input;
mod stream;

use std::time::{Duration, Instant};

use android_activity::{AndroidApp, MainEvent, PollEvent, WindowManagerFlags};

use gles::{Egl, Renderer};

/// The preview's drawing, while the app has a window
struct Preview {
    egl: Egl,
    surface: crate::gles::Surface,
    gl: glow::Context,
    renderer: Renderer,
}

impl Preview {
    fn new(app: &AndroidApp) -> Result<Preview, String> {
        let window = app.native_window().ok_or("no window")?;
        let egl = Egl::new(false)?;
        let surface = egl.surface(window.ptr().as_ptr() as *mut _)?;
        egl.make_current(surface)?;
        let gl = egl.gl();
        let renderer = Renderer::new(&gl, 1280, 720)?;
        Ok(Preview { egl, surface, gl, renderer })
    }

    /// The picture, as large as fits, in the middle of the screen
    fn draw(&self, app: &AndroidApp, t: f32) -> Result<(), String> {
        let Some(window) = app.native_window() else { return Ok(()) };
        let (sw, sh) = (window.width(), window.height());
        let scale = (sw as f32 / 1280.0).min(sh as f32 / 720.0);
        let (w, h) = ((1280.0 * scale) as i32, (720.0 * scale) as i32);
        use glow::HasContext;
        unsafe {
            self.gl.viewport(0, 0, sw, sh);
            self.gl.clear_color(0.05, 0.05, 0.06, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.renderer.draw(&self.gl, t);
        self.renderer.output(&self.gl, ((sw - w) / 2, (sh - h) / 2, w, h), true);
        self.egl.swap(self.surface)
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.egl.destroy_surface(self.surface);
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("TheaterPuppet"));
    log::info!("Theater Puppet started");
    app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
    let _ = std::thread::Builder::new().name("puppet stream".into()).spawn(stream::run);

    let start = Instant::now();
    let mut preview: Option<Preview> = None;
    let mut quit = false;
    while !quit {
        app.poll_events(Some(Duration::from_millis(16)), |event| {
            if let PollEvent::Main(event) = event {
                match event {
                    MainEvent::InitWindow { .. } => {
                        preview = Preview::new(&app).map_err(|e| log::error!("preview: {e}")).ok();
                    }
                    MainEvent::TerminateWindow { .. } => preview = None,
                    MainEvent::Destroy => quit = true,
                    _ => {}
                }
            }
        });
        if let Some(p) = &preview {
            if let Err(e) = p.draw(&app, start.elapsed().as_secs_f32()) {
                log::error!("preview: {e}");
                preview = None;
            }
        }
    }
}
