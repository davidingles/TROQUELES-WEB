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

const SHIFT_SLIDER_SCALE: f64 = 0.08;

#[derive(Clone, Copy, Default)]
struct FineSlider {
    rail_id: Option<Id>,
    engaged: bool,
    last_pass: u64,
    precise: f64,
}

#[derive(Clone, Copy, Default)]
struct FocusSelectState {
    last_selected: Option<Id>,
}

fn focus_select_id() -> Id {
    Id::new("cad_numeric_focus_select")
}

/// When the first keystroke opens an editor, the new character must not be
/// selected at the end of the frame and replaced by the second keystroke.
pub fn focus_for_typing(ctx: &Context, id: Id) {
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.data_mut(|d| d.insert_temp(focus_select_id(), FocusSelectState { last_selected: Some(id) }));
}

/// Selects all text in a `TextEdit` (or focused `DragValue` editor) by ID.
pub fn select_all(ctx: &Context, id: Id) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(usize::MAX / 2),
    )));
    state.store(ctx, id);
}

/// Call once at the end of each frame so every `TextEdit` and `DragValue` in the
/// app automatically selects all previous content when it gains focus.
pub fn sync_focus_selection(ctx: &Context) {
    let focused = ctx.memory(|m| m.focused());
    let mut tracker = ctx.data(|d| d.get_temp::<FocusSelectState>(focus_select_id()).unwrap_or_default());
    if focused != tracker.last_selected {
        if let Some(id) = focused {
            if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
                if !ctx.input(|i| i.pointer.is_decidedly_dragging()) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(usize::MAX / 2),
                    )));
                    state.store(ctx, id);
                    ctx.request_repaint();
                }
                tracker.last_selected = Some(id);
            } else {
                // Focused widget has no TextEditState yet (e.g. DragValue focused via Tab
                // that will open its TextEdit on the next frame). Keep last_selected cleared
                // so we select all as soon as its TextEdit appears.
                tracker.last_selected = None;
            }
        } else {
            tracker.last_selected = None;
        }
        ctx.data_mut(|d| d.insert_temp(focus_select_id(), tracker));
    }
}

/// Returns true on the single frame a modal transitions from closed to open.
pub fn modal_just_opened(ctx: &Context, id: Id, open: bool) -> bool {
    let key = id.with("modal_was_open");
    let was_open = ctx.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    if was_open != open {
        ctx.data_mut(|d| d.insert_temp(key, open));
    }
    open && !was_open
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
    slider_impl(value, range, step, None, configure)
}

pub fn slider_stepped<'a, N: Numeric>(
    value: &'a mut N,
    range: RangeInclusive<N>,
    step: f64,
    configure: impl for<'b> FnOnce(egui::Slider<'b>) -> egui::Slider<'b> + 'a,
) -> impl Widget + 'a {
    slider_impl(value, range, step, Some(step), configure)
}

fn slider_impl<'a, N: Numeric>(
    value: &'a mut N,
    range: RangeInclusive<N>,
    step: f64,
    snap_step: Option<f64>,
    configure: impl for<'b> FnOnce(egui::Slider<'b>) -> egui::Slider<'b> + 'a,
) -> impl Widget + 'a {
    move |ui: &mut Ui| {
        let min = range.start().to_f64();
        let max = range.end().to_f64();
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        let ctx = ui.ctx().clone();
        let state_id = ui.id().with(ui.next_auto_id()).with("shift_fine");
        let rail_width = f64::from(ui.spacing().slider_width).max(20.0);
        let pass = ctx.cumulative_pass_nr();
        let (shift, primary_down, primary_pressed, pointer_delta) = ctx.input(|i| {
            (
                i.modifiers.shift,
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.delta(),
            )
        });
        let mut fine = ctx.data(|d| d.get_temp::<FineSlider>(state_id).unwrap_or_default());
        let rail_id = fine.rail_id;
        let span = hi - lo;

        let mut r = {
            let ctx_ref = &ctx;
            let fine_ref = &mut fine;
            let value_ref = &mut *value;
            let slider = egui::Slider::from_get_set(min..=max, move |v| {
                if let Some(raw) = v {
                    let is_rail_dragged =
                        primary_down && rail_id.is_some_and(|id| ctx_ref.dragged_id() == Some(id));
                    let is_rail_stopped = !primary_down
                        && fine_ref.engaged
                        && rail_id.is_some_and(|id| ctx_ref.drag_stopped_id() == Some(id));
                    if (is_rail_dragged && (shift || fine_ref.engaged)) || is_rail_stopped {
                        let scale = if shift { SHIFT_SLIDER_SCALE } else { 1.0 };
                        let delta_px = f64::from(pointer_delta.x);
                        let delta_val = (delta_px / rail_width) * span * scale;
                        if !fine_ref.engaged {
                            fine_ref.engaged = true;
                            fine_ref.precise = value_ref.to_f64();
                            fine_ref.last_pass = pass;
                            if !primary_pressed && delta_px != 0.0 {
                                fine_ref.precise = (fine_ref.precise + delta_val).clamp(lo, hi);
                            }
                        } else if fine_ref.last_pass != pass {
                            fine_ref.last_pass = pass;
                            fine_ref.precise = (fine_ref.precise + delta_val).clamp(lo, hi);
                        }
                        let out = if N::INTEGRAL {
                            fine_ref.precise.round().clamp(lo, hi)
                        } else if let Some(s) = snap_step.filter(|s| *s > 0.0) {
                            (lo + ((fine_ref.precise - lo) / s).round() * s).clamp(lo, hi)
                        } else {
                            round_decimal(fine_ref.precise, 1e6).clamp(lo, hi)
                        };
                        *value_ref = N::from_f64(out);
                    } else {
                        fine_ref.engaged = false;
                        fine_ref.precise = raw;
                        fine_ref.last_pass = pass;
                        *value_ref = N::from_f64(raw);
                    }
                }
                value_ref.to_f64()
            });
            configure(slider).ui(ui)
        };

        if !r.has_focus() && !r.gained_focus() && !r.lost_focus() {
            fine.rail_id = Some(r.id);
        }
        if !primary_down {
            fine.engaged = false;
        }
        ctx.data_mut(|d| d.insert_temp(state_id, fine));

        if r.gained_focus() {
            select_all(&ctx, r.id);
        }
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
        if r.gained_focus() {
            select_all(&r.ctx, r.id);
        }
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

    #[test]
    fn shift_drag_makes_slider_slower_and_more_precise() {
        let ctx = Context::default();
        let mut normal_val = 50.0_f64;
        let mut shift_val = 50.0_f64;
        let mut normal_rect = Rect::NOTHING;
        let mut shift_rect = Rect::NOTHING;

        let run = |events: Vec<Event>,
                   modifiers: Modifiers,
                   n: &mut f64,
                   s: &mut f64,
                   nr: &mut Rect,
                   sr: &mut Rect| {
            let raw = RawInput {
                events,
                modifiers,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().slider_width = 200.0;
                    *nr = ui
                        .add(slider(n, 0.0..=100.0, 1.0, |sl| sl.show_value(false)))
                        .rect;
                    *sr = ui
                        .add(slider(s, 0.0..=100.0, 1.0, |sl| sl.show_value(false)))
                        .rect;
                });
            });
        };

        // Initial layout frame
        run(vec![], Modifiers::NONE, &mut normal_val, &mut shift_val, &mut normal_rect, &mut shift_rect);

        // Drag normal slider right by 40px from center
        let p0 = normal_rect.center();
        run(
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );
        let p1 = p0 + vec2(40.0, 0.0);
        run(
            vec![Event::PointerMoved(p1)],
            Modifiers::NONE,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );
        run(
            vec![Event::PointerButton {
                pos: p1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );

        // Drag shift slider right by 40px from center while holding Shift
        let q0 = shift_rect.center();
        run(
            vec![
                Event::PointerMoved(q0),
                Event::PointerButton {
                    pos: q0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::SHIFT,
                },
            ],
            Modifiers::SHIFT,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );
        let q1 = q0 + vec2(40.0, 0.0);
        run(
            vec![Event::PointerMoved(q1)],
            Modifiers::SHIFT,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );
        run(
            vec![Event::PointerButton {
                pos: q1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::SHIFT,
            }],
            Modifiers::SHIFT,
            &mut normal_val,
            &mut shift_val,
            &mut normal_rect,
            &mut shift_rect,
        );

        let normal_delta = normal_val - 50.0;
        let shift_delta = shift_val - 50.0;
        assert!(normal_delta > 15.0, "normal drag delta too small: {normal_delta}");
        assert!(
            shift_delta > 0.5 && shift_delta < normal_delta * 0.25,
            "shift drag should be much finer than normal: shift={shift_delta}, normal={normal_delta}"
        );
    }

    #[test]
    fn focus_selects_all_text_in_text_edit() {
        let ctx = Context::default();
        let mut buf = "250.0".to_string();
        let id = Id::new("focus_select_test_input");
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let r = ui.add(TextEdit::singleline(&mut buf).id(id));
                r.request_focus();
            });
            sync_focus_selection(ctx);
        });
        let _ = ctx.run(
            RawInput {
                events: vec![Event::Text("99".into())],
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add(TextEdit::singleline(&mut buf).id(id));
                });
                sync_focus_selection(ctx);
            },
        );
        assert_eq!(buf, "99");
    }
}
