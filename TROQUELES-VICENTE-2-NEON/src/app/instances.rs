use super::*;
use crate::fold_3d::Vec3;
use std::hash::{Hash, Hasher};
use std::mem::swap;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedPair {
    pub other: FoldStateSnapshot,
    pub editing_copy: bool,
    pub offset: [f64; 3],
}

pub(super) struct Pair {
    pub saved: SavedPair,
    undo: Vec<FoldStateSnapshot>,
    redo: Vec<FoldStateSnapshot>,
    active_key: Option<u64>,
    other_mesh: Option<(u64, FoldedMesh3D)>,
    pub realign: bool,
    confirm_remove: bool,
}

impl From<SavedPair> for Pair {
    fn from(saved: SavedPair) -> Self {
        Self {
            saved,
            undo: vec![],
            redo: vec![],
            active_key: None,
            other_mesh: None,
            realign: false,
            confirm_remove: false,
        }
    }
}

impl Pair {
    pub fn transform_points(&mut self, f: impl Fn(Vec2) -> Vec2) {
        let s = &mut self.saved.other;
        s.support_face_pt = s.support_face_pt.map(&f);
        for p in s
            .fold_order_pts
            .iter_mut()
            .chain(&mut s.negative_fold_pts)
            .chain(&mut s.manual_fold_pts)
        {
            *p = f(*p);
        }
        for (p, _) in &mut s.numbered_fold_pts {
            *p = f(*p);
        }
        for (p, _) in s
            .base_fold_angles_pts
            .iter_mut()
            .chain(&mut s.fold_max_caps_pts)
        {
            *p = f(*p);
        }
        for tr in &mut s.fold_tracks {
            tr.pt = f(tr.pt);
            tr.hinge_pt = tr.hinge_pt.map(&f);
        }
        for pose in &mut s.placements {
            pose.anchor = f(pose.anchor);
        }
        self.realign = true;
    }

    // Only the active pose participates in editing. The dieline, textures,
    // material, lights and camera remain shared between both positions.
    fn swap_pose(&mut self, app: &mut CadApp) {
        let other = &mut self.saved.other;
        macro_rules! fields { ($($f:ident),*) => { $(swap(&mut app.$f,&mut other.$f);)* } }
        fields!(
            placements,
            support_face_pt,
            fold_order_pts,
            numbered_fold_pts,
            negative_fold_pts,
            manual_fold_enabled,
            manual_fold_pts,
            base_fold_angles_pts,
            fold_tracks,
            fold_max_caps_pts,
            selected_fold_track,
            selected_keyframes,
            animation_cleared,
            fold_progress
        );
    }
}

fn points(mesh: &FoldedMesh3D) -> impl Iterator<Item = Vec3> + '_ {
    mesh.tris.iter().flat_map(|t| [t.a, t.b, t.c])
}

fn translate(mesh: &mut FoldedMesh3D, d: Vec3) {
    for t in &mut mesh.tris {
        t.a = t.a + d;
        t.b = t.b + d;
        t.c = t.c + d;
    }
    for (a, b, _) in &mut mesh.outline_edges {
        *a = *a + d;
        *b = *b + d;
    }
    for h in &mut mesh.hinges_3d {
        h.p1_3d = h.p1_3d + d;
        h.p2_3d = h.p2_3d + d;
        h.pivot_3d = h.pivot_3d + d;
    }
    for p in &mut mesh.support_footprint {
        *p = *p + d;
    }
    mesh.center = mesh.center + d;
    mesh.min_z += d.z;
}

pub(super) fn separate(original: &FoldedMesh3D, copy: &FoldedMesh3D, right: Vec3) -> Vec3 {
    let edge = points(original)
        .map(|p| (p - original.center).dot(right))
        .fold(0., f64::max);
    let left = points(copy)
        .map(|p| (copy.center - p).dot(right))
        .fold(0., f64::max);
    let mut shift = original.center - copy.center + right * ((edge + left) * 1.15 + 5.);
    shift.z = original.min_z - copy.min_z;
    shift
}

pub(super) fn join(
    active: &mut FoldedMesh3D,
    mut passive: FoldedMesh3D,
    editing_copy: bool,
    d: Vec3,
) {
    if editing_copy {
        translate(active, d)
    } else {
        translate(&mut passive, d)
    }
    // The second set of triangles casts shadows but cannot steal face or hinge picks.
    for t in &mut passive.tris {
        t.face_id = usize::MAX;
    }
    active.tris.append(&mut passive.tris);
    active.outline_edges.append(&mut passive.outline_edges);
    update_bounds(active);
}

pub(super) fn update_bounds(active: &mut FoldedMesh3D) {
    let mut min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = min * (-1.);
    for p in points(active) {
        min = Vec3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
        max = Vec3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
    }
    if min.x.is_finite() {
        active.center = (min + max) * 0.5;
        active.radius = ((max - min).len() * 0.5).max(20.);
        active.min_z = min.z;
    }
}

impl CadApp {
    pub(super) fn ensure_mesh_3d(&mut self) {
        self.planar
            .ensure_updated_with_auto_base(&self.doc, self.preferred_base_pt, true);
        let previous = match &self.pair {
            Some(pair) if pair.realign => None,
            Some(pair) => pair.active_key,
            None => Some(self.mesh_3d_key),
        };
        let (key, mesh) = self.single_mesh(previous);
        let Some(mut mesh) = mesh else { return };
        self.mesh_3d_key = key;
        if let Some(mut pair) = self.pair.take() {
            pair.active_key = Some(key);
            pair.swap_pose(self);
            let (other_key, rebuilt) =
                self.single_mesh(pair.other_mesh.as_ref().map(|(key, _)| *key));
            pair.swap_pose(self);
            if let Some(other) = rebuilt {
                pair.other_mesh = Some((other_key, other));
            }
            let other = pair
                .other_mesh
                .as_ref()
                .expect("second pose was built")
                .1
                .clone();
            let copy = pair.saved.editing_copy;
            if pair.realign {
                let (a, b) = if copy {
                    (&other, &mesh)
                } else {
                    (&mesh, &other)
                };
                let d = separate(a, b, self.cam_3d.basis().1);
                pair.saved.offset = [d.x, d.y, d.z];
                pair.realign = false;
                self.cam_3d.auto_fitted = false;
            }
            let [x, y, z] = pair.saved.offset;
            join(&mut mesh, other, copy, Vec3::new(x, y, z));
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (key, other_key, copy, pair.saved.offset.map(f64::to_bits)).hash(&mut hash);
            self.mesh_3d_key = hash.finish();
            self.pair = Some(pair);
        }
        self.cached_mesh_3d = mesh;
    }

    // Manual editing normally starts at frame zero. Preserve the assembled
    // faces here so selecting a lid does not flatten the rest of the carton.
    pub(super) fn preserve_instance_pose(&mut self) {
        if self.pair.is_none() || !self.fold_tracks.is_empty() || self.fold_progress <= 1e-6 {
            return;
        }
        self.base_fold_angles_pts = self
            .current_fold_angles_vec()
            .into_iter()
            .filter_map(|(id, angle)| self.planar.faces.get(id).map(|f| (f.centroid, angle)))
            .collect();
        self.fold_progress = 0.;
        self.fold_order_pts.clear();
        self.numbered_fold_pts.clear();
        self.manual_fold_pts.clear();
    }

    pub(super) fn duplicate_3d(&mut self) {
        self.ensure_mesh_3d();
        if self.cached_mesh_3d.tris.is_empty() {
            self.status = "Cierra el contorno del troquel antes de crear la instancia.".into();
            return;
        }
        self.pair = Some(
            SavedPair {
                other: self.fold_snapshot(),
                editing_copy: false,
                offset: [0.; 3],
            }
            .into(),
        );
        self.pair.as_mut().unwrap().realign = true;
        self.switch_instance();
    }

    pub(super) fn switch_instance(&mut self) {
        let Some(mut pair) = self.pair.take() else {
            return;
        };
        pair.swap_pose(self);
        swap(&mut self.fold_undo_stack, &mut pair.undo);
        swap(&mut self.fold_redo_stack, &mut pair.redo);
        pair.saved.editing_copy = !pair.saved.editing_copy;
        pair.active_key = None;
        self.fold_animating = false;
        self.fold_auto_finish = false;
        self.end_placement();
        self.picking_support = false;
        self.picking_base = false;
        self.fold_pick_mode = FoldPickMode::None;
        self.cam_3d.gizmo_drag = None;
        self.cam_3d.timeline_drag = None;
        self.cam_3d.dragging_fold_number = None;
        self.status = format!(
            "Editando {} · Usa Apoyo, los dobleces o Colocar 3D.",
            if pair.saved.editing_copy {
                "la copia"
            } else {
                "el original"
            }
        );
        self.pair = Some(pair);
        self.ensure_mesh_3d();
    }

    pub(super) fn instance_controls(&mut self, ui: &mut egui::Ui) {
        let Some(pair) = &self.pair else {
            if ui
                .button("+ Instancia")
                .on_hover_text("Duplicar el modelo 3D con apoyo y pliegues independientes")
                .clicked()
            {
                self.duplicate_3d();
            }
            return;
        };
        let copy = pair.saved.editing_copy;
        let original_clicked = ui.selectable_label(!copy, "Original").clicked();
        let copy_clicked = ui.selectable_label(copy, "Copia").clicked();
        if (original_clicked && copy) || (copy_clicked && !copy) {
            self.switch_instance();
        }
        let pair = self.pair.as_mut().unwrap();
        if ui
            .button("Alinear")
            .on_hover_text("Separar ambas posiciones según la vista actual")
            .clicked()
        {
            pair.realign = true;
        }
        if pair.confirm_remove {
            if ui.button("Eliminar copia").clicked() {
                if copy {
                    self.switch_instance();
                }
                self.pair = None;
                self.mesh_3d_key = u64::MAX;
                self.cam_3d.auto_fitted = false;
                self.ensure_mesh_3d();
                return;
            }
            if ui.button("Cancelar").clicked() {
                pair.confirm_remove = false;
            }
        } else if ui.button("×").on_hover_text("Quitar instancia").clicked() {
            pair.confirm_remove = true;
        }
    }
}
