use std::collections::HashSet;

use crate::model::{
    default_dim_color, Dimension, DimensionKind, Document, RegionFill, StrokeKind, TextItem, Vec2,
};

/// Distinct CAD colors for palletization geometry so `planar::is_pallet_segment`
/// excludes pallets cleanly from dieline face detection, 3D folding, and auto-cotas.
pub const PALLET_WOOD_RGB: [u8; 3] = [0xc2, 0x8b, 0x4e];   // #c28b4e Marco exterior del palé (trazo más grueso)
pub const PALLET_SLAT_RGB: [u8; 3] = [0x9a, 0x6b, 0x38];   // #9a6b38 Legacy compatibility
pub const PALLET_BOX_0_RGB: [u8; 3] = [0x06, 0xb6, 0xd4];  // #06b6d4 Cajas/estuches a 0°
pub const PALLET_BOX_90_RGB: [u8; 3] = [0xf5, 0x9e, 0x0b]; // #f59e0b Cajas/estuches giradas 90°
pub const PALLET_SAMPLE_RGB: [u8; 3] = [0x38, 0xbd, 0xf8]; // #38bdf8 Rectángulo de referencia (Ancho × Largo)

const EPS: f64 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalletKind {
    American, // 1200 × 1000 mm (ISO / Universal)
    European, // 1200 × 800 mm (EUR / EPAL)
}

impl PalletKind {
    pub fn label(self) -> &'static str {
        match self {
            PalletKind::American => "Palé Americano",
            PalletKind::European => "Palé Europeo",
        }
    }

    /// Top-down (vista en planta) dimensions `(width_mm, depth_mm)`.
    pub fn dimensions_mm(self) -> (f64, f64) {
        match self {
            PalletKind::American => (1200.0, 1000.0),
            PalletKind::European => (1200.0, 800.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedBox {
    /// Bottom-left X relative to pallet origin (0..pallet_w)
    pub x: f64,
    /// Bottom-left Y relative to pallet origin (0..pallet_l)
    pub y: f64,
    /// Extent along pallet X
    pub w: f64,
    /// Extent along pallet Y
    pub h: f64,
    /// `false` = original (box_w × box_l), `true` = rotated 90° (box_l × box_w)
    pub rotated: bool,
}

#[derive(Debug, Clone)]
pub struct PalletSolution {
    pub kind: PalletKind,
    pub pallet_w: f64,
    pub pallet_l: f64,
    pub box_w: f64,
    pub box_l: f64,
    pub boxes: Vec<PlacedBox>,
    pub count_0: usize,
    pub count_90: usize,
    pub utilization_pct: f64,
    pub variant_index: usize,
    pub variant_total: usize,
    pub variant_name: &'static str,
}

/// Geometry metadata of a pinned ("Fijado") pallet so subsequent pallets are placed cleanly beside it.
#[derive(Debug, Clone)]
pub struct PinnedPallet {
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub group_id: u64,
    pub sample_group_id: Option<u64>,
    pub fill_ids: Vec<u64>,
    pub text_ids: Vec<u64>,
    pub dim_ids: Vec<u64>,
}

/// Result of writing a pallet layout (packed or empty) onto the 2D CAD document.
#[derive(Debug, Clone)]
pub struct PalletDrawResult {
    pub origin_x: f64,
    pub origin_y: f64,
    pub pallet_w: f64,
    pub pallet_l: f64,
    pub pallet_group_id: u64,
    pub sample_group_id: Option<u64>,
    pub fill_ids: Vec<u64>,
    pub text_ids: Vec<u64>,
    pub dim_ids: Vec<u64>,
    pub solution: Option<PalletSolution>,
}

#[inline]
fn fit_count(avail: f64, unit: f64) -> usize {
    if avail + EPS < unit || unit <= 1e-6 {
        0
    } else {
        ((avail + EPS) / unit).floor() as usize
    }
}

fn fill_grid(
    out: &mut Vec<PlacedBox>,
    x0: f64,
    y0: f64,
    rw: f64,
    rl: f64,
    w: f64,
    h: f64,
    rotated: bool,
) {
    let nx = fit_count(rw, w);
    let ny = fit_count(rl, h);
    for ix in 0..nx {
        for iy in 0..ny {
            out.push(PlacedBox {
                x: x0 + (ix as f64) * w,
                y: y0 + (iy as f64) * h,
                w,
                h,
                rotated,
            });
        }
    }
}

#[inline]
fn best_pure_count(rw: f64, rl: f64, bw: f64, bl: f64) -> (usize, bool) {
    let c0 = fit_count(rw, bw) * fit_count(rl, bl);
    let c90 = fit_count(rw, bl) * fit_count(rl, bw);
    if c90 > c0 {
        (c90, true)
    } else {
        (c0, false)
    }
}

fn fill_best_pure(out: &mut Vec<PlacedBox>, x0: f64, y0: f64, rw: f64, rl: f64, bw: f64, bl: f64) {
    let (cnt, rot) = best_pure_count(rw, rl, bw, bl);
    if cnt == 0 {
        return;
    }
    let (w, h) = if rot { (bl, bw) } else { (bw, bl) };
    fill_grid(out, x0, y0, rw, rl, w, h, rot);
}

#[derive(Debug, Clone, Copy)]
enum TwoZoneChoice {
    Pure { rotated: bool },
    HSplit { rows_a: usize, a_rotated: bool },
    VSplit { cols_a: usize, a_rotated: bool },
}

fn best_2zone_plan(rw: f64, rl: f64, bw: f64, bl: f64) -> (usize, bool, TwoZoneChoice) {
    let (pure_c, pure_rot) = best_pure_count(rw, rl, bw, bl);
    let mut best_c = pure_c;
    let mut best_pure = true;
    let mut best_choice = TwoZoneChoice::Pure { rotated: pure_rot };

    let mut consider = |c: usize, is_pure: bool, choice: TwoZoneChoice| {
        if c > best_c || (c == best_c && is_pure && !best_pure) {
            best_c = c;
            best_pure = is_pure;
            best_choice = choice;
        }
    };

    for a_rot in [false, true] {
        let (wa, ha) = if a_rot { (bl, bw) } else { (bw, bl) };
        let nx_a = fit_count(rw, wa);
        let max_ny_a = fit_count(rl, ha);
        if nx_a > 0 && max_ny_a > 0 {
            for k in 1..max_ny_a {
                let used_h = (k as f64) * ha;
                let (top_c, top_rot) = best_pure_count(rw, rl - used_h, bw, bl);
                let tot = k * nx_a + top_c;
                consider(
                    tot,
                    top_c == 0 || top_rot == a_rot,
                    TwoZoneChoice::HSplit {
                        rows_a: k,
                        a_rotated: a_rot,
                    },
                );
            }
        }
    }

    for a_rot in [false, true] {
        let (wa, ha) = if a_rot { (bl, bw) } else { (bw, bl) };
        let ny_a = fit_count(rl, ha);
        let max_nx_a = fit_count(rw, wa);
        if ny_a > 0 && max_nx_a > 0 {
            for k in 1..max_nx_a {
                let used_w = (k as f64) * wa;
                let (right_c, right_rot) = best_pure_count(rw - used_w, rl, bw, bl);
                let tot = k * ny_a + right_c;
                consider(
                    tot,
                    right_c == 0 || right_rot == a_rot,
                    TwoZoneChoice::VSplit {
                        cols_a: k,
                        a_rotated: a_rot,
                    },
                );
            }
        }
    }

    (best_c, best_pure, best_choice)
}

fn materialize_2zone(
    out: &mut Vec<PlacedBox>,
    x0: f64,
    y0: f64,
    rw: f64,
    rl: f64,
    bw: f64,
    bl: f64,
    choice: TwoZoneChoice,
) {
    match choice {
        TwoZoneChoice::Pure { rotated } => {
            let (w, h) = if rotated { (bl, bw) } else { (bw, bl) };
            fill_grid(out, x0, y0, rw, rl, w, h, rotated);
        }
        TwoZoneChoice::HSplit { rows_a, a_rotated } => {
            let (wa, ha) = if a_rotated { (bl, bw) } else { (bw, bl) };
            let used_h = (rows_a as f64) * ha;
            fill_grid(out, x0, y0, rw, used_h, wa, ha, a_rotated);
            fill_best_pure(out, x0, y0 + used_h, rw, rl - used_h, bw, bl);
        }
        TwoZoneChoice::VSplit { cols_a, a_rotated } => {
            let (wa, ha) = if a_rotated { (bl, bw) } else { (bw, bl) };
            let used_w = (cols_a as f64) * wa;
            fill_grid(out, x0, y0, used_w, rl, wa, ha, a_rotated);
            fill_best_pure(out, x0 + used_w, y0, rw - used_w, rl, bw, bl);
        }
    }
}

fn canonical_cuts(limit: f64, a: f64, b: f64) -> Vec<f64> {
    let mut cuts = Vec::new();
    let max_i = fit_count(limit, a).min(40);
    let max_j = fit_count(limit, b).min(40);
    for i in 0..=max_i {
        let base = (i as f64) * a;
        for j in 0..=max_j {
            let v = base + (j as f64) * b;
            if v > EPS && v < limit - EPS {
                cuts.push(v);
            }
        }
    }
    cuts.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
    cuts
}

#[derive(Debug, Clone, Copy)]
struct PinwheelPlan {
    o1: bool,
    o2: bool,
    o3: bool,
    o4: bool,
    w1: f64,
    h1: f64,
    h2: f64,
    w3: f64,
    case_a: bool,
}

fn center_boxes(boxes: &mut [PlacedBox], pw: f64, pl: f64) {
    if boxes.is_empty() {
        return;
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for b in boxes.iter() {
        min_x = min_x.min(b.x);
        max_x = max_x.max(b.x + b.w);
        min_y = min_y.min(b.y);
        max_y = max_y.max(b.y + b.h);
    }
    let used_w = max_x - min_x;
    let used_h = max_y - min_y;
    let shift_x = ((pw - used_w) * 0.5 - min_x).max(-min_x);
    let shift_y = ((pl - used_h) * 0.5 - min_y).max(-min_y);
    for b in boxes.iter_mut() {
        b.x += shift_x;
        b.y += shift_y;
    }
}

fn mirror_boxes(boxes: &[PlacedBox], pw: f64, pl: f64, flip_x: bool, flip_y: bool) -> Vec<PlacedBox> {
    let mut out: Vec<PlacedBox> = boxes
        .iter()
        .map(|b| PlacedBox {
            x: if flip_x { pw - (b.x + b.w) } else { b.x },
            y: if flip_y { pl - (b.y + b.h) } else { b.y },
            w: b.w,
            h: b.h,
            rotated: b.rotated,
        })
        .collect();
    center_boxes(&mut out, pw, pl);
    out
}

/// Canonical geometric signature of a centered layout so duplicate arrangements are filtered out.
fn layout_signature(boxes: &[PlacedBox]) -> Vec<(i64, i64, i64, i64, bool)> {
    let mut sig: Vec<(i64, i64, i64, i64, bool)> = boxes
        .iter()
        .map(|b| {
            (
                (b.x * 2.0).round() as i64,
                (b.y * 2.0).round() as i64,
                (b.w * 2.0).round() as i64,
                (b.h * 2.0).round() as i64,
                b.rotated,
            )
        })
        .collect();
    sig.sort_unstable();
    sig
}

fn boxes_valid(boxes: &[PlacedBox], pw: f64, pl: f64) -> bool {
    use rstar::{primitives::Rectangle, RTree};
    // Test only nearby footprints, especially for dense grids of small boxes.
    // Shrink the search envelope by the same tolerance used for touching sides.
    const TOL: f64 = 0.01;
    let mut placed = RTree::new();
    for a in boxes {
        if ![a.x, a.y, a.w, a.h].iter().all(|v| v.is_finite())
            || a.w <= 2.0 * TOL || a.h <= 2.0 * TOL
            || a.x < -TOL || a.y < -TOL || a.x + a.w > pw + TOL || a.y + a.h > pl + TOL
        {
            return false;
        }
        let interior = rstar::AABB::from_corners(
            [a.x + TOL, a.y + TOL],
            [a.x + a.w - TOL, a.y + a.h - TOL],
        );
        if placed.locate_in_envelope_intersecting(&interior).next().is_some() {
            return false;
        }
        placed.insert(Rectangle::from_corners([a.x, a.y], [a.x + a.w, a.y + a.h]));
    }
    true
}

/// Generates a ranked list of distinct high-count orthogonal mixed-orientation (0° & 90°)
/// layouts for `(kind, box_w, box_l)` so `Recalcular` can cycle through real alternative
/// arrangements (pure 0°, pure 90°, H-split, V-split, 4-zone guillotine, 5-block pinwheel,
/// and mirrored/interlocked variations), always sorted with the maximum box count first!
pub fn solve_pallet_variants(kind: PalletKind, box_w: f64, box_l: f64) -> Vec<PalletSolution> {
    let (pw, pl) = kind.dimensions_mm();
    let bw = box_w.max(0.5);
    let bl = box_l.max(0.5);

    let mut raw_candidates: Vec<(&'static str, bool, Vec<PlacedBox>)> = Vec::new();

    // 1. Pure 0° grid
    {
        let mut v = Vec::new();
        fill_grid(&mut v, 0.0, 0.0, pw, pl, bw, bl, false);
        if !v.is_empty() {
            center_boxes(&mut v, pw, pl);
            raw_candidates.push(("Rejilla 0°", true, v));
        }
    }
    // 2. Pure 90° grid
    {
        let mut v = Vec::new();
        fill_grid(&mut v, 0.0, 0.0, pw, pl, bl, bw, true);
        if !v.is_empty() {
            center_boxes(&mut v, pw, pl);
            raw_candidates.push(("Rejilla 90°", true, v));
        }
    }

    // 3. Best H-split (horizontal strips) & V-split (vertical columns)
    {
        let mut best_h: Option<(usize, TwoZoneChoice)> = None;
        for a_rot in [false, true] {
            let (wa, ha) = if a_rot { (bl, bw) } else { (bw, bl) };
            let nx_a = fit_count(pw, wa);
            let max_ny_a = fit_count(pl, ha);
            if nx_a > 0 && max_ny_a > 0 {
                for k in 1..max_ny_a {
                    let used_h = (k as f64) * ha;
                    let (top_c, _) = best_pure_count(pw, pl - used_h, bw, bl);
                    let tot = k * nx_a + top_c;
                    if best_h.map_or(true, |(bc, _)| tot > bc) {
                        best_h = Some((
                            tot,
                            TwoZoneChoice::HSplit {
                                rows_a: k,
                                a_rotated: a_rot,
                            },
                        ));
                    }
                }
            }
        }
        if let Some((_, ch)) = best_h {
            let mut v = Vec::new();
            materialize_2zone(&mut v, 0.0, 0.0, pw, pl, bw, bl, ch);
            center_boxes(&mut v, pw, pl);
            let mv = mirror_boxes(&v, pw, pl, false, true);
            raw_candidates.push(("Mixto bandas H", false, v));
            raw_candidates.push(("Mixto bandas H (invertido)", false, mv));
        }

        let mut best_v: Option<(usize, TwoZoneChoice)> = None;
        for a_rot in [false, true] {
            let (wa, ha) = if a_rot { (bl, bw) } else { (bw, bl) };
            let ny_a = fit_count(pl, ha);
            let max_nx_a = fit_count(pw, wa);
            if ny_a > 0 && max_nx_a > 0 {
                for k in 1..max_nx_a {
                    let used_w = (k as f64) * wa;
                    let (right_c, _) = best_pure_count(pw - used_w, pl, bw, bl);
                    let tot = k * ny_a + right_c;
                    if best_v.map_or(true, |(bc, _)| tot > bc) {
                        best_v = Some((
                            tot,
                            TwoZoneChoice::VSplit {
                                cols_a: k,
                                a_rotated: a_rot,
                            },
                        ));
                    }
                }
            }
        }
        if let Some((_, ch)) = best_v {
            let mut v = Vec::new();
            materialize_2zone(&mut v, 0.0, 0.0, pw, pl, bw, bl, ch);
            center_boxes(&mut v, pw, pl);
            let mv = mirror_boxes(&v, pw, pl, true, false);
            raw_candidates.push(("Mixto columnas V", false, v));
            raw_candidates.push(("Mixto columnas V (invertido)", false, mv));
        }
    }

    // 4. 3-zone / 4-zone Guillotine cuts along canonical X and Y
    let min_side = bw.min(bl);
    let max_per_side = (pw.max(pl) / min_side).floor() as usize;

    if max_per_side <= 60 {
        let mut best_x: Option<(usize, f64, TwoZoneChoice, TwoZoneChoice)> = None;
        for x in canonical_cuts(pw, bw, bl) {
            let (c_l, _, ch_l) = best_2zone_plan(x, pl, bw, bl);
            let (c_r, _, ch_r) = best_2zone_plan(pw - x, pl, bw, bl);
            let tot = c_l + c_r;
            if best_x.map_or(true, |(bc, _, _, _)| tot > bc) {
                best_x = Some((tot, x, ch_l, ch_r));
            }
        }
        if let Some((_, x, ch_l, ch_r)) = best_x {
            let mut v = Vec::new();
            materialize_2zone(&mut v, 0.0, 0.0, x, pl, bw, bl, ch_l);
            materialize_2zone(&mut v, x, 0.0, pw - x, pl, bw, bl, ch_r);
            center_boxes(&mut v, pw, pl);
            let mx = mirror_boxes(&v, pw, pl, true, false);
            let my = mirror_boxes(&v, pw, pl, false, true);
            raw_candidates.push(("Guillotina X", false, v));
            raw_candidates.push(("Guillotina X (espejo H)", false, mx));
            raw_candidates.push(("Guillotina X (espejo V)", false, my));
        }

        let mut best_y: Option<(usize, f64, TwoZoneChoice, TwoZoneChoice)> = None;
        for y in canonical_cuts(pl, bw, bl) {
            let (c_b, _, ch_b) = best_2zone_plan(pw, y, bw, bl);
            let (c_t, _, ch_t) = best_2zone_plan(pw, pl - y, bw, bl);
            let tot = c_b + c_t;
            if best_y.map_or(true, |(bc, _, _, _)| tot > bc) {
                best_y = Some((tot, y, ch_b, ch_t));
            }
        }
        if let Some((_, y, ch_b, ch_t)) = best_y {
            let mut v = Vec::new();
            materialize_2zone(&mut v, 0.0, 0.0, pw, y, bw, bl, ch_b);
            materialize_2zone(&mut v, 0.0, y, pw, pl - y, bw, bl, ch_t);
            center_boxes(&mut v, pw, pl);
            let mx = mirror_boxes(&v, pw, pl, true, false);
            let my = mirror_boxes(&v, pw, pl, false, true);
            raw_candidates.push(("Guillotina Y", false, v));
            raw_candidates.push(("Guillotina Y (espejo H)", false, mx));
            raw_candidates.push(("Guillotina Y (espejo V)", false, my));
        }
    }

    // 5. 5-Block Pinwheel (non-guillotine interlocking — Steudel / G5) for BOTH parities
    if (bw - bl).abs() > 1e-3 && max_per_side <= 30 {
        for parity in [false, true] {
            let o1 = parity;
            let o2 = !parity;
            let o3 = parity;
            let o4 = !parity;
            let (w1_u, h1_u) = if o1 { (bl, bw) } else { (bw, bl) };
            let (w2_u, h2_u) = if o2 { (bl, bw) } else { (bw, bl) };
            let (w3_u, h3_u) = if o3 { (bl, bw) } else { (bw, bl) };
            let (w4_u, h4_u) = if o4 { (bl, bw) } else { (bw, bl) };

            let max_nx1 = fit_count(pw, w1_u).min(18);
            let max_ny1 = fit_count(pl, h1_u).min(18);
            let max_ny2 = fit_count(pl, h2_u).min(18);
            let max_nx3 = fit_count(pw, w3_u).min(18);

            let mut best_p: Option<(usize, PinwheelPlan)> = None;

            for nx1 in 1..=max_nx1 {
                let w1 = (nx1 as f64) * w1_u;
                let nx2 = fit_count(pw - w1, w2_u);
                if nx2 == 0 {
                    continue;
                }
                for ny1 in 1..=max_ny1 {
                    let h1 = (ny1 as f64) * h1_u;
                    let c1 = nx1 * ny1;
                    let ny4 = fit_count(pl - h1, h4_u);
                    for ny2 in 1..=max_ny2 {
                        let h2 = (ny2 as f64) * h2_u;
                        let c2 = nx2 * ny2;
                        let ny3 = fit_count(pl - h2, h3_u);
                        if ny3 == 0 {
                            continue;
                        }
                        if h1 >= h2 - EPS {
                            let lim_nx3 = fit_count(pw - w1, w3_u).min(max_nx3);
                            for nx3 in 1..=lim_nx3 {
                                let w3 = (nx3 as f64) * w3_u;
                                let c3 = nx3 * ny3;
                                let nx4 = fit_count(pw - w3, w4_u);
                                let c4 = nx4 * ny4;
                                let cw = (pw - w3) - w1;
                                let ch = h1 - h2;
                                let c5 = if cw > EPS && ch > EPS {
                                    best_pure_count(cw, ch, bw, bl).0
                                } else {
                                    0
                                };
                                let tot = c1 + c2 + c3 + c4 + c5;
                                if best_p.map_or(true, |(bc, _)| tot > bc) {
                                    best_p = Some((
                                        tot,
                                        PinwheelPlan {
                                            o1,
                                            o2,
                                            o3,
                                            o4,
                                            w1,
                                            h1,
                                            h2,
                                            w3,
                                            case_a: true,
                                        },
                                    ));
                                }
                            }
                        } else {
                            let min_w3 = (pw - w1).max(0.0);
                            let start_nx3 = ((min_w3 - EPS) / w3_u).ceil().max(1.0) as usize;
                            for nx3 in start_nx3..=max_nx3 {
                                let w3 = (nx3 as f64) * w3_u;
                                if w3 > pw + EPS {
                                    break;
                                }
                                let c3 = nx3 * ny3;
                                let w4_avail = (pw - w3).max(0.0);
                                let nx4 = fit_count(w4_avail, w4_u);
                                let c4 = nx4 * ny4;
                                let cw = w1 - w4_avail;
                                let ch = h2 - h1;
                                let c5 = if cw > EPS && ch > EPS {
                                    best_pure_count(cw, ch, bw, bl).0
                                } else {
                                    0
                                };
                                let tot = c1 + c2 + c3 + c4 + c5;
                                if best_p.map_or(true, |(bc, _)| tot > bc) {
                                    best_p = Some((
                                        tot,
                                        PinwheelPlan {
                                            o1,
                                            o2,
                                            o3,
                                            o4,
                                            w1,
                                            h1,
                                            h2,
                                            w3,
                                            case_a: false,
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            if let Some((_, pp)) = best_p {
                let mut v = Vec::new();
                fill_grid(&mut v, 0.0, 0.0, pp.w1, pp.h1, w1_u, h1_u, pp.o1);
                fill_grid(&mut v, pp.w1, 0.0, pw - pp.w1, pp.h2, w2_u, h2_u, pp.o2);
                fill_grid(&mut v, pw - pp.w3, pp.h2, pp.w3, pl - pp.h2, w3_u, h3_u, pp.o3);
                fill_grid(&mut v, 0.0, pp.h1, pw - pp.w3, pl - pp.h1, w4_u, h4_u, pp.o4);
                if pp.case_a {
                    let cw = (pw - pp.w3) - pp.w1;
                    let ch = pp.h1 - pp.h2;
                    if cw > EPS && ch > EPS {
                        fill_best_pure(&mut v, pp.w1, pp.h2, cw, ch, bw, bl);
                    }
                } else {
                    let x_left = (pw - pp.w3).max(0.0);
                    let cw = pp.w1 - x_left;
                    let ch = pp.h2 - pp.h1;
                    if cw > EPS && ch > EPS {
                        fill_best_pure(&mut v, x_left, pp.h1, cw, ch, bw, bl);
                    }
                }
                center_boxes(&mut v, pw, pl);
                let mx = mirror_boxes(&v, pw, pl, true, false);
                raw_candidates.push((
                    if parity { "Molinillo B" } else { "Molinillo A" },
                    false,
                    v,
                ));
                raw_candidates.push((
                    if parity { "Molinillo B (espejo)" } else { "Molinillo A (espejo)" },
                    false,
                    mx,
                ));
            }
        }
    }

    // Filter valid, deduplicate by exact geometric layout, and sort best-count first!
    let mut seen: HashSet<Vec<(i64, i64, i64, i64, bool)>> = HashSet::new();
    let mut unique: Vec<(&'static str, bool, Vec<PlacedBox>)> = Vec::new();
    for (name, is_pure, boxes) in raw_candidates {
        if !boxes_valid(&boxes, pw, pl) {
            continue;
        }
        let sig = layout_signature(&boxes);
        if seen.insert(sig) {
            unique.push((name, is_pure, boxes));
        }
    }

    // Sort: highest box count first; tie-breaker prefers pure grid first, then balanced mix
    unique.sort_by(|a, b| {
        b.2.len()
            .cmp(&a.2.len())
            .then_with(|| b.1.cmp(&a.1))
    });

    // Keep all layouts matching the optimal count, PLUS up to 3 runner-up distinct layouts
    // (within >= 85% of best count) so Recalcular always gives meaningful alternative options!
    let best_n = unique.first().map(|x| x.2.len()).unwrap_or(0);
    let min_keep = ((best_n as f64) * 0.85).floor() as usize;
    let mut kept: Vec<(&'static str, Vec<PlacedBox>)> = Vec::new();
    let mut runner_ups = 0usize;
    for (name, _, boxes) in unique {
        if boxes.len() == best_n {
            kept.push((name, boxes));
        } else if boxes.len() >= min_keep && runner_ups < 3 && kept.len() < 8 {
            kept.push((name, boxes));
            runner_ups += 1;
        }
        if kept.len() >= 10 {
            break;
        }
    }

    if kept.is_empty() {
        kept.push(("Sin cabida", Vec::new()));
    }

    let total_variants = kept.len();
    kept.into_iter()
        .enumerate()
        .map(|(idx, (name, boxes))| {
            let count_0 = boxes.iter().filter(|b| !b.rotated).count();
            let count_90 = boxes.iter().filter(|b| b.rotated).count();
            let utilization_pct = if pw * pl > 1.0 {
                (((boxes.len() as f64) * bw * bl) / (pw * pl) * 100.0).min(100.0)
            } else {
                0.0
            };
            PalletSolution {
                kind,
                pallet_w: pw,
                pallet_l: pl,
                box_w: bw,
                box_l: bl,
                boxes,
                count_0,
                count_90,
                utilization_pct,
                variant_index: idx,
                variant_total: total_variants,
                variant_name: name,
            }
        })
        .collect()
}

/// Computes the #1 optimal (or `variant_idx`-th alternative) pallet layout.
pub fn solve_optimal_pallet_variant(
    kind: PalletKind,
    box_w: f64,
    box_l: f64,
    variant_idx: usize,
) -> PalletSolution {
    let mut variants = solve_pallet_variants(kind, box_w, box_l);
    let idx = variant_idx % variants.len().max(1);
    variants.swap_remove(idx)
}

#[cfg(test)]
pub fn solve_optimal_pallet(kind: PalletKind, box_w: f64, box_l: f64) -> PalletSolution {
    solve_optimal_pallet_variant(kind, box_w, box_l, 0)
}

fn push_rect_segments(
    doc: &mut Document,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    rgb: [u8; 3],
    group_id: u64,
) {
    let pts = [
        Vec2::new(x0, y0),
        Vec2::new(x1, y0),
        Vec2::new(x1, y1),
        Vec2::new(x0, y1),
    ];
    for i in 0..4 {
        doc.add_segment(
            pts[i],
            pts[(i + 1) % 4],
            StrokeKind::Cut,
            Some(rgb),
            Some(group_id),
        );
    }
}

fn push_rect_fill(
    doc: &mut Document,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    color: [u8; 4],
    fill_ids: &mut Vec<u64>,
) {
    let id = doc.alloc_id();
    doc.fills.push(RegionFill {
        id,
        polygon: vec![
            Vec2::new(x0, y0),
            Vec2::new(x1, y0),
            Vec2::new(x1, y1),
            Vec2::new(x0, y1),
        ],
        color,
    });
    fill_ids.push(id);
}

fn push_linear_dim(
    doc: &mut Document,
    p1: Vec2,
    p2: Vec2,
    offset: Vec2,
    label: String,
    dim_ids: &mut Vec<u64>,
) {
    let id = doc.alloc_id();
    doc.dimensions.push(Dimension {
        id,
        p1,
        p2,
        label,
        offset,
        text_pos: None,
        color: default_dim_color(),
        kind: DimensionKind::Linear,
        text_scale: 1.15,
        arrow_scale: 1.1,
        ext_scale: 1.0,
    });
    dim_ids.push(id);
}

/// Removes ONLY the specified pallet instance (active or pinned) from `doc`,
/// leaving all other pinned pallets and user drawings completely untouched.
pub fn clear_pallet_instance_from_doc(
    doc: &mut Document,
    pallet_group_id: Option<u64>,
    sample_group_id: Option<u64>,
    fill_ids: &[u64],
    text_ids: &[u64],
    dim_ids: &[u64],
) {
    if pallet_group_id.is_some() || sample_group_id.is_some() {
        doc.segments.retain(|s| {
            if pallet_group_id.is_some() && s.group_id == pallet_group_id {
                return false;
            }
            if sample_group_id.is_some() && s.group_id == sample_group_id {
                return false;
            }
            true
        });
    }
    if !fill_ids.is_empty() {
        doc.fills.retain(|f| !fill_ids.contains(&f.id));
    }
    if !text_ids.is_empty() {
        doc.texts.retain(|t| !text_ids.contains(&t.id));
    }
    if !dim_ids.is_empty() {
        doc.dimensions.retain(|d| !dim_ids.contains(&d.id));
    }
    doc.mark_changed();
}

/// Computes the placement `(origin_x, origin_y, has_pinned_left)` for a new pallet of size `(pw, pl)`:
/// - ALWAYS strictly BELOW all user drawings (non-pallet segments in `doc`).
/// - If there are pinned pallets (`pinned`), places the new pallet cleanly to the RIGHT of the rightmost
///   pinned pallet, aligned along the same top edge (and still below all user drawings!).
fn compute_pallet_origin(
    doc: &Document,
    pw: f64,
    pl: f64,
    pinned: &[PinnedPallet],
) -> (f64, f64, bool) {
    // 1. Scan ALL non-pallet segments (troquel + any extra user drawings + dieboard)
    let mut user_min_x = f64::INFINITY;
    let mut user_max_x = f64::NEG_INFINITY;
    let mut user_min_y = f64::INFINITY;
    for s in &doc.segments {
        if crate::planar::is_pallet_segment(s) {
            continue;
        }
        user_min_x = user_min_x.min(s.p1.x).min(s.p2.x);
        user_max_x = user_max_x.max(s.p1.x).max(s.p2.x);
        user_min_y = user_min_y.min(s.p1.y).min(s.p2.y);
    }

    // Generous clearance below ALL user drawings (space for top horizontal dimension + breathing room)
    let clearance_below_user = 120.0;
    let max_allowed_top_y = if user_min_y.is_finite() {
        user_min_y - clearance_below_user
    } else {
        pl * 0.5
    };

    if !pinned.is_empty() {
        // Place immediately to the right of the rightmost pinned pallet, aligned at top edge
        let mut right_edge = f64::NEG_INFINITY;
        let mut top_edge = f64::INFINITY;
        for pp in pinned {
            right_edge = right_edge.max(pp.origin_x + pp.width);
            top_edge = top_edge.min(pp.origin_y + pp.height);
        }
        let aligned_top_y = top_edge.min(max_allowed_top_y);
        // 160 mm horizontal gap leaves room for the pinned pallet's right-side vertical dimension
        let origin_x = right_edge + 160.0;
        let origin_y = aligned_top_y - pl;
        (origin_x, origin_y, true)
    } else if user_min_x.is_finite() && user_max_x.is_finite() {
        let cx = 0.5 * (user_min_x + user_max_x);
        (cx - pw * 0.5, max_allowed_top_y - pl, false)
    } else {
        (-pw * 0.5, -pl * 0.5, false)
    }
}

/// Draws ONLY the empty pallet perimeter rectangle (clean thicker border, NO planks)
/// with automatic dimensions on both axes (`1200 × 1000` or `1200 × 800`), placed below all user drawings
/// (or right beside any pinned pallet).
#[allow(clippy::too_many_arguments)]
pub fn draw_empty_pallet_on_doc(
    doc: &mut Document,
    kind: PalletKind,
    pinned: &[PinnedPallet],
    old_pallet_group: Option<u64>,
    old_sample_group: Option<u64>,
    old_fill_ids: &[u64],
    old_text_ids: &[u64],
    old_dim_ids: &[u64],
) -> PalletDrawResult {
    clear_pallet_instance_from_doc(
        doc,
        old_pallet_group,
        old_sample_group,
        old_fill_ids,
        old_text_ids,
        old_dim_ids,
    );

    let (pw, pl) = kind.dimensions_mm();
    let (origin_x, origin_y, _) = compute_pallet_origin(doc, pw, pl, pinned);

    let pallet_group_id = doc.alloc_id();
    let mut text_ids = Vec::new();
    let mut dim_ids = Vec::new();

    // Clean thicker outer border ONLY (no wooden planks!)
    push_rect_segments(
        doc,
        origin_x,
        origin_y,
        origin_x + pw,
        origin_y + pl,
        PALLET_WOOD_RGB,
        pallet_group_id,
    );

    // Automatic dimensions on both axes of the pallet
    push_linear_dim(
        doc,
        Vec2::new(origin_x, origin_y + pl),
        Vec2::new(origin_x + pw, origin_y + pl),
        Vec2::new(0.0, 34.0),
        format!("{pw:.0} mm"),
        &mut dim_ids,
    );
    push_linear_dim(
        doc,
        Vec2::new(origin_x + pw, origin_y),
        Vec2::new(origin_x + pw, origin_y + pl),
        Vec2::new(38.0, 0.0),
        format!("{pl:.0} mm"),
        &mut dim_ids,
    );

    let t1_id = doc.alloc_id();
    doc.texts.push(TextItem {
        id: t1_id,
        pos: Vec2::new(origin_x + pw * 0.5, origin_y - 34.0),
        content: format!("{} ({pw:.0} × {pl:.0} mm)", kind.label()),
        size_mm: 24.0,
        color: PALLET_WOOD_RGB,
    });
    text_ids.push(t1_id);

    doc.mark_changed();

    PalletDrawResult {
        origin_x,
        origin_y,
        pallet_w: pw,
        pallet_l: pl,
        pallet_group_id,
        sample_group_id: None,
        fill_ids: Vec::new(),
        text_ids,
        dim_ids,
        solution: None,
    }
}

/// Draws the top-down (vista en planta / cenital) pallet below all user designs (or beside any pinned pallet):
/// - Clean thicker outer perimeter border ONLY (no planks!)
/// - Reference rectangle with the box's `Ancho × Largo`
/// - Optimally packed boxes (0° in cyan, 90° rotated in amber) using `variant_idx`
/// - Automatic CAD dimensions on BOTH axes measuring the exact total span of the packed boxes!
#[allow(clippy::too_many_arguments)]
pub fn draw_pallet_layout_on_doc(
    doc: &mut Document,
    kind: PalletKind,
    box_w: f64,
    box_l: f64,
    variant_idx: usize,
    pinned: &[PinnedPallet],
    old_pallet_group: Option<u64>,
    old_sample_group: Option<u64>,
    old_fill_ids: &[u64],
    old_text_ids: &[u64],
    old_dim_ids: &[u64],
) -> PalletDrawResult {
    clear_pallet_instance_from_doc(
        doc,
        old_pallet_group,
        old_sample_group,
        old_fill_ids,
        old_text_ids,
        old_dim_ids,
    );

    let solution = solve_optimal_pallet_variant(kind, box_w, box_l, variant_idx);
    let pw = solution.pallet_w;
    let pl = solution.pallet_l;
    let (origin_x, origin_y, has_pinned_left) = compute_pallet_origin(doc, pw, pl, pinned);

    let pallet_group_id = doc.alloc_id();
    let sample_group_id = doc.alloc_id();
    let mut fill_ids = Vec::new();
    let mut text_ids = Vec::new();
    let mut dim_ids = Vec::new();

    // 1. Clean outer pallet vector rectangle ONLY (no wooden planks — rendered thicker in renderer_2d)
    push_rect_segments(
        doc,
        origin_x,
        origin_y,
        origin_x + pw,
        origin_y + pl,
        PALLET_WOOD_RGB,
        pallet_group_id,
    );

    // 2. Packed boxes (0° in cyan, 90° rotated in amber) + compute exact total span of packed boxes
    let mut bmin_x = f64::INFINITY;
    let mut bmax_x = f64::NEG_INFINITY;
    let mut bmin_y = f64::INFINITY;
    let mut bmax_y = f64::NEG_INFINITY;

    for b in &solution.boxes {
        let x0 = origin_x + b.x;
        let y0 = origin_y + b.y;
        let x1 = x0 + b.w;
        let y1 = y0 + b.h;
        bmin_x = bmin_x.min(x0);
        bmax_x = bmax_x.max(x1);
        bmin_y = bmin_y.min(y0);
        bmax_y = bmax_y.max(y1);

        let (stroke_rgb, fill_rgba) = if b.rotated {
            (PALLET_BOX_90_RGB, [0xf5, 0x9e, 0x0b, 38])
        } else {
            (PALLET_BOX_0_RGB, [0x06, 0xb6, 0xd4, 34])
        };
        push_rect_fill(doc, x0, y0, x1, y1, fill_rgba, &mut fill_ids);
        push_rect_segments(doc, x0, y0, x1, y1, stroke_rgb, pallet_group_id);
    }

    // 3. Automatic CAD dimensions on BOTH axes for the TOTAL extent of the boxes packed on the pallet!
    if bmin_x.is_finite() && bmax_x > bmin_x + 0.5 && bmax_y > bmin_y + 0.5 {
        let total_boxes_w = bmax_x - bmin_x;
        let total_boxes_h = bmax_y - bmin_y;
        // Top horizontal dimension: exact total X span of packed boxes
        let top_off = (origin_y + pl - bmax_y).max(0.0) + 34.0;
        push_linear_dim(
            doc,
            Vec2::new(bmin_x, bmax_y),
            Vec2::new(bmax_x, bmax_y),
            Vec2::new(0.0, top_off),
            format!("{total_boxes_w:.1} mm"),
            &mut dim_ids,
        );
        // Right vertical dimension: exact total Y span of packed boxes
        let right_off = (origin_x + pw - bmax_x).max(0.0) + 42.0;
        push_linear_dim(
            doc,
            Vec2::new(bmax_x, bmin_y),
            Vec2::new(bmax_x, bmax_y),
            Vec2::new(right_off, 0.0),
            format!("{total_boxes_h:.1} mm"),
            &mut dim_ids,
        );
    }

    // 4. Reference rectangle (Ancho × Largo): placed to the left of first pallet,
    //    or cleanly to the right (past vertical dim) when placed beside a pinned pallet!
    let (sx0, sx1) = if has_pinned_left {
        let left_x = origin_x + pw + 125.0;
        (left_x, left_x + solution.box_w)
    } else {
        let right_x = origin_x - 60.0;
        (right_x - solution.box_w, right_x)
    };
    let sy0 = origin_y + (pl - solution.box_l) * 0.5;
    let sy1 = sy0 + solution.box_l;
    push_rect_fill(
        doc,
        sx0,
        sy0,
        sx1,
        sy1,
        [0x38, 0xbd, 0xf8, 30],
        &mut fill_ids,
    );
    push_rect_segments(doc, sx0, sy0, sx1, sy1, PALLET_SAMPLE_RGB, sample_group_id);

    // 5. Crisp CAD annotations (pallet summary & reference box size)
    let orient_detail = match (solution.count_0, solution.count_90) {
        (c0, 0) => format!("{c0} a 0°"),
        (0, c90) => format!("{c90} a 90°"),
        (c0, c90) => format!("{c0} a 0° + {c90} a 90°"),
    };
    let header_txt = format!(
        "{} ({:.0} × {:.0} mm) · {} uds/capa ({}) · {:.1}%",
        kind.label(),
        pw,
        pl,
        solution.boxes.len(),
        orient_detail,
        solution.utilization_pct
    );
    let t1_id = doc.alloc_id();
    doc.texts.push(TextItem {
        id: t1_id,
        pos: Vec2::new(origin_x + pw * 0.5, origin_y - 34.0),
        content: header_txt,
        size_mm: 24.0,
        color: PALLET_WOOD_RGB,
    });
    text_ids.push(t1_id);

    let sample_txt = format!(
        "Estuche/Caja: {:.1} × {:.1} mm",
        solution.box_w, solution.box_l
    );
    let t2_id = doc.alloc_id();
    doc.texts.push(TextItem {
        id: t2_id,
        pos: Vec2::new(0.5 * (sx0 + sx1), sy0 - 24.0),
        content: sample_txt,
        size_mm: 18.0,
        color: PALLET_SAMPLE_RGB,
    });
    text_ids.push(t2_id);

    doc.mark_changed();

    PalletDrawResult {
        origin_x,
        origin_y,
        pallet_w: pw,
        pallet_l: pl,
        pallet_group_id,
        sample_group_id: Some(sample_group_id),
        fill_ids,
        text_ids,
        dim_ids,
        solution: Some(solution),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_packing(sol: &PalletSolution) {
        for (i, a) in sol.boxes.iter().enumerate() {
            assert!(
                a.x >= -1e-3 && a.y >= -1e-3 && a.x + a.w <= sol.pallet_w + 1e-3 && a.y + a.h <= sol.pallet_l + 1e-3,
                "Box {i} out of pallet bounds: {a:?} on {}x{}",
                sol.pallet_w,
                sol.pallet_l
            );
            for (j, b) in sol.boxes.iter().enumerate().skip(i + 1) {
                let overlap_x = a.x + a.w > b.x + 1e-3 && b.x + b.w > a.x + 1e-3;
                let overlap_y = a.y + a.h > b.y + 1e-3 && b.y + b.h > a.y + 1e-3;
                assert!(
                    !(overlap_x && overlap_y),
                    "Boxes {i} ({a:?}) and {j} ({b:?}) overlap!"
                );
            }
        }
    }

    #[test]
    fn dense_grid_checks_last_box_without_missing_collisions() {
        let mut boxes = Vec::new();
        fill_grid(&mut boxes, 0.0, 0.0, 1200.0, 800.0, 10.0, 10.0, false);
        assert_eq!(boxes.len(), 9600);
        assert!(boxes_valid(&boxes, 1200.0, 800.0));
        boxes.last_mut().unwrap().x -= 0.2;
        assert!(!boxes_valid(&boxes, 1200.0, 800.0));
    }

    #[test]
    fn euro_pallet_exact_grid_300x200() {
        let sol = solve_optimal_pallet(PalletKind::European, 300.0, 200.0);
        assert_valid_packing(&sol);
        assert_eq!(sol.boxes.len(), 16);
        assert!((sol.utilization_pct - 100.0).abs() < 0.05);
    }

    #[test]
    fn mixed_0_and_90_beats_pure_orientations_on_euro() {
        let sol = solve_optimal_pallet(PalletKind::European, 340.0, 220.0);
        assert_valid_packing(&sol);
        assert!(sol.boxes.len() >= 11, "Expected >=11 mixed boxes, got {}", sol.boxes.len());
        assert!(sol.count_0 > 0 && sol.count_90 > 0, "Should mix 0° and 90° boxes");
    }

    #[test]
    fn mixed_0_and_90_beats_pure_orientations_on_american() {
        let sol = solve_optimal_pallet(PalletKind::American, 320.0, 210.0);
        assert_valid_packing(&sol);
        assert!(sol.boxes.len() >= 16, "Expected >=16 mixed boxes, got {}", sol.boxes.len());
        assert!(sol.count_0 > 0 && sol.count_90 > 0, "Should mix 0° and 90° boxes");
    }

    #[test]
    fn recalculate_produces_multiple_valid_variants() {
        let variants = solve_pallet_variants(PalletKind::European, 340.0, 220.0);
        assert!(variants.len() >= 2, "Expected multiple distinct variants for Recalcular");
        for v in &variants {
            assert_valid_packing(v);
        }
    }

    #[test]
    fn pallet_always_below_all_drawings_with_auto_dims_and_pinning_side_by_side() {
        let mut doc = Document::new();
        // Drawing 1 at y in [0, 150]
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(200.0, 0.0), Vec2::new(200.0, 150.0), StrokeKind::Cut, None, None);
        // Drawing 2 much lower at y = -300
        doc.add_segment(Vec2::new(-50.0, -300.0), Vec2::new(100.0, -300.0), StrokeKind::Cut, None, None);

        // 1. Draw American pallet -> MUST be below y = -300 AND have 2 auto dimensions for total boxes
        let r1 = draw_pallet_layout_on_doc(
            &mut doc,
            PalletKind::American,
            320.0,
            210.0,
            0,
            &[],
            None,
            None,
            &[],
            &[],
            &[],
        );
        assert!(r1.origin_y + r1.pallet_l < -300.0, "Pallet must be strictly below ALL user drawings");
        assert_eq!(r1.dim_ids.len(), 2, "Must auto-dimension both X and Y total spans of packed boxes");

        // 2. Pin American pallet and draw European pallet right beside it!
        let pinned = vec![PinnedPallet {
            origin_x: r1.origin_x,
            origin_y: r1.origin_y,
            width: r1.pallet_w,
            height: r1.pallet_l,
            group_id: r1.pallet_group_id,
            sample_group_id: r1.sample_group_id,
            fill_ids: r1.fill_ids.clone(),
            text_ids: r1.text_ids.clone(),
            dim_ids: r1.dim_ids.clone(),
        }];
        let r2 = draw_pallet_layout_on_doc(
            &mut doc,
            PalletKind::European,
            320.0,
            210.0,
            0,
            &pinned,
            None,
            None,
            &[],
            &[],
            &[],
        );
        assert!(
            r2.origin_x > r1.origin_x + r1.pallet_w + 50.0,
            "Second pallet must be drawn right beside the pinned pallet"
        );
        assert_eq!(doc.dimensions.len(), 4, "Both pallets keep their 2 auto-dimensions");

        // 3. Empty pallet mode works and draws ONLY outer border (4 segments) + 2 dims
        let r3 = draw_empty_pallet_on_doc(
            &mut doc,
            PalletKind::European,
            &pinned,
            Some(r2.pallet_group_id),
            r2.sample_group_id,
            &r2.fill_ids,
            &r2.text_ids,
            &r2.dim_ids,
        );
        let empty_segs = doc.segments.iter().filter(|s| s.group_id == Some(r3.pallet_group_id)).count();
        assert_eq!(empty_segs, 4, "Empty pallet must draw ONLY the 4 perimeter segments (no planks)");
        assert_eq!(r3.dim_ids.len(), 2);
        assert!(r3.fill_ids.is_empty());
    }
}
