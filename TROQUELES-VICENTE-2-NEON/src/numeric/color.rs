//! The built-in picker hides its channel editors. Use the same numeric
//! controls as the other tools, keeping the saturation/value pad and hue bar.
use super::{drag, field};
use egui::{ecolor::Hsva, pos2, vec2, Color32, Mesh, Response, Sense, Ui};

pub fn color_button(ui: &mut Ui, rgb: &mut [u8; 3]) -> Response {
    let before = *rgb;
    let mut button = ui.add_sized(
        ui.spacing().interact_size,
        egui::Button::new("").fill(Color32::from_rgb(rgb[0], rgb[1], rgb[2])),
    );
    let popup = button.id.with("channels");
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup));
    }
    let side = if button.rect.center().y > ui.ctx().screen_rect().center().y {
        egui::AboveOrBelow::Above
    } else {
        egui::AboveOrBelow::Below
    };
    egui::popup_above_or_below_widget(
        ui,
        popup,
        &button,
        side,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(290.);
            channels(ui, rgb);
            let id = popup.with("hsv");
            let mut hsv = ui
                .data(|d| d.get_temp::<Hsva>(id))
                .filter(|h| bytes(*h) == *rgb)
                .unwrap_or_else(|| Hsva::from_rgb(rgb.map(|n| n as f32 / 255.)));
            let old = hsv;
            pad(ui, &mut hsv, false);
            pad(ui, &mut hsv, true);
            if old != hsv {
                *rgb = bytes(hsv);
            }
            ui.data_mut(|d| d.insert_temp(id, hsv));
        },
    );
    if *rgb != before {
        button.mark_changed();
    }
    button
}

fn bytes(h: Hsva) -> [u8; 3] {
    h.to_rgb().map(|n| (n * 255.).round() as u8)
}

fn channels(ui: &mut Ui, rgb: &mut [u8; 3]) {
    use egui::{
        ecolor::{gamma_u8_from_linear_f32, linear_f32_from_gamma_u8},
        style::NumericColorSpace,
    };
    let linear = ui.visuals().numeric_color_space == NumericColorSpace::Linear;
    ui.horizontal(|ui| {
        if ui
            .button(if linear { "0–1" } else { "0–255" })
            .on_hover_text("Cambiar entre RGB lineal y sRGB")
            .clicked()
        {
            ui.ctx().style_mut(|s| {
                s.visuals.numeric_color_space = if linear {
                    NumericColorSpace::GammaByte
                } else {
                    NumericColorSpace::Linear
                }
            });
        }
        for (v, prefix) in rgb.iter_mut().zip(["R ", "G ", "B "]) {
            if linear {
                let mut n = linear_f32_from_gamma_u8(*v);
                if ui
                    .add(drag(&mut n, 0.0..=1., 0.01, |d| {
                        d.speed(0.005).prefix(prefix).max_decimals(3)
                    }))
                    .changed()
                {
                    *v = gamma_u8_from_linear_f32(n);
                }
            } else {
                ui.add(drag(v, 0..=255, 1., |d| d.speed(0.5).prefix(prefix)));
            }
        }
        if ui.button("Copiar").clicked() {
            let values = rgb.map(|n| {
                if linear {
                    format!("{:.3}", linear_f32_from_gamma_u8(n))
                } else {
                    n.to_string()
                }
            });
            ui.ctx().copy_text(values.join(", "));
        }
    });
}

fn pad(ui: &mut Ui, h: &mut Hsva, hue: bool) {
    let (r, mut resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), if hue { 20. } else { 170. }),
        Sense::click_and_drag(),
    );
    if let Some(p) = resp.interact_pointer_pos() {
        let x = ((p.x - r.left()) / r.width()).clamp(0., 1.);
        if hue {
            h.h = x;
        } else {
            h.s = x;
            h.v = ((r.bottom() - p.y) / r.height()).clamp(0., 1.);
        }
    }
    if hue {
        field(&mut resp, &mut h.h, 0.0..=1., 1. / 360.);
    }
    let mut mesh = Mesh::default();
    let steps = if hue { 6 } else { 32 };
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = r.left() + t * r.width();
        let col = if hue {
            Hsva::new(t, 1., 1., 1.)
        } else {
            Hsva::new(h.h, t, 1., 1.)
        };
        let [red, green, blue] = bytes(col);
        let color = Color32::from_rgb(red, green, blue);
        mesh.colored_vertex(pos2(x, r.top()), color);
        mesh.colored_vertex(
            pos2(x, r.bottom()),
            if hue { color } else { Color32::BLACK },
        );
        if i > 0 {
            let k = i * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    ui.painter().add(mesh);
    let point = if hue {
        r.left_center() + vec2(h.h * r.width(), 0.)
    } else {
        r.left_bottom() + vec2(h.s * r.width(), -h.v * r.height())
    };
    ui.painter().circle_stroke(point, 5., (3., Color32::BLACK));
    ui.painter().circle_stroke(point, 5., (1.5, Color32::WHITE));
}
