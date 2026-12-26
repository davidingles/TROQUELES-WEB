use super::*;

// A single editor inside the 2D viewport. Keyboard entry and clicking the field
// go through the same TextEdit, including decimal commas, paste and editing keys.
struct Field {
    label: &'static str,
    hint: &'static str,
    unit: &'static str,
    enabled: bool,
}

impl Field {
    fn mm(label: &'static str, hint: &'static str, enabled: bool) -> Self {
        Self { label, hint, unit: "mm", enabled }
    }
}

fn number(text: &str) -> Option<f64> {
    if !numeric_text(text) {
        return None;
    }
    let n = text.trim().replace(',', ".").parse::<f64>().ok()?;
    n.is_finite().then_some(n)
}

fn area_id() -> egui::Id {
    egui::Id::new("canvas_measure")
}

impl CadApp {
    fn editing_corners(&self) -> bool {
        self.live_corners_active() && (self.live_corner_drag.is_some() || !self.selected_live_corners.is_empty())
    }

    fn measure_field(&self) -> Option<Field> {
        if self.view_mode == ViewMode::Mode3D
            || self.any_face_pick_active()
            || matches!(
                self.draft,
                Some(
                    Draft::ClipboardPickRef { .. }
                        | Draft::ClipboardPaste { .. }
                        | Draft::MoveRepeat(_)
                        | Draft::PenBezier { .. }
                )
            )
        {
            return None;
        }
        if self.editing_corners() {
            return Some(Field::mm("Esquina", "Medida", true));
        }
        let angle = |label, enabled| Field { label, hint: "Ángulo", unit: "°", enabled };
        let distance = |enabled| Field::mm("Distancia", "Ej. 25,5", enabled);
        let factor = || Field { label: "Factor", hint: "Ej. 1,25", unit: "×", enabled: true };
        Some(match self.tool {
            Tool::Transform => match self.transform_drag.as_ref()?.handle {
                TransformHandle::Move => Field::mm("Mover", "Distancia o X Y", true),
                TransformHandle::Rotate => angle("Rotar", true),
                _ => factor(),
            },
            Tool::Stretch => match self.draft {
                Some(Draft::StretchReady { drag_origin: Some(_), ortho_lock, .. }) => Field::mm(
                    if ortho_lock || self.ortho_mode { "Ortogonal" } else { "Desplazar" },
                    "Distancia o X Y",
                    true,
                ),
                Some(Draft::StretchReady { .. }) => Field::mm("Desplazar", "X Y · ej. 10 -5", true),
                _ => Field::mm("Desplazar", "Marca vértices", false),
            },
            Tool::Move if !self.move_dim_mode => match self.draft {
                Some(Draft::Move { mode: MoveMode::Endpoint, .. }) => Field::mm("Longitud", "Ej. 100", true),
                Some(Draft::Move { mode: MoveMode::Slide, .. }) => Field::mm("Prolongar", "Distancia", true),
                _ => distance(matches!(self.draft, Some(Draft::Move { .. } | Draft::MoveVertices { .. }))),
            },
            Tool::Array => angle(
                if self.array_mode { "Array" } else { "Rotar" },
                matches!(self.draft, Some(Draft::ArrayCenter { .. })),
            ),
            Tool::Mirror => angle("Espejo", true),
            Tool::Guide => angle("Guía", true),
            Tool::Line if !self.line_bezier_mode => {
                Field::mm("Línea", "Longitud o X Y", matches!(self.draft, Some(Draft::LineStart(_))))
            }
            Tool::Rect => Field::mm("Ancho y alto", "Ej. 120 80", matches!(self.draft, Some(Draft::RectStart(_)))),
            Tool::Triangle => {
                Field::mm("Base y altura", "Ej. 100 80", matches!(self.draft, Some(Draft::TriangleStart(_))))
            }
            Tool::Circle => Field::mm("Radio", "Ej. 15", matches!(self.draft, Some(Draft::CircleCenter(_)))),
            Tool::Perpendicular => {
                Field::mm("Longitud", "Ej. 50", matches!(self.draft, Some(Draft::PerpendicularLine { .. })))
            }
            Tool::Parallel => distance(matches!(
                self.draft,
                Some(Draft::ParallelSeg(_) | Draft::ParallelGuide(_) | Draft::ParallelContour { .. })
            )),
            Tool::Tangent if self.tangent_mode == TangentMode::Circle => Field::mm(
                "Radio",
                "Dos trazos",
                matches!(&self.draft, Some(Draft::TangentTraces(v)) if v.len() == 2),
            ),
            Tool::Star => Field { label: "Puntas", hint: "3 a 128", unit: "", enabled: true },
            Tool::Chamfer => Field::mm("Chaflán", "Medida", true),
            Tool::Fillet => Field::mm("Redondear", "Radio", true),
            Tool::Scale if matches!(self.draft, Some(Draft::ScaleExtendLine { .. })) => {
                Field::mm("Longitud", "Ej. 100", true)
            }
            Tool::Scale => factor(),
            Tool::Select if matches!(self.draft, Some(Draft::SelectVertexMove { .. })) => {
                Field::mm("Vértice", "Longitud", true)
            }
            _ => return None,
        })
    }

    fn editor_id(&self) -> egui::Id {
        area_id().with((self.tool as u8, self.editing_corners()))
    }

    pub(super) fn over_canvas_input(ctx: &egui::Context, pos: Pos2) -> bool {
        ctx.layer_id_at(pos).is_some_and(|layer| layer.id == area_id())
    }

    // Give the very first digit to the editor without waiting for a click.
    // Leave search, dimensions and other focused widgets in charge of their keys.
    pub(super) fn route_canvas_input(&mut self, ctx: &egui::Context) -> bool {
        let id = self.editor_id();
        if ctx.memory(|m| m.has_focus(id)) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.memory_mut(|m| m.surrender_focus(id));
            return false;
        }
        if ctx.wants_keyboard_input() || self.selection_offset_input.is_some() {
            return false;
        }
        let (numeric, edit) = ctx.input(|i| {
            let numeric = i.events.iter().any(|e| match e {
                egui::Event::Text(s) if !i.modifiers.command && !i.modifiers.ctrl && !i.modifiers.alt => {
                    numeric_text(s)
                }
                egui::Event::Paste(s) => numeric_text(s),
                _ => false,
            });
            (numeric, i.key_pressed(Key::Backspace) || i.key_pressed(Key::Delete))
        });
        if !numeric && !edit {
            return false;
        }
        if let Some(field) = self.measure_field() {
            if field.enabled
                && (numeric
                    || self.draft.is_some()
                    || self.transform_drag.is_some()
                    || !self.typed_buf.is_empty()
                    || self.editing_corners())
            {
                crate::numeric::focus_for_typing(ctx, id);
                return true;
            }
        } else if numeric && self.selection_field_visible() {
            self.selection_offset_input = Some(String::new());
            crate::numeric::focus_for_typing(ctx, egui::Id::new("selection_offset_xy"));
            return true;
        }
        false
    }

    fn selection_field_visible(&self) -> bool {
        self.can_offset_selection()
            && self.view_mode != ViewMode::Mode3D
            && matches!(self.tool, Tool::Select | Tool::Transform | Tool::Align | Tool::Palletize)
    }

    pub(super) fn show_canvas_input(&mut self, ctx: &egui::Context, rect: Rect) {
        let field = self.measure_field();
        let selection =
            self.selection_offset_input.is_some() || (field.is_none() && self.selection_field_visible());
        if !selection && field.is_none() {
            return;
        }
        let width = (rect.width() - 12.0).clamp(142., 274.);
        let light = self.light_canvas;
        let (fill, stroke, accent) = if light {
            (Color32::from_rgb(248, 250, 252), Color32::from_rgb(148, 163, 184), Color32::from_rgb(3, 105, 121))
        } else {
            (Color32::from_rgb(15, 23, 36), Color32::from_rgb(52, 72, 94), Color32::from_rgb(94, 234, 212))
        };
        let pos = rect.center_bottom() - egui::vec2(0., 26.);
        egui::Area::new(area_id())
            .order(egui::Order::Foreground)
            .movable(false)
            .fade_in(false)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos)
            .default_size(egui::vec2(width, 32.))
            .constrain_to(rect)
            .show(ctx, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(rect));
                egui::Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1_f32, stroke))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(6.)
                    .show(ui, |ui| {
                        ui.set_width(width - 18.);
                        ui.spacing_mut().item_spacing.x = 6.;
                        ui.horizontal(|ui| {
                            if selection {
                                self.show_selection_offset(ui);
                            } else if let Some(field) = field {
                                ui.add_enabled_ui(field.enabled, |ui| self.measure_editor(ui, field, accent));
                            }
                        });
                    });
            });
    }

    // Keep confirmed presets visible, but start a fresh entry on the next digit.
    fn measure_hint(&self, field: &Field) -> String {
        if field.enabled && !self.editing_corners() {
            let value = match self.tool {
                Tool::Scale if self.draft.is_none() => Some(self.scale_factor),
                Tool::Chamfer | Tool::Fillet => Some(self.corner_val_mm),
                Tool::Star => Some(self.star_points as f64),
                Tool::Guide if self.guide_use_angle => Some(self.guide_angle_deg),
                Tool::Mirror if self.mirror_use_angle => Some(self.mirror_angle_deg),
                Tool::Array if self.array_use_angle => Some(self.array_angle_deg),
                Tool::Parallel if self.parallel_use_dist => Some(self.parallel_dist_mm),
                Tool::Perpendicular | Tool::Line if self.line_use_len => Some(self.line_len_mm),
                _ => None,
            };
            if let Some(v) = value {
                return v.to_string().replace('.', ",");
            }
        }
        field.hint.into()
    }

    fn measure_editor(&mut self, ui: &mut egui::Ui, field: Field, accent: Color32) {
        let id = self.editor_id();
        let submit = ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(Key::Enter));
        if ui.available_width() > 200. {
            ui.label(RichText::new(field.label).color(accent).size(12.5).strong());
        }
        let corners = self.editing_corners();
        let hint = self.measure_hint(&field);
        let buf = if corners { &mut self.live_corner_input } else { &mut self.typed_buf };
        let mut out = egui::TextEdit::singleline(buf)
            .id(id)
            .hint_text(hint)
            .char_limit(40)
            .font(FontId::proportional(13.))
            .desired_width((ui.available_width() - 60.).max(60.))
            .show(ui);
        crate::numeric::text(&mut out, buf, f64::MIN..=f64::MAX, 1.);
        let changed = out.response.changed();
        let empty = buf.trim().is_empty();
        let shift = ui.input(|i| i.modifiers.shift);
        if changed {
            self.sync_measure();
            if self.transform_drag.is_some() && (empty || self.valid_measure(shift)) {
                self.apply_transform_drag(self.last_world_mouse, false, shift);
            }
        }
        let valid = empty || self.valid_measure(shift);
        ui.label(RichText::new(field.unit).size(12.).color(accent));
        let button = egui::Button::new(RichText::new(if valid { "↵" } else { "!" }).color(if valid {
            accent
        } else {
            Color32::from_rgb(245, 158, 11)
        }))
        .min_size(egui::vec2(21., 19.));
        let clicked = ui
            .add_enabled(!empty, button)
            .on_hover_text(if valid { "Aplicar (Enter)" } else { "Revisa la medida y la dirección" })
            .clicked();
        if (submit || clicked) && field.enabled {
            if valid {
                out.response.surrender_focus();
                self.confirm_canvas_input(shift);
            } else {
                out.response.request_focus();
                self.status = "Medida incompleta. Revisa las cifras y la dirección del cursor.".into();
            }
        }
    }

    fn sync_measure(&mut self) {
        if self.editing_corners() {
            if let Some(drag) = &mut self.live_corner_drag {
                drag.locked_length_mm = number(&self.live_corner_input).filter(|n| *n >= 0.1);
                if let Some(val) = drag.locked_length_mm {
                    drag.radius_mm = val;
                    drag.is_dragging = true;
                }
            }
            return;
        }
        let value = number(&self.typed_buf);
        let positive = value.filter(|n| *n > 0.);
        let bind = |slot: &mut f64, enabled: &mut bool, v: Option<f64>| {
            *enabled = v.is_some();
            if let Some(n) = v {
                *slot = n;
            }
        };
        match self.tool {
            Tool::Stretch => {
                if let Some(Draft::StretchReady { drag_origin: Some(origin), typed_direction, .. }) =
                    &mut self.draft
                {
                    if self.typed_buf.is_empty() {
                        *typed_direction = None;
                    } else if typed_direction.is_none() {
                        *typed_direction = self.last_snap.point.sub(*origin).normalized();
                    }
                }
            }
            Tool::Move => bind(&mut self.move_dist_mm, &mut self.move_use_dist, positive),
            Tool::Array => bind(&mut self.array_angle_deg, &mut self.array_use_angle, value),
            Tool::Guide => bind(&mut self.guide_angle_deg, &mut self.guide_use_angle, value),
            Tool::Mirror => bind(&mut self.mirror_angle_deg, &mut self.mirror_use_angle, value),
            Tool::Perpendicular => bind(&mut self.line_len_mm, &mut self.line_use_len, positive),
            Tool::Circle => bind(&mut self.circle_radius_mm, &mut self.circle_use_radius, positive),
            Tool::Parallel => bind(&mut self.parallel_dist_mm, &mut self.parallel_use_dist, positive),
            Tool::Tangent => bind(&mut self.tangent_radius_mm, &mut self.tangent_use_radius, positive),
            Tool::Chamfer | Tool::Fillet => {
                if let Some(n) = positive.filter(|v| (0.05..=5000.).contains(v)) {
                    self.corner_val_mm = n;
                }
            }
            Tool::Scale if self.draft.is_none() => {
                if let Some(n) = positive.filter(|v| (0.05..=100.).contains(v)) {
                    self.scale_factor = n;
                }
            }
            Tool::Star => {
                if let Ok(n @ Self::STAR_POINTS_MIN..=Self::STAR_POINTS_MAX) =
                    self.typed_buf.trim().parse::<usize>()
                {
                    self.set_star_points(n, true);
                }
            }
            _ => {}
        }
    }

    pub(super) fn valid_measure(&self, shift: bool) -> bool {
        if self.editing_corners() {
            return number(&self.live_corner_input).is_some_and(|v| v >= 0.1);
        }
        let text = self.typed_buf.trim();
        if !numeric_text(text) {
            return false;
        }
        let val = number(text);
        match self.tool {
            Tool::Transform => match self.transform_drag.as_ref().map(|d| d.handle) {
                Some(TransformHandle::Rotate) => val.is_some(),
                Some(TransformHandle::Move) => val.is_some() || geometry::parse_xy_pair(text).is_some(),
                _ => val.is_some_and(|n| n > 0.),
            },
            Tool::Stretch => self.stretch_delta(self.last_snap.point, shift).is_some_and(|d| d != Vec2::ZERO),
            Tool::Rect | Tool::Triangle => {
                let min = if self.tool == Tool::Rect { 0.1 } else { 0.2 };
                geometry::parse_xy_pair(text).is_some_and(|(x, y)| x.abs() >= min && y.abs() >= min)
            }
            Tool::Line => {
                val.is_some_and(|v| v > 0.)
                    || geometry::parse_xy_pair(text).is_some_and(|(x, y)| x.abs() >= 0.05 || y.abs() >= 0.05)
            }
            Tool::Star => {
                text.parse::<usize>().is_ok_and(|n| (Self::STAR_POINTS_MIN..=Self::STAR_POINTS_MAX).contains(&n))
            }
            Tool::Array | Tool::Mirror | Tool::Guide => val.is_some(),
            Tool::Chamfer | Tool::Fillet => val.is_some_and(|n| (0.05..=5000.).contains(&n)),
            Tool::Scale if matches!(self.draft, Some(Draft::ScaleAxisDrag { .. })) => {
                val.is_some_and(|n| (0.05..=100.).contains(&n))
            }
            Tool::Scale if self.draft.is_none() => val.is_some_and(|n| (0.05..=100.).contains(&n)),
            Tool::Circle | Tool::Tangent | Tool::Scale => val.is_some_and(|n| n >= 0.1),
            Tool::Parallel => val.is_some_and(|n| n >= 0.05),
            Tool::Perpendicular => val.is_some_and(|n| n >= 0.25),
            _ => val.is_some_and(|n| n > 0.),
        }
    }

    // Only intercept clicks that finish a typed operation. Tools such as Mirror
    // and Guide still need the clicked position to place their axis.
    pub(super) fn confirm_canvas_click(&mut self, cursor: Vec2, shift: bool) -> bool {
        if self.typed_buf.is_empty() || self.measure_field().is_none() {
            return false;
        }
        if !self.valid_measure(shift) {
            self.status = "Corrige la medida o pulsa Esc para cancelar.".into();
            return true;
        }
        if self.tool == Tool::Stretch {
            self.apply_stretch_at(cursor, shift);
            return true;
        }
        if matches!(
            self.draft,
            Some(
                Draft::LineStart(_)
                    | Draft::RectStart(_)
                    | Draft::TriangleStart(_)
                    | Draft::SelectVertexMove { .. }
                    | Draft::ScaleExtendLine { .. }
                    | Draft::ScaleAxisDrag { .. }
            )
        ) {
            return self.confirm_canvas_input(shift);
        }
        false
    }

    pub(super) fn confirm_canvas_input(&mut self, shift: bool) -> bool {
        if self.editing_corners() {
            let val = if self.live_corner_input.is_empty() {
                self.live_corner_drag.as_ref().map(|d| d.radius_mm)
            } else {
                number(&self.live_corner_input)
            };
            if let Some(value) = val.filter(|v| *v >= 0.1) {
                let corners = match self.live_corner_drag.take() {
                    Some(drag) if drag.corners.is_empty() => vec![drag.anchor],
                    Some(drag) => drag.corners,
                    None => self.selected_live_corners.clone(),
                };
                self.apply_live_corners(&corners, value, self.live_corner_mode, self.live_corner_angle_deg);
                self.selected_live_corners.clear();
                self.live_corner_input.clear();
            } else {
                self.status = "Introduce una medida desde 0,1 mm.".into();
            }
            return true;
        }
        if self.typed_buf.is_empty() || !self.measure_field().is_some_and(|f| f.enabled) {
            return false;
        }
        if !self.valid_measure(shift) {
            self.status = "Corrige la medida o pulsa Esc para cancelar.".into();
            return true;
        }
        match self.tool {
            Tool::Transform => {
                self.apply_transform_drag(self.last_world_mouse, false, shift);
                self.transform_drag = None;
                self.typed_buf.clear();
            }
            Tool::Stretch => self.apply_stretch_at(self.last_snap.point, shift),
            Tool::Line | Tool::Rect | Tool::Triangle => self.apply_xy_dim_from_input(shift),
            Tool::Move => self.handle_canvas_click(self.last_world_mouse, self.last_snap.point, 0., false, shift),
            _ => {
                if !matches!(self.tool, Tool::Chamfer | Tool::Fillet | Tool::Guide | Tool::Mirror)
                    && self.draft.is_some()
                {
                    self.confirm_active_draft_with_enter();
                } else {
                    self.status = format!("{} · Valor fijado. Haz clic en el lienzo.", self.tool.label());
                }
                self.typed_buf.clear();
            }
        }
        true
    }

    // Explicit X Y always means a Cartesian offset. A single number scales the
    // aimed vector, including its sign. Only mouse placement uses the 0.5 mm grid.
    pub(super) fn stretch_delta(&self, cursor: Vec2, shift: bool) -> Option<Vec2> {
        let Some(Draft::StretchReady { drag_origin, ortho_lock, typed_direction, .. }) = &self.draft else {
            return None;
        };
        let text = self.typed_buf.trim();
        if let Some((x, y)) = geometry::parse_xy_pair(text) {
            return Some(Vec2::new(x, y));
        }
        let raw = cursor.sub((*drag_origin)?);
        let ortho = *ortho_lock || shift || self.ortho_mode;
        let constrain = |v: Vec2| {
            if !ortho {
                v
            } else if v.x.abs() >= v.y.abs() {
                Vec2::new(v.x, 0.)
            } else {
                Vec2::new(0., v.y)
            }
        };
        if text.is_empty() {
            Some(geometry::quantize_vec2_half_mm(constrain(raw)))
        } else {
            let direction = constrain(typed_direction.unwrap_or(raw)).normalized()?;
            Some(direction.scale(number(text)?))
        }
    }

    pub(super) fn apply_stretch_at(&mut self, cursor: Vec2, shift: bool) {
        let Some(d) = self.stretch_delta(cursor, shift).filter(|v| *v != Vec2::ZERO) else {
            self.status =
                "Señala una dirección e introduce una distancia o escribe X Y, por ejemplo 10 -5.".into();
            return;
        };
        let Some(Draft::StretchReady { targets, .. }) = &self.draft else { return };
        if targets.iter().any(|t| !self.layers.editable(t.seg_id, LayerKind::Die)) {
            self.status = "La selección contiene una capa bloqueada u oculta.".into();
            return;
        }
        let expanded = if self.merge_vertices {
            let mut list = geometry::expand_stretch_targets_welded(&self.doc, targets, geometry::VERTEX_WELD_TOL);
            list.retain(|t| self.layers.editable(t.seg_id, LayerKind::Die));
            list
        } else {
            targets.clone()
        };
        self.doc.push_undo();
        let moved = geometry::apply_stretch(&mut self.doc, &expanded, d.x, d.y);
        self.draft = None;
        self.selected.clear();
        self.selected_vertices.clear();
        self.typed_buf.clear();
        self.status = format!("Desplazar · {moved} trazos · ΔX {:+.3} mm · ΔY {:+.3} mm.", d.x, d.y);
    }

    pub(super) fn typed_number(&self) -> Option<f64> {
        number(&self.typed_buf)
    }

    pub(super) fn typed_length(&self) -> Option<f64> {
        self.typed_number().filter(|v| *v > 0.)
    }
}

fn numeric_text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '+' | '-' | ' '))
}
