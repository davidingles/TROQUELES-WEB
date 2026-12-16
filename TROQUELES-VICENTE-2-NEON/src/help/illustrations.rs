use super::content::Picture;
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Shape, Stroke, StrokeKind, Ui};

const CUT: Color32 = Color32::from_rgb(79, 171, 255);
const FOLD: Color32 = Color32::from_rgb(255, 99, 110);
const GOLD: Color32 = Color32::from_rgb(255, 196, 103);
const MINT: Color32 = Color32::from_rgb(85, 226, 187);
const PAPER: Color32 = Color32::from_rgb(18, 35, 54);

fn board(ui: &mut Ui, size: egui::Vec2) -> (Painter, Rect) {
    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 9.0, PAPER);
    (p, r)
}

// The same cross-shaped net, seen from above and in an orthographic projection.
// Each wall rotates as a rigid face around its own edge of the base.
pub(super) fn folding_demo(ui: &mut Ui, angle: f32, height: f32) {
    let (p, r) = board(ui, vec2(ui.available_width(), height));
    for x in (10..r.width() as usize).step_by(16) {
        for y in (10..r.height() as usize).step_by(16) {
            p.circle_filled(
                r.min + vec2(x as f32, y as f32),
                0.9,
                Color32::from_white_alpha(26),
            );
        }
    }
    for flat in [true, false] {
        let c = r.center() + vec2(r.width() * if flat { -0.25 } else { 0.25 }, -8.0);
        let (rise, run) = if flat {
            (0.0, 1.0)
        } else {
            angle.to_radians().sin_cos()
        };
        let scale = (r.width() / 500.0).min((height - 48.) / 110.);
        let project = |x: f32, y: f32, z: f32| {
            c + scale
                * if flat {
                    vec2(x, y)
                } else {
                    vec2(
                        0.8 * x - 0.6 * y,
                        0.33 * x + 0.44 * y - 0.835 * z + 10.0 * rise,
                    )
                }
        };
        let corners = [(-51., -30.), (51., -30.), (51., 30.), (-51., 30.)];
        let base = corners.map(|(x, y)| project(x, y, 0.));
        let wall = |i: usize, dx: f32, dy: f32, fill: Color32| {
            let j = (i + 1) % 4;
            let top = |n: usize| {
                let (x, y) = corners[n];
                project(x + dx * run, y + dy * run, 25. * rise)
            };
            let face = vec![base[i], top(i), top(j), base[j]];
            p.add(Shape::convex_polygon(face, fill, Stroke::new(1.9_f32, CUT)));
            p.line_segment([base[i], base[j]], Stroke::new(2.1_f32, FOLD));
        };
        p.add(Shape::convex_polygon(
            base.to_vec(),
            Color32::from_rgb(44, 72, 99),
            Stroke::NONE,
        ));
        wall(0, 0., -25., Color32::from_rgb(52, 100, 146));
        wall(3, -25., 0., Color32::from_rgb(39, 81, 120));
        wall(1, 25., 0., Color32::from_rgb(43, 89, 132));
        wall(2, 0., 25., Color32::from_rgb(57, 114, 165));
        if flat {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "BASE",
                FontId::proportional(12.),
                Color32::WHITE,
            );
        }
        let label = if flat { "PLANO  2D" } else { "PLEGADO  3D" };
        p.text(
            pos2(c.x, r.bottom() - 16.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.),
            if flat { CUT } else { MINT },
        );
    }
    p.arrow(
        r.center() - vec2(17., 8.),
        vec2(34., 0.),
        Stroke::new(2.0_f32, MINT),
    );
}

pub(super) fn thumbnail(ui: &mut Ui, picture: &Picture) {
    let (p, r) = board(ui, vec2(146., 100.));
    let c = r.center();
    let at = |x, y| c + vec2(x, y);
    let line = |x, y, u, v, col| {
        p.line_segment([at(x, y), at(u, v)], Stroke::new(2.0_f32, col));
    };
    let label = |x, y, s: &str, col| {
        p.text(
            at(x, y),
            Align2::CENTER_CENTER,
            s,
            FontId::proportional(12.),
            col,
        );
    };
    let outline = |x, y, w, h, radius| {
        p.rect_stroke(
            Rect::from_min_size(at(x, y), vec2(w, h)),
            radius,
            Stroke::new(2.0_f32, CUT),
            StrokeKind::Inside,
        );
    };
    match picture {
        Picture::Tool(tool) => {
            crate::icons::draw_tool_icon(
                &p,
                Rect::from_center_size(at(0., -10.), vec2(38., 38.)),
                *tool,
                MINT,
            );
            label(0., 30., tool.label(), Color32::WHITE);
        }
        Picture::BoxPlan => {
            let doc = crate::templates::generate_b1_sin_retranqueos(200., 300., 150.);
            let segs: Vec<_> = doc.segments.iter().map(|s| (s.p1, s.p2, s.kind)).collect();
            crate::renderer_2d::draw_dieline_preview(&p, r.shrink(4.), &segs);
        }
        Picture::Radius => {
            outline(-45., -30., 90., 60., 6.);
            label(0., 0., "120 × 80", Color32::WHITE);
            line(39., -29., 52., -39., GOLD);
            label(61., -39., "R5", GOLD);
            for x in [-38., 38.] {
                for y in [-23., 23.] {
                    p.circle_filled(at(x, y), 2.6, GOLD);
                }
            }
        }
        Picture::Trim => {
            for y in [-24., 24.] {
                for x in [-25., 25.] {
                    line(x, y - 15., x, y + 15., CUT);
                    line(x, y, 2.4 * x, y, CUT);
                }
            }
            line(-25., -24., 25., -24., GOLD);
            p.arrow(at(0., -12.), vec2(0., 22.), Stroke::new(2.0_f32, MINT));
            label(15., 0., "T", Color32::WHITE);
        }
        Picture::Pallet => {
            for i in 0..4 {
                for j in 0..4 {
                    outline(-60. + 30. * i as f32, -40. + 20. * j as f32, 30., 20., 2.);
                }
            }
            p.rect_stroke(
                r.shrink(9.),
                3.,
                Stroke::new(2.0_f32, GOLD),
                StrokeKind::Inside,
            );
        }
        Picture::Timeline => {
            line(-48., 25., 48., 25., CUT);
            line(-48., 25., 48., -20., MINT);
            for (x, y, s) in [(-48., 25., "0°"), (48., -20., "90°")] {
                p.circle_filled(at(x, y), 4., GOLD);
                label(x, y - 14., s, Color32::WHITE);
            }
            label(-48., 39., "F0", CUT);
            label(48., 39., "F20", CUT);
        }
    }
}
