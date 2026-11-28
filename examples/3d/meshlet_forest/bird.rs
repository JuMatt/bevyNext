//! The white-tailed tropicbird (Phaethon lepturus): one skinned mesh and its feather textures,
//! all generated here.
//!
//! The mesh: head, body, bill, both wings, the wedge of the tail and the two streamers, lofted
//! from cross-sections with welded smooth normals and no end caps (every end tapers to a point
//! or hides inside the body), so there is no hard edge anywhere. Each wing is one surface from
//! inside the body to the tip, bent by its shoulder and wrist joints with blended weights, so
//! it folds smoothly instead of hinging between separate parts. One metre long without the
//! streamers, facing -Z.
//!
//! The textures (one atlas, colour and normal map, with mipmaps): every feather row of the
//! upper and under wing (flight feathers with their shafts and rounded tips, the greater,
//! median and lesser coverts overlapping), small contour feathers on the body, the tail's and
//! streamers' shafts, and the markings: the black comma through the eye, the black diagonal
//! bar across each inner wing, the black outer primaries. The bill's colour is in the vertex
//! colours.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::f32::consts::{PI, TAU};

/// The skeleton: each joint's position in the mesh (its bind pose, unrotated) and its parent.
/// 0 root (body), 1/2 right shoulder/wrist, 3/4 left shoulder/wrist, 5 tail, 6/7 right
/// streamer base/middle, 8/9 left streamer base/middle.
pub const JOINTS: usize = 10;
pub const PARENT: [Option<usize>; JOINTS] = [None, Some(0), Some(1), Some(0), Some(3), Some(0), Some(0), Some(6), Some(0), Some(8)];
const SHOULDER: Vec3 = Vec3::new(0.085, 0.03, 0.02);
const ARM: f32 = 0.42;
/// From the shoulder to the wrist (the wrist sits a little forward, at the wing's mid-chord).
const FOREARM: Vec3 = Vec3::new(ARM, 0.0, -0.05);
const TAIL: Vec3 = Vec3::new(0.0, 0.02, 0.27);
const STREAMER: Vec3 = Vec3::new(0.006, 0.021, 0.385);
const STREAMER_LENGTH: f32 = 0.85;

pub fn joint_positions() -> [Vec3; JOINTS] {
    let m = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    let wrist = SHOULDER + FOREARM;
    let mid = STREAMER + Vec3::Z * STREAMER_LENGTH * 0.5;
    [Vec3::ZERO, SHOULDER, wrist, m(SHOULDER), m(wrist), TAIL, STREAMER, mid, m(STREAMER), m(mid)]
}

/// The eyes' centres (right side; mirror x for the left).
pub const EYE: Vec3 = Vec3::new(0.039, 0.056, -0.332);

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Catmull-Rom through `keys` (sorted by their first value), at `t`.
fn profile<const N: usize>(keys: &[[f32; N]], t: f32) -> [f32; N] {
    let i = keys.iter().rposition(|k| k[0] <= t).unwrap_or(0).min(keys.len() - 2);
    let (p0, p1, p2, p3) = (keys[i.saturating_sub(1)], keys[i], keys[i + 1], keys[(i + 2).min(keys.len() - 1)]);
    let u = ((t - p1[0]) / (p2[0] - p1[0])).clamp(0.0, 1.0);
    let mut out = [t; N];
    for c in 1..N {
        let (a, b, cc, d) = (p0[c], p1[c], p2[c], p3[c]);
        out[c] = 0.5 * ((2.0 * b) + (-a + cc) * u + (2.0 * a - 5.0 * b + 4.0 * cc - d) * u * u + (-a + 3.0 * b - 3.0 * cc + d) * u * u * u);
    }
    out
}

#[derive(Clone, Copy)]
struct V {
    p: Vec3,
    uv: Vec2,
    colour: [f32; 4],
    joints: [u16; 4],
    weights: [f32; 4],
}

impl V {
    fn new(p: Vec3, uv: Vec2) -> Self {
        Self { p, uv, colour: [1.0; 4], joints: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] }
    }
}

#[derive(Default)]
struct Builder {
    p: Vec<[f32; 3]>,
    n: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    colour: Vec<[f32; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    /// A surface through `rings`, each a closed loop of n + 1 vertices whose last repeats the
    /// first's position (its own texture coordinate closes the seam). Normals are welded
    /// across the seam, so it is smooth everywhere; the triangles face outwards.
    fn loft(&mut self, rings: &[Vec<V>]) {
        let n = rings[0].len() - 1;
        let r = rings.len();
        let at = |ri: usize, i: usize| rings[ri][i % n].p;
        let mut normals = vec![Vec3::ZERO; r * n];
        for ri in 0..r - 1 {
            for i in 0..n {
                let (a, b, c, d) = (at(ri, i), at(ri, i + 1), at(ri + 1, i), at(ri + 1, i + 1));
                let n1 = (c - a).cross(b - a);
                let n2 = (c - b).cross(d - b);
                for (k, nn) in [(ri * n + i, n1), (ri * n + (i + 1) % n, n1 + n2), ((ri + 1) * n + i, n1 + n2), ((ri + 1) * n + (i + 1) % n, n2)] {
                    normals[k] += nn;
                }
            }
        }
        // Outwards: the middle ring's normals away from its centre
        let mid = r / 2;
        let centre = rings[mid][..n].iter().map(|v| v.p).sum::<Vec3>() / n as f32;
        let out: f32 = (0..n).map(|i| normals[mid * n + i].dot(at(mid, i) - centre)).sum();
        let flip = out < 0.0;
        let base = self.p.len() as u32;
        for (ri, ring) in rings.iter().enumerate() {
            for (i, v) in ring.iter().enumerate() {
                let mut nn = normals[ri * n + i % n].normalize_or(Vec3::Y);
                if flip {
                    nn = -nn;
                }
                self.p.push(v.p.to_array());
                self.n.push(nn.to_array());
                self.uv.push(v.uv.to_array());
                self.colour.push(v.colour);
                self.joints.push(v.joints);
                self.weights.push(v.weights);
            }
        }
        let w = (n + 1) as u32;
        for ri in 0..r as u32 - 1 {
            for i in 0..n as u32 {
                let a = base + ri * w + i;
                let (b, c, d) = (a + 1, a + w, a + w + 1);
                if flip {
                    self.indices.extend_from_slice(&[a, b, c, b, d, c]);
                } else {
                    self.indices.extend_from_slice(&[a, c, b, b, c, d]);
                }
            }
        }
    }

    fn build(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.p)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.n)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colour)
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(self.joints))
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, self.weights)
            .with_inserted_indices(Indices::U32(self.indices));
        if let Err(e) = mesh.generate_tangents() {
            warn!("Bird: no tangents ({e}), the feathers' relief is off");
        }
        mesh.with_generated_skinned_mesh_bounds().expect("bird skin bounds")
    }
}

// Texture atlas regions (u, v ranges): the wing [0, 1] x [0, 0.5], the body [0, 0.5] x
// [0.5, 1], the tail [0.5, 0.75] x [0.5, 1], the streamers [0.75, 0.97] x [0.5, 1], plain
// white beyond (the bill).
const PLAIN: Vec2 = Vec2::new(0.99, 0.75);

/// The whole bird, skinned to [`JOINTS`].
pub fn mesh() -> Mesh {
    let mut b = Builder::default();
    // The sculpted bird from Blender (`docs/trade_wind/tropicbird.py`); without it, the lofts
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    let path = format!("{root}/assets/trade_wind/bird/tropicbird.bin");
    match std::fs::read(&path) {
        Ok(bytes) if sculpted(&mut b, &bytes) => info!("Bird: the sculpted model ({path})."),
        _ => {
            warn!("Bird: {path} missing (run docs/trade_wind/tropicbird.py in Blender), lofted stand-in");
            body(&mut b);
            bill(&mut b);
            for mirror in [false, true] {
                wing(&mut b, mirror);
            }
            tail(&mut b);
        }
    }
    for mirror in [false, true] {
        streamer(&mut b, mirror);
    }
    b.build()
}

/// The Blender export: positions, smooth normals, the atlas coordinates, the baked ambient
/// occlusion and the part (0 the feathered surface, 1 the bill). Skin weights from where each
/// vertex is: the wing's out from the body blending shoulder into wrist, the tail's behind.
fn sculpted(b: &mut Builder, bytes: &[u8]) -> bool {
    let word = |i: usize| -> Option<[u8; 4]> { bytes.get(i * 4..i * 4 + 4).map(|w| w.try_into().unwrap()) };
    let (Some(nv), Some(nt)) = (word(0).map(u32::from_le_bytes), word(1).map(u32::from_le_bytes)) else {
        return false;
    };
    let (nv, nt) = (nv as usize, nt as usize);
    if bytes.len() != 8 + nv * 40 + nt * 12 {
        return false;
    }
    let f = |i: usize| f32::from_le_bytes(word(2 + i).unwrap());
    let base = b.p.len() as u32;
    for k in 0..nv {
        let at = |c: usize| f(k * 10 + c);
        let p = Vec3::new(at(0), at(1), at(2));
        let ao = at(8).clamp(0.0, 1.0);
        let bill = at(9) > 0.5;
        // Occlusion softened (the sky is bright all round a flying bird)
        let occ = 0.35 + 0.65 * ao;
        let colour = if bill {
            // Yellow-orange, deeper at the base, the tip a little darker
            let tip = smooth(-0.40, -0.49, p.z);
            [lerp(0.97, 0.9, tip) * occ, lerp(0.55, 0.42, tip) * occ, 0.07 * occ, 1.0]
        } else {
            [occ, occ, occ, 1.0]
        };
        let ax = p.x.abs();
        let (joints, weights) = if !bill && ax > 0.09 {
            let (shoulder, wrist) = if p.x > 0.0 { (1, 2) } else { (3, 4) };
            let w_root = 1.0 - smooth(0.09, 0.19, ax);
            let w_wrist = smooth(0.44, 0.58, ax);
            ([0, shoulder, wrist, 0], [w_root, (1.0 - w_root - w_wrist).max(0.0), w_wrist, 0.0])
        } else {
            let w_tail = smooth(0.22, 0.3, p.z);
            ([0, 5, 0, 0], [1.0 - w_tail, w_tail, 0.0, 0.0])
        };
        b.p.push(p.to_array());
        b.n.push([at(3), at(4), at(5)]);
        b.uv.push([at(6), at(7)]);
        b.colour.push(colour);
        b.joints.push(joints);
        b.weights.push(weights);
    }
    let first = 2 + nv * 10;
    for t in 0..nt * 3 {
        b.indices.push(base + u32::from_le_bytes(word(first + t).unwrap()));
    }
    true
}

/// Head, neck, body and the base of the tail: one surface, from inside the bill to the tail.
fn body(b: &mut Builder) {
    // z, half width, half height, centre height
    let keys = [
        [-0.44, 0.006, 0.007, 0.046],
        [-0.425, 0.034, 0.036, 0.05],
        [-0.39, 0.06, 0.063, 0.055],
        [-0.34, 0.074, 0.074, 0.054],
        [-0.29, 0.068, 0.068, 0.042],
        [-0.23, 0.074, 0.074, 0.026],
        [-0.16, 0.1, 0.094, 0.01],
        [-0.06, 0.126, 0.11, 0.0],
        [0.06, 0.12, 0.1, 0.005],
        [0.18, 0.088, 0.07, 0.014],
        [0.28, 0.055, 0.036, 0.02],
        [0.38, 0.03, 0.014, 0.023],
        [0.44, 0.008, 0.004, 0.024],
    ];
    let (stations, around) = (140, 80);
    let rings: Vec<Vec<V>> = (0..=stations)
        .map(|s| {
            let v = s as f32 / stations as f32;
            let z = -0.44 + 0.88 * v;
            let [_, hw, hh, cy] = profile(&keys, z);
            (0..=around)
                .map(|i| {
                    let u = i as f32 / around as f32;
                    // The seam under the belly
                    let a = -PI / 2.0 + u * TAU;
                    let (c, sn) = (a.cos(), a.sin());
                    // A flatter belly than back, fuller flanks
                    let y = cy + sn * hh * if sn < 0.0 { 0.86 } else { 1.0 };
                    let x = c * hw * (1.0 + 0.04 * (1.0 - sn * sn));
                    V::new(Vec3::new(x, y, z), Vec2::new(u * 0.5, 0.5 + v * 0.5))
                })
                .collect()
        })
        .collect();
    b.loft(&rings);
}

/// The bill: stout at the base, a rounded ridge on top, gently curved down to a sharp point.
fn bill(b: &mut Builder) {
    let (stations, around) = (48, 40);
    let rings: Vec<Vec<V>> = (0..=stations)
        .map(|s| {
            let t = s as f32 / stations as f32;
            let z = -0.418 - 0.192 * t;
            let w = 0.025 * (1.0 - t).powf(0.85) + 0.0006;
            let h = 0.031 * (1.0 - t).powf(0.95) + 0.0006;
            let cy = 0.045 - 0.024 * t * t;
            (0..=around)
                .map(|i| {
                    let a = -PI / 2.0 + i as f32 / around as f32 * TAU;
                    let (c, sn) = (a.cos(), a.sin());
                    // A slightly keeled top (the culmen), flat sides
                    let y = cy + sn * h * if sn > 0.0 { 1.0 + 0.12 * (1.0 - c.abs()) } else { 0.9 };
                    let mut v = V::new(Vec3::new(c * w * (1.0 - 0.1 * sn * sn), y, z), PLAIN);
                    // Yellow-orange, the cutting edge near the base and the tip darker
                    let gape = (-(sn + 0.15).powi(2) / 0.004).exp() * smooth(0.25, 0.0, t);
                    let tip = smooth(0.75, 1.0, t);
                    let (r, g, bl) = (lerp(0.98, 0.93, tip), lerp(0.58, 0.42, tip), lerp(0.08, 0.06, tip));
                    v.colour = [r * (1.0 - 0.6 * gape), g * (1.0 - 0.6 * gape), bl, 1.0];
                    v
                })
                .collect()
        })
        .collect();
    b.loft(&rings);
}

/// The wing planform along the span x (metres from the body's axis): leading edge z, chord,
/// height of the chord line. Broad where it leaves the body, the wrist the most forward point,
/// then the long pointed hand of a seabird, swept back.
const WING: [[f32; 4]; 11] = [
    [0.02, -0.15, 0.31, 0.0],
    [0.1, -0.135, 0.285, 0.006],
    [0.25, -0.126, 0.255, 0.012],
    [0.4, -0.13, 0.232, 0.012],
    [0.48, -0.133, 0.218, 0.009],
    [0.58, -0.119, 0.198, 0.004],
    [0.7, -0.092, 0.17, -0.003],
    [0.82, -0.052, 0.132, -0.01],
    [0.92, -0.006, 0.084, -0.016],
    [0.98, 0.024, 0.04, -0.02],
    [1.02, 0.044, 0.004, -0.022],
];

fn wing(b: &mut Builder, mirror: bool) {
    let (stations, around) = (170, 64);
    let (shoulder, wrist) = if mirror { (3, 4) } else { (1, 2) };
    let rings: Vec<Vec<V>> = (0..=stations)
        .map(|s| {
            let st = s as f32 / stations as f32;
            let x = 0.02 + st;
            let [_, z_le, c, y0] = profile(&WING, x);
            let thick = lerp(lerp(0.13, 0.08, smooth(0.04, 0.2, x)), 0.05, smooth(0.45, 0.85, x));
            let camber = lerp(0.055, 0.035, smooth(0.45, 0.85, x));
            // Skin weights: the body, the shoulder, the wrist, blended over a few centimetres
            let w_root = 1.0 - smooth(0.06, 0.16, x);
            let w_wrist = smooth(0.42, 0.56, x);
            let w_shoulder = (1.0 - w_root - w_wrist).max(0.0);
            (0..=around)
                .map(|i| {
                    // From the trailing edge over the upper surface to the leading edge and back
                    // under; points bunched at both edges
                    let l = i as f32 / around as f32;
                    let xc = (1.0 + (TAU * l).cos()) * 0.5;
                    let upper = l < 0.5;
                    let t = 5.0 * thick * c * (0.2969 * xc.sqrt() - 0.126 * xc - 0.3516 * xc * xc + 0.2843 * xc.powi(3) - 0.1036 * xc.powi(4)) + 0.0006;
                    let y = y0 + camber * c * 4.0 * xc * (1.0 - xc) + if upper { t } else { -t * 0.5 };
                    let p = Vec3::new(if mirror { -x } else { x }, y, z_le + xc * c);
                    let mut v = V::new(p, Vec2::new(st, l * 0.5));
                    v.joints = [0, shoulder, wrist, 0];
                    v.weights = [w_root, w_shoulder, w_wrist, 0.0];
                    v
                })
                .collect()
        })
        .collect();
    b.loft(&rings);
}

/// The wedge of the tail: a thin fan of feathers from under the body, longest in the middle.
fn tail(b: &mut Builder) {
    // z, half width, centre height, half thickness
    let keys = [[0.22, 0.03, 0.021, 0.012], [0.3, 0.056, 0.023, 0.008], [0.38, 0.074, 0.024, 0.005], [0.45, 0.058, 0.024, 0.004], [0.53, 0.003, 0.024, 0.0015]];
    let (stations, around) = (50, 48);
    let rings: Vec<Vec<V>> = (0..=stations)
        .map(|s| {
            let v = s as f32 / stations as f32;
            let z = 0.22 + 0.31 * v;
            let [_, hw, cy, th] = profile(&keys, z);
            let w_tail = smooth(0.26, 0.34, z);
            (0..=around)
                .map(|i| {
                    let a = i as f32 / around as f32 * TAU;
                    let (c, sn) = (a.cos(), a.sin());
                    // A shallow keel along the middle
                    let y = cy + sn * th * (1.0 + 0.6 * (1.0 - c * c)) - 0.004 * c * c;
                    let mut vx = V::new(Vec3::new(c * hw, y, z), Vec2::new(0.5 + (1.0 + c) * 0.125, 0.5 + v * 0.5));
                    vx.joints = [0, 5, 0, 0];
                    vx.weights = [1.0 - w_tail, w_tail, 0.0, 0.0];
                    vx
                })
                .collect()
        })
        .collect();
    b.loft(&rings);
}

/// A tail streamer: a long, thin, tapering feather, drooping and diverging slightly, bent by
/// its two joints.
fn streamer(b: &mut Builder, mirror: bool) {
    let (stations, around) = (72, 20);
    let side = if mirror { -1.0 } else { 1.0 };
    let (base_j, mid_j) = if mirror { (8, 9) } else { (6, 7) };
    let rings: Vec<Vec<V>> = (0..=stations)
        .map(|s| {
            let t = s as f32 / stations as f32;
            let w = 0.013 * (1.0 - t).powf(0.7) + 0.0012;
            let h = 0.0022 * (1.0 - t) + 0.0006;
            let centre = Vec3::new(side * (STREAMER.x + 0.035 * t * t), STREAMER.y - 0.05 * t * t, STREAMER.z + STREAMER_LENGTH * t);
            let w_mid = smooth(0.3, 0.65, t);
            (0..=around)
                .map(|i| {
                    let a = i as f32 / around as f32 * TAU;
                    let (c, sn) = (a.cos(), a.sin());
                    // The shaft a little proud of the vanes
                    let y = sn * h * (1.0 + 0.8 * (-(c * c) / 0.02).exp());
                    let mut v = V::new(centre + Vec3::new(c * w, y, 0.0), Vec2::new(0.75 + (1.0 + c) * 0.11, 0.5 + t * 0.5));
                    v.joints = [base_j, mid_j, 0, 0];
                    v.weights = [1.0 - w_mid, w_mid, 0.0, 0.0];
                    v
                })
                .collect()
        })
        .collect();
    b.loft(&rings);
}

/// The eye: a glossy black bead.
pub fn eye() -> Mesh {
    Sphere::new(0.0088).mesh().uv(32, 18)
}

// ---------------------------------------------------------------------------------------
// Feather textures

fn hash(k: f32) -> f32 {
    ((k * 12.9898).sin() * 43758.547).fract().abs()
}

/// A feather row's span coordinate: one unit per feather (secondaries on the arm, wider
/// primaries on the hand).
fn feather_index(q: f32) -> f32 {
    if q < 0.48 { (q - 0.06) / 0.028 } else { 15.0 + (q - 0.48) / 0.056 }
}

/// A row of overlapping feathers, their rounded tips at chordwise `tip` (radius `r`), across
/// `index` (one feather per unit): how much this point is covered by the row (soft-edged),
/// the relief within its feather (a shingle rising from its inner edge, the shaft), and how
/// far it is past the tips (for their shadow on the row below).
fn row(xc: f32, tip: f32, r: f32, index: f32, edge: f32) -> (f32, f32, f32) {
    let f = index.fract();
    let round = (1.0 - (2.0 * f - 1.0).powi(2)).max(0.0).sqrt();
    let boundary = tip + r * (round - 1.0);
    let covered = smooth(-edge, edge, boundary - xc);
    let shaft = (-((f - 0.42) / 0.035).powi(2)).exp() * 0.25;
    let shingle = smooth(0.0, 0.2, f) * (1.0 - 0.85 * f) + shaft;
    (covered, shingle, xc - boundary)
}

/// Height and albedo of the upper (or under) wing at span fraction `st`, chord fraction `xc`.
fn wing_texel(st: f32, xc: f32, upper: bool) -> (f32, [f32; 4]) {
    let x = 0.02 + st;
    let hand = smooth(0.44, 0.52, x);
    // Flight feathers: tips on the trailing edge; on the hand they splay out towards the tip
    let splay = 0.32 * smooth(0.48, 0.98, x) - 0.04 * (1.0 - hand);
    let w = feather_index(x + (1.0 - xc) * splay);
    let k = w.floor();
    let f = w.fract();
    let amp = if upper { 1.0 } else { 0.55 };
    // Rounded tips: past them, the gap between feathers
    let tip_r = 0.06 * lerp(1.0, 1.6, hand);
    let round = (1.0 - (2.0 * f - 1.0).powi(2)).max(0.0).sqrt();
    let gap = 1.0 - smooth(-0.006, 0.006, (1.0 - xc) - tip_r * (1.0 - round));
    let shaft = (-((f - 0.4) / 0.03).powi(2)).exp() * 0.3;
    // Barbs: fine grooves running from the shaft out and back towards the tip
    let barbs = 0.012 * (((f - 0.4).abs() * 9.0 + xc * 140.0) * TAU).sin();
    let mut h = (smooth(0.0, 0.2, f) * (1.0 - 0.85 * f) + shaft + barbs) * (1.0 - gap) - 0.4 * gap;
    let mut tone = 0.95 + 0.05 * hash(k + 0.5);
    let mut ao = 1.0 - 0.25 * gap;
    // Coverts, from the trailing side to the leading edge, each row on top of the last
    let rows: [(f32, f32, f32); 4] = if upper {
        [(lerp(0.54, 0.46, hand), 0.07, 1.0), (0.34, 0.05, 1.7), (0.2, 0.035, 2.6), (0.1, 0.025, 4.0)]
    } else {
        [(0.48, 0.06, 1.2), (0.33, 0.05, 2.0), (0.2, 0.04, 3.0), (0.1, 0.03, 4.5)]
    };
    for (i, (tip, r, density)) in rows.into_iter().enumerate() {
        let wi = feather_index(x + (1.0 - xc) * splay * 0.4) * density + 0.5 * i as f32;
        let (covered, shingle, past) = row(xc, tip, r, wi, 0.004);
        // The row's shadow just past its tips, on the feathers beneath
        if past > 0.0 {
            ao *= 1.0 - 0.3 * (-past / 0.02).exp() * (1.0 - covered);
        }
        h = lerp(h, 0.2 + shingle * 0.8, covered);
        tone = lerp(tone, 0.95 + 0.05 * hash(wi.floor() + 7.0 * i as f32), covered);
    }
    // Markings
    let black = if upper {
        // The broad black bar across the inner wing: from the tertials at the trailing edge
        // by the body, diagonally forward over the median coverts towards the wrist
        let t = (x - 0.1) / ARM;
        let centre = 0.78 - 0.55 * (t / 0.9).clamp(0.0, 1.0);
        let half = 0.13 - 0.04 * t.clamp(0.0, 1.0);
        let bar = smooth(0.0, 0.08, t) * (1.0 - smooth(0.82, 0.95, t)) * (1.0 - smooth(half - 0.03, half, (xc - centre).abs()));
        // The outer primaries and their coverts: black on the leading side, the outer vane of
        // each feather black further back, white tips
        let outer = smooth(0.62, 0.7, x);
        let lead = 1.0 - smooth(0.55, 0.65, xc);
        let vane = (1.0 - smooth(0.42, 0.5, f)) * (1.0 - smooth(0.82, 0.9, xc));
        bar.max(outer * lead.max(vane))
    } else {
        // Under the hand, the dark primaries show grey through
        smooth(0.66, 0.8, x) * (1.0 - smooth(0.35, 0.5, xc)) * 0.35
    };
    let white = tone * if upper { 0.93 } else { 0.9 };
    let albedo = lerp(white, 0.03, black) * ao;
    // The trailing edge cut between the flight feathers' rounded tips (alpha-tested)
    (h * amp, [albedo, albedo, albedo * if upper { 0.985 } else { 1.0 }, 1.0 - gap])
}

/// Height and albedo of the body at `u` around (from under the belly) and `v` along.
fn body_texel(u: f32, v: f32) -> (f32, [f32; 4]) {
    let a = -PI / 2.0 + u * TAU;
    let (c, sn) = (a.cos(), a.sin());
    let z = -0.44 + 0.88 * v;
    // Contour feathers: offset rows, tips backwards, each row and feather a little different
    // in place and length so no grid shows; smaller and smoother on the head
    let size = lerp(0.012, 0.022, smooth(-0.32, -0.12, z));
    let r = z / size;
    let row_i = r.floor();
    let cc = u * 44.0 + 0.5 * row_i.rem_euclid(2.0) + 0.35 * hash(row_i * 1.7);
    let col_i = cc.floor();
    let fc = cc.fract();
    let round = (1.0 - (2.0 * fc - 1.0).powi(2)).max(0.0).sqrt();
    let length = 0.35 + 0.3 * hash(col_i * 3.1 + row_i * 7.7);
    let fr = (r - length * round).rem_euclid(1.0);
    let scallop = smooth(0.0, 0.3, fr) * (1.0 - fr);
    // Barbs along the feather, from its middle outwards
    let barbs = 0.03 * (((fc - 0.5).abs() * 4.0 + fr * 5.0) * TAU).sin() * smooth(0.0, 0.3, fr);
    let h = (scallop + barbs) * lerp(0.08, 0.2, smooth(-0.3, -0.15, z));
    // The black comma: from the bill's base, through the eye, curving back and down
    let along = (z + 0.392) / 0.2;
    let eye_line = 0.28 - 0.55 * along.clamp(0.0, 1.0);
    // A bold crescent: from the lores at the bill, through the eye, sweeping back and down
    let width = 0.3 - 0.14 * along.clamp(0.0, 1.0);
    let comma = smooth(0.3, 0.45, c.abs()) * smooth(-0.05, 0.06, along) * (1.0 - smooth(0.9, 1.1, along)) * (1.0 - smooth(width * 0.75, width, (sn - eye_line).abs()));
    let white = lerp(0.93, 0.89, smooth(-0.1, -0.6, sn)) * (1.0 - 0.035 * (1.0 - smooth(0.0, 0.25, fr))) * (0.985 + 0.015 * hash(col_i + row_i * 13.0));
    let albedo = lerp(white, 0.025, comma);
    (h, [albedo, albedo, albedo * 0.99, 1.0])
}

/// Height and albedo of the tail fan (`u` across): a dozen feathers with their shafts.
fn tail_texel(u: f32, v: f32) -> (f32, [f32; 4]) {
    let w = u * 12.0;
    let f = w.fract();
    let shaft = (-((f - 0.5) / 0.04).powi(2)).exp() * 0.35;
    let barbs = 0.015 * (((f - 0.5).abs() * 8.0 + v * 60.0) * TAU).sin();
    let h = smooth(0.0, 0.12, f) * (1.0 - 0.5 * f) + shaft + barbs;
    let albedo = 0.9 * (0.96 + 0.04 * hash(w.floor())) * (1.0 - 0.08 * (1.0 - smooth(0.0, 0.08, f)));
    // Each feather's rounded tip, the gaps between them cut out
    let round = (1.0 - (2.0 * f - 1.0).powi(2)).max(0.0).sqrt();
    let alpha = smooth(-0.01, 0.01, (1.0 - v) - 0.07 * (1.0 - round));
    (h * 0.7, [albedo, albedo, albedo, alpha])
}

/// Height and albedo of a streamer (`u` across, `v` along): the shaft down the middle.
fn streamer_texel(u: f32, v: f32) -> (f32, [f32; 4]) {
    let d = (u - 0.5).abs();
    let shaft = (-(d / 0.045).powi(2)).exp();
    let barbs = 0.08 * ((v * 900.0 + d * 120.0).sin() * 0.5 + 0.5) * (1.0 - shaft);
    let tone = 0.92 - 0.04 * shaft;
    (shaft * 0.6 + barbs, [tone, tone, tone, 1.0])
}

fn texel(u: f32, v: f32) -> (f32, [f32; 4]) {
    if v < 0.5 {
        let l = v * 2.0;
        let xc = (1.0 + (TAU * l).cos()) * 0.5;
        wing_texel(u, xc, l < 0.5)
    } else if u < 0.5 {
        body_texel(u * 2.0, (v - 0.5) * 2.0)
    } else if u < 0.75 {
        tail_texel((u - 0.5) * 4.0, (v - 0.5) * 2.0)
    } else if u < 0.97 {
        streamer_texel((u - 0.75) / 0.22, (v - 0.5) * 2.0)
    } else {
        (0.0, [1.0; 4])
    }
}

fn to_srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

fn enc(x: f32) -> u8 {
    ((x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn dec(b: u8) -> f32 {
    b as f32 / 255.0 * 2.0 - 1.0
}

/// The feather atlas: base colour (sRGB) and tangent-space normal map, `size` square, with
/// their mip chains.
pub fn textures(size: usize) -> (Image, Image) {
    let n = size;
    let mut height = vec![0.0f32; n * n];
    let mut colour = vec![0u8; n * n * 4];
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let rows_per = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (chunk, (hs, cs)) in height.chunks_mut(rows_per * n).zip(colour.chunks_mut(rows_per * n * 4)).enumerate() {
            s.spawn(move || {
                for (k, h) in hs.iter_mut().enumerate() {
                    let i = chunk * rows_per * n + k;
                    let (px, py) = (i % n, i / n);
                    let (hv, a) = texel((px as f32 + 0.5) / n as f32, (py as f32 + 0.5) / n as f32);
                    *h = hv;
                    cs[k * 4..k * 4 + 4].copy_from_slice(&[to_srgb(a[0]), to_srgb(a[1]), to_srgb(a[2]), (a[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8]);
                }
            });
        }
    });
    // Normals from the relief (`BIRD_RELIEF` scales it)
    let strength = super::env_or("BIRD_RELIEF", 2.2f32);
    let mut normal_bytes = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let h = |xx: usize, yy: usize| height[yy.min(n - 1) * n + xx.min(n - 1)];
            let dx = h(x + 1, y) - h(x.saturating_sub(1), y);
            let dy = h(x, y + 1) - h(x, y.saturating_sub(1));
            let nv = Vec3::new(-dx * strength, dy * strength, 1.0).normalize();
            normal_bytes[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[enc(nv.x), enc(nv.y), enc(nv.z), 255]);
        }
    }
    let colour_image = with_mips(n, colour, TextureFormat::Rgba8UnormSrgb, |px| px);
    let normal_image = with_mips(n, normal_bytes, TextureFormat::Rgba8Unorm, |px| {
        // The average of four normals, renormalised
        let v = Vec3::new(dec(px[0]), dec(px[1]), dec(px[2])).normalize_or(Vec3::Z);
        [enc(v.x), enc(v.y), enc(v.z), 255]
    });
    (colour_image, normal_image)
}

/// An image of `base` (RGBA8, `n` square) with its box-filtered mip chain; `finish` turns a
/// 2x2 average back into a texel.
fn with_mips(n: usize, base: Vec<u8>, format: TextureFormat, finish: impl Fn([u8; 4]) -> [u8; 4]) -> Image {
    let mut data = base.clone();
    let mut level = base;
    let mut size = n;
    let mut levels = 1;
    while size > 1 {
        let half = size / 2;
        let mut next = vec![0u8; half * half * 4];
        for y in 0..half {
            for x in 0..half {
                let mut sum = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let i = ((y * 2 + dy) * size + x * 2 + dx) * 4;
                    for c in 0..4 {
                        sum[c] += level[i + c] as u32;
                    }
                }
                let avg = sum.map(|s| ((s + 2) / 4) as u8);
                let o = (y * half + x) * 4;
                next[o..o + 4].copy_from_slice(&finish(avg));
            }
        }
        data.extend_from_slice(&next);
        level = next;
        size = half;
        levels += 1;
    }
    let mut image = Image::new_uninit(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}
