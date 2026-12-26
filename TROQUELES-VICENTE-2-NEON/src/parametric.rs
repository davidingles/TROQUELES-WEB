use std::collections::{HashMap, HashSet, VecDeque};

use crate::geometry;
use crate::model::{Document, DocumentSnapshot, GuideOrientation, Vec2};
use crate::planar::{is_auxiliary_segment, point_in_polygon, PlanarFace, PlanarGraph};

/// Logical packaging dimension axes (Ancho = Width, Largo = Length, Alto = Height).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DimAxis {
    Width,
    Length,
    Height,
}

impl DimAxis {
    pub fn label_es(self) -> &'static str {
        match self {
            DimAxis::Width => "Ancho",
            DimAxis::Length => "Largo",
            DimAxis::Height => "Alto",
        }
    }
}

/// User-picked planar face span that explicitly defines Ancho, Largo, or Alto.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamAxisPin {
    /// World-space centroid of the face this axis was pinned to.
    pub face_centroid: Vec2,
    /// True if the vertical (Y) span of the face was picked; false if horizontal (X).
    pub is_vertical: bool,
    /// Relative position (0.0..=1.0) along the cross-axis where the cota is placed.
    pub cross_ratio: f64,
}

/// Optional manual axis assignments for Ancho, Largo, and Alto.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ParamAxisOverrides {
    pub width: Option<ParamAxisPin>,
    pub length: Option<ParamAxisPin>,
    pub height: Option<ParamAxisPin>,
}

impl ParamAxisOverrides {
    pub fn get(&self, axis: DimAxis) -> Option<ParamAxisPin> {
        match axis {
            DimAxis::Width => self.width,
            DimAxis::Length => self.length,
            DimAxis::Height => self.height,
        }
    }

    pub fn set(&mut self, axis: DimAxis, pin: Option<ParamAxisPin>) {
        match axis {
            DimAxis::Width => self.width = pin,
            DimAxis::Length => self.length = pin,
            DimAxis::Height => self.height = pin,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width.is_none() && self.length.is_none() && self.height.is_none()
    }

    pub fn clear(&mut self) {
        self.width = None;
        self.length = None;
        self.height = None;
    }

    pub fn entries(&self) -> [(DimAxis, Option<ParamAxisPin>); 3] {
        [
            (DimAxis::Width, self.width),
            (DimAxis::Length, self.length),
            (DimAxis::Height, self.height),
        ]
    }

    /// Resolves a pinned centroid back to its face ID in `planar`.
    pub fn resolve_face_id(planar: &PlanarGraph, centroid: Vec2) -> Option<usize> {
        if let Some(fid) = planar.face_at_point(centroid) {
            return Some(fid);
        }
        planar
            .faces
            .iter()
            .filter_map(|f| {
                let d = f.centroid.dist(centroid);
                (d <= 5.0).then_some((f.id, d))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(id, _)| id)
    }

    /// Clears any other axis that is already pinned to the exact same `(face_id, is_vertical)`.
    pub fn clear_conflicting(&mut self, planar: &PlanarGraph, keep_axis: DimAxis, face_id: usize, is_vertical: bool) {
        for axis in [DimAxis::Width, DimAxis::Length, DimAxis::Height] {
            if axis == keep_axis {
                continue;
            }
            if let Some(pin) = self.get(axis) {
                if pin.is_vertical == is_vertical
                    && Self::resolve_face_id(planar, pin.face_centroid) == Some(face_id)
                {
                    self.set(axis, None);
                }
            }
        }
    }
}

/// Given a world point inside a planar face, determines which of the two axes of that face
/// (horizontal or vertical) the cursor is closer to.
/// Returns `(face_id, is_vertical, span_mm, cross_ratio)`.
pub fn pick_face_axis_at_point(
    planar: &PlanarGraph,
    world_pt: Vec2,
) -> Option<(usize, bool, f64, f64)> {
    let fid = planar.face_at_point(world_pt)?;
    let face = planar.faces.iter().find(|f| f.id == fid)?;
    let fw = face_w(face);
    let fh = face_h(face);
    if fw <= 0.5 && fh <= 0.5 {
        return None;
    }
    let cx = (face.bbox_min.x + face.bbox_max.x) * 0.5;
    let cy = (face.bbox_min.y + face.bbox_max.y) * 0.5;
    let is_vertical = if fw <= 0.5 {
        true
    } else if fh <= 0.5 {
        false
    } else {
        (world_pt.x - cx).abs() < (world_pt.y - cy).abs()
    };
    let span_mm = if is_vertical { fh } else { fw };
    let cross_ratio = if is_vertical {
        ((world_pt.x - face.bbox_min.x) / fw.max(1e-6)).clamp(0.18, 0.82)
    } else {
        ((world_pt.y - face.bbox_min.y) / fh.max(1e-6)).clamp(0.18, 0.82)
    };
    Some((fid, is_vertical, span_mm, cross_ratio))
}

/// Detected structural topology of the dieline around its BASE face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxTopology {
    /// Tubular 4-wall (or 3+-wall) sleeve running horizontally (B1, RSC, folding carton, auto-bottom).
    SleeveHorizontal,
    /// Tubular 4-wall (or 3+-wall) sleeve running vertically (rotated 90°).
    SleeveVertical,
    /// Open tray / display / self-locking box where BASE is the floor surrounded by hinged side walls.
    Tray,
    /// Single flat face or general 2D shape without 3D hinged walls.
    FlatBase,
    /// Empty document.
    Empty,
}

impl BoxTopology {
    pub fn label_es(self) -> &'static str {
        match self {
            BoxTopology::SleeveHorizontal => "Caja tubular / Estuche (horizontal)",
            BoxTopology::SleeveVertical => "Caja tubular / Estuche (vertical)",
            BoxTopology::Tray => "Bandeja / Automontable (BASE suelo)",
            BoxTopology::FlatBase => "Contorno plano (BASE)",
            BoxTopology::Empty => "Sin troquel",
        }
    }
}

/// Complete structural analysis of a dieline relative to its BASE face.
#[derive(Debug, Clone)]
pub struct ParametricAnalysis {
    pub topology: BoxTopology,
    pub base_face_id: Option<usize>,
    /// Exact face ID whose span defines the 3rd principal dimension (shared with green auto-cotas!).
    pub third_dim_face_id: Option<usize>,
    /// True if `third_dim_face_id` is measured vertically (Y span); false if measured horizontally (X span).
    pub third_dim_is_vertical: bool,
    /// Ancho (W) in mm
    pub width_mm: f64,
    /// Largo (L) in mm
    pub length_mm: f64,
    /// Alto (H) in mm
    pub height_mm: f64,
    pub has_height: bool,
    /// Maps each 3D orthogonal fold direction (0 = base X, 1 = base Y, 2 = base normal) to a DimAxis.
    pub dir_to_dim: [DimAxis; 3],
    /// Per-face 3D frame: `face_id -> [dir_along_X, dir_along_Y, dir_normal]`.
    pub face_frames: HashMap<usize, [usize; 3]>,
    /// Ordered body-strip wall face IDs (for tubular sleeves).
    pub sleeve_wall_ids: Vec<usize>,
    /// Face IDs identified as rigid glue flaps (constant width).
    pub glue_flap_ids: HashSet<usize>,
    /// Original planar slope (`dx / dy`) of oblique hinges (e.g. 45° auto-bottom creases).
    pub oblique_hinge_slopes: Vec<(usize, usize, f64)>,
    /// User-pinned axis overrides applied to this analysis.
    pub axis_overrides: ParamAxisOverrides,
}

impl ParametricAnalysis {
    #[inline]
    pub fn value_for(&self, axis: DimAxis) -> f64 {
        match axis {
            DimAxis::Width => self.width_mm,
            DimAxis::Length => self.length_mm,
            DimAxis::Height => self.height_mm,
        }
    }

    #[inline]
    fn set_value_for(&mut self, axis: DimAxis, val: f64) {
        match axis {
            DimAxis::Width => self.width_mm = val,
            DimAxis::Length => self.length_mm = val,
            DimAxis::Height => self.height_mm = val,
        }
    }
}

/// Stored clean baseline used so consecutive parametric edits never accumulate drift.
#[derive(Debug, Clone)]
pub struct ParametricSource {
    pub snapshot: DocumentSnapshot,
    pub planar: PlanarGraph,
    pub analysis: ParametricAnalysis,
    pub dieboard_group_id: Option<u64>,
    pub had_dieboard: bool,
    /// `doc.revision` right after our last parametric application.
    /// If the user edits the canvas manually, `doc.revision` diverges and this baseline resets.
    pub last_applied_revision: u64,
}

#[derive(Debug, Clone, Copy)]
struct Band {
    min: f64,
    max: f64,
    target_span: f64,
    priority: u8, // Higher priority wins overlaps (3 = authoritative base/sleeve, 2 = fold-frame, 1 = flap/heuristic)
}

/// 1D piecewise-linear coordinate warp:
/// - Inside each parametric band `[min, max]`, scales linearly to `target_span`.
/// - Outside bands (glue flaps, tuck tongues, tabs, slots), translates rigidly with slope 1.0.
#[derive(Debug, Clone)]
struct PiecewiseAxisMap {
    knots: Vec<(f64, f64)>, // (orig_coord, mapped_coord)
}

impl PiecewiseAxisMap {
    fn identity() -> Self {
        Self { knots: Vec::new() }
    }

    fn from_bands(raw_bands: &[Band]) -> Self {
        let mut valid: Vec<Band> = raw_bands
            .iter()
            .copied()
            .filter(|b| b.max - b.min > 1.0 && b.target_span > 1.0)
            .collect();
        if valid.is_empty() {
            return Self::identity();
        }

        // First sort by priority descending, then span descending, so authoritative bands carve out overlaps cleanly.
        valid.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| {
                    (b.max - b.min)
                        .partial_cmp(&(a.max - a.min))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

        let mut accepted: Vec<Band> = Vec::new();
        for cand in valid {
            let mut pieces = vec![(cand.min, cand.max)];
            let cand_scale = cand.target_span / (cand.max - cand.min);
            let mut same_band_found = false;

            for existing in &accepted {
                let overlap = existing.max.min(cand.max) - existing.min.max(cand.min);
                let min_span = (existing.max - existing.min).min(cand.max - cand.min);
                if overlap > min_span * 0.60 && existing.priority >= cand.priority {
                    same_band_found = true;
                    break;
                }
                // Carve out any partial overlap with higher-or-equal priority bands
                let mut next_pieces = Vec::new();
                for (lo, hi) in pieces {
                    if hi <= existing.min + 0.35 || lo >= existing.max - 0.35 {
                        next_pieces.push((lo, hi));
                    } else {
                        if existing.min - lo > 1.5 {
                            next_pieces.push((lo, existing.min));
                        }
                        if hi - existing.max > 1.5 {
                            next_pieces.push((existing.max, hi));
                        }
                    }
                }
                pieces = next_pieces;
                if pieces.is_empty() {
                    break;
                }
            }

            if same_band_found {
                continue;
            }
            for (lo, hi) in pieces {
                let span = hi - lo;
                if span > 1.5 {
                    accepted.push(Band {
                        min: lo,
                        max: hi,
                        target_span: (span * cand_scale).max(1.0),
                        priority: cand.priority,
                    });
                }
            }
        }

        if accepted.is_empty() {
            return Self::identity();
        }
        accepted.sort_by(|a, b| {
            a.min
                .partial_cmp(&b.min)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Build strictly monotonic knot table
        let mut knots: Vec<(f64, f64)> = Vec::with_capacity(accepted.len() * 2);
        let mut shift = 0.0_f64;
        let mut prev_max = f64::NEG_INFINITY;
        for b in accepted {
            let lo = b.min.max(prev_max);
            let hi = b.max;
            if hi - lo <= 0.5 {
                continue;
            }
            let orig_span = hi - lo;
            let adj_target = if (lo - b.min).abs() > 1e-6 {
                (b.target_span * (orig_span / (b.max - b.min))).max(1.0)
            } else {
                b.target_span
            };
            knots.push((lo, lo + shift));
            shift += adj_target - orig_span;
            knots.push((hi, hi + shift));
            prev_max = hi;
        }

        Self { knots }
    }

    #[inline]
    fn map(&self, v: f64) -> f64 {
        if self.knots.is_empty() {
            return v;
        }
        if v <= self.knots[0].0 {
            return self.knots[0].1 + (v - self.knots[0].0);
        }
        for w in self.knots.windows(2) {
            let (o0, m0) = w[0];
            let (o1, m1) = w[1];
            if v >= o0 && v <= o1 {
                let span = o1 - o0;
                if span < 1e-9 {
                    return m0;
                }
                let t = (v - o0) / span;
                return m0 + t * (m1 - m0);
            }
        }
        let (ol, ml) = *self.knots.last().unwrap();
        ml + (v - ol)
    }
}

#[inline]
fn is_hinge_horizontal(p1: Vec2, p2: Vec2) -> bool {
    let dx = (p2.x - p1.x).abs();
    let dy = (p2.y - p1.y).abs();
    dy <= 0.45 && dx >= 1.5
}

#[inline]
fn is_hinge_vertical(p1: Vec2, p2: Vec2) -> bool {
    let dx = (p2.x - p1.x).abs();
    let dy = (p2.y - p1.y).abs();
    dx <= 0.45 && dy >= 1.5
}

fn face_by_id(planar: &PlanarGraph, id: usize) -> Option<&PlanarFace> {
    planar.faces.iter().find(|f| f.id == id)
}

#[inline]
fn face_w(f: &PlanarFace) -> f64 {
    (f.bbox_max.x - f.bbox_min.x).max(0.0)
}

#[inline]
fn face_h(f: &PlanarFace) -> f64 {
    (f.bbox_max.y - f.bbox_min.y).max(0.0)
}

/// Propagates 3D orthogonal local coordinate frames `[dir_X, dir_Y, dir_normal]`
/// from `root_id` across every horizontal and vertical fold hinge.
fn propagate_fold_frames(planar: &PlanarGraph, root_id: usize) -> HashMap<usize, [usize; 3]> {
    let mut adj: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for h in &planar.hinges {
        let swap_idx = if is_hinge_horizontal(h.p1, h.p2) {
            1usize // horizontal fold swaps local Y (1) <-> normal (2)
        } else if is_hinge_vertical(h.p1, h.p2) {
            0usize // vertical fold swaps local X (0) <-> normal (2)
        } else {
            continue;
        };
        adj.entry(h.face_a).or_default().push((h.face_b, swap_idx));
        adj.entry(h.face_b).or_default().push((h.face_a, swap_idx));
    }

    let mut frames: HashMap<usize, [usize; 3]> = HashMap::new();
    frames.insert(root_id, [0, 1, 2]);
    let mut q = VecDeque::new();
    q.push_back(root_id);

    while let Some(u) = q.pop_front() {
        let cur = frames[&u];
        if let Some(neighbors) = adj.get(&u) {
            for &(v, swap_idx) in neighbors {
                if frames.contains_key(&v) {
                    continue;
                }
                let mut next = cur;
                next.swap(swap_idx, 2);
                frames.insert(v, next);
                q.push_back(v);
            }
        }
    }
    frames
}

/// Collects a connected strip of faces along vertical hinges (horizontal strip, `horizontal = true`)
/// or horizontal hinges (vertical strip, `horizontal = false`) that share the same cross-band as `seed`.
fn collect_strip_along_axis(
    planar: &PlanarGraph,
    seed: &PlanarFace,
    horizontal: bool,
) -> Vec<usize> {
    let seed_cross_lo = if horizontal { seed.bbox_min.y } else { seed.bbox_min.x };
    let seed_cross_hi = if horizontal { seed.bbox_max.y } else { seed.bbox_max.x };
    let seed_cross_span = (seed_cross_hi - seed_cross_lo).max(1.0);
    let tol = (seed_cross_span * 0.08).max(4.0);

    let mut visited: HashSet<usize> = HashSet::new();
    let mut q: VecDeque<usize> = VecDeque::new();
    visited.insert(seed.id);
    q.push_back(seed.id);

    while let Some(u) = q.pop_front() {
        for h in &planar.hinges {
            let axis_ok = if horizontal {
                is_hinge_vertical(h.p1, h.p2)
            } else {
                is_hinge_horizontal(h.p1, h.p2)
            };
            if !axis_ok {
                continue;
            }
            let other_id = if h.face_a == u {
                h.face_b
            } else if h.face_b == u {
                h.face_a
            } else {
                continue;
            };
            if visited.contains(&other_id) {
                continue;
            }
            let Some(of) = face_by_id(planar, other_id) else {
                continue;
            };
            let (clo, chi) = if horizontal {
                (of.bbox_min.y, of.bbox_max.y)
            } else {
                (of.bbox_min.x, of.bbox_max.x)
            };
            if (clo - seed_cross_lo).abs() <= tol && (chi - seed_cross_hi).abs() <= tol {
                visited.insert(other_id);
                q.push_back(other_id);
            }
        }
    }

    let mut list: Vec<usize> = visited.into_iter().collect();
    list.sort_by(|&a, &b| {
        let fa = face_by_id(planar, a).unwrap();
        let fb = face_by_id(planar, b).unwrap();
        let ca = if horizontal { fa.centroid.x } else { fa.centroid.y };
        let cb = if horizontal { fb.centroid.x } else { fb.centroid.y };
        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
    });
    list
}

/// Identifies narrow end glue flaps on a candidate body strip (left/right or top/bottom leaf faces).
fn split_glue_flaps_from_strip(
    planar: &PlanarGraph,
    strip: &[usize],
    base_id: usize,
    horizontal: bool,
) -> (Vec<usize>, HashSet<usize>) {
    if strip.len() < 3 {
        return (strip.to_vec(), HashSet::new());
    }
    let spans: Vec<f64> = strip
        .iter()
        .map(|&id| {
            let f = face_by_id(planar, id).unwrap();
            if horizontal { face_w(f) } else { face_h(f) }
        })
        .collect();
    let mut sorted = spans.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = sorted[sorted.len() / 2].max(1.0);

    let hinge_deg = |fid: usize| -> usize {
        planar
            .hinges
            .iter()
            .filter(|h| h.face_a == fid || h.face_b == fid)
            .count()
    };

    let mut glue = HashSet::new();
    // Check first and last elements of strip
    let n = strip.len();
    if strip[0] != base_id
        && spans[0] < median * 0.45
        && spans[0] <= 48.0
        && hinge_deg(strip[0]) == 1
    {
        glue.insert(strip[0]);
    }
    if strip[n - 1] != base_id
        && spans[n - 1] < median * 0.45
        && spans[n - 1] <= 48.0
        && hinge_deg(strip[n - 1]) == 1
    {
        glue.insert(strip[n - 1]);
    }

    let walls: Vec<usize> = strip.iter().copied().filter(|id| !glue.contains(id)).collect();
    (walls, glue)
}

/// Four interlocking flaps, left to right: recessed slot, diagonal,
/// central tongue and opposite diagonal. Depth is measured from the crease.
struct LockBottom {
    crease: f64,
    panels: Vec<(f64, f64, f64)>, // left, right, shoulder depth
}

fn lock_bottom(graph: &PlanarGraph, walls: &[usize]) -> Option<LockBottom> {
    if walls.len() != 4 {
        return None;
    }
    let crease = face_by_id(graph, walls[0])?.bbox_min.y;
    let mut panels = Vec::new();
    for (i, &id) in walls.iter().enumerate() {
        let wall = face_by_id(graph, id)?;
        let flap = graph.hinges.iter().find_map(|h| {
            if !is_hinge_horizontal(h.p1, h.p2) || (h.p1.y - crease).abs() > 0.5 {
                return None;
            }
            let other = if h.face_a == id { h.face_b } else if h.face_b == id { h.face_a } else { return None };
            face_by_id(graph, other).filter(|f| f.centroid.y < crease)
        })?;
        let w = face_w(wall);
        let mid = (wall.bbox_min.x + wall.bbox_max.x) * 0.5;
        let mut depths = Vec::new();
        for (&a, &b) in flap.polygon.iter().zip(flap.polygon.iter().cycle().skip(1)) {
            let (top, low) = if a.y > b.y { (a,b) } else { (b,a) };
            let depth = crease - low.y;
            if depth < 2.0 || low.y <= flap.bbox_min.y + 0.5 {
                continue;
            }
            if i == 0 {
                if top.y - low.y < 0.05 && a.x.min(b.x) < mid && a.x.max(b.x) > mid {
                    depths.push(depth);
                }
            } else if (top.y - crease).abs() < 1.0 && (top.x - low.x).abs() > w * 0.12
                && (low.x - mid).abs() < w * 0.35 {
                depths.push(depth);
            }
        }
        let depth = *depths.first()?;
        if i == 2 && (depths.len() < 2 || depths.iter().any(|d| (d - depth).abs() > 0.5)) {
            return None;
        }
        panels.push((wall.bbox_min.x, wall.bbox_max.x, depth));
    }
    Some(LockBottom { crease, panels })
}

/// Analyzes `planar` (relative to its `BASE` face) and infers `Ancho`, `Largo`, `Alto`,
/// structural topology, 3D fold frames, sleeve walls, glue flaps, and oblique hinge slopes.
pub fn analyze_dieline(planar: &PlanarGraph) -> ParametricAnalysis {
    let mut oblique_hinge_slopes = Vec::new();
    for h in &planar.hinges {
        let dx = h.p2.x - h.p1.x;
        let dy = h.p2.y - h.p1.y;
        if dx.abs() > 1.0 && dy.abs() > 1.0 {
            let slope = dx / dy;
            if slope.abs() >= 0.05 && slope.abs() <= 20.0 {
                oblique_hinge_slopes.push((h.face_a, h.face_b, slope));
            }
        }
    }

    if planar.faces.is_empty() {
        if let Some((bmin, bmax)) = planar.bbox {
            let bw = (bmax.x - bmin.x).max(0.0);
            let bh = (bmax.y - bmin.y).max(0.0);
            return ParametricAnalysis {
                topology: BoxTopology::FlatBase,
                base_face_id: None,
                third_dim_face_id: None,
                third_dim_is_vertical: false,
                width_mm: bw.min(bh),
                length_mm: bw.max(bh),
                height_mm: 0.0,
                has_height: false,
                dir_to_dim: if bw >= bh {
                    [DimAxis::Length, DimAxis::Width, DimAxis::Height]
                } else {
                    [DimAxis::Width, DimAxis::Length, DimAxis::Height]
                },
                face_frames: HashMap::new(),
                sleeve_wall_ids: Vec::new(),
                glue_flap_ids: HashSet::new(),
                oblique_hinge_slopes,
                axis_overrides: ParamAxisOverrides::default(),
            };
        }
        return ParametricAnalysis {
            topology: BoxTopology::Empty,
            base_face_id: None,
            third_dim_face_id: None,
            third_dim_is_vertical: false,
            width_mm: 0.0,
            length_mm: 0.0,
            height_mm: 0.0,
            has_height: false,
            dir_to_dim: [DimAxis::Length, DimAxis::Width, DimAxis::Height],
            face_frames: HashMap::new(),
            sleeve_wall_ids: Vec::new(),
            glue_flap_ids: HashSet::new(),
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // Choose BASE face (explicit `base_face_id`, or largest face as fallback)
    let base = planar
        .base_face_id
        .and_then(|bid| face_by_id(planar, bid))
        .unwrap_or_else(|| {
            planar
                .faces
                .iter()
                .max_by(|a, b| {
                    a.area_mm2
                        .partial_cmp(&b.area_mm2)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap()
        });
    // On short cartons the lid can be the largest face. Locate the body
    // through its horizontal crease and use panel A2 as the reference.
    let base = std::iter::once(base).chain(planar.hinges.iter().filter_map(|h| {
        if h.face_a == base.id {
            face_by_id(planar, h.face_b)
        } else if h.face_b == base.id {
            face_by_id(planar, h.face_a)
        } else {
            None
        }
    })).find_map(|seed| {
        let strip = collect_strip_along_axis(planar, seed, true);
        let (walls, _) = split_glue_flaps_from_strip(planar, &strip, seed.id, true);
        lock_bottom(planar, &walls)?;
        face_by_id(planar, walls[1])
    }).unwrap_or(base);
    let base_id = base.id;
    let bw = face_w(base);
    let bh = face_h(base);
    let face_frames = propagate_fold_frames(planar, base_id);

    // Candidate horizontal & vertical body strips containing BASE
    let raw_h_strip = collect_strip_along_axis(planar, base, true);
    let (h_walls, h_glue) = split_glue_flaps_from_strip(planar, &raw_h_strip, base_id, true);

    let raw_v_strip = collect_strip_along_axis(planar, base, false);
    let (v_walls, v_glue) = split_glue_flaps_from_strip(planar, &raw_v_strip, base_id, false);

    // Helper: pick best adjacent wall on a sleeve strip (returning `(face_id, span)`),
    // preferring a distinct span from BASE and breaking ties in favor of the panel to the RIGHT/ABOVE BASE.
    let pick_sleeve_adj = |walls: &[usize], horizontal: bool| -> Option<(usize, f64)> {
        let base_span = if horizontal { bw } else { bh };
        let base_c = if horizontal { base.centroid.x } else { base.centroid.y };
        let mut adj_cands: Vec<(usize, f64, bool)> = Vec::new();
        for h in &planar.hinges {
            let axis_ok = if horizontal {
                is_hinge_vertical(h.p1, h.p2)
            } else {
                is_hinge_horizontal(h.p1, h.p2)
            };
            if !axis_ok {
                continue;
            }
            let other = if h.face_a == base_id {
                h.face_b
            } else if h.face_b == base_id {
                h.face_a
            } else {
                continue;
            };
            if walls.contains(&other) {
                if let Some(of) = face_by_id(planar, other) {
                    let span = if horizontal { face_w(of) } else { face_h(of) };
                    let is_pos_side = (if horizontal { of.centroid.x } else { of.centroid.y }) >= base_c;
                    adj_cands.push((other, span, is_pos_side));
                }
            }
        }
        adj_cands
            .into_iter()
            .max_by(|a, b| {
                let da = (a.1 - base_span).abs();
                let db = (b.1 - base_span).abs();
                if (da - db).abs() > 0.5 {
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                } else {
                    a.2.cmp(&b.2)
                }
            })
            .map(|(id, span, _)| (id, span))
            .or_else(|| {
                walls
                    .iter()
                    .filter(|&&id| id != base_id)
                    .filter_map(|&id| face_by_id(planar, id))
                    .map(|f| (f.id, if horizontal { face_w(f) } else { face_h(f) }))
                    .next()
            })
    };

    // 0. Check Mailer / Tray-with-Lid / Automontable (e.g. #150010 / FEFCO 0427):
    //    If BASE is hinged on BOTH horizontal sides (top & bottom) AND BOTH vertical sides (left & right)
    //    with matching wall depths (all ~ H), then BASE is definitely the box FLOOR (`BoxTopology::Tray`),
    //    even if the middle strip has 5 panels (H | W | H | W | H)!
    let mut h_wall_seen: HashSet<usize> = HashSet::new();
    let mut v_wall_seen: HashSet<usize> = HashSet::new();
    let mut h_walls_info: Vec<(usize, f64, bool)> = Vec::new(); // (face_id, depth_y, is_above)
    let mut v_walls_info: Vec<(usize, f64, bool)> = Vec::new(); // (face_id, depth_x, is_right)
    for h in &planar.hinges {
        let other_id = if h.face_a == base_id {
            h.face_b
        } else if h.face_b == base_id {
            h.face_a
        } else {
            continue;
        };
        let Some(of) = face_by_id(planar, other_id) else {
            continue;
        };
        if is_hinge_horizontal(h.p1, h.p2) && h_wall_seen.insert(other_id) {
            let d = face_h(of);
            if d > 2.0 {
                h_walls_info.push((other_id, d, of.centroid.y >= base.centroid.y));
            }
        } else if is_hinge_vertical(h.p1, h.p2) && v_wall_seen.insert(other_id) {
            let d = face_w(of);
            if d > 2.0 {
                v_walls_info.push((other_id, d, of.centroid.x >= base.centroid.x));
            }
        }
    }

    // Helper: pick the SINGLE authoritative wall face for Tray height so that the green auto-cota
    // and the `Alto` HUD input ALWAYS read the exact same face (0.0 mm discrepancy!).
    let pick_tray_height_face = |v_info: &[(usize, f64, bool)], h_info: &[(usize, f64, bool)]| -> (Option<usize>, bool, f64) {
        let mut all_depths: Vec<f64> = h_info
            .iter()
            .chain(v_info.iter())
            .map(|x| x.1)
            .collect();
        all_depths.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let target_med = all_depths[all_depths.len() / 2];

        // Prefer a left/right wall directly adjacent to BASE (drawn horizontally next to BASE,
        // matching the standard CAD cota layout); pick the one closest to the median wall depth
        // (e.g. A3 = 61.9 mm instead of reduced front wall A7 = 60.4 mm), breaking ties to the right.
        if let Some(&(fid, depth, _)) = v_info.iter().min_by(|a, b| {
            let ea = (a.1 - target_med).abs();
            let eb = (b.1 - target_med).abs();
            if (ea - eb).abs() > 0.15 {
                ea.partial_cmp(&eb).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                b.2.cmp(&a.2) // prefer right wall on tie
            }
        }) {
            (Some(fid), false, depth)
        } else if let Some(&(fid, depth, _)) = h_info.iter().min_by(|a, b| {
            let ea = (a.1 - target_med).abs();
            let eb = (b.1 - target_med).abs();
            if (ea - eb).abs() > 0.15 {
                ea.partial_cmp(&eb).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                b.2.cmp(&a.2)
            }
        }) {
            (Some(fid), true, depth)
        } else {
            (None, false, target_med)
        }
    };

    let is_four_sided_floor_base = if h_walls_info.len() >= 2 && v_walls_info.len() >= 2 {
        let mut hs: Vec<f64> = h_walls_info.iter().map(|x| x.1).collect();
        let mut vs: Vec<f64> = v_walls_info.iter().map(|x| x.1).collect();
        hs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        vs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med_h = hs[hs.len() / 2];
        let med_v = vs[vs.len() / 2];
        (med_h - med_v).abs() <= (med_h.max(med_v) * 0.18).max(8.0)
    } else {
        false
    };

    if is_four_sided_floor_base && lock_bottom(planar, &h_walls).is_none() {
        let (third_id, third_vert, height_mm) = pick_tray_height_face(&v_walls_info, &h_walls_info);
        let (width_mm, length_mm, dir_to_dim) = if bw >= bh {
            (bh, bw, [DimAxis::Length, DimAxis::Width, DimAxis::Height])
        } else {
            (bw, bh, [DimAxis::Width, DimAxis::Length, DimAxis::Height])
        };
        return ParametricAnalysis {
            topology: BoxTopology::Tray,
            base_face_id: Some(base_id),
            third_dim_face_id: third_id,
            third_dim_is_vertical: third_vert,
            width_mm,
            length_mm,
            height_mm,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: Vec::new(),
            glue_flap_ids: HashSet::new(),
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // 1. Check 4-wall (or more) horizontal tubular sleeve (B1, RSC, Estuche, Fondo automático)
    if h_walls.len() >= 4 {
        let (adj_id, adj_w) = match pick_sleeve_adj(&h_walls, true) {
            Some((id, w)) => (Some(id), w),
            None => (None, bw),
        };
        let (width_mm, length_mm, dir_to_dim) = if bw >= adj_w {
            (adj_w, bw, [DimAxis::Length, DimAxis::Height, DimAxis::Width])
        } else {
            (bw, adj_w, [DimAxis::Width, DimAxis::Height, DimAxis::Length])
        };
        return ParametricAnalysis {
            topology: BoxTopology::SleeveHorizontal,
            base_face_id: Some(base_id),
            third_dim_face_id: adj_id,
            third_dim_is_vertical: false,
            width_mm,
            length_mm,
            height_mm: bh,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: h_walls,
            glue_flap_ids: h_glue,
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // 2. Check 4-wall (or more) vertical tubular sleeve (rotated 90°)
    if v_walls.len() >= 4 {
        let (adj_id, adj_h) = match pick_sleeve_adj(&v_walls, false) {
            Some((id, h)) => (Some(id), h),
            None => (None, bh),
        };
        let (width_mm, length_mm, dir_to_dim) = if bh >= adj_h {
            (adj_h, bh, [DimAxis::Height, DimAxis::Length, DimAxis::Width])
        } else {
            (bh, adj_h, [DimAxis::Height, DimAxis::Width, DimAxis::Length])
        };
        return ParametricAnalysis {
            topology: BoxTopology::SleeveVertical,
            base_face_id: Some(base_id),
            third_dim_face_id: adj_id,
            third_dim_is_vertical: true,
            width_mm,
            length_mm,
            height_mm: bw,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: v_walls,
            glue_flap_ids: v_glue,
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // 3. Check Tray / Automontable / Display (BASE is floor, walls hinged orthogonally to BASE)
    let is_tray_both_axes = !h_walls_info.is_empty() && !v_walls_info.is_empty();
    let has_any_hinged_walls = !h_walls_info.is_empty() || !v_walls_info.is_empty();

    if is_tray_both_axes || (has_any_hinged_walls && h_walls.len() < 3 && v_walls.len() < 3) {
        let (third_id, third_vert, height_mm) = pick_tray_height_face(&v_walls_info, &h_walls_info);
        let (width_mm, length_mm, dir_to_dim) = if bw >= bh {
            (bh, bw, [DimAxis::Length, DimAxis::Width, DimAxis::Height])
        } else {
            (bw, bh, [DimAxis::Width, DimAxis::Length, DimAxis::Height])
        };
        return ParametricAnalysis {
            topology: BoxTopology::Tray,
            base_face_id: Some(base_id),
            third_dim_face_id: third_id,
            third_dim_is_vertical: third_vert,
            width_mm,
            length_mm,
            height_mm,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: Vec::new(),
            glue_flap_ids: HashSet::new(),
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // 4. 3-wall partial sleeve (only if NOT a tray)
    if h_walls.len() == 3 {
        let (adj_id, adj_w) = match pick_sleeve_adj(&h_walls, true) {
            Some((id, w)) => (Some(id), w),
            None => (None, bw),
        };
        let (width_mm, length_mm, dir_to_dim) = if bw >= adj_w {
            (adj_w, bw, [DimAxis::Length, DimAxis::Height, DimAxis::Width])
        } else {
            (bw, adj_w, [DimAxis::Width, DimAxis::Height, DimAxis::Length])
        };
        return ParametricAnalysis {
            topology: BoxTopology::SleeveHorizontal,
            base_face_id: Some(base_id),
            third_dim_face_id: adj_id,
            third_dim_is_vertical: false,
            width_mm,
            length_mm,
            height_mm: bh,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: h_walls,
            glue_flap_ids: h_glue,
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }
    if v_walls.len() == 3 {
        let (adj_id, adj_h) = match pick_sleeve_adj(&v_walls, false) {
            Some((id, h)) => (Some(id), h),
            None => (None, bh),
        };
        let (width_mm, length_mm, dir_to_dim) = if bh >= adj_h {
            (adj_h, bh, [DimAxis::Height, DimAxis::Length, DimAxis::Width])
        } else {
            (bh, adj_h, [DimAxis::Height, DimAxis::Width, DimAxis::Length])
        };
        return ParametricAnalysis {
            topology: BoxTopology::SleeveVertical,
            base_face_id: Some(base_id),
            third_dim_face_id: adj_id,
            third_dim_is_vertical: true,
            width_mm,
            length_mm,
            height_mm: bw,
            has_height: true,
            dir_to_dim,
            face_frames,
            sleeve_wall_ids: v_walls,
            glue_flap_ids: v_glue,
            oblique_hinge_slopes,
            axis_overrides: ParamAxisOverrides::default(),
        };
    }

    // 5. Flat base (single face or unhinged contour)
    let (width_mm, length_mm, dir_to_dim) = if bw >= bh {
        (bh, bw, [DimAxis::Length, DimAxis::Width, DimAxis::Height])
    } else {
        (bw, bh, [DimAxis::Width, DimAxis::Length, DimAxis::Height])
    };
    ParametricAnalysis {
        topology: BoxTopology::FlatBase,
        base_face_id: Some(base_id),
        third_dim_face_id: None,
        third_dim_is_vertical: false,
        width_mm,
        length_mm,
        height_mm: 0.0,
        has_height: false,
        dir_to_dim,
        face_frames,
        sleeve_wall_ids: Vec::new(),
        glue_flap_ids: HashSet::new(),
        oblique_hinge_slopes,
        axis_overrides: ParamAxisOverrides::default(),
    }
}

/// Analyzes `planar` and applies any user-pinned `Ancho` / `Largo` / `Alto` overrides.
/// When a pinned face belongs to the 3D fold-frame graph, `dir_to_dim` is also remapped
/// so parametric resizing scales the exact 3D direction the user designated.
pub fn analyze_dieline_with_overrides(
    planar: &PlanarGraph,
    overrides: &ParamAxisOverrides,
) -> ParametricAnalysis {
    let mut analysis = analyze_dieline(planar);
    if analysis.topology == BoxTopology::Empty || overrides.is_empty() {
        return analysis;
    }

    analysis.axis_overrides = *overrides;
    for (axis, pin_opt) in overrides.entries() {
        let Some(pin) = pin_opt else { continue; };
        let Some(fid) = ParamAxisOverrides::resolve_face_id(planar, pin.face_centroid) else {
            continue;
        };
        let Some(face) = face_by_id(planar, fid) else {
            continue;
        };
        let span = if pin.is_vertical { face_h(face) } else { face_w(face) };
        if span <= 0.5 {
            continue;
        }

        if let Some(&frame) = analysis.face_frames.get(&fid) {
            let picked_dir = if pin.is_vertical { frame[1] } else { frame[0] };
            let prev_axis_at_dir = analysis.dir_to_dim[picked_dir];
            if prev_axis_at_dir != axis {
                if let Some(old_dir) = analysis.dir_to_dim.iter().position(|&a| a == axis) {
                    analysis.dir_to_dim.swap(picked_dir, old_dir);
                    // If the swapped-out axis wasn't itself pinned, inherit the value that `axis` previously held
                    if overrides.get(prev_axis_at_dir).is_none() {
                        let old_val = analysis.value_for(axis);
                        if old_val > 0.5 {
                            analysis.set_value_for(prev_axis_at_dir, old_val);
                            if prev_axis_at_dir == DimAxis::Height {
                                analysis.has_height = true;
                            }
                        }
                    }
                }
            }
        }

        analysis.set_value_for(axis, span);
        if axis == DimAxis::Height {
            analysis.has_height = true;
        }
    }

    analysis
}

/// Interior cutout / hole group detected strictly inside a planar face so it translates rigidly
/// (circles remain true circles, carrying handles and interior creases keep exact dimensions).
struct RigidInteriorGroup {
    seg_ids: HashSet<u64>,
    bezier_ids: HashSet<u64>,
    dx: f64,
    dy: f64,
    bbox_min: Vec2,
    bbox_max: Vec2,
}

fn find_rigid_interior_groups(
    doc: &Document,
    planar: &PlanarGraph,
    warp_x: &PiecewiseAxisMap,
    warp_y: &PiecewiseAxisMap,
) -> Vec<RigidInteriorGroup> {
    // Only consider non-dieboard segments
    let non_db: Vec<usize> = doc
        .segments
        .iter()
        .enumerate()
        .filter(|(_, s)| !is_auxiliary_segment(s))
        .map(|(i, _)| i)
        .collect();
    if non_db.is_empty() || planar.faces.is_empty() {
        return Vec::new();
    }

    // Check if a point lies strictly inside `face` (away from its outer boundary polygon)
    let dist_to_poly_boundary = |pt: Vec2, poly: &[Vec2]| -> f64 {
        let mut best = f64::INFINITY;
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            let ab = b.sub(a);
            let l2 = ab.len_sq();
            let t = if l2 > 1e-12 {
                (pt.sub(a).dot(ab) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj = Vec2::new(a.x + ab.x * t, a.y + ab.y * t);
            best = best.min(pt.dist(proj));
        }
        best
    };

    let mut interior_seg_indices: Vec<usize> = Vec::new();
    for &idx in &non_db {
        let s = &doc.segments[idx];
        let mid = s.p1.mid(s.p2);
        // Must lie strictly inside some face with clearance >= 0.6 mm from all boundary edges
        let strictly_inside = planar.faces.iter().any(|f| {
            mid.x > f.bbox_min.x + 0.6
                && mid.x < f.bbox_max.x - 0.6
                && mid.y > f.bbox_min.y + 0.6
                && mid.y < f.bbox_max.y - 0.6
                && point_in_polygon(mid, &f.polygon)
                && dist_to_poly_boundary(s.p1, &f.polygon) > 0.55
                && dist_to_poly_boundary(s.p2, &f.polygon) > 0.55
        });
        if strictly_inside {
            interior_seg_indices.push(idx);
        }
    }

    if interior_seg_indices.is_empty() {
        return Vec::new();
    }

    // Group connected interior segments into rigid cutout clusters (circles, handles, windows, slots)
    let mut visited = vec![false; interior_seg_indices.len()];
    let mut groups: Vec<RigidInteriorGroup> = Vec::new();
    let weld = 0.65;

    for i in 0..interior_seg_indices.len() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let mut q = VecDeque::new();
        q.push_back(i);
        let mut comp = vec![interior_seg_indices[i]];

        while let Some(cur) = q.pop_front() {
            let cs = &doc.segments[interior_seg_indices[cur]];
            for j in 0..interior_seg_indices.len() {
                if visited[j] {
                    continue;
                }
                let os = &doc.segments[interior_seg_indices[j]];
                if cs.p1.dist(os.p1) <= weld
                    || cs.p1.dist(os.p2) <= weld
                    || cs.p2.dist(os.p1) <= weld
                    || cs.p2.dist(os.p2) <= weld
                    || (cs.group_id.is_some() && cs.group_id == os.group_id)
                {
                    visited[j] = true;
                    q.push_back(j);
                    comp.push(interior_seg_indices[j]);
                }
            }
        }

        let mut bmin = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut bmax = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut seg_ids = HashSet::new();
        for &si in &comp {
            let s = &doc.segments[si];
            seg_ids.insert(s.id);
            bmin.x = bmin.x.min(s.p1.x).min(s.p2.x);
            bmin.y = bmin.y.min(s.p1.y).min(s.p2.y);
            bmax.x = bmax.x.max(s.p1.x).max(s.p2.x);
            bmax.y = bmax.y.max(s.p1.y).max(s.p2.y);
        }

        // Only treat as a rigid feature if it's genuinely an interior hole/feature (not spanning an entire panel)
        let cx = 0.5 * (bmin.x + bmax.x);
        let cy = 0.5 * (bmin.y + bmax.y);
        let dx = warp_x.map(cx) - cx;
        let dy = warp_y.map(cy) - cy;

        // Also absorb any other interior strokes (e.g. handle fold crease) contained inside this cutout's bbox
        let mut bezier_ids = HashSet::new();
        for bp in &doc.bezier_paths {
            if !bp.nodes.is_empty()
                && bp.nodes.iter().all(|n| {
                    n.anchor.x >= bmin.x - 0.3
                        && n.anchor.x <= bmax.x + 0.3
                        && n.anchor.y >= bmin.y - 0.3
                        && n.anchor.y <= bmax.y + 0.3
                })
            {
                bezier_ids.insert(bp.id);
            }
        }

        groups.push(RigidInteriorGroup {
            seg_ids,
            bezier_ids,
            dx,
            dy,
            bbox_min: bmin,
            bbox_max: bmax,
        });
    }

    // Second pass: if a smaller interior stroke (like a fold line inside a handle cutout) lies completely
    // inside a larger cutout's bbox, merge them so they share the exact same rigid translation!
    let mut merged: Vec<RigidInteriorGroup> = Vec::new();
    groups.sort_by(|a, b| {
        let aa = (a.bbox_max.x - a.bbox_min.x) * (a.bbox_max.y - a.bbox_min.y);
        let ab = (b.bbox_max.x - b.bbox_min.x) * (b.bbox_max.y - b.bbox_min.y);
        ab.partial_cmp(&aa).unwrap_or(std::cmp::Ordering::Equal)
    });
    for g in groups {
        if let Some(parent) = merged.iter_mut().find(|p| {
            g.bbox_min.x >= p.bbox_min.x - 0.3
                && g.bbox_max.x <= p.bbox_max.x + 0.3
                && g.bbox_min.y >= p.bbox_min.y - 0.3
                && g.bbox_max.y <= p.bbox_max.y + 0.3
        }) {
            parent.seg_ids.extend(g.seg_ids);
            parent.bezier_ids.extend(g.bezier_ids);
        } else {
            merged.push(g);
        }
    }

    merged
}

/// Checks if a point lies on or inside a face polygon (with small tolerance).
fn point_belongs_to_face(pt: Vec2, f: &PlanarFace, eps: f64) -> bool {
    if pt.x < f.bbox_min.x - eps
        || pt.x > f.bbox_max.x + eps
        || pt.y < f.bbox_min.y - eps
        || pt.y > f.bbox_max.y + eps
    {
        return false;
    }
    if point_in_polygon(pt, &f.polygon) {
        return true;
    }
    for i in 0..f.polygon.len() {
        let a = f.polygon[i];
        let b = f.polygon[(i + 1) % f.polygon.len()];
        let ab = b.sub(a);
        let l2 = ab.len_sq();
        let t = if l2 > 1e-12 {
            (pt.sub(a).dot(ab) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = Vec2::new(a.x + ab.x * t, a.y + ab.y * t);
        if pt.dist(proj) <= eps {
            return true;
        }
    }
    false
}

/// Output of a parametric dieline resize.
pub struct ParametricResizeResult {
    pub doc: Document,
    pub new_dieboard_group_id: Option<u64>,
    pub mapped_base_centroid: Option<Vec2>,
    pub mapped_overrides: ParamAxisOverrides,
}

/// Applies a full parametric resize to `doc` from `source`, transforming the dieline to match
/// `(target_width, target_length, target_height)` in mm while respecting:
/// - 3D orthogonal fold-frame propagation (a change in Ancho/Largo/Alto propagates accurately across folded walls and lids)
/// - Rigid glue flaps & tuck tongues (constant width/depth, zero chamfer distortion)
/// - Rigid interior cutouts / holes / carrying handles (circles and handles keep exact shape)
/// - Partial closure flap length limits (`<= min(L, W)/2 - 1 mm`, keeping attachment hinge fixed)
/// - Oblique hinge slope preservation (45° automatic-bottom folds maintain their exact slope)
/// - Automatic wooden dieboard refit if a dieboard is present
pub fn resize_document_parametric(
    source: &ParametricSource,
    target_w: f64,
    target_l: f64,
    target_h: f64,
) -> Result<ParametricResizeResult, String> {
    let analysis = &source.analysis;
    if analysis.topology == BoxTopology::Empty {
        return Err("No hay ningún troquel en el lienzo para parametrizar.".into());
    }

    let orig_w = analysis.width_mm.max(1.0);
    let orig_l = analysis.length_mm.max(1.0);
    let orig_h = if analysis.has_height {
        analysis.height_mm.max(1.0)
    } else {
        1.0
    };

    let tw = target_w.max(5.0);
    let tl = target_l.max(5.0);
    let th = if analysis.has_height {
        target_h.max(5.0)
    } else {
        orig_h
    };

    let target_for = |axis: DimAxis| -> f64 {
        match axis {
            DimAxis::Width => tw,
            DimAxis::Length => tl,
            DimAxis::Height => th,
        }
    };
    let orig_for = |axis: DimAxis| -> f64 {
        match axis {
            DimAxis::Width => orig_w,
            DimAxis::Length => orig_l,
            DimAxis::Height => orig_h,
        }
    };

    let planar = &source.planar;
    let bottom = lock_bottom(planar, &analysis.sleeve_wall_ids);
    let mut x_bands: Vec<Band> = Vec::new();
    let mut y_bands: Vec<Band> = Vec::new();

    // 1. Authoritative BASE face bands (priority 3)
    if let Some(base_id) = analysis.base_face_id {
        if let Some(bf) = face_by_id(planar, base_id) {
            let ax_x = analysis.dir_to_dim[0];
            let ax_y = analysis.dir_to_dim[1];
            let bw = face_w(bf);
            let bh = face_h(bf);
            if bw > 1.0 && (analysis.has_height || ax_x != DimAxis::Height) {
                let target_span = (bw + target_for(ax_x) - orig_for(ax_x)).max(2.0);
                x_bands.push(Band {
                    min: bf.bbox_min.x,
                    max: bf.bbox_max.x,
                    target_span,
                    priority: 3,
                });
            }
            if bh > 1.0 && (analysis.has_height || ax_y != DimAxis::Height) {
                let target_span = (bh + target_for(ax_y) - orig_for(ax_y)).max(2.0);
                y_bands.push(Band {
                    min: bf.bbox_min.y,
                    max: bf.bbox_max.y,
                    target_span,
                    priority: 3,
                });
            }
        }
    }

    // 2. Authoritative sleeve body-wall bands (priority 3)
    if matches!(
        analysis.topology,
        BoxTopology::SleeveHorizontal | BoxTopology::SleeveVertical
    ) && !analysis.sleeve_wall_ids.is_empty()
    {
        let horizontal = analysis.topology == BoxTopology::SleeveHorizontal;
        for &wid in &analysis.sleeve_wall_ids {
            let Some(wf) = face_by_id(planar, wid) else {
                continue;
            };
            if let Some(&frame) = analysis.face_frames.get(&wid) {
                if horizontal {
                    let ax = analysis.dir_to_dim[frame[0]];
                    // A small corner relief can extend A1's bounding box into A2.
                    // End its band at the actual fold to preserve the requested A2 span.
                    let right = bottom.as_ref().map_or(wf.bbox_max.x, |b| {
                        if wid == analysis.sleeve_wall_ids[0] { b.panels[1].0 } else { wf.bbox_max.x }
                    });
                    let span = right - wf.bbox_min.x;
                    let ref_v = orig_for(ax);
                    let target_span = (span + target_for(ax) - ref_v).max(2.0);
                    x_bands.push(Band {
                        min: wf.bbox_min.x,
                        max: right,
                        target_span,
                        priority: 3,
                    });
                    // Cross-axis (normally Height, or user-remapped DimAxis)
                    let cross_ax = analysis.dir_to_dim[frame[1]];
                    let h_span = face_h(wf);
                    if analysis.has_height || cross_ax != DimAxis::Height {
                        let cross_ref = orig_for(cross_ax);
                        y_bands.push(Band {
                            min: wf.bbox_min.y,
                            max: wf.bbox_max.y,
                            target_span: (h_span + target_for(cross_ax) - cross_ref).max(2.0),
                            priority: 3,
                        });
                    }
                } else {
                    let ax = analysis.dir_to_dim[frame[1]];
                    let span = face_h(wf);
                    let ref_v = orig_for(ax);
                    let target_span = (span + target_for(ax) - ref_v).max(2.0);
                    y_bands.push(Band {
                        min: wf.bbox_min.y,
                        max: wf.bbox_max.y,
                        target_span,
                        priority: 3,
                    });
                    // Cross-axis (normally Height, or user-remapped DimAxis)
                    let cross_ax = analysis.dir_to_dim[frame[0]];
                    let h_span = face_w(wf);
                    if analysis.has_height || cross_ax != DimAxis::Height {
                        let cross_ref = orig_for(cross_ax);
                        x_bands.push(Band {
                            min: wf.bbox_min.x,
                            max: wf.bbox_max.x,
                            target_span: (h_span + target_for(cross_ax) - cross_ref).max(2.0),
                            priority: 3,
                        });
                    }
                }
            }
        }
    }

    // 2b. Authoritative bands for any explicitly user-pinned faces (priority 3)
    for (axis, pin_opt) in analysis.axis_overrides.entries() {
        let Some(pin) = pin_opt else { continue; };
        if !analysis.has_height && axis == DimAxis::Height {
            continue;
        }
        let Some(fid) = ParamAxisOverrides::resolve_face_id(planar, pin.face_centroid) else {
            continue;
        };
        let Some(pf) = face_by_id(planar, fid) else {
            continue;
        };
        if pin.is_vertical {
            let span = face_h(pf);
            if span > 1.0 {
                let target_span = (span + target_for(axis) - orig_for(axis)).max(2.0);
                y_bands.push(Band {
                    min: pf.bbox_min.y,
                    max: pf.bbox_max.y,
                    target_span,
                    priority: 3,
                });
            }
        } else {
            let span = face_w(pf);
            if span > 1.0 {
                let target_span = (span + target_for(axis) - orig_for(axis)).max(2.0);
                x_bands.push(Band {
                    min: pf.bbox_min.x,
                    max: pf.bbox_max.x,
                    target_span,
                    priority: 3,
                });
            }
        }
    }

    let is_directly_hinged_to_sleeve = |fid: usize| -> bool {
        planar.hinges.iter().any(|h| {
            (h.face_a == fid && analysis.sleeve_wall_ids.contains(&h.face_b))
                || (h.face_b == fid && analysis.sleeve_wall_ids.contains(&h.face_a))
        })
    };

    // 3. 3D Orthogonal Fold-Frame bands across all non-glue faces (priority 2)
    //    Preserves manufacturing allowances (span - ref) while ignoring partial flaps/tabs
    //    so narrow tuck tongues and locking tabs stay rigid!
    for f in &planar.faces {
        if analysis.glue_flap_ids.contains(&f.id) {
            continue;
        }
        let fw = face_w(f);
        let fh = face_h(f);

        if let Some(&frame) = analysis.face_frames.get(&f.id) {
            // X direction
            let ax_x = analysis.dir_to_dim[frame[0]];
            if analysis.has_height || ax_x != DimAxis::Height {
                let ref_x = orig_for(ax_x);
                let tol_x = (ref_x * 0.08).max(6.0);
                if (fw - ref_x).abs() <= tol_x {
                    let target_span = (fw + target_for(ax_x) - ref_x).max(2.0);
                    x_bands.push(Band {
                        min: f.bbox_min.x,
                        max: f.bbox_max.x,
                        target_span,
                        priority: 2,
                    });
                }
            }

            // Y direction
            let ax_y = analysis.dir_to_dim[frame[1]];
            if analysis.has_height || ax_y != DimAxis::Height {
                let ref_y = orig_for(ax_y);
                let tol_y = (ref_y * 0.08).max(6.0);
                if (fh - ref_y).abs() <= tol_y {
                    let target_span = (fh + target_for(ax_y) - ref_y).max(2.0);
                    y_bands.push(Band {
                        min: f.bbox_min.y,
                        max: f.bbox_max.y,
                        target_span,
                        priority: 2,
                    });
                } else if analysis.topology == BoxTopology::SleeveHorizontal
                    && !analysis.sleeve_wall_ids.contains(&f.id)
                    && is_directly_hinged_to_sleeve(f.id)
                {
                    // Partial closure flaps directly attached to the body strip (RSC / B1 flaps ~ W/2).
                    // Secondary tuck tongues attached to lids are NOT hinged to body walls, so they stay rigid!
                    let min_orig_lw = orig_w.min(orig_l);
                    let half_w = orig_w * 0.5;
                    let half_min = min_orig_lw * 0.5;
                    let is_half_flap = (fh - half_w).abs() <= (orig_w * 0.16).max(8.0)
                        || (fh - half_min).abs() <= (min_orig_lw * 0.16).max(8.0);
                    if is_half_flap {
                        let scale = tw / orig_w;
                        let max_flap = (tw.min(tl) * 0.5 - 1.0).max(5.0);
                        let target_flap = (fh * scale).min(max_flap).max(4.0);
                        y_bands.push(Band {
                            min: f.bbox_min.y,
                            max: f.bbox_max.y,
                            target_span: target_flap,
                            priority: 1,
                        });
                    }
                }
            }
            // Partial closure flaps for vertically oriented sleeves
            if analysis.topology == BoxTopology::SleeveVertical
                && !analysis.sleeve_wall_ids.contains(&f.id)
                && is_directly_hinged_to_sleeve(f.id)
            {
                let min_orig_lw = orig_w.min(orig_l);
                let half_w = orig_w * 0.5;
                let half_min = min_orig_lw * 0.5;
                let is_half_flap = (fw - half_w).abs() <= (orig_w * 0.16).max(8.0)
                    || (fw - half_min).abs() <= (min_orig_lw * 0.16).max(8.0);
                if is_half_flap {
                    let scale = tw / orig_w;
                    let max_flap = (tw.min(tl) * 0.5 - 1.0).max(5.0);
                    let target_flap = (fw * scale).min(max_flap).max(4.0);
                    x_bands.push(Band {
                        min: f.bbox_min.x,
                        max: f.bbox_max.x,
                        target_span: target_flap,
                        priority: 1,
                    });
                }
            }
        } else {
            // Unreachable face (e.g. disconnected component): heuristic size match (priority 1)
            let tol = 6.0;
            if (fw - orig_l).abs() <= tol {
                x_bands.push(Band {
                    min: f.bbox_min.x,
                    max: f.bbox_max.x,
                    target_span: (fw + tl - orig_l).max(2.0),
                    priority: 1,
                });
            } else if (fw - orig_w).abs() <= tol {
                x_bands.push(Band {
                    min: f.bbox_min.x,
                    max: f.bbox_max.x,
                    target_span: (fw + tw - orig_w).max(2.0),
                    priority: 1,
                });
            } else if analysis.has_height && (fw - orig_h).abs() <= tol {
                x_bands.push(Band {
                    min: f.bbox_min.x,
                    max: f.bbox_max.x,
                    target_span: (fw + th - orig_h).max(2.0),
                    priority: 1,
                });
            }

            if analysis.has_height && (fh - orig_h).abs() <= tol {
                y_bands.push(Band {
                    min: f.bbox_min.y,
                    max: f.bbox_max.y,
                    target_span: (fh + th - orig_h).max(2.0),
                    priority: 1,
                });
            } else if (fh - orig_l).abs() <= tol {
                y_bands.push(Band {
                    min: f.bbox_min.y,
                    max: f.bbox_max.y,
                    target_span: (fh + tl - orig_l).max(2.0),
                    priority: 1,
                });
            } else if (fh - orig_w).abs() <= tol {
                y_bands.push(Band {
                    min: f.bbox_min.y,
                    max: f.bbox_max.y,
                    target_span: (fh + tw - orig_w).max(2.0),
                    priority: 1,
                });
            }
        }
    }

    // Fallback global band if no bands were resolved on an axis (e.g. open contour)
    if x_bands.is_empty() {
        if let Some((bmin, bmax)) = planar.bbox {
            if bmax.x - bmin.x > 1.0 {
                let ax = analysis.dir_to_dim[0];
                x_bands.push(Band {
                    min: bmin.x,
                    max: bmax.x,
                    target_span: ((bmax.x - bmin.x) * (target_for(ax) / orig_for(ax))).max(2.0),
                    priority: 1,
                });
            }
        }
    }
    if y_bands.is_empty() {
        if let Some((bmin, bmax)) = planar.bbox {
            if bmax.y - bmin.y > 1.0 {
                let ax = analysis.dir_to_dim[1];
                if analysis.has_height || ax != DimAxis::Height {
                    y_bands.push(Band {
                        min: bmin.y,
                        max: bmax.y,
                        target_span: ((bmax.y - bmin.y) * (target_for(ax) / orig_for(ax))).max(2.0),
                        priority: 1,
                    });
                }
            }
        }
    }

    let warp_x = PiecewiseAxisMap::from_bands(&x_bands);
    let warp_y = PiecewiseAxisMap::from_bands(&y_bands);

    // Reconstruct a fresh Document from the clean baseline snapshot
    let mut out_doc = Document::new();
    out_doc.segments = source.snapshot.segments.clone();
    out_doc.guides = source.snapshot.guides.clone();
    out_doc.bezier_paths = source.snapshot.bezier_paths.clone();
    out_doc.dimensions = source.snapshot.dimensions.clone();
    out_doc.fills = source.snapshot.fills.clone();
    out_doc.texts = source.snapshot.texts.clone();
    out_doc.next_id = out_doc
        .segments
        .iter()
        .map(|s| s.id)
        .chain(out_doc.guides.iter().map(|g| g.id))
        .chain(out_doc.bezier_paths.iter().map(|b| b.id))
        .chain(out_doc.dimensions.iter().map(|d| d.id))
        .chain(out_doc.fills.iter().map(|f| f.id))
        .chain(out_doc.texts.iter().map(|t| t.id))
        .max()
        .unwrap_or(0)
        + 1;

    // Remove wooden dieboard segments temporarily (we'll re-fit it cleanly at the end if present!)
    if source.had_dieboard {
        out_doc.segments.retain(|s| {
            !is_auxiliary_segment(s)
                && source
                    .dieboard_group_id
                    .map_or(true, |gid| s.group_id != Some(gid))
        });
    }

    // Detect rigid interior cutouts (circles, carrying handles, windows, interior creases)
    let rigid_groups = find_rigid_interior_groups(&out_doc, planar, &warp_x, &warp_y);
    let mut rigid_seg_delta: HashMap<u64, Vec2> = HashMap::new();
    let mut rigid_bez_delta: HashMap<u64, Vec2> = HashMap::new();
    for g in &rigid_groups {
        for &sid in &g.seg_ids {
            rigid_seg_delta.insert(sid, Vec2::new(g.dx, g.dy));
        }
        for &bid in &g.bezier_ids {
            rigid_bez_delta.insert(bid, Vec2::new(g.dx, g.dy));
        }
    }

    // Center-preserving shift so the dieline stays visually centered around its original midpoint
    let orig_center = planar
        .bbox
        .map(|(a, b)| Vec2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y)))
        .unwrap_or(Vec2::ZERO);
    let mapped_center = planar
        .bbox
        .map(|(a, b)| {
            Vec2::new(
                0.5 * (warp_x.map(a.x) + warp_x.map(b.x)),
                0.5 * (warp_y.map(a.y) + warp_y.map(b.y)),
            )
        })
        .unwrap_or(Vec2::ZERO);
    let recenter = orig_center.sub(mapped_center);

    let lock_depth = bottom.as_ref().map(|b| {
        let (left, right, _) = b.panels[1];
        (warp_x.map(right) - warp_x.map(left)) * 0.5
    });
    let map_pt = |p: Vec2| -> Vec2 {
        let mut y = warp_y.map(p.y);
        if let (Some(b), Some(target)) = (&bottom, lock_depth) {
            let d = b.crease - p.y;
            if d > 0.0 {
                if let Some(&(_, _, shoulder)) = b.panels.iter().find(|&&(l,r,_)| p.x >= l && p.x <= r) {
                    // Keep the extension beyond the shoulder (tabs and radii) rigid.
                    y = warp_y.map(b.crease) - target * (d / shoulder).min(1.0) - (d - shoulder).max(0.0);
                }
            }
        }
        Vec2::new(warp_x.map(p.x) + recenter.x, y + recenter.y)
    };

    // 4. Warp all document entities
    for s in &mut out_doc.segments {
        if let Some(&d) = rigid_seg_delta.get(&s.id) {
            s.p1 = Vec2::new(s.p1.x + d.x + recenter.x, s.p1.y + d.y + recenter.y);
            s.p2 = Vec2::new(s.p2.x + d.x + recenter.x, s.p2.y + d.y + recenter.y);
        } else {
            s.p1 = map_pt(s.p1);
            s.p2 = map_pt(s.p2);
        }
    }

    for bp in &mut out_doc.bezier_paths {
        if let Some(&d) = rigid_bez_delta.get(&bp.id) {
            let delta = Vec2::new(d.x + recenter.x, d.y + recenter.y);
            for n in &mut bp.nodes {
                n.anchor = n.anchor.add(delta);
                if let Some(hi) = &mut n.handle_in {
                    *hi = hi.add(delta);
                }
                if let Some(ho) = &mut n.handle_out {
                    *ho = ho.add(delta);
                }
            }
        } else {
            for n in &mut bp.nodes {
                n.anchor = map_pt(n.anchor);
                if let Some(hi) = &mut n.handle_in {
                    *hi = map_pt(*hi);
                }
                if let Some(ho) = &mut n.handle_out {
                    *ho = map_pt(*ho);
                }
            }
        }
    }

    for f in &mut out_doc.fills {
        for pt in &mut f.polygon {
            *pt = map_pt(*pt);
        }
    }

    for t in &mut out_doc.texts {
        t.pos = map_pt(t.pos);
    }

    for g in &mut out_doc.guides {
        match &mut g.orientation {
            GuideOrientation::Horizontal(y) => *y = warp_y.map(*y) + recenter.y,
            GuideOrientation::Vertical(x) => *x = warp_x.map(*x) + recenter.x,
            GuideOrientation::Angled { origin, .. } => *origin = map_pt(*origin),
        }
    }

    for d in &mut out_doc.dimensions {
        let old_e1 = d.p1.add(d.offset);
        let new_p1 = map_pt(d.p1);
        let new_p2 = map_pt(d.p2);
        let new_e1 = map_pt(old_e1);
        d.p1 = new_p1;
        d.p2 = new_p2;
        d.offset = new_e1.sub(new_p1);
        if let Some(tp) = &mut d.text_pos {
            *tp = map_pt(*tp);
        }
        if matches!(d.kind, crate::model::DimensionKind::Linear) {
            let new_len = d.p1.dist(d.p2);
            d.label = format!("{new_len:.1} mm");
        }
    }

    // 5. Post-warp structural constraint pass A: Enforce partial closure flap limits
    //    (A partial leaf flap attached via horizontal hinge to a 4-wall horizontal strip
    //     never exceeds half the width of the receiving perpendicular wall minus 1 mm.)
    if analysis.topology == BoxTopology::SleeveHorizontal && analysis.sleeve_wall_ids.len() >= 4 {
        let warped_planar = crate::planar::build_planar_graph_with_options(
            &out_doc,
            analysis
                .base_face_id
                .and_then(|bid| face_by_id(planar, bid))
                .map(|f| map_pt(f.centroid)),
            false,
        );
        let mut flap_y_edits: Vec<(PlanarFace, f64, f64)> = Vec::new(); // (face, anchor_y, scale)

        // Identify the 4-wall strip in the warped graph
        if let Some(w_base_id) = warped_planar.base_face_id {
            if let Some(w_base) = face_by_id(&warped_planar, w_base_id) {
                let raw_strip = collect_strip_along_axis(&warped_planar, w_base, true);
                let (strip_walls, _) =
                    split_glue_flaps_from_strip(&warped_planar, &raw_strip, w_base_id, true);
                let strip_set: HashSet<usize> = strip_walls.iter().copied().collect();

                if strip_walls.len() >= 4 {
                    for flap in &warped_planar.faces {
                        if strip_set.contains(&flap.id) {
                            continue;
                        }
                        let inc: Vec<_> = warped_planar
                            .hinges
                            .iter()
                            .filter(|h| h.face_a == flap.id || h.face_b == flap.id)
                            .collect();
                        if inc.len() != 1 || !is_hinge_horizontal(inc[0].p1, inc[0].p2) {
                            continue;
                        }
                        let h = inc[0];
                        let wall_id = if h.face_a == flap.id { h.face_b } else { h.face_a };
                        if !strip_set.contains(&wall_id) {
                            continue;
                        }
                        // Interlocking tabs must extend past half depth.
                        if bottom.as_ref().is_some_and(|b| {
                            (h.p1.y - warp_y.map(b.crease) - recenter.y).abs() < 0.5
                                && flap.centroid.y < h.p1.y
                        }) {
                            continue;
                        }
                        // Check if this flap was originally a FULL lid (~ orig_W or orig_L) vs a partial flap
                        let orig_flap_match = planar.faces.iter().find(|of| {
                            let mc = map_pt(of.centroid);
                            mc.dist(flap.centroid) < 3.0
                        });
                        if let Some(of) = orig_flap_match {
                            let ofh = face_h(of);
                            // Full tuck lid (height ≈ orig_W) should NOT be clamped to W/2!
                            if (ofh - orig_w).abs() <= (orig_w * 0.08).max(4.0)
                                && orig_w > 12.0
                            {
                                continue;
                            }
                        }

                        // Find perpendicular receiving walls adjacent to `wall_id` in the strip
                        let mut recv_widths: Vec<f64> = Vec::new();
                        for vh in &warped_planar.hinges {
                            if !is_hinge_vertical(vh.p1, vh.p2) {
                                continue;
                            }
                            let other = if vh.face_a == wall_id {
                                vh.face_b
                            } else if vh.face_b == wall_id {
                                vh.face_a
                            } else {
                                continue;
                            };
                            if strip_set.contains(&other) {
                                if let Some(rf) = face_by_id(&warped_planar, other) {
                                    recv_widths.push(face_w(rf));
                                }
                            }
                        }
                        if recv_widths.is_empty() {
                            continue;
                        }
                        let min_recv = recv_widths
                            .iter()
                            .copied()
                            .fold(f64::INFINITY, f64::min);
                        let cap = (min_recv * 0.5 - 1.0).max(5.0);
                        let cur_h = face_h(flap);
                        if cur_h > cap + 0.05 {
                            let anchor_y = 0.5 * (h.p1.y + h.p2.y);
                            flap_y_edits.push((flap.clone(), anchor_y, cap / cur_h));
                        }
                    }
                }
            }
        }

        if !flap_y_edits.is_empty() {
            let map_flap_pt = |pt: Vec2| -> Vec2 {
                for (face, anchor_y, scale) in &flap_y_edits {
                    if point_belongs_to_face(pt, face, 0.35) {
                        return Vec2::new(pt.x, anchor_y + (pt.y - anchor_y) * scale);
                    }
                }
                pt
            };
            for s in &mut out_doc.segments {
                s.p1 = map_flap_pt(s.p1);
                s.p2 = map_flap_pt(s.p2);
            }
            for bp in &mut out_doc.bezier_paths {
                for n in &mut bp.nodes {
                    n.anchor = map_flap_pt(n.anchor);
                    if let Some(hi) = &mut n.handle_in {
                        *hi = map_flap_pt(*hi);
                    }
                    if let Some(ho) = &mut n.handle_out {
                        *ho = map_flap_pt(*ho);
                    }
                }
            }
        }
    }

    // 5b. Post-warp structural constraint pass for Tray / Mailer boxes (e.g. #150010 / FEFCO 0427):
    //     Corner dust flaps hinged to the side walls of BASE (e.g. Solapa-sup-5, Solapa-sup-9,
    //     Solapa-inf-3, Solapa-inf-5) fold across the BASE width and must NEVER exceed half of Ancho!
    if analysis.topology == BoxTopology::Tray {
        let warped_planar = crate::planar::build_planar_graph_with_options(
            &out_doc,
            analysis
                .base_face_id
                .and_then(|bid| face_by_id(planar, bid))
                .map(|f| map_pt(f.centroid)),
            false,
        );
        if let Some(w_base_id) = warped_planar.base_face_id {
            if let Some(w_base) = face_by_id(&warped_planar, w_base_id) {
                let base_w = face_w(w_base);
                let base_h = face_h(w_base);
                let mut v_side_walls: HashSet<usize> = HashSet::new();
                let mut h_side_walls: HashSet<usize> = HashSet::new();
                for h in &warped_planar.hinges {
                    let other = if h.face_a == w_base_id {
                        h.face_b
                    } else if h.face_b == w_base_id {
                        h.face_a
                    } else {
                        continue;
                    };
                    if is_hinge_vertical(h.p1, h.p2) {
                        v_side_walls.insert(other);
                    } else if is_hinge_horizontal(h.p1, h.p2) {
                        h_side_walls.insert(other);
                    }
                }

                // (face, is_y_axis, anchor_coord, scale)
                let mut corner_flap_edits: Vec<(PlanarFace, bool, f64, f64)> = Vec::new();
                for flap in &warped_planar.faces {
                    if flap.id == w_base_id
                        || v_side_walls.contains(&flap.id)
                        || h_side_walls.contains(&flap.id)
                    {
                        continue;
                    }
                    let inc: Vec<_> = warped_planar
                        .hinges
                        .iter()
                        .filter(|h| h.face_a == flap.id || h.face_b == flap.id)
                        .collect();
                    if inc.len() != 1 {
                        continue;
                    }
                    let h = inc[0];
                    let wall_id = if h.face_a == flap.id { h.face_b } else { h.face_a };

                    // Leaf flap hinged horizontally to a left/right wall of BASE -> folds across base_w
                    if is_hinge_horizontal(h.p1, h.p2) && v_side_walls.contains(&wall_id) {
                        let cap = (base_w * 0.5).max(5.0);
                        let cur_h = face_h(flap);
                        if cur_h > cap + 0.05 {
                            let anchor_y = 0.5 * (h.p1.y + h.p2.y);
                            corner_flap_edits.push((flap.clone(), true, anchor_y, cap / cur_h));
                        }
                    } else if is_hinge_vertical(h.p1, h.p2) && h_side_walls.contains(&wall_id) {
                        // Symmetric 90°-rotated mailer: leaf flap hinged vertically to a top/bottom wall of BASE
                        let cap = (base_h * 0.5).max(5.0);
                        let cur_w = face_w(flap);
                        if cur_w > cap + 0.05 {
                            let anchor_x = 0.5 * (h.p1.x + h.p2.x);
                            corner_flap_edits.push((flap.clone(), false, anchor_x, cap / cur_w));
                        }
                    }
                }

                if !corner_flap_edits.is_empty() {
                    let map_corner_flap_pt = |pt: Vec2| -> Vec2 {
                        for (face, is_y, anchor, scale) in &corner_flap_edits {
                            if point_belongs_to_face(pt, face, 0.35) {
                                return if *is_y {
                                    Vec2::new(pt.x, anchor + (pt.y - anchor) * scale)
                                } else {
                                    Vec2::new(anchor + (pt.x - anchor) * scale, pt.y)
                                };
                            }
                        }
                        pt
                    };
                    for s in &mut out_doc.segments {
                        s.p1 = map_corner_flap_pt(s.p1);
                        s.p2 = map_corner_flap_pt(s.p2);
                    }
                    for bp in &mut out_doc.bezier_paths {
                        for n in &mut bp.nodes {
                            n.anchor = map_corner_flap_pt(n.anchor);
                            if let Some(hi) = &mut n.handle_in {
                                *hi = map_corner_flap_pt(*hi);
                            }
                            if let Some(ho) = &mut n.handle_out {
                                *ho = map_corner_flap_pt(*ho);
                            }
                        }
                    }
                }
            }
        }
    }

    // 6. Post-warp structural constraint pass B: Preserve oblique hinge slopes
    //    (e.g. 45° automatic-bottom folds keep exact original planar slope via shared horizontal shear
    //     holding the horizontal body attachment hinge fixed!)
    if !analysis.oblique_hinge_slopes.is_empty() {
        let warped_planar = crate::planar::build_planar_graph_with_options(&out_doc, None, false);
        let mut shear_edits: Vec<(PlanarFace, f64, f64)> = Vec::new(); // (face, anchor_y, shear)

        for &(orig_fa, orig_fb, orig_slope) in &analysis.oblique_hinge_slopes {
            let (Some(ofa), Some(ofb)) = (face_by_id(planar, orig_fa), face_by_id(planar, orig_fb))
            else {
                continue;
            };
            let mca = map_pt(ofa.centroid);
            let mcb = map_pt(ofb.centroid);
            // Find matching oblique hinge in warped_planar
            let Some(wh) = warped_planar.hinges.iter().find(|h| {
                let (Some(fa), Some(fb)) = (
                    face_by_id(&warped_planar, h.face_a),
                    face_by_id(&warped_planar, h.face_b),
                ) else {
                    return false;
                };
                let direct = fa.centroid.dist(mca) < 12.0 && fb.centroid.dist(mcb) < 12.0;
                let swapped = fa.centroid.dist(mcb) < 12.0 && fb.centroid.dist(mca) < 12.0;
                direct || swapped
            }) else {
                continue;
            };
            let dx = wh.p2.x - wh.p1.x;
            let dy = wh.p2.y - wh.p1.y;
            if dy.abs() < 1.0 || (dx - orig_slope * dy).abs() < 1e-4 {
                continue;
            }
            let (Some(wfa), Some(wfb)) = (
                face_by_id(&warped_planar, wh.face_a),
                face_by_id(&warped_planar, wh.face_b),
            ) else {
                continue;
            };
            // Find horizontal attachment hinge linking either face of the pair to the main body
            let attachment = warped_planar.hinges.iter().find(|g| {
                g.id != wh.id
                    && is_hinge_horizontal(g.p1, g.p2)
                    && (g.face_a == wfa.id
                        || g.face_b == wfa.id
                        || g.face_a == wfb.id
                        || g.face_b == wfb.id)
            });
            let Some(att) = attachment else {
                continue;
            };
            let anchor_y = 0.5 * (att.p1.y + att.p2.y);
            let shear = (orig_slope * dy - dx) / dy;
            if shear.is_finite() && shear.abs() < 4.0 {
                shear_edits.push((wfa.clone(), anchor_y, shear));
                shear_edits.push((wfb.clone(), anchor_y, shear));
            }
        }

        if !shear_edits.is_empty() {
            let map_shear_pt = |pt: Vec2| -> Vec2 {
                for (face, anchor_y, shear) in &shear_edits {
                    if point_belongs_to_face(pt, face, 0.35) {
                        return Vec2::new(pt.x + shear * (pt.y - anchor_y), pt.y);
                    }
                }
                pt
            };
            for s in &mut out_doc.segments {
                s.p1 = map_shear_pt(s.p1);
                s.p2 = map_shear_pt(s.p2);
            }
            for bp in &mut out_doc.bezier_paths {
                for n in &mut bp.nodes {
                    n.anchor = map_shear_pt(n.anchor);
                    if let Some(hi) = &mut n.handle_in {
                        *hi = map_shear_pt(*hi);
                    }
                    if let Some(ho) = &mut n.handle_out {
                        *ho = map_shear_pt(*ho);
                    }
                }
            }
        }
    }

    // 7. Re-fit wooden dieboard automatically if the document originally had one!
    let mut new_dieboard_gid = None;
    if source.had_dieboard {
        if let Ok(res) =
            geometry::add_dieboard_template(&mut out_doc, &geometry::DieboardParams::default(), None)
        {
            new_dieboard_gid = Some(res.group_id);
        }
    }

    let mapped_base_centroid = analysis
        .base_face_id
        .and_then(|bid| face_by_id(planar, bid))
        .map(|f| map_pt(f.centroid));

    let map_pin = |pin: Option<ParamAxisPin>| -> Option<ParamAxisPin> {
        pin.map(|p| ParamAxisPin {
            face_centroid: map_pt(p.face_centroid),
            is_vertical: p.is_vertical,
            cross_ratio: p.cross_ratio,
        })
    };
    let mapped_overrides = ParamAxisOverrides {
        width: map_pin(analysis.axis_overrides.width),
        length: map_pin(analysis.axis_overrides.length),
        height: map_pin(analysis.axis_overrides.height),
    };

    out_doc.mark_changed();
    Ok(ParametricResizeResult {
        doc: out_doc,
        new_dieboard_group_id: new_dieboard_gid,
        mapped_base_centroid,
        mapped_overrides,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StrokeKind;
    use crate::planar::build_planar_graph;
    use crate::templates::{
        generate_b1_box, generate_b1_sin_retranqueos, generate_tray, generate_tuck_box, B1Params,
        TrayParams, TuckBoxParams,
    };

    fn make_source(doc: &Document) -> ParametricSource {
        let planar = build_planar_graph(doc, None);
        let analysis = analyze_dieline(&planar);
        ParametricSource {
            snapshot: doc.snapshot(),
            planar,
            analysis,
            dieboard_group_id: None,
            had_dieboard: false,
            last_applied_revision: doc.revision,
        }
    }

    #[test]
    fn interlocking_bottom_tracks_second_panel_without_trimming_tabs() {
        let mut doc = Document::new();
        let mut edge = |a: (f64, f64), b: (f64, f64), kind| {
            doc.add_segment(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), kind, None, None);
        };
        use StrokeKind::{Cut, Fold};
        for i in 0..=4 {
            let x = i as f64 * 80.0;
            edge((x, 0.), (x, 150.), if i == 0 || i == 4 { Cut } else { Fold });
            if i < 4 {
                edge((x, 150.), (x + 80., 150.), Cut);
                edge((x, 0.), (x + 80., 0.), Fold);
            }
        }
        let profile = [
            (0.,0.),(1.,-56.),(28.,-56.),(28.,-40.),(52.,-40.),(52.,-56.),(79.,-56.),(80.,0.),
            (120.,-28.),(120.,-38.),(159.,-38.),(160.,0.),
            (188.,-40.),(188.,-56.),(212.,-56.),(212.,-40.),(240.,0.),
            (241.,-38.),(280.,-38.),(280.,-28.),(320.,0.),
        ];
        for pair in profile.windows(2) {
            edge(pair[0], pair[1], Cut);
        }
        let src = make_source(&doc);
        for (w, l) in [(97.,97.), (64.,122.), (105.,73.)] {
            let out = resize_document_parametric(&src, w, l, 201.9).unwrap().doc;
            let graph = build_planar_graph(&out, None);
            assert_eq!(graph.faces.len(), 8);
            let analysis = analyze_dieline(&graph);
            let b = lock_bottom(&graph, &analysis.sleeve_wall_ids).unwrap();
            let (left, right, _) = b.panels[1];
            assert!((right - left - l).abs() < 1e-6);
            for (_, _, d) in b.panels {
                assert!((d - l * 0.5).abs() < 1e-6);
            }
            assert!((b.crease - graph.bbox.unwrap().0.y - l * 0.5 - 16.).abs() < 1e-6);
        }
    }

    #[test]
    fn test_parametric_b1_box_preserves_glue_flap_and_clamps_flaps() {
        let doc = generate_b1_box(&B1Params {
            length_mm: 300.0,
            width_mm: 200.0,
            height_mm: 150.0,
            glue_tab_mm: 30.0,
            ..Default::default()
        });
        let src = make_source(&doc);
        assert_eq!(src.analysis.topology, BoxTopology::SleeveHorizontal);
        assert!((src.analysis.width_mm - 200.0).abs() < 1.0);
        assert!((src.analysis.length_mm - 300.0).abs() < 1.0);
        assert!((src.analysis.height_mm - 150.0).abs() < 1.0);
        assert_eq!(src.analysis.glue_flap_ids.len(), 1);

        // Resize to Ancho=140, Largo=380, Alto=110
        let res = resize_document_parametric(&src, 140.0, 380.0, 110.0).unwrap();
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let a2 = analyze_dieline(&p2);
        assert!((a2.width_mm - 140.0).abs() < 1.0, "got width {}", a2.width_mm);
        assert!((a2.length_mm - 380.0).abs() < 1.0, "got length {}", a2.length_mm);
        assert!((a2.height_mm - 110.0).abs() < 1.0, "got height {}", a2.height_mm);

        // Glue flap must remain rigid ~30 mm
        let glue_id = *a2.glue_flap_ids.iter().next().expect("glue flap must exist");
        let gf = face_by_id(&p2, glue_id).unwrap();
        assert!((face_w(gf) - 30.0).abs() < 1.0, "glue flap width distorted: {}", face_w(gf));

        // Top & bottom flaps must not exceed min(140, 380)/2 - 1 = 69 mm
        for f in &p2.faces {
            if !a2.sleeve_wall_ids.contains(&f.id) && !a2.glue_flap_ids.contains(&f.id) {
                assert!(
                    face_h(f) <= 70.0,
                    "flap height {} exceeded half-width limit",
                    face_h(f)
                );
            }
        }
    }

    #[test]
    fn test_parametric_b1_sin_retranqueos_swap_width_gt_length() {
        let doc = generate_b1_sin_retranqueos(200.0, 300.0, 150.0);
        let src = make_source(&doc);
        assert_eq!(src.analysis.topology, BoxTopology::SleeveHorizontal);
        assert!((src.analysis.width_mm - 200.0).abs() < 0.5);
        assert!((src.analysis.length_mm - 300.0).abs() < 0.5);
        assert!((src.analysis.height_mm - 150.0).abs() < 0.5);

        // Resize so W=260, L=220, H=180
        let res = resize_document_parametric(&src, 260.0, 220.0, 180.0).unwrap();
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let a2 = analyze_dieline(&p2);
        // After re-analysis, min/max spans should be 220 & 260 and height 180
        assert!((a2.width_mm - 220.0).abs() < 1.0);
        assert!((a2.length_mm - 260.0).abs() < 1.0);
        assert!((a2.height_mm - 180.0).abs() < 1.0);
    }

    #[test]
    fn test_parametric_tray_preserves_base_and_scales_all_four_walls() {
        let doc = generate_tray(&TrayParams {
            length_mm: 260.0,
            width_mm: 180.0,
            height_mm: 55.0,
            ear_mm: 28.0,
        });
        let src = make_source(&doc);
        assert_eq!(src.analysis.topology, BoxTopology::Tray);
        assert!((src.analysis.width_mm - 180.0).abs() < 0.5);
        assert!((src.analysis.length_mm - 260.0).abs() < 0.5);
        assert!((src.analysis.height_mm - 55.0).abs() < 0.5);

        let res = resize_document_parametric(&src, 150.0, 320.0, 80.0).unwrap();
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let a2 = analyze_dieline(&p2);
        assert_eq!(a2.topology, BoxTopology::Tray);
        assert!((a2.width_mm - 150.0).abs() < 1.0, "got width {}", a2.width_mm);
        assert!((a2.length_mm - 320.0).abs() < 1.0, "got length {}", a2.length_mm);
        assert!((a2.height_mm - 80.0).abs() < 1.0, "got height {}", a2.height_mm);
    }

    #[test]
    fn test_parametric_tuck_box_lid_follows_width_and_tuck_stays_rigid() {
        let doc = generate_tuck_box(&TuckBoxParams {
            length_mm: 120.0,
            width_mm: 60.0,
            height_mm: 180.0,
            tuck_mm: 20.0,
            glue_tab_mm: 15.0,
        });
        let src = make_source(&doc);
        assert_eq!(src.analysis.topology, BoxTopology::SleeveHorizontal);
        assert!((src.analysis.width_mm - 60.0).abs() < 0.5);
        assert!((src.analysis.length_mm - 120.0).abs() < 0.5);
        assert!((src.analysis.height_mm - 180.0).abs() < 0.5);

        // Increase width from 60 -> 90, length 120 -> 150, height 180 -> 200
        let res = resize_document_parametric(&src, 90.0, 150.0, 200.0).unwrap();
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let a2 = analyze_dieline(&p2);
        assert!((a2.width_mm - 90.0).abs() < 1.0);
        assert!((a2.length_mm - 150.0).abs() < 1.0);
        assert!((a2.height_mm - 200.0).abs() < 1.0);

        // Verify total vertical blank height grew by: +20 (H: 180->200) + 2*(+30) (top & bottom lids: 60->90)
        // while the two 20 mm tuck tongues stayed rigidly 20 mm each!
        let (b1_min, b1_max) = src.planar.bbox.unwrap();
        let (b2_min, b2_max) = p2.bbox.unwrap();
        let orig_total_h = b1_max.y - b1_min.y; // 180 + 2*60 + 2*20 = 340
        let new_total_h = b2_max.y - b2_min.y;  // 200 + 2*90 + 2*20 = 420
        assert!(
            (orig_total_h - 340.0).abs() < 1.0 && (new_total_h - 420.0).abs() < 2.0,
            "Expected total H 340 -> 420 (rigid tucks), got {orig_total_h:.1} -> {new_total_h:.1}"
        );
    }

    #[test]
    fn test_parametric_preserves_interior_hole_rigidly() {
        let mut doc = generate_b1_sin_retranqueos(200.0, 300.0, 150.0);
        let planar0 = build_planar_graph(&doc, None);
        let base_center = face_by_id(&planar0, planar0.base_face_id.unwrap())
            .unwrap()
            .centroid;
        // Add a 20 mm radius circle (40x40 mm hole) inside the BASE panel
        let hole_ids = geometry::add_circle(&mut doc, base_center, 20.0, StrokeKind::Cut, None).unwrap();

        let src = make_source(&doc);
        let res = resize_document_parametric(&src, 150.0, 450.0, 100.0).unwrap();

        // Measure the hole segments after drastic aspect-ratio change: must stay 40 x 40 mm!
        let mut hmin = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut hmax = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for s in &res.doc.segments {
            if hole_ids.contains(&s.id) {
                hmin.x = hmin.x.min(s.p1.x).min(s.p2.x);
                hmin.y = hmin.y.min(s.p1.y).min(s.p2.y);
                hmax.x = hmax.x.max(s.p1.x).max(s.p2.x);
                hmax.y = hmax.y.max(s.p1.y).max(s.p2.y);
            }
        }
        assert!(
            ((hmax.x - hmin.x) - 40.0).abs() < 0.5 && ((hmax.y - hmin.y) - 40.0).abs() < 0.5,
            "Interior circle must stay rigidly 40x40 mm, got {:.2}x{:.2}",
            hmax.x - hmin.x,
            hmax.y - hmin.y
        );
    }

    #[test]
    fn test_parametric_preserves_45deg_auto_bottom_oblique_hinge_and_refits_dieboard() {
        // 4-panel body strip (200, 100, 200, 100) x H=120 with a 45° automatic-bottom flap pair on panel 0
        let mut doc = Document::new();
        let xs = [0.0, 200.0, 300.0, 500.0, 600.0];
        let h = 120.0;
        // Body top/bottom/verticals
        doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[4], 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(xs[0], h), Vec2::new(xs[4], h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[0], h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(xs[4], 0.0), Vec2::new(xs[4], h), StrokeKind::Cut, None, None);
        for i in 1..4 {
            doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], h), StrokeKind::Fold, None, None);
        }
        // Replace bottom of panel 0 (0..200) with a Fold hinge and two bottom triangles joined by a 45° Fold
        doc.segments.retain(|s| !((s.p1.y.abs() < 0.1 && s.p2.y.abs() < 0.1) && s.p1.x.min(s.p2.x) < 1.0));
        doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[1], 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(xs[1], 0.0), Vec2::new(xs[4], 0.0), StrokeKind::Cut, None, None);
        let flap_d = 50.0;
        // Outer boundary of bottom auto-flap: (0,0)->(0,-50)->(200,-50)->(200,0) with 45° fold from (0,0) to (50,-50)
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -flap_d), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -flap_d), Vec2::new(200.0, -flap_d), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(200.0, -flap_d), Vec2::new(200.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(flap_d, -flap_d), StrokeKind::Fold, None, None);

        // Also add wooden dieboard
        let db = geometry::add_dieboard_template(&mut doc, &geometry::DieboardParams::default(), None).unwrap();
        let planar = build_planar_graph(&doc, None);
        let analysis = analyze_dieline(&planar);
        assert!(!analysis.oblique_hinge_slopes.is_empty(), "45° hinge must be detected");
        let src = ParametricSource {
            snapshot: doc.snapshot(),
            planar,
            analysis,
            dieboard_group_id: Some(db.group_id),
            had_dieboard: true,
            last_applied_revision: doc.revision,
        };

        // Stretch L from 200 -> 340 while shrinking W from 100 -> 80
        let res = resize_document_parametric(&src, 80.0, 340.0, 120.0).unwrap();
        assert!(res.new_dieboard_group_id.is_some(), "Dieboard should be auto-refitted");
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let oblique = p2
            .hinges
            .iter()
            .find(|hg| (hg.p2.x - hg.p1.x).abs() > 5.0 && (hg.p2.y - hg.p1.y).abs() > 5.0)
            .expect("Oblique 45° hinge should survive resize");
        let slope = (oblique.p2.x - oblique.p1.x) / (oblique.p2.y - oblique.p1.y);
        assert!(
            (slope.abs() - 1.0).abs() < 0.05,
            "45° automatic-bottom hinge must preserve slope ±1.0, got {slope:.3}"
        );
    }

    #[test]
    fn test_parametric_mailer_150010_dimensions_and_corner_flaps_half_width() {
        // Reproduces #150010 mailer box layout:
        // Middle strip (5 panels): A1(100) | A2(180) | A3(100) | BASE(180) | A7(100), height = 315.1
        // Top/bottom walls on BASE: height = 100
        // 4 corner dust flaps on A3 and A7 (Solapa-sup-5, Solapa-sup-9, Solapa-inf-3, Solapa-inf-5): height = 90
        let mut doc = Document::new();
        let w = 180.0;
        let l = 315.1;
        let h = 100.0;
        let xs = [0.0, h, h + w, 2.0 * h + w, 2.0 * h + 2.0 * w, 3.0 * h + 2.0 * w];

        // 5-panel horizontal body strip
        for i in 0..5 {
            let x0 = xs[i];
            let x1 = xs[i + 1];
            let top_kind = if i >= 2 { StrokeKind::Fold } else { StrokeKind::Cut };
            let bot_kind = if i >= 2 { StrokeKind::Fold } else { StrokeKind::Cut };
            doc.add_segment(Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), bot_kind, None, None);
            doc.add_segment(Vec2::new(x0, l), Vec2::new(x1, l), top_kind, None, None);
        }
        doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[0], l), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(xs[5], 0.0), Vec2::new(xs[5], l), StrokeKind::Cut, None, None);
        for i in 1..5 {
            doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], l), StrokeKind::Fold, None, None);
        }

        // Top & bottom walls on BASE (panel 3: xs[3]..xs[4]), depth = h = 100
        let bx0 = xs[3];
        let bx1 = xs[4];
        for (y0, y1) in [(l, l + h), (0.0, -h)] {
            doc.add_segment(Vec2::new(bx0, y0), Vec2::new(bx0, y1), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(bx0, y1), Vec2::new(bx1, y1), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(bx1, y1), Vec2::new(bx1, y0), StrokeKind::Cut, None, None);
        }

        // 4 corner dust flaps on A3 (panel 2) and A7 (panel 4), initial height = 85 (<= 180/2 = 90)
        for panel in [2usize, 4usize] {
            let px0 = xs[panel] + 1.0;
            let px1 = xs[panel + 1] - 1.0;
            for (y0, y1) in [(l, l + 85.0), (0.0, -85.0)] {
                doc.add_segment(Vec2::new(px0, y0), Vec2::new(px0, y1), StrokeKind::Cut, None, None);
                doc.add_segment(Vec2::new(px0, y1), Vec2::new(px1, y1), StrokeKind::Cut, None, None);
                doc.add_segment(Vec2::new(px1, y1), Vec2::new(px1, y0), StrokeKind::Cut, None, None);
            }
        }

        // Set BASE explicitly on panel 3 (xs[3]..xs[4], 0..l)
        let base_pt = Vec2::new(0.5 * (bx0 + bx1), 0.5 * l);
        let planar = build_planar_graph(&doc, Some(base_pt));
        let analysis = analyze_dieline(&planar);
        assert_eq!(analysis.topology, BoxTopology::Tray, "Mailer box must be detected as Tray/Floor BASE");
        assert!((analysis.width_mm - 180.0).abs() < 0.5, "Ancho must be 180, got {}", analysis.width_mm);
        assert!((analysis.length_mm - 315.1).abs() < 0.5, "Largo must be 315.1, got {}", analysis.length_mm);
        assert!((analysis.height_mm - 100.0).abs() < 0.5, "Alto must be 100, got {}", analysis.height_mm);

        let src = ParametricSource {
            snapshot: doc.snapshot(),
            planar,
            analysis,
            dieboard_group_id: None,
            had_dieboard: false,
            last_applied_revision: doc.revision,
        };

        // Shrink Ancho to 120 (half = 60 mm!) and increase Alto to 130 mm!
        // The 4 corner dust flaps on A3/A7 MUST be clamped to <= 60 mm, while BASE walls reach 130 mm!
        let res = resize_document_parametric(&src, 120.0, 340.0, 130.0).unwrap();
        let p2 = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let a2 = analyze_dieline(&p2);
        assert!((a2.width_mm - 120.0).abs() < 1.0, "Resized Ancho must be 120, got {}", a2.width_mm);
        assert!((a2.length_mm - 340.0).abs() < 1.0, "Resized Largo must be 340, got {}", a2.length_mm);
        assert!((a2.height_mm - 130.0).abs() < 1.0, "Resized Alto must be 130, got {}", a2.height_mm);

        // Verify all 4 corner flaps (leaf faces hinged horizontally to A3/A7) have height <= Ancho/2 = 60.0 mm
        let b2_id = p2.base_face_id.unwrap();
        let side_walls: HashSet<usize> = p2
            .hinges
            .iter()
            .filter(|hg| is_hinge_vertical(hg.p1, hg.p2) && (hg.face_a == b2_id || hg.face_b == b2_id))
            .map(|hg| if hg.face_a == b2_id { hg.face_b } else { hg.face_a })
            .collect();
        let mut checked_flaps = 0usize;
        for f in &p2.faces {
            let inc: Vec<_> = p2.hinges.iter().filter(|hg| hg.face_a == f.id || hg.face_b == f.id).collect();
            if inc.len() == 1 && is_hinge_horizontal(inc[0].p1, inc[0].p2) {
                let wall = if inc[0].face_a == f.id { inc[0].face_b } else { inc[0].face_a };
                if side_walls.contains(&wall) {
                    checked_flaps += 1;
                    assert!(
                        face_h(f) <= 60.5,
                        "Corner dust flap height {:.2} exceeded half of Ancho (60.0 mm)",
                        face_h(f)
                    );
                }
            }
        }
        assert_eq!(checked_flaps, 4, "Should have verified all 4 corner dust flaps");
    }

    #[test]
    fn test_inputs_always_match_principal_cotas_exact_on_asymmetric_mailer() {
        // Reproduces exact real-world #150010 asymmetric wall depths:
        // BASE = 202.1 x 315.0, A3 (left) = 61.9, A7 (right) = 60.4, top/bottom walls = 62.2
        let mut doc = Document::new();
        let w = 202.1;
        let l = 315.0;
        let h_left = 61.9;
        let h_right = 60.4;
        let h_tb = 62.2;
        let xs = [0.0, h_left, h_left + w, 2.0 * h_left + w, 2.0 * h_left + 2.0 * w, 2.0 * h_left + 2.0 * w + h_right];

        for i in 0..5 {
            let x0 = xs[i];
            let x1 = xs[i + 1];
            let k = if i == 3 { StrokeKind::Fold } else { StrokeKind::Cut };
            doc.add_segment(Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), k, None, None);
            doc.add_segment(Vec2::new(x0, l), Vec2::new(x1, l), k, None, None);
        }
        doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[0], l), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(xs[5], 0.0), Vec2::new(xs[5], l), StrokeKind::Cut, None, None);
        for i in 1..5 {
            doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], l), StrokeKind::Fold, None, None);
        }
        let bx0 = xs[3];
        let bx1 = xs[4];
        for (y0, y1) in [(l, l + h_tb), (0.0, -h_tb)] {
            doc.add_segment(Vec2::new(bx0, y0), Vec2::new(bx0, y1), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(bx0, y1), Vec2::new(bx1, y1), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(bx1, y1), Vec2::new(bx1, y0), StrokeKind::Cut, None, None);
        }

        let base_pt = Vec2::new(0.5 * (bx0 + bx1), 0.5 * l);
        let planar = build_planar_graph(&doc, Some(base_pt));
        let analysis = analyze_dieline(&planar);
        let cotas = crate::renderer_2d::collect_visible_auto_dims(
            &planar,
            crate::renderer_2d::DimsMode::Principales,
            12.0,
        );
        let labels: Vec<String> = cotas.iter().map(|c| c.label.clone()).collect();
        assert!(labels.contains(&format!("{:.1} mm", analysis.width_mm)), "Ancho {} not in {:?}", analysis.width_mm, labels);
        assert!(labels.contains(&format!("{:.1} mm", analysis.length_mm)), "Largo {} not in {:?}", analysis.length_mm, labels);
        assert!(labels.contains(&format!("{:.1} mm", analysis.height_mm)), "Alto {} not in {:?}", analysis.height_mm, labels);
        assert!((analysis.height_mm - 61.9).abs() < 0.05, "Alto must match A3 cota 61.9, got {}", analysis.height_mm);
    }

    #[test]
    fn test_pick_face_axis_and_manual_overrides_resize() {
        let doc = generate_tray(&TrayParams {
            width_mm: 120.0,
            length_mm: 240.0,
            height_mm: 50.0,
            ear_mm: 25.0,
        });
        let planar = build_planar_graph(&doc, None);
        let base_id = planar.base_face_id.expect("tray must have BASE");
        let base = face_by_id(&planar, base_id).unwrap();
        let cx = (base.bbox_min.x + base.bbox_max.x) * 0.5;
        let cy = (base.bbox_min.y + base.bbox_max.y) * 0.5;
        let bw = face_w(base);
        let bh = face_h(base);

        // Point close to the vertical center axis -> picks vertical span
        let (fid_v, is_v, span_v, _) =
            pick_face_axis_at_point(&planar, Vec2::new(cx + 2.0, cy + bh * 0.30)).unwrap();
        assert_eq!(fid_v, base_id);
        assert!(is_v, "Point near vertical axis must select vertical span");
        assert!((span_v - bh).abs() < 0.1);

        // Point close to the horizontal center axis -> picks horizontal span
        let (fid_h, is_v_h, span_h, _) =
            pick_face_axis_at_point(&planar, Vec2::new(cx + bw * 0.30, cy + 2.0)).unwrap();
        assert_eq!(fid_h, base_id);
        assert!(!is_v_h, "Point near horizontal axis must select horizontal span");
        assert!((span_h - bw).abs() < 0.1);

        // Pin Ancho to the longer horizontal axis (240 mm) and verify override swaps Ancho/Largo
        let mut overrides = ParamAxisOverrides::default();
        overrides.set(
            DimAxis::Width,
            Some(ParamAxisPin {
                face_centroid: base.centroid,
                is_vertical: false,
                cross_ratio: 0.5,
            }),
        );
        let analysis = analyze_dieline_with_overrides(&planar, &overrides);
        assert!((analysis.width_mm - bw).abs() < 0.2);
        assert!((analysis.length_mm - bh).abs() < 0.2);

        // Resizing Ancho from bw to 300.0 must scale the horizontal span to 300.0
        let src = ParametricSource {
            snapshot: doc.snapshot(),
            planar: planar.clone(),
            analysis: analysis.clone(),
            dieboard_group_id: None,
            had_dieboard: false,
            last_applied_revision: doc.revision,
        };
        let res = resize_document_parametric(&src, 300.0, bh, analysis.height_mm).unwrap();
        let post_planar = build_planar_graph(&res.doc, res.mapped_base_centroid);
        let post_analysis = analyze_dieline_with_overrides(&post_planar, &res.mapped_overrides);
        assert!(
            (post_analysis.width_mm - 300.0).abs() < 0.5,
            "Overridden Ancho should resize to 300 mm, got {}",
            post_analysis.width_mm
        );
        assert!(
            (post_analysis.length_mm - bh).abs() < 0.5,
            "Largo should stay {}, got {}",
            bh,
            post_analysis.length_mm
        );
    }
}
