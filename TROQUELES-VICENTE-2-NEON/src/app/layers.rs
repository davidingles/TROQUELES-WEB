use super::*;
#[cfg(test)]
mod tests;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub hidden: bool,
    pub locked: bool,
}

impl Layer {
    pub fn editable(self) -> bool {
        !self.hidden && !self.locked
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    pub die: Layer,
    pub dims: Layer,
    pub print: Layer,
    pub notes: Layer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Die,
    Dims,
    Print,
    Notes,
}

const ROWS: [Kind; 4] = [Kind::Die, Kind::Dims, Kind::Print, Kind::Notes];

#[derive(Clone, Copy)]
pub(super) struct Sweep {
    visibility: bool,
    target: bool,
    last_row: usize,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Die => "Troquel",
            Self::Dims => "Cotas",
            Self::Print => "Arte Final",
            Self::Notes => "Apuntes",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Die => "Vectores, guías, rellenos y textos CAD",
            Self::Dims => "Cotas manuales y automáticas",
            Self::Print => "Impresión, imagen y fondo de la textura",
            Self::Notes => "Indicaciones, dibujos y textos de Textura",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Die => Color32::from_rgb(28, 144, 255),
            Self::Dims => Color32::from_rgb(30, 194, 122),
            Self::Print => Color32::from_rgb(176, 117, 249),
            Self::Notes => Color32::from_rgb(245, 165, 48),
        }
    }
}

impl Layers {
    pub(super) fn pick_paint(
        self,
        art: &ArtworkOverlay,
        pt: Vec2,
        tolerance: f64,
    ) -> Option<PaintSelection> {
        if self.notes.editable() {
            if let Some(i) = art.hit_test_item_world(pt, tolerance) {
                return Some(PaintSelection::Item(i));
            }
        }
        (self.print.editable() && art.photo.as_ref().is_some_and(|p| p.contains_world(pt)))
            .then_some(PaintSelection::Photo)
    }
    fn get_mut(&mut self, kind: Kind) -> &mut Layer {
        match kind {
            Kind::Die => &mut self.die,
            Kind::Dims => &mut self.dims,
            Kind::Print => &mut self.print,
            Kind::Notes => &mut self.notes,
        }
    }

    pub(super) fn paint_editable(self, selection: PaintSelection) -> bool {
        match selection {
            PaintSelection::Photo | PaintSelection::Print => self.print.editable(),
            PaintSelection::Item(_) | PaintSelection::Notes => self.notes.editable(),
        }
    }
}

impl CadApp {
    // Undo snapshots contain both layers. Only block a step if it actually
    // changes protected content, so notes remain editable over locked print.
    pub(super) fn can_undo_art_layers(&self) -> bool {
        let Some(old) = self.artwork_undo.last() else {
            return true;
        };
        let old = old.as_ref();
        let now = self.artwork.as_ref();
        if !self.layers.notes.editable()
            && old.map_or(&[][..], |a| &a.items) != now.map_or(&[][..], |a| &a.items)
        {
            return false;
        }
        if self.layers.print.editable() {
            return true;
        }
        if old.and_then(|a| a.board_fill) != now.and_then(|a| a.board_fill) {
            return false;
        }
        match (
            old.and_then(|a| a.photo.as_ref()),
            now.and_then(|a| a.photo.as_ref()),
        ) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                std::sync::Arc::ptr_eq(&a.raw_rgba, &b.raw_rgba)
                    && a.center == b.center
                    && a.width_mm == b.width_mm
                    && a.height_mm == b.height_mm
                    && a.rotation_deg == b.rotation_deg
                    && a.flip_x == b.flip_x
                    && a.flip_y == b.flip_y
            }
            _ => false,
        }
    }

    pub(super) fn tool_allowed(&mut self, tool: Tool) -> bool {
        match tool {
            Tool::Select | Tool::Zoom | Tool::View3D | Tool::Texture => true,
            Tool::Move | Tool::Erase if self.layers.dims.editable() => true,
            Tool::Dimension => self.require_layer(Kind::Dims),
            _ => self.require_layer(Kind::Die),
        }
    }

    pub(super) fn visible_dims(&self) -> DimsMode {
        if self.layers.dims.hidden {
            DimsMode::Hidden
        } else {
            self.dims_mode
        }
    }

    pub(super) fn require_layer(&mut self, kind: Kind) -> bool {
        let state = *self.layers.get_mut(kind);
        if state.editable() {
            return true;
        }
        let action = if state.hidden {
            "Muestra"
        } else {
            "Desbloquea"
        };
        self.status = format!("{action} la capa «{}» para editarla.", kind.label());
        false
    }

    pub(super) fn filter_layer_selection(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        let layers = self.layers;
        if !layers.die.editable() || !layers.dims.editable() {
            if layers.die.editable() {
                for d in &self.doc.dimensions {
                    self.selected.remove(&d.id);
                }
            } else if layers.dims.editable() {
                let allowed: HashSet<_> = self.doc.dimensions.iter().map(|d| d.id).collect();
                self.selected.retain(|id| allowed.contains(id));
            } else {
                self.selected.clear();
            }
        }
    }

    pub(super) fn sync_art_layers(&mut self) {
        if let Some(art) = &mut self.artwork {
            art.show_print = !self.layers.print.hidden;
            art.show_notes = !self.layers.notes.hidden;
            art.recomposite_pixels(&self.planar);
        }
        self.mesh_3d_key = u64::MAX;
    }

    pub(super) fn change_layer(&mut self, kind: Kind, visibility: bool) {
        if matches!(kind, Kind::Die | Kind::Dims) {
            self.commit_text_edit();
            if self.parts.draft_op.is_some() {
                self.commit_draft_part();
            }
            self.draft = None;
            self.last_paste = None;
            self.last_move = None;
            self.selected_live_corners.clear();
            self.live_corner_drag = None;
            self.transform_drag = None;
            self.active_spline_drag = None;
            self.parts.picking_face = false;
            self.parts.hover_kind = None;
            self.parts.selected_face_centroids.clear();
            self.parts.selected_face_centroid = None;
        } else {
            self.paint_selection = None;
            self.paint_transform_drag = None;
            self.artwork_drag = None;
            self.paint_active_stroke_idx = None;
            self.paint_shape_start = None;
            self.texture_marker_last_pt = None;
        }
        let state = self.layers.get_mut(kind);
        let desc = if visibility {
            state.hidden = !state.hidden;
            if state.hidden {
                "oculta"
            } else {
                "visible"
            }
        } else {
            state.locked = !state.locked;
            if state.locked {
                "bloqueada"
            } else {
                "desbloqueada"
            }
        };
        if !state.editable() {
            match kind {
                Kind::Die
                    if !matches!(
                        self.tool,
                        Tool::Texture | Tool::View3D | Tool::Zoom | Tool::Dimension
                    ) =>
                {
                    self.set_tool(Tool::Select)
                }
                Kind::Dims if self.tool == Tool::Dimension => self.set_tool(Tool::Select),
                Kind::Notes => self.paint_tool = PaintTool::Move,
                _ => {}
            }
        }
        if visibility && matches!(kind, Kind::Print | Kind::Notes) {
            self.sync_art_layers();
        }
        self.filter_layer_selection();
        self.status = format!("Capa «{}» {desc}.", kind.label());
    }

    pub(super) fn clear_layer(&mut self, kind: Kind) {
        if !self.require_layer(kind) {
            return;
        }
        match kind {
            Kind::Die | Kind::Dims => {
                self.commit_text_edit();
                if kind == Kind::Dims {
                    self.doc.push_dim_undo(self.dims_mode);
                } else {
                    self.doc.push_undo();
                }
                self.parts.reset_all();
                self.param_source = None;
                self.selected.clear();
                self.draft = None;
                self.last_paste = None;
                self.last_move = None;
                self.transform_drag = None;
                self.live_corner_drag = None;
                self.active_spline_drag = None;
                if kind == Kind::Die {
                    self.doc.carton = None;
                    self.doc.segments.clear();
                    self.doc.guides.clear();
                    self.doc.bezier_paths.clear();
                    self.doc.texts.clear();
                    self.doc.fills.clear();
                    self.dieboard_group_id = None;
                    self.measured_areas.clear();
                    self.reset_pallet_state();
                    self.preferred_base_pt = None;
                    self.reset_3d_fold_state();
                    self.library.active_model_num = None;
                } else {
                    self.doc.dimensions.clear();
                    self.dims_mode = DimsMode::Hidden;
                }
                self.doc.mark_changed();
                self.spatial.ensure_fresh(&self.doc);
                self.planar
                    .ensure_updated_with_auto_base(&self.doc, self.preferred_base_pt, false);
                self.mesh_3d_key = u64::MAX;
            }
            Kind::Print | Kind::Notes => {
                if self.artwork.is_none() {
                    return;
                }
                self.push_artwork_undo();
                if let Some(art) = &mut self.artwork {
                    if kind == Kind::Print {
                        art.photo = None;
                        art.board_fill = None;
                        art.name = "Textura".into();
                        self.ai = ai::Panel::default();
                    } else {
                        art.items.clear();
                    }
                }
                self.paint_selection = None;
                self.paint_transform_drag = None;
                self.paint_active_stroke_idx = None;
                self.paint_shape_start = None;
                self.sync_art_layers();
            }
        }
        self.layer_undo = Some((kind, self.doc.revision));
        self.status = format!("Se ha vaciado la capa «{}».", kind.label());
    }

    pub(super) fn visible_export(&self) -> Document {
        let mut d = Document::new();
        if !self.layers.die.hidden {
            d.segments.clone_from(&self.doc.segments);
            d.bezier_paths.clone_from(&self.doc.bezier_paths);
            d.guides.clone_from(&self.doc.guides);
            d.texts.clone_from(&self.doc.texts);
            d.fills.clone_from(&self.doc.fills);
        }
        if !self.layers.dims.hidden {
            d.dimensions.clone_from(&self.doc.dimensions);
        }
        d
    }

    fn select_layer(&mut self, kind: Kind) {
        self.active_layer = Some(kind);
        self.clear_all_selection();
        self.paint_selection = None;
        self.paint_transform_drag = None;
        self.picking_base = false;
        self.picking_support = false;
        self.fold_pick_mode = FoldPickMode::None;
        self.texture_marker_active = false;
        self.editing_artwork = false;
        self.set_tool(Tool::Select);
        if !self.require_layer(kind) {
            return;
        }
        let count = match kind {
            Kind::Die => {
                self.select_all();
                for dim in &self.doc.dimensions {
                    self.selected.remove(&dim.id);
                }
                self.selected
                    .extend(self.doc.fills.iter().map(|fill| fill.id));
                self.selected.len()
            }
            Kind::Dims => {
                self.select_all_dimensions();
                self.selected.len()
            }
            Kind::Print | Kind::Notes => {
                let Some(art) = &mut self.artwork else {
                    self.status = format!("Capa «{}» vacía.", kind.label());
                    return;
                };
                let (selection, count) = if kind == Kind::Notes {
                    (PaintSelection::Notes, art.items.len())
                } else {
                    let background = art.board_fill.is_some();
                    (
                        if background {
                            PaintSelection::Print
                        } else {
                            PaintSelection::Photo
                        },
                        usize::from(background) + usize::from(art.photo.is_some()),
                    )
                };
                if count > 0 {
                    art.visible = true;
                    self.set_tool(Tool::Texture);
                    self.paint_tool = PaintTool::Move;
                    self.texture_marker_active = true;
                    self.texture_marker_eraser = false;
                    self.paint_shape_start = None;
                    self.paint_active_stroke_idx = None;
                    self.paint_selection = Some(selection);
                }
                count
            }
        };
        self.status = format!("Capa «{}» · Selección de {count} elementos.", kind.label());
    }

    fn extend_sweep(&mut self, row: usize) {
        let Some(sweep) = self.layer_sweep else {
            return;
        };
        // Include intermediate rows even if the pointer skipped them in one frame.
        for &kind in &ROWS[row.min(sweep.last_row)..=row.max(sweep.last_row)] {
            let layer = *self.layers.get_mut(kind);
            let current = if sweep.visibility {
                layer.hidden
            } else {
                layer.locked
            };
            if current != sweep.target {
                self.change_layer(kind, sweep.visibility);
            }
        }
        self.layer_sweep = Some(Sweep {
            last_row: row,
            ..sweep
        });
    }

    pub(super) fn show_layers(&mut self, ui: &mut egui::Ui) {
        let light = self.light_mode;
        let ink = if light {
            Color32::from_rgb(30, 41, 59)
        } else {
            Color32::from_rgb(226, 232, 240)
        };
        let muted = if light {
            Color32::from_rgb(100, 116, 139)
        } else {
            Color32::from_rgb(142, 162, 187)
        };
        let normal = if light {
            Color32::from_rgb(239, 244, 250)
        } else {
            Color32::from_rgb(20, 30, 47)
        };
        let hover = if light {
            Color32::from_rgb(220, 233, 250)
        } else {
            Color32::from_rgb(30, 46, 68)
        };
        ui.label(RichText::new("CAPAS").strong().size(12.0).color(ink));
        ui.add_space(2.);
        let (pressed, down, released, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        if pressed || !(down || released) {
            self.layer_sweep = None;
        }
        let mut rows = [Rect::NOTHING; 4];
        for (row, kind) in ROWS.into_iter().enumerate() {
            let layer = *self.layers.get_mut(kind);
            let (r, _) = ui.allocate_exact_size(
                EguiVec2::new(ui.available_width(), 27.),
                egui::Sense::hover(),
            );
            rows[row] = r;
            let p = ui.painter();
            let y = r.center().y;
            let x = r.left();
            p.rect_filled(
                r,
                4.,
                if ui.rect_contains_pointer(r) {
                    hover
                } else {
                    normal
                },
            );
            if self.active_layer == Some(kind) {
                p.rect_filled(r, 4., kind.color().gamma_multiply(0.16));
                p.rect_stroke(r, 4., (1., kind.color()), egui::StrokeKind::Inside);
            }
            p.rect_filled(
                Rect::from_center_size(Pos2::new(x + 60., y), EguiVec2::new(4., 15.)),
                2.,
                kind.color(),
            );
            p.text(
                Pos2::new(x + 70., y),
                Align2::LEFT_CENTER,
                kind.label(),
                FontId::proportional(12.),
                if layer.hidden { muted } else { ink },
            );
            let id = ui.id().with(("layer", kind.label()));
            if ui
                .interact(
                    Rect::from_min_max(
                        Pos2::new(x + 55., r.top()),
                        Pos2::new(r.right() - 28., r.bottom()),
                    ),
                    id.with("name"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "Seleccionar «{}» · {}",
                    kind.label(),
                    kind.detail()
                ))
                .clicked()
            {
                self.select_layer(kind);
                ui.ctx().request_repaint();
            }
            for (i, cx) in [x + 14., x + 40., r.right() - 15.].into_iter().enumerate() {
                let enabled = i != 2 || layer.editable();
                let button = Rect::from_center_size(Pos2::new(cx, y), EguiVec2::splat(24.));
                let resp = ui.interact(
                    button,
                    id.with(i),
                    if i < 2 {
                        egui::Sense::click_and_drag()
                    } else if enabled {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                let over = enabled && resp.hovered();
                let col = if !enabled {
                    muted.gamma_multiply(0.42)
                } else if over && i == 2 {
                    Color32::LIGHT_RED
                } else if i == 1 && layer.locked {
                    Color32::from_rgb(240, 163, 42)
                } else if over || (i == 0 && !layer.hidden) {
                    ink
                } else {
                    muted
                };
                if over {
                    p.rect_filled(button, 4., col.gamma_multiply(0.12));
                }
                let s = Stroke::new(1.35_f32, col);
                let pt = |dx, dy| Pos2::new(cx + dx, y + dy);
                let line = |a, b| {
                    p.line_segment([a, b], s);
                };
                let tip = match i {
                    0 => {
                        p.add(egui::Shape::closed_line(
                            vec![
                                pt(-8., 0.),
                                pt(-4., -4.),
                                pt(0., -5.),
                                pt(4., -4.),
                                pt(8., 0.),
                                pt(4., 4.),
                                pt(0., 5.),
                                pt(-4., 4.),
                            ],
                            s,
                        ));
                        if layer.hidden {
                            line(pt(-7., 7.), pt(7., -7.));
                            "Mostrar"
                        } else {
                            p.circle_filled(pt(0., 0.), 2.5, col);
                            "Ocultar"
                        }
                    }
                    1 => {
                        p.rect_stroke(
                            Rect::from_min_max(pt(-5., -1.), pt(5., 7.)),
                            1.6,
                            s,
                            egui::StrokeKind::Middle,
                        );
                        let dx = if layer.locked { 0. } else { 5. };
                        p.add(egui::Shape::line(
                            vec![
                                pt(dx - 3.5, -1.),
                                pt(dx - 3.5, -5.),
                                pt(dx - 2., -7.),
                                pt(dx + 2., -7.),
                                pt(dx + 3.5, -5.),
                                pt(dx + 3.5, -2.),
                            ],
                            s,
                        ));
                        if layer.locked {
                            line(pt(0., 2.), pt(0., 4.));
                            "Desbloquear"
                        } else {
                            "Bloquear"
                        }
                    }
                    _ => {
                        line(pt(-6., -5.), pt(6., -5.));
                        line(pt(-2., -7.), pt(2., -7.));
                        p.add(egui::Shape::line(
                            vec![pt(-4.5, -3.), pt(-4., 6.), pt(4., 6.), pt(4.5, -3.)],
                            s,
                        ));
                        for a in [-1.5, 1.5] {
                            line(pt(a, -2.), pt(a, 3.));
                        }
                        if enabled {
                            "Vaciar"
                        } else {
                            "Muestra y desbloquea para vaciar"
                        }
                    }
                };
                if i < 2
                    && self.layer_sweep.is_none()
                    && ((pressed && resp.is_pointer_button_down_on()) || resp.clicked())
                {
                    self.layer_sweep = Some(Sweep {
                        visibility: i == 0,
                        target: if i == 0 { !layer.hidden } else { !layer.locked },
                        last_row: row,
                    });
                    self.extend_sweep(row);
                    ui.ctx().request_repaint();
                }
                if i == 2 && enabled && resp.clicked() {
                    let confirmed = rfd::MessageDialog::new()
                        .set_title(format!("Vaciar «{}»", kind.label()))
                        .set_description(format!(
                            "¿Borrar el contenido de «{}»?\n{}\nLas otras capas se conservarán.",
                            kind.label(),
                            kind.detail()
                        ))
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .set_level(rfd::MessageLevel::Warning)
                        .show();
                    if confirmed == rfd::MessageDialogResult::Yes {
                        self.clear_layer(kind);
                    }
                }
                let hint = if i < 2 {
                    " · Arrastra para aplicar a varias capas"
                } else {
                    ""
                };
                resp.on_hover_text(format!("{tip} «{}»{hint}", kind.label()));
            }
        }
        if let (Some(sweep), Some(pos)) = (self.layer_sweep, pos) {
            let cx = rows[0].left() + if sweep.visibility { 14. } else { 40. };
            if (pos.x - cx).abs() <= 13. {
                let row = rows
                    .iter()
                    .position(|r| pos.y <= r.bottom())
                    .unwrap_or(rows.len() - 1);
                if row != sweep.last_row {
                    self.extend_sweep(row);
                    ui.ctx().request_repaint();
                }
            }
        }
        if !down {
            self.layer_sweep = None;
        }
        ui.add_space(3.);
        ui.separator();
        ui.add_space(3.);
    }
}
