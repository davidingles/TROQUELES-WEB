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
        f
    }

    pub(super) fn lock_ear_height(&self) -> Option<f64> {
        (self.front_lock.enabled && self.front_lock.shaped_ears)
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
    pub(super) fn lock_ear(&mut self, i: usize, central: bool, c: &Carton) {
        let f = c.lock_profile();
        let w = self.width;
        let x = w - f.ear_gap;
        let y = f.ear_root + f.bevel;
        let tip = x - f.bevel - (f.ear_height - y) * 15_f64.to_radians().tan();
        let mut path = vec![
            (0., f.ear_height),
            (tip, f.ear_height),
            (x - f.bevel, y),
            (x, f.ear_root),
            (x, 0.),
            (w, 0.),
        ];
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
        if ui
            .selectable_label(!c.front_lock.enabled, "Sin pestillo")
            .clicked()
        {
            c.front_lock.enabled = false;
        }
        if ui
            .selectable_label(c.front_lock.enabled, "Con pestillo y hembra")
            .clicked()
        {
            *c = c.with_lock();
        }
        if ui.button("Restablecer LUMA 33").clicked() {
            c.luma_preset();
        }
        if !c.front_lock.enabled {
            ui.colored_label(
                Color32::GOLD,
                "Vista previa · Activa el cierre o edita una medida para aplicarlo",
            );
        }
    });
    // Walking through the wizard must not add a lock to every carton.
    // Preview the complete pair even when the optional closure is disabled.
    let mut candidate = c.with_lock();
    let initial = candidate;
    lock_fields(ui, fields, &mut candidate);
    if candidate != initial {
        *c = candidate;
    }
}

fn lock_fields(ui: &mut Ui, fields: &mut Fields, c: &mut Carton) {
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
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut f.shaped_ears, "Orejas LUMA");
        if f.shaped_ears {
            fields.mm(
                ui,
                "Alto oreja",
                &mut f.ear_height,
                2.,
                c.faces[1].min(c.faces[3]),
            );
            fields.mm(ui, "Pie", &mut f.ear_root, 0.5, f.ear_height * 0.7);
            fields.mm(ui, "Chaflán", &mut f.bevel, 0., f.ear_height - f.ear_root);
            fields.mm(
                ui,
                "Retiro oreja",
                &mut f.ear_gap,
                0.,
                c.faces[1].min(c.faces[3]) * 0.25,
            );
        }
        let max = c.faces.iter().copied().fold(c.height, f64::min) * 0.20;
        fields.mm(ui, "Borde frontal", &mut c.front_offset, -max, max);
        fields.mm(ui, "Bajada orejas", &mut c.top_drop, 0., max);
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
    let overview = Rect::from_min_max(
        rect.min,
        pos2(rect.right(), rect.top() + rect.height() * 0.55),
    )
    .shrink(6.);
    let width = c.faces.iter().sum::<f64>() + c.glue;
    let top = c.height + depth + c.tongue;
    let bottom = c.height + c.front_shift(front) - f.setback;
    let scale = ((overview.width() - 20.) / width as f32)
        .min((overview.height() - 8.) / (top - bottom) as f32)
        .max(0.01);
    let screen = |p: Vec2| {
        overview.center()
            + vec2(
                (p.x + c.glue - width / 2.) as f32,
                ((top + bottom) / 2. - p.y) as f32,
            ) * scale
    };
    paint_profile(&ui.painter_at(overview), &doc, screen, 1.6);
    let rect = Rect::from_min_max(pos2(rect.left(), overview.bottom() + 6.), rect.max);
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
        paint_profile(&painter, &doc, screen, 1.8);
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
}
