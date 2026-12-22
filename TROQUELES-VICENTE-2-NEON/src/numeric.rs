//! Shared wheel behavior for numeric fields, including sliders' value editors.
mod color;
pub use color::color_button;
use egui::{
    emath::Numeric, Context, Event, Id, LayerId, MouseWheelUnit, Pos2, RawInput, Rect, Response,
    Ui, Widget,
};
use std::ops::RangeInclusive;

#[derive(Clone, Copy)]
struct Target {
    layer: LayerId,
    rect: Rect,
}

#[derive(Clone, Default)]
struct Wheel {
    pass: u64,
    targets: Vec<Target>,
    pending: Vec<(LayerId, Pos2, f64)>,
}

fn wheel_id() -> Id {
    Id::new("cad_numeric_wheel")
}

// Consume the raw event before egui generates inertial scrolling. This also
// protects the canvas when it is painted before a floating editor.
pub fn route(ctx: &Context, raw: &mut RawInput) {
    let pass = ctx.cumulative_pass_nr();
    let mut pos = ctx.input(|i| i.pointer.hover_pos());
    let mut pending = Vec::new();
    raw.events.retain(|event| {
        match event {
            Event::PointerMoved(p) => pos = Some(*p),
            Event::PointerGone => pos = None,
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
            } => {
                let Some(p) = pos else { return true };
                let Some(layer) = ctx.layer_id_at(p) else {
                    return true;
                };
                let y = if delta.y == 0. && modifiers.shift {
                    delta.x
                } else {
                    delta.y
                };
                if y == 0.
                    || !ctx.data_mut(|d| {
                        let wheel = d.get_temp_mut_or_default::<Wheel>(wheel_id());
                        wheel.pass + 1 == pass
                            && wheel
                                .targets
                                .iter()
                                .any(|t| t.layer == layer && t.rect.contains(p))
                    })
                {
                    return true;
                }
                let ticks = match unit {
                    MouseWheelUnit::Point => {
                        if y.abs() < 14. {
                            y / 14.
                        } else {
                            y.signum()
                        }
                    }
                    MouseWheelUnit::Line | MouseWheelUnit::Page => y,
                };
                pending.push((layer, p, f64::from(ticks)));
                return false;
            }
            _ => {}
        }
        true
    });
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Wheel>(wheel_id()).pending = pending);
}

fn ticks(response: &Response) -> Option<(Pos2, f64)> {
    if !response.enabled() || !response.interact_rect.is_positive() {
        return None;
    }
    let ctx = &response.ctx;
    let pass = ctx.cumulative_pass_nr();
    let layer = response.layer_id;
    let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
    let rect = transform * response.interact_rect;
    let (p, delta) = ctx.data_mut(|d| {
        let w = d.get_temp_mut_or_default::<Wheel>(wheel_id());
        if w.pass != pass {
            w.pass = pass;
            w.targets.clear();
        }
        w.targets.push(Target { layer, rect });
        let mut hit = None;
        w.pending.retain(|&(target, pos, delta)| {
            if target != layer || !rect.contains(pos) {
                return true;
            }
            let (_, sum) = hit.get_or_insert((transform.inverse() * pos, 0.));
            *sum += delta;
            false
        });
        hit
    })?;
    let count = ctx.data_mut(|d| {
        let rest = d.get_temp_mut_or_default::<f64>(response.id.with("partial_wheel"));
        if *rest * delta < 0. {
            *rest = 0.;
        }
        *rest += delta;
        let whole = rest.trunc();
        *rest -= whole;
        whole
    });
    (count != 0.).then_some((p, count))
}

fn units(response: &Response, step: f64, integer: bool) -> f64 {
    let modifiers = response.ctx.input(|i| i.modifiers);
    if modifiers.shift {
        step * 10.
    } else if modifiers.alt && !integer {
        step / 10.
    } else {
        step
    }
}

fn round_decimal(value: f64, scale: f64) -> f64 {
    if value.abs() > f64::MAX / scale {
        value
    } else {
        (value * scale).round() / scale
    }
}

pub fn field<N: Numeric>(
    response: &mut Response,
    value: &mut N,
    range: RangeInclusive<N>,
    step: f64,
) -> bool {
    let Some((_, count)) = ticks(response) else {
        return false;
    };
    let (min, max) = (range.start().to_f64(), range.end().to_f64());
    if min > max {
        return false;
    }
    let next = (value.to_f64() + count * units(response, step, N::INTEGRAL)).clamp(min, max);
    let next = N::from_f64(if N::INTEGRAL {
        next.round()
    } else {
        round_decimal(next, 1e8).clamp(min, max)
    });
    if *value == next {
        return false;
    }
    *value = next;
    response.mark_changed();
    response.ctx.request_repaint();
    true
}

pub fn measure<'a, N: Numeric>(
    value: &'a mut N,
    range: RangeInclusive<N>,
    step: f64,
    label: &'static str,
) -> impl Widget + 'a {
    slider(value, range, step, move |s| s.step_by(step).text(label))
}

pub fn slider<'a, N: Numeric>(
    value: &'a mut N,
    range: RangeInclusive<N>,
    step: f64,
    configure: impl for<'b> FnOnce(egui::Slider<'b>) -> egui::Slider<'b> + 'a,
) -> impl Widget + 'a {
    move |ui: &mut Ui| {
        let mut r = configure(egui::Slider::new(value, range.clone())).ui(ui);
        if field(&mut r, value, range, step) && r.has_focus() {
            ui.data_mut(|d| d.remove::<String>(r.id));
        }
        r
    }
}

pub fn drag<'a, N: Numeric>(
    value: &'a mut N,
    range: RangeInclusive<N>,
    step: f64,
    configure: impl for<'b> FnOnce(egui::DragValue<'b>) -> egui::DragValue<'b> + 'a,
) -> impl Widget + 'a {
    move |ui: &mut Ui| {
        let mut r = configure(egui::DragValue::new(value).range(range.clone())).ui(ui);
        if field(&mut r, value, range, step) && r.has_focus() {
            // Discard the text cache so leaving the field cannot restore the old number.
            ui.data_mut(|d| d.remove::<String>(r.id));
        }
        r
    }
}

// A coordinate pair or the quick B1 dimensions share one text editor.
// Pick the token under the mouse, leaving all other numbers untouched.
pub fn text(
    out: &mut egui::text_edit::TextEditOutput,
    buf: &mut String,
    range: RangeInclusive<f64>,
    step: f64,
) -> bool {
    let Some((pos, count)) = ticks(&out.response) else {
        return false;
    };
    let cursor = out
        .galley
        .cursor_from_pos(pos - out.galley_pos)
        .ccursor
        .index;
    let index = buf.char_indices().nth(cursor).map_or(buf.len(), |(i, _)| i);
    let mut start = 0;
    let mut end = 0;
    for word in buf.split_whitespace() {
        start = end + buf[end..].find(word).unwrap();
        end = start + word.len();
        if index <= end {
            break;
        }
    }
    let old = &buf[start..end];
    let value = if old.is_empty() {
        0.
    } else {
        let Ok(value) = old.replace(',', ".").parse::<f64>() else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        value
    };
    let next =
        (value + count * units(&out.response, step, false)).clamp(*range.start(), *range.end());
    let mut formatted = round_decimal(next, 1e6).to_string();
    if old.contains(',') {
        formatted = formatted.replace('.', ",");
    }
    if old == formatted {
        return false;
    }
    buf.replace_range(start..end, &formatted);
    out.response.mark_changed();
    out.response.ctx.request_repaint();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{vec2, CentralPanel, Modifiers, TextEdit};

    fn frame(ctx: &Context, pos: Pos2, turns: f32, draw: impl FnMut(&mut Ui)) {
        let mut events = vec![Event::PointerMoved(pos)];
        if turns != 0. {
            events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0., turns),
                modifiers: Modifiers::NONE,
            });
        }
        let mut raw = RawInput {
            events,
            ..Default::default()
        };
        route(ctx, &mut raw);
        let mut draw = draw;
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| draw(ui));
        });
    }

    #[test]
    fn wheel_only_changes_hovered_input_and_has_no_scroll_tail() {
        let ctx = Context::default();
        let mut count = 2usize;
        let mut mm = 4.;
        let mut disabled = 0.;
        let mut areas = [Rect::NOTHING; 3];
        let mut run = |p: Pos2, delta: f32| {
            frame(&ctx, p, delta, |ui| {
                areas[0] = ui.add(drag(&mut count, 1..=4, 1., |d| d)).rect;
                areas[1] = ui.add(measure(&mut mm, 0.0..=10.0, 0.5, "Radio")).rect;
                areas[2] = ui
                    .add_enabled(false, drag(&mut disabled, 0.0..=2.0, 1., |d| d))
                    .rect;
            });
            (areas, count, mm, ctx.input(|i| i.smooth_scroll_delta.y))
        };
        let (r, ..) = run(Pos2::ZERO, 0.);
        let (_, n, v, scroll) = run(r[0].center(), 1.);
        assert_eq!((n, v, scroll), (3, 4., 0.));
        let (_, n, v, scroll) = run(r[0].center(), 0.);
        assert_eq!((n, v, scroll), (3, 4., 0.));
        let (_, n, v, scroll) = run(r[1].left_center() + vec2(12., 0.), -2.);
        assert_eq!((n, v, scroll), (3, 3., 0.));
        let (_, n, v, scroll) = run(r[0].center(), 5.);
        assert_eq!((n, v, scroll), (4, 3., 0.));
        assert_eq!(run(r[0].center(), 1.).3, 0.);
        assert_ne!(run(r[2].center(), 1.).3, 0.);
        assert_eq!(disabled, 0.);
    }

    #[test]
    fn wheel_over_color_popup_adjusts_only_its_channel() {
        let ctx = Context::default();
        let mut rgb = [72, 110, 210];
        let mut open = true;
        let mut draw = |ui: &mut Ui| {
            let r = color_button(ui, &mut rgb);
            if open {
                ui.memory_mut(|m| m.open_popup(r.id.with("channels")));
                open = false;
            }
        };
        for _ in 0..4 {
            frame(&ctx, Pos2::ZERO, 0., &mut draw);
        }
        let targets = ctx.data_mut(|d| d.get_temp::<Wheel>(wheel_id()).unwrap().targets);
        assert_eq!(targets.len(), 4);
        frame(&ctx, targets[1].rect.center(), -1., &mut draw);
        assert_eq!(rgb, [72, 109, 210]);
    }

    #[test]
    fn wheel_on_a_focused_drag_value_survives_focus_loss() {
        let ctx = Context::default();
        let mut value = 1.5;
        let mut rect = Rect::NOTHING;
        let mut run = |p, turns, focus| {
            frame(&ctx, p, turns, |ui| {
                let r = ui.add(drag(&mut value, 0.0..=10., 0.1, |d| d.speed(0.1)));
                rect = r.rect;
                if focus {
                    r.request_focus();
                } else {
                    r.surrender_focus();
                }
            });
            rect.center()
        };
        let pos = run(Pos2::ZERO, 0., true);
        run(pos, 0., true);
        run(pos, 1., true);
        run(pos, 0., false);
        run(pos, 0., false);
        assert_eq!(value, 1.6);
    }

    #[test]
    fn wheel_targets_one_number_of_a_coordinate_or_triple() {
        let ctx = Context::default();
        let mut buf = "20 123,5 50".to_string();
        let mut pos = Pos2::ZERO;
        for turns in [0., 1.] {
            frame(&ctx, pos, turns, |ui| {
                let mut out = TextEdit::singleline(&mut buf).show(ui);
                pos = out.galley_pos + out.galley.size() * 0.5;
                text(&mut out, &mut buf, 10.0..=5000., 1.);
            });
        }
        assert_eq!(buf, "20 124,5 50");
    }
}
