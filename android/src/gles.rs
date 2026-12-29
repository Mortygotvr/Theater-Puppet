//! EGL and OpenGL ES 3: a context, surfaces on Android windows (the screen,
//! the video encoder's input), and the drawing both share: the picture
//! drawn into a texture, then put out either as the preview or as the
//! stream's stacked frame (colour on top, its transparency below as grey).

use std::ffi::{CString, c_char, c_void};

use glow::HasContext;

/// EGL's handles (display, config, context, surface)
type Handle = *mut c_void;
pub type Surface = Handle;
type Int = i32;

const NONE: Int = 0x3038;
const RED_SIZE: Int = 0x3024;
const GREEN_SIZE: Int = 0x3023;
const BLUE_SIZE: Int = 0x3022;
const ALPHA_SIZE: Int = 0x3021;
const RENDERABLE_TYPE: Int = 0x3040;
const SURFACE_TYPE: Int = 0x3033;
const WINDOW_BIT: Int = 0x0004;
const OPENGL_ES3_BIT: Int = 0x0040;
const CONTEXT_CLIENT_VERSION: Int = 0x3098;
/// EGL_RECORDABLE_ANDROID: a config the video encoder's surface accepts
const RECORDABLE_ANDROID: Int = 0x3142;

// Android's libEGL.so (in every NDK and on every phone)
#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(display: *mut c_void) -> Handle;
    fn eglInitialize(display: Handle, major: *mut Int, minor: *mut Int) -> u32;
    fn eglChooseConfig(display: Handle, attribs: *const Int, configs: *mut Handle, size: Int, count: *mut Int) -> u32;
    fn eglCreateContext(display: Handle, config: Handle, share: Handle, attribs: *const Int) -> Handle;
    fn eglCreateWindowSurface(display: Handle, config: Handle, window: *mut c_void, attribs: *const Int) -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglDestroyContext(display: Handle, context: Handle) -> u32;
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
    fn eglGetError() -> Int;
}

fn error(what: &str) -> String {
    format!("{what} (EGL error 0x{:X})", unsafe { eglGetError() })
}

pub struct Egl {
    display: Handle,
    config: Handle,
    context: Handle,
}

// Its handles are used by the thread that made it
unsafe impl Send for Egl {}

impl Egl {
    /// A GLES 3 context; `recordable`: for the video encoder's surface
    pub fn new(recordable: bool) -> Result<Egl, String> {
        unsafe {
            let display = eglGetDisplay(std::ptr::null_mut());
            if display.is_null() || eglInitialize(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return Err(error("no EGL display"));
            }
            let mut attribs = vec![
                RED_SIZE, 8, GREEN_SIZE, 8, BLUE_SIZE, 8, ALPHA_SIZE, 8,
                RENDERABLE_TYPE, OPENGL_ES3_BIT, SURFACE_TYPE, WINDOW_BIT,
            ];
            if recordable {
                attribs.extend([RECORDABLE_ANDROID, 1]);
            }
            attribs.push(NONE);
            let mut config = std::ptr::null_mut();
            let mut count = 0;
            if eglChooseConfig(display, attribs.as_ptr(), &mut config, 1, &mut count) == 0 || count < 1 {
                return Err(error("no EGL config for GLES 3"));
            }
            let context = eglCreateContext(display, config, std::ptr::null_mut(), [CONTEXT_CLIENT_VERSION, 3, NONE].as_ptr());
            if context.is_null() {
                return Err(error("no GLES 3 context"));
            }
            Ok(Egl { display, config, context })
        }
    }

    /// A surface on an Android window (ANativeWindow*)
    pub fn surface(&self, window: *mut c_void) -> Result<Surface, String> {
        let s = unsafe { eglCreateWindowSurface(self.display, self.config, window, [NONE].as_ptr()) };
        if s.is_null() { Err(error("no EGL surface")) } else { Ok(s) }
    }

    pub fn make_current(&self, surface: Surface) -> Result<(), String> {
        if unsafe { eglMakeCurrent(self.display, surface, surface, self.context) } == 0 {
            return Err(error("EGL make current"));
        }
        Ok(())
    }

    /// GL's functions, once a surface is current
    pub fn gl(&self) -> glow::Context {
        unsafe {
            glow::Context::from_loader_function(|name| {
                let name = CString::new(name).unwrap();
                eglGetProcAddress(name.as_ptr())
            })
        }
    }

    pub fn swap(&self, surface: Surface) -> Result<(), String> {
        if unsafe { eglSwapBuffers(self.display, surface) } == 0 {
            return Err(error("EGL swap"));
        }
        Ok(())
    }

    pub fn destroy_surface(&self, surface: Surface) {
        unsafe {
            eglMakeCurrent(self.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            eglDestroySurface(self.display, surface);
        }
    }
}

impl Drop for Egl {
    fn drop(&mut self) {
        unsafe {
            eglMakeCurrent(self.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            eglDestroyContext(self.display, self.context);
        }
    }
}

const VERTEX: &str = r#"#version 300 es
out vec2 uv;
void main() {
    // One triangle over the whole target
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

/// The test picture (until the avatar is drawn here): a soft ball going
/// round, a half see-through bar with a moving gap, a small square.
/// Premultiplied, transparent around them.
const SCENE: &str = r#"#version 300 es
precision highp float;
in vec2 uv;
uniform float t;
uniform vec2 size;
out vec4 color;
vec3 hue(float h) { return clamp(abs(mod(h * 6.0 + vec3(0.0, 4.0, 2.0), 6.0) - 3.0) - 1.0, 0.0, 1.0); }
void main() {
    vec2 px = vec2(uv.x, 1.0 - uv.y) * size;
    vec4 c = vec4(0.0);
    vec2 centre = vec2(size.x * (0.5 + 0.35 * sin(t * 0.8)), size.y * (0.5 + 0.2 * cos(t * 1.3)));
    float radius = size.y * 0.3;
    float d = length(px - centre);
    float a = clamp((radius - d) / 3.0, 0.0, 1.0);
    c = vec4(hue(fract(t * 0.1)) * (0.55 + 0.45 * (1.0 - d / radius)) * a, a);
    bool gap = abs(px.x / size.x - fract(t * 0.25)) < 0.05;
    if (px.y > size.y * 0.85 && px.y < size.y * 0.92 && !gap) c = c * 0.5 + vec4(0.5);
    vec2 sq = vec2(size.x * (0.1 + 0.05 * cos(t * 4.0)), size.y * (0.15 + 0.08 * sin(t * 4.0)));
    if (abs(px.x - sq.x) < 20.0 && abs(px.y - sq.y) < 20.0) c = vec4(1.0);
    color = c;
}
"#;

/// The picture put out. mode 0: the stream's frame (colour on the top
/// half, its alpha as grey on the bottom); mode 1: the preview (over a
/// chequerboard, so transparency shows)
const OUTPUT: &str = r#"#version 300 es
precision highp float;
in vec2 uv;
uniform sampler2D picture;
uniform int mode;
out vec4 color;
void main() {
    if (mode == 0) {
        if (uv.y >= 0.5) {
            color = vec4(texture(picture, vec2(uv.x, (uv.y - 0.5) * 2.0)).rgb, 1.0);
        } else {
            color = vec4(vec3(texture(picture, vec2(uv.x, uv.y * 2.0)).a), 1.0);
        }
    } else {
        vec4 p = texture(picture, uv);
        vec2 cell = floor(gl_FragCoord.xy / 24.0);
        float check = mod(cell.x + cell.y, 2.0) < 1.0 ? 0.22 : 0.30;
        color = vec4(p.rgb + vec3(check) * (1.0 - p.a), 1.0);
    }
}
"#;

/// The drawing in one GL context
pub struct Renderer {
    scene: glow::Program,
    output: glow::Program,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
}

unsafe fn program(gl: &glow::Context, fragment: &str) -> Result<glow::Program, String> {
    unsafe {
        let p = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, fragment)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, src);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(format!("shader: {}", gl.get_shader_info_log(s)));
            }
            gl.attach_shader(p, s);
        }
        gl.link_program(p);
        if !gl.get_program_link_status(p) {
            return Err(format!("shader link: {}", gl.get_program_info_log(p)));
        }
        Ok(p)
    }
}

impl Renderer {
    /// For pictures of `width` × `height` (the colour's size)
    pub fn new(gl: &glow::Context, width: i32, height: i32) -> Result<Renderer, String> {
        unsafe {
            let scene = program(gl, SCENE)?;
            let output = program(gl, OUTPUT)?;
            let vao = gl.create_vertex_array()?;
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err("the picture's framebuffer isn't complete".into());
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            Ok(Renderer { scene, output, vao, fbo, texture, size: (width, height) })
        }
    }

    /// The picture at time `t` (seconds), into the texture
    pub fn draw(&self, gl: &glow::Context, t: f32) {
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.viewport(0, 0, self.size.0, self.size.1);
            gl.disable(glow::BLEND);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.use_program(Some(self.scene));
            gl.uniform_1_f32(gl.get_uniform_location(self.scene, "t").as_ref(), t);
            gl.uniform_2_f32(gl.get_uniform_location(self.scene, "size").as_ref(), self.size.0 as f32, self.size.1 as f32);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }

    /// Onto the current surface's (x, y, w, h): the stream's stacked frame,
    /// or the preview
    pub fn output(&self, gl: &glow::Context, viewport: (i32, i32, i32, i32), preview: bool) {
        unsafe {
            gl.viewport(viewport.0, viewport.1, viewport.2, viewport.3);
            gl.use_program(Some(self.output));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.uniform_1_i32(gl.get_uniform_location(self.output, "picture").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(self.output, "mode").as_ref(), preview as i32);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}
