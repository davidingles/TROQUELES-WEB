use std::collections::{HashMap, HashSet, VecDeque};

use crate::model::{BezierNode, Document, GuideOrientation, Segment, StrokeKind, Vec2};

pub const EPS: f64 = 1e-7;

/// Quantizes a millimeter value to the nearest 0.5 mm increment.
#[inline]
pub fn quantize_half_mm(val: f64) -> f64 {
    (val * 2.0).round() * 0.5
}

/// Quantizes a positive millimeter measure to 0.5 mm increments with a minimum of 0.5 mm.
#[inline]
pub fn quantize_positive_half_mm(val: f64) -> f64 {
    quantize_half_mm(val).max(0.5)
}

/// Quantizes a 2D displacement vector to 0.5 mm increments on both axes.
#[inline]
pub fn quantize_vec2_half_mm(v: Vec2) -> Vec2 {
    Vec2::new(quantize_half_mm(v.x), quantize_half_mm(v.y))
}

/// Intersection of infinite lines (p + t*v) and (q + u*w).
pub fn line_line_intersection(p: Vec2, v: Vec2, q: Vec2, w: Vec2) -> Option<(f64, f64, Vec2)> {
    let den = v.cross(w);
    if den.abs() < EPS {
        return None;
    }
    let d = q.sub(p);
    let t = d.cross(w) / den;
    let u = d.cross(v) / den;
    Some((t, u, p.add(v.scale(t))))
}

#[inline]
pub fn dist_point_to_segment(pt: Vec2, a: Vec2, b: Vec2) -> f64 {
    let v = b.sub(a);
    let l2 = v.len_sq();
    if l2 < EPS {
        return pt.dist(a);
    }
    let t = (pt.sub(a).dot(v) / l2).clamp(0.0, 1.0);
    pt.dist(a.add(v.scale(t)))
}

/// Liang-Barsky segment-vs-AABB intersection check.
pub fn segment_intersects_box(a: Vec2, b: Vec2, min: Vec2, max: Vec2) -> bool {
    clip_segment_to_box(a, b, min, max).is_some()
}

/// Clips segment (a -> b) to AABB [min, max], returning parameter interval (t0, t1) in [0, 1].
pub fn clip_segment_to_box(a: Vec2, b: Vec2, min: Vec2, max: Vec2) -> Option<(f64, f64)> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let checks = [
        (-dx, a.x - min.x),
        (dx, max.x - a.x),
        (-dy, a.y - min.y),
        (dy, max.y - a.y),
    ];
    for (p, q) in checks {
        if p.abs() < EPS {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    if t0 <= t1 {
        Some((t0, t1))
    } else {
        None
    }
}

/// Adds a rectangle as 4 independent segments (NO auto-group, matching individual side selection).
pub fn add_rectangle(
    doc: &mut Document,
    p1: Vec2,
    p2: Vec2,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
) -> Result<Vec<u64>, String> {
    let min_x = p1.x.min(p2.x);
    let max_x = p1.x.max(p2.x);
    let min_y = p1.y.min(p2.y);
    let max_y = p1.y.max(p2.y);
    if max_x - min_x < 0.1 || max_y - min_y < 0.1 {
        return Err("El rectángulo debe medir al menos 0,1 mm.".into());
    }
    let pts = [
        Vec2::new(min_x, min_y),
        Vec2::new(max_x, min_y),
        Vec2::new(max_x, max_y),
        Vec2::new(min_x, max_y),
    ];
    let mut ids = Vec::with_capacity(4);
    for i in 0..4 {
        if let Some(id) = doc.add_segment(pts[i], pts[(i + 1) % 4], kind, stroke_color, None) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Use chords long enough to survive the document's 0.05 mm segment filter.
pub fn circle_steps(radius: f64, maximum: usize) -> usize {
    let max_safe = ((std::f64::consts::TAU * radius / 0.052).floor() as usize).max(3);
    max_safe.min(maximum)
}

/// Emits a gap-free chain of segments along `pts`, skipping intermediate vertices closer
/// than `min_seg_len` so no sub-segment is ever dropped by `Document::add_segment` (0.05 mm)
/// or `PlanarGraph::MIN_SEG_LEN` (0.08 mm). Always preserves the exact start and end points.
pub fn emit_polyline_segments(
    doc: &mut Document,
    pts: &[Vec2],
    min_seg_len: f64,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
    group_id: Option<u64>,
) -> usize {
    if pts.len() < 2 {
        return 0;
    }
    let min_step = min_seg_len.max(0.055);
    let end = *pts.last().unwrap();
    let mut prev = pts[0];
    let mut added = 0usize;
    for &pt in &pts[1..pts.len() - 1] {
        if pt.dist(prev) >= min_step && pt.dist(end) >= min_step {
            if doc.add_segment(prev, pt, kind, stroke_color, group_id).is_some() {
                added += 1;
                prev = pt;
            }
        }
    }
    if prev.dist(end) >= 0.05 {
        if doc.add_segment(prev, end, kind, stroke_color, group_id).is_some() {
            added += 1;
        }
    }
    added
}

/// Adds a circular arc as a single grouped vector (`BezierPath` + chord segments sharing `group_id`).
/// Any sweep angle is subdivided into `<= 90°` cubic Bézier spans for exact circular fidelity.
pub fn add_arc_vector(
    doc: &mut Document,
    center: Vec2,
    radius: f64,
    start_ang: f64,
    end_ang: f64,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
    steps: usize,
) -> Vec<u64> {
    let sweep = end_ang - start_ang;
    if !radius.is_finite() || radius < 0.05 || sweep.abs() < 1e-6 {
        return Vec::new();
    }
    let steps = steps.max(4);
    let bp_id = doc.alloc_id();
    let group_id = Some(bp_id);

    // Build exact cubic Bézier representation (spans <= 90°)
    let n_spans = ((sweep.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize).max(1);
    let span_ang = sweep / (n_spans as f64);
    let k = (4.0 / 3.0) * (span_ang / 4.0).tan();
    let is_closed = (sweep.abs() - std::f64::consts::TAU).abs() < 1e-4;
    let mut nodes: Vec<crate::model::BezierNode> = Vec::with_capacity(if is_closed { n_spans } else { n_spans + 1 });
    let node_count = if is_closed { n_spans } else { n_spans + 1 };
    for i in 0..node_count {
        let a = start_ang + span_ang * (i as f64);
        let u = Vec2::new(a.cos() * radius, a.sin() * radius);
        let anchor = Vec2::new(center.x + u.x, center.y + u.y);
        let tangent = Vec2::new(-u.y, u.x) * k;
        let handle_in = if is_closed || i > 0 {
            Some(anchor - tangent)
        } else {
            None
        };
        let handle_out = if is_closed || i + 1 < node_count {
            Some(anchor + tangent)
        } else {
            None
        };
        nodes.push(crate::model::BezierNode {
            anchor,
            handle_in,
            handle_out,
        });
    }
    doc.bezier_paths.push(crate::model::BezierPath {
        id: bp_id,
        kind,
        stroke_color,
        closed: is_closed,
        nodes,
    });

    let mut ids = Vec::with_capacity(steps);
    for i in 0..steps {
        let a0 = start_ang + sweep * (i as f64 / steps as f64);
        let a1 = start_ang + sweep * ((i + 1) as f64 / steps as f64);
        let q0 = Vec2::new(center.x + radius * a0.cos(), center.y + radius * a0.sin());
        let q1 = Vec2::new(center.x + radius * a1.cos(), center.y + radius * a1.sin());
        if let Some(id) = doc.add_segment(q0, q1, kind, stroke_color, group_id) {
            ids.push(id);
        }
    }
    ids
}

/// Expands a clicked segment ID to its full group or, for legacy/imported ungrouped arcs
/// discretized into small straight chords, walks the smooth curved chain so the entire arc
/// is selected and manipulated as a single vector.
pub fn expand_segment_arc_or_group(doc: &Document, seg_id: u64) -> Vec<u64> {
    let Some(seed_idx) = doc.find_segment_index(seg_id) else {
        return vec![seg_id];
    };
    let seed = &doc.segments[seed_idx];
    if let Some(gid) = seed.group_id {
        let ids: Vec<u64> = doc
            .segments
            .iter()
            .filter(|s| s.group_id == Some(gid))
            .map(|s| s.id)
            .collect();
        if !ids.is_empty() {
            return ids;
        }
        return vec![seg_id];
    }

    let seed_len = seed.length();
    if seed_len < 1e-4 || seed_len > 25.0 {
        return vec![seg_id];
    }
    let kind = seed.kind;
    let eps = 0.08_f64;
    let min_turn_rad = 0.4_f64.to_radians();
    let max_turn_rad = 34.0_f64.to_radians();

    let neighbors_at = |pt: Vec2, exclude: usize| -> Vec<(usize, Vec2, Vec2)> {
        let mut out = Vec::new();
        for (i, s) in doc.segments.iter().enumerate() {
            if i == exclude || s.kind != kind || s.group_id.is_some() {
                continue;
            }
            if s.p1.dist(pt) <= eps {
                out.push((i, s.p1, s.p2));
            } else if s.p2.dist(pt) <= eps {
                out.push((i, s.p2, s.p1));
            }
        }
        out
    };

    let mut visited = std::collections::HashSet::new();
    visited.insert(seed_idx);
    let mut chain = vec![seed.id];
    let mut expected_sign: Option<f64> = None;

    let mut walk = |start_pt: Vec2, start_dir: Vec2, start_len: f64, sign_mult: f64| {
        let mut cur_idx = seed_idx;
        let mut cur_pt = start_pt;
        let mut cur_dir = start_dir;
        let mut cur_len = start_len;
        loop {
            let nbrs = neighbors_at(cur_pt, cur_idx);
            if nbrs.len() != 1 {
                break;
            }
            let (ni, np_start, np_end) = nbrs[0];
            if visited.contains(&ni) {
                break;
            }
            let next_vec = np_end - np_start;
            let next_len = next_vec.len();
            if next_len < 1e-4 || next_len > 25.0 {
                break;
            }
            let ratio = next_len / cur_len.max(1e-6);
            if !(0.35..=2.85).contains(&ratio) {
                break;
            }
            let next_dir = next_vec * (1.0 / next_len);
            let cross = cur_dir.cross(next_dir);
            let dot = cur_dir.dot(next_dir).clamp(-1.0, 1.0);
            let turn = cross.abs().atan2(dot);
            if turn < min_turn_rad || turn > max_turn_rad {
                break;
            }
            let signed_turn = cross.signum() * sign_mult;
            if let Some(es) = expected_sign {
                if signed_turn * es < 0.0 {
                    break;
                }
            } else {
                expected_sign = Some(signed_turn);
            }
            visited.insert(ni);
            chain.push(doc.segments[ni].id);
            cur_idx = ni;
            cur_pt = np_end;
            cur_dir = next_dir;
            cur_len = next_len;
        }
    };

    let d_fwd = (seed.p2 - seed.p1) * (1.0 / seed_len);
    walk(seed.p2, d_fwd, seed_len, 1.0);
    walk(seed.p1, d_fwd * -1.0, seed_len, -1.0);

    if chain.len() >= 3 {
        chain
    } else {
        vec![seg_id]
    }
}

/// Adds a circle, rendered and exported as a true circle.
pub fn add_circle(
    doc: &mut Document,
    center: Vec2,
    radius: f64,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
) -> Result<Vec<u64>, String> {
    if !radius.is_finite() || radius < 0.1 {
        return Err("El radio debe ser mayor o igual a 0,1 mm.".into());
    }
    let steps = circle_steps(radius, 128);
    Ok(add_arc_vector(
        doc,
        center,
        radius,
        0.0,
        std::f64::consts::TAU,
        kind,
        stroke_color,
        steps,
    ))
}

/// Computes the vertices of a triangle / regular polygon / star with `points >= 3` tips.
/// When `inner_r` matches the regular polygon apothem (`outer_r * cos(PI / points)`),
/// returns `points` clean polygon vertices; otherwise returns `2 * points` alternating
/// outer/inner star vertices.
pub fn star_polygon_vertices(
    center: Vec2,
    outer_r: f64,
    inner_r: f64,
    base_angle: f64,
    points: usize,
) -> Vec<Vec2> {
    let n = points.max(3);
    let regular_inner = outer_r * (std::f64::consts::PI / (n as f64)).cos();
    let is_regular = (inner_r - regular_inner).abs() <= (outer_r * 0.025).max(0.2);
    if is_regular {
        let mut verts = Vec::with_capacity(n);
        for k in 0..n {
            let a = base_angle + (k as f64) * std::f64::consts::TAU / (n as f64);
            verts.push(Vec2::new(center.x + outer_r * a.cos(), center.y + outer_r * a.sin()));
        }
        verts
    } else {
        let mut verts = Vec::with_capacity(n * 2);
        let half_step = std::f64::consts::PI / (n as f64);
        for k in 0..n {
            let a_out = base_angle + (k as f64) * std::f64::consts::TAU / (n as f64);
            let a_in = a_out + half_step;
            verts.push(Vec2::new(center.x + outer_r * a_out.cos(), center.y + outer_r * a_out.sin()));
            verts.push(Vec2::new(center.x + inner_r * a_in.cos(), center.y + inner_r * a_in.sin()));
        }
        verts
    }
}

/// Adds a triangle / polygon / star with `points >= 3` tips.
pub fn add_star_polygon(
    doc: &mut Document,
    center: Vec2,
    outer_r: f64,
    inner_r: f64,
    base_angle: f64,
    points: usize,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
) -> Result<Vec<u64>, String> {
    if !outer_r.is_finite() || outer_r < 0.2 {
        return Err("El radio debe ser mayor o igual a 0,2 mm.".into());
    }
    let inner_clamped = inner_r.clamp(outer_r * 0.04, outer_r * 0.99);
    let verts = star_polygon_vertices(center, outer_r, inner_clamped, base_angle, points);
    let mut ids = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        let a = verts[i];
        let b = verts[(i + 1) % verts.len()];
        if let Some(id) = doc.add_segment(a, b, kind, stroke_color, None) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Adds a rounded handle (stadium / slot) between p1 and p2.
pub fn add_handle(
    doc: &mut Document,
    p1: Vec2,
    p2: Vec2,
    corner_radius: Option<f64>,
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
) -> Result<Vec<u64>, String> {
    let min_x = p1.x.min(p2.x);
    let max_x = p1.x.max(p2.x);
    let min_y = p1.y.min(p2.y);
    let max_y = p1.y.max(p2.y);
    let w = max_x - min_x;
    let h = max_y - min_y;
    if w < 0.5 || h < 0.5 {
        return Err("El asa debe medir al menos 0,5 mm.".into());
    }
    let r = corner_radius
        .unwrap_or_else(|| w.min(h) * 0.5)
        .clamp(0.1, w.min(h) * 0.5);
    let arc_steps = ((std::f64::consts::FRAC_PI_2 * r / 0.12).floor() as usize).clamp(1, 8);
    let mut poly = Vec::new();
    let corners = [
        (Vec2::new(max_x - r, max_y - r), 0.0, std::f64::consts::FRAC_PI_2),
        (
            Vec2::new(min_x + r, max_y - r),
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI,
        ),
        (
            Vec2::new(min_x + r, min_y + r),
            std::f64::consts::PI,
            std::f64::consts::PI * 1.5,
        ),
        (
            Vec2::new(max_x - r, min_y + r),
            std::f64::consts::PI * 1.5,
            std::f64::consts::TAU,
        ),
    ];
    for (c, a0, a1) in corners {
        for s in 0..=arc_steps {
            let a = a0 + (a1 - a0) * (s as f64 / arc_steps as f64);
            let pt = Vec2::new(c.x + r * a.cos(), c.y + r * a.sin());
            if poly.last().map_or(true, |last: &Vec2| last.dist(pt) > 0.02) {
                poly.push(pt);
            }
        }
    }
    let group_id = Some(doc.alloc_id());
    let mut ids = Vec::new();
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        if let Some(id) = doc.add_segment(a, b, kind, stroke_color, group_id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

#[derive(Debug, Clone, Copy)]
pub struct IntersectPreview {
    pub vertex: Vec2,
    pub keep_s_is_p1: bool,
    pub keep_t_is_p1: bool,
    pub moved_s: Vec2,
    pub moved_t: Vec2,
}

pub fn compute_intersect_preview(
    s: &Segment,
    t: &Segment,
    click1: Option<Vec2>,
    click2: Option<Vec2>,
) -> Option<IntersectPreview> {
    let v = s.p2.sub(s.p1);
    let w = t.p2.sub(t.p1);
    let (tp, up, vertex) = line_line_intersection(s.p1, v, t.p1, w)?;

    let pick_keep_p1 = |seg: &Segment, param: f64, click: Option<Vec2>| -> bool {
        if param <= EPS {
            return false; // vertex before p1 -> keep p2, move p1
        }
        if param >= 1.0 - EPS {
            return true; // vertex after p2 -> keep p1, move p2
        }
        if let Some(c) = click {
            let d = seg.p2.sub(seg.p1);
            let l2 = d.len_sq();
            if l2 > EPS {
                let u = c.sub(seg.p1).dot(d) / l2;
                return u < param;
            }
        }
        vertex.dist(seg.p1) >= vertex.dist(seg.p2)
    };

    let keep_s_is_p1 = pick_keep_p1(s, tp, click1);
    let keep_t_is_p1 = pick_keep_p1(t, up, click2);
    let fixed_s = if keep_s_is_p1 { s.p1 } else { s.p2 };
    let fixed_t = if keep_t_is_p1 { t.p1 } else { t.p2 };
    if fixed_s.dist(vertex) < 1e-3 || fixed_t.dist(vertex) < 1e-3 {
        return None;
    }
    Some(IntersectPreview {
        vertex,
        keep_s_is_p1,
        keep_t_is_p1,
        moved_s: if keep_s_is_p1 { s.p2 } else { s.p1 },
        moved_t: if keep_t_is_p1 { t.p2 } else { t.p1 },
    })
}

/// Extends/trims two segments to meet at their exact intersection point (Tool 'Intersección', key I).
pub fn intersect_segments(
    doc: &mut Document,
    id1: u64,
    id2: u64,
    click1: Option<Vec2>,
    click2: Option<Vec2>,
) -> Result<Vec2, String> {
    if id1 == id2 {
        return Err("Selecciona otra línea diferente.".into());
    }
    let idx1 = doc
        .find_segment_index(id1)
        .ok_or_else(|| "Primera línea no encontrada.".to_string())?;
    let idx2 = doc
        .find_segment_index(id2)
        .ok_or_else(|| "Segunda línea no encontrada.".to_string())?;
    let prev = compute_intersect_preview(&doc.segments[idx1], &doc.segments[idx2], click1, click2)
        .ok_or_else(|| "Las líneas son paralelas o colineales y no se cruzan.".to_string())?;

    if prev.keep_s_is_p1 {
        doc.segments[idx1].p2 = prev.vertex;
    } else {
        doc.segments[idx1].p1 = prev.vertex;
    }
    if prev.keep_t_is_p1 {
        doc.segments[idx2].p2 = prev.vertex;
    } else {
        doc.segments[idx2].p1 = prev.vertex;
    }
    doc.segments[idx1].group_id = None;
    doc.segments[idx2].group_id = None;
    doc.mark_changed();
    Ok(prev.vertex)
}

/// Bidirectional F-key extend/trim from cursor position along `seg_id`:
/// Casts rays in both directions (`+u` and `-u`) from the cursor's projection onto the segment:
/// - In each direction, stops at the FIRST collision with another segment (extending if beyond the
///   current endpoint, or trimming away any part that goes past the collision).
/// - If there is no collision in a direction, extends to "infinity" (capped at 50 meters = 50,000 mm).
/// Returns `(hit_pos_dir, hit_neg_dir)`.
pub fn extend_or_trim_from_cursor_f(
    doc: &mut Document,
    seg_id: u64,
    click: Vec2,
) -> Result<(bool, bool), String> {
    const INFINITY_MM: f64 = 50_000.0; // 50 metros máximo
    let idx = doc
        .find_segment_index(seg_id)
        .ok_or_else(|| "Trazo no encontrado.".to_string())?;
    let s = doc.segments[idx].clone();
    let seg_vec = s.p2.sub(s.p1);
    let seg_len = seg_vec.len();
    if seg_len < EPS {
        return Err("Trazo demasiado corto.".into());
    }
    let u = seg_vec.scale(1.0 / seg_len);
    let t_click = (click.sub(s.p1).dot(u) / seg_len).clamp(0.0, 1.0);
    let origin = s.p1.add(seg_vec.scale(t_click));

    let mut best_pos = f64::INFINITY;
    let mut best_neg = f64::INFINITY;

    for other in &doc.segments {
        if other.id == seg_id {
            continue;
        }
        let w = other.p2.sub(other.p1);
        if let Some((t_ray, u_other, _)) = line_line_intersection(origin, u, other.p1, w) {
            if (-1e-4..=1.0 + 1e-4).contains(&u_other) {
                if t_ray > 1e-3 && t_ray < best_pos {
                    best_pos = t_ray;
                } else if t_ray < -1e-3 && (-t_ray) < best_neg {
                    best_neg = -t_ray;
                }
            }
        }
    }

    let hit_pos = best_pos.is_finite();
    let hit_neg = best_neg.is_finite();
    let d_pos = if hit_pos { best_pos } else { INFINITY_MM };
    let d_neg = if hit_neg { best_neg } else { INFINITY_MM };

    let new_p1 = origin.sub(u.scale(d_neg));
    let new_p2 = origin.add(u.scale(d_pos));
    if new_p1.dist(new_p2) < 0.05 {
        return Err("El trazo resultante es demasiado corto.".into());
    }

    doc.segments[idx].p1 = new_p1;
    doc.segments[idx].p2 = new_p2;
    doc.segments[idx].group_id = None;
    doc.mark_changed();
    Ok((hit_pos, hit_neg))
}

/// Extends (key F) or contracts (Contraer) the nearest endpoint of `seg_id` until first collision.
pub fn collide_segment(
    doc: &mut Document,
    seg_id: u64,
    click: Vec2,
    extend: bool,
) -> Result<Vec2, String> {
    let idx = doc
        .find_segment_index(seg_id)
        .ok_or_else(|| "Selecciona una línea.".to_string())?;
    let s = doc.segments[idx].clone();
    let near_p1 = click.dist(s.p1) <= click.dist(s.p2);
    let (start, other) = if near_p1 { (s.p1, s.p2) } else { (s.p2, s.p1) };
    let v = if extend {
        start.sub(other)
    } else {
        other.sub(start)
    };

    let mut best_t = f64::INFINITY;
    for (i, target) in doc.segments.iter().enumerate() {
        if i == idx {
            continue;
        }
        let w = target.p2.sub(target.p1);
        if let Some((t, u, _)) = line_line_intersection(start, v, target.p1, w) {
            if t > EPS && (extend || t < 1.0 - EPS) && u >= -EPS && u <= 1.0 + EPS {
                best_t = best_t.min(t);
            }
        }
    }
    if extend {
        for g in &doc.guides {
            let (gp, gv) = g.line_def();
            if let Some((t, _, _)) = line_line_intersection(start, v, gp, gv) {
                if t > EPS {
                    best_t = best_t.min(t);
                }
            }
        }
    }
    if !best_t.is_finite() {
        return Err(if extend {
            "No hay colisión delante de ese extremo.".into()
        } else {
            "No hay intersección interior para contraer.".into()
        });
    }
    let new_pt = start.add(v.scale(best_t));
    if near_p1 {
        doc.segments[idx].p1 = new_pt;
    } else {
        doc.segments[idx].p2 = new_pt;
    }
    doc.segments[idx].group_id = None;
    doc.mark_changed();
    Ok(new_pt)
}

/// Trims overhanging end(s) of `seg_id` that protrude past intersections with other segments (2nd press of F).
/// Endpoints that already rest on another segment are preserved; free ends sticking out past a crossing
/// are contracted back to the crossing.
pub fn trim_overhanging_ends(doc: &mut Document, seg_id: u64) -> Result<usize, String> {
    let idx = doc
        .find_segment_index(seg_id)
        .ok_or_else(|| "No hay ningún trazo cerca.".to_string())?;
    let s = doc.segments[idx].clone();
    let v = s.p2.sub(s.p1);
    let len = v.len();
    if len < 0.1 {
        return Err("Trazo demasiado corto.".into());
    }

    let touch_tol = 0.25;
    let mut p1_touches = false;
    let mut p2_touches = false;
    let mut cuts: Vec<f64> = Vec::new();

    for (i, other) in doc.segments.iter().enumerate() {
        if i == idx {
            continue;
        }
        if dist_point_to_segment(s.p1, other.p1, other.p2) <= touch_tol {
            p1_touches = true;
        }
        if dist_point_to_segment(s.p2, other.p1, other.p2) <= touch_tol {
            p2_touches = true;
        }
        let w = other.p2.sub(other.p1);
        if let Some((t, u, ip)) = line_line_intersection(s.p1, v, other.p1, w) {
            if t > EPS
                && t < 1.0 - EPS
                && u >= -EPS
                && u <= 1.0 + EPS
                && ip.dist(s.p1) > touch_tol
                && ip.dist(s.p2) > touch_tol
            {
                cuts.push(t);
            }
        }
    }

    if cuts.is_empty() {
        return Err("El trazo no tiene extremos salientes que atraviesen otros trazos.".into());
    }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    let t_first = cuts[0];
    let t_last = *cuts.last().unwrap();

    let (new_t1, new_t2) = if !p1_touches && !p2_touches && cuts.len() == 1 {
        // Only a single crossing and both ends are free: trim the shorter overhanging tail
        if t_first < 1.0 - t_first {
            (t_first, 1.0)
        } else {
            (0.0, t_first)
        }
    } else {
        (
            if !p1_touches { t_first } else { 0.0 },
            if !p2_touches { t_last } else { 1.0 },
        )
    };

    let mut trimmed = 0usize;
    if new_t1 > 0.0 {
        trimmed += 1;
    }
    if new_t2 < 1.0 {
        trimmed += 1;
    }
    if trimmed == 0 || new_t2 <= new_t1 + 1e-4 {
        return Err("No hay extremos salientes para eliminar.".into());
    }

    doc.segments[idx].p1 = s.p1.add(v.scale(new_t1));
    doc.segments[idx].p2 = s.p1.add(v.scale(new_t2));
    doc.segments[idx].group_id = None;
    doc.mark_changed();
    Ok(trimmed)
}

/// Smart Trim (key T): removes only the sub-span between crossings nearest to `click`,
/// or deletes the entire segment if there are no interior crossings.
pub fn smart_trim_segment(doc: &mut Document, seg_id: u64, click: Vec2) -> Result<bool, String> {
    let idx = doc
        .find_segment_index(seg_id)
        .ok_or_else(|| "No hay ningún vector cerca para recortar.".to_string())?;
    let s = doc.segments[idx].clone();
    let v = s.p2.sub(s.p1);
    let l2 = v.len_sq();
    if l2 < EPS {
        doc.segments.remove(idx);
        doc.mark_changed();
        return Ok(false);
    }

    let mut cuts = vec![0.0_f64, 1.0_f64];
    for (i, other) in doc.segments.iter().enumerate() {
        if i == idx {
            continue;
        }
        let w = other.p2.sub(other.p1);
        if let Some((t, u, _)) = line_line_intersection(s.p1, v, other.p1, w) {
            if t > 1e-4 && t < 1.0 - 1e-4 && u >= -1e-4 && u <= 1.0 + 1e-4 {
                cuts.push(t);
            }
        }
    }
    for g in &doc.guides {
        let (gp, gv) = g.line_def();
        if let Some((t, _, _)) = line_line_intersection(s.p1, v, gp, gv) {
            if t > 1e-4 && t < 1.0 - 1e-4 {
                cuts.push(t);
            }
        }
    }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    if cuts.len() <= 2 {
        doc.segments.remove(idx);
        doc.mark_changed();
        return Ok(false);
    }

    let t_click = (click.sub(s.p1).dot(v) / l2).clamp(0.0, 1.0);
    let mut span_idx = 0usize;
    for i in 0..(cuts.len() - 1) {
        if t_click >= cuts[i] - 1e-6 && t_click <= cuts[i + 1] + 1e-6 {
            span_idx = i;
            break;
        }
    }

    doc.segments.remove(idx);
    // Keep left part [0, cuts[span_idx]] and right part [cuts[span_idx+1], 1]
    let t_left = cuts[span_idx];
    let t_right = cuts[span_idx + 1];
    if t_left > 1e-4 {
        let p_end = s.p1.add(v.scale(t_left));
        doc.add_segment(s.p1, p_end, s.kind, s.stroke_color, None);
    }
    if 1.0 - t_right > 1e-4 {
        let p_start = s.p1.add(v.scale(t_right));
        doc.add_segment(p_start, s.p2, s.kind, s.stroke_color, None);
    }
    doc.mark_changed();
    Ok(true)
}

/// Partial erase inside AABB [min, max]: clips segments, removing only the interior portion.
pub fn erase_partial_in_box(doc: &mut Document, min: Vec2, max: Vec2) -> usize {
    let mut removed_or_clipped = 0usize;
    let old = std::mem::take(&mut doc.segments);
    for s in old {
        if let Some((t0, t1)) = clip_segment_to_box(s.p1, s.p2, min, max) {
            removed_or_clipped += 1;
            let v = s.p2.sub(s.p1);
            if t0 > 1e-4 {
                let p_mid = s.p1.add(v.scale(t0));
                if s.p1.dist(p_mid) >= 0.05 {
                    let id = doc.alloc_id();
                    doc.segments.push(Segment {
                        id,
                        p1: s.p1,
                        p2: p_mid,
                        kind: s.kind,
                        stroke_color: s.stroke_color,
                        group_id: None,
                    });
                }
            }
            if 1.0 - t1 > 1e-4 {
                let p_mid = s.p1.add(v.scale(t1));
                if p_mid.dist(s.p2) >= 0.05 {
                    let id = doc.alloc_id();
                    doc.segments.push(Segment {
                        id,
                        p1: p_mid,
                        p2: s.p2,
                        kind: s.kind,
                        stroke_color: s.stroke_color,
                        group_id: None,
                    });
                }
            }
        } else {
            doc.segments.push(s);
        }
    }
    if removed_or_clipped > 0 {
        doc.mark_changed();
    }
    removed_or_clipped
}

/// Creates a Chamfer (rounded = false) or Fillet/Radius (rounded = true) between two segments.
/// Applies an asymmetric chamfer with distances `d1` along `id1` and `d2` along `id2` from their shared corner.
pub fn corner_chamfer_asymmetric(
    doc: &mut Document,
    id1: u64,
    id2: u64,
    d1: f64,
    d2: f64,
) -> Result<(), String> {
    if id1 == id2 {
        return Err("Selecciona otra línea.".into());
    }
    if !d1.is_finite() || !d2.is_finite() || d1 <= 0.0 || d2 <= 0.0 {
        return Err("Indica medidas positivas en milímetros.".into());
    }
    let idx1 = doc.find_segment_index(id1).ok_or("Primera línea no encontrada.")?;
    let idx2 = doc.find_segment_index(id2).ok_or("Segunda línea no encontrada.")?;
    let s = doc.segments[idx1].clone();
    let t = doc.segments[idx2].clone();
    let v = s.p2.sub(s.p1);
    let w = t.p2.sub(t.p1);
    let (_, _, vertex) =
        line_line_intersection(s.p1, v, t.p1, w).ok_or("Las líneas paralelas no forman esquina.")?;

    let far_s = if vertex.dist(s.p1) > vertex.dist(s.p2) { s.p1 } else { s.p2 };
    let far_t = if vertex.dist(t.p1) > vertex.dist(t.p2) { t.p1 } else { t.p2 };
    let len_s = vertex.dist(far_s);
    let len_t = vertex.dist(far_t);
    if d1 >= len_s - 0.05 || d2 >= len_t - 0.05 {
        return Err("La medida es demasiado grande para esas líneas.".into());
    }
    let u = far_s.sub(vertex).scale(1.0 / len_s);
    let z = far_t.sub(vertex).scale(1.0 / len_t);
    let p = vertex.add(u.scale(d1));
    let q = vertex.add(z.scale(d2));
    if p.dist(q) < 0.05 {
        return Err("La medida es demasiado pequeña para esa esquina.".into());
    }
    doc.segments[idx1].p1 = far_s;
    doc.segments[idx1].p2 = p;
    doc.segments[idx1].group_id = None;
    doc.segments[idx2].p1 = q;
    doc.segments[idx2].p2 = far_t;
    doc.segments[idx2].group_id = None;
    doc.add_segment(p, q, s.kind, s.stroke_color, None);
    doc.mark_changed();
    Ok(())
}

pub fn corner_chamfer_or_fillet(
    doc: &mut Document,
    id1: u64,
    id2: u64,
    value: f64,
    rounded: bool,
) -> Result<(), String> {
    if id1 == id2 {
        return Err("Selecciona otra línea.".into());
    }
    if !value.is_finite() || value <= 0.0 {
        return Err("Indica una medida positiva en milímetros.".into());
    }
    let idx1 = doc.find_segment_index(id1).ok_or("Primera línea no encontrada.")?;
    let idx2 = doc.find_segment_index(id2).ok_or("Segunda línea no encontrada.")?;
    let s = doc.segments[idx1].clone();
    let t = doc.segments[idx2].clone();
    let v = s.p2.sub(s.p1);
    let w = t.p2.sub(t.p1);
    let (_, _, vertex) =
        line_line_intersection(s.p1, v, t.p1, w).ok_or("Las líneas paralelas no forman esquina.")?;

    let far_s = if vertex.dist(s.p1) > vertex.dist(s.p2) {
        s.p1
    } else {
        s.p2
    };
    let far_t = if vertex.dist(t.p1) > vertex.dist(t.p2) {
        t.p1
    } else {
        t.p2
    };
    let len_s = vertex.dist(far_s);
    let len_t = vertex.dist(far_t);
    let u = far_s.sub(vertex).scale(1.0 / len_s);
    let z = far_t.sub(vertex).scale(1.0 / len_t);
    let angle = u.dot(z).clamp(-1.0, 1.0).acos();
    if !angle.is_finite() || angle < 1e-4 || std::f64::consts::PI - angle < 1e-4 {
        return Err("La esquina no admite este ajuste.".into());
    }
    let offset = if rounded {
        value / (angle * 0.5).tan()
    } else {
        value
    };
    if offset >= len_s - 0.05 || offset >= len_t - 0.05 {
        return Err("La medida es demasiado grande para esas líneas.".into());
    }
    let p = vertex.add(u.scale(offset));
    let q = vertex.add(z.scale(offset));
    if p.dist(q) < 0.05 {
        return Err("La medida es demasiado pequeña para esa esquina.".into());
    }
    doc.segments[idx1].p1 = far_s;
    doc.segments[idx1].p2 = p;
    doc.segments[idx1].group_id = None;
    doc.segments[idx2].p1 = q;
    doc.segments[idx2].p2 = far_t;
    doc.segments[idx2].group_id = None;

    if !rounded {
        doc.add_segment(p, q, s.kind, s.stroke_color, None);
    } else {
        // Create a single persistent, selectable cubic Bézier spline matching the exact circular arc
        // (kappa = 4/3 * tan(arc_sweep / 4) * R).
        let arc_sweep = std::f64::consts::PI - angle;
        let kappa = (4.0 / 3.0) * (arc_sweep * 0.25).tan() * value;
        let h_p = p.sub(u.scale(kappa));
        let h_q = q.sub(z.scale(kappa));
        let bp_id = doc.alloc_id();
        doc.bezier_paths.push(crate::model::BezierPath {
            id: bp_id,
            kind: s.kind,
            stroke_color: s.stroke_color,
            nodes: vec![
                BezierNode {
                    anchor: p,
                    handle_in: None,
                    handle_out: Some(h_p),
                },
                BezierNode {
                    anchor: q,
                    handle_in: Some(h_q),
                    handle_out: None,
                },
            ],
            closed: false,
        });
        let added = rebuild_bezier_segments(doc, bp_id);
        if added == 0 {
            doc.bezier_paths.retain(|b| b.id != bp_id);
            doc.add_segment(p, q, s.kind, s.stroke_color, None);
        }
    }
    prune_orphaned_bezier_paths(doc);
    doc.mark_changed();
    Ok(())
}

/// Computes signed perpendicular offset vector for parallel copy of a segment.
pub fn parallel_segment_preview(seg: &Segment, side_pt: Vec2, dist_override: Option<f64>) -> Option<(Vec2, Vec2, f64)> {
    let v = seg.p2.sub(seg.p1).normalized()?;
    let n = Vec2::new(-v.y, v.x);
    let signed = side_pt.sub(seg.p1).dot(n);
    let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
    let dist = dist_override.unwrap_or_else(|| signed.abs());
    if dist < 0.05 {
        return None;
    }
    let off = n.scale(sign * dist);
    Some((seg.p1.add(off), seg.p2.add(off), dist))
}

/// Mirrors `ids` (or all segments if empty) across infinite line `(axis_p0, axis_dir)`.
pub fn mirror_segments(
    doc: &mut Document,
    ids: &[u64],
    axis_p0: Vec2,
    axis_dir: Vec2,
    is_copy: bool,
    copies: usize,
) -> Result<usize, String> {
    let v = axis_dir.normalized().ok_or("Eje de espejo inválido.")?;
    let n = Vec2::new(-v.y, v.x);
    let copies = copies.clamp(1, 50);

    let target_indices: Vec<usize> = if ids.is_empty() {
        (0..doc.segments.len()).collect()
    } else {
        let id_set: HashSet<u64> = ids.iter().copied().collect();
        doc.segments
            .iter()
            .enumerate()
            .filter(|(_, s)| id_set.contains(&s.id))
            .map(|(i, _)| i)
            .collect()
    };
    if target_indices.is_empty() {
        return Err("No hay trazos para espejar.".into());
    }

    let reflect = |pt: Vec2| -> Vec2 {
        let d = pt.sub(axis_p0).dot(n);
        pt.sub(n.scale(2.0 * d))
    };

    if !is_copy && copies == 1 {
        for &i in &target_indices {
            doc.segments[i].p1 = reflect(doc.segments[i].p1);
            doc.segments[i].p2 = reflect(doc.segments[i].p2);
        }
        doc.mark_changed();
        return Ok(target_indices.len());
    }

    let mut sum_d = 0.0;
    let mut max_abs_d = 0.0_f64;
    for &i in &target_indices {
        let d1 = doc.segments[i].p1.sub(axis_p0).dot(n);
        let d2 = doc.segments[i].p2.sub(axis_p0).dot(n);
        sum_d += d1 + d2;
        max_abs_d = max_abs_d.max(d1.abs()).max(d2.abs());
    }
    let mirror_dir = if sum_d >= 0.0 { -1.0 } else { 1.0 };
    let step_offset = (2.0 * max_abs_d).max(1.0);
    let originals: Vec<Segment> = target_indices.iter().map(|&i| doc.segments[i].clone()).collect();

    let mut added = 0usize;
    for k in 1..=copies {
        let is_odd = k % 2 == 1;
        let shift_mult = if is_odd { (k - 1) / 2 } else { k / 2 } as f64;
        let shift = n.scale(mirror_dir * step_offset * shift_mult);
        for orig in &originals {
            let (p1, p2) = if is_odd {
                (reflect(orig.p1).add(shift), reflect(orig.p2).add(shift))
            } else {
                (orig.p1.add(shift), orig.p2.add(shift))
            };
            if doc.add_segment(p1, p2, orig.kind, orig.stroke_color, None).is_some() {
                added += 1;
            }
        }
    }
    Ok(added)
}

/// Circular polar rotate/array:
/// - `copies == 0`: rotates `ids` (or all segments if empty) in-place without copying.
/// - `copies >= 1`: keeps originals and creates `copies` rotated copies every `angle_deg`.
/// Rotates a `GuideOrientation` around `center` by `rad` radians.
pub fn rotate_guide_orientation(ori: GuideOrientation, center: Vec2, rad: f64) -> GuideOrientation {
    let (p0, v) = crate::model::Guide {
        id: 0,
        orientation: ori,
    }
    .line_def();
    let t = center.sub(p0).dot(v);
    let closest = p0.add(v.scale(t));
    let new_origin = closest.rotate_around(center, rad);
    let (s, c) = rad.sin_cos();
    let new_dir = Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c);
    if new_dir.y.abs() <= 1e-4 {
        GuideOrientation::Horizontal(new_origin.y)
    } else if new_dir.x.abs() <= 1e-4 {
        GuideOrientation::Vertical(new_origin.x)
    } else {
        let mut angle_deg = new_dir.y.atan2(new_dir.x).to_degrees();
        while angle_deg < 0.0 {
            angle_deg += 180.0;
        }
        while angle_deg >= 180.0 {
            angle_deg -= 180.0;
        }
        GuideOrientation::Angled {
            origin: new_origin,
            angle_deg,
        }
    }
}

pub fn rotate_array_segments(
    doc: &mut Document,
    ids: &[u64],
    center: Vec2,
    angle_deg: f64,
    copies: usize,
) -> Result<usize, String> {
    if !angle_deg.is_finite() || angle_deg.abs() < 1e-5 {
        return Err("Indica un ángulo distinto de 0°.".into());
    }
    let copies = copies.min(360);
    let id_set: HashSet<u64> = ids.iter().copied().collect();

    if copies == 0 {
        let rad = angle_deg.to_radians();
        let mut rotated = 0usize;
        for s in &mut doc.segments {
            if id_set.is_empty() || id_set.contains(&s.id) {
                s.p1 = s.p1.rotate_around(center, rad);
                s.p2 = s.p2.rotate_around(center, rad);
                rotated += 1;
            }
        }
        for g in &mut doc.guides {
            if id_set.contains(&g.id) {
                g.orientation = rotate_guide_orientation(g.orientation, center, rad);
                rotated += 1;
            }
        }
        if rotated == 0 {
            return Err("No hay trazos ni guías para girar.".into());
        }
        doc.mark_changed();
        return Ok(rotated);
    }

    let originals: Vec<Segment> = if id_set.is_empty() {
        doc.segments.clone()
    } else {
        doc.segments
            .iter()
            .filter(|s| id_set.contains(&s.id))
            .cloned()
            .collect()
    };
    let orig_guides: Vec<GuideOrientation> = doc
        .guides
        .iter()
        .filter(|g| id_set.contains(&g.id))
        .map(|g| g.orientation)
        .collect();
    if originals.is_empty() && orig_guides.is_empty() {
        return Err("No hay trazos ni guías para girar y copiar.".into());
    }

    let mut added = 0usize;
    for k in 1..=copies {
        let rad = (angle_deg * (k as f64)).to_radians();
        for orig in &originals {
            let r1 = orig.p1.rotate_around(center, rad);
            let r2 = orig.p2.rotate_around(center, rad);
            if doc.add_segment(r1, r2, orig.kind, orig.stroke_color, None).is_some() {
                added += 1;
            }
        }
        for &ori in &orig_guides {
            let rot_ori = rotate_guide_orientation(ori, center, rad);
            doc.add_guide(rot_ori);
            added += 1;
        }
    }
    Ok(added)
}

/// Moves or copies a set of segment IDs by (dx, dy).
pub fn move_segments(doc: &mut Document, ids: &[u64], dx: f64, dy: f64, is_copy: bool) -> usize {
    let delta = Vec2::new(dx, dy);
    let id_set: HashSet<u64> = ids.iter().copied().collect();
    if is_copy {
        let originals: Vec<Segment> = doc
            .segments
            .iter()
            .filter(|s| id_set.contains(&s.id))
            .cloned()
            .collect();
        let mut count = 0;
        for orig in originals {
            if doc
                .add_segment(orig.p1.add(delta), orig.p2.add(delta), orig.kind, orig.stroke_color, None)
                .is_some()
            {
                count += 1;
            }
        }
        count
    } else {
        let mut count = 0;
        for s in &mut doc.segments {
            if id_set.contains(&s.id) {
                s.p1 = s.p1.add(delta);
                s.p2 = s.p2.add(delta);
                count += 1;
            }
        }
        if count > 0 {
            doc.mark_changed();
        }
        count
    }
}

/// Tolerance (mm) within which two segment endpoints are considered welded when Merge is active.
pub const VERTEX_WELD_TOL: f64 = 0.05;

/// Identifies a specific endpoint vertex (`p1` or `p2`) of a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VertexRef {
    pub seg_id: u64,
    pub is_p1: bool,
}

/// Axis for constrained scaling in `Tool::Scale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleAxis {
    X,
    Y,
}

/// Returns all segment endpoints within `tol` mm of `pos` as `(seg_id, is_p1, opposite_pt)`.
pub fn collect_welded_endpoints(doc: &Document, pos: Vec2, tol: f64) -> Vec<(u64, bool, Vec2)> {
    let mut out = Vec::new();
    for seg in &doc.segments {
        if seg.p1.dist(pos) <= tol {
            out.push((seg.id, true, seg.p2));
        }
        if seg.p2.dist(pos) <= tol {
            out.push((seg.id, false, seg.p1));
        }
    }
    out
}

/// Moves a single endpoint of a segment (G×2 / G×3).
pub fn move_segment_endpoint(
    doc: &mut Document,
    seg_id: u64,
    move_p1: bool,
    new_pt: Vec2,
) -> Result<(), String> {
    move_segment_endpoint_merged(doc, seg_id, move_p1, new_pt, false).map(|_| ())
}

/// Moves a segment endpoint, and when `merge` is true, moves all other segment endpoints
/// welded at the same original vertex position together as an inseparable joint.
pub fn move_segment_endpoint_merged(
    doc: &mut Document,
    seg_id: u64,
    move_p1: bool,
    new_pt: Vec2,
    merge: bool,
) -> Result<usize, String> {
    let idx = doc
        .find_segment_index(seg_id)
        .ok_or_else(|| "Trazo no encontrado.".to_string())?;
    let (orig_pt, fixed) = if move_p1 {
        (doc.segments[idx].p1, doc.segments[idx].p2)
    } else {
        (doc.segments[idx].p2, doc.segments[idx].p1)
    };
    if fixed.dist(new_pt) < 0.05 {
        return Err("El trazo debe medir al menos 0,05 mm.".into());
    }
    let mut to_move: Vec<(usize, bool)> = vec![(idx, move_p1)];
    if merge {
        for (i, seg) in doc.segments.iter().enumerate() {
            if seg.p1.dist(orig_pt) <= VERTEX_WELD_TOL
                && !(i == idx && move_p1)
                && seg.p2.dist(new_pt) >= 0.05
            {
                to_move.push((i, true));
            }
            if seg.p2.dist(orig_pt) <= VERTEX_WELD_TOL
                && !(i == idx && !move_p1)
                && seg.p1.dist(new_pt) >= 0.05
            {
                to_move.push((i, false));
            }
        }
    }
    for &(i, is_p1) in &to_move {
        if is_p1 {
            doc.segments[i].p1 = new_pt;
        } else {
            doc.segments[i].p2 = new_pt;
        }
        doc.segments[i].group_id = None;
    }
    doc.mark_changed();
    Ok(to_move.len())
}

/// Expands `targets` to include any other segment endpoints welded (within `tol`) to any
/// endpoint already in `targets`.
pub fn expand_stretch_targets_welded(
    doc: &Document,
    targets: &[StretchTarget],
    tol: f64,
) -> Vec<StretchTarget> {
    use std::collections::HashMap;
    let mut map: HashMap<u64, (bool, bool)> = HashMap::new();
    let mut seed_pts: Vec<Vec2> = Vec::new();
    for t in targets {
        let entry = map.entry(t.seg_id).or_insert((false, false));
        entry.0 |= t.move_p1;
        entry.1 |= t.move_p2;
        if let Some(idx) = doc.find_segment_index(t.seg_id) {
            let s = &doc.segments[idx];
            if t.move_p1 {
                seed_pts.push(s.p1);
            }
            if t.move_p2 {
                seed_pts.push(s.p2);
            }
        }
    }
    for s in &doc.segments {
        let hit_p1 = seed_pts.iter().any(|p| s.p1.dist(*p) <= tol);
        let hit_p2 = seed_pts.iter().any(|p| s.p2.dist(*p) <= tol);
        if hit_p1 || hit_p2 {
            let entry = map.entry(s.id).or_insert((false, false));
            entry.0 |= hit_p1;
            entry.1 |= hit_p2;
        }
    }
    map.into_iter()
        .map(|(seg_id, (move_p1, move_p2))| StretchTarget {
            seg_id,
            move_p1,
            move_p2,
        })
        .collect()
}

/// Scales the targeted endpoints along a single axis (`ScaleAxis::X` or `ScaleAxis::Y`)
/// relative to `center` by `factor`.
pub fn scale_endpoints_on_axis(
    doc: &mut Document,
    targets: &[StretchTarget],
    center: Vec2,
    axis: ScaleAxis,
    factor: f64,
) -> Result<usize, String> {
    if !factor.is_finite() || factor <= 0.0 {
        return Err("El factor de escala debe ser mayor que 0.".into());
    }
    let scale_pt = |p: Vec2| match axis {
        ScaleAxis::X => Vec2::new(center.x + (p.x - center.x) * factor, p.y),
        ScaleAxis::Y => Vec2::new(p.x, center.y + (p.y - center.y) * factor),
    };
    let mut moved = 0usize;
    for t in targets {
        if let Some(idx) = doc.find_segment_index(t.seg_id) {
            let s = &mut doc.segments[idx];
            let new_p1 = if t.move_p1 { scale_pt(s.p1) } else { s.p1 };
            let new_p2 = if t.move_p2 { scale_pt(s.p2) } else { s.p2 };
            if new_p1.dist(new_p2) < 0.05 {
                continue;
            }
            if new_p1 != s.p1 || new_p2 != s.p2 {
                s.p1 = new_p1;
                s.p2 = new_p2;
                if !(t.move_p1 && t.move_p2) {
                    s.group_id = None;
                }
                moved += 1;
            }
        }
    }
    if moved > 0 {
        doc.mark_changed();
    }
    Ok(moved)
}

/// Scales selected segments (or entire drawing if empty) around `origin` by `factor`.
pub fn scale_segments(doc: &mut Document, ids: &[u64], origin: Vec2, factor: f64) -> Result<(), String> {
    if !factor.is_finite() || factor <= 0.0 {
        return Err("El factor de escala debe ser mayor que 0.".into());
    }
    let scale_pt = |p: Vec2| origin.add(p.sub(origin).scale(factor));
    let id_set: HashSet<u64> = ids.iter().copied().collect();
    for s in &mut doc.segments {
        if id_set.is_empty() || id_set.contains(&s.id) {
            s.p1 = scale_pt(s.p1);
            s.p2 = scale_pt(s.p2);
        }
    }
    doc.mark_changed();
    Ok(())
}

pub const GUIDE_RGB: [u8; 3] = [88, 96, 108];

/// Convert strokes into native construction lines, preserving their selection IDs.
fn convert_to_guides(doc: &mut Document, ids: &HashSet<u64>) -> usize {
    let before = doc.guides.len();
    let mut groups = HashSet::new();
    doc.segments.retain(|s| {
        if !ids.contains(&s.id) { return true; }
        let d = s.p2 - s.p1;
        if d.len_sq() < 1e-16 { return true; }
        let orientation = if d.y.abs() < 1e-9 {
            GuideOrientation::Horizontal(s.p1.y)
        } else if d.x.abs() < 1e-9 {
            GuideOrientation::Vertical(s.p1.x)
        } else {
            GuideOrientation::Angled {
                origin: s.p1,
                angle_deg: d.y.atan2(d.x).to_degrees(),
            }
        };
        doc.guides.push(crate::model::Guide { id: s.id, orientation });
        groups.extend(s.group_id);
        false
    });
    let count = doc.guides.len() - before;
    if count > 0 {
        // A source curve must not regenerate its converted segments on export.
        doc.bezier_paths.retain(|path| !groups.contains(&path.id));
        doc.mark_changed();
    }
    count
}

/// Apply the palette's construction, fold, cut or custom color semantics.
pub fn apply_color_to_segments(doc: &mut Document, ids: &[u64], rgb: [u8; 3]) -> usize {
    let id_set: HashSet<u64> = ids.iter().copied().collect();
    if rgb == GUIDE_RGB {
        return convert_to_guides(doc, &id_set);
    }
    let mut count = 0;
    let mut touched_groups: HashSet<u64> = HashSet::new();
    for s in &mut doc.segments {
        if id_set.contains(&s.id) {
            if rgb == StrokeKind::Fold.default_rgb() {
                s.kind = StrokeKind::Fold;
                s.stroke_color = None;
            } else if rgb == StrokeKind::Cut.default_rgb() {
                s.kind = StrokeKind::Cut;
                s.stroke_color = None;
            } else {
                s.stroke_color = Some(rgb);
            }
            if let Some(gid) = s.group_id {
                touched_groups.insert(gid);
            }
            count += 1;
        }
    }
    if !touched_groups.is_empty() {
        for bp in &mut doc.bezier_paths {
            if touched_groups.contains(&bp.id) {
                if rgb == StrokeKind::Fold.default_rgb() {
                    bp.kind = StrokeKind::Fold;
                    bp.stroke_color = None;
                } else if rgb == StrokeKind::Cut.default_rgb() {
                    bp.kind = StrokeKind::Cut;
                    bp.stroke_color = None;
                } else {
                    bp.stroke_color = Some(rgb);
                }
            }
        }
    }
    if count > 0 {
        doc.mark_changed();
    }
    count
}

/// Selects all segments transitively connected by shared endpoints (tolerance in mm).
pub fn select_connected_chain(doc: &Document, start_id: u64, tol: f64) -> Vec<u64> {
    let Some(start_idx) = doc.find_segment_index(start_id) else {
        return Vec::new();
    };
    let touches = |a: &Segment, b: &Segment| {
        a.p1.dist(b.p1) <= tol
            || a.p1.dist(b.p2) <= tol
            || a.p2.dist(b.p1) <= tol
            || a.p2.dist(b.p2) <= tol
    };
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start_idx);
    queue.push_back(start_idx);
    let mut result = Vec::new();
    while let Some(cur) = queue.pop_front() {
        result.push(doc.segments[cur].id);
        for (i, seg) in doc.segments.iter().enumerate() {
            if !visited.contains(&i) && touches(&doc.segments[cur], seg) {
                visited.insert(i);
                queue.push_back(i);
            }
        }
    }
    result
}

/// Shortest connected path between `start_id` and `end_id`; if `start_id == end_id`, returns entire connected chain.
pub fn select_shortest_connected_path(doc: &Document, start_id: u64, end_id: u64, tol: f64) -> Vec<u64> {
    if start_id == end_id {
        return select_connected_chain(doc, start_id, tol);
    }
    let Some(start_idx) = doc.find_segment_index(start_id) else {
        return Vec::new();
    };
    let Some(end_idx) = doc.find_segment_index(end_id) else {
        return Vec::new();
    };
    let touches = |a: &Segment, b: &Segment| {
        a.p1.dist(b.p1) <= tol
            || a.p1.dist(b.p2) <= tol
            || a.p2.dist(b.p1) <= tol
            || a.p2.dist(b.p2) <= tol
    };
    let mut parent: HashMap<usize, Option<usize>> = HashMap::new();
    let mut queue = VecDeque::new();
    parent.insert(start_idx, None);
    queue.push_back(start_idx);
    let mut found = false;
    while let Some(cur) = queue.pop_front() {
        if cur == end_idx {
            found = true;
            break;
        }
        for (i, seg) in doc.segments.iter().enumerate() {
            if !parent.contains_key(&i) && touches(&doc.segments[cur], seg) {
                parent.insert(i, Some(cur));
                queue.push_back(i);
            }
        }
    }
    if !found {
        return vec![start_id, end_id];
    }
    let mut path = Vec::new();
    let mut cur = Some(end_idx);
    while let Some(idx) = cur {
        path.push(doc.segments[idx].id);
        cur = *parent.get(&idx).unwrap_or(&None);
    }
    path.reverse();
    path
}

/// Progressive connected selection for `Shift + click`:
/// - If `current` is empty, returns `[clicked_id]`.
/// - If `clicked_id` is unselected and directly touches `current`, returns `[clicked_id]`.
/// - If `clicked_id` is unselected and connected to `current` via a path, returns the shortest unselected path.
/// - Otherwise (clicked an already-selected segment or an unconnected one), expands by ONE unselected
///   segment directly connected to `current` that is closest to `click_pt`.
pub fn select_progressive_connected(
    doc: &Document,
    current: &HashSet<u64>,
    clicked_id: u64,
    click_pt: Vec2,
    tol: f64,
) -> Vec<u64> {
    if current.is_empty() {
        return vec![clicked_id];
    }
    let touches = |a: &Segment, b: &Segment| {
        a.p1.dist(b.p1) <= tol
            || a.p1.dist(b.p2) <= tol
            || a.p2.dist(b.p1) <= tol
            || a.p2.dist(b.p2) <= tol
    };

    // 1. If clicked_id is not yet selected, check direct connection or shortest connected path from `current`.
    if !current.contains(&clicked_id) {
        if let Some(target_idx) = doc.find_segment_index(clicked_id) {
            let target_seg = &doc.segments[target_idx];
            let touches_current = doc
                .segments
                .iter()
                .any(|s| current.contains(&s.id) && touches(s, target_seg));
            if touches_current {
                return vec![clicked_id];
            }

            // Multi-source BFS from all segments in `current` to `target_idx`.
            let mut parent: HashMap<usize, Option<usize>> = HashMap::new();
            let mut queue = VecDeque::new();
            for (i, s) in doc.segments.iter().enumerate() {
                if current.contains(&s.id) {
                    parent.insert(i, None);
                    queue.push_back(i);
                }
            }
            let mut found = false;
            while let Some(cur) = queue.pop_front() {
                if cur == target_idx {
                    found = true;
                    break;
                }
                for (i, seg) in doc.segments.iter().enumerate() {
                    if !parent.contains_key(&i) && touches(&doc.segments[cur], seg) {
                        parent.insert(i, Some(cur));
                        queue.push_back(i);
                    }
                }
            }
            if found {
                let mut added = Vec::new();
                let mut cur = Some(target_idx);
                while let Some(idx) = cur {
                    let sid = doc.segments[idx].id;
                    if !current.contains(&sid) {
                        added.push(sid);
                    }
                    cur = *parent.get(&idx).unwrap_or(&None);
                }
                added.reverse();
                return added;
            }
        }
    }

    // 2. Expand progressively by ONE unselected connected neighbor closest to `click_pt`.
    let selected_segs: Vec<&Segment> = doc
        .segments
        .iter()
        .filter(|s| current.contains(&s.id))
        .collect();
    let mut best_id: Option<u64> = None;
    let mut best_d = f64::INFINITY;
    for seg in &doc.segments {
        if current.contains(&seg.id) {
            continue;
        }
        if selected_segs.iter().any(|sel| touches(sel, seg)) {
            let d = dist_point_to_segment(click_pt, seg.p1, seg.p2);
            if d < best_d {
                best_d = d;
                best_id = Some(seg.id);
            }
        }
    }
    best_id.into_iter().collect()
}

/// Snaps `target` relative to `origin` to the nearest 45° increment (0°, 45°, 90°, 135°, ...).
pub fn snap_ortho_45(origin: Vec2, target: Vec2) -> Vec2 {
    let d = target.sub(origin);
    if d.len_sq() < 1e-12 {
        return target;
    }
    let ang = d.y.atan2(d.x);
    let step = std::f64::consts::FRAC_PI_4;
    let snapped_ang = (ang / step).round() * step;
    let dir = Vec2::new(snapped_ang.cos(), snapped_ang.sin());
    let proj = d.dot(dir).max(0.0);
    origin.add(dir.scale(proj))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StretchTarget {
    pub seg_id: u64,
    pub move_p1: bool,
    pub move_p2: bool,
}

/// Collects segments and which of their endpoints fall inside `[min, max]`.
/// Segments completely inside have both `move_p1` and `move_p2` = true;
/// segments partially inside only move the endpoint(s) inside the box.
pub fn collect_stretch_targets(doc: &Document, min: Vec2, max: Vec2) -> Vec<StretchTarget> {
    let in_box = |p: Vec2| p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y;
    let mut targets = Vec::new();
    for s in &doc.segments {
        let move_p1 = in_box(s.p1);
        let move_p2 = in_box(s.p2);
        if move_p1 || move_p2 {
            targets.push(StretchTarget {
                seg_id: s.id,
                move_p1,
                move_p2,
            });
        }
    }
    targets
}

/// Applies `(dx, dy)` displacement to the wrapped endpoints in `targets`.
pub fn apply_stretch(doc: &mut Document, targets: &[StretchTarget], dx: f64, dy: f64) -> usize {
    let delta = Vec2::new(dx, dy);
    let mut count = 0usize;
    for t in targets {
        if let Some(idx) = doc.find_segment_index(t.seg_id) {
            let s = &mut doc.segments[idx];
            if t.move_p1 {
                s.p1 = s.p1.add(delta);
            }
            if t.move_p2 {
                s.p2 = s.p2.add(delta);
            }
            count += 1;
        }
    }
    if count > 0 {
        doc.mark_changed();
    }
    count
}

/// Parses two numbers `"X Y"` separated by whitespace (accepts `.` or `,` as decimal separator).
pub fn parse_xy_pair(input: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = input.split_whitespace().collect();
    if parts.len() != 2 {
        return None;
    }
    let x = parts[0].replace(',', ".").parse::<f64>().ok()?;
    let y = parts[1].replace(',', ".").parse::<f64>().ok()?;
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

/// Evaluates a cubic Bézier curve into `steps + 1` points.
pub fn sample_cubic_bezier(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2, steps: usize) -> Vec<Vec2> {
    let steps = steps.max(4);
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let mt = 1.0 - t;
        let x = mt * mt * mt * p0.x
            + 3.0 * mt * mt * t * c1.x
            + 3.0 * mt * t * t * c2.x
            + t * t * t * p3.x;
        let y = mt * mt * mt * p0.y
            + 3.0 * mt * mt * t * c1.y
            + 3.0 * mt * t * t * c2.y
            + t * t * t * p3.y;
        pts.push(Vec2::new(x, y));
    }
    pts
}

/// Regenerates all sampled `Segment`s in `doc.segments` belonging to `BezierPath` `path_id`
/// (`group_id == Some(path_id)`). Returns the number of generated segments.
pub fn rebuild_bezier_segments(doc: &mut Document, path_id: u64) -> usize {
    let Some(bp) = doc.bezier_paths.iter().find(|b| b.id == path_id).cloned() else {
        return 0;
    };
    doc.segments.retain(|s| s.group_id != Some(path_id));
    if bp.nodes.len() < 2 {
        doc.mark_changed();
        return 0;
    }
    let span_count = if bp.closed {
        bp.nodes.len()
    } else {
        bp.nodes.len() - 1
    };
    let mut added = 0usize;
    for i in 0..span_count {
        let n0 = &bp.nodes[i];
        let n1 = &bp.nodes[(i + 1) % bp.nodes.len()];
        if n0.handle_out.is_none() && n1.handle_in.is_none() {
            if doc
                .add_segment(n0.anchor, n1.anchor, bp.kind, bp.stroke_color, Some(bp.id))
                .is_some()
            {
                added += 1;
            }
        } else {
            let c1 = n0.handle_out.unwrap_or(n0.anchor);
            let c2 = n1.handle_in.unwrap_or(n1.anchor);
            let pts = sample_cubic_bezier(n0.anchor, c1, c2, n1.anchor, 32);
            added += emit_polyline_segments(doc, &pts, 0.12, bp.kind, bp.stroke_color, Some(bp.id));
        }
    }
    doc.mark_changed();
    added
}

/// Use native curves only while their CAD samples still form the original
/// contiguous path. A partial cut, hidden layer or recoloring must stay visible.
pub fn intact_curves<'a>(doc: &'a Document, circles: &HashSet<u64>) -> HashMap<u64, &'a crate::model::BezierPath> {
    let mut paths: HashMap<_,_> = doc.bezier_paths.iter()
        .filter(|p| p.nodes.len() >= 2).map(|p| (p.id,p)).collect();
    if paths.is_empty() {return paths;}
    let mut ends = HashMap::new();
    for s in &doc.segments {
        let Some(id) = s.group_id else {continue};
        let Some(path) = paths.get(&id) else {continue};
        let prev = ends.insert(id,s.p2).unwrap_or(path.nodes[0].anchor);
        if s.kind != path.kind || s.stroke_color != path.stroke_color
            || circles.contains(&s.id) || s.p1.dist(prev) > 1e-5 {
            paths.remove(&id);
        }
    }
    paths.retain(|id,p| {
        let last = if p.closed {0} else {p.nodes.len()-1};
        ends.get(id).is_some_and(|pt| pt.dist(p.nodes[last].anchor) < 1e-5)
    });
    paths
}

/// Removes any `BezierPath` from `doc.bezier_paths` whose sampled segments have all been deleted.
pub fn prune_orphaned_bezier_paths(doc: &mut Document) {
    if doc.bezier_paths.is_empty() {
        return;
    }
    doc.bezier_paths
        .retain(|bp| doc.segments.iter().any(|s| s.group_id == Some(bp.id)));
}

/// Parallel offset for a guide.
pub fn parallel_guide(ori: GuideOrientation, side_pt: Vec2, dist_override: Option<f64>) -> Option<GuideOrientation> {
    match ori {
        GuideOrientation::Horizontal(y) => {
            let signed = side_pt.y - y;
            let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
            let dist = dist_override.unwrap_or_else(|| signed.abs());
            if dist < 0.05 {
                return None;
            }
            Some(GuideOrientation::Horizontal(y + sign * dist))
        }
        GuideOrientation::Vertical(x) => {
            let signed = side_pt.x - x;
            let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
            let dist = dist_override.unwrap_or_else(|| signed.abs());
            if dist < 0.05 {
                return None;
            }
            Some(GuideOrientation::Vertical(x + sign * dist))
        }
        GuideOrientation::Angled { origin, angle_deg } => {
            let rad = angle_deg.to_radians();
            let n = Vec2::new(-rad.sin(), rad.cos());
            let signed = side_pt.sub(origin).dot(n);
            let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
            let dist = dist_override.unwrap_or_else(|| signed.abs());
            if dist < 0.05 {
                return None;
            }
            Some(GuideOrientation::Angled {
                origin: origin.add(n.scale(sign * dist)),
                angle_deg,
            })
        }
    }
}

/// Translates a `GuideOrientation` by `(dx, dy)`.
pub fn translate_guide(ori: GuideOrientation, dx: f64, dy: f64) -> GuideOrientation {
    match ori {
        GuideOrientation::Horizontal(y) => GuideOrientation::Horizontal(y + dy),
        GuideOrientation::Vertical(x) => GuideOrientation::Vertical(x + dx),
        GuideOrientation::Angled { origin, angle_deg } => GuideOrientation::Angled {
            origin: Vec2::new(origin.x + dx, origin.y + dy),
            angle_deg,
        },
    }
}

/// Moves or copies guides whose IDs are in `ids` by `(dx, dy)`.
pub fn move_guides(doc: &mut Document, ids: &[u64], dx: f64, dy: f64, is_copy: bool) -> usize {
    let id_set: HashSet<u64> = ids.iter().copied().collect();
    if is_copy {
        let originals: Vec<GuideOrientation> = doc
            .guides
            .iter()
            .filter(|g| id_set.contains(&g.id))
            .map(|g| g.orientation)
            .collect();
        let mut count = 0;
        for ori in originals {
            doc.add_guide(translate_guide(ori, dx, dy));
            count += 1;
        }
        count
    } else {
        let mut count = 0;
        for g in &mut doc.guides {
            if id_set.contains(&g.id) {
                g.orientation = translate_guide(g.orientation, dx, dy);
                count += 1;
            }
        }
        if count > 0 {
            doc.mark_changed();
        }
        count
    }
}

// ============================================================================
// TANGENT TOOL GEOMETRY (4.1: 3-trace incircle, 4.2: 2-trace + R, 4.3: snap)
// ============================================================================

#[derive(Debug, Clone)]
pub struct DetectedCircle {
    pub center: Vec2,
    pub radius: f64,
    pub seg_ids: Vec<u64>,
    pub rgb: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct TangentCircleResult {
    pub center: Vec2,
    pub radius: f64,
    pub touch_points: Vec<Vec2>,
}

/// Extracts a supporting infinite line `(point_on_line, unit_dir, reference_mid)` for either
/// a Segment ID or a Guide ID.
fn trace_line_info(doc: &Document, id: u64, click: Vec2) -> Option<(Vec2, Vec2, Vec2)> {
    if let Some(idx) = doc.find_segment_index(id) {
        let s = &doc.segments[idx];
        let dir = s.p2.sub(s.p1).normalized()?;
        return Some((s.p1, dir, s.midpoint()));
    }
    if let Some(g) = doc.guides.iter().find(|g| g.id == id) {
        let (p0, v) = g.line_def();
        let proj_t = click.sub(p0).dot(v);
        let proj = p0.add(v.scale(proj_t));
        return Some((p0, v, proj));
    }
    None
}

fn project_point_to_line(pt: Vec2, p0: Vec2, unit_dir: Vec2) -> Vec2 {
    let t = pt.sub(p0).dot(unit_dir);
    p0.add(unit_dir.scale(t))
}

/// 4.1) Computes the interior circle tangent to 3 selected traces (segments or guides).
/// Handles both triangles (incircle) and U-channels (2 parallel traces + 1 transversal).
pub fn tangent_circle_3_traces(
    doc: &Document,
    ids: [u64; 3],
    clicks: [Vec2; 3],
) -> Result<TangentCircleResult, String> {
    if ids[0] == ids[1] || ids[1] == ids[2] || ids[0] == ids[2] {
        return Err("Selecciona 3 trazos distintos.".into());
    }
    let l0 = trace_line_info(doc, ids[0], clicks[0])
        .ok_or_else(|| "Primer trazo no encontrado.".to_string())?;
    let l1 = trace_line_info(doc, ids[1], clicks[1])
        .ok_or_else(|| "Segundo trazo no encontrado.".to_string())?;
    let l2 = trace_line_info(doc, ids[2], clicks[2])
        .ok_or_else(|| "Tercer trazo no encontrado.".to_string())?;

    let lines = [l0, l1, l2];
    let i01 = line_line_intersection(l0.0, l0.1, l1.0, l1.1).map(|x| x.2);
    let i12 = line_line_intersection(l1.0, l1.1, l2.0, l2.1).map(|x| x.2);
    let i20 = line_line_intersection(l2.0, l2.1, l0.0, l0.1).map(|x| x.2);

    // Case A: General triangle (all 3 pairwise intersections exist)
    // Evaluate all 4 tritangent circles (1 incircle + 3 excircles) and pick the unique one
    // that lies on the INTERIOR side of all 3 actual selected segments (handles both closed
    // triangles AND open V/cup/trapezoid arrangements where the segments are on one side of a line!).
    if let (Some(c_pt), Some(a_pt), Some(b_pt)) = (i01, i12, i20) {
        let area2 = b_pt.sub(a_pt).cross(c_pt.sub(a_pt)).abs();
        if area2 > 1e-4 {
            let side_a = b_pt.dist(c_pt);
            let side_b = c_pt.dist(a_pt);
            let side_c = a_pt.dist(b_pt);

            // Interior reference point: centroid of the 3 selected segments' midpoints & click points
            let ref_pt = Vec2::new(
                (l0.2.x + l1.2.x + l2.2.x + clicks[0].x + clicks[1].x + clicks[2].x) / 6.0,
                (l0.2.y + l1.2.y + l2.2.y + clicks[0].y + clicks[1].y + clicks[2].y) / 6.0,
            );

            // 4 tritangent candidates: (wa, wb, wc)
            let weights = [
                (side_a, side_b, side_c),   // Incenter
                (-side_a, side_b, side_c),  // Excenter opposite A
                (side_a, -side_b, side_c),  // Excenter opposite B
                (side_a, side_b, -side_c),  // Excenter opposite C
            ];

            let mut best: Option<(usize, f64, Vec2, f64)> = None; // (matching_sides, dist_to_ref, center, radius)
            for (wa, wb, wc) in weights {
                let denom = wa + wb + wc;
                if denom.abs() < 1e-5 {
                    continue;
                }
                let center = Vec2::new(
                    (wa * a_pt.x + wb * b_pt.x + wc * c_pt.x) / denom,
                    (wa * a_pt.y + wb * b_pt.y + wc * c_pt.y) / denom,
                );
                let radius = (area2 / denom).abs();
                if !radius.is_finite() || radius < 0.1 {
                    continue;
                }
                // Count how many of the 3 traces have `center` on the SAME side as `ref_pt`
                let mut same_sides = 0usize;
                for (p0, dir, _) in &lines {
                    let n = Vec2::new(-dir.y, dir.x);
                    let s_c = center.sub(*p0).dot(n);
                    let s_r = ref_pt.sub(*p0).dot(n);
                    if s_c * s_r > 0.0 {
                        same_sides += 1;
                    }
                }
                let d_ref = center.dist(ref_pt);
                let better = match best {
                    None => true,
                    Some((best_sides, best_d, _, _)) => {
                        same_sides > best_sides || (same_sides == best_sides && d_ref < best_d)
                    }
                };
                if better {
                    best = Some((same_sides, d_ref, center, radius));
                }
            }

            if let Some((_, _, center, radius)) = best {
                let touch_points = lines
                    .iter()
                    .map(|(p0, dir, _)| project_point_to_line(center, *p0, *dir))
                    .collect();
                return Ok(TangentCircleResult {
                    center,
                    radius,
                    touch_points,
                });
            }
        }
        return Err("Los 3 trazos se cortan en un mismo punto y no forman un recinto interior válido.".into());
    }

    // Case B: Exactly two lines are parallel and the third crosses both (e.g. U-shape / 3 sides of rectangle)
    let parallel_pair = if i01.is_none() && i12.is_some() && i20.is_some() {
        Some((0usize, 1usize, 2usize))
    } else if i12.is_none() && i01.is_some() && i20.is_some() {
        Some((1, 2, 0))
    } else if i20.is_none() && i01.is_some() && i12.is_some() {
        Some((2, 0, 1))
    } else {
        None
    };

    if let Some((pa, pb, tr)) = parallel_pair {
        let (p_a, u_a, m_a) = lines[pa];
        let (p_b, _, m_b) = lines[pb];
        let (p_t, u_t, m_t) = lines[tr];

        let n_a = Vec2::new(-u_a.y, u_a.x);
        let signed_sep = p_b.sub(p_a).dot(n_a);
        let sep = signed_sep.abs();
        if sep < 0.2 {
            return Err("Las dos líneas paralelas están demasiado cerca.".into());
        }
        let radius = sep * 0.5;
        let mid_pt = p_a.add(n_a.scale(signed_sep * 0.5));
        let (_, _, cross_pt) = line_line_intersection(mid_pt, u_a, p_t, u_t)
            .ok_or_else(|| "El tercer trazo es paralelo a los otros dos.".to_string())?;

        let n_t = Vec2::new(-u_t.y, u_t.x);
        let proj = u_a.dot(n_t).abs();
        if proj < EPS {
            return Err("Los trazos no permiten un círculo tangente.".into());
        }
        let step = radius / proj;
        let c_plus = cross_pt.add(u_a.scale(step));
        let c_minus = cross_pt.add(u_a.scale(-step));

        // Pick the interior candidate closest to the centroid of the 3 trace midpoints / clicks
        let ref_center = Vec2::new(
            (m_a.x + m_b.x + m_t.x + clicks[0].x + clicks[1].x + clicks[2].x) / 6.0,
            (m_a.y + m_b.y + m_t.y + clicks[0].y + clicks[1].y + clicks[2].y) / 6.0,
        );
        let center = if c_plus.dist(ref_center) <= c_minus.dist(ref_center) {
            c_plus
        } else {
            c_minus
        };
        let touch_points = lines
            .iter()
            .map(|(p0, dir, _)| project_point_to_line(center, *p0, *dir))
            .collect();
        return Ok(TangentCircleResult {
            center,
            radius,
            touch_points,
        });
    }

    Err("Los 3 trazos son paralelos o no forman un recinto interior válido.".into())
}

/// 4.2) Computes an interior circle of given `radius` tangent to 2 selected traces (segments or guides).
pub fn tangent_circle_2_traces_radius(
    doc: &Document,
    ids: [u64; 2],
    clicks: [Vec2; 2],
    radius: f64,
) -> Result<TangentCircleResult, String> {
    if !radius.is_finite() || radius < 0.1 {
        return Err("El radio debe ser mayor o igual a 0,1 mm.".into());
    }
    if ids[0] == ids[1] {
        return Err("Selecciona 2 trazos distintos.".into());
    }
    let (p0, dir0, mid0) = trace_line_info(doc, ids[0], clicks[0])
        .ok_or_else(|| "Primer trazo no encontrado.".to_string())?;
    let (p1, dir1, mid1) = trace_line_info(doc, ids[1], clicks[1])
        .ok_or_else(|| "Segundo trazo no encontrado.".to_string())?;

    if let Some((_, _, vertex)) = line_line_intersection(p0, dir0, p1, dir1) {
        // Choose direction along each trace pointing into the interior (from vertex toward click/midpoint)
        let interior_dir = |line_p: Vec2, unit_d: Vec2, mid: Vec2, click: Vec2| -> Vec2 {
            let proj_click = project_point_to_line(click, line_p, unit_d);
            let vc = proj_click.sub(vertex);
            if vc.len() > 0.5 {
                let s = if vc.dot(unit_d) >= 0.0 { 1.0 } else { -1.0 };
                return unit_d.scale(s);
            }
            let vm = mid.sub(vertex);
            if vm.len() > 1e-4 {
                let s = if vm.dot(unit_d) >= 0.0 { 1.0 } else { -1.0 };
                return unit_d.scale(s);
            }
            unit_d
        };

        let u0 = interior_dir(p0, dir0, mid0, clicks[0]);
        let u1 = interior_dir(p1, dir1, mid1, clicks[1]);

        let bisector = u0
            .add(u1)
            .normalized()
            .ok_or_else(|| "Los dos trazos son colineales.".to_string())?;
        let sin_half = u0.cross(bisector).abs();
        if sin_half < 1e-5 {
            return Err("Los dos trazos son casi paralelos.".into());
        }
        let dist = radius / sin_half;
        let center = vertex.add(bisector.scale(dist));
        let touch_points = vec![
            project_point_to_line(center, p0, dir0),
            project_point_to_line(center, p1, dir1),
        ];
        return Ok(TangentCircleResult {
            center,
            radius,
            touch_points,
        });
    }

    // Parallel lines: only valid if diameter matches separation
    let n0 = Vec2::new(-dir0.y, dir0.x);
    let signed_sep = p1.sub(p0).dot(n0);
    let sep = signed_sep.abs();
    if (sep - 2.0 * radius).abs() > 0.5 {
        return Err(format!(
            "Los trazos son paralelos a {:.1} mm; para ser tangente a ambos el radio debe ser {:.1} mm.",
            sep,
            sep * 0.5
        ));
    }
    let mid_line_pt = p0.add(n0.scale(signed_sep * 0.5));
    let avg_click = clicks[0].mid(clicks[1]);
    let center = project_point_to_line(avg_click, mid_line_pt, dir0);
    let touch_points = vec![
        project_point_to_line(center, p0, dir0),
        project_point_to_line(center, p1, dir1),
    ];
    Ok(TangentCircleResult {
        center,
        radius,
        touch_points,
    })
}

/// Detects circular entities in `Document` (circles created by `add_circle`, grouped polygons,
/// or ungrouped closed circular loops of >= 12 segments).
pub fn detect_circles(doc: &Document) -> Vec<DetectedCircle> {
    let mut circles = Vec::new();

    // 1. Grouped circles (standard `add_circle` creates segments with shared group_id)
    let mut groups: HashMap<u64, Vec<&Segment>> = HashMap::new();
    for s in &doc.segments {
        if let Some(gid) = s.group_id {
            groups.entry(gid).or_default().push(s);
        }
    }
    for (_, segs) in groups {
        if segs.len() < 12 {
            continue;
        }
        if let Some(c) = fit_circle_from_segments(&segs) {
            circles.push(c);
        }
    }

    // 2. Ungrouped closed circular loops (e.g. DXF/SVG imports)
    let ungrouped: Vec<&Segment> = doc.segments.iter().filter(|s| s.group_id.is_none()).collect();
    if ungrouped.len() >= 12 {
        let mut visited = vec![false; ungrouped.len()];
        // Index both endpoints once instead of comparing every pair of segments.
        const TOL: f64 = 0.25;
        let cell = |p: Vec2| ((p.x / TOL).floor() as i64, (p.y / TOL).floor() as i64);
        let mut cells: HashMap<_, Vec<usize>> = HashMap::with_capacity(2 * ungrouped.len());
        for (i, s) in ungrouped.iter().enumerate() {
            cells.entry(cell(s.p1)).or_default().push(i);
            cells.entry(cell(s.p2)).or_default().push(i);
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        for start in 0..ungrouped.len() {
            if visited[start] {
                continue;
            }
            comp.clear();
            visited[start] = true;
            q.push_back(start);
            while let Some(u) = q.pop_front() {
                let s = ungrouped[u];
                comp.push(s);
                for p in [s.p1, s.p2] {
                    let (x, y) = cell(p);
                    for dx in -1..=1 {
                        for dy in -1..=1 {
                            let key = (x.saturating_add(dx), y.saturating_add(dy));
                            let Some(bucket) = cells.get(&key) else { continue };
                            for &v in bucket {
                                if visited[v] {
                                    continue;
                                }
                                let other = ungrouped[v];
                                if (p - other.p1).len_sq() < TOL * TOL
                                    || (p - other.p2).len_sq() < TOL * TOL
                                {
                                    visited[v] = true;
                                    q.push_back(v);
                                }
                            }
                        }
                    }
                }
            }
            if let Some(c) = fit_circle_from_segments(&comp) {
                circles.push(c);
            }
        }
    }

    circles.sort_unstable_by_key(|c| c.seg_ids[0]);
    circles
}

fn fit_circle_from_segments(segs: &[&Segment]) -> Option<DetectedCircle> {
    if segs.len() < 12 {
        return None;
    }
    // Check average segment length uniformity (rejects stadium handles which have long straight sides)
    let mut total_len = 0.0;
    let mut max_len = 0.0_f64;
    let rgb = segs[0].effective_rgb();
    for s in segs {
        if s.kind != segs[0].kind || s.effective_rgb() != rgb {
            return None;
        }
        let l = s.length();
        total_len += l;
        max_len = max_len.max(l);
    }
    let avg_len = total_len / (segs.len() as f64);
    if avg_len < 1e-4 || max_len > avg_len * 2.5 {
        return None;
    }

    // Center estimate from vertex average
    let mut sx = 0.0;
    let mut sy = 0.0;
    for s in segs {
        sx += s.p1.x + s.p2.x;
        sy += s.p1.y + s.p2.y;
    }
    let n2 = (segs.len() * 2) as f64;
    let center = Vec2::new(sx / n2, sy / n2);

    let mut r_sum = 0.0;
    for s in segs {
        r_sum += s.p1.dist(center) + s.p2.dist(center);
    }
    let radius = r_sum / n2;
    if !radius.is_finite() || radius < 0.09999 {
        return None;
    }

    let max_err = (radius * 0.025).max(0.12);
    for s in segs {
        if (s.p1.dist(center) - radius).abs() > max_err
            || (s.p2.dist(center) - radius).abs() > max_err
        {
            return None;
        }
    }

    // Never close a partial cut on screen or when exporting it to a plotter.
    // Neighbouring chords must share a vertex, irrespective of drawing direction.
    let mut degrees = HashMap::with_capacity(segs.len());
    for s in segs {
        for p in [s.p1, s.p2] {
            let key = ((p.x * 10000.0).round() as i64, (p.y * 10000.0).round() as i64);
            *degrees.entry(key).or_insert(0usize) += 1;
        }
    }
    if degrees.values().any(|&degree| degree != 2)
        || (total_len / (std::f64::consts::TAU * radius) - 1.0).abs() > 0.025
    {
        return None;
    }

    Some(DetectedCircle {
        rgb,
        center,
        radius,
        seg_ids: segs.iter().map(|s| s.id).collect(),
    })
}

/// 4.3a) Magnetic tangent snap when drawing a line from `start` toward `cursor` (or moving an endpoint).
/// Returns `Some((adjusted_start, tangent_end_pt, circle_center))` when `cursor` is near a circle's tangent point.
/// Also handles circle-to-circle common tangents if `start` lies on another circle!
pub fn snap_line_endpoint_tangent(
    doc: &Document,
    start: Vec2,
    cursor: Vec2,
    tol: f64,
) -> Option<(Vec2, Vec2, Vec2)> {
    tangent_on_circles(&detect_circles(doc), start, cursor, tol)
}

pub fn tangent_on_circles(
    circles: &[DetectedCircle],
    start: Vec2,
    cursor: Vec2,
    tol: f64,
) -> Option<(Vec2, Vec2, Vec2)> {
    if circles.is_empty() {
        return None;
    }

    // Check if `start` lies on an existing circle (for circle-to-circle common tangents)
    let start_circle = circles
        .iter()
        .find(|c| (start.dist(c.center) - c.radius).abs() <= (c.radius * 0.04).max(0.5));

    let mut best_d = tol * 2.2;
    let mut best: Option<(Vec2, Vec2, Vec2)> = None;

    for c in circles {
        // Skip if cursor is nowhere near this circle's bounding ring
        let cursor_ring_dist = (cursor.dist(c.center) - c.radius).abs();
        if cursor_ring_dist > tol * 3.0 {
            continue;
        }

        // Option 1: Circle-to-circle common tangent if start is on a different circle
        if let Some(sc) = start_circle {
            if sc.center.dist(c.center) > 1e-3 {
                let v = c.center.sub(sc.center);
                let dist = v.len();
                let base_ang = v.y.atan2(v.x);
                // External tangents
                if dist > (sc.radius - c.radius).abs() + 1e-4 {
                    let cos_a = ((sc.radius - c.radius) / dist).clamp(-1.0, 1.0);
                    let a = cos_a.acos();
                    for sign in [-1.0_f64, 1.0_f64] {
                        let ang = base_ang + sign * a;
                        let n = Vec2::new(ang.cos(), ang.sin());
                        let t1 = sc.center.add(n.scale(sc.radius));
                        let t2 = c.center.add(n.scale(c.radius));
                        let d = cursor.dist(t2);
                        if d < best_d {
                            best_d = d;
                            best = Some((t1, t2, c.center));
                        }
                    }
                }
                // Internal tangents
                if dist > sc.radius + c.radius + 1e-4 {
                    let cos_a = ((sc.radius + c.radius) / dist).clamp(-1.0, 1.0);
                    let a = cos_a.acos();
                    for sign in [-1.0_f64, 1.0_f64] {
                        let ang = base_ang + sign * a;
                        let n = Vec2::new(ang.cos(), ang.sin());
                        let t1 = sc.center.add(n.scale(sc.radius));
                        let t2 = c.center.sub(n.scale(c.radius));
                        let d = cursor.dist(t2);
                        if d < best_d {
                            best_d = d;
                            best = Some((t1, t2, c.center));
                        }
                    }
                }
            }
        }

        // Option 2: Point-to-circle tangent from `start` to circle `c`
        let d_sc = start.dist(c.center);
        if d_sc > c.radius + 1e-4 {
            let phi = (start.y - c.center.y).atan2(start.x - c.center.x);
            let theta = (c.radius / d_sc).clamp(-1.0, 1.0).acos();
            for sign in [-1.0_f64, 1.0_f64] {
                let ang = phi + sign * theta;
                let t_pt = Vec2::new(
                    c.center.x + c.radius * ang.cos(),
                    c.center.y + c.radius * ang.sin(),
                );
                let d = cursor.dist(t_pt);
                if d < best_d {
                    best_d = d;
                    best = Some((start, t_pt, c.center));
                }
            }
        }
    }

    best
}

/// 4.3b) Unified magnetic tangent collision snap when moving ANY selection `moving_ids`
/// (a single line, a group/multi-selection of lines, or a circle!) by `delta`.
/// Handles:
/// - Moving line(s)/group colliding with a stationary circle (picks the closest line in the group!)
/// - Moving circle colliding with a stationary line (regardless of where the circle was grabbed!)
/// - Moving circle colliding with a stationary circle (external/internal tangency!)
/// Returns `Some((adjusted_delta, tangent_contact_point, circle_center))`.
pub fn snap_moved_elements_tangent(
    doc: &Document,
    moving_ids: &HashSet<u64>,
    delta: Vec2,
    tol: f64,
) -> Option<(Vec2, Vec2, Vec2)> {
    if moving_ids.is_empty() {
        return None;
    }

    tangent_on_move(doc, &detect_circles(doc), moving_ids, delta, tol)
}

pub fn tangent_on_move(
    doc: &Document,
    all_circles: &[DetectedCircle],
    moving_ids: &HashSet<u64>,
    delta: Vec2,
    tol: f64,
) -> Option<(Vec2, Vec2, Vec2)> {
    if all_circles.is_empty() {
        return None;
    }
    let mut moving_circles: Vec<&DetectedCircle> = Vec::new();
    let mut static_circles: Vec<&DetectedCircle> = Vec::new();
    let mut circle_seg_ids: HashSet<u64> = HashSet::new();

    for c in all_circles {
        for &sid in &c.seg_ids {
            circle_seg_ids.insert(sid);
        }
        let any_moving = c.seg_ids.iter().any(|id| moving_ids.contains(id));
        if any_moving {
            moving_circles.push(c);
        } else {
            static_circles.push(c);
        }
    }

    let mut best_err = tol;
    let mut best: Option<(Vec2, Vec2, Vec2)> = None;

    // 1. Moving line(s) / group -> stationary circle(s)
    if !static_circles.is_empty() {
        for s in &doc.segments {
            if !moving_ids.contains(&s.id) || circle_seg_ids.contains(&s.id) {
                continue;
            }
            let Some(dir) = s.p2.sub(s.p1).normalized() else { continue };
            let seg_len = s.p1.dist(s.p2);
            let n = Vec2::new(-dir.y, dir.x);
            let p1_m = s.p1.add(delta);

            for c in &static_circles {
                let t_along = c.center.sub(p1_m).dot(dir);
                let margin = c.radius + tol * 1.5;
                if t_along < -margin || t_along > seg_len + margin {
                    continue;
                }
                let signed_dist = c.center.sub(p1_m).dot(n);
                let err = (signed_dist.abs() - c.radius).abs();
                if err < best_err {
                    best_err = err;
                    let sign = if signed_dist >= 0.0 { 1.0 } else { -1.0 };
                    let corr = n.scale(signed_dist - sign * c.radius);
                    let adj_delta = delta.add(corr);
                    let touch = c.center.sub(n.scale(sign * c.radius));
                    best = Some((adj_delta, touch, c.center));
                }
            }
        }
    }

    // 2. Moving circle(s) -> stationary line(s)
    if !moving_circles.is_empty() {
        for mc in &moving_circles {
            let c_moved = mc.center.add(delta);
            for s in &doc.segments {
                if moving_ids.contains(&s.id) || circle_seg_ids.contains(&s.id) {
                    continue;
                }
                let Some(dir) = s.p2.sub(s.p1).normalized() else { continue };
                let seg_len = s.p1.dist(s.p2);
                let n = Vec2::new(-dir.y, dir.x);
                let t_along = c_moved.sub(s.p1).dot(dir);
                let margin = mc.radius + tol * 1.5;
                if t_along < -margin || t_along > seg_len + margin {
                    continue;
                }
                let signed_dist = c_moved.sub(s.p1).dot(n);
                let err = (signed_dist.abs() - mc.radius).abs();
                if err < best_err {
                    best_err = err;
                    let sign = if signed_dist >= 0.0 { 1.0 } else { -1.0 };
                    let corr = n.scale(sign * mc.radius - signed_dist);
                    let adj_delta = delta.add(corr);
                    let new_c = mc.center.add(adj_delta);
                    let touch = new_c.sub(n.scale(sign * mc.radius));
                    best = Some((adj_delta, touch, new_c));
                }
            }
            // 3. Moving circle -> stationary circle (external & internal tangency)
            for sc in &static_circles {
                let v = c_moved.sub(sc.center);
                let dist = v.len();
                let Some(u) = v.normalized() else { continue };
                for target_d in [mc.radius + sc.radius, (mc.radius - sc.radius).abs()] {
                    if target_d < 0.1 {
                        continue;
                    }
                    let err = (dist - target_d).abs();
                    if err < best_err {
                        best_err = err;
                        let corr = u.scale(target_d - dist);
                        let adj_delta = delta.add(corr);
                        let new_c = mc.center.add(adj_delta);
                        let touch = sc.center.add(u.scale(sc.radius));
                        best = Some((adj_delta, touch, new_c));
                    }
                }
            }
        }
    }

    best
}

/// Legacy single-segment wrapper kept for unit tests.
pub fn snap_moved_line_tangent(
    doc: &Document,
    seg_p1: Vec2,
    seg_p2: Vec2,
    delta: Vec2,
    tol: f64,
    exclude_ids: &HashSet<u64>,
) -> Option<(Vec2, Vec2, Vec2)> {
    let dir = seg_p2.sub(seg_p1).normalized()?;
    let seg_len = seg_p1.dist(seg_p2);
    let n = Vec2::new(-dir.y, dir.x);
    let p1_moved = seg_p1.add(delta);

    let circles = detect_circles(doc);
    let mut best_err = tol * 2.0;
    let mut best: Option<(Vec2, Vec2, Vec2)> = None;

    for c in &circles {
        if c.seg_ids.iter().any(|id| exclude_ids.contains(id)) {
            continue;
        }
        let t_along = c.center.sub(p1_moved).dot(dir);
        let margin = c.radius + tol * 2.0;
        if t_along < -margin || t_along > seg_len + margin {
            continue;
        }
        let signed_dist = c.center.sub(p1_moved).dot(n);
        let err = (signed_dist.abs() - c.radius).abs();
        if err < best_err {
            best_err = err;
            let sign = if signed_dist >= 0.0 { 1.0 } else { -1.0 };
            let corr = n.scale(signed_dist - sign * c.radius);
            let adj_delta = delta.add(corr);
            let touch = c.center.sub(n.scale(sign * c.radius));
            best = Some((adj_delta, touch, c.center));
        }
    }

    best
}

// ============================================================================
// CONTORNO (CLOSED ISLAND / POLYGON PARALLEL OFFSET INWARD & OUTWARD)
// ============================================================================

pub fn polygon_signed_area(poly: &[Vec2]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

pub fn point_in_polygon_2d(pt: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];
        let intersects = ((pi.y > pt.y) != (pj.y > pt.y))
            && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y + 1e-18) + pi.x);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn dist_point_to_polygon_boundary(pt: Vec2, poly: &[Vec2]) -> f64 {
    let n = poly.len();
    if n < 2 {
        return f64::INFINITY;
    }
    let mut best = f64::INFINITY;
    for i in 0..n {
        let d = dist_point_to_segment(pt, poly[i], poly[(i + 1) % n]);
        if d < best {
            best = d;
        }
    }
    best
}

/// Attempts to trace a simple closed polygon loop starting from `seg_id`.
pub fn extract_closed_loop_for_segment(doc: &Document, seg_id: u64, tol: f64) -> Option<Vec<Vec2>> {
    let start_idx = doc.find_segment_index(seg_id)?;
    let start_seg = &doc.segments[start_idx];
    let mut used = HashSet::new();
    used.insert(start_seg.id);
    let mut poly = vec![start_seg.p1, start_seg.p2];
    let start_pt = start_seg.p1;
    let mut cur_pt = start_seg.p2;

    for _ in 0..doc.segments.len() {
        if poly.len() >= 3 && cur_pt.dist(start_pt) <= tol {
            poly.pop(); // remove duplicate closing vertex
            if polygon_signed_area(&poly).abs() > 1.0 {
                return Some(poly);
            }
            return None;
        }
        // Find next unused segment connected to cur_pt (prefer same group_id if present)
        let mut next: Option<(u64, Vec2, bool)> = None;
        for s in &doc.segments {
            if used.contains(&s.id) {
                continue;
            }
            let same_grp = start_seg.group_id.is_some() && s.group_id == start_seg.group_id;
            if s.p1.dist(cur_pt) <= tol {
                if next.as_ref().map_or(true, |n| same_grp && !n.2) {
                    next = Some((s.id, s.p2, same_grp));
                }
            } else if s.p2.dist(cur_pt) <= tol {
                if next.as_ref().map_or(true, |n| same_grp && !n.2) {
                    next = Some((s.id, s.p1, same_grp));
                }
            }
        }
        if let Some((nid, npt, _)) = next {
            used.insert(nid);
            poly.push(npt);
            cur_pt = npt;
        } else {
            break;
        }
    }
    if poly.len() >= 3 && cur_pt.dist(start_pt) <= tol {
        poly.pop();
        if polygon_signed_area(&poly).abs() > 1.0 {
            return Some(poly);
        }
    }
    None
}

/// Offsets a closed polygon parallel to every edge.
/// - `signed_offset > 0.0`: outward contour (hacia afuera)
/// - `signed_offset < 0.0`: inward contour (hacia adentro)
pub fn offset_closed_polygon(poly: &[Vec2], signed_offset: f64) -> Result<Vec<Vec2>, String> {
    if poly.len() < 3 {
        return Err("La figura cerrada necesita al menos 3 vértices.".into());
    }
    if !signed_offset.is_finite() || signed_offset.abs() < 0.05 {
        return Err("La distancia de contorno debe ser al menos 0,5 mm.".into());
    }

    // Clean consecutive near-duplicate vertices
    let mut clean: Vec<Vec2> = Vec::with_capacity(poly.len());
    for &p in poly {
        if clean.last().map_or(true, |last| last.dist(p) > 1e-4) {
            clean.push(p);
        }
    }
    if clean.len() >= 2 && clean.first().unwrap().dist(*clean.last().unwrap()) <= 1e-4 {
        clean.pop();
    }
    if clean.len() < 3 {
        return Err("Contorno degenerado.".into());
    }

    // Ensure CCW winding so right-hand normal (u.y, -u.x) points OUTWARD
    let area0 = polygon_signed_area(&clean);
    if area0.abs() < 1e-3 {
        return Err("El área de la figura cerrada es nula.".into());
    }
    if area0 < 0.0 {
        clean.reverse();
    }

    let n = clean.len();
    let mut edge_lines: Vec<(Vec2, Vec2, Vec2)> = Vec::with_capacity(n); // (offset_pt, unit_dir, outward_normal)
    for i in 0..n {
        let a = clean[i];
        let b = clean[(i + 1) % n];
        let Some(u) = b.sub(a).normalized() else { continue };
        let normal = Vec2::new(u.y, -u.x); // outward for CCW
        let off_pt = a.add(normal.scale(signed_offset));
        edge_lines.push((off_pt, u, normal));
    }
    let m = edge_lines.len();
    if m < 3 {
        return Err("Contorno degenerado.".into());
    }

    let miter_limit = signed_offset.abs() * 4.0;
    let mut out = Vec::with_capacity(m);
    for i in 0..m {
        let (p_prev, u_prev, n_prev) = edge_lines[(i + m - 1) % m];
        let (p_curr, u_curr, n_curr) = edge_lines[i];
        let orig_v = clean[i];
        if let Some((_, _, inter)) = line_line_intersection(p_prev, u_prev, p_curr, u_curr) {
            if inter.dist(orig_v) <= miter_limit {
                out.push(inter);
            } else {
                // Clamp sharp miter to avoid spikes
                let avg_n = n_prev.add(n_curr).normalized().unwrap_or(n_curr);
                out.push(orig_v.add(avg_n.scale(signed_offset)));
            }
        } else {
            // Nearly collinear edges
            out.push(orig_v.add(n_curr.scale(signed_offset)));
        }
    }

    // Check if inward offset collapsed or inverted the polygon
    let new_area = polygon_signed_area(&out);
    if new_area <= 0.5 {
        return Err("El contorno interior es demasiado grande y colapsa la figura.".into());
    }
    if signed_offset < 0.0 {
        // Verify edges did not flip direction (classic inward collapse check for rectangles/polygons)
        let mut flipped = 0usize;
        for i in 0..out.len() {
            let orig_dir = clean[(i + 1) % clean.len()].sub(clean[i]);
            let new_dir = out[(i + 1) % out.len()].sub(out[i]);
            if orig_dir.dot(new_dir) <= 0.0 {
                flipped += 1;
            }
        }
        if flipped > 0 && flipped * 2 >= out.len() {
            return Err("El contorno interior colapsa a esa distancia.".into());
        }
    }

    Ok(out)
}

/// Inserts a closed polygon contour into `doc` as segments.
pub fn add_polygon_contour(
    doc: &mut Document,
    poly: &[Vec2],
    kind: StrokeKind,
    stroke_color: Option<[u8; 3]>,
    group: bool,
) -> Vec<u64> {
    let gid = if group { Some(doc.alloc_id()) } else { None };
    let mut ids = Vec::with_capacity(poly.len());
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        if let Some(id) = doc.add_segment(a, b, kind, stroke_color, gid) {
            ids.push(id);
        }
    }
    ids
}

// ============================================================================
// DIMENSIONS (M×2: ORTHO VECTOR-TO-VECTOR, M×3: CHAIN PARALLEL SCAN)
// ============================================================================

/// M×2) Computes an orthogonal dimension `(p1, p2, dist)` between two segments.
pub fn ortho_dimension_between_segments(s1: &Segment, s2: &Segment) -> Option<(Vec2, Vec2, f64)> {
    let u1 = s1.p2.sub(s1.p1).normalized()?;
    let u2 = s2.p2.sub(s2.p1).normalized()?;
    let m1 = s1.midpoint();
    let m2 = s2.midpoint();

    // Parallel segments -> exact perpendicular distance between their supporting lines
    if u1.cross(u2).abs() < 0.05 {
        // Pick anchor along overlapping projection span for a clean visual placement
        let t1_a = s1.p1.sub(s1.p1).dot(u1);
        let t1_b = s1.p2.sub(s1.p1).dot(u1);
        let t2_a = s2.p1.sub(s1.p1).dot(u1);
        let t2_b = s2.p2.sub(s1.p1).dot(u1);
        let lo = t1_a.min(t1_b).max(t2_a.min(t2_b));
        let hi = t1_a.max(t1_b).min(t2_a.max(t2_b));
        let t_mid = if hi >= lo {
            0.5 * (lo + hi)
        } else {
            0.5 * (t1_a + t1_b)
        };
        let p1 = s1.p1.add(u1.scale(t_mid));
        let p2 = project_point_to_line(p1, s2.p1, u2);
        let d = p1.dist(p2);
        if d < 0.05 {
            return None;
        }
        return Some((p1, p2, d));
    }

    // Non-parallel: orthogonal H or V distance between midpoints
    let dx = (m2.x - m1.x).abs();
    let dy = (m2.y - m1.y).abs();
    if dx >= dy && dx >= 0.05 {
        let y = 0.5 * (m1.y + m2.y);
        let p1 = Vec2::new(m1.x, y);
        let p2 = Vec2::new(m2.x, y);
        Some((p1, p2, dx))
    } else if dy >= 0.05 {
        let x = 0.5 * (m1.x + m2.x);
        let p1 = Vec2::new(x, m1.y);
        let p2 = Vec2::new(x, m2.y);
        Some((p1, p2, dy))
    } else {
        None
    }
}

/// M×3) Casts a long Horizontal or Vertical scan line from `a` to `b`, finds all parallel
/// segments crossed along the way, and returns `(is_horizontal, consecutive_dims)`.
pub fn chain_parallel_dimensions(doc: &Document, a: Vec2, b: Vec2) -> (bool, Vec<(Vec2, Vec2, f64)>) {
    let d = b.sub(a);
    let is_horiz = d.x.abs() >= d.y.abs();
    let mut hits: Vec<(f64, Vec2)> = Vec::new();

    if is_horiz {
        let y0 = a.y;
        let x_min = a.x.min(b.x);
        let x_max = a.x.max(b.x);
        if x_max - x_min < 0.5 {
            return (true, Vec::new());
        }
        for s in &doc.segments {
            let dir = s.p2.sub(s.p1);
            // Must be predominantly vertical (parallel vertical lines crossed by horizontal scan)
            if dir.y.abs() < 0.2 || dir.x.abs() > dir.y.abs() * 0.35 {
                continue;
            }
            let sy_min = s.p1.y.min(s.p2.y);
            let sy_max = s.p1.y.max(s.p2.y);
            if y0 < sy_min - 0.1 || y0 > sy_max + 0.1 {
                continue;
            }
            let t = (y0 - s.p1.y) / dir.y;
            let xc = s.p1.x + t * dir.x;
            if xc >= x_min - 0.1 && xc <= x_max + 0.1 {
                hits.push((xc, Vec2::new(xc, y0)));
            }
        }
    } else {
        let x0 = a.x;
        let y_min = a.y.min(b.y);
        let y_max = a.y.max(b.y);
        if y_max - y_min < 0.5 {
            return (false, Vec::new());
        }
        for s in &doc.segments {
            let dir = s.p2.sub(s.p1);
            // Must be predominantly horizontal (parallel horizontal lines crossed by vertical scan)
            if dir.x.abs() < 0.2 || dir.y.abs() > dir.x.abs() * 0.35 {
                continue;
            }
            let sx_min = s.p1.x.min(s.p2.x);
            let sx_max = s.p1.x.max(s.p2.x);
            if x0 < sx_min - 0.1 || x0 > sx_max + 0.1 {
                continue;
            }
            let t = (x0 - s.p1.x) / dir.x;
            let yc = s.p1.y + t * dir.y;
            if yc >= y_min - 0.1 && yc <= y_max + 0.1 {
                hits.push((yc, Vec2::new(x0, yc)));
            }
        }
    }

    hits.sort_by(|u, v| u.0.partial_cmp(&v.0).unwrap_or(std::cmp::Ordering::Equal));
    // Deduplicate crossings closer than 0.25 mm
    let mut unique: Vec<Vec2> = Vec::new();
    for (_, pt) in hits {
        if unique.last().map_or(true, |last| last.dist(pt) > 0.25) {
            unique.push(pt);
        }
    }
    let mut dims = Vec::new();
    for i in 0..unique.len().saturating_sub(1) {
        let p1 = unique[i];
        let p2 = unique[i + 1];
        let dist = p1.dist(p2);
        if dist >= 0.25 {
            dims.push((p1, p2, dist));
        }
    }
    (is_horiz, dims)
}

/// Result of the `Mediatriz` (W) tool: nearest vector, its parallel on the pointer's side,
/// and the midpoint infinite guide between them.
#[derive(Debug, Clone, Copy)]
pub struct MediatrizMatch {
    pub seg_a_id: u64,
    pub seg_b_id: u64,
    pub guide: GuideOrientation,
    pub seg_p1: Vec2,
    pub seg_p2: Vec2,
    pub dist_mm: f64,
    pub mid_pt: Vec2,
}

/// Finds the nearest segment to `cursor`, locates its closest parallel segment on the side
/// of that segment where `cursor` lies, and returns a `GuideOrientation` centered midway
/// between both parallel lines.
pub fn find_mediatriz_guide(doc: &Document, cursor: Vec2) -> Option<MediatrizMatch> {
    // 1. Find nearest non-degenerate segment to cursor
    let mut nearest: Option<(f64, &Segment)> = None;
    for s in &doc.segments {
        if s.length() < 1e-4 {
            continue;
        }
        let d = dist_point_to_segment(cursor, s.p1, s.p2);
        if nearest.map_or(true, |(best_d, _)| d < best_d) {
            nearest = Some((d, s));
        }
    }
    let (_, seg_a) = nearest?;

    let a_len = seg_a.length();
    let dir = seg_a.p2.sub(seg_a.p1).scale(1.0 / a_len);
    let n = Vec2::new(-dir.y, dir.x);
    let cursor_signed = cursor.sub(seg_a.p1).dot(n);
    let side_n = if cursor_signed.abs() >= 1e-6 {
        n.scale(cursor_signed.signum())
    } else {
        // Cursor sits virtually on seg_a: pick the nearest parallel on either side
        n
    };
    let require_side = cursor_signed.abs() >= 1e-6;
    let t_cursor = cursor.sub(seg_a.p1).dot(dir);

    // Parallelism tolerance: sin(2 deg) ~= 0.0349
    const PARALLEL_SIN_TOL: f64 = 0.035;
    const MIN_SEP_MM: f64 = 0.2;

    // Candidate ranking:
    // tier 0: parallel on pointer's side AND covers t_cursor along dir
    // tier 1: parallel on pointer's side AND overlaps seg_a along dir
    // tier 2: parallel on pointer's side anywhere along dir
    let mut best_par: Option<(u8, f64, f64, &Segment)> = None;
    // Fallback for non-parallel lines on the pointer's side (angle bisector / mediana)
    let mut best_ang: Option<(u8, f64, f64, &Segment)> = None;

    for s in &doc.segments {
        if s.id == seg_a.id {
            continue;
        }
        let s_len = s.length();
        if s_len < 1e-4 {
            continue;
        }
        let s_dir = s.p2.sub(s.p1).scale(1.0 / s_len);
        let is_parallel = dir.cross(s_dir).abs() <= PARALLEL_SIN_TOL;

        let signed_d = s.midpoint().sub(seg_a.p1).dot(side_n);
        let eff_d = if require_side {
            if signed_d <= MIN_SEP_MM {
                continue;
            }
            signed_d
        } else {
            if signed_d.abs() <= MIN_SEP_MM {
                continue;
            }
            signed_d.abs()
        };

        let t0 = s.p1.sub(seg_a.p1).dot(dir);
        let t1 = s.p2.sub(seg_a.p1).dot(dir);
        let b_min = t0.min(t1);
        let b_max = t0.max(t1);

        let covers_cursor = t_cursor >= b_min - 1.0 && t_cursor <= b_max + 1.0;
        let overlaps_seg_a = b_max > 1e-3 && b_min < a_len - 1e-3;
        let tier = if covers_cursor {
            0
        } else if overlaps_seg_a {
            1
        } else {
            2
        };

        let long_dist = if t_cursor < b_min {
            b_min - t_cursor
        } else if t_cursor > b_max {
            t_cursor - b_max
        } else {
            0.0
        };

        if is_parallel {
            let is_better = match best_par {
                None => true,
                Some((bt, bd, bl, _)) => {
                    if tier != bt {
                        tier < bt
                    } else if (eff_d - bd).abs() > 0.1 {
                        eff_d < bd
                    } else {
                        long_dist < bl
                    }
                }
            };
            if is_better {
                best_par = Some((tier, eff_d, long_dist, s));
            }
        } else {
            let d_cur = dist_point_to_segment(cursor, s.p1, s.p2);
            let is_better = match best_ang {
                None => true,
                Some((bt, bd, bl, _)) => {
                    if tier != bt {
                        tier < bt
                    } else if (d_cur - bd).abs() > 0.1 {
                        d_cur < bd
                    } else {
                        long_dist < bl
                    }
                }
            };
            if is_better {
                best_ang = Some((tier, d_cur, long_dist, s));
            }
        }
    }

    let seg_b = best_par
        .map(|(_, _, _, s)| s)
        .or_else(|| best_ang.map(|(_, _, _, s)| s))?;
    mediatriz_between_pair(seg_a, seg_b, Some(cursor))
}

/// Computes the exact midline / angle bisector (`Mediatriz` / `Mediana`) between two specific
/// segments `seg_a` and `seg_b`, whether they are parallel OR non-parallel (converging).
pub fn mediatriz_between_pair(seg_a: &Segment, seg_b: &Segment, cursor: Option<Vec2>) -> Option<MediatrizMatch> {
    const PARALLEL_SIN_TOL: f64 = 0.035;
    let a_len = seg_a.length();
    let b_len = seg_b.length();
    if a_len < 1e-4 || b_len < 1e-4 {
        return None;
    }
    let dir_a = seg_a.p2.sub(seg_a.p1).scale(1.0 / a_len);
    let dir_b = seg_b.p2.sub(seg_b.p1).scale(1.0 / b_len);

    let make_guide = |origin: Vec2, dir: Vec2| -> GuideOrientation {
        if dir.y.abs() <= 1e-4 {
            GuideOrientation::Horizontal(origin.y)
        } else if dir.x.abs() <= 1e-4 {
            GuideOrientation::Vertical(origin.x)
        } else {
            let mut angle_deg = dir.y.atan2(dir.x).to_degrees();
            while angle_deg < 0.0 {
                angle_deg += 180.0;
            }
            while angle_deg >= 180.0 {
                angle_deg -= 180.0;
            }
            GuideOrientation::Angled { origin, angle_deg }
        }
    };

    let cross = dir_a.cross(dir_b);
    if cross.abs() <= PARALLEL_SIN_TOL {
        // Parallel lines: midpoint parallel line between seg_a and seg_b
        let n = Vec2::new(-dir_a.y, dir_a.x);
        let signed_d = seg_b.midpoint().sub(seg_a.p1).dot(n);
        if signed_d.abs() < 1e-4 {
            return None;
        }
        let dist_mm = signed_d.abs();
        let half_off = n.scale(signed_d * 0.5);

        let tb0 = seg_b.p1.sub(seg_a.p1).dot(dir_a);
        let tb1 = seg_b.p2.sub(seg_a.p1).dot(dir_a);
        let b_min = tb0.min(tb1);
        let b_max = tb0.max(tb1);
        let ov_min = 0.0_f64.max(b_min);
        let ov_max = a_len.min(b_max);
        let (t_start, t_end) = if ov_max - ov_min > 0.5 {
            (ov_min, ov_max)
        } else {
            (0.0, a_len)
        };
        let seg_p1 = seg_a.p1.add(dir_a.scale(t_start)).add(half_off);
        let seg_p2 = seg_a.p1.add(dir_a.scale(t_end)).add(half_off);
        let t_mid = cursor
            .map(|c| c.sub(seg_a.p1).dot(dir_a))
            .unwrap_or(0.5 * (t_start + t_end));
        let mid_pt = seg_a.p1.add(dir_a.scale(t_mid)).add(half_off);
        let guide = make_guide(mid_pt, dir_a);
        return Some(MediatrizMatch {
            seg_a_id: seg_a.id,
            seg_b_id: seg_b.id,
            guide,
            seg_p1,
            seg_p2,
            dist_mm,
            mid_pt,
        });
    }

    // Non-parallel lines: intersection vertex V + interior angle bisector
    let t_int = seg_b.p1.sub(seg_a.p1).cross(dir_b) / cross;
    let vertex = seg_a.p1.add(dir_a.scale(t_int));

    // Orient both unit vectors from vertex toward each segment's midpoint
    let u_a = if seg_a.midpoint().sub(vertex).dot(dir_a) >= 0.0 {
        dir_a
    } else {
        dir_a.scale(-1.0)
    };
    let u_b = if seg_b.midpoint().sub(vertex).dot(dir_b) >= 0.0 {
        dir_b
    } else {
        dir_b.scale(-1.0)
    };
    let bis_dir = u_a
        .add(u_b)
        .normalized()
        .unwrap_or_else(|| Vec2::new(-u_a.y, u_a.x));

    // Project all 4 endpoints onto the bisector ray from vertex to get finite segment span
    let ta0 = seg_a.p1.sub(vertex).dot(bis_dir);
    let ta1 = seg_a.p2.sub(vertex).dot(bis_dir);
    let tb0 = seg_b.p1.sub(vertex).dot(bis_dir);
    let tb1 = seg_b.p2.sub(vertex).dot(bis_dir);
    let a_min = ta0.min(ta1);
    let a_max = ta0.max(ta1);
    let b_min = tb0.min(tb1);
    let b_max = tb0.max(tb1);
    let ov_min = a_min.max(b_min);
    let ov_max = a_max.min(b_max);
    let (t_start, t_end) = if ov_max - ov_min > 0.5 {
        (ov_min, ov_max)
    } else {
        (a_min.min(b_min), a_max.max(b_max))
    };
    let seg_p1 = vertex.add(bis_dir.scale(t_start));
    let seg_p2 = vertex.add(bis_dir.scale(t_end));
    let mid_pt = seg_p1.mid(seg_p2);
    let dist_mm = seg_a.midpoint().dist(seg_b.midpoint());
    let guide = make_guide(mid_pt, bis_dir);

    Some(MediatrizMatch {
        seg_a_id: seg_a.id,
        seg_b_id: seg_b.id,
        guide,
        seg_p1,
        seg_p2,
        dist_mm,
        mid_pt,
    })
}

/// Same as `find_mediatriz_guide`, but if 2 or more segments are already selected in `selected`,
/// computes the midline / bisector strictly between the two selected segments (ignoring any lines in between).
pub fn find_mediatriz_guide_with_selection(
    doc: &Document,
    cursor: Vec2,
    selected: &HashSet<u64>,
) -> Option<MediatrizMatch> {
    let mut sel_segs: Vec<(f64, &Segment)> = doc
        .segments
        .iter()
        .filter(|s| selected.contains(&s.id) && s.length() >= 1e-4)
        .map(|s| (dist_point_to_segment(cursor, s.p1, s.p2), s))
        .collect();
    if sel_segs.len() >= 2 {
        sel_segs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        return mediatriz_between_pair(sel_segs[0].1, sel_segs[1].1, Some(cursor));
    }
    find_mediatriz_guide(doc, cursor)
}

/// Ramer-Douglas-Peucker simplification for freehand pencil strokes (tolerance `eps` in mm).
pub fn rdp_simplify(pts: &[Vec2], eps: f64) -> Vec<Vec2> {
    if pts.len() <= 2 || eps <= 1e-6 {
        return pts.to_vec();
    }
    let first = pts[0];
    let last = *pts.last().unwrap();
    let mut max_d = -1.0_f64;
    let mut max_i = 0usize;
    for (i, &p) in pts.iter().enumerate().skip(1).take(pts.len() - 2) {
        let d = dist_point_to_segment(p, first, last);
        if d > max_d {
            max_d = d;
            max_i = i;
        }
    }
    if max_d > eps {
        let mut left = rdp_simplify(&pts[..=max_i], eps);
        let right = rdp_simplify(&pts[max_i..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}

/// Circumcircle through 3 non-collinear points -> `Some((center, radius))`.
fn circumcircle_3pts(a: Vec2, b: Vec2, c: Vec2) -> Option<(Vec2, f64)> {
    let ax = a.x;
    let ay = a.y;
    let bx = b.x;
    let by = b.y;
    let cx = c.x;
    let cy = c.y;
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-6 {
        return None;
    }
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let center = Vec2::new(ux, uy);
    let r = center.dist(a);
    if !r.is_finite() || r < 0.2 || r > 50_000.0 {
        return None;
    }
    Some((center, r))
}

/// Finds the circle or circular arc (e.g. fillet / rounded corner) closest to `pt`.
/// Returns `Some((center, radius))`.
pub fn find_circle_or_arc_at(doc: &Document, pt: Vec2, hit_tol: f64) -> Option<(Vec2, f64)> {
    let circles = detect_circles(doc);
    let rim_tol = (hit_tol * 2.5).max(3.0);

    // 1. Prefer a full detected circle whose circumference is near `pt`
    let mut best_rim: Option<(Vec2, f64, f64)> = None;
    for c in &circles {
        let rim_d = (pt.dist(c.center) - c.radius).abs();
        if rim_d <= rim_tol && best_rim.map_or(true, |(_, _, bd)| rim_d < bd) {
            best_rim = Some((c.center, c.radius, rim_d));
        }
    }
    if let Some((center, r, _)) = best_rim {
        return Some((center, r));
    }

    // 2. Fallback: open arc (fillet / rounded corner) from connected segments around the clicked segment
    let mut best_seg: Option<(usize, f64)> = None;
    for (idx, s) in doc.segments.iter().enumerate() {
        let d = dist_point_to_segment(pt, s.p1, s.p2);
        if d <= rim_tol && best_seg.map_or(true, |(_, bd)| d < bd) {
            best_seg = Some((idx, d));
        }
    }
    if let Some((seed_idx, _)) = best_seg {
        let seed = &doc.segments[seed_idx];
        let seed_len = seed.length();
        if seed_len >= 0.05 {
            let join_tol = 0.25_f64;
            let mut chain: Vec<Vec2> = vec![seed.p1, seed.p2];
            let mut used = vec![false; doc.segments.len()];
            used[seed_idx] = true;

            // Walk forward from chain.last() and backward from chain.first() up to 8 steps each
            for _ in 0..8 {
                let tail = *chain.last().unwrap();
                let mut found = None;
                for (i, s) in doc.segments.iter().enumerate() {
                    if used[i] {
                        continue;
                    }
                    let l = s.length();
                    if l < seed_len * 0.4 || l > seed_len * 2.5 {
                        continue;
                    }
                    if s.p1.dist(tail) <= join_tol {
                        found = Some((i, s.p2));
                        break;
                    } else if s.p2.dist(tail) <= join_tol {
                        found = Some((i, s.p1));
                        break;
                    }
                }
                if let Some((i, next_pt)) = found {
                    used[i] = true;
                    chain.push(next_pt);
                } else {
                    break;
                }
            }
            for _ in 0..8 {
                let head = chain[0];
                let mut found = None;
                for (i, s) in doc.segments.iter().enumerate() {
                    if used[i] {
                        continue;
                    }
                    let l = s.length();
                    if l < seed_len * 0.4 || l > seed_len * 2.5 {
                        continue;
                    }
                    if s.p1.dist(head) <= join_tol {
                        found = Some((i, s.p2));
                        break;
                    } else if s.p2.dist(head) <= join_tol {
                        found = Some((i, s.p1));
                        break;
                    }
                }
                if let Some((i, prev_pt)) = found {
                    used[i] = true;
                    chain.insert(0, prev_pt);
                } else {
                    break;
                }
            }

            if chain.len() >= 4 {
                let a = chain[0];
                let b = chain[chain.len() / 2];
                let c = *chain.last().unwrap();
                if let Some((center, r)) = circumcircle_3pts(a, b, c) {
                    let err_tol = (r * 0.025).max(0.25);
                    if chain.iter().all(|p| (p.dist(center) - r).abs() <= err_tol) {
                        return Some((center, r));
                    }
                }
            }
        }
    }

    // 3. Last fallback: if user clicked inside a detected circle, pick the smallest containing circle
    let mut best_inside: Option<(Vec2, f64)> = None;
    for c in &circles {
        if pt.dist(c.center) <= c.radius {
            if best_inside.map_or(true, |(_, br)| c.radius < br) {
                best_inside = Some((c.center, c.radius));
            }
        }
    }
    best_inside
}

/// Intersection of two infinite lines `(a1, a2)` and `(b1, b2)`. Returns `None` if parallel.
pub fn line_line_intersection_infinite(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> Option<Vec2> {
    let da = a2.sub(a1);
    let db = b2.sub(b1);
    let denom = da.cross(db);
    if denom.abs() < 1e-7 {
        return None;
    }
    let t = b1.sub(a1).cross(db) / denom;
    Some(Vec2::new(a1.x + da.x * t, a1.y + da.y * t))
}

/// Computes `(start_angle, sweep_angle, arc_radius)` in radians (`sweep_angle > 0`) for the
/// sector between two infinite lines through `vertex` (directions `dir1`, `dir2`) containing `cursor`.
pub fn compute_angle_dimension_sector(
    vertex: Vec2,
    dir1: Vec2,
    dir2: Vec2,
    cursor: Vec2,
) -> (f64, f64, f64) {
    let tau = std::f64::consts::TAU;
    let norm = |a: f64| -> f64 {
        let mut r = a % tau;
        if r < 0.0 {
            r += tau;
        }
        r
    };
    let mut rays = [
        norm(dir1.y.atan2(dir1.x)),
        norm((-dir1.y).atan2(-dir1.x)),
        norm(dir2.y.atan2(dir2.x)),
        norm((-dir2.y).atan2(-dir2.x)),
    ];
    rays.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let ca = norm((cursor.y - vertex.y).atan2(cursor.x - vertex.x));
    let (start, sweep) = if ca >= rays[0] && ca < rays[1] {
        (rays[0], rays[1] - rays[0])
    } else if ca >= rays[1] && ca < rays[2] {
        (rays[1], rays[2] - rays[1])
    } else if ca >= rays[2] && ca < rays[3] {
        (rays[2], rays[3] - rays[2])
    } else {
        (rays[3], (rays[0] + tau) - rays[3])
    };
    let arc_radius = vertex.dist(cursor).max(6.0);
    (start, sweep, arc_radius)
}

/// Walks connected segments starting at `seed_id` in both directions to reconstruct
/// an ordered polyline `(seg_ids, ordered_vertices, is_closed)`.
pub fn extract_ordered_chain_at(doc: &Document, seed_id: u64, tol: f64) -> (Vec<u64>, Vec<Vec2>, bool) {
    let Some(seed_idx) = doc.find_segment_index(seed_id) else {
        return (Vec::new(), Vec::new(), false);
    };
    let seed = &doc.segments[seed_idx];
    let mut used = vec![false; doc.segments.len()];
    used[seed_idx] = true;
    let mut seg_ids = vec![seed.id];
    let mut pts = vec![seed.p1, seed.p2];

    // Walk forward from tail
    loop {
        let tail = *pts.last().unwrap();
        let mut best: Option<(usize, Vec2, f64)> = None;
        for (i, s) in doc.segments.iter().enumerate() {
            if used[i] {
                continue;
            }
            let d1 = s.p1.dist(tail);
            let d2 = s.p2.dist(tail);
            if d1 <= tol && best.map_or(true, |(_, _, bd)| d1 < bd) {
                best = Some((i, s.p2, d1));
            }
            if d2 <= tol && best.map_or(true, |(_, _, bd)| d2 < bd) {
                best = Some((i, s.p1, d2));
            }
        }
        if let Some((i, next_pt, _)) = best {
            used[i] = true;
            seg_ids.push(doc.segments[i].id);
            pts.push(next_pt);
            if pts.len() >= 4 && next_pt.dist(pts[0]) <= tol {
                break;
            }
        } else {
            break;
        }
    }

    // Walk backward from head if not already closed
    let mut closed = pts.len() >= 4 && pts.first().unwrap().dist(*pts.last().unwrap()) <= tol;
    if !closed {
        loop {
            let head = pts[0];
            let mut best: Option<(usize, Vec2, f64)> = None;
            for (i, s) in doc.segments.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let d1 = s.p1.dist(head);
                let d2 = s.p2.dist(head);
                if d1 <= tol && best.map_or(true, |(_, _, bd)| d1 < bd) {
                    best = Some((i, s.p2, d1));
                }
                if d2 <= tol && best.map_or(true, |(_, _, bd)| d2 < bd) {
                    best = Some((i, s.p1, d2));
                }
            }
            if let Some((i, prev_pt, _)) = best {
                used[i] = true;
                seg_ids.push(doc.segments[i].id);
                pts.insert(0, prev_pt);
                if pts.len() >= 4 && prev_pt.dist(*pts.last().unwrap()) <= tol {
                    closed = true;
                    break;
                }
            } else {
                break;
            }
        }
    }

    if closed && pts.len() >= 4 && pts.first().unwrap().dist(*pts.last().unwrap()) <= tol {
        pts.pop();
    }

    (seg_ids, pts, closed)
}

/// Converts an ordered polyline into smooth Catmull-Rom-inspired cubic `BezierNode`s.
pub fn polyline_to_smooth_bezier_nodes(raw_pts: &[Vec2], closed: bool, smooth_eps: f64) -> Vec<BezierNode> {
    if raw_pts.len() < 2 {
        return raw_pts
            .iter()
            .map(|&a| BezierNode {
                anchor: a,
                handle_in: None,
                handle_out: None,
            })
            .collect();
    }

    // Simplify noisy polylines into clean control anchors
    let total_len: f64 = raw_pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    let eps = smooth_eps.max((total_len * 0.015).clamp(1.2, 8.0));
    let mut anchors = if raw_pts.len() > 3 {
        if closed {
            let mut ring = raw_pts.to_vec();
            ring.push(raw_pts[0]);
            let mut s = rdp_simplify(&ring, eps);
            if s.len() >= 4 && s.first().unwrap().dist(*s.last().unwrap()) <= 0.5 {
                s.pop();
            }
            s
        } else {
            rdp_simplify(raw_pts, eps)
        }
    } else {
        raw_pts.to_vec()
    };

    if anchors.len() < 2 {
        anchors = vec![raw_pts[0], *raw_pts.last().unwrap()];
    }

    let n = anchors.len();
    let mut nodes: Vec<BezierNode> = anchors
        .iter()
        .map(|&a| BezierNode {
            anchor: a,
            handle_in: None,
            handle_out: None,
        })
        .collect();

    if n == 2 {
        let p0 = anchors[0];
        let p1 = anchors[1];
        let d = p1.sub(p0);
        nodes[0].handle_out = Some(p0.add(d.scale(1.0 / 3.0)));
        nodes[1].handle_in = Some(p1.sub(d.scale(1.0 / 3.0)));
        return nodes;
    }

    let tension = 0.28_f64;
    for i in 0..n {
        if !closed && (i == 0 || i == n - 1) {
            continue;
        }
        let prev = anchors[(i + n - 1) % n];
        let curr = anchors[i];
        let next = anchors[(i + 1) % n];
        let d_in = curr.dist(prev);
        let d_out = curr.dist(next);
        if let Some(dir) = next.sub(prev).normalized() {
            nodes[i].handle_in = Some(curr.sub(dir.scale(d_in * tension)));
            nodes[i].handle_out = Some(curr.add(dir.scale(d_out * tension)));
        }
    }

    if !closed {
        // Smooth open endpoints toward the neighbor's inner handle
        let h1 = nodes[1].handle_in.unwrap_or(anchors[1]);
        nodes[0].handle_out = Some(anchors[0].add(h1.sub(anchors[0]).scale(0.45)));
        let h_last = nodes[n - 2].handle_out.unwrap_or(anchors[n - 2]);
        nodes[n - 1].handle_in = Some(anchors[n - 1].add(h_last.sub(anchors[n - 1]).scale(0.45)));
    }

    nodes
}

/// Parameters for generating a wooden flatbed die-board frame ("plantilla de troquel")
/// around an existing box/carton dieline on the canvas.
#[derive(Debug, Clone, Copy)]
pub struct DieboardParams {
    pub margin_left_mm: f64,
    pub margin_right_mm: f64,
    pub margin_bottom_mm: f64,
    pub margin_top_mm: f64,
    pub corner_radius_mm: f64,
    pub handle_width_mm: f64,
    pub handle_height_mm: f64,
    pub gripper_size_mm: f64,
}

impl Default for DieboardParams {
    fn default() -> Self {
        Self {
            margin_left_mm: 40.0,
            margin_right_mm: 40.0,
            margin_bottom_mm: 20.0,
            margin_top_mm: 60.0,
            corner_radius_mm: 10.0,
            handle_width_mm: 90.0,
            handle_height_mm: 30.0,
            gripper_size_mm: 15.0,
        }
    }
}

/// Summary returned after applying a wooden die-board template.
#[derive(Debug, Clone)]
pub struct DieboardResult {
    pub group_id: u64,
    pub board_min: Vec2,
    pub board_max: Vec2,
    pub board_width_mm: f64,
    pub board_height_mm: f64,
    pub handle_width_mm: f64,
    pub handle_height_mm: f64,
    pub gripper_size_mm: f64,
    pub segment_ids: Vec<u64>,
}

/// Reserved auxiliary color for the frame, handle and gripper.
pub const DIEBOARD_RGB: [u8; 3] = [0x16, 0x8a, 0x49];

fn rounded_rect_points(
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    radius: f64,
    arc_steps: usize,
) -> Vec<Vec2> {
    let w = max_x - min_x;
    let h = max_y - min_y;
    let r = radius.clamp(0.0, w.min(h) * 0.5);
    let max_safe = ((std::f64::consts::FRAC_PI_2 * r / 0.12).floor() as usize).max(1);
    let steps = arc_steps.max(1).min(max_safe);
    let mut poly: Vec<Vec2> = Vec::with_capacity(4 * (steps + 1));

    if r < 0.05 {
        poly.push(Vec2::new(min_x, min_y));
        poly.push(Vec2::new(max_x, min_y));
        poly.push(Vec2::new(max_x, max_y));
        poly.push(Vec2::new(min_x, max_y));
    } else {
        let corners = [
            (Vec2::new(max_x - r, max_y - r), 0.0, std::f64::consts::FRAC_PI_2),
            (
                Vec2::new(min_x + r, max_y - r),
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            ),
            (
                Vec2::new(min_x + r, min_y + r),
                std::f64::consts::PI,
                std::f64::consts::PI * 1.5,
            ),
            (
                Vec2::new(max_x - r, min_y + r),
                std::f64::consts::PI * 1.5,
                std::f64::consts::TAU,
            ),
        ];
        for (c, a0, a1) in corners {
            for s in 0..=steps {
                let a = a0 + (a1 - a0) * (s as f64 / steps as f64);
                let pt = Vec2::new(c.x + r * a.cos(), c.y + r * a.sin());
                if poly.last().map_or(true, |last| last.dist(pt) > 0.055) {
                    poly.push(pt);
                }
            }
        }
        if poly.len() > 2 && poly.first().unwrap().dist(*poly.last().unwrap()) <= 0.055 {
            poly.pop();
        }
    }

    poly
}

/// Applies a wooden flatbed die-board template around the current dieline in `doc`:
/// - Outer wooden frame with `margin_left_mm` (40 mm), `margin_right_mm` (40 mm),
///   `margin_bottom_mm` (15 mm), `margin_top_mm` (60 mm), and `corner_radius_mm` (10 mm) corners.
/// - Centered ergonomic carrying handle cutout ("asa") inside the 60 mm top margin.
/// - Centered `gripper_size_mm` (15 mm) gripper block ("taco / pinza de la troqueladora") at bottom center.
///
/// If `replace_group_id` is `Some(old_gid)`, any previous die-board segments belonging to `old_gid`
/// are removed first so re-applying cleanly updates the board around the current box/carton.
pub fn add_dieboard_template(
    doc: &mut Document,
    params: &DieboardParams,
    replace_group_id: Option<u64>,
) -> Result<DieboardResult, String> {
    if let Some(old_gid) = replace_group_id {
        doc.segments.retain(|s| s.group_id != Some(old_gid));
    }

    if doc.segments.is_empty() {
        return Err(
            "Primero carga o dibuja un estuche o caja en el lienzo antes de aplicar el troquel."
                .into(),
        );
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in &doc.segments {
        if crate::planar::is_pallet_segment(s) {
            continue;
        }
        min_x = min_x.min(s.p1.x).min(s.p2.x);
        max_x = max_x.max(s.p1.x).max(s.p2.x);
        min_y = min_y.min(s.p1.y).min(s.p2.y);
        max_y = max_y.max(s.p1.y).max(s.p2.y);
    }

    if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
        return Err("No se pudo calcular el contorno del estuche o caja.".into());
    }

    let board_min_x = min_x - params.margin_left_mm.max(0.0);
    let board_max_x = max_x + params.margin_right_mm.max(0.0);
    let board_min_y = min_y - params.margin_bottom_mm.max(0.0);
    let board_max_y = max_y + params.margin_top_mm.max(0.0);
    let board_w = board_max_x - board_min_x;
    let board_h = board_max_y - board_min_y;
    let cx = 0.5 * (board_min_x + board_max_x);

    let group_id = doc.alloc_id();
    let mut ids = Vec::new();

    // Route the lower edge through the gripper so no cut spans its opening.
    let mut frame = rounded_rect_points(
        board_min_x, board_min_y, board_max_x, board_max_y, params.corner_radius_mm, 12,
    );
    let grip = params.gripper_size_mm.max(2.0);
    let left = cx - grip * 0.5;
    let right = cx + grip * 0.5;
    let bottom = frame.windows(2).position(|pair| {
        (pair[0].y - board_min_y).abs() < 1e-6 && (pair[1].y - board_min_y).abs() < 1e-6
            && pair[0].x <= left && pair[1].x >= right
    }).ok_or("La pinza no cabe entre las esquinas del troquel.")?;
    frame.splice(bottom + 1..bottom + 1, [
        Vec2::new(left, board_min_y),
        Vec2::new(left, board_min_y + grip),
        Vec2::new(right, board_min_y + grip),
        Vec2::new(right, board_min_y),
    ]);

    // 2. Top-center carrying handle cutout ("asa") centered inside the 60 mm top margin
    //    Default: 90 mm (X) x 30 mm (Y) with R15 mm rounded ends.
    let top_band = params.margin_top_mm.max(10.0);
    let handle_h = params.handle_height_mm.clamp(12.0, (top_band - 12.0).max(12.0));
    let max_handle_w = (board_w - 40.0).max(36.0);
    let handle_w = params.handle_width_mm.min(max_handle_w).max(handle_h + 8.0);
    let handle_cy = max_y + top_band * 0.5;
    let hx0 = cx - handle_w * 0.5;
    let hx1 = cx + handle_w * 0.5;
    let hy0 = handle_cy - handle_h * 0.5;
    let hy1 = handle_cy + handle_h * 0.5;

    let handle = rounded_rect_points(hx0, hy0, hx1, hy1, handle_h * 0.5, 12);
    for poly in [frame, handle] {
        for i in 0..poly.len() {
            if let Some(id) = doc.add_segment(
                poly[i], poly[(i + 1) % poly.len()], StrokeKind::Cut, Some(DIEBOARD_RGB), Some(group_id),
            ) {
                ids.push(id);
            }
        }
    }

    doc.mark_changed();

    Ok(DieboardResult {
        group_id,
        board_min: Vec2::new(board_min_x, board_min_y),
        board_max: Vec2::new(board_max_x, board_max_y),
        board_width_mm: board_w,
        board_height_mm: board_h,
        handle_width_mm: handle_w,
        handle_height_mm: handle_h,
        gripper_size_mm: grip,
        segment_ids: ids,
    })
}

/// Alignment and equidistant distribution operations (Adobe Illustrator-style "Centrado").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignOp {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
    DistributeH,
    DistributeV,
}

impl AlignOp {
    pub fn label(self) -> &'static str {
        match self {
            AlignOp::Left => "Izquierda",
            AlignOp::CenterH => "Centrar H",
            AlignOp::Right => "Derecha",
            AlignOp::Top => "Arriba",
            AlignOp::CenterV => "Centrar V",
            AlignOp::Bottom => "Abajo",
            AlignOp::DistributeH => "Repartir H",
            AlignOp::DistributeV => "Repartir V",
        }
    }
}

#[derive(Debug, Clone)]
struct AlignObject {
    seg_indices: Vec<usize>,
    bezier_indices: Vec<usize>,
    text_indices: Vec<usize>,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl AlignObject {
    fn cx(&self) -> f64 {
        0.5 * (self.min_x + self.max_x)
    }
    fn cy(&self) -> f64 {
        0.5 * (self.min_y + self.max_y)
    }
    fn width(&self) -> f64 {
        (self.max_x - self.min_x).max(0.0)
    }
    fn height(&self) -> f64 {
        (self.max_y - self.min_y).max(0.0)
    }
}

/// Groups currently selected elements into rigid objects (by `group_id` or connected segment vertices,
/// plus standalone Bézier paths and texts) so aligning/distributing moves each figure as a unit.
fn collect_selected_align_objects(doc: &Document, selected: &HashSet<u64>) -> Vec<AlignObject> {
    let mut objects: Vec<AlignObject> = Vec::new();
    let mut visited_segs: HashSet<usize> = HashSet::new();

    // 1. Collect selected segment indices
    let sel_seg_indices: Vec<usize> = doc
        .segments
        .iter()
        .enumerate()
        .filter(|(_, s)| selected.contains(&s.id))
        .map(|(i, _)| i)
        .collect();

    // Group segments sharing the same group_id first
    let mut by_group: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut ungrouped: Vec<usize> = Vec::new();
    for &idx in &sel_seg_indices {
        if let Some(gid) = doc.segments[idx].group_id {
            by_group.entry(gid).or_default().push(idx);
        } else {
            ungrouped.push(idx);
        }
    }

    for (_, indices) in by_group {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &i in &indices {
            visited_segs.insert(i);
            let s = &doc.segments[i];
            min_x = min_x.min(s.p1.x).min(s.p2.x);
            max_x = max_x.max(s.p1.x).max(s.p2.x);
            min_y = min_y.min(s.p1.y).min(s.p2.y);
            max_y = max_y.max(s.p1.y).max(s.p2.y);
        }
        if min_x.is_finite() {
            objects.push(AlignObject {
                seg_indices: indices,
                bezier_indices: Vec::new(),
                text_indices: Vec::new(),
                min_x,
                max_x,
                min_y,
                max_y,
            });
        }
    }

    // Connected components among ungrouped selected segments (tolerance 0.25 mm)
    let tol = 0.25;
    for &start in &ungrouped {
        if visited_segs.contains(&start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut queue = VecDeque::new();
        visited_segs.insert(start);
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            comp.push(cur);
            let sc = &doc.segments[cur];
            for &other in &ungrouped {
                if visited_segs.contains(&other) {
                    continue;
                }
                let so = &doc.segments[other];
                if sc.p1.dist(so.p1) <= tol
                    || sc.p1.dist(so.p2) <= tol
                    || sc.p2.dist(so.p1) <= tol
                    || sc.p2.dist(so.p2) <= tol
                {
                    visited_segs.insert(other);
                    queue.push_back(other);
                }
            }
        }
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &i in &comp {
            let s = &doc.segments[i];
            min_x = min_x.min(s.p1.x).min(s.p2.x);
            max_x = max_x.max(s.p1.x).max(s.p2.x);
            min_y = min_y.min(s.p1.y).min(s.p2.y);
            max_y = max_y.max(s.p1.y).max(s.p2.y);
        }
        if min_x.is_finite() {
            objects.push(AlignObject {
                seg_indices: comp,
                bezier_indices: Vec::new(),
                text_indices: Vec::new(),
                min_x,
                max_x,
                min_y,
                max_y,
            });
        }
    }

    // Attach selected BezierPaths whose group matches an existing object, or add standalone
    for (bi, bp) in doc.bezier_paths.iter().enumerate() {
        if !selected.contains(&bp.id) {
            continue;
        }
        // Check if already represented via segment group_id == bp.id
        if let Some(obj) = objects.iter_mut().find(|o| {
            o.seg_indices
                .first()
                .and_then(|&si| doc.segments[si].group_id)
                == Some(bp.id)
        }) {
            obj.bezier_indices.push(bi);
            continue;
        }
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for n in &bp.nodes {
            min_x = min_x.min(n.anchor.x);
            max_x = max_x.max(n.anchor.x);
            min_y = min_y.min(n.anchor.y);
            max_y = max_y.max(n.anchor.y);
        }
        if min_x.is_finite() {
            objects.push(AlignObject {
                seg_indices: Vec::new(),
                bezier_indices: vec![bi],
                text_indices: Vec::new(),
                min_x,
                max_x,
                min_y,
                max_y,
            });
        }
    }

    // Standalone selected texts
    for (ti, t) in doc.texts.iter().enumerate() {
        if !selected.contains(&t.id) {
            continue;
        }
        let approx_w = (t.content.chars().count().max(1) as f64) * (t.size_mm as f64) * 0.55;
        let approx_h = t.size_mm as f64;
        objects.push(AlignObject {
            seg_indices: Vec::new(),
            bezier_indices: Vec::new(),
            text_indices: vec![ti],
            min_x: t.pos.x,
            max_x: t.pos.x + approx_w,
            min_y: t.pos.y,
            max_y: t.pos.y + approx_h,
        });
    }

    objects
}

/// Counts how many distinct alignable objects are currently selected.
pub fn count_selected_align_objects(doc: &Document, selected: &HashSet<u64>) -> usize {
    collect_selected_align_objects(doc, selected).len()
}

/// Aligns or equidistantly distributes the currently selected objects (Adobe Illustrator style).
/// Returns the number of objects affected.
pub fn align_or_distribute_selected(
    doc: &mut Document,
    selected: &HashSet<u64>,
    op: AlignOp,
) -> Result<usize, String> {
    let mut objects = collect_selected_align_objects(doc, selected);
    let min_needed = match op {
        AlignOp::DistributeH | AlignOp::DistributeV => 3,
        _ => 2,
    };
    if objects.len() < min_needed {
        return Err(if min_needed == 3 {
            format!(
                "Selecciona al menos 3 elementos para '{}' (actualmente {}).",
                op.label(),
                objects.len()
            )
        } else {
            format!(
                "Selecciona al menos 2 elementos para '{}' (actualmente {}).",
                op.label(),
                objects.len()
            )
        });
    }

    let sel_min_x = objects.iter().map(|o| o.min_x).fold(f64::INFINITY, f64::min);
    let sel_max_x = objects.iter().map(|o| o.max_x).fold(f64::NEG_INFINITY, f64::max);
    let sel_min_y = objects.iter().map(|o| o.min_y).fold(f64::INFINITY, f64::min);
    let sel_max_y = objects.iter().map(|o| o.max_y).fold(f64::NEG_INFINITY, f64::max);
    let sel_cx = 0.5 * (sel_min_x + sel_max_x);
    let sel_cy = 0.5 * (sel_min_y + sel_max_y);

    let mut deltas: Vec<Vec2> = vec![Vec2::ZERO; objects.len()];

    match op {
        AlignOp::Left => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].x = sel_min_x - o.min_x;
            }
        }
        AlignOp::CenterH => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].x = sel_cx - o.cx();
            }
        }
        AlignOp::Right => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].x = sel_max_x - o.max_x;
            }
        }
        AlignOp::Top => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].y = sel_max_y - o.max_y;
            }
        }
        AlignOp::CenterV => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].y = sel_cy - o.cy();
            }
        }
        AlignOp::Bottom => {
            for (i, o) in objects.iter().enumerate() {
                deltas[i].y = sel_min_y - o.min_y;
            }
        }
        AlignOp::DistributeH => {
            objects.sort_by(|a, b| a.cx().partial_cmp(&b.cx()).unwrap_or(std::cmp::Ordering::Equal));
            deltas = vec![Vec2::ZERO; objects.len()];
            let n = objects.len();
            let total_w: f64 = objects.iter().map(|o| o.width()).sum();
            let span = objects[n - 1].max_x - objects[0].min_x;
            let gap = (span - total_w) / ((n - 1) as f64);
            let mut cursor_x = objects[0].min_x;
            for i in 0..n {
                deltas[i].x = cursor_x - objects[i].min_x;
                cursor_x += objects[i].width() + gap;
            }
        }
        AlignOp::DistributeV => {
            objects.sort_by(|a, b| a.cy().partial_cmp(&b.cy()).unwrap_or(std::cmp::Ordering::Equal));
            deltas = vec![Vec2::ZERO; objects.len()];
            let n = objects.len();
            let total_h: f64 = objects.iter().map(|o| o.height()).sum();
            let span = objects[n - 1].max_y - objects[0].min_y;
            let gap = (span - total_h) / ((n - 1) as f64);
            let mut cursor_y = objects[0].min_y;
            for i in 0..n {
                deltas[i].y = cursor_y - objects[i].min_y;
                cursor_y += objects[i].height() + gap;
            }
        }
    }

    for (obj, d) in objects.iter().zip(deltas.iter()) {
        if d.x.abs() < 1e-9 && d.y.abs() < 1e-9 {
            continue;
        }
        for &si in &obj.seg_indices {
            if let Some(s) = doc.segments.get_mut(si) {
                s.p1 = s.p1.add(*d);
                s.p2 = s.p2.add(*d);
            }
        }
        for &bi in &obj.bezier_indices {
            if let Some(bp) = doc.bezier_paths.get_mut(bi) {
                for n in &mut bp.nodes {
                    n.anchor = n.anchor.add(*d);
                    if let Some(hi) = &mut n.handle_in {
                        *hi = hi.add(*d);
                    }
                    if let Some(ho) = &mut n.handle_out {
                        *ho = ho.add(*d);
                    }
                }
            }
        }
        for &ti in &obj.text_indices {
            if let Some(t) = doc.texts.get_mut(ti) {
                t.pos = t.pos.add(*d);
            }
        }
    }

    doc.mark_changed();
    Ok(objects.len())
}

/// Analyzes all segments in `doc` and removes any exact or partial collinear overlapping
/// segments so that no two strokes sit on top of each other (essential for physical die-making).
/// Disjoint collinear segments are preserved untouched.
/// Returns the number of overlaps resolved, including spans split by a cut.
pub fn clean_overlapping_segments(doc: &mut Document) -> usize {
    let orig_count = doc.segments.len();
    if orig_count < 2 {
        return 0;
    }

    let angle_tol = 0.008_f64; // ~0.45 deg
    let dist_tol = 0.15_f64; // 0.15 mm perpendicular tolerance
    let overlap_tol = 0.15_f64; // 0.15 mm minimum overlap along line

    struct LineFamily {
        origin: Vec2,
        dir: Vec2,
        perp_d: f64,
        members: Vec<usize>,
    }

    let mut families: Vec<LineFamily> = Vec::new();
    let mut keep_as_is: Vec<usize> = Vec::new();

    for (idx, s) in doc.segments.iter().enumerate() {
        if s.kind == StrokeKind::Reference {
            keep_as_is.push(idx);
            continue;
        }
        let v = s.p2.sub(s.p1);
        let len = v.len();
        if len < 0.05 {
            continue; // degenerate zero-length segment gets dropped
        }
        let mut u = v.scale(1.0 / len);
        if u.x < -1e-6 || (u.x.abs() <= 1e-6 && u.y < 0.0) {
            u = u.scale(-1.0);
        }
        let d = s.p1.cross(u);

        let mut matched = None;
        for (fi, fam) in families.iter().enumerate() {
            if u.cross(fam.dir).abs() <= angle_tol {
                let d1 = s.p1.sub(fam.origin).cross(fam.dir).abs();
                let d2 = s.p2.sub(fam.origin).cross(fam.dir).abs();
                if d1 <= dist_tol && d2 <= dist_tol && (d - fam.perp_d).abs() <= dist_tol * 2.0 {
                    matched = Some(fi);
                    break;
                }
            }
        }
        if let Some(fi) = matched {
            families[fi].members.push(idx);
        } else {
            families.push(LineFamily {
                origin: s.p1,
                dir: u,
                perp_d: d,
                members: vec![idx],
            });
        }
    }

    let mut new_segments: Vec<Segment> = Vec::with_capacity(orig_count);
    let mut overlaps = 0;
    let mut next_id = doc.next_id;
    for fam in families {
        if fam.members.len() == 1 {
            keep_as_is.push(fam.members[0]);
            continue;
        }

        // Project all members onto the family's canonical axis
        let mut intervals: Vec<(f64, f64, usize)> = fam
            .members
            .iter()
            .map(|&idx| {
                let s = &doc.segments[idx];
                let t1 = s.p1.sub(fam.origin).dot(fam.dir);
                let t2 = s.p2.sub(fam.origin).dot(fam.dir);
                if t1 <= t2 {
                    (t1, t2, idx)
                } else {
                    (t2, t1, idx)
                }
            })
            .collect();

        intervals.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
        });

        // Check whether any two intervals in this family actually overlap
        let mut has_overlap = false;
        let mut max_end = intervals[0].1;
        for &(t0, t1, _) in &intervals[1..] {
            if t0 < max_end - overlap_tol {
                has_overlap = true;
                break;
            }
            max_end = max_end.max(t1);
        }

        if !has_overlap {
            for (_, _, idx) in intervals {
                keep_as_is.push(idx);
            }
            continue;
        }

        // First merge like strokes. Where a cut and a crease overlap, only
        // their common span is a cut. Preserve both tails of the crease.
        let mut cuts: Vec<(f64, f64, usize)> = Vec::new();
        let mut folds: Vec<(f64, f64, usize)> = Vec::new();
        for (start, end, idx) in intervals {
            let spans = match doc.segments[idx].kind {
                StrokeKind::Cut => &mut cuts,
                StrokeKind::Fold => &mut folds,
                StrokeKind::Reference => continue,
            };
            if let Some(last) = spans.last_mut() {
                if start < last.1 - overlap_tol {
                    last.1 = last.1.max(end);
                    overlaps += 1;
                    continue;
                }
            }
            spans.push((start, end, idx));
        }
        let mut emit = |start: f64, end: f64, idx: usize, split: bool| {
            if end - start < 0.05 {
                return;
            }
            let mut s = doc.segments[idx].clone();
            let t1 = (s.p1 - fam.origin).dot(fam.dir);
            let t2 = (s.p2 - fam.origin).dot(fam.dir);
            if !split && start == t1.min(t2) && end == t1.max(t2) {
                new_segments.push(s);
                return;
            }
            let a = fam.origin + fam.dir * start;
            let b = fam.origin + fam.dir * end;
            if (s.p2 - s.p1).dot(fam.dir) >= 0.0 {
                (s.p1, s.p2) = (a, b);
            } else {
                (s.p1, s.p2) = (b, a);
            }
            if split {
                s.id = next_id;
                next_id += 1;
            }
            new_segments.push(s);
        };
        for &(start, end, idx) in &cuts {
            emit(start, end, idx, false);
        }
        let mut first_cut = 0;
        for (mut start, end, idx) in folds {
            while first_cut < cuts.len() && cuts[first_cut].1 <= start {
                first_cut += 1;
            }
            let mut split = false;
            for &(a, b, _) in &cuts[first_cut..] {
                if a >= end {
                    break;
                }
                if end.min(b) - start.max(a) <= overlap_tol {
                    continue;
                }
                if a - start >= 0.05 {
                    emit(start, a, idx, split);
                    split = true;
                }
                start = b;
                overlaps += 1;
                if start >= end {
                    break;
                }
            }
            emit(start, end, idx, split);
        }
    }

    for idx in keep_as_is {
        new_segments.push(doc.segments[idx].clone());
    }

    let healed = heal_dangling_endpoints(&mut new_segments);
    let changes = overlaps.max(orig_count.saturating_sub(new_segments.len())) + healed;
    if changes > 0 {
        doc.push_undo();
        doc.next_id = next_id;
        doc.segments = new_segments;
        doc.mark_changed();
    }
    changes
}

/// Extends tiny undershoots and trims tiny overshoots on free endpoints of straight die segments
/// so near-miss corners and T-junctions close cleanly into valid planar faces/islands.
fn heal_dangling_endpoints(segments: &mut [Segment]) -> usize {
    const CONNECT_EPS: f64 = 0.05;
    const HEAL_TOL: f64 = 1.5;
    const MIN_LEN: f64 = 0.5;

    let n = segments.len();
    if n < 2 {
        return 0;
    }

    let pt_seg_dist = |p: Vec2, a: Vec2, b: Vec2| -> f64 {
        let ab = b - a;
        let len2 = ab.dot(ab);
        if len2 <= 1e-12 {
            return p.dist(a);
        }
        let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
        p.dist(a + ab * t)
    };

    let is_connected = |segs: &[Segment], skip_idx: usize, pt: Vec2| -> bool {
        for (j, s) in segs.iter().enumerate() {
            if j == skip_idx || s.kind == StrokeKind::Reference {
                continue;
            }
            if pt_seg_dist(pt, s.p1, s.p2) <= CONNECT_EPS {
                return true;
            }
        }
        false
    };

    let mut healed = 0usize;

    // Pass 1: Trim tiny dangling overshoots past a crossing segment.
    for i in 0..n {
        if segments[i].kind == StrokeKind::Reference || segments[i].group_id.is_some() {
            continue;
        }
        for is_end in [false, true] {
            let (p1, p2) = (segments[i].p1, segments[i].p2);
            let v = p2 - p1;
            let len = v.len();
            if len < MIN_LEN * 2.0 {
                continue;
            }
            let tip = if is_end { p2 } else { p1 };
            if is_connected(segments, i, tip) {
                continue;
            }

            let mut best_t: Option<f64> = None;
            let mut best_pt = tip;
            let mut best_dist = f64::INFINITY;

            for j in 0..n {
                if j == i || segments[j].kind == StrokeKind::Reference {
                    continue;
                }
                let q1 = segments[j].p1;
                let q2 = segments[j].p2;
                let w = q2 - q1;
                let denom = v.cross(w);
                if denom.abs() < 1e-6 * len * w.len() {
                    continue;
                }
                let qp = q1 - p1;
                let t = qp.cross(w) / denom;
                let u = qp.cross(v) / denom;
                if u < -1e-4 || u > 1.0 + 1e-4 {
                    continue;
                }
                let tail_dist = if is_end { (1.0 - t) * len } else { t * len };
                let rem_len = len - tail_dist;
                if tail_dist > CONNECT_EPS && tail_dist <= HEAL_TOL && rem_len >= MIN_LEN {
                    // Ensure no other segment touches the tail we are about to trim
                    let hit = p1 + v * t;
                    let mid_tail = (tip + hit).scale(0.5);
                    let tail_has_junction = (0..n).any(|k| {
                        k != i
                            && k != j
                            && segments[k].kind != StrokeKind::Reference
                            && pt_seg_dist(mid_tail, segments[k].p1, segments[k].p2)
                                <= CONNECT_EPS
                    });
                    if !tail_has_junction && tail_dist < best_dist {
                        best_dist = tail_dist;
                        best_t = Some(t);
                        best_pt = hit;
                    }
                }
            }

            if best_t.is_some() {
                if is_end {
                    segments[i].p2 = best_pt;
                } else {
                    segments[i].p1 = best_pt;
                }
                healed += 1;
            }
        }
    }

    // Pass 2: Extend tiny undershoots to hit a target segment or meet another free endpoint.
    for i in 0..n {
        if segments[i].kind == StrokeKind::Reference || segments[i].group_id.is_some() {
            continue;
        }
        for is_end in [false, true] {
            let (p1, p2) = (segments[i].p1, segments[i].p2);
            let v = p2 - p1;
            let len = v.len();
            if len < MIN_LEN {
                continue;
            }
            let tip = if is_end { p2 } else { p1 };
            if is_connected(segments, i, tip) {
                continue;
            }
            let ray_dir = if is_end { v.scale(1.0 / len) } else { v.scale(-1.0 / len) };

            let mut best_dist = HEAL_TOL + 1.0;
            let mut best_pt: Option<Vec2> = None;
            let mut best_partner: Option<(usize, bool)> = None;

            for j in 0..n {
                if j == i || segments[j].kind == StrokeKind::Reference {
                    continue;
                }
                let q1 = segments[j].p1;
                let q2 = segments[j].p2;
                let w = q2 - q1;
                let w_len = w.len();
                if w_len < 1e-6 {
                    continue;
                }
                let denom = ray_dir.cross(w);
                if denom.abs() > 1e-5 * w_len {
                    let qp = q1 - tip;
                    let d = qp.cross(w) / denom;
                    let u = qp.cross(ray_dir) / denom;
                    if d > CONNECT_EPS && d <= HEAL_TOL {
                        let u_eps = CONNECT_EPS / w_len;
                        if u >= -u_eps && u <= 1.0 + u_eps {
                            if d < best_dist {
                                best_dist = d;
                                best_pt = Some(tip + ray_dir * d);
                                best_partner = None;
                            }
                        } else if segments[j].group_id.is_none() {
                            // Corner-to-corner undershoot: both free tips extend within HEAL_TOL to meet
                            let (partner_end, ext_j) = if u > 1.0 {
                                (true, (u - 1.0) * w_len)
                            } else {
                                (false, -u * w_len)
                            };
                            if ext_j > CONNECT_EPS && ext_j <= HEAL_TOL {
                                let partner_tip = if partner_end { q2 } else { q1 };
                                if !is_connected(segments, j, partner_tip) && d < best_dist {
                                    best_dist = d;
                                    best_pt = Some(tip + ray_dir * d);
                                    best_partner = Some((j, partner_end));
                                }
                            }
                        }
                    }
                } else {
                    // Nearly collinear: check if an endpoint of j lies directly ahead of tip
                    for q in [q1, q2] {
                        let rel = q - tip;
                        let along = rel.dot(ray_dir);
                        let perp = rel.cross(ray_dir).abs();
                        if along > CONNECT_EPS && along <= HEAL_TOL && perp <= 0.15 && along < best_dist {
                            best_dist = along;
                            best_pt = Some(q);
                            best_partner = None;
                        }
                    }
                }
            }

            if let Some(hit) = best_pt {
                if is_end {
                    segments[i].p2 = hit;
                } else {
                    segments[i].p1 = hit;
                }
                healed += 1;
                if let Some((j, partner_end)) = best_partner {
                    if partner_end {
                        segments[j].p2 = hit;
                    } else {
                        segments[j].p1 = hit;
                    }
                    healed += 1;
                }
            }
        }
    }

    healed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_and_incomplete_circles() {
        for r in [0.1, 0.3, 0.5, 1.0, 10.0] {
            let mut doc = Document::new();
            let ids = add_circle(&mut doc, Vec2::new(-1.0, 0.0), r, StrokeKind::Cut, None).unwrap();
            assert!(ids.len() >= 12, "radio {r}");
            let circles = detect_circles(&doc);
            assert_eq!(circles.len(), 1);
            assert!((circles[0].radius - r).abs() < 1e-6);
            for s in &mut doc.segments {
                s.group_id = None;
            }
            assert_eq!(detect_circles(&doc).len(), 1);
            doc.segments.pop();
            assert!(detect_circles(&doc).is_empty(), "arco abierto de radio {r}");
        }
    }

    #[test]
    fn mixed_circle_keeps_cut_and_crease_distinct() {
        let mut doc = Document::new();
        add_circle(&mut doc, Vec2::ZERO, 10.0, StrokeKind::Cut, None).unwrap();
        doc.segments[0].kind = StrokeKind::Fold;
        assert!(detect_circles(&doc).is_empty());
    }

    #[test]
    fn rdp_simplifies_collinear_freehand_points() {
        let pts = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.1),
            Vec2::new(20.0, -0.05),
            Vec2::new(30.0, 0.0),
            Vec2::new(30.0, 20.0),
        ];
        let out = rdp_simplify(&pts, 0.5);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], Vec2::new(0.0, 0.0));
        assert_eq!(out[1], Vec2::new(30.0, 0.0));
        assert_eq!(out[2], Vec2::new(30.0, 20.0));
    }

    #[test]
    fn rectangle_sides_are_independent_and_chain_selectable() {
        let mut doc = Document::new();
        let ids = add_rectangle(&mut doc, Vec2::new(0.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None).unwrap();
        assert_eq!(ids.len(), 4);
        assert!(doc.segments.iter().all(|s| s.group_id.is_none()));
        let chain = select_shortest_connected_path(&doc, ids[0], ids[0], 0.5);
        assert_eq!(chain.len(), 4);
    }

    #[test]
    fn intersect_extends_two_open_lines_to_corner() {
        let mut doc = Document::new();
        let id1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 30.0), StrokeKind::Cut, None, None).unwrap();
        let id2 = doc.add_segment(Vec2::new(40.0, 90.0), Vec2::new(80.0, 130.0), StrokeKind::Cut, None, None).unwrap();
        let v = intersect_segments(&mut doc, id1, id2, None, None).unwrap();
        assert!((v.x - 0.0).abs() < 1e-4 && (v.y - 50.0).abs() < 1e-4);
        assert!((doc.segments[0].p2.y - 50.0).abs() < 1e-4);
        assert!((doc.segments[1].p1.x - 0.0).abs() < 1e-4 && (doc.segments[1].p1.y - 50.0).abs() < 1e-4);
    }

    #[test]
    fn circular_array_rotates_and_copies() {
        let mut doc = Document::new();
        let id = doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(150.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let added = rotate_array_segments(&mut doc, &[id], Vec2::ZERO, 90.0, 3).unwrap();
        assert_eq!(added, 3);
        assert_eq!(doc.segments.len(), 4);
        assert!((doc.segments[1].p1.x - 0.0).abs() < 1e-4 && (doc.segments[1].p1.y - 100.0).abs() < 1e-4);
    }

    #[test]
    fn magenta_reclassifies_cut_to_fold() {
        let mut doc = Document::new();
        let id = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        apply_color_to_segments(&mut doc, &[id], StrokeKind::Fold.default_rgb());
        assert_eq!(doc.segments[0].kind, StrokeKind::Fold);
        assert_eq!(doc.segments[0].stroke_color, None);
    }

    #[test]
    fn smart_trim_removes_middle_span_only() {
        let mut doc = Document::new();
        let h = doc.add_segment(Vec2::new(0.0, 50.0), Vec2::new(300.0, 50.0), StrokeKind::Cut, None, None).unwrap();
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(200.0, 0.0), Vec2::new(200.0, 100.0), StrokeKind::Cut, None, None);
        let partial = smart_trim_segment(&mut doc, h, Vec2::new(150.0, 50.0)).unwrap();
        assert!(partial);
        assert_eq!(doc.segments.len(), 4); // 2 verticals + 2 remaining horizontal pieces
    }

    #[test]
    fn progressive_shift_click_expands_connected_segments() {
        let mut doc = Document::new();
        let ids = add_rectangle(&mut doc, Vec2::new(0.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None).unwrap();
        let mut sel = HashSet::new();
        sel.insert(ids[0]); // bottom edge (0,0)-(100,0)

        // Shift+click near right edge (100,0)-(100,80) -> adds only right edge
        let add1 = select_progressive_connected(&doc, &sel, ids[1], Vec2::new(100.0, 40.0), 0.5);
        assert_eq!(add1, vec![ids[1]]);
        sel.extend(add1);

        // Shift+click repeatedly on an already-selected edge near top -> expands progressively one by one
        let add2 = select_progressive_connected(&doc, &sel, ids[1], Vec2::new(80.0, 80.0), 0.5);
        assert_eq!(add2.len(), 1);
        sel.extend(add2);
        assert_eq!(sel.len(), 3);

        let add3 = select_progressive_connected(&doc, &sel, ids[0], Vec2::new(0.0, 40.0), 0.5);
        assert_eq!(add3.len(), 1);
        sel.extend(add3);
        assert_eq!(sel.len(), 4);
    }

    #[test]
    fn stretch_only_moves_wrapped_endpoints() {
        let mut doc = Document::new();
        // Horizontal line (0,0) -> (100,0) and vertical line (100,0) -> (100,50)
        let h_id = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let v_id = doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 50.0), StrokeKind::Cut, None, None).unwrap();

        // Box wraps x in [80, 120], y in [-10, 60]: wraps v_id completely, and only p2 of h_id!
        let targets = collect_stretch_targets(&doc, Vec2::new(80.0, -10.0), Vec2::new(120.0, 60.0));
        assert_eq!(targets.len(), 2);
        let moved = apply_stretch(&mut doc, &targets, 25.0, -10.0);
        assert_eq!(moved, 2);

        let h = &doc.segments[doc.find_segment_index(h_id).unwrap()];
        let v = &doc.segments[doc.find_segment_index(v_id).unwrap()];
        // Unwrapped endpoint h.p1 stays at (0,0); wrapped endpoint h.p2 moves to (125,-10)
        assert!((h.p1.x - 0.0).abs() < 1e-6 && (h.p1.y - 0.0).abs() < 1e-6);
        assert!((h.p2.x - 125.0).abs() < 1e-6 && (h.p2.y - (-10.0)).abs() < 1e-6);
        // Fully wrapped vertical moves completely
        assert!((v.p1.x - 125.0).abs() < 1e-6 && (v.p1.y - (-10.0)).abs() < 1e-6);
        assert!((v.p2.x - 125.0).abs() < 1e-6 && (v.p2.y - 40.0).abs() < 1e-6);
    }

    #[test]
    fn snap_ortho_45_and_parse_xy() {
        let p_h = snap_ortho_45(Vec2::ZERO, Vec2::new(50.0, 4.0));
        assert!((p_h.x - 50.0).abs() < 1e-6 && p_h.y.abs() < 1e-6);

        let p_45 = snap_ortho_45(Vec2::ZERO, Vec2::new(40.0, 38.0));
        assert!((p_45.x - p_45.y).abs() < 1e-6 && p_45.x > 35.0);

        assert_eq!(parse_xy_pair("10 -25.5"), Some((10.0, -25.5)));
        assert_eq!(parse_xy_pair("  12,5   3,25 "), Some((12.5, 3.25)));
        assert_eq!(parse_xy_pair("10"), None);
    }

    #[test]
    fn f_extend_then_second_f_trims_overhanging_tail() {
        let mut doc = Document::new();
        // Box [0,100] x [0,100]
        add_rectangle(&mut doc, Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0), StrokeKind::Cut, None).unwrap();
        // Vertical line starting inside at (50, 60) and sticking out below at (50, -30)
        let line_id = doc
            .add_segment(Vec2::new(50.0, 60.0), Vec2::new(50.0, -30.0), StrokeKind::Cut, None, None)
            .unwrap();

        // 1st F near top end -> extends up to y = 100
        collide_segment(&mut doc, line_id, Vec2::new(50.0, 60.0), true).unwrap();
        let s1 = &doc.segments[doc.find_segment_index(line_id).unwrap()];
        assert!((s1.p1.y - 100.0).abs() < 1e-4);
        assert!((s1.p2.y - (-30.0)).abs() < 1e-4);

        // 2nd F -> trims overhanging bottom tail at y = 0 while keeping top at y = 100
        let trimmed = trim_overhanging_ends(&mut doc, line_id).unwrap();
        assert_eq!(trimmed, 1);
        let s2 = &doc.segments[doc.find_segment_index(line_id).unwrap()];
        assert!((s2.p1.y - 100.0).abs() < 1e-4);
        assert!((s2.p2.y - 0.0).abs() < 1e-4);
    }

    #[test]
    fn rotate_zero_copies_rotates_in_place_without_copying() {
        let mut doc = Document::new();
        let id = doc
            .add_segment(Vec2::new(100.0, 0.0), Vec2::new(150.0, 0.0), StrokeKind::Cut, None, None)
            .unwrap();
        let rotated = rotate_array_segments(&mut doc, &[id], Vec2::ZERO, 90.0, 0).unwrap();
        assert_eq!(rotated, 1);
        assert_eq!(doc.segments.len(), 1);
        assert!((doc.segments[0].p1.x - 0.0).abs() < 1e-4 && (doc.segments[0].p1.y - 100.0).abs() < 1e-4);
        assert!((doc.segments[0].p2.x - 0.0).abs() < 1e-4 && (doc.segments[0].p2.y - 150.0).abs() < 1e-4);
    }

    #[test]
    fn move_guides_shifts_all_orientations() {
        let mut doc = Document::new();
        let gh = doc.add_guide(GuideOrientation::Horizontal(10.0));
        let gv = doc.add_guide(GuideOrientation::Vertical(20.0));
        let ga = doc.add_guide(GuideOrientation::Angled {
            origin: Vec2::new(0.0, 0.0),
            angle_deg: 45.0,
        });
        let moved = move_guides(&mut doc, &[gh, gv, ga], 5.0, -3.0, false);
        assert_eq!(moved, 3);
        assert_eq!(doc.guides[0].orientation, GuideOrientation::Horizontal(7.0));
        assert_eq!(doc.guides[1].orientation, GuideOrientation::Vertical(25.0));
        assert_eq!(
            doc.guides[2].orientation,
            GuideOrientation::Angled {
                origin: Vec2::new(5.0, -3.0),
                angle_deg: 45.0
            }
        );
    }

    #[test]
    fn tangent_3_traces_incircle_triangle_and_u_channel() {
        // 3-4-5 right triangle scaled by 10: (0,0), (30,0), (0,40) -> inradius = (30+40-50)/2 = 10, center = (10,10)
        let mut doc = Document::new();
        let s1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(30.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let s2 = doc.add_segment(Vec2::new(30.0, 0.0), Vec2::new(0.0, 40.0), StrokeKind::Cut, None, None).unwrap();
        let s3 = doc.add_segment(Vec2::new(0.0, 40.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let res = tangent_circle_3_traces(
            &doc,
            [s1, s2, s3],
            [Vec2::new(15.0, 0.0), Vec2::new(15.0, 20.0), Vec2::new(0.0, 20.0)],
        )
        .unwrap();
        assert!((res.radius - 10.0).abs() < 1e-4);
        assert!((res.center.x - 10.0).abs() < 1e-4 && (res.center.y - 10.0).abs() < 1e-4);

        // U-channel: bottom y=0, top y=40, left x=0 -> interior circle center=(20,20), r=20
        let mut doc2 = Document::new();
        let bot = doc2.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let top = doc2.add_segment(Vec2::new(0.0, 40.0), Vec2::new(100.0, 40.0), StrokeKind::Cut, None, None).unwrap();
        let left = doc2.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 40.0), StrokeKind::Cut, None, None).unwrap();
        let res2 = tangent_circle_3_traces(
            &doc2,
            [bot, top, left],
            [Vec2::new(50.0, 0.0), Vec2::new(50.0, 40.0), Vec2::new(0.0, 20.0)],
        )
        .unwrap();
        assert!((res2.radius - 20.0).abs() < 1e-4);
        assert!((res2.center.x - 20.0).abs() < 1e-4 && (res2.center.y - 20.0).abs() < 1e-4);
    }

    #[test]
    fn tangent_2_traces_radius_places_circle_inside_corner() {
        let mut doc = Document::new();
        let s1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let s2 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let res = tangent_circle_2_traces_radius(
            &doc,
            [s1, s2],
            [Vec2::new(40.0, 0.0), Vec2::new(0.0, 40.0)],
            15.0,
        )
        .unwrap();
        assert!((res.radius - 15.0).abs() < 1e-4);
        assert!((res.center.x - 15.0).abs() < 1e-4 && (res.center.y - 15.0).abs() < 1e-4);
    }

    #[test]
    fn tangent_line_draw_and_move_snap_to_circle() {
        let mut doc = Document::new();
        add_circle(&mut doc, Vec2::new(50.0, 50.0), 20.0, StrokeKind::Cut, None).unwrap();
        let circles = detect_circles(&doc);
        assert_eq!(circles.len(), 1);
        assert!((circles[0].radius - 20.0).abs() < 0.05);

        // Line starting at (0, 50) going toward upper tangent point of circle (50,50) r=20
        let start = Vec2::new(0.0, 50.0);
        let (_, t_pt, c) = snap_line_endpoint_tangent(&doc, start, Vec2::new(42.0, 68.0), 8.0).unwrap();
        assert!((c.dist(Vec2::new(50.0, 50.0))).abs() < 0.05);
        // Verify exact tangency: (t_pt - start) perpendicular to (t_pt - c)
        let dot = t_pt.sub(start).dot(t_pt.sub(c));
        assert!(dot.abs() < 1e-2);

        // Moving horizontal line (0,0)-(100,0) upward by dy=28 (close to y=30 which is tangent to circle at y=50-20=30)
        let (adj_d, touch, _) = snap_moved_line_tangent(
            &doc,
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(0.0, 28.0),
            5.0,
            &HashSet::new(),
        )
        .unwrap();
        assert!((adj_d.y - 30.0).abs() < 0.05);
        assert!((touch.x - 50.0).abs() < 0.05 && (touch.y - 30.0).abs() < 0.05);
    }

    #[test]
    fn half_mm_quantization_enforces_0_5_mm_step() {
        assert_eq!(quantize_half_mm(12.24), 12.0);
        assert_eq!(quantize_half_mm(12.26), 12.5);
        assert_eq!(quantize_half_mm(-3.76), -4.0);
        assert_eq!(quantize_positive_half_mm(0.1), 0.5);
        assert_eq!(quantize_positive_half_mm(0.4), 0.5);
        assert_eq!(quantize_positive_half_mm(7.3), 7.5);
        let v = quantize_vec2_half_mm(Vec2::new(10.3, -4.8));
        assert_eq!(v, Vec2::new(10.5, -5.0));
    }

    #[test]
    fn contour_offset_expands_and_shrinks_closed_polygon() {
        // 100 x 60 rectangle [0,100] x [0,60]
        let rect = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 60.0),
            Vec2::new(0.0, 60.0),
        ];
        // Outward +10 mm -> [-10,110] x [-10,70] -> area = 120 * 80 = 9600
        let outer = offset_closed_polygon(&rect, 10.0).unwrap();
        assert!((polygon_signed_area(&outer) - 9600.0).abs() < 1e-3);

        // Inward -10 mm -> [10,90] x [10,50] -> area = 80 * 40 = 3200
        let inner = offset_closed_polygon(&rect, -10.0).unwrap();
        assert!((polygon_signed_area(&inner) - 3200.0).abs() < 1e-3);

        // Inward -35 mm -> collapses (height 60 -> -10)
        assert!(offset_closed_polygon(&rect, -35.0).is_err());
    }

    #[test]
    fn ortho_and_chain_dimensions_measure_parallel_lines() {
        let mut doc = Document::new();
        let v1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let v2 = doc.add_segment(Vec2::new(35.0, 0.0), Vec2::new(35.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let _v3 = doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0), StrokeKind::Cut, None, None).unwrap();

        let (p1, p2, d) = ortho_dimension_between_segments(&doc.segments[0], &doc.segments[1]).unwrap();
        assert!((d - 35.0).abs() < 1e-4);
        assert!((p1.y - p2.y).abs() < 1e-4);
        let _ = (v1, v2);

        let (is_h, chain) = chain_parallel_dimensions(&doc, Vec2::new(-10.0, 50.0), Vec2::new(120.0, 50.0));
        assert!(is_h);
        assert_eq!(chain.len(), 2);
        assert!((chain[0].2 - 35.0).abs() < 1e-4);
        assert!((chain[1].2 - 65.0).abs() < 1e-4);
    }

    #[test]
    fn tangent_3_traces_open_cup_places_circle_inside_cup() {
        // Foto 1 geometry: left leaning up-left (-40,80)->(-20,20), right leaning up-right (20,20)->(40,80),
        // horizontal bottom (-15,10)->(15,10). The circle MUST be ABOVE y=10 (inside the cup)!
        let mut doc = Document::new();
        let left = doc.add_segment(Vec2::new(-40.0, 80.0), Vec2::new(-20.0, 20.0), StrokeKind::Cut, None, None).unwrap();
        let right = doc.add_segment(Vec2::new(20.0, 20.0), Vec2::new(40.0, 80.0), StrokeKind::Cut, None, None).unwrap();
        let bot = doc.add_segment(Vec2::new(-15.0, 10.0), Vec2::new(15.0, 10.0), StrokeKind::Cut, None, None).unwrap();
        let res = tangent_circle_3_traces(
            &doc,
            [left, right, bot],
            [Vec2::new(-30.0, 50.0), Vec2::new(30.0, 50.0), Vec2::new(0.0, 10.0)],
        )
        .unwrap();
        // Circle center must be strictly ABOVE the bottom line (y > 10) and centered at x = 0!
        assert!(res.center.y > 10.0 + res.radius * 0.9, "Expected circle above bottom line, got {:?}", res);
        assert!(res.center.x.abs() < 1e-3);
    }

    #[test]
    fn moving_circle_snaps_tangentially_to_stationary_line_and_group_snaps_to_circle() {
        let mut doc = Document::new();
        // Stationary horizontal line at y = 0 from x = -100 to 100
        let _line = doc.add_segment(Vec2::new(-100.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        // Circle centered at (0, 50) with radius 20
        let c_ids = add_circle(&mut doc, Vec2::new(0.0, 50.0), 20.0, StrokeKind::Cut, None).unwrap();
        let moving_circle: HashSet<u64> = c_ids.into_iter().collect();

        // Move circle downward by dy = -28 (center -> y=22, 2mm above tangent y=20) -> snaps to dy = -30!
        let (adj_d, touch, new_c) = snap_moved_elements_tangent(&doc, &moving_circle, Vec2::new(0.0, -28.0), 6.0).unwrap();
        assert!((adj_d.y - (-30.0)).abs() < 0.05);
        assert!((new_c.y - 20.0).abs() < 0.05);
        assert!(touch.y.abs() < 0.05);
    }

    #[test]
    fn f_key_on_outside_stub_extends_50m_outward_and_trims_past_collision() {
        // Foto 6: horizontal/angled line at y=0, vertical line from y=-20 to y=80.
        // Cursor clicks at (0, -10) on the bottom protruding stub!
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0), StrokeKind::Cut, None, None);
        let vert = doc
            .add_segment(Vec2::new(0.0, -20.0), Vec2::new(0.0, 80.0), StrokeKind::Cut, None, None)
            .unwrap();
        let (hit_up, hit_down) = extend_or_trim_from_cursor_f(&mut doc, vert, Vec2::new(0.0, -10.0)).unwrap();
        assert!(hit_up && !hit_down);
        let s = &doc.segments[doc.find_segment_index(vert).unwrap()];
        let y_min = s.p1.y.min(s.p2.y);
        let y_max = s.p1.y.max(s.p2.y);
        // Trimmed at y = 0 (everything above collision erased) and extended 50,000 mm downward from y=-10!
        assert!(y_max.abs() < 1e-4, "Expected upper end at collision y=0, got {y_max}");
        assert!((y_min - (-50_010.0)).abs() < 1e-2, "Expected lower end at -50010 mm, got {y_min}");
    }

    #[test]
    fn mediatriz_finds_parallel_on_cursor_side_vertical_horizontal_and_angled() {
        let mut doc = Document::new();
        // Three vertical lines at x = 0, x = 100, x = 300 (height 0..200)
        let v0 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 200.0), StrokeKind::Cut, None, None).unwrap();
        let v1 = doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 200.0), StrokeKind::Fold, None, None).unwrap();
        let v2 = doc.add_segment(Vec2::new(300.0, 0.0), Vec2::new(300.0, 200.0), StrokeKind::Cut, None, None).unwrap();

        // Cursor just to the LEFT of v1 -> nearest is v1, parallel on left is v0 -> vertical guide at x = 50
        let m_left = find_mediatriz_guide(&doc, Vec2::new(90.0, 100.0)).unwrap();
        assert_eq!(m_left.seg_a_id, v1);
        assert_eq!(m_left.seg_b_id, v0);
        assert!((m_left.dist_mm - 100.0).abs() < 1e-4);
        match m_left.guide {
            GuideOrientation::Vertical(x) => assert!((x - 50.0).abs() < 1e-4),
            other => panic!("Expected Vertical guide at x=50, got {:?}", other),
        }

        // Cursor just to the RIGHT of v1 -> nearest is v1, parallel on right is v2 -> vertical guide at x = 200
        let m_right = find_mediatriz_guide(&doc, Vec2::new(115.0, 100.0)).unwrap();
        assert_eq!(m_right.seg_a_id, v1);
        assert_eq!(m_right.seg_b_id, v2);
        assert!((m_right.dist_mm - 200.0).abs() < 1e-4);
        match m_right.guide {
            GuideOrientation::Vertical(x) => assert!((x - 200.0).abs() < 1e-4),
            other => panic!("Expected Vertical guide at x=200, got {:?}", other),
        }

        // Cursor to the LEFT of v0 -> no parallel on the left side -> None
        assert!(find_mediatriz_guide(&doc, Vec2::new(-10.0, 100.0)).is_none());

        // Angled parallel lines at 45 degrees separated by sqrt(2)*10 mm
        let mut doc2 = Document::new();
        doc2.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0), StrokeKind::Cut, None, None);
        doc2.add_segment(Vec2::new(0.0, 20.0), Vec2::new(100.0, 120.0), StrokeKind::Cut, None, None);
        let m_ang = find_mediatriz_guide(&doc2, Vec2::new(50.0, 52.0)).unwrap();
        match m_ang.guide {
            GuideOrientation::Angled { origin, angle_deg } => {
                assert!((angle_deg - 45.0).abs() < 1e-3);
                // Line y = x + 10 -> origin.y - origin.x == 10
                assert!(((origin.y - origin.x) - 10.0).abs() < 1e-3);
            }
            other => panic!("Expected Angled guide, got {:?}", other),
        }
    }

    #[test]
    fn rotate_array_segments_rotates_guides_in_place_and_copies() {
        let mut doc = Document::new();
        let gid = doc.add_guide(GuideOrientation::Horizontal(0.0));
        // Rotate horizontal guide y=0 by 90 deg around (0, 0) -> vertical guide x=0
        let count = rotate_array_segments(&mut doc, &[gid], Vec2::ZERO, 90.0, 0).unwrap();
        assert_eq!(count, 1);
        match doc.guides[0].orientation {
            GuideOrientation::Vertical(x) => assert!(x.abs() < 1e-4),
            other => panic!("Expected Vertical guide at x=0, got {:?}", other),
        }
        // Array copy by 45 deg (1 copy) -> adds an angled guide at 135 deg
        let added = rotate_array_segments(&mut doc, &[gid], Vec2::ZERO, 45.0, 1).unwrap();
        assert_eq!(added, 1);
        assert_eq!(doc.guides.len(), 2);
        match doc.guides[1].orientation {
            GuideOrientation::Angled { angle_deg, .. } => assert!((angle_deg - 135.0).abs() < 1e-3),
            other => panic!("Expected Angled guide at 135 deg, got {:?}", other),
        }
    }

    #[test]
    fn mediatriz_handles_non_parallel_bisector_and_preselected_lines_ignoring_middle() {
        // 1. Non-parallel lines: y = 0 (horizontal) and x = 0 (vertical) in 1st quadrant -> 45 deg bisector!
        let mut doc = Document::new();
        let h = doc.add_segment(Vec2::new(10.0, 0.0), Vec2::new(110.0, 0.0), StrokeKind::Cut, None, None).unwrap();
        let v = doc.add_segment(Vec2::new(0.0, 10.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None).unwrap();
        let m = find_mediatriz_guide(&doc, Vec2::new(40.0, 10.0)).unwrap();
        assert!((m.seg_a_id == h && m.seg_b_id == v) || (m.seg_a_id == v && m.seg_b_id == h));
        match m.guide {
            GuideOrientation::Angled { origin, angle_deg } => {
                assert!((angle_deg - 45.0).abs() < 1e-2, "Expected 45 deg bisector, got {angle_deg}");
                assert!((origin.x - origin.y).abs() < 1e-2, "Expected bisector through origin y=x, got {:?}", origin);
            }
            other => panic!("Expected Angled 45 deg bisector, got {:?}", other),
        }

        // 2. Three parallel lines at x = 0, x = 40 (middle obstacle), x = 200.
        // Pre-selecting x = 0 and x = 200 ignores x = 40 and creates guide at x = 100!
        let mut doc2 = Document::new();
        let l0 = doc2.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let _mid_obstacle = doc2.add_segment(Vec2::new(40.0, 0.0), Vec2::new(40.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let l2 = doc2.add_segment(Vec2::new(200.0, 0.0), Vec2::new(200.0, 100.0), StrokeKind::Cut, None, None).unwrap();
        let mut sel = HashSet::new();
        sel.insert(l0);
        sel.insert(l2);
        let m_sel = find_mediatriz_guide_with_selection(&doc2, Vec2::new(10.0, 50.0), &sel).unwrap();
        match m_sel.guide {
            GuideOrientation::Vertical(x) => assert!((x - 100.0).abs() < 1e-4, "Expected x=100, got {x}"),
            other => panic!("Expected Vertical guide at x=100, got {:?}", other),
        }
    }

    #[test]
    fn dieboard_template_creates_margins_r10_handle_and_15mm_gripper() {
        let mut empty_doc = Document::new();
        assert!(add_dieboard_template(&mut empty_doc, &DieboardParams::default(), None).is_err());

        // Create a 300 x 200 mm box centered at origin: x in [-150, 150], y in [-100, 100]
        let mut doc = Document::new();
        add_rectangle(
            &mut doc,
            Vec2::new(-150.0, -100.0),
            Vec2::new(150.0, 100.0),
            StrokeKind::Cut,
            None,
        )
        .unwrap();

        let params = DieboardParams::default();
        let res = add_dieboard_template(&mut doc, &params, None).unwrap();

        // Check outer margins: 40 left, 40 right, 20 bottom, 60 top
        assert!((res.board_min.x - (-190.0)).abs() < 1e-6);
        assert!((res.board_max.x - 190.0).abs() < 1e-6);
        assert!((res.board_min.y - (-120.0)).abs() < 1e-6);
        assert!((res.board_max.y - 160.0).abs() < 1e-6);
        assert!((res.board_width_mm - 380.0).abs() < 1e-6);
        assert!((res.board_height_mm - 280.0).abs() < 1e-6);
        assert!((res.handle_width_mm - 90.0).abs() < 1e-6);
        assert!((res.handle_height_mm - 30.0).abs() < 1e-6);

        // Verify corner radius 10 mm: no point should be at sharp corner (190, 160)
        let sharp_tr = Vec2::new(190.0, 160.0);
        let board_segs: Vec<&Segment> = doc
            .segments
            .iter()
            .filter(|s| s.group_id == Some(res.group_id))
            .collect();
        assert!(!board_segs.is_empty());
        for s in &board_segs {
            assert!(s.p1.dist(sharp_tr) > 2.5, "Top-right corner must be rounded with R10");
            assert!(s.p2.dist(sharp_tr) > 2.5, "Top-right corner must be rounded with R10");
        }

        // Verify gripper block: 15 x 15 mm centered at x = 0, y in [-120, -105]
        let gripper_segs: Vec<&Segment> = board_segs
            .iter()
            .copied()
            .filter(|s| s.p1.x.abs() <= 7.5 && s.p2.x.abs() <= 7.5 && s.p1.y < 0. && s.p2.y < 0.)
            .collect();
        assert_eq!(gripper_segs.len(), 3);
        assert!(board_segs.iter().all(|s| s.stroke_color == Some(DIEBOARD_RGB)));
        for s in &board_segs {
            if (s.p1.y + 120.).abs() < 1e-6 && (s.p2.y + 120.).abs() < 1e-6 {
                assert!(s.p1.x.max(s.p2.x) <= -7.5 || s.p1.x.min(s.p2.x) >= 7.5);
            }
            assert_eq!(board_segs.iter().filter(|other| other.p1.dist(s.p2) < 1e-6).count(), 1);
        }
        let mut gx_min = f64::INFINITY;
        let mut gx_max = f64::NEG_INFINITY;
        let mut gy_min = f64::INFINITY;
        let mut gy_max = f64::NEG_INFINITY;
        for s in &gripper_segs {
            gx_min = gx_min.min(s.p1.x).min(s.p2.x);
            gx_max = gx_max.max(s.p1.x).max(s.p2.x);
            gy_min = gy_min.min(s.p1.y).min(s.p2.y);
            gy_max = gy_max.max(s.p1.y).max(s.p2.y);
        }
        assert!((gx_min - (-7.5)).abs() < 1e-6);
        assert!((gx_max - 7.5).abs() < 1e-6);
        assert!((gy_min - (-120.0)).abs() < 1e-6);
        assert!((gy_max - (-105.0)).abs() < 1e-6);

        // Re-applying with replace_group_id should replace cleanly without expanding the board
        let count_before = doc.segments.len();
        let res2 = add_dieboard_template(&mut doc, &params, Some(res.group_id)).unwrap();
        assert_eq!(doc.segments.len(), count_before);
        assert!((res2.board_width_mm - 380.0).abs() < 1e-6);
        assert!((res2.board_height_mm - 280.0).abs() < 1e-6);
    }

    #[test]
    fn align_and_distribute_moves_rigid_shapes_equidistantly() {
        let mut doc = Document::new();
        // 3 separate 20x20 squares at x=[0..20], x=[30..50], x=[100..120], staggered in Y
        let r1 = add_rectangle(&mut doc, Vec2::new(0.0, 0.0), Vec2::new(20.0, 20.0), StrokeKind::Cut, None).unwrap();
        let r2 = add_rectangle(&mut doc, Vec2::new(30.0, 40.0), Vec2::new(50.0, 60.0), StrokeKind::Cut, None).unwrap();
        let r3 = add_rectangle(&mut doc, Vec2::new(100.0, 10.0), Vec2::new(120.0, 30.0), StrokeKind::Cut, None).unwrap();
        let sel: HashSet<u64> = r1.iter().chain(r2.iter()).chain(r3.iter()).copied().collect();

        assert_eq!(count_selected_align_objects(&doc, &sel), 3);

        // Equidistant Horizontal Distribute: total span = 120, total width = 60 -> gap = 30 -> r2 should move to x=[50..70]
        align_or_distribute_selected(&mut doc, &sel, AlignOp::DistributeH).unwrap();
        let r2_min_x = r2.iter().map(|id| {
            let s = &doc.segments[doc.find_segment_index(*id).unwrap()];
            s.p1.x.min(s.p2.x)
        }).fold(f64::INFINITY, f64::min);
        assert!((r2_min_x - 50.0).abs() < 1e-6, "Expected r2 min_x = 50, got {r2_min_x}");

        // Center vertically: selection y in [0, 60] -> cy = 30 -> all 3 squares should have y in [20, 40]
        align_or_distribute_selected(&mut doc, &sel, AlignOp::CenterV).unwrap();
        for group in [&r1, &r2, &r3] {
            let min_y = group.iter().map(|id| {
                let s = &doc.segments[doc.find_segment_index(*id).unwrap()];
                s.p1.y.min(s.p2.y)
            }).fold(f64::INFINITY, f64::min);
            assert!((min_y - 20.0).abs() < 1e-6, "Expected centered min_y = 20, got {min_y}");
        }

        // Align Left: all 3 squares should have min_x = 0
        align_or_distribute_selected(&mut doc, &sel, AlignOp::Left).unwrap();
        for group in [&r1, &r2, &r3] {
            let min_x = group.iter().map(|id| {
                let s = &doc.segments[doc.find_segment_index(*id).unwrap()];
                s.p1.x.min(s.p2.x)
            }).fold(f64::INFINITY, f64::min);
            assert!(min_x.abs() < 1e-6, "Expected left-aligned min_x = 0, got {min_x}");
        }
    }

    #[test]
    fn cut_inside_crease_keeps_both_tails_and_undo_history() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::ZERO, StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(40.0, 0.0), Vec2::new(60.0, 0.0), StrokeKind::Cut, None, None);
        let before = doc.snapshot();
        assert_eq!(clean_overlapping_segments(&mut doc), 1);
        assert_eq!(doc.segments.iter().map(|s| s.id).collect::<HashSet<_>>().len(), 3);
        assert_eq!(doc.total_cut_length_mm(), 20.0);
        assert_eq!(doc.total_fold_length_mm(), 80.0);
        let after = doc.snapshot();
        assert_eq!(clean_overlapping_segments(&mut doc), 0);
        assert!(doc.undo());
        assert_eq!(doc.snapshot(), before);
        assert!(doc.redo());
        assert_eq!(doc.snapshot(), after);
    }

    #[test]
    fn clean_overlapping_segments_removes_duplicates_and_partial_overlaps_keeping_disjoint() {
        let mut doc = Document::new();
        // 3 stacked/overlapping segments on y = 0: [0..100], [100..0] (reversed duplicate), [40..140] (partial overlap)
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(40.0, 0.0), Vec2::new(140.0, 0.0), StrokeKind::Cut, None, None);
        // Separate disjoint collinear segment on y = 0: [200..250] — must NOT be merged or removed!
        doc.add_segment(Vec2::new(200.0, 0.0), Vec2::new(250.0, 0.0), StrokeKind::Cut, None, None);

        let removed = clean_overlapping_segments(&mut doc);
        assert_eq!(removed, 2, "Expected 2 redundant overlapping segments removed");
        assert_eq!(doc.segments.len(), 2, "Expected 1 merged span [0..140] + 1 disjoint span [200..250]");
        let mut lens: Vec<f64> = doc.segments.iter().map(|s| s.length()).collect();
        lens.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((lens[0] - 50.0).abs() < 1e-4);
        assert!((lens[1] - 140.0).abs() < 1e-4);
    }

    #[test]
    fn small_radius_fillets_never_disappear_and_keep_closed_planar_contour() {
        use crate::planar::PlanarGraph;

        // Test 1: 90-degree corners with R = 0.5, 1.0, 1.5, 2.0 mm on a closed rectangle
        for radius in [0.5_f64, 1.0, 1.5, 2.0] {
            let mut doc = Document::new();
            let s1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0), StrokeKind::Cut, None, None).unwrap();
            let s2 = doc.add_segment(Vec2::new(20.0, 0.0), Vec2::new(20.0, 20.0), StrokeKind::Cut, None, None).unwrap();
            doc.add_segment(Vec2::new(20.0, 20.0), Vec2::new(0.0, 20.0), StrokeKind::Cut, None, None).unwrap();
            doc.add_segment(Vec2::new(0.0, 20.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None).unwrap();

            corner_chamfer_or_fillet(&mut doc, s1, s2, radius, true)
                .unwrap_or_else(|e| panic!("fillet R={radius} failed: {e}"));

            let bp = doc.bezier_paths.last().expect("bezier path created");
            let arc_segs: Vec<&Segment> = doc
                .segments
                .iter()
                .filter(|s| s.group_id == Some(bp.id))
                .collect();
            assert!(
                !arc_segs.is_empty(),
                "fillet R={radius} mm must produce visible arc segments"
            );
            // Every emitted segment must survive both Document::add_segment (0.05) and PlanarGraph (0.08)
            for seg in &arc_segs {
                assert!(
                    seg.length() >= 0.08,
                    "fillet R={radius} mm emitted too-short segment {:.4} mm",
                    seg.length()
                );
            }
            // Exact endpoints connect to trimmed straight lines
            let p_trim = Vec2::new(20.0 - radius, 0.0);
            let q_trim = Vec2::new(20.0, radius);
            assert!(arc_segs.first().unwrap().p1.dist(p_trim) < 1e-6);
            assert!(arc_segs.last().unwrap().p2.dist(q_trim) < 1e-6);

            let mut graph = PlanarGraph::default();
            graph.ensure_updated(&doc, None);
            assert_eq!(
                graph.solid_face_count(),
                1,
                "fillet R={radius} mm must keep closed face in PlanarGraph"
            );
        }

        // Test 2: Obtuse 135-degree corner with R = 1.0 and 2.0 mm (short arc sweep = 45 deg)
        for radius in [1.0_f64, 2.0] {
            let mut doc = Document::new();
            let s1 = doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), StrokeKind::Cut, None, None).unwrap();
            let s2 = doc.add_segment(Vec2::new(10.0, 0.0), Vec2::new(20.0, 10.0), StrokeKind::Cut, None, None).unwrap();
            corner_chamfer_or_fillet(&mut doc, s1, s2, radius, true).unwrap();
            let bp = doc.bezier_paths.last().unwrap();
            let count = doc.segments.iter().filter(|s| s.group_id == Some(bp.id)).count();
            assert!(count >= 1, "obtuse corner R={radius} mm must keep arc segments");
        }
    }

    #[test]
    fn clean_overlapping_heals_undershoots_and_overshoots_closing_island() {
        let mut doc = Document::new();
        // 100 x 60 rectangle with:
        // - top edge undershooting the right wall by 0.8 mm (x ends at 99.2 instead of 100.0)
        // - right wall overshooting below y=0 by 0.7 mm (y starts at -0.7 instead of 0.0)
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -0.7), Vec2::new(100.0, 60.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 60.0), Vec2::new(99.2, 60.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 60.0), StrokeKind::Cut, None, None);

        let mut graph_before = crate::planar::PlanarGraph::default();
        graph_before.ensure_updated(&doc, None);
        assert_eq!(
            graph_before.solid_face_count(),
            0,
            "0.8 mm gap should prevent face closure before Doctor cleaning"
        );

        let changes = clean_overlapping_segments(&mut doc);
        assert!(changes >= 2, "Expected both overshoot trim and undershoot extend, got {changes}");

        let mut graph_after = crate::planar::PlanarGraph::default();
        graph_after.ensure_updated(&doc, None);
        assert_eq!(
            graph_after.solid_face_count(),
            1,
            "Doctor cleaning must close the island into 1 solid face"
        );
        assert!((graph_after.faces[0].area_mm2 - 6000.0).abs() < 1.0);
    }
}
