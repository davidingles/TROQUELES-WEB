use super::*;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct FrontLock {
    pub enabled: bool,
    width: f64,
    reach: f64,
    setback: f64,
    radius: f64,
    clearance: f64,
    slot_depth: f64,
    slot_radius: f64,
    pub(super) tongue_inset: f64,
}

impl Default for FrontLock {
    fn default() -> Self {
        Self {
            enabled: false,
            width: 25.,
            reach: 17.,
            setback: 20.,
            radius: 6.,
            clearance: 1.5,
            slot_depth: 2.25,
            slot_radius: 1.5,
            tongue_inset: 0.75,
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
        f
    }

    pub(super) fn luma_preset(&mut self) {
        self.top = End::Tuck;
        self.front_lock = FrontLock {
            enabled: true,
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

pub(super) fn controls(ui: &mut Ui, fields: &mut Fields, c: &mut Carton) {
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut c.front_lock.enabled, "Pestillo frontal");
        if ui
            .button("Usar medidas LUMA 33")
            .on_hover_text(
                "Ajusta también la lengüeta, los cierres laterales y los retranqueos superiores",
            )
            .clicked()
        {
            c.luma_preset();
        }
    });
    if !c.front_lock.enabled {
        return;
    }
    let f = &mut c.front_lock;
    ui.horizontal_wrapped(|ui| {
        fields.mm(
            ui,
            "Ancho macho",
            &mut f.width,
            1.,
            c.faces[0].min(c.faces[2]),
        );
        fields.mm(
            ui,
            "Saliente",
            &mut f.reach,
            1.,
            c.faces[1].min(c.faces[3]) * 0.8,
        );
        fields.mm(ui, "Retranqueo base", &mut f.setback, 1., c.height * 0.45);
        fields.mm(
            ui,
            "Radio macho",
            &mut f.radius,
            0.,
            f.reach.min(f.width * 0.48),
        );
        fields.mm(ui, "Holgura total", &mut f.clearance, 0., 10.);
        fields.mm(ui, "Fondo hembra", &mut f.slot_depth, 0.5, c.tongue * 0.65);
        fields.mm(ui, "Radio hembra", &mut f.slot_radius, 0., f.slot_depth);
        if c.latch {
            fields.mm(
                ui,
                "Retiro lateral",
                &mut f.tongue_inset,
                0.,
                (c.latch_x - c.latch_radius - 0.2).max(0.),
            );
        }
    });
    let applied = c.lock_profile();
    if applied != c.front_lock {
        ui.colored_label(
            Color32::GOLD,
            "Medidas limitadas por el espacio disponible. Se muestra el ajuste efectivo.",
        );
    }
    ui.strong(format!(
        "Macho {:.2} mm   +   holgura {:.2} mm   =   hembra {:.2} mm",
        applied.width,
        applied.clearance,
        applied.slot_width()
    ));
}

pub(super) fn preview(ui: &Ui, rect: Rect, c: Carton) {
    let f = c.lock_profile();
    let doc = c.document();
    let depth = c.faces[1].min(c.faces[3]);
    let front = if c.central { 0 } else { 2 };
    let half = rect.width() * 0.5;
    for (n, (i, label)) in [(front, "Macho · frontal"), (2 - front, "Hembra · tapa")]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(
            rect.min + vec2(n as f32 * half, 0.),
            vec2(half, rect.height()),
        )
        .shrink(6.);
        let painter = ui.painter_at(r);
        painter.text(
            r.left_top() + vec2(8., 4.),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(15.),
            GREEN,
        );
        let x = c.faces[..i].iter().sum::<f64>() + c.faces[i] / 2.;
        let (y, w, h) = if i == front {
            (
                c.height + c.front_shift(i) + (f.reach - f.setback) / 2.,
                f.width + 18.,
                f.reach + f.setback + 10.,
            )
        } else {
            (
                c.height + depth + f.slot_depth / 2.,
                f.slot_width() + 12.,
                f.slot_depth + 10.,
            )
        };
        let plot = Rect::from_min_max(r.min + vec2(0., 28.), r.max);
        let scale = (plot.width() / w as f32).min(plot.height() / h as f32);
        let screen = |p: Vec2| plot.center() + vec2((p.x - x) as f32, (y - p.y) as f32) * scale;
        let painter = ui.painter_at(plot);
        for seg in &doc.segments {
            painter.line_segment(
                [screen(seg.p1), screen(seg.p2)],
                (1.8, if seg.kind == Cut { BLUE } else { RED }),
            );
        }
    }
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
}
