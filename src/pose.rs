//! A pose of the avatar's skeleton, and its mesh skinned to it: on the GPU
//! (pose_gpu: the node matrices, and only the vertices shape keys or a liquid
//! changed; puppet.effect skins them), or on the CPU (skin: the prefabs, the
//! controller, tests). Everything is in the avatar's own space (glTF: Y up,
//! facing +Z, its left at +X).

use glam::{Mat4, Quat, Vec3};

use crate::model::{Binding, Model};

#[derive(Clone)]
pub struct Pose {
    pub translation: Vec<Vec3>,
    pub rotation: Vec<Quat>,
    pub scale: Vec<Vec3>,
    /// Each node's matrix in the avatar's space (update_world)
    pub world: Vec<Mat4>,
}

impl Pose {
    pub fn rest(model: &Model) -> Pose {
        let mut pose = Pose {
            translation: model.nodes.iter().map(|n| n.translation).collect(),
            rotation: model.nodes.iter().map(|n| n.rotation).collect(),
            scale: model.nodes.iter().map(|n| n.scale).collect(),
            world: vec![Mat4::IDENTITY; model.nodes.len()],
        };
        pose.update_world(model);
        pose
    }

    /// Back to the rest pose (world not updated)
    pub fn reset(&mut self, model: &Model) {
        for (i, n) in model.nodes.iter().enumerate() {
            self.translation[i] = n.translation;
            self.rotation[i] = n.rotation;
            self.scale[i] = n.scale;
        }
    }

    pub fn local(&self, i: usize) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale[i], self.rotation[i], self.translation[i])
    }

    /// Node `i`'s world matrix from its parent's (which must be current)
    pub fn update_node(&mut self, model: &Model, i: usize) {
        let parent = model.nodes[i].parent.map(|p| self.world[p]).unwrap_or(Mat4::IDENTITY);
        self.world[i] = parent * self.local(i);
    }

    pub fn update_world(&mut self, model: &Model) {
        for &i in &model.order {
            self.update_node(model, i);
        }
    }

    /// Where node `i` is (its world matrix must be current)
    pub fn position(&self, i: usize) -> Vec3 {
        self.world[i].w_axis.truncate()
    }

    /// Node `i`'s parent's rotation in the avatar's space
    pub fn parent_rotation(&self, model: &Model, i: usize) -> Quat {
        model.nodes[i].parent.map(|p| self.world_rotation(p)).unwrap_or(Quat::IDENTITY)
    }

    pub fn world_rotation(&self, i: usize) -> Quat {
        let (_, r, _) = self.world[i].to_scale_rotation_translation();
        r.normalize()
    }

    /// Turns node `i` by `by`, given in the avatar's space, about its own
    /// position (its parent's world matrix must be current)
    pub fn rotate_in_world(&mut self, model: &Model, i: usize, by: Quat) {
        let parent = self.parent_rotation(model, i);
        self.rotation[i] = (parent.inverse() * by * parent * self.rotation[i]).normalize();
    }
}

/// `normal` moved by `m` as a surface's normal moves: by the inverse
/// transpose, so a part scaled unevenly (taller than wide, kept unapplied in
/// Blender) still has normals square to its surface
#[cfg(test)]
#[test]
fn a_stretched_part_keeps_its_normals_square() {
    // A slope (normal up and out) on a part three times taller than wide:
    // the surface gets steeper, so its normal tips toward the side
    let m = Mat4::from_scale(Vec3::new(1.0, 3.0, 1.0));
    let n = turn_normal(&m, Vec3::new(1.0, 1.0, 0.0).normalize());
    let along = m.transform_vector3(Vec3::new(-1.0, 1.0, 0.0)); // a line on the surface, stretched
    assert!(n.dot(along).abs() < 1e-5, "{n}");
    // Mirrored (a negative scale): still the outside
    let mirror = turn_normal(&Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)), Vec3::X);
    assert!((mirror - Vec3::NEG_X).length() < 1e-6);
}

pub fn turn_normal(m: &Mat4, normal: Vec3) -> Vec3 {
    let m3 = glam::Mat3::from_mat4(*m);
    // Scaled the same every way (nearly every bone): the matrix itself does
    let (a, b, c) = (m3.x_axis.length_squared(), m3.y_axis.length_squared(), m3.z_axis.length_squared());
    let even = (a - b).abs() <= 1e-3 * a.max(b) && (a - c).abs() <= 1e-3 * a.max(c) && m3.x_axis.dot(m3.y_axis).abs() <= 1e-3 * a.max(b) && m3.x_axis.dot(m3.z_axis).abs() <= 1e-3 * a.max(c) && m3.y_axis.dot(m3.z_axis).abs() <= 1e-3 * b.max(c);
    let det = if even { 0.0 } else { m3.determinant() };
    let n = if !even && det.abs() > 1e-12 { m3.inverse().transpose() * normal } else { m3 * normal };
    n.normalize_or(Vec3::Y)
}

/// Every primitive's vertices skinned to `pose` (its world matrices must be
/// current), as the GPU takes them: [x, y, z, 0]
pub fn skin(model: &Model, pose: &Pose, morph: &[f32], points: &mut [Vec<[f32; 4]>], normals: &mut [Vec<[f32; 4]>]) {
    skin_world(model, &pose.world, morph, points, normals);
}

/// The same from a pose's node matrices (`world`)
pub fn skin_world(model: &Model, world: &[Mat4], morph: &[f32], points: &mut [Vec<[f32; 4]>], normals: &mut [Vec<[f32; 4]>]) {
    let started = std::time::Instant::now();
    let joints = joint_matrices(model, world);
    let empty_key = model.morph(crate::water::EMPTY_KEY);
    for k in 0..model.primitives.len() {
        skin_prim(model, k, &joints, world, morph, empty_key, &mut points[k], &mut normals[k]);
    }
    crate::timing::section("skin (CPU)", started.elapsed());
}

/// Each skin's joint matrices for node matrices `world`
fn joint_matrices(model: &Model, world: &[Mat4]) -> Vec<Vec<Mat4>> {
    model.skins.iter().map(|s| s.joints.iter().zip(&s.inverse_bind).map(|(&j, ib)| world[j] * *ib).collect()).collect()
}

/// Primitive `k`'s own vertices (before its skin or node places them) when
/// its shape keys or its liquid change them; None: as it was made
fn own_vertices(model: &Model, k: usize, morph: &[f32], empty_key: Option<usize>) -> Option<(Vec<Vec3>, Vec<Vec3>)> {
    let prim = &model.primitives[k];
    let water = model.materials.get(prim.material).and_then(|m| m.water);
    // Its shape keys at work: what they add to its unposed positions
    let shaped: Option<Vec<Vec3>> = prim.morphs.iter().any(|m| Some(m.name) != empty_key && morph.get(m.name).is_some_and(|w| w.abs() > 1e-4)).then(|| {
        let mut add = vec![Vec3::ZERO; prim.positions.len()];
        for m in &prim.morphs {
            if Some(m.name) == empty_key {
                continue;
            }
            let w = morph.get(m.name).copied().unwrap_or(0.0);
            if w.abs() > 1e-4 {
                for (i, d) in &m.deltas {
                    add[*i as usize] += Vec3::from(*d) * w;
                }
            }
        }
        add
    });
    if shaped.is_none() && water.is_none() {
        return None;
    }
    let (own_p, own_n) = match &prim.binding {
        Binding::Skin { positions, normals, .. } | Binding::Node { positions, normals, .. } => (positions, normals),
    };
    let p: Vec<Vec3> = own_p.iter().enumerate().map(|(i, v)| Vec3::from(*v) + shaped.as_ref().map_or(Vec3::ZERO, |a| a[i])).collect();
    let n: Vec<Vec3> = own_n.iter().map(|v| Vec3::from(*v)).collect();
    // A liquid: laid onto its level, its waves (its own space, before it's placed)
    Some(match water {
        Some(w) => {
            let empty = empty_key.and_then(|e| morph.get(e)).copied().unwrap_or(0.0);
            crate::water::surface(&w, &p, &n, empty, crate::water::now())
        }
        None => (p, n),
    })
}

/// Primitive `k` skinned (`joints`: joint_matrices) into `out_p`, `out_n`
#[allow(clippy::too_many_arguments)]
fn skin_prim(model: &Model, k: usize, joints: &[Vec<Mat4>], world: &[Mat4], morph: &[f32], empty_key: Option<usize>, out_p: &mut [[f32; 4]], out_n: &mut [[f32; 4]]) {
    let prim = &model.primitives[k];
    let own = own_vertices(model, k, morph, empty_key);
    let at = |i: usize, made: &[f32; 3]| own.as_ref().map_or(Vec3::from(*made), |(p, _)| p[i]);
    let facing = |i: usize, made: &[f32; 3]| own.as_ref().map_or(Vec3::from(*made), |(_, n)| n[i]);
    match &prim.binding {
        Binding::Skin { skin, positions, normals, joints: js, weights } => {
            let jm = &joints[*skin];
            for i in 0..positions.len() {
                let mut m = Mat4::ZERO;
                for c in 0..4 {
                    let w = weights[i][c];
                    if w > 0.0 {
                        if let Some(j) = jm.get(js[i][c] as usize) {
                            m += *j * w;
                        }
                    }
                }
                let p = m.transform_point3(at(i, &positions[i]));
                let n = turn_normal(&m, facing(i, &normals[i]));
                out_p[i] = [p.x, p.y, p.z, 0.0];
                out_n[i] = [n.x, n.y, n.z, 0.0];
            }
        }
        Binding::Node { node, positions, normals } => {
            let m = world[*node];
            for i in 0..positions.len() {
                let p = m.transform_point3(at(i, &positions[i]));
                let n = turn_normal(&m, facing(i, &normals[i]));
                out_p[i] = [p.x, p.y, p.z, 0.0];
                out_n[i] = [n.x, n.y, n.z, 0.0];
            }
        }
    }
}

/// The bones one primitive skinned on the GPU may use (puppet.effect's `bones`)
pub const MAX_BONES: usize = 128;

/// A primitive skinned on the GPU: the bones its vertices use, numbered from
/// 0 (each one's node and inverse bind matrix), and each vertex's bones (by
/// those numbers) and weights. A primitive on one node: that node, weight 1
pub struct Palette {
    pub nodes: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
    pub joints: Vec<[f32; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Shared with the model's other primitives of the same group, the same
    /// palette for all of them: ALL_OF_IT (the whole model's), or a skin's
    /// number (that skin's)
    pub group: Option<usize>,
}

/// Palette::group of a palette with every bone of the model
pub const ALL_OF_IT: usize = usize::MAX;

/// Every bone the model's primitives are on, in one palette, when they fit
/// in MAX_BONES: each skin's joints (in its own order, from where it starts),
/// and each node a primitive is on by itself
struct Shared {
    nodes: Vec<usize>,
    inverse_bind: Vec<Mat4>,
    /// Where each skin's joints start (by its number; None: no primitive on it)
    skin_start: Vec<Option<usize>>,
    node_at: std::collections::HashMap<usize, usize>,
}

fn shared(model: &Model) -> Option<Shared> {
    let mut sh = Shared { nodes: Vec::new(), inverse_bind: Vec::new(), skin_start: vec![None; model.skins.len()], node_at: std::collections::HashMap::new() };
    for prim in &model.primitives {
        match &prim.binding {
            Binding::Skin { skin, .. } => {
                let s = model.skins.get(*skin)?;
                if s.inverse_bind.len() < s.joints.len() {
                    return None;
                }
                if sh.skin_start[*skin].is_none() {
                    sh.skin_start[*skin] = Some(sh.nodes.len());
                    sh.nodes.extend_from_slice(&s.joints);
                    sh.inverse_bind.extend_from_slice(&s.inverse_bind[..s.joints.len()]);
                }
            }
            Binding::Node { node, .. } => {
                if !sh.node_at.contains_key(node) {
                    sh.node_at.insert(*node, sh.nodes.len());
                    sh.nodes.push(*node);
                    sh.inverse_bind.push(Mat4::IDENTITY);
                }
            }
        }
        if sh.nodes.len() > MAX_BONES {
            return None;
        }
    }
    Some(sh)
}

/// Primitive `k`'s palette; None when it uses more than MAX_BONES bones (it's
/// skinned on the CPU). Every bone of the model when they fit, so all its
/// primitives share one palette (sent to the GPU once for all of them, not
/// again for each); else its skin's, when that fits (shared by the
/// primitives on that skin); else the bones this primitive uses. Each
/// vertex has the same bones and weights every way, only numbered otherwise
pub fn palette(model: &Model, k: usize) -> Option<Palette> {
    let prim = &model.primitives[k];
    // Every bone of the model
    if let Some(sh) = shared(model) {
        let (joints, weights) = match &prim.binding {
            Binding::Node { node, positions, .. } => (vec![[sh.node_at[node] as f32, 0.0, 0.0, 0.0]; positions.len()], vec![[1.0, 0.0, 0.0, 0.0]; positions.len()]),
            Binding::Skin { skin, joints, weights, .. } => renumbered(joints, weights, model.skins[*skin].joints.len(), sh.skin_start[*skin].unwrap_or(0)),
        };
        return Some(Palette { nodes: sh.nodes, inverse_bind: sh.inverse_bind, joints, weights, group: Some(ALL_OF_IT) });
    }
    // Its skin's
    if let Binding::Skin { skin, joints, weights, .. } = &prim.binding
        && let Some(s) = model.skins.get(*skin).filter(|s| s.joints.len() <= MAX_BONES && s.inverse_bind.len() >= s.joints.len())
    {
        let (joints, weights) = renumbered(joints, weights, s.joints.len(), 0);
        return Some(Palette { nodes: s.joints.clone(), inverse_bind: s.inverse_bind[..s.joints.len()].to_vec(), joints, weights, group: Some(*skin) });
    }
    own_palette(model, k)
}

/// A skin's joints and weights as a palette with its `count` joints from
/// `start` on numbers them (a joint the skin hasn't counts for nothing, as
/// on the CPU)
fn renumbered(joints: &[[u16; 4]], weights: &[[f32; 4]], count: usize, start: usize) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    joints
        .iter()
        .zip(weights)
        .map(|(j, w)| {
            let (mut lj, mut lw) = ([0.0f32; 4], [0.0f32; 4]);
            for c in 0..4 {
                if w[c] > 0.0 && (j[c] as usize) < count {
                    lj[c] = (start + j[c] as usize) as f32;
                    lw[c] = w[c];
                }
            }
            (lj, lw)
        })
        .unzip()
}

/// The bones primitive `k` uses, numbered from 0: a palette of its own
/// (None past MAX_BONES)
fn own_palette(model: &Model, k: usize) -> Option<Palette> {
    match &model.primitives[k].binding {
        Binding::Node { node, positions, .. } => Some(Palette { nodes: vec![*node], inverse_bind: vec![Mat4::IDENTITY], joints: vec![[0.0; 4]; positions.len()], weights: vec![[1.0, 0.0, 0.0, 0.0]; positions.len()], group: None }),
        Binding::Skin { skin, joints, weights, .. } => {
            let s = model.skins.get(*skin)?;
            let mut number: std::collections::HashMap<u16, usize> = std::collections::HashMap::new();
            let (mut nodes, mut inverse_bind) = (Vec::new(), Vec::new());
            let mut out_j = Vec::with_capacity(joints.len());
            let mut out_w = Vec::with_capacity(joints.len());
            for (j, w) in joints.iter().zip(weights) {
                let (mut lj, mut lw) = ([0.0f32; 4], [0.0f32; 4]);
                for c in 0..4 {
                    // (A joint the skin hasn't counts for nothing, as on the CPU)
                    if w[c] > 0.0 && (j[c] as usize) < s.joints.len() {
                        let next = nodes.len();
                        let n = *number.entry(j[c]).or_insert_with(|| {
                            nodes.push(s.joints[j[c] as usize]);
                            inverse_bind.push(s.inverse_bind[j[c] as usize]);
                            next
                        });
                        lj[c] = n as f32;
                        lw[c] = w[c];
                    }
                }
                out_j.push(lj);
                out_w.push(lw);
            }
            (nodes.len() <= MAX_BONES).then_some(Palette { nodes, inverse_bind, joints: out_j, weights: out_w, group: None })
        }
    }
}

/// A primitive's vertices for the GPU: positions and normals, [x, y, z, 0]
pub type Vertices = (Vec<[f32; 4]>, Vec<[f32; 4]>);

/// A pose as the GPU draws it (render.rs): the skeleton's node matrices (the
/// GPU skins with them), and the vertices that changed since it last took
/// them: a primitive's own (before its bones place them) when its shape keys
/// or its liquid moved them, or all of it skinned for one with too many bones
pub struct Posed {
    pub world: Vec<Mat4>,
    pub morph: Vec<f32>,
    pub vertices: Vec<Option<Vertices>>,
    /// Each primitive's shape key weights as last sent (None: none sent yet)
    sent: Vec<Option<Vec<f32>>>,
    /// Each primitive skinned on the CPU (more bones than MAX_BONES)
    pub cpu: Vec<bool>,
}

/// What the GPU takes of a Posed for a frame (Posed::frame)
pub struct PoseFrame {
    pub world: Vec<Mat4>,
    /// Over all of it (a Character placed in its Puppet's picture)
    pub root: Mat4,
    pub vertices: Vec<Option<Vertices>>,
}

impl Posed {
    /// At rest, nothing to send (the GPU's meshes are made as the model is)
    pub fn new(model: &Model) -> Posed {
        let n = model.primitives.len();
        Posed {
            world: Pose::rest(model).world,
            morph: vec![0.0; model.morph_names.len()],
            vertices: vec![None; n],
            sent: vec![None; n],
            cpu: (0..n).map(|k| palette(model, k).is_none()).collect(),
        }
    }

    /// The pose and the vertices that changed, taken (placed by `root`)
    pub fn frame(&mut self, root: Mat4) -> PoseFrame {
        PoseFrame { world: self.world.clone(), root, vertices: self.vertices.iter_mut().map(Option::take).collect() }
    }

    /// The GPU's meshes made again (as the model is): what's shaped is sent again
    pub fn resend(&mut self) {
        self.sent.iter_mut().for_each(|s| *s = None);
    }

    /// Every primitive skinned on the CPU as last posed (as the GPU draws it)
    pub fn skinned(&self, model: &Model) -> (Vec<Vec<[f32; 4]>>, Vec<Vec<[f32; 4]>>) {
        let mut points: Vec<Vec<[f32; 4]>> = model.primitives.iter().map(|p| vec![[0.0; 4]; p.positions.len()]).collect();
        let mut normals = points.clone();
        skin_world(model, &self.world, &self.morph, &mut points, &mut normals);
        (points, normals)
    }
}

/// `pose` (its world matrices current) and `morph` into `posed` for the GPU:
/// the vertices only where shape keys changed or a liquid moves (and all of
/// a primitive with too many bones)
pub fn pose_gpu(model: &Model, pose: &Pose, morph: &[f32], posed: &mut Posed) {
    let started = std::time::Instant::now();
    posed.world.clone_from(&pose.world);
    posed.morph.clear();
    posed.morph.extend_from_slice(morph);
    let empty_key = model.morph(crate::water::EMPTY_KEY);
    let mut joints: Option<Vec<Vec<Mat4>>> = None;
    for (k, prim) in model.primitives.iter().enumerate() {
        if posed.cpu[k] {
            let joints = joints.get_or_insert_with(|| joint_matrices(model, &pose.world));
            let mut v = (vec![[0.0; 4]; prim.positions.len()], vec![[0.0; 4]; prim.positions.len()]);
            skin_prim(model, k, joints, &pose.world, morph, empty_key, &mut v.0, &mut v.1);
            posed.vertices[k] = Some(v);
            continue;
        }
        let water = model.materials.get(prim.material).and_then(|m| m.water).is_some();
        let weights: Vec<f32> = prim.morphs.iter().filter(|m| Some(m.name) != empty_key).map(|m| morph.get(m.name).copied().unwrap_or(0.0)).collect();
        if !water {
            match &posed.sent[k] {
                Some(w) if *w == weights => continue,
                // As made (the GPU's mesh is): nothing to send
                None if weights.iter().all(|w| w.abs() <= 1e-4) => {
                    posed.sent[k] = Some(weights);
                    continue;
                }
                _ => {}
            }
        }
        posed.sent[k] = Some(weights);
        let four = |v: &[Vec3]| v.iter().map(|v| [v.x, v.y, v.z, 0.0]).collect::<Vec<_>>();
        posed.vertices[k] = Some(match own_vertices(model, k, morph, empty_key) {
            Some((p, n)) => (four(&p), four(&n)),
            None => match &prim.binding {
                Binding::Skin { positions, normals, .. } | Binding::Node { positions, normals, .. } => {
                    (positions.iter().map(|v| [v[0], v[1], v[2], 0.0]).collect(), normals.iter().map(|v| [v[0], v[1], v[2], 0.0]).collect())
                }
            },
        });
    }
    crate::timing::section("pose for the GPU", started.elapsed());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THEATER_PUPPET_GLB=<a Rig export> cargo test
    #[test]
    fn the_rest_pose_skins_to_the_loaded_mesh() {
        let Ok(path) = std::env::var("THEATER_PUPPET_GLB") else { return };
        let model = crate::model::load(std::path::Path::new(&path)).unwrap();
        let pose = Pose::rest(&model);
        let mut points: Vec<Vec<[f32; 4]>> = model.primitives.iter().map(|p| vec![[0.0; 4]; p.positions.len()]).collect();
        let mut normals = points.clone();
        let started = std::time::Instant::now();
        skin(&model, &pose, &[], &mut points, &mut normals);
        println!("skinned in {:?}", started.elapsed());
        let mut worst = 0f32;
        for (prim, pts) in model.primitives.iter().zip(&points) {
            for (a, b) in prim.positions.iter().zip(pts) {
                worst = worst.max((Vec3::from(*a) - Vec3::new(b[0], b[1], b[2])).length());
            }
        }
        assert!(worst < 1e-4, "rest pose drifts {worst}");

        // Arms down: the left hand goes down, the right one too
        let mut pose = Pose::rest(&model);
        let hand = model.node("LeftHand").unwrap();
        let before = pose.position(hand);
        let arm = model.node("LeftArm").unwrap();
        pose.rotate_in_world(&model, arm, Quat::from_rotation_z(-60f32.to_radians()));
        pose.update_world(&model);
        let after = pose.position(hand);
        println!("left hand {before:?} -> {after:?}");
        assert!(after.y < before.y - 0.2 && after.x < before.x);
    }

    /// The GPU's skinning (puppet.effect: a palette per primitive, the
    /// cofactors for normals) lands where the CPU's does, in any pose
    /// (THEATER_PUPPET_GLB=<a Rig export>)
    #[test]
    fn the_gpu_skins_as_the_cpu_does() {
        let Ok(path) = std::env::var("THEATER_PUPPET_GLB") else { return };
        let model = crate::model::load(std::path::Path::new(&path)).unwrap();
        let mut pose = Pose::rest(&model);
        for (name, deg) in [("LeftArm", -60f32), ("RightForeArm", 45.0), ("Head", 20.0), ("Spine1", 10.0)] {
            if let Some(n) = model.node(name) {
                pose.rotate_in_world(&model, n, Quat::from_rotation_z(deg.to_radians()) * Quat::from_rotation_x((deg * 0.5).to_radians()));
                pose.update_world(&model);
            }
        }
        let mut posed = Posed::new(&model);
        pose_gpu(&model, &pose, &vec![0.0; model.morph_names.len()], &mut posed);
        let (points, normals) = posed.skinned(&model);
        // The shader's normal: its cofactors, flipped when mirrored
        let shader_normal = |m: Mat4, n: Vec3| {
            let (a0, a1, a2) = (m.x_axis.truncate(), m.y_axis.truncate(), m.z_axis.truncate());
            let r = a1.cross(a2) * n.x + a2.cross(a0) * n.y + a0.cross(a1) * n.z;
            (if a0.dot(a1.cross(a2)) < 0.0 { -r } else { r }).normalize_or(Vec3::Y)
        };
        let (mut worst_p, mut worst_n, mut on_gpu) = (0f32, 0f32, 0);
        for k in 0..model.primitives.len() {
            let Some(pal) = palette(&model, k) else { continue };
            on_gpu += 1;
            let own = match &model.primitives[k].binding {
                Binding::Skin { positions, normals, .. } | Binding::Node { positions, normals, .. } => (positions, normals),
            };
            let bones: Vec<Mat4> = pal.nodes.iter().zip(&pal.inverse_bind).map(|(&n, ib)| pose.world[n] * *ib).collect();
            for i in 0..own.0.len() {
                let mut m = Mat4::ZERO;
                for c in 0..4 {
                    m += bones[pal.joints[i][c] as usize] * pal.weights[i][c];
                }
                let p = m.transform_point3(Vec3::from(own.0[i]));
                let n = shader_normal(m, Vec3::from(own.1[i]));
                worst_p = worst_p.max((p - Vec3::from_slice(&points[k][i][..3])).length());
                worst_n = worst_n.max((n - Vec3::from_slice(&normals[k][i][..3])).length());
            }
        }
        println!("{on_gpu} of {} primitives on the GPU; furthest apart {worst_p} m, normals {worst_n}", model.primitives.len());
        assert!(worst_p < 1e-4 && worst_n < 1e-3, "{worst_p} {worst_n}");
    }

    /// A palette shared by the whole model (or a skin) gives every vertex
    /// the very bones and weights its own palette gave it: for each joint
    /// it weighs, the same matrix to the bit, so the GPU skins it the same.
    /// The gamepad and the desk (parts each on its node), and
    /// THEATER_PUPPET_GLB's avatar when given
    #[test]
    fn shared_palettes_weigh_the_same_bones() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut paths = vec![root.join("controller/gamepad.glb"), root.join("controller/desk.glb")];
        if let Ok(p) = std::env::var("THEATER_PUPPET_GLB") {
            paths.push(p.into());
        }
        for path in paths {
            let model = crate::model::load(&path).unwrap();
            let mut pose = Pose::rest(&model);
            for (name, deg) in [("LeftArm", -60f32), ("Head", 20.0)] {
                if let Some(n) = model.node(name) {
                    pose.rotate_in_world(&model, n, Quat::from_rotation_z(deg.to_radians()));
                    pose.update_world(&model);
                }
            }
            let matrices = |p: &Palette| -> Vec<Mat4> { p.nodes.iter().zip(&p.inverse_bind).map(|(&n, ib)| pose.world[n] * *ib).collect() };
            let mut shared = 0;
            for k in 0..model.primitives.len() {
                let (own, new) = (own_palette(&model, k), palette(&model, k));
                // (On the GPU or the CPU as before)
                assert_eq!(own.is_some(), new.is_some(), "{} primitive {k}", path.display());
                let (Some(own), Some(new)) = (own, new) else { continue };
                shared += new.group.is_some() as usize;
                assert!(new.nodes.len() <= MAX_BONES);
                let (a, b) = (matrices(&own), matrices(&new));
                for i in 0..own.joints.len() {
                    for c in 0..4 {
                        assert_eq!(own.weights[i][c].to_bits(), new.weights[i][c].to_bits());
                        if own.weights[i][c] != 0.0 {
                            let (ma, mb) = (a[own.joints[i][c] as usize], b[new.joints[i][c] as usize]);
                            assert_eq!(ma.to_cols_array().map(f32::to_bits), mb.to_cols_array().map(f32::to_bits), "{} primitive {k} vertex {i}", path.display());
                        }
                    }
                }
            }
            println!("{}: {} primitives, {shared} on a shared palette", path.display(), model.primitives.len());
            // (The built-in GLBs share theirs; an avatar with more bones than
            // a palette holds keeps one per primitive, as before)
            if path.starts_with(root) {
                assert!(shared > 0, "{}", path.display());
            }
        }
    }
}
