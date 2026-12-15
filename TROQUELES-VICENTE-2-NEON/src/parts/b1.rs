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
        let mut edits = Vec::new();
        let mut bridges = Vec::new();
        for panel in self.pair(false) {
            for (row, sign) in [(0, -1.0), (1, 1.0)] {
                let root = self.pair(true)[0].fold(row);
                let y = root + sign * mm;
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

// Leave the U-shaped slot root in place. Transition to the narrower parallel
// sides over a short shoulder, keeping the flap depth and outer corners.
fn narrow(doc: &mut Document, panel: &Panel, row: usize, sign: f64, mm: f64, internal: [bool; 2]) {
    if mm <= 0.0 {
        return;
    }
    let flap = panel.flaps[row];
    let y = panel.fold(row);
    let depth = flap.bbox_max.y - flap.bbox_min.y;
    let shoulder = (mm + 3.0).min(depth * 0.65);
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
        if dist(*far) < shoulder {
            continue;
        }
        // A zero-width slit is also the side of the adjacent long flap.
        // Keep it there and give the short flap a separate cut.
        let edge = usize::from(x > (a + b) * 0.5);
        if internal[edge] && (x - [a, b][edge]).abs() < 0.01 && (near.x - far.x).abs() < 0.01 {
            if !shared[edge] {
                let mut tip = Vec2::new(x, y + sign * depth);
                shift(&mut tip);
                let bend = Vec2::new(tip.x, y + sign * shoulder);
                extra.push((Vec2::new(x, y), bend, s.stroke_color, s.group_id));
                extra.push((bend, tip, s.stroke_color, s.group_id));
                shared[edge] = true;
            }
            continue;
        }
        if dist(*near) >= shoulder {
            shift(near);
        } else if dist(*far) > shoulder + 0.1 {
            let mut bend =
                *near + (*far - *near) * ((shoulder - dist(*near)) / (dist(*far) - dist(*near)));
            shift(&mut bend);
            extra.push((*near, bend, s.stroke_color, s.group_id));
            *near = bend;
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
        for panel in &layout.panels[..3] {
            for side in [-1., 1.] {
                let center = Vec2::new(panel.wall.bbox_max.x, side * (76.1 / 2. + 1.5));
                let arc = doc.segments.iter().filter(|s| {
                    s.kind == StrokeKind::Cut
                        && (s.p1.dist(center) - 1.5).abs() < 1e-5
                        && (s.p2.dist(center) - 1.5).abs() < 1e-5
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
        apply(&mut doc, PartKind::NarrowFlaps);
        let after = edges(&doc);
        assert_eq!(after.len(), 8);
        for i in 0..8 {
            assert!((before[i] - after[i] - if i < 4 { 4. } else { 0. }).abs() < 1e-5);
        }
        apply(&mut doc, PartKind::Setbacks);
        let g2 = build_planar_graph(&doc, None);
        let edited = Layout::detect(&g2).unwrap();
        for (i, p) in edited.panels.iter().enumerate() {
            let delta = if i == 0 || i == 3 { 2. } else { 0. };
            assert!((layout.panels[i].width() - p.width() - delta).abs() < 0.05);
            assert!((p.fold(1) - p.fold(0) - 76.1 - if i % 2 == 1 { 4. } else { 0. }).abs() < 0.05);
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
