use serde::{Deserialize, Serialize};

/// 2D point / vector in millimeters (f64 precision).
/// World convention: +X right, +Y up (standard CAD right-handed 2D).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }

    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }

    #[inline]
    pub fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }

    #[inline]
    pub fn cross(self, o: Self) -> f64 {
        self.x * o.y - self.y * o.x
    }

    #[inline]
    pub fn len_sq(self) -> f64 {
        self.x * self.x + self.y * self.y
    }

    #[inline]
    pub fn len(self) -> f64 {
        self.len_sq().sqrt()
    }

    #[inline]
    pub fn dist(self, o: Self) -> f64 {
        self.sub(o).len()
    }

    #[inline]
    pub fn normalized(self) -> Option<Self> {
        let l = self.len();
        if l > 1e-9 {
            Some(Self::new(self.x / l, self.y / l))
        } else {
            None
        }
    }

    #[inline]
    pub fn mid(self, o: Self) -> Self {
        Self::new((self.x + o.x) * 0.5, (self.y + o.y) * 0.5)
    }

    #[inline]
    pub fn rotate_around(self, center: Self, angle_rad: f64) -> Self {
        let d = self.sub(center);
        let (s, c) = angle_rad.sin_cos();
        Self::new(center.x + d.x * c - d.y * s, center.y + d.x * s + d.y * c)
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Mul<f64> for Vec2 {
    type Output = Self;
    #[inline]
    fn mul(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StrokeKind {
    Cut,
    Fold,
    /// Geometría editable de referencia, sin cuchilla ni hendido.
    Reference,
}

impl StrokeKind {
    pub fn default_rgb(self) -> [u8; 3] {
        match self {
            StrokeKind::Cut => [0x00, 0x5c, 0xc5],  // #005cc5 Azul corte (más oscuro)
            StrokeKind::Fold => [0xe5, 0x22, 0x22], // #e52222 Rojo hendido
            StrokeKind::Reference => [0x16, 0xa3, 0x78],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: u64,
    pub p1: Vec2,
    pub p2: Vec2,
    pub kind: StrokeKind,
    pub stroke_color: Option<[u8; 3]>,
    pub group_id: Option<u64>,
}

impl Segment {
    #[inline]
    pub fn effective_rgb(&self) -> [u8; 3] {
        self.stroke_color.unwrap_or_else(|| self.kind.default_rgb())
    }

    #[inline]
    pub fn length(&self) -> f64 {
        self.p1.dist(self.p2)
    }

    #[inline]
    pub fn midpoint(&self) -> Vec2 {
        self.p1.mid(self.p2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum GuideOrientation {
    Horizontal(f64), // y = pos
    Vertical(f64),   // x = pos
    Angled { origin: Vec2, angle_deg: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub id: u64,
    pub orientation: GuideOrientation,
}

impl Guide {
    /// Returns a point on the guide and its unit direction vector.
    pub fn line_def(&self) -> (Vec2, Vec2) {
        match self.orientation {
            GuideOrientation::Horizontal(y) => (Vec2::new(0.0, y), Vec2::new(1.0, 0.0)),
            GuideOrientation::Vertical(x) => (Vec2::new(x, 0.0), Vec2::new(0.0, 1.0)),
            GuideOrientation::Angled { origin, angle_deg } => {
                let rad = angle_deg.to_radians();
                (origin, Vec2::new(rad.cos(), rad.sin()))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BezierNode {
    pub anchor: Vec2,
    pub handle_in: Option<Vec2>,
    pub handle_out: Option<Vec2>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BezierPath {
    pub id: u64,
    pub kind: StrokeKind,
    #[serde(default)]
    pub stroke_color: Option<[u8; 3]>,
    pub nodes: Vec<BezierNode>,
    pub closed: bool,
}

pub fn default_dim_color() -> [u8; 3] {
    [0x22, 0xc5, 0x5e] // #22c55e Verde por defecto para cotas
}

pub fn default_one_f32() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DimensionKind {
    Linear,
    Radius,
    Diameter,
    Angle {
        vertex: Vec2,
        start_angle: f64,
        sweep_angle: f64,
        arc_radius: f64,
    },
}

impl Default for DimensionKind {
    fn default() -> Self {
        Self::Linear
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub id: u64,
    pub p1: Vec2,
    pub p2: Vec2,
    pub label: String,
    #[serde(default)]
    pub offset: Vec2,
    #[serde(default)]
    pub text_pos: Option<Vec2>,
    #[serde(default = "default_dim_color")]
    pub color: [u8; 3],
    #[serde(default)]
    pub kind: DimensionKind,
    #[serde(default = "default_one_f32")]
    pub text_scale: f32,
    #[serde(default = "default_one_f32")]
    pub arrow_scale: f32,
    #[serde(default = "default_one_f32")]
    pub ext_scale: f32,
}

impl Default for Vec2 {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Dimension {
    #[inline]
    pub fn line_endpoints(&self) -> (Vec2, Vec2) {
        (self.p1.add(self.offset), self.p2.add(self.offset))
    }

    #[inline]
    pub fn line_midpoint(&self) -> Vec2 {
        match self.kind {
            DimensionKind::Angle {
                vertex,
                start_angle,
                sweep_angle,
                arc_radius,
            } => {
                let mid_a = start_angle + sweep_angle * 0.5;
                Vec2::new(
                    vertex.x + mid_a.cos() * arc_radius,
                    vertex.y + mid_a.sin() * arc_radius,
                )
            }
            _ => {
                let (a, b) = self.line_endpoints();
                a.mid(b)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionFill {
    pub id: u64,
    pub polygon: Vec<Vec2>,
    pub color: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub id: u64,
    pub pos: Vec2,
    pub content: String,
    pub size_mm: f32,
    pub color: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DimsMode {
    Hidden,
    Principales,
    Todas,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) carton: Option<crate::carton::Carton>,
    // Solo se guarda en pasos que también cambian las cotas automáticas.
    #[serde(skip)]
    auto_dims: Option<DimsMode>,
    pub segments: Vec<Segment>,
    pub guides: Vec<Guide>,
    pub bezier_paths: Vec<BezierPath>,
    pub dimensions: Vec<Dimension>,
    pub fills: Vec<RegionFill>,
    #[serde(default)]
    pub texts: Vec<TextItem>,
    pub next_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) carton: Option<crate::carton::Carton>,
    pub segments: Vec<Segment>,
    pub guides: Vec<Guide>,
    pub bezier_paths: Vec<BezierPath>,
    pub dimensions: Vec<Dimension>,
    pub fills: Vec<RegionFill>,
    #[serde(default)]
    pub texts: Vec<TextItem>,
    pub next_id: u64,
    #[serde(skip)]
    pub revision: u64,
    #[serde(skip)]
    undo_stack: Vec<DocumentSnapshot>,
    #[serde(skip)]
    redo_stack: Vec<DocumentSnapshot>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self {
            carton: None,
            segments: Vec::new(),
            guides: Vec::new(),
            bezier_paths: Vec::new(),
            dimensions: Vec::new(),
            fills: Vec::new(),
            texts: Vec::new(),
            next_id: 1,
            revision: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    #[inline]
    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn snapshot(&self) -> DocumentSnapshot {
        DocumentSnapshot {
            carton: self.carton,
            auto_dims: None,
            segments: self.segments.clone(),
            guides: self.guides.clone(),
            bezier_paths: self.bezier_paths.clone(),
            dimensions: self.dimensions.clone(),
            fills: self.fills.clone(),
            texts: self.texts.clone(),
            next_id: self.next_id,
        }
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > 120 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn mark_changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn history_allowed(&self, redo: bool, die: bool, dims: bool) -> bool {
        let stack = if redo { &self.redo_stack } else { &self.undo_stack };
        stack.last().is_none_or(|snap| {
            (dims || (snap.auto_dims.is_none() && self.dimensions == snap.dimensions))
                && (die || (self.segments == snap.segments && self.guides == snap.guides
                    && self.bezier_paths == snap.bezier_paths && self.texts == snap.texts
                    && self.fills == snap.fills))
        })
    }

    pub fn push_dim_undo(&mut self, mode: DimsMode) {
        self.push_undo();
        if let Some(step) = self.undo_stack.last_mut() {
            step.auto_dims = Some(mode);
        }
    }

    pub fn apply_history(&mut self, redo: bool, mode: &mut DimsMode) {
        let stack = if redo { &mut self.redo_stack } else { &mut self.undo_stack };
        if let Some(previous) = stack.last_mut().and_then(|step| step.auto_dims.as_mut()) {
            std::mem::swap(previous, mode);
        }
        if redo { self.redo(); } else { self.undo(); }
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let current = self.swap_snapshot(prev);
            self.redo_stack.push(current);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = self.swap_snapshot(next);
            self.undo_stack.push(current);
            true
        } else {
            false
        }
    }

    // Transfer ownership of the current buffers instead of cloning an entire
    // drawing every time an undo/redo step moves between the two stacks.
    fn swap_snapshot(&mut self, mut snap: DocumentSnapshot) -> DocumentSnapshot {
        use std::mem::swap;
        swap(&mut self.carton, &mut snap.carton);
        swap(&mut self.segments, &mut snap.segments);
        swap(&mut self.guides, &mut snap.guides);
        swap(&mut self.bezier_paths, &mut snap.bezier_paths);
        swap(&mut self.dimensions, &mut snap.dimensions);
        swap(&mut self.fills, &mut snap.fills);
        swap(&mut self.texts, &mut snap.texts);
        swap(&mut self.next_id, &mut snap.next_id);
        self.mark_changed();
        snap
    }

    pub fn add_segment(
        &mut self,
        p1: Vec2,
        p2: Vec2,
        kind: StrokeKind,
        stroke_color: Option<[u8; 3]>,
        group_id: Option<u64>,
    ) -> Option<u64> {
        let length = p1.dist(p2);
        if !length.is_finite() || length < 0.05 {
            return None;
        }
        let id = self.alloc_id();
        self.segments.push(Segment {
            id,
            p1,
            p2,
            kind,
            stroke_color,
            group_id,
        });
        self.mark_changed();
        Some(id)
    }

    pub fn add_guide(&mut self, orientation: GuideOrientation) -> u64 {
        let id = self.alloc_id();
        self.guides.push(Guide { id, orientation });
        self.mark_changed();
        id
    }

    pub fn add_text(&mut self, pos: Vec2, content: String, size_mm: f32, color: [u8; 3]) -> u64 {
        let id = self.alloc_id();
        self.texts.push(TextItem {
            id,
            pos,
            content,
            size_mm: size_mm.clamp(1.0, 500.0),
            color,
        });
        self.mark_changed();
        id
    }

    pub fn find_segment_index(&self, id: u64) -> Option<usize> {
        self.segments.iter().position(|s| s.id == id)
    }

    pub fn total_cut_length_mm(&self) -> f64 {
        self.segments
            .iter()
            .filter(|s| s.kind == StrokeKind::Cut)
            .map(|s| s.length())
            .fold(0.0, |total, length| total + length)
    }

    pub fn total_fold_length_mm(&self) -> f64 {
        self.segments
            .iter()
            .filter(|s| s.kind == StrokeKind::Fold)
            .map(|s| s.length())
            .fold(0.0, |total, length| total + length)
    }
}

/// 2D Camera mapping world millimeters (+X right, +Y up) to screen egui points.
#[derive(Debug, Clone, Copy)]
pub struct Camera2D {
    pub center: Vec2,
    pub zoom: f64, // screen points per mm
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            center: Vec2::new(0.0, 0.0),
            zoom: 2.2,
        }
    }
}

impl Camera2D {
    #[inline]
    pub fn world_to_screen(&self, rect: egui::Rect, w: Vec2) -> egui::Pos2 {
        let cx = rect.center().x as f64;
        let cy = rect.center().y as f64;
        let sx = cx + (w.x - self.center.x) * self.zoom;
        let sy = cy - (w.y - self.center.y) * self.zoom;
        egui::pos2(sx as f32, sy as f32)
    }

    #[inline]
    pub fn screen_to_world(&self, rect: egui::Rect, s: egui::Pos2) -> Vec2 {
        let cx = rect.center().x as f64;
        let cy = rect.center().y as f64;
        let wx = self.center.x + (s.x as f64 - cx) / self.zoom;
        let wy = self.center.y - (s.y as f64 - cy) / self.zoom;
        Vec2::new(wx, wy)
    }

    pub fn zoom_at(&mut self, rect: egui::Rect, screen_pos: egui::Pos2, factor: f64) {
        let before = self.screen_to_world(rect, screen_pos);
        self.zoom = (self.zoom * factor).clamp(0.05, 300.0);
        let after = self.screen_to_world(rect, screen_pos);
        self.center.x += before.x - after.x;
        self.center.y += before.y - after.y;
    }

    pub fn zoom_and_center_at(&mut self, rect: egui::Rect, screen_pos: egui::Pos2, factor: f64) {
        let world = self.screen_to_world(rect, screen_pos);
        self.zoom = (self.zoom * factor).clamp(0.05, 300.0);
        self.center = world;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_and_center_at_centers_pointer_world_point() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let mut cam = Camera2D {
            center: Vec2::new(100.0, 50.0),
            zoom: 2.0,
        };
        let pointer = egui::pos2(600.0, 150.0);
        let expected_world = cam.screen_to_world(rect, pointer);
        cam.zoom_and_center_at(rect, pointer, 2.15);
        assert!((cam.zoom - 4.3).abs() < 1e-9);
        assert!(cam.center.dist(expected_world) < 1e-9);
        let centered_screen = cam.world_to_screen(rect, expected_world);
        assert!((centered_screen.x - rect.center().x).abs() < 1e-3);
        assert!((centered_screen.y - rect.center().y).abs() < 1e-3);
    }
}
