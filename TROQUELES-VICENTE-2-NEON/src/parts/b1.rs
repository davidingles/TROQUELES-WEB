//! B1 tooling uses the fold graph, independently of model name, scale or chosen base.
use super::{PartKind, PartParams};
use crate::model::{Document, StrokeKind, Vec2};
use crate::planar::{is_auxiliary_segment, PlanarFace, PlanarGraph};

struct Panel<'a> {
    wall: &'a PlanarFace,
    flaps: [&'a PlanarFace; 2], // bottom, top
}

impl Panel<'_> {
    fn width(&self) -> f64 {
        self.wall.bbox_max.x - self.wall.bbox_min.x
    }
    fn fold(&self, row: usize) -> f64 {
        if row == 0 {
            self.flaps[0].bbox_max.y
        } else {
            self.flaps[1].bbox_min.y
        }
    }
}

pub(super) struct Layout<'a> {
    panels: [Panel<'a>; 4],
    small: usize,
}

impl<'a> Layout<'a> {
    pub fn detect(g: &'a PlanarGraph) -> Option<Self> {
        if g.hinges.len() < 11 {
            return None;
        }
        // Each body panel has a horizontal hinge on each side. Vertical
        // hinges must join the four panels in order, excluding the glue tab.
        let mut rows = vec![[None; 2]; g.faces.len()];
        for h in &g.hinges {
            if (h.p1.y - h.p2.y).abs() > 0.3 || h.length_mm < 2.0 {
                continue;
            }
            for (id, other) in [(h.face_a, h.face_b), (h.face_b, h.face_a)] {
                let f = &g.faces[id];
                if h.length_mm >= 0.45 * (f.bbox_max.x - f.bbox_min.x) {
                    rows[id][usize::from(h.p1.y > f.centroid.y)] = Some(&g.faces[other]);
                }
            }
        }
        let mut panels = Vec::new();
        for (wall, row) in g.faces.iter().zip(rows) {
            if let [Some(bottom), Some(top)] = row {
                panels.push(Panel {
                    wall,
                    flaps: [bottom, top],
                });
            }
        }
        let mut panels: [Panel; 4] = panels.try_into().ok()?;
        panels.sort_by(|a, b| a.wall.centroid.x.total_cmp(&b.wall.centroid.x));
        for pair in panels.windows(2) {
            let (a, b) = (pair[0].wall.id, pair[1].wall.id);
            if !g
                .hinges
                .iter()
                .any(|h| (h.face_a == a && h.face_b == b) || (h.face_a == b && h.face_b == a))
            {
                return None;
            }
        }
        // Compare opposite walls. The two inner ones are unaffected by end trimming.
        for i in 0..2 {
            let (a, b) = (panels[i].width(), panels[i + 2].width());
            if (a - b).abs() > a.max(b) * 0.3 {
                return None;
            }
        }
        let small = usize::from(panels[1].width() + 0.25 < panels[2].width());
        Some(Self { panels, small })
    }

    fn pair(&self, small: bool) -> [&Panel<'a>; 2] {
        let i = if small { self.small } else { 1 - self.small };
        [&self.panels[i], &self.panels[i + 2]]
    }

    pub fn affected(&self, kind: PartKind) -> Vec<usize> {
        let mut ids = Vec::new();
        for p in self.pair(kind == PartKind::NarrowFlaps) {
            ids.extend(p.flaps.map(|f| f.id));
            if kind == PartKind::Setbacks {
                ids.push(p.wall.id);
            }
        }
        if kind == PartKind::Setbacks {
            ids.extend([self.panels[0].wall.id, self.panels[3].wall.id]);
            ids.sort_unstable();
            ids.dedup();
        }
        ids
    }

    pub fn limit(&self, kind: PartKind) -> f64 {
        let narrow = kind == PartKind::NarrowFlaps;
        self.pair(narrow)
            .into_iter()
            .flat_map(|p| p.flaps)
            .map(|f| {
                if narrow {
                    (f.bbox_max.x - f.bbox_min.x) * 0.2
                } else {
                    (f.bbox_max.y - f.bbox_min.y) * 0.5
                }
            })
            .fold(10.0, f64::min)
    }

    pub fn trim_limit(&self) -> f64 {
        (self.panels[0].width().min(self.panels[3].width()) * 0.2).min(10.0)
    }

    pub fn flap_row(&self, row: usize) -> Vec<&'a PlanarFace> {
        self.panels.iter().map(|p| p.flaps[row]).collect()
    }

    pub fn box_width(&self) -> f64 {
        self.panels[1].width().min(self.panels[2].width())
    }

    pub fn large_width(&self) -> f64 {
        self.panels[1].width().max(self.panels[2].width())
    }

    pub fn is_small_panel(&self, face_id: usize) -> bool {
        self.pair(true)
            .iter()
            .any(|p| p.wall.id == face_id || p.flaps[0].id == face_id || p.flaps[1].id == face_id)
    }

    pub fn apply(
        &self,
        doc: &mut Document,
        kind: PartKind,
        params: &PartParams,
    ) -> Result<String, String> {
        let mm = params.size;
        if kind == PartKind::NarrowFlaps {
            for panel in self.pair(true) {
                for (row, sign) in [(0, -1.0), (1, 1.0)] {
                    let internal = [
                        panel.wall.id != self.panels[0].wall.id,
                        panel.wall.id != self.panels[3].wall.id,
                    ];
                    narrow(doc, panel, row, sign, mm, internal);
                }
            }
            return Ok(format!("Cuatro solapas estrechadas {mm:.1} mm por lado."));
        }

        // Calculate every endpoint before changing the drawing. A fold must
        // stop at the actual knife, even when it meets the curved part of a slot.
        let large_w = self.large_width();
        let max_small_h = (large_w * 0.5).max(10.0);
        let mut edits = Vec::new();
        let mut bridges = Vec::new();
        let mut row_delta = [0.0_f64; 2];
        for panel in self.pair(false) {
            for (row, sign) in [(0, -1.0), (1, 1.0)] {
                let root = self.pair(true)[0].fold(row);
                let y = root + sign * mm;
                row_delta[row] = ((y - panel.fold(row)) * sign).max(0.0);
                let cx = panel.wall.centroid.x;
                let index = doc
                    .segments
                    .iter()
                    .position(|s| {
                        s.kind == StrokeKind::Fold
                            && !is_auxiliary_segment(s)
                            && (s.p1.y - panel.fold(row)).abs() < 0.35
                            && (s.p2.y - panel.fold(row)).abs() < 0.35
                            && s.p1.x.min(s.p2.x) < cx
                            && s.p1.x.max(s.p2.x) > cx
                    })
                    .ok_or("El hendido de la solapa está dividido. Revisa la cara.")?;
                let (mut left, mut right) = (f64::NEG_INFINITY, f64::INFINITY);
                for s in &doc.segments {
                    if s.kind != StrokeKind::Cut || is_auxiliary_segment(s) {
                        continue;
                    }
                    let dy = s.p2.y - s.p1.y;
                    if dy.abs() < 1e-8 {
                        continue;
                    }
                    if y < s.p1.y.min(s.p2.y) - 0.01 || y > s.p1.y.max(s.p2.y) + 0.01 {
                        continue;
                    }
                    let t = ((y - s.p1.y) / dy).clamp(0.0, 1.0);
                    let x = s.p1.x + t * (s.p2.x - s.p1.x);
                    if x < cx {
                        left = left.max(x);
                    } else {
                        right = right.min(x);
                    }
                }
                if (left - panel.wall.bbox_min.x).abs() > panel.width() * 0.3
                    || (right - panel.wall.bbox_max.x).abs() > panel.width() * 0.3
                {
                    return Err(
                        "El hendido no llega a los cortes laterales. Reduce el retranqueo.".into(),
                    );
                }
                // Older square slots used the end of the crease itself to
                // close the bottom of the gap. It becomes a cut when moved.
                let old = &doc.segments[index];
                let flap = panel.flaps[row];
                if (old.p1.y - root).abs() < 0.1 {
                    for (x, side) in [
                        (old.p1.x.min(old.p2.x), flap.bbox_min.x),
                        (old.p1.x.max(old.p2.x), flap.bbox_max.x),
                    ] {
                        if (x - side).abs() > 0.35 {
                            bridges.push((Vec2::new(x, root), Vec2::new(side, root)));
                        }
                    }
                }
                edits.push((index, Vec2::new(left, y), Vec2::new(right, y)));
            }
        }
        for (i, a, b) in edits {
            let s = &mut doc.segments[i];
            (s.p1, s.p2) = if s.p1.x < s.p2.x { (a, b) } else { (b, a) };
        }
        for (a, b) in bridges {
            doc.add_segment(a, b, StrokeKind::Cut, None, None);
        }

        // Raise/lower all outer flap cut lines by the same setback shift as the large-face creases,
        // clamping small-face flaps so they NEVER exceed half the width of the large faces.
        for (row, sign) in [(0, -1.0), (1, 1.0)] {
            let delta = row_delta[row];
            if delta.abs() < 1e-4 {
                continue;
            }
            let targets: Vec<(f64, f64, f64, f64)> = self
                .panels
                .iter()
                .map(|p| {
                    let flap = p.flaps[row];
                    let old_outer = if sign > 0.0 {
                        flap.bbox_max.y
                    } else {
                        flap.bbox_min.y
                    };
                    let desired_outer = old_outer + sign * delta;
                    let new_outer = if self.is_small_panel(p.wall.id) {
                        let max_outer = p.fold(row) + sign * max_small_h;
                        if sign > 0.0 {
                            desired_outer.min(max_outer)
                        } else {
                            desired_outer.max(max_outer)
                        }
                    } else {
                        desired_outer
                    };
                    (flap.bbox_min.x, flap.bbox_max.x, old_outer, new_outer)
                })
                .collect();

            for s in &mut doc.segments {
                if is_auxiliary_segment(s) || s.kind != StrokeKind::Cut {
                    continue;
                }
                let mx = s.midpoint().x;
                let is_vert = (s.p1.x - s.p2.x).abs() < 0.05;
                if is_vert {
                    // For a vertical cut (possibly a shared 0-gap slit), pick the furthest outward target among matching flaps
                    let mut best: Option<(f64, f64)> = None;
                    for &(xl, xr, old_y, new_y) in &targets {
                        if mx >= xl - 0.5 && mx <= xr + 0.5 {
                            if best.map_or(true, |(_, by)| (new_y - by) * sign > 0.0) {
                                best = Some((old_y, new_y));
                            }
                        }
                    }
                    if let Some((old_y, new_y)) = best {
                        if (s.p1.y - old_y).abs() < 0.5 {
                            s.p1.y = new_y;
                        }
                        if (s.p2.y - old_y).abs() < 0.5 {
                            s.p2.y = new_y;
                        }
                    }
                } else {
                    for &(xl, xr, old_y, new_y) in &targets {
                        if mx >= xl - 0.5 && mx <= xr + 0.5 {
                            if (s.p1.y - old_y).abs() < 0.5 {
                                s.p1.y = new_y;
                            }
                            if (s.p2.y - old_y).abs() < 0.5 {
                                s.p2.y = new_y;
                            }
                            break;
                        }
                    }
                }
            }
        }
        let trim = params.clearance;
        let first = &self.panels[0];
        let last = &self.panels[3];
        // Move the seam and tab rigidly. Leave all internal slots intact.
        let shorten = |pt: &mut Vec2| {
            let l = (pt.x - first.wall.bbox_min.x) / first.width();
            let r = (last.wall.bbox_max.x - pt.x) / last.width();
            pt.x += trim * ((1.5 - 2.0 * l).clamp(0.0, 1.0) - (1.5 - 2.0 * r).clamp(0.0, 1.0));
        };
        for s in &mut doc.segments {
            if !is_auxiliary_segment(s) {
                shorten(&mut s.p1);
                shorten(&mut s.p2);
            }
        }
        for path in &mut doc.bezier_paths {
            for n in &mut path.nodes {
                shorten(&mut n.anchor);
                if let Some(h) = &mut n.handle_in {
                    shorten(h);
                }
                if let Some(h) = &mut n.handle_out {
                    shorten(h);
                }
            }
        }
        Ok(format!(
            "Hendidos a {mm:.1} mm. Recorte de {trim:.1} mm por extremo."
        ))
    }
}

// Narrow only the outer horizontal cut edge of the small flap inward from both ends
// so the connected side cuts tilt cleanly in straight lines without adding any kink vertex.
fn narrow(doc: &mut Document, panel: &Panel, row: usize, sign: f64, mm: f64, internal: [bool; 2]) {
    if mm <= 0.0 {
        return;
    }
    let flap = panel.flaps[row];
    let y = panel.fold(row);
    let depth = flap.bbox_max.y - flap.bbox_min.y;
    let outer_thresh = (depth - 0.5).max(0.5);
    let (a, b) = (panel.wall.bbox_min.x, panel.wall.bbox_max.x);
    let dist = |p: Vec2| (p.y - y) * sign;
    let shift = |p: &mut Vec2| {
        let t = ((p.x - a) / (b - a)).clamp(0.0, 1.0);
        p.x += mm * ((1.5 - 3.0 * t).clamp(-1.0, 1.0));
    };
    let mut extra = Vec::new();
    let mut shared = [false; 2];
    for s in &mut doc.segments {
        if is_auxiliary_segment(s) || s.kind != StrokeKind::Cut {
            continue;
        }
        let x = s.midpoint().x;
        if x < a - 0.01 || x > b + 0.01 || dist(s.midpoint()) < 0.0 {
            continue;
        }
        let (near, far) = if dist(s.p1) < dist(s.p2) {
            (&mut s.p1, &mut s.p2)
        } else {
            (&mut s.p2, &mut s.p1)
        };
        if dist(*far) < outer_thresh {
            continue;
        }
        // A zero-width slit is also the side of the adjacent long flap.
        // Keep it there and give the short flap a single straight diagonal cut (no extra vertex).
        let edge = usize::from(x > (a + b) * 0.5);
        if internal[edge] && (x - [a, b][edge]).abs() < 0.01 && (near.x - far.x).abs() < 0.01 {
            if !shared[edge] {
                let mut tip = Vec2::new(x, y + sign * depth);
                shift(&mut tip);
                extra.push((Vec2::new(x, y), tip, s.stroke_color, s.group_id));
                shared[edge] = true;
            }
            continue;
        }
        if dist(*near) >= outer_thresh {
            shift(near);
        }
        shift(far);
    }
    for (a, b, color, group) in extra {
        doc.add_segment(a, b, StrokeKind::Cut, color, group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::{apply_single_part, AppliedPartOp};
    use crate::{library::LibraryState, planar::build_planar_graph, templates::*};

    fn apply(doc: &mut Document, kind: PartKind) {
        let op = AppliedPartOp {
            kind,
            target_face_centroid: None,
            target_face_centroids: vec![],
            target_click_pt: None,
            params: PartParams {
                size: 2.,
                ..Default::default()
            },
        };
        apply_single_part(doc, None, &op).unwrap();
        let g = build_planar_graph(doc, None);
        assert_eq!((g.solid_face_count(), g.hinges.len()), (13, 12), "{kind:?}");
        assert!(Layout::detect(&g).is_some());
    }

    #[test]
    fn b1_quick_slots_and_adjustments() {
        let mut doc = generate_b1_sin_retranqueos(69.2, 103.4, 76.1);
        let g = build_planar_graph(&doc, None);
        let layout = Layout::detect(&g).unwrap();
        assert_eq!((g.solid_face_count(), g.hinges.len()), (13, 12));
        // 8 mm total separation between vertical flap cuts -> half_gap = 4.0 mm
        for panel in &layout.panels[..3] {
            for side in [-1., 1.] {
                let center = Vec2::new(panel.wall.bbox_max.x, side * (76.1 / 2. + 4.0));
                let arc = doc.segments.iter().filter(|s| {
                    s.kind == StrokeKind::Cut
                        && (s.p1.dist(center) - 4.0).abs() < 1e-5
                        && (s.p2.dist(center) - 4.0).abs() < 1e-5
                });
                assert_eq!(arc.count(), 18);
            }
        }
        let edges = |doc: &Document| {
            let mut widths: Vec<_> = doc
                .segments
                .iter()
                .filter(|s| {
                    s.kind == StrokeKind::Cut && (s.p1.y - s.p2.y).abs() < 0.001 && s.length() > 10.
                })
                .map(|s| s.length())
                .collect();
            widths.sort_by(f64::total_cmp);
            widths
        };
        let before = edges(&doc);
        let segs_before = doc.segments.len();
        apply(&mut doc, PartKind::NarrowFlaps);
        // NarrowFlaps tilts the side lines directly without adding any extra kink vertices
        assert_eq!(doc.segments.len(), segs_before);
        let after = edges(&doc);
        assert_eq!(after.len(), 8);
        for i in 0..8 {
            assert!((before[i] - after[i] - if i < 4 { 4. } else { 0. }).abs() < 1e-5);
        }
        let top_before = layout.panels[1].flaps[1].bbox_max.y;
        apply(&mut doc, PartKind::Setbacks);
        let g2 = build_planar_graph(&doc, None);
        let edited = Layout::detect(&g2).unwrap();
        for (i, p) in edited.panels.iter().enumerate() {
            let delta = if i == 0 || i == 3 { 2. } else { 0. };
            assert!((layout.panels[i].width() - p.width() - delta).abs() < 0.05);
            assert!((p.fold(1) - p.fold(0) - 76.1 - if i % 2 == 1 { 4. } else { 0. }).abs() < 0.05);
            // Outer flap cut lines rise by the exact setback (2 mm), with small flaps <= large_w / 2
            assert!((p.flaps[1].bbox_max.y - (top_before + 2.0)).abs() < 0.05);
            if i % 2 == 0 {
                let small_h = p.flaps[1].bbox_max.y - p.fold(1);
                assert!(small_h <= edited.large_width() * 0.5 + 1e-4);
            }
        }
    }

    #[test]
    fn chamfer_narrow_flaps_keeps_cut_endpoints_connected_and_b1_cards() {
        for mut doc in [
            generate_b1_sin_retranqueos(200., 300., 150.),
            generate_b1_box(&B1Params { slot_gap_mm: 0., setback_mm: 0., ..Default::default() }),
        ] {
            apply(&mut doc, PartKind::NarrowFlaps);
            let graph = build_planar_graph(&doc, None);
            let layout = Layout::detect(&graph).unwrap();
            let targets: Vec<_> = layout.pair(true).iter().flat_map(|p| p.flaps).collect();
            for (size, angle, count) in [(17., 15., 1), (12., 45., 4), (30., 5., 4)] {
                let mut edited = doc.clone();
                let op = AppliedPartOp {
                    kind: PartKind::Chamfer,
                    target_face_centroid: Some(targets[0].centroid),
                    target_face_centroids: targets.iter().rev().take(count).map(|f| f.centroid).collect(),
                    target_click_pt: None,
                    params: PartParams { size, angle, ..Default::default() },
                };
                apply_single_part(&mut edited, None, &op).unwrap();
                let after = build_planar_graph(&edited, None);
                assert_eq!((after.solid_face_count(), after.hinges.len()), (13, 12), "{size} mm, {angle}°");
                assert_eq!(PartKind::cards(&after), PartKind::cards(&graph));
                for face in targets.iter().rev().take(count) {
                    let result = &after.faces[after.face_at_point(face.centroid).unwrap()];
                    assert!(result.area_mm2 < face.area_mm2 - 1.);
                    let edge = crate::parts::find_part_edge(&graph, face, false, false).unwrap();
                    for tip in [edge.a, edge.b] {
                        assert!(!edited.segments.iter().any(|s| s.p1.dist(tip) < 0.01 || s.p2.dist(tip) < 0.01));
                    }
                }
            }
        }
    }

    #[test]
    fn b1_double_flaps_constraints_and_normal_restore() {
        // Case 1: 200 x 300 x 160 -> large flaps = 198 (200 - 2), small flaps capped at 148 (300 / 2 - 2)
        let mut doc = generate_b1_sin_retranqueos(200.0, 300.0, 160.0);
        let op = AppliedPartOp {
            kind: PartKind::DoubleFlaps,
            target_face_centroid: None,
            target_face_centroids: vec![],
            target_click_pt: None,
            params: PartParams {
                clearance: 2.0,
                count: 0,
                ..Default::default()
            },
        };
        apply_single_part(&mut doc, None, &op).unwrap();
        let g = build_planar_graph(&doc, None);
        let layout = Layout::detect(&g).unwrap();
        for (i, p) in layout.panels.iter().enumerate() {
            let top_h = p.flaps[1].bbox_max.y - p.fold(1);
            if i % 2 == 1 {
                assert!((top_h - 198.0).abs() < 0.1, "large flap got {top_h}");
            } else {
                assert!((top_h - 148.0).abs() < 0.1, "small flap got {top_h}");
            }
        }

        // Restore normal flaps (count == 3) -> all 8 flaps back to 100.0 mm
        let restore = AppliedPartOp {
            kind: PartKind::DoubleFlaps,
            target_face_centroid: None,
            target_face_centroids: vec![],
            target_click_pt: None,
            params: PartParams {
                clearance: 2.0,
                count: 3,
                ..Default::default()
            },
        };
        apply_single_part(&mut doc, None, &restore).unwrap();
        let g_norm = build_planar_graph(&doc, None);
        let layout_norm = Layout::detect(&g_norm).unwrap();
        for p in &layout_norm.panels {
            let top_h = p.flaps[1].bbox_max.y - p.fold(1);
            assert!((top_h - 100.0).abs() < 0.1, "normal flap got {top_h}");
        }

        // Case 2: 140 x 300 x 160 -> 140 - 2 = 138 <= 148 -> ALL 4 outer lines stay parallel flush at 138 mm!
        let mut doc2 = generate_b1_sin_retranqueos(140.0, 300.0, 160.0);
        apply_single_part(&mut doc2, None, &op).unwrap();
        let g2 = build_planar_graph(&doc2, None);
        let layout2 = Layout::detect(&g2).unwrap();
        let ref_y = layout2.panels[0].flaps[1].bbox_max.y;
        for p in &layout2.panels {
            let top_h = p.flaps[1].bbox_max.y - p.fold(1);
            assert!((top_h - 138.0).abs() < 0.1);
            assert!((p.flaps[1].bbox_max.y - ref_y).abs() < 0.05);
        }

        // Case 3: Setbacks on square 200 x 200 x 160 -> small flaps NEVER exceed 200 / 2 = 100 mm
        let mut doc3 = generate_b1_sin_retranqueos(200.0, 200.0, 160.0);
        let set_op = AppliedPartOp {
            kind: PartKind::Setbacks,
            target_face_centroid: None,
            target_face_centroids: vec![],
            target_click_pt: None,
            params: PartParams {
                size: 5.0,
                clearance: 0.0,
                ..Default::default()
            },
        };
        apply_single_part(&mut doc3, None, &set_op).unwrap();
        let g3 = build_planar_graph(&doc3, None);
        let layout3 = Layout::detect(&g3).unwrap();
        for p in layout3.pair(true) {
            let small_h = p.flaps[1].bbox_max.y - p.fold(1);
            assert!(small_h <= layout3.large_width() * 0.5 + 0.05, "small_h={small_h}");
        }
    }

    #[test]
    fn b1_library_and_alternate_order() {
        let mut library = LibraryState::default();
        library.ensure_loaded();
        let mut docs = vec![
            generate_b1_box(&B1Params::default()),
            generate_b1_box(&B1Params {
                slot_gap_mm: 0.,
                setback_mm: 0.,
                ..Default::default()
            }),
        ];
        for name in ["caja-b1-americana-sin-retranqueos", "b1 caja americana"] {
            let i = library
                .entries
                .iter()
                .position(|e| e.name == name)
                .expect(name);
            docs.push(library.load_document(i).unwrap());
        }
        for mut doc in docs {
            let g = build_planar_graph(&doc, None);
            let cards = PartKind::cards(&g);
            assert!(cards.contains(&PartKind::Setbacks));
            for kind in [PartKind::SideLocks, PartKind::ThumbNotch, PartKind::TabLock] {
                assert!(!cards.contains(&kind));
            }
            apply(&mut doc, PartKind::Setbacks);
            apply(&mut doc, PartKind::NarrowFlaps);
        }
        for doc in [
            generate_tray(&TrayParams::default()),
            generate_tuck_box(&TuckBoxParams::default()),
        ] {
            assert_eq!(
                PartKind::cards(&build_planar_graph(&doc, None)),
                PartKind::ALL
            );
        }
    }
}
