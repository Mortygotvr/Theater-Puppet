//! An avatar's own behaviour, in Rhai: a script picked in the Puppet
//! source's properties (under its GLB), not kept in the GLB, so one script
//! can serve any avatar. It runs every frame after the tracking and the IK,
//! before the springs and the skinning (the hair follows what it does).
//!
//! ```text
//! fn init() { this.bounce = 0.0; }       // once per load; `this` is kept, even across reloads
//! fn update(a) {
//!     let yaw = a.head_yaw();             // degrees: + her left (your right on screen)
//!     if a.has_shape("headTurnLeft") {
//!         a.shape("headTurnLeft", yaw / 30.0);
//!         a.shape("headTurnRight", -yaw / 30.0);
//!     }
//!     this.bounce = ease(this.bounce, a.mic(), 12.0, a.dt());
//!     a.move("Hips", 0.0, this.bounce * 0.02, 0.0);
//!     a.tile(if a.mic() > 0.3 { "MouthOpen" } else { "MouthShut" });
//!     a.hold(12);                         // drawn 12 times a second: on twos
//! }
//! ```
//!
//! What `a` tells:
//! - `head_yaw()`, `head_pitch()` (+ down), `head_roll()` (+ her head to her
//!   right shoulder): degrees from looking ahead, the body's turn left out;
//!   `head_speed()` (degrees a second); `head_offset()` (a Vec3: how far the
//!   head is from its rest place, metres)
//! - `bone_pos(bone)`, `bone_rest(bone)`, `bone_offset(bone)`: Vec3s, in
//!   metres, the avatar's space (x her left, y up, z her front). The tracked
//!   hands are `bone_pos("LeftHand")`, `bone_pos("RightHand")`
//! - `time()`, `dt()` (seconds); `mic()` (the Lipsync filter's mouth, 0–1)
//! - `tracked(name)` (an ARKit shape as the tracker sends it, 0–1);
//!   `face_tracked()` (a face is coming in); `shape_now(name)` (a shape key
//!   as tracking left it, before the script)
//! - `has_shape(name)`, `has_bone(name)`, `has_tile(name)`, `has_part(name)`
//!
//! What it sets (each frame anew: what a frame doesn't set goes back):
//! - `shape(name, value)`: a shape key, 0–1, in place of what tracking gave
//! - `turn(bone, yaw, pitch, roll)`: degrees, added to the bone
//! - `move(bone, x, y, z)`: metres, the avatar's space (slides it)
//! - `scale(bone, s)` or `scale(bone, x, y, z)`: times its size, along its
//!   own axes (squash and stretch)
//! - `tile(name)` or `tile(name, amount)`: one of the GLB's tiles shows (a
//!   drawn mouth, eyes as stars…), at once, over any redeem's on its materials
//! - `cell(material, columns, rows, cell)`: a material shows that cell of its
//!   texture as a grid (0 the top left, across then down): a flipbook
//! - `show(part, on)`: a material, or a whole GLB by its name, shown (true or
//!   an amount 0–1) or hidden (false)
//! - `hold(per_second)`: the drawing changes only so many times a second
//!   (12: on twos; 8: on threes), the drawn-animation feel; 0 off
//!
//! Helpers: `vec3(x, y, z)` (with `+ - * /`, `.x .y .z`, `length`, `dot`,
//! `cross`, `normalize`, `distance`, `lerp`), `min`, `max`, `clamp(x, lo, hi)`,
//! `lerp(a, b, t)`, `ramp(x, from, to)` (0 at `from`, 1 at `to`, held
//! between), `smoothstep(from, to, x)`, `ease(now, target, speed, dt)` (goes
//! toward target, smoothly, at any frame rate), `rand()` (0–1).
//!
//! Saved, the file reloads within half a second. A mistake keeps the last
//! good version running; the error (its line) is in the source's properties
//! and Puppet's log. It can't touch files or the network, and each frame's
//! run is capped (an endless loop stops, it doesn't freeze OBS). Puppet runs
//! it itself: Theater Scene isn't needed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use glam::{EulerRot, Quat, Vec3};
use rhai::{AST, CallFnOptions, Dynamic, Engine, Map, Scope};

use crate::model::Model;
use crate::remote::ActiveTile;

/// What the avatar has, by name (made again when its GLBs change)
#[derive(Clone, Default)]
pub struct Names {
    pub shapes: Vec<String>,
    pub bones: Vec<String>,
    /// Each bone's place at rest (the avatar's space, metres)
    pub rest: Vec<Vec3>,
    /// Every GLB's tiles, and its materials and its own name (its parts)
    pub tiles: Vec<String>,
    pub parts: Vec<String>,
}

impl Names {
    /// The bone called `name` (a Mixamo one with or without "mixamorig:")
    fn bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|n| n == name || n.strip_prefix("mixamorig:") == Some(name))
    }
}

/// One frame: what the script reads, what it sets
#[derive(Clone, Default)]
pub struct Frame {
    /// The head's yaw, pitch, roll (degrees)
    pub head: [f32; 3],
    pub head_speed: f32,
    pub time: f32,
    pub dt: f32,
    pub mic: f32,
    pub tracked: Vec<f32>,
    /// A face is tracked
    pub face: bool,
    /// Each bone's place now, and each shape key's value now (the names' order)
    pub positions: Vec<Vec3>,
    pub morph: Vec<f32>,
    pub(crate) names: Arc<Names>,
    /// What it set: shape keys, bone turns (yaw, pitch, roll), slides and
    /// sizes, by name
    pub set_shapes: Vec<(String, f32)>,
    pub turns: Vec<(String, [f32; 3])>,
    pub moves: Vec<(String, Vec3)>,
    pub scales: Vec<(String, Vec3)>,
    /// Tiles by name with their amount; grid cells (material, columns, rows,
    /// cell); parts shown (name, amount)
    pub tiles: Vec<(String, f32)>,
    pub cells: Vec<(String, u32, u32, u32)>,
    pub shows: Vec<(String, f32)>,
    /// Drawings a second (0: every frame)
    pub hold: f32,
}

/// The script's `a`: the frame, shared, so what it sets comes back
#[derive(Clone)]
struct Avatar(Arc<Mutex<Frame>>);

fn number(v: &Dynamic) -> f32 {
    num(v) as f32
}

fn num(v: &Dynamic) -> f64 {
    v.as_float().or_else(|_| v.as_int().map(|i| i as f64)).unwrap_or(0.0)
}

/// `true` / `false`, or an amount 0–1
fn amount(v: &Dynamic) -> f32 {
    v.as_bool().map(|b| if b { 1.0 } else { 0.0 }).unwrap_or_else(|_| number(v)).clamp(0.0, 1.0)
}

static SEED: AtomicU64 = AtomicU64::new(0);

/// 0–1, a new one each call (xorshift, seeded from the clock)
fn random() -> f64 {
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0 {
        x = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// The vector helpers and the number ones
fn helpers(e: &mut Engine) {
    e.register_type_with_name::<Vec3>("Vec3");
    e.register_fn("vec3", |x: Dynamic, y: Dynamic, z: Dynamic| Vec3::new(number(&x), number(&y), number(&z)));
    e.register_get("x", |v: &mut Vec3| v.x as f64);
    e.register_set("x", |v: &mut Vec3, n: Dynamic| v.x = number(&n));
    e.register_get("y", |v: &mut Vec3| v.y as f64);
    e.register_set("y", |v: &mut Vec3, n: Dynamic| v.y = number(&n));
    e.register_get("z", |v: &mut Vec3| v.z as f64);
    e.register_set("z", |v: &mut Vec3, n: Dynamic| v.z = number(&n));
    e.register_fn("+", |a: Vec3, b: Vec3| a + b);
    e.register_fn("-", |a: Vec3, b: Vec3| a - b);
    e.register_fn("-", |a: Vec3| -a);
    e.register_fn("*", |a: Vec3, b: Vec3| a * b);
    e.register_fn("*", |a: Vec3, k: Dynamic| a * number(&k));
    e.register_fn("*", |k: Dynamic, a: Vec3| a * number(&k));
    e.register_fn("/", |a: Vec3, k: Dynamic| a / number(&k));
    e.register_fn("==", |a: Vec3, b: Vec3| a == b);
    e.register_fn("!=", |a: Vec3, b: Vec3| a != b);
    e.register_fn("length", |a: Vec3| a.length() as f64);
    e.register_fn("dot", |a: Vec3, b: Vec3| a.dot(b) as f64);
    e.register_fn("cross", |a: Vec3, b: Vec3| a.cross(b));
    e.register_fn("normalize", |a: Vec3| a.normalize_or_zero());
    e.register_fn("distance", |a: Vec3, b: Vec3| a.distance(b) as f64);
    e.register_fn("lerp", |a: Vec3, b: Vec3, t: Dynamic| a.lerp(b, number(&t)));
    e.register_fn("to_string", |a: &mut Vec3| format!("({:.3}, {:.3}, {:.3})", a.x, a.y, a.z));
    e.register_fn("to_debug", |a: &mut Vec3| format!("vec3({:.3}, {:.3}, {:.3})", a.x, a.y, a.z));

    e.register_fn("clamp", |x: Dynamic, lo: Dynamic, hi: Dynamic| {
        let (lo, hi) = (num(&lo), num(&hi));
        num(&x).max(lo.min(hi)).min(hi.max(lo))
    });
    e.register_fn("max", |a: Dynamic, b: Dynamic| num(&a).max(num(&b)));
    e.register_fn("min", |a: Dynamic, b: Dynamic| num(&a).min(num(&b)));
    e.register_fn("lerp", |a: Dynamic, b: Dynamic, t: Dynamic| num(&a) + (num(&b) - num(&a)) * num(&t));
    e.register_fn("ramp", |x: Dynamic, from: Dynamic, to: Dynamic| {
        let (x, from, to) = (num(&x), num(&from), num(&to));
        if to == from { (x >= to) as i32 as f64 } else { ((x - from) / (to - from)).clamp(0.0, 1.0) }
    });
    e.register_fn("smoothstep", |from: Dynamic, to: Dynamic, x: Dynamic| {
        let (x, from, to) = (num(&x), num(&from), num(&to));
        let t = if to == from { (x >= to) as i32 as f64 } else { ((x - from) / (to - from)).clamp(0.0, 1.0) };
        t * t * (3.0 - 2.0 * t)
    });
    e.register_fn("ease", |now: Dynamic, target: Dynamic, speed: Dynamic, dt: Dynamic| {
        let (now, target) = (num(&now), num(&target));
        now + (target - now) * (1.0 - (-num(&speed).max(0.0) * num(&dt).max(0.0)).exp())
    });
    e.register_fn("rand", random);
}

fn engine() -> Engine {
    let mut e = Engine::new();
    // A frame's run is small: an endless loop or a runaway recursion stops
    e.set_max_operations(200_000);
    e.set_max_call_levels(32);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(10_000);
    e.set_max_array_size(10_000);
    e.set_max_map_size(10_000);
    e.disable_symbol("eval");
    e.on_print(|s| crate::log(&format!("[Puppet] 📜 {s}")));
    e.on_debug(|s, _, _| crate::log(&format!("[Puppet] 📜 {s}")));
    helpers(&mut e);
    e.register_type_with_name::<Avatar>("Avatar");
    let get = |a: &mut Avatar, f: fn(&Frame) -> f32| f(&a.0.lock().unwrap()) as f64;
    e.register_fn("head_yaw", move |a: &mut Avatar| get(a, |f| f.head[0]));
    e.register_fn("head_pitch", move |a: &mut Avatar| get(a, |f| f.head[1]));
    e.register_fn("head_roll", move |a: &mut Avatar| get(a, |f| f.head[2]));
    e.register_fn("head_speed", move |a: &mut Avatar| get(a, |f| f.head_speed));
    e.register_fn("time", move |a: &mut Avatar| get(a, |f| f.time));
    e.register_fn("dt", move |a: &mut Avatar| get(a, |f| f.dt));
    e.register_fn("mic", move |a: &mut Avatar| get(a, |f| f.mic));
    e.register_fn("face_tracked", |a: &mut Avatar| a.0.lock().unwrap().face);
    e.register_fn("tracked", |a: &mut Avatar, name: &str| {
        let f = a.0.lock().unwrap();
        crate::tracking::arkit_index(name).and_then(|i| f.tracked.get(i)).copied().unwrap_or(0.0) as f64
    });
    e.register_fn("shape_now", |a: &mut Avatar, name: &str| {
        let f = a.0.lock().unwrap();
        f.names.shapes.iter().position(|n| n.eq_ignore_ascii_case(name)).and_then(|i| f.morph.get(i)).copied().unwrap_or(0.0) as f64
    });
    // Places (the avatar's space, metres): an unknown bone is at 0, 0, 0
    let place = |f: &Frame, name: &str, now: bool, rest: bool| {
        let Some(i) = f.names.bone(name) else { return Vec3::ZERO };
        let at = if now { f.positions.get(i).copied().unwrap_or_default() } else { Vec3::ZERO };
        let from = if rest { f.names.rest.get(i).copied().unwrap_or_default() } else { Vec3::ZERO };
        at - from
    };
    e.register_fn("bone_pos", move |a: &mut Avatar, name: &str| place(&a.0.lock().unwrap(), name, true, false));
    e.register_fn("bone_rest", move |a: &mut Avatar, name: &str| -place(&a.0.lock().unwrap(), name, false, true));
    e.register_fn("bone_offset", move |a: &mut Avatar, name: &str| place(&a.0.lock().unwrap(), name, true, true));
    e.register_fn("head_offset", move |a: &mut Avatar| place(&a.0.lock().unwrap(), "Head", true, true));
    e.register_fn("has_shape", |a: &mut Avatar, name: &str| a.0.lock().unwrap().names.shapes.iter().any(|n| n.eq_ignore_ascii_case(name)));
    e.register_fn("has_bone", |a: &mut Avatar, name: &str| a.0.lock().unwrap().names.bone(name).is_some());
    e.register_fn("has_tile", |a: &mut Avatar, name: &str| a.0.lock().unwrap().names.tiles.iter().any(|n| n.eq_ignore_ascii_case(name)));
    e.register_fn("has_part", |a: &mut Avatar, name: &str| a.0.lock().unwrap().names.parts.iter().any(|n| n.eq_ignore_ascii_case(name)));

    e.register_fn("shape", |a: &mut Avatar, name: &str, v: Dynamic| {
        let v = number(&v);
        let mut f = a.0.lock().unwrap();
        f.set_shapes.retain(|(n, _)| n != name);
        f.set_shapes.push((name.to_string(), v));
    });
    e.register_fn("turn", |a: &mut Avatar, bone: &str, yaw: Dynamic, pitch: Dynamic, roll: Dynamic| {
        let t = [number(&yaw), number(&pitch), number(&roll)];
        a.0.lock().unwrap().turns.push((bone.to_string(), t));
    });
    e.register_fn("move", |a: &mut Avatar, bone: &str, x: Dynamic, y: Dynamic, z: Dynamic| {
        a.0.lock().unwrap().moves.push((bone.to_string(), Vec3::new(number(&x), number(&y), number(&z))));
    });
    e.register_fn("move", |a: &mut Avatar, bone: &str, by: Vec3| {
        a.0.lock().unwrap().moves.push((bone.to_string(), by));
    });
    e.register_fn("scale", |a: &mut Avatar, bone: &str, x: Dynamic, y: Dynamic, z: Dynamic| {
        a.0.lock().unwrap().scales.push((bone.to_string(), Vec3::new(number(&x), number(&y), number(&z))));
    });
    e.register_fn("scale", |a: &mut Avatar, bone: &str, s: Dynamic| {
        a.0.lock().unwrap().scales.push((bone.to_string(), Vec3::splat(number(&s))));
    });
    let tile = |a: &mut Avatar, name: &str, v: f32| {
        let mut f = a.0.lock().unwrap();
        f.tiles.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        f.tiles.push((name.to_string(), v.clamp(0.0, 1.0)));
    };
    e.register_fn("tile", move |a: &mut Avatar, name: &str| tile(a, name, 1.0));
    e.register_fn("tile", move |a: &mut Avatar, name: &str, v: Dynamic| tile(a, name, number(&v)));
    e.register_fn("cell", |a: &mut Avatar, material: &str, columns: Dynamic, rows: Dynamic, cell: Dynamic| {
        let whole = |v: &Dynamic| num(v).round().clamp(0.0, 1_000_000.0) as u32;
        let mut f = a.0.lock().unwrap();
        f.cells.retain(|(m, ..)| !m.eq_ignore_ascii_case(material));
        f.cells.push((material.to_string(), whole(&columns).clamp(1, 1024), whole(&rows).clamp(1, 1024), whole(&cell)));
    });
    e.register_fn("show", |a: &mut Avatar, part: &str, on: Dynamic| {
        let mut f = a.0.lock().unwrap();
        f.shows.retain(|(n, _)| !n.eq_ignore_ascii_case(part));
        f.shows.push((part.to_string(), amount(&on)));
    });
    e.register_fn("hold", |a: &mut Avatar, per_second: Dynamic| a.0.lock().unwrap().hold = number(&per_second).clamp(0.0, 120.0));
    e
}

/// What the script shows this frame, found on the GLBs (the avatar's
/// layer 0, its "Also draw" ones after)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub tiles: Vec<ActiveTile>,
    /// How much (layer, material) shows; how much a whole layer does
    pub parts: Vec<((usize, usize), f32)>,
    pub layers: Vec<(usize, f32)>,
}

impl Look {
    /// The script's tiles over `others` (a redeem's): one tile per material
    pub fn tiles_over(&self, others: &[ActiveTile]) -> Vec<ActiveTile> {
        let mine = |layer: usize, m: usize| self.tiles.iter().any(|t| t.layer == layer && t.binds.iter().any(|(b, _)| *b == m));
        let mut out: Vec<ActiveTile> = others.iter().filter(|t| !t.binds.iter().any(|(m, _)| mine(t.layer, *m))).cloned().collect();
        out.extend(self.tiles.iter().cloned());
        out
    }

    /// The script has a tile on (layer, material): it changes at once
    pub fn tiles(&self, layer: usize, material: usize) -> bool {
        self.tiles.iter().any(|t| t.layer == layer && t.binds.iter().any(|(m, _)| *m == material))
    }

    pub fn layer(&self, layer: usize) -> f32 {
        self.layers.iter().filter(|(l, _)| *l == layer).map(|(_, v)| *v).fold(1.0, f32::min)
    }
}

/// A GLB's own name, as `show` takes it: its file name with or without ".glb"
fn glb_named(model: &Model, name: &str) -> bool {
    let n = model.name.as_str();
    n.eq_ignore_ascii_case(name) || Path::new(n).file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(name))
}

/// What a frame's `tile`, `cell` and `show` mean on these GLBs (the avatar first)
pub fn look(models: &[&Model], frame: &Frame) -> Look {
    let mut out = Look::default();
    for (name, weight) in &frame.tiles {
        for (layer, m) in models.iter().enumerate() {
            if let Some(t) = m.tiles.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
                out.tiles.push(ActiveTile { layer, name: t.name.clone(), binds: t.binds.clone(), weight: *weight, grid: None, keys: Vec::new() });
            }
        }
    }
    for (material, columns, rows, cell) in &frame.cells {
        for (layer, m) in models.iter().enumerate() {
            for (i, _) in m.materials.iter().enumerate().filter(|(_, x)| x.name.eq_ignore_ascii_case(material)) {
                let cell = cell % (columns * rows);
                // (A material can hold one tile: a named one there gives way)
                out.tiles.retain(|t| !(t.layer == layer && t.binds.iter().any(|(b, _)| *b == i)));
                let st = crate::remote::grid_cell(*columns, *rows, cell);
                out.tiles.push(ActiveTile { layer, name: String::new(), binds: vec![(i, st)], weight: 1.0, grid: Some((*columns, *rows, cell)), keys: Vec::new() });
            }
        }
    }
    for (name, v) in &frame.shows {
        let whole: Vec<usize> = (0..models.len()).filter(|&l| glb_named(models[l], name)).collect();
        if !whole.is_empty() {
            out.layers.extend(whole.into_iter().map(|l| (l, *v)));
            continue;
        }
        for (layer, m) in models.iter().enumerate() {
            for (i, _) in m.materials.iter().enumerate().filter(|(_, x)| x.name.eq_ignore_ascii_case(name)) {
                out.parts.push(((layer, i), *v));
            }
        }
    }
    out
}

pub struct Script {
    pub path: PathBuf,
    engine: Engine,
    ast: Option<AST>,
    /// Its top level, run once when loaded: its constants (`const FULL = 30.0;`)
    scope: Scope<'static>,
    /// The script's `this`: kept across frames and reloads
    state: Dynamic,
    /// The file's time when last read, and the seconds since it was looked at
    written: Option<SystemTime>,
    since_check: f32,
    /// What's wrong with the file as saved ("": it loaded), and with the
    /// last run ("": it ran): kept apart, so the old version running fine
    /// doesn't hide a broken save
    load_error: String,
    run_error: String,
    logged: String,
    /// The head last frame, for its speed
    head_before: Option<[f32; 3]>,
    /// The GLBs the names are of (from their addresses), and the names
    names: (usize, Arc<Names>),
}

impl Script {
    pub fn new(path: &Path) -> Script {
        let mut s = Script {
            path: path.to_path_buf(),
            engine: engine(),
            ast: None,
            scope: Scope::new(),
            state: Dynamic::from_map(Map::new()),
            written: None,
            since_check: 0.0,
            load_error: String::new(),
            run_error: String::new(),
            logged: String::new(),
            head_before: None,
            names: (0, Arc::default()),
        };
        s.load();
        s
    }

    /// Read again at the next frame (the source's 🔄 Reload)
    pub fn reload_soon(&mut self) {
        self.written = None;
        self.since_check = f32::MAX;
    }

    /// "" when it loads and runs, else what's wrong (the properties show it)
    pub fn status(&self) -> String {
        if !self.load_error.is_empty() { self.load_error.clone() } else { self.run_error.clone() }
    }

    fn say(&mut self, what: &str) {
        if what != self.logged {
            crate::log(&format!("[Puppet] ⚠️ Avatar script {}: {what}", self.path.display()));
            self.logged = what.to_string();
        }
    }

    fn problem(&mut self, what: String) {
        self.say(&what);
        self.load_error = what;
    }

    fn load(&mut self) {
        self.written = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        let source = match std::fs::read_to_string(&self.path) {
            Ok(s) => s,
            Err(e) => return self.problem(format!("can't read it: {e}")),
        };
        // A broken edit keeps the last good version running
        let ast = match self.engine.compile(&source) {
            Ok(a) => a,
            Err(e) => return self.problem(e.to_string()),
        };
        if !ast.iter_functions().any(|f| f.name == "update" && f.params.len() == 1) {
            return self.problem("no `fn update(a)`".into());
        }
        // Its top level once (its constants), then init
        let mut scope = Scope::new();
        if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
            return self.problem(e.to_string());
        }
        let has_init = ast.iter_functions().any(|f| f.name == "init" && f.params.is_empty());
        if has_init {
            let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(&mut self.state);
            if let Err(e) = self.engine.call_fn_with_options::<Dynamic>(options, &mut scope, &ast, "init", ()) {
                return self.problem(format!("init: {e}"));
            }
        }
        self.scope = scope;
        self.ast = Some(ast);
        self.load_error.clear();
        self.run_error.clear();
        self.logged.clear();
        crate::log(&format!("[Puppet] 📜 Avatar script {}", self.path.display()));
    }

    /// Reads the file again when it's been saved (looked at twice a second)
    fn poll(&mut self, dt: f32) {
        self.since_check += dt;
        if self.since_check < 0.5 {
            return;
        }
        self.since_check = 0.0;
        let written = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if written != self.written {
            self.load();
        }
    }

    /// This frame through the script: what it set (None: no script running).
    /// `key` tells the avatar's GLBs apart (from their addresses): `names`
    /// gives what they have when it changes
    pub fn run(&mut self, key: usize, names: impl FnOnce() -> Names, mut frame: Frame) -> Option<Frame> {
        self.poll(frame.dt);
        let ast = self.ast.as_ref()?;
        if self.names.0 != key || key == 0 {
            self.names = (key, Arc::new(names()));
        }
        frame.names = self.names.1.clone();
        // Its speed: the largest of the three angles' changes
        if let Some(before) = self.head_before.filter(|_| frame.dt > 0.0) {
            frame.head_speed = (0..3).map(|i| (frame.head[i] - before[i]).abs()).fold(0.0, f32::max) / frame.dt;
        }
        self.head_before = Some(frame.head);
        let avatar = Avatar(Arc::new(Mutex::new(frame)));
        let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(&mut self.state);
        let ran = self.engine.call_fn_with_options::<Dynamic>(options, &mut self.scope, ast, "update", (avatar.clone(),));
        let out = avatar.0.lock().unwrap().clone();
        match ran {
            Ok(_) => {
                self.run_error.clear();
                Some(out)
            }
            // (What it set before stopping is kept)
            Err(e) => {
                let what = format!("update: {e}");
                self.say(&what);
                self.run_error = what;
                Some(out)
            }
        }
    }
}

/// The head's turn from looking ahead (degrees: yaw + her left, pitch +
/// down, roll + to her right shoulder), the body's own turn left out
pub fn head_angles(now: Quat, rest: Quat, body: Quat) -> [f32; 3] {
    let q = body.inverse() * now * rest.inverse();
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    [y.to_degrees(), x.to_degrees(), z.to_degrees()]
}

/// A turn set by `turn(bone, yaw, pitch, roll)`, in the avatar's own space
pub fn turn_of(t: [f32; 3]) -> Quat {
    Quat::from_euler(EulerRot::YXZ, t[0].to_radians(), t[1].to_radians(), t[2].to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, text: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("puppet_script_{}_{name}.rhai", std::process::id()));
        std::fs::write(&p, text).unwrap();
        p
    }

    fn names(shapes: &[&str]) -> impl FnOnce() -> Names {
        let shapes: Vec<String> = shapes.iter().map(|s| s.to_string()).collect();
        move || Names {
            shapes,
            bones: vec!["mixamorig:Hips".into(), "Head".into()],
            rest: vec![Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.5, 0.0)],
            tiles: vec!["MouthOpen".into()],
            parts: vec!["Blush".into()],
        }
    }

    /// The script's text run once on a frame: what it set, and its status
    fn once(name: &str, text: &str, frame: Frame) -> (Frame, String) {
        let p = temp(name, text);
        let mut s = Script::new(&p);
        let out = s.run(1, names(&["smile"]), frame).unwrap_or_default();
        let _ = std::fs::remove_file(p);
        (out, s.status())
    }

    #[test]
    fn a_script_sets_shapes_from_the_head_and_remembers() {
        let p = temp("bends", "fn init() { this.frames = 0; }\nfn update(a) {\n this.frames += 1;\n if a.has_shape(\"headTurnLeft\") { a.shape(\"headTurnLeft\", a.head_yaw() / 30.0); }\n a.shape(\"count\", this.frames);\n a.turn(\"Head\", 1, 2.5, 0);\n}\n");
        let mut s = Script::new(&p);
        assert_eq!(s.status(), "");
        let f = Frame { head: [15.0, 0.0, 0.0], dt: 1.0 / 60.0, ..Default::default() };
        s.run(1, names(&["headTurnLeft"]), f.clone());
        let out = s.run(1, names(&["headTurnLeft"]), f).unwrap();
        assert_eq!(out.set_shapes, vec![("headTurnLeft".to_string(), 0.5), ("count".to_string(), 2.0)]);
        assert_eq!(out.turns, vec![("Head".to_string(), [1.0, 2.5, 0.0])]);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn constants_at_the_top_are_seen() {
        let (out, status) = once("consts", "const FULL = 30.0;\nfn update(a) { a.shape(\"x\", a.head_yaw() / FULL); }\n", Frame { head: [15.0, 0.0, 0.0], dt: 0.1, ..Default::default() });
        assert_eq!(status, "");
        assert_eq!(out.set_shapes, vec![("x".to_string(), 0.5)]);
    }

    #[test]
    fn a_broken_save_keeps_the_last_good_version() {
        let p = temp("broken", "fn update(a) { a.shape(\"x\", 1.0); }\n");
        let mut s = Script::new(&p);
        std::fs::write(&p, "fn update(a) { a.shape(\"x\", 1.0) +* ; }\n").unwrap();
        s.reload_soon();
        let out = s.run(1, names(&[]), Frame { dt: 0.1, ..Default::default() }).unwrap();
        assert!(s.status().contains("line 1"), "{}", s.status());
        assert_eq!(out.set_shapes, vec![("x".to_string(), 1.0)]);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn an_endless_loop_stops_and_says_so() {
        let (_, status) = once("loop", "fn update(a) { loop { } }\n", Frame { dt: 0.1, ..Default::default() });
        assert!(status.contains("update"), "{status}");
    }

    #[test]
    fn head_angles_leave_the_body_out() {
        let body = Quat::from_rotation_y(0.5);
        let looked = body * Quat::from_rotation_y(20f32.to_radians());
        let [y, x, z] = head_angles(looked, Quat::IDENTITY, body);
        assert!((y - 20.0).abs() < 1e-3 && x.abs() < 1e-3 && z.abs() < 1e-3);
    }

    #[test]
    fn vectors_and_places_read() {
        let text = r#"
fn update(a) {
    let off = a.head_offset();              // (0.1, -0.05, 0)
    let hips = a.bone_pos("Hips");          // found without "mixamorig:"
    let v = vec3(1, 2, 3) * 2 + vec3(0.5, 0, 0) - a.bone_rest("Head") / 1.5;
    v.z = 1;
    a.shape("off_x", off.x * 10);
    a.shape("hips_y", hips.y);
    a.shape("v", v.x + v.y + v.z);           // 2.5 + 3 + 1
    a.shape("len", vec3(3, 4, 0).length());
    a.shape("dot", dot(vec3(1, 0, 0), vec3(0.5, 9, 9)));
    a.shape("lerp_v", lerp(vec3(0, 0, 0), vec3(2, 0, 0), 0.25).x);
    a.shape("lerp_n", lerp(1, 3, 0.5));
    a.shape("clamp", clamp(5, 0, 1));
    a.shape("max", max(0.25, 1) + min(2, 0.5));
    a.shape("ramp", ramp(0.45, 0.2, 0.7));
    a.shape("smooth", smoothstep(0.0, 1.0, 0.5));
    a.shape("ease", ease(0.0, 1.0, 1000.0, 1.0));
    a.shape("rand_ok", if rand() >= 0.0 && rand() < 1.0 { 1 } else { 0 });
    a.shape("unknown", a.bone_pos("Tail").length());
    a.shape("smile_now", a.shape_now("Smile"));
    a.shape("face", if a.face_tracked() { 1 } else { 0 });
    print(`head moved ${off}`);
}
"#;
        let frame = Frame {
            dt: 0.1,
            face: true,
            positions: vec![Vec3::new(0.0, 1.02, 0.0), Vec3::new(0.1, 1.45, 0.0)],
            morph: vec![0.75],
            ..Default::default()
        };
        let (out, status) = once("vectors", text, frame);
        assert_eq!(status, "");
        let got = |n: &str| out.set_shapes.iter().find(|(k, _)| k == n).map(|(_, v)| *v).unwrap_or(f32::NAN);
        let near = |n: &str, want: f32| assert!((got(n) - want).abs() < 1e-4, "{n}: {} not {want}", got(n));
        near("off_x", 1.0);
        near("hips_y", 1.02);
        near("v", 6.5);
        near("len", 5.0);
        near("dot", 0.5);
        near("lerp_v", 0.5);
        near("lerp_n", 2.0);
        near("clamp", 1.0);
        near("max", 1.5);
        near("ramp", 0.5);
        near("smooth", 0.5);
        near("ease", 1.0);
        near("rand_ok", 1.0);
        near("unknown", 0.0);
        near("smile_now", 0.75);
        near("face", 1.0);
    }

    #[test]
    fn moves_sizes_tiles_cells_shows_and_hold_come_back() {
        let text = r#"
fn update(a) {
    a.move("Hips", 0, 0.02, 0);
    a.move("Head", vec3(0.01, 0, 0));
    a.scale("Hips", 1.1, 0.9, 1);
    a.scale("Head", 2);
    a.tile("Nope");
    a.tile("MouthOpen", 0.5);
    a.tile("MouthOpen");                     // the last one counts
    a.cell("Mouth", 4, 2, 9);
    a.show("Blush", false);
    a.show("Hat", 0.5);
    a.hold(12);
    if !a.has_tile("MouthOpen") || !a.has_part("blush") || a.has_tile("Nope") { throw "has_ wrong"; }
}
"#;
        let (out, status) = once("sets", text, Frame { dt: 0.1, ..Default::default() });
        assert_eq!(status, "");
        assert_eq!(out.moves, vec![("Hips".to_string(), Vec3::new(0.0, 0.02, 0.0)), ("Head".to_string(), Vec3::new(0.01, 0.0, 0.0))]);
        assert_eq!(out.scales, vec![("Hips".to_string(), Vec3::new(1.1, 0.9, 1.0)), ("Head".to_string(), Vec3::splat(2.0))]);
        assert_eq!(out.tiles, vec![("Nope".to_string(), 1.0), ("MouthOpen".to_string(), 1.0)]);
        assert_eq!(out.cells, vec![("Mouth".to_string(), 4, 2, 9)]);
        assert_eq!(out.shows, vec![("Blush".to_string(), 0.0), ("Hat".to_string(), 0.5)]);
        assert_eq!(out.hold, 12.0);
    }

    /// The scripts that ship (avatar-scripts) load and run, frame after frame
    #[test]
    fn the_shipped_scripts_run() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("avatar-scripts");
        let mut tracked = vec![0.0; 52];
        for (n, v) in [("jawOpen", 0.6), ("mouthSmileLeft", 0.9), ("mouthSmileRight", 0.9), ("browDownLeft", 0.9), ("browDownRight", 0.9), ("eyeBlinkLeft", 0.9), ("eyeLookOutLeft", 1.0)] {
            tracked[crate::tracking::arkit_index(n).unwrap()] = v;
        }
        let mut ran = 0;
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rhai") {
                continue;
            }
            let mut s = Script::new(&path);
            assert_eq!(s.status(), "", "{}", path.display());
            let names = || Names {
                shapes: vec!["headTurnLeft".into(), "headTurnRight".into(), "headTurnUp".into(), "headTurnDown".into()],
                bones: vec!["Hips".into(), "Spine2".into(), "LeftFoot".into(), "Head".into(), "iris_L".into(), "iris_R".into()],
                rest: vec![Vec3::new(0.0, 0.6, 0.0), Vec3::new(0.0, 0.8, 0.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.05, 1.1, 0.0), Vec3::new(-0.05, 1.1, 0.0)],
                tiles: ["mark_angry", "mark_angry2", "mark_sweat", "mark_heart", "mouth_closed", "mouth_open", "eye_L_open", "eye_L_closed"].map(String::from).to_vec(),
                parts: vec!["blush".into(), "mark".into()],
            };
            let mut last = None;
            for i in 0..60 {
                let frame = Frame { head: [15.0, -5.0, 0.0], time: i as f32 / 60.0, dt: 1.0 / 60.0, tracked: tracked.clone(), face: true, ..Default::default() };
                last = s.run(1, names, frame);
                assert_eq!(s.status(), "", "{} frame {i}", path.display());
            }
            let out = last.unwrap();
            if std::fs::read_to_string(&path).unwrap_or_default().contains("headTurnLeft") {
                assert!(out.set_shapes.iter().any(|(n, v)| n == "headTurnLeft" && (*v - 0.5).abs() < 1e-4), "{}", path.display());
            }
            if path.file_stem().is_some_and(|n| n == "looney_3d") {
                assert!(out.scales.iter().any(|(b, s)| b == "Head" && s.y > 1.0 && s.x < 1.0), "the open mouth stretches the head, keeping its volume");
                assert!(out.turns.iter().any(|(b, _)| b == "Head"), "the head's overshoot");
            }
            if path.file_stem().is_some_and(|n| n == "cartoon_2d") {
                assert!(out.moves.iter().any(|(b, v)| b == "Hips" && v.y > 0.0), "talking hops");
                assert!(out.shows.iter().any(|(p, v)| p == "blush" && *v > 0.9), "smiling blushes");
                let tiles: Vec<&str> = out.tiles.iter().map(|(n, _)| n.as_str()).collect();
                assert!(tiles.iter().any(|n| n.starts_with("mark_angry")), "angry shows its mark: {tiles:?}");
                assert!(tiles.contains(&"mouth_open") && tiles.contains(&"eye_L_closed"), "the drawn mouth and eye follow: {tiles:?}");
                assert!(out.moves.iter().any(|(b, v)| b == "iris_L" && v.x > 0.0), "the iris follows the gaze");
            }
            ran += 1;
        }
        assert!(ran >= 2);
    }

    fn model(name: &str, materials: &[&str], tiles: &[(&str, usize)]) -> Model {
        let mut m = Model::empty();
        m.name = name.into();
        m.materials = materials.iter().map(|n| crate::model::Material::plain(n, [1.0; 4], [0.5; 3])).collect();
        m.tiles = tiles.iter().map(|(n, mat)| crate::model::Tile { name: n.to_string(), set: String::new(), order: 0, binds: vec![(*mat, [0.5, 0.5, 0.5, 0.0])] }).collect();
        m
    }

    #[test]
    fn the_look_is_found_on_the_glbs() {
        let avatar = model("Pip", &["Body", "Mouth", "Blush"], &[("MouthOpen", 1)]);
        let hat = model("Hat.glb", &["Felt"], &[]);
        let frame = Frame {
            tiles: vec![("mouthopen".into(), 1.0), ("Nope".into(), 1.0)],
            cells: vec![("Felt".into(), 2, 2, 7)],
            shows: vec![("Blush".into(), 0.0), ("hat".into(), 0.25)],
            ..Default::default()
        };
        let look = look(&[&avatar, &hat], &frame);
        assert_eq!(look.tiles.len(), 2);
        assert_eq!((look.tiles[0].layer, look.tiles[0].name.as_str()), (0, "MouthOpen"));
        assert_eq!(look.tiles[1].grid, Some((2, 2, 3)));
        assert_eq!(look.tiles[1].binds, vec![(0, crate::remote::grid_cell(2, 2, 3))]);
        assert_eq!(look.parts, vec![((0, 2), 0.0)]);
        assert_eq!(look.layers, vec![(1, 0.25)]);
        assert_eq!(look.layer(1), 0.25);
        assert_eq!(look.layer(0), 1.0);
        assert!(look.tiles(0, 1) && !look.tiles(0, 0));
        // A redeem's tile on the mouth gives way; one elsewhere stays
        let redeem = |layer, m| ActiveTile { layer, name: "r".into(), binds: vec![(m, [1.0; 4])], weight: 1.0, grid: None, keys: Vec::new() };
        let all = look.tiles_over(&[redeem(0, 1), redeem(0, 0)]);
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|t| t.name == "r" && t.binds[0].0 == 0));
        assert!(!all.iter().any(|t| t.name == "r" && t.binds[0].0 == 1));
    }
}
