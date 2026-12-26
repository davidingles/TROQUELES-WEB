mod curves;
mod layout;
mod lock;
use lock::FrontLock;
use crate::model::{
    Document,
    StrokeKind::{Cut, Fold},
    Vec2,
};
use egui::{self, pos2, vec2, Color32, Rect, Ui};
use layout::Layout;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum End {
    Tuck,
    Seal,
    Open,
    Snap,
    Auto,
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Carton {
    imported_top: bool,
    imported_base: bool,
    ear: usize,
    top_drop: f64,
    front_offset: f64,
    bottom_drop: f64,
    front_lock: FrontLock,
    // Pre-arc projects must still match their original cuts when edited.
    #[serde(default)]
    snap_arcs: bool,
    // Distinguish the old staggered bottom when reopening saved drawings.
    #[serde(default)]
    continuous_root: bool,
    latch: bool,
    latch_x: f64,
    latch_y: f64,
    latch_offset: f64,
    latch_radius: f64,
    faces: [f64; 4],
    height: f64,
    top: End,
    central: bool,
    base: End,
    base_central: bool,
    tongue: f64,
    round: bool,
    tongue_radius: f64,
    gap: f64,
    second_style: bool,
    snap_swap: bool,
    snap_scale: f64,
    reinforced: bool,
    angled: bool,
    short: bool,
    round_lock: bool,
    straight: bool,
    glue: f64,
    bevel: f64,
    inset: f64,
    inset_bottom: f64,
}

impl Default for Carton {
    fn default() -> Self {
        Self {
            imported_top: false,
            imported_base: false,
            ear: 4,
            top_drop: 0.,
            front_offset: 0.,
            bottom_drop: 0.,
            front_lock: FrontLock::default(),
            snap_arcs: true,
            continuous_root: true,
            latch: false,
            latch_x: 9.,
            latch_y: 2.,
            latch_offset: 0.,
            latch_radius: 1.,
            faces: [120., 60., 120., 60.],
            height: 160.,
            top: End::Tuck,
            central: false,
            base: End::Snap,
            base_central: true,
            tongue: 18.,
            round: true,
            tongue_radius: 12.,
            gap: 1.,
            second_style: false,
            snap_swap: false,
            snap_scale: 1.,
            reinforced: false,
            angled: false,
            short: false,
            round_lock: true,
            straight: false,
            glue: 15.,
            bevel: 4.,
            inset: 0.,
            inset_bottom: 0.,
        }
    }
}

// Coordinates along a panel and out from its hinge. The same profile serves both ends.
struct Panel<'a> {
    doc: &'a mut Document,
    origin: Vec2,
    sign: f64,
    width: f64,
}
impl Panel<'_> {
    fn point(&self, x: f64, y: f64) -> Vec2 {
        self.origin.add(Vec2::new(x, self.sign * y))
    }
    fn fold(&mut self, x: f64, y: f64, u: f64, v: f64) {
        self.doc
            .add_segment(self.point(x, y), self.point(u, v), Fold, None, None);
    }
    fn cut(&mut self, path: &[(f64, f64)]) {
        for pair in path.windows(2) {
            let [(x, y), (u, v)] = [pair[0], pair[1]];
            self.doc
                .add_segment(self.point(x, y), self.point(u, v), Cut, None, None);
        }
    }
    fn tongue(
        &mut self,
        a: f64,
        b: f64,
        y: f64,
        h: f64,
        rounded: bool,
        radius: f64,
        split_y: f64,
    ) {
        let split = split_y.clamp(0., (h - 0.5).max(0.));
        let r = if rounded {
            radius.clamp(0., (h - split).min((b - a) * 0.49))
        } else {
            0.
        };
        if r <= 0.05 {
            let mut path = vec![(a, y)];
            if split > 0.05 {
                path.push((a, y + split));
            }
            path.push((a, y + h));
            path.push((b, y + h));
            if split > 0.05 {
                path.push((b, y + split));
            }
            path.push((b, y));
            self.cut(&path);
            return;
        }
        let mut path = vec![(a, y)];
        if split > 0.05 && split < h - r - 0.05 {
            path.push((a, y + split));
        }
        let arc_steps = ((std::f64::consts::FRAC_PI_2 * r / 0.12).floor() as usize).clamp(1, 8);
        for (center, start) in [(a + r, 2.), (b - r, 1.)] {
            for i in 0..=arc_steps {
                let t = (start - i as f64 / arc_steps as f64) * std::f64::consts::FRAC_PI_2;
                path.push((center + r * t.cos(), y + h - r + r * t.sin()));
            }
        }
        if split > 0.05 && split < h - r - 0.05 {
            path.push((b, y + split));
        }
        path.push((b, y));
        self.curved_cut(&path, &[(a+r, y+h-r, r), (b-r, y+h-r, r)]);
    }

    fn push_arc(
        path: &mut Vec<(f64, f64)>,
        cx: f64,
        cy: f64,
        r: f64,
        start: f64,
        end: f64,
        steps: usize,
    ) {
        let arc_len = r * (end - start).abs();
        let max_safe = ((arc_len / 0.12).floor() as usize).max(1);
        let steps = steps.max(1).min(max_safe);
        for i in 0..=steps {
            let t = start + (end - start) * (i as f64 / steps as f64);
            let pt = (cx + r * t.cos(), cy + r * t.sin());
            if path
                .last()
                .map_or(true, |&(px, py)| (px - pt.0).hypot(py - pt.1) > 0.055)
            {
                path.push(pt);
            }
        }
        let end_pt = (cx + r * end.cos(), cy + r * end.sin());
        if let Some(last) = path.last_mut() {
            if (last.0 - end_pt.0).hypot(last.1 - end_pt.1) < 0.055 {
                *last = end_pt;
            } else {
                path.push(end_pt);
            }
        }
    }

    // A circular relief from the fold intersection to the tangent point
    // of the sloping cut. Both sides of the joint use the same centre.
    fn root_arc(x: f64, y: f64, radius: f64) -> Vec<(f64, f64)> {
        let mut path = vec![(0., 0.)];
        let angle = (y-radius).atan2(x) - (radius/x.hypot(y-radius)).clamp(0.,1.).acos();
        Self::push_arc(&mut path,0.,radius,radius,-std::f64::consts::FRAC_PI_2,angle,10);
        path
    }

    fn snap(&mut self, i: usize, d: f64, l: f64, c: &Carton) {
        use std::f64::consts::{FRAC_PI_2, PI};
        let w = self.width;
        let drop = c.snap_setback();
        let mid = d * 0.5 + drop;
        let reach = mid + d * if c.reinforced { 0.37 } else { 0.258 };
        let scale = c.snap_scale.clamp(0.4, 1.7);
        let base_tab = l * if c.second_style { 0.36 } else { 0.485 };
        let tab = (base_tab * scale).clamp(l * 0.16, (l - 6.).max(l * 0.25));
        let w_win = if c.snap_swap { c.faces[0] } else { c.faces[2] };
        let root = 1.5_f64.min(d.min(l)*0.05).min((reach-drop)*0.15).min(l*0.045);
        let relief_win = if c.snap_arcs { root } else { 1.5_f64.min(w_win * 0.05).min(reach * 0.15) };
        let notch_win = (tab + 1.5).min((w_win - 2. * relief_win - 2.).max(1.));
        // The shoulder and both side vertices share one dimension, even when
        // a short flap or a rounded foot limits the available depth.
        let side_h = (l * 0.5 - 1.).max(l * 0.45).min(reach - drop) * if c.short { 0.8 } else { 1. };
        let radius_limit = if c.round_lock { 3.0_f64.min(side_h * 0.25) } else { 0. };
        let shoulder_limit = side_h - radius_limit - 1.5_f64.min(side_h * 0.2);
        let shoulder_min = (relief_win + 1.).min(shoulder_limit);
        let shoulder = ((w_win - notch_win) * 0.5 * if c.straight { 0.65 } else { 1. })
            .clamp(shoulder_min, shoulder_limit);
        let relief_win = relief_win.min(shoulder * 0.6);
        let side_h = side_h + drop;
        let role = if c.snap_swap && i % 2 == 0 { 2 - i } else { i };
        match role {
            0 => {
                let x = ((w - tab) * 0.5).max(1.5).min(w * 0.45);
                let r = if c.round_lock {
                    3.0_f64.min((reach - mid) * 0.45).min((w - 2. * x) * 0.25)
                } else {
                    0.
                };
                let start = if c.snap_arcs { Self::root_arc(x,mid,root) } else { vec![(0.,0.)] };
                let mut path = start.clone();
                path.push((x,mid));
                if r > 0.05 {
                    Self::push_arc(&mut path, x + r, reach - r, r, PI, FRAC_PI_2, 6);
                    Self::push_arc(&mut path, w - x - r, reach - r, r, FRAC_PI_2, 0., 6);
                } else {
                    path.push((x, reach));
                    path.push((w - x, reach));
                }
                path.push((w - x, mid));
                path.extend(start.into_iter().rev().map(|(u,v)| (w-u,v)));
                self.snap_cut(path, drop, root, &[(x+r,reach-r,r), (w-x-r,reach-r,r)]);
            }
            2 => {
                let relief = relief_win;
                let x = shoulder;
                let r = if c.round_lock && !c.angled {
                    3.0_f64
                        .min((reach - mid) * 0.45)
                        .min((x - relief) * 0.45)
                } else {
                    0.
                };
                let mut path = Vec::new();
                Self::push_arc(&mut path, 0., relief, relief, -FRAC_PI_2, 0., 5);
                path.push((relief, reach));
                if r > 0.05 {
                    Self::push_arc(&mut path, x - r, reach - r, r, FRAC_PI_2, 0., 6);
                    path.push((x, mid));
                    path.push((w - x, mid));
                    Self::push_arc(&mut path, w - x + r, reach - r, r, PI, FRAC_PI_2, 6);
                } else {
                    let s = if c.angled { (x - relief) * 0.3 } else { 0. };
                    path.push((x - s, reach));
                    path.push((x, mid));
                    path.push((w - x, mid));
                    path.push((w - x + s, reach));
                }
                path.push((w - relief, reach));
                Self::push_arc(&mut path, w, relief, relief, PI, 3. * FRAC_PI_2, 5);
                self.snap_cut(path, drop, relief, &[(x-r,reach-r,r), (w-x+r,reach-r,r)]);
            }
            _ => {
                let h = side_h;
                let shoulder = shoulder + drop;
                let relief = if c.snap_arcs { root } else { 1.5_f64.min(w * 0.05).min(h * 0.15) };
                let foot_x = (w * if c.second_style { 0.42 } else { 0.491 })
                    .max(relief + 2.)
                    .min(w - 2.);
                let r = if c.round_lock {
                    3.0_f64.min((foot_x - relief) * 0.35).min(h * 0.25)
                } else {
                    0.
                };
                let mut path = Vec::new();
                Self::push_arc(&mut path, 0., relief, relief, -FRAC_PI_2, 0., 5);
                path.push((relief, h));
                if r > 0.05 {
                    Self::push_arc(&mut path, foot_x - r, h - r, r, FRAC_PI_2, 0., 6);
                } else {
                    path.push((foot_x, h));
                }
                path.push((foot_x, shoulder));
                if c.snap_arcs {
                    path.extend(Self::root_arc(w-foot_x,shoulder,root).into_iter().rev().map(|(u,v)| (w-u,v)));
                } else {
                    path.push((w, 0.));
                }
                if (i == 3) != c.snap_swap {
                    for p in &mut path {
                        p.0 = w - p.0;
                    }
                }
                let cx = if (i == 3) != c.snap_swap { w-foot_x+r } else { foot_x-r };
                self.snap_cut(path, drop, relief, &[(cx,h-r,r)]);
            }
        }
    }

    // Profile from the lid towards the free corner. Only one cut is drawn
    // along a shared side when the ear sits flush against the lid.
    fn ear(&mut self, i: usize, central: bool, c: &Carton, h: f64) {
        let w = self.width;
        let mirror = (i == 3) != central;
        let shared = c.gap == 0. && (central || i == 1);
        let gap = c.gap.min(w * 0.25);
        let mut path = vec![];
        if !shared {
            path.push((0., 0.));
            if gap > 0. {
                path.push((gap, 0.));
            }
        }
        path.push((gap, h));
        let profile: &[(f64, f64)] = match c.ear {
            0 => &[
                (0.66, 1.),
                (0.71, 0.985),
                (0.75, 0.94),
                (0.88, 0.34),
                (0.98, 0.20),
            ],
            1 => &[(0.78, 1.)],
            2 => &[(0.97, 1.)],
            3 => &[
                (0.54, 1.),
                (0.64, 0.97),
                (0.72, 0.90),
                (0.78, 0.79),
                (0.94, 0.21),
            ],
            4 => &[
                (0.786, 1.),
                (0.802, 0.990),
                (0.816, 0.954),
                (0.946, 0.239),
                (1., 0.177),
            ],
            _ => &[(0.74, 1.), (0.74, 0.48), (0.96, 0.48)],
        };
        let raw_pts: Vec<(f64, f64)> = profile.iter().map(|(x, y)| (x * w, y * h)).collect();
        if self.sign > 0. {
            if let Some((y_clear, x_hueco)) = Self::ear_lock_hueco(w, h, c) {
                let mut prev = (gap, h);
                let mut stepped = false;
                for &(px, py) in &raw_pts {
                    if py > y_clear {
                        path.push((px.min(x_hueco), py));
                    } else {
                        if !stepped && prev.1 > y_clear {
                            stepped = true;
                            let t = ((y_clear - py) / (prev.1 - py).max(1e-6)).clamp(0., 1.);
                            let x_at = px + (prev.0 - px) * t;
                            if x_at > x_hueco + 0.2 {
                                path.push((x_hueco, y_clear));
                                path.push((x_at, y_clear));
                            }
                        }
                        path.push((px, py));
                    }
                    prev = (px, py);
                }
                if !stepped && prev.1 > y_clear {
                    let t = (y_clear / prev.1.max(1e-6)).clamp(0., 1.);
                    let x_at = w + (prev.0 - w) * t;
                    if x_at > x_hueco + 0.2 {
                        path.push((x_hueco, y_clear));
                        path.push((x_at, y_clear));
                    }
                }
            } else {
                path.extend(raw_pts);
            }
        } else {
            path.extend(raw_pts);
        }
        path.push((w, 0.));
        if mirror {
            for p in &mut path {
                p.0 = w - p.0;
            }
        }
        self.cut(&path);
    }

    fn closure(&mut self, i: usize, end: End, central: bool, c: &Carton) {
        let w = self.width;
        let l = c.faces[0].min(c.faces[2]);
        let d = c.faces[1].min(c.faces[3]);
        let main = i % 2 == 0;
        if end == End::Open || (end == End::Tuck && main && (i == 2) != central) {
            let offset = if self.sign > 0. { c.front_shift(i) } else { 0. };
            if end == End::Tuck && self.sign > 0. && c.front_lock.enabled {
                self.male(c,offset);
                return;
            }
            if offset > 0. {
                let bevel = offset.min(3.).min(w * 0.2);
                self.cut(&[(0., 0.), (bevel, offset), (w - bevel, offset), (w, 0.)]);
            } else {
                self.cut(&[(0., offset), (w, offset)]);
            }
            return;
        }
        if end == End::Tuck && !main && self.sign > 0. && c.lock_ear_height().is_some() {
            self.lock_ear(i, central, c);
            return;
        }
        if end == End::Tuck && !main {
            let gap = c.gap.min(w * 0.25);
            if (i == 3) != central {
                self.fold(0., 0., w - gap, 0.);
            } else {
                self.fold(gap, 0., w, 0.);
            }
        } else if end != End::Snap || c.snap_setback() == 0. {
            self.fold(0., 0., w, 0.);
        }
        match end {
            End::Open => unreachable!(),
            End::Tuck if main => {
                let drop = c.drop_for(self.sign);
                let shared = if let (true, Some(height)) = (self.sign > 0., c.lock_ear_height()) {
                    height - drop
                } else if c.gap == 0. {
                    (d * 0.7).min(l * 0.47) - drop
                } else {
                    0.
                };
                // Split the edge at the tip of a flush ear for the planar graph.
                for (x, adjacent) in [(0., central), (w, true)] {
                    if shared > 0. && adjacent {
                        self.cut(&[(x, 0.), (x, shared), (x, d)]);
                    } else {
                        self.cut(&[(x, 0.), (x, d)]);
                    }
                }
                let mut split_y = 0.;
                let mut inset = 0.;
                if c.latch && self.sign > 0. {
                    let a = c.latch_x.clamp(0.5, (w * 0.35).max(0.5));
                    let depth = c.latch_y.clamp(0., (d * 0.35).max(0.));
                    let offset = c.latch_offset.clamp(0., (c.tongue * 0.5).max(0.));
                    let r = if depth > 0.05 {
                        c.latch_radius.clamp(0., (a - 0.1).min(depth).max(0.))
                    } else {
                        0.
                    };
                    split_y = offset;
                    let ly = d + offset;
                    let bot_y = ly - depth;

                    if c.front_lock.enabled && offset >= 0.1 {
                        inset = c.lock_profile().tongue_inset;
                    }
                    let mut left = vec![(0., ly)];
                    if inset > 0.05 {
                        left.push((inset,ly));
                        self.cut(&[(0.,d),(0.,ly)]);
                        self.cut(&[(w,d),(w,ly)]);
                    }
                    let fold_x;
                    if r > 0.05 {
                        let cx = a - r;
                        let cy = ly - r;
                        left.push((cx, ly));
                        if offset < r - 1e-4 {
                            let dy = (r - offset).clamp(0., r);
                            let dx = (r * r - dy * dy).max(0.).sqrt();
                            fold_x = cx + dx;
                            let hit_ang = dy.atan2(dx);
                            let mut arc_pts = Vec::new();
                            if (std::f64::consts::FRAC_PI_2 - hit_ang).abs() > 1e-4 {
                                Self::push_arc(
                                    &mut arc_pts,
                                    cx,
                                    cy,
                                    r,
                                    std::f64::consts::FRAC_PI_2,
                                    hit_ang,
                                    6,
                                );
                            } else {
                                arc_pts.push((fold_x, d));
                            }
                            let before_tail = arc_pts.len();
                            Self::push_arc(&mut arc_pts, cx, cy, r, hit_ang, 0., 6);
                            // Keep intermediate arc vertices clear of PlanarGraph's 0.20 mm fold-split band
                            for (idx, pt) in arc_pts.into_iter().enumerate() {
                                let is_endpoint = idx == 0 || idx + 1 == before_tail || (pt.0 - a).abs() < 1e-5;
                                let near_fold = (pt.1 - d).abs() < 0.22 && (pt.0 - fold_x).abs() > 1e-4;
                                if !is_endpoint && near_fold {
                                    continue;
                                }
                                if left
                                    .last()
                                    .map_or(true, |&(px, py)| (px - pt.0).hypot(py - pt.1) > 0.055)
                                {
                                    left.push(pt);
                                }
                            }
                        } else {
                            fold_x = a;
                            Self::push_arc(&mut left, cx, cy, r, std::f64::consts::FRAC_PI_2, 0., 6);
                            if offset > r + 0.05 && bot_y < d - 0.05 {
                                left.push((a, d));
                            }
                        }
                        if (ly - r) - bot_y > 0.05 {
                            left.push((a, bot_y));
                        }
                    } else {
                        fold_x = a;
                        left.push((a, ly));
                        if depth > 0.05 {
                            if offset > 0.05 && bot_y < d - 0.05 {
                                left.push((a, d));
                            }
                            left.push((a, bot_y));
                        }
                    }

                    let right: Vec<(f64, f64)> = left.iter().map(|&(x, y)| (w - x, y)).collect();
                    self.lid_fold(c,fold_x,d);
                    self.curved_cut(&left, &[(a-r, ly-r, r)]);
                    self.curved_cut(&right, &[(w-a+r, ly-r, r)]);
                } else {
                    self.lid_fold(c,0.,d);
                }
                if inset > 0.05 {
                    self.tongue(inset,w-inset,d+split_y,c.tongue-split_y,c.round,c.tongue_radius,0.);
                } else {
                    self.tongue(0., w, d, c.tongue, c.round, c.tongue_radius, split_y);
                }
            }
            End::Tuck => self.ear(i, central, c, (d * 0.7).min(l * 0.47)),
            End::Seal => {
                let h = if main {
                    d * 0.65
                } else {
                    (l * 0.45).min(d * 0.5)
                };
                self.cut(&[(0., 0.), (1., h), (w - 1., h), (w, 0.)]);
            }
            End::Snap => self.snap(i, d, l, c),
            End::Auto => {
                // Opposite major flaps each have a 45° glue wing with a right V-notch.
                // Split the outline exactly at both endpoints of the 45° diagonal fold.
                let mid = (d * 0.5).min(l * 0.5);
                if main == (l >= d) {
                    let ext = (mid * 0.55).min((w - mid) * 0.45);
                    let reach = mid + ext;
                    let relief = 1.5_f64.min(w * 0.04).min(mid * 0.1);
                    let notch = (mid * 0.18).min(8.5).max(relief + 1.0);
                    let step = (ext * 0.24).min(6.0);
                    let x_fold = w - mid;
                    let x_left_end = (x_fold - (ext - step)).max(relief + 1.0);
                    let x_wing_end = (x_fold + ext).min(w - relief - 1.0);
                    let x_notch = w - notch;
                    let y_notch = notch;
                    let y_right_notch = y_notch + (w - relief - x_notch);
                    self.cut(&[
                        (0., 0.),
                        (relief, relief),
                        (relief, reach),
                        (x_left_end, reach),
                        (x_fold, mid + step),
                        (x_fold, mid),
                        (x_wing_end, reach),
                        (w - relief, reach),
                        (w - relief, y_right_notch),
                        (x_notch, y_notch),
                        (w, 0.),
                    ]);
                    self.fold(x_fold, mid, x_notch, y_notch);
                } else {
                    let left_in = (w * 0.10).min((w - mid - 2.0).max(1.5)).max(1.5);
                    self.cut(&[(0., 0.), (left_in, mid), (w - mid, mid), (w, 0.)]);
                }
            }
        }
    }
}

impl Carton {
    // Panel opposite the top lid (A3 or A1). Positive raises the free edge.
    fn front_shift(&self, i: usize) -> f64 {
        let front = if self.central { 0 } else { 2 };
        if self.top != End::Tuck || i != front {
            return 0.;
        }
        let limit = self.faces.iter().copied().fold(self.height, f64::min) * 0.20;
        self.front_offset.clamp(-limit, limit)
    }

    fn wall_top(&self, i: usize) -> f64 {
        self.height + self.front_shift(i).min(0.)
    }

    fn crease_top(&self, i: usize) -> f64 {
        let main = if i == 1 { 0 } else { 2 };
        self.wall_top(main).min(self.height - self.drop_for(1.))
    }

    fn drop_for(&self, sign: f64) -> f64 {
        let raw = if sign > 0. {
            if self.top == End::Tuck {
                self.top_drop
            } else {
                0.
            }
        } else if matches!(self.base, End::Snap | End::Tuck) {
            self.bottom_drop
        } else {
            0.
        };
        let limit = self.faces.iter().copied().fold(self.height, f64::min) * 0.20;
        raw.clamp(0., limit)
    }

    fn snap_setback(&self) -> f64 {
        if self.base == End::Snap && self.continuous_root { self.drop_for(-1.) } else { 0. }
    }

    fn body_bottom(&self) -> f64 {
        self.drop_for(-1.) - self.snap_setback()
    }

    fn document(&self) -> Document {
        let mut doc = Document::new();
        let h = self.height;
        doc.carton = Some(*self);
        let bot = self.body_bottom();
        let top = h - self.drop_for(1.);
        let g = self.glue;
        let s_top = self.inset.clamp(0., h * 0.25).max(h - self.wall_top(0));
        let s_bot = self.inset_bottom.clamp(0., h * 0.25);
        let glue_h = (h - s_top - s_bot).max(2.);
        let b = self.bevel.min(glue_h * 0.45);
        let mut body = Panel {
            doc: &mut doc,
            origin: Vec2::ZERO,
            sign: 1.,
            width: 0.,
        };
        if s_bot > 0. {
            body.cut(&[(0., 0.), (0., s_bot)]);
        }
        if h - s_top < self.wall_top(0) {
            body.cut(&[(0., h - s_top), (0., self.wall_top(0))]);
        }
        body.fold(0., s_bot, 0., h - s_top);
        body.cut(&[
            (0., s_bot),
            (-g, s_bot + b),
            (-g, h - s_top - b),
            (0., h - s_top),
        ]);
        let mut x = 0.;
        for (i, width) in self.faces.into_iter().enumerate() {
            if i > 0 {
                let joint = self.crease_top(i);
                doc.add_segment(Vec2::new(x, bot), Vec2::new(x, joint), Fold, None, None);
                if bot > 0. {
                    doc.add_segment(Vec2::new(x, 0.), Vec2::new(x, bot), Cut, None, None);
                }
                let upper = top.max(self.wall_top(if i == 1 { 0 } else { 2 }));
                if joint < upper {
                    doc.add_segment(Vec2::new(x, joint), Vec2::new(x, upper), Cut, None, None);
                }
            }
            for (y, sign, end, central) in [
                (if i % 2 == 1 { top } else { h }, 1., self.top, self.central),
                (
                    if i % 2 == 1 { bot } else { 0. },
                    -1.,
                    self.base,
                    self.base_central,
                ),
            ] {
                Panel {
                    doc: &mut doc,
                    origin: Vec2::new(x, y),
                    sign,
                    width,
                }
                .closure(i, end, central, self);
            }
            x += width;
        }
        doc.add_segment(Vec2::new(x, bot), Vec2::new(x, top), Cut, None, None);
        doc
    }
}

const BLUE: Color32 = Color32::from_rgb(89, 164, 255);
const RED: Color32 = Color32::from_rgb(255, 99, 112);
const GREEN: Color32 = Color32::from_rgb(97, 231, 173);
const BG: Color32 = Color32::from_rgb(13, 23, 37);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewFocus {
    Full,
    Glue,
    TopSetback,
    BottomSetback,
    Tongue,
    Ear,
    Lock,
}

fn paint_profile(painter: &egui::Painter, doc: &Document, screen: impl Fn(Vec2) -> egui::Pos2, width: f32) {
    for seg in doc.segments.iter().filter(|s|s.group_id.is_none()) {
        painter.line_segment([screen(seg.p1), screen(seg.p2)], (width, if seg.kind == Cut { BLUE } else { RED }));
    }
    for path in &doc.bezier_paths {
        crate::renderer_2d::paint_bezier(painter,path,&screen,egui::Stroke::new(width,BLUE));
    }
}

fn preview(ui: &Ui, rect: Rect, c: Carton, dimensions: bool) {
    preview_focused(ui, rect, c, dimensions, PreviewFocus::Full);
}

fn preview_focused(ui: &Ui, rect: Rect, c: Carton, dimensions: bool, focus: PreviewFocus) {
    let doc = c.document();
    let xy = |p: Vec2| pos2(p.x as f32, -p.y as f32);
    let area = rect.shrink2(if dimensions && focus == PreviewFocus::Full {
        vec2(80., 32.)
    } else if dimensions && focus != PreviewFocus::Full {
        vec2(24., 28.)
    } else {
        vec2(6., 5.)
    });

    let mut bounds = Rect::NOTHING;
    let mut badge: Option<String> = None;

    match focus {
        PreviewFocus::Full => {
            for seg in &doc.segments {
                bounds.extend_with(xy(seg.p1));
                bounds.extend_with(xy(seg.p2));
            }
        }
        PreviewFocus::Glue => {
            if dimensions {
                let x_min = -c.glue - 6.;
                let x_max = (c.faces[0] * 0.45).clamp(c.glue * 1.5, 65.);
                bounds.extend_with(xy(Vec2::new(x_min, -8.)));
                bounds.extend_with(xy(Vec2::new(x_max, c.height + 8.)));
            } else {
                let x_min = -c.glue - 3.;
                let x_max = (c.glue * 1.6).max(14.);
                bounds.extend_with(xy(Vec2::new(x_min, -3.)));
                bounds.extend_with(xy(Vec2::new(x_max, c.height + 3.)));
            }
            badge = Some(format!(
                "Zoom · Pestaña de pegado: {:.1} mm   ·   Sep. sup.: {:.1}   ·   Sep. inf.: {:.1}   ·   Chaflán: {:.1} mm",
                c.glue, c.inset, c.inset_bottom, c.bevel
            ));
        }
        PreviewFocus::TopSetback => {
            let is_top = c.top == End::Tuck;
            let x0 = if is_top && c.central { 0. } else { c.faces[0] };
            let x1 = c.faces[0] + c.faces[1] + if is_top && !c.central { c.faces[2] } else { 0. };
            for seg in &doc.segments {
                for p in [seg.p1, seg.p2] {
                    let in_x = p.x >= x0 - 10. && p.x <= x1 + 10.;
                    let in_y = if is_top {
                        p.y >= c.height - 14_f64.max(c.front_offset.abs()).max(c.top_drop)
                    } else {
                        p.y <= 14.
                    };
                    if in_x && in_y {
                        bounds.extend_with(xy(p));
                    }
                }
            }
            if bounds.is_positive() {
                bounds = bounds.expand(8.);
            }
            let drop_val = if is_top { c.top_drop } else { c.bottom_drop };
            let drop_txt = if drop_val > 0. {
                format!("{drop_val:.1} mm")
            } else {
                "Alineada".into()
            };
            let gap_txt = if c.gap > 0. {
                format!("{:.1} mm", c.gap)
            } else {
                "Alineada".into()
            };
            badge = Some(if is_top {
                format!("Orejas {drop_txt}   ·   Holgura lateral {gap_txt}   ·   Borde frontal {:+.2} mm", c.front_offset)
            } else {
                format!("Zoom · Holgura lateral: {gap_txt}")
            });
        }
        PreviewFocus::BottomSetback => {
            let jx = c.faces[0];
            let jy = 0.;
            let sy = (c.bottom_drop.max(4.) * 3.5).clamp(14., 30.);
            let aspect = (area.width() / area.height().max(1.)).clamp(1.2, 3.2) as f64;
            let sx = sy * aspect;
            bounds.extend_with(xy(Vec2::new(jx - sx, jy - sy)));
            bounds.extend_with(xy(Vec2::new(jx + sx, jy + sy)));
            let drop_txt = if c.bottom_drop > 0. {
                format!("{:.1} mm", c.bottom_drop)
            } else {
                "Alineada".into()
            };
            badge = Some(format!("Zoom · Retranqueo inferior: {drop_txt}"));
        }
        PreviewFocus::Tongue => {
            let is_top = c.top == End::Tuck;
            let central = if is_top { c.central } else { c.base_central };
            let (x0, x1) = if central {
                (c.faces[0] + c.faces[1], c.faces[0] + c.faces[1] + c.faces[2])
            } else {
                (0., c.faces[0])
            };
            for seg in &doc.segments {
                for p in [seg.p1, seg.p2] {
                    let in_x = p.x >= x0 - 4. && p.x <= x1 + 4.;
                    let in_y = if is_top {
                        p.y >= c.height - 12.
                    } else {
                        p.y <= 12.
                    };
                    if in_x && in_y {
                        bounds.extend_with(xy(p));
                    }
                }
            }
            if bounds.is_positive() {
                bounds = bounds.expand(8.);
            }
            let corner_txt = if c.round {
                format!("radio {:.1} mm", c.tongue_radius)
            } else {
                "recta".into()
            };
            badge = Some(if is_top && c.latch {
                format!(
                    "Zoom · Lengüeta: {:.1} mm ({corner_txt})   ·   Pestillo: horiz. {:.1} · corte {:.1} · retranqueo {:.1} · R {:.1} mm",
                    c.tongue, c.latch_x, c.latch_y, c.latch_offset, c.latch_radius
                )
            } else {
                format!("Zoom · Lengüeta: {:.1} mm ({corner_txt})", c.tongue)
            });
        }
        PreviewFocus::Ear => {
            let is_top = c.top == End::Tuck;
            let x0 = c.faces[0];
            let x1 = c.faces[0] + c.faces[1];
            let pad_x = if dimensions { 10. } else { 5. };
            let pad_y = if dimensions { 14. } else { 7. };
            for seg in &doc.segments {
                for p in [seg.p1, seg.p2] {
                    let in_x = p.x >= x0 - pad_x && p.x <= x1 + pad_x;
                    let in_y = if is_top {
                        p.y >= c.height - pad_y
                    } else {
                        p.y <= pad_y
                    };
                    if in_x && in_y {
                        bounds.extend_with(xy(p));
                    }
                }
            }
            if bounds.is_positive() {
                bounds = bounds.expand(if dimensions { 8. } else { 2.5 });
            }
            badge = Some(format!("Zoom · Perfil de orejas (Estilo {})", c.ear + 1));
        }
        PreviewFocus::Lock => {
            let f = c.lock_profile();
            let cx = if c.central {
                c.faces[0] * 0.5
            } else {
                c.faces[0] + c.faces[1] + c.faces[2] * 0.5
            };
            let half_w = (f.width * 1.35).max(26.);
            let y_min = c.height - f.setback - 5.;
            let y_max = c.height + f.reach + 4.;
            bounds.extend_with(xy(Vec2::new(cx - half_w, y_min)));
            bounds.extend_with(xy(Vec2::new(cx + half_w, y_max)));
            badge = Some("Zoom · Pestillo frontal".into());
        }
    }

    if !bounds.is_positive() {
        for seg in &doc.segments {
            bounds.extend_with(xy(seg.p1));
            bounds.extend_with(xy(seg.p2));
        }
    }

    let scale = (area.width() / bounds.width().max(1e-3))
        .min(area.height() / bounds.height().max(1e-3));
    let screen = |p| area.center() + (xy(p) - bounds.center()) * scale;
    let painter = ui.painter_at(rect.shrink(1.5));
    let stroke_w = if !dimensions {
        if focus == PreviewFocus::Full { 1.1 } else { 1.6 }
    } else {
        match focus {
            PreviewFocus::TopSetback | PreviewFocus::BottomSetback => 2.5,
            PreviewFocus::Tongue | PreviewFocus::Ear | PreviewFocus::Glue | PreviewFocus::Lock => {
                2.1
            }
            PreviewFocus::Full => 1.6,
        }
    };
    paint_profile(&painter, &doc, screen, stroke_w);
    if dimensions {
        if let Some(label) = badge {
            painter.text(
                rect.left_top() + vec2(12., 10.),
                egui::Align2::LEFT_TOP,
                label,
                egui::FontId::proportional(13.),
                GREEN,
            );
        }
    }
    if dimensions && focus == PreviewFocus::Full {
        let mut x = 0.;
        let mut last = -1000.;
        for w in c.faces {
            let mut at = screen(Vec2::new(x + w / 2., c.height));
            at.y = area.center().y - bounds.height() * scale * 0.5 - 14.;
            let half = w as f32 * scale * 0.5;
            if half > 46. {
                for sign in [-1., 1.] {
                    painter.arrow(
                        at + vec2(sign * 37., 0.),
                        vec2(sign * (half - 38.), 0.),
                        (1., GREEN),
                    );
                }
            }
            if at.x - last > 63. {
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    format!("{w:.1}"),
                    egui::FontId::monospace(17.),
                    GREEN,
                );
                last = at.x;
            }
            x += w;
        }
        painter.text(
            screen(Vec2::new(x, c.height / 2.)) + vec2(6., 0.),
            egui::Align2::LEFT_CENTER,
            format!("{:.1}", c.height),
            egui::FontId::monospace(17.),
            GREEN,
        );
    }
}

fn choice(ui: &mut Ui, w: f32, label: &str, c: Carton, selected: bool) -> bool {
    choice_focused(ui, w, label, c, selected, PreviewFocus::Full)
}

fn choice_focused(
    ui: &mut Ui,
    w: f32,
    label: &str,
    c: Carton,
    selected: bool,
    focus: PreviewFocus,
) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(w, 99.), egui::Sense::click());
    let accent = if selected {
        GREEN
    } else if response.hovered() {
        BLUE
    } else {
        Color32::from_gray(88)
    };
    ui.painter().rect_filled(r, 6., BG);
    ui.painter().rect_stroke(
        r,
        6.,
        (if selected { 2. } else { 1. }, accent),
        egui::StrokeKind::Inside,
    );
    let mut diagram = r.shrink(4.);
    diagram.max.y -= 23.;
    preview_focused(ui, diagram, c, false, focus);
    ui.painter().text(
        r.center_bottom() - vec2(0., 15.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.),
        if selected { GREEN } else { Color32::WHITE },
    );
    response.clicked()
}

#[derive(Default)]
struct Fields {
    active_step: Option<usize>,
    ids: Vec<egui::Id>,
    text: std::collections::HashMap<egui::Id, String>,
    select: Option<egui::Id>,
    first: bool,
    focus_last: bool,
    invalid: bool,
}

impl Fields {
    fn can_step_back(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        let text = self.text.get(&id).map(String::as_str).unwrap_or("");
        if text.is_empty() {
            return true;
        }
        let len = text.chars().count();
        if let Some(state) = egui::TextEdit::load_state(ctx, id) {
            if let Some(range) = state.cursor.char_range() {
                let start = range.primary.index.min(range.secondary.index);
                let end = range.primary.index.max(range.secondary.index);
                return (start == 0 && end >= len) || (start == 0 && end == 0);
            }
        }
        false
    }

    fn begin(&mut self, ui: &Ui, step: usize) {
        let step_changed = self.active_step != Some(step);
        self.first = step_changed && !self.focus_last;
        if step_changed {
            self.select = None;
            self.active_step = Some(step);
            self.text.clear();
        } else if let Some(i) = self
            .ids
            .iter()
            .position(|id| ui.memory(|m| m.has_focus(*id)))
        {
            let backwards = ui.input(|i| i.modifiers.shift);
            if ui.input_mut(|i| {
                i.consume_key(
                    if backwards {
                        egui::Modifiers::SHIFT
                    } else {
                        egui::Modifiers::NONE
                    },
                    egui::Key::Tab,
                )
            }) {
                let n = self.ids.len();
                let next = self.ids[(i + if backwards { n - 1 } else { 1 }) % n];
                self.select = Some(next);
            }
        }
        self.ids.clear();
        self.invalid = false;
    }

    fn finish(&mut self, ui: &Ui) {
        if self.focus_last {
            self.focus_last = false;
            if let Some(&last_id) = self.ids.last() {
                self.select = Some(last_id);
                ui.memory_mut(|m| m.request_focus(last_id));
                if let Some(buf) = self.text.get(&last_id) {
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), last_id) {
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(buf.chars().count()),
                        )));
                        state.store(ui.ctx(), last_id);
                    }
                }
                ui.ctx().request_repaint();
            }
        }
    }

    fn mm(&mut self, ui: &mut Ui, label: &str, value: &mut f64, min: f64, max: f64) -> bool {
        let id = ui.make_persistent_id(("carton_mm", self.active_step, label));
        self.ids.push(id);
        let before = *value;
        let editing = ui.memory(|m| m.has_focus(id));
        let buffer = self
            .text
            .entry(id)
            .or_insert_with(|| format!("{before:.2}"));
        if !editing {
            *buffer = format!("{before:.2}");
        }
        let focus = self.first || self.select == Some(id);
        if focus {
            self.first = false;
            self.select = None;
        }
        ui.vertical(|ui| {
            ui.set_min_width(136.);
            ui.set_max_width(136.);
            ui.label(egui::RichText::new(label).size(13.).strong());
            let mut out = egui::TextEdit::singleline(buffer)
                .id(id)
                .lock_focus(true)
                .font(egui::FontId::monospace(23.))
                .desired_width(116.)
                .margin(egui::Margin::symmetric(8, 6))
                .show(ui);
            if focus {
                out.response.request_focus();
            }
            if focus || out.response.clicked() || out.response.gained_focus() {
                out.state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(buffer.chars().count()),
                    )));
                out.state.store(ui.ctx(), id);
            }
            let mut invalid = false;
            if out.response.changed() || out.response.has_focus() || out.response.lost_focus() {
                if let Some(n) = buffer.trim().replace(',', ".").parse::<f64>().ok()
                    .filter(|n| n.is_finite() && (min..=max).contains(n))
                {
                    *value = n;
                } else {
                    invalid = true;
                }
            }

            let step = if max - min > 200. { 1. } else { 0.1 };
            let wheel = crate::numeric::field(&mut out.response, value, min..=max, step);
            ui.spacing_mut().slider_width = 132.;
            ui.spacing_mut().slider_rail_height = 6.;
            ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_rgb(79, 103, 133);
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(14, 155, 201);
            let slider = ui.add_enabled(max > min, crate::numeric::slider(value, min..=max, step, |s| {
                s.show_value(false)
                    .trailing_fill(true)
                    .logarithmic(min > 0. && max / min >= 100.)
                    .clamping(egui::SliderClamping::Edits)
                    .max_decimals(2)
            }));
            if wheel || slider.changed() {
                *buffer = format!("{value:.2}");
                ui.ctx().request_repaint();
            } else if invalid {
                self.invalid = true;
                ui.colored_label(RED, format!("{min} – {max:.2} mm"));
            }
        });
        *value != before
    }

    fn mm_thumb(
        &mut self,
        ui: &mut Ui,
        label: &str,
        thumb: lock::SliderThumb,
        value: &mut f64,
        min: f64,
        max: f64,
    ) -> bool {
        let id = ui.make_persistent_id(("carton_mm_thumb", self.active_step, label));
        self.ids.push(id);
        let before = *value;
        let editing = ui.memory(|m| m.has_focus(id));
        let buffer = self
            .text
            .entry(id)
            .or_insert_with(|| format!("{before:.2}"));
        if !editing {
            *buffer = format!("{before:.2}");
        }
        let focus = self.first || self.select == Some(id);
        if focus {
            self.first = false;
            self.select = None;
        }
        let resp = ui.vertical(|ui| {
            ui.set_min_width(166.);
            ui.set_max_width(166.);
            ui.spacing_mut().item_spacing = vec2(6., 3.);
            ui.spacing_mut().text_edit_width = 104.;
            let mut invalid = false;
            let mut wheel = false;
            ui.label(egui::RichText::new(label).size(11.5).strong());
            ui.horizontal(|ui| {
                let (tr, _) = ui.allocate_exact_size(vec2(44., 26.), egui::Sense::hover());
                lock::draw_slider_thumb(ui.painter(), tr, thumb);
                let mut out = egui::TextEdit::singleline(buffer)
                    .id(id)
                    .lock_focus(true)
                    .font(egui::FontId::monospace(15.))
                    .desired_width(104.)
                    .margin(egui::Margin::symmetric(6, 3))
                    .show(ui);
                if focus {
                    out.response.request_focus();
                }
                if focus || out.response.clicked() || out.response.gained_focus() {
                    out.state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(buffer.chars().count()),
                        )));
                    out.state.store(ui.ctx(), id);
                }
                if out.response.changed()
                    || out.response.has_focus()
                    || out.response.lost_focus()
                {
                    if let Some(n) = buffer
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite() && (min..=max).contains(n))
                    {
                        *value = n;
                    } else {
                        invalid = true;
                    }
                }
                let step = if max - min > 200. { 1. } else { 0.1 };
                wheel = crate::numeric::field(&mut out.response, value, min..=max, step);
            });
            let step = if max - min > 200. { 1. } else { 0.1 };
            ui.spacing_mut().slider_width = 162.;
            ui.spacing_mut().slider_rail_height = 5.;
            ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_rgb(79, 103, 133);
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(14, 155, 201);
            let slider = ui.add_enabled(
                max > min,
                crate::numeric::slider(value, min..=max, step, |s| {
                    s.show_value(false)
                        .trailing_fill(true)
                        .logarithmic(min > 0. && max / min >= 100.)
                        .clamping(egui::SliderClamping::Edits)
                        .max_decimals(2)
                }),
            );
            if wheel || slider.changed() {
                *buffer = format!("{value:.2}");
                ui.ctx().request_repaint();
            } else if invalid {
                self.invalid = true;
                ui.colored_label(RED, format!("{min:.1} – {max:.1}"));
            }
        });
        ui.painter().rect_stroke(
            resp.response.rect.expand(3.),
            6.,
            (1.0_f32, Color32::from_rgb(45, 59, 78)),
            egui::StrokeKind::Inside,
        );
        *value != before
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Relief {
    Top,
    Side,
    Base,
    Snap,
}

fn separation(ui: &mut Ui, fields: &mut Fields, kind: Relief, amount: &mut f64, max: f64) {
    let label = match kind {
        Relief::Top => "Retranqueo superior",
        Relief::Side => "Holgura lateral",
        Relief::Base | Relief::Snap => "Retranqueo inferior",
    };
    ui.horizontal_wrapped(|ui| {
        ui.add_sized(
            [144., 54.],
            egui::Label::new(egui::RichText::new(label).strong()),
        );
        for (split, title) in [(false, "Alineada"), (true, "Con separación")] {
            let (r, response) = ui.allocate_exact_size(vec2(190., 54.), egui::Sense::click());
            if response.clicked() {
                if !split {
                    *amount = 0.;
                } else if *amount == 0. {
                    *amount = max.min(1.);
                }
            }
            let active = split == (*amount > 0.);
            let p = ui.painter();
            p.rect_filled(
                r,
                7.,
                if active {
                    Color32::from_rgb(12, 53, 56)
                } else {
                    BG
                },
            );
            let accent = if active {
                GREEN
            } else if response.hovered() {
                BLUE
            } else {
                Color32::from_rgb(63, 82, 103)
            };
            p.rect_stroke(
                r,
                7.,
                (if active { 2. } else { 1. }, accent),
                egui::StrokeKind::Inside,
            );
            if kind == Relief::Snap {
                let top = r.left_center()+vec2(38.,-6.);
                let dy = if split { 7. } else { 0. };
                let edge = if split { 9. } else { 0. };
                for side in [-1.,1.] {
                    p.line_segment([top+vec2(side*edge,dy),top+vec2(side*28.,dy)], (2.,RED));
                }
                p.line_segment([top,top-vec2(0.,14.)],(1.6,RED));
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [top+vec2(-8.,4.),top+vec2(-3.,-4.),top+vec2(10.,0.),top+vec2(10.,10.)],
                    false,Color32::TRANSPARENT,egui::Stroke::new(1.6_f32,BLUE)));
                p.line_segment([top+vec2(-8.,4.),top+vec2(-21.,24.)],(1.6,BLUE));
                p.line_segment([top+vec2(10.,10.),top+vec2(10.,24.)],(1.6,BLUE));
            } else {
                let dir = if kind == Relief::Base { -1. } else { 1. };
                let pt = |x: f32, y: f32| r.left_center() + vec2(38. + x, dir * (y + 6.));
                let dy = if split && kind != Relief::Side {
                    8.
                } else {
                    0.
                };
                let dx = if split && kind == Relief::Side {
                    9.
                } else {
                    0.
                };
                p.line_segment([pt(-28., 0.), pt(0., 0.)], (2., RED));
                p.line_segment([pt(dx, dy), pt(28., dy)], (2., RED));
                p.line_segment([pt(0., dy), pt(0., -23.)], (1.6, BLUE));
                p.line_segment([pt(0., dy), pt(0., 14.)], (1.5, RED));
                if dx > 0. {
                    p.line_segment([pt(0., 0.), pt(dx, 0.)], (1.6, BLUE));
                    p.line_segment([pt(dx, 0.), pt(dx, -16.)], (1.6, BLUE));
                }
                p.line_segment([pt(dx, -16.), pt(25., -16.)], (1.6, BLUE));
            }
            p.text(
                r.left_center() + vec2(78., 0.),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(13.),
                if active { GREEN } else { Color32::WHITE },
            );
        }
        if *amount > 0. {
            ui.push_id(label, |ui| {
                fields.mm(ui, "Distancia (mm)", amount, 0.3, max);
            });
        }
    });
}

fn latch_card(ui: &mut Ui, width: f32, title: &str, subtitle: &str, with_latch: bool, active: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(width, 62.), egui::Sense::click());
    let color = if active {
        GREEN
    } else if response.hovered() {
        BLUE
    } else {
        Color32::from_rgb(63, 82, 103)
    };
    let p = ui.painter();
    p.rect_filled(
        r,
        8.,
        if active {
            Color32::from_rgb(12, 53, 56)
        } else {
            BG
        },
    );
    p.rect_stroke(
        r,
        8.,
        (if active { 2. } else { 1. }, color),
        egui::StrokeKind::Inside,
    );
    // Mini schematic of lid top + fold + optional L-latch
    let x0 = r.left() + 18.;
    let x1 = x0 + 68.;
    let ym = r.center().y + 5.;
    let yt = r.top() + 14.;
    let yb = r.bottom() - 10.;
    p.line_segment([pos2(x0, yb), pos2(x0, yt + 6.)], (1.6, BLUE));
    p.line_segment([pos2(x0, yt + 6.), pos2(x0 + 6., yt)], (1.6, BLUE));
    p.line_segment([pos2(x0 + 6., yt), pos2(x1 - 6., yt)], (1.6, BLUE));
    p.line_segment([pos2(x1 - 6., yt), pos2(x1, yt + 6.)], (1.6, BLUE));
    p.line_segment([pos2(x1, yt + 6.), pos2(x1, yb)], (1.6, BLUE));
    if with_latch {
        let a = 14.;
        p.line_segment([pos2(x0, ym), pos2(x0 + a, ym)], (1.8, BLUE));
        p.line_segment([pos2(x0 + a, ym), pos2(x0 + a, ym + 9.)], (1.8, BLUE));
        p.line_segment([pos2(x0 + a, ym), pos2(x1 - a, ym)], (2.0, RED));
        p.line_segment([pos2(x1 - a, ym), pos2(x1, ym)], (1.8, BLUE));
        p.line_segment([pos2(x1 - a, ym), pos2(x1 - a, ym + 9.)], (1.8, BLUE));
    } else {
        p.line_segment([pos2(x0, ym), pos2(x1, ym)], (2.0, RED));
    }
    p.text(
        pos2(x1 + 16., r.center().y - 8.),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(14.),
        if active { GREEN } else { Color32::WHITE },
    );
    p.text(
        pos2(x1 + 16., r.center().y + 10.),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::FontId::proportional(12.),
        Color32::from_gray(165),
    );
    response.clicked()
}

fn ear_card(ui: &mut Ui, width: f32, c: &mut Carton, index: usize) {
    let (r, response) = ui.allocate_exact_size(vec2(width, 86.), egui::Sense::click());
    if response.clicked() {
        c.ear = index;
    }
    let active = c.ear == index;
    let color = if active {
        GREEN
    } else if response.hovered() {
        BLUE
    } else {
        Color32::from_rgb(63, 82, 103)
    };
    let p = ui.painter();
    p.rect_filled(
        r,
        8.,
        if active {
            Color32::from_rgb(12, 53, 56)
        } else {
            BG
        },
    );
    p.rect_stroke(
        r,
        8.,
        (if active { 2. } else { 1. }, color),
        egui::StrokeKind::Inside,
    );
    let mut doc = Document::new();
    Panel {
        doc: &mut doc,
        width: 58.,
        origin: Vec2::ZERO,
        sign: 1.,
    }
    .ear(
        3,
        false,
        &Carton {
            ear: index,
            gap: 1.,
            ..*c
        },
        48.,
    );
    let at = |v: Vec2| r.center() + vec2(v.x as f32 - 29., 14. - v.y as f32);
    for seg in doc.segments {
        p.line_segment(
            [at(seg.p1), at(seg.p2)],
            (1.7, if active { GREEN } else { BLUE }),
        );
    }
    p.line_segment([at(Vec2::ZERO), at(Vec2::new(58., 0.))], (1.5, RED));
    p.text(
        r.center_bottom() - vec2(0., 13.),
        egui::Align2::CENTER_CENTER,
        format!("Estilo {}", index + 1),
        egui::FontId::proportional(14.),
        if active { GREEN } else { Color32::WHITE },
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
enum Step {
    #[default]
    Medidas,
    Caras,
    Tapa,
    Posicion,
    Retranqueos,
    Fondo,
    FondoPosicion,
    FondoSemiPos,
    FondoRetranqueo,
}

const STEPS: [(Step, &str); 9] = [
    (Step::Medidas, "Medidas"),
    (Step::Caras, "Caras"),
    (Step::Tapa, "Tapa"),
    (Step::Posicion, "Posición"),
    (Step::Retranqueos, "Retranqueos"),
    (Step::Fondo, "Fondo"),
    (Step::FondoPosicion, "Posición fondo"),
    (Step::FondoSemiPos, "Posición fondo"),
    (Step::FondoRetranqueo, "Retranqueo inf."),
];

impl Step {
    fn index(self) -> usize {
        STEPS.iter().position(|(s, _)| *s == self).unwrap_or(0)
    }
}

struct CartonDefaultsStore {
    defaults: Carton,
    path: Option<std::path::PathBuf>,
}

impl Default for CartonDefaultsStore {
    fn default() -> Self {
        Self::load()
    }
}

impl CartonDefaultsStore {
    fn load() -> Self {
        let path = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| {
                std::path::PathBuf::from(dir)
                    .join("TroquelesVicente")
                    .join("carton_defaults.json")
            });
        Self::from_path(path)
    }

    fn from_path(path: Option<std::path::PathBuf>) -> Self {
        let mut defaults: Carton = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        defaults.imported_top = false;
        defaults.imported_base = false;
        Self { defaults, path }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_vec_pretty(&self.defaults) {
            let _ = std::fs::write(path, json);
        }
    }

    fn save_step(&mut self, step: Step, c: &Carton) {
        let d = &mut self.defaults;
        match step {
            Step::Medidas => {
                d.faces = c.faces;
                d.height = c.height;
            }
            Step::Caras => {
                d.faces = c.faces;
            }
            Step::Tapa => {
                d.top = c.top;
            }
            Step::Posicion => {
                d.central = c.central;
            }
            Step::Retranqueos => {
                d.glue = c.glue;
                d.inset = c.inset;
                d.inset_bottom = c.inset_bottom;
                d.bevel = c.bevel;
                d.ear = c.ear;
                d.gap = c.gap;
                d.top_drop = c.top_drop;
                d.front_offset = c.front_offset;
                d.tongue = c.tongue;
                d.round = c.round;
                d.tongue_radius = c.tongue_radius;
                d.latch = c.latch;
                d.latch_x = c.latch_x;
                d.latch_y = c.latch_y;
                d.latch_offset = c.latch_offset;
                d.latch_radius = c.latch_radius;
                d.front_lock = c.front_lock;
            }
            Step::Fondo => {
                d.base = c.base;
            }
            Step::FondoPosicion => {
                d.base_central = c.base_central;
            }
            Step::FondoSemiPos => {
                d.snap_swap = c.snap_swap;
            }
            Step::FondoRetranqueo => {
                d.bottom_drop = c.bottom_drop;
                d.continuous_root = c.continuous_root;
                d.snap_arcs = c.snap_arcs;
                d.second_style = c.second_style;
            }
        }
        self.save();
    }

    fn step_matches(&self, step: Step, c: &Carton) -> bool {
        let d = &self.defaults;
        let eq = |a: f64, b: f64| (a - b).abs() < 1e-4;
        match step {
            Step::Medidas => {
                d.faces.iter().zip(c.faces).all(|(a, b)| eq(*a, b)) && eq(d.height, c.height)
            }
            Step::Caras => d.faces.iter().zip(c.faces).all(|(a, b)| eq(*a, b)),
            Step::Tapa => d.top == c.top,
            Step::Posicion => d.central == c.central,
            Step::Retranqueos => {
                eq(d.glue, c.glue)
                    && eq(d.inset, c.inset)
                    && eq(d.inset_bottom, c.inset_bottom)
                    && eq(d.bevel, c.bevel)
                    && d.ear == c.ear
                    && eq(d.gap, c.gap)
                    && eq(d.top_drop, c.top_drop)
                    && eq(d.front_offset, c.front_offset)
                    && eq(d.tongue, c.tongue)
                    && d.round == c.round
                    && eq(d.tongue_radius, c.tongue_radius)
                    && d.latch == c.latch
                    && eq(d.latch_x, c.latch_x)
                    && eq(d.latch_y, c.latch_y)
                    && eq(d.latch_offset, c.latch_offset)
                    && eq(d.latch_radius, c.latch_radius)
                    && d.front_lock == c.front_lock
            }
            Step::Fondo => d.base == c.base,
            Step::FondoPosicion => d.base_central == c.base_central,
            Step::FondoSemiPos => d.snap_swap == c.snap_swap,
            Step::FondoRetranqueo => {
                eq(d.bottom_drop, c.bottom_drop)
                    && d.continuous_root == c.continuous_root
                    && d.snap_arcs == c.snap_arcs
                    && d.second_style == c.second_style
            }
        }
    }
}

pub struct Wizard {
    pub open: bool,
    step: Step,
    carton: Carton,
    fields: Fields,
    presets: lock::PresetStore,
    defaults: CartonDefaultsStore,
    edit_section: lock::EditSection,
    editing: Option<Layout>,
    error: Option<String>,
}

impl Default for Wizard {
    fn default() -> Self {
        let defaults = CartonDefaultsStore::default();
        let carton = defaults.defaults;
        Self {
            open: false,
            step: Step::default(),
            carton,
            fields: Fields::default(),
            presets: lock::PresetStore::default(),
            defaults,
            edit_section: lock::EditSection::All,
            editing: None,
            error: None,
        }
    }
}

impl Wizard {
    pub fn start(&mut self) {
        self.open = true;
        self.step = Step::Medidas;
        self.fields = Fields::default();
        self.editing = None;
        self.edit_section = lock::EditSection::All;
        self.carton = self.defaults.defaults;
        self.carton.imported_top = false;
        self.carton.imported_base = false;
        self.error = None;
    }

    pub fn editing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn apply(&mut self, doc: &mut Document) -> bool {
        let Some(layout) = self.editing else {
            return false;
        };
        match layout.apply(doc, self.carton) {
            Ok(()) => {
                self.open = false;
                true
            }
            Err(message) => {
                self.error = Some(message);
                false
            }
        }
    }

    pub fn part_cards(&mut self, ui: &mut Ui, doc: &Document) -> bool {
        let Some(layout) = Layout::detect(doc) else {
            return false;
        };
        let c = layout.params;
        let width = ui.available_width();
        let cards: [(Step, lock::EditSection, &str, PreviewFocus); 5] = [
            (Step::Tapa, lock::EditSection::All, "Tapa y lengüeta", PreviewFocus::Full),
            (Step::Retranqueos, lock::EditSection::Ears, "Orejas", PreviewFocus::Ear),
            (Step::Retranqueos, lock::EditSection::Lock, "Pestillos", PreviewFocus::Lock),
            (Step::Retranqueos, lock::EditSection::Glue, "Solapa de pegado", PreviewFocus::Glue),
            (Step::Fondo, lock::EditSection::All, "Tipos de fondo", PreviewFocus::Full),
        ];
        for (step, section, label, focus) in cards {
            if section == lock::EditSection::Ears && c.top != End::Tuck && c.base != End::Tuck {
                continue;
            }
            if section == lock::EditSection::Lock && c.top != End::Tuck {
                continue;
            }
            let mut sample = c;
            match focus {
                PreviewFocus::Full => {
                    sample.height = sample.faces[1].min(sample.faces[3]) * 0.7;
                }
                PreviewFocus::Glue => {
                    sample.top = End::Open;
                    sample.base = End::Open;
                    sample.height = (sample.glue * 2.4).clamp(28., 56.);
                    sample.inset = sample.inset.min(sample.height * 0.22);
                    sample.inset_bottom = sample.inset_bottom.min(sample.height * 0.22);
                    sample.bevel = sample.bevel.min(sample.height * 0.25);
                }
                PreviewFocus::Lock => {
                    sample.base = End::Open;
                    if !sample.front_lock.enabled {
                        sample.front_lock.enabled = true;
                    }
                }
                _ => {}
            }
            if step == Step::Fondo || (section == lock::EditSection::Ears && c.top != End::Tuck) {
                sample.top = End::Open;
            } else if section != lock::EditSection::Glue {
                sample.base = End::Open;
            }
            if choice_focused(ui, width, label, sample, false, focus) {
                self.start();
                self.carton = c;
                self.editing = Some(layout);
                self.edit_section = section;
                self.step = step;
            }
            ui.add_space(6.);
        }
        true
    }

    fn preview_focus(&self) -> PreviewFocus {
        match self.step {
            Step::Retranqueos => match self.edit_section {
                lock::EditSection::Glue => PreviewFocus::Glue,
                _ => PreviewFocus::TopSetback,
            },
            Step::FondoRetranqueo => PreviewFocus::BottomSetback,
            _ => PreviewFocus::Full,
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        self.fields.begin(ui, self.step.index());
        let c = &mut self.carton;
        let max_gap = (c.faces[1].min(c.faces[3]) * 0.25).min(5.);
        c.gap = c.gap.min(max_gap);
        let max_drop = c.faces.iter().copied().fold(c.height, f64::min) * 0.20;
        c.top_drop = c.top_drop.min(max_drop);
        c.front_offset = c.front_offset.clamp(-max_drop, max_drop);
        c.bottom_drop = c.bottom_drop.min(max_drop);
        let sample = Carton {
            height: 55.,
            top: End::Open,
            base: End::Open,
            ..Default::default()
        };
        let width = ui.available_width();
        let half_w = ((width - ui.spacing().item_spacing.x) / 2.).floor().max(140.);
        match self.step {
            Step::Medidas => {
                ui.strong("Dimensiones internas en mm");
                ui.horizontal_wrapped(|ui| {
                    if self.fields.mm(ui, "Largo", &mut c.faces[0], 10., 5000.) {
                        c.faces[2] = c.faces[0];
                    }
                    if self.fields.mm(ui, "Ancho", &mut c.faces[1], 10., 5000.) {
                        c.faces[3] = c.faces[1];
                    }
                    if self.fields.mm(ui, "Alto", &mut c.height, 10., 5000.) {
                        c.inset = c.inset.min(c.height * 0.25);
                        c.inset_bottom = c.inset_bottom.min(c.height * 0.25);
                        c.bevel = c.bevel.min(c.height * 0.25);
                    }
                });
                ui.label("Al cambiar largo o ancho se actualizan las dos caras opuestas.");
            }
            Step::Caras => {
                ui.strong("Ajusta cada cara por separado en mm");
                ui.horizontal_wrapped(|ui| {
                    for (label, w) in ["Largo 1", "Ancho 1", "Largo 2", "Ancho 2"]
                        .into_iter()
                        .zip(&mut c.faces)
                    {
                        self.fields.mm(ui, label, w, 10., 5000.);
                    }
                });
                if ui.button("Igualar caras opuestas").clicked() {
                    c.faces[2] = c.faces[0];
                    c.faces[3] = c.faces[1];
                }
            }
            Step::Tapa | Step::Fondo => {
                let top = self.step == Step::Tapa;
                ui.strong(if top {
                    "Tipo de tapa superior"
                } else {
                    "Tipo de fondo"
                });
                let options = if top {
                    &[
                        (End::Tuck, "Con solapa"),
                        (End::Seal, "Sellada"),
                        (End::Open, "Sin tapa"),
                    ][..]
                } else {
                    &[
                        (End::Tuck, "Con solapa"),
                        (End::Snap, "Semiautomático"),
                        (End::Auto, "Automático"),
                        (End::Seal, "Sellado"),
                    ][..]
                };
                let n = options.len() as f32;
                let w = ((width - ui.spacing().item_spacing.x * (n - 1.)) / n)
                    .floor()
                    .max(126.);
                ui.horizontal_wrapped(|ui| {
                    for &(kind, name) in options {
                        let mut model = sample;
                        let current = if top {
                            model.top = kind;
                            &mut c.top
                        } else {
                            model.base = kind;
                            &mut c.base
                        };
                        if choice(ui, w, name, model, *current == kind) {
                            *current = kind;
                        }
                    }
                });
                if !top && c.base == End::Auto {
                    ui.label("Fondo automático con dos alas para encolar y hendidos a 45°.");
                }
            }
            Step::Posicion => {
                ui.strong("Posición de la tapa superior");
                ui.horizontal(|ui| {
                    for (central, label) in
                        [(false, "Izquierda · cara 1"), (true, "Central · cara 3")]
                    {
                        if choice(
                            ui,
                            half_w,
                            label,
                            Carton {
                                top: End::Tuck,
                                central,
                                ..sample
                            },
                            c.central == central,
                        ) {
                            c.central = central;
                        }
                    }
                });
            }
            Step::Retranqueos => {
                let section = if self.editing.is_some() {
                    self.edit_section
                } else {
                    lock::EditSection::All
                };
                lock::controls(ui, &mut self.fields, c, &mut self.presets, section, width);
            }
            Step::FondoPosicion => {
                ui.strong("Posición de la solapa inferior");
                ui.horizontal(|ui| {
                    for (base_central, label) in
                        [(false, "Izquierda · cara 1"), (true, "Central · cara 3")]
                    {
                        if choice(
                            ui,
                            half_w,
                            label,
                            Carton {
                                base: End::Tuck,
                                base_central,
                                ..sample
                            },
                            c.base_central == base_central,
                        ) {
                            c.base_central = base_central;
                        }
                    }
                });
            }
            Step::FondoSemiPos => {
                ui.strong("Posición de las caras principales del fondo semiautomático");
                ui.horizontal(|ui| {
                    for (snap_swap, label) in
                        [(false, "Estándar · cara 1"), (true, "Invertida · cara 3")]
                    {
                        if choice(
                            ui,
                            half_w,
                            label,
                            Carton {
                                base: End::Snap,
                                snap_swap,
                                ..sample
                            },
                            c.snap_swap == snap_swap,
                        ) {
                            c.snap_swap = snap_swap;
                        }
                    }
                });
            }
            Step::FondoRetranqueo => {
                if c.base == End::Snap {
                    c.continuous_root = true;
                    c.snap_arcs = true;
                    c.second_style = false;
                }
                ui.strong("Retranqueo del fondo");
                separation(
                    ui,
                    &mut self.fields,
                    if c.base == End::Snap {Relief::Snap} else {Relief::Base},
                    &mut c.bottom_drop,
                    max_drop,
                );
            }
        }
    }

    fn visible(&self, step: Step) -> bool {
        if self.editing.is_some()
            && matches!(step, Step::Medidas | Step::Caras)
        {
            return false;
        }
        match step {
            Step::Posicion => self.carton.top == End::Tuck,
            Step::Retranqueos => {
                self.editing.is_none()
                    || self.edit_section == lock::EditSection::Glue
                    || self.carton.top == End::Tuck
                    || self.carton.base == End::Tuck
            }
            Step::FondoPosicion => self.carton.base == End::Tuck,
            Step::FondoSemiPos => self.carton.base == End::Snap,
            Step::FondoRetranqueo => matches!(self.carton.base, End::Snap | End::Tuck),
            _ => true,
        }
    }

    fn prev_step(&self) -> Option<Step> {
        let cur = self.step.index();
        (0..cur)
            .rev()
            .map(|i| STEPS[i].0)
            .find(|&s| self.visible(s))
    }

    fn next_step(&self) -> Option<Step> {
        let cur = self.step.index();
        (cur + 1..STEPS.len())
            .map(|i| STEPS[i].0)
            .find(|&s| self.visible(s))
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Document> {
        if !self.open {
            return None;
        }
        let size = ctx.screen_rect().size();
        let modal_w = (size.x - 32.).clamp(360., 1480.);
        let modal_h = (size.y - 32.).clamp(360., 940.);
        let mut result = None;

        let enter = !self.presets.adding
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

        if !self.presets.adding
            && ctx.input(|i| i.key_pressed(egui::Key::Backspace) && i.modifiers.is_none())
        {
            let prev = self.prev_step();
            if let Some(i) = self
                .fields
                .ids
                .iter()
                .position(|id| ctx.memory(|m| m.has_focus(*id)))
            {
                if self.fields.can_step_back(ctx, self.fields.ids[i]) {
                    if i > 0 {
                        ctx.input_mut(|inp| {
                            inp.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                        });
                        self.fields.select = Some(self.fields.ids[i - 1]);
                    } else if let Some(prev_step) = prev {
                        ctx.input_mut(|inp| {
                            inp.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                        });
                        ctx.memory_mut(|m| m.surrender_focus(self.fields.ids[i]));
                        self.step = prev_step;
                        self.fields.focus_last = true;
                    }
                }
            } else if let Some(prev_step) = prev {
                ctx.input_mut(|inp| inp.consume_key(egui::Modifiers::NONE, egui::Key::Backspace));
                self.step = prev_step;
                self.fields.focus_last = true;
            }
        }

        let modal = egui::Modal::new("carton_wizard".into());
        let response = modal.show(ctx, |ui| {
            ui.set_min_size(vec2(modal_w, modal_h));
            ui.set_max_size(vec2(modal_w, modal_h));
            ui.spacing_mut().item_spacing = vec2(10., 8.);
            ui.spacing_mut().button_padding = vec2(10., 6.);
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(12, 110, 142);
            ui.horizontal_wrapped(|ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(36., 34.), egui::Sense::hover());
                crate::icons::draw_category_icon(
                    ui.painter(),
                    icon,
                    crate::templates::CatalogCategory::Estuches,
                    BLUE,
                );
                ui.heading(
                    egui::RichText::new(if self.editing.is_some() {
                        match (self.step, self.edit_section) {
                            (Step::Retranqueos, lock::EditSection::Glue) => "Editar solapa de pegado",
                            (Step::Retranqueos, lock::EditSection::Ears) => "Editar orejas",
                            (Step::Retranqueos, lock::EditSection::Lock) => "Editar pestillos",
                            _ => "Editar estuche",
                        }
                    } else {
                        "Crear estuche"
                    })
                    .size(23.)
                    .strong(),
                );
                ui.weak("mm   ·   Tab siguiente campo   ·   Backspace anterior   ·   Enter siguiente pestaña");
            });
            ui.horizontal_wrapped(|ui| {
                for &(step, name) in &STEPS {
                    if self.visible(step)
                        && ui
                            .selectable_label(
                                step == self.step,
                                egui::RichText::new(name).size(14.).strong(),
                            )
                            .clicked()
                    {
                        self.step = step;
                        if step != Step::Retranqueos {
                            self.edit_section = lock::EditSection::All;
                        }
                        self.fields.focus_last = false;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_default = self.defaults.step_matches(self.step, &self.carton);
                    let label = if is_default {
                        "✓ Guardado como predefinido"
                    } else {
                        "Guardar como predefinido"
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .size(12.5)
                            .strong()
                            .color(if is_default { GREEN } else { Color32::WHITE }),
                    )
                    .fill(if is_default {
                        Color32::from_rgba_unmultiplied(46, 204, 113, 28)
                    } else {
                        Color32::from_rgb(24, 58, 86)
                    });
                    if ui
                        .add(btn)
                        .on_hover_text("Guarda los valores de esta pestaña para que el próximo estuche nuevo empiece con este ajuste")
                        .clicked()
                    {
                        self.defaults.save_step(self.step, &self.carton);
                    }
                });
            });
            let steps: Vec<_> = STEPS
                .iter()
                .map(|&(s, _)| s)
                .filter(|&s| self.visible(s))
                .collect();
            let cur_idx = self.step.index();
            let done = steps.iter().filter(|&&s| s.index() <= cur_idx).count();
            ui.add(
                egui::ProgressBar::new(done as f32 / steps.len().max(1) as f32)
                    .fill(GREEN)
                    .desired_height(3.),
            );

            const FOOTER_H: f32 = 46.;
            let body_h = (ui.available_height() - FOOTER_H).max(160.);
            ui.allocate_ui_with_layout(
                vec2(modal_w, body_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_min_size(vec2(modal_w, body_h));
                    ui.set_max_size(vec2(modal_w, body_h));
                    let controls_max_h = if self.step == Step::Retranqueos {
                        (body_h * 0.50).max(160.)
                    } else {
                        (body_h * 0.44).max(120.)
                    };
                    egui::ScrollArea::vertical()
                        .id_salt("carton_controls")
                        .max_height(controls_max_h)
                        .show(ui, |ui| {
                            ui.set_min_width(modal_w);
                            ui.set_max_width(modal_w);
                            self.controls(ui);
                            self.fields.finish(ui);
                        });
                    if self.editing.is_some()
                        && (self.carton.imported_top || self.carton.imported_base)
                    {
                        ui.label(
                            "Vista aproximada. Se sustituirá el cierre importado que modifiques.",
                        );
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(RED, error);
                    }
                    ui.add_space(8.);
                    let mut model = self.carton;
                    let step_idx = self.step.index();
                    if step_idx < Step::Tapa.index() && self.editing.is_none() {
                        model.top = End::Open;
                    }
                    if step_idx < Step::Fondo.index() && self.editing.is_none() {
                        model.base = End::Open;
                    }
                    let preview_h = ui.available_height().max(120.);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(modal_w, preview_h), egui::Sense::hover());
                    ui.painter().rect_filled(r, 7., BG);
                    if self.step == Step::Retranqueos && self.edit_section != lock::EditSection::Glue {
                        lock::preview(ui, r, model);
                    } else {
                        preview_focused(ui, r, model, true, self.preview_focus());
                    }
                },
            );

            ui.separator();
            ui.horizontal(|ui| {
                ui.colored_label(BLUE, "━ Corte");
                ui.colored_label(RED, "━ Hendido");
                if ui.button("Cancelar").clicked() {
                    self.open = false;
                }
                let prev = self.prev_step();
                let next = self.next_step();
                if ui
                    .add_enabled(prev.is_some(), egui::Button::new("Atrás"))
                    .clicked()
                {
                    self.step = prev.unwrap();
                    self.fields.focus_last = false;
                } else {
                    let edit = self.editing.is_some();
                    let primary = if edit {
                        "Aplicar cambios"
                    } else if next.is_none() {
                        "Crear estuche"
                    } else {
                        "Siguiente →"
                    };
                    let confirm = ui
                        .add_enabled(
                            !self.fields.invalid,
                            egui::Button::new(
                                egui::RichText::new(primary).size(15.).strong().color(BG),
                            )
                            .fill(GREEN),
                        )
                        .clicked();
                    if !self.fields.invalid && (confirm || enter) {
                        if let Some(step) = next {
                            if confirm && edit {
                                result = Some(self.carton.document());
                            } else {
                                self.step = step;
                                self.fields.focus_last = false;
                            }
                        } else {
                            result = Some(self.carton.document());
                        }
                    }
                }
            });
        });
        if response.should_close() {
            self.open = false;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planar::PlanarGraph;

    #[test]
    fn all_closures_form_connected_panels() {
        for top in [End::Tuck, End::Seal, End::Open] {
            for base in [End::Tuck, End::Seal, End::Open, End::Snap, End::Auto] {
                for alt in [false, true] {
                    let c = Carton {
                        top,
                        base,
                        central: alt,
                        base_central: !alt,
                        faces: if alt {
                            [60., 120., 60., 120.]
                        } else {
                            [170., 170., 171.5, 170.]
                        },
                        second_style: alt,
                        reinforced: alt,
                        angled: alt,
                        short: alt,
                        straight: alt,
                        round_lock: !alt,
                        inset: if alt { 2. } else { 0. },
                        ..Default::default()
                    };
                    let doc = c.document();
                    let mut graph = PlanarGraph::default();
                    graph.ensure_updated(&doc, None);
                    let count = |end| match end {
                        End::Open => 0,
                        End::Auto => 6,
                        _ => 4,
                    };
                    let expected = 5 + count(top) + count(base);
                    assert_eq!(graph.solid_face_count(), expected, "{top:?} {base:?} {alt}");
                    assert_eq!(graph.hinges.len(), expected - 1, "{top:?} {base:?} {alt}");
                    for s in doc.segments.iter().filter(|s| s.kind == Cut) {
                        for p in [s.p1, s.p2] {
                            assert_eq!(
                                doc.segments
                                    .iter()
                                    .filter(|e| e.kind == Cut
                                        && (e.p1.dist(p) < 1e-6 || e.p2.dist(p) < 1e-6))
                                    .count(),
                                2
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn independent_panels_and_lid_position() {
        for central in [true, false] {
            let c = Carton {
                faces: [170., 170., 171.5, 170.],
                central,
                ..Default::default()
            };
            let doc = c.document();
            assert!(doc
                .segments
                .iter()
                .any(|s| s.p1 == Vec2::new(0., 0.) && s.p2 == Vec2::new(0., c.height - c.inset)));
            for x in [170., 340., 511.5, 681.5] {
                assert!(doc
                    .segments
                    .iter()
                    .any(|s| s.p1 == Vec2::new(x, 0.) && s.p2 == Vec2::new(x, c.height)));
            }
            let hinge = doc
                .segments
                .iter()
                .find(|s| s.kind == Fold && s.p1.y > c.height)
                .unwrap();
            assert_eq!(hinge.p1.x, if central { 340. } else { 0. });
            assert_eq!(hinge.p2.x, if central { 511.5 } else { 170. });
        }
    }

    #[test]
    fn ear_styles_setbacks_and_shared_cut() {
        for central in [true, false] {
            for gap in [0., 1.5] {
                for drop in [0., 1.5] {
                    let mut paths = Vec::new();
                    for ear in 0..6 {
                        let c = Carton {
                            ear,
                            central,
                            gap,
                            top_drop: drop,
                            bottom_drop: drop,
                            ..Default::default()
                        };
                        let doc = c.document();
                        assert!(doc.segments.iter().any(|s| s.kind == Fold
                            && s.p1
                                == Vec2::new(
                                    if central { 120. } else { 120. + gap },
                                    160. - drop
                                )
                            && s.p2
                                == Vec2::new(
                                    if central { 180. - gap } else { 180. },
                                    160. - drop
                                )));
                        assert!(doc.segments.iter().any(|s| s.kind == Fold
                            && s.p1.y == -drop && s.p2.y == -drop
                            && s.p1.x >= 120. && s.p2.x <= 180. && s.length() > 50.));
                        let mut graph = PlanarGraph::default();
                        graph.ensure_updated(&doc, None);
                        assert_eq!(graph.solid_face_count(), 13, "{central} {gap} {drop} {ear}");
                        assert_eq!(graph.hinges.len(), 12);
                        assert!(!paths.contains(&doc.segments));
                        paths.push(doc.segments);
                    }
                }
            }
        }
    }

    #[test]
    fn change_closure_preserves_manual_work_and_history() {
        let c = Carton {
            faces: [170., 170., 170., 170.],
            latch: true,
            ..Default::default()
        };
        let mut doc = c.document();
        doc.add_segment(Vec2::new(10., 10.), Vec2::new(25., 10.), Cut, None, None);
        let last = doc.segments.last().unwrap().clone();
        let original = doc.snapshot();
        let next = Carton {
            base: End::Auto,
            top_drop: 2.,
            ear: 5,
            ..c
        };
        Layout::detect(&doc).unwrap().apply(&mut doc, next).unwrap();
        assert!(doc.segments.contains(&last));
        for seg in next.document().segments {
            assert!(doc
                .segments
                .iter()
                .any(|e| e.kind == seg.kind && e.p1 == seg.p1 && e.p2 == seg.p2));
        }
        assert_eq!(doc.segments.len(), next.document().segments.len() + 1);
        assert!(doc.undo());
        assert_eq!(original, doc.snapshot());
        assert!(doc.redo());
        let saved = serde_json::to_string(&doc).unwrap();
        let reopened: Document = serde_json::from_str(&saved).unwrap();
        assert_eq!(Layout::detect(&reopened).unwrap().params, next);
    }

    #[test]
    fn legacy_tuck_is_not_a_tray_or_b1() {
        use crate::parts::PartKind;
        use crate::templates::*;
        assert!(!PartKind::CARTON.contains(&PartKind::Handle));
        assert!(!PartKind::CARTON.contains(&PartKind::SideLocks));
        assert!(Layout::detect(&generate_tray(&TrayParams::default())).is_none());
        assert!(Layout::detect(&generate_b1_sin_retranqueos(50., 110., 180.)).is_none());
        let mut doc = generate_tuck_box(&TuckBoxParams::default());
        let layout = Layout::detect(&doc).unwrap();
        layout
            .apply(
                &mut doc,
                Carton {
                    base: End::Auto,
                    ..layout.params
                },
            )
            .unwrap();
        let mut graph = PlanarGraph::default();
        graph.ensure_updated(&doc, None);
        assert_eq!(graph.solid_face_count(), 15);
    }

    #[test]
    fn wheel_and_slider_keep_the_carton_fields_in_sync() {
        use egui::{Event,Modifiers,MouseWheelUnit,PointerButton};
        let ctx = egui::Context::default();
        let mut wizard=Wizard::default();
        wizard.start();
        wizard.step=Step::Retranqueos;
        wizard.carton.latch=true;
        let run=|wizard:&mut Wizard,events| {
            let mut raw=egui::RawInput{
                screen_rect:Some(Rect::from_min_size(pos2(0.,0.),vec2(1600.,1000.))),
                events,..Default::default()
            };
            crate::numeric::route(&ctx,&mut raw);
            let _=ctx.run(raw, |ctx| {wizard.show(ctx);});
            assert_eq!(ctx.input(|i|i.smooth_scroll_delta.y),0.);
        };
        for _ in 0..3 {run(&mut wizard,vec![]);}
        let id = wizard
            .fields
            .ids
            .iter()
            .copied()
            .find(|id| wizard.fields.text.get(id).map(String::as_str) == Some("12.00"))
            .expect("Radio leng. input must exist in Retranqueos");
        let input=ctx.read_response(id).unwrap().rect;
        let turn=|p,delta| vec![Event::PointerMoved(p),Event::MouseWheel{
            unit:MouseWheelUnit::Line,delta:vec2(0.,delta),modifiers:Modifiers::NONE}];
        run(&mut wizard,turn(input.center(),1.));
        assert_eq!(wizard.carton.tongue_radius,12.1);
        assert_eq!(wizard.fields.text[&id],"12.10");
        assert_eq!(wizard.carton.tongue,18.);
        let rail=input.center_bottom()+vec2(0.,12.);
        run(&mut wizard,turn(rail,-1.));
        assert_eq!(wizard.carton.tongue_radius,12.);
        let click=|pos,pressed| Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE};
        run(&mut wizard,vec![Event::PointerMoved(rail),click(rail,true)]);
        let left=rail-vec2(96.,0.);
        run(&mut wizard,vec![Event::PointerMoved(left)]);
        run(&mut wizard,vec![click(left,false)]);
        assert!(wizard.carton.tongue_radius<5.);
        assert_eq!(wizard.fields.text[&id],format!("{:.2}",wizard.carton.tongue_radius));
        wizard.step=Step::Medidas;
        for _ in 0..2 {run(&mut wizard,vec![]);}
        let p=ctx.read_response(wizard.fields.ids[0]).unwrap().rect.center();
        run(&mut wizard,turn(p,-1.));
        run(&mut wizard,vec![]);
        assert_eq!(wizard.carton.faces,[119.,60.,119.,60.]);
    }

    #[test]
    fn tab_selects_whole_number_and_enter_confirms() {
        use egui::{Event, Key};
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        for events in [
            vec![],
            vec![],
            vec![Event::Text("171,5".into())],
            vec![key(Key::Tab)],
            vec![Event::Text("68".into())],
            vec![key(Key::Tab)],
            vec![Event::Text("215".into())],
            vec![key(Key::Enter)],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    wizard.show(ctx);
                },
            );
        }
        assert_eq!(wizard.carton.faces, [171.5, 68., 171.5, 68.]);
        assert_eq!(wizard.carton.height, 215.);
        assert_eq!(wizard.step, Step::Caras);
    }

    #[test]
    fn snap_bottom_matches_stepped_side_flap_profile() {
        let c = Carton {
            faces: [97., 97., 97., 97.],
            height: 201.5,
            base: End::Snap,
            ..Default::default()
        };
        let doc = c.document();
        let mut graph = PlanarGraph::default();
        graph.ensure_updated(&doc, None);
        assert_eq!(graph.solid_face_count(), 13);
        assert_eq!(graph.hinges.len(), 12);
        // Panel 1 (x in 97..194) has a flat bottom at y = -47.5 and a vertical step before the diagonal to (194, 0).
        assert!(doc.segments.iter().any(|s| s.kind == Cut
            && (s.p1.y - (-47.5)).abs() < 0.01
            && (s.p2.y - (-47.5)).abs() < 0.01
            && s.p1.x >= 97.
            && s.p2.x <= 194.));
        assert!(doc.segments.iter().any(|s| s.kind == Cut
            && (s.p1.x - s.p2.x).abs() < 0.01
            && s.p1.x > 140.
            && s.p1.x < 150.
            && (s.p1.y - s.p2.y).abs() > 15.));
        // Panel 2 (x in 194..291) has a centered notch at y = -48.5.
        assert!(doc.segments.iter().any(|s| s.kind == Cut
            && (s.p1.y - (-48.5)).abs() < 0.01
            && (s.p2.y - (-48.5)).abs() < 0.01
            && s.p1.x > 210.
            && s.p2.x < 275.));
    }

    #[test]
    fn wizard_renders_every_step() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        assert_eq!(wizard.carton.ear, 4, "Estilo 5 (index 4) should be default");
        for &(step, _) in &STEPS {
            wizard.step = step;
            let _ = ctx.run(Default::default(), |ctx| {
                assert!(wizard.show(ctx).is_none());
            });
            assert!(wizard.open);
        }
    }

    #[test]
    fn fondo_is_last_base_tab_and_snap_adds_related_tabs() {
        let mut wizard = Wizard::default();
        wizard.start();

        // With Sellado or Automático, Fondo is the very last visible tab
        for base in [End::Seal, End::Auto] {
            wizard.carton.base = base;
            let visible: Vec<_> = STEPS
                .iter()
                .map(|&(s, _)| s)
                .filter(|&s| wizard.visible(s))
                .collect();
            assert_eq!(
                visible.last().copied(),
                Some(Step::Fondo),
                "Fondo should be last tab for {base:?}"
            );
        }

        // With Semiautomático (Snap), Posición fondo and Retranqueo inf. appear after Fondo
        wizard.carton.base = End::Snap;
        let visible: Vec<_> = STEPS
            .iter()
            .map(|&(s, _)| s)
            .filter(|&s| wizard.visible(s))
            .collect();
        let fondo_pos = visible.iter().position(|&s| s == Step::Fondo).unwrap();
        assert_eq!(
            &visible[fondo_pos..],
            &[
                Step::Fondo,
                Step::FondoSemiPos,
                Step::FondoRetranqueo,
            ]
        );

        // With Con solapa (Tuck), Posición fondo and Retranqueo inf. appear after Fondo
        wizard.carton.base = End::Tuck;
        let visible: Vec<_> = STEPS
            .iter()
            .map(|&(s, _)| s)
            .filter(|&s| wizard.visible(s))
            .collect();
        let fondo_pos = visible.iter().position(|&s| s == Step::Fondo).unwrap();
        assert_eq!(
            &visible[fondo_pos..],
            &[Step::Fondo, Step::FondoPosicion, Step::FondoRetranqueo]
        );
    }

    #[test]
    fn glue_insets_latch_offsets_and_snap_swap_scale_build_valid_graphs() {
        let def = Carton::default();
        assert_eq!(def.inset, 0.);
        assert_eq!(def.inset_bottom, 0.);
        assert_eq!(def.ear, 4);

        let c = Carton {
            inset: 3.,
            inset_bottom: 4.,
            latch: true,
            latch_x: 12.,
            latch_y: 4.,
            latch_offset: 2.,
            tongue_radius: 6.,
            base: End::Snap,
            snap_swap: true,
            snap_scale: 1.25,
            ..def
        };
        let doc = c.document();
        let mut graph = PlanarGraph::default();
        graph.ensure_updated(&doc, None);
        assert_eq!(graph.solid_face_count(), 13);
        assert_eq!(graph.hinges.len(), 12);

        // Red crease line of tongue stays strictly at y = height + depth even when latch_offset > 0
        let fold_y = c.height + c.faces[1].min(c.faces[3]);
        assert!(doc.segments.iter().any(|s| s.kind == Fold
            && (s.p1.y - fold_y).abs() < 1e-6
            && (s.p2.y - fold_y).abs() < 1e-6));
        // L-cut horizontal segment sits at y = fold_y + latch_offset with length a - latch_radius
        let l_cut_y = fold_y + c.latch_offset;
        assert!(doc.segments.iter().any(|s| s.kind == Cut
            && (s.p1.y - l_cut_y).abs() < 1e-6
            && (s.p2.y - l_cut_y).abs() < 1e-6
            && ((s.p1.x - s.p2.x).abs() - (c.latch_x - c.latch_radius)).abs() < 0.05));
        // Rounded elbow has diagonal arc segments between l_cut_y and l_cut_y - latch_radius
        assert!(doc.segments.iter().any(|s| s.kind == Cut
            && s.p1.y.max(s.p2.y) <= l_cut_y + 1e-5
            && s.p1.y.min(s.p2.y) >= l_cut_y - c.latch_radius - 1e-5
            && (s.p1.x - s.p2.x).abs() > 0.01
            && (s.p1.y - s.p2.y).abs() > 0.01));

        // Also check latch_offset = 0 with latch_radius = 1.0 still builds a 13-face connected graph
        let c_flush = Carton {
            latch: true,
            latch_offset: 0.,
            latch_radius: 1.,
            ..def
        };
        let doc_flush = c_flush.document();
        let mut g_flush = PlanarGraph::default();
        g_flush.ensure_updated(&doc_flush, None);
        assert_eq!(g_flush.solid_face_count(), 13);
        assert_eq!(g_flush.hinges.len(), 12);
    }

    #[test]
    fn strip_spans_four_carton_walls_with_one_entry_and_intact_folds() {
        use crate::parts::{apply_single_part, AppliedPartOp, PartKind, PartParams};
        let c = Carton { top_drop: 1., front_offset: 2., ..Default::default() };
        let mut doc = c.document();
        let original = doc.segments.len();
        let graph = crate::planar::build_planar_graph(&doc, None);
        let centers = [270., 60., 330., 150.].into_iter().map(|x| {
            graph.faces[graph.face_at_point(Vec2::new(x, 80.)).unwrap()].centroid
        }).collect();
        let op = AppliedPartOp {
            kind: PartKind::TearStrip, target_face_centroid: None, target_face_centroids: centers, target_click_pt: None,
            params: PartParams { length: 10., clearance: 4., width: 11., depth: 4., ..Default::default() },
        };
        apply_single_part(&mut doc, None, &op).unwrap();
        let cuts = &doc.segments[original..];
        assert_eq!(cuts.len(), 2 + 25 * 2);
        assert!(cuts[0].p1.x == 4. && cuts[1].p2.x == 4.);
        assert!(cuts.last().unwrap().p2.x > 350.);
        let after = crate::planar::build_planar_graph(&doc, None);
        assert_eq!((after.solid_face_count(), after.hinges.len()), (13, 12));
        for h in &graph.hinges {
            assert!(after.hinges.iter().any(|j| (j.p1 == h.p1 && j.p2 == h.p2)
                || (j.p1 == h.p2 && j.p2 == h.p1)));
        }
    }

    #[test]
    fn front_edge_tracks_lid_and_preserves_connected_walls_when_reedited() {
        for central in [false, true] {
            for top_drop in [0., 1.5] {
                for front_offset in [-4., -1.5, -0.5, 0., 2.] {
                    let c = Carton { central, top_drop, front_offset, ..Default::default() };
                    let mut doc = c.document();
                    let left = if central { 0. } else { 180. };
                    let y = c.height + front_offset;
                    let bevel = front_offset.max(0.);
                    assert!(doc.segments.iter().any(|s| s.kind == Cut
                        && s.p1 == Vec2::new(left + bevel, y)
                        && s.p2 == Vec2::new(left + 120. - bevel, y)));
                    if bevel > 0. {
                        assert!(doc.segments.iter().any(|s| s.kind == Cut
                            && s.p1 == Vec2::new(left, c.height)
                            && s.p2 == Vec2::new(left + bevel, y)));
                    }
                    let mut graph = PlanarGraph::default();
                    graph.ensure_updated(&doc, None);
                    assert_eq!((graph.solid_face_count(), graph.hinges.len()), (13, 12), "{c:?}");
                    let layout = layout::Layout::detect(&doc).unwrap();
                    assert_eq!(layout.params, c);
                    layout.apply(&mut doc, Carton { front_offset: 1., ..c }).unwrap();
                    assert_eq!(doc.carton.unwrap().front_offset, 1.);
                }
            }
        }
    }

    #[test]
    fn snap_limits_match_on_both_sides_across_sizes_and_styles() {
        for (l,d) in [(120.,60.), (60.,120.), (300.,40.), (90.,90.), (30.,20.)] {
            for flags in 0..64 {
                let c = Carton {
                    faces: [l, d, l, d], snap_swap: flags & 1 != 0, short: flags & 2 != 0,
                    straight: flags & 4 != 0, second_style: flags & 8 != 0,
                    round_lock: flags & 16 != 0, angled: flags & 32 != 0,
                    snap_scale: if flags % 3 == 0 { 0.4 } else { 1.7 },
                    bottom_drop: 1., ..Default::default()
                };
                let doc = c.document();
                let x = if c.snap_swap { 0. } else { l + d };
                let inner = doc.segments.iter().find(|s| s.kind == Cut
                    && (s.p1.y + c.bottom_drop + d / 2.).abs() < 1e-6 && (s.p2.y - s.p1.y).abs() < 1e-6
                    && s.p1.x > x && s.p2.x < x + l).unwrap();
                let shoulder = inner.p1.x.min(inner.p2.x) - x;
                for left in [l, 2. * l + d] {
                    let mut sides = doc.segments.iter().filter(|s| s.kind == Cut && s.p1.y <= 1. && s.p2.y <= 1.
                        && s.p1.x.min(s.p2.x) >= left - 1e-6 && s.p1.x.max(s.p2.x) <= left + d + 1e-6);
                    let diag = sides.clone().find(|s| s.p2.y > s.p1.y
                        && (s.p2.x - s.p1.x).abs() > d * 0.3).unwrap();
                    assert!((-c.bottom_drop - diag.p1.y - shoulder).abs() < 1e-6, "{c:?}");
                    assert!(sides.all(|s| -c.bottom_drop - s.p1.y.min(s.p2.y) <= l * 0.5 + 1e-6), "{c:?}");
                }
            }
        }
    }

    #[test]
    fn snap_side_flap_vertex_distance_equals_window_inner_shoulder() {
        for snap_scale in [0.65, 1.0, 1.35] {
            for snap_swap in [false, true] {
                let c = Carton {
                    faces: [90., 90., 90., 90.],
                    height: 180.,
                    base: End::Snap,
                    snap_swap,
                    snap_scale,
                    straight: false,
                    ..Default::default()
                };
                let doc = c.document();
                // Window panel (role 2): Panel 0 if snap_swap else Panel 2
                let win_x0 = if snap_swap { 0. } else { 180. };
                let win_x1 = win_x0 + 90.;
                let mid_y = -45.; // -d * 0.5
                // Horizontal inner window segment at y = -45. gives x = distance from vertical fold to inner vertex
                let win_seg = doc
                    .segments
                    .iter()
                    .find(|s| {
                        s.kind == Cut
                            && (s.p1.y - mid_y).abs() < 1e-4
                            && (s.p2.y - mid_y).abs() < 1e-4
                            && s.p1.x >= win_x0
                            && s.p2.x <= win_x1
                    })
                    .expect("window inner horizontal segment");
                let inner_x_left = win_seg.p1.x.min(win_seg.p2.x);
                let horiz_dist = inner_x_left - win_x0;

                // Side flap (cara 2: Panel 1, x in 90..180): diagonal ends tangent to the circular relief
                // and starts at the vertex (foot_x, -step_y).
                let diag = doc
                    .segments
                    .iter()
                    .find(|s| {
                        s.kind == Cut
                            && s.p1.x >= 90. - 1e-4
                            && s.p1.x <= 180. + 1e-4
                            && s.p2.x >= 90. - 1e-4
                            && s.p2.x <= 180. + 1e-4
                            && s.p1.y < s.p2.y && s.p2.y <= 0.
                            && (s.p1.x - s.p2.x).abs() > 5.
                    })
                    .expect("side flap diagonal segment");
                let vert_dist = diag.p1.y.abs().max(diag.p2.y.abs());
                assert!(
                    (vert_dist - horiz_dist).abs() < 1e-6,
                    "scale={snap_scale} swap={snap_swap}: side vertex vertical dist {vert_dist} != window horizontal dist {horiz_dist}"
                );
            }
        }
    }

    #[test]
    fn modal_size_stays_constant_across_tabs_and_tabbing() {
        use egui::{Event, Key};
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        let screen = Some(egui::Rect::from_min_size(
            egui::pos2(0., 0.),
            vec2(1600., 1000.),
        ));
        let key = |k| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let run_frame = |wizard: &mut Wizard, events: Vec<Event>| -> egui::Rect {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: screen,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    wizard.show(ctx);
                },
            );
            ctx.memory(|m| {
                m.area_rect(egui::Id::new("carton_wizard"))
                    .expect("modal area rect")
            })
        };

        // Warm up two frames for initial layout
        let _ = run_frame(&mut wizard, vec![]);
        let baseline = run_frame(&mut wizard, vec![]);
        assert!(
            baseline.width() >= 1450.,
            "modal should be wider, got {}",
            baseline.width()
        );
        assert!(
            baseline.height() >= 920.,
            "modal should be taller, got {}",
            baseline.height()
        );

        // Tab through fields and type invalid value on Medidas
        for events in [
            vec![key(Key::Tab)],
            vec![Event::Text("1".into())], // invalid (< 10)
            vec![key(Key::Tab)],
            vec![key(Key::Tab)],
        ] {
            let rect = run_frame(&mut wizard, events);
            assert_eq!(rect.size(), baseline.size(), "size changed while tabbing");
            assert_eq!(rect.min, baseline.min, "position shifted while tabbing");
        }

        // Switch across every single tab and verify size & position never change
        for &(step, _) in &STEPS {
            wizard.step = step;
            let _ = run_frame(&mut wizard, vec![]);
            let rect = run_frame(&mut wizard, vec![]);
            assert_eq!(
                rect.size(),
                baseline.size(),
                "size changed on step {step:?}: {rect:?} vs {baseline:?}"
            );
            assert_eq!(
                rect.min, baseline.min,
                "position shifted on step {step:?}: {rect:?} vs {baseline:?}"
            );
        }
    }

    #[test]
    fn enter_advances_every_tab_and_backspace_steps_back() {
        use egui::{Event, Key};
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        let key = |k| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let step_frame = |wizard: &mut Wizard, events: Vec<Event>| -> Option<Document> {
            let mut out = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    out = wizard.show(ctx);
                },
            );
            out
        };

        // Initialize Medidas
        assert!(step_frame(&mut wizard, vec![]).is_none());
        assert!(step_frame(&mut wizard, vec![]).is_none());
        assert_eq!(wizard.step, Step::Medidas);

        // Press Enter through all visible tabs
        let visible_steps: Vec<_> = STEPS
            .iter()
            .map(|&(s, _)| s)
            .filter(|&s| wizard.visible(s))
            .collect();
        for &expected in &visible_steps[1..] {
            assert!(step_frame(&mut wizard, vec![key(Key::Enter)]).is_none());
            assert_eq!(
                wizard.step, expected,
                "Enter should advance to step {expected:?}"
            );
            assert!(step_frame(&mut wizard, vec![]).is_none());
        }
        // Enter on last tab creates document
        assert!(step_frame(&mut wizard, vec![key(Key::Enter)]).is_some());

        // Start on Tapa (no inputs) -> Backspace goes to Caras (last input Ancho 2)
        wizard.step = Step::Tapa;
        step_frame(&mut wizard, vec![]);
        step_frame(&mut wizard, vec![]);
        step_frame(&mut wizard, vec![key(Key::Backspace)]);
        assert_eq!(wizard.step, Step::Caras);
        step_frame(&mut wizard, vec![]);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            wizard.fields.ids.last().copied(),
            "Backspace into Caras should focus last input"
        );

        // Backspace 3 times through Caras inputs (index 3 -> 2 -> 1 -> 0)
        for expected_idx in [2usize, 1, 0] {
            step_frame(&mut wizard, vec![key(Key::Backspace)]);
            step_frame(&mut wizard, vec![]);
            assert_eq!(wizard.step, Step::Caras);
            assert_eq!(
                ctx.memory(|m| m.focused()),
                Some(wizard.fields.ids[expected_idx]),
                "Backspace should focus Caras input {expected_idx}"
            );
        }

        // Backspace on first input of Caras jumps back to Medidas (last input Alto)
        step_frame(&mut wizard, vec![key(Key::Backspace)]);
        assert_eq!(wizard.step, Step::Medidas);
        step_frame(&mut wizard, vec![]);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            wizard.fields.ids.last().copied(),
            "Backspace from first input of Caras should focus Alto in Medidas"
        );

        // Typing inside Alto and pressing Backspace deletes a character instead of jumping back
        step_frame(&mut wizard, vec![Event::Text("185".into())]);
        assert_eq!(wizard.carton.height, 185.);
        step_frame(&mut wizard, vec![key(Key::Backspace)]);
        assert_eq!(wizard.step, Step::Medidas);
        assert_eq!(wizard.carton.height, 18.);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            wizard.fields.ids.last().copied(),
            "Backspace while mid-typing should delete character, not leave field"
        );
    }

    #[test]
    fn carton_defaults_store_persists_per_tab_and_layout_applies_glue_ears_lock() {
        let dir = std::env::temp_dir().join("troqueles_vicente_carton_defaults_test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("carton_defaults.json");

        let mut store = CartonDefaultsStore::from_path(Some(path.clone()));
        let mut c = Carton::default();
        c.faces = [150., 70., 150., 70.];
        c.height = 200.;
        store.save_step(Step::Medidas, &c);
        c.glue = 20.;
        c.bevel = 5.;
        c.ear = 2;
        c.front_lock.enabled = true;
        c.front_lock.thumb_notch = true;
        store.save_step(Step::Retranqueos, &c);
        c.base = End::Auto;
        store.save_step(Step::Fondo, &c);

        let reloaded = CartonDefaultsStore::from_path(Some(path));
        assert!(reloaded.step_matches(Step::Medidas, &c));
        assert!(reloaded.step_matches(Step::Retranqueos, &c));
        assert!(reloaded.step_matches(Step::Fondo, &c));
        assert_eq!(reloaded.defaults.faces, [150., 70., 150., 70.]);
        assert_eq!(reloaded.defaults.height, 200.);
        assert_eq!(reloaded.defaults.glue, 20.);
        assert_eq!(reloaded.defaults.ear, 2);
        assert!(reloaded.defaults.front_lock.thumb_notch);
        assert_eq!(reloaded.defaults.base, End::Auto);

        // Layout::detect + Layout::apply must cleanly update glue flap, ears, and locks a posteriori
        let base_c = Carton::default();
        let mut doc = base_c.document();
        let layout = Layout::detect(&doc).expect("carton layout must be detected");
        let mut edited = layout.params;
        edited.glue = 22.;
        edited.bevel = 6.;
        edited.ear = 1;
        edited.front_lock.enabled = true;
        edited.front_lock.thumb_notch = true;
        layout.apply(&mut doc, edited).expect("apply glue/ears/lock edit");
        assert_eq!(doc.carton.unwrap().glue, 22.);
        assert_eq!(doc.carton.unwrap().ear, 1);
        assert!(doc.carton.unwrap().front_lock.thumb_notch);

        let mut graph = PlanarGraph::default();
        graph.ensure_updated(&doc, None);
        assert!(graph.solid_face_count() >= 10);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
