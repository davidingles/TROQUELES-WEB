use std::collections::{HashMap, HashSet};

use rstar::{PointDistance, RTree, RTreeObject, AABB};

use crate::geometry::{detect_circles, dist_point_to_segment, line_line_intersection, segment_intersects_box};
use crate::model::{Document, Guide, Vec2};

#[derive(Debug, Clone, Copy)]
pub struct IndexedSegment {
    pub id: u64,
    pub index: usize,
    pub p1: Vec2,
    pub p2: Vec2,
}

impl RTreeObject for IndexedSegment {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        let min_x = self.p1.x.min(self.p2.x);
        let min_y = self.p1.y.min(self.p2.y);
        let max_x = self.p1.x.max(self.p2.x);
        let max_y = self.p1.y.max(self.p2.y);
        AABB::from_corners([min_x, min_y], [max_x, max_y])
    }
}

impl PointDistance for IndexedSegment {
    fn distance_2(&self, point: &[f64; 2]) -> f64 {
        let d = dist_point_to_segment(Vec2::new(point[0], point[1]), self.p1, self.p2);
        d * d
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapKind {
    Endpoint,
    Midpoint,
    Intersection,
    Center,
    Edge,
    Guide,
    SmartGuide,
}

#[derive(Debug, Clone, Copy)]
pub struct SnapResult {
    pub point: Vec2,
    pub kind: Option<SnapKind>,
}

/// Active Adobe Illustrator-style Smart Guides for the current cursor position.
#[derive(Debug, Clone, Copy, Default)]
pub struct SmartGuidesResult {
    /// Virtual circle center hovered/snapped: `(center_mm, radius_mm)`.
    pub circle_center: Option<(Vec2, f64)>,
    /// Vertical smart guide (aligned X): `(x_mm, anchor_point)`.
    pub v_guide: Option<(f64, Vec2)>,
    /// Horizontal smart guide (aligned Y): `(y_mm, anchor_point)`.
    pub h_guide: Option<(f64, Vec2)>,
}

impl SmartGuidesResult {
    #[inline]
    pub fn is_active(&self) -> bool {
        self.circle_center.is_some() || self.v_guide.is_some() || self.h_guide.is_some()
    }
}

pub struct SpatialIndex {
    revision: u64,
    hidden: HashSet<u64>,
    visible_vectors: Option<Box<Document>>,
    tree: RTree<IndexedSegment>,
    pub cut_mm: f64,
    pub fold_mm: f64,
    pub circles: Vec<crate::geometry::DetectedCircle>,
    pub circle_seg_ids: HashSet<u64>,
    smart_anchors: Vec<Vec2>,
}

impl Default for SpatialIndex {
    fn default() -> Self {
        Self {
            revision: 0,
            hidden: HashSet::new(),
            visible_vectors: None,
            tree: RTree::new(),
            cut_mm: 0.0,
            fold_mm: 0.0,
            circles: Vec::new(),
            circle_seg_ids: HashSet::new(),
            smart_anchors: Vec::new(),
        }
    }
}

impl SpatialIndex {
    pub fn set_hidden(&mut self, hidden: HashSet<u64>) {
        if self.hidden == hidden {
            return;
        }
        self.hidden = hidden;
        self.revision = 0;
        self.visible_vectors = None;
    }

    pub fn is_hidden(&self, id: u64) -> bool {
        self.hidden.contains(&id)
    }

    pub fn ensure_fresh(&mut self, doc: &Document) {
        if self.revision == doc.revision {
            return;
        }
        self.visible_vectors = (!self.hidden.is_empty()).then(|| {
            let mut visible = Box::<Document>::default();
            visible.revision = doc.revision;
            visible.segments = doc.segments.iter()
                .filter(|s| !self.is_hidden(s.id)).cloned().collect();
            visible.bezier_paths = doc.bezier_paths.iter()
                .filter(|p| !self.is_hidden(p.id)).cloned().collect();
            visible.guides = doc.guides.iter()
                .filter(|g| !self.is_hidden(g.id)).cloned().collect();
            visible
        });
        let doc = self.visible_vectors.as_deref().unwrap_or(doc);
        let entries: Vec<IndexedSegment> = doc
            .segments
            .iter()
            .enumerate()
            .map(|(index, s)| IndexedSegment {
                id: s.id,
                index,
                p1: s.p1,
                p2: s.p2,
            })
            .collect();
        self.tree = RTree::bulk_load(entries);
        self.cut_mm = doc.total_cut_length_mm();
        self.fold_mm = doc.total_fold_length_mm();

        // Rebuild cached virtual circle centers & Illustrator-style smart guide anchors
        self.circles = detect_circles(doc);
        self.circle_seg_ids.clear();
        for c in &self.circles {
            self.circle_seg_ids.extend(&c.seg_ids);
        }

        let mut raw_anchors: Vec<Vec2> = Vec::new();
        // 1. Circle centers + 4 cardinal quadrant points (top, bottom, left, right)
        for circle in &self.circles {
            let (center, r) = (circle.center, circle.radius);
            raw_anchors.push(center);
            raw_anchors.push(Vec2::new(center.x - r, center.y));
            raw_anchors.push(Vec2::new(center.x + r, center.y));
            raw_anchors.push(Vec2::new(center.x, center.y - r));
            raw_anchors.push(Vec2::new(center.x, center.y + r));
        }
        // 2. Non-circle segment endpoints + group bounding-box centers
        let mut group_bounds: HashMap<u64, (f64, f64, f64, f64)> = HashMap::new();
        for s in &doc.segments {
            if self.circle_seg_ids.contains(&s.id) {
                continue;
            }
            raw_anchors.push(s.p1);
            raw_anchors.push(s.p2);
            if let Some(gid) = s.group_id {
                let b = group_bounds
                    .entry(gid)
                    .or_insert((f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY));
                b.0 = b.0.min(s.p1.x).min(s.p2.x);
                b.1 = b.1.max(s.p1.x).max(s.p2.x);
                b.2 = b.2.min(s.p1.y).min(s.p2.y);
                b.3 = b.3.max(s.p1.y).max(s.p2.y);
            }
        }
        for (_, (min_x, max_x, min_y, max_y)) in group_bounds {
            if min_x.is_finite() {
                raw_anchors.push(Vec2::new(0.5 * (min_x + max_x), 0.5 * (min_y + max_y)));
            }
        }
        for bp in &doc.bezier_paths {
            for n in &bp.nodes {
                raw_anchors.push(n.anchor);
            }
        }

        // Deduplicate anchors on a 0.2 mm grid so smart-guide scanning stays ultra-fast
        let mut seen: HashSet<(i64, i64)> = HashSet::with_capacity(raw_anchors.len());
        self.smart_anchors.clear();
        for pt in raw_anchors {
            if !pt.x.is_finite() || !pt.y.is_finite() {
                continue;
            }
            let key = ((pt.x * 5.0).round() as i64, (pt.y * 5.0).round() as i64);
            if seen.insert(key) {
                self.smart_anchors.push(pt);
            }
        }

        self.revision = doc.revision;
    }

    /// O(log N) nearest segment lookup within `max_dist` (in world mm).
    pub fn nearest_segment(&mut self, doc: &Document, pt: Vec2, max_dist: f64) -> Option<u64> {
        self.nearest_segment_with_dist(doc, pt, max_dist).map(|(id, _)| id)
    }

    /// O(log N) nearest segment lookup returning `(id, distance_mm)`.
    pub fn nearest_matching(&self, pt: Vec2, allowed: impl Fn(u64)->bool) -> Option<(u64,f64)> {
        self.tree.nearest_neighbor_iter(&[pt.x,pt.y]).find(|s| allowed(s.id))
            .map(|s| (s.id, dist_point_to_segment(pt,s.p1,s.p2)))
    }

    pub fn nearest_segment_with_dist(&mut self, doc: &Document, pt: Vec2, max_dist: f64) -> Option<(u64, f64)> {
        self.ensure_fresh(doc);
        let nearest = self.tree.nearest_neighbor(&[pt.x, pt.y])?;
        let d = dist_point_to_segment(pt, nearest.p1, nearest.p2);
        if d <= max_dist {
            Some((nearest.id, d))
        } else {
            None
        }
    }

    /// Guide hit-test within `max_dist`.
    pub fn nearest_guide<'a>(&self, doc: &'a Document, pt: Vec2, max_dist: f64) -> Option<&'a Guide> {
        self.nearest_guide_with_dist(doc, pt, max_dist).map(|(g, _)| g)
    }

    /// Guide hit-test returning `(guide, distance_mm)`.
    pub fn nearest_guide_with_dist<'a>(&self, doc: &'a Document, pt: Vec2, max_dist: f64) -> Option<(&'a Guide, f64)> {
        let mut best_d = max_dist;
        let mut best = None;
        for g in doc.guides.iter().filter(|g| !self.is_hidden(g.id)) {
            let (p0, v) = g.line_def();
            let d = (pt.sub(p0).cross(v)).abs();
            if d < best_d {
                best_d = d;
                best = Some(g);
            }
        }
        best.map(|g| (g, best_d))
    }

    /// Returns all guide IDs whose infinite line crosses the AABB `[min, max]`.
    pub fn guides_in_box(&self, doc: &Document, min: Vec2, max: Vec2) -> Vec<u64> {
        let corners = [
            Vec2::new(min.x, min.y),
            Vec2::new(max.x, min.y),
            Vec2::new(max.x, max.y),
            Vec2::new(min.x, max.y),
        ];
        let mut out = Vec::new();
        for g in doc.guides.iter().filter(|g| !self.is_hidden(g.id)) {
            let (p0, v) = g.line_def();
            let mut has_pos = false;
            let mut has_neg = false;
            for c in corners {
                let s = c.sub(p0).cross(v);
                if s >= -1e-6 {
                    has_pos = true;
                }
                if s <= 1e-6 {
                    has_neg = true;
                }
            }
            if has_pos && has_neg {
                out.push(g.id);
            }
        }
        out
    }

    /// O(log N + K) box-crossing selection using the R-Tree.
    pub fn segments_in_box(&mut self, doc: &Document, min: Vec2, max: Vec2) -> Vec<u64> {
        self.ensure_fresh(doc);
        let env = AABB::from_corners([min.x, min.y], [max.x, max.y]);
        self.tree
            .locate_in_envelope_intersecting(&env)
            .filter(|item| segment_intersects_box(item.p1, item.p2, min, max))
            .map(|item| item.id)
            .collect()
    }

    /// O(log N) magnetic snap: Endpoints > Midpoints > Guide Intersections > Edges > Guides.
    pub fn snap(&mut self, doc: &Document, pt: Vec2, tol: f64) -> SnapResult {
        self.ensure_fresh(doc);
        let doc = self.visible_vectors.as_deref().unwrap_or(doc);
        let search_env = AABB::from_corners([pt.x - tol, pt.y - tol], [pt.x + tol, pt.y + tol]);
        let candidates: Vec<&IndexedSegment> = self
            .tree
            .locate_in_envelope_intersecting(&search_env)
            .collect();

        // 1. Endpoints (highest priority)
        let mut best_d = tol;
        let mut best_pt = pt;
        let mut best_kind: Option<SnapKind> = None;

        for seg in &candidates {
            for ep in [seg.p1, seg.p2] {
                let d = pt.dist(ep);
                if d < best_d {
                    best_d = d;
                    best_pt = ep;
                    best_kind = Some(SnapKind::Endpoint);
                }
            }
        }
        for bp in &doc.bezier_paths {
            for n in &bp.nodes {
                let d = pt.dist(n.anchor);
                if d < best_d {
                    best_d = d;
                    best_pt = n.anchor;
                    best_kind = Some(SnapKind::Endpoint);
                }
            }
        }
        if best_kind.is_some() {
            return SnapResult {
                point: best_pt,
                kind: best_kind,
            };
        }

        // 2. Segment-segment, segment-guide, and guide-guide intersections
        {
            let mut int_best = tol;
            // Segment-segment intersections among nearby candidates
            for i in 0..candidates.len() {
                let a = candidates[i];
                let a_min_x = a.p1.x.min(a.p2.x) - 1e-5;
                let a_max_x = a.p1.x.max(a.p2.x) + 1e-5;
                let a_min_y = a.p1.y.min(a.p2.y) - 1e-5;
                let a_max_y = a.p1.y.max(a.p2.y) + 1e-5;
                let va = a.p2.sub(a.p1);
                for j in (i + 1)..candidates.len() {
                    let b = candidates[j];
                    let b_min_x = b.p1.x.min(b.p2.x);
                    let b_max_x = b.p1.x.max(b.p2.x);
                    let b_min_y = b.p1.y.min(b.p2.y);
                    let b_max_y = b.p1.y.max(b.p2.y);
                    if a_max_x < b_min_x || b_max_x < a_min_x || a_max_y < b_min_y || b_max_y < a_min_y {
                        continue;
                    }
                    let vb = b.p2.sub(b.p1);
                    if let Some((t, u, ip)) = line_line_intersection(a.p1, va, b.p1, vb) {
                        if (-1e-6..=1.0 + 1e-6).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u) {
                            let d = pt.dist(ip);
                            if d < int_best {
                                int_best = d;
                                best_pt = ip;
                                best_kind = Some(SnapKind::Intersection);
                            }
                        }
                    }
                }
            }
            // Segment-guide intersections
            for a in &candidates {
                let va = a.p2.sub(a.p1);
                for g in &doc.guides {
                    let (gp, gv) = g.line_def();
                    if let Some((t, _, ip)) = line_line_intersection(a.p1, va, gp, gv) {
                        if (-1e-6..=1.0 + 1e-6).contains(&t) {
                            let d = pt.dist(ip);
                            if d < int_best {
                                int_best = d;
                                best_pt = ip;
                                best_kind = Some(SnapKind::Intersection);
                            }
                        }
                    }
                }
            }
            // Guide-guide intersections
            if doc.guides.len() >= 2 {
                for i in 0..doc.guides.len() {
                    let (p1, v1) = doc.guides[i].line_def();
                    for j in (i + 1)..doc.guides.len() {
                        let (p2, v2) = doc.guides[j].line_def();
                        if let Some((_, _, ip)) = line_line_intersection(p1, v1, p2, v2) {
                            let d = pt.dist(ip);
                            if d < int_best {
                                int_best = d;
                                best_pt = ip;
                                best_kind = Some(SnapKind::Intersection);
                            }
                        }
                    }
                }
            }
            if best_kind.is_some() {
                return SnapResult {
                    point: best_pt,
                    kind: best_kind,
                };
            }
        }

        // 2.5. Virtual circle centers (Illustrator Smart Guides: hover center of any circle)
        {
            let mut center_best = tol * 1.15;
            for circle in &self.circles {
                let center = circle.center;
                let d = pt.dist(center);
                if d < center_best {
                    center_best = d;
                    best_pt = center;
                    best_kind = Some(SnapKind::Center);
                }
            }
            if best_kind.is_some() {
                return SnapResult {
                    point: best_pt,
                    kind: best_kind,
                };
            }
        }

        // 3. Midpoints
        let mut mid_best = tol * 0.85;
        for seg in &candidates {
            let mid = seg.p1.mid(seg.p2);
            let d = pt.dist(mid);
            if d < mid_best {
                mid_best = d;
                best_pt = mid;
                best_kind = Some(SnapKind::Midpoint);
            }
        }
        if best_kind.is_some() {
            return SnapResult {
                point: best_pt,
                kind: best_kind,
            };
        }

        // 4. Perpendicular projection on segment edges
        let mut edge_best = tol;
        for seg in &candidates {
            let v = seg.p2.sub(seg.p1);
            let l2 = v.len_sq();
            if l2 < 1e-8 {
                continue;
            }
            let t = pt.sub(seg.p1).dot(v) / l2;
            if (0.02..=0.98).contains(&t) {
                let proj = seg.p1.add(v.scale(t));
                let d = pt.dist(proj);
                if d < edge_best {
                    edge_best = d;
                    best_pt = proj;
                    best_kind = Some(SnapKind::Edge);
                }
            }
        }
        if best_kind.is_some() {
            return SnapResult {
                point: best_pt,
                kind: best_kind,
            };
        }

        // 5. Infinite guides
        let mut guide_best = tol;
        for g in &doc.guides {
            let (p0, v) = g.line_def();
            let rel = pt.sub(p0);
            let d = rel.cross(v).abs();
            if d < guide_best {
                guide_best = d;
                let t = rel.dot(v);
                best_pt = p0.add(v.scale(t));
                best_kind = Some(SnapKind::Guide);
            }
        }

        SnapResult {
            point: best_pt,
            kind: best_kind,
        }
    }

    /// Evaluates Adobe Illustrator-style Smart Guides for `pt`:
    /// - Detects virtual circle centers (`circle_center`).
    /// - Detects vertical (X) and horizontal (Y) alignment with other figures/anchors in the document.
    /// - If `base_snap.kind` is `None`, snaps `x` and/or `y` to the triggered smart guide axis.
    pub fn eval_smart_guides(
        &mut self,
        doc: &Document,
        mut snap: SnapResult,
        tol: f64,
    ) -> (SnapResult, SmartGuidesResult) {
        self.ensure_fresh(doc);
        let mut sg = SmartGuidesResult::default();
        let pt = snap.point;

        // 1. Check virtual circle center highlight
        let mut best_cd = tol * 1.25;
        for circle in &self.circles {
            let (center, r) = (circle.center, circle.radius);
            let d = pt.dist(center);
            if d < best_cd {
                best_cd = d;
                sg.circle_center = Some((center, r));
            }
        }

        // 2. Check X and Y axis alignment with other elements in the document
        let align_tol = (tol * 0.85).max(0.20);
        let min_sep = (tol * 0.85).max(0.5);
        let mut best_dx = align_tol;
        let mut best_dy = align_tol;
        let mut best_vx_dist = f64::INFINITY;
        let mut best_hy_dist = f64::INFINITY;

        for &anchor in &self.smart_anchors {
            let sep = pt.dist(anchor);
            if sep < min_sep {
                continue;
            }
            let dx = (pt.x - anchor.x).abs();
            if dx < best_dx || ((dx - best_dx).abs() < 1e-4 && sep < best_vx_dist) {
                if dx < best_dx - 1e-4 || sep < best_vx_dist {
                    best_dx = dx;
                    best_vx_dist = sep;
                    sg.v_guide = Some((anchor.x, anchor));
                }
            }
            let dy = (pt.y - anchor.y).abs();
            if dy < best_dy || ((dy - best_dy).abs() < 1e-4 && sep < best_hy_dist) {
                if dy < best_dy - 1e-4 || sep < best_hy_dist {
                    best_dy = dy;
                    best_hy_dist = sep;
                    sg.h_guide = Some((anchor.y, anchor));
                }
            }
        }

        // 3. Magnetic Illustrator-style snapping to triggered Smart Guides:
        //    - Free cursor (`None`): snaps to virtual circle center, or to X/Y smart guide lines (and their intersection).
        //    - Sliding along a segment (`OnSegment`): also snaps to an intersecting perpendicular smart guide!
        if snap.kind.is_none() {
            if let Some((center, _)) = sg.circle_center {
                if pt.dist(center) <= tol * 1.1 {
                    snap.point = center;
                    snap.kind = Some(SnapKind::Center);
                    return (snap, sg);
                }
            }
            let mut snapped = false;
            if let Some((gx, _)) = sg.v_guide {
                snap.point.x = gx;
                snapped = true;
            }
            if let Some((gy, _)) = sg.h_guide {
                snap.point.y = gy;
                snapped = true;
            }
            if snapped {
                snap.kind = Some(SnapKind::SmartGuide);
            }
        } else if matches!(snap.kind, Some(SnapKind::Edge | SnapKind::Guide)) {
            if let Some((gx, _)) = sg.v_guide {
                if (snap.point.x - gx).abs() <= align_tol {
                    snap.point.x = gx;
                    snap.kind = Some(SnapKind::SmartGuide);
                }
            }
            if let Some((gy, _)) = sg.h_guide {
                if (snap.point.y - gy).abs() <= align_tol {
                    snap.point.y = gy;
                    snap.kind = Some(SnapKind::SmartGuide);
                }
            }
        }

        (snap, sg)
    }

    /// Finds the exact nearest discrete point to `pt` across the entire document:
    /// segment endpoints, Bezier anchors, segment-segment intersections,
    /// segment-guide intersections, and guide-guide intersections.
    pub fn nearest_reference_point(&mut self, doc: &Document, pt: Vec2) -> Option<(Vec2, SnapKind)> {
        self.nearest_reference_point_excluding(doc, pt, None, None)
    }

    /// Finds the exact nearest discrete point to `pt` across the document, optionally
    /// excluding a segment by ID (e.g. the segment currently being edited) and/or a
    /// forbidden coordinate (e.g. the fixed opposite vertex of that segment).
    pub fn nearest_reference_point_excluding(
        &mut self,
        doc: &Document,
        pt: Vec2,
        exclude_seg_id: Option<u64>,
        exclude_pt: Option<Vec2>,
    ) -> Option<(Vec2, SnapKind)> {
        self.ensure_fresh(doc);
        let doc = self.visible_vectors.as_deref().unwrap_or(doc);
        let mut best_d = f64::INFINITY;
        let mut best_pt = pt;
        let mut best_kind: Option<SnapKind> = None;
        let is_excluded_pt = |p: Vec2| exclude_pt.is_some_and(|ep| p.dist(ep) < 1e-3);

        // 1. All segment endpoints
        for seg in &doc.segments {
            if Some(seg.id) == exclude_seg_id {
                continue;
            }
            for ep in [seg.p1, seg.p2] {
                if is_excluded_pt(ep) {
                    continue;
                }
                let d = pt.dist(ep);
                if d < best_d {
                    best_d = d;
                    best_pt = ep;
                    best_kind = Some(SnapKind::Endpoint);
                }
            }
        }

        // 2. All Bezier anchors
        for bp in &doc.bezier_paths {
            for n in &bp.nodes {
                if is_excluded_pt(n.anchor) {
                    continue;
                }
                let d = pt.dist(n.anchor);
                if d < best_d {
                    best_d = d;
                    best_pt = n.anchor;
                    best_kind = Some(SnapKind::Endpoint);
                }
            }
        }

        // 3. Guide-guide intersections
        if doc.guides.len() >= 2 {
            for i in 0..doc.guides.len() {
                let (p1, v1) = doc.guides[i].line_def();
                for j in (i + 1)..doc.guides.len() {
                    let (p2, v2) = doc.guides[j].line_def();
                    if let Some((_, _, ip)) = line_line_intersection(p1, v1, p2, v2) {
                        if is_excluded_pt(ip) {
                            continue;
                        }
                        let d = pt.dist(ip);
                        if d < best_d {
                            best_d = d;
                            best_pt = ip;
                            best_kind = Some(SnapKind::Intersection);
                        }
                    }
                }
            }
        }

        // 4. Segment-guide intersections
        if !doc.guides.is_empty() {
            for seg in &doc.segments {
                if Some(seg.id) == exclude_seg_id {
                    continue;
                }
                let va = seg.p2.sub(seg.p1);
                for g in &doc.guides {
                    let (gp, gv) = g.line_def();
                    if let Some((t, _, ip)) = line_line_intersection(seg.p1, va, gp, gv) {
                        if (-1e-6..=1.0 + 1e-6).contains(&t) {
                            if is_excluded_pt(ip) {
                                continue;
                            }
                            let d = pt.dist(ip);
                            if d < best_d {
                                best_d = d;
                                best_pt = ip;
                                best_kind = Some(SnapKind::Intersection);
                            }
                        }
                    }
                }
            }
        }

        // 5. Segment-segment intersections: any intersection strictly closer than `best_d`
        // must lie inside the AABB [pt - best_d, pt + best_d], so both segments must intersect it.
        let candidates: Vec<&IndexedSegment> = if best_d.is_finite() {
            let env = AABB::from_corners([pt.x - best_d, pt.y - best_d], [pt.x + best_d, pt.y + best_d]);
            self.tree.locate_in_envelope_intersecting(&env).collect()
        } else {
            self.tree.iter().collect()
        };

        for i in 0..candidates.len() {
            let a = candidates[i];
            if Some(a.id) == exclude_seg_id {
                continue;
            }
            let a_min_x = a.p1.x.min(a.p2.x) - 1e-5;
            let a_max_x = a.p1.x.max(a.p2.x) + 1e-5;
            let a_min_y = a.p1.y.min(a.p2.y) - 1e-5;
            let a_max_y = a.p1.y.max(a.p2.y) + 1e-5;
            let va = a.p2.sub(a.p1);
            for j in (i + 1)..candidates.len() {
                let b = candidates[j];
                if Some(b.id) == exclude_seg_id {
                    continue;
                }
                let b_min_x = b.p1.x.min(b.p2.x);
                let b_max_x = b.p1.x.max(b.p2.x);
                let b_min_y = b.p1.y.min(b.p2.y);
                let b_max_y = b.p1.y.max(b.p2.y);
                if a_max_x < b_min_x || b_max_x < a_min_x || a_max_y < b_min_y || b_max_y < a_min_y {
                    continue;
                }
                let vb = b.p2.sub(b.p1);
                if let Some((t, u, ip)) = line_line_intersection(a.p1, va, b.p1, vb) {
                    if (-1e-6..=1.0 + 1e-6).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u) {
                        if is_excluded_pt(ip) {
                            continue;
                        }
                        let d = pt.dist(ip);
                        if d < best_d {
                            best_d = d;
                            best_pt = ip;
                            best_kind = Some(SnapKind::Intersection);
                        }
                    }
                }
            }
        }

        best_kind.map(|k| (best_pt, k))
    }

    /// Snaps a point constrained strictly to the trajectory ray `fixed_pt + t * dir` (`t >= 0.1`),
    /// used when stretching or shortening a segment along its own trajectory (`Scale` S×2).
    /// - When `ctrl` is true: returns the exact raw projection onto the trajectory with zero snapping
    ///   and no smart guides.
    /// - When `ctrl` is false: snaps to direct trajectory intersections with other segments/guides,
    ///   collinear vertices, Illustrator-style H/V Smart Guides intersecting the trajectory, or
    ///   hovered vertices/lines aligned onto the trajectory.
    pub fn snap_along_trajectory(
        &mut self,
        doc: &Document,
        seg_id: u64,
        fixed_pt: Vec2,
        dir: Vec2,
        raw: Vec2,
        tol: f64,
        ctrl: bool,
    ) -> (Vec2, SnapResult, SmartGuidesResult) {
        let t_raw = raw.sub(fixed_pt).dot(dir).max(0.1);
        let proj_raw = fixed_pt.add(dir.scale(t_raw));
        if ctrl {
            return (
                proj_raw,
                SnapResult {
                    point: proj_raw,
                    kind: None,
                },
                SmartGuidesResult::default(),
            );
        }

        self.ensure_fresh(doc);
        let doc = self.visible_vectors.as_deref().unwrap_or(doc);

        // Collect all external reference anchors (other segment endpoints, Bezier anchors, circle centers/quadrants).
        let mut anchors: Vec<Vec2> = Vec::with_capacity(doc.segments.len() * 2 + doc.bezier_paths.len() * 2);
        for s in &doc.segments {
            if s.id == seg_id {
                continue;
            }
            if s.p1.dist(fixed_pt) >= 1e-3 {
                anchors.push(s.p1);
            }
            if s.p2.dist(fixed_pt) >= 1e-3 {
                anchors.push(s.p2);
            }
        }
        for bp in &doc.bezier_paths {
            for n in &bp.nodes {
                if n.anchor.dist(fixed_pt) >= 1e-3 {
                    anchors.push(n.anchor);
                }
            }
        }
        for c in &self.circles {
            for pt in [
                c.center,
                Vec2::new(c.center.x - c.radius, c.center.y),
                Vec2::new(c.center.x + c.radius, c.center.y),
                Vec2::new(c.center.x, c.center.y - c.radius),
                Vec2::new(c.center.x, c.center.y + c.radius),
            ] {
                if pt.dist(fixed_pt) >= 1e-3 {
                    anchors.push(pt);
                }
            }
        }

        // Check if cursor `raw` is hovering directly on an external anchor (vertex).
        let mut hovered_anchor: Option<(f64, Vec2)> = None;
        for &a in &anchors {
            let d = raw.dist(a);
            if d <= tol * 1.25 && hovered_anchor.map_or(true, |(bd, _)| d < bd) {
                hovered_anchor = Some((d, a));
            }
        }
        let hovered_anchor_pt = hovered_anchor.map(|(_, a)| a);

        // 1. Direct hits along the trajectory ray (collinear vertices, segment crossings, guide crossings).
        let mut best_direct: Option<(f64, Vec2, SnapKind)> = None;
        for &a in &anchors {
            let perp = a.sub(fixed_pt).cross(dir).abs();
            if perp <= 0.25 {
                let t = a.sub(fixed_pt).dot(dir);
                if t >= 0.1 {
                    let dt = (t - t_raw).abs();
                    if dt <= tol * 1.25 {
                        let pt = fixed_pt.add(dir.scale(t));
                        if best_direct.map_or(true, |(bd, _, _)| dt < bd - 1e-4) {
                            best_direct = Some((dt, pt, SnapKind::Endpoint));
                        }
                    }
                }
            }
        }
        for s in &doc.segments {
            if s.id == seg_id {
                continue;
            }
            let sv = s.p2.sub(s.p1);
            if let Some((t, u, ip)) = line_line_intersection(fixed_pt, dir, s.p1, sv) {
                if t >= 0.1 && (-1e-6..=1.0 + 1e-6).contains(&u) {
                    let dt = (t - t_raw).abs();
                    if dt <= tol * 1.25 {
                        let kind = if u <= 1e-4 || u >= 1.0 - 1e-4 {
                            SnapKind::Endpoint
                        } else {
                            SnapKind::Intersection
                        };
                        let better = match best_direct {
                            None => true,
                            Some((bd, _, bkind)) => {
                                dt < bd - 1e-4
                                    || ((dt - bd).abs() <= 1e-4
                                        && kind == SnapKind::Endpoint
                                        && bkind != SnapKind::Endpoint)
                            }
                        };
                        if better {
                            best_direct = Some((dt, ip, kind));
                        }
                    }
                }
            }
        }
        for g in &doc.guides {
            let (gp, gv) = g.line_def();
            if let Some((t, _, ip)) = line_line_intersection(fixed_pt, dir, gp, gv) {
                if t >= 0.1 {
                    let dt = (t - t_raw).abs();
                    if dt <= tol * 1.25 && best_direct.map_or(true, |(bd, _, _)| dt < bd - 1e-4) {
                        best_direct = Some((dt, ip, SnapKind::Intersection));
                    }
                }
            }
        }

        // 2. Smart Guides (horizontal Y and vertical X alignment from external anchors intersecting the trajectory).
        let align_tol = tol.max(0.25);
        // (is_hovered, axis_err, dt, anchor_sep, t_val, ip, anchor)
        let mut best_h: Option<(bool, f64, f64, f64, f64, Vec2, Vec2)> = None;
        let mut best_v: Option<(bool, f64, f64, f64, f64, Vec2, Vec2)> = None;

        for &a in &anchors {
            let is_hov = hovered_anchor_pt.is_some_and(|ha| ha.dist(a) < 1e-4);

            if dir.y.abs() > 1e-5 {
                let t_h = (a.y - fixed_pt.y) / dir.y;
                if t_h >= 0.1 {
                    let dy = (proj_raw.y - a.y).abs();
                    let dt = (t_h - t_raw).abs();
                    if is_hov || (dy <= align_tol && dt <= tol * 1.5) {
                        let ip = fixed_pt.add(dir.scale(t_h));
                        let sep = a.dist(ip);
                        let better = match best_h {
                            None => true,
                            Some((bhov, bdy, _, bsep, _, _, _)) => {
                                (is_hov && !bhov)
                                    || (is_hov == bhov
                                        && (dy < bdy - 1e-4 || ((dy - bdy).abs() <= 1e-4 && sep < bsep)))
                            }
                        };
                        if better {
                            best_h = Some((is_hov, dy, dt, sep, t_h, ip, a));
                        }
                    }
                }
            }

            if dir.x.abs() > 1e-5 {
                let t_v = (a.x - fixed_pt.x) / dir.x;
                if t_v >= 0.1 {
                    let dx = (proj_raw.x - a.x).abs();
                    let dt = (t_v - t_raw).abs();
                    if is_hov || (dx <= align_tol && dt <= tol * 1.5) {
                        let ip = fixed_pt.add(dir.scale(t_v));
                        let sep = a.dist(ip);
                        let better = match best_v {
                            None => true,
                            Some((bhov, bdx, _, bsep, _, _, _)) => {
                                (is_hov && !bhov)
                                    || (is_hov == bhov
                                        && (dx < bdx - 1e-4 || ((dx - bdx).abs() <= 1e-4 && sep < bsep)))
                            }
                        };
                        if better {
                            best_v = Some((is_hov, dx, dt, sep, t_v, ip, a));
                        }
                    }
                }
            }
        }

        // Helper to attach any visible H/V smart guides that align with a chosen trajectory point.
        let attach_guides_for_pt = |pt: Vec2, anchors: &[Vec2]| -> SmartGuidesResult {
            let mut sg = SmartGuidesResult::default();
            let mut best_h_sep = f64::INFINITY;
            let mut best_v_sep = f64::INFINITY;
            for &a in anchors {
                let sep = a.dist(pt);
                if sep < 0.5 {
                    continue;
                }
                if dir.y.abs() > 1e-5 && (a.y - pt.y).abs() <= 1e-3 && sep < best_h_sep {
                    best_h_sep = sep;
                    sg.h_guide = Some((a.y, a));
                }
                if dir.x.abs() > 1e-5 && (a.x - pt.x).abs() <= 1e-3 && sep < best_v_sep {
                    best_v_sep = sep;
                    sg.v_guide = Some((a.x, a));
                }
            }
            sg
        };

        // Winner selection:
        // 1) If cursor is directly hovering an external vertex (off-trajectory), honor its smart guide alignment first
        //    unless there is a direct on-trajectory hit even closer to the cursor.
        if let Some((_, ip, kind)) = best_direct {
            let prefer_hov = hovered_anchor.is_some_and(|(hd, ha)| hd < raw.dist(ip) && ha.dist(ip) > 1e-2);
            if !prefer_hov {
                let sg = attach_guides_for_pt(ip, &anchors);
                return (
                    ip,
                    SnapResult {
                        point: ip,
                        kind: Some(kind),
                    },
                    sg,
                );
            }
        }

        // 2) Smart Guide snap (horizontal and/or vertical alignment line intersecting trajectory)
        match (best_h, best_v) {
            (Some((hhov, _, hdt, _, ht, hip, ha)), Some((vhov, _, vdt, _, vt, vip, va))) => {
                if (ht - vt).abs() < 1e-3 {
                    let mut sg = SmartGuidesResult::default();
                    if ha.dist(hip) >= 0.5 {
                        sg.h_guide = Some((ha.y, ha));
                    }
                    if va.dist(hip) >= 0.5 {
                        sg.v_guide = Some((va.x, va));
                    }
                    let kind = if hip.dist(ha) < 1e-3 || hip.dist(va) < 1e-3 {
                        SnapKind::Endpoint
                    } else {
                        SnapKind::SmartGuide
                    };
                    return (
                        hip,
                        SnapResult {
                            point: hip,
                            kind: Some(kind),
                        },
                        sg,
                    );
                }
                let pick_h = (hhov && !vhov) || (hhov == vhov && hdt <= vdt);
                let (ip, anchor, is_h) = if pick_h { (hip, ha, true) } else { (vip, va, false) };
                let mut sg = SmartGuidesResult::default();
                if anchor.dist(ip) >= 0.5 {
                    if is_h {
                        sg.h_guide = Some((anchor.y, anchor));
                    } else {
                        sg.v_guide = Some((anchor.x, anchor));
                    }
                }
                let kind = if ip.dist(anchor) < 1e-3 {
                    SnapKind::Endpoint
                } else {
                    SnapKind::SmartGuide
                };
                return (
                    ip,
                    SnapResult {
                        point: ip,
                        kind: Some(kind),
                    },
                    sg,
                );
            }
            (Some((_, _, _, _, _, ip, anchor)), None) => {
                let mut sg = SmartGuidesResult::default();
                if anchor.dist(ip) >= 0.5 {
                    sg.h_guide = Some((anchor.y, anchor));
                }
                let kind = if ip.dist(anchor) < 1e-3 {
                    SnapKind::Endpoint
                } else {
                    SnapKind::SmartGuide
                };
                return (
                    ip,
                    SnapResult {
                        point: ip,
                        kind: Some(kind),
                    },
                    sg,
                );
            }
            (None, Some((_, _, _, _, _, ip, anchor))) => {
                let mut sg = SmartGuidesResult::default();
                if anchor.dist(ip) >= 0.5 {
                    sg.v_guide = Some((anchor.x, anchor));
                }
                let kind = if ip.dist(anchor) < 1e-3 {
                    SnapKind::Endpoint
                } else {
                    SnapKind::SmartGuide
                };
                return (
                    ip,
                    SnapResult {
                        point: ip,
                        kind: Some(kind),
                    },
                    sg,
                );
            }
            (None, None) => {}
        }

        // 3) Cursor hovering directly over another segment's edge (e.g. an angled line whose extension crosses trajectory)
        let mut best_edge_ext: Option<(f64, Vec2, Vec2)> = None;
        for s in &doc.segments {
            if s.id == seg_id {
                continue;
            }
            let d_seg = dist_point_to_segment(raw, s.p1, s.p2);
            if d_seg <= tol {
                let sv = s.p2.sub(s.p1);
                if let Some((t, _, ip)) = line_line_intersection(fixed_pt, dir, s.p1, sv) {
                    if t >= 0.1 && (t - t_raw).abs() <= tol * 3.0 {
                        if best_edge_ext.map_or(true, |(bd, _, _)| d_seg < bd) {
                            let near_ep = if raw.dist(s.p1) <= raw.dist(s.p2) { s.p1 } else { s.p2 };
                            best_edge_ext = Some((d_seg, ip, near_ep));
                        }
                    }
                }
            }
        }
        if let Some((_, ip, anchor)) = best_edge_ext {
            let mut sg = SmartGuidesResult::default();
            if dir.y.abs() > 1e-5 && (anchor.y - ip.y).abs() <= 1e-2 && anchor.dist(ip) >= 0.5 {
                sg.h_guide = Some((ip.y, anchor));
            }
            if dir.x.abs() > 1e-5 && (anchor.x - ip.x).abs() <= 1e-2 && anchor.dist(ip) >= 0.5 {
                sg.v_guide = Some((ip.x, anchor));
            }
            return (
                ip,
                SnapResult {
                    point: ip,
                    kind: Some(SnapKind::Intersection),
                },
                sg,
            );
        }

        (
            proj_raw,
            SnapResult {
                point: proj_raw,
                kind: None,
            },
            SmartGuidesResult::default(),
        )
    }
}
