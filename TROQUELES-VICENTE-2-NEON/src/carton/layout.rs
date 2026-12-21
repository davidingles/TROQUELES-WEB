use super::*;
use crate::{model::Segment, planar::is_auxiliary_segment};

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub(super) params: Carton,
    origin: Vec2,
}

fn same(a: &Segment, b: &Segment) -> bool {
    a.kind == b.kind
        && ((a.p1.dist(b.p1) < 0.001 && a.p2.dist(b.p2) < 0.001)
            || (a.p2.dist(b.p1) < 0.001 && a.p1.dist(b.p2) < 0.001))
}

impl Layout {
    // Older projects have no parameters. Look for three body creases,
    // a glue hinge, a free edge and a second hinge beyond a lid.
    pub(super) fn detect(doc: &Document) -> Option<Self> {
        if doc.segments.is_empty() {
            return None;
        }
        if let Some(params) = doc.carton {
            let b = params.drop_for(-1.);
            let h = params.crease_top(1) - b;
            let x = params.faces[0];
            for s in &doc.segments {
                if s.kind != Fold
                    || (s.p1.x - s.p2.x).abs() > 0.001
                    || ((s.p1.y - s.p2.y).abs() - h).abs() > 0.001
                {
                    continue;
                }
                let origin = Vec2::new(s.p1.x - x, s.p1.y.min(s.p2.y) - b);
                // Equal-width walls can otherwise make the glue fold look like
                // the first interior crease. Anchor the row to its free edge.
                let right = origin.x + params.faces.iter().sum::<f64>();
                if !doc.segments.iter().any(|e| {
                    e.kind == Cut
                        && (e.p1.x - right).abs() < 0.001
                        && (e.p2.x - right).abs() < 0.001
                        && (e.p1.y.min(e.p2.y) - origin.y - b).abs() < 0.001
                        && ((e.p1.y - e.p2.y).abs() - (params.height - params.drop_for(1.) - b)).abs() < 0.001
                }) {
                    continue;
                }
                let mut next = x;
                if params.faces[1..3].iter().all(|w| {
                    next += w;
                    doc.segments.iter().any(|e| {
                        e.kind == Fold
                            && (e.p1.x - origin.x - next).abs() < 0.001
                            && (e.p2.x - e.p1.x).abs() < 0.001
                            && ((e.p1.y - e.p2.y).abs() - (params.crease_top(2) - b)).abs() < 0.001
                    })
                }) {
                    return Some(Self { params, origin });
                }
            }
        }
        let mut walls: Vec<_> = doc
            .segments
            .iter()
            .filter(|s| {
                !is_auxiliary_segment(s)
                    && (s.p1.x - s.p2.x).abs() < 0.001
                    && (s.p1.y - s.p2.y).abs() > 5.
            })
            .collect();
        walls.sort_by(|a, b| a.p1.x.total_cmp(&b.p1.x));
        let folds: Vec<_> = walls.iter().copied().filter(|s| s.kind == Fold).collect();
        for row in folds.windows(4) {
            let low = row[1].p1.y.min(row[1].p2.y);
            let high = row[1].p1.y.max(row[1].p2.y);
            let aligned = |s: &Segment| {
                (s.p1.y.min(s.p2.y) - low).abs() < 0.001
                    && (s.p1.y.max(s.p2.y) - high).abs() < 0.001
            };
            if !row.iter().all(|s| aligned(s)) {
                continue;
            }
            let Some(right) = walls
                .iter()
                .find(|s| s.kind == Cut && s.p1.x > row[3].p1.x && aligned(s))
            else {
                continue;
            };
            let xs = [
                row[0].p1.x,
                row[1].p1.x,
                row[2].p1.x,
                row[3].p1.x,
                right.p1.x,
            ];
            let faces = std::array::from_fn(|i| xs[i + 1] - xs[i]);
            if faces.iter().any(|w| *w < 5.) {
                continue;
            }
            let mut params = Carton {
                faces,
                height: high - low,
                imported_top: true,
                imported_base: true,
                ..Default::default()
            };
            let mut has_tuck = false;
            for (y, sign) in [(high, 1.), (low, -1.)] {
                let mut end = End::Open;
                let mut central = false;
                for s in doc.segments.iter().filter(|s| {
                    s.kind == Fold
                        && !is_auxiliary_segment(s)
                        && s.p1.x.min(s.p2.x) >= xs[0] - 0.001
                        && s.p1.x.max(s.p2.x) <= xs[4] + 0.001
                }) {
                    let dist = (s.p1.y - y) * sign;
                    if (s.p1.y - s.p2.y).abs() > 0.001 {
                        continue;
                    }
                    if dist.abs() < 0.001 {
                        end = End::Seal;
                    }
                    if dist > 1.
                        && [0, 2].iter().any(|&i| {
                            (s.p1.x.min(s.p2.x) - xs[i]).abs() < 0.01
                                && (s.p1.x.max(s.p2.x) - xs[i + 1]).abs() < 0.01
                        })
                    {
                        has_tuck = true;
                        end = End::Tuck;
                        central = s.p1.x.min(s.p2.x) > xs[1];
                        break;
                    }
                }
                if sign > 0. {
                    params.top = end;
                    params.central = central;
                } else {
                    if end == End::Seal {
                        let below = |s: &&Segment| {
                            s.p1.y.min(s.p2.y) < low - 0.01
                                && s.p1.x.min(s.p2.x) >= xs[0] - 0.001
                                && s.p1.x.max(s.p2.x) <= xs[4] + 0.001
                                && !is_auxiliary_segment(s)
                        };
                        if doc
                            .segments
                            .iter()
                            .filter(below)
                            .any(|s| s.kind == Fold && (s.p1.y - s.p2.y).abs() > 1.)
                        {
                            end = End::Auto;
                        } else if doc.segments.iter().filter(below).count() > 14 {
                            end = End::Snap;
                        }
                    }
                    params.base = end;
                    params.base_central = central;
                }
            }
            if has_tuck {
                return Some(Self {
                    params,
                    origin: Vec2::new(xs[0], low),
                });
            }
        }
        None
    }

    pub(super) fn apply(self, doc: &mut Document, mut next: Carton) -> Result<(), String> {
        let old = self.params;
        let mut baseline = old.document().segments;
        let mut target = next.document().segments;
        let width = old.faces.iter().sum::<f64>();
        for change in baseline.iter_mut().chain(&mut target) {
            change.p1 = change.p1.add(self.origin);
            change.p2 = change.p2.add(self.origin);
        }
        // Only replace an imported end when its controls have changed.
        // On native ends match individual segments, preserving IDs, artwork,
        // unrelated cuts, user modifications and the opposite closure.
        for top in [true, false] {
            if !(if top {
                old.imported_top
            } else {
                old.imported_base
            }) {
                continue;
            }
            let within = |s: &Segment| {
                let a = s.p1.sub(self.origin);
                let b = s.p2.sub(self.origin);
                !is_auxiliary_segment(s)
                    && a.x.min(b.x) >= -0.001
                    && a.x.max(b.x) <= width + 0.001
                    && if top {
                        a.y.min(b.y) >= old.height - 0.001
                    } else {
                        a.y.max(b.y) <= 0.001
                    }
            };
            let changed = baseline
                .iter()
                .filter(|s| within(s))
                .any(|s| !target.iter().any(|t| same(s, t)))
                || target
                    .iter()
                    .filter(|s| within(s))
                    .any(|s| !baseline.iter().any(|t| same(s, t)));
            if changed {
                baseline.retain(|s| !within(s));
                baseline.extend(doc.segments.iter().filter(|s| within(s)).cloned());
                if top {
                    next.imported_top = false;
                } else {
                    next.imported_base = false;
                }
            }
        }

        let mut remove = std::collections::HashSet::new();
        for s in baseline {
            if let Some(i) = target.iter().position(|t| same(&s, t)) {
                target.swap_remove(i);
                continue;
            }
            let Some(found) = doc
                .segments
                .iter()
                .find(|t| !is_auxiliary_segment(t) && same(&s, t))
            else {
                return Err(
                    "Hay ediciones en el cierre. Deshaz esas ediciones antes de sustituirlo."
                        .into(),
                );
            };
            remove.insert(found.id);
        }
        if remove.is_empty() && target.is_empty() {
            return Ok(());
        }
        doc.push_undo();
        doc.segments.retain(|s| !remove.contains(&s.id));
        for s in target {
            doc.add_segment(s.p1, s.p2, s.kind, None, None);
        }
        doc.carton = Some(next);
        doc.mark_changed();
        Ok(())
    }
}
