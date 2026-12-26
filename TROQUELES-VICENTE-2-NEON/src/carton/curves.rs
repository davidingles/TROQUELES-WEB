use super::*;
use crate::model::{BezierNode, BezierPath};

type Point = (f64, f64);
type Circle = (f64, f64, f64);

fn on_circle((x, y): Point, (cx, cy, r): Circle) -> bool {
    r > 0.05 && ((x - cx).hypot(y - cy) - r).abs() < 1e-7
}

impl Panel<'_> {
    // Keep the explicit intersections as vertices for the folding graph. The
    // pen handles are computed from the generating circle, never fitted to chords.
    pub(super) fn curved_cut(&mut self, path: &[Point], circles: &[Circle]) {
        let mut i = 0;
        while i + 1 < path.len() {
            let Some(&circle) = circles
                .iter()
                .find(|&&c| on_circle(path[i], c) && on_circle(path[i + 1], c))
            else {
                self.cut(&path[i..=i + 1]);
                i += 1;
                continue;
            };
            let first = i;
            while i + 1 < path.len() && on_circle(path[i + 1], circle) {
                i += 1;
            }
            let start = self.doc.segments.len();
            self.cut(&path[first..=i]);
            if self.doc.segments.len() == start {
                continue;
            }
            let center = self.point(circle.0, circle.1);
            let pts: Vec<Vec2> = (first..=i)
                .map(|idx| self.point(path[idx].0, path[idx].1))
                .collect();
            // Compute total signed sweep from consecutive chord angles so 180° arcs
            // never suffer atan2(±0, -r²) sign flips, and split into ≤90° cubic segments.
            let mut total_theta = 0.0_f64;
            for w in pts.windows(2) {
                let ua = w[0] - center;
                let ub = w[1] - center;
                total_theta += ua.cross(ub).atan2(ua.dot(ub));
            }
            let n_segs = if total_theta.abs() > 2.2 {
                ((total_theta.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize).max(2)
            } else {
                1
            };
            let seg_theta = total_theta / n_segs as f64;
            let k = 4. / 3. * (seg_theta / 4.).tan();
            let a0 = pts[0];
            let u0 = a0 - center;
            let mut nodes = Vec::with_capacity(n_segs + 1);
            for s_idx in 0..=n_segs {
                let ang = seg_theta * s_idx as f64;
                let (sin_a, cos_a) = ang.sin_cos();
                let r_vec = Vec2::new(
                    u0.x * cos_a - u0.y * sin_a,
                    u0.x * sin_a + u0.y * cos_a,
                );
                let anchor = if s_idx == 0 {
                    a0
                } else if s_idx == n_segs {
                    *pts.last().unwrap()
                } else {
                    center + r_vec
                };
                let tangent = Vec2::new(-r_vec.y, r_vec.x) * k;
                nodes.push(BezierNode {
                    anchor,
                    handle_in: (s_idx > 0).then_some(anchor - tangent),
                    handle_out: (s_idx < n_segs).then_some(anchor + tangent),
                });
            }
            let id = self.doc.alloc_id();
            for seg in &mut self.doc.segments[start..] {
                seg.group_id = Some(id);
            }
            self.doc.bezier_paths.push(BezierPath {
                id,
                kind: Cut,
                stroke_color: None,
                closed: false,
                nodes,
            });
        }
    }

    // Both sides start at the crest of the same radius. Move the horizontal
    // crease down to its true intersections with the arc or its tangent line.
    pub(super) fn snap_cut(
        &mut self,
        mut path: Vec<Point>,
        drop: f64,
        radius: f64,
        feet: &[Circle],
    ) {
        let roots = [(0., radius, radius), (self.width, radius, radius)];
        if drop > 0. {
            let mut hits = Vec::new();
            let original = path.clone();
            for i in (0..original.len() - 1).rev() {
                let (a, b) = (original[i], original[i + 1]);
                if (a.1 < drop) == (b.1 < drop) {
                    continue;
                }
                let x = if let Some(&(cx, cy, r)) =
                    roots.iter().find(|&&c| on_circle(a, c) && on_circle(b, c))
                {
                    cx + (a.0 + b.0 - 2. * cx).signum()
                        * (r * r - (drop - cy).powi(2)).max(0.).sqrt()
                } else {
                    a.0 + (b.0 - a.0) * (drop - a.1) / (b.1 - a.1)
                };
                let hit = (x, drop);
                // Never move the tangent point. For an intersection within
                // the 0.05 mm weld tolerance, only move an interior sample.
                let da = (x - a.0).hypot(drop - a.1);
                let db = (x - b.0).hypot(drop - b.1);
                if da.min(db) < 0.05 {
                    let k = if da < db { i } else { i + 1 };
                    if k > 0
                        && k + 1 < original.len()
                        && roots.iter().any(|&r| {
                            on_circle(original[k - 1], r) && on_circle(original[k + 1], r)
                        })
                    {
                        path[k] = hit;
                    }
                } else {
                    path.insert(i + 1, hit);
                }
                hits.push(x);
            }
            if let [a, b] = hits[..] {
                self.fold(a.min(b), drop, a.max(b), drop);
            }
        }
        let mut circles = roots.to_vec();
        circles.extend_from_slice(feet);
        self.curved_cut(&path, &circles);
    }
}
