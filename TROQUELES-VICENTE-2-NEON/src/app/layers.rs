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

#[derive(Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    pub die: Layer,
    pub dims: Layer,
    pub print: Layer,
    pub notes: Layer,
    names: std::collections::BTreeMap<usize, String>,
    custom: Vec<Layer>,
    owners: std::collections::BTreeMap<u64, Kind>,
    photo: Option<Kind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Kind {
    Die,
    Dims,
    Print,
    Notes,
    Custom(usize),
}

const ROWS: [Kind; 4] = [Kind::Die, Kind::Dims, Kind::Print, Kind::Notes];

#[derive(Clone, Copy)]
pub(super) struct Sweep {
    visibility: bool,
    target: bool,
    last_row: usize,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Self::Die => 0,
            Self::Dims => 1,
            Self::Print => 2,
            Self::Notes => 3,
            Self::Custom(i) => 4 + i,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Die => "Troquel",
            Self::Dims => "Cotas",
            Self::Print => "Arte Final",
            Self::Notes => "Apuntes",
            Self::Custom(_) => "Capa",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Die => "Vectores, guías, rellenos y textos CAD",
            Self::Dims => "Cotas manuales y automáticas",
            Self::Print => "Impresión, imagen y fondo de la textura",
            Self::Custom(_) => "Contenido personalizado",
            Self::Notes => "Indicaciones, dibujos y textos de Textura",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Die => Color32::from_rgb(28, 144, 255),
            Self::Dims => Color32::from_rgb(30, 194, 122),
            Self::Print => Color32::from_rgb(176, 117, 249),
            Self::Custom(_) => Color32::from_rgb(35, 190, 195),
            Self::Notes => Color32::from_rgb(245, 165, 48),
        }
    }
}

impl Layers {
    pub(super) fn from_cim(layers: Vec<io_cad::cim::ImportedLayer>) -> Self {
        let mut result = Self::default();
        let has_die = layers.iter().any(|l| !l.die.is_empty());
        // Una misma capa CIM puede mezclar cuchillas con textos y sellos.
        // Mantenerlos separados permite exportar únicamente el troquel.
        for auxiliary in [false, true] {
            for layer in &layers {
                let ids = if auxiliary { &layer.references } else { &layer.die };
                if ids.is_empty() {
                    continue;
                }
                let kind = Kind::Custom(result.custom.len());
                result.custom.push(Layer { hidden: auxiliary && has_die, locked: false });
                let name = if auxiliary {
                    format!("Aux · {}", layer.name)
                } else {
                    layer.name.clone()
                };
                result.names.insert(kind.index(), name);
                result.owners.extend(ids.iter().map(|&id| (id, kind)));
            }
        }
        result
    }

    fn rows(&self) -> Vec<Kind> {
        ROWS.into_iter()
            .chain((0..self.custom.len()).map(Kind::Custom))
            .collect()
    }
    fn name(&self, k: Kind) -> &str {
        self.names
            .get(&k.index())
            .map(String::as_str)
            .unwrap_or(k.label())
    }
    fn state(&self, k: Kind) -> Layer {
        match k {
            Kind::Die => self.die,
            Kind::Dims => self.dims,
            Kind::Print => self.print,
            Kind::Notes => self.notes,
            Kind::Custom(i) => self.custom.get(i).copied().unwrap_or_default(),
        }
    }
    pub(super) fn owner(&self, id: u64, base: Kind) -> Kind {
        self.owners.get(&id).copied().unwrap_or(base)
    }
    pub(super) fn editable(&self, id: u64, base: Kind) -> bool {
        self.state(self.owner(id, base)).editable()
    }
    pub(super) fn filtered(&self) -> bool {
        self.owners.values().any(|&k| self.state(k).hidden)
            || (!self.owners.is_empty() && (self.die.hidden || self.dims.hidden))
    }
    fn photo_owner(&self) -> Kind {
        self.photo.unwrap_or(Kind::Print)
    }

    pub(super) fn pick_paint(
        &self,
        art: &ArtworkOverlay,
        pt: Vec2,
        tolerance: f64,
    ) -> Option<PaintSelection> {
        if art.show_notes {
            if let Some(i) = art.hit_test_item_world(pt, tolerance) {
                return Some(PaintSelection::Item(i));
            }
        }
        (self.state(self.photo_owner()).editable()
            && art.photo.as_ref().is_some_and(|p| p.contains_world(pt)))
        .then_some(PaintSelection::Photo)
    }
    fn get_mut(&mut self, kind: Kind) -> &mut Layer {
        match kind {
            Kind::Die => &mut self.die,
            Kind::Dims => &mut self.dims,
            Kind::Print => &mut self.print,
            Kind::Notes => &mut self.notes,
            Kind::Custom(i) => &mut self.custom[i],
        }
    }

    pub(super) fn paint_editable(
        &self,
        selection: PaintSelection,
        art: Option<&ArtworkOverlay>,
    ) -> bool {
        match selection {
            PaintSelection::Photo | PaintSelection::Print => {
                self.state(self.photo_owner()).editable()
            }
            PaintSelection::Item(i) => art.and_then(|a| a.items.get(i)).is_some_and(|item| {
                self.state(item.layer.owner.unwrap_or(Kind::Notes))
                    .editable()
            }),
            PaintSelection::Notes => self.notes.editable(),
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
        self.status = format!(
            "{action} la capa «{}» para editarla.",
            self.layers.name(kind)
        );
        false
    }

    pub(super) fn filter_layer_selection(&mut self) {
        if !self.selected_vertices.is_empty() {
            let layers = &self.layers;
            let doc = &self.doc;
            self.selected_vertices.retain(|v| {
                doc.find_segment_index(v.seg_id).is_some() && layers.editable(v.seg_id, Kind::Die)
            });
        }
        if self.selected.is_empty() {
            return;
        }
        let layers = &self.layers;
        if !layers.die.editable() || !layers.dims.editable() || !layers.owners.is_empty() {
            let dims: HashSet<_> = self.doc.dimensions.iter().map(|d| d.id).collect();
            self.selected.retain(|id| {
                layers.editable(
                    *id,
                    if dims.contains(id) {
                        Kind::Dims
                    } else {
                        Kind::Die
                    },
                )
            });
        }
    }

    fn add_layer(&mut self) {
        let n = self.layers.custom.len();
        let k = Kind::Custom(n);
        self.layers.custom.push(Layer::default());
        let name = format!("Capa {}", n + 1);
        self.layers.names.insert(k.index(), name.clone());
        self.layer_edit = Some((k, name, true));
        self.active_layer = Some(k);
    }

    fn assign_layer(&mut self, k: Kind) {
        if !self.require_layer(k) {
            return;
        }
        self.filter_layer_selection();
        let mut count = 0;
        if let (Some(sel), Some(art)) = (self.paint_selection, self.artwork.as_mut()) {
            if !self.layers.paint_editable(sel, Some(art)) {
                return;
            }
            match sel {
                PaintSelection::Photo | PaintSelection::Print => {
                    self.layers.photo = Some(k);
                    count = 1;
                }
                PaintSelection::Item(i) => {
                    art.items[i].layer.owner = Some(k);
                    count = 1;
                }
                PaintSelection::Notes => {
                    for item in &mut art.items {
                        if item.layer.owner.unwrap_or(Kind::Notes) == Kind::Notes {
                            item.layer.owner = Some(k);
                            count += 1;
                        }
                    }
                }
            }
            self.paint_selection = None;
            self.refresh_art_flags();
        } else {
            for &id in &self.selected {
                self.layers.owners.insert(id, k);
                count += 1;
            }
        }
        if count == 0 {
            self.status = "Selecciona primero los elementos que quieres mover.".into();
            return;
        }
        self.active_layer = Some(k);
        self.status = format!("{count} elementos en «{}».", self.layers.name(k));
    }

    pub(super) fn refresh_art_flags(&mut self) {
        if let Some(art) = &mut self.artwork {
            art.show_print = !self.layers.state(self.layers.photo_owner()).hidden;
            art.show_notes = !self.layers.notes.hidden;
            for item in &mut art.items {
                let state = self.layers.state(item.layer.owner.unwrap_or(Kind::Notes));
                item.layer.hidden = state.hidden;
                item.layer.locked = state.locked;
                art.show_notes |= !state.hidden;
            }
        }
    }

    pub(super) fn sync_art_layers(&mut self) {
        self.refresh_art_flags();
        if let Some(art) = &mut self.artwork {
            art.recomposite_pixels(&self.planar);
        }
        self.mesh_3d_key = u64::MAX;
    }

    // Los auxiliares de un CIM pueden tener miles de vértices. Cuando su
    // capa está oculta tampoco deben atraer el cursor ni las guías inteligentes.
    pub(super) fn sync_hidden_vectors(&mut self) {
        let hidden = self.layers.owners.iter()
            .filter_map(|(&id, &kind)| self.layers.state(kind).hidden.then_some(id))
            .collect();
        self.spatial.set_hidden(hidden);
    }

    pub(super) fn change_layer(&mut self, kind: Kind, visibility: bool) {
        if matches!(kind, Kind::Die | Kind::Dims) || self.layers.owners.values().any(|&k| k == kind)
        {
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
        }
        if matches!(kind, Kind::Print | Kind::Notes | Kind::Custom(_)) || self.artwork.is_some() {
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
        if self.artwork.is_some() {
            if visibility {
                self.sync_art_layers();
            } else {
                self.refresh_art_flags();
            }
        }
        if visibility {
            self.sync_hidden_vectors();
        }
        self.filter_layer_selection();
        self.status = format!("Capa «{}» {desc}.", self.layers.name(kind));
    }

    pub(super) fn clear_layer(&mut self, kind: Kind) {
        if !self.require_layer(kind) {
            return;
        }
        self.commit_text_edit();
        let l = &self.layers;
        let belongs = |id, base| l.owner(id, base) == kind;
        let mut removed = false;
        macro_rules! empty {
            ($field:ident,$base:expr) => {
                if self.doc.$field.iter().any(|x| belongs(x.id, $base)) {
                    if !removed {
                        if kind == Kind::Dims {
                            self.doc.push_dim_undo(self.dims_mode);
                        } else {
                            self.doc.push_undo();
                        }
                        removed = true;
                    }
                    self.doc.$field.retain(|x| !belongs(x.id, $base));
                }
            };
        }
        empty!(segments, Kind::Die);
        empty!(guides, Kind::Die);
        empty!(bezier_paths, Kind::Die);
        empty!(texts, Kind::Die);
        empty!(fills, Kind::Die);
        let removed_geometry = removed;
        empty!(dimensions, Kind::Dims);
        if kind == Kind::Dims {
            if !removed {
                self.doc.push_dim_undo(self.dims_mode);
            }
            self.dims_mode = DimsMode::Hidden;
        }
        if removed || kind == Kind::Dims {
            self.parts.reset_all();
            self.param_source = None;
            self.selected.clear();
            self.draft = None;
            self.last_move = None;
            self.last_paste = None;
            self.transform_drag = None;
            self.live_corner_drag = None;
            self.active_spline_drag = None;
            if removed_geometry {
                self.doc.carton = None;
                self.dieboard_group_id = None;
                self.measured_areas.clear();
                self.reset_pallet_state();
                self.preferred_base_pt = None;
                self.reset_3d_fold_state();
                self.library.active_model_num = None;
            }
            self.doc.mark_changed();
            self.spatial.ensure_fresh(&self.doc);
            self.planar
                .ensure_updated_with_auto_base(&self.doc, self.preferred_base_pt, false);
            self.mesh_3d_key = u64::MAX;
        }
        let print = self.layers.photo_owner() == kind;
        let note = |item: &renderer_2d::PaintItem| item.layer.owner.unwrap_or(Kind::Notes) == kind;
        if self
            .artwork
            .as_ref()
            .is_some_and(|a| print || a.items.iter().any(note))
        {
            self.push_artwork_undo();
            if let Some(art) = &mut self.artwork {
                if print {
                    art.photo = None;
                    art.board_fill = None;
                    art.name = "Textura".into();
                    self.ai = ai::Panel::default();
                }
                art.items.retain(|i| !note(i));
            }
            self.paint_selection = None;
            self.paint_transform_drag = None;
            self.paint_active_stroke_idx = None;
            self.paint_shape_start = None;
            self.sync_art_layers();
        }
        self.layer_undo = Some((
            if removed || kind == Kind::Dims {
                Kind::Die
            } else {
                Kind::Notes
            },
            self.doc.revision,
        ));
        self.status = format!("Se ha vaciado la capa «{}».", self.layers.name(kind));
    }

    pub(super) fn visible_export(&self) -> Document {
        let mut d = Document::new();
        macro_rules! visible {
            ($field:ident,$base:expr) => {
                d.$field = self
                    .doc
                    .$field
                    .iter()
                    .filter(|x| !self.layers.state(self.layers.owner(x.id, $base)).hidden)
                    .cloned()
                    .collect();
            };
        }
        visible!(segments, Kind::Die);
        visible!(guides, Kind::Die);
        visible!(bezier_paths, Kind::Die);
        visible!(texts, Kind::Die);
        visible!(fills, Kind::Die);
        visible!(dimensions, Kind::Dims);
        d.mark_changed();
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
        let layers = &self.layers;
        macro_rules! select {
            ($field:ident,$base:expr) => {
                self.selected.extend(
                    self.doc
                        .$field
                        .iter()
                        .filter(|x| layers.owner(x.id, $base) == kind)
                        .map(|x| x.id),
                );
            };
        }
        select!(segments, Kind::Die);
        select!(guides, Kind::Die);
        select!(bezier_paths, Kind::Die);
        select!(texts, Kind::Die);
        select!(fills, Kind::Die);
        select!(dimensions, Kind::Dims);
        let mut count = self.selected.len();
        if count == 0 {
            if let Some(art) = &mut self.artwork {
                let mut notes = art
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.layer.owner.unwrap_or(Kind::Notes) == kind);
                let selection = if layers.photo_owner() == kind
                    && (art.photo.is_some() || art.board_fill.is_some())
                {
                    count =
                        usize::from(art.photo.is_some()) + usize::from(art.board_fill.is_some());
                    if art.board_fill.is_some() {
                        PaintSelection::Print
                    } else {
                        PaintSelection::Photo
                    }
                } else if let Some((i, _)) = notes.next() {
                    count = 1;
                    if kind == Kind::Notes
                        && art
                            .items
                            .iter()
                            .all(|i| i.layer.owner.unwrap_or(Kind::Notes) == kind)
                    {
                        count = art.items.len();
                        PaintSelection::Notes
                    } else {
                        PaintSelection::Item(i)
                    }
                } else {
                    self.status = format!("Capa «{}» vacía.", layers.name(kind));
                    return;
                };
                art.visible = true;
                self.set_tool(Tool::Texture);
                self.paint_tool = PaintTool::Move;
                self.texture_marker_active = true;
                self.texture_marker_eraser = false;
                self.paint_shape_start = None;
                self.paint_active_stroke_idx = None;
                self.paint_selection = Some(selection);
            }
        }
        self.status = format!(
            "Capa «{}» · Selección de {count} elementos.",
            self.layers.name(kind)
        );
    }

    fn extend_sweep(&mut self, row: usize) {
        let Some(sweep) = self.layer_sweep else {
            return;
        };
        // Include intermediate rows even if the pointer skipped them in one frame.
        for &kind in &self.layers.rows()[row.min(sweep.last_row)..=row.max(sweep.last_row)] {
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
        ui.horizontal(|ui| {
            ui.label(RichText::new("CAPAS").strong().size(12.0).color(ink));
            if ui
                .small_button(RichText::new("+").strong().size(17.))
                .on_hover_text("Crear capa")
                .clicked()
            {
                self.add_layer();
            }
        });
        let panel_id = ui.id();
        egui::ScrollArea::vertical()
            .id_salt("layer-list")
            .max_height(240.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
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
                let mut rows = vec![Rect::NOTHING; 4 + self.layers.custom.len()];
                for (row, kind) in self.layers.rows().into_iter().enumerate() {
                    let layer = *self.layers.get_mut(kind);
                    let (r, _) = ui.allocate_exact_size(
                        EguiVec2::new(ui.available_width(), 27.),
                        egui::Sense::hover(),
                    );
                    rows[row] = r;
                    let p = ui.painter().clone();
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
                    let name = self.layers.name(kind).to_owned();
                    let id = match kind {
                        Kind::Custom(n) => panel_id.with(("custom-layer", n)),
                        _ => panel_id.with(("layer", kind.label())),
                    };
                    let rect = Rect::from_min_max(
                        Pos2::new(x + 66., r.top() + 2.),
                        Pos2::new(r.right() - 54., r.bottom() - 2.),
                    );
                    if let Some((_, value, first)) =
                        self.layer_edit.as_mut().filter(|e| e.0 == kind)
                    {
                        let resp = ui.put(
                            rect,
                            egui::TextEdit::singleline(value)
                                .id(id.with("edit"))
                                .font(FontId::proportional(12.)),
                        );
                        if *first {
                            resp.request_focus();
                            resp.scroll_to_me(None);
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(value.chars().count()),
                                    )));
                                state.store(ui.ctx(), resp.id);
                            }
                            *first = false;
                        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.layer_edit = None;
                        } else if resp.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            if !value.trim().is_empty() {
                                self.layers
                                    .names
                                    .insert(kind.index(), value.trim().to_owned());
                            }
                            self.layer_edit = None;
                        }
                    } else {
                        p.with_clip_rect(rect.intersect(ui.clip_rect())).text(
                            Pos2::new(x + 70., y),
                            Align2::LEFT_CENTER,
                            &name,
                            FontId::proportional(12.),
                            if layer.hidden { muted } else { ink },
                        );
                        let resp = ui
                            .interact(rect, id.with("name"), egui::Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{name} · {}
Doble clic para cambiar el nombre",
                                kind.detail()
                            ));
                        if resp.double_clicked() && self.active_layer == Some(kind) {
                            self.layer_edit = Some((kind, name, true));
                            ui.ctx().request_repaint();
                        } else if resp.clicked() {
                            self.select_layer(kind);
                            ui.ctx().request_repaint();
                        }
                    }
                    for (i, cx) in [x + 14., x + 40., r.right() - 15., r.right() - 40.]
                        .into_iter()
                        .enumerate()
                    {
                        let enabled = i < 2 || layer.editable();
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
                            3 => {
                                line(pt(6., -6.), pt(-6., 6.));
                                line(pt(-6., 6.), pt(-6., -3.));
                                line(pt(-6., 6.), pt(3., 6.));
                                "Mover selección a"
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
                        if i == 3 && enabled && resp.clicked() {
                            self.assign_layer(kind);
                        }
                        if i == 2 && enabled && resp.clicked() {
                            let confirmed = rfd::MessageDialog::new()
                                .set_title(format!("Vaciar «{}»", self.layers.name(kind)))
                                .set_description(format!(
                            "¿Borrar el contenido de «{}»?\n{}\nLas otras capas se conservarán.",
                            self.layers.name(kind),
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
                        resp.on_hover_text(format!("{tip} «{}»{hint}", self.layers.name(kind)));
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
            });
        ui.add_space(3.);
        ui.separator();
        ui.add_space(3.);
    }
}
