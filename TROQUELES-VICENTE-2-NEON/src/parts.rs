use std::collections::HashMap;
use std::f64::consts::PI;

use egui::{Color32, Painter, Pos2, Rect, Stroke};

use crate::model::{Document, Segment, StrokeKind, Vec2};
use crate::planar::{build_planar_graph_with_options, point_in_polygon, PlanarFace, PlanarGraph};
use crate::renderer_2d::draw_dashed_line;

mod b1;
mod tear_strip;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartKind {
    Original,
    NarrowFlaps,
    Setbacks,
    ThumbNotch,
    TabLock,
    Handle,
    TearStrip,
    SideLocks,
    DoubleFlaps,
    Windows,
    Chamfer,
}

impl PartKind {
    pub fn cards(planar: &PlanarGraph) -> &'static [Self] {
        if b1::Layout::detect(planar).is_some() {
            &[Self::Original, Self::NarrowFlaps, Self::Setbacks, Self::DoubleFlaps,
              Self::Handle, Self::TearStrip, Self::Windows, Self::Chamfer]
        } else {
            &Self::ALL
        }
    }

    pub fn b1_adjustment(self) -> bool {
        matches!(self, Self::NarrowFlaps | Self::Setbacks | Self::DoubleFlaps)
    }

    /// Returns `true` for every part variation that applies to a specific face/area
    /// and therefore prompts the user to click the target area after selecting the card.
    pub fn requires_face_pick(self) -> bool {
        matches!(
            self,
            Self::ThumbNotch
                | Self::TabLock
                | Self::Handle
                | Self::TearStrip
                | Self::SideLocks
                | Self::Windows
                | Self::Chamfer
        )
    }

    pub const CARTON: &'static [Self] = &[
        Self::Original, Self::ThumbNotch, Self::TabLock, Self::TearStrip, Self::Windows, Self::Chamfer,
    ];

    pub const ALL: [PartKind; 9] = [
        PartKind::Original,
        PartKind::ThumbNotch,
        PartKind::TabLock,
        PartKind::Handle,
        PartKind::TearStrip,
        PartKind::SideLocks,
        PartKind::DoubleFlaps,
        PartKind::Windows,
        PartKind::Chamfer,
    ];

    pub fn title(self) -> &'static str {
        match self {
            PartKind::Original => "Original",
            PartKind::NarrowFlaps => "Solapas-Peq-Est",
            PartKind::Setbacks => "Retranqueos",
            PartKind::ThumbNotch => "Muesca para el dedo",
            PartKind::TabLock => "Pestaña de cierre",
            PartKind::Handle => "Asa",
            PartKind::TearStrip => "Tira de apertura",
            PartKind::SideLocks => "Machos y hembras",
            PartKind::DoubleFlaps => "Solapas dobles",
            PartKind::Windows => "Ventanas",
            PartKind::Chamfer => "Chaflanar",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            PartKind::Original => "Geometría clásica original sin variaciones de piezas",
            PartKind::NarrowFlaps => "Estrecha por ambos lados las cuatro solapas de las caras pequeñas",
            PartKind::Setbacks => "Desplaza los hendidos de las caras largas y acorta la primera y la última cara",
            PartKind::ThumbNotch => "Muesca semicircular en el borde exterior para facilitar la apertura con el dedo",
            PartKind::TabLock => "Pestaña de cierre con hendido que se inserta en la ranura frontal",
            PartKind::Handle => "Asa troquelada redondeada para transporte cómodo",
            PartKind::TearStrip => "Doble perforación continua. Haz clic en varias caras contiguas para añadirlas o quitarlas.",
            PartKind::SideLocks => "Encastres laterales automontables con machos regulables y ranuras hembra redondeadas",
            PartKind::DoubleFlaps => "Alarga las solapas de arriba, de abajo o de ambos lados. En las caras pequeñas el máximo es la mitad del largo menos 2 mm.",
            PartKind::Windows => "Ventana o ventanas troqueladas en el área seleccionada",
            PartKind::Chamfer => "Chaflana las esquinas libres de corte de la solapa seleccionada",
        }
    }

    pub fn has_options(self) -> bool {
        self != PartKind::Original
    }
}

#[derive(Debug, Clone)]
pub struct PartParams {
    pub count: usize,
    pub length: f64,
    pub width: f64,
    pub depth: f64,
    pub radius: f64,
    pub distance: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub rotate90: bool,
    pub strip_reverse: bool,
    pub strip_notch: bool,
    pub angle: f64,
    pub size: f64,
    pub clearance: f64,
}

impl Default for PartParams {
    fn default() -> Self {
        Self {
            count: 1,
            length: 64.0,
            width: 22.0,
            depth: 18.0,
            radius: 10.0,
            distance: 60.0,
            offset_x: 0.0,
            offset_y: 0.0,
            rotate90: false,
            strip_reverse: false,
            strip_notch: true,
            angle: 45.0,
            size: 12.0,
            clearance: 2.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PartLimits {
    pub length: (f64, f64),
    pub width: (f64, f64),
    pub depth: (f64, f64),
    pub radius: (f64, f64),
    pub distance: (f64, f64),
    pub offset_x: (f64, f64),
    pub offset_y: (f64, f64),
    pub angle: (f64, f64),
    pub size: (f64, f64),
    pub clearance: (f64, f64),
}

impl Default for PartLimits {
    fn default() -> Self {
        Self {
            length: (6.0, 200.0),
            width: (3.0, 120.0),
            depth: (2.0, 60.0),
            radius: (0.0, 40.0),
            distance: (10.0, 200.0),
            offset_x: (-100.0, 100.0),
            offset_y: (-100.0, 100.0),
            angle: (15.0, 75.0),
            size: (2.0, 80.0),
            clearance: (0.0, 10.0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppliedPartOp {
    pub kind: PartKind,
    pub target_face_centroid: Option<Vec2>,
    pub target_face_centroids: Vec<Vec2>,
    pub target_click_pt: Option<Vec2>,
    pub params: PartParams,
}

/// Returns the centroids of all faces whose exterior free cut edge overlaps any selected cut segment.
pub fn find_faces_with_selected_exterior_edges(
    doc: &Document,
    planar: &PlanarGraph,
    selected_ids: &std::collections::HashSet<u64>,
) -> Vec<Vec2> {
    if selected_ids.is_empty() || planar.faces.is_empty() {
        return Vec::new();
    }
    let sel_segs: Vec<&crate::model::Segment> = doc
        .segments
        .iter()
        .filter(|s| s.kind == StrokeKind::Cut && selected_ids.contains(&s.id))
        .collect();
    if sel_segs.is_empty() {
        return Vec::new();
    }

    let mut result = Vec::new();
    for face in &planar.faces {
        let Some(edge) = find_part_edge(planar, face, false, false) else {
            continue;
        };
        if edge.length < 1e-3 {
            continue;
        }
        let matched = sel_segs.iter().any(|seg| {
            let d1 = seg.p1.sub(edge.a);
            let d2 = seg.p2.sub(edge.a);
            let perp1 = (d1.x * edge.nx + d1.y * edge.ny).abs();
            let perp2 = (d2.x * edge.nx + d2.y * edge.ny).abs();
            if perp1 > 1.5 || perp2 > 1.5 {
                return false;
            }
            let u1 = d1.x * edge.tx + d1.y * edge.ty;
            let u2 = d2.x * edge.tx + d2.y * edge.ty;
            let smin = u1.min(u2);
            let smax = u1.max(u2);
            let ov = (smax.min(edge.length) - smin.max(0.0)).max(0.0);
            let seg_len = (smax - smin).max(1e-6);
            ov >= 2.0 && ov >= seg_len.min(edge.length) * 0.4
        });
        if matched {
            result.push(face.centroid);
        }
    }
    result
}

#[derive(Debug, Clone)]
pub struct PartsState {
    pub base_doc: Option<Document>,
    base_cards: &'static [PartKind],
    pub last_applied_rev: u64,
    pub applied_ops: Vec<AppliedPartOp>,
    pub draft_op: Option<AppliedPartOp>,
    pub active_kind: PartKind,
    pub selected_face_centroid: Option<Vec2>,
    pub selected_face_centroids: Vec<Vec2>,
    pub selected_click_pt: Option<Vec2>,
    pub pre_draft_planar: Option<PlanarGraph>,
    pub picking_face: bool,
    pub pending_kind: Option<PartKind>,
    pub hover_kind: Option<PartKind>,
    pub last_params: HashMap<PartKind, PartParams>,
    pub status_msg: Option<String>,
    pub error_msg: Option<String>,
}

impl Default for PartsState {
    fn default() -> Self {
        Self {
            base_doc: None,
            base_cards: &PartKind::ALL,
            last_applied_rev: 0,
            applied_ops: Vec::new(),
            draft_op: None,
            active_kind: PartKind::Original,
            selected_face_centroid: None,
            selected_face_centroids: Vec::new(),
            selected_click_pt: None,
            pre_draft_planar: None,
            picking_face: false,
            pending_kind: None,
            hover_kind: None,
            last_params: HashMap::new(),
            status_msg: None,
            error_msg: None,
        }
    }
}

impl PartsState {
    pub fn capture_base(&mut self, doc: &Document, graph: &PlanarGraph) {
        self.base_doc = Some(doc.clone());
        self.base_cards = PartKind::cards(graph);
    }

    // Temporary changes to a hinge during preview must not switch box families.
    pub fn cards(&self, graph: &PlanarGraph) -> &'static [PartKind] {
        if self.base_doc.is_some() { self.base_cards } else { PartKind::cards(graph) }
    }

    #[allow(dead_code)]
    pub fn reset_all(&mut self) {
        self.base_doc = None;
        self.last_applied_rev = 0;
        self.applied_ops.clear();
        self.draft_op = None;
        self.active_kind = PartKind::Original;
        self.selected_face_centroid = None;
        self.selected_face_centroids.clear();
        self.pre_draft_planar = None;
        self.picking_face = false;
        self.pending_kind = None;
        self.hover_kind = None;
        self.status_msg = None;
        self.error_msg = None;
    }

    /// If the user edited the document outside the Parts panel (e.g. drew lines, loaded a file, undo),
    /// reset our non-destructive base snapshot so we never clobber user edits.
    pub fn sync_external_doc_change(&mut self, current_rev: u64) {
        if self.base_doc.is_some() && current_rev != self.last_applied_rev {
            self.base_doc = None;
            self.applied_ops.clear();
            self.draft_op = None;
            self.active_kind = PartKind::Original;
            self.status_msg = None;
            self.error_msg = None;
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct PartEdge {
    pub face_id: usize,
    pub a: Vec2,
    pub b: Vec2,
    pub tx: f64,
    pub ty: f64,
    pub nx: f64, // inward unit normal toward face interior
    pub ny: f64,
    pub length: f64,
    pub depth: f64,
    pub is_fold: bool,
}

impl PartEdge {
    #[inline]
    pub fn at(&self, t: f64, d: f64) -> Vec2 {
        Vec2::new(
            self.a.x + self.tx * t + self.nx * d,
            self.a.y + self.ty * t + self.ny * d,
        )
    }
}

fn round_half(v: f64) -> f64 {
    (v * 2.0).round() * 0.5
}

fn clamp_f64(v: f64, min: f64, max: f64) -> f64 {
    let hi = max.max(min);
    v.clamp(min, hi)
}

/// Finds the best target face: user-selected face (by centroid) or primary outer lid flap.
pub fn resolve_target_face<'a>(
    planar: &'a PlanarGraph,
    target_centroid: Option<Vec2>,
) -> Option<&'a PlanarFace> {
    if planar.faces.is_empty() {
        return None;
    }
    if let Some(pt) = target_centroid {
        if let Some(id) = planar.face_at_point(pt) {
            if let Some(f) = planar.faces.iter().find(|f| f.id == id) {
                return Some(f);
            }
        }
        // Fallback to nearest centroid
        if let Some(f) = planar.faces.iter().min_by(|a, b| {
            a.centroid
                .dist(pt)
                .partial_cmp(&b.centroid.dist(pt))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            return Some(f);
        }
    }

    // Auto-select primary lid flap: a face with 1 hinge (leaf flap), not base, preferring top & wide
    let mut hinge_count: HashMap<usize, usize> = HashMap::new();
    for h in &planar.hinges {
        *hinge_count.entry(h.face_a).or_insert(0) += 1;
        *hinge_count.entry(h.face_b).or_insert(0) += 1;
    }

    let mut best_flap: Option<(&PlanarFace, f64)> = None;
    for f in &planar.faces {
        if Some(f.id) == planar.base_face_id {
            continue;
        }
        let hc = hinge_count.get(&f.id).copied().unwrap_or(0);
        let w = (f.bbox_max.x - f.bbox_min.x).max(1.0);
        let h = (f.bbox_max.y - f.bbox_min.y).max(1.0);
        // Prefer leaf flaps (hc == 1), wider horizontal flaps, and upper Y (+Y is up in CAD coords)
        let leaf_bonus = if hc == 1 { 10_000.0 } else { 0.0 };
        let top_bonus = f.centroid.y * 5.0;
        let score = leaf_bonus + w * 2.0 + top_bonus - (h - w).max(0.0);
        if best_flap.map_or(true, |(_, bs)| score > bs) {
            best_flap = Some((f, score));
        }
    }
    best_flap.map(|(f, _)| f).or_else(|| planar.faces.first())
}

/// Finds the best edge on `face` for applying a part variation.
pub fn find_part_edge(
    planar: &PlanarGraph,
    face: &PlanarFace,
    allow_fold_edge: bool,
    prefer_longest_any: bool,
) -> Option<PartEdge> {
    let n = face.polygon.len();
    if n < 3 {
        return None;
    }
    let centroid = face.centroid;
    let mut best_free: Option<PartEdge> = None;
    let mut best_any: Option<PartEdge> = None;

    for i in 0..n {
        let a = face.polygon[i];
        let b = face.polygon[(i + 1) % n];
        let length = a.dist(b);
        if length < 8.0 {
            continue;
        }
        let tx = (b.x - a.x) / length;
        let ty = (b.y - a.y) / length;

        let on_edge = |p: Vec2| -> bool {
            let perp = ((p.x - a.x) * ty - (p.y - a.y) * tx).abs();
            if perp > 0.35 {
                return false;
            }
            let proj = (p.x - a.x) * tx + (p.y - a.y) * ty;
            proj >= -0.5 && proj <= length + 0.5
        };

        let is_fold = planar.hinges.iter().any(|h| {
            (h.face_a == face.id || h.face_b == face.id) && on_edge(h.p1) && on_edge(h.p2)
        });

        let mut nx = -ty;
        let mut ny = tx;
        if nx * (centroid.x - a.x) + ny * (centroid.y - a.y) < 0.0 {
            nx = -nx;
            ny = -ny;
        }
        let depth = face
            .polygon
            .iter()
            .map(|p| (p.x - a.x) * nx + (p.y - a.y) * ny)
            .fold(0.0_f64, f64::max);

        let cand = PartEdge {
            face_id: face.id,
            a,
            b,
            tx,
            ty,
            nx,
            ny,
            length,
            depth: depth.max(4.0),
            is_fold,
        };

        if !is_fold && best_free.as_ref().map_or(true, |bf| length > bf.length) {
            best_free = Some(cand.clone());
        }
        if best_any.as_ref().map_or(true, |ba| length > ba.length) {
            best_any = Some(cand);
        }
    }

    if prefer_longest_any {
        if let Some(e) = best_any {
            return Some(e);
        }
    }
    if let Some(e) = best_free {
        return Some(e);
    }
    if allow_fold_edge {
        best_any
    } else {
        None
    }
}

/// Represents one side/flap pair for `Machos y hembras` (either horizontal top/bottom like #150010,
/// or vertical left/right like a rotated mailer or tray).
#[derive(Debug, Clone)]
pub struct SideLockStrip {
    pub macho_face_id: usize,
    pub is_horizontal: bool,
    /// Outward direction from `macho_face` (+1.0 for top/right, -1.0 for bottom/left).
    pub outward_sign: f64,
    /// Baseline coordinate of the flap's outer cut edge (Y if horizontal, X if vertical).
    pub outer_edge_coord: f64,
    /// Span `[lo, hi]` along the edge axis (X if horizontal, Y if vertical).
    pub span_lo: f64,
    pub span_hi: f64,
    /// Optional receiving fold edge coordinate on BASE where female slots (hembras) are cut.
    pub hembra_edge_coord: Option<f64>,
    /// Direction pointing INTO the receiving BASE face (+1.0 or -1.0).
    pub hembra_inward_sign: f64,
    /// Existing female slot faces detected on this edge (removed before regenerating).
    pub existing_hembra_faces: Vec<usize>,
    /// True if existing machos/hembras were detected in the design.
    pub detected_existing: bool,
}

impl SideLockStrip {
    #[inline]
    pub fn span_len(&self) -> f64 {
        (self.span_hi - self.span_lo).max(10.0)
    }
}

/// Checks if a face's outer edge already has stepped macho protrusions and returns
/// `(has_stepped_machos, baseline_coord)`.
fn detect_stepped_outer_edge(
    face: &PlanarFace,
    is_horizontal: bool,
    outward_sign: f64,
) -> (bool, f64) {
    let extreme = if is_horizontal {
        if outward_sign > 0.0 { face.bbox_max.y } else { face.bbox_min.y }
    } else if outward_sign > 0.0 {
        face.bbox_max.x
    } else {
        face.bbox_min.x
    };
    let n = face.polygon.len();
    if n < 6 {
        return (false, extreme);
    }
    // Collect coordinates of all edges parallel to the outer edge within 14 mm of `extreme`
    let mut levels: Vec<(f64, f64)> = Vec::new(); // (coord, total_length)
    for i in 0..n {
        let a = face.polygon[i];
        let b = face.polygon[(i + 1) % n];
        let (is_par, coord, seg_len) = if is_horizontal {
            ((a.y - b.y).abs() < 0.35, 0.5 * (a.y + b.y), (a.x - b.x).abs())
        } else {
            ((a.x - b.x).abs() < 0.35, 0.5 * (a.x + b.x), (a.y - b.y).abs())
        };
        if !is_par || seg_len < 3.0 {
            continue;
        }
        let inward_dist = (extreme - coord) * outward_sign;
        if inward_dist >= -0.35 && inward_dist <= 14.0 {
            if let Some(entry) = levels.iter_mut().find(|(c, _)| (*c - coord).abs() < 0.6) {
                entry.1 += seg_len;
            } else {
                levels.push((coord, seg_len));
            }
        }
    }
    if levels.len() >= 2 {
        // Outer extreme level = macho tips; recessed level (1.2..12.0 mm inward) = flap baseline!
        let mut recessed: Vec<(f64, f64)> = levels
            .iter()
            .copied()
            .filter(|(c, _)| {
                let d = (extreme - *c) * outward_sign;
                d >= 1.2 && d <= 12.0
            })
            .collect();
        recessed.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        if let Some((base_coord, _)) = recessed.first() {
            return (true, *base_coord);
        }
    }
    (false, extreme)
}

/// Scans `planar` for EXISTING machos & hembras (either horizontal top/bottom like #150010,
/// or vertical left/right). Returns non-empty strips if existing locks are found.
pub fn detect_existing_side_locks(planar: &PlanarGraph) -> Vec<SideLockStrip> {
    if planar.faces.len() < 3 {
        return Vec::new();
    }
    let Some(base) = planar
        .base_face_id
        .and_then(|id| planar.faces.iter().find(|f| f.id == id))
        .or_else(|| {
            planar.faces.iter().max_by(|a, b| {
                a.area_mm2
                    .partial_cmp(&b.area_mm2)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        })
    else {
        return Vec::new();
    };

    let bw = (base.bbox_max.x - base.bbox_min.x).max(1.0);
    let bh = (base.bbox_max.y - base.bbox_min.y).max(1.0);
    let mut strips: Vec<SideLockStrip> = Vec::new();

    // 1. Look for small closed female slot faces (hembras) touching BASE's TOP or BOTTOM edge
    let mut top_hembras: Vec<usize> = Vec::new();
    let mut bot_hembras: Vec<usize> = Vec::new();
    let mut left_hembras: Vec<usize> = Vec::new();
    let mut right_hembras: Vec<usize> = Vec::new();

    for f in &planar.faces {
        if f.id == base.id || f.area_mm2 > base.area_mm2 * 0.12 {
            continue;
        }
        let fw = f.bbox_max.x - f.bbox_min.x;
        let fh = f.bbox_max.y - f.bbox_min.y;
        // Horizontal slot touching BASE top or bottom edge
        if fh <= 14.0
            && fw >= 6.0
            && fw <= bw * 0.48
            && f.bbox_min.x >= base.bbox_min.x - 1.5
            && f.bbox_max.x <= base.bbox_max.x + 1.5
        {
            if (f.bbox_max.y - base.bbox_max.y).abs() <= 2.5
                || (f.bbox_min.y - base.bbox_max.y).abs() <= 2.5
            {
                top_hembras.push(f.id);
            } else if (f.bbox_min.y - base.bbox_min.y).abs() <= 2.5
                || (f.bbox_max.y - base.bbox_min.y).abs() <= 2.5
            {
                bot_hembras.push(f.id);
            }
        }
        // Vertical slot touching BASE left or right edge
        if fw <= 14.0
            && fh >= 6.0
            && fh <= bh * 0.48
            && f.bbox_min.y >= base.bbox_min.y - 1.5
            && f.bbox_max.y <= base.bbox_max.y + 1.5
        {
            if (f.bbox_min.x - base.bbox_min.x).abs() <= 2.5
                || (f.bbox_max.x - base.bbox_min.x).abs() <= 2.5
            {
                left_hembras.push(f.id);
            } else if (f.bbox_max.x - base.bbox_max.x).abs() <= 2.5
                || (f.bbox_min.x - base.bbox_max.x).abs() <= 2.5
            {
                right_hembras.push(f.id);
            }
        }
    }

    // Helper: find outermost flap overlapping BASE on a given side (top/bottom/left/right)
    let find_outer_flap = |is_horizontal: bool, outward_sign: f64| -> Option<&PlanarFace> {
        let mut best: Option<&PlanarFace> = None;
        for f in &planar.faces {
            if f.id == base.id || f.is_hole {
                continue;
            }
            let fw = f.bbox_max.x - f.bbox_min.x;
            let fh = f.bbox_max.y - f.bbox_min.y;
            if is_horizontal {
                let x_ov = f.bbox_max.x.min(base.bbox_max.x) - f.bbox_min.x.max(base.bbox_min.x);
                if x_ov < bw * 0.55 || fh < 14.0 {
                    continue;
                }
                if outward_sign > 0.0 && f.centroid.y > base.bbox_max.y {
                    if best.map_or(true, |b| f.bbox_max.y > b.bbox_max.y) {
                        best = Some(f);
                    }
                } else if outward_sign < 0.0 && f.centroid.y < base.bbox_min.y {
                    if best.map_or(true, |b| f.bbox_min.y < b.bbox_min.y) {
                        best = Some(f);
                    }
                }
            } else {
                let y_ov = f.bbox_max.y.min(base.bbox_max.y) - f.bbox_min.y.max(base.bbox_min.y);
                if y_ov < bh * 0.55 || fw < 14.0 {
                    continue;
                }
                if outward_sign > 0.0 && f.centroid.x > base.bbox_max.x {
                    if best.map_or(true, |b| f.bbox_max.x > b.bbox_max.x) {
                        best = Some(f);
                    }
                } else if outward_sign < 0.0 && f.centroid.x < base.bbox_min.x {
                    if best.map_or(true, |b| f.bbox_min.x < b.bbox_min.x) {
                        best = Some(f);
                    }
                }
            }
        }
        best
    };

    // Build horizontal strips if top/bottom hembras or stepped machos exist
    let top_flap = find_outer_flap(true, 1.0);
    let bot_flap = find_outer_flap(true, -1.0);
    let top_step = top_flap.map(|f| detect_stepped_outer_edge(f, true, 1.0));
    let bot_step = bot_flap.map(|f| detect_stepped_outer_edge(f, true, -1.0));

    if !top_hembras.is_empty()
        || !bot_hembras.is_empty()
        || top_step.is_some_and(|(s, _)| s)
        || bot_step.is_some_and(|(s, _)| s)
    {
        if let (Some(tf), Some((_, base_y))) = (top_flap, top_step) {
            strips.push(SideLockStrip {
                macho_face_id: tf.id,
                is_horizontal: true,
                outward_sign: 1.0,
                outer_edge_coord: base_y,
                span_lo: tf.bbox_min.x.max(base.bbox_min.x),
                span_hi: tf.bbox_max.x.min(base.bbox_max.x),
                hembra_edge_coord: Some(base.bbox_max.y),
                hembra_inward_sign: -1.0,
                existing_hembra_faces: top_hembras,
                detected_existing: true,
            });
        }
        if let (Some(bf), Some((_, base_y))) = (bot_flap, bot_step) {
            strips.push(SideLockStrip {
                macho_face_id: bf.id,
                is_horizontal: true,
                outward_sign: -1.0,
                outer_edge_coord: base_y,
                span_lo: bf.bbox_min.x.max(base.bbox_min.x),
                span_hi: bf.bbox_max.x.min(base.bbox_max.x),
                hembra_edge_coord: Some(base.bbox_min.y),
                hembra_inward_sign: 1.0,
                existing_hembra_faces: bot_hembras,
                detected_existing: true,
            });
        }
        if !strips.is_empty() {
            return strips;
        }
    }

    // Build vertical strips if left/right hembras or stepped machos exist
    let left_flap = find_outer_flap(false, -1.0);
    let right_flap = find_outer_flap(false, 1.0);
    let left_step = left_flap.map(|f| detect_stepped_outer_edge(f, false, -1.0));
    let right_step = right_flap.map(|f| detect_stepped_outer_edge(f, false, 1.0));

    if !left_hembras.is_empty()
        || !right_hembras.is_empty()
        || left_step.is_some_and(|(s, _)| s)
        || right_step.is_some_and(|(s, _)| s)
    {
        if let (Some(lf), Some((_, base_x))) = (left_flap, left_step) {
            strips.push(SideLockStrip {
                macho_face_id: lf.id,
                is_horizontal: false,
                outward_sign: -1.0,
                outer_edge_coord: base_x,
                span_lo: lf.bbox_min.y.max(base.bbox_min.y),
                span_hi: lf.bbox_max.y.min(base.bbox_max.y),
                hembra_edge_coord: Some(base.bbox_min.x),
                hembra_inward_sign: 1.0,
                existing_hembra_faces: left_hembras,
                detected_existing: true,
            });
        }
        if let (Some(rf), Some((_, base_x))) = (right_flap, right_step) {
            strips.push(SideLockStrip {
                macho_face_id: rf.id,
                is_horizontal: false,
                outward_sign: 1.0,
                outer_edge_coord: base_x,
                span_lo: rf.bbox_min.y.max(base.bbox_min.y),
                span_hi: rf.bbox_max.y.min(base.bbox_max.y),
                hembra_edge_coord: Some(base.bbox_max.x),
                hembra_inward_sign: -1.0,
                existing_hembra_faces: right_hembras,
                detected_existing: true,
            });
        }
    }

    strips
}

/// Resolves the target strip(s) for `PartKind::SideLocks` following the exact priority:
/// 1. If the design ALREADY has machos & hembras, returns those so sliders modify them directly.
/// 2. Otherwise, if the user selected 1+ face(s), builds strips on those selected face(s).
/// 3. Otherwise, falls back to auto-detected symmetric lateral flaps around BASE.
pub fn resolve_side_lock_strips(
    planar: &PlanarGraph,
    selected_centroids: &[Vec2],
) -> Vec<SideLockStrip> {
    // 1. Existing machos & hembras in the design take top priority!
    let existing = detect_existing_side_locks(planar);
    if !existing.is_empty() {
        return existing;
    }

    let base = planar
        .base_face_id
        .and_then(|id| planar.faces.iter().find(|f| f.id == id))
        .or_else(|| {
            planar.faces.iter().max_by(|a, b| {
                a.area_mm2
                    .partial_cmp(&b.area_mm2)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });

    // 2. Use the user's selected face(s) if any!
    if !selected_centroids.is_empty() {
        let mut strips: Vec<SideLockStrip> = Vec::new();
        let mut seen_ids: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for &c in selected_centroids {
            let Some(face) = resolve_target_face(planar, Some(c)) else {
                continue;
            };
            if !seen_ids.insert(face.id) {
                continue;
            }
            let Some(edge) = find_part_edge(planar, face, false, true) else {
                continue;
            };
            let is_horizontal = (edge.a.y - edge.b.y).abs() <= (edge.a.x - edge.b.x).abs();
            let (outward_sign, outer_edge_coord, span_lo, span_hi) = if is_horizontal {
                let ey = 0.5 * (edge.a.y + edge.b.y);
                let out_s = if ey >= face.centroid.y { 1.0 } else { -1.0 };
                (out_s, ey, edge.a.x.min(edge.b.x), edge.a.x.max(edge.b.x))
            } else {
                let ex = 0.5 * (edge.a.x + edge.b.x);
                let out_s = if ex >= face.centroid.x { 1.0 } else { -1.0 };
                (out_s, ex, edge.a.y.min(edge.b.y), edge.a.y.max(edge.b.y))
            };
            let (hembra_edge_coord, hembra_inward_sign) = if let Some(b) = base {
                if b.id != face.id {
                    if is_horizontal {
                        let x_ov = span_hi.min(b.bbox_max.x) - span_lo.max(b.bbox_min.x);
                        if x_ov > 10.0 {
                            if face.centroid.y >= b.centroid.y {
                                (Some(b.bbox_max.y), -1.0)
                            } else {
                                (Some(b.bbox_min.y), 1.0)
                            }
                        } else {
                            (None, 0.0)
                        }
                    } else {
                        let y_ov = span_hi.min(b.bbox_max.y) - span_lo.max(b.bbox_min.y);
                        if y_ov > 10.0 {
                            if face.centroid.x >= b.centroid.x {
                                (Some(b.bbox_max.x), -1.0)
                            } else {
                                (Some(b.bbox_min.x), 1.0)
                            }
                        } else {
                            (None, 0.0)
                        }
                    }
                } else {
                    (None, 0.0)
                }
            } else {
                (None, 0.0)
            };
            strips.push(SideLockStrip {
                macho_face_id: face.id,
                is_horizontal,
                outward_sign,
                outer_edge_coord,
                span_lo,
                span_hi,
                hembra_edge_coord,
                hembra_inward_sign,
                existing_hembra_faces: Vec::new(),
                detected_existing: false,
            });
        }
        if !strips.is_empty() {
            return strips;
        }
    }

    // 3. Fallback: auto-detected symmetric lateral flaps around BASE
    if let Some(t) = find_side_locks_targets(planar) {
        let min_y = t.hl.bbox_min.y.max(t.hr.bbox_min.y);
        let max_y = t.hl.bbox_max.y.min(t.hr.bbox_max.y);
        return vec![
            SideLockStrip {
                macho_face_id: t.hl.id,
                is_horizontal: false,
                outward_sign: -1.0,
                outer_edge_coord: t.hl.bbox_min.x,
                span_lo: min_y,
                span_hi: max_y,
                hembra_edge_coord: Some(t.base.bbox_min.x),
                hembra_inward_sign: 1.0,
                existing_hembra_faces: Vec::new(),
                detected_existing: false,
            },
            SideLockStrip {
                macho_face_id: t.hr.id,
                is_horizontal: false,
                outward_sign: 1.0,
                outer_edge_coord: t.hr.bbox_max.x,
                span_lo: min_y,
                span_hi: max_y,
                hembra_edge_coord: Some(t.base.bbox_max.x),
                hembra_inward_sign: -1.0,
                existing_hembra_faces: Vec::new(),
                detected_existing: false,
            },
        ];
    }

    Vec::new()
}

/// Identifies lateral flaps (left/right) attached via vertical hinges to the central base face.
pub struct SideLocksTargets<'a> {
    pub base: &'a PlanarFace,
    pub hl: &'a PlanarFace,
    pub hr: &'a PlanarFace,
    pub span_y: f64,
}

pub fn find_side_locks_targets(planar: &PlanarGraph) -> Option<SideLocksTargets<'_>> {
    if planar.faces.len() < 3 {
        return None;
    }
    let base = planar
        .base_face_id
        .and_then(|id| planar.faces.iter().find(|f| f.id == id))
        .or_else(|| {
            planar.faces.iter().max_by(|a, b| {
                a.area_mm2
                    .partial_cmp(&b.area_mm2)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        })?;

    // Find faces connected to base via vertical hinges (or one step away on left & right)
    let mut left_candidates: Vec<&PlanarFace> = Vec::new();
    let mut right_candidates: Vec<&PlanarFace> = Vec::new();

    for f in &planar.faces {
        if f.id == base.id {
            continue;
        }
        let fh = f.bbox_max.y - f.bbox_min.y;
        let bh = base.bbox_max.y - base.bbox_min.y;
        if fh < bh * 0.5 {
            continue;
        }
        // Check Y overlap with base
        let y_ov = f.bbox_max.y.min(base.bbox_max.y) - f.bbox_min.y.max(base.bbox_min.y);
        if y_ov < bh * 0.5 {
            continue;
        }
        if f.centroid.x < base.bbox_min.x {
            left_candidates.push(f);
        } else if f.centroid.x > base.bbox_max.x {
            right_candidates.push(f);
        }
    }

    // Outermost left flap (smallest min_x) and outermost right flap (largest max_x)
    let hl = left_candidates.into_iter().min_by(|a, b| {
        a.bbox_min
            .x
            .partial_cmp(&b.bbox_min.x)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let hr = right_candidates.into_iter().max_by(|a, b| {
        a.bbox_max
            .x
            .partial_cmp(&b.bbox_max.x)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;

    let span_y = (hl.bbox_max.y - hl.bbox_min.y)
        .min(hr.bbox_max.y - hr.bbox_min.y)
        .max(20.0);
    Some(SideLocksTargets {
        base,
        hl,
        hr,
        span_y,
    })
}

/// Computes dynamic parameter limits and clamps `params` for the given part & target face.
pub fn compute_part_settings(
    planar: &PlanarGraph,
    kind: PartKind,
    raw: Option<&PartParams>,
    target_centroid: Option<Vec2>,
) -> (PartParams, PartLimits) {
    let mut p = raw.cloned().unwrap_or_default();
    let mut lim = PartLimits::default();

    match kind {
        PartKind::Original => return (p, lim),
        PartKind::TearStrip => {
            if raw.is_none() {
                p.width = 11.;
                p.length = 10.;
                p.clearance = 4.;
                p.depth = 4.;
                if let Some(face) = resolve_target_face(planar, target_centroid) {
                    let bounds = face.bbox_max.sub(face.bbox_min);
                    p.rotate90 = bounds.y > bounds.x;
                    p.width = p.width.min(bounds.x.min(bounds.y) * 0.5);
                }
            }
            lim.width = (1., 80.);
            lim.length = (0.5, 50.);
            lim.clearance = (0.3, 30.);
            lim.depth = (0.5, 50.);
            p.width = p.width.clamp(lim.width.0, lim.width.1);
            p.length = p.length.clamp(lim.length.0, lim.length.1);
            p.clearance = p.clearance.clamp(lim.clearance.0, lim.clearance.1);
            p.depth = p.depth.clamp(lim.depth.0, lim.depth.1);
            return (p, lim);
        }
        PartKind::NarrowFlaps | PartKind::Setbacks => {
            if raw.is_none() {
                p.size = 2.0;
            }
            if let Some(layout) = b1::Layout::detect(planar) {
                lim.size = (0.0, layout.limit(kind));
                lim.clearance = (0.0, layout.trim_limit());
                p.size = p.size.clamp(0.0, lim.size.1);
                p.clearance = p.clearance.clamp(0.0, lim.clearance.1);
            }
            return (p, lim);
        }
        PartKind::SideLocks => {
            let sel: Vec<Vec2> = target_centroid.into_iter().collect();
            let strips = resolve_side_lock_strips(planar, &sel);
            let span = strips
                .iter()
                .map(|s| s.span_len())
                .fold(f64::INFINITY, f64::min);
            let span = if span.is_finite() { span } else { 100.0 };
            p.count = if (1..=3).contains(&p.count) { p.count } else { 2 };
            if raw.is_none() {
                // Pre-fill count from detected existing hembras if available
                let detected_count = strips
                    .iter()
                    .map(|s| s.existing_hembra_faces.len())
                    .max()
                    .unwrap_or(0);
                p.count = if (1..=3).contains(&detected_count) {
                    detected_count
                } else {
                    2
                };
                p.length = 36.0;
                p.radius = 2.5;
                p.depth = 3.8;
            }
            lim.length = (10.0, (span * 0.42).max(12.0));
            p.length = round_half(clamp_f64(p.length, lim.length.0, lim.length.1));
            let max_dist = if p.count == 3 {
                ((span - p.length - 8.0) / 2.0).max(15.0)
            } else {
                (span - p.length - 8.0).max(15.0)
            };
            lim.distance = (10.0, max_dist);
            if raw.is_none() {
                p.distance = if p.count == 3 {
                    (max_dist * 0.8).min(45.0)
                } else {
                    (max_dist * 0.8).min(80.0)
                };
            }
            p.distance = round_half(clamp_f64(p.distance, lim.distance.0, lim.distance.1));
            lim.radius = (0.0, 5.0);
            p.radius = round_half(clamp_f64(p.radius, lim.radius.0, lim.radius.1));
            lim.depth = (2.0, 8.0);
            p.depth = round_half(clamp_f64(p.depth, lim.depth.0, lim.depth.1));
            return (p, lim);
        }
        PartKind::DoubleFlaps => {
            lim.clearance = (2.0, 20.0);
            if raw.is_none() {
                p.clearance = 2.0;
                p.count = 0; // 0 = Ambas, 1 = Solo arriba, 2 = Solo abajo, 3 = Solapas normales
            }
            if p.count > 3 {
                p.count = 0;
            }
            p.clearance = round_half(clamp_f64(p.clearance, lim.clearance.0, lim.clearance.1));
            return (p, lim);
        }
        PartKind::Chamfer => {
            let max_size = resolve_target_face(planar, target_centroid)
                .and_then(|f| find_part_edge(planar, f, false, false).map(|e| e.length * 0.49))
                .or_else(|| {
                    resolve_target_face(planar, target_centroid)
                        .map(|f| (f.bbox_max.x - f.bbox_min.x).max(f.bbox_max.y - f.bbox_min.y) * 0.49)
                })
                .unwrap_or(100.0)
                .max(10.0);
            lim.angle = (5.0, 85.0);
            lim.size = (2.0, max_size);
            if raw.is_none() {
                p.angle = 45.0;
                p.size = 12.0;
            }
            p.angle = round_half(clamp_f64(p.angle, lim.angle.0, lim.angle.1));
            p.size = round_half(clamp_f64(p.size, lim.size.0, lim.size.1));
            return (p, lim);
        }
        _ => {}
    }

    let allow_fold = matches!(kind, PartKind::Handle | PartKind::Windows);
    let prefer_any = allow_fold;
    let Some(face) = resolve_target_face(planar, target_centroid) else {
        return (p, lim);
    };
    let Some(edge) = find_part_edge(planar, face, allow_fold, prefer_any) else {
        return (p, lim);
    };
    let face_w = (face.bbox_max.x - face.bbox_min.x).max(edge.length);
    let face_h = (face.bbox_max.y - face.bbox_min.y).max(edge.depth);

    match kind {
        PartKind::ThumbNotch => {
            p.count = if p.count == 2 { 2 } else { 1 };
            let max_r = (edge.depth - 3.0)
                .min((edge.length - 8.0) / if p.count == 2 { 4.0 } else { 2.0 })
                .max(2.0);
            lim.radius = (1.5, max_r);
            if raw.is_none() {
                p.radius = 10.0;
            }
            p.radius = round_half(clamp_f64(p.radius, lim.radius.0, lim.radius.1));
            let min_d = p.radius * 2.0 + 2.0;
            let max_d = (edge.length - p.radius * 2.0 - 2.0).max(min_d);
            lim.distance = (min_d, max_d);
            if raw.is_none() {
                p.distance = edge.length * 0.35;
            }
            p.distance = round_half(clamp_f64(p.distance, lim.distance.0, lim.distance.1));
        }
        PartKind::TabLock => {
            lim.length = (6.0, (edge.length - 8.0).max(8.0));
            lim.depth = (3.0, (edge.depth * 0.85).max(6.0));
            if raw.is_none() {
                p.length = (edge.length * 0.32).clamp(24.0, 64.0);
                p.depth = 18.0;
            }
            p.length = round_half(clamp_f64(p.length, lim.length.0, lim.length.1));
            p.depth = round_half(clamp_f64(p.depth, lim.depth.0, lim.depth.1));
        }
        PartKind::Handle => {
            let fw = (face.bbox_max.x - face.bbox_min.x).max(12.0);
            let fh = (face.bbox_max.y - face.bbox_min.y).max(12.0);
            let max_len = if p.rotate90 {
                (fh - 8.0).max(6.0)
            } else {
                (fw - 8.0).max(6.0)
            };
            let max_wid = if p.rotate90 {
                (fw - 8.0).max(4.0)
            } else {
                (fh - 8.0).max(4.0)
            };
            lim.length = (6.0, max_len);
            lim.width = (4.0, max_wid);
            if raw.is_none() {
                p.length = (max_len * 0.45).clamp(24.0, 86.0);
                p.width = (max_wid * 0.22).clamp(12.0, 24.0);
                p.radius = 8.0;
                p.offset_x = 0.0;
                p.offset_y = 0.0;
            }
            p.length = round_half(clamp_f64(p.length, lim.length.0, lim.length.1));
            p.width = round_half(clamp_f64(p.width, lim.width.0, lim.width.1));
            lim.radius = (0.0, (p.width.min(p.length) * 0.5).max(0.5));
            p.radius = round_half(clamp_f64(p.radius, lim.radius.0, lim.radius.1));
            let span_x = if p.rotate90 { p.width } else { p.length };
            let span_y = if p.rotate90 { p.length } else { p.width };
            let max_ox = ((fw - span_x) * 0.5 - 4.0).max(0.0).floor();
            let max_oy = ((fh - span_y) * 0.5 - 4.0).max(0.0).floor();
            lim.offset_x = (-max_ox, max_ox);
            lim.offset_y = (-max_oy, max_oy);
            p.offset_x = round_half(clamp_f64(p.offset_x, lim.offset_x.0, lim.offset_x.1));
            p.offset_y = round_half(clamp_f64(p.offset_y, lim.offset_y.0, lim.offset_y.1));
        }
        PartKind::Windows => {
            p.count = if (1..=3).contains(&p.count) { p.count } else { 1 };
            let max_len = (((edge.length - 8.0) / p.count as f64)
                - if p.count > 1 { 4.0 } else { 0.0 })
            .max(8.0);
            let max_w = (edge.depth - 8.0).max(8.0);
            lim.length = (6.0, max_len);
            lim.width = (6.0, max_w);
            if raw.is_none() {
                let def_len = match p.count {
                    1 => edge.length * 0.55,
                    2 => edge.length * 0.32,
                    _ => edge.length * 0.22,
                };
                p.length = def_len.clamp(12.0, max_len);
                p.width = (edge.depth * 0.55).clamp(12.0, max_w);
                p.radius = (p.length.min(p.width) * 0.25).min(6.0);
                p.offset_x = 0.0;
                p.offset_y = 0.0;
            }
            p.length = round_half(clamp_f64(p.length, lim.length.0, lim.length.1));
            p.width = round_half(clamp_f64(p.width, lim.width.0, lim.width.1));
            lim.radius = (0.0, p.length.min(p.width) * 0.5);
            p.radius = round_half(clamp_f64(p.radius, lim.radius.0, lim.radius.1));
            let min_d = p.length + 4.0;
            let max_d = if p.count == 3 {
                ((edge.length - p.length - 8.0) / 2.0).max(min_d)
            } else {
                (edge.length - p.length - 8.0).max(min_d)
            };
            lim.distance = (min_d, max_d);
            if raw.is_none() {
                p.distance = if p.count == 3 {
                    (p.length + 14.0).clamp(min_d, max_d)
                } else {
                    (edge.length * 0.42).clamp(min_d, max_d)
                };
            }
            p.distance = round_half(clamp_f64(p.distance, lim.distance.0, lim.distance.1));
            let total_u = match p.count {
                1 => p.length,
                2 => p.distance + p.length,
                _ => 2.0 * p.distance + p.length,
            };
            let is_horiz = edge.tx.abs() >= edge.ty.abs();
            let span_x = if is_horiz { total_u } else { p.width };
            let span_y = if is_horiz { p.width } else { total_u };
            let max_ox = ((face_w - span_x) * 0.5 - 4.0).max(0.0).floor();
            let max_oy = ((face_h - span_y) * 0.5 - 4.0).max(0.0).floor();
            lim.offset_x = (-max_ox, max_ox);
            lim.offset_y = (-max_oy, max_oy);
            p.offset_x = round_half(clamp_f64(p.offset_x, lim.offset_x.0, lim.offset_x.1));
            p.offset_y = round_half(clamp_f64(p.offset_y, lim.offset_y.0, lim.offset_y.1));
        }
        _ => {}
    }

    (p, lim)
}

/// Returns the face IDs that would be affected by hovering a part card in 2D.
pub fn affected_faces_for_hover(
    planar: &PlanarGraph,
    kind: PartKind,
    selected_centroid: Option<Vec2>,
    params: Option<&PartParams>,
) -> Vec<usize> {
    match kind {
        PartKind::Original => Vec::new(),
        PartKind::NarrowFlaps | PartKind::Setbacks => b1::Layout::detect(planar)
            .map(|layout| layout.affected(kind)).unwrap_or_default(),
        PartKind::SideLocks => {
            let sel: Vec<Vec2> = selected_centroid.into_iter().collect();
            let strips = resolve_side_lock_strips(planar, &sel);
            let mut ids: Vec<usize> = strips.iter().map(|s| s.macho_face_id).collect();
            if strips.iter().any(|s| s.hembra_edge_coord.is_some()) {
                if let Some(bid) = planar.base_face_id {
                    if !ids.contains(&bid) {
                        ids.push(bid);
                    }
                }
            }
            ids
        }
        PartKind::DoubleFlaps => {
            let Ok(rows) = double_flap_rows(planar) else { return Vec::new() };
            let mode = params.map_or(0, |p| p.count);
            rows.top.iter().filter(|_| mode != 2)
                .chain(rows.bottom.iter().filter(|_| mode != 1))
                .map(|f| f.id).collect()
        }
        _ => resolve_target_face(planar, selected_centroid)
            .map(|f| vec![f.id])
            .unwrap_or_default(),
    }
}

fn add_polyline(doc: &mut Document, pts: &[Vec2], kind: StrokeKind, closed: bool) {
    if pts.len() < 2 {
        return;
    }
    let count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        if a.dist(b) > 1e-4 {
            let id = doc.alloc_id();
            doc.segments.push(Segment {
                id,
                p1: a,
                p2: b,
                kind,
                stroke_color: None,
                group_id: None,
            });
        }
    }
}

/// Removes/clips any Cut segment collinear with `edge` overlapping `[start, end]`.
fn remove_cut_along_edge(doc: &mut Document, edge: &PartEdge, start: f64, end: f64) {
    let mut new_segs: Vec<Segment> = Vec::with_capacity(doc.segments.len() + 4);
    let old = std::mem::take(&mut doc.segments);
    for seg in old {
        if seg.kind != StrokeKind::Cut {
            new_segs.push(seg);
            continue;
        }
        let d1 = ((seg.p1.x - edge.a.x) * edge.ty - (seg.p1.y - edge.a.y) * edge.tx).abs();
        let d2 = ((seg.p2.x - edge.a.x) * edge.ty - (seg.p2.y - edge.a.y) * edge.tx).abs();
        if d1 > 0.25 || d2 > 0.25 {
            new_segs.push(seg);
            continue;
        }
        let t1 = (seg.p1.x - edge.a.x) * edge.tx + (seg.p1.y - edge.a.y) * edge.ty;
        let t2 = (seg.p2.x - edge.a.x) * edge.tx + (seg.p2.y - edge.a.y) * edge.ty;
        let lo = t1.min(t2);
        let hi = t1.max(t2);
        if hi <= start + 1e-4 || lo >= end - 1e-4 {
            new_segs.push(seg);
            continue;
        }
        if lo < start - 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: edge.at(lo, 0.0),
                p2: edge.at(start, 0.0),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
        if hi > end + 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: edge.at(end, 0.0),
                p2: edge.at(hi, 0.0),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
    }
    doc.segments = new_segs;
}

/// Removes/clips any segment (Cut or Fold) on a horizontal line `y = y_line` overlapping `[x_lo, x_hi]`.
fn remove_horizontal_segments(
    doc: &mut Document,
    y_line: f64,
    x_lo: f64,
    x_hi: f64,
    kind_filter: Option<StrokeKind>,
) {
    let mut new_segs: Vec<Segment> = Vec::with_capacity(doc.segments.len() + 4);
    let old = std::mem::take(&mut doc.segments);
    for seg in old {
        if let Some(kf) = kind_filter {
            if seg.kind != kf {
                new_segs.push(seg);
                continue;
            }
        }
        if (seg.p1.y - y_line).abs() > 0.35 || (seg.p2.y - y_line).abs() > 0.35 {
            new_segs.push(seg);
            continue;
        }
        let lo = seg.p1.x.min(seg.p2.x);
        let hi = seg.p1.x.max(seg.p2.x);
        if hi <= x_lo + 1e-4 || lo >= x_hi - 1e-4 {
            new_segs.push(seg);
            continue;
        }
        if lo < x_lo - 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: Vec2::new(lo, y_line),
                p2: Vec2::new(x_lo, y_line),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
        if hi > x_hi + 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: Vec2::new(x_hi, y_line),
                p2: Vec2::new(hi, y_line),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
    }
    doc.segments = new_segs;
}

/// Removes/clips any segment (Cut or Fold) on a vertical line `x = x_line` overlapping `[y_lo, y_hi]`.
fn remove_vertical_segments(
    doc: &mut Document,
    x_line: f64,
    y_lo: f64,
    y_hi: f64,
    kind_filter: Option<StrokeKind>,
) {
    let mut new_segs: Vec<Segment> = Vec::with_capacity(doc.segments.len() + 4);
    let old = std::mem::take(&mut doc.segments);
    for seg in old {
        if let Some(kf) = kind_filter {
            if seg.kind != kf {
                new_segs.push(seg);
                continue;
            }
        }
        if (seg.p1.x - x_line).abs() > 0.35 || (seg.p2.x - x_line).abs() > 0.35 {
            new_segs.push(seg);
            continue;
        }
        let lo = seg.p1.y.min(seg.p2.y);
        let hi = seg.p1.y.max(seg.p2.y);
        if hi <= y_lo + 1e-4 || lo >= y_hi - 1e-4 {
            new_segs.push(seg);
            continue;
        }
        if lo < y_lo - 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: Vec2::new(x_line, lo),
                p2: Vec2::new(x_line, y_lo),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
        if hi > y_hi + 1e-4 {
            let id = doc.alloc_id();
            new_segs.push(Segment {
                id,
                p1: Vec2::new(x_line, y_hi),
                p2: Vec2::new(x_line, hi),
                kind: seg.kind,
                stroke_color: seg.stroke_color,
                group_id: seg.group_id,
            });
        }
    }
    doc.segments = new_segs;
}

struct DoubleFlapRows<'a> {
    layout: Option<b1::Layout<'a>>,
    small_w: f64,
    large_w: f64,
    top: Vec<&'a PlanarFace>,
    bottom: Vec<&'a PlanarFace>,
}

// Use the same rows for the preview and the actual edit, including imported B1 dies.
fn double_flap_rows(planar: &PlanarGraph) -> Result<DoubleFlapRows<'_>, String> {
    // Auto-detect B1 American box geometry (works with ZERO selection required!)
    if planar.faces.len() < 4 {
        return Err("«Solapas dobles» requiere una caja tipo B1 americana con solapas.".into());
    }
    let base_ref = planar
        .faces
        .iter()
        .find(|f| Some(f.id) == planar.base_face_id)
        .or_else(|| {
            planar
                .faces
                .iter()
                .max_by(|a, b| a.area_mm2.partial_cmp(&b.area_mm2).unwrap_or(std::cmp::Ordering::Equal))
        })
        .ok_or("No se encontró el cuerpo principal de la caja B1.")?;

    let body_min_y = base_ref.bbox_min.y;
    let body_max_y = base_ref.bbox_max.y;
    let body_h = (body_max_y - body_min_y).max(1.0);

    // Collect main body panels in the same horizontal band as BASE (ignoring tiny inner holes & narrow glue tabs)
    let mut body_panels: Vec<&PlanarFace> = planar
        .faces
        .iter()
        .filter(|f| {
            let fh = f.bbox_max.y - f.bbox_min.y;
            (f.bbox_min.y - body_min_y).abs() < body_h * 0.25
                && (f.bbox_max.y - body_max_y).abs() < body_h * 0.25
                && fh > body_h * 0.6
        })
        .collect();
    body_panels.sort_by(|a, b| {
        a.centroid
            .x
            .partial_cmp(&b.centroid.x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut panel_widths: Vec<f64> = body_panels
        .iter()
        .map(|f| f.bbox_max.x - f.bbox_min.x)
        .collect();
    if panel_widths.is_empty() {
        return Err("No se detectaron paneles principales de caja B1.".into());
    }
    panel_widths.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med_w = panel_widths[panel_widths.len() / 2];
    let main_widths: Vec<f64> = body_panels
        .iter()
        .map(|f| f.bbox_max.x - f.bbox_min.x)
        .filter(|&w| w >= med_w * 0.45)
        .collect();

    if main_widths.len() < 2 {
        return Err("«Solapas dobles» solo aplica a cajas B1 americanas.".into());
    }
    // Box Width (small_w) and Length (large_w) from the alternating panel widths
    let layout = b1::Layout::detect(planar);
    let small_w = layout.as_ref().map(|b| b.box_width()).unwrap_or_else(|| {
        main_widths.iter().copied().fold(f64::INFINITY, f64::min)
    });
    let large_w = layout.as_ref().map(|b| b.large_width()).unwrap_or_else(|| {
        main_widths.iter().copied().fold(0.0_f64, f64::max)
    });
    // Collect top flap faces (above body_max_y) and bottom flap faces (below body_min_y)
    let top_flaps = layout.as_ref().map(|b| b.flap_row(1)).unwrap_or_else(|| {
        planar
            .faces
            .iter()
            .filter(|f| {
                let fh = f.bbox_max.y - f.bbox_min.y;
                let fw = f.bbox_max.x - f.bbox_min.x;
                f.bbox_min.y >= body_max_y - 2.0 && fh > 5.0 && fw >= med_w * 0.45
            })
            .collect()
    });
    let bot_flaps = layout.as_ref().map(|b| b.flap_row(0)).unwrap_or_else(|| {
        planar
            .faces
            .iter()
            .filter(|f| {
                let fh = f.bbox_max.y - f.bbox_min.y;
                let fw = f.bbox_max.x - f.bbox_min.x;
                f.bbox_max.y <= body_min_y + 2.0 && fh > 5.0 && fw >= med_w * 0.45
            })
            .collect()
    });

    Ok(DoubleFlapRows { layout, small_w, large_w, top: top_flaps, bottom: bot_flaps })
}

// Intersect the chamfer ray with the actual side of the flap. Narrowing a
// flap rotates that side, and a rounded slot can end it before the fold.
fn chamfer_side(
    edge: &PartEdge, corner: Vec2, next: Vec2, sign: f64, size: f64, slope: f64,
) -> Option<(PartEdge, f64)> {
    let length = corner.dist(next);
    if length < 1e-6 {
        return None;
    }
    let dir = next.sub(corner).scale(1.0 / length);
    let inward = dir.dot(Vec2::new(edge.nx, edge.ny));
    let across = sign * dir.dot(Vec2::new(edge.tx, edge.ty));
    if inward <= 1e-6 {
        return None;
    }
    let rate = across + slope * inward;
    let trim = if rate > 0.0 { (size / rate).min(length) } else { length };
    let side = PartEdge {
        a: corner, b: next, tx: dir.x, ty: dir.y, nx: -dir.y, ny: dir.x,
        length, ..edge.clone()
    };
    Some((side, trim))
}

/// Finds the polygon edge of `face` closest to `click_pt`, with `(nx, ny)` oriented strictly inward.
fn find_nearest_face_edge(
    planar: &PlanarGraph,
    face: &PlanarFace,
    click_pt: Vec2,
) -> Option<PartEdge> {
    let n = face.polygon.len();
    if n < 3 {
        return None;
    }
    let mut best: Option<(f64, PartEdge)> = None;
    for i in 0..n {
        let a = face.polygon[i];
        let b = face.polygon[(i + 1) % n];
        let ab = b.sub(a);
        let len = ab.len();
        if len < 1.0 {
            continue;
        }
        let tx = ab.x / len;
        let ty = ab.y / len;
        let t = ((click_pt.x - a.x) * tx + (click_pt.y - a.y) * ty).clamp(0.0, len);
        let proj = Vec2::new(a.x + tx * t, a.y + ty * t);
        let dist = click_pt.dist(proj);

        let mid = Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        let mut nx = -ty;
        let mut ny = tx;
        let probe = Vec2::new(mid.x + nx * 0.5, mid.y + ny * 0.5);
        if !crate::planar::point_in_polygon(probe, &face.polygon) {
            let to_c = face.centroid.sub(mid);
            if to_c.x * nx + to_c.y * ny < 0.0 {
                nx = -nx;
                ny = -ny;
            }
        }
        let depth = face
            .polygon
            .iter()
            .map(|p| (p.x - a.x) * nx + (p.y - a.y) * ny)
            .fold(0.0_f64, f64::max);
        let is_fold = planar.hinges.iter().any(|h| {
            let hm = Vec2::new((h.p1.x + h.p2.x) * 0.5, (h.p1.y + h.p2.y) * 0.5);
            let d_mid = ((hm.x - a.x) * ny - (hm.y - a.y) * nx).abs();
            let u = (hm.x - a.x) * tx + (hm.y - a.y) * ty;
            d_mid < 0.4 && u >= -0.5 && u <= len + 0.5
        });

        let edge = PartEdge {
            face_id: face.id,
            a,
            b,
            tx,
            ty,
            nx,
            ny,
            length: len,
            depth,
            is_fold,
        };
        if best.as_ref().map_or(true, |(bd, _)| dist < *bd) {
            best = Some((dist, edge));
        }
    }
    best.map(|(_, e)| e)
}

/// Applies a single structural part variation directly to `doc`.
pub fn apply_single_part(
    doc: &mut Document,
    preferred_base_pt: Option<Vec2>,
    op: &AppliedPartOp,
) -> Result<String, String> {
    if op.kind == PartKind::Original {
        return Ok("Geometría original restaurada.".into());
    }

    let planar = build_planar_graph_with_options(doc, preferred_base_pt, true);
    if planar.faces.is_empty() {
        return Err("No se han detectado áreas cerradas en el plano para aplicar piezas.".into());
    }

    let (params, _) = compute_part_settings(&planar, op.kind, Some(&op.params), op.target_face_centroid);

    match op.kind {
        PartKind::Original => Ok("Original".into()),
        PartKind::NarrowFlaps | PartKind::Setbacks => {
            let layout = b1::Layout::detect(&planar)
                .ok_or("Se necesita una caja B1 de cuatro caras con solapas arriba y abajo.")?;
            // Imported dies can have interrupted cuts or extra features at the
            // folds. Don't commit a preview that would open a face.
            let mut preview = Document::new();
            preview.segments = doc.segments.clone();
            preview.bezier_paths = doc.bezier_paths.clone();
            preview.next_id = doc.next_id;
            let message = layout.apply(&mut preview, op.kind, &params)?;
            let result = build_planar_graph_with_options(&preview, preferred_base_pt, true);
            if result.solid_face_count() != planar.solid_face_count()
                || b1::Layout::detect(&result).is_none()
            {
                return Err("El ajuste interrumpe el contorno de la caja. Reduce la medida.".into());
            }
            doc.segments = preview.segments;
            doc.bezier_paths = preview.bezier_paths;
            doc.next_id = preview.next_id;
            Ok(message)
        }

        PartKind::ThumbNotch => {
            let face = resolve_target_face(&planar, op.target_face_centroid)
                .ok_or("No se encontró una solapa válida.")?;
            let edge = op
                .target_click_pt
                .and_then(|pt| find_nearest_face_edge(&planar, face, pt))
                .or_else(|| find_part_edge(&planar, face, false, false))
                .ok_or("El área seleccionada no tiene borde libre para aplicar la muesca.")?;

            let max_r = (edge.length * 0.45).min((edge.depth * 0.85).max(1.5)).max(1.0);
            let r = params.radius.clamp(1.0, max_r);
            let centers: Vec<f64> = if params.count == 2 && edge.length > r * 4.5 {
                let half_d = (params.distance * 0.5).clamp(r + 1.0, (edge.length * 0.5 - r - 1.0).max(r + 1.0));
                vec![edge.length * 0.5 - half_d, edge.length * 0.5 + half_d]
            } else {
                vec![edge.length * 0.5]
            };

            let base_ang = edge.ty.atan2(edge.tx);
            let cross = edge.tx * edge.ny - edge.ty * edge.nx;
            for c in centers {
                let lo = (c - r).max(0.0);
                let hi = (c + r).min(edge.length);
                if !edge.is_fold {
                    remove_cut_along_edge(doc, &edge, lo, hi);
                }
                let center = edge.at(c, 0.0);
                // Semicircle curving inward along `(edge.nx, edge.ny)`
                let (a0, a1) = if cross >= 0.0 {
                    (base_ang + PI, base_ang)
                } else {
                    (base_ang - PI, base_ang)
                };
                crate::geometry::add_arc_vector(doc, center, r, a0, a1, StrokeKind::Cut, None, 28);
            }
            Ok(format!(
                "Muesca para el dedo aplicada en «{}» (R={:.1} mm).",
                face.label, r
            ))
        }

        PartKind::TabLock => {
            let face = resolve_target_face(&planar, op.target_face_centroid)
                .ok_or("No se encontró una solapa válida.")?;
            let edge = find_part_edge(&planar, face, false, false).ok_or(
                "El área seleccionada no tiene borde exterior libre para aplicar la pestaña.",
            )?;

            let start = (edge.length - params.length) * 0.5;
            let end = start + params.length;
            let a = edge.at(start, 0.0);
            let b = edge.at(end, 0.0);
            let taper = 4.0_f64.min(params.length * 0.15);
            let outer = [
                a,
                edge.at(start + taper, -params.depth),
                edge.at(end - taper, -params.depth),
                b,
            ];

            remove_cut_along_edge(doc, &edge, start, end);
            add_polyline(doc, &outer, StrokeKind::Cut, false);
            add_polyline(doc, &[a, b], StrokeKind::Fold, false);
            Ok(format!(
                "Pestaña de cierre ({:.1} × {:.1} mm) aplicada en «{}».",
                params.length, params.depth, face.label
            ))
        }

        PartKind::Handle => {
            let face = resolve_target_face(&planar, op.target_face_centroid)
                .ok_or("No se encontró un área válida.")?;
            let edge = find_part_edge(&planar, face, true, true)
                .ok_or("No se encontró un borde de referencia en el área seleccionada.")?;

            let span_u = if params.rotate90 { params.width } else { params.length };
            let span_v = if params.rotate90 { params.length } else { params.width };
            let r = params.radius.min(span_u * 0.5).min(span_v * 0.5).max(0.0);
            let c = edge.length * 0.5;
            let d = edge.depth * 0.5;

            let corners = [
                (c + span_u * 0.5 - r, d + span_v * 0.5 - r, 0.0),
                (c - span_u * 0.5 + r, d + span_v * 0.5 - r, PI * 0.5),
                (c - span_u * 0.5 + r, d - span_v * 0.5 + r, PI),
                (c + span_u * 0.5 - r, d - span_v * 0.5 + r, PI * 1.5),
            ];
            let mut pts = Vec::with_capacity(36);
            for (u, v, start_ang) in corners {
                for i in 0..=8 {
                    let ang = start_ang + (i as f64) * PI / 16.0;
                    let pt = edge.at(u + ang.cos() * r, v + ang.sin() * r);
                    pts.push(Vec2::new(pt.x + params.offset_x, pt.y + params.offset_y));
                }
            }
            if !pts.iter().all(|&p| point_in_polygon(p, &face.polygon)) {
                return Err(
                    "El asa no cabe en esta posición o área. Reduce su tamaño o ajusta X/Y.".into(),
                );
            }
            add_polyline(doc, &pts, StrokeKind::Cut, true);
            Ok(format!(
                "Asa ({:.1} × {:.1} mm) aplicada en «{}».",
                params.length, params.width, face.label
            ))
        }

        PartKind::TearStrip => tear_strip::apply(doc, &planar, op, &params),

        PartKind::SideLocks => {
            let sel_centroids: Vec<Vec2> = if !op.target_face_centroids.is_empty() {
                op.target_face_centroids.clone()
            } else {
                op.target_face_centroid.into_iter().collect()
            };
            let strips = resolve_side_lock_strips(&planar, &sel_centroids);
            if strips.is_empty() {
                return Err(
                    "No se encontraron machos y hembras existentes ni caras seleccionadas válidas. Selecciona un área con «Elegir área»."
                        .into(),
                );
            }

            let count = params.count.clamp(1, 3);
            let len = params.length;
            let dist = params.distance;
            let depth = params.depth;
            let slot_w = 5.0_f64;
            let r = params.radius.clamp(0.0, (slot_w * 0.5).min(len * 0.25));
            let taper = 1.5_f64.min(depth);

            let any_existing = strips.iter().any(|s| s.detected_existing);

            for strip in &strips {
                let mid = 0.5 * (strip.span_lo + strip.span_hi);
                let span_avail = strip.span_len();
                let eff_len = len.min((span_avail * 0.45).max(8.0));
                let eff_dist = if count == 3 {
                    dist.min(((span_avail - eff_len - 6.0) * 0.5).max(8.0))
                } else {
                    dist.min((span_avail - eff_len - 6.0).max(8.0))
                };
                let mut centers = match count {
                    1 => vec![mid],
                    2 => vec![mid - eff_dist * 0.5, mid + eff_dist * 0.5],
                    _ => vec![mid - eff_dist, mid, mid + eff_dist],
                };
                centers.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

                // 1. Clean old stepped machos on the flap's outer edge band (if modifying existing)
                //    and rebuild clean baseline + new machos!
                if strip.is_horizontal {
                    let y_base = strip.outer_edge_coord;
                    let y_protrude = y_base + strip.outward_sign * depth;
                    if strip.detected_existing {
                        let band_lo = y_base.min(y_base + strip.outward_sign * 14.0) - 0.5;
                        let band_hi = y_base.max(y_base + strip.outward_sign * 14.0) + 0.5;
                        doc.segments.retain(|s| {
                            if s.kind != StrokeKind::Cut {
                                return true;
                            }
                            let in_y = s.p1.y >= band_lo
                                && s.p1.y <= band_hi
                                && s.p2.y >= band_lo
                                && s.p2.y <= band_hi;
                            let in_x = s.p1.x >= strip.span_lo - 0.8
                                && s.p1.x <= strip.span_hi + 0.8
                                && s.p2.x >= strip.span_lo - 0.8
                                && s.p2.x <= strip.span_hi + 0.8;
                            !(in_y && in_x)
                        });
                        // Restore full baseline cut edge
                        add_polyline(
                            doc,
                            &[
                                Vec2::new(strip.span_lo, y_base),
                                Vec2::new(strip.span_hi, y_base),
                            ],
                            StrokeKind::Cut,
                            false,
                        );
                    }
                    for &cx in &centers {
                        let xl = cx - eff_len * 0.5;
                        let xr = cx + eff_len * 0.5;
                        remove_horizontal_segments(
                            doc,
                            y_base,
                            xl - taper,
                            xr + taper,
                            Some(StrokeKind::Cut),
                        );
                        add_polyline(
                            doc,
                            &[
                                Vec2::new(xl - taper, y_base),
                                Vec2::new(xl, y_protrude),
                                Vec2::new(xr, y_protrude),
                                Vec2::new(xr + taper, y_base),
                            ],
                            StrokeKind::Cut,
                            false,
                        );
                    }

                    // 2. Female slots (hembras) on BASE horizontal fold edge
                    if let Some(y_fold) = strip.hembra_edge_coord {
                        // Remove old hembra cutout segments if modifying existing
                        for &hf_id in &strip.existing_hembra_faces {
                            if let Some(hf) = planar.faces.iter().find(|f| f.id == hf_id) {
                                doc.segments.retain(|s| {
                                    if s.kind != StrokeKind::Cut {
                                        return true;
                                    }
                                    let inside = s.p1.x >= hf.bbox_min.x - 0.5
                                        && s.p1.x <= hf.bbox_max.x + 0.5
                                        && s.p2.x >= hf.bbox_min.x - 0.5
                                        && s.p2.x <= hf.bbox_max.x + 0.5
                                        && s.p1.y >= hf.bbox_min.y - 0.5
                                        && s.p1.y <= hf.bbox_max.y + 0.5
                                        && s.p2.y >= hf.bbox_min.y - 0.5
                                        && s.p2.y <= hf.bbox_max.y + 0.5;
                                    !inside
                                });
                            }
                        }
                        if !strip.existing_hembra_faces.is_empty() {
                            // Restore clean fold line along BASE edge before cutting new slots
                            remove_horizontal_segments(
                                doc,
                                y_fold,
                                strip.span_lo,
                                strip.span_hi,
                                Some(StrokeKind::Fold),
                            );
                            add_polyline(
                                doc,
                                &[
                                    Vec2::new(strip.span_lo, y_fold),
                                    Vec2::new(strip.span_hi, y_fold),
                                ],
                                StrokeKind::Fold,
                                false,
                            );
                        }
                        let y_in = y_fold + strip.hembra_inward_sign * slot_w;
                        for &cx in &centers {
                            let xl = cx - eff_len * 0.5;
                            let xr = cx + eff_len * 0.5;
                            remove_horizontal_segments(doc, y_fold, xl, xr, Some(StrokeKind::Fold));
                            let mut pts = Vec::new();
                            if r < 0.2 {
                                pts.extend_from_slice(&[
                                    Vec2::new(xl, y_fold),
                                    Vec2::new(xl, y_in),
                                    Vec2::new(xr, y_in),
                                    Vec2::new(xr, y_fold),
                                ]);
                            } else {
                                pts.push(Vec2::new(xl, y_fold));
                                for i in 0..=4 {
                                    let a = (i as f64 / 4.0) * (PI * 0.5);
                                    pts.push(Vec2::new(
                                        xl + r - a.cos() * r,
                                        y_in - strip.hembra_inward_sign * r
                                            + strip.hembra_inward_sign * a.sin() * r,
                                    ));
                                }
                                for i in 0..=4 {
                                    let a = (i as f64 / 4.0) * (PI * 0.5);
                                    pts.push(Vec2::new(
                                        xr - r + a.sin() * r,
                                        y_in - strip.hembra_inward_sign * r
                                            + strip.hembra_inward_sign * a.cos() * r,
                                    ));
                                }
                                pts.push(Vec2::new(xr, y_fold));
                            }
                            add_polyline(doc, &pts, StrokeKind::Cut, true);
                        }
                    }
                } else {
                    // Vertical strip (left/right)
                    let x_base = strip.outer_edge_coord;
                    let x_protrude = x_base + strip.outward_sign * depth;
                    if strip.detected_existing {
                        let band_lo = x_base.min(x_base + strip.outward_sign * 14.0) - 0.5;
                        let band_hi = x_base.max(x_base + strip.outward_sign * 14.0) + 0.5;
                        doc.segments.retain(|s| {
                            if s.kind != StrokeKind::Cut {
                                return true;
                            }
                            let in_x = s.p1.x >= band_lo
                                && s.p1.x <= band_hi
                                && s.p2.x >= band_lo
                                && s.p2.x <= band_hi;
                            let in_y = s.p1.y >= strip.span_lo - 0.8
                                && s.p1.y <= strip.span_hi + 0.8
                                && s.p2.y >= strip.span_lo - 0.8
                                && s.p2.y <= strip.span_hi + 0.8;
                            !(in_x && in_y)
                        });
                        add_polyline(
                            doc,
                            &[
                                Vec2::new(x_base, strip.span_lo),
                                Vec2::new(x_base, strip.span_hi),
                            ],
                            StrokeKind::Cut,
                            false,
                        );
                    }
                    for &cy in &centers {
                        let yb = cy - eff_len * 0.5;
                        let yt = cy + eff_len * 0.5;
                        remove_vertical_segments(
                            doc,
                            x_base,
                            yb - taper,
                            yt + taper,
                            Some(StrokeKind::Cut),
                        );
                        add_polyline(
                            doc,
                            &[
                                Vec2::new(x_base, yb - taper),
                                Vec2::new(x_protrude, yb),
                                Vec2::new(x_protrude, yt),
                                Vec2::new(x_base, yt + taper),
                            ],
                            StrokeKind::Cut,
                            false,
                        );
                    }

                    // 2. Female slots (hembras) on BASE vertical fold edge
                    if let Some(x_fold) = strip.hembra_edge_coord {
                        for &hf_id in &strip.existing_hembra_faces {
                            if let Some(hf) = planar.faces.iter().find(|f| f.id == hf_id) {
                                doc.segments.retain(|s| {
                                    if s.kind != StrokeKind::Cut {
                                        return true;
                                    }
                                    let inside = s.p1.x >= hf.bbox_min.x - 0.5
                                        && s.p1.x <= hf.bbox_max.x + 0.5
                                        && s.p2.x >= hf.bbox_min.x - 0.5
                                        && s.p2.x <= hf.bbox_max.x + 0.5
                                        && s.p1.y >= hf.bbox_min.y - 0.5
                                        && s.p1.y <= hf.bbox_max.y + 0.5
                                        && s.p2.y >= hf.bbox_min.y - 0.5
                                        && s.p2.y <= hf.bbox_max.y + 0.5;
                                    !inside
                                });
                            }
                        }
                        if !strip.existing_hembra_faces.is_empty() {
                            remove_vertical_segments(
                                doc,
                                x_fold,
                                strip.span_lo,
                                strip.span_hi,
                                Some(StrokeKind::Fold),
                            );
                            add_polyline(
                                doc,
                                &[
                                    Vec2::new(x_fold, strip.span_lo),
                                    Vec2::new(x_fold, strip.span_hi),
                                ],
                                StrokeKind::Fold,
                                false,
                            );
                        }
                        let x_in = x_fold + strip.hembra_inward_sign * slot_w;
                        for &cy in &centers {
                            let yb = cy - eff_len * 0.5;
                            let yt = cy + eff_len * 0.5;
                            remove_vertical_segments(doc, x_fold, yb, yt, Some(StrokeKind::Fold));
                            let mut pts = Vec::new();
                            if r < 0.2 {
                                pts.extend_from_slice(&[
                                    Vec2::new(x_fold, yt),
                                    Vec2::new(x_in, yt),
                                    Vec2::new(x_in, yb),
                                    Vec2::new(x_fold, yb),
                                ]);
                            } else {
                                pts.push(Vec2::new(x_fold, yt));
                                for i in 0..=4 {
                                    let a = (i as f64 / 4.0) * (PI * 0.5);
                                    pts.push(Vec2::new(
                                        x_in - strip.hembra_inward_sign * r
                                            + strip.hembra_inward_sign * a.sin() * r,
                                        yt - r + a.cos() * r,
                                    ));
                                }
                                pts.push(Vec2::new(x_in, yb + r));
                                for i in 0..=4 {
                                    let a = (i as f64 / 4.0) * (PI * 0.5);
                                    pts.push(Vec2::new(
                                        x_in - strip.hembra_inward_sign * r
                                            + strip.hembra_inward_sign * a.cos() * r,
                                        yb + r - a.sin() * r,
                                    ));
                                }
                                pts.push(Vec2::new(x_fold, yb));
                            }
                            add_polyline(doc, &pts, StrokeKind::Cut, true);
                        }
                    }
                }
            }

            let action_txt = if any_existing {
                "modificados"
            } else {
                "aplicados"
            };
            Ok(format!(
                "Machos y hembras ({} por lado, {:.1} mm) {action_txt} en {} zona(s).",
                count,
                len,
                strips.len()
            ))
        }

        PartKind::Windows => {
            let face = resolve_target_face(&planar, op.target_face_centroid)
                .ok_or("No se encontró un área válida.")?;
            let edge = find_part_edge(&planar, face, true, true)
                .ok_or("No se encontró un borde de referencia en el área seleccionada.")?;

            let count = params.count.clamp(1, 3);
            let w = params.length;
            let h = params.width;
            let r = params.radius.min(w * 0.5).min(h * 0.5).max(0.0);
            let mid = edge.length * 0.5;
            let d = edge.depth * 0.5;
            let centers: Vec<f64> = match count {
                1 => vec![mid],
                2 => vec![mid - params.distance * 0.5, mid + params.distance * 0.5],
                _ => vec![mid - params.distance, mid, mid + params.distance],
            };

            let mut polys: Vec<Vec<Vec2>> = Vec::with_capacity(count);
            for c in centers {
                let mut pts = Vec::new();
                if r < 0.1 {
                    for pt in [
                        edge.at(c + w * 0.5, d + h * 0.5),
                        edge.at(c - w * 0.5, d + h * 0.5),
                        edge.at(c - w * 0.5, d - h * 0.5),
                        edge.at(c + w * 0.5, d - h * 0.5),
                    ] {
                        pts.push(Vec2::new(pt.x + params.offset_x, pt.y + params.offset_y));
                    }
                } else {
                    let corners = [
                        (c + w * 0.5 - r, d + h * 0.5 - r, 0.0),
                        (c - w * 0.5 + r, d + h * 0.5 - r, PI * 0.5),
                        (c - w * 0.5 + r, d - h * 0.5 + r, PI),
                        (c + w * 0.5 - r, d - h * 0.5 + r, PI * 1.5),
                    ];
                    for (u, v, start_ang) in corners {
                        for i in 0..=8 {
                            let ang = start_ang + (i as f64) * PI / 16.0;
                            let pt = edge.at(u + ang.cos() * r, v + ang.sin() * r);
                            pts.push(Vec2::new(pt.x + params.offset_x, pt.y + params.offset_y));
                        }
                    }
                }
                if !pts.iter().all(|&p| point_in_polygon(p, &face.polygon)) {
                    return Err(
                        "La ventana no cabe en esta posición o área. Reduce sus medidas o ajusta X/Y."
                            .into(),
                    );
                }
                polys.push(pts);
            }

            for pts in polys {
                add_polyline(doc, &pts, StrokeKind::Cut, true);
            }
            Ok(format!(
                "{} ventana(s) ({:.1} × {:.1} mm) aplicada(s) en «{}».",
                count, w, h, face.label
            ))
        }

        PartKind::Chamfer => {
            let target_faces: Vec<&PlanarFace> = if !op.target_face_centroids.is_empty() {
                let mut list = Vec::new();
                for &c in &op.target_face_centroids {
                    if let Some(f) = resolve_target_face(&planar, Some(c)) {
                        if !list.iter().any(|existing: &&PlanarFace| existing.id == f.id) {
                            list.push(f);
                        }
                    }
                }
                list
            } else {
                match resolve_target_face(&planar, op.target_face_centroid) {
                    Some(f) => vec![f],
                    None => Vec::new(),
                }
            };

            if target_faces.is_empty() {
                return Err("No se encontró una solapa válida.".into());
            }

            let mut preview = Document::new();
            preview.segments = doc.segments.clone();
            preview.next_id = doc.next_id;
            let mut applied_labels: Vec<String> = Vec::new();
            let mut last_size = params.size;

            for face in target_faces {
                let Some(edge) = find_part_edge(&planar, face, false, false) else {
                    continue;
                };
                let size = params.size.min(edge.length * 0.49);
                let slope = params.angle.to_radians().tan();
                if size < 1.0 || size / slope < 1.0 {
                    continue;
                }
                let vertices = &face.polygon;
                let n = vertices.len();
                let i = (0..n).find(|&i| vertices[i] == edge.a && vertices[(i + 1) % n] == edge.b)
                    .expect("find_part_edge returns a polygon edge");
                let Some((side_a, trim_a)) = chamfer_side(
                    &edge, edge.a, vertices[(i + n - 1) % n], 1., size, slope,
                ) else { continue };
                let Some((side_b, trim_b)) = chamfer_side(
                    &edge, edge.b, vertices[(i + 2) % n], -1., size, slope,
                ) else { continue };

                remove_cut_along_edge(&mut preview, &edge, 0.0, edge.length);
                remove_cut_along_edge(&mut preview, &side_a, 0.0, trim_a);
                remove_cut_along_edge(&mut preview, &side_b, 0.0, trim_b);
                let points = [
                    side_a.at(trim_a, 0.), edge.at(size, 0.),
                    edge.at(edge.length - size, 0.), side_b.at(trim_b, 0.),
                ];
                add_polyline(&mut preview, &points, StrokeKind::Cut, false);
                last_size = size;
                applied_labels.push(face.label.clone());
            }

            if applied_labels.is_empty() {
                return Err(
                    "El área seleccionada no tiene borde exterior libre para chaflanar.".into(),
                );
            }

            if b1::Layout::detect(&planar).is_some() {
                preview.bezier_paths = doc.bezier_paths.clone();
                let result = build_planar_graph_with_options(&preview, preferred_base_pt, true);
                if result.solid_face_count() != planar.solid_face_count()
                    || b1::Layout::detect(&result).is_none()
                {
                    return Err("El chaflán abre el contorno de la caja. Reduce el tamaño o cambia el ángulo.".into());
                }
            }
            doc.segments = preview.segments;
            doc.next_id = preview.next_id;

            if applied_labels.len() == 1 {
                Ok(format!(
                    "Chaflán ({:.1} mm, {:.0}°) aplicado en «{}».",
                    last_size, params.angle, applied_labels[0]
                ))
            } else {
                Ok(format!(
                    "Chaflán ({:.1} mm, {:.0}°) aplicado en {} solapas: {}.",
                    last_size,
                    params.angle,
                    applied_labels.len(),
                    applied_labels.join(", ")
                ))
            }
        }

        PartKind::DoubleFlaps => {
            let DoubleFlapRows { layout, small_w, large_w, top, bottom } = double_flap_rows(&planar)?;
            let normal_mode = params.count == 3;
            let max_large_h = (small_w - 2.0).max(10.0);
            let max_small_h = large_w * 0.5 - 2.0;
            if !normal_mode && max_small_h <= 0.0 {
                return Err("El largo debe superar los 4 mm para dejar 2 mm de holgura.".into());
            }
            let target_large_h = if normal_mode {
                (small_w * 0.5).max(10.0)
            } else {
                (small_w - params.clearance.max(2.0)).clamp(10.0, max_large_h)
            };

            let do_top = params.count != 2;
            let do_bot = params.count != 1;

            let is_small_flap = |f: &PlanarFace| -> bool {
                if let Some(ref b) = layout {
                    b.is_small_panel(f.id)
                } else {
                    let fw = f.bbox_max.x - f.bbox_min.x;
                    (fw - small_w).abs() < (fw - large_w).abs()
                }
            };

            let mut extended_count = 0usize;
            let mut stretch_row = |flaps: &[&PlanarFace], is_top: bool| {
                let sign = if is_top { 1.0 } else { -1.0 };
                // Reference outer Y defined by the large-face flaps so all outer lines stay
                // strictly parallel-flush whenever neither restriction caps them.
                let ref_large_outer = flaps
                    .iter()
                    .find(|f| !is_small_flap(f))
                    .map(|f| {
                        let fold_y = if is_top { f.bbox_min.y } else { f.bbox_max.y };
                        fold_y + sign * target_large_h
                    });

                for f in flaps {
                    let fold_y = if is_top { f.bbox_min.y } else { f.bbox_max.y };
                    let old_outer = if is_top { f.bbox_max.y } else { f.bbox_min.y };
                    let target_outer = if !normal_mode && is_small_flap(f) {
                        let desired_outer = ref_large_outer
                            .unwrap_or(fold_y + sign * target_large_h);
                        let cap_outer = fold_y + sign * max_small_h;
                        if is_top {
                            desired_outer.min(cap_outer)
                        } else {
                            desired_outer.max(cap_outer)
                        }
                    } else {
                        fold_y + sign * target_large_h
                    };

                    let shift_y = target_outer - old_outer;
                    if shift_y.abs() < 1e-8 {
                        continue;
                    }
                    let xl = f.bbox_min.x - 0.5;
                    let xr = f.bbox_max.x + 0.5;

                    let at_tip = |p: Vec2| -> bool {
                        p.x >= xl && p.x <= xr && (p.y - old_outer).abs() < 0.5
                    };
                    for seg in &mut doc.segments {
                        if crate::planar::is_auxiliary_segment(seg) {
                            continue;
                        }
                        if at_tip(seg.p1) {
                            seg.p1.y = target_outer;
                        }
                        if at_tip(seg.p2) {
                            seg.p2.y = target_outer;
                        }
                    }
                    for bp in &mut doc.bezier_paths {
                        for n in &mut bp.nodes {
                            if at_tip(n.anchor) {
                                n.anchor.y = target_outer;
                                if let Some(h) = &mut n.handle_in {
                                    h.y += shift_y;
                                }
                                if let Some(h) = &mut n.handle_out {
                                    h.y += shift_y;
                                }
                            }
                        }
                    }
                    extended_count += 1;
                }
            };

            if do_top {
                stretch_row(&top, true);
            }
            if do_bot {
                stretch_row(&bottom, false);
            }

            if normal_mode {
                return Ok(format!(
                    "Solapas normales restauradas ({:.1} mm · mitad del ancho {small_w:.0} mm).",
                    target_large_h
                ));
            }
            if extended_count == 0 {
                return Ok(format!(
                    "Solapas dobles ya ajustadas (grandes ≤ {max_large_h:.1} mm · pequeñas ≤ {max_small_h:.1} mm)."
                ));
            }
            let side_lbl = match params.count {
                1 => "superiores",
                2 => "inferiores",
                _ => "superiores e inferiores",
            };
            let actual_small_h = target_large_h.min(max_small_h);
            Ok(format!(
                "Solapas {side_lbl}\nGrandes {target_large_h:.1} mm   ·   Pequeñas {actual_small_h:.1} mm"
            ))
        }
    }
}

/// Rebuilds `doc` from `parts.base_doc` + all `applied_ops` + optional `draft_op`.
fn apply_part_op_multi(
    doc: &mut Document,
    preferred_base_pt: Option<Vec2>,
    op: &AppliedPartOp,
) -> Result<String, String> {
    if op.target_face_centroids.len() <= 1 || op.kind.b1_adjustment() || matches!(op.kind, PartKind::Chamfer | PartKind::TearStrip) {
        return apply_single_part(doc, preferred_base_pt, op);
    }
    let mut ok_count = 0usize;
    let mut last_err: Option<String> = None;
    for &c in &op.target_face_centroids {
        let sub = AppliedPartOp {
            kind: op.kind,
            target_face_centroid: Some(c),
            target_face_centroids: Vec::new(),
            target_click_pt: op.target_click_pt,
            params: op.params.clone(),
        };
        match apply_single_part(doc, preferred_base_pt, &sub) {
            Ok(_) => ok_count += 1,
            Err(e) => last_err = Some(e),
        }
    }
    if ok_count > 0 {
        Ok(format!(
            "«{}» aplicado en {} área(s) seleccionada(s).",
            op.kind.title(),
            ok_count
        ))
    } else {
        Err(last_err.unwrap_or_else(|| "No se pudo aplicar en las áreas seleccionadas.".into()))
    }
}

pub fn rebuild_doc_from_parts(
    doc: &mut Document,
    parts: &mut PartsState,
    preferred_base_pt: Option<Vec2>,
) {
    let Some(base) = parts.base_doc.clone() else {
        return;
    };
    // Keep undo/redo stacks intact while replacing geometry
    doc.segments = base.segments;
    doc.guides = base.guides;
    doc.bezier_paths = base.bezier_paths;
    doc.dimensions = base.dimensions;
    doc.fills = base.fills;
    doc.texts = base.texts;
    doc.next_id = base.next_id;

    let mut last_ok: Option<String> = None;
    let mut last_err: Option<String> = None;

    for op in &parts.applied_ops {
        // A reopened B1 slider replaces its previous value, including in preview.
        if op.kind.b1_adjustment() && parts.draft_op.as_ref().is_some_and(|d| d.kind == op.kind) {
            continue;
        }
        match apply_part_op_multi(doc, preferred_base_pt, op) {
            Ok(msg) => last_ok = Some(msg),
            Err(err) => last_err = Some(err),
        }
    }
    if let Some(draft) = &parts.draft_op {
        match apply_part_op_multi(doc, preferred_base_pt, draft) {
            Ok(msg) => {
                last_ok = Some(msg);
                last_err = None;
            }
            Err(err) => {
                last_err = Some(err);
            }
        }
    }

    doc.mark_changed();
    parts.last_applied_rev = doc.revision;
    parts.status_msg = last_ok;
    parts.error_msg = last_err;
}

/// Draws the crisp vector preview icon for a "Cambiar piezas" card, matching the original SVG icons.
/// Virtual coordinate space: 160 × 55 (same as `viewBox="0 0 160 55"` in legacy `index.html`).
pub fn draw_part_card_preview(painter: &Painter, rect: Rect, kind: PartKind) {
    let sx = rect.width() / 160.0;
    let sy = rect.height() / 55.0;
    let s = sx.min(sy);
    let ox = rect.center().x - 80.0 * s;
    let oy = rect.center().y - 27.5 * s;

    let pt = |x: f32, y: f32| -> Pos2 { Pos2::new(ox + x * s, oy + y * s) };

    let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = StrokeKind::Fold.default_rgb();
    let cut = Stroke::new((1.8 * s).clamp(1.3, 2.4), Color32::from_rgb(cr, cg, cb));
    let cut_thin = Stroke::new((1.4 * s).clamp(1.1, 2.0), Color32::from_rgb(cr, cg, cb));
    let cut_faint = Stroke::new(
        (1.1 * s).clamp(0.9, 1.5),
        Color32::from_rgba_unmultiplied(cr, cg, cb, 120),
    );
    let fold = Stroke::new((1.4 * s).clamp(1.1, 2.0), Color32::from_rgb(fr, fg, fb));
    let dash = (3.2 * s).max(2.5);
    let gap = (2.2 * s).max(1.8);

    match kind {
        PartKind::Original => {
            let r = Rect::from_min_max(pt(18.0, 14.0), pt(142.0, 42.0));
            painter.rect_stroke(r, 7.0 * s, cut, egui::StrokeKind::Middle);
            draw_dashed_line(painter, pt(20.0, 36.0), pt(140.0, 36.0), fold, dash, gap);
        }

        PartKind::ThumbNotch => {
            // Rounded top-left corner, semicircle notch in center, rounded top-right corner
            let mut pts = Vec::with_capacity(32);
            pts.push(pt(18.0, 40.0));
            pts.push(pt(18.0, 21.0));
            // Top-left corner arc (center 25,21, r=7, PI..1.5*PI)
            for i in 0..=6 {
                let a = std::f32::consts::PI + (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
                pts.push(pt(25.0 + a.cos() * 7.0, 21.0 + a.sin() * 7.0));
            }
            pts.push(pt(72.0, 14.0));
            // Semicircle notch dipping downward (center 80,14, r=8, PI..0 going downward +y)
            for i in 0..=10 {
                let a = std::f32::consts::PI * (1.0 - i as f32 / 10.0);
                pts.push(pt(80.0 + a.cos() * 8.0, 14.0 + a.sin() * 8.0));
            }
            pts.push(pt(135.0, 14.0));
            // Top-right corner arc (center 135,21, r=7, -PI/2..0)
            for i in 0..=6 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
                pts.push(pt(135.0 + a.cos() * 7.0, 21.0 + a.sin() * 7.0));
            }
            pts.push(pt(142.0, 40.0));
            painter.add(egui::Shape::line(pts, cut));
            draw_dashed_line(painter, pt(20.0, 38.0), pt(140.0, 38.0), fold, dash, gap);
        }

        PartKind::TabLock => {
            let mut pts = Vec::with_capacity(24);
            pts.push(pt(18.0, 42.0));
            pts.push(pt(18.0, 21.0));
            for i in 0..=6 {
                let a = std::f32::consts::PI + (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
                pts.push(pt(25.0 + a.cos() * 7.0, 21.0 + a.sin() * 7.0));
            }
            pts.push(pt(64.0, 14.0));
            pts.push(pt(64.0, 8.0));
            pts.push(pt(96.0, 8.0));
            pts.push(pt(96.0, 14.0));
            pts.push(pt(135.0, 14.0));
            for i in 0..=6 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
                pts.push(pt(135.0 + a.cos() * 7.0, 21.0 + a.sin() * 7.0));
            }
            pts.push(pt(142.0, 42.0));
            painter.add(egui::Shape::line(pts, cut));
            draw_dashed_line(painter, pt(64.0, 14.0), pt(96.0, 14.0), fold, dash, gap);
            draw_dashed_line(painter, pt(20.0, 40.0), pt(140.0, 40.0), fold, dash, gap);
        }

        PartKind::Handle => {
            let outer = Rect::from_min_max(pt(18.0, 14.0), pt(142.0, 44.0));
            painter.rect_stroke(outer, 7.0 * s, cut, egui::StrokeKind::Middle);
            let slot = Rect::from_min_max(pt(56.0, 22.0), pt(104.0, 33.0));
            painter.rect_stroke(slot, 5.5 * s, cut_thin, egui::StrokeKind::Middle);
            draw_dashed_line(painter, pt(20.0, 39.0), pt(140.0, 39.0), fold, dash, gap);
        }

        PartKind::TearStrip => {
            let outer = Rect::from_min_max(pt(18.0, 14.0), pt(142.0, 42.0));
            painter.rect_stroke(outer, 4.0 * s, cut_thin, egui::StrokeKind::Middle);
            draw_dashed_line(
                painter,
                pt(24.0, 23.0),
                pt(136.0, 23.0),
                cut_thin,
                4.0 * s,
                2.2 * s,
            );
            draw_dashed_line(
                painter,
                pt(24.0, 33.0),
                pt(136.0, 33.0),
                fold,
                4.0 * s,
                2.2 * s,
            );
        }

        PartKind::SideLocks => {
            // Left macho
            painter.add(egui::Shape::line(
                vec![
                    pt(22.0, 10.0),
                    pt(22.0, 19.0),
                    pt(16.0, 19.0),
                    pt(16.0, 36.0),
                    pt(22.0, 36.0),
                    pt(22.0, 45.0),
                ],
                cut,
            ));
            draw_dashed_line(painter, pt(34.0, 10.0), pt(34.0, 45.0), fold, dash, gap);
            // Left hembra
            let slot_l = Rect::from_min_max(pt(44.0, 19.0), pt(50.0, 36.0));
            painter.rect_stroke(slot_l, 3.0 * s, cut_thin, egui::StrokeKind::Middle);
            draw_dashed_line(painter, pt(44.0, 10.0), pt(44.0, 19.0), fold, dash, gap);
            draw_dashed_line(painter, pt(44.0, 36.0), pt(44.0, 45.0), fold, dash, gap);
            // Right hembra
            let slot_r = Rect::from_min_max(pt(110.0, 19.0), pt(116.0, 36.0));
            painter.rect_stroke(slot_r, 3.0 * s, cut_thin, egui::StrokeKind::Middle);
            draw_dashed_line(painter, pt(116.0, 10.0), pt(116.0, 19.0), fold, dash, gap);
            draw_dashed_line(painter, pt(116.0, 36.0), pt(116.0, 45.0), fold, dash, gap);
            // Right macho
            draw_dashed_line(painter, pt(126.0, 10.0), pt(126.0, 45.0), fold, dash, gap);
            painter.add(egui::Shape::line(
                vec![
                    pt(138.0, 10.0),
                    pt(138.0, 19.0),
                    pt(144.0, 19.0),
                    pt(144.0, 36.0),
                    pt(138.0, 36.0),
                    pt(138.0, 45.0),
                ],
                cut,
            ));
        }

        PartKind::NarrowFlaps | PartKind::Setbacks => {
            for (x, w) in [(12.0, 26.0), (38.0, 42.0), (80.0, 26.0), (106.0, 42.0)] {
                let small = w < 30.0;
                let inset = if kind == PartKind::NarrowFlaps && small { 6.0 } else { 1.5 };
                let dy = if kind == PartKind::Setbacks && !small { 5.0 } else { 0.0 };
                for (y, sign) in [(19.0 - dy, -1.0), (36.0 + dy, 1.0)] {
                    let tip = 27.5 + sign * 24.0;
                    painter.add(egui::Shape::line(vec![pt(x,y), pt(x+inset,y+sign*3.0),
                        pt(x+inset,tip), pt(x+w-inset,tip), pt(x+w-inset,y+sign*3.0), pt(x+w,y)], cut_thin));
                    draw_dashed_line(painter, pt(x,y), pt(x+w,y), fold, dash, gap);
                }
                painter.line_segment([pt(x,19.0), pt(x,36.0)], if x == 12.0 { cut } else { fold });
            }
            painter.line_segment([pt(148.0,14.0), pt(148.0,41.0)], cut);
        }
        PartKind::DoubleFlaps => {
            for (x, w) in [(16.0, 29.0), (48.0, 31.0), (82.0, 29.0), (114.0, 31.0)] {
                let r = Rect::from_min_max(pt(x, 7.0), pt(x + w, 42.0));
                painter.rect_stroke(r, 0.0, cut_thin, egui::StrokeKind::Middle);
            }
            draw_dashed_line(painter, pt(16.0, 24.0), pt(145.0, 24.0), cut_faint, 2.5 * s, 3.0 * s);
            draw_dashed_line(painter, pt(16.0, 42.0), pt(145.0, 42.0), fold, dash, gap);
        }

        PartKind::Windows => {
            // Dashed red frame + blue inner rounded window + diagonal reflection lines
            let x0 = 18.0;
            let y0 = 10.0;
            let x1 = 142.0;
            let y1 = 45.0;
            draw_dashed_line(painter, pt(x0, y0), pt(x1, y0), fold, dash, gap);
            draw_dashed_line(painter, pt(x1, y0), pt(x1, y1), fold, dash, gap);
            draw_dashed_line(painter, pt(x1, y1), pt(x0, y1), fold, dash, gap);
            draw_dashed_line(painter, pt(x0, y1), pt(x0, y0), fold, dash, gap);
            let win = Rect::from_min_max(pt(38.0, 16.0), pt(122.0, 39.0));
            painter.rect_stroke(win, 4.0 * s, cut, egui::StrokeKind::Middle);
            painter.line_segment([pt(48.0, 33.0), pt(60.0, 21.0)], cut_faint);
            painter.line_segment([pt(57.0, 33.0), pt(66.0, 24.0)], cut_faint);
        }

        PartKind::Chamfer => {
            painter.add(egui::Shape::line(
                vec![
                    pt(18.0, 42.0),
                    pt(18.0, 22.0),
                    pt(30.0, 12.0),
                    pt(130.0, 12.0),
                    pt(142.0, 22.0),
                    pt(142.0, 42.0),
                ],
                cut,
            ));
            draw_dashed_line(painter, pt(18.0, 22.0), pt(18.0, 12.0), cut_faint, 2.0 * s, 2.0 * s);
            draw_dashed_line(painter, pt(18.0, 12.0), pt(30.0, 12.0), cut_faint, 2.0 * s, 2.0 * s);
            draw_dashed_line(painter, pt(130.0, 12.0), pt(142.0, 12.0), cut_faint, 2.0 * s, 2.0 * s);
            draw_dashed_line(painter, pt(142.0, 12.0), pt(142.0, 22.0), cut_faint, 2.0 * s, 2.0 * s);
            draw_dashed_line(painter, pt(20.0, 42.0), pt(140.0, 42.0), fold, dash, gap);
        }
    }
}
