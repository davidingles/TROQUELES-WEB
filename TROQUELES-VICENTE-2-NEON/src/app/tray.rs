use crate::model::{
    Document,
    StrokeKind::{Cut, Fold},
    Vec2,
};
use egui::{vec2, Color32, Rect, RichText};

const BLUE: Color32 = Color32::from_rgb(28, 148, 255);
const RED: Color32 = Color32::from_rgb(255, 65, 77);
const MINT: Color32 = Color32::from_rgb(97, 231, 173);
const BG: Color32 = Color32::from_rgb(13, 23, 37);

#[derive(Clone, Copy)]
struct Tray {
    width: f64,
    length: f64,
    height: f64,
    thickness: f64,
    ear: f64,
    tab: f64,
    depth: f64,
}

impl Default for Tray {
    fn default() -> Self {
        Self {
            width: 203.,
            length: 209.,
            height: 50.,
            thickness: 1.5,
            ear: 83.5,
            tab: 30.,
            depth: 2.5,
        }
    }
}

impl Tray {
    fn size(self) -> (f64, f64) {
        (
            self.width + 2. * self.height,
            self.length + 2. * (2. * self.height + self.thickness + 0.5 + self.depth),
        )
    }

    fn document(self) -> Document {
        let mut doc = Document::new();
        let (x, y, h, t) = (
            self.width / 2.,
            self.length / 2.,
            self.height,
            self.thickness,
        );
        let shoulder = x + 0.5;
        let inside = x - t - 0.5;
        let crown = y + h + 2. * t + 0.5;
        let lip = crown + h - t;
        let slot = t + self.depth;
        let outer = x - self.tab.max(t + 4.);
        let inner = outer - self.tab;
        let bevel = (self.tab * 0.1).min(3.);
        // Mirror the same corner at both ends. The slot replaces part of the fold.
        for sy in [-1., 1.] {
            let mut line = |a, b, v, kind| {
                doc.add_segment(Vec2::new(a, sy * v), Vec2::new(b, sy * v), kind, None, None);
            };
            line(-inner, inner, y, Fold);
            line(-inner, inner, lip, Cut);
            line(-shoulder, shoulder, y + h, Fold);
            line(-inside, inside, crown, Fold);
            for sx in [-1., 1.] {
                let p = |u, v| Vec2::new(sx * u, sy * v);
                let mut path = |kind, points: &[(f64, f64)]| {
                    for pair in points.windows(2) {
                        let [(a, b), (c, d)] = [pair[0], pair[1]];
                        doc.add_segment(p(a, b), p(c, d), kind, None, None);
                    }
                };
                if sy > 0. {
                    path(Fold, &[(x, t - y), (x, y - t)]);
                    path(Cut, &[(x + h, t - y), (x + h, y - t)]);
                }
                path(Fold, &[(x, y - t), (x + h, y - t)]);
                path(Fold, &[(outer, y), (shoulder, y)]);
                path(
                    Cut,
                    &[
                        (inner, y),
                        (outer, y),
                        (outer, y - slot),
                        (inner, y - slot),
                        (inner, y),
                    ],
                );
                path(
                    Cut,
                    &[
                        (x, y - t),
                        (shoulder, y),
                        (shoulder, y + h),
                        (inside, crown),
                        (inside, lip),
                        (outer, lip),
                        (outer - bevel, lip + self.depth),
                        (inner + bevel, lip + self.depth),
                        (inner, lip),
                    ],
                );
                // Relief at the shoulder and a rounded leading corner on the ear.
                let top = y - t + self.ear;
                let start = shoulder + 4. * t;
                let end = start + ((top - y - h) * 0.05).min(h * 0.1);
                let radius = 5_f64.min((top - y - h) * 0.45).min((x + h - t - end) * 0.5);
                path(
                    Cut,
                    &[(shoulder, y + h), (start, y + h), (end, top - radius)],
                );
                let mut last = (end, top - radius);
                for i in 1..=8 {
                    let a = std::f64::consts::FRAC_PI_2 * i as f64 / 8.;
                    let next = (
                        end + radius * (1. - a.cos()),
                        top - radius + radius * a.sin(),
                    );
                    path(Cut, &[last, next]);
                    last = next;
                }
                path(
                    Cut,
                    &[
                        last,
                        (x + h - t, top),
                        (x + h - t, y - t + 2.),
                        (x + h, y - t),
                    ],
                );
            }
        }
        doc
    }

    fn draw(self, painter: &egui::Painter, rect: Rect, light: bool) {
        let (w, l) = self.size();
        let scale = (rect.width() / w as f32).min(rect.height() / l as f32);
        let screen = |p: Vec2| rect.center() + vec2(p.x as f32, -p.y as f32) * scale;
        for s in self.document().segments {
            let color = match (s.kind, light) {
                (Fold, true) => Color32::from_rgb(199, 31, 53),
                (Fold, false) => RED,
                (_, true) => Color32::from_rgb(0, 93, 191),
                _ => BLUE,
            };
            painter.line_segment([screen(s.p1), screen(s.p2)], (1., color));
        }
    }
}

#[derive(Default)]
pub(super) struct Wizard {
    pub open: bool,
    step: usize,
    tray: Tray,
}

pub(super) fn icon(painter: &egui::Painter, rect: Rect, light: bool) {
    Tray::default().draw(painter, rect, light);
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut f64, min: f64, max: f64) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(14.));
        ui.add_sized(
            [116., 32.],
            egui::DragValue::new(value)
                .speed(0.1)
                .range(min..=max)
                .suffix(" mm")
                .max_decimals(2),
        );
    });
}

impl Wizard {
    pub fn start(&mut self) {
        self.step = 0;
        self.open = true;
    }

    fn content(&mut self, ui: &mut egui::Ui, size: egui::Vec2) -> Option<Document> {
        let mut result = None;
        ui.set_width(size.x.min(950.));
        ui.spacing_mut().item_spacing = vec2(12., 9.);
        ui.spacing_mut().button_padding = vec2(12., 7.);
        ui.visuals_mut().selection.bg_fill = Color32::from_rgb(12, 110, 142);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(32., 38.), egui::Sense::hover());
            icon(ui.painter(), r, !ui.visuals().dark_mode);
            ui.heading(
                RichText::new("Crear bandeja automontable")
                    .size(22.)
                    .strong(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for (i, title) in [
                "1  Medidas",
                "2  Paredes y orejas",
                "3  Cierres",
                "4  Revisar",
            ]
            .iter()
            .enumerate()
            {
                if ui
                    .selectable_label(self.step == i, RichText::new(*title).size(15.))
                    .clicked()
                {
                    self.step = i;
                }
            }
        });
        ui.separator();
        let m = &mut self.tray;
        let old_height = m.height;
        match self.step {
            0 => {
                ui.label(
                    "Indica las medidas de la base entre hendidos y la altura de las paredes.",
                );
                ui.horizontal_wrapped(|ui| {
                    field(ui, "Ancho", &mut m.width, 60., 2500.);
                    field(ui, "Largo", &mut m.length, 60., 2500.);
                    field(ui, "Alto", &mut m.height, 15., 600.);
                });
            }
            1 => {
                ui.label("Las orejas quedan sujetas entre las dos paredes. El espesor ajusta el doble hendido.");
                ui.horizontal_wrapped(|ui| {
                    field(
                        ui,
                        "Espesor del cartón",
                        &mut m.thickness,
                        0.5,
                        (m.height / 8.).min(7.),
                    );
                    field(
                        ui,
                        "Largo de oreja",
                        &mut m.ear,
                        m.height + m.thickness + 4.,
                        m.height + m.thickness + m.width * 0.46,
                    );
                });
            }
            2 => {
                ui.label(
                    "Cada pared doble lleva dos pestañas. Sus ranuras se ajustan automáticamente.",
                );
                ui.horizontal_wrapped(|ui| {
                    field(ui, "Ancho de pestaña", &mut m.tab, 6., m.width * 0.22);
                    field(ui, "Saliente", &mut m.depth, 1., (m.height * 0.3).min(12.));
                });
            }
            _ => {
                ui.label("Comprueba las medidas y el pliego antes de crear el plano en el CAD.");
            }
        }
        m.ear += m.height - old_height;
        m.thickness = m.thickness.min(m.height / 8.);
        m.ear = m.ear.clamp(
            m.height + m.thickness + 4.,
            m.height + m.thickness + m.width * 0.46,
        );
        m.tab = m.tab.min(m.width * 0.22);
        m.depth = m.depth.min(m.height * 0.3);
        let (w, l) = m.size();
        ui.label(format!("Base  {} × {} mm    ·    Alto  {} mm    ·    Cartón  {} mm    ·    Pliego  {w:.2} × {l:.2} mm",m.width,m.length,m.height,m.thickness));
        if self.step == 3 {
            ui.label(format!("Orejas  {:.2} mm    ·    Pestañas  {:.2} × {:.2} mm    ·    Ranuras  {:.2} × {:.2} mm",m.ear,m.tab,m.depth,m.tab,m.depth+m.thickness));
        }
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), (size.y - 325.).clamp(110., 590.)),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(r, 8., BG);
        m.draw(ui.painter(), r.shrink(16.), false);
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(BLUE, "━ Corte");
            ui.colored_label(RED, "━ Hendido");
            if ui.button("Cancelar").clicked() {
                self.open = false;
            }
            if ui
                .add_enabled(self.step > 0, egui::Button::new("Atrás"))
                .clicked()
            {
                self.step -= 1;
            }
            let last = self.step == 3;
            let label = if last {
                "Crear bandeja"
            } else {
                "Siguiente →"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(label).strong().size(15.).color(BG)).fill(MINT),
                )
                .clicked()
            {
                if last {
                    result = Some(m.document());
                } else {
                    self.step += 1;
                }
            }
        });
        result
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Document> {
        if !self.open {
            return None;
        }

        let size = ctx.screen_rect().size() - vec2(48., 48.);
        let response =
            egui::Modal::new("tray_wizard".into()).show(ctx, |ui| self.content(ui, size));
        if response.should_close() {
            self.open = false;
            return None;
        }
        response.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_steps_do_not_commit_the_drawing() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        for step in 0..4 {
            wizard.step = step;
            let _ = ctx.run(Default::default(), |ctx| {
                assert!(wizard.show(ctx).is_none());
            });
            assert!(wizard.open);
        }
    }

    #[test]
    fn tray_matches_reference_and_folds() {
        let m = Tray::default();
        assert_eq!(m.size(), (303., 418.));
        for tray in [
            m,
            Tray {
                width: 60.,
                length: 60.,
                height: 15.,
                thickness: 0.5,
                ear: 30.,
                tab: 6.,
                depth: 1.,
            },
            Tray {
                width: 400.,
                length: 300.,
                height: 80.,
                thickness: 5.,
                ear: 165.,
                tab: 42.,
                depth: 6.,
            },
        ] {
            let doc = tray.document();
            let graph = crate::planar::build_planar_graph(&doc, None);
            assert_eq!(graph.solid_face_count(), 13);
            assert_eq!(graph.faces.iter().filter(|f| f.is_hole).count(), 4);
            assert_eq!(graph.hinges.len(), 16);
            for s in &doc.segments {
                for p in [s.p1, s.p2] {
                    assert!(doc.segments.iter().any(|other| other.id != s.id
                        && (other.p1.dist(p) < 1e-6 || other.p2.dist(p) < 1e-6)));
                }
            }
        }
    }
}
