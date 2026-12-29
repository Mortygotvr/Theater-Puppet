//! The avatar's animations: clips made in Blender on the avatar's own
//! skeleton and exported in its GLB, played as they are; and those of the
//! source's Animation folder (Theater Rig's animation GLBs, Mixamo's…),
//! retargeted onto the avatar when it loads (retarget.rs) into clips like them.
//!
//! Two layers: the source's looping clip (its "Animation" setting) in place
//! of the idle motion, and a clip played once over it (the dock, a redeem),
//! after which it goes back. Each fades in and out. What's tracked goes over
//! the looping one, part by part; a clip played once outweighs the tracking on
//! the parts it moves (`Moves`), and leaves it the others.
//!
//! Driven by Theater Control Panel and Scene through remote.rs.

use glam::{Quat, Vec3};
use serde_json::Value;

use crate::model::Model;
use crate::pose::Pose;

/// Seconds a clip takes to fade in, and out
const FADE: f32 = 0.3;

pub enum Values {
    Translation(Vec<Vec3>),
    Rotation(Vec<Quat>),
    Scale(Vec<Vec3>),
    /// A mesh's shape keys: each of its targets' key (Model::morph_names'
    /// place), and every key's weights one after another
    Weights { targets: Vec<Option<usize>>, values: Vec<f32> },
}

/// One node's translation, rotation, scale or shape keys over time
pub struct Channel {
    pub node: usize,
    pub times: Vec<f32>,
    pub values: Values,
    /// Held until the next key (else linear)
    pub step: bool,
}

pub struct Clip {
    pub name: String,
    /// Its first key's time (Blender's exporter starts a clip at its first
    /// frame: frame 1 is 1/24 s, not 0): played and looped from there
    pub start: f32,
    /// From its first key to its last
    pub duration: f32,
    pub channels: Vec<Channel>,
    /// Its contact frames (Theater Rig writes Blender's "contact" markers as
    /// the animation's extras, `theater_contacts`): seconds from its start
    pub contacts: Vec<f32>,
    /// The file it came from, for a clip of the Animation folder (Scene packs
    /// it with a redeem that plays it); None for the avatar's own
    pub file: Option<String>,
}

/// An animation's contact times (seconds from its start), from its extras
fn contacts_of(anim: &gltf::Animation) -> Vec<f32> {
    let Some(raw) = anim.extras().as_ref() else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(raw.get()) else { return Vec::new() };
    let mut out: Vec<f32> = v.get("theater_contacts").and_then(|c| c.as_array()).map(|a| a.iter().filter_map(|t| t.as_f64()).map(|t| t as f32).filter(|t| t.is_finite() && *t >= 0.0).collect()).unwrap_or_default();
    out.sort_by(f32::total_cmp);
    out
}

/// The animation the file says is its default (extras `theater_default`: Theater Rig's)
pub fn default_of(doc: &gltf::Document) -> Option<String> {
    doc.animations()
        .find(|a| a.extras().as_ref().and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok()).and_then(|v| v.get("theater_default").and_then(|d| d.as_bool())) == Some(true))
        .map(|a| a.name().map(str::to_string).unwrap_or_else(|| format!("Animation {}", a.index())))
}

/// The Animation setting's value for "the idle motion only" (its default, "",
/// is the avatar's default animation, else the idle motion)
pub const IDLE_ONLY: &str = "idle:";

/// The file's clips: bones, and shape keys (by name, as `morph_names` has them)
pub fn load(doc: &gltf::Document, buffers: &[gltf::buffer::Data], morph_names: &[String]) -> Vec<Clip> {
    use gltf::animation::{Interpolation, util::ReadOutputs};
    let mut clips = Vec::new();
    for (i, anim) in doc.animations().enumerate() {
        let mut channels = Vec::new();
        for channel in anim.channels() {
            let reader = channel.reader(|b| Some(&buffers[b.index()]));
            let Some(times) = reader.read_inputs().map(|t| t.collect::<Vec<f32>>()) else { continue };
            let interpolation = channel.sampler().interpolation();
            // A cubic spline has three outputs a key (in-tangent, value,
            // out-tangent): the values, linearly between them, are close enough
            let cubic = interpolation == Interpolation::CubicSpline;
            fn keep<T>(v: Vec<T>, cubic: bool) -> Vec<T> {
                if cubic { v.into_iter().skip(1).step_by(3).collect() } else { v }
            }
            let values = match reader.read_outputs() {
                Some(ReadOutputs::Translations(it)) => Values::Translation(keep(it.map(Vec3::from).collect(), cubic)),
                Some(ReadOutputs::Rotations(it)) => Values::Rotation(keep(it.into_f32().map(|q| Quat::from_array(q).normalize()).collect(), cubic)),
                Some(ReadOutputs::Scales(it)) => Values::Scale(keep(it.map(Vec3::from).collect(), cubic)),
                Some(ReadOutputs::MorphTargetWeights(it)) => {
                    // The mesh's targets, named by its extras.targetNames (Blender's exporter)
                    let Some(mesh) = channel.target().node().mesh() else { continue };
                    let count = mesh.primitives().next().map(|p| p.morph_targets().count()).unwrap_or(0);
                    let names: Vec<String> = mesh
                        .extras()
                        .as_ref()
                        .and_then(|e| serde_json::from_str::<Value>(e.get()).ok())
                        .and_then(|v| Some(v.get("targetNames")?.as_array()?.iter().map(|n| n.as_str().unwrap_or("").to_string()).collect()))
                        .unwrap_or_default();
                    let targets: Vec<Option<usize>> = (0..count)
                        .map(|t| {
                            let name = names.get(t).cloned().unwrap_or_else(|| format!("target_{t}"));
                            morph_names.iter().position(|n| *n == name)
                        })
                        .collect();
                    let all: Vec<f32> = it.into_f32().collect();
                    if count == 0 {
                        continue;
                    }
                    // A cubic spline's keys: in-tangents, values, out-tangents (the middle ones)
                    let values = if cubic { all.chunks(count).skip(1).step_by(3).flatten().copied().collect() } else { all };
                    Values::Weights { targets, values }
                }
                _ => continue,
            };
            let len = match &values {
                Values::Translation(v) | Values::Scale(v) => v.len(),
                Values::Rotation(v) => v.len(),
                Values::Weights { targets, values } => values.len() / targets.len().max(1),
            };
            if times.is_empty() || len != times.len() {
                continue;
            }
            channels.push(Channel { node: channel.target().node().index(), times, values, step: interpolation == Interpolation::Step });
        }
        if channels.is_empty() {
            continue;
        }
        let end = channels.iter().filter_map(|c| c.times.last().copied()).fold(0.0, f32::max);
        let start = channels.iter().filter_map(|c| c.times.first().copied()).fold(f32::INFINITY, f32::min);
        let start = if start.is_finite() { start.min(end) } else { 0.0 };
        let duration = end - start;
        let name = anim.name().map(str::to_string).unwrap_or_else(|| format!("Animation {}", i + 1));
        clips.push(Clip { name, start, duration, channels, contacts: contacts_of(&anim), file: None });
    }
    clips
}

/// The keys around `time`, and how far between them (0..1)
fn keys(times: &[f32], time: f32, step: bool) -> (usize, usize, f32) {
    let after = times.partition_point(|&t| t <= time);
    if after == 0 {
        return (0, 0, 0.0);
    }
    if after >= times.len() {
        let last = times.len() - 1;
        return (last, last, 0.0);
    }
    let (a, b) = (after - 1, after);
    let span = times[b] - times[a];
    let f = if step || span <= 0.0 { 0.0 } else { (time - times[a]) / span };
    (a, b, f)
}

impl Clip {
    /// The clip at `time` (from its start) over `pose`'s local transforms,
    /// `weight` of the way
    pub fn apply(&self, pose: &mut Pose, time: f32, weight: f32) {
        if weight <= 0.0 {
            return;
        }
        let time = self.start + time;
        for c in &self.channels {
            let n = c.node;
            if n >= pose.rotation.len() {
                continue;
            }
            let (a, b, f) = keys(&c.times, time, c.step);
            match &c.values {
                Values::Translation(v) => pose.translation[n] = pose.translation[n].lerp(v[a].lerp(v[b], f), weight),
                Values::Rotation(v) => pose.rotation[n] = pose.rotation[n].slerp(v[a].slerp(v[b], f), weight).normalize(),
                Values::Scale(v) => pose.scale[n] = pose.scale[n].lerp(v[a].lerp(v[b], f), weight),
                Values::Weights { .. } => {}
            }
        }
    }

    /// The clip's shape keys at `time`, `weight` of them, over `morph` (the
    /// stronger wins: a tracked face or a blink isn't undone by a key at 0)
    pub fn apply_shapes(&self, morph: &mut [f32], time: f32, weight: f32) {
        if weight <= 0.0 {
            return;
        }
        let time = self.start + time;
        for c in &self.channels {
            let Values::Weights { targets, values } = &c.values else { continue };
            let (a, b, f) = keys(&c.times, time, c.step);
            let count = targets.len();
            for (t, m) in targets.iter().enumerate() {
                let Some(m) = *m else { continue };
                let (va, vb) = (values[a * count + t], values[b * count + t]);
                if let Some(w) = morph.get_mut(m) {
                    *w = w.max((va + (vb - va) * f) * weight);
                }
            }
        }
    }
}

/// What of the avatar tracking moves, each taken whole by a clip played once
/// that moves any of it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The neck and head
    Head,
    /// The hips, spine and legs (a tracked head's place moves them all)
    Body,
    /// Shoulder to hand: 0 the left, 1 the right
    Arm(usize),
    Fingers(usize),
}

impl Taken {
    /// Which of them a bone is of (None: tracking doesn't move it)
    pub fn of(bone: &str) -> Option<Taken> {
        match bone {
            "Neck" | "Head" => return Some(Taken::Head),
            "Hips" | "Spine" | "Spine1" | "Spine2" => return Some(Taken::Body),
            _ => {}
        }
        let (side, part) = match (bone.strip_prefix("Left"), bone.strip_prefix("Right")) {
            (Some(p), _) => (0, p),
            (_, Some(p)) => (1, p),
            _ => return None,
        };
        match part {
            "UpLeg" | "Leg" | "Foot" => Some(Taken::Body),
            "Shoulder" | "Arm" | "ForeArm" | "Hand" => Some(Taken::Arm(side)),
            p if ["HandThumb", "HandIndex", "HandMiddle", "HandRing", "HandPinky"].iter().any(|f| p.starts_with(f)) => Some(Taken::Fingers(side)),
            _ => None,
        }
    }
}

/// The parts of the face a shape key is of: (the mouth, the eyes and brows)
pub fn face_parts(key: &str) -> (bool, bool) {
    let k = key.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| k.contains(w));
    let whole = k.starts_with("fcl_all");
    (whole || has(&["mouth", "jaw", "mth", "cheek", "tongue"]), whole || has(&["eye", "brow", "brw"]))
}

/// What a clip moves. Blender keys every bone, moved or not: one that never
/// leaves its rest isn't moved by it, and stays with the tracking.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    parts: Vec<Taken>,
    /// Shape keys (morph_names' places)
    keys: Vec<usize>,
    mouth: bool,
    eyes: bool,
}

impl Moves {
    pub fn of(model: &Model, clip: &Clip) -> Moves {
        let mut out = Moves::default();
        for c in &clip.channels {
            if let Values::Weights { targets, values } = &c.values {
                for (t, m) in targets.iter().enumerate() {
                    let Some(m) = *m else { continue };
                    if !out.keys.contains(&m) && values.iter().skip(t).step_by(targets.len()).any(|v| v.abs() > 0.01) {
                        out.keys.push(m);
                        let (mouth, eyes) = model.morph_names.get(m).map_or((false, false), |n| face_parts(n));
                        out.mouth |= mouth;
                        out.eyes |= eyes;
                    }
                }
                continue;
            }
            let Some(node) = model.nodes.get(c.node) else { continue };
            let Some(part) = Taken::of(&node.name).filter(|p| !out.parts.contains(p)) else { continue };
            let moved = match &c.values {
                Values::Rotation(v) => v.iter().any(|q| q.angle_between(node.rotation) > 0.02),
                // (against the bone's own length: a skeleton may be in centimetres)
                Values::Translation(v) => v.iter().any(|p| (*p - node.translation).length() > node.translation.length() * 0.01 + 1e-4),
                _ => false,
            };
            if moved {
                out.parts.push(part);
            }
        }
        out
    }
}

/// A clip playing: which, how far in, how much of it shows
#[derive(Clone, Copy, Debug)]
struct Layer {
    clip: usize,
    time: f32,
    weight: f32,
    /// Fading out (the once clip ended or was stopped; the loop changed)
    leaving: bool,
}

impl Layer {
    fn new(clip: usize) -> Layer {
        Layer { clip, time: 0.0, weight: 0.0, leaving: false }
    }

    fn fade(&mut self, dt: f32) {
        let d = dt / FADE;
        self.weight = if self.leaving { (self.weight - d).max(0.0) } else { (self.weight + d).min(1.0) };
    }
}

/// What the source, the procedure and the dock ask of an avatar's player,
/// and what it says back
#[derive(Default)]
pub struct Control {
    /// The looping clip's name ("" = the idle motion): the source's setting
    pub loop_clip: String,
    /// A clip to play once, taken by the player
    pub play: Option<String>,
    /// That clip takes all of the avatar's bones from the tracking (the head,
    /// body, arms, fingers), even those it doesn't move itself
    pub whole: bool,
    /// The user's choice (the source's setting): a clip played once takes the
    /// face too (mouth and eyes: no face tracking, no microphone), even when
    /// it doesn't move the face itself. Off: the face stays tracked unless the
    /// clip moves it
    pub take_face: bool,
    pub stop: bool,
    /// The avatar's clips
    pub clips: Vec<String>,
    /// (clip, the file it came from) for the Animation folder's
    pub files: Vec<(String, String)>,
    /// The clip playing once now, "" for none
    pub playing: String,
}

#[derive(Default)]
pub struct Player {
    /// The looping clip, and the one it replaced fading out
    base: Option<Layer>,
    old_base: Option<Layer>,
    once: Option<Layer>,
    /// What the clip playing once moves
    moves: Moves,
}

impl Player {
    /// Takes `control`'s requests, tells it what's playing
    pub fn sync(&mut self, model: &Model, control: &mut Control) {
        let find = |name: &str| model.clips.iter().position(|c| c.name == name);
        if control.clips.iter().map(String::as_str).ne(model.clips.iter().map(|c| c.name.as_str())) {
            control.clips = model.clips.iter().map(|c| c.name.clone()).collect();
            control.files = model.clips.iter().filter_map(|c| Some((c.name.clone(), c.file.clone()?))).collect();
        }
        // The setting left on its default: the avatar's default animation
        let wanted = match control.loop_clip.as_str() {
            "" => model.default_clip.as_deref().and_then(find),
            IDLE_ONLY => None,
            name => find(name),
        };
        if self.base.map(|b| b.clip) != wanted {
            if let Some(mut old) = self.base.take() {
                old.leaving = true;
                self.old_base = Some(old);
            }
            self.base = wanted.map(Layer::new);
        }
        if let Some(clip) = control.play.take().and_then(|n| find(&n)) {
            // Again from its start (a clip already showing doesn't fade in again)
            let weight = self.once.filter(|o| o.clip == clip).map(|o| o.weight).unwrap_or(0.0);
            self.once = Some(Layer { weight, ..Layer::new(clip) });
            self.moves = Moves::of(model, &model.clips[clip]);
            if std::mem::take(&mut control.whole) {
                self.moves.parts = vec![Taken::Head, Taken::Body, Taken::Arm(0), Taken::Arm(1), Taken::Fingers(0), Taken::Fingers(1)];
            }
            if control.take_face {
                self.moves.mouth = true;
                self.moves.eyes = true;
            }
        }
        if std::mem::take(&mut control.stop) {
            if let Some(o) = self.once.as_mut() {
                o.leaving = true;
            }
        }
        control.playing = self.once.filter(|o| !o.leaving).map(|o| model.clips[o.clip].name.clone()).unwrap_or_default();
    }

    /// `dt` seconds later
    pub fn step(&mut self, model: &Model, dt: f32) {
        for layer in [&mut self.base, &mut self.old_base] {
            if let Some(l) = layer.as_mut() {
                let d = model.clips[l.clip].duration;
                l.time = if d > 0.0 { (l.time + dt) % d } else { 0.0 };
                l.fade(dt);
            }
        }
        if self.old_base.is_some_and(|l| l.weight <= 0.0) {
            self.old_base = None;
        }
        if let Some(o) = self.once.as_mut() {
            let d = model.clips[o.clip].duration;
            o.time = (o.time + dt).min(d);
            // Fading out as it ends
            if o.time >= d - FADE {
                o.leaving = true;
            }
            o.fade(dt);
            if o.leaving && o.weight <= 0.0 {
                self.once = None;
            }
        }
    }

    /// The clips over `pose` (just reset to rest); how much they replace the
    /// idle motion (0..1)
    pub fn apply(&self, model: &Model, pose: &mut Pose) -> f32 {
        let mut shown = 0.0f32;
        for l in [self.old_base, self.base, self.once].into_iter().flatten() {
            let clip = &model.clips[l.clip];
            clip.apply(pose, l.time, l.weight);
            // A face-only clip (shape keys) leaves the idle body motion alone
            if clip.channels.iter().any(|c| !matches!(c.values, Values::Weights { .. })) {
                shown = shown.max(l.weight);
            }
        }
        shown
    }

    /// How much of `part` the clip playing once has taken from the tracking (0..1)
    pub fn taken(&self, part: Taken) -> f32 {
        self.once.filter(|_| self.moves.parts.contains(&part)).map_or(0.0, |o| o.weight)
    }

    /// How much of the face it has taken: (the mouth, the eyes and brows)
    pub fn taken_face(&self) -> (f32, f32) {
        let w = self.once.map_or(0.0, |o| o.weight);
        (if self.moves.mouth { w } else { 0.0 }, if self.moves.eyes { w } else { 0.0 })
    }

    /// The clip playing once moves both arms (nothing is held during it)
    pub fn busy_arms(&self) -> bool {
        self.once.is_some_and(|o| !o.leaving) && (0..2).all(|s| self.moves.parts.contains(&Taken::Arm(s)))
    }

    /// The clip playing once drives this shape key itself
    pub fn drives(&self, key: usize) -> bool {
        self.once.is_some() && self.moves.keys.contains(&key)
    }

    /// The clips' shape keys over `morph`: the looping one's where it's the
    /// stronger; the ones the clip played once moves, in place of what's there
    pub fn apply_shapes(&self, model: &Model, morph: &mut [f32]) {
        for l in [self.old_base, self.base].into_iter().flatten() {
            model.clips[l.clip].apply_shapes(morph, l.time, l.weight);
        }
        if let Some(o) = self.once {
            let mut own = vec![0.0; morph.len()];
            model.clips[o.clip].apply_shapes(&mut own, o.time, 1.0);
            for &k in &self.moves.keys {
                if let (Some(w), Some(v)) = (morph.get_mut(k), own.get(k)) {
                    *w += (v - *w) * o.weight;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_and_held_at_the_ends() {
        let t = [0.0, 1.0, 3.0];
        assert_eq!(keys(&t, -1.0, false), (0, 0, 0.0));
        assert_eq!(keys(&t, 0.5, false), (0, 1, 0.5));
        assert_eq!(keys(&t, 2.0, false), (1, 2, 0.5));
        assert_eq!(keys(&t, 2.0, true), (1, 2, 0.0));
        assert_eq!(keys(&t, 9.0, false), (2, 2, 0.0));
    }

    fn model_with(clips: Vec<Clip>) -> Model {
        Model {
            name: "test".into(),
            tiles: Vec::new(),
            primitives: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            min: Vec3::ZERO,
            max: Vec3::ONE,
            nodes: vec![crate::model::Node {
                name: "Hips".into(),
                parent: None,
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
                extras: Value::Null,
            }],
            order: vec![0],
            skins: Vec::new(),
            morph_names: Vec::new(),
            default_clip: None,
            clips,
        }
    }

    #[test]
    fn a_clip_loops_over_its_own_span() {
        // Exported from frame 1: keys at 1/24, 2/24, 3/24 s, shape 0 then 1 then 2, held
        let f = 1.0 / 24.0;
        let clip = Clip {
            name: "Flipbook".into(),
            contacts: Vec::new(),
            file: None,
            start: f,
            duration: 2.0 * f,
            channels: vec![Channel {
                node: 0,
                times: vec![f, 2.0 * f, 3.0 * f],
                values: Values::Weights { targets: vec![Some(0), Some(1), Some(2)], values: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] },
                step: true,
            }],
        };
        let shown = |t: f32| {
            let mut m = [0.0f32; 3];
            clip.apply_shapes(&mut m, t, 1.0);
            m.iter().position(|w| *w > 0.5)
        };
        // From its start: its first key at once, the next a frame later
        assert_eq!(shown(0.0), Some(0));
        assert_eq!(shown(0.5 * f), Some(0));
        assert_eq!(shown(1.5 * f), Some(1));
        assert_eq!(shown(2.0 * f - 1e-4), Some(1));
    }

    fn lift(name: &str, duration: f32) -> Clip {
        Clip {
            name: name.into(),
            contacts: Vec::new(),
            file: None,
            start: 0.0,
            duration,
            channels: vec![Channel { node: 0, times: vec![0.0, duration], values: Values::Translation(vec![Vec3::Y, Vec3::Y]), step: false }],
        }
    }

    #[test]
    fn the_avatars_default_animation_loops_unless_another_or_the_idle_is_chosen() {
        let mut model = model_with(vec![lift("Breathe", 1.0), lift("Dance", 1.0)]);
        model.default_clip = Some("Breathe".into());
        let looping = |model: &Model, setting: &str| {
            let (mut player, mut control) = (Player::default(), Control { loop_clip: setting.into(), ..Default::default() });
            player.sync(model, &mut control);
            player.base.map(|b| model.clips[b.clip].name.clone())
        };
        assert_eq!(looping(&model, "").as_deref(), Some("Breathe"), "the setting on its default: the avatar's default");
        assert_eq!(looping(&model, "Dance").as_deref(), Some("Dance"));
        assert_eq!(looping(&model, IDLE_ONLY), None, "the idle motion only");
        model.default_clip = None;
        assert_eq!(looping(&model, ""), None, "no default: the idle motion");
    }

    #[test]
    fn a_once_clip_fades_in_plays_and_goes_back() {
        let model = model_with(vec![lift("Jump", 1.0)]);
        let mut player = Player::default();
        let mut control = Control { play: Some("Jump".into()), ..Default::default() };
        player.sync(&model, &mut control);
        assert_eq!(control.clips, vec!["Jump".to_string()]);
        assert_eq!(control.playing, "Jump");
        let mut pose = Pose::rest(&model);
        let mut shown = Vec::new();
        for _ in 0..90 {
            player.step(&model, 1.0 / 60.0);
            pose.reset(&model);
            shown.push(player.apply(&model, &mut pose));
        }
        // Up, all the way, then back down after its second
        assert!(shown[3] > 0.0 && shown[3] < 1.0);
        assert_eq!(shown[30], 1.0);
        assert_eq!(*shown.last().unwrap(), 0.0);
        assert_eq!(pose.translation[0], Vec3::ZERO);
        player.sync(&model, &mut control);
        assert_eq!(control.playing, "");
    }

    #[test]
    fn bones_and_keys_belong_to_what_tracking_moves() {
        assert_eq!(Taken::of("Head"), Some(Taken::Head));
        assert_eq!(Taken::of("RightLeg"), Some(Taken::Body));
        assert_eq!(Taken::of("LeftHand"), Some(Taken::Arm(0)));
        assert_eq!(Taken::of("RightHandIndex2"), Some(Taken::Fingers(1)));
        assert_eq!(Taken::of("Hair_1"), None);
        assert_eq!(face_parts("jawOpen"), (true, false));
        assert_eq!(face_parts("Fcl_BRW_Angry"), (false, true));
        assert_eq!(face_parts("Fcl_ALL_Joy"), (true, true));
        assert_eq!(face_parts("Hat"), (false, false));
    }

    #[test]
    fn a_bone_keyed_at_its_rest_isnt_moved() {
        let mut still = lift("Still", 1.0);
        still.channels[0].values = Values::Translation(vec![Vec3::ZERO, Vec3::ZERO]);
        let model = model_with(vec![still, lift("Jump", 1.0)]);
        let taken = |name: &str| {
            let (mut player, mut control) = (Player::default(), Control { play: Some(name.into()), ..Default::default() });
            player.sync(&model, &mut control);
            for _ in 0..30 {
                player.step(&model, 1.0 / 60.0);
            }
            player.taken(Taken::Body)
        };
        assert_eq!(taken("Still"), 0.0);
        assert_eq!(taken("Jump"), 1.0);
    }

    #[test]
    fn a_once_clip_s_shape_keys_replace_the_tracked_ones() {
        let mut clip = lift("Smile", 1.0);
        // The first key goes to 0.2, the second is keyed but never moves
        clip.channels[0].values = Values::Weights { targets: vec![Some(0), Some(1)], values: vec![0.2, 0.0, 0.2, 0.0] };
        let mut model = model_with(vec![clip]);
        model.morph_names = vec!["mouthSmile".into(), "eyeBlink".into()];
        let (mut player, mut control) = (Player::default(), Control { play: Some("Smile".into()), ..Default::default() });
        player.sync(&model, &mut control);
        for _ in 0..30 {
            player.step(&model, 1.0 / 60.0);
        }
        let mut morph = [0.9, 0.7];
        player.apply_shapes(&model, &mut morph);
        assert!((morph[0] - 0.2).abs() < 1e-6 && morph[1] == 0.7, "{morph:?}");
        assert_eq!(player.taken_face(), (1.0, 0.0));
    }

    #[test]
    fn the_loop_keeps_going_and_unknown_clips_are_ignored() {
        let model = model_with(vec![lift("Idle", 0.5)]);
        let mut player = Player::default();
        let mut control = Control { loop_clip: "Idle".into(), play: Some("Nope".into()), ..Default::default() };
        player.sync(&model, &mut control);
        assert_eq!(control.playing, "");
        // Played whole: it has all of the bones, moved or not; the face only
        // when the user lets clips take it
        let long = model_with(vec![lift("Idle", 2.0)]);
        let mut whole = Player::default();
        let mut asked = Control { play: Some("Idle".into()), whole: true, ..Default::default() };
        whole.sync(&long, &mut asked);
        assert!(!asked.whole, "taken");
        for _ in 0..60 {
            whole.step(&long, 1.0 / 60.0);
        }
        assert!(whole.taken(Taken::Fingers(1)) > 0.99 && whole.taken(Taken::Head) > 0.99);
        assert_eq!(whole.taken_face(), (0.0, 0.0), "the face stays the user's");
        asked.play = Some("Idle".into());
        asked.take_face = true;
        whole.sync(&long, &mut asked);
        assert_eq!(whole.taken_face(), (1.0, 1.0), "the user lets clips take the face");
        let mut pose = Pose::rest(&model);
        let mut shown = 0.0;
        for _ in 0..120 {
            player.step(&model, 1.0 / 60.0);
            pose.reset(&model);
            shown = player.apply(&model, &mut pose);
        }
        assert_eq!(shown, 1.0);
        assert!((pose.translation[0] - Vec3::Y).length() < 1e-6);
        // Back to the idle motion: faded out
        control.loop_clip.clear();
        player.sync(&model, &mut control);
        for _ in 0..30 {
            player.step(&model, 1.0 / 60.0);
        }
        pose.reset(&model);
        assert_eq!(player.apply(&model, &mut pose), 0.0);
    }
}
