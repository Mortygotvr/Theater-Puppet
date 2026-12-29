//! Picture planes: a redeem's pictures (PNG, JPG, or an animated GIF) on flat
//! quads in a Puppet source, placed from the avatar's feet as a prefab is.
//! One plane can stack several pictures (its layers), each turning at its own
//! speed: a summoning circle's ring turning one way, its letters the other.
//!
//! A plane can pop in, and at its end shrink away, dissolve, or go at once.
//! Bites can be taken out of its first picture at set times (seconds from
//! when it shows), each at a spot of the picture: food eaten in bites. With
//! "eat_down", what's above the bites still to come goes too (the rows eaten
//! from the top).
//!
//! "fit": the avatar's hip height the places and sizes were made for (metres):
//! on another avatar they grow or shrink with its hips, so a plane made for
//! an animation lands where that animation puts the hands or the mouth.
//! "head": where that avatar's Head bone stood at rest ([x, y, z]): the plane
//! then keeps its place from this avatar's Head bone rather than from its feet
//! (a circle at the chin stays at the chin on any body's proportions).
//!
//! Spawned through the `theater_puppet_command` procedure (remote.rs, action
//! "plane"); drawn with the prefabs (render.rs), always facing the light as
//! they are: their pictures show their own colours, unlit.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use glam::{Quat, Vec2, Vec3};
use serde_json::{Value, json};

use crate::model::{Alpha, Binding, Image, Material, Model, Node, Primitive};

/// Pictures are made this many pixels at most on their longer side
pub const MAX_SIDE: u32 = 512;
/// Seconds a plane takes to dissolve at its end ("fade")
pub const FADE: f32 = 0.3;
/// At most this many planes in one source (the oldest go first)
pub const MAX: usize = 16;

/// A picture: its frames (one for a still picture) and how long each shows
pub struct Frames {
    pub images: Vec<Image>,
    /// Seconds each frame shows
    pub delays: Vec<f32>,
    pub total: f32,
}

impl Frames {
    /// The frame showing `t` seconds in (looping)
    pub fn at(&self, t: f32) -> usize {
        if self.images.len() <= 1 || self.total <= 0.0 {
            return 0;
        }
        let mut t = t.rem_euclid(self.total);
        for (i, d) in self.delays.iter().enumerate() {
            if t < *d {
                return i;
            }
            t -= d;
        }
        self.images.len() - 1
    }

    pub fn width(&self) -> u32 {
        self.images.first().map_or(1, |i| i.width)
    }

    pub fn height(&self) -> u32 {
        self.images.first().map_or(1, |i| i.height)
    }
}

/// The pictures read so far (path, when it was written, its frames): read
/// again when the file changes
static PICTURES: Mutex<Vec<(PathBuf, Option<SystemTime>, Arc<Frames>)>> = Mutex::new(Vec::new());
const CACHED: usize = 16;

fn shrunk(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= MAX_SIDE {
        return img;
    }
    let k = MAX_SIDE as f32 / w.max(h) as f32;
    image::imageops::resize(&img, ((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1), image::imageops::FilterType::Triangle)
}

fn to_image(img: image::RgbaImage) -> Image {
    let img = shrunk(img);
    Image { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// The picture at `path` (its frames, a GIF's every one), read once (again when the file changes)
pub fn picture(path: &Path) -> Result<Arc<Frames>, String> {
    let written = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut cache = PICTURES.lock().unwrap();
    if let Some(i) = cache.iter().position(|(p, w, _)| p == path && *w == written) {
        let hit = cache.remove(i);
        let f = hit.2.clone();
        cache.push(hit);
        return Ok(f);
    }
    let frames = Arc::new(read_picture(path).map_err(|e| format!("{}: {e}", path.display()))?);
    cache.retain(|(p, _, _)| p != path);
    cache.push((path.to_path_buf(), written, frames.clone()));
    while cache.len() > CACHED {
        cache.remove(0);
    }
    Ok(frames)
}

fn read_picture(path: &Path) -> Result<Frames, String> {
    let is_gif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if is_gif {
        use image::AnimationDecoder;
        let file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?);
        let decoder = image::codecs::gif::GifDecoder::new(file).map_err(|e| e.to_string())?;
        let frames = decoder.into_frames().collect_frames().map_err(|e| e.to_string())?;
        if frames.is_empty() {
            return Err("no frames".into());
        }
        let mut images = Vec::new();
        let mut delays = Vec::new();
        for f in frames {
            let (n, d) = f.delay().numer_denom_ms();
            // (0: "as fast as it can", browsers show it at 10 a second)
            let s = if n == 0 { 0.1 } else { n as f32 / d.max(1) as f32 / 1000.0 };
            delays.push(if s < 0.02 { 0.1 } else { s });
            images.push(to_image(f.into_buffer()));
        }
        let total = delays.iter().sum();
        return Ok(Frames { images, delays, total });
    }
    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    Ok(Frames { images: vec![to_image(img)], delays: vec![1.0], total: 0.0 })
}

/// One picture of a plane
pub struct Layer {
    pub frames: Arc<Frames>,
    /// Its size (metres, before `fit`)
    pub size: Vec2,
    /// Where its middle is on the plane (metres: right, up) and how far in
    /// front of the plane (toward its face)
    pub offset: Vec2,
    pub depth: f32,
    /// Turning, degrees a second, clockwise as seen
    pub spin: f32,
}

/// A bite out of the first picture
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bite {
    /// Seconds after the plane shows
    pub at: f32,
    /// Its middle on the picture (0–1, from the top left)
    pub u: f32,
    pub v: f32,
    /// How wide (its half width, as a share of the picture's width)
    pub r: f32,
}

/// How a plane goes at its end
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Dissolves (FADE seconds)
    Fade,
    /// Grows a little, then shrinks to nothing over this many seconds
    Shrink(f32),
    /// Gone at once
    Cut,
}

/// What a redeem asks for
pub struct Spawn {
    pub name: String,
    pub layers: Vec<Layer>,
    /// Its middle, from the avatar's feet (metres: its right as seen, up, toward the camera)
    pub position: Vec3,
    /// How far its top leans away from the camera (degrees: 0 faces the
    /// camera, 90 lies flat face up)
    pub tilt: f32,
    pub scale: f32,
    /// Seconds it shows before it ends
    pub hold: f32,
    /// Seconds it takes to pop in (0: there at once)
    pub pop: f32,
    pub end: End,
    pub bites: Vec<Bite>,
    pub eat_down: bool,
    /// The avatar hip height it was made for (0: as it is)
    pub fit: f32,
    /// The Head bone's rest place on the avatar it was made for: placed from
    /// the Head bone instead of the feet
    pub head: Option<Vec3>,
}

fn num(args: &Value, k: &str, d: f32) -> f32 {
    args.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(d)
}

fn pair(v: Option<&Value>, d: Vec2) -> Vec2 {
    match v.and_then(|v| v.as_array()) {
        Some(a) => Vec2::new(a.first().and_then(|x| x.as_f64()).map_or(d.x, |x| x as f32), a.get(1).and_then(|x| x.as_f64()).map_or(d.y, |x| x as f32)),
        None => d,
    }
}

impl Spawn {
    /// From the procedure's arguments: {picture | layers: [{picture, size, offset, depth, spin}],
    /// size (metres wide, or [w, h]), position [x, y, z], tilt, scale, hold, pop,
    /// end ("fade", "shrink", "cut"), shrink (seconds), bites: [{at, u, v, r}], eat_down, fit, head [x, y, z], name}
    pub fn from_args(args: &Value) -> Result<Spawn, String> {
        let text = |v: &Value, k: &str| v.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let size_of = |v: &Value, frames: &Frames, d: f32| -> Vec2 {
            let aspect = frames.height() as f32 / frames.width().max(1) as f32;
            match v.get("size") {
                Some(Value::Array(_)) => pair(v.get("size"), Vec2::new(d, d * aspect)),
                _ => {
                    let w = num(v, "size", d);
                    Vec2::new(w, w * aspect)
                }
            }
        };
        let base = num(args, "size", 0.3);
        let mut layers = Vec::new();
        let list: Vec<Value> = match args.get("layers").and_then(|l| l.as_array()) {
            Some(l) => l.clone(),
            None => vec![json!({ "picture": text(args, "picture"), "spin": num(args, "spin", 0.0) })],
        };
        for l in &list {
            let path = text(l, "picture");
            if path.is_empty() {
                return Err("no picture given".into());
            }
            let frames = picture(Path::new(&path))?;
            layers.push(Layer {
                size: if l.get("size").is_some() { size_of(l, &frames, base) } else { size_of(args, &frames, base) },
                offset: pair(l.get("offset"), Vec2::ZERO),
                depth: num(l, "depth", 0.0),
                spin: num(l, "spin", 0.0),
                frames,
            });
        }
        let position = match args.get("position").and_then(|v| v.as_array()) {
            Some(a) => Vec3::from_array(std::array::from_fn(|i| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32)),
            None => Vec3::new(num(args, "x", 0.0), num(args, "y", 1.0), num(args, "z", 0.3)),
        };
        let end = match text(args, "end").to_ascii_lowercase().as_str() {
            "shrink" => End::Shrink(num(args, "shrink", 0.45).clamp(0.05, 10.0)),
            "cut" | "none" => End::Cut,
            _ => End::Fade,
        };
        let bites = args
            .get("bites")
            .and_then(|b| b.as_array())
            .map(|a| a.iter().map(|b| Bite { at: num(b, "at", 0.0), u: num(b, "u", 0.5), v: num(b, "v", 0.5), r: num(b, "r", 0.2).clamp(0.0, 2.0) }).collect::<Vec<_>>())
            .unwrap_or_default();
        Ok(Spawn {
            name: text(args, "name"),
            layers,
            position,
            tilt: num(args, "tilt", 0.0),
            scale: num(args, "scale", 1.0).clamp(0.01, 100.0),
            hold: num(args, "hold", 3.0).clamp(0.0, 600.0),
            pop: num(args, "pop", 0.0).clamp(0.0, 10.0),
            end,
            bites,
            eat_down: args.get("eat_down").and_then(|v| v.as_bool()).unwrap_or(false),
            fit: num(args, "fit", 0.0).max(0.0),
            head: args.get("head").and_then(|v| v.as_array()).filter(|a| a.len() == 3).map(|a| Vec3::from_array(std::array::from_fn(|i| a[i].as_f64().unwrap_or(0.0) as f32))),
        })
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A plane on screen
pub struct Plane {
    pub id: u64,
    pub name: String,
    /// Its look now (each layer's frame, the bites taken): the render uploads
    /// a new one's textures when it changes
    pub key: String,
    pub model: Arc<Model>,
    pub points: Vec<Vec<[f32; 4]>>,
    pub normals: Vec<Vec<[f32; 4]>>,
    /// How much shows (1, down to 0 while it dissolves)
    pub fade: f32,
    pub dirty: bool,
    spawn: Spawn,
    time: f32,
    /// What the model shows: each layer's frame, how many bites are taken
    look: (Vec<usize>, usize),
    /// The first picture's bitten frames (made when a bite is taken), by frame
    bitten: Vec<Option<Image>>,
    /// How much of each pixel of the first picture is left (1 whole, 0 eaten)
    mask: Vec<f32>,
}

impl Plane {
    /// `spawn` ready to show, and what Scene needs: its id, how long it lasts
    pub fn new(spawn: Spawn) -> Result<(Plane, Value), String> {
        if spawn.layers.is_empty() {
            return Err("no picture given".into());
        }
        let end = spawn.hold
            + match spawn.end {
                End::Fade => FADE,
                End::Shrink(s) => s,
                End::Cut => 0.0,
            };
        let first = &spawn.layers[0].frames;
        let mut p = Plane {
            id: crate::prefab::next_id(),
            name: spawn.name.clone(),
            key: String::new(),
            model: Arc::new(Model::empty()),
            points: Vec::new(),
            normals: Vec::new(),
            fade: 1.0,
            dirty: false,
            time: 0.0,
            look: (Vec::new(), usize::MAX),
            bitten: vec![None; first.images.len()],
            mask: vec![1.0; (first.width() * first.height()) as usize],
            spawn,
        };
        p.pose_now(0.0, None);
        let plan = json!({ "id": p.id, "gone_after": end });
        Ok((p, plan))
    }

    /// Seconds from when it shows to when it's gone
    pub fn lasts(&self) -> f32 {
        self.spawn.hold
            + match self.spawn.end {
                End::Fade => FADE,
                End::Shrink(s) => s,
                End::Cut => 0.0,
            }
    }

    /// `dt` seconds on; false once it's gone
    pub fn step(&mut self, dt: f32) -> bool {
        self.time += dt;
        if self.spawn.end == End::Fade && self.time >= self.spawn.hold {
            self.fade = (1.0 - (self.time - self.spawn.hold) / FADE).max(0.0);
        }
        self.time < self.lasts()
    }

    /// How big it is now (popping in, shrinking away)
    fn grown(&self) -> f32 {
        let t = self.time;
        let mut k = 1.0;
        if self.spawn.pop > 0.0 && t < self.spawn.pop {
            // up to a little over its size, then back
            let x = t / self.spawn.pop;
            k = if x < 0.55 { 1.15 * smooth(x / 0.55) } else { 1.15 - 0.15 * smooth((x - 0.55) / 0.45) };
        }
        if let End::Shrink(s) = self.spawn.end {
            let left = 1.0 - smooth((t - self.spawn.hold) / s);
            k *= left * left * (1.0 + 0.15 * (std::f32::consts::PI * (1.0 - left)).sin());
        }
        k.max(0.0)
    }

    /// The bites taken by now
    fn bites_taken(&self) -> usize {
        self.spawn.bites.iter().filter(|b| b.at <= self.time).count()
    }

    /// Takes bites up to `count` out of the mask (each bite the shape of a
    /// mouthful: an oval with tooth marks round its edge, soft by a pixel)
    fn take_bites(&mut self, from: usize, count: usize) {
        let (w, h) = (self.spawn.layers[0].frames.width() as f32, self.spawn.layers[0].frames.height() as f32);
        for i in from..count {
            let b = self.spawn.bites[i];
            let (cx, cy, r) = (b.u * w, b.v * h, b.r * w);
            let mut circles = vec![(cx, cy, r * 1.05)];
            for k in 0..7 {
                let a = std::f32::consts::TAU * k as f32 / 7.0 + i as f32;
                circles.push((cx + r * 1.15 * a.cos(), cy + r * 0.95 * a.sin(), r * 0.32));
            }
            let (x0, x1) = (((cx - r * 1.6).floor().max(0.0)) as usize, ((cx + r * 1.6).ceil().min(w)) as usize);
            let (y0, y1) = (((cy - r * 1.4).floor().max(0.0)) as usize, ((cy + r * 1.4).ceil().min(h)) as usize);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let sd = circles.iter().map(|(ax, ay, ar)| ((px - ax).powi(2) + (py - ay).powi(2)).sqrt() - ar).fold(f32::MAX, f32::min);
                    let left = (sd + 0.5).clamp(0.0, 1.0);
                    let m = &mut self.mask[y * w as usize + x];
                    *m = m.min(left);
                }
            }
            // Eaten from the top: above the bites still to come, nothing is left
            if self.spawn.eat_down {
                let top = self.spawn.bites[i + 1..].iter().map(|b| (b.v - b.r * w / h) * h).fold(f32::MAX, f32::min);
                let top = if i + 1 >= self.spawn.bites.len() { h } else { top };
                let rows = (top.max(0.0).min(h)) as usize;
                for m in &mut self.mask[..rows * w as usize] {
                    *m = 0.0;
                }
            }
        }
    }

    /// The model showing each layer's frame now, the bites taken (made again
    /// only when that changes)
    fn update_look(&mut self) {
        let frames: Vec<usize> = self.spawn.layers.iter().map(|l| l.frames.at(self.time)).collect();
        let bites = self.bites_taken();
        if self.look.0 == frames && self.look.1 == bites {
            return;
        }
        if bites != self.look.1 {
            let from = if self.look.1 == usize::MAX { 0 } else { self.look.1 };
            if bites > from {
                self.take_bites(from, bites);
            }
            self.bitten.iter_mut().for_each(|b| *b = None);
        }
        // The first picture with its bites (each frame made once a bite)
        let f0 = frames[0];
        if bites > 0 && self.bitten[f0].is_none() {
            let src = &self.spawn.layers[0].frames.images[f0];
            let mut rgba = src.rgba.clone();
            for (px, m) in rgba.chunks_exact_mut(4).zip(&self.mask) {
                px[3] = (px[3] as f32 * m).round() as u8;
            }
            self.bitten[f0] = Some(Image { width: src.width, height: src.height, rgba });
        }
        let mut model = Model::empty();
        model.name = format!("plane {}", self.name);
        model.materials.clear();
        model.nodes = vec![Node { name: "plane".into(), parent: None, translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE, extras: Value::Null }];
        model.order = vec![0];
        for (i, layer) in self.spawn.layers.iter().enumerate() {
            let img = if i == 0 && bites > 0 { self.bitten[f0].clone().unwrap() } else { layer.frames.images[frames[i]].clone() };
            model.images.push(img);
            // Its own colours: nothing lit (black), all given off (the picture)
            let mut m = Material::plain(&format!("layer {i}"), [0.0, 0.0, 0.0, 1.0], [0.0; 3]);
            m.image = Some(i);
            m.emissive = [1.0; 3];
            m.emissive_image = Some(i);
            m.alpha = Alpha::Blend;
            model.materials.push(m);
            let pos = vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]];
            let nrm = vec![[0.0, 0.0, 1.0]; 4];
            model.primitives.push(Primitive {
                positions: pos.clone(),
                normals: nrm.clone(),
                uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                parts: vec![0.0; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                material: i,
                binding: Binding::Node { node: 0, positions: pos, normals: nrm },
                dominant: vec![0; 4],
                morphs: Vec::new(),
            });
        }
        model.min = Vec3::splat(-0.5);
        model.max = Vec3::splat(0.5);
        self.model = Arc::new(model);
        self.key = format!("plane {} {:?} {}", self.id, frames, bites);
        self.look = (frames, bites);
    }

    /// Its layers placed now; `hips`: the avatar's hip height (for `fit`),
    /// `head`: its Head bone's rest place (for `head`)
    pub fn pose_now(&mut self, hips: f32, head: Option<Vec3>) {
        self.update_look();
        let fit = if self.spawn.fit > 0.0 && hips > 0.0 { hips / self.spawn.fit } else { 1.0 };
        let k = self.grown() * self.spawn.scale * fit;
        let tilt = Quat::from_rotation_x(-self.spawn.tilt.to_radians());
        let at = match (self.spawn.head, head) {
            (Some(made), Some(now)) => now + (self.spawn.position - made) * fit,
            _ => self.spawn.position * fit,
        };
        let normal = tilt * Vec3::Z;
        self.points.clear();
        self.normals.clear();
        for layer in &self.spawn.layers {
            // Clockwise as seen: a turn about the face's axis, backwards
            let spin = Quat::from_rotation_z(-(layer.spin * self.time).to_radians());
            let corner = |x: f32, y: f32| {
                let local = spin * Vec3::new(x * layer.size.x, y * layer.size.y, 0.0) + Vec3::new(layer.offset.x, layer.offset.y, layer.depth);
                let v = at + tilt * (local * k);
                [v.x, v.y, v.z, 1.0]
            };
            self.points.push(vec![corner(-0.5, -0.5), corner(0.5, -0.5), corner(0.5, 0.5), corner(-0.5, 0.5)]);
            self.normals.push(vec![[normal.x, normal.y, normal.z, 0.0]; 4]);
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) -> PathBuf {
        let path = dir.join(name);
        image::RgbaImage::from_pixel(w, h, image::Rgba(rgba)).save(&path).unwrap();
        path
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("theater-puppet-plane-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_plane_reads_its_settings_and_is_placed() {
        let d = dir("place");
        let food = png(&d, "food.png", 200, 100, [255, 0, 0, 255]);
        let args = json!({ "picture": food, "size": 0.2, "position": [0.0, 1.3, 0.25], "hold": 2, "end": "cut" });
        let (p, plan) = Plane::new(Spawn::from_args(&args).unwrap()).unwrap();
        assert!((plan["gone_after"].as_f64().unwrap() - 2.0).abs() < 1e-6);
        // 0.2 m wide, half as tall (the picture's shape), facing the camera
        let xs: Vec<f32> = p.points[0].iter().map(|v| v[0]).collect();
        let ys: Vec<f32> = p.points[0].iter().map(|v| v[1]).collect();
        assert!((xs.iter().cloned().fold(f32::MIN, f32::max) - 0.1).abs() < 1e-5);
        assert!((ys.iter().cloned().fold(f32::MIN, f32::max) - 1.35).abs() < 1e-5, "{ys:?}");
        assert!(p.points[0].iter().all(|v| (v[2] - 0.25).abs() < 1e-6));
        assert_eq!(p.normals[0][0], [0.0, 0.0, 1.0, 0.0]);
        // Made for 1 m hips: on 0.5 m hips, half as far and half as big
        let (mut q, _) = Plane::new(Spawn::from_args(&json!({ "picture": food, "size": 0.2, "position": [0.0, 1.3, 0.25], "fit": 1.0 })).unwrap()).unwrap();
        q.pose_now(0.5, None);
        let top = q.points[0].iter().map(|v| v[1]).fold(f32::MIN, f32::max);
        assert!((top - 0.675).abs() < 1e-5, "{top}");
        assert!(Spawn::from_args(&json!({ "size": 1 })).is_err(), "no picture");
        // Made 0.2 m under a Head at 1.4 m: on a Head at 1.7 m (hips the same), 0.2 m under it
        let (mut h, _) = Plane::new(Spawn::from_args(&json!({ "picture": food, "size": 0.2, "position": [0.0, 1.2, 0.3], "fit": 1.0, "head": [0.0, 1.4, 0.0] })).unwrap()).unwrap();
        h.pose_now(1.0, Some(Vec3::new(0.0, 1.7, 0.05)));
        let mid = h.points[0].iter().fold(Vec3::ZERO, |m, v| m + Vec3::new(v[0], v[1], v[2]) / 4.0);
        assert!((mid - Vec3::new(0.0, 1.5, 0.35)).length() < 1e-5, "{mid:?}");
        // No Head bone: from the feet
        h.pose_now(1.0, None);
        let mid = h.points[0].iter().fold(Vec3::ZERO, |m, v| m + Vec3::new(v[0], v[1], v[2]) / 4.0);
        assert!((mid - Vec3::new(0.0, 1.2, 0.3)).length() < 1e-5, "{mid:?}");
    }

    #[test]
    fn layers_turn_and_a_tilted_plane_faces_up() {
        let d = dir("turn");
        let a = png(&d, "a.png", 64, 64, [0, 0, 255, 255]);
        let args = json!({ "layers": [{ "picture": a, "spin": 90 }, { "picture": a, "spin": -90, "depth": 0.01 }], "size": 1.0, "position": [0, 0, 0], "tilt": 90 });
        let (mut p, _) = Plane::new(Spawn::from_args(&args).unwrap()).unwrap();
        // Flat, face up
        let n = p.normals[0][0];
        assert!(n[1] > 0.999, "{n:?}");
        assert!(p.points[0].iter().all(|v| v[1].abs() < 1e-5));
        // The second layer above the first
        assert!(p.points[1].iter().all(|v| (v[1] - 0.01).abs() < 1e-5));
        // A second on: turned a quarter, the two layers opposite ways
        p.step(1.0);
        p.pose_now(0.0, None);
        let (c0, c1) = (p.points[0][0], p.points[1][0]);
        assert!((c0[0] + c1[0]).abs() < 1e-4 || (c0[2] + c1[2]).abs() < 1e-4, "{c0:?} {c1:?}");
        assert!((c0[0] - c1[0]).abs() > 0.1 || (c0[2] - c1[2]).abs() > 0.1);
    }

    #[test]
    fn it_pops_in_and_shrinks_away() {
        let d = dir("shrink");
        let a = png(&d, "a.png", 32, 32, [0, 255, 0, 255]);
        let (mut p, plan) = Plane::new(Spawn::from_args(&json!({ "picture": a, "pop": 0.3, "hold": 1.0, "end": "shrink", "shrink": 0.5 })).unwrap()).unwrap();
        assert!((plan["gone_after"].as_f64().unwrap() - 1.5).abs() < 1e-6);
        assert!(p.grown() < 0.01, "starts at nothing");
        let mut most: f32 = 0.0;
        let mut t: f32 = 0.0;
        while p.step(0.01) {
            t += 0.01;
            if t < 0.3 {
                most = most.max(p.grown());
            }
            if (0.5..1.0).contains(&t) {
                assert!((p.grown() - 1.0).abs() < 1e-4);
            }
        }
        assert!(most > 1.1, "pops past its size: {most}");
        assert!((t - 1.5).abs() < 0.02, "gone after {t}");
    }

    #[test]
    fn bites_come_out_at_their_times() {
        let d = dir("bites");
        let a = png(&d, "food.png", 100, 100, [200, 150, 80, 255]);
        let args = json!({ "picture": a, "hold": 5, "bites": [{ "at": 1.0, "u": 0.5, "v": 0.2, "r": 0.1 }, { "at": 2.0, "u": 0.5, "v": 0.8, "r": 0.1 }], "eat_down": true });
        let (mut p, _) = Plane::new(Spawn::from_args(&args).unwrap()).unwrap();
        let alpha = |p: &Plane, x: usize, y: usize| p.model.images[0].rgba[(y * 100 + x) * 4 + 3];
        assert_eq!(alpha(&p, 50, 20), 255);
        let key0 = p.key.clone();
        p.step(1.01);
        p.pose_now(0.0, None);
        assert_ne!(p.key, key0, "a new look to upload");
        assert_eq!(alpha(&p, 50, 20), 0, "the first bite");
        assert_eq!(alpha(&p, 50, 80), 255, "not the second yet");
        assert_eq!(alpha(&p, 5, 5), 0, "above the bites to come: eaten");
        assert_eq!(alpha(&p, 5, 95), 255);
        p.step(1.0);
        p.pose_now(0.0, None);
        assert_eq!(alpha(&p, 50, 80), 0, "the second bite");
        assert_eq!(alpha(&p, 5, 95), 0, "the last bite: all of it");
    }

    #[test]
    fn a_gif_plays_its_frames() {
        let d = dir("gif");
        let path = d.join("anim.gif");
        {
            let file = std::fs::File::create(&path).unwrap();
            let mut enc = image::codecs::gif::GifEncoder::new(file);
            enc.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
            for c in [[255u8, 0, 0, 255], [0, 0, 255, 255]] {
                let img = image::RgbaImage::from_pixel(8, 8, image::Rgba(c));
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(200, 1))).unwrap();
            }
        }
        let frames = picture(&path).unwrap();
        assert_eq!(frames.images.len(), 2);
        assert!((frames.total - 0.4).abs() < 1e-4, "{}", frames.total);
        assert_eq!((frames.at(0.1), frames.at(0.3), frames.at(0.5)), (0, 1, 0));
        let (mut p, _) = Plane::new(Spawn::from_args(&json!({ "picture": path })).unwrap()).unwrap();
        let red = p.model.images[0].rgba[0];
        p.step(0.25);
        p.pose_now(0.0, None);
        assert!(p.model.images[0].rgba[0] < red, "the second frame (blue)");
    }

    /// THEATER_PUPPET_SUMMON_GLB=<"Summon Food.glb"> THEATER_PUPPET_SUMMON_AVATAR=<the avatar
    /// it was made on> THEATER_PUPPET_SUMMON_JSON=<its summon_redeem.json>: retargeted, the
    /// hands are where Blender put them while casting (at the circle's sides, straight up)
    #[test]
    fn the_summon_clip_lands_where_it_was_made() {
        let (Ok(glb), Ok(avatar), Ok(info)) = (std::env::var("THEATER_PUPPET_SUMMON_GLB"), std::env::var("THEATER_PUPPET_SUMMON_AVATAR"), std::env::var("THEATER_PUPPET_SUMMON_JSON")) else { return };
        let info: Value = serde_json::from_str(&std::fs::read_to_string(info).unwrap()).unwrap();
        let dst = crate::model::load(Path::new(&avatar)).unwrap();
        let clips = crate::retarget::clips_onto(&crate::model::load_animation(Path::new(&glb)).unwrap(), &dst);
        let clip = clips.iter().find(|c| c.name == "Summon Food").unwrap_or_else(|| panic!("clips: {:?}", clips.iter().map(|c| &c.name).collect::<Vec<_>>()));
        println!("Summon Food: {:.2} s", clip.duration);
        assert!((clip.duration - info["seconds"].as_f64().unwrap() as f32).abs() < 0.1);
        let mut pose = crate::pose::Pose::rest(&dst);
        pose.reset(&dst);
        clip.apply(&mut pose, 3.0, 1.0);
        pose.update_world(&dst);
        let at = |b: &str| pose.position(dst.node(b).unwrap());
        let (wrist, tip) = (at("LeftHand"), at("LeftHandMiddle1"));
        let circle = Vec3::from_array(std::array::from_fn(|i| info["circle"]["position"][i].as_f64().unwrap() as f32));
        println!("left wrist {wrist:?}, hand toward {:?}, circle at {circle:?}", (tip - wrist).normalize());
        let rest = crate::pose::Pose::rest(&dst);
        let head = rest.position(dst.node("Head").unwrap());
        let hips = rest.position(dst.node("Hips").unwrap()).y;
        let made = Vec3::from_array(std::array::from_fn(|i| info["head"][i].as_f64().unwrap() as f32));
        let k = hips / info["hips"].as_f64().unwrap() as f32;
        let placed = head + (circle - made) * k;
        println!("on this avatar: circle placed at {placed:?}, wrists {wrist:?} / {:?}, circle's half width {}", at("RightHand"), 0.15 * k);
        if std::env::var("THEATER_PUPPET_SUMMON_OTHER").is_ok() {
            return;
        }
        assert!((wrist - Vec3::new(0.173, 1.199, 0.316)).length() < 0.02, "the wrist isn't at the circle's side");
        assert!((tip - wrist).normalize().y > 0.95, "the hand isn't straight up");
        assert!((at("RightHand") - Vec3::new(-0.173, 1.199, 0.316)).length() < 0.02);
    }
}
