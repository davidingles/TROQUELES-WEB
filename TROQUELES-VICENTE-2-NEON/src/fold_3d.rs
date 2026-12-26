use std::collections::VecDeque;
use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};

use crate::model::Vec2;
use crate::planar::PlanarGraph;

pub const CORRUGADO_SINGLE_BYTES: &[u8] = include_bytes!("../assets/corrugado.png");
pub const CORRUGADO_DOUBLE_BYTES: &[u8] = include_bytes!("../assets/boardedge_double.jpg");
pub const BOARD_EDGE_PHOTO_BYTES: &[u8] = include_bytes!("../assets/textures/boardedge3.jpg");

/// 3D vector in millimeters (f64 precision). +X right, +Y back/up in 2D plan, +Z up off table.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };

    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }

    #[inline]
    pub fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-9 {
            Self::new(self.x / l, self.y / l, self.z / l)
        } else {
            Self::new(0.0, 0.0, 1.0)
        }
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl std::ops::Mul<f64> for Vec3 {
    type Output = Self;
    #[inline]
    fn mul(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

/// Rigid 3D transform: p' = R * p + t
#[derive(Debug, Clone, Copy)]
pub struct Transform3D {
    /// 3x3 rotation matrix stored row-major
    pub r: [[f64; 3]; 3],
    pub t: Vec3,
}

impl Transform3D {
    pub const IDENTITY: Self = Self {
        r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        t: Vec3::ZERO,
    };

    #[inline]
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        Vec3::new(
            self.r[0][0] * p.x + self.r[0][1] * p.y + self.r[0][2] * p.z + self.t.x,
            self.r[1][0] * p.x + self.r[1][1] * p.y + self.r[1][2] * p.z + self.t.y,
            self.r[2][0] * p.x + self.r[2][1] * p.y + self.r[2][2] * p.z + self.t.z,
        )
    }

    #[inline]
    pub fn transform_dir(&self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.r[0][0] * v.x + self.r[0][1] * v.y + self.r[0][2] * v.z,
            self.r[1][0] * v.x + self.r[1][1] * v.y + self.r[1][2] * v.z,
            self.r[2][0] * v.x + self.r[2][1] * v.y + self.r[2][2] * v.z,
        )
    }

    /// Compose: self * other
    pub fn compose(&self, other: &Self) -> Self {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = self.r[i][0] * other.r[0][j]
                    + self.r[i][1] * other.r[1][j]
                    + self.r[i][2] * other.r[2][j];
            }
        }
        let t = self.transform_point(other.t);
        Self { r, t }
    }

    /// Rodrigues rotation around line passing through `origin` with unit axis `axis` by `angle_rad`.
    pub fn rotation_around_axis(origin: Vec3, axis: Vec3, angle_rad: f64) -> Self {
        let u = axis.normalized();
        let (s, c) = angle_rad.sin_cos();
        let omc = 1.0 - c;
        let r = [
            [
                c + u.x * u.x * omc,
                u.x * u.y * omc - u.z * s,
                u.x * u.z * omc + u.y * s,
            ],
            [
                u.y * u.x * omc + u.z * s,
                c + u.y * u.y * omc,
                u.y * u.z * omc - u.x * s,
            ],
            [
                u.z * u.x * omc - u.y * s,
                u.z * u.y * omc + u.x * s,
                c + u.z * u.z * omc,
            ],
        ];
        // t = origin - R * origin
        let ro = Vec3::new(
            r[0][0] * origin.x + r[0][1] * origin.y + r[0][2] * origin.z,
            r[1][0] * origin.x + r[1][1] * origin.y + r[1][2] * origin.z,
            r[2][0] * origin.x + r[2][1] * origin.y + r[2][2] * origin.z,
        );
        Self { r, t: origin - ro }
    }

    /// Exact rigid inverse: since R is orthonormal, R^-1 = R^T and t^-1 = -R^T * t.
    #[inline]
    pub fn inverse(&self) -> Self {
        let rt = [
            [self.r[0][0], self.r[1][0], self.r[2][0]],
            [self.r[0][1], self.r[1][1], self.r[2][1]],
            [self.r[0][2], self.r[1][2], self.r[2][2]],
        ];
        let inv_t = Vec3::new(
            -(rt[0][0] * self.t.x + rt[0][1] * self.t.y + rt[0][2] * self.t.z),
            -(rt[1][0] * self.t.x + rt[1][1] * self.t.y + rt[1][2] * self.t.z),
            -(rt[2][0] * self.t.x + rt[2][1] * self.t.y + rt[2][2] * self.t.z),
        );
        Self { r: rt, t: inv_t }
    }
}

/// Converts a proper 3x3 rotation matrix (row-major) into a unit quaternion `[x, y, z, w]`.
fn mat3_to_quat(m: [[f64; 3]; 3]) -> [f32; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let (x, y, z, w) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        (
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
            0.25 * s,
        )
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        (
            0.25 * s,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[2][1] - m[1][2]) / s,
        )
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        (
            (m[0][1] + m[1][0]) / s,
            0.25 * s,
            (m[1][2] + m[2][1]) / s,
            (m[0][2] - m[2][0]) / s,
        )
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        (
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            0.25 * s,
            (m[1][0] - m[0][1]) / s,
        )
    };
    let len = (x * x + y * y + z * z + w * w).sqrt().max(1e-12);
    [
        (x / len) as f32,
        (y / len) as f32,
        (z / len) as f32,
        (w / len) as f32,
    ]
}

/// Converts a CAD (Z-up) rotation matrix into a glTF (Y-up) rotation matrix via `C * R * C^T`,
/// where `C(x, y, z) = (x, z, -y)` has `det(C) = +1`.
fn cad_rot_to_gltf_mat3(r: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [
        [r[0][0], r[0][2], -r[0][1]],
        [r[2][0], r[2][2], -r[2][1]],
        [-r[1][0], -r[1][2], r[1][1]],
    ]
}

/// Converts a CAD (Z-up, mm) vector/point with X mirrored (`-x, y, z`) into glTF (Y-up, meters):
/// `(-x, z, -y) * scale`, so 2D print-side artwork maps unmirrored onto the 3D exterior (`-Z`) skin.
#[inline]
fn cad_vec_to_gltf_mirrored_x(v: Vec3, scale: f64) -> [f32; 3] {
    [(-v.x * scale) as f32, (v.z * scale) as f32, (-v.y * scale) as f32]
}

/// Conjugates a 3x3 CAD rotation matrix by `M = diag(-1, 1, 1)` (`M * R * M`, `det = +1`).
#[inline]
fn mirror_rot_x_mat3(r: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [
        [r[0][0], -r[0][1], -r[0][2]],
        [-r[1][0], r[1][1], r[1][2]],
        [-r[2][0], r[2][1], r[2][2]],
    ]
}

/// Unit quaternion `[x, y, z, w]` rotating around glTF unit axis `axis` by `angle_rad`.
#[inline]
fn axis_angle_quat(axis: [f64; 3], angle_rad: f64) -> [f32; 4] {
    let half = angle_rad * 0.5;
    let (s, c) = half.sin_cos();
    let q = [
        (axis[0] * s) as f32,
        (axis[1] * s) as f32,
        (axis[2] * s) as f32,
        c as f32,
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3])
        .sqrt()
        .max(1e-12);
    [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BoardMaterial {
    /// Blanco por fuera y por dentro
    WhiteWhite,
    /// Blanco por fuera y marrón (kraft) por dentro
    WhiteKraft,
    /// Marrón (kraft) por fuera y por dentro
    KraftKraft,
}

impl BoardMaterial {
    pub fn label(self) -> &'static str {
        match self {
            BoardMaterial::WhiteWhite => "Blanco / Blanco",
            BoardMaterial::WhiteKraft => "Blanco / Marrón",
            BoardMaterial::KraftKraft => "Marrón / Marrón",
        }
    }

    /// Returns `(interior_top_rgb, exterior_bottom_rgb, corrugated_edge_rgb)`.
    /// Note: when folding upwards (+Z), the flat sheet's top (+half_t) becomes the INSIDE
    /// of the box, and the flat sheet's bottom (-half_t) becomes the OUTSIDE of the box.
    pub fn colors(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            BoardMaterial::WhiteWhite => ([226, 231, 238], [244, 246, 250], [186, 166, 138]),
            BoardMaterial::WhiteKraft => ([186, 144, 96], [244, 246, 250], [154, 118, 78]),
            BoardMaterial::KraftKraft => ([198, 158, 110], [176, 136, 92], [140, 102, 64]),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tri3D {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub normal: Vec3,
    pub na: Vec3,
    pub nb: Vec3,
    pub nc: Vec3,
    pub color: [u8; 3],
    pub ao_a: f32,
    pub ao_b: f32,
    pub ao_c: f32,
    pub uv_a: [f32; 2],
    pub uv_b: [f32; 2],
    pub uv_c: [f32; 2],
    pub board_uv_a: [f32; 2],
    pub board_uv_b: [f32; 2],
    pub board_uv_c: [f32; 2],
    pub is_base: bool,
    pub is_exterior: bool,
    pub is_edge: bool,
    pub face_id: usize,
}

/// 2D texture placement & orientation for exterior UV mapping on the folded 3D mesh.
#[derive(Debug, Clone, Copy, Default)]
pub struct ArtworkTransform {
    pub center: Vec2,
    pub width_mm: f64,
    pub height_mm: f64,
    pub rotation_deg: f64,
    pub flip_x: bool,
    pub flip_y: bool,
}

/// A single keyframe on a fold's timeline: normalized time `t` (`0.0..=1.0`) and signed angle (`-180.0..=180.0`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FoldKeyframe {
    pub t: f64,
    pub angle_deg: f64,
}

/// Multi-keyframe animation track for a single foldable panel / hinge:
/// allows overlapping folds (one fold starting before another finishes) and multi-stage fold curves.
#[derive(Debug, Clone, Copy)]
pub struct FoldKeyframeTrack<'a> {
    pub face_id: usize,
    pub keyframes: &'a [FoldKeyframe],
}

/// Evaluates a sorted list of `FoldKeyframe`s at normalized timeline position `t_norm` (`0.0..=1.0`).
/// - Before the first keyframe: holds `keyframes[0].angle_deg`.
/// - After the last keyframe: holds `keyframes[last].angle_deg`.
/// - Between adjacent keyframes: linearly interpolates `angle_deg`.
pub fn eval_keyframes_deg(keyframes: &[FoldKeyframe], t_norm: f64) -> f64 {
    if keyframes.is_empty() {
        return 0.0;
    }
    let t = t_norm.clamp(0.0, 1.0);
    if keyframes.len() == 1 || t <= keyframes[0].t {
        return keyframes[0].angle_deg;
    }
    let last = &keyframes[keyframes.len() - 1];
    if t >= last.t {
        return last.angle_deg;
    }
    for w in keyframes.windows(2) {
        let k0 = w[0];
        let k1 = w[1];
        if t >= k0.t && t <= k1.t {
            let span = k1.t - k0.t;
            if span.abs() < 1e-6 {
                return k1.angle_deg;
            }
            let u = ((t - k0.t) / span).clamp(0.0, 1.0);
            return k0.angle_deg + (k1.angle_deg - k0.angle_deg) * u;
        }
    }
    last.angle_deg
}

/// Per-fold keyframe track: lets the user specify when a specific fold starts & ends
/// on the 0..1 timeline, plus its initial and final/maximum angle in degrees (-180..=180).
#[derive(Debug, Clone, Copy)]
pub struct FoldTrackSpec {
    pub face_id: usize,
    pub start_t: f64,
    pub end_t: f64,
    pub start_deg: f64,
    pub end_deg: f64,
}

/// Optional per-face folding controls and exterior texture mapping for 3D assembly.
#[derive(Debug, Clone, Copy, Default)]
pub struct FoldOptions<'a> {
    pub root_face_id: Option<usize>,
    /// Ordered sequence of face IDs to fold one after another as `fold_progress` goes 0..1.
    pub fold_order: &'a [usize],
    /// Optional per-face numbered folding steps `(face_id, step_number)` (1-based).
    /// Multiple faces can share the same step number and fold simultaneously in that stage.
    /// When non-empty (and no explicit keyframe tracks are active), ONLY numbered faces fold;
    /// unnumbered faces remain at their base angle.
    pub numbered_steps: &'a [(usize, usize)],
    /// Face IDs that fold in the negative (opposite) direction.
    pub negative_faces: &'a [usize],
    /// When `Some(list)`, ONLY faces in `list` fold; unselected faces stay at their base angle.
    pub manual_faces: Option<&'a [usize]>,
    /// Frozen starting fold angles `(face_id, angle_rad)` used as the 0% pose of a new animation.
    pub base_angles_rad: &'a [(usize, f64)],
    /// Optional explicit per-face timeline tracks (start/end time + start/end angle in degrees).
    pub fold_tracks: &'a [FoldTrackSpec],
    /// Optional multi-keyframe per-face animation tracks supporting overlapping keyframes.
    pub keyframe_tracks: &'a [FoldKeyframeTrack<'a>],
    /// Optional per-face maximum angle caps `(face_id, max_abs_deg)` in degrees (`0.0..=180.0`):
    /// prevents a face from folding beyond its locked maximum angle even if the slider advances further.
    pub max_caps_deg: &'a [(usize, f64)],
    /// Optional 2D artwork transform for UV projection on exterior faces.
    pub artwork: Option<ArtworkTransform>,
    /// Optional die-cut crease crush depth (`0.0` = flat, `0.72` = default, up to `0.94` = deep groove).
    pub crease_depth: Option<f64>,
    /// Optional die-cut crease width multiplier relative to board thickness (`1.25` = default).
    pub crease_width_scale: Option<f64>,
}

/// Rigid placement in the printed-side 3D view, independent of the 2D die.
/// Identify the component by its base center rather than transient face indices.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ObjectPose {
    pub anchor: Vec2,
    pub offset: [f64; 3],
    pub degrees: [f64; 3],
}

impl ObjectPose {
    pub fn new(anchor: Vec2) -> Self {
        Self { anchor, offset: [0.; 3], degrees: [0.; 3] }
    }

    fn cad_transform(self) -> Transform3D {
        let pivot = Vec3::new(self.anchor.x, self.anchor.y, 0.);
        // X is reflected after folding, so angular Y and Z have reversed signs.
        let [x, y, z] = self.degrees.map(f64::to_radians);
        let turn = |axis, rad| Transform3D::rotation_around_axis(pivot, axis, rad);
        let mut xf = turn(Vec3::new(0., 0., 1.), -z)
            .compose(&turn(Vec3::new(0., 1., 0.), -y))
            .compose(&turn(Vec3::new(1., 0., 0.), x));
        let [dx, dy, dz] = self.offset;
        xf.t = xf.t + Vec3::new(-dx, dy, dz);
        xf
    }
}

/// A die can carry multiple separate blanks, e.g. a lid beside its tray.
/// Use the selected base for its component and the largest panel of each
/// other component. The mesh, editing handles and exported rig must agree.
fn fold_roots(
    planar: &PlanarGraph,
    primary: usize,
    adj: &[Vec<(usize, Vec2, Vec2)>],
) -> Vec<usize> {
    let mut seen = vec![false; adj.len()];
    let mut roots = Vec::new();
    let mut stack = Vec::new();
    for start in std::iter::once(primary).chain(0..adj.len()) {
        if seen[start] {
            continue;
        }
        let mut root = start;
        seen[start] = true;
        stack.push(start);
        while let Some(u) = stack.pop() {
            if start != primary && planar.faces[u].area_mm2 > planar.faces[root].area_mm2 {
                root = u;
            }
            for &(v, _, _) in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v);
                }
            }
        }
        roots.push(root);
    }
    roots
}

/// Map each face to the same component root used for folding and skinning.
pub fn object_roots(planar: &PlanarGraph) -> Vec<usize> {
    let n = planar.faces.len();
    if n == 0 { return Vec::new(); }
    let mut adj = vec![Vec::new(); n];
    for h in &planar.hinges {
        adj[h.face_a].push((h.face_b, h.p1, h.p2));
        adj[h.face_b].push((h.face_a, h.p1, h.p2));
    }
    let mut roots = vec![usize::MAX; n];
    for root in fold_roots(planar, planar.base_face_id.unwrap_or(0), &adj) {
        let mut stack = vec![root];
        roots[root] = root;
        while let Some(u) = stack.pop() {
            for &(v, _, _) in &adj[u] {
                if roots[v] == usize::MAX {
                    roots[v] = root;
                    stack.push(v);
                }
            }
        }
    }
    roots
}

fn pose_for_root(planar: &PlanarGraph, root: usize, poses: &[ObjectPose]) -> Option<Transform3D> {
    poses.iter().find(|p| p.anchor.dist(planar.faces[root].centroid) < 1e-5)
        .map(|p| p.cad_transform())
}

/// Plans a physically coherent, non-self-intersecting multi-stage folding sequence
/// `(face_id, step_number)` (1-based) adapted to the structural topology of `planar`:
/// - **Mailers / Double-wall Trays (e.g. FEFCO 0427 / `#150010`)**:
///   1) Primary walls (front/back carrying corner flaps) rise 90°,
///   2) Corner flaps fold 90° inward while side walls are still flat,
///   3) Secondary/outer side walls rise 90° cleanly outside the corner flaps,
///   4) Double-wall top rails fold 90° over the corner flaps,
///   5) Double-wall inner locking panels fold 90° down into the base slots,
///   6) Lid side dust wings fold 90° inward before the lid closes,
///   7) Top lid closes 90°,
///   8) Front tuck corner tabs fold 90° inward,
///   9) Front tuck flap closes 90° to seal the box.
/// - **Tubular Sleeves (B1 / RSC / Estuches / Tuck boxes)**:
///   1) Main body walls wrap into the rectangular tube by BFS depth (no sweeping collisions),
///   2) Minor / side dust flaps fold 90° inward first,
///   3) Major outer flaps / lids close 90° over the dust flaps (staggered if full-overlap),
///   4) Tuck tongues fold 90° into the box after their lid closes.
/// - **Simple Trays & General CAD Dielines**:
///   Opposite pairs of walls rise cleanly without colliding, followed by corner tabs and outer covers.
pub fn plan_coherent_auto_fold_steps(
    planar: &PlanarGraph,
    _root_face_id: Option<usize>,
) -> Vec<(usize, usize)> {
    let n_faces = planar.faces.len();
    if n_faces <= 1 || planar.hinges.is_empty() {
        return Vec::new();
    }
    let fold_root = planar
        .base_face_id
        .filter(|&id| id < n_faces && !planar.faces[id].is_hole)
        .or_else(|| planar.faces.iter().find(|f| !f.is_hole).map(|f| f.id))
        .unwrap_or(0);

    // 1. Build canonical BFS kinematic tree over solid (non-hole) faces
    let mut adj: Vec<Vec<(usize, Vec2, Vec2)>> = vec![Vec::new(); n_faces];
    for h in &planar.hinges {
        if h.face_a < n_faces
            && h.face_b < n_faces
            && !planar.faces[h.face_a].is_hole
            && !planar.faces[h.face_b].is_hole
        {
            adj[h.face_a].push((h.face_b, h.p1, h.p2));
            adj[h.face_b].push((h.face_a, h.p1, h.p2));
        }
    }

    let mut visited = vec![false; n_faces];
    let mut parent: Vec<Option<usize>> = vec![None; n_faces];
    let mut depth = vec![0usize; n_faces];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n_faces];
    let mut hinge_dir = vec![Vec2::new(1.0, 0.0); n_faces];
    let mut hinge_len = vec![0.0_f64; n_faces];
    let mut outward_span = vec![0.0_f64; n_faces];

    let mut q = VecDeque::new();
    for root in fold_roots(planar, fold_root, &adj) {
        visited[root] = true;
        q.push_back(root);
    }
    let mut bfs_order: Vec<usize> = Vec::new();

    while let Some(u) = q.pop_front() {
        for &(v, p1, p2) in &adj[u] {
            if visited[v] {
                continue;
            }
            visited[v] = true;
            parent[v] = Some(u);
            depth[v] = depth[u] + 1;
            children[u].push(v);
            let d = p2 - p1;
            let len = d.len().max(1e-6);
            let dir = Vec2::new(d.x / len, d.y / len);
            hinge_dir[v] = dir;
            hinge_len[v] = len;
            let span = planar.faces[v]
                .polygon
                .iter()
                .map(|&pt| {
                    let rel = pt - p1;
                    (rel.x * dir.y - rel.y * dir.x).abs()
                })
                .fold(0.0_f64, f64::max);
            outward_span[v] = span;
            bfs_order.push(v);
            q.push_back(v);
        }
    }

    if bfs_order.is_empty() {
        return Vec::new();
    }

    let is_parallel = |a: Vec2, b: Vec2| -> bool { (a.x * b.x + a.y * b.y).abs() > 0.7071 };
    let is_oblique = |d: Vec2| -> bool { d.x.abs() > 0.25 && d.y.abs() > 0.25 };

    let mut stage_of: Vec<Option<usize>> = vec![None; n_faces];

    fn assign_descendants_by_depth(
        root: usize,
        start_stage: usize,
        children: &[Vec<usize>],
        stage_of: &mut [Option<usize>],
    ) -> usize {
        let mut max_s = start_stage;
        let mut dq = VecDeque::new();
        for &c in &children[root] {
            dq.push_back((c, start_stage));
        }
        while let Some((node, st)) = dq.pop_front() {
            if stage_of[node].is_none() {
                stage_of[node] = Some(st);
                max_s = max_s.max(st + 1);
            }
            for &ch in &children[node] {
                dq.push_back((ch, st + 1));
            }
        }
        max_s
    }

    // Recursively schedules a closing lid/flap subtree so:
    // 1) Perpendicular dust wings / corner tabs fold IN first (before the lid/tuck enters the box),
    // 2) The lid/flap itself closes next,
    // 3) Parallel tuck tongues / extensions fold IN after the lid is closed.
    fn schedule_closing_subtree(
        fid: usize,
        start_stage: usize,
        children: &[Vec<usize>],
        hinge_dir: &[Vec2],
        stage_of: &mut [Option<usize>],
    ) -> usize {
        let is_par = |a: Vec2, b: Vec2| (a.x * b.x + a.y * b.y).abs() > 0.7071;
        let is_obl = |d: Vec2| d.x.abs() > 0.25 && d.y.abs() > 0.25;

        let mut perp_wings = Vec::new();
        let mut par_tucks = Vec::new();
        let mut obl_children = Vec::new();
        for &c in &children[fid] {
            if is_obl(hinge_dir[c]) {
                obl_children.push(c);
            } else if is_par(hinge_dir[c], hinge_dir[fid]) {
                par_tucks.push(c);
            } else {
                perp_wings.push(c);
            }
        }

        let mut cur = start_stage;
        if !perp_wings.is_empty() {
            let mut wing_end = cur + 1;
            for &w in &perp_wings {
                if stage_of[w].is_none() {
                    stage_of[w] = Some(cur);
                }
                let e = assign_descendants_by_depth(w, cur + 1, children, stage_of);
                wing_end = wing_end.max(e);
            }
            cur = wing_end;
        }

        if stage_of[fid].is_none() {
            stage_of[fid] = Some(cur);
        }
        let mut next = cur + 1;

        if !obl_children.is_empty() {
            for &oc in &obl_children {
                if stage_of[oc].is_none() {
                    stage_of[oc] = Some(cur);
                }
                let e = assign_descendants_by_depth(oc, cur + 1, children, stage_of);
                next = next.max(e);
            }
        }

        if !par_tucks.is_empty() {
            let mut tuck_end = next;
            for &t in &par_tucks {
                let e = schedule_closing_subtree(t, next, children, hinge_dir, stage_of);
                tuck_end = tuck_end.max(e);
            }
            next = tuck_end;
        }
        next
    }

    let analysis = crate::parametric::analyze_dieline(planar);
    let base_face = &planar.faces[fold_root];
    let base_area = base_face.area_mm2.max(1.0);
    let base_w = (base_face.bbox_max.x - base_face.bbox_min.x).max(1.0);
    let base_h = (base_face.bbox_max.y - base_face.bbox_min.y).max(1.0);

    match analysis.topology {
        crate::parametric::BoxTopology::SleeveHorizontal
        | crate::parametric::BoxTopology::SleeveVertical => {
            let sleeve_hinge_vertical =
                matches!(analysis.topology, crate::parametric::BoxTopology::SleeveHorizontal);
            let aligned_with_sleeve = |d: Vec2| -> bool {
                if is_oblique(d) {
                    false
                } else if sleeve_hinge_vertical {
                    d.y.abs() >= d.x.abs()
                } else {
                    d.x.abs() > d.y.abs()
                }
            };

            // Identify tubular body chain (all hinges along the sleeve axis from BASE)
            let mut is_body = vec![false; n_faces];
            is_body[fold_root] = true;
            let mut max_body_depth = 0usize;
            for &fid in &bfs_order {
                if let Some(p) = parent[fid] {
                    if is_body[p] && aligned_with_sleeve(hinge_dir[fid]) {
                        is_body[fid] = true;
                        stage_of[fid] = Some(depth[fid]);
                        max_body_depth = max_body_depth.max(depth[fid]);
                    }
                }
            }

            let mut cur_stage = max_body_depth + 1;

            // Collect end-closure roots branching off the tubular body walls
            let mut side_pos: Vec<usize> = Vec::new();
            let mut side_neg: Vec<usize> = Vec::new();
            for &fid in &bfs_order {
                if is_body[fid] {
                    continue;
                }
                if let Some(p) = parent[fid] {
                    if is_body[p] {
                        let fc = planar.faces[fid].centroid;
                        let pc = planar.faces[p].centroid;
                        let is_pos = if sleeve_hinge_vertical {
                            fc.y >= pc.y
                        } else {
                            fc.x >= pc.x
                        };
                        if is_pos {
                            side_pos.push(fid);
                        } else {
                            side_neg.push(fid);
                        }
                    }
                }
            }

            // Classify each end's closure roots into Minor/Dust flaps (fold first) vs Major/Lids (fold over them)
            let mut all_minor: Vec<usize> = Vec::new();
            let mut sides_major: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
            for (si, side_roots) in [&side_neg, &side_pos].into_iter().enumerate() {
                if side_roots.is_empty() {
                    continue;
                }
                let has_par_child = |r: usize| {
                    children[r]
                        .iter()
                        .any(|&c| !is_oblique(hinge_dir[c]) && is_parallel(hinge_dir[c], hinge_dir[r]))
                };
                let any_tuck_lid = side_roots.iter().any(|&r| has_par_child(r));
                let max_hl = side_roots
                    .iter()
                    .map(|&r| hinge_len[r])
                    .fold(0.0_f64, f64::max);
                let min_hl = side_roots
                    .iter()
                    .map(|&r| hinge_len[r])
                    .fold(f64::INFINITY, f64::min);
                let nearly_square = max_hl > 1e-3 && (min_hl / max_hl) >= 0.92;

                for &r in side_roots {
                    let is_minor = if any_tuck_lid {
                        !has_par_child(r)
                    } else if nearly_square {
                        parent[r].map_or(false, |p| depth[p] % 2 == 1)
                    } else {
                        hinge_len[r] < max_hl * 0.92
                    };
                    if is_minor {
                        all_minor.push(r);
                    } else {
                        sides_major[si].push(r);
                    }
                }
            }

            // Stage: fold all Minor / Dust flaps inward first
            if !all_minor.is_empty() {
                let mut minor_end = cur_stage + 1;
                for &m in &all_minor {
                    let e = schedule_closing_subtree(m, cur_stage, &children, &hinge_dir, &mut stage_of);
                    minor_end = minor_end.max(e);
                }
                cur_stage = minor_end;
            }

            // Stage: fold Major flaps / Lids + Tuck tongues over the already-folded dust flaps
            let opening_span = if sleeve_hinge_vertical {
                analysis.width_mm.min(analysis.length_mm).max(1.0)
            } else {
                analysis.width_mm.min(analysis.length_mm).max(1.0)
            };
            let mut major_end = cur_stage;
            for majors in &sides_major {
                if majors.is_empty() {
                    continue;
                }
                let total_major_span: f64 = majors.iter().map(|&r| outward_span[r]).sum();
                let overlaps = majors.len() >= 2 && total_major_span > opening_span * 1.08;
                let mut side_cursor = cur_stage;
                for &r in majors {
                    let e = schedule_closing_subtree(r, side_cursor, &children, &hinge_dir, &mut stage_of);
                    if overlaps {
                        side_cursor = e;
                    }
                    major_end = major_end.max(e);
                }
            }
            let _ = major_end;
        }
        crate::parametric::BoxTopology::Tray => {
            let walls = &children[fold_root];
            let base_min_dim = base_w.min(base_h);

            let is_rollover_rail = |w: usize, c: usize| -> bool {
                is_parallel(hinge_dir[c], hinge_dir[w])
                    && !children[c].is_empty()
                    && (outward_span[c] < 0.42 * outward_span[w].max(1.0)
                        || planar.faces[c].area_mm2 < 0.35 * planar.faces[w].area_mm2.max(1.0))
            };
            let is_main_lid = |w: usize, c: usize| -> bool {
                is_parallel(hinge_dir[c], hinge_dir[w])
                    && !is_rollover_rail(w, c)
                    && (planar.faces[c].area_mm2 >= 0.38 * base_area
                        || outward_span[c] >= 0.48 * base_min_dim)
            };
            let has_corner_flaps = |w: usize| -> bool {
                children[w]
                    .iter()
                    .any(|&c| !is_parallel(hinge_dir[c], hinge_dir[w]))
            };
            let has_rollover = |w: usize| -> bool {
                children[w].iter().any(|&c| is_rollover_rail(w, c))
            };

            let any_corner = walls.iter().any(|&w| has_corner_flaps(w));
            let any_rollover = walls.iter().any(|&w| has_rollover(w));

            let mut group_a: Vec<usize> = Vec::new();
            let mut group_b: Vec<usize> = Vec::new();
            if any_corner || any_rollover {
                for &w in walls {
                    if has_rollover(w) || (any_corner && !has_corner_flaps(w)) {
                        group_b.push(w);
                    } else {
                        group_a.push(w);
                    }
                }
                if group_a.is_empty() {
                    std::mem::swap(&mut group_a, &mut group_b);
                }
            } else {
                // Plain tray with no corner flaps & no double-walls: fold opposite wall pairs sequentially
                for &w in walls {
                    if hinge_dir[w].x.abs() >= hinge_dir[w].y.abs() {
                        group_a.push(w);
                    } else {
                        group_b.push(w);
                    }
                }
                if group_a.is_empty() {
                    std::mem::swap(&mut group_a, &mut group_b);
                }
            }

            let mut cur_stage = 1usize;

            // Stage 1: Group A primary walls rise 90°
            if !group_a.is_empty() {
                for &w in &group_a {
                    stage_of[w] = Some(cur_stage);
                }
                cur_stage += 1;
            }

            // Stage 2: Perpendicular corner flaps on Group A walls fold 90° inward (while Group B walls are still flat!)
            let mut a_corners_end = cur_stage;
            for &w in &group_a {
                for &c in &children[w] {
                    if !is_parallel(hinge_dir[c], hinge_dir[w]) {
                        stage_of[c] = Some(cur_stage);
                        let e = assign_descendants_by_depth(c, cur_stage + 1, &children, &mut stage_of);
                        a_corners_end = a_corners_end.max(e.max(cur_stage + 1));
                    }
                }
            }
            cur_stage = a_corners_end;

            // Stage 3: Group B secondary/outer side walls rise 90° outside the folded corner flaps
            if !group_b.is_empty() {
                for &w in &group_b {
                    stage_of[w] = Some(cur_stage);
                }
                cur_stage += 1;
            }

            // Stage 4: Any perpendicular corner flaps on Group B walls
            let mut b_corners_end = cur_stage;
            for &w in &group_b {
                for &c in &children[w] {
                    if !is_parallel(hinge_dir[c], hinge_dir[w]) {
                        stage_of[c] = Some(cur_stage);
                        let e = assign_descendants_by_depth(c, cur_stage + 1, &children, &mut stage_of);
                        b_corners_end = b_corners_end.max(e.max(cur_stage + 1));
                    }
                }
            }
            cur_stage = b_corners_end;

            // Stage 5+: Double-wall roll-over rails (A2/A10) and inner locking walls (A1/A11),
            // plus any small non-lid parallel lips on walls
            let mut rollover_end = cur_stage;
            for &w in walls {
                for &c in &children[w] {
                    if is_parallel(hinge_dir[c], hinge_dir[w]) && !is_main_lid(w, c) {
                        if stage_of[c].is_none() {
                            stage_of[c] = Some(cur_stage);
                        }
                        let e = assign_descendants_by_depth(c, cur_stage + 1, &children, &mut stage_of);
                        rollover_end = rollover_end.max(e.max(cur_stage + 1));
                    }
                }
            }
            cur_stage = rollover_end;

            // Final stages: Main Top Lids (e.g. Solapa sup-5), with dust wings folded BEFORE lid closes
            // and front tuck + tuck corner tabs closing AFTER lid closes!
            let mut lids: Vec<(usize, usize)> = Vec::new();
            for &w in walls {
                for &c in &children[w] {
                    if is_main_lid(w, c) {
                        lids.push((w, c));
                    }
                }
            }
            if !lids.is_empty() {
                let total_lid_span: f64 = lids.iter().map(|&(_, c)| outward_span[c]).sum();
                let lids_overlap = lids.len() >= 2 && total_lid_span > base_min_dim * 1.08;
                let mut lid_cursor = cur_stage;
                for &(_, lid) in &lids {
                    let e = schedule_closing_subtree(lid, lid_cursor, &children, &hinge_dir, &mut stage_of);
                    if lids_overlap {
                        lid_cursor = e;
                    }
                }
            }
        }
        _ => {
            // General fallback: fold sequentially by BFS depth from BASE
            for &fid in &bfs_order {
                stage_of[fid] = Some(depth[fid].max(1));
            }
        }
    }

    // Catch-all for any unassigned reachable solid face (e.g. unusual custom CAD branches)
    let mut fallback_base = stage_of
        .iter()
        .flatten()
        .copied()
        .max()
        .unwrap_or(0)
        + 1;
    let mut unassigned_by_depth: Vec<(usize, usize)> = bfs_order
        .iter()
        .copied()
        .filter(|&fid| stage_of[fid].is_none())
        .map(|fid| (depth[fid], fid))
        .collect();
    if !unassigned_by_depth.is_empty() {
        unassigned_by_depth.sort_unstable();
        let min_d = unassigned_by_depth[0].0;
        for (d, fid) in unassigned_by_depth {
            stage_of[fid] = Some(fallback_base + (d - min_d));
        }
        fallback_base += 1;
    }
    let _ = fallback_base;

    // Compact stage numbers cleanly to 1..=K with no empty gaps
    let mut used_stages: Vec<usize> = stage_of.iter().flatten().copied().collect();
    used_stages.sort_unstable();
    used_stages.dedup();

    let mut out = Vec::with_capacity(bfs_order.len());
    for &fid in &bfs_order {
        if let Some(raw_st) = stage_of[fid] {
            if let Ok(compact_idx) = used_stages.binary_search(&raw_st) {
                out.push((fid, compact_idx + 1));
            }
        }
    }
    out
}

/// Computes the exact current fold angle (in radians) for every face in `planar`
/// given `fold_progress` (`0.0` = 0°, `1.0` = 90°, `2.0` = 180°) and `opts`.
pub fn compute_current_face_angles(
    planar: &PlanarGraph,
    fold_progress: f64,
    opts: FoldOptions<'_>,
) -> Vec<(usize, f64)> {
    if planar.faces.is_empty() {
        return Vec::new();
    }
    let n_faces = planar.faces.len();
    // Always use the canonical geometric base face as the kinematic fold-angle root so changing
    // `Apoyo` (`opts.root_face_id`) NEVER alters or discards existing fold tracks / angles!
    let fold_root = planar.base_face_id.unwrap_or(0).min(n_faces - 1);
    let support_root = opts
        .root_face_id
        .or(planar.base_face_id)
        .unwrap_or(0)
        .min(n_faces - 1);
    let global_p = fold_progress.clamp(0.0, 2.0);
    let slider_deg = global_p * 90.0;

    let mut base_angle_map = vec![0.0_f64; n_faces];
    for &(fid, ang) in opts.base_angles_rad {
        if fid < n_faces {
            base_angle_map[fid] = ang;
        }
    }

    let mut cap_map: Vec<Option<f64>> = vec![None; n_faces];
    for &(fid, cap) in opts.max_caps_deg {
        if fid < n_faces {
            cap_map[fid] = Some(cap.abs().clamp(0.0, 180.0));
        }
    }

    let mut order_slot: Vec<Option<usize>> = vec![None; n_faces];
    let mut ordered_count = 0usize;
    for &fid in opts.fold_order {
        if fid < n_faces && fid != fold_root && order_slot[fid].is_none() {
            order_slot[fid] = Some(ordered_count);
            ordered_count += 1;
        }
    }
    let has_unordered = ordered_count > 0
        && (0..n_faces).any(|fid| {
            fid != fold_root
                && order_slot[fid].is_none()
                && opts.manual_faces.map_or(true, |m| m.contains(&fid))
        });
    let total_stages = if ordered_count > 0 {
        ordered_count + usize::from(has_unordered)
    } else {
        1
    };

    let mut unique_steps: Vec<usize> = opts
        .numbered_steps
        .iter()
        .filter_map(|&(fid, step)| {
            if fid < n_faces && fid != fold_root && step > 0 {
                Some(step)
            } else {
                None
            }
        })
        .collect();
    unique_steps.sort_unstable();
    unique_steps.dedup();
    let has_numbered_steps = !unique_steps.is_empty();
    let mut numbered_stage: Vec<Option<usize>> = vec![None; n_faces];
    if has_numbered_steps {
        for &(fid, step) in opts.numbered_steps {
            if fid < n_faces && fid != fold_root && step > 0 {
                if let Ok(stage_idx) = unique_steps.binary_search(&step) {
                    numbered_stage[fid] = Some(stage_idx);
                }
            }
        }
    }

    let has_keyframe_tracks = !opts.keyframe_tracks.is_empty();
    let mut raw_angles = vec![0.0_f64; n_faces];
    for fid in 0..n_faces {
        // Skip fold_root unless the user explicitly chose a different Apoyo AND explicitly
        // targeted fold_root (e.g. set Apoyo first, then clicked canonical base to fold it).
        let explicit_on_root = fid == fold_root
            && support_root != fold_root
            && if has_keyframe_tracks {
                opts.keyframe_tracks.iter().any(|t| t.face_id == fid)
            } else {
                opts.fold_tracks.iter().any(|t| t.face_id == fid)
                    || opts.fold_order.contains(&fid)
                    || opts.manual_faces.is_some_and(|m| m.contains(&fid))
            };
        if fid == fold_root && !explicit_on_root {
            continue;
        }
        // 0. Explicit multi-keyframe animation track (supports overlapping folds & arbitrary keyframes)
        if let Some(ktr) = opts.keyframe_tracks.iter().find(|t| t.face_id == fid) {
            let t_norm = (global_p * 0.5).clamp(0.0, 1.0);
            let mut deg = eval_keyframes_deg(ktr.keyframes, t_norm).clamp(-180.0, 180.0);
            if let Some(cap) = cap_map[fid] {
                deg = deg.clamp(-cap, cap);
            }
            raw_angles[fid] = deg.to_radians();
            continue;
        }
        // When explicit keyframe tracks are active, non-track faces NEVER auto-fold from slider/order!
        if has_keyframe_tracks {
            raw_angles[fid] = base_angle_map[fid];
            continue;
        }
        // 1. Explicit per-fold keyframe track (start/end % on 0..1 timeline, start/end ° up to ±180°)
        if let Some(tr) = opts.fold_tracks.iter().find(|t| t.face_id == fid) {
            let t_norm = (global_p * 0.5).clamp(0.0, 1.0);
            let u = if t_norm <= tr.start_t {
                0.0
            } else if t_norm >= tr.end_t || (tr.end_t - tr.start_t).abs() < 1e-6 {
                1.0
            } else {
                ((t_norm - tr.start_t) / (tr.end_t - tr.start_t)).clamp(0.0, 1.0)
            };
            let mut deg = tr.start_deg + (tr.end_deg - tr.start_deg) * u;
            if let Some(cap) = cap_map[fid] {
                if tr.end_deg >= tr.start_deg {
                    deg = deg.min(cap.max(tr.start_deg));
                } else {
                    deg = deg.max((-cap).min(tr.start_deg));
                }
            }
            raw_angles[fid] = deg.to_radians();
            continue;
        }

        // 1.5 Numbered folding steps: faces sharing a step number fold simultaneously;
        // unnumbered faces remain completely flat (at their base angle).
        if has_numbered_steps {
            let base_deg = base_angle_map[fid].to_degrees();
            if let Some(stage_idx) = numbered_stage[fid] {
                let sign = if opts.negative_faces.contains(&fid) {
                    -1.0
                } else {
                    1.0
                };
                let n = unique_steps.len() as f64;
                let stage = stage_idx as f64;
                let mut deg = if global_p <= 1.0 {
                    let child_t = (global_p * n - stage).clamp(0.0, 1.0);
                    base_deg + (sign * 90.0 - base_deg) * child_t
                } else {
                    let extra_t = ((global_p - 1.0) * n - stage).clamp(0.0, 1.0);
                    sign * (90.0 + 90.0 * extra_t)
                };
                if let Some(cap) = cap_map[fid] {
                    if sign >= 0.0 {
                        deg = deg.min(cap.max(base_deg));
                    } else {
                        deg = deg.max((-cap).min(base_deg));
                    }
                }
                raw_angles[fid] = deg.to_radians();
            } else {
                raw_angles[fid] = base_angle_map[fid];
            }
            continue;
        }

        // 2. Non-track face: frozen base angle, sequential fold_order, or direct manual/auto fold
        let base_deg = base_angle_map[fid].to_degrees();
        let should_fold = opts
            .manual_faces
            .map_or(true, |selected| selected.contains(&fid));
        if !should_fold {
            raw_angles[fid] = base_deg.to_radians();
            continue;
        }

        let sign = if opts.negative_faces.contains(&fid) {
            -1.0
        } else {
            1.0
        };

        let mut deg = if ordered_count > 0 {
            let stage = order_slot[fid].unwrap_or(ordered_count) as f64;
            let n = total_stages as f64;
            if global_p <= 1.0 {
                let child_t = (global_p * n - stage).clamp(0.0, 1.0);
                base_deg + (sign * 90.0 - base_deg) * child_t
            } else {
                let extra_t = (global_p - 1.0).clamp(0.0, 1.0);
                sign * (90.0 + 90.0 * extra_t)
            }
        } else if base_deg.abs() < 1e-6 {
            // Direct 1:1 angle mapping: slider 0°..=180° folds directly 0°..=±180°
            sign * slider_deg
        } else {
            // Smoothly continue folding from frozen pose `base_deg` by `sign * slider_deg`
            (base_deg + sign * slider_deg).clamp(-180.0, 180.0)
        };

        // Apply per-face locked maximum angle cap (prevents folding past locked max!)
        if let Some(cap) = cap_map[fid] {
            if sign >= 0.0 {
                deg = deg.min(cap.max(base_deg));
            } else {
                deg = deg.max((-cap).min(base_deg));
            }
        }

        raw_angles[fid] = deg.to_radians();
    }

    // If user set Apoyo != fold_root first and then folded `fold_root` itself, transfer that angle
    // onto the hinge child on the path from `fold_root` to `support_root` if not already folded.
    if support_root != fold_root && raw_angles[fold_root].abs() > 1e-6 {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_faces];
        for h in &planar.hinges {
            if h.face_a < n_faces && h.face_b < n_faces {
                adj[h.face_a].push(h.face_b);
                adj[h.face_b].push(h.face_a);
            }
        }
        let mut parent = vec![None; n_faces];
        let mut visited = vec![false; n_faces];
        let mut q = VecDeque::new();
        visited[fold_root] = true;
        q.push_back(fold_root);
        while let Some(u) = q.pop_front() {
            if u == support_root {
                break;
            }
            for &v in &adj[u] {
                if !visited[v] {
                    visited[v] = true;
                    parent[v] = Some(u);
                    q.push_back(v);
                }
            }
        }
        if visited[support_root] {
            let mut cur = support_root;
            while let Some(p) = parent[cur] {
                if p == fold_root {
                    let cur_has_track = opts.keyframe_tracks.iter().any(|t| t.face_id == cur)
                        || opts.fold_tracks.iter().any(|t| t.face_id == cur);
                    if !cur_has_track && raw_angles[cur].abs() < 1e-6 {
                        raw_angles[cur] = raw_angles[fold_root];
                    }
                    break;
                }
                cur = p;
            }
        }
        raw_angles[fold_root] = 0.0;
    }

    let mut out = Vec::with_capacity(n_faces);
    for (fid, &rad) in raw_angles.iter().enumerate() {
        if fid != fold_root && rad.abs() > 1e-6 {
            out.push((fid, rad));
        }
    }
    out
}

/// 2D kinematic tree hinge link between a stationary parent face and a moving child face
/// relative to the active `Apoyo` (`support_root`), paired with its `canonical_face_id` in `fold_root`'s tree.
#[derive(Debug, Clone, Copy)]
pub struct PlanarHingeLink {
    pub parent_face_id: usize,
    pub child_face_id: usize,
    pub canonical_face_id: usize,
    pub p1_2d: Vec2,
    pub p2_2d: Vec2,
    pub mid_2d: Vec2,
}

/// 3D geometric & kinematic descriptor of a fold crease (hinge rotation axis) in the current 3D pose.
#[derive(Debug, Clone, Copy)]
pub struct Hinge3D {
    /// Face on the stationary (`Apoyo`) side of this hinge.
    pub parent_face_id: usize,
    /// Face on the moving side of this hinge (away from `Apoyo`).
    pub child_face_id: usize,
    /// Canonical face ID in `fold_root`'s spanning tree (matches `FoldOptions` face IDs).
    pub canonical_face_id: usize,
    /// 2D midpoint of the crease in dieline coordinates (for persistent hinge identification).
    pub mid_2d: Vec2,
    /// 3D start point of the full merged crease axis in current world coordinates.
    pub p1_3d: Vec3,
    /// 3D end point of the full merged crease axis in current world coordinates.
    pub p2_3d: Vec3,
    /// 3D midpoint of the crease axis (`(p1_3d + p2_3d) * 0.5`) — exact Blender gizmo origin on the axis!
    pub pivot_3d: Vec3,
    /// Unit 3D rotation axis vector oriented so `+angle` folds in the positive valley direction.
    pub axis_3d: Vec3,
    /// Unit 3D vector perpendicular to `axis_3d` lying in `parent_face_id`'s plane (the `0°` rest direction).
    pub ref_zero_dir_3d: Vec3,
    /// Unit 3D vector perpendicular to `axis_3d` lying in `child_face_id`'s plane (current folded direction).
    pub child_dir_3d: Vec3,
    /// Current signed dihedral fold angle in degrees (`-180.0 ..= 180.0`).
    pub current_angle_deg: f64,
}

/// Computes the canonical kinematic hinge spanning tree of `planar` and orients every active fold hinge
/// relative to `support_root_opt` (falling back to `planar.base_face_id`), merging split collinear crease segments.
pub fn compute_hinge_links(
    planar: &PlanarGraph,
    support_root_opt: Option<usize>,
) -> Vec<PlanarHingeLink> {
    let n_faces = planar.faces.len();
    if n_faces <= 1 || planar.hinges.is_empty() {
        return Vec::new();
    }
    let fold_root = planar.base_face_id.unwrap_or(0).min(n_faces - 1);
    let support_root = support_root_opt
        .or(planar.base_face_id)
        .unwrap_or(0)
        .min(n_faces - 1);

    // 1. Build canonical BFS spanning forest starting at `fold_root` (exact neighbor order of `planar.hinges`)
    let mut adj: Vec<Vec<(usize, Vec2, Vec2)>> = vec![Vec::new(); n_faces];
    for h in &planar.hinges {
        if h.face_a < n_faces && h.face_b < n_faces {
            adj[h.face_a].push((h.face_b, h.p1, h.p2));
            adj[h.face_b].push((h.face_a, h.p1, h.p2));
        }
    }

    // Helper: merge all collinear FoldHinge sub-segments shared between `u` and `v`.
    let merged_crease_2d = |u: usize, v: usize, seed_p1: Vec2, seed_p2: Vec2| -> (Vec2, Vec2) {
        let mut best_p1 = seed_p1;
        let mut best_p2 = seed_p2;
        let mut best_len = seed_p1.dist(seed_p2);
        for &(neighbor, p1, p2) in &adj[u] {
            if neighbor == v && p1.dist(p2) > best_len {
                best_len = p1.dist(p2);
                best_p1 = p1;
                best_p2 = p2;
            }
        }
        let Some(dir) = (best_p2 - best_p1).normalized() else {
            return (seed_p1, seed_p2);
        };
        let nrm = Vec2::new(-dir.y, dir.x);
        let mut min_t = 0.0_f64;
        let mut max_t = best_len;
        for &(neighbor, p1, p2) in &adj[u] {
            if neighbor != v {
                continue;
            }
            if let Some(hd) = (p2 - p1).normalized() {
                if dir.dot(hd).abs() >= 0.998
                    && (p1 - best_p1).dot(nrm).abs() <= 0.6
                    && (p2 - best_p1).dot(nrm).abs() <= 0.6
                {
                    let t1 = (p1 - best_p1).dot(dir);
                    let t2 = (p2 - best_p1).dot(dir);
                    min_t = min_t.min(t1).min(t2);
                    max_t = max_t.max(t1).max(t2);
                }
            }
        }
        (best_p1 + dir * min_t, best_p1 + dir * max_t)
    };

    struct CanonEdge {
        u: usize,
        v: usize,
        canonical_fid: usize,
        mp1: Vec2,
        mp2: Vec2,
    }

    let mut canon_edges: Vec<CanonEdge> = Vec::with_capacity(n_faces.saturating_sub(1));
    let mut visited = vec![false; n_faces];
    let roots = fold_roots(planar, fold_root, &adj);
    for &start in &roots {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut q = VecDeque::new();
        q.push_back(start);
        while let Some(p) = q.pop_front() {
            for &(c, hp1, hp2) in &adj[p] {
                if visited[c] {
                    continue;
                }
                visited[c] = true;
                let (mp1, mp2) = merged_crease_2d(p, c, hp1, hp2);
                canon_edges.push(CanonEdge {
                    u: p,
                    v: c,
                    canonical_fid: c,
                    mp1,
                    mp2,
                });
                q.push_back(c);
            }
        }
    }

    // 2. Re-orient the spanning forest from `support_root` so every hinge knows its stationary parent
    //    and moving child relative to the currently grounded `Apoyo` face!
    let mut tree_adj: Vec<Vec<usize>> = vec![Vec::new(); n_faces];
    for (ei, e) in canon_edges.iter().enumerate() {
        tree_adj[e.u].push(ei);
        tree_adj[e.v].push(ei);
    }

    let mut links = Vec::with_capacity(canon_edges.len());
    let mut vis_re = vec![false; n_faces];
    for start in std::iter::once(support_root).chain(roots) {
        if vis_re[start] {
            continue;
        }
        vis_re[start] = true;
        let mut q = VecDeque::new();
        q.push_back(start);
        while let Some(parent_vis) = q.pop_front() {
            for &ei in &tree_adj[parent_vis] {
                let e = &canon_edges[ei];
                let child_vis = if e.u == parent_vis { e.v } else { e.u };
                if vis_re[child_vis] {
                    continue;
                }
                vis_re[child_vis] = true;
                let child_c = planar.faces[child_vis].centroid;
                let u2 = e.mp2 - e.mp1;
                let d2 = child_c - e.mp1;
                let (p1_2d, p2_2d) = if u2.cross(d2) >= 0.0 {
                    (e.mp1, e.mp2)
                } else {
                    (e.mp2, e.mp1)
                };
                links.push(PlanarHingeLink {
                    parent_face_id: parent_vis,
                    child_face_id: child_vis,
                    canonical_face_id: e.canonical_fid,
                    p1_2d,
                    p2_2d,
                    mid_2d: p1_2d.mid(p2_2d),
                });
                q.push_back(child_vis);
            }
        }
    }
    links
}

#[derive(Debug, Clone, Default)]
pub struct FoldedMesh3D {
    pub tris: Vec<Tri3D>,
    pub outline_edges: Vec<(Vec3, Vec3, bool)>, // (a, b, is_fold_hinge)
    pub hinges_3d: Vec<Hinge3D>,
    pub support_footprint: Vec<Vec3>,
    pub root_face_id: Option<usize>,
    pub center: Vec3,
    pub radius: f64,
    pub min_z: f64,
    pub face_count: usize,
    pub folded_count: usize,
}

fn tri_cross_2d(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn pt_in_tri_2d(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let c1 = tri_cross_2d(a, b, p);
    let c2 = tri_cross_2d(b, c, p);
    let c3 = tri_cross_2d(c, a, p);
    let has_neg = c1 < 0.0 || c2 < 0.0 || c3 < 0.0;
    let has_pos = c1 > 0.0 || c2 > 0.0 || c3 > 0.0;
    !(has_neg && has_pos)
}

/// Ear-clipping triangulation of a CCW 2D polygon returning vertex index triples.
/// Safely handles duplicate bridge vertices produced by `triangulate_ccw_with_holes`.
fn triangulate_ccw(poly: &[Vec2]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    let mut guard = n * n + 8;
    let mut i = 0usize;
    let mut relaxed = false;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let len = idx.len();
        let prev = idx[(i + len - 1) % len];
        let curr = idx[i % len];
        let next = idx[(i + 1) % len];
        let a = poly[prev];
        let b = poly[curr];
        let c = poly[next];
        // Collapse zero-length edges or 180° slit spikes (A -> B -> A) immediately
        if a.dist(b) < 1e-7 || b.dist(c) < 1e-7 || a.dist(c) < 1e-7 {
            idx.remove(i % len);
            if i >= idx.len() {
                i = 0;
            }
            continue;
        }
        let cross = tri_cross_2d(a, b, c);
        // Strip strictly collinear pass-through vertices so they never block valid ears
        if cross.abs() <= 1e-7 && (b.x - a.x) * (c.x - b.x) + (b.y - a.y) * (c.y - b.y) >= 0.0 {
            idx.remove(i % len);
            if i >= idx.len() {
                i = 0;
            }
            continue;
        }
        if cross > 1e-6 || (relaxed && cross >= -1e-6) {
            let mut inside = false;
            for &k in &idx {
                if k == prev || k == curr || k == next {
                    continue;
                }
                let pk = poly[k];
                // Skip coincident bridge endpoints from hole splicing
                if pk.dist(a) < 1e-7 || pk.dist(b) < 1e-7 || pk.dist(c) < 1e-7 {
                    continue;
                }
                if pt_in_tri_2d(pk, a, b, c) {
                    inside = true;
                    break;
                }
            }
            if !inside {
                if cross.abs() > 1e-8 {
                    out.push([prev, curr, next]);
                }
                idx.remove(i % len);
                relaxed = false;
                if i >= idx.len() {
                    i = 0;
                }
                continue;
            }
        }
        i = (i + 1) % idx.len();
        if !relaxed && guard < n * 2 {
            relaxed = true;
        }
    }
    if idx.len() == 3 {
        let a = poly[idx[0]];
        let b = poly[idx[1]];
        let c = poly[idx[2]];
        if tri_cross_2d(a, b, c).abs() > 1e-8 {
            out.push([idx[0], idx[1], idx[2]]);
        }
    }
    out
}

fn polygon_signed_area_2d(poly: &[Vec2]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        s += a.x * b.y - b.x * a.y;
    }
    0.5 * s
}

fn clean_ring_2d(ring: &[Vec2], want_ccw: bool) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = Vec::with_capacity(ring.len());
    for &p in ring {
        if pts.last().map_or(true, |last| last.dist(p) > 1e-6) {
            pts.push(p);
        }
    }
    while pts.len() >= 2 && pts.first().unwrap().dist(*pts.last().unwrap()) <= 1e-6 {
        pts.pop();
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    let area = polygon_signed_area_2d(&pts);
    if (want_ccw && area < 0.0) || (!want_ccw && area > 0.0) {
        pts.reverse();
    }
    pts
}

/// Triangulates a CCW outer polygon with zero or more interior cutout holes using
/// Eberly's mutually-visible horizontal bridge splicing + ear clipping.
/// Returns `(merged_vertices, triangle_index_triples)`.
pub fn triangulate_ccw_with_holes(outer: &[Vec2], holes: &[Vec<Vec2>]) -> (Vec<Vec2>, Vec<[usize; 3]>) {
    if holes.is_empty() {
        return (outer.to_vec(), triangulate_ccw(outer));
    }
    let mut poly = clean_ring_2d(outer, true);
    if poly.len() < 3 {
        return (Vec::new(), Vec::new());
    }

    // Prepare CW hole rings sorted by descending maximum X coordinate (rightmost hole bridged first)
    let mut cw_holes: Vec<(f64, usize, Vec<Vec2>)> = holes
        .iter()
        .filter_map(|h| {
            let cleaned = clean_ring_2d(h, false);
            if cleaned.len() < 3 {
                return None;
            }
            let (m_idx, m_pt) = cleaned
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    a.x.total_cmp(&b.x).then_with(|| b.y.total_cmp(&a.y))
                })?;
            Some((m_pt.x, m_idx, cleaned))
        })
        .collect();
    cw_holes.sort_by(|a, b| b.0.total_cmp(&a.0));

    for (_, m_idx, hole) in cw_holes {
        let m = hole[m_idx];
        let n = poly.len();
        let mut best_ix = f64::INFINITY;
        let mut hit_v_idx: Option<usize> = None;

        // Cast +X ray from rightmost hole vertex `m` against all edges of `poly`
        for i in 0..n {
            let j = (i + 1) % n;
            let a = poly[i];
            let b = poly[j];
            if (a.y <= m.y && b.y > m.y) || (b.y <= m.y && a.y > m.y) {
                let dy = b.y - a.y;
                if dy.abs() > 1e-12 {
                    let ix = a.x + (m.y - a.y) * (b.x - a.x) / dy;
                    if ix >= m.x - 1e-7 && ix < best_ix {
                        best_ix = ix;
                        hit_v_idx = Some(if a.x >= b.x { i } else { j });
                    }
                }
            } else if (a.y - m.y).abs() <= 1e-7 && a.x >= m.x - 1e-7 && a.x < best_ix {
                best_ix = a.x;
                hit_v_idx = Some(i);
            }
        }

        let bridge_idx = if let Some(p_idx) = hit_v_idx {
            let i_pt = Vec2::new(best_ix, m.y);
            let p_pt = poly[p_idx];
            let mut chosen = p_idx;
            if p_pt.dist(i_pt) > 1e-7 {
                // Check if any reflex vertex of `poly` lies inside triangle (m, i_pt, p_pt)
                let mut best_angle = f64::INFINITY;
                let mut best_dist = f64::INFINITY;
                for k in 0..n {
                    if k == p_idx {
                        continue;
                    }
                    let rk = poly[k];
                    if rk.x < m.x - 1e-7 || rk.dist(m) < 1e-7 || rk.dist(p_pt) < 1e-7 {
                        continue;
                    }
                    let prev = poly[(k + n - 1) % n];
                    let next = poly[(k + 1) % n];
                    if tri_cross_2d(prev, rk, next) >= 1e-7 {
                        continue; // strictly convex vertex cannot block visibility
                    }
                    if pt_in_tri_2d(rk, m, i_pt, p_pt) {
                        let ang = (rk.y - m.y).abs().atan2((rk.x - m.x).max(1e-9));
                        let d = rk.dist(m);
                        if ang < best_angle - 1e-7 || ((ang - best_angle).abs() <= 1e-7 && d < best_dist) {
                            best_angle = ang;
                            best_dist = d;
                            chosen = k;
                        }
                    }
                }
            }
            chosen
        } else {
            (0..n)
                .min_by(|&a, &b| poly[a].dist(m).total_cmp(&poly[b].dist(m)))
                .unwrap_or(0)
        };

        // Splice bridge: poly[..=bridge_idx] -> hole (full CW loop from m_idx) -> poly[bridge_idx..]
        let mut merged = Vec::with_capacity(n + hole.len() + 2);
        merged.extend_from_slice(&poly[..=bridge_idx]);
        for k in 0..=hole.len() {
            merged.push(hole[(m_idx + k) % hole.len()]);
        }
        merged.push(poly[bridge_idx]);
        if bridge_idx + 1 < n {
            merged.extend_from_slice(&poly[bridge_idx + 1..]);
        }
        poly = merged;
    }

    let tris = triangulate_ccw(&poly);
    (poly, tris)
}

/// Precomputed unit tangent and inward normal of a fold crease line belonging to a face.
#[derive(Debug, Clone, Copy)]
struct FaceHingeData {
    p1: Vec2,
    len: f64,
    tx: f64,
    ty: f64,
    nx: f64,
    ny: f64,
}

/// Sutherland-Hodgman clip of a 2D polygon against half-plane `(p - line_pt) · normal >= 0` (or `<= 0`).
fn clip_polygon_half_plane(poly: &[Vec2], line_pt: Vec2, normal: Vec2, keep_ge: bool) -> Vec<Vec2> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(poly.len() + 2);
    let eps = 1e-6;
    for i in 0..poly.len() {
        let cur = poly[i];
        let prev = poly[(i + poly.len() - 1) % poly.len()];
        let d_cur = (cur.x - line_pt.x) * normal.x + (cur.y - line_pt.y) * normal.y;
        let d_prev = (prev.x - line_pt.x) * normal.x + (prev.y - line_pt.y) * normal.y;
        let cur_in = if keep_ge { d_cur >= -eps } else { d_cur <= eps };
        let prev_in = if keep_ge { d_prev >= -eps } else { d_prev <= eps };
        if cur_in != prev_in {
            let denom = d_prev - d_cur;
            let t = if denom.abs() > 1e-12 { d_prev / denom } else { 0.5 };
            out.push(Vec2::new(
                prev.x + t * (cur.x - prev.x),
                prev.y + t * (cur.y - prev.y),
            ));
        }
        if cur_in {
            out.push(cur);
        }
    }
    out
}

/// Evaluates the symmetrical die-cut crease crushing ("hendido chafado por ambas caras") field
/// at any 2D point `p` inside a panel relative to all fold hinges touching that panel:
/// - `scale_z` in `[1.0 - crush_depth, 1.0]` pinches BOTH `+half_t` and `-half_t` symmetrically toward `z = 0`.
/// - `(grad_x, grad_y)` tilts surface normals smoothly into the crushed crease groove.
/// - `shade` gently darkens pressed fibers inside the crease valley.
fn evaluate_crease_crush_field(
    p: Vec2,
    hinges: &[FaceHingeData],
    crease_w: f64,
    crush_depth: f64,
) -> (f64, f64, f64, f64) {
    if crush_depth <= 0.001 || crease_w <= 0.05 || hinges.is_empty() {
        return (1.0, 0.0, 0.0, 1.0);
    }
    let mut min_scale_z = 1.0_f64;
    let mut grad_x = 0.0_f64;
    let mut grad_y = 0.0_f64;
    for hd in hinges {
        let d_perp = (p.x - hd.p1.x) * hd.nx + (p.y - hd.p1.y) * hd.ny;
        if d_perp < -0.25 || d_perp >= crease_w {
            continue;
        }
        let along = (p.x - hd.p1.x) * hd.tx + (p.y - hd.p1.y) * hd.ty;
        if along < -crease_w || along > hd.len + crease_w {
            continue;
        }
        let s = (d_perp.max(0.0) / crease_w).clamp(0.0, 1.0);
        // Smooth die-cut crease channel profile: s=0 -> 1-crush_depth, s=1 -> 1.0
        let smooth = s * s * (3.0 - 2.0 * s);
        let scale = (1.0 - crush_depth) + crush_depth * smooth;
        let d_scale_d_perp = (crush_depth * 6.0 * s * (1.0 - s)) / crease_w;
        if scale < min_scale_z {
            min_scale_z = scale;
        }
        grad_x += d_scale_d_perp * hd.nx;
        grad_y += d_scale_d_perp * hd.ny;
    }
    let compression = (1.0 - min_scale_z) / crush_depth.max(0.01);
    let shade = 1.0 - 0.28 * compression;
    (min_scale_z, grad_x, grad_y, shade)
}

#[inline]
fn apply_shade_rgb(rgb: [u8; 3], shade: f64) -> [u8; 3] {
    let s = shade.clamp(0.4, 1.0);
    [
        ((rgb[0] as f64) * s).round().clamp(0.0, 255.0) as u8,
        ((rgb[1] as f64) * s).round().clamp(0.0, 255.0) as u8,
        ((rgb[2] as f64) * s).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Builds a 3D folded solid mesh from the planar graph using BFS kinematics from `base_face_id`.
/// `fold_progress`: 0.0 (flat) ..= 1.0 (90 deg) ..= 2.0 (180 deg).
pub fn build_folded_mesh(
    planar: &PlanarGraph,
    fold_progress: f64,
    thickness_mm: f64,
    material: BoardMaterial,
) -> FoldedMesh3D {
    build_folded_mesh_with_root(planar, planar.base_face_id, fold_progress, thickness_mm, material)
}

/// Builds a 3D folded solid mesh keeping `root_face_id` (falling back to `planar.base_face_id`)
/// resting flat on the Z = 0.0 floor plane of the 3D space while all connected faces fold up from it.
pub fn build_folded_mesh_with_root(
    planar: &PlanarGraph,
    root_face_id: Option<usize>,
    fold_progress: f64,
    thickness_mm: f64,
    material: BoardMaterial,
) -> FoldedMesh3D {
    build_folded_mesh_with_options(
        planar,
        fold_progress,
        thickness_mm,
        material,
        FoldOptions {
            root_face_id,
            ..Default::default()
        },
    )
}

/// Builds a 3D folded solid mesh with full support for custom Apoyo root, sequential fold order,
/// negative-direction folds, manual-only face folding, and 2D-to-3D exterior UV texture mapping.
pub fn build_folded_mesh_with_options(
    planar: &PlanarGraph,
    fold_progress: f64,
    thickness_mm: f64,
    material: BoardMaterial,
    opts: FoldOptions<'_>,
) -> FoldedMesh3D {
    build_placed_mesh(planar, fold_progress, thickness_mm, material, opts, &[])
}

pub fn build_placed_mesh(
    planar: &PlanarGraph,
    fold_progress: f64,
    thickness_mm: f64,
    material: BoardMaterial,
    opts: FoldOptions<'_>,
    poses: &[ObjectPose],
) -> FoldedMesh3D {
    let mut mesh = FoldedMesh3D::default();
    if planar.faces.is_empty() {
        return mesh;
    }

    let n_faces = planar.faces.len();
    // Canonical kinematic fold root: ALWAYS planar.base_face_id so changing Apoyo NEVER breaks
    // any already-folded panels or animation tracks!
    let fold_root = planar.base_face_id.unwrap_or(0).min(n_faces - 1);
    let support_root = opts
        .root_face_id
        .or(planar.base_face_id)
        .unwrap_or(0)
        .min(n_faces - 1);
    mesh.root_face_id = Some(support_root);

    let mut face_angles = vec![0.0_f64; n_faces];
    for (fid, ang) in compute_current_face_angles(planar, fold_progress, opts) {
        if fid < n_faces {
            face_angles[fid] = ang;
        }
    }

    // Build adjacency list from fold hinges
    let mut adj: Vec<Vec<(usize, Vec2, Vec2)>> = vec![Vec::new(); n_faces];
    for h in &planar.hinges {
        if h.face_a < n_faces && h.face_b < n_faces {
            adj[h.face_a].push((h.face_b, h.p1, h.p2));
            adj[h.face_b].push((h.face_a, h.p1, h.p2));
        }
    }

    // Place each independent blank on the same table in its original XY position.
    let mut transforms: Vec<Option<Transform3D>> = vec![None; n_faces];
    let mut queue = VecDeque::new();
    let mut folded_count = 0;
    for root in fold_roots(planar, fold_root, &adj) {
        transforms[root] = Some(Transform3D::IDENTITY);
        if root == fold_root || !adj[root].is_empty() {
            folded_count += 1;
            queue.push_back(root);
        }
    }

    while let Some(parent) = queue.pop_front() {
        let parent_xf = transforms[parent].unwrap();
        for &(child, hp1, hp2) in &adj[parent] {
            if transforms[child].is_some() {
                continue;
            }
            let local_rad = face_angles[child];

            // Orient hinge vector u = (p2 - p1) so that u x (child_centroid - p1) > 0,
            // guaranteeing positive rotation folds the child UPWARDS (+Z)!
            let child_c = planar.faces[child].centroid;
            let u2 = hp2 - hp1;
            let d2 = child_c - hp1;
            let (a, b) = if u2.cross(d2) >= 0.0 {
                (hp1, hp2)
            } else {
                (hp2, hp1)
            };
            let origin = Vec3::new(a.x, a.y, 0.0);
            let axis = Vec3::new(b.x - a.x, b.y - a.y, 0.0).normalized();
            let local_rot = Transform3D::rotation_around_axis(origin, axis, local_rad);
            let child_xf = parent_xf.compose(&local_rot);
            transforms[child] = Some(child_xf);
            folded_count += 1;
            queue.push_back(child);
        }
    }

    // Place whole components before the shared support transform. Derive support
    // from the original bones, otherwise moving the base would cancel its pose.
    let support_xf = transforms[support_root];
    if !poses.is_empty() {
        let roots = object_roots(planar);
        for (fid, xf) in transforms.iter_mut().enumerate() {
            if let Some(placement) = pose_for_root(planar, roots[fid], poses) {
                *xf = xf.map(|current| placement.compose(&current));
            }
        }
    }

    // Rigid Re-Grounding: if user chose a different `Apoyo` (`support_root`), apply
    // `inv(transforms[support_root])` globally so `support_root` rests 100% flat on Z = 0.0
    // while EVERY dihedral fold angle and animation step stays mathematically intact!
    if support_root != fold_root {
        if let Some(s_xf) = support_xf {
            let inv_s = s_xf.inverse();
            for t in &mut transforms {
                if let Some(cur) = *t {
                    *t = Some(inv_s.compose(&cur));
                }
            }
        }
    }

    let (inner_col, outer_col, edge_col) = material.colors();
    let eff_thickness = thickness_mm.clamp(0.2, 12.0);
    let half_t = eff_thickness * 0.5;
    // Lift entire solid by +half_t so the support/root face underside rests flush on the Z = 0.0 3D surface.
    let z_lift = Vec3::new(0.0, 0.0, half_t);

    // Authentic die-cut crease crushing parameters ("hendido chafado por ambas caras")
    let crush_depth = opts.crease_depth.unwrap_or(0.72).clamp(0.0, 0.94);
    let crease_w_scale = opts.crease_width_scale.unwrap_or(1.25).clamp(0.2, 3.5);
    let crease_w = (eff_thickness * crease_w_scale).max(0.4);

    // Flute direction is ALWAYS vertical (along the 2D Y axis):
    // Edge UVs sample global X divided by the flute texture's visual wave span so horizontal cut edges
    // reveal the corrugated flutes while vertical cut edges (parallel to Y) stay smooth without fake waves!
    // corrugado.png = 295x37 px (aspect ~7.973); double-wall boardedge_double.jpg (~4.737 aspect for C8 >= 5.5 mm).
    let flute_aspect = if eff_thickness >= 5.5 { 4.737_f64 } else { 295.0_f64 / 37.0_f64 };
    let flute_wave_span_mm = eff_thickness.max(0.2) * flute_aspect;
    let global_min_x = planar
        .bbox
        .map(|(a, _)| a.x)
        .unwrap_or_else(|| {
            planar
                .faces
                .iter()
                .flat_map(|f| f.polygon.iter().map(|p| p.x))
                .fold(0.0_f64, f64::min)
        });

    if let Some(root_face) = planar.faces.get(support_root) {
        mesh.support_footprint = root_face
            .polygon
            .iter()
            .map(|&p| Vec3::new(p.x, p.y, 0.0))
            .collect();
    }

    let compute_uv = |p: Vec2| -> [f32; 2] {
        if let Some(art) = opts.artwork {
            if art.width_mm > 1e-6 && art.height_mm > 1e-6 {
                let d = p - art.center;
                let (s, c) = (-art.rotation_deg).to_radians().sin_cos();
                let lx = d.x * c - d.y * s;
                let ly = d.x * s + d.y * c;
                let mut u = (lx / art.width_mm + 0.5) as f32;
                let mut v = (0.5 - ly / art.height_mm) as f32;
                if art.flip_x {
                    u = 1.0 - u;
                }
                if art.flip_y {
                    v = 1.0 - v;
                }
                return [u, v];
            }
        }
        [0.0, 0.0]
    };

    let mut bmin = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut bmax = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut expand = |p: Vec3| {
        bmin.x = bmin.x.min(p.x);
        bmin.y = bmin.y.min(p.y);
        bmin.z = bmin.z.min(p.z);
        bmax.x = bmax.x.max(p.x);
        bmax.y = bmax.y.max(p.y);
        bmax.z = bmax.z.max(p.z);
    };

    let step_ratios = [0.18_f64, 0.42, 0.72, 1.0];

    for face in &planar.faces {
        if face.is_hole {
            continue;
        }
        let xf = transforms[face.id].unwrap();
        let is_base = face.id == support_root;
        let (poly_verts, tris_2d) = triangulate_ccw_with_holes(&face.polygon, &face.holes);
        if tris_2d.is_empty() {
            continue;
        }

        // Collect all fold hinges connected to this face with inward normals pointing toward centroid
        let face_hinges: Vec<FaceHingeData> = planar
            .hinges
            .iter()
            .filter(|h| h.face_a == face.id || h.face_b == face.id)
            .filter_map(|h| {
                let dx = h.p2.x - h.p1.x;
                let dy = h.p2.y - h.p1.y;
                let len = dx.hypot(dy);
                if len < 1e-4 {
                    return None;
                }
                let tx = dx / len;
                let ty = dy / len;
                let mut nx = -ty;
                let mut ny = tx;
                if nx * (face.centroid.x - h.p1.x) + ny * (face.centroid.y - h.p1.y) < 0.0 {
                    nx = -nx;
                    ny = -ny;
                }
                Some(FaceHingeData {
                    p1: h.p1,
                    len,
                    tx,
                    ty,
                    nx,
                    ny,
                })
            })
            .collect();

        // 1. Subdivide triangulated face into parallel crease bands along every fold hinge
        let mut sub_polys: Vec<Vec<Vec2>> = tris_2d
            .into_iter()
            .map(|[i0, i1, i2]| vec![poly_verts[i0], poly_verts[i1], poly_verts[i2]])
            .collect();
        for hd in &face_hinges {
            let n_vec = Vec2::new(hd.nx, hd.ny);
            for &ratio in &step_ratios {
                let dist = crease_w * ratio;
                let line_pt = Vec2::new(hd.p1.x + hd.nx * dist, hd.p1.y + hd.ny * dist);
                let mut next_list = Vec::with_capacity(sub_polys.len() + 8);
                for poly in &sub_polys {
                    let p_near = clip_polygon_half_plane(poly, line_pt, n_vec, false);
                    let p_far = clip_polygon_half_plane(poly, line_pt, n_vec, true);
                    if p_near.len() >= 3 {
                        next_list.push(p_near);
                    }
                    if p_far.len() >= 3 {
                        next_list.push(p_far);
                    }
                }
                sub_polys = next_list;
            }
        }

        // Helper to evaluate a 2D point on this face with symmetrical crease crushing on BOTH sides
        let mut eval_pt = |p: Vec2| -> (Vec3, Vec3, Vec3, Vec3, [f32; 2], f64, [f32; 2]) {
            let (scale_z, gx, gy, shade) =
                evaluate_crease_crush_field(p, &face_hinges, crease_w, crush_depth);
            let z_top = half_t * scale_z;
            let z_bot = -half_t * scale_z;
            let top_w = xf.transform_point(Vec3::new(p.x, p.y, z_top)) + z_lift;
            let bot_w = xf.transform_point(Vec3::new(p.x, p.y, z_bot)) + z_lift;
            expand(top_w);
            expand(bot_w);
            // Tilted local normals pointing into the crushed crease groove on BOTH sides!
            let dz_dx = half_t * gx;
            let dz_dy = half_t * gy;
            let n_top_local = Vec3::new(-dz_dx, -dz_dy, 1.0).normalized();
            let n_bot_local = Vec3::new(-dz_dx, -dz_dy, -1.0).normalized();
            let n_top = xf.transform_dir(n_top_local).normalized();
            let n_bot = xf.transform_dir(n_bot_local).normalized();
            let uv = compute_uv(p);
            (top_w, bot_w, n_top, n_bot, uv, shade, [p.x as f32, p.y as f32])
        };

        // 2. Top (inner) and Bottom (exterior) surfaces with crushed bevels & AO crease shading
        for poly in &sub_polys {
            if poly.len() < 3 {
                continue;
            }
            let verts: Vec<(Vec3, Vec3, Vec3, Vec3, [f32; 2], f64, [f32; 2])> =
                poly.iter().map(|&p| eval_pt(p)).collect();
            let v0 = verts[0];
            for i in 1..verts.len() - 1 {
                let v1 = verts[i];
                let v2 = verts[i + 1];
                let tri_shade = (v0.5 + v1.5 + v2.5) / 3.0;
                let n_t = (v0.2 + v1.2 + v2.2).normalized();
                let n_b = (v0.3 + v1.3 + v2.3).normalized();
                // Top (interior) surface
                mesh.tris.push(Tri3D {
                    a: v0.0,
                    b: v1.0,
                    c: v2.0,
                    normal: n_t,
                    na: v0.2,
                    nb: v1.2,
                    nc: v2.2,
                    color: apply_shade_rgb(inner_col, tri_shade),
                    ao_a: v0.5 as f32,
                    ao_b: v1.5 as f32,
                    ao_c: v2.5 as f32,
                    uv_a: [0.0, 0.0],
                    uv_b: [0.0, 0.0],
                    uv_c: [0.0, 0.0],
                    board_uv_a: v0.6,
                    board_uv_b: v1.6,
                    board_uv_c: v2.6,
                    is_base,
                    is_exterior: false,
                    is_edge: false,
                    face_id: face.id,
                });
                // Bottom (exterior) surface with reversed winding + exterior print UV
                mesh.tris.push(Tri3D {
                    a: v0.1,
                    b: v2.1,
                    c: v1.1,
                    normal: n_b,
                    na: v0.3,
                    nb: v2.3,
                    nc: v1.3,
                    color: apply_shade_rgb(outer_col, tri_shade),
                    ao_a: v0.5 as f32,
                    ao_b: v2.5 as f32,
                    ao_c: v1.5 as f32,
                    uv_a: v0.4,
                    uv_b: v2.4,
                    uv_c: v1.4,
                    board_uv_a: v0.6,
                    board_uv_b: v2.6,
                    board_uv_c: v1.6,
                    is_base,
                    is_exterior: true,
                    is_edge: false,
                    face_id: face.id,
                });
            }
        }

        // 3. Corrugated cardboard thickness side walls ONLY on real cut edges & interior cutout holes
        //    (NEVER on fold hinges — fold hinges are bridged seamlessly as continuous outer & inner skins!).
        //    Flutes ALWAYS run vertically along Y in 2D -> U = (p.x - global_min_x) / flute_wave_span_mm!
        let mut wall_rings: Vec<(Vec<Vec2>, bool)> = Vec::with_capacity(1 + face.holes.len());
        wall_rings.push((face.polygon.clone(), false));
        for hole in &face.holes {
            let cw_hole = clean_ring_2d(hole, false);
            if cw_hole.len() >= 3 {
                wall_rings.push((cw_hole, true));
            }
        }
        for (ring, is_hole_ring) in &wall_rings {
            let m = ring.len();
            for i in 0..m {
                let a = ring[i];
                let b = ring[(i + 1) % m];
                let seg_len = a.dist(b);
                if seg_len < 1e-4 {
                    continue;
                }
                if !*is_hole_ring {
                    let mid = Vec2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
                    let is_hinge_edge = face_hinges.iter().any(|hd| {
                        let dm = ((mid.x - hd.p1.x) * hd.nx + (mid.y - hd.p1.y) * hd.ny).abs();
                        let da = ((a.x - hd.p1.x) * hd.nx + (a.y - hd.p1.y) * hd.ny).abs();
                        let db = ((b.x - hd.p1.x) * hd.nx + (b.y - hd.p1.y) * hd.ny).abs();
                        let along_m = (mid.x - hd.p1.x) * hd.tx + (mid.y - hd.p1.y) * hd.ty;
                        dm <= 0.35 && da <= 0.35 && db <= 0.35 && along_m >= -0.35 && along_m <= hd.len + 0.35
                    });
                    if is_hinge_edge {
                        continue;
                    }
                }
                let min_dist_hinge = face_hinges
                    .iter()
                    .map(|hd| {
                        let da = ((a.x - hd.p1.x) * hd.nx + (a.y - hd.p1.y) * hd.ny).abs();
                        let db = ((b.x - hd.p1.x) * hd.nx + (b.y - hd.p1.y) * hd.ny).abs();
                        da.min(db)
                    })
                    .fold(f64::INFINITY, f64::min);
                let num_sub = if min_dist_hinge <= crease_w * 1.25 {
                    ((seg_len / (crease_w * 0.25)).ceil() as usize).clamp(1, 10)
                } else {
                    // Subdivide long edges (~30 mm chunks) so Painter's-algorithm depth sorting stays crisp
                    ((seg_len / 30.0).ceil() as usize).clamp(1, 12)
                };

                // Outward horizontal edge normal in local panel space (CCW outer -> outward, CW hole -> into hole)
                let edge_n_local = Vec3::new(b.y - a.y, -(b.x - a.x), 0.0).normalized();
                let side_n = xf.transform_dir(edge_n_local).normalized();

                let (t_start, _, _, _, _, _, _) = eval_pt(a);
                let (t_end, _, _, _, _, _, _) = eval_pt(b);
                mesh.outline_edges.push((t_start, t_end, false));

                for k in 0..num_sub {
                    let f0 = (k as f64) / (num_sub as f64);
                    let f1 = ((k + 1) as f64) / (num_sub as f64);
                    let p0 = Vec2::new(a.x + (b.x - a.x) * f0, a.y + (b.y - a.y) * f0);
                    let p1 = Vec2::new(a.x + (b.x - a.x) * f1, a.y + (b.y - a.y) * f1);
                    let (t0, b0, _, _, _, sh0, _) = eval_pt(p0);
                    let (t1, b1, _, _, _, sh1, _) = eval_pt(p1);
                    let e_col = apply_shade_rgb(edge_col, 0.5 * (sh0 + sh1));

                    // Global vertical-flute UVs: horizontal edges show waves; vertical (Y) edges hold constant U!
                    let u0 = ((p0.x - global_min_x) / flute_wave_span_mm) as f32;
                    let u1 = ((p1.x - global_min_x) / flute_wave_span_mm) as f32;
                    let v_bot = 0.04_f32;
                    let v_top = 0.96_f32;

                    mesh.tris.push(Tri3D {
                        a: t0,
                        b: b0,
                        c: b1,
                        normal: side_n,
                        na: side_n,
                        nb: side_n,
                        nc: side_n,
                        color: e_col,
                        ao_a: sh0 as f32,
                        ao_b: sh0 as f32,
                        ao_c: sh1 as f32,
                        uv_a: [u0, v_top],
                        uv_b: [u0, v_bot],
                        uv_c: [u1, v_bot],
                        board_uv_a: [u0, v_top],
                        board_uv_b: [u0, v_bot],
                        board_uv_c: [u1, v_bot],
                        is_base,
                        is_exterior: false,
                        is_edge: true,
                        face_id: face.id,
                    });
                    mesh.tris.push(Tri3D {
                        a: t0,
                        b: b1,
                        c: t1,
                        normal: side_n,
                        na: side_n,
                        nb: side_n,
                        nc: side_n,
                        color: e_col,
                        ao_a: sh0 as f32,
                        ao_b: sh1 as f32,
                        ao_c: sh1 as f32,
                        uv_a: [u0, v_top],
                        uv_b: [u1, v_bot],
                        uv_c: [u1, v_top],
                        board_uv_a: [u0, v_top],
                        board_uv_b: [u1, v_bot],
                        board_uv_c: [u1, v_top],
                        is_base,
                        is_exterior: false,
                        is_edge: true,
                        face_id: face.id,
                    });
                }
            }
        }
    }

    // 4. Seamless continuous curved outer & inner skin bridges across EVERY fold hinge
    //    so the exterior skin and interior skin are each ONE unbroken, watertight cardboard sheet!
    let r_hinge = half_t * (1.0 - crush_depth);
    let hinge_ao = if crush_depth > 0.001 { 1.0 - 0.28 } else { 1.0 };
    let hinge_inner_col = apply_shade_rgb(inner_col, hinge_ao);
    let hinge_outer_col = apply_shade_rgb(outer_col, hinge_ao);
    let rot_around = |v: Vec3, axis: Vec3, ang: f64| -> Vec3 {
        let (s, c) = ang.sin_cos();
        v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
    };
    let push_oriented_tri = |tris: &mut Vec<Tri3D>,
                             p0: Vec3,
                             p1: Vec3,
                             p2: Vec3,
                             n0: Vec3,
                             n1: Vec3,
                             n2: Vec3,
                             uv0: [f32; 2],
                             uv1: [f32; 2],
                             uv2: [f32; 2],
                             buv0: [f32; 2],
                             buv1: [f32; 2],
                             buv2: [f32; 2],
                             col: [u8; 3],
                             ao: f32,
                             is_exterior: bool,
                             face_id: usize| {
        let avg_n = (n0 + n1 + n2).normalized();
        let geom_n = (p1 - p0).cross(p2 - p0);
        if geom_n.dot(avg_n) >= 0.0 {
            tris.push(Tri3D {
                a: p0,
                b: p1,
                c: p2,
                normal: avg_n,
                na: n0,
                nb: n1,
                nc: n2,
                color: col,
                ao_a: ao,
                ao_b: ao,
                ao_c: ao,
                uv_a: uv0,
                uv_b: uv1,
                uv_c: uv2,
                board_uv_a: buv0,
                board_uv_b: buv1,
                board_uv_c: buv2,
                is_base: false,
                is_exterior,
                is_edge: false,
                face_id,
            });
        } else {
            tris.push(Tri3D {
                a: p0,
                b: p2,
                c: p1,
                normal: avg_n,
                na: n0,
                nb: n2,
                nc: n1,
                color: col,
                ao_a: ao,
                ao_b: ao,
                ao_c: ao,
                uv_a: uv0,
                uv_b: uv2,
                uv_c: uv1,
                board_uv_a: buv0,
                board_uv_b: buv2,
                board_uv_c: buv1,
                is_base: false,
                is_exterior,
                is_edge: false,
                face_id,
            });
        }
    };

    for h in &planar.hinges {
        let (Some(xf_a), Some(xf_b)) = (
            transforms.get(h.face_a).and_then(|x| *x),
            transforms.get(h.face_b).and_then(|x| *x),
        ) else {
            continue;
        };
        let d2 = h.p2 - h.p1;
        let len_2d = d2.len();
        if len_2d < 1e-4 {
            continue;
        }
        let u2 = Vec2::new(d2.x / len_2d, d2.y / len_2d);
        let ax_3d = xf_a.transform_dir(Vec3::new(u2.x, u2.y, 0.0)).normalized();
        let n_top_a = xf_a.transform_dir(Vec3::new(0.0, 0.0, 1.0)).normalized();
        let n_top_b = xf_b.transform_dir(Vec3::new(0.0, 0.0, 1.0)).normalized();
        let signed_ang = n_top_a.cross(n_top_b).dot(ax_3d).atan2(n_top_a.dot(n_top_b).clamp(-1.0, 1.0));
        if signed_ang.abs() < 1e-4 || r_hinge < 1e-4 {
            continue;
        }

        let n_arc = 5usize;
        let n_len = ((len_2d / 35.0).ceil() as usize).clamp(1, 6);
        let mut arc_top_n = Vec::with_capacity(n_arc + 1);
        for k in 0..=n_arc {
            let frac = (k as f64) / (n_arc as f64);
            let nk = if k == 0 {
                n_top_a
            } else if k == n_arc {
                n_top_b
            } else {
                rot_around(n_top_a, ax_3d, signed_ang * frac).normalized()
            };
            arc_top_n.push(nk);
        }

        for li in 0..n_len {
            let t0 = (li as f64) / (n_len as f64);
            let t1 = ((li + 1) as f64) / (n_len as f64);
            let p0_2d = Vec2::new(h.p1.x + d2.x * t0, h.p1.y + d2.y * t0);
            let p1_2d = Vec2::new(h.p1.x + d2.x * t1, h.p1.y + d2.y * t1);
            let c0 = xf_a.transform_point(Vec3::new(p0_2d.x, p0_2d.y, 0.0)) + z_lift;
            let c1 = xf_a.transform_point(Vec3::new(p1_2d.x, p1_2d.y, 0.0)) + z_lift;
            let uv0 = compute_uv(p0_2d);
            let uv1 = compute_uv(p1_2d);
            let buv0 = [p0_2d.x as f32, p0_2d.y as f32];
            let buv1 = [p1_2d.x as f32, p1_2d.y as f32];

            for k in 0..n_arc {
                let nt0 = arc_top_n[k];
                let nt1 = arc_top_n[k + 1];
                let nb0 = nt0 * -1.0;
                let nb1 = nt1 * -1.0;

                // Continuous OUTER (exterior) curved knuckle skin
                let b00 = c0 + nb0 * r_hinge;
                let b10 = c1 + nb0 * r_hinge;
                let b11 = c1 + nb1 * r_hinge;
                let b01 = c0 + nb1 * r_hinge;
                expand(b00);
                expand(b11);
                push_oriented_tri(
                    &mut mesh.tris,
                    b00, b10, b11,
                    nb0, nb0, nb1,
                    uv0, uv1, uv1,
                    buv0, buv1, buv1,
                    hinge_outer_col,
                    hinge_ao as f32,
                    true,
                    h.face_a,
                );
                push_oriented_tri(
                    &mut mesh.tris,
                    b00, b11, b01,
                    nb0, nb1, nb1,
                    uv0, uv1, uv0,
                    buv0, buv1, buv0,
                    hinge_outer_col,
                    hinge_ao as f32,
                    true,
                    h.face_a,
                );

                // Continuous INNER (interior) curved knuckle skin
                let i00 = c0 + nt0 * r_hinge;
                let i10 = c1 + nt0 * r_hinge;
                let i11 = c1 + nt1 * r_hinge;
                let i01 = c0 + nt1 * r_hinge;
                expand(i00);
                expand(i11);
                push_oriented_tri(
                    &mut mesh.tris,
                    i00, i10, i11,
                    nt0, nt0, nt1,
                    [0.0, 0.0], [0.0, 0.0], [0.0, 0.0],
                    buv0, buv1, buv1,
                    hinge_inner_col,
                    hinge_ao as f32,
                    false,
                    h.face_a,
                );
                push_oriented_tri(
                    &mut mesh.tris,
                    i00, i11, i01,
                    nt0, nt1, nt1,
                    [0.0, 0.0], [0.0, 0.0], [0.0, 0.0],
                    buv0, buv1, buv0,
                    hinge_inner_col,
                    hinge_ao as f32,
                    false,
                    h.face_a,
                );
            }
        }
    }

    // Add highlighted fold hinge lines
    for h in &planar.hinges {
        if let Some(xf) = transforms.get(h.face_a).and_then(|x| *x) {
            let a = xf.transform_point(Vec3::new(h.p1.x, h.p1.y, half_t + 0.15)) + z_lift;
            let b = xf.transform_point(Vec3::new(h.p2.x, h.p2.y, half_t + 0.15)) + z_lift;
            mesh.outline_edges.push((a, b, true));
        }
    }

    // Build exact 3D kinematic hinge axes (`Hinge3D`) for interactive Blender-style axis rotation gizmos
    let hinge_links = compute_hinge_links(planar, Some(support_root));
    mesh.hinges_3d.reserve(hinge_links.len());
    for link in hinge_links {
        let Some(xf_parent) = transforms.get(link.parent_face_id).and_then(|x| *x) else {
            continue;
        };
        let Some(xf_child) = transforms.get(link.child_face_id).and_then(|x| *x) else {
            continue;
        };
        let u_2d = (link.p2_2d - link.p1_2d)
            .normalized()
            .unwrap_or(Vec2::new(1.0, 0.0));
        let perp_2d = Vec2::new(-u_2d.y, u_2d.x);
        let p1_3d = xf_parent.transform_point(Vec3::new(link.p1_2d.x, link.p1_2d.y, 0.0)) + z_lift;
        let p2_3d = xf_parent.transform_point(Vec3::new(link.p2_2d.x, link.p2_2d.y, 0.0)) + z_lift;
        let pivot_3d = (p1_3d + p2_3d) * 0.5;
        let axis_3d = xf_parent
            .transform_dir(Vec3::new(u_2d.x, u_2d.y, 0.0))
            .normalized();
        let ref_zero_dir_3d = xf_parent
            .transform_dir(Vec3::new(perp_2d.x, perp_2d.y, 0.0))
            .normalized();
        let child_dir_3d = xf_child
            .transform_dir(Vec3::new(perp_2d.x, perp_2d.y, 0.0))
            .normalized();
        let current_angle_deg = face_angles
            .get(link.canonical_face_id)
            .copied()
            .unwrap_or(0.0)
            .to_degrees();
        mesh.hinges_3d.push(Hinge3D {
            parent_face_id: link.parent_face_id,
            child_face_id: link.child_face_id,
            canonical_face_id: link.canonical_face_id,
            mid_2d: link.mid_2d,
            p1_3d,
            p2_3d,
            pivot_3d,
            axis_3d,
            ref_zero_dir_3d,
            child_dir_3d,
            current_angle_deg,
        });
    }

    if bmin.x.is_finite() {
        mesh.center = (bmin + bmax) * 0.5;
        mesh.radius = ((bmax - bmin).len() * 0.5).max(20.0);
        mesh.min_z = bmin.z;
    }
    mesh.face_count = planar.solid_face_count();
    mesh.folded_count = folded_count;

    // The 2D canvas shows the exterior (printed) side facing +Z, while positive 3D folds rise toward
    // +Z so the exterior skin becomes the underside (-Z). Reflecting the folded 3D mesh across X
    // (preserving right-handed outward normals, triangle winding, and hinge gizmo axes) is physically
    // equivalent to flipping the printed flat sheet over before folding upwards, ensuring all exterior
    // text and images read right-way-round (never mirrored) while staying 100% aligned across folds.
    let pivot_x = planar
        .faces
        .get(support_root)
        .map(|f| f.centroid.x)
        .unwrap_or(mesh.center.x);
    mirror_mesh_x_for_exterior_print(&mut mesh, pivot_x);

    mesh
}

/// Reflects a built `FoldedMesh3D` across the plane `X = pivot_x` while preserving right-handed
/// outward triangle winding, normals, UVs, outline edges, support footprint, and 3D hinge gizmos.
fn mirror_mesh_x_for_exterior_print(mesh: &mut FoldedMesh3D, pivot_x: f64) {
    let reflect_pt = |p: Vec3| Vec3::new(2.0 * pivot_x - p.x, p.y, p.z);
    let reflect_dir = |v: Vec3| Vec3::new(-v.x, v.y, v.z);

    for tri in &mut mesh.tris {
        let a = reflect_pt(tri.a);
        let b = reflect_pt(tri.c);
        let c = reflect_pt(tri.b);
        tri.a = a;
        tri.b = b;
        tri.c = c;

        tri.normal = reflect_dir(tri.normal);
        let na = reflect_dir(tri.na);
        let nb = reflect_dir(tri.nc);
        let nc = reflect_dir(tri.nb);
        tri.na = na;
        tri.nb = nb;
        tri.nc = nc;

        std::mem::swap(&mut tri.ao_b, &mut tri.ao_c);
        std::mem::swap(&mut tri.uv_b, &mut tri.uv_c);
        std::mem::swap(&mut tri.board_uv_b, &mut tri.board_uv_c);
    }

    for (a, b, _) in &mut mesh.outline_edges {
        *a = reflect_pt(*a);
        *b = reflect_pt(*b);
    }

    for p in &mut mesh.support_footprint {
        *p = reflect_pt(*p);
    }
    mesh.support_footprint.reverse();

    for h in &mut mesh.hinges_3d {
        let new_p1 = reflect_pt(h.p2_3d);
        let new_p2 = reflect_pt(h.p1_3d);
        h.p1_3d = new_p1;
        h.p2_3d = new_p2;
        h.pivot_3d = reflect_pt(h.pivot_3d);
        // Negate reflected axis so `axis_3d × ref_zero_dir_3d = reflect_dir(old_axis × old_ref)`
        h.axis_3d = reflect_dir(h.axis_3d) * -1.0;
        h.ref_zero_dir_3d = reflect_dir(h.ref_zero_dir_3d);
        h.child_dir_3d = reflect_dir(h.child_dir_3d);
    }

    mesh.center = reflect_pt(mesh.center);
}

// ============================================================================
// EXPORT 3D: WAVEFRONT OBJ (1:1 mm) & BINARY GLTF 2.0 (.GLB in meters)
// ============================================================================

pub fn export_obj(mesh: &FoldedMesh3D) -> String {
    let mut out = String::with_capacity(mesh.tris.len() * 140 + 256);
    out.push_str("# Troqueles Vicente 2.0 — Modelo 3D Plegado (escala 1:1 mm)\n");
    out.push_str("o TroquelPlegado\n");
    let mut v_idx = 1usize;
    for tri in &mesh.tris {
        let c = mesh.center;
        for p in [tri.a - c, tri.b - c, tri.c - c] {
            out.push_str(&format!("v {:.4} {:.4} {:.4}\n", p.x, p.z, -p.y));
        }
        let n = tri.normal;
        out.push_str(&format!("vn {:.5} {:.5} {:.5}\n", n.x, n.z, -n.y));
        let vn_idx = (v_idx - 1) / 3 + 1;
        out.push_str(&format!(
            "f {}//{} {}//{} {}//{}\n",
            v_idx,
            vn_idx,
            v_idx + 1,
            vn_idx,
            v_idx + 2,
            vn_idx
        ));
        v_idx += 3;
    }
    out
}

/// Exports a valid, self-contained glTF 2.0 Binary (`.glb`) scaled to standard meters (mm * 0.001).
pub fn export_glb(mesh: &FoldedMesh3D, material: BoardMaterial) -> Vec<u8> {
    let vert_count = mesh.tris.len() * 3;
    let mut bin: Vec<u8> = Vec::with_capacity(vert_count * 24);
    let mut pos_min = [f32::INFINITY; 3];
    let mut pos_max = [f32::NEG_INFINITY; 3];

    let scale = 0.001_f64; // mm -> meters (glTF standard)
    let c = mesh.center;

    // Buffer view 0: POSITION (VEC3 f32) — Y-up glTF convention: (x, z, -y)
    for tri in &mesh.tris {
        for p in [tri.a - c, tri.b - c, tri.c - c] {
            let v = [(p.x * scale) as f32, (p.z * scale) as f32, (-p.y * scale) as f32];
            for k in 0..3 {
                pos_min[k] = pos_min[k].min(v[k]);
                pos_max[k] = pos_max[k].max(v[k]);
                bin.extend_from_slice(&v[k].to_le_bytes());
            }
        }
    }
    let pos_byte_len = bin.len();

    // Buffer view 1: NORMAL (VEC3 f32)
    for tri in &mesh.tris {
        let n = [tri.normal.x as f32, tri.normal.z as f32, (-tri.normal.y) as f32];
        for _ in 0..3 {
            for k in 0..3 {
                bin.extend_from_slice(&n[k].to_le_bytes());
            }
        }
    }
    let norm_byte_len = bin.len() - pos_byte_len;
    while bin.len() % 4 != 0 {
        bin.push(0);
    }

    if vert_count == 0 {
        pos_min = [0.0; 3];
        pos_max = [0.0; 3];
    }

    let (_, base_rgb, _) = material.colors();
    let r = (base_rgb[0] as f32 / 255.0).powf(2.2);
    let g = (base_rgb[1] as f32 / 255.0).powf(2.2);
    let b = (base_rgb[2] as f32 / 255.0).powf(2.2);

    let json_str = format!(
        r#"{{"asset":{{"version":"2.0","generator":"Troqueles Vicente 2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"name":"Troquel"}}],"materials":[{{"name":"Carton","pbrMetallicRoughness":{{"baseColorFactor":[{r:.4},{g:.4},{b:.4},1.0],"metallicFactor":0.0,"roughnessFactor":0.85}},"doubleSided":true}}],"meshes":[{{"name":"TroquelMesh","primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"material":0}}]}}],"buffers":[{{"byteLength":{buf_len}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{pos_byte_len},"target":34962}},{{"buffer":0,"byteOffset":{pos_byte_len},"byteLength":{norm_byte_len},"target":34962}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{vert_count},"type":"VEC3","min":[{min0:.6},{min1:.6},{min2:.6}],"max":[{max0:.6},{max1:.6},{max2:.6}]}},{{"bufferView":1,"componentType":5126,"count":{vert_count},"type":"VEC3"}}]}}"#,
        buf_len = bin.len(),
        pos_byte_len = pos_byte_len,
        norm_byte_len = norm_byte_len,
        vert_count = vert_count,
        min0 = pos_min[0],
        min1 = pos_min[1],
        min2 = pos_min[2],
        max0 = pos_max[0],
        max1 = pos_max[1],
        max2 = pos_max[2],
    );

    let mut json_bytes = json_str.into_bytes();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    // GLB Header: magic "glTF", version 2, total length
    glb.extend_from_slice(&0x46546C67u32.to_le_bytes());
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    // JSON Chunk
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    glb.extend_from_slice(&json_bytes);
    // BIN Chunk
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
    glb.extend_from_slice(&bin);
    glb
}

/// Optional exterior artwork image to bake & embed inside the exported `.glb`.
#[derive(Debug, Clone, Copy)]
pub struct GlbArtworkInput<'a> {
    pub width: usize,
    pub height: usize,
    pub rgba: &'a [u8],
    pub multiply: bool,
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = v as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Composites `art.rgba` onto the exterior cardboard base color `outer_rgb` (handling alpha and
/// multiply overprint) and encodes the result as an opaque RGB/RGBA PNG ready for glTF embedding.
fn encode_exterior_artwork_png(art: GlbArtworkInput<'_>, outer_rgb: [u8; 3]) -> Option<Vec<u8>> {
    if art.width == 0 || art.height == 0 || art.rgba.len() < art.width * art.height * 4 {
        return None;
    }
    let px_count = art.width * art.height;
    let mut out_rgb = Vec::with_capacity(px_count * 3);
    let br = outer_rgb[0] as f32;
    let bg = outer_rgb[1] as f32;
    let bb = outer_rgb[2] as f32;
    for i in 0..px_count {
        let off = i * 4;
        let r = art.rgba[off] as f32;
        let g = art.rgba[off + 1] as f32;
        let b = art.rgba[off + 2] as f32;
        let a = (art.rgba[off + 3] as f32) / 255.0;
        let (sr, sg, sb) = if art.multiply {
            (r * br / 255.0, g * bg / 255.0, b * bb / 255.0)
        } else {
            (r, g, b)
        };
        let fr = (br * (1.0 - a) + sr * a).round().clamp(0.0, 255.0) as u8;
        let fg = (bg * (1.0 - a) + sg * a).round().clamp(0.0, 255.0) as u8;
        let fb = (bb * (1.0 - a) + sb * a).round().clamp(0.0, 255.0) as u8;
        out_rgb.push(fr);
        out_rgb.push(fg);
        out_rgb.push(fb);
    }
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(Cursor::new(&mut png_bytes));
    encoder
        .write_image(&out_rgb, art.width as u32, art.height as u32, ColorType::Rgb8.into())
        .ok()?;
    Some(png_bytes)
}

/// Exports a full-featured, self-contained glTF 2.0 Binary (`.glb`) containing:
/// - Authentic cardboard thickness, symmetrical crease crushing, and vertical-Y flute edge UVs
/// - Embedded textures (`Carton_Cara_Exterior` with artwork if present, `Carton_Cara_Interior`,
///   and `Canto_Corrugado` with embedded corrugated edge texture)
/// - Single SkinnedMesh + skeletal rig (`Root_Apoyo` + per-panel joints) compatible with Three.js & Blender
/// - Default node pose set to the **final folded position** resting flat on the chosen `Apoyo` face
/// - Two animation clips: `01_Plegado_Caja_Por_Fases` (0..4s) and `02_Ciclo_Plegado_Y_Desplegado` (0..9s, 270f @ 30fps)
pub fn export_animated_glb(
    planar: &PlanarGraph,
    thickness_mm: f64,
    material: BoardMaterial,
    opts: FoldOptions<'_>,
    final_fold_progress: f64,
    artwork_img: Option<GlbArtworkInput<'_>>,
) -> Vec<u8> {
    export_placed_glb(planar, thickness_mm, material, opts, final_fold_progress, artwork_img, &[])
}

pub fn export_placed_glb(
    planar: &PlanarGraph,
    thickness_mm: f64,
    material: BoardMaterial,
    opts: FoldOptions<'_>,
    final_fold_progress: f64,
    artwork_img: Option<GlbArtworkInput<'_>>,
    poses: &[ObjectPose],
) -> Vec<u8> {
    if planar.faces.is_empty() {
        return export_glb(&FoldedMesh3D::default(), material);
    }

    let n_faces = planar.faces.len();
    let fold_root = planar.base_face_id.unwrap_or(0).min(n_faces - 1);
    let support_root = opts
        .root_face_id
        .or(planar.base_face_id)
        .unwrap_or(0)
        .min(n_faces - 1);

    // If the box has no custom fold steps and is still completely flat/cleared, default to our
    // coherent multi-stage assembly fold so the client viewer & Blender receive a realistic non-intersecting 3D animation.
    let is_untouched_flat = opts.fold_tracks.is_empty()
        && opts.keyframe_tracks.is_empty()
        && opts.fold_order.is_empty()
        && opts.numbered_steps.is_empty()
        && opts.base_angles_rad.is_empty()
        && opts.manual_faces.is_some_and(|m| m.is_empty());
    let auto_glb_steps = if is_untouched_flat {
        plan_coherent_auto_fold_steps(planar, Some(support_root))
    } else {
        Vec::new()
    };
    let eff_opts = if is_untouched_flat {
        FoldOptions {
            manual_faces: None,
            numbered_steps: &auto_glb_steps,
            ..opts
        }
    } else {
        opts
    };
    let max_progress = if is_untouched_flat {
        1.0
    } else if !eff_opts.fold_tracks.is_empty() || !eff_opts.keyframe_tracks.is_empty() {
        2.0
    } else if final_fold_progress > 0.01 {
        final_fold_progress.clamp(0.05, 2.0)
    } else {
        1.0
    };

    // Build canonical BFS tree from `fold_root`
    let mut adj: Vec<Vec<(usize, Vec2, Vec2)>> = vec![Vec::new(); n_faces];
    for h in &planar.hinges {
        if h.face_a < n_faces && h.face_b < n_faces {
            adj[h.face_a].push((h.face_b, h.p1, h.p2));
            adj[h.face_b].push((h.face_a, h.p1, h.p2));
        }
    }

    let scale = 0.001_f64; // mm -> meters
    let support_centroid = planar.faces[support_root].centroid;
    let origin_cad = Vec3::new(support_centroid.x, support_centroid.y, 0.0);

    let mut parent_face: Vec<Option<usize>> = vec![None; n_faces];
    let mut children_faces: Vec<Vec<usize>> = vec![Vec::new(); n_faces];
    let mut bfs_depth: Vec<usize> = vec![0; n_faces];
    let mut visited = vec![false; n_faces];
    let mut hinge_origin_cad: Vec<Vec3> = vec![origin_cad; n_faces];
    let mut hinge_end_cad: Vec<Vec3> = vec![origin_cad; n_faces];
    let mut hinge_axis_cad: Vec<Vec3> = vec![Vec3::new(1.0, 0.0, 0.0); n_faces];
    let mut hinge_axis_gltf: Vec<[f64; 3]> = vec![[1.0, 0.0, 0.0]; n_faces];
    let mut bfs_order: Vec<usize> = Vec::with_capacity(n_faces);

    // Helper: merge collinear FoldHinge sub-segments shared between `u` and `v` so the
    // exported hinge metadata spans the full physical crease.
    let merged_crease_2d = |u: usize, v: usize, seed_p1: Vec2, seed_p2: Vec2| -> (Vec2, Vec2) {
        let mut best_p1 = seed_p1;
        let mut best_p2 = seed_p2;
        let mut best_len = seed_p1.dist(seed_p2);
        for &(neighbor, p1, p2) in &adj[u] {
            if neighbor == v && p1.dist(p2) > best_len {
                best_len = p1.dist(p2);
                best_p1 = p1;
                best_p2 = p2;
            }
        }
        let Some(dir) = (best_p2 - best_p1).normalized() else {
            return (seed_p1, seed_p2);
        };
        let nrm = Vec2::new(-dir.y, dir.x);
        let mut min_t = 0.0_f64;
        let mut max_t = best_len;
        for &(neighbor, p1, p2) in &adj[u] {
            if neighbor != v {
                continue;
            }
            if let Some(hd) = (p2 - p1).normalized() {
                if dir.dot(hd).abs() >= 0.998
                    && (p1 - best_p1).dot(nrm).abs() <= 0.6
                    && (p2 - best_p1).dot(nrm).abs() <= 0.6
                {
                    let t1 = (p1 - best_p1).dot(dir);
                    let t2 = (p2 - best_p1).dot(dir);
                    min_t = min_t.min(t1).min(t2);
                    max_t = max_t.max(t1).max(t2);
                }
            }
        }
        (best_p1 + dir * min_t, best_p1 + dir * max_t)
    };

    let root_children_faces = fold_roots(planar, fold_root, &adj);
    let mut queue = VecDeque::new();
    for &root in &root_children_faces {
        visited[root] = true;
        queue.push_back(root);
    }
    while let Some(parent) = queue.pop_front() {
        bfs_order.push(parent);
        for &(child, hp1, hp2) in &adj[parent] {
            if visited[child] {
                continue;
            }
            visited[child] = true;
            parent_face[child] = Some(parent);
            bfs_depth[child] = bfs_depth[parent] + 1;
            children_faces[parent].push(child);

            let (mp1, mp2) = merged_crease_2d(parent, child, hp1, hp2);
            let child_c = planar.faces[child].centroid;
            let u2 = mp2 - mp1;
            let d2 = child_c - mp1;
            let (a, b) = if u2.cross(d2) >= 0.0 {
                (mp1, mp2)
            } else {
                (mp2, mp1)
            };
            let orig = Vec3::new(a.x, a.y, 0.0);
            let end_p = Vec3::new(b.x, b.y, 0.0);
            let axis = Vec3::new(b.x - a.x, b.y - a.y, 0.0).normalized();
            hinge_origin_cad[child] = orig;
            hinge_end_cad[child] = end_p;
            hinge_axis_cad[child] = axis;
            // X-mirrored CAD axis (-M * axis = (axis.x, -axis.y, -axis.z)) mapped to glTF (x, z, -y)
            hinge_axis_gltf[child] = [axis.x, -axis.z, axis.y];
            queue.push_back(child);
        }
    }

    let pivot_gltf: Vec<[f64; 3]> = (0..n_faces)
        .map(|fid| {
            let d = hinge_origin_cad[fid] - origin_cad;
            [-d.x * scale, d.z * scale, -d.y * scale]
        })
        .collect();

    let eff_thickness = thickness_mm.clamp(0.2, 12.0);
    let half_t = eff_thickness * 0.5;
    let crush_depth = eff_opts.crease_depth.unwrap_or(0.72).clamp(0.0, 0.94);
    let crease_w_scale = eff_opts.crease_width_scale.unwrap_or(1.25).clamp(0.2, 3.5);
    let crease_w = (eff_thickness * crease_w_scale).max(0.4);
    let flute_aspect = if eff_thickness >= 5.5 {
        4.737_f64
    } else {
        295.0_f64 / 37.0_f64
    };
    let flute_wave_span_mm = eff_thickness.max(0.2) * flute_aspect;
    let global_min_x = planar
        .bbox
        .map(|(a, _)| a.x)
        .unwrap_or_else(|| {
            planar
                .faces
                .iter()
                .flat_map(|f| f.polygon.iter().map(|p| p.x))
                .fold(0.0_f64, f64::min)
        });

    let compute_uv = |p: Vec2| -> [f32; 2] {
        if let Some(art) = eff_opts.artwork {
            if art.width_mm > 1e-6 && art.height_mm > 1e-6 {
                let d = p - art.center;
                let (s, c) = (-art.rotation_deg).to_radians().sin_cos();
                let lx = d.x * c - d.y * s;
                let ly = d.x * s + d.y * c;
                let mut u = (lx / art.width_mm + 0.5) as f32;
                let mut v = (0.5 - ly / art.height_mm) as f32;
                if art.flip_x {
                    u = 1.0 - u;
                }
                if art.flip_y {
                    v = 1.0 - v;
                }
                return [u, v];
            }
        }
        // Fallback normalized planar UV in [0..1] when no custom artwork transform exists
        if let Some((bmin, bmax)) = planar.bbox {
            let w = (bmax.x - bmin.x).max(1.0);
            let h = (bmax.y - bmin.y).max(1.0);
            return [((p.x - bmin.x) / w) as f32, ((bmax.y - p.y) / h) as f32];
        }
        [0.0, 0.0]
    };

    // 3 primitive buckets on the single SkinnedMesh: 0 = Exterior, 1 = Interior, 2 = Canto_Corrugado
    // Indexed & vertex-welded by (quantized pos, joints, weights) so every fold hinge is ONE continuous
    // indivisible welded skin while cut slits between separate flaps stay cleanly separated!
    #[derive(Hash, PartialEq, Eq)]
    struct WeldKey {
        px: i64,
        py: i64,
        pz: i64,
        joints: [u16; 4],
        wq: [u16; 4],
    }

    #[derive(Default)]
    struct PrimBuf {
        pos: Vec<[f32; 3]>,
        norm: Vec<[f32; 3]>,
        uv: Vec<[f32; 2]>,
        col: Vec<[f32; 4]>,
        joints: Vec<[u16; 4]>,
        weights: Vec<[f32; 4]>,
        indices: Vec<u32>,
        weld: std::collections::HashMap<WeldKey, u32>,
    }
    impl PrimBuf {
        fn push_vert(
            &mut self,
            pos: [f32; 3],
            norm: [f32; 3],
            uv: [f32; 2],
            shade: f32,
            joints: [u16; 4],
            weights: [f32; 4],
            weld_enabled: bool,
        ) {
            if weld_enabled {
                let key = WeldKey {
                    px: (pos[0] as f64 * 100_000.0).round() as i64,
                    py: (pos[1] as f64 * 100_000.0).round() as i64,
                    pz: (pos[2] as f64 * 100_000.0).round() as i64,
                    joints,
                    wq: [
                        (weights[0].clamp(0.0, 1.0) * 1000.0).round() as u16,
                        (weights[1].clamp(0.0, 1.0) * 1000.0).round() as u16,
                        (weights[2].clamp(0.0, 1.0) * 1000.0).round() as u16,
                        (weights[3].clamp(0.0, 1.0) * 1000.0).round() as u16,
                    ],
                };
                if let Some(&existing) = self.weld.get(&key) {
                    self.indices.push(existing);
                    return;
                }
                let idx = self.pos.len() as u32;
                self.weld.insert(key, idx);
                self.indices.push(idx);
            } else {
                self.indices.push(self.pos.len() as u32);
            }
            self.pos.push(pos);
            self.norm.push(norm);
            self.uv.push(uv);
            let s = shade.clamp(0.4, 1.0);
            self.col.push([s, s, s, 1.0]);
            self.joints.push(joints);
            self.weights.push(weights);
        }
    }

    let mut prim_ext = PrimBuf::default();
    let mut prim_int = PrimBuf::default();
    let mut prim_edge = PrimBuf::default();

    let step_ratios = [0.18_f64, 0.42, 0.72, 1.0];
    let skin_blend_w = (crease_w * 0.45).max(0.35);

    // Build FLAT BIND-POSE geometry (centered around origin_cad) with symmetrical crease crushing
    // and smooth dual-bone skinning across every fold hinge so the outer & inner skins NEVER tear!
    for face in &planar.faces {
        if face.is_hole {
            continue;
        }
        let (poly_verts, tris_2d) = triangulate_ccw_with_holes(&face.polygon, &face.holes);
        if tris_2d.is_empty() {
            continue;
        }
        let joint_idx = (1 + face.id) as u16; // Joint 0 = Root_Apoyo, Joint 1+f = Panel_f

        let face_hinge_pairs: Vec<(FaceHingeData, u16)> = planar
            .hinges
            .iter()
            .filter(|h| h.face_a == face.id || h.face_b == face.id)
            .filter_map(|h| {
                let dx = h.p2.x - h.p1.x;
                let dy = h.p2.y - h.p1.y;
                let len = dx.hypot(dy);
                if len < 1e-4 {
                    return None;
                }
                let tx = dx / len;
                let ty = dy / len;
                let mut nx = -ty;
                let mut ny = tx;
                if nx * (face.centroid.x - h.p1.x) + ny * (face.centroid.y - h.p1.y) < 0.0 {
                    nx = -nx;
                    ny = -ny;
                }
                let other_fid = if h.face_a == face.id { h.face_b } else { h.face_a };
                Some((
                    FaceHingeData {
                        p1: h.p1,
                        len,
                        tx,
                        ty,
                        nx,
                        ny,
                    },
                    (1 + other_fid) as u16,
                ))
            })
            .collect();
        let face_hinges: Vec<FaceHingeData> = face_hinge_pairs.iter().map(|&(hd, _)| hd).collect();

        // Smooth canonical bone-weight blending across fold hinges:
        // Right on a hinge (d_perp = 0) both adjacent panels compute the EXACT same 50%/50% sorted weights!
        let eval_skin = |p: Vec2| -> ([u16; 4], [f32; 4]) {
            let mut pairs: Vec<(u16, f64)> = Vec::with_capacity(4);
            let mut own_w = 1.0_f64;
            for &(hd, other_j) in &face_hinge_pairs {
                let d_perp = (p.x - hd.p1.x) * hd.nx + (p.y - hd.p1.y) * hd.ny;
                if d_perp < -0.25 || d_perp >= skin_blend_w {
                    continue;
                }
                let along = (p.x - hd.p1.x) * hd.tx + (p.y - hd.p1.y) * hd.ty;
                if along < -0.35 || along > hd.len + 0.35 {
                    continue;
                }
                let s = (d_perp.max(0.0) / skin_blend_w).clamp(0.0, 1.0);
                let smooth = s * s * (3.0 - 2.0 * s);
                let nw = 0.5 * (1.0 - smooth);
                if nw > 1e-4 {
                    own_w = (own_w - nw).max(0.15);
                    if let Some(slot) = pairs.iter_mut().find(|(j, _)| *j == other_j) {
                        slot.1 += nw;
                    } else {
                        pairs.push((other_j, nw));
                    }
                }
            }
            if let Some(slot) = pairs.iter_mut().find(|(j, _)| *j == joint_idx) {
                slot.1 += own_w;
            } else {
                pairs.push((joint_idx, own_w));
            }
            // Keep top 4 by weight, then sort canonically by joint_idx so both sides of a hinge match bit-for-bit!
            if pairs.len() > 4 {
                pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
                pairs.truncate(4);
            }
            pairs.sort_by_key(|&(j, _)| j);
            let sum: f64 = pairs.iter().map(|&(_, w)| w).sum::<f64>().max(1e-9);
            let mut j_out = [0u16; 4];
            let mut w_out = [0.0_f32; 4];
            for (k, &(j, w)) in pairs.iter().enumerate() {
                j_out[k] = j;
                w_out[k] = (w / sum) as f32;
            }
            (j_out, w_out)
        };

        let mut sub_polys: Vec<Vec<Vec2>> = tris_2d
            .into_iter()
            .map(|[i0, i1, i2]| vec![poly_verts[i0], poly_verts[i1], poly_verts[i2]])
            .collect();
        for hd in &face_hinges {
            let n_vec = Vec2::new(hd.nx, hd.ny);
            for &ratio in &step_ratios {
                let dist = crease_w * ratio;
                let line_pt = Vec2::new(hd.p1.x + hd.nx * dist, hd.p1.y + hd.ny * dist);
                let mut next_list = Vec::with_capacity(sub_polys.len() + 8);
                for poly in &sub_polys {
                    let p_near = clip_polygon_half_plane(poly, line_pt, n_vec, false);
                    let p_far = clip_polygon_half_plane(poly, line_pt, n_vec, true);
                    if p_near.len() >= 3 {
                        next_list.push(p_near);
                    }
                    if p_far.len() >= 3 {
                        next_list.push(p_far);
                    }
                }
                sub_polys = next_list;
            }
        }

        let eval_bind = |p: Vec2| -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3], [f32; 2], f32, [u16; 4], [f32; 4]) {
            let (scale_z, gx, gy, shade) =
                evaluate_crease_crush_field(p, &face_hinges, crease_w, crush_depth);
            let z_top = half_t * scale_z;
            let z_bot = -half_t * scale_z;
            let top_g = cad_vec_to_gltf_mirrored_x(Vec3::new(p.x, p.y, z_top) - origin_cad, scale);
            let bot_g = cad_vec_to_gltf_mirrored_x(Vec3::new(p.x, p.y, z_bot) - origin_cad, scale);
            let dz_dx = half_t * gx;
            let dz_dy = half_t * gy;
            let nt_c = Vec3::new(-dz_dx, -dz_dy, 1.0).normalized();
            let nb_c = Vec3::new(-dz_dx, -dz_dy, -1.0).normalized();
            let nt_g = cad_vec_to_gltf_mirrored_x(nt_c, 1.0);
            let nb_g = cad_vec_to_gltf_mirrored_x(nb_c, 1.0);
            let uv = compute_uv(p);
            let (j, w) = eval_skin(p);
            (top_g, bot_g, nt_g, nb_g, uv, shade as f32, j, w)
        };

        for poly in &sub_polys {
            if poly.len() < 3 {
                continue;
            }
            let verts: Vec<_> = poly.iter().map(|&p| eval_bind(p)).collect();
            let v0 = verts[0];
            for i in 1..verts.len() - 1 {
                let v1 = verts[i];
                let v2 = verts[i + 1];
                // Interior (top +Z_cad -> +Y_gltf, winding swapped for X-mirror) — welded seamlessly across all fold hinges
                prim_int.push_vert(v0.0, v0.2, v0.4, v0.5, v0.6, v0.7, true);
                prim_int.push_vert(v2.0, v2.2, v2.4, v2.5, v2.6, v2.7, true);
                prim_int.push_vert(v1.0, v1.2, v1.4, v1.5, v1.6, v1.7, true);
                // Exterior (bottom -Z_cad -> -Y_gltf, winding restored for X-mirror) — welded seamlessly across all fold hinges
                prim_ext.push_vert(v0.1, v0.3, v0.4, v0.5, v0.6, v0.7, true);
                prim_ext.push_vert(v1.1, v1.3, v1.4, v1.5, v1.6, v1.7, true);
                prim_ext.push_vert(v2.1, v2.3, v2.4, v2.5, v2.6, v2.7, true);
            }
        }

        // Corrugated cardboard thickness walls ONLY on real cut edges & interior cutout holes
        // (NEVER on fold hinges — fold hinges stay 100% continuous and unbroken!).
        let mut wall_rings: Vec<(Vec<Vec2>, bool)> = Vec::with_capacity(1 + face.holes.len());
        wall_rings.push((face.polygon.clone(), false));
        for hole in &face.holes {
            let cw_hole = clean_ring_2d(hole, false);
            if cw_hole.len() >= 3 {
                wall_rings.push((cw_hole, true));
            }
        }
        for (ring, is_hole_ring) in &wall_rings {
            let m = ring.len();
            for i in 0..m {
                let a = ring[i];
                let b = ring[(i + 1) % m];
                let seg_len = a.dist(b);
                if seg_len < 1e-4 {
                    continue;
                }
                if !*is_hole_ring {
                    let mid = Vec2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
                    let is_hinge_edge = face_hinges.iter().any(|hd| {
                        let dm = ((mid.x - hd.p1.x) * hd.nx + (mid.y - hd.p1.y) * hd.ny).abs();
                        let da = ((a.x - hd.p1.x) * hd.nx + (a.y - hd.p1.y) * hd.ny).abs();
                        let db = ((b.x - hd.p1.x) * hd.nx + (b.y - hd.p1.y) * hd.ny).abs();
                        let along_m = (mid.x - hd.p1.x) * hd.tx + (mid.y - hd.p1.y) * hd.ty;
                        dm <= 0.35 && da <= 0.35 && db <= 0.35 && along_m >= -0.35 && along_m <= hd.len + 0.35
                    });
                    if is_hinge_edge {
                        continue;
                    }
                }
                let min_dist_hinge = face_hinges
                    .iter()
                    .map(|hd| {
                        let da = ((a.x - hd.p1.x) * hd.nx + (a.y - hd.p1.y) * hd.ny).abs();
                        let db = ((b.x - hd.p1.x) * hd.nx + (b.y - hd.p1.y) * hd.ny).abs();
                        da.min(db)
                    })
                    .fold(f64::INFINITY, f64::min);
                let num_sub = if min_dist_hinge <= crease_w * 1.25 {
                    ((seg_len / (crease_w * 0.25)).ceil() as usize).clamp(1, 10)
                } else {
                    1
                };
                let edge_n_cad = Vec3::new(b.y - a.y, -(b.x - a.x), 0.0).normalized();
                let edge_n_g = cad_vec_to_gltf_mirrored_x(edge_n_cad, 1.0);
                for k in 0..num_sub {
                    let f0 = (k as f64) / (num_sub as f64);
                    let f1 = ((k + 1) as f64) / (num_sub as f64);
                    let p0 = Vec2::new(a.x + (b.x - a.x) * f0, a.y + (b.y - a.y) * f0);
                    let p1 = Vec2::new(a.x + (b.x - a.x) * f1, a.y + (b.y - a.y) * f1);
                    let (t0, b0, _, _, _, sh0, j0, w0) = eval_bind(p0);
                    let (t1, b1, _, _, _, sh1, j1, w1) = eval_bind(p1);
                    let u0 = ((p0.x - global_min_x) / flute_wave_span_mm) as f32;
                    let u1 = ((p1.x - global_min_x) / flute_wave_span_mm) as f32;
                    let v_bot = 0.04_f32;
                    let v_top = 0.96_f32;
                    prim_edge.push_vert(t0, edge_n_g, [u0, v_top], sh0, j0, w0, false);
                    prim_edge.push_vert(b1, edge_n_g, [u1, v_bot], sh1, j1, w1, false);
                    prim_edge.push_vert(b0, edge_n_g, [u0, v_bot], sh0, j0, w0, false);

                    prim_edge.push_vert(t0, edge_n_g, [u0, v_top], sh0, j0, w0, false);
                    prim_edge.push_vert(t1, edge_n_g, [u1, v_top], sh1, j1, w1, false);
                    prim_edge.push_vert(b1, edge_n_g, [u1, v_bot], sh1, j1, w1, false);
                }
            }
        }
    }

    // Check if the configured fold options actually produce animation motion across [0..=max_progress].
    // If every bone stays frozen (e.g. after "Reset animación" with frozen base_angles_rad, or single-keyframe
    // static tracks, or empty manual_faces), synthesize a smooth staged fold from flat (0°) -> target pose
    // so the exported .glb and .blend ALWAYS play a real folding animation!
    let eval_raw_angles = |progress: f64| -> Vec<f64> {
        let mut angles = vec![0.0_f64; n_faces];
        for (fid, ang) in compute_current_face_angles(planar, progress, eff_opts) {
            if fid < n_faces {
                angles[fid] = ang;
            }
        }
        angles
    };
    let mut min_ang = vec![f64::INFINITY; n_faces];
    let mut max_ang = vec![f64::NEG_INFINITY; n_faces];
    for step in 0..=8 {
        let p = max_progress * (step as f64) / 8.0;
        let angs = eval_raw_angles(p);
        for fid in 0..n_faces {
            min_ang[fid] = min_ang[fid].min(angs[fid]);
            max_ang[fid] = max_ang[fid].max(angs[fid]);
        }
    }
    let has_real_motion = (0..n_faces).any(|fid| {
        parent_face[fid].is_some() && (max_ang[fid] - min_ang[fid]) > 0.5_f64.to_radians()
    });
    let synth_target_angles: Option<Vec<f64>> = if has_real_motion {
        None
    } else {
        let end_raw = eval_raw_angles(max_progress);
        let any_nonzero = (0..n_faces)
            .any(|fid| parent_face[fid].is_some() && end_raw[fid].abs() > 0.5_f64.to_radians());
        if any_nonzero {
            Some(end_raw)
        } else {
            let mut def = vec![0.0_f64; n_faces];
            for fid in 0..n_faces {
                if parent_face[fid].is_some() {
                    let sign = if eff_opts.negative_faces.contains(&fid) {
                        -1.0
                    } else {
                        1.0
                    };
                    let mut deg = 90.0_f64;
                    if let Some(&(_, cap)) = eff_opts.max_caps_deg.iter().find(|&&(id, _)| id == fid) {
                        deg = deg.min(cap.abs().clamp(0.0, 180.0));
                    }
                    def[fid] = (sign * deg).to_radians();
                }
            }
            Some(def)
        }
    };
    let max_bfs_depth = bfs_depth.iter().copied().max().unwrap_or(1).max(1);

    // Helper: evaluate joint angles + Root_Apoyo re-grounding transform at any `progress`
    let eval_pose = |progress: f64| -> (Vec<f64>, [f32; 3], [f32; 4]) {
        let angles = if let Some(ref targets) = synth_target_angles {
            let u = if max_progress > 1e-6 {
                (progress / max_progress).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut out = vec![0.0_f64; n_faces];
            for fid in 0..n_faces {
                if parent_face[fid].is_some() {
                    let d = bfs_depth[fid].max(1);
                    let local_u = if max_bfs_depth <= 1 {
                        u
                    } else {
                        let t0 = ((d - 1) as f64 / (max_bfs_depth as f64)) * 0.55;
                        let t1 = (t0 + 0.45).min(1.0);
                        ((u - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0)
                    };
                    let smooth = local_u * local_u * (3.0 - 2.0 * local_u);
                    out[fid] = targets[fid] * smooth;
                }
            }
            out
        } else {
            eval_raw_angles(progress)
        };
        let mut xfs = vec![Transform3D::IDENTITY; n_faces];
        for &fid in &bfs_order {
            if let Some(p) = parent_face[fid] {
                let local_rot = Transform3D::rotation_around_axis(
                    hinge_origin_cad[fid],
                    hinge_axis_cad[fid],
                    angles[fid],
                );
                xfs[fid] = xfs[p].compose(&local_rot);
            }
        }
        // Compute Root_Apoyo transform in centered glTF coordinates so `support_root` rests flat on Y=0
        let inv_s = xfs[support_root].inverse();
        let r_root_gltf = cad_rot_to_gltf_mat3(mirror_rot_x_mat3(inv_s.r));
        let q_root = mat3_to_quat(r_root_gltf);
        let t_cad_centered = inv_s.transform_point(origin_cad) - origin_cad;
        let mut t_root = cad_vec_to_gltf_mirrored_x(t_cad_centered, scale);
        t_root[1] += (half_t * scale) as f32;
        (angles, t_root, q_root)
    };

    // Final folded pose (used as the default node pose so static viewers & initial load show the folded box!)
    let (final_angles, final_root_t, final_root_q) = eval_pose(max_progress);

    // Build glTF binary buffer + views + accessors
    let mut bin: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut buffer_views: Vec<serde_json::Value> = Vec::new();
    let mut accessors: Vec<serde_json::Value> = Vec::new();

    let align4 = |b: &mut Vec<u8>| {
        while b.len() % 4 != 0 {
            b.push(0);
        }
    };

    let push_raw_bv = |bin: &mut Vec<u8>,
                       bvs: &mut Vec<serde_json::Value>,
                       data: &[u8],
                       target: Option<u32>|
     -> usize {
        align4(bin);
        let offset = bin.len();
        bin.extend_from_slice(data);
        let len = data.len();
        align4(bin);
        let idx = bvs.len();
        let mut obj = serde_json::json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": len,
        });
        if let Some(t) = target {
            obj["target"] = serde_json::json!(t);
        }
        bvs.push(obj);
        idx
    };

    let push_vec3_accessor = |bin: &mut Vec<u8>,
                              bvs: &mut Vec<serde_json::Value>,
                              accs: &mut Vec<serde_json::Value>,
                              vals: &[[f32; 3]],
                              target: Option<u32>,
                              with_minmax: bool|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 12);
        let mut vmin = [f32::INFINITY; 3];
        let mut vmax = [f32::NEG_INFINITY; 3];
        for v in vals {
            for k in 0..3 {
                vmin[k] = vmin[k].min(v[k]);
                vmax[k] = vmax[k].max(v[k]);
                raw.extend_from_slice(&v[k].to_le_bytes());
            }
        }
        if vals.is_empty() {
            vmin = [0.0; 3];
            vmax = [0.0; 3];
        }
        let bv = push_raw_bv(bin, bvs, &raw, target);
        let acc_idx = accs.len();
        let mut acc = serde_json::json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": vals.len(),
            "type": "VEC3",
        });
        if with_minmax {
            acc["min"] = serde_json::json!(vmin);
            acc["max"] = serde_json::json!(vmax);
        }
        accs.push(acc);
        acc_idx
    };

    let push_vec2_accessor = |bin: &mut Vec<u8>,
                              bvs: &mut Vec<serde_json::Value>,
                              accs: &mut Vec<serde_json::Value>,
                              vals: &[[f32; 2]],
                              target: Option<u32>|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 8);
        for v in vals {
            raw.extend_from_slice(&v[0].to_le_bytes());
            raw.extend_from_slice(&v[1].to_le_bytes());
        }
        let bv = push_raw_bv(bin, bvs, &raw, target);
        let acc_idx = accs.len();
        accs.push(serde_json::json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": vals.len(),
            "type": "VEC2",
        }));
        acc_idx
    };

    let push_vec4_f32_accessor = |bin: &mut Vec<u8>,
                                  bvs: &mut Vec<serde_json::Value>,
                                  accs: &mut Vec<serde_json::Value>,
                                  vals: &[[f32; 4]],
                                  target: Option<u32>|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 16);
        for v in vals {
            for k in 0..4 {
                raw.extend_from_slice(&v[k].to_le_bytes());
            }
        }
        let bv = push_raw_bv(bin, bvs, &raw, target);
        let acc_idx = accs.len();
        accs.push(serde_json::json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": vals.len(),
            "type": "VEC4",
        }));
        acc_idx
    };

    let push_vec4_u16_accessor = |bin: &mut Vec<u8>,
                                  bvs: &mut Vec<serde_json::Value>,
                                  accs: &mut Vec<serde_json::Value>,
                                  vals: &[[u16; 4]],
                                  target: Option<u32>|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 8);
        for v in vals {
            for k in 0..4 {
                raw.extend_from_slice(&v[k].to_le_bytes());
            }
        }
        let bv = push_raw_bv(bin, bvs, &raw, target);
        let acc_idx = accs.len();
        accs.push(serde_json::json!({
            "bufferView": bv,
            "componentType": 5123,
            "count": vals.len(),
            "type": "VEC4",
        }));
        acc_idx
    };

    let push_scalar_f32_accessor = |bin: &mut Vec<u8>,
                                    bvs: &mut Vec<serde_json::Value>,
                                    accs: &mut Vec<serde_json::Value>,
                                    vals: &[f32]|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 4);
        let mut vmin = f32::INFINITY;
        let mut vmax = f32::NEG_INFINITY;
        for &v in vals {
            vmin = vmin.min(v);
            vmax = vmax.max(v);
            raw.extend_from_slice(&v.to_le_bytes());
        }
        if vals.is_empty() {
            vmin = 0.0;
            vmax = 0.0;
        }
        let bv = push_raw_bv(bin, bvs, &raw, None);
        let acc_idx = accs.len();
        accs.push(serde_json::json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": vals.len(),
            "type": "SCALAR",
            "min": [vmin],
            "max": [vmax],
        }));
        acc_idx
    };

    let push_u32_indices_accessor = |bin: &mut Vec<u8>,
                                     bvs: &mut Vec<serde_json::Value>,
                                     accs: &mut Vec<serde_json::Value>,
                                     vals: &[u32]|
     -> usize {
        let mut raw = Vec::with_capacity(vals.len() * 4);
        for &v in vals {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let bv = push_raw_bv(bin, bvs, &raw, Some(34963));
        let acc_idx = accs.len();
        accs.push(serde_json::json!({
            "bufferView": bv,
            "componentType": 5125,
            "count": vals.len(),
            "type": "SCALAR",
        }));
        acc_idx
    };

    // Write indexed, vertex-welded mesh primitives (0: Exterior, 1: Interior, 2: Canto_Corrugado)
    let mut primitives: Vec<serde_json::Value> = Vec::new();
    for (mat_idx, prim) in [(0usize, &prim_ext), (1usize, &prim_int), (2usize, &prim_edge)] {
        if prim.pos.is_empty() || prim.indices.is_empty() {
            continue;
        }
        let pos_acc = push_vec3_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.pos, Some(34962), true);
        let norm_acc = push_vec3_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.norm, Some(34962), false);
        let uv_acc = push_vec2_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.uv, Some(34962));
        let col_acc = push_vec4_f32_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.col, Some(34962));
        let j_acc = push_vec4_u16_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.joints, Some(34962));
        let w_acc = push_vec4_f32_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.weights, Some(34962));
        let idx_acc = push_u32_indices_accessor(&mut bin, &mut buffer_views, &mut accessors, &prim.indices);
        primitives.push(serde_json::json!({
            "attributes": {
                "POSITION": pos_acc,
                "NORMAL": norm_acc,
                "TEXCOORD_0": uv_acc,
                "COLOR_0": col_acc,
                "JOINTS_0": j_acc,
                "WEIGHTS_0": w_acc,
            },
            "indices": idx_acc,
            "material": mat_idx,
        }));
    }

    // Write Inverse Bind Matrices (MAT4 column-major): 1 (Root_Apoyo) + n_faces (Panel_f)
    let mut ibm_raw = Vec::with_capacity((1 + n_faces) * 64);
    let push_mat4_translate = |raw: &mut Vec<u8>, tx: f32, ty: f32, tz: f32| {
        let m: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            tx, ty, tz, 1.0,
        ];
        for v in m {
            raw.extend_from_slice(&v.to_le_bytes());
        }
    };
    push_mat4_translate(&mut ibm_raw, 0.0, 0.0, 0.0); // Joint 0: Root_Apoyo
    for fid in 0..n_faces {
        let p = pivot_gltf[fid];
        push_mat4_translate(&mut ibm_raw, -p[0] as f32, -p[1] as f32, -p[2] as f32);
    }
    let ibm_bv = push_raw_bv(&mut bin, &mut buffer_views, &ibm_raw, None);
    let ibm_acc = accessors.len();
    accessors.push(serde_json::json!({
        "bufferView": ibm_bv,
        "componentType": 5126,
        "count": 1 + n_faces,
        "type": "MAT4",
    }));

    // Embed Textures & Materials
    let (inner_rgb, outer_rgb, edge_rgb) = material.colors();
    let mut images_json: Vec<serde_json::Value> = Vec::new();
    let mut samplers_json: Vec<serde_json::Value> = Vec::new();
    let mut textures_json: Vec<serde_json::Value> = Vec::new();

    // Image 0 / Texture 0: Corrugated cardboard edge texture
    let (edge_bytes, edge_mime) = if eff_thickness >= 5.5 {
        (CORRUGADO_DOUBLE_BYTES, "image/jpeg")
    } else {
        (CORRUGADO_SINGLE_BYTES, "image/png")
    };
    let edge_img_bv = push_raw_bv(&mut bin, &mut buffer_views, edge_bytes, None);
    images_json.push(serde_json::json!({
        "name": "Textura_Corrugado",
        "bufferView": edge_img_bv,
        "mimeType": edge_mime,
    }));
    samplers_json.push(serde_json::json!({
        "magFilter": 9729,
        "minFilter": 9987,
        "wrapS": 10497,
        "wrapT": 33071,
    }));
    textures_json.push(serde_json::json!({
        "sampler": 0,
        "source": 0,
    }));

    // Optional Image 1 / Texture 1: Exterior printed artwork PNG (composited over outer cardboard)
    let ext_tex_idx: Option<usize> = artwork_img
        .and_then(|art| encode_exterior_artwork_png(art, outer_rgb))
        .map(|png_bytes| {
            let bv = push_raw_bv(&mut bin, &mut buffer_views, &png_bytes, None);
            let img_idx = images_json.len();
            images_json.push(serde_json::json!({
                "name": "Textura_Exterior",
                "bufferView": bv,
                "mimeType": "image/png",
            }));
            let samp_idx = samplers_json.len();
            samplers_json.push(serde_json::json!({
                "magFilter": 9729,
                "minFilter": 9987,
                "wrapS": 33071,
                "wrapT": 33071,
            }));
            let tex_idx = textures_json.len();
            textures_json.push(serde_json::json!({
                "sampler": samp_idx,
                "source": img_idx,
            }));
            tex_idx
        });

    let mut ext_pbr = serde_json::json!({
        "baseColorFactor": if ext_tex_idx.is_some() {
            [1.0_f32, 1.0, 1.0, 1.0]
        } else {
            [
                srgb_u8_to_linear(outer_rgb[0]),
                srgb_u8_to_linear(outer_rgb[1]),
                srgb_u8_to_linear(outer_rgb[2]),
                1.0,
            ]
        },
        "metallicFactor": 0.0,
        "roughnessFactor": 0.86,
    });
    if let Some(ti) = ext_tex_idx {
        ext_pbr["baseColorTexture"] = serde_json::json!({ "index": ti });
    }

    let materials_json = serde_json::json!([
        {
            "name": "Carton_Cara_Exterior",
            "pbrMetallicRoughness": ext_pbr,
            "doubleSided": false,
        },
        {
            "name": "Carton_Cara_Interior",
            "pbrMetallicRoughness": {
                "baseColorFactor": [
                    srgb_u8_to_linear(inner_rgb[0]),
                    srgb_u8_to_linear(inner_rgb[1]),
                    srgb_u8_to_linear(inner_rgb[2]),
                    1.0,
                ],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.90,
            },
            "doubleSided": false,
        },
        {
            "name": "Canto_Corrugado",
            "pbrMetallicRoughness": {
                "baseColorFactor": [
                    srgb_u8_to_linear(edge_rgb[0]).max(0.75),
                    srgb_u8_to_linear(edge_rgb[1]).max(0.72),
                    srgb_u8_to_linear(edge_rgb[2]).max(0.68),
                    1.0,
                ],
                "baseColorTexture": { "index": 0 },
                "metallicFactor": 0.0,
                "roughnessFactor": 0.94,
            },
            "doubleSided": false,
        },
    ]);

    // Build Nodes: Node 0 = SkinnedMesh, Node 1 = Root_Apoyo (joint 0), Nodes 2..2+n = Panel_f
    let mut nodes_json: Vec<serde_json::Value> = Vec::with_capacity(2 + n_faces);
    nodes_json.push(serde_json::json!({
        "name": "Troquel_Malla_Unica",
        "mesh": 0,
        "skin": 0,
    }));
    let root_child_nodes: Vec<usize> = root_children_faces.iter().map(|&f| 2 + f).collect();
    nodes_json.push(serde_json::json!({
        "name": "Root_Apoyo",
        "translation": final_root_t,
        "rotation": final_root_q,
        "children": root_child_nodes,
        "extras": {
            "isRoot": true,
            "skeletonInteractive": true,
            "preserveInitialPose": true,
        },
    }));
    for fid in 0..n_faces {
        let local_t = if let Some(p) = parent_face[fid] {
            [
                (pivot_gltf[fid][0] - pivot_gltf[p][0]) as f32,
                (pivot_gltf[fid][1] - pivot_gltf[p][1]) as f32,
                (pivot_gltf[fid][2] - pivot_gltf[p][2]) as f32,
            ]
        } else {
            [
                pivot_gltf[fid][0] as f32,
                pivot_gltf[fid][1] as f32,
                pivot_gltf[fid][2] as f32,
            ]
        };
        let local_q = if parent_face[fid].is_some() {
            axis_angle_quat(hinge_axis_gltf[fid], final_angles[fid])
        } else {
            [0.0_f32, 0.0, 0.0, 1.0]
        };
        // A root panel has no hinge animation channels. Its fixed local pose
        // moves all child bones without modifying UVs, bind matrices or clips.
        let (local_t, local_q) = if parent_face[fid].is_none() {
            if let Some(xf) = pose_for_root(planar, fid, poses) {
                let t = xf.transform_point(origin_cad) - origin_cad;
                (cad_vec_to_gltf_mirrored_x(t, scale),
                 mat3_to_quat(cad_rot_to_gltf_mat3(mirror_rot_x_mat3(xf.r))))
            } else { (local_t, local_q) }
        } else { (local_t, local_q) };
        let node_extras = if let Some(p) = parent_face[fid] {
            let a = hinge_origin_cad[fid];
            let b = hinge_end_cad[fid];
            let edge_cad = b - a;
            let hinge_len_m = (edge_cad.x.hypot(edge_cad.y) * scale) as f32;
            let hinge_mid_local = [
                (-0.5 * edge_cad.x * scale) as f32,
                0.0_f32,
                (-0.5 * edge_cad.y * scale) as f32,
            ];
            let fc = planar.faces[fid].centroid;
            let panel_center_local = [
                (-(fc.x - a.x) * scale) as f32,
                0.0_f32,
                (-(fc.y - a.y) * scale) as f32,
            ];
            let ax = hinge_axis_gltf[fid];
            serde_json::json!({
                "faceId": fid,
                "parentFaceId": p,
                "hingeAxis": [ax[0] as f32, ax[1] as f32, ax[2] as f32],
                "hingeMidLocal": hinge_mid_local,
                "hingeLength": hinge_len_m,
                "panelCenterLocal": panel_center_local,
                "restAngleDeg": final_angles[fid].to_degrees() as f32,
            })
        } else {
            serde_json::json!({
                "faceId": fid,
                "isRoot": true,
            })
        };
        let mut node = serde_json::json!({
            "name": format!("Panel_{fid}"),
            "translation": local_t,
            "rotation": local_q,
            "extras": node_extras,
        });
        if !children_faces[fid].is_empty() {
            let ch: Vec<usize> = children_faces[fid].iter().map(|&c| 2 + c).collect();
            node["children"] = serde_json::json!(ch);
        }
        nodes_json.push(node);
    }

    let skin_joints: Vec<usize> = (1..(2 + n_faces)).collect();

    // Build Animation Clips:
    //   01_Plegado_Caja_Por_Fases: 0.0..=4.0s (41 samples)
    //   02_Ciclo_Plegado_Y_Desplegado: 0.0..=9.0s (fold 0..4s, hold 4..5s, unfold 5..9s = 270f @ 30fps)
    let build_clip = |clip_name: &str,
                      times: &[f32],
                      progress_samples: &[f64],
                      bin: &mut Vec<u8>,
                      bvs: &mut Vec<serde_json::Value>,
                      accs: &mut Vec<serde_json::Value>|
     -> serde_json::Value {
        let time_acc = push_scalar_f32_accessor(bin, bvs, accs, times);
        let n_samp = times.len();
        let mut root_ts: Vec<[f32; 3]> = Vec::with_capacity(n_samp);
        let mut root_qs: Vec<[f32; 4]> = Vec::with_capacity(n_samp);
        let mut face_qs: Vec<Vec<[f32; 4]>> = vec![Vec::with_capacity(n_samp); n_faces];

        let mut prev_root_q: Option<[f32; 4]> = None;
        let mut prev_face_q: Vec<Option<[f32; 4]>> = vec![None; n_faces];

        for &prog in progress_samples {
            let (angs, rt, mut rq) = eval_pose(prog);
            if let Some(pq) = prev_root_q {
                let dot = pq[0] * rq[0] + pq[1] * rq[1] + pq[2] * rq[2] + pq[3] * rq[3];
                if dot < 0.0 {
                    rq = [-rq[0], -rq[1], -rq[2], -rq[3]];
                }
            }
            prev_root_q = Some(rq);
            root_ts.push(rt);
            root_qs.push(rq);

            for fid in 0..n_faces {
                if parent_face[fid].is_some() {
                    let mut fq = axis_angle_quat(hinge_axis_gltf[fid], angs[fid]);
                    if let Some(pq) = prev_face_q[fid] {
                        let dot = pq[0] * fq[0] + pq[1] * fq[1] + pq[2] * fq[2] + pq[3] * fq[3];
                        if dot < 0.0 {
                            fq = [-fq[0], -fq[1], -fq[2], -fq[3]];
                        }
                    }
                    prev_face_q[fid] = Some(fq);
                    face_qs[fid].push(fq);
                }
            }
        }

        let mut samplers: Vec<serde_json::Value> = Vec::new();
        let mut channels: Vec<serde_json::Value> = Vec::new();

        // Root_Apoyo translation & rotation channels (Node 1)
        let rt_acc = push_vec3_accessor(bin, bvs, accs, &root_ts, None, false);
        let s_rt = samplers.len();
        samplers.push(serde_json::json!({
            "input": time_acc,
            "interpolation": "LINEAR",
            "output": rt_acc,
        }));
        channels.push(serde_json::json!({
            "sampler": s_rt,
            "target": { "node": 1, "path": "translation" },
        }));

        let rq_acc = push_vec4_f32_accessor(bin, bvs, accs, &root_qs, None);
        let s_rq = samplers.len();
        samplers.push(serde_json::json!({
            "input": time_acc,
            "interpolation": "LINEAR",
            "output": rq_acc,
        }));
        channels.push(serde_json::json!({
            "sampler": s_rq,
            "target": { "node": 1, "path": "rotation" },
        }));

        // Per-panel rotation channels (Nodes 2 + fid)
        for fid in 0..n_faces {
            if parent_face[fid].is_some() {
                let fq_acc = push_vec4_f32_accessor(bin, bvs, accs, &face_qs[fid], None);
                let s_fq = samplers.len();
                samplers.push(serde_json::json!({
                    "input": time_acc,
                    "interpolation": "LINEAR",
                    "output": fq_acc,
                }));
                channels.push(serde_json::json!({
                    "sampler": s_fq,
                    "target": { "node": 2 + fid, "path": "rotation" },
                }));
            }
        }

        serde_json::json!({
            "name": clip_name,
            "samplers": samplers,
            "channels": channels,
        })
    };

    let has_explicit_keyframes = !eff_opts.keyframe_tracks.is_empty();
    let n_fold_steps = if has_explicit_keyframes { 60usize } else { 40usize };
    let map_u = |u: f64| -> f64 {
        let t = u.clamp(0.0, 1.0);
        if has_explicit_keyframes {
            t
        } else {
            t * t * (3.0 - 2.0 * t)
        }
    };
    let mut times_01 = Vec::with_capacity(n_fold_steps + 1);
    let mut progs_01 = Vec::with_capacity(n_fold_steps + 1);
    for i in 0..=n_fold_steps {
        let u = (i as f64) / (n_fold_steps as f64);
        times_01.push((u * 4.0) as f32);
        progs_01.push(map_u(u) * max_progress);
    }

    let mut times_02 = Vec::with_capacity(n_fold_steps * 2 + 2);
    let mut progs_02 = Vec::with_capacity(n_fold_steps * 2 + 2);
    for i in 0..=n_fold_steps {
        let u = (i as f64) / (n_fold_steps as f64);
        times_02.push((u * 4.0) as f32);
        progs_02.push(map_u(u) * max_progress);
    }
    // Hold 100% folded pose from 4.0s to 5.0s (frames 120..150 @ 30fps)
    times_02.push(5.0_f32);
    progs_02.push(max_progress);
    // Unfold smoothly from 5.0s to 9.0s (frames 150..270 @ 30fps)
    for i in 1..=n_fold_steps {
        let u = (i as f64) / (n_fold_steps as f64);
        times_02.push((5.0 + u * 4.0) as f32);
        progs_02.push((1.0 - map_u(u)) * max_progress);
    }

    let anim_01 = build_clip(
        "01_Plegado_Caja_Por_Fases",
        &times_01,
        &progs_01,
        &mut bin,
        &mut buffer_views,
        &mut accessors,
    );
    let anim_02 = build_clip(
        "02_Ciclo_Plegado_Y_Desplegado",
        &times_02,
        &progs_02,
        &mut bin,
        &mut buffer_views,
        &mut accessors,
    );

    align4(&mut bin);

    let root_json = serde_json::json!({
        "asset": {
            "version": "2.0",
            "generator": "Troqueles Vicente 2.0",
        },
        "scene": 0,
        "scenes": [{ "name": "Escena_Troquel", "nodes": [0, 1] }],
        "nodes": nodes_json,
        "skins": [{
            "name": "Esqueleto_Plegado",
            "skeleton": 1,
            "joints": skin_joints,
            "inverseBindMatrices": ibm_acc,
        }],
        "meshes": [{
            "name": "Troquel_Malla_Unica",
            "primitives": primitives,
        }],
        "materials": materials_json,
        "images": images_json,
        "samplers": samplers_json,
        "textures": textures_json,
        "animations": [anim_01, anim_02],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
    });

    let mut json_bytes = serde_json::to_vec(&root_json).unwrap_or_default();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&0x46546C67u32.to_le_bytes()); // "glTF"
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);
    glb
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, StrokeKind};
    use crate::planar::build_planar_graph;

    #[test]
    fn test_cross_folds_upward_to_90_deg_and_exports_glb_obj() {
        let mut doc = Document::new();
        // Base 100x80 with 4 fold hinges
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        // 4 outer flaps of height 30mm
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let mesh = build_folded_mesh(&graph, 1.0, 2.0, BoardMaterial::KraftKraft);
        assert_eq!(mesh.face_count, 5);
        assert_eq!(mesh.folded_count, 5);
        // Verify flaps folded upwards to Z ≈ 30 mm
        let max_z = mesh
            .tris
            .iter()
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(max_z > 29.5 && max_z < 32.0, "Expected flaps folded up to ~30mm, got {max_z}");

        let obj = export_obj(&mesh);
        assert!(obj.contains("v ") && obj.contains("f "));

        let glb = export_glb(&mesh, BoardMaterial::KraftKraft);
        assert!(glb.len() > 200);
        assert_eq!(&glb[0..4], b"glTF", "GLB must start with glTF magic");

        // Verify choosing a side flap as custom Apoyo leaves THAT flap flat on Z = 0.0
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| Some(f.id) != graph.base_face_id)
            .map(|f| f.id)
            .collect();
        assert_eq!(flaps.len(), 4);
        let side_flap = flaps[0];
        let mesh_alt = build_folded_mesh_with_root(&graph, Some(side_flap), 1.0, 2.0, BoardMaterial::KraftKraft);
        assert_eq!(mesh_alt.root_face_id, Some(side_flap));
        assert_eq!(mesh_alt.folded_count, 5);
        let flap_tris: Vec<&Tri3D> = mesh_alt
            .tris
            .iter()
            .filter(|t| t.face_id == side_flap)
            .collect();
        assert!(!flap_tris.is_empty());
        let flap_min_z = flap_tris
            .iter()
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::INFINITY, f64::min);
        let flap_max_z = flap_tris
            .iter()
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(flap_min_z.abs() < 1e-6, "Support face bottom should sit on Z=0, got {flap_min_z}");
        assert!((flap_max_z - 2.0).abs() < 1e-6, "Support face top should sit on Z=thickness, got {flap_max_z}");

        // Verify negative fold bends flap downward (-Z)
        let mesh_neg = build_folded_mesh_with_options(
            &graph,
            1.0,
            2.0,
            BoardMaterial::WhiteKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                negative_faces: &[flaps[0]],
                ..Default::default()
            },
        );
        let neg_min_z = mesh_neg
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::INFINITY, f64::min);
        assert!(neg_min_z < -25.0, "Negative fold flap should go downward (-Z), got {neg_min_z}");

        // Verify manual fold only folds selected flap while others stay flat
        let mesh_man = build_folded_mesh_with_options(
            &graph,
            1.0,
            2.0,
            BoardMaterial::WhiteWhite,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0]]),
                ..Default::default()
            },
        );
        let f0_max_z = mesh_man
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        let f1_max_z = mesh_man
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[1])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(f0_max_z > 29.0, "Manually selected flap should fold up, got {f0_max_z}");
        assert!((f1_max_z - 2.0).abs() < 1e-6, "Unselected flap should remain flat, got {f1_max_z}");

        // Verify fold order: at 25% progress with 4 ordered flaps, flaps[0] is 90° while flaps[1..3] are still flat
        let mesh_ord = build_folded_mesh_with_options(
            &graph,
            0.25,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                fold_order: &flaps,
                ..Default::default()
            },
        );
        let ord0_max_z = mesh_ord
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        let ord1_max_z = mesh_ord
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[1])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(ord0_max_z > 29.0, "First ordered flap should be fully folded at 25%, got {ord0_max_z}");
        assert!((ord1_max_z - 2.0).abs() < 1e-6, "Second ordered flap should still be flat at 25%, got {ord1_max_z}");

        // Verify freezing current pose as base_angles_rad preserves it at progress=0.0
        let frozen = compute_current_face_angles(
            &graph,
            1.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0]]),
                ..Default::default()
            },
        );
        let mesh_frozen_0 = build_folded_mesh_with_options(
            &graph,
            0.0,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                base_angles_rad: &frozen,
                ..Default::default()
            },
        );
        let frozen_f0_max_z = mesh_frozen_0
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        let frozen_f1_max_z = mesh_frozen_0
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[1])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(frozen_f0_max_z > 29.0, "Frozen flap[0] should stay at 90° at progress=0.0, got {frozen_f0_max_z}");
        assert!((frozen_f1_max_z - 2.0).abs() < 1e-6, "Unfolded flap[1] should stay flat at progress=0.0, got {frozen_f1_max_z}");

        // Verify per-fold track (start_t=0.5..1.0, start_deg=0..end_deg=45) AND true 180° fold
        let tracks = [
            FoldTrackSpec {
                face_id: flaps[0],
                start_t: 0.5,
                end_t: 1.0,
                start_deg: 0.0,
                end_deg: 45.0,
            },
            FoldTrackSpec {
                face_id: flaps[1],
                start_t: 0.0,
                end_t: 1.0,
                start_deg: 0.0,
                end_deg: 180.0,
            },
        ];
        // At global_p = 0.5 (45° on 0..180° slider -> t_norm = 0.25): flap[0] still 0°, flap[1] at 45°
        let ang_early = compute_current_face_angles(
            &graph,
            0.5,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0], flaps[1]]),
                fold_tracks: &tracks,
                ..Default::default()
            },
        );
        assert!(ang_early.iter().all(|&(id, _)| id != flaps[0]), "Before start_t=0.5, flap[0] should be 0°");
        // At global_p = 2.0 (180° on 0..180° slider -> t_norm = 1.0): flap[0] caps at 45°, flap[1] reaches true 180°
        let ang_end = compute_current_face_angles(
            &graph,
            2.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0], flaps[1]]),
                fold_tracks: &tracks,
                ..Default::default()
            },
        );
        let a0 = ang_end.iter().find(|&&(id, _)| id == flaps[0]).unwrap().1.to_degrees();
        let a1 = ang_end.iter().find(|&&(id, _)| id == flaps[1]).unwrap().1.to_degrees();
        assert!((a0 - 45.0).abs() < 1e-6, "flap[0] should cap at 45°, got {a0}");
        assert!((a1 - 180.0).abs() < 1e-6, "flap[1] should reach true 180°, got {a1}");
    }

    #[test]
    fn test_true_180_deg_geometry_and_per_face_max_caps_zero_jump() {
        let mut doc = Document::new();
        // Base 100x80 with 4 fold hinges + 4 flaps of 30mm
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| Some(f.id) != graph.base_face_id)
            .map(|f| f.id)
            .collect();
        assert_eq!(flaps.len(), 4);

        // 1. Default / cleared state (manual_faces = Some(&[])) stays 100% flat even at progress = 2.0 (180°)
        let cleared_ang = compute_current_face_angles(
            &graph,
            2.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[]),
                ..Default::default()
            },
        );
        assert!(cleared_ang.is_empty(), "Cleared animation must stay completely flat (0°)");

        // 2. True 180° geometric fold: at progress = 2.0, flap[0] rotates 180° back over the base (Z ≈ thickness = 2mm, NOT Z ≈ 30mm!)
        let mesh_180 = build_folded_mesh_with_options(
            &graph,
            2.0,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0]]),
                ..Default::default()
            },
        );
        let f0_max_z_180 = mesh_180
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            f0_max_z_180 < 3.0,
            "At true 180° fold, flap must fold completely flat back over base (Z <= 2mm), got {f0_max_z_180}"
        );
        // Verify its centroid moved inside the base XY footprint [0..100, 0..80]
        let f0_xs: Vec<f64> = mesh_180
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.x, t.b.x, t.c.x])
            .collect();
        let f0_ys: Vec<f64> = mesh_180
            .tris
            .iter()
            .filter(|t| t.face_id == flaps[0])
            .flat_map(|t| [t.a.y, t.b.y, t.c.y])
            .collect();
        let min_x = f0_xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_x = f0_xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min_y = f0_ys.iter().copied().fold(f64::INFINITY, f64::min);
        let max_y = f0_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(
            min_x >= -1e-3 && max_x <= 100.0 + 1e-3 && min_y >= -1e-3 && max_y <= 80.0 + 1e-3,
            "At true 180°, flap must lie over base [0..100, 0..80], got x=[{min_x},{max_x}] y=[{min_y},{max_y}]"
        );

        // 3. Per-face max caps in manual mode: flap[0] capped at 60°, flap[1] capped at 90°, flap[2] uncapped (180°), flap[3] negative capped at -120°
        let caps = [(flaps[0], 60.0), (flaps[1], 90.0), (flaps[3], 120.0)];
        // At slider = 45° (progress = 0.5): none have hit their caps yet -> exact 45°, 45°, 45°, -45°
        let ang_45 = compute_current_face_angles(
            &graph,
            0.5,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&flaps),
                negative_faces: &[flaps[3]],
                max_caps_deg: &caps,
                ..Default::default()
            },
        );
        let get_deg = |v: &[(usize, f64)], id: usize| -> f64 {
            v.iter().find(|&&(i, _)| i == id).map(|&(_, r)| r.to_degrees()).unwrap_or(0.0)
        };
        assert!((get_deg(&ang_45, flaps[0]) - 45.0).abs() < 1e-6);
        assert!((get_deg(&ang_45, flaps[1]) - 45.0).abs() < 1e-6);
        assert!((get_deg(&ang_45, flaps[2]) - 45.0).abs() < 1e-6);
        assert!((get_deg(&ang_45, flaps[3]) + 45.0).abs() < 1e-6);

        // At slider = 90° (progress = 1.0): flap[0] stopped at 60°, flap[1] reached 90° (zero jump!), flap[2]=90°, flap[3]=-90°
        let ang_90 = compute_current_face_angles(
            &graph,
            1.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&flaps),
                negative_faces: &[flaps[3]],
                max_caps_deg: &caps,
                ..Default::default()
            },
        );
        assert!((get_deg(&ang_90, flaps[0]) - 60.0).abs() < 1e-6);
        assert!((get_deg(&ang_90, flaps[1]) - 90.0).abs() < 1e-6);
        assert!((get_deg(&ang_90, flaps[2]) - 90.0).abs() < 1e-6);
        assert!((get_deg(&ang_90, flaps[3]) + 90.0).abs() < 1e-6);

        // At slider = 180° (progress = 2.0): caps hold rock-solid while uncapped flap[2] reaches full 180°!
        let ang_180 = compute_current_face_angles(
            &graph,
            2.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&flaps),
                negative_faces: &[flaps[3]],
                max_caps_deg: &caps,
                ..Default::default()
            },
        );
        assert!((get_deg(&ang_180, flaps[0]) - 60.0).abs() < 1e-6);
        assert!((get_deg(&ang_180, flaps[1]) - 90.0).abs() < 1e-6);
        assert!((get_deg(&ang_180, flaps[2]) - 180.0).abs() < 1e-6);
        assert!((get_deg(&ang_180, flaps[3]) + 120.0).abs() < 1e-6);

        // 4. Locking track #1 at 90° (end_t = 0.5, end_deg = 90.0) produces ZERO jump at progress = 1.0
        //    and stays locked at 90° while track #2 folds cleanly from t=0.5..1.0 up to 180°!
        let locked_tracks = [
            FoldTrackSpec {
                face_id: flaps[0],
                start_t: 0.0,
                end_t: 0.5,
                start_deg: 0.0,
                end_deg: 90.0,
            },
            FoldTrackSpec {
                face_id: flaps[1],
                start_t: 0.5,
                end_t: 1.0,
                start_deg: 0.0,
                end_deg: 180.0,
            },
        ];
        let t_mid = compute_current_face_angles(
            &graph,
            1.0, // slider 90° -> t_norm = 0.5
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0], flaps[1]]),
                fold_tracks: &locked_tracks,
                ..Default::default()
            },
        );
        assert!((get_deg(&t_mid, flaps[0]) - 90.0).abs() < 1e-6, "Locked track #1 must stay at exact 90° at slider 90°");
        assert!((get_deg(&t_mid, flaps[1]) - 0.0).abs() < 1e-6, "Track #2 should start at 0° at slider 90°");

        let t_end = compute_current_face_angles(
            &graph,
            2.0, // slider 180° -> t_norm = 1.0
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0], flaps[1]]),
                fold_tracks: &locked_tracks,
                ..Default::default()
            },
        );
        assert!((get_deg(&t_end, flaps[0]) - 90.0).abs() < 1e-6, "Locked track #1 must NOT fold past 90° at slider 180°");
        assert!((get_deg(&t_end, flaps[1]) - 180.0).abs() < 1e-6, "Track #2 must reach true 180° at slider 180°");

        // 5. Pose-freeze (Reset animación) + continuing fold on frozen face starts smoothly from 45° without jumping to 0°
        let frozen_pose = [(flaps[0], 45.0_f64.to_radians())];
        let cont_0 = compute_current_face_angles(
            &graph,
            0.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0]]),
                base_angles_rad: &frozen_pose,
                ..Default::default()
            },
        );
        let cont_45 = compute_current_face_angles(
            &graph,
            0.5, // +45°
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0]]),
                base_angles_rad: &frozen_pose,
                ..Default::default()
            },
        );
        assert!((get_deg(&cont_0, flaps[0]) - 45.0).abs() < 1e-6);
        assert!((get_deg(&cont_45, flaps[0]) - 90.0).abs() < 1e-6);
    }

    #[test]
    fn test_multi_step_per_fold_builder_and_unified_master_animation() {
        let mut doc = Document::new();
        // Base 100x80 with 4 fold hinges + 4 flaps of 30mm
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| Some(f.id) != graph.base_face_id)
            .map(|f| f.id)
            .collect();
        let get_deg = |v: &[(usize, f64)], id: usize| -> f64 {
            v.iter().find(|&&(i, _)| i == id).map(|&(_, r)| r.to_degrees()).unwrap_or(0.0)
        };

        // Step 1 picked & folded to 90° and Fijado; Step 2 just picked -> starts at 0°!
        let tracks_step2_start = [
            FoldTrackSpec { face_id: flaps[0], start_t: 0.0, end_t: 0.5, start_deg: 0.0, end_deg: 90.0 },
            FoldTrackSpec { face_id: flaps[1], start_t: 0.5, end_t: 1.0, start_deg: 0.0, end_deg: 0.0 },
        ];
        // In Pose Builder view (global_p = 2.0 / 100%): flap[0] stays at 90°, new flap[1] starts at exact 0°!
        let pose_after_pick2 = compute_current_face_angles(
            &graph,
            2.0,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&[flaps[0], flaps[1]]),
                fold_tracks: &tracks_step2_start,
                ..Default::default()
            },
        );
        assert!((get_deg(&pose_after_pick2, flaps[0]) - 90.0).abs() < 1e-6);
        assert!((get_deg(&pose_after_pick2, flaps[1]) - 0.0).abs() < 1e-6);

        // User folds Step 2 to 135° & fixes it, then adds Step 3 negative -180° & fixes it
        let tracks_final = [
            FoldTrackSpec { face_id: flaps[0], start_t: 0.0, end_t: 1.0 / 3.0, start_deg: 0.0, end_deg: 90.0 },
            FoldTrackSpec { face_id: flaps[1], start_t: 1.0 / 3.0, end_t: 2.0 / 3.0, start_deg: 0.0, end_deg: 135.0 },
            FoldTrackSpec { face_id: flaps[2], start_t: 2.0 / 3.0, end_t: 1.0, start_deg: 0.0, end_deg: -180.0 },
        ];
        let eval_pct = |pct: f64| {
            compute_current_face_angles(
                &graph,
                pct / 50.0, // 0..100% -> 0.0..2.0
                FoldOptions {
                    root_face_id: graph.base_face_id,
                    manual_faces: Some(&[flaps[0], flaps[1], flaps[2]]),
                    fold_tracks: &tracks_final,
                    ..Default::default()
                },
            )
        };

        // 0%: all flat
        let a0 = eval_pct(0.0);
        assert!(a0.is_empty(), "Master animation at 0% must be completely flat");

        // 33.33%: Step 1 reaches 90°, Step 2 & 3 still 0°
        let a1 = eval_pct(100.0 / 3.0);
        assert!((get_deg(&a1, flaps[0]) - 90.0).abs() < 1e-4);
        assert!((get_deg(&a1, flaps[1]) - 0.0).abs() < 1e-4);
        assert!((get_deg(&a1, flaps[2]) - 0.0).abs() < 1e-4);

        // 66.67%: Step 1 holds 90°, Step 2 reaches 135°, Step 3 still 0°
        let a2 = eval_pct(200.0 / 3.0);
        assert!((get_deg(&a2, flaps[0]) - 90.0).abs() < 1e-4);
        assert!((get_deg(&a2, flaps[1]) - 135.0).abs() < 1e-4);
        assert!((get_deg(&a2, flaps[2]) - 0.0).abs() < 1e-4);

        // 100%: Step 1=90°, Step 2=135°, Step 3=-180°, untouched flap[3]=0°
        let a3 = eval_pct(100.0);
        assert!((get_deg(&a3, flaps[0]) - 90.0).abs() < 1e-4);
        assert!((get_deg(&a3, flaps[1]) - 135.0).abs() < 1e-4);
        assert!((get_deg(&a3, flaps[2]) + 180.0).abs() < 1e-4);
        assert!((get_deg(&a3, flaps[3]) - 0.0).abs() < 1e-4);
    }

    #[test]
    fn test_crease_crushing_both_sides_and_vertical_y_flute_edge_uvs() {
        let mut doc = Document::new();
        // Base 100x80 with 1 horizontal fold hinge at y=80 and top flap 100x40
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 120.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 120.0), Vec2::new(100.0, 120.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 120.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        // Test C5 (4.5 mm) flat at 0° so we can directly inspect Z thickness and edge UVs
        let thick = 4.5;
        let mesh = build_folded_mesh(&graph, 0.0, thick, BoardMaterial::KraftKraft);

        // 1. Verify symmetrical crease crushing at the y=80 fold line:
        //    Away from hinge (y=20): Z spans full [0.0, 4.5].
        //    Right at hinge (y=80): BOTH sides pinch inward toward center z=2.25 -> Z spans [~1.62, ~2.88] (~28% thickness)!
        let mut z_at_hinge_min = f64::INFINITY;
        let mut z_at_hinge_max = f64::NEG_INFINITY;
        let mut z_away_min = f64::INFINITY;
        let mut z_away_max = f64::NEG_INFINITY;
        for tri in &mesh.tris {
            for p in [tri.a, tri.b, tri.c] {
                if (p.y - 80.0).abs() < 0.05 {
                    z_at_hinge_min = z_at_hinge_min.min(p.z);
                    z_at_hinge_max = z_at_hinge_max.max(p.z);
                } else if p.y < 30.0 {
                    z_away_min = z_away_min.min(p.z);
                    z_away_max = z_away_max.max(p.z);
                }
            }
        }
        assert!(z_away_min.abs() < 1e-4 && (z_away_max - thick).abs() < 1e-4, "Full C5 thickness away from hinge");
        let hinge_thickness = z_at_hinge_max - z_at_hinge_min;
        assert!(
            hinge_thickness < thick * 0.35 && z_at_hinge_min > 1.0 && z_at_hinge_max < thick - 1.0,
            "Fold crease must be symmetrically crushed from BOTH sides (~28% thickness), got [{z_at_hinge_min:.2}, {z_at_hinge_max:.2}]"
        );

        // 2. Verify vertical Y-axis flute edge UVs:
        //    - Horizontal edge at y=0 (x: 0..100) has large ΔU (corrugated waves visible!)
        //    - Vertical edge at x=0 (y: 0..80) has ΔU == 0 (smooth liner parallel to Y flute!)
        let mut horiz_u_min = f32::INFINITY;
        let mut horiz_u_max = f32::NEG_INFINITY;
        let mut vert_max_du = 0.0_f32;
        for tri in &mesh.tris {
            if !tri.is_edge {
                continue;
            }
            let du = (tri.uv_a[0] - tri.uv_b[0])
                .abs()
                .max((tri.uv_b[0] - tri.uv_c[0]).abs())
                .max((tri.uv_c[0] - tri.uv_a[0]).abs());
            if tri.a.y.abs() < 0.1 && tri.b.y.abs() < 0.1 && tri.c.y.abs() < 0.1 {
                for u in [tri.uv_a[0], tri.uv_b[0], tri.uv_c[0]] {
                    horiz_u_min = horiz_u_min.min(u);
                    horiz_u_max = horiz_u_max.max(u);
                }
            }
            if tri.a.x.abs() < 0.1 && tri.b.x.abs() < 0.1 && tri.c.x.abs() < 0.1 {
                vert_max_du = vert_max_du.max(du);
            }
        }
        let horiz_span_u = horiz_u_max - horiz_u_min;
        assert!(horiz_span_u > 1.5, "Horizontal edge must show multiple corrugated flute waves, got ΔU={horiz_span_u}");
        assert!(vert_max_du < 1e-4, "Vertical edge along Y flute axis must have constant U (no fake waves), got ΔU={vert_max_du}");

        // 3. Verify outward normals on all cut edges so backface culling NEVER hides cardboard thickness!
        let mut checked_edges = 0usize;
        for tri in &mesh.tris {
            if !tri.is_edge {
                continue;
            }
            if tri.a.y.abs() < 0.1 && tri.b.y.abs() < 0.1 && tri.c.y.abs() < 0.1 {
                assert!(tri.normal.y < -0.9, "Bottom edge y=0 must point outward (-Y), got {:?}", tri.normal);
                checked_edges += 1;
            } else if (tri.a.y - 120.0).abs() < 0.1 && (tri.b.y - 120.0).abs() < 0.1 && (tri.c.y - 120.0).abs() < 0.1 {
                assert!(tri.normal.y > 0.9, "Top edge y=120 must point outward (+Y), got {:?}", tri.normal);
                checked_edges += 1;
            } else if tri.a.x.abs() < 0.1 && tri.b.x.abs() < 0.1 && tri.c.x.abs() < 0.1 {
                assert!(tri.normal.x < -0.9, "Left edge x=0 must point outward (-X), got {:?}", tri.normal);
                checked_edges += 1;
            } else if (tri.a.x - 100.0).abs() < 0.1 && (tri.b.x - 100.0).abs() < 0.1 && (tri.c.x - 100.0).abs() < 0.1 {
                assert!(tri.normal.x > 0.9, "Right edge x=100 must point outward (+X), got {:?}", tri.normal);
                checked_edges += 1;
            }
        }
        assert!(checked_edges >= 8, "Expected outward edge triangles on all 4 sides, got {checked_edges}");
    }

    #[test]
    fn test_changing_apoyo_preserves_folded_box_and_animation_angles() {
        let mut doc = Document::new();
        // Base 100x80 with 4 fold hinges + 4 flaps of 30mm
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let base_id = graph.base_face_id.unwrap();
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| f.id != base_id)
            .map(|f| f.id)
            .collect();
        assert_eq!(flaps.len(), 4);

        // User builds a 3-step custom animation (90°, 135°, -90°) while Apoyo is the default base
        let tracks = [
            FoldTrackSpec { face_id: flaps[0], start_t: 0.0, end_t: 1.0 / 3.0, start_deg: 0.0, end_deg: 90.0 },
            FoldTrackSpec { face_id: flaps[1], start_t: 1.0 / 3.0, end_t: 2.0 / 3.0, start_deg: 0.0, end_deg: 135.0 },
            FoldTrackSpec { face_id: flaps[2], start_t: 2.0 / 3.0, end_t: 1.0, start_deg: 0.0, end_deg: -90.0 },
        ];
        let manual = [flaps[0], flaps[1], flaps[2]];

        // Helper: average interior face normal for a given face_id
        let face_normal = |m: &FoldedMesh3D, fid: usize| -> Vec3 {
            let mut sum = Vec3::ZERO;
            for t in &m.tris {
                if t.face_id == fid && !t.is_edge && !t.is_exterior {
                    sum = sum + t.normal;
                }
            }
            sum.normalized()
        };

        // Check BOTH mid-animation (50%) and final folded pose (100%)
        for prog in [1.0_f64, 2.0_f64] {
            let mesh_orig = build_folded_mesh_with_options(
                &graph,
                prog,
                3.0,
                BoardMaterial::KraftKraft,
                FoldOptions {
                    root_face_id: Some(base_id),
                    manual_faces: Some(&manual),
                    fold_tracks: &tracks,
                    ..Default::default()
                },
            );
            // Now switch Apoyo onto `flaps[0]` (an ALREADY folded wall!)
            let mesh_regrounded = build_folded_mesh_with_options(
                &graph,
                prog,
                3.0,
                BoardMaterial::KraftKraft,
                FoldOptions {
                    root_face_id: Some(flaps[0]),
                    manual_faces: Some(&manual),
                    fold_tracks: &tracks,
                    ..Default::default()
                },
            );

            // 1. New Apoyo face `flaps[0]` MUST rest 100% flat on Z = 0.0..3.0
            let f0_z_min = mesh_regrounded
                .tris
                .iter()
                .filter(|t| t.face_id == flaps[0])
                .flat_map(|t| [t.a.z, t.b.z, t.c.z])
                .fold(f64::INFINITY, f64::min);
            let f0_z_max = mesh_regrounded
                .tris
                .iter()
                .filter(|t| t.face_id == flaps[0])
                .flat_map(|t| [t.a.z, t.b.z, t.c.z])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(f0_z_min.abs() < 1e-5, "New Apoyo face bottom must sit on Z=0, got {f0_z_min}");
            assert!((f0_z_max - 3.0).abs() < 1e-5, "New Apoyo face top must sit on Z=3.0, got {f0_z_max}");

            // 2. EVERY pairwise dihedral angle between ALL faces MUST stay 100% invariant!
            for i in 0..graph.faces.len() {
                for j in (i + 1)..graph.faces.len() {
                    let dot_orig = face_normal(&mesh_orig, i).dot(face_normal(&mesh_orig, j));
                    let dot_new = face_normal(&mesh_regrounded, i).dot(face_normal(&mesh_regrounded, j));
                    assert!(
                        (dot_orig - dot_new).abs() < 1e-4,
                        "Switching Apoyo broke dihedral angle between faces {i} & {j} at prog={prog}: orig={dot_orig:.5} vs new={dot_new:.5}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_export_animated_glb_with_textures_rig_and_final_pose() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| Some(f.id) != graph.base_face_id)
            .map(|f| f.id)
            .collect();

        // Dummy 4x4 red RGBA exterior artwork
        let art_rgba = vec![220u8, 40, 40, 255].repeat(16);
        let glb = export_animated_glb(
            &graph,
            3.0,
            BoardMaterial::WhiteKraft,
            FoldOptions {
                root_face_id: Some(flaps[0]), // Custom Apoyo on side flap!
                artwork: Some(ArtworkTransform {
                    center: Vec2::new(50.0, 40.0),
                    width_mm: 160.0,
                    height_mm: 140.0,
                    rotation_deg: 0.0,
                    flip_x: false,
                    flip_y: false,
                }),
                ..Default::default()
            },
            1.0,
            Some(GlbArtworkInput {
                width: 4,
                height: 4,
                rgba: &art_rgba,
                multiply: false,
            }),
        );

        assert_eq!(&glb[0..4], b"glTF");
        let total_len = u32::from_le_bytes([glb[8], glb[9], glb[10], glb[11]]) as usize;
        assert_eq!(total_len, glb.len());
        let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        let json_val: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();

        // Verify 1 SkinnedMesh, 1 Skin, 3 Materials, 2 embedded Textures (corrugado + exterior), 2 Animation Clips
        assert_eq!(json_val["meshes"].as_array().unwrap().len(), 1);
        assert_eq!(json_val["meshes"][0]["primitives"].as_array().unwrap().len(), 3);
        assert_eq!(json_val["skins"].as_array().unwrap().len(), 1);
        assert_eq!(json_val["skins"][0]["joints"].as_array().unwrap().len(), 1 + graph.faces.len());
        assert_eq!(json_val["materials"].as_array().unwrap().len(), 3);
        assert_eq!(json_val["materials"][0]["name"], "Carton_Cara_Exterior");
        assert_eq!(json_val["materials"][1]["name"], "Carton_Cara_Interior");
        assert_eq!(json_val["materials"][2]["name"], "Canto_Corrugado");
        assert_eq!(json_val["images"].as_array().unwrap().len(), 2);
        assert_eq!(json_val["textures"].as_array().unwrap().len(), 2);
        let anims = json_val["animations"].as_array().unwrap();
        assert_eq!(anims.len(), 2);
        assert_eq!(anims[0]["name"], "01_Plegado_Caja_Por_Fases");
        assert_eq!(anims[1]["name"], "02_Ciclo_Plegado_Y_Desplegado");

        // Verify default pose of panel nodes is folded (non-identity rotation for folded flaps)
        let flap_node = &json_val["nodes"][2 + flaps[0]];
        let q = flap_node["rotation"].as_array().unwrap();
        let qw = q[3].as_f64().unwrap();
        assert!((qw - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3, "Default node pose must be final 90° fold (qw≈0.707), got {qw}");
    }

    #[test]
    fn test_hinge_3d_axis_pivot_on_crease_not_area_and_apoyo_rerooting() {
        let mut doc = Document::new();
        // 3-panel chain: Base (y: 0..80) --H01(y=80)-- Wall (y: 80..130) --H12(y=130)-- Lid (y: 130..170)
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);

        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 130.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 130.0), Vec2::new(100.0, 130.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 130.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        doc.add_segment(Vec2::new(0.0, 130.0), Vec2::new(0.0, 170.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 170.0), Vec2::new(100.0, 170.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 170.0), Vec2::new(100.0, 130.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, Some(Vec2::new(50.0, 40.0)));
        let base_id = graph.face_at_point(Vec2::new(50.0, 40.0)).unwrap();
        let wall_id = graph.face_at_point(Vec2::new(50.0, 105.0)).unwrap();
        let lid_id = graph.face_at_point(Vec2::new(50.0, 150.0)).unwrap();

        let kf_wall = [
            FoldKeyframe { t: 0.0, angle_deg: 0.0 },
            FoldKeyframe { t: 1.0, angle_deg: 90.0 },
        ];
        let kf_lid = [
            FoldKeyframe { t: 0.0, angle_deg: 0.0 },
            FoldKeyframe { t: 1.0, angle_deg: 45.0 },
        ];
        let kf_tracks = [
            FoldKeyframeTrack { face_id: wall_id, keyframes: &kf_wall },
            FoldKeyframeTrack { face_id: lid_id, keyframes: &kf_lid },
        ];

        let thick = 3.0;
        let half_t = thick * 0.5;
        let mesh = build_folded_mesh_with_options(
            &graph,
            2.0, // t_norm = 1.0 -> Wall=90°, Lid=45°
            thick,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: Some(base_id),
                keyframe_tracks: &kf_tracks,
                ..Default::default()
            },
        );
        assert_eq!(mesh.hinges_3d.len(), 2);

        // 1. Wall hinge gizmo MUST sit on the y=80 crease axis (x=50, y=80, z=1.5), NOT on Wall's centroid (y=105)!
        let h_wall = mesh.hinges_3d.iter().find(|h| h.child_face_id == wall_id).unwrap();
        assert!((h_wall.pivot_3d.x - 50.0).abs() < 1e-4);
        assert!((h_wall.pivot_3d.y - 80.0).abs() < 1e-4, "Gizmo pivot must be on crease y=80, got {}", h_wall.pivot_3d.y);
        assert!((h_wall.pivot_3d.z - half_t).abs() < 1e-4);
        assert!((h_wall.current_angle_deg - 90.0).abs() < 1e-4);

        // 2. Lid hinge gizmo MUST move up in 3D with Wall (90°) to z = 50.0 + half_t along y = 80!
        let h_lid = mesh.hinges_3d.iter().find(|h| h.child_face_id == lid_id).unwrap();
        assert!((h_lid.pivot_3d.x - 50.0).abs() < 1e-4);
        assert!((h_lid.pivot_3d.y - 80.0).abs() < 1e-3);
        assert!((h_lid.pivot_3d.z - (50.0 + half_t)).abs() < 1e-3);
        assert!((h_lid.current_angle_deg - 45.0).abs() < 1e-4);

        // 3. Verify Rodrigues right-hand rotation of `ref_zero_dir_3d` around `axis_3d` matches `child_dir_3d`!
        for h in &mesh.hinges_3d {
            assert!(h.axis_3d.dot(h.ref_zero_dir_3d).abs() < 1e-6);
            assert!(h.axis_3d.dot(h.child_dir_3d).abs() < 1e-6);
            let rot = Transform3D::rotation_around_axis(
                Vec3::ZERO,
                h.axis_3d,
                h.current_angle_deg.to_radians(),
            );
            let expected_child = rot.transform_dir(h.ref_zero_dir_3d);
            assert!(
                (expected_child - h.child_dir_3d).len() < 1e-5,
                "Gizmo ring handle direction must match folded panel plane exactly"
            );
        }

        // 4. Re-root Apoyo onto `lid_id`: clicking `wall_id` now targets Hinge H12 (parent=lid, child=wall, canonical=lid)!
        let mesh_lid_apoyo = build_folded_mesh_with_options(
            &graph,
            2.0,
            thick,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: Some(lid_id),
                keyframe_tracks: &kf_tracks,
                ..Default::default()
            },
        );
        let h_from_lid = mesh_lid_apoyo
            .hinges_3d
            .iter()
            .find(|h| h.child_face_id == wall_id)
            .unwrap();
        assert_eq!(h_from_lid.parent_face_id, lid_id);
        assert_eq!(h_from_lid.canonical_face_id, lid_id);
        assert!((h_from_lid.pivot_3d.z - half_t).abs() < 1e-4, "Grounded Lid's hinge must sit at Z=half_t");
        assert!((h_from_lid.current_angle_deg - 45.0).abs() < 1e-4);
    }

    #[test]
    fn test_overlapping_multi_keyframes_one_fold_starts_before_previous_finishes() {
        let mut doc = Document::new();
        // Base 100x80 with 4 flaps
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let flaps: Vec<usize> = graph
            .faces
            .iter()
            .filter(|f| Some(f.id) != graph.base_face_id)
            .map(|f| f.id)
            .collect();

        // Overlapping keyframes:
        // - Flap 0: F0 (0°) -> F60 (90°)
        // - Flap 1: F20 (0°) -> F80 (-120°) [STARTS at F20 while Flap 0 is only at 30°!]
        // - Flap 2: 3-keyframe curve F10 (0°) -> F50 (110°) -> F90 (90°)
        let kfs_0 = [
            FoldKeyframe { t: 0.00, angle_deg: 0.0 },
            FoldKeyframe { t: 0.60, angle_deg: 90.0 },
        ];
        let kfs_1 = [
            FoldKeyframe { t: 0.20, angle_deg: 0.0 },
            FoldKeyframe { t: 0.80, angle_deg: -120.0 },
        ];
        let kfs_2 = [
            FoldKeyframe { t: 0.10, angle_deg: 0.0 },
            FoldKeyframe { t: 0.50, angle_deg: 110.0 },
            FoldKeyframe { t: 0.90, angle_deg: 90.0 },
        ];
        let tracks = [
            FoldKeyframeTrack { face_id: flaps[0], keyframes: &kfs_0 },
            FoldKeyframeTrack { face_id: flaps[1], keyframes: &kfs_1 },
            FoldKeyframeTrack { face_id: flaps[2], keyframes: &kfs_2 },
        ];
        let allowed = [flaps[0], flaps[1], flaps[2]];

        let eval_at_t = |t_norm: f64| -> Vec<(usize, f64)> {
            compute_current_face_angles(
                &graph,
                t_norm * 2.0,
                FoldOptions {
                    root_face_id: graph.base_face_id,
                    manual_faces: Some(&allowed),
                    keyframe_tracks: &tracks,
                    ..Default::default()
                },
            )
        };
        let get_deg = |v: &[(usize, f64)], id: usize| -> f64 {
            v.iter().find(|&&(i, _)| i == id).map(|&(_, r)| r.to_degrees()).unwrap_or(0.0)
        };

        // At t = 0.20 (F20): Flap 0 is at 30°, Flap 1 is at 0° (about to start!), Flap 2 is at 27.5°
        let a20 = eval_at_t(0.20);
        assert!((get_deg(&a20, flaps[0]) - 30.0).abs() < 1e-4);
        assert!((get_deg(&a20, flaps[1]) - 0.0).abs() < 1e-4);
        assert!((get_deg(&a20, flaps[2]) - 27.5).abs() < 1e-4);

        // At t = 0.50 (F50): ALL THREE folds are simultaneously active / mid-motion!
        // Flap 0 = 75°, Flap 1 = -60°, Flap 2 = peak 110°!
        let a50 = eval_at_t(0.50);
        assert!((get_deg(&a50, flaps[0]) - 75.0).abs() < 1e-4);
        assert!((get_deg(&a50, flaps[1]) + 60.0).abs() < 1e-4);
        assert!((get_deg(&a50, flaps[2]) - 110.0).abs() < 1e-4);
        assert!((get_deg(&a50, flaps[3]) - 0.0).abs() < 1e-4, "Unselected flap 3 must stay flat at 0°");

        // At t = 0.95 (F95): Flap 0 = 90°, Flap 1 = -120°, Flap 2 settled back to 90°!
        let a95 = eval_at_t(0.95);
        assert!((get_deg(&a95, flaps[0]) - 90.0).abs() < 1e-4);
        assert!((get_deg(&a95, flaps[1]) + 120.0).abs() < 1e-4);
        assert!((get_deg(&a95, flaps[2]) - 90.0).abs() < 1e-4);

        // Verify GLB export succeeds with overlapping multi-keyframe tracks
        let glb = export_animated_glb(
            &graph,
            3.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                manual_faces: Some(&allowed),
                keyframe_tracks: &tracks,
                ..Default::default()
            },
            2.0,
            None,
        );
        assert_eq!(&glb[0..4], b"glTF");
        assert!(glb.len() > 1000);
    }

    #[test]
    fn test_custom_apoyo_and_manual_base_pick_with_zero_keyframe_has_no_phantom_fold() {
        let mut doc = Document::new();
        // Base (y: 0..80) + Wall (y: 80..130)
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 130.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 130.0), Vec2::new(100.0, 130.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 130.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, Some(Vec2::new(50.0, 40.0)));
        let base_id = graph.face_at_point(Vec2::new(50.0, 40.0)).unwrap();
        let wall_id = graph.face_at_point(Vec2::new(50.0, 105.0)).unwrap();

        // User set Apoyo = wall_id, then picked BASE in Doblado manual without rotating it (0° keyframe on hinge -> canonical wall_id)
        let kf_zero = [FoldKeyframe { t: 0.0, angle_deg: 0.0 }];
        let kf_tracks = [FoldKeyframeTrack { face_id: wall_id, keyframes: &kf_zero }];
        let manual = [base_id, wall_id];

        for prog in [0.0_f64, 0.70, 1.0, 2.0] {
            let angles = compute_current_face_angles(
                &graph,
                prog,
                FoldOptions {
                    root_face_id: Some(wall_id),
                    fold_order: &[base_id],
                    manual_faces: Some(&manual),
                    keyframe_tracks: &kf_tracks,
                    ..Default::default()
                },
            );
            assert!(
                angles.is_empty(),
                "With 0° keyframe on BASE while Apoyo=wall, NO phantom fold may occur at prog={prog}, got {angles:?}"
            );
        }
    }

    #[test]
    fn test_frozen_pose_export_still_animates_glb() {
        let mut doc = Document::new();
        // Base 100x80 + 1 wall 100x50
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 130.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 130.0), Vec2::new(100.0, 130.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 130.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, Some(Vec2::new(50.0, 40.0)));
        let wall_id = graph.face_at_point(Vec2::new(50.0, 105.0)).unwrap();

        // Simulate frozen static pose: single keyframe at 90° + frozen base_angles_rad
        let kf_static = [FoldKeyframe { t: 0.0, angle_deg: 90.0 }];
        let kf_tracks = [FoldKeyframeTrack { face_id: wall_id, keyframes: &kf_static }];
        let frozen_base = [(wall_id, std::f64::consts::FRAC_PI_2)];
        let glb = export_animated_glb(
            &graph,
            3.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                root_face_id: graph.base_face_id,
                base_angles_rad: &frozen_base,
                keyframe_tracks: &kf_tracks,
                ..Default::default()
            },
            2.0,
            None,
        );
        // Parse GLB JSON + BIN and verify the Panel rotation channel actually animates (first != middle)!
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let bin_start = 20 + json_len + 8;
        let bin = &glb[bin_start..];
        let anims = json["animations"].as_array().unwrap();
        assert_eq!(anims.len(), 2);
        let clip0 = &anims[0];
        let mut found_moving_panel = false;
        for ch in clip0["channels"].as_array().unwrap() {
            if ch["target"]["path"] == "rotation" && ch["target"]["node"].as_u64().unwrap() >= 2 {
                let s_idx = ch["sampler"].as_u64().unwrap() as usize;
                let acc_idx = clip0["samplers"][s_idx]["output"].as_u64().unwrap() as usize;
                let acc = &json["accessors"][acc_idx];
                let bv = &json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
                let off = bv["byteOffset"].as_u64().unwrap() as usize;
                let count = acc["count"].as_u64().unwrap() as usize;
                let read_q = |idx: usize| -> [f32; 4] {
                    let p = off + idx * 16;
                    [
                        f32::from_le_bytes(bin[p..p + 4].try_into().unwrap()),
                        f32::from_le_bytes(bin[p + 4..p + 8].try_into().unwrap()),
                        f32::from_le_bytes(bin[p + 8..p + 12].try_into().unwrap()),
                        f32::from_le_bytes(bin[p + 12..p + 16].try_into().unwrap()),
                    ]
                };
                let q_start = read_q(0);
                let q_end = read_q(count - 1);
                let diff: f32 = (0..4).map(|k| (q_start[k] - q_end[k]).abs()).sum();
                if diff > 0.2 {
                    found_moving_panel = true;
                }
            }
        }
        assert!(
            found_moving_panel,
            "Frozen static pose must still synthesize a real 0°->90° animation in exported GLB!"
        );
    }

    #[test]
    fn numbered_steps_fold_shared_numbers_simultaneously_and_keep_unnumbered_flat() {
        let doc = crate::templates::generate_tray(&crate::templates::TrayParams::default());
        let mut graph = PlanarGraph::default();
        graph.ensure_updated_with_auto_base(&doc, None, true);
        let base_id = graph.base_face_id.expect("tray must have a base face");
        let flaps: Vec<usize> = (0..graph.faces.len()).filter(|&f| f != base_id).collect();
        assert!(flaps.len() >= 4, "tray must have at least 4 foldable flaps");

        // Assign step 1 to flaps[0] & flaps[1] (simultaneous!), step 3 to flaps[2] (skipping 2),
        // and leave flaps[3] completely unnumbered.
        let numbered = [(flaps[0], 1), (flaps[1], 1), (flaps[2], 3)];
        let deg_of = |prog: f64, fid: usize| -> f64 {
            let angles = compute_current_face_angles(
                &graph,
                prog,
                FoldOptions {
                    root_face_id: Some(base_id),
                    numbered_steps: &numbered,
                    ..Default::default()
                },
            );
            angles
                .iter()
                .find(|&&(f, _)| f == fid)
                .map(|&(_, r)| r.to_degrees())
                .unwrap_or(0.0)
        };

        // At 0.25 (halfway through stage 1 of 2): flaps[0] and flaps[1] fold together to 45°
        assert!((deg_of(0.25, flaps[0]) - 45.0).abs() < 1e-3);
        assert!((deg_of(0.25, flaps[1]) - 45.0).abs() < 1e-3);
        assert!(deg_of(0.25, flaps[2]).abs() < 1e-3);
        assert!(deg_of(0.25, flaps[3]).abs() < 1e-3);

        // At 0.50 (end of stage 1): flaps[0] & flaps[1] at 90°, flaps[2] & flaps[3] still at 0°
        assert!((deg_of(0.50, flaps[0]) - 90.0).abs() < 1e-3);
        assert!((deg_of(0.50, flaps[1]) - 90.0).abs() < 1e-3);
        assert!(deg_of(0.50, flaps[2]).abs() < 1e-3);
        assert!(deg_of(0.50, flaps[3]).abs() < 1e-3);

        // At 0.75 (halfway through stage 2): flaps[2] at 45°, unnumbered flaps[3] still flat
        assert!((deg_of(0.75, flaps[2]) - 45.0).abs() < 1e-3);
        assert!(deg_of(0.75, flaps[3]).abs() < 1e-3);

        // At 1.00 (end): flaps[0..=2] at 90°, unnumbered flaps[3] and base stay at 0°
        assert!((deg_of(1.00, flaps[0]) - 90.0).abs() < 1e-3);
        assert!((deg_of(1.00, flaps[1]) - 90.0).abs() < 1e-3);
        assert!((deg_of(1.00, flaps[2]) - 90.0).abs() < 1e-3);
        assert!(deg_of(1.00, flaps[3]).abs() < 1e-3);
        assert!(deg_of(1.00, base_id).abs() < 1e-3);
    }

    #[test]
    fn interior_and_crease_straddling_holes_have_no_cardboard_in_3d() {
        // 1. Strictly interior window hole inside a hinged tray's BASE
        let mut doc = crate::templates::generate_tray(&crate::templates::TrayParams::default());
        let g0 = crate::planar::build_planar_graph(&doc, None);
        let base_c = g0.faces[g0.base_face_id.unwrap()].centroid;
        // Cut a 40x40 mm square window strictly inside BASE
        let hw = 20.0;
        let pts = [
            Vec2::new(base_c.x - hw, base_c.y - hw),
            Vec2::new(base_c.x + hw, base_c.y - hw),
            Vec2::new(base_c.x + hw, base_c.y + hw),
            Vec2::new(base_c.x - hw, base_c.y + hw),
        ];
        for i in 0..4 {
            doc.add_segment(pts[i], pts[(i + 1) % 4], crate::model::StrokeKind::Cut, None, None);
        }
        let g = crate::planar::build_planar_graph(&doc, Some(Vec2::new(base_c.x - 45.0, base_c.y)));
        let base_face = &g.faces[g.base_face_id.unwrap()];
        assert_eq!(base_face.holes.len(), 1, "BASE must record the interior window as a hole");
        assert!(g.faces.iter().any(|f| f.is_hole), "Window face must be flagged is_hole=true");
        assert!(g.face_at_point(base_c).is_none(), "Point inside hole must not hit cardboard");

        let mesh = build_folded_mesh_with_options(
            &g,
            0.0,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions::default(),
        );
        // Verify triangulated area equals BASE area minus the 40x40 = 1600 mm² hole!
        let (verts_h, tris_h) = triangulate_ccw_with_holes(&base_face.polygon, &base_face.holes);
        let tri_area: f64 = tris_h
            .iter()
            .map(|&[i0, i1, i2]| 0.5 * tri_cross_2d(verts_h[i0], verts_h[i1], verts_h[i2]).abs())
            .sum();
        assert!(
            (tri_area - (base_face.area_mm2 - 1600.0)).abs() < 1.0,
            "Triangulated area with hole must equal BASE - 1600 mm² ({}), got {tri_area:.2}",
            base_face.area_mm2 - 1600.0
        );

        // No non-degenerate top/bottom cardboard triangle may cover the hole center!
        let bad_tri = mesh.tris.iter().find(|t| {
            if t.is_edge {
                return false;
            }
            let a = Vec2::new(t.a.x, t.a.y);
            let b = Vec2::new(t.b.x, t.b.y);
            let c = Vec2::new(t.c.x, t.c.y);
            tri_cross_2d(a, b, c).abs() > 1e-4 && pt_in_tri_2d(base_c, a, b, c)
        });
        assert!(
            bad_tri.is_none(),
            "3D mesh must NOT place any cardboard triangles across an interior cutout hole! bad_tri={bad_tri:?}"
        );

        // 2. Boundary-touching / crease-straddling locking slot (like A4/A5 in #150010)
        let mut slot_doc = crate::model::Document::new();
        // Two 100x100 panels joined by a vertical Fold at x=100, with a 6x20 Cut slot straddling x=100 at y=40..60
        slot_doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(200.0, 0.0), Vec2::new(200.0, 100.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(200.0, 100.0), Vec2::new(0.0, 100.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(0.0, 100.0), Vec2::new(0.0, 0.0), crate::model::StrokeKind::Cut, None, None);
        // Crease split around the slot y=40..60
        slot_doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 40.0), crate::model::StrokeKind::Fold, None, None);
        slot_doc.add_segment(Vec2::new(100.0, 60.0), Vec2::new(100.0, 100.0), crate::model::StrokeKind::Fold, None, None);
        // Cut-only slot straddling x=100 (x=97..103, y=40..60)
        slot_doc.add_segment(Vec2::new(97.0, 40.0), Vec2::new(103.0, 40.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(103.0, 40.0), Vec2::new(103.0, 60.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(103.0, 60.0), Vec2::new(97.0, 60.0), crate::model::StrokeKind::Cut, None, None);
        slot_doc.add_segment(Vec2::new(97.0, 60.0), Vec2::new(97.0, 40.0), crate::model::StrokeKind::Cut, None, None);

        let gs = crate::planar::build_planar_graph(&slot_doc, None);
        assert_eq!(gs.solid_face_count(), 2, "Only the 2 panels are solid; the slot must be a hole");
        let slot_center = Vec2::new(100.0, 50.0);
        assert!(gs.face_at_point(slot_center).is_none(), "Crease-straddling slot must not be a solid face");

        let slot_mesh = build_folded_mesh_with_options(
            &gs,
            0.0,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions::default(),
        );
        let hits_slot = slot_mesh.tris.iter().any(|t| {
            if t.is_edge {
                return false;
            }
            let a = Vec2::new(t.a.x, t.a.y);
            let b = Vec2::new(t.b.x, t.b.y);
            let c = Vec2::new(t.c.x, t.c.y);
            tri_cross_2d(a, b, c).abs() > 1e-4 && pt_in_tri_2d(slot_center, a, b, c)
        });
        assert!(
            !hits_slot,
            "3D mesh must NOT render cardboard inside a crease-straddling locking slot!"
        );

        // 3. Crease-TANGENT locking slots (exact #150010 A4/A5 geometry from Photos 1 & 2!):
        //    A single continuous RED Fold line runs along x=100 from y=0..200,
        //    and two BLUE Cut slots (x=100..106, y=30..70 and y=130..170) sit tangent ON x=100!
        let mut tang_doc = crate::model::Document::new();
        tang_doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(300.0, 0.0), crate::model::StrokeKind::Cut, None, None);
        tang_doc.add_segment(Vec2::new(300.0, 0.0), Vec2::new(300.0, 200.0), crate::model::StrokeKind::Cut, None, None);
        tang_doc.add_segment(Vec2::new(300.0, 200.0), Vec2::new(0.0, 200.0), crate::model::StrokeKind::Cut, None, None);
        tang_doc.add_segment(Vec2::new(0.0, 200.0), Vec2::new(0.0, 0.0), crate::model::StrokeKind::Cut, None, None);
        // Continuous RED fold line right along x=100 (overlapping the left edge of both slots!)
        tang_doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 200.0), crate::model::StrokeKind::Fold, None, None);
        for (sy0, sy1) in [(30.0, 70.0), (130.0, 170.0)] {
            tang_doc.add_segment(Vec2::new(100.0, sy0), Vec2::new(106.0, sy0), crate::model::StrokeKind::Cut, None, None);
            tang_doc.add_segment(Vec2::new(106.0, sy0), Vec2::new(106.0, sy1), crate::model::StrokeKind::Cut, None, None);
            tang_doc.add_segment(Vec2::new(106.0, sy1), Vec2::new(100.0, sy1), crate::model::StrokeKind::Cut, None, None);
            tang_doc.add_segment(Vec2::new(100.0, sy1), Vec2::new(100.0, sy0), crate::model::StrokeKind::Cut, None, None);
        }
        let gt = crate::planar::build_planar_graph(&tang_doc, None);
        assert_eq!(
            gt.solid_face_count(),
            2,
            "Crease-tangent slots A4/A5 must be detected as holes (only 2 solid panels)"
        );
        assert!(
            gt.hinges.iter().all(|h| !gt.faces[h.face_a].is_hole && !gt.faces[h.face_b].is_hole),
            "No FoldHinge may remain attached to a hole face"
        );
        let tang_mesh = build_folded_mesh_with_options(
            &gt,
            0.0,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions::default(),
        );
        let tang_pivot_x = tang_mesh
            .root_face_id
            .and_then(|rid| gt.faces.get(rid))
            .map(|f| f.centroid.x)
            .unwrap_or(0.0);
        for hole_c in [Vec2::new(103.0, 50.0), Vec2::new(103.0, 150.0)] {
            assert!(gt.face_at_point(hole_c).is_none());
            let hole_3d = Vec2::new(2.0 * tang_pivot_x - hole_c.x, hole_c.y);
            let hits = tang_mesh.tris.iter().any(|t| {
                if t.is_edge {
                    return false;
                }
                let a = Vec2::new(t.a.x, t.a.y);
                let b = Vec2::new(t.b.x, t.b.y);
                let c = Vec2::new(t.c.x, t.c.y);
                tri_cross_2d(a, b, c).abs() > 1e-4 && pt_in_tri_2d(hole_3d, a, b, c)
            });
            assert!(
                !hits,
                "3D mesh must NOT render cardboard inside crease-tangent hole at {hole_c:?}!"
            );
        }
    }

    #[test]
    fn coherent_auto_fold_stages_respect_packaging_physics_across_box_types() {
        // 1. B1 American box (asymmetric L=300, W=200): body walls -> minor short flaps -> major wide flaps
        let b1_doc = crate::templates::generate_b1_box(&crate::templates::B1Params {
            length_mm: 300.0,
            width_mm: 200.0,
            height_mm: 150.0,
            ..Default::default()
        });
        let b1_g = crate::planar::build_planar_graph(&b1_doc, None);
        let b1_steps = plan_coherent_auto_fold_steps(&b1_g, b1_g.base_face_id);
        let b1_max_stage = b1_steps.iter().map(|&(_, s)| s).max().unwrap_or(0);
        assert!(
            b1_max_stage >= 3,
            "B1 must fold coherently in >= 3 sequential stages (body -> minor flaps -> major flaps), got {b1_max_stage}"
        );
        // Verify narrow end flaps fold STRICTLY before wide end flaps
        let b1_base = b1_g.base_face_id.unwrap();
        let b1_by = b1_g.faces[b1_base].centroid.y;
        let b1_stage_of = |fid: usize| b1_steps.iter().find(|&&(f, _)| f == fid).map(|&(_, s)| s);
        let mut minor_stages = Vec::new();
        let mut major_stages = Vec::new();
        for f in &b1_g.faces {
            if f.is_hole || f.id == b1_base {
                continue;
            }
            if (f.centroid.y - b1_by).abs() > 40.0 {
                let fw = f.bbox_max.x - f.bbox_min.x;
                if let Some(st) = b1_stage_of(f.id) {
                    if fw < 240.0 {
                        minor_stages.push(st);
                    } else {
                        major_stages.push(st);
                    }
                }
            }
        }
        assert!(!minor_stages.is_empty() && !major_stages.is_empty());
        assert!(
            minor_stages.iter().copied().max().unwrap() < major_stages.iter().copied().min().unwrap(),
            "B1 minor dust flaps ({minor_stages:?}) must fold strictly BEFORE major outer flaps ({major_stages:?})"
        );

        // 2. Tuck Box (Estuche): body -> dust flaps -> main lids -> tuck tongues
        let tuck_doc = crate::templates::generate_tuck_box(&crate::templates::TuckBoxParams::default());
        let tuck_g = crate::planar::build_planar_graph(&tuck_doc, None);
        let tuck_steps = plan_coherent_auto_fold_steps(&tuck_g, tuck_g.base_face_id);
        let tuck_max_stage = tuck_steps.iter().map(|&(_, s)| s).max().unwrap_or(0);
        assert!(
            tuck_max_stage >= 4,
            "Tuck box must fold in >= 4 stages (body -> dust flaps -> lids -> tuck tongues), got {tuck_max_stage}"
        );

        // 3. Tray with corner flaps: primary walls -> corner flaps -> secondary walls
        let tray_doc = crate::templates::generate_tray(&crate::templates::TrayParams::default());
        let tray_g = crate::planar::build_planar_graph(&tray_doc, None);
        let tray_steps = plan_coherent_auto_fold_steps(&tray_g, tray_g.base_face_id);
        let tray_max_stage = tray_steps.iter().map(|&(_, s)| s).max().unwrap_or(0);
        assert!(
            tray_max_stage >= 3,
            "Tray with corner flaps must fold in >= 3 stages (primary walls -> corner flaps -> side walls), got {tray_max_stage}"
        );

        // 4. Mailer / FEFCO 0427 (like #150010):
        // BASE (300x200) + Front wall + 2 corner flaps + Back wall + 2 corner flaps
        // + Left/Right outer wall -> narrow top rail -> inner locking wall
        // + Top lid (on Back wall) -> 2 side dust wings + Front tuck -> 2 tuck tabs
        let mut mdoc = crate::model::Document::new();
        let mut rect = |x0: f64, y0: f64, x1: f64, y1: f64, b: crate::model::StrokeKind, t: crate::model::StrokeKind, l: crate::model::StrokeKind, r: crate::model::StrokeKind| {
            mdoc.add_segment(Vec2::new(x0, y0), Vec2::new(x1, y0), b, None, None);
            mdoc.add_segment(Vec2::new(x0, y1), Vec2::new(x1, y1), t, None, None);
            mdoc.add_segment(Vec2::new(x0, y0), Vec2::new(x0, y1), l, None, None);
            mdoc.add_segment(Vec2::new(x1, y0), Vec2::new(x1, y1), r, None, None);
        };
        use crate::model::StrokeKind::{Cut, Fold};
        // BASE: 0..300, 0..200
        rect(0.0, 0.0, 300.0, 200.0, Fold, Fold, Fold, Fold);
        // Front wall: 0..300, -60..0 + left/right corner flaps (-50..0 and 300..350)
        rect(0.0, -60.0, 300.0, 0.0, Cut, Fold, Fold, Fold);
        rect(-50.0, -60.0, 0.0, -2.0, Cut, Cut, Cut, Fold);
        rect(300.0, -60.0, 350.0, -2.0, Cut, Cut, Fold, Cut);
        // Back wall: 0..300, 200..260 + left/right corner flaps
        rect(0.0, 200.0, 300.0, 260.0, Fold, Fold, Fold, Fold);
        rect(-50.0, 202.0, 0.0, 260.0, Cut, Cut, Cut, Fold);
        rect(300.0, 202.0, 350.0, 260.0, Cut, Cut, Fold, Cut);
        // Left double-wall: outer (-60..0), rail (-65..-60), inner (-123..-65)
        rect(-60.0, 0.0, 0.0, 200.0, Cut, Cut, Fold, Fold);
        rect(-65.0, 0.0, -60.0, 200.0, Cut, Cut, Fold, Fold);
        rect(-123.0, 0.0, -65.0, 200.0, Cut, Cut, Cut, Fold);
        // Right double-wall: outer (300..360), rail (360..365), inner (365..423)
        rect(300.0, 0.0, 360.0, 200.0, Cut, Cut, Fold, Fold);
        rect(360.0, 0.0, 365.0, 200.0, Cut, Cut, Fold, Fold);
        rect(365.0, 0.0, 423.0, 200.0, Cut, Cut, Fold, Cut);
        // Top lid on Back wall (0..300, 260..460) + side dust wings + front tuck (260+200..520) + tuck tabs
        rect(0.0, 260.0, 300.0, 460.0, Fold, Fold, Fold, Fold);
        rect(-55.0, 262.0, 0.0, 458.0, Cut, Cut, Cut, Fold);
        rect(300.0, 262.0, 355.0, 458.0, Cut, Cut, Fold, Cut);
        rect(0.0, 460.0, 300.0, 520.0, Fold, Cut, Fold, Fold);
        rect(-40.0, 462.0, 0.0, 520.0, Cut, Cut, Cut, Fold);
        rect(300.0, 462.0, 340.0, 520.0, Cut, Cut, Fold, Cut);

        let mg = crate::planar::build_planar_graph(&mdoc, Some(Vec2::new(150.0, 100.0)));
        let msteps = plan_coherent_auto_fold_steps(&mg, mg.base_face_id);
        let stage_at = |x: f64, y: f64| -> usize {
            let fid = mg.face_at_point(Vec2::new(x, y)).expect("face at pt");
            msteps.iter().find(|&&(f, _)| f == fid).map(|&(_, s)| s).expect("assigned stage")
        };
        let st_front = stage_at(150.0, -30.0);
        let st_corner = stage_at(-25.0, -30.0);
        let st_side_outer = stage_at(-30.0, 100.0);
        let st_side_rail = stage_at(-62.5, 100.0);
        let st_side_inner = stage_at(-90.0, 100.0);
        let st_lid_wing = stage_at(-25.0, 360.0);
        let st_lid = stage_at(150.0, 360.0);
        let st_tuck_tab = stage_at(-20.0, 490.0);
        let st_tuck = stage_at(150.0, 490.0);
        assert!(
            st_front < st_corner
                && st_corner < st_side_outer
                && st_side_outer < st_side_rail
                && st_side_rail < st_side_inner
                && st_side_inner < st_lid_wing
                && st_lid_wing < st_lid
                && st_lid < st_tuck_tab
                && st_tuck_tab < st_tuck,
            "Mailer #150010 folding order must be strictly coherent without self-intersection: front={st_front}, corner={st_corner}, side_outer={st_side_outer}, rail={st_side_rail}, inner={st_side_inner}, lid_wing={st_lid_wing}, lid={st_lid}, tuck_tab={st_tuck_tab}, tuck={st_tuck}"
        );
    }

    #[test]
    fn exterior_artwork_is_never_mirrored_and_hinges_match_in_3d() {
        let doc = crate::templates::generate_b1_sin_retranqueos(300.0, 200.0, 250.0);
        let graph = crate::planar::build_planar_graph(&doc, None);
        let (bmin, bmax) = graph.bbox.expect("B1 bbox");
        let art = ArtworkTransform {
            center: Vec2::new((bmin.x + bmax.x) * 0.5, (bmin.y + bmax.y) * 0.5),
            width_mm: bmax.x - bmin.x,
            height_mm: bmax.y - bmin.y,
            rotation_deg: 0.0,
            flip_x: false,
            flip_y: false,
        };
        let mesh = build_folded_mesh_with_options(
            &graph,
            1.0,
            3.0,
            BoardMaterial::KraftKraft,
            FoldOptions {
                artwork: Some(art),
                ..FoldOptions::default()
            },
        );

        let mut checked_ext = 0usize;
        for tri in &mesh.tris {
            if !tri.is_exterior || tri.is_edge {
                continue;
            }
            let e1 = tri.b - tri.a;
            let e2 = tri.c - tri.a;
            let geom_n = e1.cross(e2);
            if geom_n.len() < 1e-6 {
                continue;
            }
            assert!(
                geom_n.dot(tri.normal) > 0.0,
                "Exterior triangle winding must match outward normal"
            );

            // UV Jacobian: du1/dv1 on e1, du2/dv2 on e2.
            // Image right = +u, image up = -v.
            // det = du1 * (-dv2) - du2 * (-dv1) = du2 * dv1 - du1 * dv2.
            // For an unmirrored texture viewed from outside along -N_ext,
            // (dP/du × dP/d(-v)) · N_ext has the same sign as `det` * (e1 × e2) · N_ext > 0,
            // i.e., `det > 0`.
            let du1 = (tri.uv_b[0] - tri.uv_a[0]) as f64;
            let dv1 = (tri.uv_b[1] - tri.uv_a[1]) as f64;
            let du2 = (tri.uv_c[0] - tri.uv_a[0]) as f64;
            let dv2 = (tri.uv_c[1] - tri.uv_a[1]) as f64;
            let uv_area = du2 * dv1 - du1 * dv2;
            if uv_area.abs() > 1e-10 {
                assert!(
                    uv_area > 0.0,
                    "Exterior artwork UV must be right-handed (unmirrored), got uv_area={uv_area}"
                );
                checked_ext += 1;
            }
        }
        assert!(checked_ext > 20, "Expected many exterior triangles with valid UV area, got {checked_ext}");

        // Verify 3D hinge gizmo axes remain right-handed and match child_dir_3d
        assert!(!mesh.hinges_3d.is_empty());
        for h in &mesh.hinges_3d {
            let dir_p = (h.p2_3d - h.p1_3d).normalized();
            assert!(
                dir_p.dot(h.axis_3d) > 0.999,
                "Hinge axis_3d must align with (p2_3d - p1_3d)"
            );
            let u0 = h.ref_zero_dir_3d.normalized();
            let u1 = h.axis_3d.cross(u0).normalized();
            let rad = h.current_angle_deg.to_radians();
            let expected_child = (u0 * rad.cos() + u1 * rad.sin()).normalized();
            assert!(
                expected_child.dot(h.child_dir_3d.normalized()) > 0.999,
                "Hinge gizmo rotation plane must match child_dir_3d (angle={})",
                h.current_angle_deg
            );
        }
    }

    #[test]
    fn glb_exports_interactive_hinge_extras() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let glb = export_animated_glb(
            &graph,
            2.0,
            BoardMaterial::KraftKraft,
            FoldOptions::default(),
            1.0,
            None,
        );
        let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        let root: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let nodes = root["nodes"].as_array().unwrap();
        let root_apoyo = nodes.iter().find(|n| n["name"] == "Root_Apoyo").unwrap();
        assert_eq!(root_apoyo["extras"]["skeletonInteractive"], true);

        let hinged: Vec<_> = nodes
            .iter()
            .filter(|n| n["extras"].get("hingeAxis").is_some())
            .collect();
        assert_eq!(hinged.len(), 2, "Expected 2 hinged child panels with hinge extras");
        for node in hinged {
            let ex = &node["extras"];
            let ax = ex["hingeAxis"].as_array().unwrap();
            let norm = (ax[0].as_f64().unwrap().powi(2)
                + ax[1].as_f64().unwrap().powi(2)
                + ax[2].as_f64().unwrap().powi(2))
            .sqrt();
            assert!((norm - 1.0).abs() < 1e-4, "hingeAxis must be unit length");
            assert!(ex["hingeLength"].as_f64().unwrap() > 0.09);
            assert!(ex["hingeMidLocal"].as_array().unwrap().len() == 3);
            assert!(ex["panelCenterLocal"].as_array().unwrap().len() == 3);
        }
    }
}
