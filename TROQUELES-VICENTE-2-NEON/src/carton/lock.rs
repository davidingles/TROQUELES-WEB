use super::*;
use std::fs;
use std::path::PathBuf;

fn default_thumb_radius() -> f64 {
    9.
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct FrontLock {
    pub enabled: bool,
    #[serde(default)]
    pub thumb_notch: bool,
    #[serde(default = "default_thumb_radius")]
    pub thumb_radius: f64,
    pub(super) width: f64,
    pub(super) reach: f64,
    pub(super) setback: f64,
    radius: f64,
    clearance: f64,
    slot_depth: f64,
    slot_radius: f64,
    pub(super) tongue_inset: f64,
    pub(super) shaped_ears: bool,
    ear_height: f64,
    ear_root: f64,
    bevel: f64,
    ear_gap: f64,
}

impl Default for FrontLock {
    fn default() -> Self {
        Self {
            enabled: false,
            thumb_notch: false,
            thumb_radius: default_thumb_radius(),
            width: 25.,
            reach: 17.,
            setback: 20.,
            radius: 6.,
            clearance: 1.5,
            slot_depth: 2.25,
            slot_radius: 1.5,
            tongue_inset: 0.75,
            shaped_ears: false,
            ear_height: 44.912,
            ear_root: 8.5,
            bevel: 3.,
            ear_gap: 2.25,
        }
    }
}

impl Carton {
    pub(super) fn lock_profile(&self) -> FrontLock {
        let mut f = self.front_lock;
        let lid = self.faces[if self.central { 2 } else { 0 }];
        let front = self.faces[if self.central { 0 } else { 2 }];
        let side = if self.latch {
            self.latch_x.clamp(0.5, lid * 0.35)
        } else {
            0.
        };
        // Both components must fit even with unequal, independently edited faces.
        let available = (lid - 2. * side - 1.).min(front * 0.75).max(1.5);
        f.clearance = f.clearance.clamp(0., available * 0.4);
        f.width = f.width.clamp(1., (available - f.clearance).max(1.));
        f.reach = f.reach.clamp(1., self.faces[1].min(self.faces[3]) * 0.8);
        f.setback = f.setback.clamp(1., self.height * 0.45);
        f.radius = f.radius.clamp(0., f.reach.min(f.width * 0.48));
        f.slot_depth = f.slot_depth.clamp(0.5, (self.tongue * 0.65).max(0.5));
        f.slot_radius = f
            .slot_radius
            .clamp(0., f.slot_depth.min(f.slot_width() * 0.48));
        f.tongue_inset = f
            .tongue_inset
            .clamp(0., (side - self.latch_radius - 0.2).max(0.));
        let d = self.faces[1].min(self.faces[3]);
        f.ear_height = f.ear_height.clamp(2., (d * 0.92).min(lid * 0.48));
        f.ear_root = f.ear_root.clamp(0.5, f.ear_height * 0.7);
        f.bevel = f.bevel.clamp(0., (f.ear_height - f.ear_root).min(d * 0.2));
        f.ear_gap = f.ear_gap.clamp(0., d * 0.25);
        let max_thumb = (f.width * 0.44)
            .min((f.setback - 1.).max(2.))
            .max(2.);
        f.thumb_radius = f.thumb_radius.clamp(2., max_thumb);
        f
    }

    pub(super) fn lock_ear_height(&self) -> Option<f64> {
        self.front_lock
            .shaped_ears
            .then(|| self.lock_profile().ear_height)
    }

    pub(super) fn with_lock(mut self) -> Self {
        self.top = End::Tuck;
        if self.front_lock == FrontLock::default() {
            self.luma_preset();
        }
        self.front_lock.enabled = true;
        self
    }

    pub(super) fn luma_preset(&mut self) {
        self.top = End::Tuck;
        self.front_lock = FrontLock {
            enabled: true,
            shaped_ears: true,
            ..Default::default()
        };
        self.latch = true;
        self.latch_x = 11.5;
        self.latch_y = 3.;
        self.latch_radius = 1.5;
        self.latch_offset = 1.5;
        self.tongue = 24.5;
        self.tongue_radius = 10.;
        self.round = true;
        self.top_drop = 1.5;
        self.front_offset = -1.5;
    }
}

impl FrontLock {
    fn slot_width(self) -> f64 {
        self.width + self.clearance
    }
}

impl Panel<'_> {
    /// Computes the `(y_clear, x_hueco)` collision-relief zone on an ear when `c.front_lock.enabled`.
    /// Returns `Some((y_clear, x_hueco))` if `ear_h` would reach past `(L - f.width - f.clearance) / 2`
    /// and collide with the folded macho/uñero in 3D.
    pub(super) fn ear_lock_hueco(w: f64, ear_h: f64, c: &Carton) -> Option<(f64, f64)> {
        if !c.front_lock.enabled {
            return None;
        }
        let f = c.lock_profile();
        let front_l = c.faces[if c.central { 0 } else { 2 }];
        let y_clear = ((front_l - f.width - f.clearance) * 0.5).max(0.);
        if ear_h <= y_clear + 0.5 {
            return None;
        }
        let notch_depth = if f.thumb_notch {
            (f.slot_depth + f.clearance + 6.).clamp(6., w * 0.45)
        } else {
            (f.slot_depth + f.clearance + 4.).clamp(4., w * 0.42)
        };
        let x_hueco = (w - notch_depth).max(2.);
        Some((y_clear.max(1.5), x_hueco))
    }

    pub(super) fn lock_ear(&mut self, i: usize, central: bool, c: &Carton) {
        let f = c.lock_profile();
        let w = self.width;
        let x = w - f.ear_gap;
        let y = f.ear_root + f.bevel;
        let tip = x - f.bevel - (f.ear_height - y) * 15_f64.to_radians().tan();
        let mut path = if let Some((y_clear, x_hueco)) =
            Self::ear_lock_hueco(w, f.ear_height, c)
        {
            if y_clear <= y {
                let x_top = tip.min(x_hueco);
                let y_step = y_clear.max(f.ear_root + 0.5);
                vec![
                    (0., f.ear_height),
                    (x_top, f.ear_height),
                    (x_top, y_step),
                    (x.min(x_hueco.max(x - f.bevel)), y_step),
                    (x, f.ear_root.min(y_step)),
                    (x, 0.),
                    (w, 0.),
                ]
            } else {
                let t = ((y_clear - y) / (f.ear_height - y).max(1e-6)).clamp(0., 1.);
                let x_at_clear = (x - f.bevel) + (tip - (x - f.bevel)) * t;
                if x_at_clear > x_hueco + 0.2 {
                    vec![
                        (0., f.ear_height),
                        (tip.min(x_hueco), f.ear_height),
                        (x_hueco, y_clear),
                        (x_at_clear, y_clear),
                        (x - f.bevel, y),
                        (x, f.ear_root),
                        (x, 0.),
                        (w, 0.),
                    ]
                } else {
                    vec![
                        (0., f.ear_height),
                        (tip, f.ear_height),
                        (x - f.bevel, y),
                        (x, f.ear_root),
                        (x, 0.),
                        (w, 0.),
                    ]
                }
            }
        } else {
            vec![
                (0., f.ear_height),
                (tip, f.ear_height),
                (x - f.bevel, y),
                (x, f.ear_root),
                (x, 0.),
                (w, 0.),
            ]
        };
        if !central && i == 3 {
            path.insert(0, (0., 0.));
        }
        if (i == 3) != central {
            for p in &mut path {
                p.0 = w - p.0;
            }
            self.fold(w - x, 0., w, 0.);
        } else {
            self.fold(0., 0., x, 0.);
        }
        self.cut(&path);
    }

    pub(super) fn male(&mut self, c: &Carton, offset: f64) {
        let f = c.lock_profile();
        let w = self.width;
        let a = (w - f.width) / 2.;
        let b = w - a;
        let bevel = offset.clamp(0., 3.).min(a * 0.8);
        for (x, dx, edge) in [(0., bevel, a), (w, -bevel, b)] {
            if bevel > 0. {
                self.cut(&[(x, 0.), (x + dx, offset), (edge, offset)]);
            } else {
                self.cut(&[(x, offset), (edge, offset)]);
            }
            self.cut(&[(edge, offset), (edge, offset - f.setback)]);
        }
        self.fold(a, offset - f.setback, b, offset - f.setback);
        self.fold(a, offset, b, offset);
        if f.thumb_notch {
            let cx = (a + b) * 0.5;
            let nr = f
                .thumb_radius
                .min((b - a) * 0.44)
                .min((f.setback - 0.8).max(1.5))
                .max(1.5);
            let mut notch = Vec::new();
            Self::push_arc(
                &mut notch,
                cx,
                offset,
                nr,
                std::f64::consts::PI,
                std::f64::consts::TAU,
                16,
            );
            self.curved_cut(&notch, &[(cx, offset, nr)]);
        }
        self.tongue(a, b, offset, f.reach, true, f.radius, 0.);
    }

    pub(super) fn lid_fold(&mut self, c: &Carton, side: f64, y: f64) {
        if self.sign < 0. || !c.front_lock.enabled {
            self.fold(side, y, self.width - side, y);
            return;
        }
        let f = c.lock_profile();
        let a = (self.width - f.slot_width()) / 2.;
        let b = self.width - a;
        self.fold(side, y, a, y);
        self.fold(b, y, self.width - side, y);
        self.tongue(a, b, y, f.slot_depth, true, f.slot_radius, 0.);
    }
}

/// Visual icon/thumbnail indicating which geometric feature each Retranqueos slider alters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SliderThumb {
    GlueWidth,
    GlueTopInset,
    GlueBotInset,
    GlueBevel,
    EarHeight,
    EarRoot,
    EarBevel,
    EarGap,
    FrontOffset,
    TopDrop,
    LockWidth,
    LockReach,
    LockSetback,
    LockRadius,
    LockClearance,
    SlotDepth,
    SlotRadius,
    TongueInset,
    ThumbNotchRadius,
    TongueLength,
    TongueRadius,
    LatchX,
    LatchY,
    LatchOffset,
    LatchRadius,
}

pub(super) fn draw_slider_thumb(p: &egui::Painter, r: Rect, thumb: SliderThumb) {
    p.rect_filled(r, 4., BG);
    p.rect_stroke(
        r,
        4.,
        (1.0_f32, Color32::from_rgb(51, 65, 85)),
        egui::StrokeKind::Inside,
    );
    let inner = r.shrink(4.);
    let x0 = inner.left();
    let x1 = inner.right();
    let xm = inner.center().x;
    let y0 = inner.top();
    let y1 = inner.bottom();
    let ym = inner.center().y;
    let w = inner.width();
    let h = inner.height();
    let hi = Color32::from_rgb(0x4a, 0xde, 0x80);
    let accent = Color32::from_rgb(0xfb, 0xbf, 0x24);
    let cut = (1.3_f32, BLUE);
    let fold = (1.3_f32, RED);
    let mark = (2.0_f32, hi);

    match thumb {
        SliderThumb::GlueWidth => {
            let fx = x0 + w * 0.45;
            p.line_segment([pos2(fx, y0), pos2(fx, y1)], fold);
            p.line_segment([pos2(fx, y0 + 3.), pos2(x0 + 3., y0 + 7.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 7.), pos2(x0 + 3., y1 - 7.)], cut);
            p.line_segment([pos2(x0 + 3., y1 - 7.), pos2(fx, y1 - 3.)], cut);
            p.line_segment([pos2(fx, y0), pos2(x1, y0)], cut);
            p.line_segment([pos2(fx, y1), pos2(x1, y1)], cut);
            p.line_segment([pos2(x0 + 3., ym), pos2(fx, ym)], mark);
        }
        SliderThumb::GlueTopInset => {
            let fx = x0 + w * 0.48;
            p.line_segment([pos2(fx, y0 + 7.), pos2(fx, y1)], fold);
            p.line_segment([pos2(fx, y0), pos2(fx, y0 + 7.)], cut);
            p.line_segment([pos2(fx, y0 + 7.), pos2(x0 + 4., y0 + 11.)], cut);
            p.line_segment([pos2(x0 + 4., y0 + 11.), pos2(x0 + 4., y1)], cut);
            p.line_segment([pos2(fx, y0), pos2(x1, y0)], cut);
            p.line_segment([pos2(fx - 4., y0), pos2(fx - 4., y0 + 7.)], mark);
        }
        SliderThumb::GlueBotInset => {
            let fx = x0 + w * 0.48;
            p.line_segment([pos2(fx, y0), pos2(fx, y1 - 7.)], fold);
            p.line_segment([pos2(fx, y1 - 7.), pos2(fx, y1)], cut);
            p.line_segment([pos2(fx, y1 - 7.), pos2(x0 + 4., y1 - 11.)], cut);
            p.line_segment([pos2(x0 + 4., y0), pos2(x0 + 4., y1 - 11.)], cut);
            p.line_segment([pos2(fx, y1), pos2(x1, y1)], cut);
            p.line_segment([pos2(fx - 4., y1 - 7.), pos2(fx - 4., y1)], mark);
        }
        SliderThumb::GlueBevel => {
            let fx = x0 + w * 0.52;
            p.line_segment([pos2(fx, y0 + 2.), pos2(fx, y1 - 2.)], fold);
            p.line_segment([pos2(x0 + 4., y0 + 9.), pos2(x0 + 4., y1 - 9.)], cut);
            p.line_segment([pos2(fx, y0 + 2.), pos2(x0 + 4., y0 + 9.)], mark);
            p.line_segment([pos2(x0 + 4., y1 - 9.), pos2(fx, y1 - 2.)], mark);
        }
        SliderThumb::EarHeight => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x1 - 5., y1 - 3.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., y0 + 2.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 2.), pos2(x1 - 12., y0 + 2.)], cut);
            p.line_segment([pos2(x1 - 12., y0 + 2.), pos2(x1 - 5., y1 - 9.)], cut);
            p.line_segment([pos2(x1 - 5., y1 - 9.), pos2(x1 - 5., y1 - 3.)], cut);
            p.line_segment([pos2(xm, y0 + 2.), pos2(xm, y1 - 3.)], mark);
        }
        SliderThumb::EarRoot => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x1 - 5., y1 - 3.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 3.), pos2(x1 - 13., y0 + 3.)], cut);
            p.line_segment([pos2(x1 - 13., y0 + 3.), pos2(x1 - 5., y1 - 11.)], cut);
            p.line_segment([pos2(x1 - 5., y1 - 11.), pos2(x1 - 5., y1 - 3.)], mark);
        }
        SliderThumb::EarBevel => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x1 - 4., y1 - 3.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 3.), pos2(x1 - 13., y0 + 3.)], cut);
            p.line_segment([pos2(x1 - 13., y0 + 3.), pos2(x1 - 8., y0 + 11.)], cut);
            p.line_segment([pos2(x1 - 8., y0 + 11.), pos2(x1 - 4., y1 - 8.)], mark);
            p.line_segment([pos2(x1 - 4., y1 - 8.), pos2(x1 - 4., y1 - 3.)], cut);
        }
        SliderThumb::EarGap => {
            p.line_segment([pos2(x0 + 3., y1 - 4.), pos2(x1 - 11., y1 - 4.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 4.), pos2(x0 + 3., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 3.), pos2(x1 - 11., y0 + 3.)], cut);
            p.line_segment([pos2(x1 - 11., y0 + 3.), pos2(x1 - 11., y1 - 4.)], cut);
            p.line_segment([pos2(x1 - 2., y0 + 3.), pos2(x1 - 2., y1 - 4.)], fold);
            p.line_segment([pos2(x1 - 11., y1 - 4.), pos2(x1 - 2., y1 - 4.)], mark);
        }
        SliderThumb::FrontOffset => {
            p.line_segment([pos2(x0, ym + 2.), pos2(x0 + 10., ym + 2.)], fold);
            p.line_segment([pos2(x1 - 10., ym + 2.), pos2(x1, ym + 2.)], fold);
            p.line_segment([pos2(x0 + 10., ym - 4.), pos2(x1 - 10., ym - 4.)], mark);
            p.line_segment([pos2(x0 + 10., y1), pos2(x0 + 10., ym - 4.)], fold);
            p.line_segment([pos2(x1 - 10., y1), pos2(x1 - 10., ym - 4.)], fold);
        }
        SliderThumb::TopDrop => {
            p.line_segment([pos2(x0, y0 + 5.), pos2(xm, y0 + 5.)], fold);
            p.line_segment([pos2(xm, y0 + 11.), pos2(x1, y0 + 11.)], mark);
            p.line_segment([pos2(xm, y0 + 5.), pos2(xm, y1)], fold);
        }
        SliderThumb::LockWidth => {
            let a = xm - 9.;
            let b = xm + 9.;
            p.line_segment([pos2(x0, ym), pos2(a, ym)], cut);
            p.line_segment([pos2(b, ym), pos2(x1, ym)], cut);
            p.line_segment([pos2(a, ym), pos2(a, y0 + 3.)], cut);
            p.line_segment([pos2(a, y0 + 3.), pos2(b, y0 + 3.)], cut);
            p.line_segment([pos2(b, y0 + 3.), pos2(b, ym)], cut);
            p.line_segment([pos2(a, ym), pos2(b, ym)], fold);
            p.line_segment([pos2(a, y0 + 8.), pos2(b, y0 + 8.)], mark);
        }
        SliderThumb::LockReach => {
            let a = xm - 8.;
            let b = xm + 8.;
            p.line_segment([pos2(x0, ym + 3.), pos2(a, ym + 3.)], cut);
            p.line_segment([pos2(b, ym + 3.), pos2(x1, ym + 3.)], cut);
            p.line_segment([pos2(a, ym + 3.), pos2(a, y0 + 2.)], cut);
            p.line_segment([pos2(a, y0 + 2.), pos2(b, y0 + 2.)], cut);
            p.line_segment([pos2(b, y0 + 2.), pos2(b, ym + 3.)], cut);
            p.line_segment([pos2(a, ym + 3.), pos2(b, ym + 3.)], fold);
            p.line_segment([pos2(xm, y0 + 2.), pos2(xm, ym + 3.)], mark);
        }
        SliderThumb::LockSetback => {
            let a = xm - 8.;
            let b = xm + 8.;
            p.line_segment([pos2(a, ym - 2.), pos2(b, ym - 2.)], fold);
            p.line_segment([pos2(a, y1 - 2.), pos2(b, y1 - 2.)], fold);
            p.line_segment([pos2(a, ym - 2.), pos2(a, y1 - 2.)], cut);
            p.line_segment([pos2(b, ym - 2.), pos2(b, y1 - 2.)], cut);
            p.line_segment([pos2(a, y0 + 2.), pos2(b, y0 + 2.)], cut);
            p.line_segment([pos2(xm, ym - 2.), pos2(xm, y1 - 2.)], mark);
        }
        SliderThumb::LockRadius => {
            let a = xm - 9.;
            let b = xm + 9.;
            p.line_segment([pos2(a, ym + 4.), pos2(b, ym + 4.)], fold);
            p.line_segment([pos2(a, ym + 4.), pos2(a, y0 + 7.)], cut);
            p.line_segment([pos2(b, ym + 4.), pos2(b, y0 + 7.)], cut);
            p.line_segment([pos2(a + 5., y0 + 2.), pos2(b - 5., y0 + 2.)], cut);
            p.circle_stroke(pos2(a + 4., y0 + 6.), 4., (1.8_f32, accent));
            p.circle_stroke(pos2(b - 4., y0 + 6.), 4., (1.8_f32, accent));
        }
        SliderThumb::LockClearance => {
            // Shows clearance on BOTH macho (top) and hembra (bottom) controlled by the same slider
            let a = xm - 10.;
            let b = xm + 10.;
            p.line_segment([pos2(x0, ym - 1.), pos2(a, ym - 1.)], fold);
            p.line_segment([pos2(b, ym - 1.), pos2(x1, ym - 1.)], fold);
            p.line_segment([pos2(a, ym - 1.), pos2(a, y0 + 2.)], cut);
            p.line_segment([pos2(a, y0 + 2.), pos2(b, y0 + 2.)], cut);
            p.line_segment([pos2(b, y0 + 2.), pos2(b, ym - 1.)], cut);
            p.line_segment([pos2(a, y0 + 6.), pos2(a + 4., y0 + 6.)], mark);
            p.line_segment([pos2(b - 4., y0 + 6.), pos2(b, y0 + 6.)], mark);
            p.line_segment([pos2(a + 3., y1 - 2.), pos2(b - 3., y1 - 2.)], cut);
            p.line_segment([pos2(a + 3., y1 - 2.), pos2(a + 3., ym + 3.)], mark);
            p.line_segment([pos2(b - 3., y1 - 2.), pos2(b - 3., ym + 3.)], mark);
        }
        SliderThumb::SlotDepth => {
            let a = xm - 10.;
            let b = xm + 10.;
            p.line_segment([pos2(x0, y1 - 5.), pos2(a, y1 - 5.)], fold);
            p.line_segment([pos2(b, y1 - 5.), pos2(x1, y1 - 5.)], fold);
            p.line_segment([pos2(a, y1 - 5.), pos2(a, y0 + 5.)], cut);
            p.line_segment([pos2(a, y0 + 5.), pos2(b, y0 + 5.)], cut);
            p.line_segment([pos2(b, y0 + 5.), pos2(b, y1 - 5.)], cut);
            p.line_segment([pos2(xm, y0 + 5.), pos2(xm, y1 - 5.)], mark);
        }
        SliderThumb::SlotRadius => {
            let a = xm - 10.;
            let b = xm + 10.;
            p.line_segment([pos2(x0, y1 - 4.), pos2(a, y1 - 4.)], fold);
            p.line_segment([pos2(b, y1 - 4.), pos2(x1, y1 - 4.)], fold);
            p.line_segment([pos2(a + 4., y0 + 4.), pos2(b - 4., y0 + 4.)], cut);
            p.circle_stroke(pos2(a + 4., y0 + 8.), 3.5, (1.8_f32, accent));
            p.circle_stroke(pos2(b - 4., y0 + 8.), 3.5, (1.8_f32, accent));
        }
        SliderThumb::TongueInset => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., ym)], cut);
            p.line_segment([pos2(x0 + 3., ym), pos2(x0 + 10., ym)], mark);
            p.line_segment([pos2(x0 + 10., ym), pos2(x0 + 10., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 10., y0 + 3.), pos2(x1 - 3., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 10., ym), pos2(x1 - 3., ym)], fold);
        }
        SliderThumb::ThumbNotchRadius => {
            let a = xm - 10.;
            let b = xm + 10.;
            let fy = y0 + h * 0.42;
            p.line_segment([pos2(a, y0 + 2.), pos2(a, y1 - 2.)], cut);
            p.line_segment([pos2(b, y0 + 2.), pos2(b, y1 - 2.)], cut);
            p.line_segment([pos2(a, fy), pos2(b, fy)], fold);
            let pts: Vec<egui::Pos2> = (0..=10)
                .map(|k| {
                    let t = std::f32::consts::PI * (k as f32 / 10.);
                    pos2(xm - 6. * t.cos(), fy + 6. * t.sin())
                })
                .collect();
            p.add(egui::Shape::line(pts, mark));
        }
        SliderThumb::TongueLength => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x1 - 3., y1 - 3.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., y0 + 3.)], cut);
            p.line_segment([pos2(x0 + 3., y0 + 3.), pos2(x1 - 3., y0 + 3.)], cut);
            p.line_segment([pos2(x1 - 3., y0 + 3.), pos2(x1 - 3., y1 - 3.)], cut);
            p.line_segment([pos2(xm, y0 + 3.), pos2(xm, y1 - 3.)], mark);
        }
        SliderThumb::TongueRadius => {
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x1 - 3., y1 - 3.)], fold);
            p.line_segment([pos2(x0 + 3., y1 - 3.), pos2(x0 + 3., y0 + 8.)], cut);
            p.line_segment([pos2(x1 - 3., y1 - 3.), pos2(x1 - 3., y0 + 8.)], cut);
            p.line_segment([pos2(x0 + 8., y0 + 3.), pos2(x1 - 8., y0 + 3.)], cut);
            p.circle_stroke(pos2(x0 + 7., y0 + 7.), 4., (1.8_f32, accent));
            p.circle_stroke(pos2(x1 - 7., y0 + 7.), 4., (1.8_f32, accent));
        }
        SliderThumb::LatchX => {
            p.line_segment([pos2(x0 + 2., ym), pos2(x0 + 11., ym)], mark);
            p.line_segment([pos2(x0 + 11., ym), pos2(x0 + 11., y1 - 2.)], cut);
            p.line_segment([pos2(x0 + 11., ym), pos2(x1 - 11., ym)], fold);
            p.line_segment([pos2(x1 - 11., ym), pos2(x1 - 2., ym)], mark);
            p.line_segment([pos2(x1 - 11., ym), pos2(x1 - 11., y1 - 2.)], cut);
        }
        SliderThumb::LatchY => {
            p.line_segment([pos2(x0 + 2., ym), pos2(x0 + 11., ym)], cut);
            p.line_segment([pos2(x0 + 11., ym), pos2(x0 + 11., y1 - 2.)], mark);
            p.line_segment([pos2(x0 + 11., ym), pos2(x1 - 11., ym)], fold);
            p.line_segment([pos2(x1 - 11., ym), pos2(x1 - 2., ym)], cut);
            p.line_segment([pos2(x1 - 11., ym), pos2(x1 - 11., y1 - 2.)], mark);
        }
        SliderThumb::LatchOffset => {
            p.line_segment([pos2(x0 + 2., ym - 4.), pos2(x0 + 11., ym - 4.)], cut);
            p.line_segment([pos2(x0 + 11., ym - 4.), pos2(x0 + 11., ym + 3.)], mark);
            p.line_segment([pos2(x0 + 11., ym + 3.), pos2(x1 - 11., ym + 3.)], fold);
            p.line_segment([pos2(x1 - 11., ym - 4.), pos2(x1 - 2., ym - 4.)], cut);
            p.line_segment([pos2(x1 - 11., ym - 4.), pos2(x1 - 11., ym + 3.)], mark);
        }
        SliderThumb::LatchRadius => {
            p.line_segment([pos2(x0 + 2., ym), pos2(x0 + 10., ym)], cut);
            p.line_segment([pos2(x0 + 14., ym + 4.), pos2(x0 + 14., y1 - 2.)], cut);
            p.line_segment([pos2(x0 + 14., ym), pos2(x1 - 4., ym)], fold);
            p.circle_stroke(pos2(x0 + 10., ym + 4.), 4., (1.8_f32, accent));
        }
    }
}

/// Persistent preset for the unified Retranqueos tab (pegado + orejas + retranqueos + pestillo/uñero).
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct RetranqueoPreset {
    pub name: String,
    #[serde(default)]
    pub builtin: bool,
    pub glue: f64,
    pub bevel: f64,
    pub inset: f64,
    pub inset_bottom: f64,
    pub ear: usize,
    pub gap: f64,
    pub top_drop: f64,
    pub front_offset: f64,
    pub front_lock: FrontLock,
    #[serde(default = "default_tongue")]
    pub tongue: f64,
    #[serde(default = "default_true")]
    pub round: bool,
    #[serde(default = "default_tongue_radius")]
    pub tongue_radius: f64,
    #[serde(default)]
    pub latch: bool,
    #[serde(default = "default_latch_x")]
    pub latch_x: f64,
    #[serde(default = "default_latch_y")]
    pub latch_y: f64,
    #[serde(default)]
    pub latch_offset: f64,
    #[serde(default = "default_latch_r")]
    pub latch_radius: f64,
}

fn default_tongue() -> f64 { 18. }
fn default_true() -> bool { true }
fn default_tongue_radius() -> f64 { 12. }
fn default_latch_x() -> f64 { 9. }
fn default_latch_y() -> f64 { 2. }
fn default_latch_r() -> f64 { 1. }

impl Default for RetranqueoPreset {
    fn default() -> Self {
        let c = Carton::default();
        Self::from_carton("Estándar".into(), &c, true)
    }
}

impl RetranqueoPreset {
    pub(super) fn from_carton(name: String, c: &Carton, builtin: bool) -> Self {
        Self {
            name,
            builtin,
            glue: c.glue,
            bevel: c.bevel,
            inset: c.inset,
            inset_bottom: c.inset_bottom,
            ear: c.ear,
            gap: c.gap,
            top_drop: c.top_drop,
            front_offset: c.front_offset,
            front_lock: c.front_lock,
            tongue: c.tongue,
            round: c.round,
            tongue_radius: c.tongue_radius,
            latch: c.latch,
            latch_x: c.latch_x,
            latch_y: c.latch_y,
            latch_offset: c.latch_offset,
            latch_radius: c.latch_radius,
        }
    }

    pub(super) fn apply_to(&self, c: &mut Carton, apply_glue: bool) {
        if apply_glue {
            c.glue = self.glue;
            c.bevel = self.bevel;
            c.inset = self.inset;
            c.inset_bottom = self.inset_bottom;
        }
        c.ear = self.ear;
        c.gap = self.gap;
        c.top_drop = self.top_drop;
        c.front_offset = self.front_offset;
        c.front_lock = self.front_lock;
        c.tongue = self.tongue;
        c.round = self.round;
        c.tongue_radius = self.tongue_radius;
        c.latch = self.latch;
        c.latch_x = self.latch_x;
        c.latch_y = self.latch_y;
        c.latch_offset = self.latch_offset;
        c.latch_radius = self.latch_radius;
    }

    pub(super) fn matches(&self, c: &Carton, check_glue: bool) -> bool {
        let approx = |a: f64, b: f64| (a - b).abs() < 0.05;
        let glue_ok = !check_glue
            || (approx(self.glue, c.glue)
                && approx(self.bevel, c.bevel)
                && approx(self.inset, c.inset)
                && approx(self.inset_bottom, c.inset_bottom));
        glue_ok
            && self.ear == c.ear
            && approx(self.gap, c.gap)
            && approx(self.top_drop, c.top_drop)
            && approx(self.front_offset, c.front_offset)
            && self.front_lock.enabled == c.front_lock.enabled
            && self.front_lock.thumb_notch == c.front_lock.thumb_notch
            && self.front_lock.shaped_ears == c.front_lock.shaped_ears
            && approx(self.front_lock.width, c.front_lock.width)
            && approx(self.front_lock.reach, c.front_lock.reach)
            && approx(self.front_lock.setback, c.front_lock.setback)
    }

    fn builtins() -> Vec<Self> {
        let standard = Self::from_carton("Estándar".into(), &Carton::default(), true);
        let mut luma = Carton::default();
        luma.luma_preset();
        let luma_preset = Self::from_carton("LUMA 33".into(), &luma, true);
        let mut unero = luma;
        unero.front_lock.thumb_notch = true;
        unero.front_lock.thumb_radius = 9.;
        let unero_preset = Self::from_carton("Pestillo + uñero".into(), &unero, true);
        vec![standard, luma_preset, unero_preset]
    }
}

pub(super) struct PresetStore {
    pub user: Vec<RetranqueoPreset>,
    pub adding: bool,
    pub draft_name: String,
    path: Option<PathBuf>,
}

impl Default for PresetStore {
    fn default() -> Self {
        Self::load()
    }
}

impl PresetStore {
    pub(super) fn load() -> Self {
        let path = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| {
                PathBuf::from(dir)
                    .join("TroquelesVicente")
                    .join("retranqueos_presets.json")
            });
        Self::from_path(path)
    }

    fn from_path(path: Option<PathBuf>) -> Self {
        let mut user: Vec<RetranqueoPreset> = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        for p in &mut user {
            p.builtin = false;
        }
        Self {
            user,
            adding: false,
            draft_name: String::new(),
            path,
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_vec_pretty(&self.user) {
            let _ = fs::write(path, json);
        }
    }

    pub(super) fn upsert(&mut self, name: String, c: &Carton) {
        let clean = name.trim().to_owned();
        if clean.is_empty() {
            return;
        }
        let preset = RetranqueoPreset::from_carton(clean.clone(), c, false);
        if let Some(existing) = self
            .user
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&clean))
        {
            *existing = preset;
        } else {
            self.user.push(preset);
        }
        self.save();
    }

    pub(super) fn remove(&mut self, idx: usize) {
        if idx < self.user.len() {
            self.user.remove(idx);
            self.save();
        }
    }
}

fn vertical_ear_card(
    ui: &mut Ui,
    width: f32,
    c: &mut Carton,
    shaped: bool,
    index: usize,
) {
    let (r, response) = ui.allocate_exact_size(vec2(width, 40.), egui::Sense::click());
    let active = if shaped {
        c.front_lock.shaped_ears
    } else {
        !c.front_lock.shaped_ears && c.ear == index
    };
    if response.clicked() {
        if shaped {
            c.front_lock.shaped_ears = true;
        } else {
            c.front_lock.shaped_ears = false;
            c.ear = index;
        }
    }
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
        6.,
        if active {
            Color32::from_rgb(12, 53, 56)
        } else {
            BG
        },
    );
    p.rect_stroke(
        r,
        6.,
        (if active { 2. } else { 1. }, color),
        egui::StrokeKind::Inside,
    );

    let mut doc = Document::new();
    let sample_w = 48.;
    let sample_h = 26.;
    if shaped {
        let mut sc = *c;
        sc.faces = [90., sample_w, 90., sample_w];
        sc.front_lock.shaped_ears = true;
        sc.front_lock.ear_height = sample_h;
        sc.front_lock.ear_root = 8.;
        sc.front_lock.bevel = 4.;
        sc.front_lock.ear_gap = 2.5;
        Panel {
            doc: &mut doc,
            width: sample_w,
            origin: Vec2::ZERO,
            sign: 1.,
        }
        .lock_ear(3, false, &sc);
    } else {
        Panel {
            doc: &mut doc,
            width: sample_w,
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
            sample_h,
        );
    }

    let at = |v: Vec2| {
        pos2(
            r.center().x + (v.x - sample_w * 0.5) as f32,
            r.bottom() - 8. - v.y as f32,
        )
    };
    for seg in doc.segments {
        let col = if seg.kind == Fold {
            RED
        } else if active {
            GREEN
        } else {
            BLUE
        };
        p.line_segment([at(seg.p1), at(seg.p2)], (1.5, col));
    }
    if !shaped {
        p.line_segment([at(Vec2::ZERO), at(Vec2::new(sample_w, 0.))], (1.4, RED));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum EditSection {
    #[default]
    All,
    Glue,
    Ears,
    Lock,
}

pub(super) fn controls(
    ui: &mut Ui,
    fields: &mut Fields,
    c: &mut Carton,
    presets: &mut PresetStore,
    section: EditSection,
    avail_w: f32,
) {
    let show_glue = matches!(section, EditSection::All | EditSection::Glue);
    let show_ears = matches!(section, EditSection::All | EditSection::Ears);
    let show_lock = matches!(section, EditSection::All | EditSection::Lock);

    // Row 1: Closure mode buttons + Presets bar
    if show_lock {
    ui.horizontal_wrapped(|ui| {
        if c.top == End::Tuck {
            let no_lock = !c.front_lock.enabled;
            let std_lock = c.front_lock.enabled && !c.front_lock.thumb_notch;
            let notch_lock = c.front_lock.enabled && c.front_lock.thumb_notch;

            if ui.selectable_label(no_lock, "Sin pestillo").clicked() {
                c.front_lock.enabled = false;
                c.front_lock.thumb_notch = false;
            }
            if ui
                .selectable_label(std_lock, "Con pestillo y hembra")
                .clicked()
            {
                c.front_lock.enabled = true;
                c.front_lock.thumb_notch = false;
            }
            if ui
                .selectable_label(notch_lock, "Con pestillo y uñero")
                .clicked()
            {
                c.front_lock.enabled = true;
                c.front_lock.thumb_notch = true;
            }
            ui.separator();
            if ui.selectable_label(!c.latch, "Lengüeta simple").clicked() {
                c.latch = false;
            }
            if ui
                .selectable_label(c.latch, "Pestillo seguridad")
                .clicked()
            {
                c.latch = true;
            }
            if ui
                .selectable_label(c.round, if c.round { "Esquinas: Radio" } else { "Esquinas: Rectas" })
                .clicked()
            {
                c.round = !c.round;
            }
            ui.separator();
        }

        // Presets bar (built-ins + user-saved presets + add button)
        ui.label(egui::RichText::new("Presets:").size(12.5).weak());
        for preset in RetranqueoPreset::builtins() {
            let active = preset.matches(c, show_glue);
            if ui.selectable_label(active, &preset.name).clicked() {
                preset.apply_to(c, show_glue);
            }
        }
        let mut remove_idx = None;
        for (idx, preset) in presets.user.iter().enumerate() {
            let active = preset.matches(c, show_glue);
            if ui.selectable_label(active, &preset.name).clicked() {
                preset.apply_to(c, show_glue);
            }
            if ui
                .add(
                    egui::Button::new(egui::RichText::new("×").size(11.5).color(RED))
                        .frame(false),
                )
                .on_hover_text("Eliminar preset")
                .clicked()
            {
                remove_idx = Some(idx);
            }
        }
        if let Some(idx) = remove_idx {
            presets.remove(idx);
        }

        if !presets.adding {
            if ui
                .button(egui::RichText::new("+ Añadir preset").color(GREEN).strong())
                .clicked()
            {
                presets.adding = true;
                presets.draft_name.clear();
            }
        } else {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut presets.draft_name)
                    .hint_text("Nombre del preset")
                    .desired_width(135.),
            );
            let save_now = ui.button("Guardar").clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if save_now && !presets.draft_name.trim().is_empty() {
                let name = presets.draft_name.clone();
                presets.upsert(name, c);
                presets.adding = false;
                presets.draft_name.clear();
            }
            if ui.button("Cancelar").clicked() {
                presets.adding = false;
                presets.draft_name.clear();
            }
        }
    });

    ui.add_space(4.);
    }

    // Row 2: Left vertical ear-type selector (no "Orejas" heading) + Right thumbnail sliders
    let has_ears = c.top == End::Tuck || c.base == End::Tuck;
    let show_ear_picker = show_ears && has_ears;
    let total_w = avail_w.min(1460.).max(320.);
    let col_w = 72.;
    let right_w = if show_ear_picker {
        (total_w - col_w - 24.).max(200.)
    } else {
        (total_w - 12.).max(200.)
    };
    ui.horizontal_top(|ui| {
        if show_ear_picker {
            ui.vertical(|ui| {
                ui.set_min_width(col_w);
                ui.set_max_width(col_w);
                ui.spacing_mut().item_spacing.y = 4.;
                for i in 0..6 {
                    vertical_ear_card(ui, col_w - 4., c, false, i);
                }
                vertical_ear_card(ui, col_w - 4., c, true, 6);
            });
            ui.add_space(4.);
        }

        ui.vertical(|ui| {
            ui.set_max_width(right_w);
            let cols = ((right_w / 190.).floor() as usize).clamp(1, 6);
            let mut col_idx = 0usize;
            macro_rules! thumb_cell {
                ($ui:expr, $expr:expr) => {{
                    let changed = $expr;
                    col_idx += 1;
                    if col_idx % cols == 0 {
                        $ui.end_row();
                    }
                    changed
                }};
            }

            // Sliders grid with visual thumbnails
            egui::Grid::new("retranqueos_thumb_grid")
                .num_columns(cols)
                .min_col_width(172.)
                .max_col_width(172.)
                .spacing(vec2(10., 10.))
                .show(ui, |ui| {
                        // 1. Pegado sliders (when creating a carton)
                        if show_glue {
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(ui, "Ancho peg.", SliderThumb::GlueWidth, &mut c.glue, 2., 100.)
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Sep. sup.",
                                    SliderThumb::GlueTopInset,
                                    &mut c.inset,
                                    0.,
                                    c.height * 0.25,
                                )
                            );
                            if c.inset < 0.05 {
                                c.inset = 0.;
                            }
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Sep. inf.",
                                    SliderThumb::GlueBotInset,
                                    &mut c.inset_bottom,
                                    0.,
                                    c.height * 0.25,
                                )
                            );
                            if c.inset_bottom < 0.05 {
                                c.inset_bottom = 0.;
                            }
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Chaflán peg.",
                                    SliderThumb::GlueBevel,
                                    &mut c.bevel,
                                    0.,
                                    c.height * 0.25,
                                )
                            );
                        }

                        // 2. Ear shape & retranqueos sliders (always kept without "Orejas LUMA" toggle!)
                        if show_ears && has_ears {
                            let d = c.faces[1].min(c.faces[3]);
                            let max_drop = c.faces.iter().copied().fold(c.height, f64::min) * 0.20;
                            let f = &mut c.front_lock;
                            if thumb_cell!(
                                ui,
                                fields.mm_thumb(ui, "Alto oreja", SliderThumb::EarHeight, &mut f.ear_height, 2., d)
                            ) {
                                f.shaped_ears = true;
                            }
                            if thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Pie",
                                    SliderThumb::EarRoot,
                                    &mut f.ear_root,
                                    0.5,
                                    (f.ear_height * 0.7).max(0.6),
                                )
                            ) {
                                f.shaped_ears = true;
                            }
                            if thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Chaflán",
                                    SliderThumb::EarBevel,
                                    &mut f.bevel,
                                    0.,
                                    (f.ear_height - f.ear_root).max(0.1),
                                )
                            ) {
                                f.shaped_ears = true;
                            }
                            if f.shaped_ears {
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Retiro oreja",
                                        SliderThumb::EarGap,
                                        &mut f.ear_gap,
                                        0.,
                                        d * 0.25,
                                    )
                                );
                            } else {
                                let max_gap = (d * 0.25).min(5.);
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(ui, "Retiro oreja", SliderThumb::EarGap, &mut c.gap, 0., max_gap)
                                );
                            }
                            if c.top == End::Tuck {
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Borde frontal",
                                        SliderThumb::FrontOffset,
                                        &mut c.front_offset,
                                        -max_drop,
                                        max_drop,
                                    )
                                );
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Bajada orejas",
                                        SliderThumb::TopDrop,
                                        &mut c.top_drop,
                                        0.,
                                        max_drop,
                                    )
                                );
                            }
                        }

                        // 2b. Lengüeta & pestillo lateral sliders (unified from Lengüeta tab)
                        if show_lock && has_ears {
                            let lid_w = if c.central { c.faces[2] } else { c.faces[0] };
                            let lid_d = c.faces[1].min(c.faces[3]);
                            let max_r = c.tongue.min(lid_w * 0.49).max(0.5);
                            let max_lx = (lid_w * 0.35).max(1.);
                            let max_ly = (lid_d * 0.35).max(1.);
                            let max_off = (c.tongue * 0.5).max(0.5);
                            let max_lr = (c.latch_x - 0.1).min(c.latch_y).max(0.);
                            c.tongue_radius = c.tongue_radius.clamp(0.5, max_r);
                            c.latch_x = c.latch_x.clamp(0.5, max_lx);
                            c.latch_y = c.latch_y.clamp(0., max_ly);
                            c.latch_offset = c.latch_offset.clamp(0., max_off);
                            c.latch_radius = c.latch_radius.clamp(0., max_lr.max(0.5));

                            thumb_cell!(
                                ui,
                                fields.mm_thumb(ui, "Lengüeta", SliderThumb::TongueLength, &mut c.tongue, 2., 150.)
                            );
                            if c.round {
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Radio leng.",
                                        SliderThumb::TongueRadius,
                                        &mut c.tongue_radius,
                                        0.5,
                                        max_r,
                                    )
                                );
                            }
                            if c.top == End::Tuck && c.latch {
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Retr. horiz.",
                                        SliderThumb::LatchX,
                                        &mut c.latch_x,
                                        0.5,
                                        max_lx,
                                    )
                                );
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Long. corte",
                                        SliderThumb::LatchY,
                                        &mut c.latch_y,
                                        0.,
                                        max_ly,
                                    )
                                );
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Desfase pest.",
                                        SliderThumb::LatchOffset,
                                        &mut c.latch_offset,
                                        0.,
                                        max_off,
                                    )
                                );
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Radio pest.",
                                        SliderThumb::LatchRadius,
                                        &mut c.latch_radius,
                                        0.,
                                        (c.latch_x - 0.1).min(c.latch_y).max(0.5),
                                    )
                                );
                            }
                        }

                        // 3. Pestillo / Hembra / Uñero sliders (when pestillo is enabled)
                        if show_lock && c.top == End::Tuck && c.front_lock.enabled {
                            let f = &mut c.front_lock;
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Ancho macho",
                                    SliderThumb::LockWidth,
                                    &mut f.width,
                                    1.,
                                    c.faces[0].min(c.faces[2]),
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Saliente",
                                    SliderThumb::LockReach,
                                    &mut f.reach,
                                    1.,
                                    c.faces[1].min(c.faces[3]) * 0.8,
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Retranqueo base",
                                    SliderThumb::LockSetback,
                                    &mut f.setback,
                                    1.,
                                    c.height * 0.45,
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Radio macho",
                                    SliderThumb::LockRadius,
                                    &mut f.radius,
                                    0.,
                                    f.reach.min(f.width * 0.48),
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Holgura total",
                                    SliderThumb::LockClearance,
                                    &mut f.clearance,
                                    0.,
                                    10.,
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Fondo hembra",
                                    SliderThumb::SlotDepth,
                                    &mut f.slot_depth,
                                    0.5,
                                    c.tongue * 0.65,
                                )
                            );
                            thumb_cell!(
                                ui,
                                fields.mm_thumb(
                                    ui,
                                    "Radio hembra",
                                    SliderThumb::SlotRadius,
                                    &mut f.slot_radius,
                                    0.,
                                    f.slot_depth,
                                )
                            );
                            if c.latch {
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Retiro lateral",
                                        SliderThumb::TongueInset,
                                        &mut f.tongue_inset,
                                        0.,
                                        (c.latch_x - c.latch_radius - 0.2).max(0.),
                                    )
                                );
                            }
                            if f.thumb_notch {
                                let max_nr = (f.width * 0.44)
                                    .min((f.setback - 1.).max(2.))
                                    .max(2.);
                                thumb_cell!(
                                    ui,
                                    fields.mm_thumb(
                                        ui,
                                        "Radio uñero",
                                        SliderThumb::ThumbNotchRadius,
                                        &mut f.thumb_radius,
                                        2.,
                                        max_nr,
                                    )
                                );
                            }
                        }
                    });

            if show_lock && c.top == End::Tuck && c.front_lock.enabled {
                let applied = c.lock_profile();
                if applied != c.front_lock {
                    ui.colored_label(
                        Color32::GOLD,
                        "Medidas limitadas por el espacio disponible. Se muestra el ajuste efectivo.",
                    );
                }
                ui.strong(format!(
                    "Macho {:.2} mm   +   holgura {:.2} mm (macho y hembra)   =   hembra {:.2} mm{}",
                    applied.width,
                    applied.clearance,
                    applied.slot_width(),
                    if applied.thumb_notch {
                        format!("   ·   Uñero R {:.2} mm", applied.thumb_radius)
                    } else {
                        String::new()
                    }
                ));
            }
        });
    });
}

/// General preview for the unified Retranqueos tab:
/// Shows the almost complete model INCLUDING the full left glue flap and entire upper closure,
/// omitting the base flaps below `y = 0` since this tab does not modify the base.
pub(super) fn preview(ui: &Ui, rect: Rect, mut c: Carton) {
    c.base = End::Open;
    let doc = c.document();
    let depth = c.faces[1].min(c.faces[3]);
    let top_extra = match c.top {
        End::Tuck => depth + c.tongue,
        End::Seal => depth,
        _ => 0.,
    };
    let min_x = -c.glue;
    let max_x = c.faces.iter().sum::<f64>();
    let min_y = 0.;
    let max_y = c.height + top_extra;
    let span_x = (max_x - min_x).max(1.);
    let span_y = (max_y - min_y).max(1.);
    let plot = rect.shrink(10.);
    let scale = ((plot.width() - 16.) / span_x as f32)
        .min((plot.height() - 12.) / span_y as f32)
        .max(0.01);
    let mid_x = (min_x + max_x) * 0.5;
    let mid_y = (min_y + max_y) * 0.5;
    let screen = |p: Vec2| {
        plot.center() + vec2((p.x - mid_x) as f32, (mid_y - p.y) as f32) * scale
    };
    paint_profile(&ui.painter_at(plot), &doc, screen, 1.6);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_tracks_tab_on_either_face_and_preserves_base() {
        for central in [true, false] {
            let mut c = Carton {
                central,
                faces: [118., 118., 118., 116.5],
                height: 338.,
                ..Default::default()
            };
            let mut doc = c.document();
            let bottom = |d: &Document| {
                d.segments
                    .iter()
                    .filter(|s| s.p1.y.max(s.p2.y) <= 0.)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let before = bottom(&doc);
            c.luma_preset();
            for w in [25., 32.] {
                c.front_lock.width = w;
                Layout::detect(&doc).unwrap().apply(&mut doc, c).unwrap();
                assert_eq!(bottom(&doc), before);
                let graph = crate::planar::build_planar_graph(&doc, None);
                assert_eq!(graph.solid_face_count(), 15);
                assert_eq!(graph.hinges.len(), 15);
                let folds = |y: f64| {
                    doc.segments
                        .iter()
                        .filter(|s| {
                            s.kind == Fold && (s.p1.y - y).abs() < 1e-6 && (s.p2.y - y).abs() < 1e-6
                        })
                        .map(|s| s.length())
                        .sum::<f64>()
                };
                assert!((folds(316.5) - w).abs() < 1e-6);
                assert!((folds(454.5) - (118. - 23. - w - 1.5)).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn luma_dimensions_and_native_curves_survive_edit_and_save() {
        let mut c = Carton {
            faces: [118., 118., 118., 116.5],
            height: 338.,
            ..Default::default()
        };
        let mut doc = c.document();
        c.luma_preset();
        Layout::detect(&doc).unwrap().apply(&mut doc, c).unwrap();
        let doc: Document = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        let line = |kind, x, y, u, v| {
            doc.segments.iter().any(|s| {
                s.kind == kind
                    && s.p1.dist(Vec2::new(x, y)) < 0.001
                    && s.p2.dist(Vec2::new(u, v)) < 0.001
            })
        };
        assert!(line(Fold, 282.5, 316.5, 307.5, 316.5));
        assert!(line(Fold, 282.5, 336.5, 307.5, 336.5));
        assert!(line(Cut, 288.5, 353.5, 301.5, 353.5));
        assert!(line(Fold, 11.5, 454.5, 45.75, 454.5));
        assert!(line(Fold, 72.25, 454.5, 106.5, 454.5));
        assert!(line(Cut, 47.25, 456.75, 70.75, 456.75));
        assert!(line(Cut, 11.5, 454.5, 11.5, 453.));
        assert!(line(Cut, 10.75, 479., 107.25, 479.));
        assert!(line(Cut, 230.75, 348., 233.75, 345.));
        assert!(line(Cut, 359.25, 348., 356.25, 345.));
        let curves = crate::geometry::intact_curves(&doc, &Default::default());
        assert_eq!(curves.len(), doc.bezier_paths.len());
        assert_eq!(
            curves
                .values()
                .filter(|p| p.nodes[0].anchor.y > 300.)
                .count(),
            8
        );
        let svg = crate::io_cad::export_svg_1to1(&doc);
        assert_eq!(svg.matches(" C ").count(), curves.len());
        let dxf = crate::io_cad::export_dxf_1to1(&doc);
        assert_eq!(dxf.matches("\nARC\n").count(), curves.len());
        let imported = crate::io_cad::import_dxf(&dxf).unwrap();
        assert_eq!(imported.bezier_paths.len(), curves.len());
    }

    #[test]
    fn setback_retains_common_center_and_trims_both_creases() {
        for swap in [false, true] {
            let mut c = Carton {
                snap_swap: swap,
                ..Default::default()
            };
            let mut doc = c.document();
            for drop in [1., 0.3, 1.5, 3., 0.]
                .into_iter()
                .chain((3..=120).map(|d| d as f64 / 10.))
            {
                c.bottom_drop = drop;
                Layout::detect(&doc).unwrap().apply(&mut doc, c).unwrap();
                let fresh = c.document();
                assert_eq!(doc.segments.len(), fresh.segments.len());
                let graph = crate::planar::build_planar_graph(&doc, None);
                let direct = crate::planar::build_planar_graph(&fresh, None);
                assert_eq!(
                    direct.solid_face_count(),
                    13,
                    "fresh drop {drop} swap {swap}"
                );
                assert_eq!(graph.solid_face_count(), 13, "drop {drop} swap {swap}");
                assert_eq!(graph.hinges.len(), 12);
                assert_eq!(
                    crate::geometry::intact_curves(&doc, &Default::default()).len(),
                    doc.bezier_paths.len()
                );
                let folds: Vec<_> = doc
                    .segments
                    .iter()
                    .filter(|s| {
                        s.kind == Fold
                            && (s.p1.y + drop).abs() < 1e-6
                            && (s.p2.y + drop).abs() < 1e-6
                    })
                    .collect();
                assert_eq!(folds.len(), 4);
                for s in folds {
                    for end in [s.p1, s.p2] {
                        // A crease can meet the interior of a tangent cut, or
                        // intersect the radius just before the point of tangency.
                        let on_cut = doc.segments.iter().any(|t| {
                            let d = t.p2 - t.p1;
                            let nearest =
                                t.p1 + d * ((end - t.p1).dot(d) / d.len_sq()).clamp(0., 1.);
                            t.kind == Cut && nearest.dist(end) < 1e-6
                        });
                        let on_arc = drop <= 1.5
                            && [0., 120., 180., 300., 360.]
                                .iter()
                                .any(|&x| (end.dist(Vec2::new(x, -1.5)) - 1.5).abs() < 1e-7);
                        assert!(on_cut || on_arc);
                    }
                }
                for x in [120., 180., 300.] {
                    let crest = Vec2::new(x, 0.);
                    let center = Vec2::new(x, -1.5);
                    let mut branches = 0;
                    for p in &doc.bezier_paths {
                        if !p.nodes.iter().any(|n| n.anchor.dist(crest) < 1e-6) {
                            continue;
                        }
                        branches += 1;
                        for n in &p.nodes {
                            let tangent = n.handle_in.or(n.handle_out).unwrap() - n.anchor;
                            assert!((n.anchor.dist(center) - 1.5).abs() < 1e-6);
                            assert!(tangent.dot(n.anchor - center).abs() < 1e-6);
                            if n.anchor.dist(crest) > 1e-6 {
                                let line = doc
                                    .segments
                                    .iter()
                                    .find(|s| {
                                        s.kind == Cut
                                            && s.group_id.is_none()
                                            && (s.p1.dist(n.anchor) < 1e-6
                                                || s.p2.dist(n.anchor) < 1e-6)
                                    })
                                    .unwrap();
                                assert!((line.p2 - line.p1).dot(n.anchor - center).abs() < 1e-6);
                            }
                        }
                    }
                    assert_eq!(branches, 2, "x {x}, drop {drop}");
                }
            }
        }
    }

    #[test]
    fn two_root_arcs_meet_at_crease_and_are_tangent() {
        let c = Carton {
            faces: [118.; 4],
            ..Default::default()
        };
        let doc = c.document();
        let joint = Vec2::new(118., 0.);
        let center = Vec2::new(118., -1.5);
        let mut branches = 0;
        for s in doc.segments.iter().filter(|s| s.kind == Cut) {
            if s.p1.dist(joint) < 1e-6 || s.p2.dist(joint) < 1e-6 {
                branches += 1;
                for p in [s.p1, s.p2] {
                    assert!((p.dist(center) - 1.5).abs() < 1e-6);
                }
            }
        }
        assert_eq!(branches, 2);
        let diag = doc
            .segments
            .iter()
            .find(|s| {
                s.kind == Cut
                    && s.length() > 10.
                    && (s.p2.dist(center) - 1.5).abs() < 1e-6
                    && s.p1.x < 116.
            })
            .unwrap();
        assert!((diag.p1 - diag.p2).dot(diag.p2 - center).abs() < 1e-6);
    }

    #[test]
    fn thumb_notch_cuts_semicircle_below_male_fold_and_disables_cleanly() {
        let mut c = Carton {
            faces: [118., 118., 118., 116.5],
            height: 338.,
            ..Default::default()
        };
        c.luma_preset();
        c.front_lock.thumb_notch = true;
        c.front_lock.thumb_radius = 9.;
        let doc_notch = c.document();

        // Upper fold of the macho sits at y = 338 - 1.5 = 336.5; the uñero must dip below 336.5 by ~9 mm
        let cx = 118. + 118. + 59.;
        let y_fold = 336.5;
        let has_bottom_of_notch = doc_notch.segments.iter().any(|s| {
            s.kind == Cut
                && ((s.p1.x - cx).abs() < 1.5 && (s.p1.y - (y_fold - 9.)).abs() < 0.5)
        });
        assert!(
            has_bottom_of_notch,
            "Con pestillo y uñero must cut semicircular notch below upper fold y={y_fold}"
        );

        // Disabling the lock ("Sin pestillo") must remove the macho and hembra completely
        c.front_lock.enabled = false;
        c.front_lock.thumb_notch = false;
        let doc_plain = c.document();
        let has_macho_tip = doc_plain
            .segments
            .iter()
            .any(|s| s.kind == Cut && (s.p1.y - 353.5).abs() < 0.1 && (s.p2.y - 353.5).abs() < 0.1);
        assert!(
            !has_macho_tip,
            "Sin pestillo must not draw the macho tab"
        );
    }

    #[test]
    fn preset_store_persists_and_applies_retranqueo_presets() {
        let dir = std::env::temp_dir().join("troqueles_vicente_retranqueo_preset_test");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("retranqueos_presets.json");

        let mut custom = Carton::default();
        custom.glue = 22.;
        custom.bevel = 6.;
        custom.front_lock.enabled = true;
        custom.front_lock.thumb_notch = true;
        custom.front_lock.thumb_radius = 8.5;

        let mut store = PresetStore::from_path(Some(path.clone()));
        store.upsert("Mi Estuche".into(), &custom);
        assert_eq!(store.user.len(), 1);

        let reloaded = PresetStore::from_path(Some(path));
        assert_eq!(reloaded.user.len(), 1);
        assert_eq!(reloaded.user[0].name, "Mi Estuche");

        let mut target = Carton::default();
        reloaded.user[0].apply_to(&mut target, true);
        assert!((target.glue - 22.).abs() < 1e-6);
        assert!(target.front_lock.enabled && target.front_lock.thumb_notch);
        assert!((target.front_lock.thumb_radius - 8.5).abs() < 1e-6);
        assert!(reloaded.user[0].matches(&target, true));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ear_hueco_clears_macho_when_short_length_and_arc_selects_whole() {
        // Short carton where ear_height (42 mm) > (L - width - clearance)/2 = (80 - 25 - 1.5)/2 = 26.75 mm
        let mut c = Carton {
            faces: [80., 60., 80., 60.],
            height: 150.,
            ..Default::default()
        };
        c.luma_preset();
        c.front_lock.thumb_notch = true;
        c.front_lock.ear_height = 42.;
        assert!(
            Panel::ear_lock_hueco(60., 42., &c).is_some(),
            "Short carton must cut an ear hueco so folded ears don't collide with macho"
        );

        let doc = c.document();
        // Every uñero arc segment must expand to the entire arc vector
        let arc_seg = doc
            .segments
            .iter()
            .find(|s| s.group_id.is_some())
            .expect("macho uñero/curves must have group_id");
        let expanded = crate::geometry::expand_segment_arc_or_group(&doc, arc_seg.id);
        assert!(expanded.len() >= 2, "arc must select as a single grouped vector");

        // Legacy ungrouped tessellated arc must ALSO expand to the full arc
        let mut legacy = Document::new();
        let mut prev = Vec2::new(10.0, 0.0);
        let mut first_id = 0;
        for i in 1..=16 {
            let a = std::f64::consts::PI * (i as f64 / 16.0);
            let next = Vec2::new(10.0 * a.cos(), 10.0 * a.sin());
            let id = legacy.add_segment(prev, next, Cut, None, None).unwrap();
            if i == 1 {
                first_id = id;
            }
            prev = next;
        }
        let legacy_expanded = crate::geometry::expand_segment_arc_or_group(&legacy, first_id);
        assert_eq!(
            legacy_expanded.len(),
            16,
            "legacy ungrouped semicircle must expand to all 16 segments"
        );
    }

    #[test]
    fn thumb_notch_bezier_and_lid_face_triangulate_cleanly() {
        let mut c = Carton {
            faces: [120., 60., 120., 60.],
            height: 160.,
            ..Default::default()
        };
        c.luma_preset();
        c.front_lock.thumb_notch = true;
        c.front_lock.thumb_radius = 9.;
        let doc = c.document();

        // 1. Verify the uñero BezierPath curves strictly DOWNWARD below the fold line (y_fold = 158.5)
        let cx = 120. + 60. + 60.;
        let y_fold = 160. - 1.5;
        let notch_bp = doc
            .bezier_paths
            .iter()
            .find(|bp| {
                bp.nodes.len() >= 3
                    && (bp.nodes[0].anchor.y - y_fold).abs() < 0.05
                    && (bp.nodes.last().unwrap().anchor.y - y_fold).abs() < 0.05
                    && ((bp.nodes[0].anchor.x + bp.nodes.last().unwrap().anchor.x) * 0.5 - cx).abs()
                        < 0.5
            })
            .expect("uñero BezierPath must be split into >=3 nodes (two 90° arcs)");
        assert!(
            notch_bp.nodes[1].anchor.y < y_fold - 5.0,
            "uñero midpoint must dip below y_fold={y_fold}, got {}",
            notch_bp.nodes[1].anchor.y
        );
        for node in &notch_bp.nodes {
            assert!(
                node.anchor.y <= y_fold + 1e-6,
                "uñero anchor must not go above fold line: {:?}",
                node.anchor
            );
            for h in [node.handle_in, node.handle_out].into_iter().flatten() {
                assert!(
                    h.y <= y_fold + 1e-6,
                    "uñero Bezier handle must point downward (<= {y_fold}), got {:?}",
                    h
                );
            }
        }

        // 2. Verify EVERY face (including the lid with latches & lock slot) triangulates to 100% area
        let mut graph = crate::planar::PlanarGraph::default();
        graph.ensure_updated(&doc, None);
        assert!(graph.faces.len() >= 10);
        for face in &graph.faces {
            if face.is_hole {
                continue;
            }
            let (verts, tris) =
                crate::fold_3d::triangulate_ccw_with_holes(&face.polygon, &face.holes);
            let tri_area: f64 = tris
                .iter()
                .map(|&[a, b, c]| {
                    let (pa, pb, pc) = (verts[a], verts[b], verts[c]);
                    0.5 * ((pb.x - pa.x) * (pc.y - pa.y) - (pb.y - pa.y) * (pc.x - pa.x)).abs()
                })
                .sum();
            assert!(
                (tri_area - face.area_mm2).abs() < 0.25,
                "Face {} triangulated area {tri_area:.2} != polygon area {:.2}",
                face.label,
                face.area_mm2
            );
        }
    }
}
