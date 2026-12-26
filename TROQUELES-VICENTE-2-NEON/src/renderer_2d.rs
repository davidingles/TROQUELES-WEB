use std::collections::HashSet;
use std::sync::Arc;

use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2 as EguiVec2};

use crate::model::{Camera2D, DimensionKind, Document, StrokeKind, Vec2};
use crate::planar::PlanarGraph;
use crate::spatial::{SmartGuidesResult, SnapKind, SnapResult};

pub use crate::model::DimsMode;

/// A visible automatic dimension in world millimeter coordinates, shared between
/// the 2D canvas renderer and the vector PDF exporter so both match exactly.
#[derive(Debug, Clone)]
pub struct VisibleAutoDim {
    pub p1: Vec2,
    pub p2: Vec2,
    pub ext1: Option<Vec2>,
    pub ext2: Option<Vec2>,
    pub label: String,
    pub is_vertical: bool,
    pub is_overall: bool,
    pub dim_axis: Option<crate::parametric::DimAxis>,
}

fn face_poly_bounds(poly: &[Vec2]) -> Option<(Vec2, Vec2)> {
    if poly.len() < 3 {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for pt in poly {
        min_x = min_x.min(pt.x);
        min_y = min_y.min(pt.y);
        max_x = max_x.max(pt.x);
        max_y = max_y.max(pt.y);
    }
    Some((Vec2::new(min_x, min_y), Vec2::new(max_x, max_y)))
}

/// Computes the exact list of visible automatic dimensions in world (mm) coordinates:
/// - `Hidden`: none.
/// - `Principales`: ONLY the 3 principal box dimensions (ancho, largo y alto: BASE width/height + adjacent panel width) — NO global/overall sheet dimensions.
/// - `Todas`: global/overall cut+fold dimensions (ignoring the wooden dieboard) + BASE + adjacent + all remaining faces.
pub fn collect_visible_auto_dims(
    planar: &PlanarGraph,
    dims_mode: DimsMode,
    ext_mm: f64,
) -> Vec<VisibleAutoDim> {
    let mut out = Vec::new();
    if dims_mode == DimsMode::Hidden {
        return out;
    }

    // 1. Overall cut+fold dimensions (ONLY in `Todas`, never in `Principales`).
    //    `planar.bbox` already ignores wooden dieboard segments.
    if dims_mode == DimsMode::Todas {
        if let Some((bmin, bmax)) = planar.bbox {
            let total_w = bmax.x - bmin.x;
            let total_h = bmax.y - bmin.y;
            if total_w > 1.0 {
                let y_dim = bmin.y - ext_mm;
                out.push(VisibleAutoDim {
                    p1: Vec2::new(bmin.x, y_dim),
                    p2: Vec2::new(bmax.x, y_dim),
                    ext1: Some(Vec2::new(bmin.x, bmin.y)),
                    ext2: Some(Vec2::new(bmax.x, bmin.y)),
                    label: format!("{total_w:.1} mm"),
                    is_vertical: false,
                    is_overall: true,
                    dim_axis: None,
                });
            }
            if total_h > 1.0 {
                let x_dim = bmax.x + ext_mm;
                out.push(VisibleAutoDim {
                    p1: Vec2::new(x_dim, bmin.y),
                    p2: Vec2::new(x_dim, bmax.y),
                    ext1: Some(Vec2::new(bmax.x, bmin.y)),
                    ext2: Some(Vec2::new(bmax.x, bmax.y)),
                    label: format!("{total_h:.1} mm"),
                    is_vertical: true,
                    is_overall: true,
                    dim_axis: None,
                });
            }
        }
    }

    // 2. Internal AREA dimensions (Principales = BASE width + BASE height + adjacent panel width)
    if !planar.faces.is_empty() {
        let base_face = planar
            .faces
            .iter()
            .find(|f| Some(f.id) == planar.base_face_id)
            .or_else(|| {
                planar.faces.iter().max_by(|a, b| {
                    a.area_mm2
                        .partial_cmp(&b.area_mm2)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            });

        let mut base_id_drawn: Option<usize> = None;
        let mut adj_id_drawn: Option<usize> = None;

        if let Some(base) = base_face {
            base_id_drawn = Some(base.id);
            let analysis = crate::parametric::analyze_dieline(planar);
            if let Some((bf_min, bf_max)) = face_poly_bounds(&base.polygon) {
                let bw = bf_max.x - bf_min.x;
                let bh = bf_max.y - bf_min.y;
                if bw > 2.0 {
                    let y_h = bf_min.y + bh * 0.26;
                    out.push(VisibleAutoDim {
                        p1: Vec2::new(bf_min.x, y_h),
                        p2: Vec2::new(bf_max.x, y_h),
                        ext1: None,
                        ext2: None,
                        label: format!("{bw:.1} mm"),
                        is_vertical: false,
                        is_overall: false,
                        dim_axis: Some(analysis.dir_to_dim[0]),
                    });
                }
                if bh > 2.0 {
                    let x_v = bf_min.x + bw * 0.22;
                    out.push(VisibleAutoDim {
                        p1: Vec2::new(x_v, bf_min.y),
                        p2: Vec2::new(x_v, bf_max.y),
                        ext1: None,
                        ext2: None,
                        label: format!("{bh:.1} mm"),
                        is_vertical: true,
                        is_overall: false,
                        dim_axis: Some(analysis.dir_to_dim[1]),
                    });
                }

                // 3rd principal dimension: ALWAYS use the exact face selected by
                // `parametric::analyze_dieline` (Single Source of Truth) so the auto-cota
                // and the top-left `Ancho / Largo / Alto` inputs ALWAYS match to 0.0 mm!
                if let Some(tid) = analysis.third_dim_face_id {
                    if let Some(tf) = planar.faces.iter().find(|f| f.id == tid) {
                        if let Some((amin, amax)) = face_poly_bounds(&tf.polygon) {
                            adj_id_drawn = Some(tid);
                            if analysis.third_dim_is_vertical {
                                let ah = amax.y - amin.y;
                                if ah > 2.0 {
                                    let x_v = amin.x + (amax.x - amin.x) * 0.22;
                                    out.push(VisibleAutoDim {
                                        p1: Vec2::new(x_v, amin.y),
                                        p2: Vec2::new(x_v, amax.y),
                                        ext1: None,
                                        ext2: None,
                                        label: format!("{ah:.1} mm"),
                                        is_vertical: true,
                                        is_overall: false,
                                        dim_axis: Some(analysis.dir_to_dim[2]),
                                    });
                                }
                            } else {
                                let aw = amax.x - amin.x;
                                if aw > 2.0 {
                                    let y_h = bf_min.y + bh * 0.26;
                                    out.push(VisibleAutoDim {
                                        p1: Vec2::new(amin.x, y_h),
                                        p2: Vec2::new(amax.x, y_h),
                                        ext1: None,
                                        ext2: None,
                                        label: format!("{aw:.1} mm"),
                                        is_vertical: false,
                                        is_overall: false,
                                        dim_axis: Some(analysis.dir_to_dim[2]),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // In `Todas` mode, also include internal width/height for all remaining faces
        if dims_mode == DimsMode::Todas {
            for f in &planar.faces {
                if Some(f.id) == base_id_drawn {
                    continue;
                }
                let Some((fmin, fmax)) = face_poly_bounds(&f.polygon) else {
                    continue;
                };
                let fw = fmax.x - fmin.x;
                let fh = fmax.y - fmin.y;
                if fw > 2.0 && Some(f.id) != adj_id_drawn {
                    let y_h = fmin.y + fh * 0.26;
                    out.push(VisibleAutoDim {
                        p1: Vec2::new(fmin.x, y_h),
                        p2: Vec2::new(fmax.x, y_h),
                        ext1: None,
                        ext2: None,
                        label: format!("{fw:.1} mm"),
                        is_vertical: false,
                        is_overall: false,
                        dim_axis: None,
                    });
                }
                if fh > 2.0 {
                    let x_v = fmin.x + fw * 0.22;
                    out.push(VisibleAutoDim {
                        p1: Vec2::new(x_v, fmin.y),
                        p2: Vec2::new(x_v, fmax.y),
                        ext1: None,
                        ext2: None,
                        label: format!("{fh:.1} mm"),
                        is_vertical: true,
                        is_overall: false,
                        dim_axis: None,
                    });
                }
            }
        }
    }

    out
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PaintItemKind {
    Stroke {
        pts: Vec<Vec2>,
        radius_mm: f64,
        erase: bool,
    },
    Oval {
        p1: Vec2,
        p2: Vec2,
        stroke_mm: f64,
        filled: bool,
    },
    Rect {
        p1: Vec2,
        p2: Vec2,
        stroke_mm: f64,
        filled: bool,
    },
    Arrow {
        p1: Vec2,
        p2: Vec2,
        stroke_mm: f64,
    },
    Text {
        pos: Vec2,
        text: String,
        height_mm: f64,
    },
}

#[derive(Debug,Default,Clone,Copy,PartialEq,serde::Serialize,serde::Deserialize)]
pub struct PaintLayer {
    pub(crate) owner: Option<crate::app::layers::Kind>,
    #[serde(skip)]
    pub hidden: bool,
    #[serde(skip)]
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PaintItem {
    #[serde(default)]
    pub layer: PaintLayer,
    pub kind: PaintItemKind,
    pub rgba: [u8; 4],
    pub rotation_deg: f64,
}

impl PaintItem {
    /// Returns `(center, width_mm, height_mm)` of this item in its unrotated local frame.
    pub fn unrotated_bounds(&self) -> (Vec2, f64, f64) {
        let (min_x, max_x, min_y, max_y) = match &self.kind {
            PaintItemKind::Stroke { pts, radius_mm, .. } => {
                if pts.is_empty() {
                    return (Vec2::ZERO, 10.0, 10.0);
                }
                let mut x0 = f64::INFINITY;
                let mut x1 = f64::NEG_INFINITY;
                let mut y0 = f64::INFINITY;
                let mut y1 = f64::NEG_INFINITY;
                for p in pts {
                    x0 = x0.min(p.x);
                    x1 = x1.max(p.x);
                    y0 = y0.min(p.y);
                    y1 = y1.max(p.y);
                }
                let pad = radius_mm.max(1.5);
                (x0 - pad, x1 + pad, y0 - pad, y1 + pad)
            }
            PaintItemKind::Oval { p1, p2, .. } | PaintItemKind::Rect { p1, p2, .. } => (
                p1.x.min(p2.x),
                p1.x.max(p2.x),
                p1.y.min(p2.y),
                p1.y.max(p2.y),
            ),
            PaintItemKind::Arrow { p1, p2, stroke_mm } => {
                let pad = (stroke_mm * 2.0).max(4.0);
                (
                    p1.x.min(p2.x) - pad,
                    p1.x.max(p2.x) + pad,
                    p1.y.min(p2.y) - pad,
                    p1.y.max(p2.y) + pad,
                )
            }
            PaintItemKind::Text { pos, text, height_mm } => {
                let w = (text.chars().count().max(1) as f64) * height_mm * 0.62;
                let h = height_mm.max(4.0);
                (pos.x, pos.x + w, pos.y - h * 0.55, pos.y + h * 0.55)
            }
        };
        let cx = 0.5 * (min_x + max_x);
        let cy = 0.5 * (min_y + max_y);
        let w = (max_x - min_x).max(6.0);
        let h = (max_y - min_y).max(6.0);
        (Vec2::new(cx, cy), w, h)
    }

    /// Rotates a point from this item's unrotated frame into world space around its center.
    pub fn unrot_to_world(&self, p: Vec2) -> Vec2 {
        if self.rotation_deg.abs() < 1e-6 {
            return p;
        }
        let (c, _, _) = self.unrotated_bounds();
        let d = p - c;
        let (s, cs) = self.rotation_deg.to_radians().sin_cos();
        Vec2::new(c.x + d.x * cs - d.y * s, c.y + d.x * s + d.y * cs)
    }

    /// Transforms a world-space point into this item's unrotated frame.
    pub fn world_to_unrot(&self, p: Vec2) -> Vec2 {
        if self.rotation_deg.abs() < 1e-6 {
            return p;
        }
        let (c, _, _) = self.unrotated_bounds();
        let d = p - c;
        let (s, cs) = (-self.rotation_deg).to_radians().sin_cos();
        Vec2::new(c.x + d.x * cs - d.y * s, c.y + d.x * s + d.y * cs)
    }

    pub fn world_corners(&self) -> [Vec2; 4] {
        let (center, w, h) = self.unrotated_bounds();
        let hw = w * 0.5;
        let hh = h * 0.5;
        let (s, cs) = self.rotation_deg.to_radians().sin_cos();
        let xf = |lx: f64, ly: f64| -> Vec2 {
            Vec2::new(center.x + lx * cs - ly * s, center.y + lx * s + ly * cs)
        };
        [xf(-hw, hh), xf(hw, hh), xf(hw, -hh), xf(-hw, -hh)]
    }

    pub fn world_edge_mids(&self) -> [Vec2; 4] {
        let c = self.world_corners();
        [
            (c[0] + c[1]) * 0.5,
            (c[1] + c[2]) * 0.5,
            (c[2] + c[3]) * 0.5,
            (c[3] + c[0]) * 0.5,
        ]
    }

    pub fn rotate_handle_world(&self, zoom: f64) -> Vec2 {
        let (center, _, h) = self.unrotated_bounds();
        let hh = h * 0.5 + 22.0 / zoom.max(0.05);
        let (s, cs) = self.rotation_deg.to_radians().sin_cos();
        Vec2::new(center.x - hh * s, center.y + hh * cs)
    }

    pub fn world_aabb(&self) -> (Vec2, Vec2) {
        let c = self.world_corners();
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for pt in c {
            min_x = min_x.min(pt.x);
            max_x = max_x.max(pt.x);
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
        }
        (Vec2::new(min_x, min_y), Vec2::new(max_x, max_y))
    }

    pub fn hit_test_world(&self, p_world: Vec2, tol_mm: f64) -> bool {
        let p = self.world_to_unrot(p_world);
        match &self.kind {
            PaintItemKind::Stroke { pts, radius_mm, .. } => {
                let r = radius_mm.max(tol_mm);
                if pts.len() == 1 {
                    return pts[0].dist(p) <= r;
                }
                for w in pts.windows(2) {
                    let ab = w[1] - w[0];
                    let len_sq = ab.x * ab.x + ab.y * ab.y;
                    let t = if len_sq > 1e-6 {
                        (((p.x - w[0].x) * ab.x + (p.y - w[0].y) * ab.y) / len_sq).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let proj = Vec2::new(w[0].x + ab.x * t, w[0].y + ab.y * t);
                    if proj.dist(p) <= r {
                        return true;
                    }
                }
                false
            }
            PaintItemKind::Oval { p1, p2, .. } | PaintItemKind::Rect { p1, p2, .. } => {
                let min_x = p1.x.min(p2.x) - tol_mm;
                let max_x = p1.x.max(p2.x) + tol_mm;
                let min_y = p1.y.min(p2.y) - tol_mm;
                let max_y = p1.y.max(p2.y) + tol_mm;
                p.x >= min_x && p.x <= max_x && p.y >= min_y && p.y <= max_y
            }
            PaintItemKind::Arrow { p1, p2, stroke_mm } => {
                let ab = *p2 - *p1;
                let len_sq = ab.x * ab.x + ab.y * ab.y;
                let t = if len_sq > 1e-6 {
                    (((p.x - p1.x) * ab.x + (p.y - p1.y) * ab.y) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let proj = Vec2::new(p1.x + ab.x * t, p1.y + ab.y * t);
                proj.dist(p) <= stroke_mm.max(tol_mm) + 4.0
            }
            PaintItemKind::Text { pos, text, height_mm } => {
                let w = (text.chars().count().max(1) as f64) * height_mm * 0.62;
                let h = height_mm.max(4.0);
                p.x >= pos.x - tol_mm
                    && p.x <= pos.x + w + tol_mm
                    && p.y >= pos.y - h * 0.6 - tol_mm
                    && p.y <= pos.y + h * 0.6 + tol_mm
            }
        }
    }

    pub fn translate(&mut self, delta: Vec2) {
        match &mut self.kind {
            PaintItemKind::Stroke { pts, .. } => {
                for pt in pts {
                    *pt = *pt + delta;
                }
            }
            PaintItemKind::Oval { p1, p2, .. }
            | PaintItemKind::Rect { p1, p2, .. }
            | PaintItemKind::Arrow { p1, p2, .. } => {
                *p1 = *p1 + delta;
                *p2 = *p2 + delta;
            }
            PaintItemKind::Text { pos, .. } => {
                *pos = *pos + delta;
            }
        }
    }

    /// Returns a copy of `orig` scaled cleanly into `(new_center, new_w, new_h)` in its unrotated frame.
    pub fn scaled_from_orig(orig: &PaintItem, new_center: Vec2, new_w: f64, new_h: f64) -> PaintItem {
        let (orig_c, orig_w, orig_h) = orig.unrotated_bounds();
        let fx = (new_w / orig_w.max(1.0)).clamp(0.05, 50.0);
        let fy = (new_h / orig_h.max(1.0)).clamp(0.05, 50.0);
        let map_pt = |p: Vec2| -> Vec2 {
            Vec2::new(
                new_center.x + (p.x - orig_c.x) * fx,
                new_center.y + (p.y - orig_c.y) * fy,
            )
        };
        let kind = match &orig.kind {
            PaintItemKind::Stroke { pts, radius_mm, erase } => PaintItemKind::Stroke {
                pts: pts.iter().map(|&pt| map_pt(pt)).collect(),
                radius_mm: (*radius_mm * (0.5 * (fx + fy)).sqrt()).clamp(0.4, 80.0),
                erase: *erase,
            },
            PaintItemKind::Oval { p1, p2, stroke_mm, filled } => PaintItemKind::Oval {
                p1: map_pt(*p1),
                p2: map_pt(*p2),
                stroke_mm: *stroke_mm,
                filled: *filled,
            },
            PaintItemKind::Rect { p1, p2, stroke_mm, filled } => PaintItemKind::Rect {
                p1: map_pt(*p1),
                p2: map_pt(*p2),
                stroke_mm: *stroke_mm,
                filled: *filled,
            },
            PaintItemKind::Arrow { p1, p2, stroke_mm } => PaintItemKind::Arrow {
                p1: map_pt(*p1),
                p2: map_pt(*p2),
                stroke_mm: *stroke_mm,
            },
            PaintItemKind::Text { pos, text, height_mm } => PaintItemKind::Text {
                pos: map_pt(*pos),
                text: text.clone(),
                height_mm: (*height_mm * fy).clamp(2.5, 300.0),
            },
        };
        PaintItem {
            layer: orig.layer,
            kind,
            rgba: orig.rgba,
            rotation_deg: orig.rotation_deg,
        }
    }
}

/// Independent movable, scalable, rotatable, flippable photo layer positioned under drawn items
/// and under the dieline vectors.
#[derive(Clone)]
pub struct PhotoLayer {
    pub illustrator: Option<crate::illustrator::Source>,
    pub texture: egui::TextureHandle,
    pub orig_w: usize,
    pub orig_h: usize,
    pub raw_rgba: Arc<[u8]>,
    pub center: Vec2,
    pub width_mm: f64,
    pub height_mm: f64,
    pub rotation_deg: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    pub name: String,
}

impl PhotoLayer {
    pub fn world_corners(&self) -> [Vec2; 4] {
        let hw = self.width_mm * 0.5;
        let hh = self.height_mm * 0.5;
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let xform = |lx: f64, ly: f64| -> Vec2 {
            Vec2::new(
                self.center.x + lx * c - ly * s,
                self.center.y + lx * s + ly * c,
            )
        };
        [
            xform(-hw, hh),
            xform(hw, hh),
            xform(hw, -hh),
            xform(-hw, -hh),
        ]
    }

    pub fn world_edge_mids(&self) -> [Vec2; 4] {
        let c = self.world_corners();
        [
            (c[0] + c[1]) * 0.5,
            (c[1] + c[2]) * 0.5,
            (c[2] + c[3]) * 0.5,
            (c[3] + c[0]) * 0.5,
        ]
    }

    pub fn rotate_handle_world(&self, zoom: f64) -> Vec2 {
        let hh = self.height_mm * 0.5 + 22.0 / zoom.max(0.05);
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        Vec2::new(self.center.x - hh * s, self.center.y + hh * c)
    }

    pub fn world_to_local(&self, p: Vec2) -> Vec2 {
        let d = p - self.center;
        let (s, c) = (-self.rotation_deg).to_radians().sin_cos();
        Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    pub fn contains_world(&self, p: Vec2) -> bool {
        let l = self.world_to_local(p);
        l.x.abs() <= self.width_mm * 0.5 && l.y.abs() <= self.height_mm * 0.5
    }

    /// Samples this photo at world coordinate `p` (returns `None` if outside photo bounds).
    pub fn sample_world(&self, p: Vec2) -> Option<[u8; 4]> {
        if self.orig_w == 0 || self.orig_h == 0 || self.width_mm <= 1e-6 || self.height_mm <= 1e-6 {
            return None;
        }
        let l = self.world_to_local(p);
        let mut u = l.x / self.width_mm + 0.5;
        let mut v = 0.5 - l.y / self.height_mm;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        if self.flip_x {
            u = 1.0 - u;
        }
        if self.flip_y {
            v = 1.0 - v;
        }
        // Smooth bilinear interpolation so rotated/scaled composited textures never suffer
        // stair-stepped nearest-neighbor aliasing.
        let fx = (u * (self.orig_w as f64) - 0.5).clamp(0.0, (self.orig_w - 1) as f64);
        let fy = (v * (self.orig_h as f64) - 0.5).clamp(0.0, (self.orig_h - 1) as f64);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.orig_w - 1);
        let y1 = (y0 + 1).min(self.orig_h - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;
        let i00 = (y0 * self.orig_w + x0) * 4;
        let i10 = (y0 * self.orig_w + x1) * 4;
        let i01 = (y1 * self.orig_w + x0) * 4;
        let i11 = (y1 * self.orig_w + x1) * 4;
        if i11 + 4 <= self.raw_rgba.len() {
            let blend = |c: usize| -> u8 {
                (self.raw_rgba[i00 + c] as f64 * w00
                    + self.raw_rgba[i10 + c] as f64 * w10
                    + self.raw_rgba[i01 + c] as f64 * w01
                    + self.raw_rgba[i11 + c] as f64 * w11)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            Some([blend(0), blend(1), blend(2), blend(3)])
        } else {
            None
        }
    }
}

pub struct ArtworkOverlay {
    pub show_print: bool,
    pub show_notes: bool,
    pub texture: egui::TextureHandle,
    pub tex_w: usize,
    pub tex_h: usize,
    pub pixels: Vec<u8>,
    pub base_pixels: Vec<u8>,
    /// Optional cardboard fill (`Cartón` brown or `Blanco` white) masked strictly to solid `planar.faces` (respecting islands/holes).
    pub board_fill: Option<[u8; 4]>,
    /// Optional independent movable/scalable/rotatable photo layer placed UNDERNEATH all drawn `items`.
    pub photo: Option<PhotoLayer>,
    /// Independent transformable paint items drawn ON TOP of `board_fill` and `photo` (and unbounded across the entire 2D canvas!).
    pub items: Vec<PaintItem>,
    pub center: Vec2,
    pub width_mm: f64,
    pub height_mm: f64,
    pub rotation_deg: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    pub multiply: bool,
    pub opacity: f32,
    pub visible: bool,
    pub name: String,
    pub pixel_rev: u64,
}

impl ArtworkOverlay {
    /// Returns the 4 world-space corners `[TL, TR, BR, BL]` of the rotated artwork rectangle.
    pub fn world_corners(&self) -> [Vec2; 4] {
        let hw = self.width_mm * 0.5;
        let hh = self.height_mm * 0.5;
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let xform = |lx: f64, ly: f64| -> Vec2 {
            Vec2::new(
                self.center.x + lx * c - ly * s,
                self.center.y + lx * s + ly * c,
            )
        };
        [
            xform(-hw, hh),  // TL
            xform(hw, hh),   // TR
            xform(hw, -hh),  // BR
            xform(-hw, -hh), // BL
        ]
    }

    /// Returns the 4 mid-edge handles `[Top, Right, Bottom, Left]` in world space for non-proportional scaling.
    pub fn world_edge_mids(&self) -> [Vec2; 4] {
        let c = self.world_corners();
        [
            (c[0] + c[1]) * 0.5, // Top
            (c[1] + c[2]) * 0.5, // Right
            (c[2] + c[3]) * 0.5, // Bottom
            (c[3] + c[0]) * 0.5, // Left
        ]
    }

    /// World-space position of the top rotation handle above the artwork rectangle.
    pub fn rotate_handle_world(&self, zoom: f64) -> Vec2 {
        let hh = self.height_mm * 0.5 + 22.0 / zoom.max(0.05);
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        Vec2::new(self.center.x - hh * s, self.center.y + hh * c)
    }

    /// Converts a world-space point into local artwork coordinates `(lx, ly)` in mm.
    pub fn world_to_local(&self, p: Vec2) -> Vec2 {
        let d = p - self.center;
        let (s, c) = (-self.rotation_deg).to_radians().sin_cos();
        Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    /// True if world point `p` lies inside the rotated artwork rectangle.
    pub fn contains_world(&self, p: Vec2) -> bool {
        let l = self.world_to_local(p);
        l.x.abs() <= self.width_mm * 0.5 && l.y.abs() <= self.height_mm * 0.5
    }

    /// Maps a world-space point into pixel coordinates `(px, py)` inside `[1..tex_w-1, 1..tex_h-1]`.
    fn world_to_pixel(&self, p: Vec2) -> (f64, f64) {
        let l = self.world_to_local(p);
        let mut u = l.x / self.width_mm.max(1e-6) + 0.5;
        let mut v = 0.5 - l.y / self.height_mm.max(1e-6);
        if self.flip_x {
            u = 1.0 - u;
        }
        if self.flip_y {
            v = 1.0 - v;
        }
        let inner_w = (self.tex_w.saturating_sub(2)).max(1) as f64;
        let inner_h = (self.tex_h.saturating_sub(2)).max(1) as f64;
        (1.0 + u * inner_w, 1.0 + v * inner_h)
    }

    /// Paints a smooth anti-aliased freehand marker capsule between `a_world` and `b_world`
    /// directly into the RGBA texture buffer and uploads to GPU.
    pub fn paint_stroke_world(
        &mut self,
        a_world: Vec2,
        b_world: Vec2,
        rgba: [u8; 4],
        radius_mm: f64,
        erase: bool,
    ) -> bool {
        if self.tex_w < 3 || self.tex_h < 3 {
            return false;
        }
        let (ax, ay) = self.world_to_pixel(a_world);
        let (bx, by) = self.world_to_pixel(b_world);
        let px_per_mm_x = (self.tex_w - 2) as f64 / self.width_mm.max(1.0);
        let px_per_mm_y = (self.tex_h - 2) as f64 / self.height_mm.max(1.0);
        let r_px = (radius_mm * 0.5 * (px_per_mm_x + px_per_mm_y)).clamp(1.2, 80.0);

        let min_x = ((ax.min(bx) - r_px - 1.0).floor() as i32).clamp(1, (self.tex_w - 2) as i32);
        let max_x = ((ax.max(bx) + r_px + 1.0).ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
        let min_y = ((ay.min(by) - r_px - 1.0).floor() as i32).clamp(1, (self.tex_h - 2) as i32);
        let max_y = ((ay.max(by) + r_px + 1.0).ceil() as i32).clamp(1, (self.tex_h - 2) as i32);

        if min_x > max_x || min_y > max_y {
            return false;
        }

        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        let mut modified = false;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let fx = px as f64 + 0.5;
                let fy = py as f64 + 0.5;
                let t = if len_sq > 1e-6 {
                    (((fx - ax) * dx + (fy - ay) * dy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = ax + dx * t;
                let cy = ay + dy * t;
                let dist = ((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy)).sqrt();
                if dist <= r_px + 0.7 {
                    let cov = (r_px + 0.7 - dist).clamp(0.0, 1.0);
                    let off = (py as usize * self.tex_w + px as usize) * 4;
                    if erase {
                        // Restore original base_pixels smoothly
                        for k in 0..4 {
                            let cur = self.pixels[off + k] as f64;
                            let base = self.base_pixels[off + k] as f64;
                            self.pixels[off + k] = (cur + (base - cur) * cov).round().clamp(0.0, 255.0) as u8;
                        }
                    } else {
                        let sa = (rgba[3] as f64 / 255.0) * cov;
                        let da = self.pixels[off + 3] as f64 / 255.0;
                        let out_a = sa + da * (1.0 - sa);
                        if out_a > 1e-6 {
                            for k in 0..3 {
                                let sc = rgba[k] as f64;
                                let dc = self.pixels[off + k] as f64;
                                let oc = (sc * sa + dc * da * (1.0 - sa)) / out_a;
                                self.pixels[off + k] = oc.round().clamp(0.0, 255.0) as u8;
                            }
                            self.pixels[off + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                    modified = true;
                }
            }
        }

        if modified {
            let color_img = egui::ColorImage::from_rgba_unmultiplied([self.tex_w, self.tex_h], &self.pixels);
            self.texture.set(color_img, egui::TextureOptions::LINEAR);
            self.pixel_rev = self.pixel_rev.wrapping_add(1);
        }
        modified
    }

    /// Clears all hand-drawn items and recomposites the base board fill + photo layer.
    pub fn clear_drawing(&mut self, planar: &PlanarGraph) {
        self.items.clear();
        self.recomposite_pixels(planar);
    }

    /// True when the artwork consists solely of an unmodified photo layer (no board fill, no drawn
    /// items), allowing the 3D renderer to sample `photo.raw_rgba` directly at 100% native 2D
    /// resolution with zero downsampling or resampling loss.
    pub fn uses_direct_photo_3d(&self) -> bool {
        self.show_print && self.board_fill.is_none()
            && (!self.show_notes || self.items.is_empty())
            && self.photo.as_ref().is_some_and(|p| {
                p.orig_w > 0
                    && p.orig_h > 0
                    && p.raw_rgba.len() >= p.orig_w * p.orig_h * 4
                    && p.width_mm > 1e-6
                    && p.height_mm > 1e-6
            })
    }

    /// Returns the world-space UV transform used by the 3D mesh for exterior artwork mapping.
    /// In direct-photo mode this uses the photo layer's exact placement so 3D matches 2D 1:1.
    pub fn effective_3d_transform(&self) -> crate::fold_3d::ArtworkTransform {
        if self.uses_direct_photo_3d() {
            if let Some(ref p) = self.photo {
                return crate::fold_3d::ArtworkTransform {
                    center: p.center,
                    width_mm: p.width_mm,
                    height_mm: p.height_mm,
                    rotation_deg: p.rotation_deg,
                    flip_x: p.flip_x,
                    flip_y: p.flip_y,
                };
            }
        }
        crate::fold_3d::ArtworkTransform {
            center: self.center,
            width_mm: self.width_mm,
            height_mm: self.height_mm,
            rotation_deg: self.rotation_deg,
            flip_x: self.flip_x,
            flip_y: self.flip_y,
        }
    }

    /// Returns `(rgba_pixels, width, height)` for 3D rendering: native full-resolution photo pixels
    /// in direct-photo mode, or the high-resolution composite buffer when fill/drawings are present.
    pub fn effective_3d_rgba(&self) -> (&[u8], usize, usize) {
        if self.uses_direct_photo_3d() {
            if let Some(ref p) = self.photo {
                return (&p.raw_rgba, p.orig_w, p.orig_h);
            }
        }
        (&self.pixels, self.tex_w, self.tex_h)
    }

    /// Returns the `egui::TextureId` corresponding to `effective_3d_rgba()`.
    pub fn effective_3d_texture_id(&self) -> egui::TextureId {
        if self.uses_direct_photo_3d() {
            if let Some(ref p) = self.photo {
                return p.texture.id();
            }
        }
        self.texture.id()
    }

    /// Upgrades the composite RGBA canvas resolution to match the underlying photo's pixel density
    /// (up to 4096 px per side, 64 MB max) so composited layers (fill + photo + drawings) stay crisp
    /// in 3D instead of being downscaled to 1024 px.
    fn ensure_composite_resolution(&mut self) {
        let Some(ref photo) = self.photo else {
            return;
        };
        if photo.orig_w == 0
            || photo.orig_h == 0
            || photo.width_mm <= 1e-6
            || photo.height_mm <= 1e-6
            || self.width_mm <= 1e-6
            || self.height_mm <= 1e-6
        {
            return;
        }
        let px_per_mm_x = photo.orig_w as f64 / photo.width_mm;
        let px_per_mm_y = photo.orig_h as f64 / photo.height_mm;
        let mut inner_w = (self.width_mm * px_per_mm_x).round().max(256.0);
        let mut inner_h = (self.height_mm * px_per_mm_y).round().max(256.0);
        let max_side = 4094.0_f64;
        let long_side = inner_w.max(inner_h);
        if long_side > max_side {
            let s = max_side / long_side;
            inner_w = (inner_w * s).round().max(256.0);
            inner_h = (inner_h * s).round().max(256.0);
        }
        // Keep RGBA buffer within 64 MB (16M pixels) for snappy interactive editing & undo
        const MAX_PIXELS: f64 = 16_000_000.0;
        let area = inner_w * inner_h;
        if area > MAX_PIXELS {
            let s = (MAX_PIXELS / area).sqrt();
            inner_w = (inner_w * s).round().max(256.0);
            inner_h = (inner_h * s).round().max(256.0);
        }
        let target_w = inner_w as usize + 2;
        let target_h = inner_h as usize + 2;
        if target_w > self.tex_w || target_h > self.tex_h {
            self.tex_w = target_w.max(self.tex_w);
            self.tex_h = target_h.max(self.tex_h);
            let bytes = self.tex_w * self.tex_h * 4;
            self.pixels.resize(bytes, 0);
            self.base_pixels.resize(bytes, 0);
        }
    }

    /// Uploads current `self.pixels` to the egui texture handle (safe on 2048px-limited backends;
    /// `PhotoRenderer3D` and GLB export always read full-resolution `self.pixels` / `photo.raw_rgba`).
    pub fn upload_pixels(&mut self) {
        if self.tex_w <= 2048 && self.tex_h <= 2048 {
            let color_img = egui::ColorImage::from_rgba_unmultiplied([self.tex_w, self.tex_h], &self.pixels);
            self.texture.set(color_img, egui::TextureOptions::LINEAR);
        } else if let Some(img) = image::RgbaImage::from_raw(
            self.tex_w as u32,
            self.tex_h as u32,
            self.pixels.clone(),
        ) {
            let resized = image::DynamicImage::ImageRgba8(img)
                .resize(2048, 2048, image::imageops::FilterType::Triangle)
                .into_rgba8();
            let (rw, rh) = (resized.width() as usize, resized.height() as usize);
            let color_img = egui::ColorImage::from_rgba_unmultiplied([rw, rh], resized.as_raw());
            self.texture.set(color_img, egui::TextureOptions::LINEAR);
        }
        self.pixel_rev = self.pixel_rev.wrapping_add(1);
    }

    /// Re-composites all layers in order:
    /// 1) `board_fill` (Cartón / Blanco) masked strictly to solid `planar.faces` (respecting holes/islands!)
    /// 2) `photo_layer` (loaded image placed UNDERNEATH all drawn items)
    /// 3) `items` (independent movable strokes, ovals, rects, arrows, texts)
    pub fn recomposite_pixels(&mut self, planar: &PlanarGraph) {
        if self.uses_direct_photo_3d() {
            // Live 3D samples `photo.raw_rgba` directly at 100% native resolution; skip CPU
            // resampling until a board fill or drawn paint item actually requires compositing.
            self.pixel_rev = self.pixel_rev.wrapping_add(1);
            return;
        }
        self.ensure_composite_resolution();
        if self.tex_w < 3 || self.tex_h < 3 {
            return;
        }
        self.pixels.fill(0);

        // Layer 1: Island-aware cardboard / white fill strictly inside planar.faces
        // Note: inner holes/cutouts in a dieline are excluded from `planar.faces` (or if a smaller
        // closed cutout face sits completely inside a larger face, we use even-odd / non-hole check:
        // a pixel is solid if it lies inside an ODD number of planar faces? Wait: in planar subdivision,
        // adjacent faces are disjoint, and a cutout hole inside a face IS a separate face ONLY if closed
        // by Cut edges with 0 fold hinges and completely enclosed inside a parent face!).
        if let Some(fill_rgba) = self.board_fill.filter(|_| self.show_print) {
            // Rasterize every solid (non-hole) face polygon in pixel space using scanline fill
            for face in &planar.faces {
                if face.is_hole || face.polygon.len() < 3 {
                    continue;
                }
                let poly_px: Vec<(f64, f64)> = face
                    .polygon
                    .iter()
                    .map(|&p| self.world_to_pixel(p))
                    .collect();
                let mut min_y = f64::INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for &(_, y) in &poly_px {
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
                let y0 = (min_y.floor() as i32).clamp(1, (self.tex_h - 2) as i32);
                let y1 = (max_y.ceil() as i32).clamp(1, (self.tex_h - 2) as i32);
                let mut xs: Vec<f64> = Vec::with_capacity(16);
                let m = poly_px.len();
                for py in y0..=y1 {
                    let sy = py as f64 + 0.5;
                    xs.clear();
                    for k in 0..m {
                        let (x1, y1e) = poly_px[k];
                        let (x2, y2e) = poly_px[(k + 1) % m];
                        if (y1e <= sy && y2e > sy) || (y2e <= sy && y1e > sy) {
                            let t = (sy - y1e) / (y2e - y1e);
                            xs.push(x1 + t * (x2 - x1));
                        }
                    }
                    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let mut idx = 0;
                    while idx + 1 < xs.len() {
                        let x_start = (xs[idx].ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
                        let x_end = (xs[idx + 1].floor() as i32).clamp(1, (self.tex_w - 2) as i32);
                        for px in x_start..=x_end {
                            let off = (py as usize * self.tex_w + px as usize) * 4;
                            self.pixels[off..off + 4].copy_from_slice(&fill_rgba);
                        }
                        idx += 2;
                    }
                }
            }
            // Punch out any detected island holes explicitly
            for face in &planar.faces {
                if !face.is_hole || face.polygon.len() < 3 {
                    continue;
                }
                let poly_px: Vec<(f64, f64)> = face
                    .polygon
                    .iter()
                    .map(|&p| self.world_to_pixel(p))
                    .collect();
                let mut min_y = f64::INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for &(_, y) in &poly_px {
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
                let y0 = (min_y.floor() as i32).clamp(1, (self.tex_h - 2) as i32);
                let y1 = (max_y.ceil() as i32).clamp(1, (self.tex_h - 2) as i32);
                let mut xs: Vec<f64> = Vec::with_capacity(16);
                let m = poly_px.len();
                for py in y0..=y1 {
                    let sy = py as f64 + 0.5;
                    xs.clear();
                    for k in 0..m {
                        let (x1, y1e) = poly_px[k];
                        let (x2, y2e) = poly_px[(k + 1) % m];
                        if (y1e <= sy && y2e > sy) || (y2e <= sy && y1e > sy) {
                            let t = (sy - y1e) / (y2e - y1e);
                            xs.push(x1 + t * (x2 - x1));
                        }
                    }
                    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let mut idx = 0;
                    while idx + 1 < xs.len() {
                        let x_start = (xs[idx].ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
                        let x_end = (xs[idx + 1].floor() as i32).clamp(1, (self.tex_w - 2) as i32);
                        for px in x_start..=x_end {
                            let off = (py as usize * self.tex_w + px as usize) * 4;
                            self.pixels[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                        }
                        idx += 2;
                    }
                }
            }
        }

        // Layer 2: Independent movable/scalable/rotatable photo layer (sits UNDERNEATH all drawn items!)
        if let Some(photo) = self.photo.as_ref().filter(|_| self.show_print) {
            let inner_w = (self.tex_w.saturating_sub(2)).max(1) as f64;
            let inner_h = (self.tex_h.saturating_sub(2)).max(1) as f64;
            let (sr, cr) = self.rotation_deg.to_radians().sin_cos();
            for y in 0..(self.tex_h - 2) {
                let mut v = (y as f64 + 0.5) / inner_h;
                if self.flip_y {
                    v = 1.0 - v;
                }
                let ly = (0.5 - v) * self.height_mm;
                for x in 0..(self.tex_w - 2) {
                    let mut u = (x as f64 + 0.5) / inner_w;
                    if self.flip_x {
                        u = 1.0 - u;
                    }
                    let lx = (u - 0.5) * self.width_mm;
                    let w = Vec2::new(
                        self.center.x + lx * cr - ly * sr,
                        self.center.y + lx * sr + ly * cr,
                    );
                    if let Some(rgba) = photo.sample_world(w) {
                        if rgba[3] > 0 {
                            let dst_off = ((y + 1) * self.tex_w + (x + 1)) * 4;
                            let sa = rgba[3] as f64 / 255.0;
                            let da = self.pixels[dst_off + 3] as f64 / 255.0;
                            let out_a = sa + da * (1.0 - sa);
                            if out_a > 1e-6 {
                                for k in 0..3 {
                                    let sc = rgba[k] as f64;
                                    let dc = self.pixels[dst_off + k] as f64;
                                    self.pixels[dst_off + k] = ((sc * sa + dc * da * (1.0 - sa)) / out_a)
                                        .round()
                                        .clamp(0.0, 255.0) as u8;
                                }
                                self.pixels[dst_off + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                }
            }
        }

        // Save composite background into base_pixels
        self.base_pixels = self.pixels.clone();

        // Layer 3: Independent transformable paint items ON TOP (respecting item rotation!)
        let items_clone = if self.show_notes { self.items.iter().filter(|i| !i.layer.hidden).cloned().collect() } else { Vec::new() };
        for item in &items_clone {
            match &item.kind {
                PaintItemKind::Stroke { pts, radius_mm, erase } => {
                    if *erase {
                        continue;
                    }
                    if pts.len() == 1 {
                        let w0 = item.unrot_to_world(pts[0]);
                        self.raster_capsule(w0, w0, item.rgba, *radius_mm, false);
                    } else {
                        for w in pts.windows(2) {
                            let wa = item.unrot_to_world(w[0]);
                            let wb = item.unrot_to_world(w[1]);
                            self.raster_capsule(wa, wb, item.rgba, *radius_mm, false);
                        }
                    }
                }
                PaintItemKind::Oval { p1, p2, stroke_mm, filled } => {
                    if item.rotation_deg.abs() < 1e-3 {
                        self.raster_oval(*p1, *p2, item.rgba, *stroke_mm, *filled);
                    } else {
                        let c = Vec2::new(0.5 * (p1.x + p2.x), 0.5 * (p1.y + p2.y));
                        let rx = 0.5 * (p2.x - p1.x).abs();
                        let ry = 0.5 * (p2.y - p1.y).abs();
                        let segs = 36usize;
                        let mut prev = item.unrot_to_world(Vec2::new(c.x + rx, c.y));
                        for k in 1..=segs {
                            let a = (k as f64) * std::f64::consts::TAU / (segs as f64);
                            let cur = item.unrot_to_world(Vec2::new(c.x + a.cos() * rx, c.y + a.sin() * ry));
                            self.raster_capsule(prev, cur, item.rgba, *stroke_mm * 0.5, false);
                            prev = cur;
                        }
                    }
                }
                PaintItemKind::Rect { p1, p2, stroke_mm, filled } => {
                    if item.rotation_deg.abs() < 1e-3 {
                        self.raster_rect(*p1, *p2, item.rgba, *stroke_mm, *filled);
                    } else {
                        let cs = item.world_corners();
                        for i in 0..4 {
                            self.raster_capsule(cs[i], cs[(i + 1) % 4], item.rgba, *stroke_mm * 0.5, false);
                        }
                    }
                }
                PaintItemKind::Arrow { p1, p2, stroke_mm } => {
                    let wp1 = item.unrot_to_world(*p1);
                    let wp2 = item.unrot_to_world(*p2);
                    self.raster_arrow(wp1, wp2, item.rgba, *stroke_mm);
                }
                PaintItemKind::Text { pos, text, height_mm } => {
                    let wp = item.unrot_to_world(*pos);
                    self.raster_text(wp, text, item.rgba, *height_mm);
                }
            }
        }

        self.upload_pixels();
    }

    /// Hit-tests independent drawn items from top (last) to bottom (first), accounting for item rotation.
    pub fn hit_test_item_world(&self, p: Vec2, tol_mm: f64) -> Option<usize> {
        for (idx, item) in self.items.iter().enumerate().rev() {
            if !item.layer.hidden && !item.layer.locked && item.hit_test_world(p, tol_mm) {
                return Some(idx);
            }
        }
        None
    }

    /// Moves an independent drawn item by `delta` in world millimeters.
    pub fn translate_item(&mut self, idx: usize, delta: Vec2) {
        if let Some(item) = self.items.get_mut(idx) {
            item.translate(delta);
        }
    }

    /// Object & partial-stroke eraser working anywhere on the infinite 2D canvas.
    pub fn erase_at_world(&mut self, p_world: Vec2, radius_mm: f64) -> bool {
        let r = radius_mm.max(2.0);
        let mut modified = false;
        let mut new_items: Vec<PaintItem> = Vec::with_capacity(self.items.len());
        for item in self.items.drain(..) {
            if item.layer.hidden || item.layer.locked {new_items.push(item);continue;}
            match &item.kind {
                PaintItemKind::Stroke { pts, radius_mm: sr, erase } => {
                    let p_loc = item.world_to_unrot(p_world);
                    let hit_r = r + *sr;
                    if !pts.iter().any(|&q| q.dist(p_loc) <= hit_r) {
                        new_items.push(item);
                        continue;
                    }
                    modified = true;
                    // Split stroke into surviving runs outside the eraser radius
                    let mut run: Vec<Vec2> = Vec::new();
                    for &pt in pts {
                        if pt.dist(p_loc) > hit_r {
                            run.push(pt);
                        } else if !run.is_empty() {
                            new_items.push(PaintItem {
                                layer: item.layer,
                                kind: PaintItemKind::Stroke {
                                    pts: std::mem::take(&mut run),
                                    radius_mm: *sr,
                                    erase: *erase,
                                },
                                rgba: item.rgba,
                                rotation_deg: item.rotation_deg,
                            });
                        }
                    }
                    if !run.is_empty() {
                        new_items.push(PaintItem {
                            layer: item.layer,
                            kind: PaintItemKind::Stroke {
                                pts: run,
                                radius_mm: *sr,
                                erase: *erase,
                            },
                            rgba: item.rgba,
                            rotation_deg: item.rotation_deg,
                        });
                    }
                }
                _ => {
                    if item.hit_test_world(p_world, r) {
                        modified = true;
                    } else {
                        new_items.push(item);
                    }
                }
            }
        }
        self.items = new_items;
        modified
    }

    fn raster_capsule(&mut self, a_world: Vec2, b_world: Vec2, rgba: [u8; 4], radius_mm: f64, erase: bool) {
        let (ax, ay) = self.world_to_pixel(a_world);
        let (bx, by) = self.world_to_pixel(b_world);
        let px_per_mm_x = (self.tex_w - 2) as f64 / self.width_mm.max(1.0);
        let px_per_mm_y = (self.tex_h - 2) as f64 / self.height_mm.max(1.0);
        let r_px = (radius_mm * 0.5 * (px_per_mm_x + px_per_mm_y)).clamp(1.2, 80.0);

        let min_x = ((ax.min(bx) - r_px - 1.0).floor() as i32).clamp(1, (self.tex_w - 2) as i32);
        let max_x = ((ax.max(bx) + r_px + 1.0).ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
        let min_y = ((ay.min(by) - r_px - 1.0).floor() as i32).clamp(1, (self.tex_h - 2) as i32);
        let max_y = ((ay.max(by) + r_px + 1.0).ceil() as i32).clamp(1, (self.tex_h - 2) as i32);
        if min_x > max_x || min_y > max_y {
            return;
        }
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let fx = px as f64 + 0.5;
                let fy = py as f64 + 0.5;
                let t = if len_sq > 1e-6 {
                    (((fx - ax) * dx + (fy - ay) * dy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let dist = ((fx - (ax + dx * t)).powi(2) + (fy - (ay + dy * t)).powi(2)).sqrt();
                if dist <= r_px + 0.7 {
                    let cov = (r_px + 0.7 - dist).clamp(0.0, 1.0);
                    if erase {
                        let off = (py as usize * self.tex_w + px as usize) * 4;
                        for k in 0..4 {
                            let cur = self.pixels[off + k] as f64;
                            let base = self.base_pixels[off + k] as f64;
                            self.pixels[off + k] = (cur + (base - cur) * cov).round().clamp(0.0, 255.0) as u8;
                        }
                    } else {
                        self.blend_pixel(px as usize, py as usize, rgba, cov);
                    }
                }
            }
        }
    }

    fn raster_arrow(&mut self, p1_world: Vec2, p2_world: Vec2, rgba: [u8; 4], stroke_mm: f64) {
        self.raster_capsule(p1_world, p2_world, rgba, stroke_mm, false);
        let dir = p2_world - p1_world;
        let len = dir.len();
        if len > 1e-3 {
            let u = Vec2::new(dir.x / len, dir.y / len);
            let perp = Vec2::new(-u.y, u.x);
            let head_len = (stroke_mm * 3.6).clamp(8.0, len * 0.45);
            let head_w = head_len * 0.52;
            let base = Vec2::new(p2_world.x - u.x * head_len, p2_world.y - u.y * head_len);
            let left = Vec2::new(base.x + perp.x * head_w, base.y + perp.y * head_w);
            let right = Vec2::new(base.x - perp.x * head_w, base.y - perp.y * head_w);
            self.raster_capsule(p2_world, left, rgba, stroke_mm, false);
            self.raster_capsule(p2_world, right, rgba, stroke_mm, false);
        }
    }

    fn raster_oval(&mut self, p1_world: Vec2, p2_world: Vec2, rgba: [u8; 4], stroke_mm: f64, filled: bool) {
        let _ = self.paint_oval_world(p1_world, p2_world, rgba, stroke_mm, filled);
    }

    fn raster_rect(&mut self, p1_world: Vec2, p2_world: Vec2, rgba: [u8; 4], stroke_mm: f64, filled: bool) {
        let _ = self.paint_rect_world(p1_world, p2_world, rgba, stroke_mm, filled);
    }

    fn raster_text(&mut self, origin_world: Vec2, text: &str, rgba: [u8; 4], height_mm: f64) {
        let _ = self.paint_text_world(origin_world, text, rgba, height_mm);
    }

    fn blend_pixel(&mut self, px: usize, py: usize, rgba: [u8; 4], cov: f64) {
        if px == 0 || py == 0 || px + 1 >= self.tex_w || py + 1 >= self.tex_h || cov <= 0.0 {
            return;
        }
        let off = (py * self.tex_w + px) * 4;
        let sa = (rgba[3] as f64 / 255.0) * cov.clamp(0.0, 1.0);
        let da = self.pixels[off + 3] as f64 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a > 1e-6 {
            for k in 0..3 {
                let sc = rgba[k] as f64;
                let dc = self.pixels[off + k] as f64;
                let oc = (sc * sa + dc * da * (1.0 - sa)) / out_a;
                self.pixels[off + k] = oc.round().clamp(0.0, 255.0) as u8;
            }
            self.pixels[off + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    /// Rasterizes a filled or stroked oval directly onto the texture between two world corners.
    pub fn paint_oval_world(
        &mut self,
        p1_world: Vec2,
        p2_world: Vec2,
        rgba: [u8; 4],
        stroke_mm: f64,
        filled: bool,
    ) -> bool {
        if self.tex_w < 3 || self.tex_h < 3 {
            return false;
        }
        let (ax, ay) = self.world_to_pixel(p1_world);
        let (bx, by) = self.world_to_pixel(p2_world);
        let cx = 0.5 * (ax + bx);
        let cy = 0.5 * (ay + by);
        let rx = (0.5 * (bx - ax).abs()).max(1.5);
        let ry = (0.5 * (by - ay).abs()).max(1.5);
        let px_per_mm = 0.5
            * ((self.tex_w - 2) as f64 / self.width_mm.max(1.0)
                + (self.tex_h - 2) as f64 / self.height_mm.max(1.0));
        let sw = (stroke_mm * px_per_mm).clamp(1.5, 60.0);

        let min_x = ((cx - rx - sw).floor() as i32).clamp(1, (self.tex_w - 2) as i32);
        let max_x = ((cx + rx + sw).ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
        let min_y = ((cy - ry - sw).floor() as i32).clamp(1, (self.tex_h - 2) as i32);
        let max_y = ((cy + ry + sw).ceil() as i32).clamp(1, (self.tex_h - 2) as i32);
        if min_x > max_x || min_y > max_y {
            return false;
        }

        let irx = (rx - sw).max(0.0);
        let iry = (ry - sw).max(0.0);
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let dx = px as f64 + 0.5 - cx;
                let dy = py as f64 + 0.5 - cy;
                let d_out = ((dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)).sqrt();
                if d_out <= 1.0 {
                    if filled {
                        self.blend_pixel(px as usize, py as usize, rgba, 1.0);
                    } else if irx > 0.5 && iry > 0.5 {
                        let d_in = ((dx / irx) * (dx / irx) + (dy / iry) * (dy / iry)).sqrt();
                        if d_in >= 1.0 {
                            self.blend_pixel(px as usize, py as usize, rgba, 1.0);
                        }
                    } else {
                        self.blend_pixel(px as usize, py as usize, rgba, 1.0);
                    }
                }
            }
        }
        self.upload_pixels();
        true
    }

    /// Rasterizes a filled or stroked rectangle directly onto the texture between two world corners.
    pub fn paint_rect_world(
        &mut self,
        p1_world: Vec2,
        p2_world: Vec2,
        rgba: [u8; 4],
        stroke_mm: f64,
        filled: bool,
    ) -> bool {
        if self.tex_w < 3 || self.tex_h < 3 {
            return false;
        }
        let (ax, ay) = self.world_to_pixel(p1_world);
        let (bx, by) = self.world_to_pixel(p2_world);
        let x0 = (ax.min(bx).floor() as i32).clamp(1, (self.tex_w - 2) as i32);
        let x1 = (ax.max(bx).ceil() as i32).clamp(1, (self.tex_w - 2) as i32);
        let y0 = (ay.min(by).floor() as i32).clamp(1, (self.tex_h - 2) as i32);
        let y1 = (ay.max(by).ceil() as i32).clamp(1, (self.tex_h - 2) as i32);
        if x0 > x1 || y0 > y1 {
            return false;
        }
        let px_per_mm = 0.5
            * ((self.tex_w - 2) as f64 / self.width_mm.max(1.0)
                + (self.tex_h - 2) as f64 / self.height_mm.max(1.0));
        let sw = (stroke_mm * px_per_mm).round().clamp(1.0, 60.0) as i32;

        for py in y0..=y1 {
            for px in x0..=x1 {
                let on_edge = px < x0 + sw || px > x1 - sw || py < y0 + sw || py > y1 - sw;
                if filled || on_edge {
                    self.blend_pixel(px as usize, py as usize, rgba, 1.0);
                }
            }
        }
        self.upload_pixels();
        true
    }

    /// Rasterizes crisp bitmap text directly onto the texture at `origin_world` (no vectors created!).
    pub fn paint_text_world(
        &mut self,
        origin_world: Vec2,
        text: &str,
        rgba: [u8; 4],
        height_mm: f64,
    ) -> bool {
        if self.tex_w < 3 || self.tex_h < 3 || text.trim().is_empty() {
            return false;
        }
        let (ox, oy) = self.world_to_pixel(origin_world);
        let px_per_mm = 0.5
            * ((self.tex_w - 2) as f64 / self.width_mm.max(1.0)
                + (self.tex_h - 2) as f64 / self.height_mm.max(1.0));
        let scale = ((height_mm * px_per_mm) / 7.0).round().clamp(2.0, 48.0) as i32;
        let mut cursor_x = ox.round() as i32;
        let base_y = (oy.round() as i32) - (7 * scale) / 2;

        for ch in text.chars() {
            let glyph = bitmap_glyph_5x7(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = cursor_x + col * scale + sx;
                                let py = base_y + (row as i32) * scale + sy;
                                if px >= 1 && py >= 1 && (px as usize) + 1 < self.tex_w && (py as usize) + 1 < self.tex_h {
                                    self.blend_pixel(px as usize, py as usize, rgba, 1.0);
                                }
                            }
                        }
                    }
                }
            }
            cursor_x += 6 * scale;
        }
        self.upload_pixels();
        true
    }
}

/// Compact 5x7 uppercase/numeric bitmap font for rasterizing text onto textures.
fn bitmap_glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' | 'Á' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' | 'É' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' | 'Í' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' | 'Ñ' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'Ó' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' | 'Ú' | 'Ü' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '/' => [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b00000],
        ' ' => [0; 7],
        _ => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
    }
}

fn triangulate_2d_earclip(poly: &[Vec2]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let cross = |a: Vec2, b: Vec2, c: Vec2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let area2: f64 = (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum();
    let mut idx: Vec<usize> = if area2 >= 0.0 {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    let mut guard = n * n + 4;
    let mut i = 0usize;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let len = idx.len();
        let prev = idx[(i + len - 1) % len];
        let curr = idx[i % len];
        let next = idx[(i + 1) % len];
        let (a, b, c) = (poly[prev], poly[curr], poly[next]);
        if cross(a, b, c) > 1e-6 {
            let mut inside = false;
            for &k in &idx {
                if k == prev || k == curr || k == next {
                    continue;
                }
                let p = poly[k];
                let c1 = cross(a, b, p);
                let c2 = cross(b, c, p);
                let c3 = cross(c, a, p);
                if !((c1 < 0.0 || c2 < 0.0 || c3 < 0.0) && (c1 > 0.0 || c2 > 0.0 || c3 > 0.0)) {
                    inside = true;
                    break;
                }
            }
            if !inside {
                out.push([prev, curr, next]);
                idx.remove(i % len);
                continue;
            }
        }
        i = (i + 1) % idx.len();
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

// Clip in photo coordinates so a small or rotated image never smears its edge
// pixels across the rest of the board. Reuse scratch space across triangles.
fn clip_photo_polygon(poly: &mut Vec<Vec2>, scratch: &mut Vec<Vec2>) {
    for distance in [(|p: Vec2| p.x) as fn(Vec2) -> f64, |p: Vec2| 1.0 - p.x, |p: Vec2| p.y, |p: Vec2| 1.0 - p.y] {
        let Some(mut prev) = poly.last().copied() else { return };
        scratch.clear();
        let mut a = distance(prev);
        for &pt in poly.iter() {
            let b = distance(pt);
            if (a < 0.0) != (b < 0.0) {
                scratch.push(prev + (pt - prev) * (a / (a - b)));
            }
            if b >= 0.0 {
                scratch.push(pt);
            }
            prev = pt;
            a = b;
        }
        std::mem::swap(poly, scratch);
    }
}

fn append_print_mesh(
    mesh: &mut egui::Mesh,
    planar: &PlanarGraph,
    corners: [Vec2; 4],
    flip_x: bool,
    flip_y: bool,
    color: Color32,
    screen: impl Fn(Vec2) -> Pos2,
) {
    let origin = corners[0];
    let x = corners[1] - origin;
    let y = corners[3] - origin;
    if x.len_sq() < 1e-12 || y.len_sq() < 1e-12 {
        return;
    }
    let u = x * x.len_sq().recip();
    let v = y * y.len_sq().recip();
    let mut emit = |polygon: &[Vec2]| {
        let base = mesh.vertices.len() as u32;
        for &pt in polygon {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: screen(origin + x * pt.x + y * pt.y),
                uv: Pos2::new(
                    (if flip_x { 1.0 - pt.x } else { pt.x }) as f32,
                    (if flip_y { 1.0 - pt.y } else { pt.y }) as f32,
                ),
                color,
            });
        }
        for i in 2..polygon.len() as u32 {
            mesh.add_triangle(base, base + i - 1, base + i);
        }
    };
    // A standalone image can still be placed before drawing a closed die.
    if planar.faces.is_empty() {
        emit(&[Vec2::ZERO, Vec2::new(1., 0.), Vec2::new(1., 1.), Vec2::new(0., 1.)]);
        return;
    }
    let mut poly = Vec::new();
    let mut scratch = Vec::new();
    for tri in planar.print_triangles() {
        let uv = tri.map(|pt| Vec2::new((pt - origin).dot(u), (pt - origin).dot(v)));
        if uv.iter().all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)) {
            emit(&uv);
        } else {
            poly.clear();
            poly.extend_from_slice(&uv);
            clip_photo_polygon(&mut poly, &mut scratch);
            if poly.len() >= 3 {
                emit(&poly);
            }
        }
    }
}

#[test]
fn print_mask_clips_bleed_windows_and_rotated_photos() {
    let mut doc = Document::default();
    let mut graph = PlanarGraph::default();
    let square = |r: f64| [
        Vec2::new(-r, r), Vec2::new(r, r), Vec2::new(r, -r), Vec2::new(-r, -r),
    ];
    let area = |graph: &PlanarGraph, corners| {
        let mut mesh = egui::Mesh::default();
        append_print_mesh(&mut mesh, graph, corners, true, false, Color32::WHITE,
            |pt| Pos2::new(pt.x as f32, pt.y as f32));
        for vert in &mesh.vertices {
            assert!(Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)).contains(vert.uv));
            let expected = corners[0] + (corners[1] - corners[0]) * (1. - vert.uv.x as f64)
                + (corners[3] - corners[0]) * vert.uv.y as f64;
            assert!((expected - Vec2::new(vert.pos.x as f64, vert.pos.y as f64)).len() < 1e-5);
        }
        mesh.indices.chunks_exact(3).map(|ids| {
            let pt = |i: usize| mesh.vertices[ids[i] as usize].pos;
            let a = pt(1) - pt(0);
            let b = pt(2) - pt(0);
            (a.x * b.y - a.y * b.x).abs() * 0.5
        }).sum::<f32>()
    };
    assert_eq!(area(&graph, square(10.)), 400.);
    for (r, expected) in [(5., 100.), (1., 96.)] {
        let pts = square(r);
        for i in 0..4 {
            doc.add_segment(pts[i], pts[(i + 1) % 4], StrokeKind::Cut, None, None);
        }
        graph.ensure_updated(&doc, None);
        assert_eq!(area(&graph, square(10.)), expected);
    }
    let diamond = [Vec2::new(-4., 0.), Vec2::new(0., 4.), Vec2::new(4., 0.), Vec2::new(0., -4.)];
    assert!((area(&graph, diamond) - 28.).abs() < 0.001);
    assert_eq!(area(&graph, square(2.).map(|p| p + Vec2::new(20., 0.))), 0.);
}

/// Renders all artwork layers UNDERNEATH the CAD dieline vectors & labels so the dieline
/// is ALWAYS crisp and visible on top (Foto 3):
/// 1) Island-aware `board_fill` (`Cartón` / `Blanco`) strictly inside solid `planar.faces`
/// 2) Independent movable/scalable/rotatable `photo` layer
/// 3) Unbounded world-space `items` (strokes, ovals, rects, arrows, texts) anywhere on the canvas!
pub fn draw_artwork_underlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    art: &ArtworkOverlay,
) {
    if !art.visible {
        return;
    }
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    // Layer 1: Crisp island-aware cardboard / white fill inside solid planar.faces (respecting holes!)
    if let Some(fill_rgba) = art.board_fill.filter(|_| art.show_print) {
        let fill_col = Color32::from_rgba_unmultiplied(fill_rgba[0], fill_rgba[1], fill_rgba[2], fill_rgba[3]);
        let mut fill_mesh = egui::Mesh::default();
        for tri in planar.print_triangles() {
            let base = fill_mesh.vertices.len() as u32;
            for &pt in tri {
                fill_mesh.colored_vertex(cam.world_to_screen(canvas_rect, pt), fill_col);
            }
            fill_mesh.add_triangle(base, base + 1, base + 2);
        }
        if !fill_mesh.indices.is_empty() {
            p.add(egui::Shape::mesh(fill_mesh));
        }
    }

    // Layer 2: Independent movable/scalable/rotatable photo layer
    if let Some(photo) = art.photo.as_ref().filter(|_| art.show_print) {
        let alpha = (art.opacity.clamp(0.15, 1.0) * 255.0) as u8;
        let tint = if art.multiply {
            Color32::from_rgba_unmultiplied(212, 178, 134, alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
        };
        let mut mesh = egui::Mesh::with_texture(photo.texture.id());
        append_print_mesh(&mut mesh, planar, photo.world_corners(), photo.flip_x, photo.flip_y,
            tint, |pt| cam.world_to_screen(canvas_rect, pt));
        if !mesh.indices.is_empty() {
            p.add(egui::Shape::mesh(mesh));
        }
    }

    // Layer 3: Unbounded world-space paint items (can extend anywhere outside the dieline!)
    if !art.show_notes { return; }
    for item in &art.items {
        if item.layer.hidden {continue;}
        let col = Color32::from_rgba_unmultiplied(item.rgba[0], item.rgba[1], item.rgba[2], item.rgba[3]);
        match &item.kind {
            PaintItemKind::Stroke { pts, radius_mm, erase } => {
                if *erase || pts.is_empty() {
                    continue;
                }
                let width_px = ((*radius_mm * 2.0 * cam.zoom) as f32).clamp(1.5, 120.0);
                if pts.len() == 1 {
                    let s = cam.world_to_screen(canvas_rect, item.unrot_to_world(pts[0]));
                    p.circle_filled(s, width_px * 0.5, col);
                } else {
                    let spts: Vec<Pos2> = pts
                        .iter()
                        .map(|&pt| cam.world_to_screen(canvas_rect, item.unrot_to_world(pt)))
                        .collect();
                    p.add(egui::Shape::line(spts, Stroke::new(width_px, col)));
                }
            }
            PaintItemKind::Oval { p1, p2, stroke_mm, filled } => {
                let c = Vec2::new(0.5 * (p1.x + p2.x), 0.5 * (p1.y + p2.y));
                let rx = 0.5 * (p2.x - p1.x).abs();
                let ry = 0.5 * (p2.y - p1.y).abs();
                let spts: Vec<Pos2> = (0..48)
                    .map(|k| {
                        let a = (k as f64) * std::f64::consts::TAU / 48.0;
                        let w = item.unrot_to_world(Vec2::new(c.x + a.cos() * rx, c.y + a.sin() * ry));
                        cam.world_to_screen(canvas_rect, w)
                    })
                    .collect();
                let sw = ((*stroke_mm * cam.zoom) as f32).clamp(1.2, 80.0);
                if *filled {
                    p.add(egui::Shape::convex_polygon(spts, col, Stroke::NONE));
                } else {
                    p.add(egui::Shape::closed_line(spts, Stroke::new(sw, col)));
                }
            }
            PaintItemKind::Rect { p1, p2, stroke_mm, filled } => {
                let x0 = p1.x.min(p2.x);
                let x1 = p1.x.max(p2.x);
                let y0 = p1.y.min(p2.y);
                let y1 = p1.y.max(p2.y);
                let spts = vec![
                    cam.world_to_screen(canvas_rect, item.unrot_to_world(Vec2::new(x0, y1))),
                    cam.world_to_screen(canvas_rect, item.unrot_to_world(Vec2::new(x1, y1))),
                    cam.world_to_screen(canvas_rect, item.unrot_to_world(Vec2::new(x1, y0))),
                    cam.world_to_screen(canvas_rect, item.unrot_to_world(Vec2::new(x0, y0))),
                ];
                let sw = ((*stroke_mm * cam.zoom) as f32).clamp(1.2, 80.0);
                if *filled {
                    p.add(egui::Shape::convex_polygon(spts, col, Stroke::NONE));
                } else {
                    p.add(egui::Shape::closed_line(spts, Stroke::new(sw, col)));
                }
            }
            PaintItemKind::Arrow { p1, p2, stroke_mm } => {
                let wp1 = item.unrot_to_world(*p1);
                let wp2 = item.unrot_to_world(*p2);
                let s1 = cam.world_to_screen(canvas_rect, wp1);
                let s2 = cam.world_to_screen(canvas_rect, wp2);
                let sw = ((*stroke_mm * cam.zoom) as f32).clamp(1.5, 80.0);
                p.line_segment([s1, s2], Stroke::new(sw, col));
                let dir = wp2 - wp1;
                let len = dir.len();
                if len > 1e-3 {
                    let u = Vec2::new(dir.x / len, dir.y / len);
                    let perp = Vec2::new(-u.y, u.x);
                    let head_len = (stroke_mm * 3.6).clamp(8.0, len * 0.45);
                    let head_w = head_len * 0.52;
                    let base = Vec2::new(wp2.x - u.x * head_len, wp2.y - u.y * head_len);
                    let left = cam.world_to_screen(canvas_rect, Vec2::new(base.x + perp.x * head_w, base.y + perp.y * head_w));
                    let right = cam.world_to_screen(canvas_rect, Vec2::new(base.x - perp.x * head_w, base.y - perp.y * head_w));
                    p.line_segment([s2, left], Stroke::new(sw, col));
                    p.line_segment([s2, right], Stroke::new(sw, col));
                }
            }
            PaintItemKind::Text { pos, text, height_mm } => {
                if !text.trim().is_empty() {
                    let font_px = ((*height_mm * cam.zoom) as f32).clamp(6.0, 260.0);
                    let (center, w, _) = item.unrotated_bounds();
                    let anchor_w = item.unrot_to_world(Vec2::new(pos.x, pos.y));
                    let s = cam.world_to_screen(canvas_rect, anchor_w);
                    let galley = p.layout_no_wrap(text.clone(), FontId::proportional(font_px), col);
                    if item.rotation_deg.abs() < 0.25 {
                        let _ = (center, w);
                        let top_left = Pos2::new(s.x, s.y - galley.size().y * 0.5);
                        p.galley(top_left, galley, col);
                    } else {
                        let angle_rad = (-item.rotation_deg).to_radians() as f32;
                        let half_h = galley.size().y * 0.5;
                        let top_left = Pos2::new(
                            s.x + half_h * angle_rad.sin(),
                            s.y - half_h * angle_rad.cos(),
                        );
                        let mut ts = egui::epaint::TextShape::new(top_left, galley, col);
                        ts.angle = angle_rad;
                        p.add(egui::Shape::Text(ts));
                    }
                }
            }
        }
    }
}

/// Draws interactive 2D transform handles (border, 4 corner + 4 side scale squares, top rotation knob)
/// for any selected `PhotoLayer` or `PaintItem`.
pub fn draw_box_handles(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    corners: [Vec2; 4],
    mids: [Vec2; 4],
    rot_world: Vec2,
    accent: Color32,
) {
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);
    let sc: [Pos2; 4] = [
        cam.world_to_screen(canvas_rect, corners[0]),
        cam.world_to_screen(canvas_rect, corners[1]),
        cam.world_to_screen(canvas_rect, corners[2]),
        cam.world_to_screen(canvas_rect, corners[3]),
    ];
    let sm: [Pos2; 4] = [
        cam.world_to_screen(canvas_rect, mids[0]),
        cam.world_to_screen(canvas_rect, mids[1]),
        cam.world_to_screen(canvas_rect, mids[2]),
        cam.world_to_screen(canvas_rect, mids[3]),
    ];
    let stroke = Stroke::new(1.5_f32, accent);
    for i in 0..4 {
        p.line_segment([sc[i], sc[(i + 1) % 4]], stroke);
    }
    for &pt in &sc {
        let r = Rect::from_center_size(pt, EguiVec2::splat(9.0));
        p.rect_filled(r, 1.5, Color32::WHITE);
        p.rect_stroke(r, 1.5, Stroke::new(1.5_f32, accent), egui::StrokeKind::Inside);
    }
    for &pt in &sm {
        let r = Rect::from_center_size(pt, EguiVec2::splat(7.5));
        p.rect_filled(r, 1.5, Color32::from_rgb(0xe9, 0xd5, 0xff));
        p.rect_stroke(r, 1.5, Stroke::new(1.3_f32, accent), egui::StrokeKind::Inside);
    }
    let rot_s = cam.world_to_screen(canvas_rect, rot_world);
    p.line_segment([sm[0], rot_s], Stroke::new(1.4_f32, accent));
    p.circle_filled(rot_s, 6.0, accent);
    p.circle_stroke(rot_s, 6.0, Stroke::new(1.3_f32, Color32::WHITE));
}

/// Renders a crisp, auto-fitted 2D vector dieline preview (Cut #005cc5 / Fold #e52222) inside any modal card.
pub fn draw_dieline_preview(painter: &Painter, rect: Rect, segs: &[(Vec2, Vec2, StrokeKind)]) {
    painter.rect_filled(rect, 5.0, Color32::from_rgb(0x07, 0x0a, 0x0f));
    painter.rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0_f32, Color32::from_rgb(0x23, 0x32, 0x4a)),
        egui::StrokeKind::Inside,
    );
    if segs.is_empty() {
        return;
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(a, b, _) in segs {
        min_x = min_x.min(a.x).min(b.x);
        max_x = max_x.max(a.x).max(b.x);
        min_y = min_y.min(a.y).min(b.y);
        max_y = max_y.max(a.y).max(b.y);
    }
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);
    let pad = 8.0_f64;
    let avail_w = ((rect.width() as f64) - 2.0 * pad).max(10.0);
    let avail_h = ((rect.height() as f64) - 2.0 * pad).max(10.0);
    let scale = (avail_w / w).min(avail_h / h);
    let cx = 0.5 * (min_x + max_x);
    let cy = 0.5 * (min_y + max_y);
    let rc = rect.center();

    let to_screen = |pt: Vec2| -> Pos2 {
        Pos2::new(
            rc.x + ((pt.x - cx) * scale) as f32,
            rc.y - ((pt.y - cy) * scale) as f32,
        )
    };

    let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = StrokeKind::Fold.default_rgb();
    let cut_s = Stroke::new(1.25_f32, Color32::from_rgb(cr, cg, cb));
    let fold_s = Stroke::new(1.15_f32, Color32::from_rgb(fr, fg, fb));
    let p = painter.with_clip_rect(rect.shrink(2.0));
    for &(a, b, kind) in segs {
        let s = match kind {
            StrokeKind::Cut => cut_s,
            StrokeKind::Fold => fold_s,
            StrokeKind::Reference => Stroke::new(1.0_f32, Color32::from_rgb(22, 163, 120)),
        };
        p.line_segment([to_screen(a), to_screen(b)], s);
    }
}

pub const RULER_SIZE: f32 = 22.0;

#[derive(Default)]
pub struct RulerCache {
    rect_key: [u32; 4],
    cam_key: [u64; 3],
    light_key: bool,
    top_ticks: Vec<([Pos2; 2], Stroke)>,
    top_labels: Vec<(Pos2, Arc<Galley>)>,
    left_ticks: Vec<([Pos2; 2], Stroke)>,
    left_labels: Vec<(Pos2, Arc<Galley>)>,
    corner_label: Option<Arc<Galley>>,
}

impl RulerCache {
    fn key_matches(&self, canvas_rect: Rect, cam: &Camera2D, light_canvas: bool) -> bool {
        let rk = [
            canvas_rect.min.x.to_bits(),
            canvas_rect.min.y.to_bits(),
            canvas_rect.max.x.to_bits(),
            canvas_rect.max.y.to_bits(),
        ];
        let ck = [
            cam.center.x.to_bits(),
            cam.center.y.to_bits(),
            cam.zoom.to_bits(),
        ];
        self.rect_key == rk
            && self.cam_key == ck
            && self.light_key == light_canvas
            && self.corner_label.is_some()
    }

    fn rebuild(&mut self, painter: &Painter, canvas_rect: Rect, cam: &Camera2D, light_canvas: bool) {
        let r = RULER_SIZE;
        let min_x = canvas_rect.min.x;
        let min_y = canvas_rect.min.y;
        let max_x = canvas_rect.max.x;
        let max_y = canvas_rect.max.y;

        self.rect_key = [
            min_x.to_bits(),
            min_y.to_bits(),
            max_x.to_bits(),
            max_y.to_bits(),
        ];
        self.cam_key = [
            cam.center.x.to_bits(),
            cam.center.y.to_bits(),
            cam.zoom.to_bits(),
        ];
        self.light_key = light_canvas;
        self.top_ticks.clear();
        self.top_labels.clear();
        self.left_ticks.clear();
        self.left_labels.clear();

        let (minor_s, mid_s, major_s, text_col, corner_text_col) = if light_canvas {
            (
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 116, 139, 110)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(71, 85, 105, 175)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(30, 41, 59, 220)),
                Color32::from_rgb(0x1e, 0x29, 0x3b),
                Color32::from_rgb(0x47, 0x55, 0x69),
            )
        } else {
            (
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 110)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 185)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(203, 213, 225, 225)),
                Color32::from_rgb(0xcb, 0xd5, 0xe1),
                Color32::from_rgb(0x94, 0xa3, 0xb8),
            )
        };

        let nice = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0];
        let mut major = *nice.last().unwrap();
        for s in nice {
            if s * cam.zoom >= 56.0 {
                major = s;
                break;
            }
        }
        let sub_divs: i64 = if (major / 10.0) * cam.zoom >= 4.5 {
            10
        } else if (major / 5.0) * cam.zoom >= 4.5 {
            5
        } else {
            2
        };
        let sub_step = major / (sub_divs as f64);

        // Top ticks & pre-shaped labels
        let x_min_w = cam.screen_to_world(canvas_rect, Pos2::new(min_x + r, min_y)).x;
        let x_max_w = cam.screen_to_world(canvas_rect, Pos2::new(max_x, min_y)).x;
        let k0 = (x_min_w / sub_step).floor() as i64 - 1;
        let k1 = (x_max_w / sub_step).ceil() as i64 + 1;
        for k in k0..=k1 {
            let wx = (k as f64) * sub_step;
            let sx = cam.world_to_screen(canvas_rect, Vec2::new(wx, 0.0)).x.round() + 0.5;
            if sx < min_x + r - 2.0 || sx > max_x {
                continue;
            }
            let rem = k.rem_euclid(sub_divs);
            if rem == 0 {
                self.top_ticks.push(([Pos2::new(sx, min_y), Pos2::new(sx, min_y + r)], major_s));
                let galley = painter.layout_no_wrap(
                    format!("{}", wx.round() as i64),
                    FontId::proportional(9.5),
                    text_col,
                );
                self.top_labels.push((Pos2::new(sx + 3.0, min_y + 2.0), galley));
            } else if sub_divs % 2 == 0 && rem == sub_divs / 2 {
                self.top_ticks.push(([Pos2::new(sx, min_y + r * 0.52), Pos2::new(sx, min_y + r)], mid_s));
            } else {
                self.top_ticks.push(([Pos2::new(sx, min_y + r * 0.72), Pos2::new(sx, min_y + r)], minor_s));
            }
        }

        // Left ticks & pre-shaped labels
        let y_top_w = cam.screen_to_world(canvas_rect, Pos2::new(min_x, min_y + r)).y;
        let y_bot_w = cam.screen_to_world(canvas_rect, Pos2::new(min_x, max_y)).y;
        let y_min_w = y_top_w.min(y_bot_w);
        let y_max_w = y_top_w.max(y_bot_w);
        let ky0 = (y_min_w / sub_step).floor() as i64 - 1;
        let ky1 = (y_max_w / sub_step).ceil() as i64 + 1;
        for k in ky0..=ky1 {
            let wy = (k as f64) * sub_step;
            let sy = cam.world_to_screen(canvas_rect, Vec2::new(0.0, wy)).y.round() + 0.5;
            if sy < min_y + r - 2.0 || sy > max_y {
                continue;
            }
            let rem = k.rem_euclid(sub_divs);
            if rem == 0 {
                self.left_ticks.push(([Pos2::new(min_x, sy), Pos2::new(min_x + r, sy)], major_s));
                let galley = painter.layout_no_wrap(
                    format!("{}", wy.round() as i64),
                    FontId::proportional(8.5),
                    text_col,
                );
                self.left_labels.push((Pos2::new(min_x + 2.0, sy + 2.0), galley));
            } else if sub_divs % 2 == 0 && rem == sub_divs / 2 {
                self.left_ticks.push(([Pos2::new(min_x + r * 0.52, sy), Pos2::new(min_x + r, sy)], mid_s));
            } else {
                self.left_ticks.push(([Pos2::new(min_x + r * 0.72, sy), Pos2::new(min_x + r, sy)], minor_s));
            }
        }

        self.corner_label = Some(painter.layout_no_wrap(
            "mm".to_string(),
            FontId::proportional(8.5),
            corner_text_col,
        ));
    }
}

pub fn draw_dashed_line(
    painter: &Painter,
    a: Pos2,
    b: Pos2,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let delta = b - a;
    let total = delta.length();
    if total < 0.5 {
        return;
    }
    let dir = delta / total;
    let step = (dash + gap).max(2.0);
    let mut t = 0.0_f32;
    let max_iters = 400;
    let mut count = 0;
    while t < total && count < max_iters {
        let t_end = (t + dash).min(total);
        painter.line_segment([a + dir * t, a + dir * t_end], stroke);
        t += step;
        count += 1;
    }
}

/// Draws a single CAD dimension (green by default) with extension lines, scaled arrowheads,
/// and an optional leader line when the label has been repositioned with `N`.
pub fn draw_dimension_item(
    p: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    p1: Vec2,
    p2: Vec2,
    offset: Vec2,
    text_pos: Option<Vec2>,
    label: &str,
    rgb: [u8; 3],
    dim_scale: f32,
) {
    draw_dimension_item_styled(
        p,
        canvas_rect,
        cam,
        p1,
        p2,
        offset,
        text_pos,
        label,
        rgb,
        dim_scale,
        1.0,
        1.0,
    );
}

pub fn draw_dimension_item_styled(
    p: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    p1: Vec2,
    p2: Vec2,
    offset: Vec2,
    text_pos: Option<Vec2>,
    label: &str,
    rgb: [u8; 3],
    dim_scale: f32,
    arrow_scale: f32,
    ext_scale: f32,
) {
    let d1 = p1.add(offset);
    let d2 = p2.add(offset);
    let sa = cam.world_to_screen(canvas_rect, d1);
    let sb = cam.world_to_screen(canvas_rect, d2);
    let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let ext_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 125);
    let text_col = Color32::from_rgb(
        rgb[0].saturating_add(45),
        rgb[1].saturating_add(30),
        rgb[2].saturating_add(45),
    );
    let stroke_w = (1.3 * dim_scale.sqrt()).clamp(1.0, 3.0);
    let dim_stroke = Stroke::new(stroke_w, col);

    // Extension lines (scaled by ext_scale: 0 = hidden, 1 = exact, >1 = overshoot; also witness ticks if offset == 0)
    if ext_scale > 0.01 {
        let ext_s = Stroke::new(1.0_f32, ext_col);
        if offset.len() > 0.15 {
            let a0 = cam.world_to_screen(canvas_rect, p1);
            let b0 = cam.world_to_screen(canvas_rect, p2);
            let frac = ext_scale.min(1.0);
            let overshoot_px = (ext_scale - 1.0).max(0.0) * 18.0;
            let va = sa - a0;
            let vb = sb - b0;
            let a_start = sa - va * frac;
            let b_start = sb - vb * frac;
            let a_end = if va.length() > 1e-3 {
                sa + va.normalized() * overshoot_px
            } else {
                sa
            };
            let b_end = if vb.length() > 1e-3 {
                sb + vb.normalized() * overshoot_px
            } else {
                sb
            };
            p.line_segment([a_start, a_end], ext_s);
            p.line_segment([b_start, b_end], ext_s);
        } else {
            let delta = sb - sa;
            if delta.length() > 2.0 {
                let u = delta.normalized();
                let perp = EguiVec2::new(-u.y, u.x);
                let tick = (9.0 * ext_scale).clamp(2.0, 42.0);
                p.line_segment([sa - perp * tick, sa + perp * tick], ext_s);
                p.line_segment([sb - perp * tick, sb + perp * tick], ext_s);
            }
        }
    }

    // Main dimension line
    p.line_segment([sa, sb], dim_stroke);

    // Arrowheads at both ends scaled by `arrow_scale`
    let delta = sb - sa;
    let len_px = delta.length();
    let eff_arrow = arrow_scale.clamp(0.15, 6.0);
    let arrow_len = (9.0 * eff_arrow).clamp(2.5, 48.0);
    let arrow_w = (3.4 * eff_arrow).clamp(1.0, 18.0);
    if len_px > 2.0 {
        let u = delta / len_px;
        let perp = EguiVec2::new(-u.y, u.x);
        // Arrow pointing toward sa
        let a_base = sa + u * arrow_len;
        p.add(egui::Shape::convex_polygon(
            vec![sa, a_base + perp * arrow_w, a_base - perp * arrow_w],
            col,
            Stroke::NONE,
        ));
        // Arrow pointing toward sb
        let b_base = sb - u * arrow_len;
        p.add(egui::Shape::convex_polygon(
            vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
            col,
            Stroke::NONE,
        ));
    } else {
        p.circle_filled(sa, 2.5 * dim_scale.clamp(0.6, 2.5), col);
        p.circle_filled(sb, 2.5 * dim_scale.clamp(0.6, 2.5), col);
    }

    let font_sz = (12.0 * dim_scale).clamp(7.5, 40.0);
    let mid_s = Pos2::new((sa.x + sb.x) * 0.5, (sa.y + sb.y) * 0.5);

    if let Some(tp_w) = text_pos {
        let tp_s = cam.world_to_screen(canvas_rect, tp_w);
        // Leader line indicating where the moved number originates
        let leader_s = Stroke::new((1.05 * dim_scale.sqrt()).clamp(0.9, 2.2), ext_col);
        p.line_segment([mid_s, tp_s], leader_s);
        p.circle_filled(mid_s, (2.6 * dim_scale.sqrt()).clamp(2.0, 5.0), col);
        p.text(
            tp_s + EguiVec2::new(0.0, -4.0),
            Align2::CENTER_BOTTOM,
            label,
            FontId::proportional(font_sz),
            text_col,
        );
    } else {
        let off = (6.0 * dim_scale).clamp(4.0, 22.0);
        let label_pos = if len_px > 2.0 {
            let u = delta / len_px;
            let mut n = EguiVec2::new(-u.y, u.x);
            // Prefer above/left in screen coords (screen Y increases downward)
            if n.y > 0.0 || (n.y.abs() < 0.01 && n.x > 0.0) {
                n = -n;
            }
            mid_s + n * off
        } else {
            Pos2::new(mid_s.x, mid_s.y - off)
        };
        p.text(
            label_pos,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            text_col,
        );
    }
}

/// Draws a typed CAD dimension (`Linear`, `Radius`, `Diameter`, or `Angle`).
#[allow(clippy::too_many_arguments)]
pub fn draw_dimension_typed(
    p: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    p1: Vec2,
    p2: Vec2,
    offset: Vec2,
    text_pos: Option<Vec2>,
    label: &str,
    rgb: [u8; 3],
    dim_scale: f32,
    kind: &DimensionKind,
) {
    draw_dimension_typed_styled(
        p,
        canvas_rect,
        cam,
        p1,
        p2,
        offset,
        text_pos,
        label,
        rgb,
        dim_scale,
        1.0,
        1.0,
        kind,
    );
}

pub fn draw_dimension_typed_styled(
    p: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    p1: Vec2,
    p2: Vec2,
    offset: Vec2,
    text_pos: Option<Vec2>,
    label: &str,
    rgb: [u8; 3],
    dim_scale: f32,
    arrow_scale: f32,
    ext_scale: f32,
    kind: &DimensionKind,
) {
    match kind {
        DimensionKind::Linear => {
            draw_dimension_item_styled(
                p,
                canvas_rect,
                cam,
                p1,
                p2,
                offset,
                text_pos,
                label,
                rgb,
                dim_scale,
                arrow_scale,
                ext_scale,
            );
        }
        DimensionKind::Radius => {
            let sa = cam.world_to_screen(canvas_rect, p1);
            let sb = cam.world_to_screen(canvas_rect, p2);
            let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let ext_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 145);
            let text_col = Color32::from_rgb(
                rgb[0].saturating_add(45),
                rgb[1].saturating_add(30),
                rgb[2].saturating_add(45),
            );
            let stroke_w = (1.3 * dim_scale.sqrt()).clamp(1.0, 3.0);
            let dim_stroke = Stroke::new(stroke_w, col);

            // Center cross mark at p1
            let cross = (4.5 * dim_scale.sqrt()).clamp(3.0, 8.0);
            let cross_s = Stroke::new(1.0_f32, ext_col);
            p.line_segment([sa - EguiVec2::new(cross, 0.0), sa + EguiVec2::new(cross, 0.0)], cross_s);
            p.line_segment([sa - EguiVec2::new(0.0, cross), sa + EguiVec2::new(0.0, cross)], cross_s);
            p.circle_filled(sa, (2.2 * dim_scale.sqrt()).clamp(1.8, 4.0), col);

            // Radial line from center to circumference
            p.line_segment([sa, sb], dim_stroke);

            // Single arrowhead at circumference `sb`
            let delta = sb - sa;
            let len_px = delta.length();
            let eff_arrow = arrow_scale.clamp(0.15, 6.0);
            let arrow_len = (9.0 * eff_arrow).clamp(2.5, 48.0);
            let arrow_w = (3.4 * eff_arrow).clamp(1.0, 18.0);
            if len_px > 2.0 {
                let u = delta / len_px;
                let perp = EguiVec2::new(-u.y, u.x);
                let b_base = sb - u * arrow_len;
                p.add(egui::Shape::convex_polygon(
                    vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
                    col,
                    Stroke::NONE,
                ));
            }

            let font_sz = (12.0 * dim_scale).clamp(7.5, 40.0);
            if let Some(tp_w) = text_pos {
                let tp_s = cam.world_to_screen(canvas_rect, tp_w);
                let leader_s = Stroke::new((1.05 * dim_scale.sqrt()).clamp(0.9, 2.2), ext_col);
                p.line_segment([sb, tp_s], leader_s);
                p.text(
                    tp_s + EguiVec2::new(0.0, -4.0),
                    Align2::CENTER_BOTTOM,
                    label,
                    FontId::proportional(font_sz),
                    text_col,
                );
            } else {
                let mid_s = Pos2::new((sa.x + sb.x) * 0.5, (sa.y + sb.y) * 0.5);
                let off = (7.0 * dim_scale).clamp(5.0, 22.0);
                let label_pos = if len_px > 2.0 {
                    let u = delta / len_px;
                    let mut n = EguiVec2::new(-u.y, u.x);
                    if n.y > 0.0 || (n.y.abs() < 0.01 && n.x > 0.0) {
                        n = -n;
                    }
                    mid_s + n * off
                } else {
                    Pos2::new(mid_s.x, mid_s.y - off)
                };
                p.text(label_pos, Align2::CENTER_CENTER, label, FontId::proportional(font_sz), text_col);
            }
        }
        DimensionKind::Diameter => {
            draw_dimension_item_styled(
                p,
                canvas_rect,
                cam,
                p1,
                p2,
                Vec2::ZERO,
                text_pos,
                label,
                rgb,
                dim_scale,
                arrow_scale,
                ext_scale,
            );
            // Subtle center cross at midpoint
            let mid_w = p1.mid(p2);
            let sm = cam.world_to_screen(canvas_rect, mid_w);
            let ext_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 145);
            let cross = (4.0 * dim_scale.sqrt()).clamp(2.5, 7.0);
            let cross_s = Stroke::new(1.0_f32, ext_col);
            p.line_segment([sm - EguiVec2::new(cross, 0.0), sm + EguiVec2::new(cross, 0.0)], cross_s);
            p.line_segment([sm - EguiVec2::new(0.0, cross), sm + EguiVec2::new(0.0, cross)], cross_s);
        }
        DimensionKind::Angle {
            vertex,
            start_angle,
            sweep_angle,
            arc_radius,
        } => {
            let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let ext_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 130);
            let text_col = Color32::from_rgb(
                rgb[0].saturating_add(45),
                rgb[1].saturating_add(30),
                rgb[2].saturating_add(45),
            );
            let stroke_w = (1.3 * dim_scale.sqrt()).clamp(1.0, 3.0);
            let dim_stroke = Stroke::new(stroke_w, col);
            let ext_s = Stroke::new(0.95_f32, ext_col);

            let end_angle = start_angle + sweep_angle;
            let ext_r = *arc_radius + (4.0 / cam.zoom.max(0.05)).min(arc_radius * 0.25);
            let sv = cam.world_to_screen(canvas_rect, *vertex);
            let e1_w = Vec2::new(vertex.x + start_angle.cos() * ext_r, vertex.y + start_angle.sin() * ext_r);
            let e2_w = Vec2::new(vertex.x + end_angle.cos() * ext_r, vertex.y + end_angle.sin() * ext_r);
            p.line_segment([sv, cam.world_to_screen(canvas_rect, e1_w)], ext_s);
            p.line_segment([sv, cam.world_to_screen(canvas_rect, e2_w)], ext_s);

            // Sample arc points
            let steps = ((sweep_angle.abs() * 24.0 / std::f64::consts::FRAC_PI_2).ceil() as usize).clamp(12, 64);
            let mut arc_pts = Vec::with_capacity(steps + 1);
            for k in 0..=steps {
                let t = (k as f64) / (steps as f64);
                let a = start_angle + sweep_angle * t;
                let w = Vec2::new(vertex.x + a.cos() * arc_radius, vertex.y + a.sin() * arc_radius);
                arc_pts.push(cam.world_to_screen(canvas_rect, w));
            }
            if arc_pts.len() >= 2 {
                p.add(egui::Shape::line(arc_pts.clone(), dim_stroke));

                // Arrowheads tangent to both arc ends
                let eff_arrow = arrow_scale.clamp(0.15, 6.0);
                let arrow_len = (8.5 * eff_arrow).clamp(2.5, 42.0);
                let arrow_w = (3.2 * eff_arrow).clamp(1.0, 16.0);
                // Start arrowhead pointing toward arc_pts[0]
                let d0 = arc_pts[1] - arc_pts[0];
                if d0.length() > 0.5 {
                    let u = d0.normalized();
                    let perp = EguiVec2::new(-u.y, u.x);
                    let base = arc_pts[0] + u * arrow_len;
                    p.add(egui::Shape::convex_polygon(
                        vec![arc_pts[0], base + perp * arrow_w, base - perp * arrow_w],
                        col,
                        Stroke::NONE,
                    ));
                }
                // End arrowhead pointing toward last point
                let last = arc_pts.len() - 1;
                let d1 = arc_pts[last] - arc_pts[last - 1];
                if d1.length() > 0.5 {
                    let u = d1.normalized();
                    let perp = EguiVec2::new(-u.y, u.x);
                    let base = arc_pts[last] - u * arrow_len;
                    p.add(egui::Shape::convex_polygon(
                        vec![arc_pts[last], base + perp * arrow_w, base - perp * arrow_w],
                        col,
                        Stroke::NONE,
                    ));
                }
            }

            let font_sz = (12.0 * dim_scale).clamp(7.5, 40.0);
            let mid_a = start_angle + sweep_angle * 0.5;
            let mid_w = Vec2::new(vertex.x + mid_a.cos() * arc_radius, vertex.y + mid_a.sin() * arc_radius);
            let mid_s = cam.world_to_screen(canvas_rect, mid_w);
            if let Some(tp_w) = text_pos {
                let tp_s = cam.world_to_screen(canvas_rect, tp_w);
                let leader_s = Stroke::new((1.05 * dim_scale.sqrt()).clamp(0.9, 2.2), ext_col);
                p.line_segment([mid_s, tp_s], leader_s);
                p.circle_filled(mid_s, (2.4 * dim_scale.sqrt()).clamp(1.8, 4.5), col);
                p.text(
                    tp_s + EguiVec2::new(0.0, -4.0),
                    Align2::CENTER_BOTTOM,
                    label,
                    FontId::proportional(font_sz),
                    text_col,
                );
            } else {
                let dir_s = (mid_s - sv).normalized();
                let off = (11.0 * dim_scale).clamp(7.0, 28.0);
                let label_pos = mid_s + dir_s * off;
                p.text(label_pos, Align2::CENTER_CENTER, label, FontId::proportional(font_sz), text_col);
            }
        }
    }
}

pub fn draw_cad_background_and_grid(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    show_grid: bool,
    light_canvas: bool,
) {
    // 1. CAD background: pure deep black OR crisp white paper artboard
    let bg_col = if light_canvas {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x05, 0x06, 0x08)
    };
    painter.rect_filled(canvas_rect, 0.0, bg_col);

    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    let w_tl = cam.screen_to_world(canvas_rect, draw_rect.left_top());
    let w_br = cam.screen_to_world(canvas_rect, draw_rect.right_bottom());
    let min_wx = w_tl.x.min(w_br.x);
    let max_wx = w_tl.x.max(w_br.x);
    let min_wy = w_tl.y.min(w_br.y);
    let max_wy = w_tl.y.max(w_br.y);

    // 2. Ultra-subtle near-transparent CAD Grid
    if show_grid {
        let nice = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
        let mut minor = *nice.last().unwrap();
        for s in nice {
            if s * cam.zoom >= 24.0 {
                minor = s;
                break;
            }
        }
        let major = minor * 5.0;

        let (minor_stroke, major_stroke) = if light_canvas {
            (
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(15, 23, 42, 14)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(15, 23, 42, 30)),
            )
        } else {
            (
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(160, 180, 205, 8)),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(160, 180, 205, 18)),
            )
        };

        let sx_start = (min_wx / minor).floor() as i64;
        let sx_end = (max_wx / minor).ceil() as i64;
        for k in sx_start..=sx_end {
            let wx = (k as f64) * minor;
            if wx.abs() < 1e-6 {
                continue;
            }
            let x = cam.world_to_screen(canvas_rect, Vec2::new(wx, 0.0)).x.round() + 0.5;
            let is_major = (wx / major - (wx / major).round()).abs() < 1e-5;
            p.line_segment(
                [Pos2::new(x, draw_rect.min.y), Pos2::new(x, draw_rect.max.y)],
                if is_major { major_stroke } else { minor_stroke },
            );
        }

        let sy_start = (min_wy / minor).floor() as i64;
        let sy_end = (max_wy / minor).ceil() as i64;
        for k in sy_start..=sy_end {
            let wy = (k as f64) * minor;
            if wy.abs() < 1e-6 {
                continue;
            }
            let y = cam.world_to_screen(canvas_rect, Vec2::new(0.0, wy)).y.round() + 0.5;
            let is_major = (wy / major - (wy / major).round()).abs() < 1e-5;
            p.line_segment(
                [Pos2::new(draw_rect.min.x, y), Pos2::new(draw_rect.max.x, y)],
                if is_major { major_stroke } else { minor_stroke },
            );
        }

        // Axes X (red) and Y (green) + UCS Origin
        let origin = cam.world_to_screen(canvas_rect, Vec2::ZERO);
        let ox = origin.x.round() + 0.5;
        let oy = origin.y.round() + 0.5;
        p.line_segment(
            [Pos2::new(ox, draw_rect.min.y), Pos2::new(ox, draw_rect.max.y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(56, 176, 92, 135)),
        );
        p.line_segment(
            [Pos2::new(draw_rect.min.x, oy), Pos2::new(draw_rect.max.x, oy)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(216, 78, 78, 110)),
        );

        let ucs_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(210, 222, 236, 185));
        let ucs_box = Rect::from_center_size(Pos2::new(ox, oy), EguiVec2::splat(7.0));
        p.rect_stroke(ucs_box, 0.0, ucs_stroke, egui::StrokeKind::Middle);
        p.line_segment([Pos2::new(ox, oy - 3.5), Pos2::new(ox, oy - 26.0)], ucs_stroke);
        p.line_segment([Pos2::new(ox + 3.5, oy), Pos2::new(ox + 26.0, oy)], ucs_stroke);
        p.text(
            Pos2::new(ox, oy - 29.0),
            Align2::CENTER_BOTTOM,
            "Y",
            FontId::proportional(10.0),
            Color32::from_rgba_unmultiplied(210, 222, 236, 200),
        );
        p.text(
            Pos2::new(ox + 30.0, oy),
            Align2::LEFT_CENTER,
            "X",
            FontId::proportional(10.0),
            Color32::from_rgba_unmultiplied(210, 222, 236, 200),
        );
    }
}

pub fn paint_bezier(
    painter: &Painter, path: &crate::model::BezierPath,
    screen: impl Fn(Vec2) -> Pos2, stroke: Stroke,
) {
    for (a,b) in path.nodes.iter().zip(path.nodes.iter().cycle().skip(1))
        .take(path.nodes.len() - usize::from(!path.closed)) {
        if a.handle_out.is_none() && b.handle_in.is_none() {
            painter.line_segment([screen(a.anchor),screen(b.anchor)],stroke);
        } else {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [screen(a.anchor),screen(a.handle_out.unwrap_or(a.anchor)),
                 screen(b.handle_in.unwrap_or(b.anchor)),screen(b.anchor)],
                false,Color32::TRANSPARENT,stroke,
            ));
        }
    }
}

pub fn draw_cad_entities(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    doc: &Document,
    selected_ids: &HashSet<u64>,
    spatial: &crate::spatial::SpatialIndex,
    light_canvas: bool,
    show_die: bool,
    show_dims: bool,
) {
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);
    let w_tl = cam.screen_to_world(canvas_rect, draw_rect.left_top());
    let w_br = cam.screen_to_world(canvas_rect, draw_rect.right_bottom());
    let min_wx = w_tl.x.min(w_br.x);
    let max_wx = w_tl.x.max(w_br.x);
    let min_wy = w_tl.y.min(w_br.y);
    let max_wy = w_tl.y.max(w_br.y);

    // Selection color: pure white on dark canvas (dark ink on white paper so it remains visible)
    let sel_rgb = if light_canvas {
        [0x0f, 0x17, 0x2a]
    } else {
        [0xff, 0xff, 0xff]
    };
    let sel_col = Color32::from_rgb(sel_rgb[0], sel_rgb[1], sel_rgb[2]);

    // 3. Infinite Guides (subtle dark gray; turns white when selected)
    let diag = canvas_rect.width().hypot(canvas_rect.height()) + 200.0;
    let [r, g, b] = crate::geometry::GUIDE_RGB;
    let guide_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(r, g, b, 115));
    let guide_sel = Stroke::new(1.0_f32, sel_col);
    for g in doc.guides.iter().filter(|_| show_die) {
        let (p0, v) = g.line_def();
        let nearest = p0 + v * (cam.center - p0).dot(v);
        let s0 = cam.world_to_screen(canvas_rect, nearest);
        let dir = EguiVec2::new(v.x as f32, -(v.y as f32));
        let a = s0 - dir * diag;
        let b = s0 + dir * diag;
        if selected_ids.contains(&g.id) {
            draw_dashed_line(&p, a, b, guide_sel, 7.0, 5.0);
        } else {
            draw_dashed_line(&p, a, b, guide_stroke, 7.0, 5.0);
        }
    }

    // 4. Region Fills
    for fill in doc.fills.iter().filter(|_| show_die) {
        if fill.polygon.len() >= 3 {
            let pts: Vec<Pos2> = fill
                .polygon
                .iter()
                .map(|&pt| cam.world_to_screen(canvas_rect, pt))
                .collect();
            let col = Color32::from_rgba_unmultiplied(
                fill.color[0],
                fill.color[1],
                fill.color[2],
                fill.color[3],
            );
            let border = if selected_ids.contains(&fill.id) { Stroke::new(1.5_f32, sel_col) } else { Stroke::NONE };
            p.add(egui::Shape::convex_polygon(pts, col, border));
        }
    }

    // 5. User Dimensions (Acotar — ALWAYS drawn UNDERNEATH drawing segments so arrows never cover lines!)
    for dim in doc.dimensions.iter().filter(|_| show_dims) {
        let is_sel = selected_ids.contains(&dim.id);
        let col = if is_sel { sel_rgb } else { dim.color };
        draw_dimension_typed_styled(
            &p,
            canvas_rect,
            cam,
            dim.p1,
            dim.p2,
            dim.offset,
            dim.text_pos,
            &dim.label,
            col,
            dim.text_scale,
            dim.arrow_scale,
            dim.ext_scale,
            &dim.kind,
        );
    }

    if !show_die { return; }
    // 6. Segments & True Smooth Circles (drawn ON TOP of dimensions & guides)
    let margin = 10.0 / cam.zoom.max(0.05);
    let c_min_x = min_wx - margin;
    let c_max_x = max_wx + margin;
    let c_min_y = min_wy - margin;
    let c_max_y = max_wy + margin;

    let mut curves = crate::geometry::intact_curves(doc, &spatial.circle_seg_ids);
    let mut drawn = HashSet::new();
    let selected_paths: HashSet<_> = doc.segments.iter()
        .filter(|s| selected_ids.contains(&s.id)).filter_map(|s| s.group_id).collect();
    for seg in &doc.segments {
        if spatial.circle_seg_ids.contains(&seg.id) {
            continue; // Rendered below as a true mathematical GPU circle (zero facets!)
        }
        let sx_min = seg.p1.x.min(seg.p2.x);
        let sx_max = seg.p1.x.max(seg.p2.x);
        let sy_min = seg.p1.y.min(seg.p2.y);
        let sy_max = seg.p1.y.max(seg.p2.y);
        if sx_max < c_min_x || sx_min > c_max_x || sy_max < c_min_y || sy_min > c_max_y {
            continue;
        }
        let a = cam.world_to_screen(canvas_rect, seg.p1);
        let b = cam.world_to_screen(canvas_rect, seg.p2);
        let rgb = seg.effective_rgb();
        let base_col = if light_canvas && rgb[0] > 235 && rgb[1] > 235 && rgb[2] > 235 {
            Color32::from_rgb(0x11, 0x18, 0x27)
        } else if !light_canvas && rgb[0] < 24 && rgb[1] < 24 && rgb[2] < 24 {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        } else {
            Color32::from_rgb(rgb[0], rgb[1], rgb[2])
        };

        let col = if selected_ids.contains(&seg.id) {
            sel_col
        } else {
            base_col
        };
        let stroke_w = if seg.stroke_color == Some(crate::palletize::PALLET_WOOD_RGB) {
            2.8_f32
        } else {
            1.35_f32
        };
        if let Some(id) = seg.group_id {
            if drawn.contains(&id) {continue;}
            if let Some(path) = curves.remove(&id) {
                let col = if selected_paths.contains(&id) || selected_ids.contains(&id) {sel_col} else {col};
                paint_bezier(&p, path, |pt| cam.world_to_screen(canvas_rect,pt), Stroke::new(stroke_w,col));
                drawn.insert(id);
                continue;
            }
        }
        p.line_segment([a, b], Stroke::new(stroke_w, col));
    }

    // Render detected circles as TRUE smooth curves (zero straight-line facets at any zoom!)
    for c in &spatial.circles {
        if c.center.x + c.radius < c_min_x
            || c.center.x - c.radius > c_max_x
            || c.center.y + c.radius < c_min_y
            || c.center.y - c.radius > c_max_y
        {
            continue;
        }
        let cs = cam.world_to_screen(canvas_rect, c.center);
        let r_px = (c.radius * cam.zoom) as f32;
        let is_sel = c.seg_ids.iter().any(|id| selected_ids.contains(id));
        let rgb = c.rgb;
        let base_col = if light_canvas && rgb[0] > 235 && rgb[1] > 235 && rgb[2] > 235 {
            Color32::from_rgb(0x11, 0x18, 0x27)
        } else if !light_canvas && rgb[0] < 24 && rgb[1] < 24 && rgb[2] < 24 {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        } else {
            Color32::from_rgb(rgb[0], rgb[1], rgb[2])
        };
        let col = if is_sel { sel_col } else { base_col };
        p.circle_stroke(cs, r_px, Stroke::new(1.35_f32, col));
    }

    // 7. User Text annotations (Texto tool)
    for txt in &doc.texts {
        if txt.content.is_empty() {
            continue;
        }
        let s_pos = cam.world_to_screen(canvas_rect, txt.pos);
        let font_px = ((txt.size_mm as f64) * cam.zoom).clamp(4.0, 360.0) as f32;
        let col = if selected_ids.contains(&txt.id) {
            sel_col
        } else {
            Color32::from_rgb(txt.color[0], txt.color[1], txt.color[2])
        };
        let galley = p.layout_no_wrap(txt.content.clone(), FontId::proportional(font_px), col);
        let rect = Rect::from_center_size(s_pos, galley.size());
        p.galley(rect.min, galley, col);
    }
}

pub fn draw_snap_marker(painter: &Painter, canvas_rect: Rect, cam: &Camera2D, snap: SnapResult) {
    let Some(kind) = snap.kind else { return };
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);
    let s = cam.world_to_screen(canvas_rect, snap.point);
    let col = Color32::from_rgb(0x00, 0xe5, 0x99);
    let fill = Color32::from_rgba_unmultiplied(0x00, 0xe5, 0x99, 55);
    match kind {
        SnapKind::Endpoint | SnapKind::Intersection => {
            let r = Rect::from_center_size(s, EguiVec2::splat(9.0));
            p.rect_filled(r, 0.0, fill);
            p.rect_stroke(r, 0.0, Stroke::new(1.8_f32, col), egui::StrokeKind::Middle);
        }
        SnapKind::Midpoint => {
            let pts = vec![
                Pos2::new(s.x, s.y - 5.5),
                Pos2::new(s.x + 5.5, s.y),
                Pos2::new(s.x, s.y + 5.5),
                Pos2::new(s.x - 5.5, s.y),
            ];
            p.add(egui::Shape::convex_polygon(pts, fill, Stroke::new(1.6_f32, col)));
        }
        SnapKind::Center => {
            let pink = Color32::from_rgb(0xf4, 0x72, 0xb6);
            p.circle_stroke(s, 5.5, Stroke::new(1.5_f32, pink));
            p.line_segment([Pos2::new(s.x - 8.0, s.y), Pos2::new(s.x + 8.0, s.y)], Stroke::new(1.2_f32, pink));
            p.line_segment([Pos2::new(s.x, s.y - 8.0), Pos2::new(s.x, s.y + 8.0)], Stroke::new(1.2_f32, pink));
        }
        SnapKind::Edge | SnapKind::Guide => {
            p.circle(s, 4.5, fill, Stroke::new(1.5_f32, col));
        }
        SnapKind::SmartGuide => {
            let pink = Color32::from_rgb(0xf4, 0x72, 0xb6);
            p.circle_filled(s, 2.8, pink);
        }
    }
}

/// Renders Adobe Illustrator-style subtle pink Smart Guides:
/// - Virtual circle center crosshair + "centro" tag when hovering the center of any circle.
/// - Thin subtle pink alignment lines when aligned vertically (X) or horizontally (Y) with another figure.
pub fn draw_smart_guides(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    cursor_world: Vec2,
    sg: SmartGuidesResult,
) {
    if !sg.is_active() {
        return;
    }
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);
    let pink_line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xf4, 0x72, 0xb6, 155));
    let pink_soft = Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(0xf4, 0x72, 0xb6, 110));
    let pink_text = Color32::from_rgb(0xf4, 0x72, 0xb6);
    let cur_s = cam.world_to_screen(canvas_rect, cursor_world);

    // 1. Vertical Smart Guide (aligned X with another element)
    if let Some((gx, anchor)) = sg.v_guide {
        let anchor_s = cam.world_to_screen(canvas_rect, anchor);
        let sx = cam.world_to_screen(canvas_rect, Vec2::new(gx, cursor_world.y)).x;
        let y0 = anchor_s.y.min(cur_s.y) - 18.0;
        let y1 = anchor_s.y.max(cur_s.y) + 18.0;
        p.line_segment([Pos2::new(sx, y0), Pos2::new(sx, y1)], pink_line);
        // Subtle anchor tick at the matched element
        let r = 3.0_f32;
        p.line_segment([Pos2::new(anchor_s.x - r, anchor_s.y), Pos2::new(anchor_s.x + r, anchor_s.y)], pink_line);
        p.line_segment([Pos2::new(anchor_s.x, anchor_s.y - r), Pos2::new(anchor_s.x, anchor_s.y + r)], pink_line);
    }

    // 2. Horizontal Smart Guide (aligned Y with another element)
    if let Some((gy, anchor)) = sg.h_guide {
        let anchor_s = cam.world_to_screen(canvas_rect, anchor);
        let sy = cam.world_to_screen(canvas_rect, Vec2::new(cursor_world.x, gy)).y;
        let x0 = anchor_s.x.min(cur_s.x) - 18.0;
        let x1 = anchor_s.x.max(cur_s.x) + 18.0;
        p.line_segment([Pos2::new(x0, sy), Pos2::new(x1, sy)], pink_line);
        let r = 3.0_f32;
        p.line_segment([Pos2::new(anchor_s.x - r, anchor_s.y), Pos2::new(anchor_s.x + r, anchor_s.y)], pink_line);
        p.line_segment([Pos2::new(anchor_s.x, anchor_s.y - r), Pos2::new(anchor_s.x, anchor_s.y + r)], pink_line);
    }

    // 3. Virtual Circle Center highlight ("centro")
    if let Some((center, radius)) = sg.circle_center {
        let cs = cam.world_to_screen(canvas_rect, center);
        let r_px = (radius * cam.zoom) as f32;
        if r_px > 6.0 && r_px < 2000.0 {
            // Very subtle pink dashed/thin ring around the detected circle
            p.circle_stroke(cs, r_px, pink_soft);
        }
        p.line_segment([Pos2::new(cs.x - 10.0, cs.y), Pos2::new(cs.x + 10.0, cs.y)], pink_line);
        p.line_segment([Pos2::new(cs.x, cs.y - 10.0), Pos2::new(cs.x, cs.y + 10.0)], pink_line);
        p.text(
            cs + EguiVec2::new(9.0, -9.0),
            Align2::LEFT_BOTTOM,
            "centro",
            FontId::proportional(11.0),
            pink_text,
        );
    } else if sg.v_guide.is_some() && sg.h_guide.is_some() {
        p.text(
            cur_s + EguiVec2::new(8.0, -8.0),
            Align2::LEFT_BOTTOM,
            "intersección",
            FontId::proportional(10.5),
            pink_text,
        );
    }
}

/// Draws Illustrator-style top & left millimeter rulers + live cyan cursor position needles.
/// Uses `RulerCache` so mouse movement performs ZERO string formatting or text shaping.
pub fn draw_rulers(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    cursor_screen: Option<Pos2>,
    cache: &mut RulerCache,
    light_canvas: bool,
) {
    let r = RULER_SIZE;
    let min_x = canvas_rect.min.x;
    let min_y = canvas_rect.min.y;
    let max_x = canvas_rect.max.x;
    let max_y = canvas_rect.max.y;
    if max_x - min_x <= r || max_y - min_y <= r {
        return;
    }

    if !cache.key_matches(canvas_rect, cam, light_canvas) {
        cache.rebuild(painter, canvas_rect, cam, light_canvas);
    }

    let (bg, corner_bg, border, text_col, corner_text_col, needle_col) = if light_canvas {
        (
            Color32::from_rgb(0xf8, 0xfa, 0xfc),
            Color32::from_rgb(0xe8, 0xed, 0xf3),
            Stroke::new(1.0_f32, Color32::from_rgb(0xcb, 0xd5, 0xe1)),
            Color32::from_rgb(0x1e, 0x29, 0x3b),
            Color32::from_rgb(0x47, 0x55, 0x69),
            Color32::from_rgb(0x02, 0x84, 0xc7),
        )
    } else {
        (
            Color32::from_rgb(0x1a, 0x20, 0x29),
            Color32::from_rgb(0x14, 0x19, 0x20),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 116, 139, 150)),
            Color32::from_rgb(0xcb, 0xd5, 0xe1),
            Color32::from_rgb(0x94, 0xa3, 0xb8),
            Color32::from_rgb(0x38, 0xbd, 0xf8),
        )
    };

    // 1. Top Ruler
    let top_rect = Rect::from_min_max(Pos2::new(min_x + r, min_y), Pos2::new(max_x, min_y + r));
    let pt_top = painter.with_clip_rect(top_rect);
    pt_top.rect_filled(top_rect, 0.0, bg);
    for &(seg, stroke) in &cache.top_ticks {
        pt_top.line_segment(seg, stroke);
    }
    for (pos, galley) in &cache.top_labels {
        pt_top.galley(*pos, Arc::clone(galley), text_col);
    }
    pt_top.line_segment(
        [Pos2::new(min_x + r, min_y + r - 0.5), Pos2::new(max_x, min_y + r - 0.5)],
        border,
    );

    // 2. Left Ruler
    let left_rect = Rect::from_min_max(Pos2::new(min_x, min_y + r), Pos2::new(min_x + r, max_y));
    let pt_left = painter.with_clip_rect(left_rect);
    pt_left.rect_filled(left_rect, 0.0, bg);
    for &(seg, stroke) in &cache.left_ticks {
        pt_left.line_segment(seg, stroke);
    }
    for (pos, galley) in &cache.left_labels {
        pt_left.galley(*pos, Arc::clone(galley), text_col);
    }
    pt_left.line_segment(
        [Pos2::new(min_x + r - 0.5, min_y + r), Pos2::new(min_x + r - 0.5, max_y)],
        border,
    );

    // 3. Live cursor indicator needles (only 2 lines per frame!)
    if let Some(cur) = cursor_screen {
        let needle = Stroke::new(1.5_f32, needle_col);
        if cur.x >= min_x + r && cur.x <= max_x {
            let sx = cur.x.round() + 0.5;
            pt_top.line_segment([Pos2::new(sx, min_y), Pos2::new(sx, min_y + r)], needle);
        }
        if cur.y >= min_y + r && cur.y <= max_y {
            let sy = cur.y.round() + 0.5;
            pt_left.line_segment([Pos2::new(min_x, sy), Pos2::new(min_x + r, sy)], needle);
        }
    }

    // 4. Corner box ("mm") with prominent green square border (Illustrator dual-guide pull handle)
    let corner_rect = Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(min_x + r, min_y + r));
    painter.rect_filled(corner_rect, 0.0, corner_bg);
    painter.rect_stroke(
        corner_rect,
        0.0,
        Stroke::new(1.8_f32, Color32::from_rgb(0x22, 0xc5, 0x5e)),
        egui::StrokeKind::Inside,
    );
    if let Some(galley) = &cache.corner_label {
        let pos = corner_rect.center() - galley.size() * 0.5;
        painter.galley(pos, Arc::clone(galley), corner_text_col);
    }
}

fn tri_cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn pt_in_tri(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let c1 = tri_cross(a, b, p);
    let c2 = tri_cross(b, c, p);
    let c3 = tri_cross(c, a, p);
    let has_neg = c1 < 0.0 || c2 < 0.0 || c3 < 0.0;
    let has_pos = c1 > 0.0 || c2 > 0.0 || c3 > 0.0;
    !(has_neg && has_pos)
}

/// Fast ear-clipping triangulation for arbitrary simple polygons (handles concave dieline flaps).
fn draw_filled_polygon(painter: &Painter, pts: &[Pos2], fill: Color32) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    // Determine winding in screen coordinates (Y down)
    let mut area2 = 0.0_f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        area2 += a.x * b.y - b.x * a.y;
    }
    let ccw = area2 > 0.0;

    let mut idx: Vec<usize> = (0..n).collect();
    let mut mesh = egui::Mesh::default();
    for &p in pts {
        mesh.colored_vertex(p, fill);
    }

    let mut guard = n * n + 4;
    let mut i = 0usize;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let len = idx.len();
        let prev = idx[(i + len - 1) % len];
        let curr = idx[i % len];
        let next = idx[(i + 1) % len];
        let a = pts[prev];
        let b = pts[curr];
        let c = pts[next];

        let cross = tri_cross(a, b, c);
        let is_ear_turn = if ccw { cross > 1e-4 } else { cross < -1e-4 };
        if is_ear_turn {
            let mut contains_other = false;
            for &k in &idx {
                if k == prev || k == curr || k == next {
                    continue;
                }
                if pt_in_tri(pts[k], a, b, c) {
                    contains_other = true;
                    break;
                }
            }
            if !contains_other {
                mesh.add_triangle(prev as u32, curr as u32, next as u32);
                idx.remove(i % len);
                continue;
            }
        }
        i = (i + 1) % idx.len();
    }
    if idx.len() == 3 {
        mesh.add_triangle(idx[0] as u32, idx[1] as u32, idx[2] as u32);
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Draws 2D visual badges for 3D fold settings: fold order numbers (`#1`, `#2`...),
/// negative-fold markers (`−`), and manual-fold selected areas.
pub fn draw_fold_3d_overlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    fold_order: &[usize],
    negative_faces: &[usize],
    manual_faces: Option<&[usize]>,
) {
    if fold_order.is_empty() && negative_faces.is_empty() && manual_faces.map_or(true, |m| m.is_empty()) {
        return;
    }
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    for face in &planar.faces {
        let ord_idx = fold_order.iter().position(|&id| id == face.id);
        let is_neg = negative_faces.contains(&face.id);
        let is_manual = manual_faces.map_or(false, |m| m.contains(&face.id));
        if ord_idx.is_none() && !is_neg && !is_manual {
            continue;
        }
        let pts: Vec<Pos2> = face
            .polygon
            .iter()
            .map(|&v| cam.world_to_screen(canvas_rect, v))
            .collect();
        if is_manual {
            draw_filled_polygon(&p, &pts, Color32::from_rgba_unmultiplied(0x10, 0xb9, 0x81, 46));
            let s = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(0x34, 0xd3, 0x99, 200));
            for i in 0..pts.len() {
                p.line_segment([pts[i], pts[(i + 1) % pts.len()]], s);
            }
        }
        if is_neg {
            draw_filled_polygon(&p, &pts, Color32::from_rgba_unmultiplied(0xf9, 0x73, 0x16, 48));
            let s = Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(0xfb, 0x92, 0x3c, 210));
            for i in 0..pts.len() {
                p.line_segment([pts[i], pts[(i + 1) % pts.len()]], s);
            }
        }

        let c = cam.world_to_screen(canvas_rect, face.centroid);
        if !draw_rect.contains(c) {
            continue;
        }
        let mut badge_parts: Vec<String> = Vec::new();
        if let Some(idx) = ord_idx {
            badge_parts.push(format!("#{}", idx + 1));
        }
        if is_neg {
            badge_parts.push("−".to_string());
        }
        if is_manual {
            badge_parts.push("M".to_string());
        }
        if !badge_parts.is_empty() {
            let badge_txt = badge_parts.join(" ");
            let badge_c = Pos2::new(c.x, c.y + 16.0);
            let pill_w = (badge_txt.len() as f32 * 7.5 + 12.0).max(24.0);
            let pill = Rect::from_center_size(badge_c, EguiVec2::new(pill_w, 17.0));
            let pill_bg = if is_neg {
                Color32::from_rgba_unmultiplied(0xea, 0x58, 0x0c, 220)
            } else if ord_idx.is_some() {
                Color32::from_rgba_unmultiplied(0x02, 0x84, 0xc7, 225)
            } else {
                Color32::from_rgba_unmultiplied(0x05, 0x96, 0x69, 220)
            };
            p.rect_filled(pill, 8.0, pill_bg);
            p.text(
                badge_c,
                Align2::CENTER_CENTER,
                badge_txt,
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }
}

/// Draws detected planar faces (highlighting BASE/Apoyo), area labels, and automatic dimensions.
pub fn draw_planar_overlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    support_face_id: Option<usize>,
    hovered_pick_face_id: Option<usize>,
    show_faces: bool,
    show_area_names: bool,
    area_name_size: f32,
    dims_mode: DimsMode,
    dims_size: f32,
    light_canvas: bool,
    param_overrides: &crate::parametric::ParamAxisOverrides,
) {
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    // 1. Face tints (BASE in translucent cyan-blue, explicit APOYO in indigo, hovered pick in bright highlight)
    if show_faces {
        for face in &planar.faces {
            if face.is_hole {
                continue;
            }
            let pts: Vec<Pos2> = face
                .polygon
                .iter()
                .map(|&v| cam.world_to_screen(canvas_rect, v))
                .collect();
            let is_base = Some(face.id) == planar.base_face_id;
            let is_support = Some(face.id) == support_face_id;
            let is_hovered = Some(face.id) == hovered_pick_face_id;
            let fill = if is_hovered {
                Color32::from_rgba_unmultiplied(0x63, 0x66, 0xf1, 95)
            } else if is_support {
                Color32::from_rgba_unmultiplied(0x4f, 0x46, 0xe5, 64)
            } else if is_base {
                let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
                Color32::from_rgba_unmultiplied(cr, cg, cb, 56)
            } else {
                Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 16)
            };
            if face.holes.is_empty() {
                draw_filled_polygon(&p, &pts, fill);
            } else {
                let (verts, tris) = crate::fold_3d::triangulate_ccw_with_holes(&face.polygon, &face.holes);
                let spts: Vec<Pos2> = verts
                    .iter()
                    .map(|&v| cam.world_to_screen(canvas_rect, v))
                    .collect();
                let mut mesh = egui::Mesh::default();
                for [i0, i1, i2] in tris {
                    let base = mesh.vertices.len() as u32;
                    mesh.colored_vertex(spts[i0], fill);
                    mesh.colored_vertex(spts[i1], fill);
                    mesh.colored_vertex(spts[i2], fill);
                    mesh.add_triangle(base, base + 1, base + 2);
                }
                if !mesh.indices.is_empty() {
                    p.add(egui::Shape::mesh(mesh));
                }
            }
            if (is_hovered || is_support) && pts.len() >= 3 {
                let stroke = if is_hovered {
                    Stroke::new(2.0_f32, Color32::from_rgb(0xa5, 0xb4, 0xfc))
                } else {
                    Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(0x81, 0x8c, 0xf8, 190))
                };
                for i in 0..pts.len() {
                    p.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
                }
            }
        }
    }

    // 2. Area names (BASE, APOYO, A1, A2... — never label punched-out holes!)
    if show_area_names {
        for face in &planar.faces {
            if face.is_hole {
                continue;
            }
            let c = cam.world_to_screen(canvas_rect, face.centroid);
            if !draw_rect.contains(c) {
                continue;
            }
            let is_base = Some(face.id) == planar.base_face_id;
            let is_support = Some(face.id) == support_face_id;
            let col = if is_support {
                Color32::from_rgb(0x81, 0x8c, 0xf8)
            } else if is_base {
                Color32::from_rgb(0x38, 0xbd, 0xf8)
            } else {
                Color32::from_rgba_unmultiplied(0xcb, 0xd5, 0xe1, 210)
            };
            let base_text = if is_base {
                format!("BASE ({:.0}×{:.0})", face.bbox_max.x - face.bbox_min.x, face.bbox_max.y - face.bbox_min.y)
            } else {
                face.label.clone()
            };
            let text = if is_support {
                format!("{base_text}\n[APOYO]")
            } else {
                base_text
            };
            p.text(
                c,
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(area_name_size),
                col,
            );
        }
    }

    // 3. Automatic Dimensions (Principales / Todas)
    if dims_mode != DimsMode::Hidden {
        let green_line = Color32::from_rgb(0x22, 0xc5, 0x5e);
        let green_ext = Color32::from_rgba_unmultiplied(0x22, 0xc5, 0x5e, 185);
        let green_text = Color32::from_rgb(0x4a, 0xde, 0x80);
        let dim_stroke = Stroke::new(1.25_f32, green_line);
        let ext_stroke = Stroke::new(1.0_f32, green_ext);
        let arrow_len = 8.0_f32;
        let arrow_w = 3.0_f32;

        // Helper: draws a green CAD dimension arrow between two screen points `sa` and `sb`
        // with optional extension lines from `ext_a -> sa` and `ext_b -> sb`, and a label.
        let draw_green_dim = |sa: Pos2, sb: Pos2, ext_a: Option<Pos2>, ext_b: Option<Pos2>, label: String, label_pos: Pos2, align: Align2| {
            if let Some(ea) = ext_a {
                p.line_segment([ea, sa], ext_stroke);
            }
            if let Some(eb) = ext_b {
                p.line_segment([eb, sb], ext_stroke);
            }
            p.line_segment([sa, sb], dim_stroke);
            let delta = sb - sa;
            let len_px = delta.length();
            if len_px > arrow_len * 2.2 {
                let u = delta / len_px;
                let perp = EguiVec2::new(-u.y, u.x);
                let a_base = sa + u * arrow_len;
                p.add(egui::Shape::convex_polygon(
                    vec![sa, a_base + perp * arrow_w, a_base - perp * arrow_w],
                    green_line,
                    Stroke::NONE,
                ));
                let b_base = sb - u * arrow_len;
                p.add(egui::Shape::convex_polygon(
                    vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
                    green_line,
                    Stroke::NONE,
                ));
            }
            p.text(
                label_pos,
                align,
                label,
                FontId::proportional(dims_size),
                green_text,
            );
        };

        // 3a & 3b. Render visible automatic dimensions via shared helper
        // (Principales = ancho, largo y alto ONLY; Todas = overall cut+fold bbox + all faces).
        let ext_mm = 34.0_f64 / cam.zoom.max(0.05);
        let auto_dims = collect_visible_auto_dims(planar, dims_mode, ext_mm);
        for ad in auto_dims {
            // Avoid duplicating an automatic principal cota when the user already placed
            // a manual cota for that same axis or on the exact same face+orientation.
            if !ad.is_overall && !param_overrides.is_empty() {
                if let Some(ax) = ad.dim_axis {
                    if param_overrides.get(ax).is_some() {
                        continue;
                    }
                }
                let mid = Vec2::new((ad.p1.x + ad.p2.x) * 0.5, (ad.p1.y + ad.p2.y) * 0.5);
                if let Some(ad_fid) = planar.face_at_point(mid) {
                    let covered = param_overrides.entries().iter().any(|(_, pin_opt)| {
                        pin_opt.is_some_and(|pin| {
                            pin.is_vertical == ad.is_vertical
                                && crate::parametric::ParamAxisOverrides::resolve_face_id(planar, pin.face_centroid)
                                    == Some(ad_fid)
                        })
                    });
                    if covered {
                        continue;
                    }
                }
            }
            let sa = cam.world_to_screen(canvas_rect, ad.p1);
            let sb = cam.world_to_screen(canvas_rect, ad.p2);
            let min_px = if ad.is_overall {
                1.0
            } else if dims_mode == DimsMode::Todas {
                32.0
            } else {
                24.0
            };
            if sa.distance(sb) < min_px {
                continue;
            }
            let ext_a = ad.ext1.map(|e| cam.world_to_screen(canvas_rect, e));
            let ext_b = ad.ext2.map(|e| cam.world_to_screen(canvas_rect, e));
            if let Some(axis) = ad.dim_axis {
                draw_styled_param_cota(
                    &p,
                    sa,
                    sb,
                    ext_a,
                    ext_b,
                    axis,
                    &ad.label,
                    ad.is_vertical,
                    light_canvas,
                    dims_size,
                );
            } else {
                let (label_pos, align) = if ad.is_vertical {
                    (Pos2::new((sa.x + sb.x) * 0.5, (sa.y + sb.y) * 0.5), Align2::CENTER_CENTER)
                } else {
                    (Pos2::new((sa.x + sb.x) * 0.5, sa.y - 3.0), Align2::CENTER_BOTTOM)
                };
                draw_green_dim(sa, sb, ext_a, ext_b, ad.label, label_pos, align);
            }
        }
    }
}

/// Highlights the target face(s) affected by the "Cambiar piezas" panel (on card hover or face picking).
pub fn draw_parts_highlight_overlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    highlight_face_ids: &[usize],
    picking_hover_face: Option<usize>,
) {
    if highlight_face_ids.is_empty() && picking_hover_face.is_none() {
        return;
    }
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
    let fill_col = Color32::from_rgba_unmultiplied(cr, cg, cb, 62);
    let border_stroke = Stroke::new(2.0_f32, Color32::from_rgb(cr, cg, cb));

    for &fid in highlight_face_ids {
        if let Some(face) = planar.faces.iter().find(|f| f.id == fid) {
            let pts: Vec<Pos2> = face
                .polygon
                .iter()
                .map(|&v| cam.world_to_screen(canvas_rect, v))
                .collect();
            if pts.len() >= 3 {
                draw_filled_polygon(&p, &pts, fill_col);
                for i in 0..pts.len() {
                    draw_dashed_line(&p, pts[i], pts[(i + 1) % pts.len()], border_stroke, 6.0, 4.0);
                }
            }
        }
    }

    if let Some(fid) = picking_hover_face {
        if let Some(face) = planar.faces.iter().find(|f| f.id == fid) {
            let pts: Vec<Pos2> = face
                .polygon
                .iter()
                .map(|&v| cam.world_to_screen(canvas_rect, v))
                .collect();
            if pts.len() >= 3 {
                draw_filled_polygon(&p, &pts, Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 72));
                let solid = Stroke::new(2.2_f32, Color32::from_rgb(0x38, 0xbd, 0xf8));
                for i in 0..pts.len() {
                    p.line_segment([pts[i], pts[(i + 1) % pts.len()]], solid);
                }
            }
        }
    }
}

/// Renders discreet temporary pastel-pink dotted virtual dimensions (width & height)
/// inside the planar area currently hovered by the mouse when `Tool::Dimension` ("Acotar") is active.
pub fn draw_dimension_hover_area_overlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    world_mouse: Vec2,
    light_canvas: bool,
    dims_size: f32,
) {
    let Some(fid) = planar.face_at_point(world_mouse) else {
        return;
    };
    let Some(face) = planar.faces.iter().find(|f| f.id == fid) else {
        return;
    };
    let Some((fmin, fmax)) = face_poly_bounds(&face.polygon) else {
        return;
    };

    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    let (tint_col, line_col, text_col) = if light_canvas {
        (
            Color32::from_rgba_unmultiplied(0xf4, 0x72, 0xb6, 22),
            Color32::from_rgba_unmultiplied(0xdb, 0x27, 0x77, 195),
            Color32::from_rgb(0xbe, 0x18, 0x5d),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(0xf9, 0xa8, 0xd4, 15),
            Color32::from_rgba_unmultiplied(0xf9, 0xa8, 0xd4, 215),
            Color32::from_rgb(0xfb, 0xcf, 0xe8),
        )
    };

    // Subtle pastel-pink tint on the hovered area
    let pts: Vec<Pos2> = face
        .polygon
        .iter()
        .map(|&v| cam.world_to_screen(canvas_rect, v))
        .collect();
    if pts.len() >= 3 {
        draw_filled_polygon(&p, &pts, tint_col);
    }

    let dotted_stroke = Stroke::new(1.15_f32, line_col);
    let arrow_len = 6.5_f32;
    let arrow_w = 2.4_f32;
    let font_sz = (dims_size * 0.94).clamp(10.0, 18.0);

    let draw_virtual_dim = |sa: Pos2, sb: Pos2, label: String, label_pos: Pos2, align: Align2| {
        draw_dashed_line(&p, sa, sb, dotted_stroke, 2.4, 3.4);
        let delta = sb - sa;
        let len_px = delta.length();
        if len_px > arrow_len * 2.4 {
            let u = delta / len_px;
            let perp = EguiVec2::new(-u.y, u.x);
            let a_base = sa + u * arrow_len;
            p.add(egui::Shape::convex_polygon(
                vec![sa, a_base + perp * arrow_w, a_base - perp * arrow_w],
                line_col,
                Stroke::NONE,
            ));
            let b_base = sb - u * arrow_len;
            p.add(egui::Shape::convex_polygon(
                vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
                line_col,
                Stroke::NONE,
            ));
        }
        p.text(
            label_pos,
            align,
            label,
            FontId::proportional(font_sz),
            text_col,
        );
    };

    let fw = fmax.x - fmin.x;
    let fh = fmax.y - fmin.y;

    // Horizontal virtual width dimension (offset slightly from center & auto-dims)
    if fw > 1.0 {
        let y_h = fmin.y + fh * 0.34;
        let sa = cam.world_to_screen(canvas_rect, Vec2::new(fmin.x, y_h));
        let sb = cam.world_to_screen(canvas_rect, Vec2::new(fmax.x, y_h));
        if sa.distance(sb) >= 18.0 {
            draw_virtual_dim(
                sa,
                sb,
                format!("{fw:.1} mm"),
                Pos2::new((sa.x + sb.x) * 0.5, sa.y - 3.0),
                Align2::CENTER_BOTTOM,
            );
        }
    }

    // Vertical virtual height dimension
    if fh > 1.0 {
        let x_v = fmin.x + fw * 0.30;
        let sa = cam.world_to_screen(canvas_rect, Vec2::new(x_v, fmin.y));
        let sb = cam.world_to_screen(canvas_rect, Vec2::new(x_v, fmax.y));
        if sa.distance(sb) >= 18.0 {
            draw_virtual_dim(
                sa,
                sb,
                format!("{fh:.1} mm"),
                Pos2::new(sa.x + 4.0, (sa.y + sb.y) * 0.5),
                Align2::LEFT_CENTER,
            );
        }
    }
}

/// Accent color for each logical packaging dimension axis (matches the top-left HUD).
pub fn param_axis_color(axis: crate::parametric::DimAxis, light_canvas: bool) -> Color32 {
    match (axis, light_canvas) {
        (crate::parametric::DimAxis::Width, true) => Color32::from_rgb(0x03, 0x69, 0xa1),
        (crate::parametric::DimAxis::Width, false) => Color32::from_rgb(0x38, 0xbd, 0xf8),
        (crate::parametric::DimAxis::Length, true) => Color32::from_rgb(0x15, 0x80, 0x3d),
        (crate::parametric::DimAxis::Length, false) => Color32::from_rgb(0x4a, 0xde, 0x80),
        (crate::parametric::DimAxis::Height, true) => Color32::from_rgb(0xb4, 0x53, 0x09),
        (crate::parametric::DimAxis::Height, false) => Color32::from_rgb(0xfb, 0xbf, 0x24),
    }
}

/// Draws a crisp red pointer cursor at `pos` when picking Ancho / Largo / Alto on the 2D canvas.
pub fn draw_red_pointer_cursor(painter: &Painter, pos: Pos2, light_canvas: bool) {
    let fill = Color32::from_rgb(0xef, 0x44, 0x44);
    let outline = if light_canvas {
        Color32::from_rgb(0x7f, 0x1d, 0x1d)
    } else {
        Color32::WHITE
    };
    // Classic arrow pointer polygon with tip anchored exactly at `pos`
    let arrow = vec![
        pos,
        pos + EguiVec2::new(0.0, 17.5),
        pos + EguiVec2::new(4.2, 13.5),
        pos + EguiVec2::new(7.4, 20.0),
        pos + EguiVec2::new(10.0, 18.7),
        pos + EguiVec2::new(6.8, 12.2),
        pos + EguiVec2::new(12.2, 12.2),
    ];
    // Draw triangle fan from interior point or simple closed fill via convex decomposition
    let body = vec![arrow[0], arrow[1], arrow[2], arrow[6]];
    let tail = vec![arrow[2], arrow[3], arrow[4], arrow[5]];
    painter.add(egui::Shape::convex_polygon(body, fill, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(tail, fill, Stroke::NONE));
    painter.add(egui::Shape::closed_line(arrow, Stroke::new(1.3_f32, outline)));
    // Subtle precision dot at tip
    painter.circle_filled(pos, 1.8, outline);
}

/// When the user is picking Ancho / Largo / Alto on the 2D canvas, highlights the hovered planar
/// area and draws BOTH of its axes with dotted/dashed lines, emphasizing the axis closest to the cursor.
pub fn draw_param_axis_hover_overlay(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    world_mouse: Vec2,
    picking_axis: crate::parametric::DimAxis,
    light_canvas: bool,
    dims_size: f32,
) {
    let Some((fid, pick_vertical, _span_mm, _cross_ratio)) =
        crate::parametric::pick_face_axis_at_point(planar, world_mouse)
    else {
        return;
    };
    let Some(face) = planar.faces.iter().find(|f| f.id == fid) else {
        return;
    };
    let Some((fmin, fmax)) = face_poly_bounds(&face.polygon) else {
        return;
    };

    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    let active_red = if light_canvas {
        Color32::from_rgb(0xdc, 0x26, 0x26)
    } else {
        Color32::from_rgb(0xf8, 0x71, 0x71)
    };
    let inactive_col = if light_canvas {
        Color32::from_rgba_unmultiplied(0xdc, 0x26, 0x26, 115)
    } else {
        Color32::from_rgba_unmultiplied(0xfc, 0xa5, 0xa5, 115)
    };
    let tint_col = if light_canvas {
        Color32::from_rgba_unmultiplied(0xef, 0x44, 0x44, 24)
    } else {
        Color32::from_rgba_unmultiplied(0xef, 0x44, 0x44, 20)
    };
    let pill_bg = if light_canvas {
        Color32::from_rgba_unmultiplied(0xdc, 0x26, 0x26, 236)
    } else {
        Color32::from_rgba_unmultiplied(0xb9, 0x1c, 0x1c, 236)
    };

    // Subtle red tint over the hovered area
    let pts: Vec<Pos2> = face
        .polygon
        .iter()
        .map(|&v| cam.world_to_screen(canvas_rect, v))
        .collect();
    if pts.len() >= 3 {
        draw_filled_polygon(&p, &pts, tint_col);
    }

    let fw = fmax.x - fmin.x;
    let fh = fmax.y - fmin.y;
    let cx = (fmin.x + fmax.x) * 0.5;
    let cy = (fmin.y + fmax.y) * 0.5;
    let font_sz = dims_size.clamp(11.0, 18.0);

    let draw_axis_line = |sa: Pos2, sb: Pos2, is_active: bool, label: String, is_vert: bool| {
        let stroke = if is_active {
            Stroke::new(2.2_f32, active_red)
        } else {
            Stroke::new(1.25_f32, inactive_col)
        };
        draw_dashed_line(&p, sa, sb, stroke, if is_active { 5.0 } else { 3.5 }, 3.5);

        let delta = sb - sa;
        let len_px = delta.length();
        if is_active && len_px > 14.0 {
            let u = delta / len_px;
            let perp = EguiVec2::new(-u.y, u.x);
            let arrow_len = 8.0_f32;
            let arrow_w = 3.2_f32;
            let a_base = sa + u * arrow_len;
            p.add(egui::Shape::convex_polygon(
                vec![sa, a_base + perp * arrow_w, a_base - perp * arrow_w],
                active_red,
                Stroke::NONE,
            ));
            let b_base = sb - u * arrow_len;
            p.add(egui::Shape::convex_polygon(
                vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
                active_red,
                Stroke::NONE,
            ));
        }

        if len_px >= 10.0 {
            if is_active {
                let galley = p.layout_no_wrap(label, FontId::proportional(font_sz), Color32::WHITE);
                let pad = EguiVec2::new(6.0, 2.5);
                let mid = if is_vert {
                    Pos2::new(sa.x + galley.size().x * 0.5 + pad.x + 8.0, (sa.y + sb.y) * 0.5)
                } else {
                    Pos2::new((sa.x + sb.x) * 0.5, sa.y - galley.size().y * 0.5 - pad.y - 6.0)
                };
                let pill = Rect::from_center_size(mid, galley.size() + pad * 2.0);
                p.rect_filled(pill, 4.0, pill_bg);
                p.galley(pill.min + pad, galley, Color32::WHITE);
            } else {
                let pos = if is_vert {
                    Pos2::new(sa.x + 5.0, sa.y + (sb.y - sa.y) * 0.30)
                } else {
                    Pos2::new(sa.x + (sb.x - sa.x) * 0.30, sa.y - 4.0)
                };
                p.text(
                    pos,
                    if is_vert { Align2::LEFT_CENTER } else { Align2::CENTER_BOTTOM },
                    label,
                    FontId::proportional((font_sz * 0.90).max(10.0)),
                    inactive_col,
                );
            }
        }
    };

    // Draw inactive axis first, then active axis on top
    let h_sa = cam.world_to_screen(canvas_rect, Vec2::new(fmin.x, cy));
    let h_sb = cam.world_to_screen(canvas_rect, Vec2::new(fmax.x, cy));
    let v_sa = cam.world_to_screen(canvas_rect, Vec2::new(cx, fmin.y));
    let v_sb = cam.world_to_screen(canvas_rect, Vec2::new(cx, fmax.y));

    if pick_vertical {
        if fw > 0.5 {
            draw_axis_line(h_sa, h_sb, false, format!("{fw:.1} mm"), false);
        }
        if fh > 0.5 {
            draw_axis_line(
                v_sa,
                v_sb,
                true,
                format!("{}: {:.1} mm", picking_axis.label_es(), fh),
                true,
            );
        }
    } else {
        if fh > 0.5 {
            draw_axis_line(v_sa, v_sb, false, format!("{fh:.1} mm"), true);
        }
        if fw > 0.5 {
            draw_axis_line(
                h_sa,
                h_sb,
                true,
                format!("{}: {:.1} mm", picking_axis.label_es(), fw),
                false,
            );
        }
    }
}

/// Shared styled renderer for principal / BASE and manually pinned `Ancho` / `Largo` / `Alto` cotas.
fn draw_styled_param_cota(
    p: &Painter,
    sa: Pos2,
    sb: Pos2,
    ext_a: Option<Pos2>,
    ext_b: Option<Pos2>,
    axis: crate::parametric::DimAxis,
    span_label: &str,
    is_vertical: bool,
    light_canvas: bool,
    dims_size: f32,
) {
    let delta = sb - sa;
    let len_px = delta.length();
    if len_px < 4.0 {
        return;
    }

    let col = param_axis_color(axis, light_canvas);
    let ext_col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 140);
    if let Some(ea) = ext_a {
        draw_dashed_line(p, ea, sa, Stroke::new(1.0_f32, ext_col), 3.0, 3.0);
    }
    if let Some(eb) = ext_b {
        draw_dashed_line(p, eb, sb, Stroke::new(1.0_f32, ext_col), 3.0, 3.0);
    }

    p.line_segment([sa, sb], Stroke::new(1.8_f32, col));

    if len_px > 14.0 {
        let u = delta / len_px;
        let perp = EguiVec2::new(-u.y, u.x);
        let arrow_len = 7.5_f32;
        let arrow_w = 2.9_f32;
        let a_base = sa + u * arrow_len;
        p.add(egui::Shape::convex_polygon(
            vec![sa, a_base + perp * arrow_w, a_base - perp * arrow_w],
            col,
            Stroke::NONE,
        ));
        let b_base = sb - u * arrow_len;
        p.add(egui::Shape::convex_polygon(
            vec![sb, b_base + perp * arrow_w, b_base - perp * arrow_w],
            col,
            Stroke::NONE,
        ));
    }

    let font_sz = dims_size.clamp(11.0, 18.0);
    let badge_bg = if light_canvas {
        Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 224)
    } else {
        Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 224)
    };
    let label = format!("{}: {span_label}", axis.label_es());
    let galley = p.layout_no_wrap(label, FontId::proportional(font_sz), col);
    let pad = EguiVec2::new(5.0, 2.0);
    let label_center = if is_vertical {
        // Offset slightly away from center (38%) so vertical & horizontal labels on the same face never collide
        let y_mid = sa.y + (sb.y - sa.y) * 0.38;
        Pos2::new(sa.x + galley.size().x * 0.5 + pad.x + 6.0, y_mid)
    } else {
        Pos2::new((sa.x + sb.x) * 0.5, sa.y - galley.size().y * 0.5 - pad.y - 4.0)
    };
    let pill = Rect::from_center_size(label_center, galley.size() + pad * 2.0);
    p.rect_filled(pill, 4.0, badge_bg);
    p.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
    p.galley(pill.min + pad, galley, col);
}

/// Computes world-space endpoints, optional extension-line origins, and span in mm for a pinned face axis.
fn param_pin_world_geometry(
    fmin: Vec2,
    fmax: Vec2,
    is_vertical: bool,
    cross_ratio: f64,
) -> Option<(Vec2, Vec2, Option<Vec2>, Option<Vec2>, f64)> {
    let fw = fmax.x - fmin.x;
    let fh = fmax.y - fmin.y;
    if is_vertical {
        if fh <= 0.5 {
            return None;
        }
        let x = fmin.x + fw * cross_ratio;
        let (ext1, ext2) = if x < fmin.x {
            (Some(Vec2::new(fmin.x, fmin.y)), Some(Vec2::new(fmin.x, fmax.y)))
        } else if x > fmax.x {
            (Some(Vec2::new(fmax.x, fmin.y)), Some(Vec2::new(fmax.x, fmax.y)))
        } else {
            (None, None)
        };
        Some((Vec2::new(x, fmin.y), Vec2::new(x, fmax.y), ext1, ext2, fh))
    } else {
        if fw <= 0.5 {
            return None;
        }
        let y = fmin.y + fh * cross_ratio;
        let (ext1, ext2) = if y < fmin.y {
            (Some(Vec2::new(fmin.x, fmin.y)), Some(Vec2::new(fmax.x, fmin.y)))
        } else if y > fmax.y {
            (Some(Vec2::new(fmin.x, fmax.y)), Some(Vec2::new(fmax.x, fmax.y)))
        } else {
            (None, None)
        };
        Some((Vec2::new(fmin.x, y), Vec2::new(fmax.x, y), ext1, ext2, fw))
    }
}

/// Renders the live cota sliding smoothly with the cursor during step 2 (placement) of Ancho / Largo / Alto picking.
pub fn draw_param_axis_place_preview(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    axis: crate::parametric::DimAxis,
    face_centroid: Vec2,
    is_vertical: bool,
    world_mouse: Vec2,
    light_canvas: bool,
    dims_size: f32,
) {
    let Some(fid) = crate::parametric::ParamAxisOverrides::resolve_face_id(planar, face_centroid) else {
        return;
    };
    let Some(face) = planar.faces.iter().find(|f| f.id == fid) else {
        return;
    };
    let Some((fmin, fmax)) = face_poly_bounds(&face.polygon) else {
        return;
    };
    let fw = (fmax.x - fmin.x).max(1e-6);
    let fh = (fmax.y - fmin.y).max(1e-6);
    let cross_ratio = if is_vertical {
        (world_mouse.x - fmin.x) / fw
    } else {
        (world_mouse.y - fmin.y) / fh
    };
    let Some((p1, p2, ext1, ext2, span)) = param_pin_world_geometry(fmin, fmax, is_vertical, cross_ratio) else {
        return;
    };

    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);
    let sa = cam.world_to_screen(canvas_rect, p1);
    let sb = cam.world_to_screen(canvas_rect, p2);
    let ext_a = ext1.map(|e| cam.world_to_screen(canvas_rect, e));
    let ext_b = ext2.map(|e| cam.world_to_screen(canvas_rect, e));
    draw_styled_param_cota(
        &p,
        sa,
        sb,
        ext_a,
        ext_b,
        axis,
        &format!("{span:.1} mm"),
        is_vertical,
        light_canvas,
        dims_size,
    );
}

/// Renders the user-placed cotas for manually assigned Ancho / Largo / Alto axes.
pub fn draw_param_axis_pins(
    painter: &Painter,
    canvas_rect: Rect,
    cam: &Camera2D,
    planar: &PlanarGraph,
    overrides: &crate::parametric::ParamAxisOverrides,
    light_canvas: bool,
    dims_size: f32,
) {
    if overrides.is_empty() {
        return;
    }
    let draw_rect = Rect::from_min_max(
        Pos2::new(canvas_rect.min.x + RULER_SIZE, canvas_rect.min.y + RULER_SIZE),
        canvas_rect.max,
    );
    let p = painter.with_clip_rect(draw_rect);

    for (axis, pin_opt) in overrides.entries() {
        let Some(pin) = pin_opt else { continue; };
        let Some(fid) = crate::parametric::ParamAxisOverrides::resolve_face_id(planar, pin.face_centroid) else {
            continue;
        };
        let Some(face) = planar.faces.iter().find(|f| f.id == fid) else {
            continue;
        };
        let Some((fmin, fmax)) = face_poly_bounds(&face.polygon) else {
            continue;
        };
        let Some((p1, p2, ext1, ext2, span)) =
            param_pin_world_geometry(fmin, fmax, pin.is_vertical, pin.cross_ratio)
        else {
            continue;
        };

        let sa = cam.world_to_screen(canvas_rect, p1);
        let sb = cam.world_to_screen(canvas_rect, p2);
        let ext_a = ext1.map(|e| cam.world_to_screen(canvas_rect, e));
        let ext_b = ext2.map(|e| cam.world_to_screen(canvas_rect, e));
        draw_styled_param_cota(
            &p,
            sa,
            sb,
            ext_a,
            ext_b,
            axis,
            &format!("{span:.1} mm"),
            pin.is_vertical,
            light_canvas,
            dims_size,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paint_item_move_scale_rotate_and_hit_test() {
        let mut item = PaintItem {
            layer: Default::default(),
            kind: PaintItemKind::Rect {
                p1: Vec2::new(10.0, 20.0),
                p2: Vec2::new(50.0, 40.0),
                stroke_mm: 2.0,
                filled: false,
            },
            rgba: [220, 38, 38, 255],
            rotation_deg: 0.0,
        };
        let (c, w, h) = item.unrotated_bounds();
        assert!((c.x - 30.0).abs() < 1e-6 && (c.y - 30.0).abs() < 1e-6);
        assert!((w - 40.0).abs() < 1e-6 && (h - 20.0).abs() < 1e-6);

        // Translate outside any dieline
        item.translate(Vec2::new(200.0, -100.0));
        let (c2, _, _) = item.unrotated_bounds();
        assert!((c2.x - 230.0).abs() < 1e-6 && (c2.y + 70.0).abs() < 1e-6);

        // Rotate 90° around center (230, -70): a point at (230, -52) lies inside rotated 20x40 box!
        item.rotation_deg = 90.0;
        assert!(item.hit_test_world(Vec2::new(230.0, -52.0), 1.0));
        assert!(!item.hit_test_world(Vec2::new(248.0, -70.0), 1.0));

        // Scale cleanly from orig to double size
        let scaled = PaintItem::scaled_from_orig(&item, c2, 80.0, 40.0);
        let (_, sw, sh) = scaled.unrotated_bounds();
        assert!((sw - 80.0).abs() < 1e-6 && (sh - 40.0).abs() < 1e-6);
        assert!((scaled.rotation_deg - 90.0).abs() < 1e-6);
    }

    #[test]
    fn test_photo_3d_preserves_full_2d_resolution_and_bilinear_sampling() {
        let ctx = egui::Context::default();

        // 1. Bilinear sampling check on a 2x1 black-to-white texture
        let raw_2x1 = vec![0, 0, 0, 255, 255, 255, 255, 255];
        let tex_2x1 = ctx.load_texture(
            "t2x1",
            egui::ColorImage::from_rgba_unmultiplied([2, 1], &raw_2x1),
            egui::TextureOptions::LINEAR,
        );
        let photo_2x1 = PhotoLayer {
            illustrator: None,
            texture: tex_2x1,
            orig_w: 2,
            orig_h: 1,
            raw_rgba: raw_2x1.into(),
            center: Vec2::ZERO,
            width_mm: 100.0,
            height_mm: 50.0,
            rotation_deg: 0.0,
            flip_x: false,
            flip_y: false,
            name: "t2x1".into(),
        };
        let mid = photo_2x1.sample_world(Vec2::ZERO).expect("center sample");
        assert!(
            (mid[0] as i32 - 128).abs() <= 1,
            "Expected smooth bilinear midpoint (~128), got {}",
            mid[0]
        );

        // 2. High-res photo (3345x1423) placed inside ArtworkOverlay:
        //    In direct-photo mode, 3D MUST receive exact native 3345x1423 pixels & photo transform!
        let (pw, ph) = (3345usize, 1423usize);
        let hi_rgba = vec![200u8; pw * ph * 4];
        let hi_tex = ctx.load_texture(
            "hi_photo",
            egui::ColorImage::from_rgba_unmultiplied([1, 1], &[200, 200, 200, 255]),
            egui::TextureOptions::LINEAR,
        );
        let photo = PhotoLayer {
            illustrator: None,
            texture: hi_tex,
            orig_w: pw,
            orig_h: ph,
            raw_rgba: hi_rgba.into(),
            center: Vec2::new(120.0, 45.0),
            width_mm: 1128.2,
            height_mm: 480.0,
            rotation_deg: 0.0,
            flip_x: false,
            flip_y: false,
            name: "detergente.jpg".into(),
        };
        let base_tex = ctx.load_texture(
            "art_base",
            egui::ColorImage::from_rgba_unmultiplied([4, 4], &[0u8; 64]),
            egui::TextureOptions::LINEAR,
        );
        let mut art = ArtworkOverlay {
            show_print: true,
            show_notes: true,
            texture: base_tex,
            tex_w: 1026,
            tex_h: 438,
            pixels: vec![0u8; 1026 * 438 * 4],
            base_pixels: vec![0u8; 1026 * 438 * 4],
            board_fill: None,
            photo: Some(photo),
            items: Vec::new(),
            center: Vec2::new(120.0, 45.0),
            width_mm: 1128.2,
            height_mm: 480.0,
            rotation_deg: 0.0,
            flip_x: false,
            flip_y: false,
            multiply: false,
            opacity: 1.0,
            visible: true,
            name: "detergente.jpg".into(),
            pixel_rev: 1,
        };

        assert!(art.uses_direct_photo_3d());
        let (rgba_3d, w_3d, h_3d) = art.effective_3d_rgba();
        assert_eq!((w_3d, h_3d), (3345, 1423));
        assert_eq!(rgba_3d.len(), 3345 * 1423 * 4);
        let xf_3d = art.effective_3d_transform();
        assert!((xf_3d.width_mm - 1128.2).abs() < 1e-6);

        // 3. When a drawn item is added, composite mode upgrades canvas resolution to match photo!
        art.items.push(PaintItem {
            layer: Default::default(),
            kind: PaintItemKind::Rect {
                p1: Vec2::new(0.0, 0.0),
                p2: Vec2::new(50.0, 50.0),
                stroke_mm: 2.0,
                filled: false,
            },
            rgba: [255, 0, 0, 255],
            rotation_deg: 0.0,
        });
        assert!(!art.uses_direct_photo_3d());
        art.ensure_composite_resolution();
        assert!(
            art.tex_w >= 3345 && art.tex_h >= 1423,
            "Composite canvas must upgrade to full photo resolution, got {}x{}",
            art.tex_w,
            art.tex_h
        );
    }
}
