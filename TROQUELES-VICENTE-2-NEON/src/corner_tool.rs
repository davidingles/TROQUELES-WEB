use crate::geometry;
use crate::model::{Document, StrokeKind, Vec2};

const VERTEX_MERGE_TOL_MM: f64 = 0.15;
const MIN_SEG_LEN_MM: f64 = 0.05;
const MIN_CORNER_ANGLE_RAD: f64 = 0.08;

/// Nearest sharp corner vertex formed by two non-collinear segments.
#[derive(Debug, Clone, Copy)]
pub struct NearestCorner {
    pub seg1_id: u64,
    pub seg2_id: u64,
    pub vertex: Vec2,
    pub u1: Vec2,
    pub u2: Vec2,
    pub len1: f64,
    pub len2: f64,
    pub angle: f64,
}

/// Preview geometry for applying a chamfer or fillet at a corner.
#[derive(Debug, Clone)]
pub struct CornerPreview {
    pub p: Vec2,
    pub q: Vec2,
    pub value_mm: f64,
    pub max_value_mm: f64,
    pub fits: bool,
    pub curve_points: Vec<Vec2>,
}

/// Finds the sharp corner vertex in `doc` closest to `world_pt`.
/// When 3+ segments meet at a vertex, selects the non-collinear pair whose interior
/// bisector points most closely toward `world_pt` (preferring matching stroke kinds on ties).
pub fn find_nearest_corner(doc: &Document, world_pt: Vec2) -> Option<NearestCorner> {
    // 1. Collect unique candidate vertex positions from all non-degenerate segments.
    let mut vertices: Vec<Vec2> = Vec::new();
    for seg in &doc.segments {
        if seg.length() < MIN_SEG_LEN_MM {
            continue;
        }
        for ep in [seg.p1, seg.p2] {
            if !vertices.iter().any(|v| v.dist(ep) <= VERTEX_MERGE_TOL_MM) {
                vertices.push(ep);
            }
        }
    }
    if vertices.is_empty() {
        return None;
    }

    // Sort candidate vertices by distance to cursor so we can return the closest valid corner.
    let mut ordered: Vec<(f64, Vec2)> = vertices
        .into_iter()
        .map(|v| (v.dist(world_pt), v))
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (_dist_mm, vertex) in ordered {
        let mut incident: Vec<(u64, Vec2, f64, StrokeKind)> = Vec::new();
        for seg in &doc.segments {
            let len = seg.length();
            if len < MIN_SEG_LEN_MM {
                continue;
            }
            if seg.p1.dist(vertex) <= VERTEX_MERGE_TOL_MM {
                if let Some(u) = seg.p2.sub(vertex).normalized() {
                    incident.push((seg.id, u, len, seg.kind));
                }
            } else if seg.p2.dist(vertex) <= VERTEX_MERGE_TOL_MM {
                if let Some(u) = seg.p1.sub(vertex).normalized() {
                    incident.push((seg.id, u, len, seg.kind));
                }
            }
        }
        if incident.len() < 2 {
            continue;
        }

        let mouse_dir = world_pt.sub(vertex).normalized();
        let mut best_pair: Option<(f64, usize, usize, f64)> = None;
        for i in 0..incident.len() {
            for j in (i + 1)..incident.len() {
                let dot = incident[i].1.dot(incident[j].1).clamp(-1.0, 1.0);
                let angle = dot.acos();
                if !angle.is_finite()
                    || angle < MIN_CORNER_ANGLE_RAD
                    || std::f64::consts::PI - angle < MIN_CORNER_ANGLE_RAD
                {
                    continue;
                }
                let Some(bis) = incident[i].1.add(incident[j].1).normalized() else {
                    continue;
                };
                let same_kind_bonus = if incident[i].3 == incident[j].3 { 0.05 } else { 0.0 };
                let score = mouse_dir.map_or(0.0, |md| md.dot(bis)) + same_kind_bonus;
                if best_pair.map_or(true, |(bs, _, _, _)| score > bs) {
                    best_pair = Some((score, i, j, angle));
                }
            }
        }

        if let Some((_, i, j, angle)) = best_pair {
            let (seg1_id, u1, len1, _) = incident[i];
            let (seg2_id, u2, len2, _) = incident[j];
            return Some(NearestCorner {
                seg1_id,
                seg2_id,
                vertex,
                u1,
                u2,
                len1,
                len2,
                angle,
            });
        }
    }

    None
}

/// Computes preview geometry (trim points and chamfer segment or fillet arc) for `corner`.
pub fn compute_corner_preview(corner: NearestCorner, value_mm: f64, rounded: bool) -> CornerPreview {
    let half_angle = corner.angle * 0.5;
    let max_offset = (corner.len1.min(corner.len2) - 0.01).max(0.0);
    let max_value_mm = if rounded {
        (max_offset * half_angle.tan()).max(0.0)
    } else {
        max_offset
    };

    let offset = if rounded {
        value_mm / half_angle.tan()
    } else {
        value_mm
    };
    let fits = value_mm.is_finite()
        && value_mm > 0.0
        && offset.is_finite()
        && offset > 0.0
        && offset < corner.len1 - 0.01
        && offset < corner.len2 - 0.01;

    if !fits {
        return CornerPreview {
            p: corner.vertex,
            q: corner.vertex,
            value_mm,
            max_value_mm,
            fits: false,
            curve_points: Vec::new(),
        };
    }

    let p = corner.vertex.add(corner.u1.scale(offset));
    let q = corner.vertex.add(corner.u2.scale(offset));

    let curve_points = if !rounded {
        vec![p, q]
    } else {
        // Exact cubic Bézier approximation matching geometry::corner_chamfer_or_fillet
        let arc_sweep = std::f64::consts::PI - corner.angle;
        let kappa = (4.0 / 3.0) * (arc_sweep * 0.25).tan() * value_mm;
        let h_p = p.sub(corner.u1.scale(kappa));
        let h_q = q.sub(corner.u2.scale(kappa));
        let steps = 16;
        let mut pts = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let mt = 1.0 - t;
            let pt = p
                .scale(mt * mt * mt)
                .add(h_p.scale(3.0 * mt * mt * t))
                .add(h_q.scale(3.0 * mt * t * t))
                .add(q.scale(t * t * t));
            pts.push(pt);
        }
        pts
    };

    CornerPreview {
        p,
        q,
        value_mm,
        max_value_mm,
        fits: true,
        curve_points,
    }
}

/// Applies a chamfer (`rounded = false`) or fillet (`rounded = true`) of `value_mm`
/// to the corner in `doc` closest to `world_pt`.
pub fn apply_nearest_corner(
    doc: &mut Document,
    world_pt: Vec2,
    value_mm: f64,
    rounded: bool,
) -> Result<NearestCorner, String> {
    if !value_mm.is_finite() || value_mm <= 0.0 {
        return Err("Introduce un número mayor que 0 mm.".into());
    }
    let corner = find_nearest_corner(doc, world_pt)
        .ok_or_else(|| "No se ha encontrado ninguna esquina en el lienzo.".to_string())?;
    geometry::corner_chamfer_or_fillet(doc, corner.seg1_id, corner.seg2_id, value_mm, rounded)?;
    Ok(corner)
}

/// Formats a millimeter value cleanly without trailing `.0` when integer.
pub fn format_mm_clean(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{:.2}", v)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rect_doc(w: f64, h: f64) -> Document {
        let mut doc = Document::new();
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(w, 0.0);
        let c = Vec2::new(w, h);
        let d = Vec2::new(0.0, h);
        doc.add_segment(a, b, StrokeKind::Cut, None, None);
        doc.add_segment(b, c, StrokeKind::Cut, None, None);
        doc.add_segment(c, d, StrokeKind::Cut, None, None);
        doc.add_segment(d, a, StrokeKind::Cut, None, None);
        doc
    }

    #[test]
    fn finds_nearest_corner_globally() {
        let doc = make_rect_doc(100.0, 60.0);
        // Click far away in top-right quadrant -> should still pick (100, 60)
        let corner = find_nearest_corner(&doc, Vec2::new(140.0, 95.0)).expect("corner found");
        assert!(corner.vertex.dist(Vec2::new(100.0, 60.0)) < 1e-6);
        assert!((corner.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn applies_chamfer_to_nearest_corner() {
        let mut doc = make_rect_doc(100.0, 60.0);
        assert_eq!(doc.segments.len(), 4);
        let corner = apply_nearest_corner(&mut doc, Vec2::new(3.0, 4.0), 10.0, false)
            .expect("chamfer applied");
        assert!(corner.vertex.dist(Vec2::new(0.0, 0.0)) < 1e-6);
        // 4 original segments (2 trimmed) + 1 new chamfer segment = 5
        assert_eq!(doc.segments.len(), 5);
        let chamfer_seg = doc.segments.last().unwrap();
        let expected_len = (10.0_f64 * 10.0 + 10.0 * 10.0).sqrt();
        assert!((chamfer_seg.length() - expected_len).abs() < 1e-5);
    }

    #[test]
    fn applies_fillet_to_nearest_corner() {
        let mut doc = make_rect_doc(100.0, 60.0);
        assert_eq!(doc.bezier_paths.len(), 0);
        let corner = apply_nearest_corner(&mut doc, Vec2::new(98.0, 2.0), 8.0, true)
            .expect("fillet applied");
        assert!(corner.vertex.dist(Vec2::new(100.0, 0.0)) < 1e-6);
        assert!(doc.segments.len() > 4);
        assert_eq!(doc.bezier_paths.len(), 1);
        let bp = &doc.bezier_paths[0];
        assert_eq!(bp.nodes.len(), 2);
        assert!(bp.nodes[0].anchor.dist(Vec2::new(92.0, 0.0)) < 1e-5
            || bp.nodes[1].anchor.dist(Vec2::new(92.0, 0.0)) < 1e-5);
    }

    #[test]
    fn t_junction_picks_sector_facing_mouse() {
        let mut doc = Document::new();
        // Horizontal line split at (50, 0) + vertical line going up from (50, 0)
        let left_id = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(50.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let right_id = doc.add_segment(Vec2::new(50.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let up_id = doc.add_segment(Vec2::new(50.0, 0.0), Vec2::new(50.0, 50.0), StrokeKind::Cut, None, None).unwrap();

        // Mouse in upper-right quadrant -> should pick (right_id, up_id)
        let c_right = find_nearest_corner(&doc, Vec2::new(60.0, 10.0)).expect("right corner");
        let ids_r = [c_right.seg1_id, c_right.seg2_id];
        assert!(ids_r.contains(&right_id) && ids_r.contains(&up_id));

        // Mouse in upper-left quadrant -> should pick (left_id, up_id)
        let c_left = find_nearest_corner(&doc, Vec2::new(40.0, 10.0)).expect("left corner");
        let ids_l = [c_left.seg1_id, c_left.seg2_id];
        assert!(ids_l.contains(&left_id) && ids_l.contains(&up_id));
    }

    #[test]
    fn rejects_oversized_value_without_mutating() {
        let mut doc = make_rect_doc(20.0, 20.0);
        let res = apply_nearest_corner(&mut doc, Vec2::new(1.0, 1.0), 25.0, false);
        assert!(res.is_err());
        assert_eq!(doc.segments.len(), 4);
    }
}
