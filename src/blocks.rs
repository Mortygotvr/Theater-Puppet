//! Where each vertex sits on its bone, for styles with big pixels (`pixels`,
//! styles.rs): the avatar at rest with its arms straight out along X and its
//! legs straight down along Y, whatever pose it was made in (an A-pose's arms
//! slope). A grid cut there (puppet.effect) runs along every limb and, fixed
//! on the mesh, moves and turns with it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use glam::{Mat4, Quat, Vec3};

use crate::model::{Binding, Model, Primitive};
use crate::pose::Pose;

/// Further than a big pixel's middle ever is (metres)
const FAR: f32 = 0.2;

/// The limbs' bones, each with the bone it runs to
const LIMBS: [(&str, &str); 8] = [
    ("LeftArm", "LeftForeArm"),
    ("LeftForeArm", "LeftHand"),
    ("RightArm", "RightForeArm"),
    ("RightForeArm", "RightHand"),
    ("LeftUpLeg", "LeftLeg"),
    ("LeftLeg", "LeftFoot"),
    ("RightUpLeg", "RightLeg"),
    ("RightLeg", "RightFoot"),
];

/// Each node's move from where it rests to where its limb is straight (its
/// children go with it: a hand with its forearm)
pub fn straighten(model: &Model) -> Vec<Mat4> {
    let rest = Pose::rest(model);
    let mut turn = vec![Quat::IDENTITY; model.nodes.len()];
    let mut out = vec![Mat4::IDENTITY; model.nodes.len()];
    let limbs: Vec<(usize, usize)> = LIMBS.iter().filter_map(|(a, b)| Some((model.node(a)?, model.node(b)?))).collect();
    for &i in &model.order {
        let (parent_turn, parent) = model.nodes[i].parent.map_or((Quat::IDENTITY, Mat4::IDENTITY), |p| (turn[p], out[p]));
        let along = limbs.iter().find(|(a, _)| *a == i).and_then(|(a, b)| (rest.position(*b) - rest.position(*a)).try_normalize());
        // An arm goes out to its side, a leg down
        turn[i] = along.map_or(parent_turn, |d| {
            let axis = if d.y.abs() > 0.9 || model.nodes[i].name.contains("Leg") { Vec3::new(0.0, d.y.signum(), 0.0) } else { Vec3::new(d.x.signum(), 0.0, 0.0) };
            Quat::from_rotation_arc(d, axis)
        });
        let at = rest.position(i);
        out[i] = Mat4::from_translation(parent.transform_point3(at)) * Mat4::from_quat(turn[i]) * Mat4::from_translation(-at);
    }
    out
}

/// How far each of `p`'s vertices is from the nearest edge of its texture's
/// piece, or of the mesh (metres along the mesh; FAR at most)
fn to_seam(p: &Primitive) -> Vec<f32> {
    // A vertex split for its normal only isn't at a seam: one per place and UV
    let mut ids: HashMap<([u32; 3], [u32; 2]), usize> = HashMap::new();
    let id: Vec<usize> = (0..p.positions.len())
        .map(|v| {
            let next = ids.len();
            // (+ 0.0: -0 is 0)
            *ids.entry((p.positions[v].map(|x| (x + 0.0).to_bits()), p.uvs.get(v).copied().unwrap_or_default().map(|x| (x + 0.0).to_bits()))).or_insert(next)
        })
        .collect();
    let mut at = vec![Vec3::ZERO; ids.len()];
    for (v, i) in id.iter().enumerate() {
        at[*i] = Vec3::from(p.positions[v]);
    }
    let mut edges: HashMap<(usize, usize), u32> = HashMap::new();
    for t in p.indices.chunks_exact(3) {
        let t = [t[0], t[1], t[2]].map(|v| id[v as usize]);
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if a != b {
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    let mut far = vec![FAR; at.len()];
    for (&(a, b), &n) in &edges {
        next[a].push(b);
        next[b].push(a);
        // One triangle's only: an edge
        if n == 1 {
            far[a] = 0.0;
            far[b] = 0.0;
        }
    }
    // Outwards from the edges, the nearest first (in micrometres: ordered)
    let key = |d: f32| (d * 1e6) as u32;
    let mut queue: BinaryHeap<Reverse<(u32, usize)>> = far.iter().enumerate().filter(|(_, d)| **d == 0.0).map(|(i, _)| Reverse((0, i))).collect();
    while let Some(Reverse((d, i))) = queue.pop() {
        if d > key(far[i]) {
            continue;
        }
        for &j in &next[i] {
            let through = far[i] + (at[j] - at[i]).length();
            if through < far[j] {
                far[j] = through;
                queue.push(Reverse((key(through), j)));
            }
        }
    }
    id.iter().map(|i| far[*i]).collect()
}

/// Each of `p`'s vertices in that layout (`straight`: straighten's) and how
/// far its texture goes on around it (to_seam), as the GPU takes them
pub fn grid(p: &Primitive, straight: &[Mat4], model: &Model) -> Vec<[f32; 4]> {
    let place = |v: usize, at: Vec3| match &p.binding {
        Binding::Skin { skin, joints, weights, .. } => {
            let (mut sum, mut total) = (Vec3::ZERO, 0.0);
            for (j, w) in joints[v].iter().zip(weights[v]) {
                if let Some(m) = model.skins[*skin].joints.get(*j as usize).and_then(|n| straight.get(*n)).filter(|_| w > 0.0) {
                    sum += m.transform_point3(at) * w;
                    total += w;
                }
            }
            if total > 1e-6 { sum / total } else { at }
        }
        Binding::Node { node, .. } => straight.get(*node).map_or(at, |m| m.transform_point3(at)),
    };
    let seam = to_seam(p);
    p.positions.iter().enumerate().map(|(v, at)| place(v, Vec3::from(*at)).extend(seam[v]).to_array()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OBS (Direct3D) gives a vertex shader's TEXCOORDs their buffers from 0 up
    /// and stops at a gap: the ones after it read the posed position, and the
    /// grid stood upright on the screen instead of turning with its bone
    #[test]
    fn vertex_inputs_have_no_gap() {
        let effect = include_str!("puppet.effect");
        for name in ["VertIn"] {
            let body = effect.split(&format!("struct {name} {{")).nth(1).unwrap().split("};").next().unwrap();
            let found: Vec<usize> = body.lines().filter_map(|l| l.split(": TEXCOORD").nth(1)?.trim_end_matches(';').parse().ok()).collect();
            assert_eq!(found, (0..found.len()).collect::<Vec<_>>(), "{name}");
            // (UVs, parts x3, rest, outline, grid, bones, weights: render.rs make_meshes)
            assert_eq!(found.len(), 9);
        }
    }

    /// A strip of three quads, 1 m each, its last one another piece of the texture
    #[test]
    fn a_big_pixel_stops_at_its_textures_seam() {
        let quad = |x: f32, u: f32| [([x, 0.0, 0.0], [u, 0.0]), ([x + 0.05, 0.0, 0.0], [u + 0.1, 0.0]), ([x + 0.05, 1.0, 0.0], [u + 0.1, 1.0]), ([x, 1.0, 0.0], [u, 1.0])];
        let all: Vec<_> = [quad(0.0, 0.0), quad(0.05, 0.1), quad(0.1, 0.7)].concat();
        let p = Primitive {
            positions: all.iter().map(|v| v.0).collect(),
            normals: vec![[0.0, 0.0, 1.0]; 12],
            uvs: all.iter().map(|v| v.1).collect(),
            parts: vec![0.0; 12],
            indices: (0..3).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| i + q * 4)).collect(),
            material: 0,
            binding: Binding::Node { node: 0, positions: Vec::new(), normals: Vec::new() },
            dominant: vec![0; 12],
            morphs: Vec::new(),
        };
        // Every vertex of it is on an edge
        assert!(to_seam(&p).iter().all(|d| *d == 0.0));
        // A fan around a middle vertex (split in two for its normals): only the middle is inside
        let ring: Vec<[f32; 3]> = (0..6).map(|i| (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos()).map(|(s, c)| [c * 0.1, s * 0.1, 0.0]).collect();
        let positions: Vec<[f32; 3]> = [vec![[0.0; 3]; 2], ring].concat();
        let uvs = positions.iter().map(|v| [v[0], v[1]]).collect();
        let indices = (0..6u32).flat_map(|i| [i % 2, 2 + i, 2 + (i + 1) % 6]).collect();
        let d = to_seam(&Primitive { positions, uvs, indices, ..p });
        assert!((d[0] - 0.1).abs() < 1e-5 && d[0] == d[1] && d[2..].iter().all(|d| *d == 0.0), "{d:?}");
    }

    /// THEATER_PUPPET_GLB=<an avatar>: its arms come out level, its legs
    /// upright, its head untouched, and no edge is torn
    #[test]
    fn an_avatars_limbs_are_straightened() {
        let Ok(path) = std::env::var("THEATER_PUPPET_GLB") else { return };
        let model = crate::model::load(Path::new(&path)).unwrap();
        let (rest, straight) = (Pose::rest(&model), straighten(&model));
        let at = |n: &str| model.node(n).map(|i| straight[i].transform_point3(rest.position(i)));
        for (a, b) in LIMBS {
            let (Some(a3), Some(b3)) = (at(a), at(b)) else { continue };
            let d = (b3 - a3).normalize();
            let along = if a.contains("Leg") { d.y.abs() } else { d.x.abs() };
            assert!(along > 0.999, "{a} {d}");
        }
        if let Some(i) = model.node("Head") {
            assert!(straight[i].abs_diff_eq(Mat4::IDENTITY, 1e-5));
        }
        let mut worst = 0f32;
        for p in &model.primitives {
            let g = grid(p, &straight, &model);
            assert_eq!(g.len(), p.positions.len());
            for t in p.indices.chunks_exact(3) {
                let len = |v: &dyn Fn(usize) -> Vec3| (v(t[0] as usize) - v(t[1] as usize)).length();
                let (was, now) = (len(&|i| Vec3::from(p.positions[i])), len(&|i| Vec3::from_slice(&g[i])));
                worst = worst.max((now - was).abs());
            }
        }
        println!("an edge changes by {:.1} mm at most", worst * 1000.0);
        assert!(worst < 0.05, "{worst}");
    }

    use std::path::Path;
}
