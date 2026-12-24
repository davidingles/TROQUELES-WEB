use std::collections::{HashMap, HashSet, VecDeque};

use crate::fold_3d::{Transform3D, Vec3};
use crate::geometry::DIEBOARD_RGB;
use crate::model::{Document, Segment, StrokeKind, Vec2};
use crate::palletize::{
    PALLET_BOX_0_RGB, PALLET_BOX_90_RGB, PALLET_SAMPLE_RGB, PALLET_SLAT_RGB, PALLET_WOOD_RGB,
};

/// Returns `true` if the segment belongs to the wooden die-board template
/// (outer frame, carrying handle, or bottom gripper block).
#[inline]
pub fn is_dieboard_segment(s: &Segment) -> bool {
    matches!(
        s.stroke_color,
        // Also recognize the two orange colors used by older projects.
        Some(DIEBOARD_RGB) | Some([0xd9, 0x77, 0x06]) | Some([0xea, 0x58, 0x0c])
    )
}

/// Returns `true` if the segment belongs to a top-down palletization diagram
/// (pallet frame, slats, packed boxes, or box footprint reference rectangle).
#[inline]
pub fn is_pallet_segment(s: &Segment) -> bool {
    matches!(
        s.stroke_color,
        Some(PALLET_WOOD_RGB)
            | Some(PALLET_SLAT_RGB)
            | Some(PALLET_BOX_0_RGB)
            | Some(PALLET_BOX_90_RGB)
            | Some(PALLET_SAMPLE_RGB)
    )
}

/// Returns `true` if the segment is auxiliary (reference, dieboard or palletization)
/// and must be excluded from dieline face detection, 3D folding, and auto-cotas.
#[inline]
pub fn is_auxiliary_segment(s: &Segment) -> bool {
    s.kind == StrokeKind::Reference || is_dieboard_segment(s) || is_pallet_segment(s)
}

const WELD_EPS: f64 = 0.25;
const SPLIT_EPS: f64 = 0.20;
const MIN_SEG_LEN: f64 = 0.08;
const MIN_FACE_AREA_MM2: f64 = 2.0;

#[derive(Debug, Clone)]
pub struct PlanarFace {
    pub id: usize,
    pub label: String,
    pub polygon: Vec<Vec2>,
    /// Interior cutout loops (windows, handles, vents) strictly enclosed inside this face (no cardboard!).
    pub holes: Vec<Vec<Vec2>>,
    /// True if this closed region is a punched-out hole / waste island ("ojo / hembra / ventana")
    /// bounded purely by Cut edges — it has NO cardboard in 2D fills or 3D meshes and is NOT foldable.
    pub is_hole: bool,
    pub area_mm2: f64,
    pub centroid: Vec2,
    pub bbox_min: Vec2,
    pub bbox_max: Vec2,
}

#[derive(Debug, Clone)]
pub struct FoldHinge {
    pub id: usize,
    pub p1: Vec2,
    pub p2: Vec2,
    pub face_a: usize,
    pub face_b: usize,
    pub length_mm: f64,
}

#[derive(Debug, Clone)]
pub struct AutoDim {
    pub p1: Vec2,
    pub p2: Vec2,
    pub value_mm: f64,
    pub is_principal: bool,
    pub offset_mm: f64,
}

#[derive(Debug, Clone, Default)]
pub struct PlanarGraph {
    pub revision: u64,
    pub faces: Vec<PlanarFace>,
    pub hinges: Vec<FoldHinge>,
    pub base_face_id: Option<usize>,
    pub auto_dims: Vec<AutoDim>,
    // Rebuilding the graph on a document edit also invalidates the print mask.
    print_mask: std::sync::OnceLock<std::sync::Arc<[[Vec2; 3]]>>,
    pub bbox: Option<(Vec2, Vec2)>,
}

impl PlanarGraph {
    /// Recomputes planar subdivision ONLY if `doc.revision` changed.
    pub fn ensure_updated(&mut self, doc: &Document, preferred_base_pt: Option<Vec2>) {
        self.ensure_updated_with_auto_base(doc, preferred_base_pt, true);
    }

    /// Recomputes planar subdivision ONLY if `doc.revision` changed, with control over auto-picking BASE.
    pub fn ensure_updated_with_auto_base(
        &mut self,
        doc: &Document,
        preferred_base_pt: Option<Vec2>,
        auto_pick_base: bool,
    ) {
        if self.revision == doc.revision && self.revision != 0 {
            if auto_pick_base && self.base_face_id.is_none() && !self.faces.is_empty() {
                self.base_face_id = preferred_base_pt.and_then(|pt| self.face_at_point(pt))
                    .or_else(|| self.best_base());
                self.refresh_labels();
            }
            return;
        }
        *self = build_planar_graph_with_options(doc, preferred_base_pt, auto_pick_base);
    }

    pub fn print_triangles(&self) -> &[[Vec2; 3]] {
        self.print_mask.get_or_init(|| {
            let mut mask = Vec::new();
            for face in &self.faces {
                if face.is_hole || face.polygon.len() < 3 {
                    continue;
                }
                let (points, triangles) = crate::fold_3d::triangulate_ccw_with_holes(
                    &face.polygon, &face.holes,
                );
                mask.extend(triangles.into_iter().map(|tri| tri.map(|i| points[i])));
            }
            mask.into()
        })
    }

    pub fn solid_face_count(&self) -> usize {
        self.faces.iter().filter(|f| !f.is_hole).count()
    }

    fn best_base(&self) -> Option<usize> {
        let mut degree = vec![0usize; self.faces.len()];
        for hinge in &self.hinges {
            degree[hinge.face_a] += 1;
            degree[hinge.face_b] += 1;
        }
        let max_area = self
            .faces
            .iter()
            .filter(|f| !f.is_hole)
            .map(|f| f.area_mm2)
            .fold(1.0_f64, f64::max);
        let max_degree = degree.iter().copied().max().unwrap_or(1).max(1) as f64;
        let mut best = None;
        let mut best_score = -1.0;
        for face in &self.faces {
            if face.is_hole {
                continue;
            }
            let score = 0.55 * degree[face.id] as f64 / max_degree + 0.45 * face.area_mm2 / max_area;
            if score > best_score {
                best = Some(face.id);
                best_score = score;
            }
        }
        best
    }

    pub fn select_base_at(&mut self, pt: Vec2) -> Option<usize> {
        let hit = self.face_at_point(pt)?;
        self.base_face_id = Some(hit);
        self.refresh_labels();
        Some(hit)
    }

    pub fn face_at_point(&self, pt: Vec2) -> Option<usize> {
        // Check smaller solid faces first, excluding punched-out holes and interior cutout islands
        self.faces
            .iter()
            .filter(|f| {
                !f.is_hole
                    && pt.x >= f.bbox_min.x
                    && pt.x <= f.bbox_max.x
                    && pt.y >= f.bbox_min.y
                    && pt.y <= f.bbox_max.y
                    && point_in_polygon(pt, &f.polygon)
                    && !f.holes.iter().any(|h| point_in_polygon(pt, h))
            })
            .min_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
            .map(|f| f.id)
    }

    pub fn refresh_labels(&mut self) {
        if self.faces.is_empty() {
            return;
        }
        for f in &mut self.faces {
            if f.is_hole {
                f.label.clear();
            }
        }

        // 1. Group solid (non-hole) faces into horizontal bands (rows) by vertical overlap (top to bottom: +Y -> -Y)
        let mut order: Vec<usize> = (0..self.faces.len())
            .filter(|&i| !self.faces[i].is_hole)
            .collect();
        if order.is_empty() {
            return;
        }
        order.sort_by(|&a, &b| {
            let ca = self.faces[a].centroid;
            let cb = self.faces[b].centroid;
            cb.y.partial_cmp(&ca.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| ca.x.partial_cmp(&cb.x).unwrap_or(std::cmp::Ordering::Equal))
        });

        struct Row {
            min_y: f64,
            max_y: f64,
            avg_y: f64,
            indices: Vec<usize>,
        }
        let mut rows: Vec<Row> = Vec::new();

        for idx in order {
            let f = &self.faces[idx];
            let f_min_y = f.bbox_min.y;
            let f_max_y = f.bbox_max.y;
            let f_h = (f_max_y - f_min_y).max(1.0);
            let f_cy = f.centroid.y;

            let mut best_row: Option<usize> = None;
            let mut best_overlap = 0.0_f64;
            for (r_idx, row) in rows.iter().enumerate() {
                let row_h = (row.max_y - row.min_y).max(1.0);
                let ov = (f_max_y.min(row.max_y) - f_min_y.max(row.min_y)).max(0.0);
                let min_h = f_h.min(row_h);
                let max_h = f_h.max(row_h);
                if (ov >= min_h * 0.35 || (f_cy - row.avg_y).abs() <= max_h * 0.30) && ov >= best_overlap {
                    best_overlap = ov;
                    best_row = Some(r_idx);
                }
            }

            if let Some(r_idx) = best_row {
                let row = &mut rows[r_idx];
                row.min_y = row.min_y.min(f_min_y);
                row.max_y = row.max_y.max(f_max_y);
                let n = row.indices.len() as f64;
                row.avg_y = (row.avg_y * n + f_cy) / (n + 1.0);
                row.indices.push(idx);
            } else {
                rows.push(Row {
                    min_y: f_min_y,
                    max_y: f_max_y,
                    avg_y: f_cy,
                    indices: vec![idx],
                });
            }
        }

        // Sort rows top-to-bottom (highest Y first), and faces inside each row left-to-right (lowest X first)
        rows.sort_by(|a, b| b.avg_y.partial_cmp(&a.avg_y).unwrap_or(std::cmp::Ordering::Equal));
        for row in &mut rows {
            row.indices.sort_by(|&a, &b| {
                self.faces[a]
                    .centroid
                    .x
                    .partial_cmp(&self.faces[b].centroid.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        // 2. Identify main body row (row containing BASE, or row with largest total area)
        let main_row_idx = self
            .base_face_id
            .and_then(|bid| {
                rows.iter()
                    .position(|r| r.indices.iter().any(|&i| self.faces[i].id == bid))
            })
            .unwrap_or_else(|| {
                rows.iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| {
                        let aa: f64 = a.indices.iter().map(|&i| self.faces[i].area_mm2).sum();
                        let ab: f64 = b.indices.iter().map(|&i| self.faces[i].area_mm2).sum();
                        aa.partial_cmp(&ab).unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(idx, _)| idx)
                    .unwrap_or(0)
            });

        // 3. Assign coherent names:
        //    - Rows above main row -> Solapa-sup-1, Solapa-sup-2, ... (left to right)
        //    - Main row -> Solapa-pegado (if narrow edge glue tab), A1, A2/BASE, A3, A4... (correlative left to right)
        //    - Rows below main row -> Solapa-inf-1, Solapa-inf-2, ... (left to right)
        let mut sup_idx = 1usize;
        let mut inf_idx = 1usize;
        let mut main_col = 1usize;

        for (r_idx, row) in rows.iter().enumerate() {
            if rows.len() >= 2 && r_idx < main_row_idx {
                for &fi in &row.indices {
                    if Some(self.faces[fi].id) == self.base_face_id {
                        self.faces[fi].label = "BASE".to_string();
                    } else {
                        self.faces[fi].label = format!("Solapa-sup-{sup_idx}");
                        sup_idx += 1;
                    }
                }
            } else if rows.len() >= 2 && r_idx > main_row_idx {
                for &fi in &row.indices {
                    if Some(self.faces[fi].id) == self.base_face_id {
                        self.faces[fi].label = "BASE".to_string();
                    } else {
                        self.faces[fi].label = format!("Solapa-inf-{inf_idx}");
                        inf_idx += 1;
                    }
                }
            } else {
                // Main row: detect optional narrow glue tab at the left or right edge
                let n = row.indices.len();
                let mut glue_pos: Option<usize> = None;
                if n >= 3 {
                    let widths: Vec<f64> = row
                        .indices
                        .iter()
                        .map(|&fi| (self.faces[fi].bbox_max.x - self.faces[fi].bbox_min.x).max(0.1))
                        .collect();
                    let mut sorted_w = widths.clone();
                    sorted_w.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let median_w = sorted_w[sorted_w.len() / 2];

                    let first_id = self.faces[row.indices[0]].id;
                    let last_id = self.faces[row.indices[n - 1]].id;
                    if Some(first_id) != self.base_face_id && widths[0] < median_w * 0.45 {
                        glue_pos = Some(0);
                    } else if Some(last_id) != self.base_face_id && widths[n - 1] < median_w * 0.45 {
                        glue_pos = Some(n - 1);
                    }
                }

                for (pos, &fi) in row.indices.iter().enumerate() {
                    if glue_pos == Some(pos) {
                        self.faces[fi].label = "Solapa-pegado".to_string();
                    } else if Some(self.faces[fi].id) == self.base_face_id {
                        self.faces[fi].label = "BASE".to_string();
                        main_col += 1;
                    } else {
                        self.faces[fi].label = format!("A{main_col}");
                        main_col += 1;
                    }
                }
            }
        }
    }
}

pub fn point_in_polygon(pt: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        let intersect = ((a.y > pt.y) != (b.y > pt.y))
            && (pt.x < (b.x - a.x) * (pt.y - a.y) / (b.y - a.y + 1e-18) + a.x);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn signed_area_and_centroid(poly: &[Vec2]) -> (f64, Vec2) {
    let n = poly.len();
    if n < 3 {
        return (0.0, Vec2::ZERO);
    }
    let mut a2 = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let p = poly[i];
        let q = poly[(i + 1) % n];
        let cross = p.x * q.y - q.x * p.y;
        a2 += cross;
        cx += (p.x + q.x) * cross;
        cy += (p.y + q.y) * cross;
    }
    let area = 0.5 * a2;
    if area.abs() < 1e-9 {
        let avg = poly.iter().fold(Vec2::ZERO, |acc, &p| acc + p) * (1.0 / n as f64);
        (area, avg)
    } else {
        (area, Vec2::new(cx / (3.0 * a2), cy / (3.0 * a2)))
    }
}

fn seg_param_if_on_segment(a: Vec2, b: Vec2, p: Vec2, tol: f64) -> Option<f64> {
    let ab = b - a;
    let len2 = ab.dot(ab);
    if len2 < 1e-9 {
        return None;
    }
    let t = (p - a).dot(ab) / len2;
    if t < -1e-4 || t > 1.0 + 1e-4 {
        return None;
    }
    let proj = a + ab * t.clamp(0.0, 1.0);
    if proj.dist(p) <= tol {
        Some(t.clamp(0.0, 1.0))
    } else {
        None
    }
}

fn seg_seg_intersection_t(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> Option<(f64, f64)> {
    let r = a2 - a1;
    let s = b2 - b1;
    let denom = r.cross(s);
    if denom.abs() < 1e-9 {
        return None;
    }
    let qp = b1 - a1;
    let t = qp.cross(s) / denom;
    let u = qp.cross(r) / denom;
    let eps = 1e-5;
    if t >= -eps && t <= 1.0 + eps && u >= -eps && u <= 1.0 + eps {
        Some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
    } else {
        None
    }
}

#[derive(Clone)]
struct RawSeg {
    p1: Vec2,
    p2: Vec2,
    kind: StrokeKind,
}

// Query expanded envelopes only. The exact intersection and T-junction tests below
// still use the tolerances specific to drawing or cut/crease classification.
fn split_parameters(
    count: usize,
    tolerance: f64,
    segment: impl Fn(usize) -> Option<(Vec2, Vec2)>,
) -> Vec<Vec<f64>> {
    use rstar::{primitives::{GeomWithData, Rectangle}, RTree, RTreeObject};

    let entries = (0..count).filter_map(|i| {
        let (a, b) = segment(i)?;
        let rect = Rectangle::from_corners(
            [a.x.min(b.x) - tolerance, a.y.min(b.y) - tolerance],
            [a.x.max(b.x) + tolerance, a.y.max(b.y) + tolerance],
        );
        Some(GeomWithData::new(rect, (i, a, b)))
    }).collect();
    let tree = RTree::bulk_load(entries);
    let mut splits = vec![vec![0.0, 1.0]; count];
    for entry in tree.iter() {
        let (i, a, b) = entry.data;
        for other in tree.locate_in_envelope_intersecting(&entry.envelope()) {
            let (j, c, d) = other.data;
            if j <= i {
                continue;
            }
            if let Some((t, u)) = seg_seg_intersection_t(a, b, c, d) {
                splits[i].push(t);
                splits[j].push(u);
            } else {
                for p in [c, d] {
                    splits[i].extend(seg_param_if_on_segment(a, b, p, tolerance));
                }
                for p in [a, b] {
                    splits[j].extend(seg_param_if_on_segment(c, d, p, tolerance));
                }
            }
        }
    }
    for ts in &mut splits {
        // Geometric merging is done in mm when welding the vertices. A fixed
        // parameter tolerance of 1e-4 merged folds 1 mm apart on a 10 m rule.
        ts.sort_unstable_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() <= 1e-12);
    }
    splits
}

pub fn build_planar_graph(doc: &Document, preferred_base_pt: Option<Vec2>) -> PlanarGraph {
    build_planar_graph_with_options(doc, preferred_base_pt, true)
}

pub fn build_planar_graph_with_options(
    doc: &Document,
    preferred_base_pt: Option<Vec2>,
    auto_pick_base: bool,
) -> PlanarGraph {
    let mut graph = PlanarGraph {
        revision: doc.revision,
        ..Default::default()
    };

    let precise = doc.carton.is_some() && !doc.bezier_paths.is_empty();
    let min_segment = if precise { 0.05 } else { MIN_SEG_LEN };
    let raw: Vec<RawSeg> = doc
        .segments
        .iter()
        .filter(|s| s.length() >= min_segment && !is_auxiliary_segment(s))
        .map(|s| RawSeg {
            p1: s.p1,
            p2: s.p2,
            kind: s.kind,
        })
        .collect();

    if raw.is_empty() {
        return graph;
    }

    // Overall document bounding box
    let mut g_min = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut g_max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for s in &raw {
        g_min.x = g_min.x.min(s.p1.x).min(s.p2.x);
        g_min.y = g_min.y.min(s.p1.y).min(s.p2.y);
        g_max.x = g_max.x.max(s.p1.x).max(s.p2.x);
        g_max.y = g_max.y.max(s.p1.y).max(s.p2.y);
    }
    graph.bbox = Some((g_min, g_max));

    // 1. Collect split parameters for every segment (proper intersections + T-junctions)
    let n = raw.len();
    // Parametric creases can meet an arc less than 0.25 mm from its
    // tangency. Keep these distinct vertices regardless of insertion order.
    let (split_eps, weld_eps) = if precise { (0.04, 0.05) } else { (SPLIT_EPS, WELD_EPS) };
    let splits = split_parameters(n, split_eps, |i| Some((raw[i].p1, raw[i].p2)));

    // 2. Weld vertices within WELD_EPS and deduplicate edges
    let mut verts: Vec<Vec2> = Vec::new();
    let mut grid_cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell_size = weld_eps * 2.0;

    let mut add_or_weld = |pt: Vec2| -> usize {
        let cx = (pt.x / cell_size).floor() as i64;
        let cy = (pt.y / cell_size).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid_cells.get(&(cx.saturating_add(dx), cy.saturating_add(dy))) {
                    for &vid in bucket {
                        if verts[vid].dist(pt) <= weld_eps {
                            return vid;
                        }
                    }
                }
            }
        }
        let id = verts.len();
        verts.push(pt);
        grid_cells.entry((cx, cy)).or_default().push(id);
        id
    };

    let mut edge_map: HashMap<(usize, usize), StrokeKind> = HashMap::new();
    let mut split_folds = HashMap::new();
    for i in 0..n {
        let s = &raw[i];
        let dir = s.p2 - s.p1;
        for w in splits[i].windows(2) {
            let p1 = s.p1 + dir * w[0];
            let p2 = s.p1 + dir * w[1];
            if p1.dist(p2) < min_segment {
                continue;
            }
            let u = add_or_weld(p1);
            let v = add_or_weld(p2);
            if u == v {
                continue;
            }
            let key = if u < v { (u, v) } else { (v, u) };
            if s.kind == StrokeKind::Fold && splits[i].len() > 2 {
                split_folds.insert(key, i);
            }
            edge_map
                .entry(key)
                .and_modify(|existing| {
                    if s.kind == StrokeKind::Fold {
                        *existing = StrokeKind::Fold;
                    }
                })
                .or_insert(s.kind);
        }
    }

    let mut edges: Vec<(usize, usize, StrokeKind)> = edge_map
        .into_iter()
        .map(|((u, v), kind)| (u, v, kind))
        .collect();
    // Face and hinge IDs must be independent of randomized HashMap iteration.
    edges.sort_unstable_by_key(|&(u, v, _)| (u, v));
    if edges.is_empty() {
        return graph;
    }

    // 3. Build half-edges and angularly sorted adjacency lists
    let num_he = edges.len() * 2;
    let mut he_from = vec![0usize; num_he];
    let mut he_to = vec![0usize; num_he];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];

    for (ei, &(u, v, _)) in edges.iter().enumerate() {
        let h0 = ei * 2;
        let h1 = ei * 2 + 1;
        he_from[h0] = u;
        he_to[h0] = v;
        he_from[h1] = v;
        he_to[h1] = u;
        outgoing[u].push(h0);
        outgoing[v].push(h1);
    }

    // Sort outgoing half-edges at each vertex by CCW angle
    let mut pos_in_out = vec![0usize; num_he];
    for (v, list) in outgoing.iter_mut().enumerate() {
        let vp = verts[v];
        list.sort_by(|&a, &b| {
            let da = verts[he_to[a]] - vp;
            let db = verts[he_to[b]] - vp;
            let ang_a = da.y.atan2(da.x);
            let ang_b = db.y.atan2(db.x);
            ang_a.partial_cmp(&ang_b).unwrap_or(std::cmp::Ordering::Equal)
        });
        for (idx, &he) in list.iter().enumerate() {
            pos_in_out[he] = idx;
        }
    }

    // 4. Trace minimal interior faces (left-hand rule: at vertex v arriving via u->v,
    //    take twin v->u in outgoing[v] and step to previous entry in CCW list)
    let mut visited = vec![false; num_he];
    let mut he_face: Vec<Option<usize>> = vec![None; num_he];
    let mut faces: Vec<PlanarFace> = Vec::new();
    let mut face_cycle_hes: Vec<Vec<usize>> = Vec::new();

    for start_he in 0..num_he {
        if visited[start_he] {
            continue;
        }
        let mut cycle_hes: Vec<usize> = Vec::new();
        let mut curr = start_he;
        let mut valid = true;
        let max_steps = num_he + 2;

        while !visited[curr] {
            visited[curr] = true;
            cycle_hes.push(curr);
            let v = he_to[curr];
            let twin = curr ^ 1;
            let list = &outgoing[v];
            if list.is_empty() {
                valid = false;
                break;
            }
            let idx = pos_in_out[twin];
            let next_idx = if idx == 0 { list.len() - 1 } else { idx - 1 };
            curr = list[next_idx];
            if cycle_hes.len() > max_steps {
                valid = false;
                break;
            }
        }

        if !valid || curr != start_he || cycle_hes.len() < 3 {
            continue;
        }

        // Reject cycles that traverse both sides of a dangling slit edge
        let mut poly: Vec<Vec2> = cycle_hes.iter().map(|&he| verts[he_from[he]]).collect();
        // Simplify nearly-collinear consecutive vertices only for area/bbox, keep full poly
        let (signed_area, centroid) = signed_area_and_centroid(&poly);
        if signed_area < MIN_FACE_AREA_MM2 {
            continue;
        }

        // Check that centroid is actually inside (guards against degenerate figure-8s)
        let mut bmin = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut bmax = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &p in &poly {
            bmin.x = bmin.x.min(p.x);
            bmin.y = bmin.y.min(p.y);
            bmax.x = bmax.x.max(p.x);
            bmax.y = bmax.y.max(p.y);
        }

        let face_id = faces.len();
        for &he in &cycle_hes {
            he_face[he] = Some(face_id);
        }
        // Remove consecutive duplicate vertices if any
        poly.dedup_by(|a, b| a.dist(*b) < 1e-6);

        faces.push(PlanarFace {
            id: face_id,
            label: format!("A{}", face_id + 1),
            polygon: poly,
            holes: Vec::new(),
            is_hole: false,
            area_mm2: signed_area,
            centroid,
            bbox_min: bmin,
            bbox_max: bmax,
        });
        face_cycle_hes.push(cycle_hes);
    }

    // 5. Extract fold hinges (Fold edges shared by two distinct faces)
    let mut hinges: Vec<FoldHinge> = Vec::new();
    let mut fragments = HashMap::<(usize, usize, usize), Vec<usize>>::new();
    for (ei, &(u, v, kind)) in edges.iter().enumerate() {
        if kind != StrokeKind::Fold {
            continue;
        }
        let fa = he_face[ei * 2];
        let fb = he_face[ei * 2 + 1];
        if let (Some(a), Some(b)) = (fa, fb) {
            if a != b {
                let p1 = verts[u];
                let p2 = verts[v];
                if let Some(&source) = split_folds.get(&(u, v)) {
                    fragments.entry((source, a.min(b), a.max(b))).or_default().push(hinges.len());
                }
                hinges.push(FoldHinge {
                    id: hinges.len(),
                    p1,
                    p2,
                    face_a: a,
                    face_b: b,
                    length_mm: p1.dist(p2),
                });
            }
        }
    }

    // A perforation can cross a crease without separating the two panels.
    // Rejoin only touching fragments of that same source fold and face pair.
    for ((source, _, _), mut ids) in fragments {
        if ids.len() < 2 { continue; }
        let origin = raw[source].p1;
        ids.sort_by(|&i, &j| {
            let at = |h: &FoldHinge| origin.dist(h.p1).min(origin.dist(h.p2));
            at(&hinges[i]).total_cmp(&at(&hinges[j]))
        });
        let mut first = ids[0];
        for &idx in &ids[1..] {
            let next = &hinges[idx];
            let h = &hinges[first];
            let extension = if next.p1 == h.p1 || next.p1 == h.p2 {
                Some((next.p1, next.p2))
            } else if next.p2 == h.p1 || next.p2 == h.p2 {
                Some((next.p2, next.p1))
            } else { None };
            if let Some((joint, end)) = extension {
                let h = &mut hinges[first];
                if h.p1 == joint { h.p1 = end; } else { h.p2 = end; }
                h.length_mm = h.p1.dist(h.p2);
                hinges[idx].length_mm = 0.;
            } else {
                first = idx;
            }
        }
    }
    hinges.retain(|h| h.length_mm > 0.);

    // 5b. Detect punched-out holes / cutout waste islands ("agujeros / islas / hembras / ventanas"):
    //     These regions are bounded 100% by Cut edges (zero fold hinges) and have NO cardboard.
    if !faces.is_empty() {
        let nf = faces.len();
        let mut has_hinge = vec![false; nf];
        for h in &hinges {
            if h.face_a < nf {
                has_hinge[h.face_a] = true;
            }
            if h.face_b < nf {
                has_hinge[h.face_b] = true;
            }
        }
        let any_hinged = has_hinge.iter().any(|&v| v);

        // Rule H1: Strictly interior cutout islands (windows, carrying handles, vent circles/slots)
        // enclosed inside a larger face without sharing DCEL boundary edges.
        let mut parent_enclosing: Vec<Option<usize>> = vec![None; nf];
        let mut nesting_depth = vec![0usize; nf];
        for i in 0..nf {
            if has_hinge[i] {
                continue;
            }
            let fi = &faces[i];
            let mut best_parent: Option<(usize, f64)> = None;
            let mut depth = 0usize;
            for j in 0..nf {
                if i == j {
                    continue;
                }
                let fj = &faces[j];
                if fj.area_mm2 <= fi.area_mm2 * 1.02 {
                    continue;
                }
                if fi.bbox_min.x < fj.bbox_min.x - WELD_EPS
                    || fi.bbox_max.x > fj.bbox_max.x + WELD_EPS
                    || fi.bbox_min.y < fj.bbox_min.y - WELD_EPS
                    || fi.bbox_max.y > fj.bbox_max.y + WELD_EPS
                {
                    continue;
                }
                // Ensure face i does not share a boundary edge with j (boundary-touching slots are handled by H2)
                let shares_edge = face_cycle_hes[i]
                    .iter()
                    .any(|&he| he_face[he ^ 1] == Some(j));
                if shares_edge {
                    continue;
                }
                if point_in_polygon(fi.centroid, &fj.polygon) {
                    depth += 1;
                    if best_parent.map_or(true, |(_, a)| fj.area_mm2 < a) {
                        best_parent = Some((j, fj.area_mm2));
                    }
                }
            }
            nesting_depth[i] = depth;
            parent_enclosing[i] = best_parent.map(|(j, _)| j);
        }

        for i in 0..nf {
            if nesting_depth[i] % 2 == 1 {
                faces[i].is_hole = true;
                if let Some(p_idx) = parent_enclosing[i] {
                    let hole_poly = faces[i].polygon.clone();
                    faces[p_idx].holes.push(hole_poly);
                }
            }
        }

        // Rule H2 & H3: Boundary-touching / crease-straddling / crease-tangent holes ("hembras / ojos / ranuras",
        // e.g. locking slots A4, A5, A7, A8 in #150010, even when one straight side overlaps a red Fold crease!).
        if any_hinged {
            loop {
                let mut changed = false;

                // Build current solid-face adjacency (sharing any edge) for non-articulation / pair-adjacency checks
                let mut solid_adj: Vec<HashSet<usize>> = vec![HashSet::new(); nf];
                for ei in 0..edges.len() {
                    if let (Some(a), Some(b)) = (he_face[ei * 2], he_face[ei * 2 + 1]) {
                        if a != b && !faces[a].is_hole && !faces[b].is_hole {
                            solid_adj[a].insert(b);
                            solid_adj[b].insert(a);
                        }
                    }
                }

                for i in 0..nf {
                    if faces[i].is_hole {
                        continue;
                    }
                    let mut total_perim = 0.0_f64;
                    let mut ext_len = 0.0_f64;
                    let mut cut_len = 0.0_f64;
                    let mut shared_with_solid_or_hole = 0.0_f64;
                    let mut touches_hinged_or_hole = false;
                    let mut max_neighbor_area = 0.0_f64;
                    let mut max_neighbor_min_dim = 0.0_f64;
                    let mut solid_nbrs: Vec<usize> = Vec::new();

                    for &he in &face_cycle_hes[i] {
                        let ei = he / 2;
                        let len = verts[he_from[he]].dist(verts[he_to[he]]);
                        total_perim += len;
                        if edges[ei].2 == StrokeKind::Cut {
                            cut_len += len;
                        }
                        match he_face[he ^ 1] {
                            None => ext_len += len,
                            Some(other) if other != i => {
                                if has_hinge[other] || faces[other].is_hole {
                                    touches_hinged_or_hole = true;
                                    shared_with_solid_or_hole += len;
                                    max_neighbor_area = max_neighbor_area.max(faces[other].area_mm2);
                                }
                                if !faces[other].is_hole {
                                    if !solid_nbrs.contains(&other) {
                                        solid_nbrs.push(other);
                                    }
                                    let fb = &faces[other];
                                    let nb_min_dim =
                                        (fb.bbox_max.x - fb.bbox_min.x).min(fb.bbox_max.y - fb.bbox_min.y);
                                    max_neighbor_min_dim = max_neighbor_min_dim.max(nb_min_dim);
                                }
                            }
                            _ => {}
                        }
                    }

                    if total_perim <= 1e-6 {
                        continue;
                    }

                    // H2: Purely Cut-bounded face (0 fold hinges) embedded between hinged panels
                    let mark_h2 = !has_hinge[i]
                        && touches_hinged_or_hole
                        && (ext_len / total_perim <= 0.45
                            || shared_with_solid_or_hole / total_perim >= 0.55)
                        && faces[i].area_mm2 < max_neighbor_area * 0.85;

                    // H3: Crease-tangent locking slot ("hembra" like A4/A5/A7/A8 where one straight edge
                    // overlaps the continuous red Fold crease line, while its U-shaped pocket is blue Cut):
                    // Must have ZERO free exterior boundary (ext_len < 0.5 mm — so narrow double-wall bridge
                    // strips like A2/A10 touching the exterior are NEVER marked!), mostly Cut perimeter (>= 35%),
                    // tiny area/width relative to neighbors, and all solid neighbors already directly adjacent!
                    let f_min_dim = (faces[i].bbox_max.x - faces[i].bbox_min.x)
                        .min(faces[i].bbox_max.y - faces[i].bbox_min.y);
                    let mark_h3 = !mark_h2
                        && ext_len < 0.5
                        && cut_len / total_perim >= 0.35
                        && !solid_nbrs.is_empty()
                        && faces[i].area_mm2 < max_neighbor_area * 0.12
                        && f_min_dim < max_neighbor_min_dim * 0.30
                        && {
                            let mut all_pairs_adj = true;
                            for a_i in 0..solid_nbrs.len() {
                                for b_i in (a_i + 1)..solid_nbrs.len() {
                                    if !solid_adj[solid_nbrs[a_i]].contains(&solid_nbrs[b_i]) {
                                        all_pairs_adj = false;
                                        break;
                                    }
                                }
                            }
                            all_pairs_adj
                        };

                    if mark_h2 || mark_h3 {
                        faces[i].is_hole = true;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
        }

        // Strip any spurious FoldHinge touching a detected hole so holes NEVER get crease knuckles
        // and neighboring panels emit clean corrugated cut walls around every side of the hole!
        hinges.retain(|h| !faces[h.face_a].is_hole && !faces[h.face_b].is_hole);
        for (idx, h) in hinges.iter_mut().enumerate() {
            h.id = idx;
        }
    }

    // 6. Pick default Base / Apoyo face (only when auto_pick_base is enabled or user explicitly chose one)
    graph.faces = faces;
    graph.hinges = hinges;
    if !graph.faces.is_empty() {
        let mut base_id = preferred_base_pt.and_then(|pt| graph.face_at_point(pt));
        if auto_pick_base && base_id.is_none() {
            base_id = graph.best_base();
        }
        graph.base_face_id = base_id;
        graph.refresh_labels();
    }

    // 7. Build Automatic Dimensions (Principales = overall W × H, Todas = all welded edges >= 2 mm)
    let mut auto_dims: Vec<AutoDim> = Vec::new();
    let w = g_max.x - g_min.x;
    let h = g_max.y - g_min.y;
    if w > 0.5 {
        auto_dims.push(AutoDim {
            p1: Vec2::new(g_min.x, g_min.y),
            p2: Vec2::new(g_max.x, g_min.y),
            value_mm: w,
            is_principal: true,
            offset_mm: -18.0,
        });
    }
    if h > 0.5 {
        auto_dims.push(AutoDim {
            p1: Vec2::new(g_min.x, g_min.y),
            p2: Vec2::new(g_min.x, g_max.y),
            value_mm: h,
            is_principal: true,
            offset_mm: -18.0,
        });
    }

    for &(u, v, _) in &edges {
        let p1 = verts[u];
        let p2 = verts[v];
        let len = p1.dist(p2);
        if len >= 2.0 {
            auto_dims.push(AutoDim {
                p1,
                p2,
                value_mm: len,
                is_principal: false,
                offset_mm: 0.0,
            });
        }
    }
    graph.auto_dims = auto_dims;

    graph
}

/// Automatically classifies every non-auxiliary vector segment in `doc` into:
/// - **Cut** (`StrokeKind::Cut`, dark blue `#005cc5`): outer perimeter edges, cutout holes/slots ("ojos"),
///   tiny corner setback steps ("retranqueos"), separation slits between adjacent flaps, and dangling slits.
/// - **Fold** (`StrokeKind::Fold`, red `#e52222`): valid kinematic crease hinges forming a foldable
///   rigid-body structure from the BASE panel (plus valid 45° gusset creases).
///
/// Auxiliary segments (wooden die-board & pallet diagrams) are preserved untouched.
/// Returns `(cut_count, fold_count)` over non-auxiliary segments.
pub fn classify_cuts_and_folds(doc: &mut Document) -> (usize, usize) {
    classify_cuts_and_folds_with_base(doc, None)
}

/// Same as [`classify_cuts_and_folds`], optionally honoring an explicit `preferred_base_pt`
/// chosen by the user ("Elegir Base").
pub fn classify_cuts_and_folds_with_base(
    doc: &mut Document,
    preferred_base_pt: Option<Vec2>,
) -> (usize, usize) {
    if doc.segments.is_empty() {
        return (0, 0);
    }

    let orig_segs = doc.segments.clone();
    let n = orig_segs.len();

    // Fine geometric tolerances for classification PSLG so small R=1..3 mm arc segments
    // (0.12..0.5 mm chord lengths) NEVER collapse into bowties or wipe out adjacent faces.
    const C_WELD_EPS: f64 = 0.05;
    const C_SPLIT_EPS: f64 = 0.05;
    const C_MIN_SEG_LEN: f64 = 0.02;

    // 1. Collect non-auxiliary valid segments (plus virtual gap-bridge segments for CAD
    //    crease-rule clearance gaps of 0.05..6.5 mm so open-corner creases close faces cleanly
    //    without altering any actual document coordinates).
    let mut raw: Vec<(Vec2, Vec2, f64, f64, f64, f64, bool)> = Vec::with_capacity(n + 32);
    for s in &orig_segs {
        let valid = !is_auxiliary_segment(s) && s.length() >= C_MIN_SEG_LEN;
        raw.push((
            s.p1,
            s.p2,
            s.p1.x.min(s.p2.x) - C_SPLIT_EPS,
            s.p1.x.max(s.p2.x) + C_SPLIT_EPS,
            s.p1.y.min(s.p2.y) - C_SPLIT_EPS,
            s.p1.y.max(s.p2.y) + C_SPLIT_EPS,
            valid,
        ));
    }

    // Detect dangling endpoints AND straight-ahead micro-cracks (<= 3.0 mm CAD rule-clearance
    // gaps, even at degree-2 corner arcs) on structural segments (>= 12 mm), adding virtual
    // bridging edges ONLY to the internal planar graph so panels never leak into the exterior.
    {
        let mut dangling_ends: Vec<(usize, Vec2, Vec2, f64)> = Vec::new();
        let mut open_rays: Vec<(usize, Vec2, Vec2, f64)> = Vec::new(); // endpoints with no forward continuation

        for i in 0..n {
            if !raw[i].6 {
                continue;
            }
            let (a1, a2) = (raw[i].0, raw[i].1);
            let len = a1.dist(a2);
            if len < 12.0 {
                continue;
            }
            let dir = (a2 - a1) * (1.0 / len);
            let max_gap = (len * 0.15).min(6.5);
            for (ep, out_dir) in [(a1, dir * -1.0), (a2, dir)] {
                let mut touched = false;
                let mut has_forward = false;
                for j in 0..n {
                    if i == j || !raw[j].6 {
                        continue;
                    }
                    let (b1, b2, bmin_x, bmax_x, bmin_y, bmax_y, _) = raw[j];
                    if ep.x < bmin_x - C_WELD_EPS * 2.0
                        || ep.x > bmax_x + C_WELD_EPS * 2.0
                        || ep.y < bmin_y - C_WELD_EPS * 2.0
                        || ep.y > bmax_y + C_WELD_EPS * 2.0
                    {
                        continue;
                    }
                    if let Some(t) = seg_param_if_on_segment(b1, b2, ep, C_WELD_EPS * 2.0) {
                        touched = true;
                        // Check if segment `j` continues forward from `ep` (within 35 deg of out_dir)
                        // or crosses `ep` in its interior (T-junction already closed!)
                        if t > 0.02 && t < 0.98 {
                            has_forward = true;
                        } else if let Some(dj) = (b2 - b1).normalized() {
                            let step_dir = if t <= 0.5 { dj } else { dj * -1.0 };
                            if step_dir.dot(out_dir) >= 0.80 {
                                has_forward = true;
                            }
                        }
                    }
                }
                if !touched {
                    dangling_ends.push((i, ep, out_dir, max_gap));
                } else if !has_forward {
                    open_rays.push((i, ep, out_dir, 1.8_f64.min(len * 0.08)));
                }
            }
        }

        let mut virtual_bridges: Vec<(Vec2, Vec2)> = Vec::new();
        for &(i, ep, out_dir, max_gap) in &dangling_ends {
            let ray_end = ep + out_dir * max_gap;
            let rmin_x = ep.x.min(ray_end.x) - 2.5;
            let rmax_x = ep.x.max(ray_end.x) + 2.5;
            let rmin_y = ep.y.min(ray_end.y) - 2.5;
            let rmax_y = ep.y.max(ray_end.y) + 2.5;

            let mut best_hit: Option<(f64, Vec2)> = None;
            let mut best_any: Option<(f64, Vec2)> = None;
            for j in 0..n {
                if i == j || !raw[j].6 {
                    continue;
                }
                let (b1, b2, bmin_x, bmax_x, bmin_y, bmax_y, _) = raw[j];
                if rmax_x < bmin_x || rmin_x > bmax_x || rmax_y < bmin_y || rmin_y > bmax_y {
                    continue;
                }
                // 1. Direct ray-segment intersection
                if let Some((t, _u)) = seg_seg_intersection_t(ep, ray_end, b1, b2) {
                    let hit = ep + out_dir * (t * max_gap);
                    let dist = ep.dist(hit);
                    if dist >= MIN_SEG_LEN && best_hit.map_or(true, |(bd, _)| dist < bd) {
                        best_hit = Some((dist, hit));
                    }
                }
                // 2. Endpoint within narrow forward cone, or very close nearest point (<= 2.5 mm)
                for q in [b1, b2] {
                    let v = q - ep;
                    let dist = v.len();
                    if dist >= MIN_SEG_LEN && dist <= max_gap {
                        let cos_a = v.dot(out_dir) / dist;
                        if cos_a >= 0.80 && best_hit.map_or(true, |(bd, _)| dist < bd) {
                            best_hit = Some((dist, q));
                        }
                    }
                    if dist >= MIN_SEG_LEN && dist <= 2.5 {
                        if best_any.map_or(true, |(bd, _)| dist < bd) {
                            best_any = Some((dist, q));
                        }
                    }
                }
            }
            if let Some((_, hit)) = best_hit.or(best_any) {
                virtual_bridges.push((ep, hit));
            }
        }

        // 2b. Seal tiny (<= 3.0 mm) straight-ahead micro-cracks at non-dangling corner vertices
        //     (e.g. crease stops 1.0 mm short of perpendicular crease while touching a small corner arc)
        for &(i, ep, out_dir, max_gap) in &open_rays {
            let ray_end = ep + out_dir * max_gap;
            let rmin_x = ep.x.min(ray_end.x) - 0.5;
            let rmax_x = ep.x.max(ray_end.x) + 0.5;
            let rmin_y = ep.y.min(ray_end.y) - 0.5;
            let rmax_y = ep.y.max(ray_end.y) + 0.5;

            let mut best_hit: Option<(f64, Vec2)> = None;
            for j in 0..n {
                if i == j || !raw[j].6 {
                    continue;
                }
                let (b1, b2, bmin_x, bmax_x, bmin_y, bmax_y, _) = raw[j];
                if rmax_x < bmin_x || rmin_x > bmax_x || rmax_y < bmin_y || rmin_y > bmax_y {
                    continue;
                }
                // Skip segments already touching `ep`
                if seg_param_if_on_segment(b1, b2, ep, C_WELD_EPS * 2.0).is_some() {
                    continue;
                }
                if let Some((t, _u)) = seg_seg_intersection_t(ep, ray_end, b1, b2) {
                    let hit = ep + out_dir * (t * max_gap);
                    let dist = ep.dist(hit);
                    if dist >= MIN_SEG_LEN && best_hit.map_or(true, |(bd, _)| dist < bd) {
                        best_hit = Some((dist, hit));
                    }
                }
                for q in [b1, b2] {
                    let v = q - ep;
                    let dist = v.len();
                    if dist >= MIN_SEG_LEN && dist <= max_gap {
                        let cos_a = v.dot(out_dir) / dist;
                        if cos_a >= 0.94 && best_hit.map_or(true, |(bd, _)| dist < bd) {
                            best_hit = Some((dist, q));
                        }
                    }
                }
            }
            if let Some((_, hit)) = best_hit {
                virtual_bridges.push((ep, hit));
            }
        }

        // 3. Pairwise corner-meeting of two perpendicular dangling rays (e.g. both creases stop 1..6 mm short of corner)
        for a_idx in 0..dangling_ends.len() {
            let (ia, epa, da, ga) = dangling_ends[a_idx];
            for b_idx in (a_idx + 1)..dangling_ends.len() {
                let (ib, epb, db, gb) = dangling_ends[b_idx];
                if ia == ib || da.cross(db).abs() < 0.50 {
                    continue;
                }
                let ra_end = epa + da * ga;
                let rb_end = epb + db * gb;
                if let Some((t, _u)) = seg_seg_intersection_t(epa, ra_end, epb, rb_end) {
                    let corner = epa + da * (t * ga);
                    if epa.dist(corner) >= MIN_SEG_LEN && epb.dist(corner) >= MIN_SEG_LEN {
                        virtual_bridges.push((epa, corner));
                        virtual_bridges.push((epb, corner));
                    }
                }
            }
        }

        for (p1, p2) in virtual_bridges {
            if p1.dist(p2) >= MIN_SEG_LEN {
                raw.push((
                    p1,
                    p2,
                    p1.x.min(p2.x) - SPLIT_EPS,
                    p1.x.max(p2.x) + SPLIT_EPS,
                    p1.y.min(p2.y) - SPLIT_EPS,
                    p1.y.max(p2.y) + SPLIT_EPS,
                    true,
                ));
            }
        }
    }

    let raw_len = raw.len();
    let splits = split_parameters(raw_len, C_SPLIT_EPS, |i| {
        raw[i].6.then_some((raw[i].0, raw[i].1))
    });

    // 2. Weld vertices and build undirected edge list + per-segment sub-edge mapping
    let mut verts: Vec<Vec2> = Vec::new();
    let mut grid_cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell_size = C_WELD_EPS * 2.0;

    let mut add_or_weld = |pt: Vec2| -> usize {
        let cx = (pt.x / cell_size).floor() as i64;
        let cy = (pt.y / cell_size).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid_cells.get(&(cx.saturating_add(dx), cy.saturating_add(dy))) {
                    for &vid in bucket {
                        if verts[vid].dist(pt) <= C_WELD_EPS {
                            return vid;
                        }
                    }
                }
            }
        }
        let id = verts.len();
        verts.push(pt);
        grid_cells.entry((cx, cy)).or_default().push(id);
        id
    };

    let mut edge_index: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut edge_is_virtual: Vec<bool> = Vec::new();
    let mut seg_subs: Vec<Vec<(f64, f64, usize)>> = vec![Vec::new(); n];

    for i in 0..raw_len {
        if !raw[i].6 {
            continue;
        }
        let (p1, p2) = (raw[i].0, raw[i].1);
        let is_virt_seg = i >= n;
        let dir = p2 - p1;
        for w in splits[i].windows(2) {
            let sp1 = p1 + dir * w[0];
            let sp2 = p1 + dir * w[1];
            if sp1.dist(sp2) < C_MIN_SEG_LEN {
                continue;
            }
            let u = add_or_weld(sp1);
            let v = add_or_weld(sp2);
            if u == v {
                continue;
            }
            let key = if u < v { (u, v) } else { (v, u) };
            let ei = match edge_index.get(&key) {
                Some(&idx) => {
                    if !is_virt_seg {
                        edge_is_virtual[idx] = false;
                    }
                    idx
                }
                None => {
                    let idx = edges.len();
                    edges.push(key);
                    edge_is_virtual.push(is_virt_seg);
                    edge_index.insert(key, idx);
                    idx
                }
            };
            if i < n {
                seg_subs[i].push((w[0], w[1], ei));
            }
        }
    }

    // 3. Build half-edges and trace minimal interior CCW faces
    let num_he = edges.len() * 2;
    let mut he_from = vec![0usize; num_he];
    let mut he_to = vec![0usize; num_he];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];

    for (ei, &(u, v)) in edges.iter().enumerate() {
        let h0 = ei * 2;
        let h1 = ei * 2 + 1;
        he_from[h0] = u;
        he_to[h0] = v;
        he_from[h1] = v;
        he_to[h1] = u;
        outgoing[u].push(h0);
        outgoing[v].push(h1);
    }

    let mut pos_in_out = vec![0usize; num_he];
    for (v, list) in outgoing.iter_mut().enumerate() {
        let vp = verts[v];
        list.sort_by(|&a, &b| {
            let da = verts[he_to[a]] - vp;
            let db = verts[he_to[b]] - vp;
            let ang_a = da.y.atan2(da.x);
            let ang_b = db.y.atan2(db.x);
            ang_a.partial_cmp(&ang_b).unwrap_or(std::cmp::Ordering::Equal)
        });
        for (idx, &he) in list.iter().enumerate() {
            pos_in_out[he] = idx;
        }
    }

    struct FaceGeom {
        polygon: Vec<Vec2>,
        area: f64,
        centroid: Vec2,
        bbox_min: Vec2,
        bbox_max: Vec2,
        perim: f64,
        ext_len: f64,
        edge_indices: Vec<usize>,
        short_turn_count: usize,
    }

    let mut visited = vec![false; num_he];
    let mut he_face: Vec<Option<usize>> = vec![None; num_he];
    let mut faces: Vec<FaceGeom> = Vec::new();

    for start_he in 0..num_he {
        if visited[start_he] {
            continue;
        }
        let mut cycle_hes: Vec<usize> = Vec::new();
        let mut curr = start_he;
        let mut valid = true;
        let max_steps = num_he + 2;

        while !visited[curr] {
            visited[curr] = true;
            cycle_hes.push(curr);
            let v = he_to[curr];
            let twin = curr ^ 1;
            let list = &outgoing[v];
            if list.is_empty() {
                valid = false;
                break;
            }
            let idx = pos_in_out[twin];
            let next_idx = if idx == 0 { list.len() - 1 } else { idx - 1 };
            curr = list[next_idx];
            if cycle_hes.len() > max_steps {
                valid = false;
                break;
            }
        }

        if !valid || curr != start_he || cycle_hes.len() < 3 {
            continue;
        }
        let mut poly: Vec<Vec2> = cycle_hes.iter().map(|&he| verts[he_from[he]]).collect();
        let (signed_area, centroid) = signed_area_and_centroid(&poly);
        if signed_area < MIN_FACE_AREA_MM2 {
            continue;
        }

        let mut bmin = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut bmax = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut perim = 0.0;
        let mut edge_indices = Vec::with_capacity(cycle_hes.len());
        let mut short_turn_count = 0usize;

        for (ci, &he) in cycle_hes.iter().enumerate() {
            let a = verts[he_from[he]];
            let b = verts[he_to[he]];
            bmin.x = bmin.x.min(a.x);
            bmin.y = bmin.y.min(a.y);
            bmax.x = bmax.x.max(a.x);
            bmax.y = bmax.y.max(a.y);
            let elen = a.dist(b);
            perim += elen;
            edge_indices.push(he / 2);

            let next_he = cycle_hes[(ci + 1) % cycle_hes.len()];
            let c = verts[he_to[next_he]];
            if elen < 12.0 && b.dist(c) < 12.0 {
                if let (Some(u1), Some(u2)) = ((b - a).normalized(), (c - b).normalized()) {
                    let dot = u1.dot(u2).clamp(-1.0, 1.0);
                    let ang = dot.acos();
                    if ang > 0.04 && ang < 0.70 {
                        short_turn_count += 1;
                    }
                }
            }
        }

        let fid = faces.len();
        for &he in &cycle_hes {
            he_face[he] = Some(fid);
        }
        poly.dedup_by(|a, b| a.dist(*b) < 1e-6);

        faces.push(FaceGeom {
            polygon: poly,
            area: signed_area,
            centroid,
            bbox_min: bmin,
            bbox_max: bmax,
            perim,
            ext_len: 0.0,
            edge_indices,
            short_turn_count,
        });
    }

    // Precompute undirected edge descriptors and face exterior lengths
    struct EdgeGeom {
        p1: Vec2,
        p2: Vec2,
        mid: Vec2,
        dir: Vec2,
        len: f64,
        fa: Option<usize>,
        fb: Option<usize>,
    }

    let mut edge_geoms: Vec<EdgeGeom> = Vec::with_capacity(edges.len());
    for (ei, &(u, v)) in edges.iter().enumerate() {
        let p1 = verts[u];
        let p2 = verts[v];
        let d = p2 - p1;
        let len = d.len();
        let mut dir = if len > 1e-9 { d * (1.0 / len) } else { Vec2::new(1.0, 0.0) };
        if dir.x < -1e-6 || (dir.x.abs() <= 1e-6 && dir.y < 0.0) {
            dir = dir * -1.0;
        }
        let fa = he_face[ei * 2];
        let fb = he_face[ei * 2 + 1];
        if fa.is_some() && fb.is_none() {
            faces[fa.unwrap()].ext_len += len;
        } else if fb.is_some() && fa.is_none() {
            faces[fb.unwrap()].ext_len += len;
        }
        edge_geoms.push(EdgeGeom {
            p1,
            p2,
            mid: (p1 + p2) * 0.5,
            dir,
            len,
            fa,
            fb,
        });
    }

    // 4. Phase 1: Detect cutout holes / slots ("ojos", "hembras", windows, vents)
    //    AND virtual-capped air-slot slivers.
    //    All edges bounding a detected hole are ALWAYS Cut (blue), never Fold.
    let num_faces = faces.len();
    let mut is_hole = vec![false; num_faces];

    // Pre-mark any thin sliver closed ONLY because a virtual bridge capped an open air slot
    for fi in 0..num_faces {
        let f = &faces[fi];
        let virt_len: f64 = f
            .edge_indices
            .iter()
            .filter(|&&ei| edge_is_virtual[ei])
            .map(|&ei| edge_geoms[ei].len)
            .sum();
        if virt_len > 0.0 {
            let fw = f.bbox_max.x - f.bbox_min.x;
            let fh = f.bbox_max.y - f.bbox_min.y;
            let f_min_dim = fw.min(fh);
            let f_max_dim = fw.max(fh);
            // If a thin slot (min_dim <= 6.5 mm, aspect >= 3) has a virtual bridge spanning its narrow opening,
            // it is an air gap between flaps, NOT a solid cardboard panel!
            if f_min_dim <= 6.5 && f_max_dim >= f_min_dim * 3.0 && virt_len >= f_min_dim * 0.45 {
                is_hole[fi] = true;
            }
        }
    }

    if num_faces >= 2 {
        let mut order: Vec<usize> = (0..num_faces).collect();
        order.sort_by(|&a, &b| {
            faces[a]
                .area
                .partial_cmp(&faces[b].area)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut changed = true;
        while changed {
            changed = false;
            let max_solid_area = faces
                .iter()
                .enumerate()
                .filter(|(fi, _)| !is_hole[*fi])
                .map(|(_, f)| f.area)
                .fold(0.0_f64, f64::max);

            // Build current solid-face adjacency for connectivity & direct-neighbor checks
            let mut solid_adj: Vec<HashSet<usize>> = vec![HashSet::new(); num_faces];
            for eg in &edge_geoms {
                if let (Some(a), Some(b)) = (eg.fa, eg.fb) {
                    if a != b && !is_hole[a] && !is_hole[b] {
                        solid_adj[a].insert(b);
                        solid_adj[b].insert(a);
                    }
                }
            }

            for &fi in &order {
                if is_hole[fi] {
                    continue;
                }
                let f = &faces[fi];
                let ext_ratio = f.ext_len / f.perim.max(1e-6);
                if ext_ratio > 0.22 {
                    continue;
                }

                // Group shared edges with each remaining solid neighbor
                let mut nbr_edges: HashMap<usize, Vec<usize>> = HashMap::new();
                for &ei in &f.edge_indices {
                    let eg = &edge_geoms[ei];
                    let other = match (eg.fa, eg.fb) {
                        (Some(a), Some(b)) if a == fi && b != fi => Some(b),
                        (Some(a), Some(b)) if b == fi && a != fi => Some(a),
                        _ => None,
                    };
                    if let Some(o) = other {
                        if !is_hole[o] {
                            nbr_edges.entry(o).or_default().push(ei);
                        }
                    }
                }

                // Non-bridge (articulation) check: removing `fi` must NOT disconnect its solid neighbors
                let nbr_list: Vec<usize> = nbr_edges.keys().copied().collect();
                if nbr_list.len() >= 2 {
                    let mut seen = vec![false; num_faces];
                    seen[fi] = true;
                    let mut q = VecDeque::new();
                    seen[nbr_list[0]] = true;
                    q.push_back(nbr_list[0]);
                    while let Some(cur) = q.pop_front() {
                        for &nx in &solid_adj[cur] {
                            if !seen[nx] {
                                seen[nx] = true;
                                q.push_back(nx);
                            }
                        }
                    }
                    if !nbr_list.iter().all(|&nb| seen[nb]) {
                        continue;
                    }
                }

                // Helper: does neighbor `p` wrap around `fi` on >= 2 non-collinear sides (U/L-pocket)?
                let wraps_face = |es: &[usize]| -> (bool, f64) {
                    let mut shared_len = 0.0;
                    let mut best_ei = es[0];
                    let mut best_len = -1.0;
                    for &ei in es {
                        let l = edge_geoms[ei].len;
                        shared_len += l;
                        if l > best_len {
                            best_len = l;
                            best_ei = ei;
                        }
                    }
                    let u_main = edge_geoms[best_ei].dir;
                    let n_main = Vec2::new(-u_main.y, u_main.x);
                    let ref_pt = edge_geoms[best_ei].mid;
                    let mut perp_len = 0.0;
                    let mut min_off = 0.0_f64;
                    let mut max_off = 0.0_f64;
                    let mut parallel_count = 0usize;
                    for &ei in es {
                        let eg = &edge_geoms[ei];
                        if eg.dir.cross(u_main).abs() >= 0.35 {
                            perp_len += eg.len;
                        } else {
                            parallel_count += 1;
                            let off = (eg.mid - ref_pt).dot(n_main);
                            min_off = min_off.min(off);
                            max_off = max_off.max(off);
                        }
                    }
                    let par_spread = max_off - min_off;
                    let wrapped = perp_len >= 0.45 || (parallel_count >= 2 && par_spread >= 0.8);
                    (wrapped, shared_len)
                };

                // H1: Single-neighbor enclosed island cutout (must have virtually zero exterior perimeter)
                let mut mark_as_hole = false;
                if f.ext_len < 0.5 && nbr_list.len() <= 1 && f.area < max_solid_area * 0.45 {
                    mark_as_hole = true;
                }

                // H2: U-pocket / recessed slot ("ojo / hembra") embedded in a larger panel
                if !mark_as_hole && ext_ratio <= 0.18 {
                    let mut wrap_info: HashMap<usize, (bool, f64)> = HashMap::new();
                    for (&nb, es) in &nbr_edges {
                        wrap_info.insert(nb, wraps_face(es));
                    }
                    for (&p, &(p_wraps, p_shared_len)) in &wrap_info {
                        if p_wraps
                            && f.area < faces[p].area * 0.35
                            && p_shared_len >= 0.38 * f.perim
                        {
                            let others_ok = nbr_list.iter().all(|&q| {
                                q == p
                                    || solid_adj[p].contains(&q)
                                    || wrap_info.get(&q).map_or(false, |&(w, _)| w)
                            });
                            if others_ok {
                                mark_as_hole = true;
                                break;
                            }
                        }
                    }
                }

                // H3: Tiny completely-interior straddling / rounded cutout (ZERO exterior boundary
                //     so narrow double-wall bridge strips touching exterior at both ends are NEVER culled!)
                if !mark_as_hole && f.ext_len < 0.5 && nbr_list.len() >= 2 {
                    let max_nbr_area = nbr_list
                        .iter()
                        .map(|&nb| faces[nb].area)
                        .fold(0.0_f64, f64::max);
                    let max_nbr_min_dim = nbr_list
                        .iter()
                        .map(|&nb| {
                            let fb = &faces[nb];
                            (fb.bbox_max.x - fb.bbox_min.x).min(fb.bbox_max.y - fb.bbox_min.y)
                        })
                        .fold(0.0_f64, f64::max);
                    let f_min_dim = (f.bbox_max.x - f.bbox_min.x).min(f.bbox_max.y - f.bbox_min.y);
                    if f.area < max_nbr_area * 0.08 && f_min_dim < max_nbr_min_dim * 0.25 {
                        let mut all_pairs_adj = true;
                        for a_i in 0..nbr_list.len() {
                            for b_i in (a_i + 1)..nbr_list.len() {
                                if !solid_adj[nbr_list[a_i]].contains(&nbr_list[b_i]) {
                                    all_pairs_adj = false;
                                    break;
                                }
                            }
                        }
                        if all_pairs_adj || f.short_turn_count >= 4 {
                            mark_as_hole = true;
                        }
                    }
                }

                if mark_as_hole {
                    is_hole[fi] = true;
                    changed = true;
                    break; // Recompute solid_adj before marking next face
                }
            }
        }
    }

    // 5. Phase 2: Group collinear interior edges between solid panels into Candidate Hinges
    //    and reject tiny corner retranqueo / bevel stubs.
    struct CandHinge {
        a: usize,
        b: usize,
        edges: Vec<usize>,
        axis: Vec2,
        p1: Vec2,
        p2: Vec2,
        total_len: f64,
        proj_a: f64,
        proj_b: f64,
        cov_a: f64,
        cov_b: f64,
        overhang_a: f64,
        overhang_b: f64,
        is_ortho: bool,
        is_diag_45: bool,
        is_stub: bool,
    }

    let mut pair_edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (ei, eg) in edge_geoms.iter().enumerate() {
        if let (Some(a), Some(b)) = (eg.fa, eg.fb) {
            if a != b && !is_hole[a] && !is_hole[b] {
                let key = if a < b { (a, b) } else { (b, a) };
                pair_edges.entry(key).or_default().push(ei);
            }
        }
    }

    let poly_proj_extent = |poly: &[Vec2], axis: Vec2| -> f64 {
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for &p in poly {
            let t = p.dot(axis);
            mn = mn.min(t);
            mx = mx.max(t);
        }
        if mx > mn { mx - mn } else { 0.0 }
    };

    let mut cand_hinges: Vec<CandHinge> = Vec::new();
    let mut pair_to_hinges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();

    for ((a, b), mut eis) in pair_edges {
        // Sort longest first so dominant collinear axis seeds the group
        eis.sort_by(|&i, &j| {
            edge_geoms[j]
                .len
                .partial_cmp(&edge_geoms[i].len)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for ei in eis {
            let eg = &edge_geoms[ei];
            let mut placed = false;
            for g in &mut groups {
                let seed = &edge_geoms[g[0]];
                if eg.dir.cross(seed.dir).abs() <= 0.14 {
                    let n_seed = Vec2::new(-seed.dir.y, seed.dir.x);
                    let dist = (eg.mid - seed.mid).dot(n_seed).abs();
                    if dist <= 1.5 {
                        g.push(ei);
                        placed = true;
                        break;
                    }
                }
            }
            if !placed {
                groups.push(vec![ei]);
            }
        }

        for g in groups {
            let mut sum_dir = Vec2::ZERO;
            let seed_dir = edge_geoms[g[0]].dir;
            let mut total_len = 0.0;
            for &ei in &g {
                let eg = &edge_geoms[ei];
                let d = if eg.dir.dot(seed_dir) >= 0.0 { eg.dir } else { eg.dir * -1.0 };
                sum_dir = sum_dir + d * eg.len;
                total_len += eg.len;
            }
            let mut axis = sum_dir.normalized().unwrap_or(seed_dir);
            if axis.x < -1e-6 || (axis.x.abs() <= 1e-6 && axis.y < 0.0) {
                axis = axis * -1.0;
            }
            let mut min_t = f64::INFINITY;
            let mut max_t = f64::NEG_INFINITY;
            let mut p1 = edge_geoms[g[0]].p1;
            let mut p2 = edge_geoms[g[0]].p2;
            for &ei in &g {
                for pt in [edge_geoms[ei].p1, edge_geoms[ei].p2] {
                    let t = pt.dot(axis);
                    if t < min_t {
                        min_t = t;
                        p1 = pt;
                    }
                    if t > max_t {
                        max_t = t;
                        p2 = pt;
                    }
                }
            }
            let span = (max_t - min_t).max(total_len);
            let proj_a = poly_proj_extent(&faces[a].polygon, axis);
            let proj_b = poly_proj_extent(&faces[b].polygon, axis);
            let cov_a = (span / proj_a.max(1e-6)).min(1.0);
            let cov_b = (span / proj_b.max(1e-6)).min(1.0);
            let overhang_a = (proj_a - span).max(0.0);
            let overhang_b = (proj_b - span).max(0.0);
            let max_cov = cov_a.max(cov_b);
            let is_ortho = axis.x.abs() >= 0.985 || axis.y.abs() >= 0.985;
            let is_diag_45 = (axis.x.abs() - axis.y.abs()).abs() <= 0.22;

            let is_stub = max_cov < 0.20
                || (total_len < 12.0 && max_cov < 0.35)
                || (!is_ortho && !is_diag_45 && total_len < 20.0 && max_cov < 0.45);

            let hi = cand_hinges.len();
            cand_hinges.push(CandHinge {
                a,
                b,
                edges: g,
                axis,
                p1,
                p2,
                total_len,
                proj_a,
                proj_b,
                cov_a,
                cov_b,
                overhang_a,
                overhang_b,
                is_ortho,
                is_diag_45,
                is_stub,
            });
            pair_to_hinges.entry((a, b)).or_default().push(hi);
        }
    }

    // If two panels share multiple non-collinear candidate hinges, only the longest can be a real fold
    for his in pair_to_hinges.values() {
        if his.len() > 1 {
            let best_hi = *his
                .iter()
                .max_by(|&&i, &&j| {
                    cand_hinges[i]
                        .total_len
                        .partial_cmp(&cand_hinges[j].total_len)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap();
            for &hi in his {
                if hi != best_hi {
                    cand_hinges[hi].is_stub = true;
                }
            }
        }
    }

    // Rescue any solid face that would be completely isolated if all its incident hinges were marked stub
    let mut non_stub_deg = vec![0usize; num_faces];
    for h in &cand_hinges {
        if !h.is_stub {
            non_stub_deg[h.a] += 1;
            non_stub_deg[h.b] += 1;
        }
    }
    for fi in 0..num_faces {
        if is_hole[fi] || non_stub_deg[fi] > 0 {
            continue;
        }
        if let Some((best_hi, _)) = cand_hinges
            .iter()
            .enumerate()
            .filter(|(_, h)| h.a == fi || h.b == fi)
            .max_by(|(_, x), (_, y)| {
                x.total_len
                    .partial_cmp(&y.total_len)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            cand_hinges[best_hi].is_stub = false;
            non_stub_deg[cand_hinges[best_hi].a] += 1;
            non_stub_deg[cand_hinges[best_hi].b] += 1;
        }
    }

    // 6. Phase 3: Build valid hinge adjacency, find Tarjan bridges, and solve each connected component
    let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); num_faces]; // face -> (neighbor, cand_hinge_idx)
    for (hi, h) in cand_hinges.iter().enumerate() {
        if !h.is_stub {
            adj[h.a].push((h.b, hi));
            adj[h.b].push((h.a, hi));
        }
    }

    // Tarjan's bridge-finding algorithm on the valid candidate hinge graph
    let mut is_bridge = vec![false; cand_hinges.len()];
    {
        let mut disc = vec![0usize; num_faces];
        let mut low = vec![0usize; num_faces];
        let mut timer = 0usize;
        fn dfs_bridges(
            u: usize,
            parent_hi: Option<usize>,
            adj: &[Vec<(usize, usize)>],
            disc: &mut [usize],
            low: &mut [usize],
            timer: &mut usize,
            is_bridge: &mut [bool],
        ) {
            *timer += 1;
            disc[u] = *timer;
            low[u] = *timer;
            for &(v, hi) in &adj[u] {
                if Some(hi) == parent_hi {
                    continue;
                }
                if disc[v] == 0 {
                    dfs_bridges(v, Some(hi), adj, disc, low, timer, is_bridge);
                    low[u] = low[u].min(low[v]);
                    if low[v] > disc[u] {
                        is_bridge[hi] = true;
                    }
                } else {
                    low[u] = low[u].min(disc[v]);
                }
            }
        }
        for fi in 0..num_faces {
            if !is_hole[fi] && disc[fi] == 0 {
                dfs_bridges(fi, None, &adj, &mut disc, &mut low, &mut timer, &mut is_bridge);
            }
        }
    }

    // Precompute 2D geometric bonuses for each valid candidate hinge:
    // (a) collinear_chain_len: other valid hinges collinear with this hinge (e.g. continuous B1 crease)
    // (b) outer_collinear_bonus: exterior cut edges of both faces meet collinearly at either hinge endpoint
    let mut collinear_chain_bonus = vec![0.0_f64; cand_hinges.len()];
    for i in 0..cand_hinges.len() {
        if cand_hinges[i].is_stub {
            continue;
        }
        let hi = &cand_hinges[i];
        let n_i = Vec2::new(-hi.axis.y, hi.axis.x);
        let mid_i = (hi.p1 + hi.p2) * 0.5;
        let mut count = 0usize;
        for j in 0..cand_hinges.len() {
            if i == j || cand_hinges[j].is_stub {
                continue;
            }
            let hj = &cand_hinges[j];
            if hi.axis.cross(hj.axis).abs() <= 0.08 {
                let mid_j = (hj.p1 + hj.p2) * 0.5;
                if (mid_j - mid_i).dot(n_i).abs() <= 1.2 {
                    count += 1;
                }
            }
        }
        collinear_chain_bonus[i] = (count as f64).min(3.0) / 3.0;
    }

    let mut outer_collinear_bonus = vec![0.0_f64; cand_hinges.len()];
    for (hi, h) in cand_hinges.iter().enumerate() {
        if h.is_stub {
            continue;
        }
        let mut matched_ends = 0usize;
        for end_pt in [h.p1, h.p2] {
            let mut ext_dirs_a: Vec<Vec2> = Vec::new();
            let mut ext_dirs_b: Vec<Vec2> = Vec::new();
            for (fid, out_vec) in [(h.a, &mut ext_dirs_a), (h.b, &mut ext_dirs_b)] {
                for &ei in &faces[fid].edge_indices {
                    let eg = &edge_geoms[ei];
                    let is_ext = eg.fa.is_none() || eg.fb.is_none();
                    if !is_ext || eg.len < 2.0 {
                        continue;
                    }
                    if eg.p1.dist(end_pt) <= 1.0 {
                        if let Some(d) = (eg.p2 - eg.p1).normalized() {
                            out_vec.push(d);
                        }
                    } else if eg.p2.dist(end_pt) <= 1.0 {
                        if let Some(d) = (eg.p1 - eg.p2).normalized() {
                            out_vec.push(d);
                        }
                    }
                }
            }
            let mut collinear_pair = false;
            for &da in &ext_dirs_a {
                for &db in &ext_dirs_b {
                    // Opposite directions (~180 deg) and roughly perpendicular to hinge
                    if da.dot(db) <= -0.96 && da.cross(h.axis).abs() >= 0.75 {
                        collinear_pair = true;
                        break;
                    }
                }
                if collinear_pair {
                    break;
                }
            }
            if collinear_pair {
                matched_ends += 1;
            }
        }
        outer_collinear_bonus[hi] = if matched_ends > 0 { 1.0 } else { 0.0 };
    }

    // Helper: measure if `child` has a tapered/rounded free tip opposite hinge `h`
    let free_tip_taper_bonus = |child: usize, h: &CandHinge| -> f64 {
        let poly = &faces[child].polygon;
        if poly.len() < 3 {
            return 0.0;
        }
        let u = h.axis;
        let mut n = Vec2::new(-u.y, u.x);
        if (faces[child].centroid - h.p1).dot(n) < 0.0 {
            n = n * -1.0;
        }
        let mut max_d = 0.0_f64;
        for &p in poly {
            max_d = max_d.max((p - h.p1).dot(n));
        }
        if max_d < 5.0 {
            return 0.0;
        }
        let mut near_min = f64::INFINITY;
        let mut near_max = f64::NEG_INFINITY;
        let mut far_min = f64::INFINITY;
        let mut far_max = f64::NEG_INFINITY;
        let mut far_verts = 0usize;
        let mut near_verts = 0usize;
        for &p in poly {
            let d = (p - h.p1).dot(n);
            let t = p.dot(u);
            if d <= max_d * 0.25 {
                near_min = near_min.min(t);
                near_max = near_max.max(t);
                near_verts += 1;
            }
            if d >= max_d * 0.75 {
                far_min = far_min.min(t);
                far_max = far_max.max(t);
                far_verts += 1;
            }
        }
        let near_w = (near_max - near_min).max(0.0);
        let far_w = (far_max - far_min).max(0.0);
        let mut bonus = 0.0_f64;
        if near_w > 5.0 && far_w < near_w * 0.94 {
            bonus += 0.65;
        }
        if far_verts > near_verts + 1 {
            // Rounded/chamfered corner arc at free tip
            bonus += 0.45;
        }
        bonus.min(1.0)
    };

    // Helper: 3D fold transform for `child` rotating +90° upward from `parent_xf` around hinge `h`
    let fold_child_xf = |parent_xf: Transform3D, h: &CandHinge, child: usize| -> Transform3D {
        let c = faces[child].centroid;
        let u2 = h.p2 - h.p1;
        let d2 = c - h.p1;
        let (a, b) = if u2.cross(d2) >= 0.0 {
            (h.p1, h.p2)
        } else {
            (h.p2, h.p1)
        };
        let origin = Vec3::new(a.x, a.y, 0.0);
        let axis = Vec3::new(b.x - a.x, b.y - a.y, 0.0).normalized();
        let local_rot = Transform3D::rotation_around_axis(origin, axis, std::f64::consts::FRAC_PI_2);
        parent_xf.compose(&local_rot)
    };

    // Solve each connected component of solid faces
    let mut comp_visited = vec![false; num_faces];
    let mut hinge_selected = vec![false; cand_hinges.len()];

    for start_f in 0..num_faces {
        if is_hole[start_f] || comp_visited[start_f] {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        comp_visited[start_f] = true;
        q.push_back(start_f);
        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &(v, _) in &adj[u] {
                if !comp_visited[v] {
                    comp_visited[v] = true;
                    q.push_back(v);
                }
            }
        }
        if comp.len() <= 1 {
            continue;
        }

        // Choose BASE (root) for this component
        let mut root = preferred_base_pt.and_then(|pt| {
            comp.iter()
                .copied()
                .filter(|&fi| {
                    let f = &faces[fi];
                    pt.x >= f.bbox_min.x
                        && pt.x <= f.bbox_max.x
                        && pt.y >= f.bbox_min.y
                        && pt.y <= f.bbox_max.y
                        && point_in_polygon(pt, &f.polygon)
                })
                .min_by(|&a, &b| {
                    faces[a]
                        .area
                        .partial_cmp(&faces[b].area)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

        if root.is_none() {
            let max_area = comp.iter().map(|&fi| faces[fi].area).fold(1.0_f64, f64::max);
            let max_deg = comp.iter().map(|&fi| adj[fi].len()).max().unwrap_or(1).max(1) as f64;
            let mut best_score = -1.0;
            for &fi in &comp {
                let ext_ratio = faces[fi].ext_len / faces[fi].perim.max(1e-6);
                let interior_bonus = if ext_ratio < 0.05 { 0.12 } else { 0.0 };
                let score = 0.48 * (adj[fi].len() as f64 / max_deg)
                    + 0.40 * (faces[fi].area / max_area)
                    + interior_bonus;
                if score > best_score {
                    best_score = score;
                    root = Some(fi);
                }
            }
        }
        let root = root.unwrap_or(comp[0]);

        // Unweighted BFS distance from root in valid hinge graph
        let mut bfs_dist = vec![usize::MAX; num_faces];
        bfs_dist[root] = 0;
        let mut bq = VecDeque::new();
        bq.push_back(root);
        while let Some(u) = bq.pop_front() {
            for &(v, _) in &adj[u] {
                if bfs_dist[v] == usize::MAX {
                    bfs_dist[v] = bfs_dist[u] + 1;
                    bq.push_back(v);
                }
            }
        }

        // Detect double-wall / rollover walls: a non-root face `p` that has an outward bridge child
        // (moving away from `root`) along some axis `rollover_axis[p]`.
        let mut rollover_axis: Vec<Option<Vec2>> = vec![None; num_faces];
        for &fi in &comp {
            if fi == root {
                continue;
            }
            for &(nb, hi) in &adj[fi] {
                if is_bridge[hi] && bfs_dist[nb] > bfs_dist[fi] {
                    rollover_axis[fi] = Some(cand_hinges[hi].axis);
                    break;
                }
            }
        }

        // Kinematic tree state
        let mut in_tree = vec![false; num_faces];
        let mut tree_depth = vec![usize::MAX; num_faces];
        let mut parent_hinge_of: Vec<Option<usize>> = vec![None; num_faces];
        let mut xf_3d: Vec<Option<Transform3D>> = vec![None; num_faces];

        in_tree[root] = true;
        tree_depth[root] = 0;
        xf_3d[root] = Some(Transform3D::IDENTITY);

        // Helper to attach `child` via hinge `hi` from already-in-tree `parent`
        let attach_face = |parent: usize,
                           child: usize,
                           hi: usize,
                           in_tree: &mut [bool],
                           tree_depth: &mut [usize],
                           parent_hinge_of: &mut [Option<usize>],
                           xf_3d: &mut [Option<Transform3D>],
                           hinge_selected: &mut [bool]| {
            in_tree[child] = true;
            tree_depth[child] = tree_depth[parent] + 1;
            parent_hinge_of[child] = Some(hi);
            hinge_selected[hi] = true;
            let pxf = xf_3d[parent].unwrap_or(Transform3D::IDENTITY);
            xf_3d[child] = Some(fold_child_xf(pxf, &cand_hinges[hi], child));
        };

        // Pass 1A: Attach direct neighbors of BASE (depth-1 walls)
        for &(nb, hi) in &adj[root] {
            if !in_tree[nb] {
                attach_face(
                    root,
                    nb,
                    hi,
                    &mut in_tree,
                    &mut tree_depth,
                    &mut parent_hinge_of,
                    &mut xf_3d,
                    &mut hinge_selected,
                );
            }
        }

        // Pass 1B: Expand mandatory bridge chains AND pure-interior spine chains (e.g. Side1->Side2->Side3->Side4 in zero-gap B1)
        let mut shell_changed = true;
        while shell_changed {
            shell_changed = false;
            for &u in &comp {
                if !in_tree[u] {
                    continue;
                }
                let u_ext = faces[u].ext_len / faces[u].perim.max(1e-6);
                let u_is_interior_spine = u_ext < 0.05 && rollover_axis[u].is_none();
                for &(v, hi) in &adj[u] {
                    if in_tree[v] {
                        continue;
                    }
                    let v_ext = faces[v].ext_len / faces[v].perim.max(1e-6);
                    let v_is_interior_spine = v_ext < 0.05 && rollover_axis[v].is_none();
                    if is_bridge[hi] || (u_is_interior_spine && v_is_interior_spine) {
                        attach_face(
                            u,
                            v,
                            hi,
                            &mut in_tree,
                            &mut tree_depth,
                            &mut parent_hinge_of,
                            &mut xf_3d,
                            &mut hinge_selected,
                        );
                        shell_changed = true;
                    }
                }
            }
        }

        // Compute 3D Box Envelope & 3D Shell Wall Planes from BASE + depth-1 walls + interior spine
        let mut env_min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut env_max = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        struct ShellWall3D {
            face_id: usize,
            normal: Vec3,
            centroid: Vec3,
            bmin: Vec3,
            bmax: Vec3,
        }
        let mut shell_walls: Vec<ShellWall3D> = Vec::new();

        for &fi in &comp {
            if !in_tree[fi] {
                continue;
            }
            let fi_ext = faces[fi].ext_len / faces[fi].perim.max(1e-6);
            let is_core_shell = fi == root
                || tree_depth[fi] == 1
                || (fi_ext < 0.05 && rollover_axis[fi].is_none());
            if !is_core_shell {
                continue;
            }
            let xf = xf_3d[fi].unwrap_or(Transform3D::IDENTITY);
            let mut wmin = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut wmax = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for &p in &faces[fi].polygon {
                let q = xf.transform_point(Vec3::new(p.x, p.y, 0.0));
                env_min.x = env_min.x.min(q.x);
                env_min.y = env_min.y.min(q.y);
                env_min.z = env_min.z.min(q.z);
                env_max.x = env_max.x.max(q.x);
                env_max.y = env_max.y.max(q.y);
                env_max.z = env_max.z.max(q.z);
                wmin.x = wmin.x.min(q.x);
                wmin.y = wmin.y.min(q.y);
                wmin.z = wmin.z.min(q.z);
                wmax.x = wmax.x.max(q.x);
                wmax.y = wmax.y.max(q.y);
                wmax.z = wmax.z.max(q.z);
            }
            let normal = xf.transform_dir(Vec3::new(0.0, 0.0, 1.0)).normalized();
            let c3 = xf.transform_point(Vec3::new(faces[fi].centroid.x, faces[fi].centroid.y, 0.0));
            shell_walls.push(ShellWall3D {
                face_id: fi,
                normal,
                centroid: c3,
                bmin: wmin,
                bmax: wmax,
            });
        }
        let box_scale = ((env_max.x - env_min.x)
            .max(env_max.y - env_min.y)
            .max(env_max.z - env_min.z))
            .max(50.0);

        // Helper: 3D protrusion outside box envelope + 3D coplanar collision with a core shell wall
        let eval_3d_fit = |pxf: Transform3D, parent: usize, child: usize, h: &CandHinge| -> (f64, f64) {
            let cxf = fold_child_xf(pxf, h, child);
            let margin = 6.0;
            let mut max_out = 0.0_f64;
            for &p in &faces[child].polygon {
                let q = cxf.transform_point(Vec3::new(p.x, p.y, 0.0));
                let ox = (env_min.x - margin - q.x).max(q.x - (env_max.x + margin)).max(0.0);
                let oy = (env_min.y - margin - q.y).max(q.y - (env_max.y + margin)).max(0.0);
                let oz = (env_min.z - margin - q.z).max(q.z - (env_max.z + margin)).max(0.0);
                let out = (ox * ox + oy * oy + oz * oz).sqrt();
                max_out = max_out.max(out);
            }

            let cn = cxf.transform_dir(Vec3::new(0.0, 0.0, 1.0)).normalized();
            let cc = cxf.transform_point(Vec3::new(faces[child].centroid.x, faces[child].centroid.y, 0.0));
            let mut wall_overlap = 0.0_f64;
            for w in &shell_walls {
                if w.face_id == parent {
                    continue;
                }
                if cn.dot(w.normal).abs() >= 0.94 {
                    let plane_dist = (cc - w.centroid).dot(w.normal).abs();
                    if plane_dist <= 8.0 {
                        let pad = 3.0;
                        if cc.x >= w.bmin.x - pad
                            && cc.x <= w.bmax.x + pad
                            && cc.y >= w.bmin.y - pad
                            && cc.y <= w.bmax.y + pad
                            && cc.z >= w.bmin.z - pad
                            && cc.z <= w.bmax.z + pad
                        {
                            wall_overlap = 1.0;
                            break;
                        }
                    }
                }
            }
            (max_out, wall_overlap)
        };

        // Pass 2: Attach all remaining faces in the component by scoring every available parent hinge
        loop {
            let mut best_choice: Option<(f64, usize, usize, usize)> = None; // (score, parent, child, hi)
            let mut any_remaining = false;

            for &c in &comp {
                if in_tree[c] {
                    continue;
                }
                any_remaining = true;

                let mut cand_parents: Vec<(usize, usize)> = Vec::new();
                for &(p, hi) in &adj[c] {
                    if in_tree[p] {
                        cand_parents.push((p, hi));
                    }
                }
                if cand_parents.is_empty() {
                    continue;
                }

                // If `c` has a single parent in the entire graph, attach immediately with top priority
                if adj[c].len() == 1 {
                    let (p, hi) = cand_parents[0];
                    best_choice = Some((1e6, p, c, hi));
                    break;
                }

                let mut best_for_c: Option<(f64, usize, usize)> = None;
                let mut second_for_c = f64::NEG_INFINITY;

                for &(p, hi) in &cand_parents {
                    let h = &cand_hinges[hi];
                    let min_cov = h.cov_a.min(h.cov_b);
                    let avg_cov = 0.5 * (h.cov_a + h.cov_b);
                    let ov_ratio = (h.overhang_a / h.proj_a.max(1e-6))
                        .max(h.overhang_b / h.proj_b.max(1e-6));

                    let pxf = xf_3d[p].unwrap_or(Transform3D::IDENTITY);
                    let (max_out_3d, wall_overlap_3d) = eval_3d_fit(pxf, p, c, h);
                    let protrusion_pen = 8.0 * (max_out_3d / box_scale).min(1.5);

                    // Rollover wall penalty: if `p` has an outward bridge along an axis perpendicular to `h`
                    let rollover_pen = if let Some(ra) = rollover_axis[p] {
                        if ra.cross(h.axis).abs() >= 0.70 {
                            4.5
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };

                    // Pure interior spine parent bonus (e.g. Side2 in zero-gap B1, NOT a rollover wall)
                    let p_ext = faces[p].ext_len / faces[p].perim.max(1e-6);
                    let spine_bonus = if p_ext < 0.05 && rollover_axis[p].is_none() {
                        2.2
                    } else {
                        0.0
                    };

                    // Penalize adding a perpendicular child to an exterior flap (depth >= 1)
                    // when `p` is NOT a direct wall of BASE competing with a rollover wall
                    let perp_parent_pen = if let Some(phi) = parent_hinge_of[p] {
                        let is_perp = cand_hinges[phi].axis.cross(h.axis).abs() >= 0.70;
                        if is_perp && p_ext > 0.25 && tree_depth[p] >= 2 {
                            2.5
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };

                    // Extra collinearity bonus if `h` is collinear with an already-selected fold hinge
                    let mut selected_collinear = 0.0;
                    let n_h = Vec2::new(-h.axis.y, h.axis.x);
                    let mid_h = (h.p1 + h.p2) * 0.5;
                    for (ohi, &sel) in hinge_selected.iter().enumerate() {
                        if !sel {
                            continue;
                        }
                        let oh = &cand_hinges[ohi];
                        if h.axis.cross(oh.axis).abs() <= 0.08 {
                            let mid_o = (oh.p1 + oh.p2) * 0.5;
                            if (mid_o - mid_h).dot(n_h).abs() <= 1.2 {
                                selected_collinear = 1.0;
                                break;
                            }
                        }
                    }

                    let tip_bonus = free_tip_taper_bonus(c, h);
                    let ortho_bonus = if h.is_ortho { 0.5 } else { 0.0 };

                    let score = 3.0 * min_cov
                        + 1.5 * avg_cov
                        - 3.5 * ov_ratio
                        - protrusion_pen
                        - 2.2 * wall_overlap_3d
                        - rollover_pen
                        + spine_bonus
                        - perp_parent_pen
                        + 1.0 * outer_collinear_bonus[hi]
                        + 0.8 * tip_bonus
                        + 0.6 * collinear_chain_bonus[hi]
                        + 0.8 * selected_collinear
                        + ortho_bonus
                        - 0.25 * (tree_depth[p] as f64);

                    if let Some((bs, _, _)) = best_for_c {
                        if score > bs {
                            second_for_c = bs;
                            best_for_c = Some((score, p, hi));
                        } else if score > second_for_c {
                            second_for_c = score;
                        }
                    } else {
                        best_for_c = Some((score, p, hi));
                    }
                }

                if let Some((score, p, hi)) = best_for_c {
                    // Prefer attaching faces with all parents already in tree or highest confidence score
                    let all_nbrs_in = adj[c].iter().all(|&(nb, _)| in_tree[nb]);
                    let priority = score + if all_nbrs_in { 0.5 } else { 0.0 };
                    if best_choice.map_or(true, |(bs, _, _, _)| priority > bs) {
                        best_choice = Some((priority, p, c, hi));
                    }
                }
            }

            let Some((_, p, c, hi)) = best_choice else {
                if !any_remaining {
                    break;
                }
                break;
            };
            attach_face(
                p,
                c,
                hi,
                &mut in_tree,
                &mut tree_depth,
                &mut parent_hinge_of,
                &mut xf_3d,
                &mut hinge_selected,
            );

            // Immediately expand any mandatory bridges from the newly attached face
            let mut bq2 = VecDeque::new();
            bq2.push_back(c);
            while let Some(u) = bq2.pop_front() {
                for &(v, bhi) in &adj[u] {
                    if !in_tree[v] && is_bridge[bhi] {
                        attach_face(
                            u,
                            v,
                            bhi,
                            &mut in_tree,
                            &mut tree_depth,
                            &mut parent_hinge_of,
                            &mut xf_3d,
                            &mut hinge_selected,
                        );
                        bq2.push_back(v);
                    }
                }
            }
        }
    }

    // 7. Phase 4: Re-enable valid 45° diagonal bellows / corner gusset creases
    //    (two exterior corner triangles connected by a ~45° diagonal fold, folding off perpendicular walls).
    for (hi, h) in cand_hinges.iter().enumerate() {
        if h.is_stub || hinge_selected[hi] || !h.is_diag_45 {
            continue;
        }
        let min_cov = h.cov_a.min(h.cov_b);
        if min_cov < 0.70 {
            continue;
        }
        let fa = &faces[h.a];
        let fb = &faces[h.b];
        if fa.ext_len < 2.0 || fb.ext_len < 2.0 {
            continue;
        }
        let area_ratio = fa.area.max(fb.area) / fa.area.min(fb.area).max(1e-6);
        if area_ratio <= 3.5 && fa.polygon.len() <= 5 && fb.polygon.len() <= 5 {
            hinge_selected[hi] = true;
        }
    }

    // 8. Mark undirected edges belonging to selected hinges as Fold; everything else is Cut
    let mut edge_is_fold = vec![false; edges.len()];
    let mut edge_touches_hole = vec![false; edges.len()];
    for (ei, eg) in edge_geoms.iter().enumerate() {
        if eg.fa.map_or(false, |f| is_hole[f]) || eg.fb.map_or(false, |f| is_hole[f]) {
            edge_touches_hole[ei] = true;
        }
    }
    for (hi, h) in cand_hinges.iter().enumerate() {
        if hinge_selected[hi] {
            for &ei in &h.edges {
                edge_is_fold[ei] = true;
            }
        }
    }

    // 9. Apply classification back to document segments (preserving auxiliary segments untouched
    //    and preserving IDs where unsplit)
    doc.push_undo();
    let mut new_segs = Vec::with_capacity(orig_segs.len());
    let mut cut_count = 0usize;
    let mut fold_count = 0usize;

    for (i, seg) in orig_segs.into_iter().enumerate() {
        if is_auxiliary_segment(&seg) {
            new_segs.push(seg);
            continue;
        }
        if seg_subs[i].is_empty() {
            let mut s = seg;
            s.kind = StrokeKind::Cut;
            s.stroke_color = Some(StrokeKind::Cut.default_rgb());
            new_segs.push(s);
            cut_count += 1;
            continue;
        }

        // Build runs of consecutive sub-edges with the same kind, tracking whether a Cut run
        // is purely an open exterior-gap stub (never a hole edge and never between two solid faces)
        struct Run {
            t0: f64,
            t1: f64,
            kind: StrokeKind,
            pure_exterior_gap: bool,
        }
        let mut runs: Vec<Run> = Vec::new();
        for &(t0, t1, ei) in &seg_subs[i] {
            let kind = if edge_is_fold[ei] {
                StrokeKind::Fold
            } else {
                StrokeKind::Cut
            };
            let eg = &edge_geoms[ei];
            let is_pure_ext_gap = kind == StrokeKind::Cut
                && !edge_touches_hole[ei]
                && (eg.fa.is_none() || eg.fb.is_none());

            if let Some(last) = runs.last_mut() {
                if last.kind == kind && (t0 - last.t1).abs() < 1e-3 {
                    last.t1 = t1;
                    last.pure_exterior_gap = last.pure_exterior_gap && is_pure_ext_gap;
                    continue;
                }
            }
            runs.push(Run {
                t0,
                t1,
                kind,
                pure_exterior_gap: is_pure_ext_gap,
            });
        }

        // Only absorb tiny open exterior air-gap stubs (e.g. 2..6 mm B1 flap-slot kerf ends)
        // along a segment whose main span is a Fold line.
        // NEVER absorb edges belonging to holes ("ojos") or cuts between solid panels!
        let seg_len = seg.length();
        if runs.len() > 1 && runs.iter().any(|r| r.kind == StrokeKind::Fold) {
            for r in &mut runs {
                if r.kind == StrokeKind::Cut
                    && r.pure_exterior_gap
                    && (r.t1 - r.t0) * seg_len <= 6.5
                {
                    r.kind = StrokeKind::Fold;
                }
            }
            let mut merged: Vec<Run> = Vec::with_capacity(runs.len());
            for r in runs {
                if let Some(last) = merged.last_mut() {
                    if last.kind == r.kind && (r.t0 - last.t1).abs() < 1e-3 {
                        last.t1 = r.t1;
                        continue;
                    }
                }
                merged.push(r);
            }
            runs = merged;
        }

        if runs.len() == 1 {
            let kind = runs[0].kind;
            let mut s = seg;
            s.kind = kind;
            s.stroke_color = Some(kind.default_rgb());
            new_segs.push(s);
            if kind == StrokeKind::Fold {
                fold_count += 1;
            } else {
                cut_count += 1;
            }
        } else {
            let dir = seg.p2 - seg.p1;
            let group_id = seg.group_id;
            for r in runs {
                let sp1 = seg.p1 + dir * r.t0;
                let sp2 = seg.p1 + dir * r.t1;
                if sp1.dist(sp2) < MIN_SEG_LEN {
                    continue;
                }
                let id = doc.alloc_id();
                new_segs.push(crate::model::Segment {
                    id,
                    p1: sp1,
                    p2: sp2,
                    kind: r.kind,
                    stroke_color: Some(r.kind.default_rgb()),
                    group_id,
                });
                if r.kind == StrokeKind::Fold {
                    fold_count += 1;
                } else {
                    cut_count += 1;
                }
            }
        }
    }

    doc.segments = new_segs;
    doc.mark_changed();
    (cut_count, fold_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry;
    use crate::templates;

    #[test]
    #[ignore = "Medición manual de rendimiento en modo release"]
    fn benchmark_sparse_dielines() {
        use std::time::Instant;
        let mut doc = Document::new();
        for i in 0..3000 {
            let p = Vec2::new((i % 60) as f64 * 32.0, (i / 60) as f64 * 24.0);
            geometry::add_rectangle(&mut doc, p, p + Vec2::new(30.0, 20.0), StrokeKind::Cut, None).unwrap();
        }
        for s in &mut doc.segments {
            s.group_id = None;
        }
        for _ in 0..5 {
            let start = Instant::now();
            let graph = build_planar_graph(&doc, None);
            let planar = start.elapsed();
            assert_eq!(graph.faces.len(), 3000);
            let start = Instant::now();
            let circles = geometry::detect_circles(&doc);
            let circles_time = start.elapsed();
            assert!(circles.is_empty());
            println!("{} segmentos, caras {planar:?}, círculos {circles_time:?}", doc.segments.len());
        }
    }

    #[test]
    fn long_edges_preserve_nearby_hinges() {
        let mut doc = Document::new();
        geometry::add_rectangle(&mut doc, Vec2::ZERO, Vec2::new(10000.0, 100.0), StrokeKind::Cut, None).unwrap();
        for x in [5000.0, 5000.6] {
            doc.add_segment(Vec2::new(x, 0.0), Vec2::new(x, 100.0), StrokeKind::Fold, None, None);
        }
        let graph = build_planar_graph(&doc, None);
        assert_eq!(graph.faces.len(), 3);
        assert_eq!(graph.hinges.len(), 2);
    }

    #[test]
    fn repeated_planar_build_preserves_ids() {
        let doc = templates::generate_b1_box(&templates::B1Params::default());
        let signature = || {
            let graph = build_planar_graph(&doc, None);
            graph.hinges.into_iter().map(|h| (h.id, h.p1, h.p2, h.face_a, h.face_b)).collect::<Vec<_>>()
        };
        let first = signature();
        assert!(!first.is_empty());
        for _ in 0..4 {
            assert_eq!(signature(), first);
        }
    }

    #[test]
    fn test_classify_cuts_and_folds_b1() {
        let mut doc = templates::generate_b1_box(&templates::B1Params::default());
        let expected_cuts = doc.segments.iter().filter(|s| s.kind == StrokeKind::Cut).count();
        let expected_folds = doc.segments.iter().filter(|s| s.kind == StrokeKind::Fold).count();
        // Strip all colors and force everything to Cut + black
        for s in &mut doc.segments {
            s.kind = StrokeKind::Cut;
            s.stroke_color = Some([0, 0, 0]);
        }
        let (cuts, folds) = classify_cuts_and_folds(&mut doc);
        assert_eq!(cuts, expected_cuts);
        assert_eq!(folds, expected_folds);
        assert!(doc.segments.iter().all(|s| s.stroke_color == Some(s.kind.default_rgb())));
    }

    #[test]
    fn test_planar_cross_five_faces_four_hinges() {
        let mut doc = Document::new();
        // Base 100x80 at [0,100] x [0,80] with 4 fold edges
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);

        // 4 outer flaps of depth 30mm (Cut)
        // Bottom flap
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        // Top flap
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);
        // Left flap
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-30.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 0.0), Vec2::new(-30.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-30.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None);
        // Right flap
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(130.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 0.0), Vec2::new(130.0, 80.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(130.0, 80.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        assert_eq!(graph.faces.len(), 5, "Expected 1 base + 4 flaps = 5 faces");
        assert_eq!(graph.hinges.len(), 4, "Expected 4 fold hinges");
        let base_id = graph.base_face_id.expect("Should select a base face");
        let base = &graph.faces[base_id];
        assert!((base.area_mm2 - 8000.0).abs() < 1.0, "Base should be the 100x80 center panel");
        assert_eq!(base.label, "BASE");
    }

    #[test]
    fn test_planar_t_junction_split() {
        let mut doc = Document::new();
        // Outer 100x50 rectangle + vertical fold line splitting it in half
        geometry::add_rectangle(&mut doc, Vec2::new(0.0, 0.0), Vec2::new(100.0, 50.0), StrokeKind::Cut, None).unwrap();
        doc.add_segment(Vec2::new(50.0, 0.0), Vec2::new(50.0, 50.0), StrokeKind::Fold, None, None);

        let graph = build_planar_graph(&doc, None);
        assert_eq!(graph.faces.len(), 2, "T-junction split should produce 2 faces");
        assert_eq!(graph.hinges.len(), 1, "Should detect 1 fold hinge between the 2 halves");
    }

    /// Reconstructs the exact double-wall automount tray from the user's screenshots:
    /// - BASE (578.3 x 592.4)
    /// - Left & right single walls A1, A5 (width 141.7)
    /// - Top & bottom double-wall rollovers (Solapa-sup-4 -> Solapa-sup-1 -> Solapa-sup-5,
    ///   and Solapa-inf-3 -> Solapa-inf-4 -> Solapa-inf-2)
    /// - 4 corner dust flaps (Solapa-sup-2, Solapa-sup-7, Solapa-inf-1, Solapa-inf-5) with rounded/tapered tips
    ///   and vertical separation cuts against Solapa-sup-4 / Solapa-inf-3
    /// - 4 locking slots ("ojos": Solapa-sup-3, Solapa-sup-6, A2, A4) embedded in BASE along the top/bottom hinges
    /// - 4 tiny slanted corner retranqueos (Photo 3 detail!)
    #[test]
    fn test_classify_double_wall_tray_with_ojos_and_retranqueos() {
        let mut doc = Document::new();
        let w = 578.3;
        let l = 592.4;
        let h = 141.7;
        let strip = 6.0;
        let flap_ext = 200.0; // Corner flap extends past h (like Image 2)
        let rx = 2.0; // Retranqueo horizontal offset (Photo 3)
        let ry = 4.0; // Retranqueo vertical offset (Photo 3)

        // Expected FOLD segments (red):
        // 1. Left & right vertical hinges of BASE (A1 <-> BASE, A5 <-> BASE)
        doc.add_segment(Vec2::new(0.0, ry), Vec2::new(0.0, l - ry), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(w, ry), Vec2::new(w, l - ry), StrokeKind::Fold, None, None);
        // 2. Top & bottom horizontal hinges of BASE (split around 2 locking slots each)
        let s1_a = 95.0;
        let s1_b = 165.0;
        let s2_a = w - 165.0;
        let s2_b = w - 95.0;
        let slot_h = 8.0;
        for &y_h in &[0.0, l] {
            doc.add_segment(Vec2::new(-rx, y_h), Vec2::new(s1_a, y_h), StrokeKind::Fold, None, None);
            doc.add_segment(Vec2::new(s1_b, y_h), Vec2::new(s2_a, y_h), StrokeKind::Fold, None, None);
            doc.add_segment(Vec2::new(s2_b, y_h), Vec2::new(w + rx, y_h), StrokeKind::Fold, None, None);
        }
        // 3. 4 horizontal corner-flap hinges (A1 <-> Solapa-sup-2/inf-1, A5 <-> Solapa-sup-7/inf-5)
        doc.add_segment(Vec2::new(-h, l - ry), Vec2::new(0.0, l - ry), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(w, l - ry), Vec2::new(w + h, l - ry), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(-h, ry), Vec2::new(0.0, ry), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(w, ry), Vec2::new(w + h, ry), StrokeKind::Fold, None, None);
        // 4. Top & bottom double-wall strip hinges (Solapa-sup-4/1/5 and Solapa-inf-3/4/2)
        doc.add_segment(Vec2::new(-rx, l + h), Vec2::new(w + rx, l + h), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, l + h + strip), Vec2::new(w, l + h + strip), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(-rx, -h), Vec2::new(w + rx, -h), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, -h - strip), Vec2::new(w, -h - strip), StrokeKind::Fold, None, None);

        // Expected CUT segments (blue):
        // A. The 4 tiny slanted retranqueos (Photo 3!)
        doc.add_segment(Vec2::new(-rx, l), Vec2::new(0.0, l - ry), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, l), Vec2::new(w, l - ry), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-rx, 0.0), Vec2::new(0.0, ry), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, 0.0), Vec2::new(w, ry), StrokeKind::Cut, None, None);

        // B. The 4 locking slots ("ojos": Solapa-sup-3, Solapa-sup-6, A2, A4) — ALL 4 SIDES MUST BE CUT!
        for &(xa, xb) in &[(s1_a, s1_b), (s2_a, s2_b)] {
            // Top slots inside BASE
            doc.add_segment(Vec2::new(xa, l), Vec2::new(xb, l), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xa, l), Vec2::new(xa, l - slot_h), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xa, l - slot_h), Vec2::new(xb, l - slot_h), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xb, l - slot_h), Vec2::new(xb, l), StrokeKind::Cut, None, None);
            // Bottom slots inside BASE
            doc.add_segment(Vec2::new(xa, 0.0), Vec2::new(xb, 0.0), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xa, 0.0), Vec2::new(xa, slot_h), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xa, slot_h), Vec2::new(xb, slot_h), StrokeKind::Cut, None, None);
            doc.add_segment(Vec2::new(xb, slot_h), Vec2::new(xb, 0.0), StrokeKind::Cut, None, None);
        }

        // C. The 4 vertical separation cuts between corner flaps and top/bottom walls!
        doc.add_segment(Vec2::new(-rx, l), Vec2::new(-rx, l + h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, l), Vec2::new(w + rx, l + h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-rx, 0.0), Vec2::new(-rx, -h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, 0.0), Vec2::new(w + rx, -h), StrokeKind::Cut, None, None);

        // D. Outer perimeter of A1, A5
        doc.add_segment(Vec2::new(-h, ry), Vec2::new(-h, l - ry), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + h, ry), Vec2::new(w + h, l - ry), StrokeKind::Cut, None, None);

        // E. Outer perimeter of the 4 corner flaps (extending to flap_ext with chamfered inner top corner)
        // Top-left (Solapa-sup-2)
        doc.add_segment(Vec2::new(-h, l - ry), Vec2::new(-h, l + flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-h, l + flap_ext), Vec2::new(-20.0, l + flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-20.0, l + flap_ext), Vec2::new(-rx - 10.0, l + h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-rx - 10.0, l + h), Vec2::new(-rx, l + h), StrokeKind::Cut, None, None);
        // Top-right (Solapa-sup-7)
        doc.add_segment(Vec2::new(w + h, l - ry), Vec2::new(w + h, l + flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + h, l + flap_ext), Vec2::new(w + 20.0, l + flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + 20.0, l + flap_ext), Vec2::new(w + rx + 10.0, l + h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx + 10.0, l + h), Vec2::new(w + rx, l + h), StrokeKind::Cut, None, None);
        // Bottom-left (Solapa-inf-1)
        doc.add_segment(Vec2::new(-h, ry), Vec2::new(-h, -flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-h, -flap_ext), Vec2::new(-20.0, -flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-20.0, -flap_ext), Vec2::new(-rx - 10.0, -h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-rx - 10.0, -h), Vec2::new(-rx, -h), StrokeKind::Cut, None, None);
        // Bottom-right (Solapa-inf-5)
        doc.add_segment(Vec2::new(w + h, ry), Vec2::new(w + h, -flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + h, -flap_ext), Vec2::new(w + 20.0, -flap_ext), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + 20.0, -flap_ext), Vec2::new(w + rx + 10.0, -h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx + 10.0, -h), Vec2::new(w + rx, -h), StrokeKind::Cut, None, None);

        // F. Outer perimeter of top & bottom narrow strips + rollover walls
        // Top strip ends + Solapa-sup-5
        doc.add_segment(Vec2::new(-rx, l + h), Vec2::new(0.0, l + h + strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, l + h), Vec2::new(w, l + h + strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, l + h + strip), Vec2::new(0.0, l + 2.0 * h + strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, l + 2.0 * h + strip), Vec2::new(w, l + 2.0 * h + strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w, l + 2.0 * h + strip), Vec2::new(w, l + h + strip), StrokeKind::Cut, None, None);
        // Bottom strip ends + Solapa-inf-2
        doc.add_segment(Vec2::new(-rx, -h), Vec2::new(0.0, -h - strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w + rx, -h), Vec2::new(w, -h - strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -h - strip), Vec2::new(0.0, -2.0 * h - strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -2.0 * h - strip), Vec2::new(w, -2.0 * h - strip), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(w, -2.0 * h - strip), Vec2::new(w, -h - strip), StrokeKind::Cut, None, None);

        let ground_truth: Vec<(Vec2, Vec2, StrokeKind)> =
            doc.segments.iter().map(|s| (s.p1, s.p2, s.kind)).collect();
        let expected_folds = ground_truth.iter().filter(|s| s.2 == StrokeKind::Fold).count();
        let expected_cuts = ground_truth.iter().filter(|s| s.2 == StrokeKind::Cut).count();

        // Wipe ALL segments to blue Cut (simulating all-blue imported die!)
        for s in &mut doc.segments {
            s.kind = StrokeKind::Cut;
            s.stroke_color = None;
        }

        let (cuts, folds) = classify_cuts_and_folds(&mut doc);
        assert_eq!(folds, expected_folds, "Exact fold count mismatch");
        assert_eq!(cuts, expected_cuts, "Exact cut count mismatch");

        // Verify EVERY SINGLE segment matches ground truth!
        for (idx, (p1, p2, exp_kind)) in ground_truth.iter().enumerate() {
            let got = doc.segments[idx].kind;
            assert_eq!(
                got, *exp_kind,
                "Segment #{idx} ({:.1},{:.1})->({:.1},{:.1}) expected {:?}, got {:?}",
                p1.x, p1.y, p2.x, p2.y, exp_kind, got
            );
        }

        // Now also test ROTATED 90° (proving 100% rotation invariance!) AND with single unsplit
        // top/bottom hinge lines crossing right over the locking slots!
        let mut rot_doc = Document::new();
        for (p1, p2, k) in &ground_truth {
            // Rotate 90 deg CCW: (x, y) -> (-y, x)
            rot_doc.add_segment(Vec2::new(-p1.y, p1.x), Vec2::new(-p2.y, p2.x), *k, None, None);
        }
        let rot_gt: Vec<(Vec2, Vec2, StrokeKind)> =
            rot_doc.segments.iter().map(|s| (s.p1, s.p2, s.kind)).collect();
        for s in &mut rot_doc.segments {
            s.kind = StrokeKind::Cut;
            s.stroke_color = None;
        }
        let (rc, rf) = classify_cuts_and_folds(&mut rot_doc);
        assert_eq!(rf, expected_folds, "Rotated 90° fold count mismatch");
        assert_eq!(rc, expected_cuts, "Rotated 90° cut count mismatch");
        for (idx, (p1, p2, exp_kind)) in rot_gt.iter().enumerate() {
            assert_eq!(
                rot_doc.segments[idx].kind, *exp_kind,
                "Rotated 90° segment #{idx} ({:.1},{:.1})->({:.1},{:.1}) mismatch",
                p1.x, p1.y, p2.x, p2.y
            );
        }
    }

    #[test]
    fn test_classify_zero_gap_b1_box() {
        let mut doc = templates::generate_b1_box(&templates::B1Params {
            slot_gap_mm: 0.0,
            setback_mm: 0.0,
            ..Default::default()
        });
        let gt: Vec<(Vec2, Vec2, StrokeKind)> =
            doc.segments.iter().map(|s| (s.p1, s.p2, s.kind)).collect();

        for s in &mut doc.segments {
            s.kind = StrokeKind::Cut;
            s.stroke_color = None;
        }
        let _ = classify_cuts_and_folds(&mut doc);

        // Check length-weighted agreement against ground truth
        let mut gt_fold_len = 0.0;
        let mut got_fold_len = 0.0;
        for (p1, p2, k) in &gt {
            if *k == StrokeKind::Fold {
                gt_fold_len += p1.dist(*p2);
            }
        }
        for s in &doc.segments {
            if s.kind == StrokeKind::Fold {
                got_fold_len += s.length();
            }
        }
        assert!(
            (gt_fold_len - got_fold_len).abs() < 2.0,
            "Zero-gap B1 fold length mismatch: expected {gt_fold_len:.1}, got {got_fold_len:.1}"
        );
    }

    #[test]
    fn test_classify_all_builtin_and_user_models() {
        // 1. Verify ALL 12 built-in models in templates.rs achieve >= 98% P & R
        let b1 = templates::B1Params::default();
        let tray = templates::TrayParams::default();
        let tuck = templates::TuckBoxParams::default();
        let div = templates::DividerParams::default();
        for model in [
            templates::BuiltInModel::TuckBox0215,
            templates::BuiltInModel::AutoBottom0713,
            templates::BuiltInModel::AutoTray0421,
            templates::BuiltInModel::DisplayTray0422,
            templates::BuiltInModel::SimpleTray0401,
            templates::BuiltInModel::B1WithSetback0201,
            templates::BuiltInModel::B1NoSetback0201,
            templates::BuiltInModel::OverlapFlapBox0203,
            templates::BuiltInModel::WrapAround0409,
            templates::BuiltInModel::PackMasterTray,
            templates::BuiltInModel::SlottedDivider,
            templates::BuiltInModel::Sleeve0501,
        ] {
            let mut doc = templates::generate_builtin_model(model, &b1, &tray, &tuck, &div);
            let gt_folds: Vec<(Vec2, Vec2)> = doc
                .segments
                .iter()
                .filter(|s| s.kind == StrokeKind::Fold)
                .map(|s| (s.p1, s.p2))
                .collect();
            let gt_fold_len: f64 = gt_folds.iter().map(|(a, b)| a.dist(*b)).sum();
            for s in &mut doc.segments {
                s.kind = StrokeKind::Cut;
                s.stroke_color = None;
            }
            let _ = classify_cuts_and_folds(&mut doc);
            let mut tp_len = 0.0;
            let mut fp_len = 0.0;
            for s in &doc.segments {
                if s.kind != StrokeKind::Fold {
                    continue;
                }
                let mid = (s.p1 + s.p2) * 0.5;
                if gt_folds.iter().any(|&(a, b)| seg_param_if_on_segment(a, b, mid, 1.0).is_some()) {
                    tp_len += s.length();
                } else {
                    fp_len += s.length();
                }
            }
            if gt_fold_len < 1e-6 {
                assert!(fp_len < 1e-6, "BuiltIn {:?} should have 0 folds, got fp={fp_len:.1}", model);
            } else {
                let p = tp_len / (tp_len + fp_len).max(1e-6);
                let r = tp_len / gt_fold_len;
                assert!(
                    p >= 0.98 && r >= 0.98,
                    "BuiltIn {:?} failed: P={:.1}% R={:.1}%",
                    model,
                    p * 100.0,
                    r * 100.0
                );
            }
        }

        // 2. Verify all bundled user models in assets/user-models/*.json achieve >= 96% P & R
        let mut lib = crate::library::LibraryState::default();
        lib.ensure_loaded();
        for idx in 0..lib.entries.len() {
            if !matches!(lib.entries[idx].source, crate::library::LibrarySource::UserJson(_)) {
                continue;
            }
            let name = lib.entries[idx].name.clone();
            let Ok(mut doc) = lib.load_document(idx) else {
                continue;
            };
            let gt_folds: Vec<(Vec2, Vec2)> = doc
                .segments
                .iter()
                .filter(|s| s.kind == StrokeKind::Fold && !is_auxiliary_segment(s))
                .map(|s| (s.p1, s.p2))
                .collect();
            if gt_folds.is_empty() {
                continue;
            }
            let gt_fold_len: f64 = gt_folds.iter().map(|(a, b)| a.dist(*b)).sum();
            for s in &mut doc.segments {
                if !is_auxiliary_segment(s) {
                    s.kind = StrokeKind::Cut;
                    s.stroke_color = None;
                }
            }
            let _ = classify_cuts_and_folds(&mut doc);
            let mut tp_len = 0.0;
            let mut fp_len = 0.0;
            for s in &doc.segments {
                if is_auxiliary_segment(s) || s.kind != StrokeKind::Fold {
                    continue;
                }
                let mid = (s.p1 + s.p2) * 0.5;
                if gt_folds.iter().any(|&(a, b)| seg_param_if_on_segment(a, b, mid, 1.0).is_some()) {
                    tp_len += s.length();
                } else {
                    fp_len += s.length();
                }
            }
            let p = tp_len / (tp_len + fp_len).max(1e-6);
            let r = tp_len / gt_fold_len;
            assert!(
                p >= 0.96 && r >= 0.96,
                "User model [{name}] failed: P={:.1}% R={:.1}%",
                p * 100.0,
                r * 100.0
            );
        }
    }
}
