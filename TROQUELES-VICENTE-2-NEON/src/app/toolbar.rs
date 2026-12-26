use super::*;
use egui::{vec2, Response, Sense, Ui};

// Reserve both rows on the first frame, before egui measures the panel.
pub(super) const HEADER_HEIGHT: f32 = 12. + 34. + 4. + 60.;

// Paint only, so drags and clicks pass through to the drawing.
pub(super) fn draw_active_tool(
    painter: &egui::Painter,
    canvas: Rect,
    app: &CadApp,
    obstacles: &[Rect],
) {
    let tool = app.tool;
    let (fill, text, accent) = if app.light_canvas {
        (
            Color32::from_white_alpha(205),
            Color32::from_gray(62),
            darken_for_light(tool.accent()),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(19, 29, 44, 185),
            Color32::from_gray(199),
            tool.accent(),
        )
    };
    let label = painter.layout_no_wrap(tool.label().into(), FontId::proportional(11.5), text);
    let mut badge = Rect::from_center_size(
        canvas.center_top() + vec2(0., 28.),
        vec2(label.size().x + 36., 23.),
    );
    for obstacle in obstacles {
        if badge.intersects(obstacle.expand(5.)) {
            badge = badge.translate(vec2(0., obstacle.bottom() + 7. - badge.top()));
        }
    }
    painter.rect_filled(badge, 6., fill);
    painter.rect_stroke(
        badge,
        6.,
        Stroke::new(1.0_f32, accent.gamma_multiply(0.35)),
        egui::StrokeKind::Inside,
    );
    let icon = Rect::from_center_size(badge.left_center() + vec2(15., 0.), vec2(16., 16.));
    if tool == Tool::Paint && !app.stroke_color_toggle_mode {
        let [r, g, b] = app.active_rgb;
        painter.circle(
            icon.center(),
            6.,
            Color32::from_rgb(r, g, b),
            Stroke::new(1.0_f32, text),
        );
    } else {
        icons::draw_tool_icon(painter, icon, tool, accent);
    }
    painter.galley(
        badge.left_center() + vec2(27., -label.size().y / 2.),
        label,
        text,
    );
}

// Use the original button response so the corner and the tool cannot both fire.
pub(super) fn quick_dot(ui: &Ui, response: &Response, tool: Tool) -> bool {
    let tip = match tool {
        Tool::Zoom => "Encuadrar todo sin cambiar de herramienta",
        Tool::Erase => "Borrar la selección sin cambiar de herramienta",
        Tool::Array => "Rotar 90° usando el punto o vértice más cercano como eje",
        Tool::Doctor => "Ejecutar «Limpiar solapadas» (solapamientos y uniones) en un clic sin cambiar de herramienta",
        Tool::Line => "Dibujar línea solo en ejes de 0°, 45° y 90°",
        _ => return false,
    };
    let center = response.rect.right_top() + vec2(-7., 7.);
    let over = ui
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|p| response.rect.contains(p) && p.distance(center) <= 7.5);
    ui.painter().circle(
        center,
        if over { 5.5 } else { 4.5 },
        Color32::from_rgb(255, 54, 64),
        Stroke::new(1.0_f32, Color32::from_rgb(74, 16, 23)),
    );
    if over && response.hovered() {
        response
            .clone()
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tip);
    }
    over
}

impl CadApp {
    pub(super) fn quick_action(&mut self, tool: Tool) {
        match tool {
            Tool::Zoom => {
                self.pending_fit = true;
                if self.view_mode != ViewMode::Mode2D {
                    self.cam_3d.auto_fitted = false;
                }
            }
            Tool::Erase => {
                self.filter_layer_selection();
                if self.tool == Tool::Texture && self.paint_selection.is_some() {
                    self.delete_selected_paint_target();
                } else if !self.selected.is_empty() {
                    self.delete_selected_or_at(Vec2::ZERO, "Borrar");
                    self.transform_drag = None;
                    self.selected_live_corners.clear();
                    self.live_corner_drag = None;
                } else {
                    self.status = "No hay elementos seleccionados para borrar.".into();
                }
            }
            Tool::Array => {
                self.set_tool(Tool::Array);
                self.array_snap_90 = true;
                self.array_copies = 0;
                self.array_use_angle = false;
                self.status = "Rotar 90°: haz clic cerca de un punto o vértice para usarlo como eje de giro en pasos de 90°.".into();
            }
            Tool::Doctor => {
                self.action_clean_overlaps();
            }
            Tool::Line => {
                self.set_tool(Tool::Line);
                self.ortho_mode = true;
                self.status = "Línea (0° / 45° / 90°): dibuja líneas restringidas a los ejes de 0°, 45° y 90°.".into();
            }
            _ => {}
        }
    }
}

pub(super) struct ToolGrid {
    pub bar_width: f32,
    pub button_width: f32,
    columns: usize,
}

impl ToolGrid {
    const GAP: f32 = 3.;
    const FIXED: f32 = 745.;
    const CARDS: f32 = Self::FIXED + 4. * 66.;

    pub fn new(available: f32, count: usize) -> Self {
        let columns = count.div_ceil(2);
        // Keep the targets usable on narrow windows. Only the toolbar scrolls.
        let bar_width = available.max(Self::CARDS + columns as f32 * (25. + Self::GAP));
        let button_width = ((bar_width - Self::CARDS) / columns as f32 - Self::GAP)
            .floor()
            .min(56.);
        Self {
            bar_width,
            button_width,
            columns,
        }
    }

    pub fn show(&self, ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
        egui::ScrollArea::horizontal()
            .id_salt("cad_tool_cards")
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(self.bar_width, 60.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    content,
                );
            });
    }

    pub fn category_width(&self) -> f32 {
        ((self.bar_width - self.size().x - Self::GAP - Self::FIXED) / 4.)
            .floor()
            .clamp(66., 98.)
    }

    pub fn size(&self) -> EguiVec2 {
        vec2(
            self.columns as f32 * (self.button_width + Self::GAP) - Self::GAP,
            60.,
        )
    }

    fn cell(&self, origin: Pos2, i: usize) -> Rect {
        let offset = vec2(
            (i % self.columns) as f32 * (self.button_width + Self::GAP),
            (i / self.columns) as f32 * 32.,
        );
        Rect::from_min_size(origin + offset, vec2(self.button_width, 28.))
    }

    pub fn buttons<'a>(
        &'a self,
        ui: &'a Ui,
        bounds: Rect,
    ) -> impl FnMut() -> (Rect, Response) + 'a {
        let mut i = 0;
        move || {
            let rect = self.cell(bounds.min, i);
            let response =
                ui.interact(rect, ui.make_persistent_id(("cad_tool", i)), Sense::click());
            i += 1;
            (rect, response)
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Guides,
    Tangents,
    Corners,
    Faces,
    Grid,
    Theme,
    Canvas,
    Names,
    Dimensions(DimsMode),
}

impl Icon {
    fn draw(self, painter: &egui::Painter, rect: Rect, col: Color32, active: bool) {
        let c = rect.center();
        let pt = |x, y| c + vec2(x, y);
        let stroke = Stroke::new(1.5_f32, col);
        let line = |x, y, u, v| {
            painter.line_segment([pt(x, y), pt(u, v)], stroke);
        };
        let frame = |r| {
            painter.rect_stroke(r, 2., stroke, egui::StrokeKind::Middle);
        };
        match self {
            Self::Guides => {
                for i in [-9., -4., 1., 6.] {
                    line(i, -3., i + 3., -3.);
                    line(-3., i, -3., i + 3.);
                }
                frame(Rect::from_min_max(pt(-3., -3.), pt(7., 7.)));
                painter.circle_filled(pt(-3., -3.), 2.5, col);
            }
            Self::Tangents => icons::draw_tool_icon(painter, rect, Tool::Tangent, col),
            Self::Corners => {
                line(-8., 8., -8., -8.);
                line(-8., -8., 8., -8.);
                painter.circle_stroke(pt(-1., -1.), 3., stroke);
                painter.circle_filled(pt(-8., -8.), 2., col);
            }
            Self::Faces => {
                for (a, b) in [(-9., -3.), (-1., 9.)] {
                    let r = Rect::from_min_max(pt(a, -7.), pt(b, 7.));
                    painter.rect_filled(r, 1., col.gamma_multiply(0.35));
                    frame(r);
                }
            }
            Self::Grid => {
                frame(rect.shrink(2.));
                for i in [-3., 3.] {
                    line(i, -9., i, 9.);
                    line(-9., i, 9., i);
                }
            }
            Self::Theme => icons::draw_theme_icon(painter, rect, active, col),
            Self::Canvas => icons::draw_canvas_theme_icon(painter, rect, active, col),
            Self::Names => {
                painter.add(egui::Shape::closed_line(
                    vec![
                        pt(-9., -7.),
                        pt(0., -7.),
                        pt(9., 2.),
                        pt(2., 9.),
                        pt(-9., 0.),
                    ],
                    stroke,
                ));
                painter.circle_stroke(pt(-5., -3.), 1.5, stroke);
            }
            Self::Dimensions(mode) => {
                icons::draw_tool_icon(painter, rect, Tool::Dimension, col);
                match mode {
                    DimsMode::Hidden => line(-8., 8., 8., -8.),
                    DimsMode::Principales => (),
                    DimsMode::Todas => {
                        line(0., -5., 0., 5.);
                        line(-9., 8., 9., 8.);
                        line(-9., -8., 9., -8.);
                    }
                }
            }
        }
    }
}

fn button_with_rect(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    width: f32,
) -> (bool, Rect) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            active,
            label,
        )
    });
    let dark = ui.visuals().dark_mode;
    let accent = if dark {
        Color32::from_rgb(72, 200, 255)
    } else {
        Color32::from_rgb(0, 104, 161)
    };
    let hovered = response.hovered() || response.has_focus();
    let style = ui.style().interact(&response);
    let (fill, edge, ink) = if active {
        (
            if dark {
                Color32::from_rgb(12, 101, 149)
            } else {
                accent
            },
            if hovered { Color32::WHITE } else { accent },
            Color32::WHITE,
        )
    } else {
        (
            style.weak_bg_fill,
            if hovered {
                accent
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke.color
            },
            if hovered {
                accent
            } else {
                ui.visuals().text_color()
            },
        )
    };
    let p = ui.painter();
    p.rect_filled(rect, 6., fill);
    p.rect_stroke(rect, 6., (1., edge), egui::StrokeKind::Inside);
    icon.draw(
        p,
        Rect::from_center_size(rect.center(), vec2(22., 22.)),
        ink,
        active,
    );
    let clicked = response
        .on_hover_text(label)
        .on_disabled_hover_text(label)
        .clicked();
    (clicked, rect)
}

fn button(ui: &mut Ui, icon: Icon, label: &str, active: bool, width: f32) -> bool {
    button_with_rect(ui, icon, label, active, width).0
}

fn toggle(ui: &mut Ui, icon: Icon, label: &str, value: &mut bool) {
    if button(ui, icon, label, *value, 41.) {
        *value = !*value;
    }
}

impl CadApp {
    pub(super) fn view_controls(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(6., 5.);
        ui.horizontal(|ui| {
            toggle(
                ui,
                Icon::Guides,
                "Guías inteligentes",
                &mut self.smart_guides_enabled,
            );
            ui.add_enabled_ui(self.smart_guides_enabled, |ui| {
                if button(
                    ui,
                    Icon::Tangents,
                    "Tangencias a círculos · Requiere guías inteligentes",
                    self.smart_guides_enabled && self.smart_tangents,
                    41.,
                ) {
                    self.smart_tangents = !self.smart_tangents;
                }
            });
            toggle(
                ui,
                Icon::Corners,
                "Controles de radio y chaflán en las esquinas",
                &mut self.show_corner_widgets,
            );
            toggle(ui, Icon::Faces, "Mostrar caras", &mut self.show_faces);
            toggle(ui, Icon::Grid, "Mostrar rejilla", &mut self.show_grid);
            if button(
                ui,
                Icon::Theme,
                "Tema claro de la interfaz",
                self.light_mode,
                41.,
            ) {
                self.light_mode = !self.light_mode;
                apply_theme_visuals(ui.ctx(), self.light_mode);
                self.status = if self.light_mode {
                    "Tema claro activado."
                } else {
                    "Tema oscuro activado."
                }
                .into();
            }
            if button(
                ui,
                Icon::Canvas,
                "Fondo blanco del lienzo y las reglas",
                self.light_canvas,
                41.,
            ) {
                self.light_canvas = !self.light_canvas;
                self.status = if self.light_canvas {
                    "Mesa de trabajo y reglas en blanco."
                } else {
                    "Mesa de trabajo y reglas en negro."
                }
                .into();
            }
        });
        ui.horizontal(|ui| {
            part_options::slider_style(ui);
            ui.spacing_mut().slider_width = 76.;
            ui.add_enabled_ui(self.layers.dims.editable(), |ui| {
                let mut group_rect = Rect::NOTHING;
                for (mode, label) in [
                    (DimsMode::Hidden, "Ocultar cotas automáticas"),
                    (DimsMode::Principales, "Cotas principales"),
                    (DimsMode::Todas, "Todas las cotas"),
                ] {
                    let (clicked, rect) = button_with_rect(
                        ui,
                        Icon::Dimensions(mode),
                        label,
                        self.dims_mode == mode,
                        32.,
                    );
                    group_rect = group_rect.union(rect);
                    if clicked {
                        self.dims_mode = mode;
                    }
                }
                if group_rect.is_positive() {
                    let dark = ui.visuals().dark_mode;
                    let border_col = if dark {
                        Color32::from_rgb(110, 130, 155)
                    } else {
                        Color32::from_rgb(130, 148, 170)
                    };
                    ui.painter().rect_stroke(
                        group_rect.expand2(vec2(2.5, 1.5)),
                        8.,
                        Stroke::new(1.25_f32, border_col),
                        egui::StrokeKind::Outside,
                    );
                }
                ui.add_space(2.);
                ui.add_enabled(
                    self.dims_mode != DimsMode::Hidden,
                    crate::numeric::slider(&mut self.dims_font_size, 8.0..=22.0, 0.5, |s| s.show_value(false)),
                )
                .on_hover_text(format!("Tamaño de las cotas · {:.1}", self.dims_font_size));
            });
            ui.separator();
            if button(
                ui,
                Icon::Names,
                "Mostrar nombres de las áreas",
                self.show_area_names,
                32.,
            ) {
                self.show_area_names = !self.show_area_names;
            }
            ui.add_enabled(
                self.show_area_names,
                crate::numeric::slider(&mut self.area_name_size, 8.0..=24.0, 1., |s| s.show_value(false)
                    .max_decimals(0)),
            )
            .on_hover_text(format!(
                "Tamaño de los nombres · {:.0}",
                self.area_name_size
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_actions_keep_tool_and_only_delete_selected() {
        let mut app = CadApp::default();
        app.set_tool(Tool::Line);
        app.pending_fit = false;
        app.quick_action(Tool::Zoom);
        assert!(app.pending_fit);
        assert_eq!(app.tool, Tool::Line);
        let id = app.doc.add_text(Vec2::ZERO, "Eliminar".into(), 4., [0; 3]);
        app.doc.add_text(Vec2::ZERO, "Conservar".into(), 4., [0; 3]);
        app.selected.insert(id);
        app.quick_action(Tool::Erase);
        app.quick_action(Tool::Erase);
        assert_eq!(app.tool, Tool::Line);
        assert_eq!(app.doc.texts.len(), 1);
        assert_eq!(app.doc.texts[0].content, "Conservar");
        app.doc.undo();
        assert_eq!(app.doc.texts.len(), 2);
    }

    #[test]
    fn two_tool_rows_align_with_cards() {
        for width in [1000., 1258., 1344., 1552., 1898., 2538.] {
            let grid = ToolGrid::new(width, 30);
            let first = grid.cell(Pos2::ZERO, 0);
            let last = grid.cell(Pos2::ZERO, 29);
            assert_eq!(first.top(), 0.);
            assert_eq!(last.bottom(), 60.);
            assert_eq!(last.right(), grid.size().x);
            assert!(grid.bar_width - last.right() - 3. >= ToolGrid::CARDS);
            for i in 0..30 {
                let r = grid.cell(Pos2::ZERO, i);
                assert!(r.width() >= 25.);
                for j in 0..i {
                    assert!(!r.intersects(grid.cell(Pos2::ZERO, j)));
                }
            }
        }
    }

    #[test]
    fn second_row_is_clickable_next_to_cards() {
        let ctx = egui::Context::default();
        let grid = ToolGrid::new(1344., 30);
        assert_eq!(grid.bar_width, ToolGrid::CARDS + 15. * 28.);
        let mut clicked = None;
        for press in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1344., 400.)));
            if let Some(pressed) = press {
                let pos = grid.cell(Pos2::ZERO, 29).center();
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(input, |ctx| {
                egui::TopBottomPanel::top("test")
                    .default_height(HEADER_HEIGHT)
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        grid.show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            let (tools, _) = ui.allocate_exact_size(grid.size(), Sense::hover());
                            {
                                let mut next = grid.buttons(ui, tools);
                                for i in 0..30 {
                                    if next().1.clicked() {
                                        clicked = Some(i);
                                    }
                                }
                            }
                            let (card, _) = ui.allocate_exact_size(vec2(68., 60.), Sense::click());
                            assert_eq!(card.y_range(), tools.y_range());
                        });
                    });
            });
        }
        assert_eq!(clicked, Some(29));
    }

    #[test]
    fn controls_fit_and_respect_guide_state() {
        let ctx = egui::Context::default();
        let mut app = CadApp::default();
        app.smart_guides_enabled = false;
        app.smart_tangents = false;
        let frame = |app: &mut CadApp, click: Option<Pos2>| {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(330., 69.)));
            if let Some(pos) = click {
                input.events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.set_max_size(vec2(330., 69.));
                        app.view_controls(ui);
                        let size = ui.min_size();
                        assert!(size.x <= 330. && size.y <= 69., "{size:?}");
                    });
            });
        };
        frame(&mut app, None);
        frame(&mut app, Some(egui::pos2(67., 16.)));
        assert!(!app.smart_tangents);
        frame(&mut app, Some(egui::pos2(20., 16.)));
        assert!(app.smart_guides_enabled);
        frame(&mut app, Some(egui::pos2(67., 16.)));
        assert!(app.smart_tangents);
        for (x, mode) in [
            (92., DimsMode::Todas),
            (54., DimsMode::Principales),
            (16., DimsMode::Hidden),
        ] {
            frame(&mut app, Some(egui::pos2(x, 53.)));
            assert_eq!(app.dims_mode, mode);
        }
    }
}
