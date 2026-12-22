use egui::{Align2, Color32, CursorIcon, FontId, Mesh, Painter, Pos2, Rect, RichText, Stroke, Ui};

use crate::fold_3d::{BoardMaterial, FoldKeyframe, FoldedMesh3D, Hinge3D, Vec3};
use crate::photo_3d::{PhotoArtworkRef, PhotoRenderParams, PhotoRenderer3D};

/// Live on-canvas 3D controls for die-cut crease groove depth/width and studio lighting.
#[derive(Debug, Clone, Copy)]
pub struct StudioControls3D {
    pub crease_depth: f64,
    pub crease_width_scale: f64,
    pub light_intensity: f32,
    pub light_sharpness: f32,
    pub shadow_softness: f32,
    pub panel_open: bool,
    pub jpg_crop_active: bool,
}

impl Default for StudioControls3D {
    fn default() -> Self {
        Self {
            crease_depth: 0.72,
            crease_width_scale: 1.25,
            light_intensity: 1.0,
            light_sharpness: 0.50,
            shadow_softness: 0.45,
            panel_open: false,
            jpg_crop_active: false,
        }
    }
}

/// GPU context required for live photorealistic 3D rendering inside the viewport.
pub struct PhotoViewportContext<'a> {
    pub renderer: &'a mut PhotoRenderer3D,
    pub mesh_key: u64,
    pub material: BoardMaterial,
    pub thickness_mm: f64,
    pub artwork: Option<PhotoArtworkRef<'a>>,
}

/// Snapshot of an individual fold track for the 3D viewport's active fold strip & keyframe Dope Sheet.
#[derive(Debug, Clone)]
pub struct FoldStepUi {
    pub label: String,
    pub canonical_face_id: Option<usize>,
    pub child_face_id: Option<usize>,
    pub current_angle_deg: f64,
    pub keyframes: Vec<FoldKeyframe>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NumberedFoldsUi<'a> {
    pub active: bool,
    pub total_numbers: usize,
    pub base_face_id: Option<usize>,
    pub assignments: &'a [(usize, usize)],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Viewport3DResult {
    pub hud_bounds: Option<Rect>,
    pub object_delta: Option<(usize, Vec3, f64, bool)>,
    pub picked_face_id: Option<usize>,
    pub picked_hinge_idx: Option<usize>,
    pub hovered_canvas: bool,
    pub select_step: Option<usize>,
    pub set_active_step_signed_angle: Option<f64>,
    pub fold_edit_started: bool,
    pub before_drag_progress: Option<f64>,
    pub set_frames: Option<u32>,
    pub insert_keyframe_now: bool,
    pub insert_zero_keyframe_now: bool,
    pub delete_selected_keyframes: bool,
    pub delete_specific_keyframe: Option<(usize, usize)>,
    pub select_keyframe: Option<(usize, usize, bool)>,
    pub clear_keyframe_selection: bool,
    pub invert_active_step_sign: bool,
    pub delete_active_step: bool,
    pub move_keyframe_time: Option<(usize, usize, f64)>,
    pub shift_track_time: Option<(usize, f64)>,
    pub master_timeline_interacted: bool,
    pub crease_changed: bool,
    pub jpg_crop_finished: Option<([f32; 4], [f32; 2])>,
    pub jpg_crop_cancelled: bool,
    pub assign_numbered_fold: Option<(usize, usize)>,
    pub remove_numbered_fold: Option<usize>,
    pub clear_all_numbered_folds: bool,
}

/// Active interactive drag state for the Blender-style 3D Hinge-Axis Rotation Gizmo.
#[derive(Debug, Clone, Copy)]
pub struct HingeGizmoDrag {
    pub canonical_face_id: usize,
    pub accum_angle_deg: f64,
    pub prev_ray_phi: Option<f64>,
    pub last_mouse: Pos2,
    pub screen_tangent: egui::Vec2,
    pub ring_radius_px: f32,
    pub pushed_undo: bool,
}

/// Active mouse drag operation inside the multi-track keyframe Dope Sheet.
#[derive(Debug, Clone, Copy)]
pub enum TimelineDrag {
    ScrubPlayhead,
    MoveKeyframe {
        step_idx: usize,
        kf_idx: usize,
        grab_x: f32,
        start_t: f64,
        pushed_undo: bool,
    },
    ShiftTrack {
        step_idx: usize,
        last_snapped_t: f64,
        pushed_undo: bool,
    },
}

fn pt_in_screen_tri(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let cross = |u: Pos2, v: Pos2, w: Pos2| (v.x - u.x) * (w.y - u.y) - (v.y - u.y) * (w.x - u.x);
    let c1 = cross(a, b, p);
    let c2 = cross(b, c, p);
    let c3 = cross(c, a, p);
    let has_neg = c1 < 0.0 || c2 < 0.0 || c3 < 0.0;
    let has_pos = c1 > 0.0 || c2 > 0.0 || c3 > 0.0;
    !(has_neg && has_pos)
}

fn dist_pt_to_seg_2d(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

// Use a grab offset so a press on either edge of a diamond does not move it.
// Rounding both neighbours first also handles timelines shortened from 600 to 20 frames.
fn dragged_key_time(keys: &[FoldKeyframe], idx: usize, frames: f64, start: f64,
                    dx: f32, width: f32, moving: bool) -> Option<f64> {
    let current = keys.get(idx)?.t;
    if !moving && dx.abs() < 2.0 { return None; }
    let lower = if idx > 0 { (keys[idx - 1].t * frames).round() + 1.0 } else { 0.0 };
    let upper = keys.get(idx + 1).map_or(frames, |next| (next.t * frames).round() - 1.0);
    if lower > upper { return None; }
    let target = ((start + f64::from(dx / width.max(1.0))) * frames).round().clamp(lower, upper) / frames;
    ((current - target).abs() > 1e-8).then_some(target)
}

fn shift_delta(keys: &[FoldKeyframe], requested: f64, frames: f64) -> f64 {
    match (keys.first(), keys.last()) {
        (Some(a), Some(b)) => {
            let left = -(a.t * frames + 1e-8).floor().max(0.0);
            let right = ((1.0 - b.t) * frames + 1e-8).floor().max(0.0);
            (requested * frames).round().clamp(left, right) / frames
        }
        _ => 0.0,
    }
}

// A slider or DragValue may report a drag before the value actually changes.
// Count only the first changed frame of each continuous edit.
pub(crate) fn edit_started(response: &egui::Response) -> bool {
    let id = response.id.with("fold_edit");
    response.ctx.data_mut(|data| {
        let continuing = data.get_temp::<bool>(id).unwrap_or(false) && !response.drag_started();
        if !response.dragged() { data.remove::<bool>(id); }
        else if response.changed() { data.insert_temp(id, true); }
        response.changed() && (!continuing || !response.dragged())
    })
}

fn snap_gizmo_angle(raw_deg: f64, step_5deg: bool, ctrl: bool, shift: bool) -> f64 {
    let clamped = raw_deg.clamp(-180.0, 180.0);
    if step_5deg || ctrl {
        return ((clamped / 5.0).round() * 5.0).clamp(-180.0, 180.0);
    }
    if !shift {
        const CARDINALS: [f64; 9] = [-180.0, -135.0, -90.0, -45.0, 0.0, 45.0, 90.0, 135.0, 180.0];
        for c in CARDINALS {
            if (clamped - c).abs() <= 1.75 {
                return c;
            }
        }
    }
    (clamped * 10.0).round() / 10.0
}

#[derive(Debug, Clone)]
pub struct Camera3D {
    pub placing: bool,
    pub object_drag: Option<(usize, Vec3)>,
    pub yaw: f64,      // radians around +Z
    pub pitch: f64,    // radians elevation from XY plane
    pub distance: f64, // mm from target
    pub target: Vec3,
    pub auto_fitted: bool,
    pub orthographic: bool,
    pub last_viewport_rect: Option<Rect>,
    pub gizmo_drag: Option<HingeGizmoDrag>,
    pub timeline_drag: Option<TimelineDrag>,
    pub jpg_crop_start: Option<Pos2>,
    pub dragging_fold_number: Option<usize>,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            placing: false,
            object_drag: None,
            yaw: -0.68,
            pitch: 0.56,
            distance: 320.0,
            target: Vec3::ZERO,
            auto_fitted: false,
            orthographic: false,
            last_viewport_rect: None,
            gizmo_drag: None,
            timeline_drag: None,
            jpg_crop_start: None,
            dragging_fold_number: None,
        }
    }
}

impl Camera3D {
    pub fn fit(&mut self, mesh: &FoldedMesh3D) {
        self.target = mesh.center;
        self.distance = (mesh.radius * 3.1).clamp(60.0, 6000.0);
        self.auto_fitted = true;
    }

    pub(crate) fn basis(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // Eye position around target (+Z is up)
        let dir_from_target = Vec3::new(cp * cy, cp * sy, sp);
        let eye = self.target + dir_from_target * self.distance;
        let forward = (self.target - eye).normalized();
        let world_up = Vec3::new(0.0, 0.0, 1.0);
        let right = forward.cross(world_up).normalized();
        let up = right.cross(forward).normalized();
        (eye, right, up, forward)
    }

    pub(crate) fn focal_px(rect: Rect) -> f64 {
        (rect.height().min(rect.width()) as f64) * 1.15
    }

    pub(crate) fn project(&self, p: Vec3, rect: Rect, eye: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> Option<(Pos2, f64)> {
        let rel = p - eye;
        let z = rel.dot(forward);
        let focal = Self::focal_px(rect);
        if self.orthographic {
            let x = rel.dot(right);
            let y = rel.dot(up);
            let scale = focal / self.distance.max(20.0);
            let sx = rect.center().x + (x * scale) as f32;
            let sy = rect.center().y - (y * scale) as f32;
            Some((Pos2::new(sx, sy), z))
        } else {
            if z < 2.0 {
                return None;
            }
            let x = rel.dot(right);
            let y = rel.dot(up);
            let sx = rect.center().x + ((x / z) * focal) as f32;
            let sy = rect.center().y - ((y / z) * focal) as f32;
            Some((Pos2::new(sx, sy), z))
        }
    }

    /// Unprojects a 2D screen point `sp` into a 3D world ray `(origin, unit_dir)`.
    fn screen_ray(&self, sp: Pos2, rect: Rect, eye: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> (Vec3, Vec3) {
        let focal = Self::focal_px(rect).max(1.0);
        let dx = (sp.x - rect.center().x) as f64;
        let dy = (rect.center().y - sp.y) as f64;
        if self.orthographic {
            let scale = focal / self.distance.max(20.0);
            let orig = eye + right * (dx / scale) + up * (dy / scale);
            (orig, forward)
        } else {
            let dir = (forward + right * (dx / focal) + up * (dy / focal)).normalized();
            (eye, dir)
        }
    }

    fn hit_object(&self, pos: Pos2, rect: Rect, mesh_3d: &FoldedMesh3D) -> Option<(usize, Vec3)> {
        let (eye, right, up, forward) = self.basis();
        let (ro, rd) = self.screen_ray(pos, rect, eye, right, up, forward);
        let mut best_t = f64::INFINITY;
        let mut best_fid: Option<usize> = None;
        for tri in &mesh_3d.tris {
            let e1 = tri.b - tri.a;
            let e2 = tri.c - tri.a;
            let h = rd.cross(e2);
            let a = e1.dot(h);
            if a.abs() < 1e-9 {
                continue;
            }
            let f = 1.0 / a;
            let s = ro - tri.a;
            let u = f * s.dot(h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = f * rd.dot(q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = f * e2.dot(q);
            if t > 0.5 && t < best_t {
                best_t = t;
                best_fid = Some(tri.face_id);
            }
        }
        best_fid.filter(|&fid| fid != usize::MAX).map(|fid| (fid, ro + rd * best_t))
    }

    fn world_per_pixel_at_depth(&self, depth_z: f64, rect: Rect) -> f64 {
        let focal = Self::focal_px(rect).max(1.0);
        if self.orthographic {
            self.distance.max(20.0) / focal
        } else {
            depth_z.max(10.0) / focal
        }
    }

    /// Zooms the 3D camera by `factor` (`< 1.0` zooms IN, `> 1.0` zooms OUT) centered directly
    /// on the 3D surface point (or floor/focal plane point) currently under `screen_pos`.
    pub fn zoom_at_screen_pos(&mut self, screen_pos: Pos2, mesh: &FoldedMesh3D, factor: f64) {
        let old_dist = self.distance.max(20.0);
        let new_dist = (old_dist * factor).clamp(25.0, 9000.0);
        let Some(rect) = self.last_viewport_rect else {
            self.distance = new_dist;
            return;
        };
        let anchor_3d = self.anchor_at_screen_pos(screen_pos, rect, mesh);
        // Keep the anchor pinned under the mouse cursor while zooming.
        let k = new_dist / old_dist;
        self.target = anchor_3d + (self.target - anchor_3d) * k;
        self.distance = new_dist;
    }

    pub fn center_at_screen_pos(&mut self, screen_pos: Pos2, mesh: &FoldedMesh3D) {
        let Some(rect) = self.last_viewport_rect.filter(|r| r.contains(screen_pos)) else { return };
        let anchor = self.anchor_at_screen_pos(screen_pos, rect, mesh);
        let (_, right, up, _) = self.basis();
        // Translate only in the image plane, preserving depth and apparent scale.
        let delta = anchor - self.target;
        self.target = self.target + right * delta.dot(right) + up * delta.dot(up);
    }

    fn anchor_at_screen_pos(&self, screen_pos: Pos2, rect: Rect, mesh: &FoldedMesh3D) -> Vec3 {
        let old_dist = self.distance.max(20.0);
        let clamped_sp = Pos2::new(
            screen_pos.x.clamp(rect.min.x, rect.max.x),
            screen_pos.y.clamp(rect.min.y, rect.max.y),
        );
        let (eye, right, up, forward) = self.basis();
        let (ro, rd) = self.screen_ray(clamped_sp, rect, eye, right, up, forward);

        // 1. Exact Möller–Trumbore ray-triangle hit on the 3D cardboard mesh
        let mut best_t = f64::INFINITY;
        for tri in &mesh.tris {
            let e1 = tri.b - tri.a;
            let e2 = tri.c - tri.a;
            let h = rd.cross(e2);
            let a = e1.dot(h);
            if a.abs() < 1e-9 {
                continue;
            }
            let f = 1.0 / a;
            let s = ro - tri.a;
            let u = f * s.dot(h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = f * rd.dot(q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = f * e2.dot(q);
            if t > 1.0 && t < best_t {
                best_t = t;
            }
        }

        // 2. Fallback: floor plane Z = 0 (or target.z) if ray strikes near the workspace, else camera focal plane
        if best_t.is_finite() {
            ro + rd * best_t
        } else {
            let floor_hit = if rd.z.abs() > 0.08 {
                let t_fl = (0.0 - ro.z) / rd.z;
                if t_fl > 1.0 && t_fl < old_dist * 3.5 {
                    Some(ro + rd * t_fl)
                } else {
                    None
                }
            } else {
                None
            };
            floor_hit.unwrap_or_else(|| {
                let denom = rd.dot(forward);
                let t_fp = if denom.abs() > 1e-6 {
                    ((self.target - ro).dot(forward) / denom).max(1.0)
                } else {
                    old_dist
                };
                ro + rd * t_fp
            })
        }
    }
}

/// Geometry helper for a 3D Hinge-Axis Rotation Gizmo centered on `h.pivot_3d` perpendicular to `h.axis_3d`.
struct HingeGizmoGeom {
    hinge: Hinge3D,
    u0: Vec3, // 0° reference radial direction
    u1: Vec3, // +90° radial direction (axis x u0)
    radius_world: f64,
    radius_px: f32,
    pivot_2d: Pos2,
    handle_2d: Option<Pos2>,
    ring_pts_2d: Vec<Option<Pos2>>,
}

const GIZMO_RING_SEGS: usize = 72;

fn build_hinge_gizmo_geom(
    h: Hinge3D,
    cam: &Camera3D,
    rect: Rect,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
) -> Option<HingeGizmoGeom> {
    let (pivot_2d, depth_z) = cam.project(h.pivot_3d, rect, eye, right, up, forward)?;
    let radius_px = (rect.width().min(rect.height()) * 0.155).clamp(48.0, 72.0);
    let wpp = cam.world_per_pixel_at_depth(depth_z, rect);
    let radius_world = (radius_px as f64) * wpp;

    let u0 = h.ref_zero_dir_3d.normalized();
    let u1 = h.axis_3d.cross(u0).normalized();

    let theta_rad = h.current_angle_deg.to_radians();
    let handle_3d = h.pivot_3d + (u0 * theta_rad.cos() + u1 * theta_rad.sin()) * radius_world;
    let handle_2d = cam.project(handle_3d, rect, eye, right, up, forward).map(|(p, _)| p);

    let mut ring_pts_2d = Vec::with_capacity(GIZMO_RING_SEGS + 1);
    for i in 0..=GIZMO_RING_SEGS {
        let phi = (i as f64) * std::f64::consts::TAU / (GIZMO_RING_SEGS as f64);
        let p3 = h.pivot_3d + (u0 * phi.cos() + u1 * phi.sin()) * radius_world;
        ring_pts_2d.push(cam.project(p3, rect, eye, right, up, forward).map(|(p, _)| p));
    }

    Some(HingeGizmoGeom {
        hinge: h,
        u0,
        u1,
        radius_world,
        radius_px,
        pivot_2d,
        handle_2d,
        ring_pts_2d,
    })
}

fn ray_angle_on_hinge_plane(
    sp: Pos2,
    g: &HingeGizmoGeom,
    cam: &Camera3D,
    rect: Rect,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
) -> Option<f64> {
    let (ro, rd) = cam.screen_ray(sp, rect, eye, right, up, forward);
    let denom = rd.dot(g.hinge.axis_3d);
    if denom.abs() < 0.24 {
        return None;
    }
    let t = (g.hinge.pivot_3d - ro).dot(g.hinge.axis_3d) / denom;
    if !cam.orthographic && t <= 0.0 {
        return None;
    }
    let hit = ro + rd * t;
    let v = hit - g.hinge.pivot_3d;
    let x = v.dot(g.u0);
    let y = v.dot(g.u1);
    if x * x + y * y < 1e-9 {
        return None;
    }
    Some(y.atan2(x))
}

fn compute_gizmo_screen_tangent(
    grab_sp: Pos2,
    g: &HingeGizmoGeom,
    cam: &Camera3D,
    rect: Rect,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
) -> egui::Vec2 {
    // Find the angle `phi_grab` around the 3D ring closest to where the user grabbed on screen
    let mut best_phi = g.hinge.current_angle_deg.to_radians();
    let mut best_d = f32::INFINITY;
    for i in 0..GIZMO_RING_SEGS {
        if let Some(p2) = g.ring_pts_2d[i] {
            let d = p2.distance(grab_sp);
            if d < best_d {
                best_d = d;
                best_phi = (i as f64) * std::f64::consts::TAU / (GIZMO_RING_SEGS as f64);
            }
        }
    }
    for candidate_phi in [best_phi, g.hinge.current_angle_deg.to_radians(), best_phi + 0.35, best_phi - 0.35] {
        let p3 = g.hinge.pivot_3d + (g.u0 * candidate_phi.cos() + g.u1 * candidate_phi.sin()) * g.radius_world;
        let tang_3d = (g.u1 * candidate_phi.cos() - g.u0 * candidate_phi.sin()).normalized();
        let step_w = g.radius_world * 0.35;
        if let (Some((pa, _)), Some((pb, _))) = (
            cam.project(p3, rect, eye, right, up, forward),
            cam.project(p3 + tang_3d * step_w, rect, eye, right, up, forward),
        ) {
            let d2 = pb - pa;
            if d2.length() > 2.5 {
                return d2.normalized();
            }
        }
    }
    // Fallback perpendicular to projected 2D hinge axis
    if let (Some((a2, _)), Some((b2, _))) = (
        cam.project(g.hinge.p1_3d, rect, eye, right, up, forward),
        cam.project(g.hinge.p2_3d, rect, eye, right, up, forward),
    ) {
        let ax = b2 - a2;
        if ax.length() > 1.0 {
            let n = ax.normalized();
            return egui::vec2(-n.y, n.x);
        }
    }
    egui::vec2(0.0, -1.0)
}

fn pointer_hits_hinge_gizmo(mp: Pos2, g: &HingeGizmoGeom) -> bool {
    if let Some(h2) = g.handle_2d {
        if mp.distance(h2) <= 14.0 {
            return true;
        }
        if dist_pt_to_seg_2d(mp, g.pivot_2d, h2) <= 7.5 {
            return true;
        }
    }
    for i in 0..GIZMO_RING_SEGS {
        if let (Some(a), Some(b)) = (g.ring_pts_2d[i], g.ring_pts_2d[i + 1]) {
            if dist_pt_to_seg_2d(mp, a, b) <= 10.5 {
                return true;
            }
        }
    }
    false
}

/// Evaluates hover & drag interaction for the Blender-style 3D Hinge-Axis Rotation Gizmo
/// BEFORE camera orbit/pick so dragging the gizmo never orbits the viewport.
/// Returns `(hovered_gizmo, dragging_gizmo)`.
fn interact_hinge_rotation_gizmo(
    ui: &mut Ui,
    rect: Rect,
    cam: &mut Camera3D,
    geom: Option<&HingeGizmoGeom>,
    fold_step_5deg: bool,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    result: &mut Viewport3DResult,
) -> (bool, bool) {
    let (primary_pressed, primary_down, interact_pos, hover_pos, ctrl, shift) = ui.ctx().input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.pointer.hover_pos(),
            i.modifiers.ctrl,
            i.modifiers.shift,
        )
    });

    if !primary_down {
        cam.gizmo_drag = None;
    }

    let Some(g) = geom else {
        cam.gizmo_drag = None;
        return (false, false);
    };

    // Continue active gizmo drag
    if let Some(mut drag) = cam.gizmo_drag {
        if drag.canonical_face_id == g.hinge.canonical_face_id && primary_down {
            if let Some(mp) = interact_pos.or(hover_pos) {
                let mut updated = false;
                if let (Some(prev_phi), Some(now_phi)) = (
                    drag.prev_ray_phi,
                    ray_angle_on_hinge_plane(mp, g, cam, rect, eye, right, up, forward),
                ) {
                    let mut d_phi = now_phi - prev_phi;
                    while d_phi > std::f64::consts::PI {
                        d_phi -= std::f64::consts::TAU;
                    }
                    while d_phi < -std::f64::consts::PI {
                        d_phi += std::f64::consts::TAU;
                    }
                    drag.accum_angle_deg = (drag.accum_angle_deg + d_phi.to_degrees()).clamp(-180.0, 180.0);
                    drag.prev_ray_phi = Some(now_phi);
                    drag.last_mouse = mp;
                    updated = d_phi.abs() > 1e-8;
                } else {
                    let dm = mp - drag.last_mouse;
                    if dm.length_sq() > 0.05 {
                        let proj_px = dm.dot(drag.screen_tangent);
                        let d_rad = (proj_px / drag.ring_radius_px.max(32.0)) as f64;
                        drag.accum_angle_deg = (drag.accum_angle_deg + d_rad.to_degrees()).clamp(-180.0, 180.0);
                        drag.last_mouse = mp;
                        // Keep ray_phi synchronized if camera angle supports it
                        drag.prev_ray_phi = ray_angle_on_hinge_plane(mp, g, cam, rect, eye, right, up, forward);
                        updated = true;
                    }
                }
                let snapped = snap_gizmo_angle(drag.accum_angle_deg, fold_step_5deg, ctrl, shift);
                if updated && (snapped - g.hinge.current_angle_deg).abs() > 1e-6 {
                    if !drag.pushed_undo {
                        drag.pushed_undo = true;
                        result.fold_edit_started = true;
                    }
                    cam.gizmo_drag = Some(drag);
                    result.set_active_step_signed_angle = Some(snapped);
                    ui.ctx().request_repaint();
                } else {
                    cam.gizmo_drag = Some(drag);
                }
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            return (true, true);
        } else {
            cam.gizmo_drag = None;
        }
    }

    let pointer = hover_pos.filter(|p| rect.contains(*p));
    let hovered = pointer.map_or(false, |mp| pointer_hits_hinge_gizmo(mp, g));

    if hovered && primary_pressed {
        if let Some(mp) = interact_pos.or(pointer) {
            let init_phi = ray_angle_on_hinge_plane(mp, g, cam, rect, eye, right, up, forward);
            let screen_tangent = compute_gizmo_screen_tangent(mp, g, cam, rect, eye, right, up, forward);
            cam.gizmo_drag = Some(HingeGizmoDrag {
                canonical_face_id: g.hinge.canonical_face_id,
                accum_angle_deg: g.hinge.current_angle_deg,
                prev_ray_phi: init_phi,
                last_mouse: mp,
                screen_tangent,
                ring_radius_px: g.radius_px,
                pushed_undo: false,
            });
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            return (true, true);
        }
    }

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    (hovered, false)
}

/// Renders the Blender-style 3D Hinge-Axis Rotation Gizmo right on the fold crease axis (`h.p1_3d..h.p2_3d`).
fn draw_hinge_rotation_gizmo(
    painter: &Painter,
    rect: Rect,
    cam: &Camera3D,
    g: &HingeGizmoGeom,
    step_num: usize,
    step_label: &str,
    cur_frame: u32,
    hovered: bool,
    dragging: bool,
    light_canvas: bool,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
) {
    let h = &g.hinge;
    let is_neg = h.current_angle_deg < -0.05;
    let active_accent = if dragging {
        Color32::from_rgb(0xfe, 0xf0, 0x8a) // Bright Blender active yellow-white
    } else if hovered {
        Color32::from_rgb(0xfd, 0xe0, 0x47) // Blender hover gold
    } else if is_neg {
        Color32::from_rgb(0xfb, 0x92, 0x3c) // Warm orange for negative mountain fold
    } else {
        Color32::from_rgb(0x38, 0xbd, 0xf8) // Crisp Blender sky-cyan for positive valley fold
    };
    let axis_col = Color32::from_rgb(0xf5, 0x9e, 0x0b); // Amber-gold fold axis line

    // 1. Extended Fold Axis Line ("El Eje") + physical crease highlight
    let ext = g.radius_world * 0.55;
    let ax_ext_a = h.p1_3d - h.axis_3d * ext;
    let ax_ext_b = h.p2_3d + h.axis_3d * ext;
    if let (Some((ea, _)), Some((eb, _))) = (
        cam.project(ax_ext_a, rect, eye, right, up, forward),
        cam.project(ax_ext_b, rect, eye, right, up, forward),
    ) {
        painter.line_segment(
            [ea, eb],
            Stroke::new(1.3_f32, Color32::from_rgba_unmultiplied(0xfb, 0xbf, 0x24, 125)),
        );
    }
    if let (Some((pa, _)), Some((pb, _))) = (
        cam.project(h.p1_3d, rect, eye, right, up, forward),
        cam.project(h.p2_3d, rect, eye, right, up, forward),
    ) {
        // Soft outer glow + crisp inner core along the physical fold crease
        painter.line_segment(
            [pa, pb],
            Stroke::new(5.5_f32, Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 65)),
        );
        painter.line_segment([pa, pb], Stroke::new(2.6_f32, axis_col));
        painter.circle_filled(pa, 3.2, axis_col);
        painter.circle_filled(pb, 3.2, axis_col);
    }

    // 2. Translucent 3D Swept Pie Wedge from 0° (`u0`) to `current_angle_deg`
    let theta_rad = h.current_angle_deg.to_radians();
    if h.current_angle_deg.abs() > 0.35 {
        let n_fan = 28usize;
        let mut fan_mesh = Mesh::default();
        let wedge_col = if dragging {
            Color32::from_rgba_unmultiplied(0xfa, 0xcc, 0x15, 78)
        } else if is_neg {
            Color32::from_rgba_unmultiplied(0xf9, 0x73, 0x16, 64)
        } else {
            Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 64)
        };
        let c_idx = fan_mesh.vertices.len() as u32;
        fan_mesh.colored_vertex(g.pivot_2d, wedge_col);
        let mut valid_verts = 0u32;
        for k in 0..=n_fan {
            let a = theta_rad * (k as f64) / (n_fan as f64);
            let p3 = h.pivot_3d + (g.u0 * a.cos() + g.u1 * a.sin()) * g.radius_world;
            if let Some((p2, _)) = cam.project(p3, rect, eye, right, up, forward) {
                fan_mesh.colored_vertex(p2, wedge_col);
                valid_verts += 1;
            }
        }
        if valid_verts >= 2 {
            for k in 0..(valid_verts - 1) {
                fan_mesh.add_triangle(c_idx, c_idx + 1 + k, c_idx + 2 + k);
            }
            painter.add(egui::Shape::mesh(fan_mesh));
        }
    }

    // 3. Full 360° 3D Rotation Circle perpendicular to `h.axis_3d` (front arc bright, back arc depth-dimmed)
    let view_to_eye = (eye - h.pivot_3d).normalized();
    let front_w = if dragging {
        3.6_f32
    } else if hovered {
        3.1_f32
    } else {
        2.4_f32
    };
    let back_col = Color32::from_rgba_unmultiplied(
        active_accent.r(),
        active_accent.g(),
        active_accent.b(),
        95,
    );
    for i in 0..GIZMO_RING_SEGS {
        let (Some(p0), Some(p1)) = (g.ring_pts_2d[i], g.ring_pts_2d[i + 1]) else {
            continue;
        };
        let mid_phi = ((i as f64) + 0.5) * std::f64::consts::TAU / (GIZMO_RING_SEGS as f64);
        let radial = g.u0 * mid_phi.cos() + g.u1 * mid_phi.sin();
        let is_front = radial.dot(view_to_eye) >= -0.12;
        if is_front {
            painter.line_segment([p0, p1], Stroke::new(front_w, active_accent));
        } else {
            painter.line_segment([p0, p1], Stroke::new(1.35_f32, back_col));
        }
    }

    // 4. 15° Protractor Tick Marks around the 3D Ring (major ticks at 0°, ±45°, ±90°, ±135°, 180°)
    for deg_step in (0..360).step_by(15) {
        let is_major = deg_step % 45 == 0;
        let phi = (deg_step as f64).to_radians();
        let inner_k = if is_major { 0.84 } else { 0.91 };
        let radial = g.u0 * phi.cos() + g.u1 * phi.sin();
        let p_in = h.pivot_3d + radial * (g.radius_world * inner_k);
        let p_out = h.pivot_3d + radial * g.radius_world;
        if let (Some((a2, _)), Some((b2, _))) = (
            cam.project(p_in, rect, eye, right, up, forward),
            cam.project(p_out, rect, eye, right, up, forward),
        ) {
            let alpha = if is_major { 210 } else { 120 };
            let tc = Color32::from_rgba_unmultiplied(active_accent.r(), active_accent.g(), active_accent.b(), alpha);
            painter.line_segment([a2, b2], Stroke::new(if is_major { 1.7_f32 } else { 1.0_f32 }, tc));
        }
    }

    // 5. 0° Rest Reference Spoke + Active Angle Handle Spoke & Knob + Tangent Arrows
    let zero_3d = h.pivot_3d + g.u0 * g.radius_world;
    if let Some((z2, _)) = cam.project(zero_3d, rect, eye, right, up, forward) {
        painter.line_segment(
            [g.pivot_2d, z2],
            Stroke::new(1.3_f32, Color32::from_rgba_unmultiplied(0xe2, 0xe8, 0xf0, 155)),
        );
        painter.circle_filled(z2, 2.8, Color32::from_rgba_unmultiplied(0xe2, 0xe8, 0xf0, 190));
    }

    // Short panel-plane direction tick along `h.child_dir_3d` showing exact coupled panel plane
    let panel_tick_3d = h.pivot_3d + h.child_dir_3d * (g.radius_world * 0.42);
    if let Some((pt2, _)) = cam.project(panel_tick_3d, rect, eye, right, up, forward) {
        painter.line_segment([g.pivot_2d, pt2], Stroke::new(3.0_f32, axis_col));
    }

    if let Some(h2) = g.handle_2d {
        painter.line_segment([g.pivot_2d, h2], Stroke::new(2.4_f32, active_accent));

        // Subtle curved tangent arrows flanking the handle knob on the 3D circle
        for sign in [-1.0_f64, 1.0_f64] {
            let a1 = theta_rad + sign * 0.14;
            let a2 = theta_rad + sign * 0.30;
            let p_a1 = h.pivot_3d + (g.u0 * a1.cos() + g.u1 * a1.sin()) * (g.radius_world * 1.11);
            let p_a2 = h.pivot_3d + (g.u0 * a2.cos() + g.u1 * a2.sin()) * (g.radius_world * 1.11);
            if let (Some((s1, _)), Some((s2, _))) = (
                cam.project(p_a1, rect, eye, right, up, forward),
                cam.project(p_a2, rect, eye, right, up, forward),
            ) {
                painter.line_segment([s1, s2], Stroke::new(1.8_f32, active_accent));
                let dir = (s2 - s1).normalized();
                if dir.length_sq() > 0.2 {
                    let perp = egui::vec2(-dir.y, dir.x);
                    let wing1 = s2 - dir * 5.0 + perp * 3.2;
                    let wing2 = s2 - dir * 5.0 - perp * 3.2;
                    painter.line_segment([s2, wing1], Stroke::new(1.6_f32, active_accent));
                    painter.line_segment([s2, wing2], Stroke::new(1.6_f32, active_accent));
                }
            }
        }

        let knob_r = if dragging {
            8.5_f32
        } else if hovered {
            7.8_f32
        } else {
            6.6_f32
        };
        painter.circle_filled(h2, knob_r, active_accent);
        painter.circle_stroke(h2, knob_r + 1.2, Stroke::new(1.6_f32, Color32::WHITE));
    }

    // Center pivot hub on the fold axis
    painter.circle_filled(g.pivot_2d, 4.4, axis_col);
    painter.circle_stroke(g.pivot_2d, 5.4, Stroke::new(1.4_f32, Color32::WHITE));

    // 6. Floating Degree & Axis Readout Pill right beside the gizmo
    let sign_ch = if h.current_angle_deg > 0.05 {
        "+"
    } else {
        ""
    };
    let badge_txt = if dragging {
        format!("Eje #{step_num} ({step_label}) · {sign_ch}{:.1}° · F{cur_frame}", h.current_angle_deg)
    } else {
        format!("Eje #{step_num} · {sign_ch}{:.0}°", h.current_angle_deg)
    };
    let anchor = g.handle_2d.unwrap_or(g.pivot_2d);
    let away = {
        let d = anchor - g.pivot_2d;
        if d.length() > 8.0 {
            d.normalized()
        } else {
            egui::vec2(0.0, -1.0)
        }
    };
    let pill_center = Pos2::new(
        (anchor.x + away.x * 28.0).clamp(rect.min.x + 76.0, rect.max.x - 76.0),
        (anchor.y + away.y * 22.0 - 8.0).clamp(rect.min.y + 22.0, rect.max.y - 26.0),
    );
    let galley = painter.layout_no_wrap(badge_txt, FontId::proportional(13.0), Color32::WHITE);
    let pill_rect = Rect::from_center_size(
        pill_center,
        egui::vec2(galley.size().x + 14.0, galley.size().y + 7.0),
    );
    let pill_bg = if light_canvas {
        Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 228)
    } else {
        Color32::from_rgba_unmultiplied(0x09, 0x0d, 0x16, 232)
    };
    painter.rect_filled(pill_rect, 5.0, pill_bg);
    painter.rect_stroke(
        pill_rect,
        5.0,
        Stroke::new(1.2_f32, active_accent),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            pill_rect.center().x - galley.size().x * 0.5,
            pill_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        Color32::WHITE,
    );
}

/// Interactive top-right 3D Axis Gizmo (like Blender) + Orthographic/Perspective & Isometric buttons.
/// Returns `true` when pointer is inside the gizmo controls.
fn draw_3d_axis_gizmo(
    ui: &mut Ui,
    painter: &Painter,
    rect: Rect,
    cam: &mut Camera3D,
    light_canvas: bool,
) -> bool {
    let radius = 32.0_f32;
    let center = Pos2::new(rect.max.x - radius - 14.0, rect.min.y + radius + 14.0);
    let gizmo_circle_rect = Rect::from_center_size(center, egui::vec2(radius * 2.0 + 4.0, radius * 2.0 + 4.0));
    let btn_y = center.y + radius + 8.0;
    let btn_w = 42.0_f32;
    let btn_h = 22.0_f32;
    let proj_rect = Rect::from_min_size(Pos2::new(center.x - btn_w - 2.0, btn_y), egui::vec2(btn_w, btn_h));
    let iso_rect = Rect::from_min_size(Pos2::new(center.x + 2.0, btn_y), egui::vec2(btn_w, btn_h));
    let full_gizmo_rect = gizmo_circle_rect.union(proj_rect).union(iso_rect);

    let hover_pos = ui.ctx().input(|i| i.pointer.hover_pos());
    let pointer_in_gizmo = hover_pos.map_or(false, |p| full_gizmo_rect.contains(p));
    let primary_clicked = ui.ctx().input(|i| i.pointer.primary_clicked());

    let disc_bg = if light_canvas {
        Color32::from_rgba_unmultiplied(0xe2, 0xe8, 0xf0, 215)
    } else {
        Color32::from_rgba_unmultiplied(0x14, 0x1b, 0x26, 215)
    };
    let disc_border = if light_canvas {
        Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 170)
    } else {
        Color32::from_rgba_unmultiplied(0x47, 0x55, 0x69, 150)
    };
    painter.circle_filled(center, radius, disc_bg);
    painter.circle_stroke(center, radius, Stroke::new(1.0_f32, disc_border));

    let (_, right, up, forward) = cam.basis();
    let arm = radius * 0.66;

    struct AxisNode {
        label: &'static str,
        dir: Vec3,
        pos: Pos2,
        depth: f64,
        color: Color32,
        positive: bool,
        target_yaw: f64,
        target_pitch: f64,
    }

    let pi = std::f64::consts::PI;
    let half_pi = std::f64::consts::FRAC_PI_2;
    let specs: [(&str, Vec3, Color32, bool, f64, f64); 6] = [
        ("X", Vec3::new(1.0, 0.0, 0.0), Color32::from_rgb(0xef, 0x44, 0x44), true, 0.0, 0.0),
        ("-X", Vec3::new(-1.0, 0.0, 0.0), Color32::from_rgb(0x99, 0x1b, 0x1b), false, pi, 0.0),
        ("Y", Vec3::new(0.0, 1.0, 0.0), Color32::from_rgb(0x22, 0xc5, 0x5e), true, half_pi, 0.0),
        ("-Y", Vec3::new(0.0, -1.0, 0.0), Color32::from_rgb(0x16, 0x65, 0x34), false, -half_pi, 0.0),
        ("Z", Vec3::new(0.0, 0.0, 1.0), Color32::from_rgb(0x38, 0xbd, 0xf8), true, -half_pi, 1.49),
        ("-Z", Vec3::new(0.0, 0.0, -1.0), Color32::from_rgb(0x03, 0x69, 0xa1), false, -half_pi, -1.44),
    ];

    let mut nodes: Vec<AxisNode> = specs
        .into_iter()
        .map(|(label, dir, color, positive, target_yaw, target_pitch)| {
            let sx = dir.dot(right) as f32;
            let sy = dir.dot(up) as f32;
            let depth = dir.dot(forward);
            let pos = Pos2::new(center.x + sx * arm, center.y - sy * arm);
            AxisNode {
                label,
                dir,
                pos,
                depth,
                color,
                positive,
                target_yaw,
                target_pitch,
            }
        })
        .collect();

    nodes.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));

    let mut hovered_idx: Option<usize> = None;
    if let Some(hp) = hover_pos {
        for (idx, n) in nodes.iter().enumerate().rev() {
            let r = if n.positive { 9.0_f32 } else { 6.5_f32 };
            if hp.distance(n.pos) <= r + 2.0 {
                hovered_idx = Some(idx);
                break;
            }
        }
    }

    for (idx, n) in nodes.iter().enumerate() {
        let is_hov = hovered_idx == Some(idx);
        if n.positive {
            painter.line_segment([center, n.pos], Stroke::new(2.0_f32, n.color));
        }
        let r = if n.positive {
            if is_hov { 7.6_f32 } else { 6.4_f32 }
        } else if is_hov {
            5.6_f32
        } else {
            4.2_f32
        };
        painter.circle_filled(n.pos, r, n.color);
        if is_hov {
            painter.circle_stroke(n.pos, r + 1.0, Stroke::new(1.3_f32, Color32::WHITE));
        }
        if n.positive || is_hov {
            painter.text(
                n.pos,
                Align2::CENTER_CENTER,
                n.label,
                FontId::proportional(if n.positive { 12.0 } else { 9.5 }),
                Color32::WHITE,
            );
        }
        let _ = n.dir;
    }

    painter.circle_filled(center, 2.4, Color32::from_rgb(0x38, 0xbd, 0xf8));

    if primary_clicked {
        if let Some(idx) = hovered_idx {
            let n = &nodes[idx];
            cam.yaw = n.target_yaw;
            cam.pitch = n.target_pitch;
            ui.ctx().request_repaint();
        }
    }

    let proj_hov = hover_pos.map_or(false, |p| proj_rect.contains(p));
    let proj_bg = if cam.orthographic {
        Color32::from_rgb(0x02, 0x84, 0xc7)
    } else if proj_hov {
        Color32::from_rgb(0x33, 0x41, 0x55)
    } else {
        disc_bg
    };
    painter.rect_filled(proj_rect, 4.0, proj_bg);
    painter.rect_stroke(
        proj_rect,
        4.0,
        Stroke::new(
            1.0_f32,
            if cam.orthographic || proj_hov {
                Color32::from_rgb(0x38, 0xbd, 0xf8)
            } else {
                disc_border
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.text(
        proj_rect.center(),
        Align2::CENTER_CENTER,
        if cam.orthographic { "Orto" } else { "Persp" },
        FontId::proportional(11.5),
        if cam.orthographic || !light_canvas {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        },
    );
    if primary_clicked && proj_hov {
        cam.orthographic = !cam.orthographic;
        ui.ctx().request_repaint();
    }

    let iso_hov = hover_pos.map_or(false, |p| iso_rect.contains(p));
    painter.rect_filled(
        iso_rect,
        4.0,
        if iso_hov {
            Color32::from_rgb(0x33, 0x41, 0x55)
        } else {
            disc_bg
        },
    );
    painter.rect_stroke(
        iso_rect,
        4.0,
        Stroke::new(
            1.0_f32,
            if iso_hov {
                Color32::from_rgb(0x81, 0x8c, 0xf8)
            } else {
                disc_border
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.text(
        iso_rect.center(),
        Align2::CENTER_CENTER,
        "Iso",
        FontId::proportional(11.5),
        if !light_canvas || iso_hov {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        },
    );
    if primary_clicked && iso_hov {
        cam.yaw = -0.68;
        cam.pitch = 0.56;
        ui.ctx().request_repaint();
    }

    if pointer_in_gizmo {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    pointer_in_gizmo
}

fn shade_color(base: [u8; 3], normal: Vec3, view_dir: Vec3) -> Color32 {
    let n = if normal.dot(view_dir) < 0.0 {
        normal * -1.0
    } else {
        normal
    };
    let key_dir = Vec3::new(0.55, -0.58, 0.60).normalized();
    let fill_dir = Vec3::new(-0.62, 0.48, 0.42).normalized();

    let key = n.dot(key_dir).max(0.0);
    let fill = n.dot(fill_dir).max(0.0);
    let ambient = 0.30;
    let light = (ambient + 0.68 * key + 0.22 * fill).clamp(0.18, 1.15);

    let r = ((base[0] as f64) * light).clamp(0.0, 255.0) as u8;
    let g = ((base[1] as f64) * light).clamp(0.0, 255.0) as u8;
    let b = ((base[2] as f64) * light).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(r, g, b)
}

fn draw_floor_grid(
    painter: &Painter,
    rect: Rect,
    cam: &Camera3D,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    center_xy: Vec3,
    extent: f64,
    light_canvas: bool,
) {
    let step = if extent > 400.0 {
        50.0
    } else if extent > 180.0 {
        25.0
    } else {
        10.0
    };
    let half = ((extent / step).ceil() as i32).clamp(4, 14);
    let cx = (center_xy.x / step).round() * step;
    let cy = (center_xy.y / step).round() * step;
    let z0 = 0.0;

    let grid_stroke = if light_canvas {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(100, 116, 139, 36))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(160, 180, 205, 16))
    };
    let axis_stroke = if light_canvas {
        Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(2, 132, 199, 72))
    } else {
        Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(56, 189, 248, 42))
    };

    for i in -half..=half {
        let offset = (i as f64) * step;
        let s = if i == 0 { axis_stroke } else { grid_stroke };
        let a = Vec3::new(cx + offset, cy - (half as f64) * step, z0);
        let b = Vec3::new(cx + offset, cy + (half as f64) * step, z0);
        if let (Some((pa, _)), Some((pb, _))) = (
            cam.project(a, rect, eye, right, up, forward),
            cam.project(b, rect, eye, right, up, forward),
        ) {
            painter.line_segment([pa, pb], s);
        }

        let c = Vec3::new(cx - (half as f64) * step, cy + offset, z0);
        let d = Vec3::new(cx + (half as f64) * step, cy + offset, z0);
        if let (Some((pc, _)), Some((pd, _))) = (
            cam.project(c, rect, eye, right, up, forward),
            cam.project(d, rect, eye, right, up, forward),
        ) {
            painter.line_segment([pc, pd], s);
        }
    }
}

fn draw_diamond(painter: &Painter, center: Pos2, radius: f32, fill: Color32, stroke: Stroke) {
    let pts = vec![
        Pos2::new(center.x, center.y - radius),
        Pos2::new(center.x + radius, center.y),
        Pos2::new(center.x, center.y + radius),
        Pos2::new(center.x - radius, center.y),
    ];
    painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
}

fn step_badge_color(step: usize) -> Color32 {
    const PALETTE: [Color32; 8] = [
        Color32::from_rgb(0x7c, 0x3a, 0xed), // 1: Violet
        Color32::from_rgb(0x02, 0x84, 0xc7), // 2: Sky
        Color32::from_rgb(0x05, 0x96, 0x69), // 3: Emerald
        Color32::from_rgb(0xd9, 0x77, 0x06), // 4: Amber
        Color32::from_rgb(0xe1, 0x1d, 0x48), // 5: Rose
        Color32::from_rgb(0x08, 0x91, 0xb2), // 6: Cyan
        Color32::from_rgb(0xea, 0x58, 0x0c), // 7: Orange
        Color32::from_rgb(0xc0, 0x26, 0xd3), // 8: Fuchsia
    ];
    PALETTE[step.saturating_sub(1) % PALETTE.len()]
}

fn face_3d_badge_anchor(mesh_3d: &FoldedMesh3D, fid: usize) -> Option<Vec3> {
    let mut sum_pos = Vec3::ZERO;
    let mut sum_norm = Vec3::ZERO;
    let mut sum_w = 0.0_f64;
    for tri in &mesh_3d.tris {
        if tri.face_id != fid || tri.is_edge || !tri.is_exterior {
            continue;
        }
        let area = (tri.b - tri.a).cross(tri.c - tri.a).len() * 0.5;
        if area > 1e-6 {
            let c = (tri.a + tri.b + tri.c) * (1.0 / 3.0);
            sum_pos = sum_pos + c * area;
            sum_norm = sum_norm + tri.normal * area;
            sum_w += area;
        }
    }
    if sum_w <= 1e-6 {
        for tri in &mesh_3d.tris {
            if tri.face_id != fid || tri.is_edge {
                continue;
            }
            let area = (tri.b - tri.a).cross(tri.c - tri.a).len() * 0.5;
            if area > 1e-6 {
                let c = (tri.a + tri.b + tri.c) * (1.0 / 3.0);
                sum_pos = sum_pos + c * area;
                sum_norm = sum_norm + tri.normal * area;
                sum_w += area;
            }
        }
    }
    if sum_w > 1e-6 {
        let center = sum_pos * (1.0 / sum_w);
        let n = sum_norm.normalized();
        Some(center + n * 1.2)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_3d_viewport(
    ui: &mut Ui,
    cam: &mut Camera3D,
    mesh_3d: &FoldedMesh3D,
    fold_progress: &mut f64,
    fold_animating: &mut bool,
    fold_anim_dir: &mut f64,
    fold_step_5deg: &mut bool,
    total_frames: &mut u32,
    max_anim_progress: f64,
    fold_steps: &[FoldStepUi],
    active_step_idx: Option<usize>,
    selected_keyframes: &[(usize, usize)],
    show_fold_gizmo: bool,
    picking_fold_axis: bool,
    numbered_folds: NumberedFoldsUi<'_>,
    light_canvas: bool,
    wireframe: bool,
    studio: &mut StudioControls3D,
    mut photo_ctx: Option<PhotoViewportContext<'_>>,
    exterior_texture: Option<(egui::TextureId, bool)>,
    corrugated_edge_tex: Option<egui::TextureId>,
    pick_banner: Option<&str>,
    support_label: Option<&str>,
) -> Viewport3DResult {
    let mut result = Viewport3DResult::default();
    if !numbered_folds.active {
        cam.dragging_fold_number = None;
    }
    let primary_release_on_key = matches!(cam.timeline_drag, Some(TimelineDrag::MoveKeyframe { .. }));
    let picking_any = pick_banner.is_some();
    let total_f = (*total_frames).clamp(20, 600) as f64;
    *total_frames = total_f as u32;

    let total_avail = ui.available_size();
    let has_steps = !fold_steps.is_empty();
    // Each group stays on one line on wide screens. In Split the panel
    // can shrink to 260 px, so wrap at control boundaries, never mid-button.
    let narrow = total_avail.x < 390.0;
    let wrap_step = total_avail.x < 740.0;
    let step_bar_height = if !has_steps { 0.0 } else if narrow { 112.0 }
        else if wrap_step { 78.0 } else { 44.0 };
    let master_bar_height = if narrow { 78.0 } else { 44.0 };
    let spare = total_avail.y - step_bar_height - master_bar_height - 90.0 - 30.0;
    let visible_tracks = (fold_steps.len().min(4) as f32).min((spare / 28.0).floor().max(1.0));
    let dope_sheet_height = if has_steps { 30.0 + visible_tracks * 28.0 } else { 0.0 };
    let total_bars_h = step_bar_height + dope_sheet_height + master_bar_height;
    let canvas_height = (total_avail.y - total_bars_h).max(90.0);

    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(total_avail.x, canvas_height), egui::Sense::click_and_drag());
    cam.last_viewport_rect = Some(rect);
    let painter = ui.painter_at(rect);
    let hover_pos_now = ui.ctx().input(|i| i.pointer.hover_pos());
    result.hovered_canvas = response.hovered() || hover_pos_now.map_or(false, |p| rect.contains(p));

    // Guard top-right XYZ orientation gizmo + Persp/Iso buttons
    let gizmo_guard_rect = Rect::from_min_max(
        Pos2::new(rect.max.x - 104.0, rect.min.y + 4.0),
        Pos2::new(rect.max.x - 4.0, rect.min.y + 114.0),
    );
    // Compute top-left on-canvas Studio / Hendido controls rect & guard it from camera orbit/pick
    let show_studio_overlay = rect.width() >= 250.0 && rect.height() >= 220.0;
    let compact_studio = rect.width() < 460.0;
    let studio_w = if compact_studio { 236.0_f32 } else { 324.0_f32 };
    let studio_h = if studio.panel_open { 206.0_f32 } else { 32.0_f32 };
    let studio_panel_rect = Rect::from_min_size(
        Pos2::new(rect.min.x + 12.0, rect.min.y + 48.0),
        egui::vec2(studio_w.min((rect.width() - 148.0).max(160.0)), studio_h),
    );
    let over_studio_panel = show_studio_overlay
        && hover_pos_now.map_or(false, |p| studio_panel_rect.expand(4.0).contains(p));
    // Compute left-side lateral dock for 'Numerar dobleces' (below studio controls)
    let show_numbering_panel = numbered_folds.active
        && numbered_folds.total_numbers > 0
        && rect.width() >= 220.0
        && rect.height() >= 180.0;
    let num_cols: usize = if numbered_folds.total_numbers > 14 && rect.width() >= 420.0 {
        3
    } else {
        2
    };
    let num_rows = (numbered_folds.total_numbers + num_cols - 1) / num_cols;
    let num_panel_w = (num_cols as f32 * 44.0 + 28.0).min((rect.width() * 0.35).max(112.0));
    let num_panel_top = if show_studio_overlay {
        studio_panel_rect.max.y + 10.0
    } else {
        rect.min.y + 48.0
    };
    let max_num_panel_h = (rect.max.y - num_panel_top - 28.0).max(96.0);
    let desired_num_panel_h = 56.0 + (num_rows as f32 * 38.0) + 34.0;
    let num_panel_h = desired_num_panel_h.min(max_num_panel_h);
    let numbering_panel_rect = Rect::from_min_size(
        Pos2::new(rect.min.x + 12.0, num_panel_top),
        egui::vec2(num_panel_w, num_panel_h),
    );
    let over_numbering_panel = show_numbering_panel
        && hover_pos_now.map_or(false, |p| numbering_panel_rect.expand(4.0).contains(p));
    // Only block orbit when a DIFFERENT widget (e.g. a slider) is being dragged, NOT the canvas itself!
    let other_widget_dragging = ui.ctx().dragged_id().is_some_and(|id| id != response.id);
    let over_corner_gizmo = hover_pos_now.map_or(false, |p| gizmo_guard_rect.contains(p))
        || over_studio_panel
        || over_numbering_panel
        || cam.dragging_fold_number.is_some()
        || other_widget_dragging;

    painter.rect_filled(
        rect,
        0.0,
        if light_canvas {
            Color32::from_rgb(0xf8, 0xfa, 0xfc)
        } else {
            Color32::from_rgb(0x05, 0x06, 0x08)
        },
    );

    if !cam.auto_fitted && !mesh_3d.tris.is_empty() {
        cam.fit(mesh_3d);
    }

    // Resolve active step & its 3D Hinge-Axis (`Hinge3D`) BEFORE camera orbit so gizmo drag captures pointer cleanly!
    let sel_step_idx: Option<usize> = if has_steps {
        Some(
            active_step_idx
                .filter(|&i| i < fold_steps.len())
                .unwrap_or(fold_steps.len() - 1),
        )
    } else {
        None
    };

    let active_hinge: Option<Hinge3D> = if show_fold_gizmo && !*fold_animating {
        sel_step_idx.and_then(|idx| {
            let st = &fold_steps[idx];
            st.canonical_face_id
                .and_then(|cfid| {
                    mesh_3d
                        .hinges_3d
                        .iter()
                        .copied()
                        .find(|h| h.canonical_face_id == cfid)
                })
                .or_else(|| {
                    st.child_face_id.and_then(|vfid| {
                        mesh_3d
                            .hinges_3d
                            .iter()
                            .copied()
                            .find(|h| h.child_face_id == vfid)
                    })
                })
        })
    } else {
        None
    };

    let (eye_pre, right_pre, up_pre, forward_pre) = cam.basis();
    let gizmo_geom_pre = active_hinge.and_then(|h| {
        build_hinge_gizmo_geom(h, cam, rect, eye_pre, right_pre, up_pre, forward_pre)
    });
    let (over_fold_gizmo, dragging_fold_gizmo) = if !studio.jpg_crop_active && (!over_corner_gizmo || cam.gizmo_drag.is_some()) {
        interact_hinge_rotation_gizmo(
            ui,
            rect,
            cam,
            gizmo_geom_pre.as_ref(),
            *fold_step_5deg,
            eye_pre,
            right_pre,
            up_pre,
            forward_pre,
            &mut result,
        )
    } else {
        (false, false)
    };
    let block_canvas_nav = studio.jpg_crop_active || over_corner_gizmo || over_fold_gizmo || dragging_fold_gizmo;

    // A drag starting on cardboard moves the entire blank. Empty space still orbits.
    if !cam.placing || !response.dragged_by(egui::PointerButton::Primary) {
        cam.object_drag = None;
    } else if !block_canvas_nav {
        let first = response.drag_started_by(egui::PointerButton::Primary);
        let pos = response.interact_pointer_pos();
        let start = ui.input(|i| i.pointer.press_origin());
        if first {
            cam.object_drag = start.and_then(|p| cam.hit_object(p, rect, mesh_3d));
        }
        if let (Some((fid, hit)), Some(now)) = (cam.object_drag, pos) {
            let prev = if first { start.unwrap_or(now) } else { now - response.drag_delta() };
            let (eye, right, up, forward) = cam.basis();
            let at_height = |p| {
                let (o, d) = cam.screen_ray(p, rect, eye, right, up, forward);
                let t = (hit.z - o.z) / d.z;
                (d.z.abs() > 0.06 && t > 0. && t < cam.distance * 8.).then_some(o + d * t)
            };
            let scale = cam.world_per_pixel_at_depth((hit - eye).dot(forward), rect);
            let d = now - prev;
            let (offset, angle) = if ui.input(|i| i.modifiers.shift) {
                (Vec3::ZERO, d.x as f64 * 0.5)
            } else if let (Some(a), Some(b)) = (at_height(prev), at_height(now)) {
                (Vec3::new(b.x - a.x, b.y - a.y, 0.), 0.)
            } else {
                (right * (d.x as f64 * scale) - up * (d.y as f64 * scale), 0.)
            };
            result.object_delta = Some((fid, offset, angle, first));
            ui.ctx().set_cursor_icon(CursorIcon::Move);
        }
    }
    let block_canvas_nav = block_canvas_nav || cam.object_drag.is_some();

    // Orbit (Left Drag — blocked when grabbing the 3D Hinge Rotation Gizmo or corner XYZ gizmo)
    if !block_canvas_nav && response.dragged_by(egui::PointerButton::Primary) {
        let d = response.drag_delta();
        cam.yaw -= (d.x as f64) * 0.008;
        cam.pitch = (cam.pitch + (d.y as f64) * 0.007).clamp(-1.45, 1.50);
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if !block_canvas_nav && response.hovered() {
        ui.ctx().set_cursor_icon(if picking_any {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Grab
        });
    }

    // Pan (Right or Middle Drag — disabled during JPG crop framing)
    if !studio.jpg_crop_active
        && (response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle))
    {
        let d = response.drag_delta();
        let (_, right, up, _) = cam.basis();
        let scale = cam.distance * 0.0016;
        cam.target = cam.target - right * ((d.x as f64) * scale) + up * ((d.y as f64) * scale);
        ui.ctx().set_cursor_icon(CursorIcon::Move);
    }

    // Zoom (Wheel)
    if response.hovered() {
        let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            let factor = if scroll_y > 0.0 { 0.89 } else { 1.0 / 0.89 };
            cam.distance = (cam.distance * factor).clamp(35.0, 9000.0);
        }
    }

    // Double-click to re-center 3D camera (only outside gizmos)
    if !block_canvas_nav && response.double_clicked() && !mesh_3d.tris.is_empty() {
        cam.fit(mesh_3d);
    }

    let (eye, right, up, forward) = cam.basis();
    // Photorealistic PBR is the default and sole standard 3D view (when GPU renderer is available and not in wireframe)
    let use_photo_gpu = !wireframe && photo_ctx.is_some();

    // 1. Perspective Floor Grid at Z = 0.0 (hidden in photorealistic studio mode!)
    if !use_photo_gpu {
        draw_floor_grid(
            &painter,
            rect,
            cam,
            eye,
            right,
            up,
            forward,
            mesh_3d.center,
            mesh_3d.radius.max(120.0) * 1.6,
            light_canvas,
        );

        // Subtle floor footprint highlight for the face resting on Z = 0.0
        if mesh_3d.support_footprint.len() >= 3 {
            let fp_stroke = Stroke::new(
                1.6_f32,
                if light_canvas {
                    Color32::from_rgba_unmultiplied(79, 70, 229, 130)
                } else {
                    Color32::from_rgba_unmultiplied(129, 140, 248, 125)
                },
            );
            let n = mesh_3d.support_footprint.len();
            for i in 0..n {
                let a = mesh_3d.support_footprint[i];
                let b = mesh_3d.support_footprint[(i + 1) % n];
                if let (Some((pa, _)), Some((pb, _))) = (
                    cam.project(a, rect, eye, right, up, forward),
                    cam.project(b, rect, eye, right, up, forward),
                ) {
                    painter.line_segment([pa, pb], fp_stroke);
                }
            }
        }
    }

    let mut hovered_hinge_preview: Option<usize> = None;
    let mut drag_drop_target_face: Option<usize> = None;

    if mesh_3d.tris.is_empty() {
        if let Some(pctx) = photo_ctx.as_mut().filter(|_| use_photo_gpu) {
            let ppp = ui.ctx().pixels_per_point().max(1.0);
            let w_px = (rect.width() * ppp).round().max(32.0) as u32;
            let h_px = (rect.height() * ppp).round().max(32.0) as u32;
            let params = PhotoRenderParams {
                cam,
                mesh: mesh_3d,
                mesh_key: pctx.mesh_key,
                material: pctx.material,
                thickness_mm: pctx.thickness_mm,
                light_studio: light_canvas,
                light_intensity: studio.light_intensity,
                light_sharpness: studio.light_sharpness,
                shadow_softness: studio.shadow_softness,
                artwork: pctx.artwork.as_ref().map(|a| PhotoArtworkRef {
                    pixels: a.pixels,
                    width: a.width,
                    height: a.height,
                    multiply: a.multiply,
                    opacity: a.opacity,
                    signature: a.signature,
                }),
                hovered_face_id: None,
                active_face_id: None,
                is_export: false,
                crop_uv: None,
                crop_viewport_size: None,
            };
            if let Some(tex_id) = pctx.renderer.render_live(&params, w_px, h_px) {
                painter.image(
                    tex_id,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Dibuja o importa un troquel con caras cerradas\ny líneas rojas (hendido) para verlo plegarse en 3D.",
            FontId::proportional(14.0),
            Color32::from_rgb(0x94, 0xa3, 0xb8),
        );
    } else if use_photo_gpu {
        // Exact 3D Möller-Trumbore ray-triangle picking + hinge picking for interactive editing in Foto-realismo mode
        let pick_hinge_at = |sp: Pos2| -> Option<usize> {
            let mut best: Option<(usize, f32, f64)> = None;
            for (hi, h) in mesh_3d.hinges_3d.iter().enumerate() {
                let (Some((pa, za)), Some((pb, zb))) = (
                    cam.project(h.p1_3d, rect, eye, right, up, forward),
                    cam.project(h.p2_3d, rect, eye, right, up, forward),
                ) else {
                    continue;
                };
                let d_px = dist_pt_to_seg_2d(sp, pa, pb);
                if d_px <= 11.5 {
                    let d = pb - pa;
                    let u = ((sp - pa).dot(d) / d.length_sq().max(1e-8)).clamp(0.0, 1.0) as f64;
                    let z = if d.length_sq() < 1e-8 { za.min(zb) }
                        else if cam.orthographic { za + u * (zb - za) }
                        else { 1.0 / ((1.0 - u) / za + u / zb) };
                    if best.is_none_or(|(_, prev_d, prev_z)| {
                        z < prev_z - 1e-6 || ((z - prev_z).abs() <= 1e-6 && d_px < prev_d)
                    }) {
                        best = Some((hi, d_px, z));
                    }
                }
            }
            best.map(|(hi, _, _)| hi)
        };

        let pick_face_ray = |sp: Pos2| cam.hit_object(sp, rect, mesh_3d).map(|hit| hit.0);

        let can_pick_existing = show_fold_gizmo && has_steps && !*fold_animating;
        let mut hovered_face_id: Option<usize> = None;
        if let Some(drag_num) = cam.dragging_fold_number {
            let ptr_pos = ui.ctx().input(|i| i.pointer.latest_pos());
            if let Some(mp) = ptr_pos.filter(|p| rect.contains(*p) && !over_numbering_panel) {
                drag_drop_target_face = pick_face_ray(mp);
                hovered_face_id = drag_drop_target_face
                    .filter(|&fid| Some(fid) != numbered_folds.base_face_id);
            }
            if !ui.ctx().input(|i| i.pointer.primary_down()) {
                if let Some(fid) = drag_drop_target_face {
                    result.assign_numbered_fold = Some((fid, drag_num));
                }
                cam.dragging_fold_number = None;
            }
        } else if (picking_any || can_pick_existing) && !block_canvas_nav {
            let hover_pos = ui.ctx().input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
            if let Some(mp) = hover_pos {
                if picking_fold_axis {
                    if let Some(hi) = pick_hinge_at(mp) {
                        hovered_hinge_preview = Some(hi);
                        hovered_face_id = Some(mesh_3d.hinges_3d[hi].child_face_id);
                    }
                }
                if hovered_face_id.is_none() {
                    if let Some(fid) = pick_face_ray(mp) {
                        if picking_any {
                            if !numbered_folds.active || Some(fid) != numbered_folds.base_face_id {
                                hovered_face_id = Some(fid);
                            }
                            if picking_fold_axis {
                                hovered_hinge_preview = mesh_3d
                                    .hinges_3d
                                    .iter()
                                    .position(|h| h.child_face_id == fid);
                            }
                        } else if can_pick_existing
                            && fold_steps.iter().any(|st| st.child_face_id == Some(fid))
                        {
                            hovered_face_id = Some(fid);
                            hovered_hinge_preview = mesh_3d
                                .hinges_3d
                                .iter()
                                .position(|h| h.child_face_id == fid);
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                    }
                }
            }

            if numbered_folds.active && response.clicked_by(egui::PointerButton::Secondary) {
                let click_pos = ui
                    .ctx()
                    .input(|i| i.pointer.interact_pos())
                    .or(hover_pos)
                    .filter(|p| rect.contains(*p));
                if let Some(fid) = click_pos.and_then(pick_face_ray) {
                    if numbered_folds.assignments.iter().any(|&(f, _)| f == fid) {
                        result.remove_numbered_fold = Some(fid);
                    }
                }
            }

            if !numbered_folds.active && response.clicked_by(egui::PointerButton::Primary) {
                let click_pos = ui
                    .ctx()
                    .input(|i| i.pointer.interact_pos())
                    .or(hover_pos)
                    .filter(|p| rect.contains(*p));
                if let Some(cp) = click_pos {
                    let mut handled = false;
                    if picking_fold_axis {
                        if let Some(hi) = pick_hinge_at(cp) {
                            result.picked_hinge_idx = Some(hi);
                            result.picked_face_id = Some(mesh_3d.hinges_3d[hi].child_face_id);
                            handled = true;
                        }
                    }
                    if !handled {
                        if let Some(fid) = pick_face_ray(cp) {
                            if picking_any {
                                result.picked_face_id = Some(fid);
                                if picking_fold_axis {
                                    result.picked_hinge_idx = mesh_3d
                                        .hinges_3d
                                        .iter()
                                        .position(|h| h.child_face_id == fid);
                                }
                            } else if can_pick_existing {
                                if let Some(step_i) = fold_steps
                                    .iter()
                                    .position(|st| st.child_face_id == Some(fid))
                                {
                                    result.select_step = Some(step_i);
                                }
                            }
                        }
                    }
                }
            }
        }

        let active_child_fid = active_hinge.map(|h| h.child_face_id);
        if let Some(pctx) = photo_ctx.as_mut() {
            let ppp = ui.ctx().pixels_per_point().max(1.0);
            let w_px = (rect.width() * ppp).round().max(32.0) as u32;
            let h_px = (rect.height() * ppp).round().max(32.0) as u32;
            let params = PhotoRenderParams {
                cam,
                mesh: mesh_3d,
                mesh_key: pctx.mesh_key,
                material: pctx.material,
                thickness_mm: pctx.thickness_mm,
                light_studio: light_canvas,
                light_intensity: studio.light_intensity,
                light_sharpness: studio.light_sharpness,
                shadow_softness: studio.shadow_softness,
                artwork: pctx.artwork.as_ref().map(|a| PhotoArtworkRef {
                    pixels: a.pixels,
                    width: a.width,
                    height: a.height,
                    multiply: a.multiply,
                    opacity: a.opacity,
                    signature: a.signature,
                }),
                hovered_face_id,
                active_face_id: active_child_fid,
                is_export: false,
                crop_uv: None,
                crop_viewport_size: None,
            };
            if let Some(tex_id) = pctx.renderer.render_live(&params, w_px, h_px) {
                painter.image(
                    tex_id,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    } else {
        // 2. Project & Depth-sort triangles back-to-front (Painter's algorithm on GPU Mesh)
        struct ProjectedTri {
            depth: f64,
            pa: Pos2,
            pb: Pos2,
            pc: Pos2,
            uv_a: Pos2,
            uv_b: Pos2,
            uv_c: Pos2,
            col: Color32,
            tex_tint: Color32,
            is_exterior: bool,
            is_edge: bool,
            face_id: usize,
        }

        let mut draw_list: Vec<ProjectedTri> = Vec::with_capacity(mesh_3d.tris.len());
        for tri in &mesh_3d.tris {
            let center_tri = (tri.a + tri.b + tri.c) * (1.0 / 3.0);
            let view_dir = (eye - center_tri).normalized();
            if tri.normal.dot(view_dir) <= -0.02 {
                continue;
            }
            let (Some((pa, za)), Some((pb, zb)), Some((pc, zc))) = (
                cam.project(tri.a, rect, eye, right, up, forward),
                cam.project(tri.b, rect, eye, right, up, forward),
                cam.project(tri.c, rect, eye, right, up, forward),
            ) else {
                continue;
            };
            let avg_depth = (za + zb + zc) / 3.0;
            let depth = if tri.is_edge {
                let min_z = za.min(zb).min(zc);
                avg_depth * 0.55 + min_z * 0.45
            } else {
                avg_depth
            };
            let col = shade_color(tri.color, tri.normal, view_dir);
            let tex_tint = if tri.is_edge {
                let raw = shade_color([255, 255, 255], tri.normal, view_dir);
                Color32::from_rgb(raw.r().max(135), raw.g().max(130), raw.b().max(122))
            } else {
                shade_color([255, 255, 255], tri.normal, view_dir)
            };
            draw_list.push(ProjectedTri {
                depth,
                pa,
                pb,
                pc,
                uv_a: Pos2::new(tri.uv_a[0], tri.uv_a[1]),
                uv_b: Pos2::new(tri.uv_b[0], tri.uv_b[1]),
                uv_c: Pos2::new(tri.uv_c[0], tri.uv_c[1]),
                col,
                tex_tint,
                is_exterior: tri.is_exterior,
                is_edge: tri.is_edge,
                face_id: tri.face_id,
            });
        }

        draw_list.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));

        // Helper: find nearest 3D fold hinge within 11.5 px on screen (front-most wins)
        let pick_hinge_at = |sp: Pos2| -> Option<usize> {
            let mut best: Option<(usize, f32, f64)> = None;
            for (hi, h) in mesh_3d.hinges_3d.iter().enumerate() {
                let (Some((pa, za)), Some((pb, zb))) = (
                    cam.project(h.p1_3d, rect, eye, right, up, forward),
                    cam.project(h.p2_3d, rect, eye, right, up, forward),
                ) else {
                    continue;
                };
                let d_px = dist_pt_to_seg_2d(sp, pa, pb);
                if d_px <= 11.5 {
                    // Compare depth at the closest point on screen. Under perspective
                    // reciprocal depth, rather than world depth, interpolates linearly.
                    let d = pb - pa;
                    let u = ((sp - pa).dot(d) / d.length_sq().max(1e-8)).clamp(0.0, 1.0) as f64;
                    let z = if d.length_sq() < 1e-8 { za.min(zb) }
                        else if cam.orthographic { za + u * (zb - za) }
                        else { 1.0 / ((1.0 - u) / za + u / zb) };
                    if best.is_none_or(|(_, prev_d, prev_z)| {
                        z < prev_z - 1e-6 || ((z - prev_z).abs() <= 1e-6 && d_px < prev_d)
                    }) {
                        best = Some((hi, d_px, z));
                    }
                }
            }
            best.map(|(hi, _, _)| hi)
        };

        // 3D Hinge + Face hover/click picking:
        // - Active whenever any pick mode is enabled (`picking_any`)
        // - ALSO allows clicking an already-created fold in 3D when `show_fold_gizmo && has_steps` to switch gizmo!
        let can_pick_existing = show_fold_gizmo && has_steps && !*fold_animating;
        let mut hovered_face_id: Option<usize> = None;
        if let Some(drag_num) = cam.dragging_fold_number {
            let ptr_pos = ui.ctx().input(|i| i.pointer.latest_pos());
            if let Some(mp) = ptr_pos.filter(|p| rect.contains(*p) && !over_numbering_panel) {
                for t in draw_list.iter().rev() {
                    if pt_in_screen_tri(mp, t.pa, t.pb, t.pc) {
                        if t.face_id == usize::MAX { break; }
                        drag_drop_target_face = Some(t.face_id);
                        if Some(t.face_id) != numbered_folds.base_face_id {
                            hovered_face_id = Some(t.face_id);
                        }
                        break;
                    }
                }
            }
            if !ui.ctx().input(|i| i.pointer.primary_down()) {
                if let Some(fid) = drag_drop_target_face {
                    result.assign_numbered_fold = Some((fid, drag_num));
                }
                cam.dragging_fold_number = None;
            }
        } else if (picking_any || can_pick_existing) && !block_canvas_nav {
            let hover_pos = ui.ctx().input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
            if let Some(mp) = hover_pos {
                if picking_fold_axis {
                    if let Some(hi) = pick_hinge_at(mp) {
                        hovered_hinge_preview = Some(hi);
                        hovered_face_id = Some(mesh_3d.hinges_3d[hi].child_face_id);
                    }
                }
                if hovered_face_id.is_none() {
                    for t in draw_list.iter().rev() {
                        if pt_in_screen_tri(mp, t.pa, t.pb, t.pc) {
                            if t.face_id == usize::MAX { break; }
                            if picking_any {
                                if !numbered_folds.active || Some(t.face_id) != numbered_folds.base_face_id {
                                    hovered_face_id = Some(t.face_id);
                                }
                                if picking_fold_axis {
                                    hovered_hinge_preview = mesh_3d
                                        .hinges_3d
                                        .iter()
                                        .position(|h| h.child_face_id == t.face_id);
                                }
                            } else if can_pick_existing {
                                // Only highlight if this face already belongs to one of `fold_steps`
                                if fold_steps.iter().any(|st| st.child_face_id == Some(t.face_id)) {
                                    hovered_face_id = Some(t.face_id);
                                    hovered_hinge_preview = mesh_3d
                                        .hinges_3d
                                        .iter()
                                        .position(|h| h.child_face_id == t.face_id);
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                            }
                            break;
                        }
                    }
                }
            }

            if numbered_folds.active && response.clicked_by(egui::PointerButton::Secondary) {
                let click_pos = ui
                    .ctx()
                    .input(|i| i.pointer.interact_pos())
                    .or(hover_pos)
                    .filter(|p| rect.contains(*p));
                if let Some(cp) = click_pos {
                    for t in draw_list.iter().rev() {
                        if pt_in_screen_tri(cp, t.pa, t.pb, t.pc) {
                            if t.face_id == usize::MAX { break; }
                            if numbered_folds.assignments.iter().any(|&(f, _)| f == t.face_id) {
                                result.remove_numbered_fold = Some(t.face_id);
                            }
                            break;
                        }
                    }
                }
            }

            if !numbered_folds.active && response.clicked_by(egui::PointerButton::Primary) {
                let click_pos = ui
                    .ctx()
                    .input(|i| i.pointer.interact_pos())
                    .or(hover_pos)
                    .filter(|p| rect.contains(*p));
                if let Some(cp) = click_pos {
                    let mut handled = false;
                    if picking_fold_axis {
                        if let Some(hi) = pick_hinge_at(cp) {
                            result.picked_hinge_idx = Some(hi);
                            result.picked_face_id = Some(mesh_3d.hinges_3d[hi].child_face_id);
                            handled = true;
                        }
                    }
                    if !handled {
                        for t in draw_list.iter().rev() {
                            if pt_in_screen_tri(cp, t.pa, t.pb, t.pc) {
                                if t.face_id == usize::MAX { break; }
                                if picking_any {
                                    result.picked_face_id = Some(t.face_id);
                                    if picking_fold_axis {
                                        result.picked_hinge_idx = mesh_3d
                                            .hinges_3d
                                            .iter()
                                            .position(|h| h.child_face_id == t.face_id);
                                    }
                                } else if can_pick_existing {
                                    if let Some(step_i) = fold_steps
                                        .iter()
                                        .position(|st| st.child_face_id == Some(t.face_id))
                                    {
                                        result.select_step = Some(step_i);
                                    }
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }

        let active_child_fid = active_hinge.map(|h| h.child_face_id);

        if wireframe {
            let wire_outer = Stroke::new(
                1.25_f32,
                if light_canvas {
                    Color32::from_rgb(0x02, 0x84, 0xc7)
                } else {
                    Color32::from_rgb(0x38, 0xbd, 0xf8)
                },
            );
            let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
            let wire_fold = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(fr, fg, fb, 220));
            for &(a, b, is_fold) in &mesh_3d.outline_edges {
                if let (Some((pa, _)), Some((pb, _))) = (
                    cam.project(a, rect, eye, right, up, forward),
                    cam.project(b, rect, eye, right, up, forward),
                ) {
                    painter.line_segment([pa, pb], if is_fold { wire_fold } else { wire_outer });
                }
            }
            if let Some(hfid) = hovered_face_id.or(active_child_fid) {
                let mut hmesh = Mesh::default();
                let hcol = if hovered_face_id == Some(hfid) {
                    Color32::from_rgba_unmultiplied(99, 102, 241, 72)
                } else {
                    Color32::from_rgba_unmultiplied(56, 189, 248, 38)
                };
                for t in &draw_list {
                    if t.face_id == hfid {
                        let base_idx = hmesh.vertices.len() as u32;
                        hmesh.colored_vertex(t.pa, hcol);
                        hmesh.colored_vertex(t.pb, hcol);
                        hmesh.colored_vertex(t.pc, hcol);
                        hmesh.add_triangle(base_idx, base_idx + 1, base_idx + 2);
                    }
                }
                if !hmesh.indices.is_empty() {
                    painter.add(egui::Shape::mesh(hmesh));
                }
            }
        } else {
            let mut cur_tex = egui::TextureId::default();
            let mut gpu_mesh = Mesh::with_texture(cur_tex);
            let flush = |painter: &Painter, mesh: &mut Mesh, next_tex: egui::TextureId| {
                if !mesh.indices.is_empty() {
                    let finished = std::mem::replace(mesh, Mesh::with_texture(next_tex));
                    painter.add(egui::Shape::mesh(finished));
                } else {
                    mesh.texture_id = next_tex;
                }
            };

            for t in &draw_list {
                let apply_hover = |c: Color32| -> Color32 {
                    if hovered_face_id == Some(t.face_id) {
                        Color32::from_rgb(
                            ((c.r() as u16 + 110) / 2).min(255) as u8,
                            ((c.g() as u16 + 125) / 2).min(255) as u8,
                            ((c.b() as u16 + 255) / 2).min(255) as u8,
                        )
                    } else if active_child_fid == Some(t.face_id) {
                        Color32::from_rgb(
                            ((c.r() as u16 * 5 + 56) / 6).min(255) as u8,
                            ((c.g() as u16 * 5 + 189) / 6).min(255) as u8,
                            ((c.b() as u16 * 5 + 248) / 6).min(255) as u8,
                        )
                    } else {
                        c
                    }
                };

                if t.is_edge {
                    if let Some(edge_tex) = corrugated_edge_tex {
                        if edge_tex != cur_tex {
                            flush(&painter, &mut gpu_mesh, edge_tex);
                            cur_tex = edge_tex;
                        }
                        let edge_col = apply_hover(t.tex_tint);
                        let eidx = gpu_mesh.vertices.len() as u32;
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pa, uv: t.uv_a, color: edge_col });
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pb, uv: t.uv_b, color: edge_col });
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pc, uv: t.uv_c, color: edge_col });
                        gpu_mesh.add_triangle(eidx, eidx + 1, eidx + 2);
                        continue;
                    }
                }

                let base_tex = egui::TextureId::default();
                if base_tex != cur_tex {
                    flush(&painter, &mut gpu_mesh, base_tex);
                    cur_tex = base_tex;
                }
                let solid_col = apply_hover(t.col);
                let base_idx = gpu_mesh.vertices.len() as u32;
                gpu_mesh.colored_vertex(t.pa, solid_col);
                gpu_mesh.colored_vertex(t.pb, solid_col);
                gpu_mesh.colored_vertex(t.pc, solid_col);
                gpu_mesh.add_triangle(base_idx, base_idx + 1, base_idx + 2);

                if t.is_exterior {
                    if let Some((tex_id, multiply)) = exterior_texture {
                        if tex_id != cur_tex {
                            flush(&painter, &mut gpu_mesh, tex_id);
                            cur_tex = tex_id;
                        }
                        let tex_col = apply_hover(if multiply { t.col } else { t.tex_tint });
                        let tidx = gpu_mesh.vertices.len() as u32;
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pa, uv: t.uv_a, color: tex_col });
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pb, uv: t.uv_b, color: tex_col });
                        gpu_mesh.vertices.push(egui::epaint::Vertex { pos: t.pc, uv: t.uv_c, color: tex_col });
                        gpu_mesh.add_triangle(tidx, tidx + 1, tidx + 2);
                    }
                }
            }
            if !gpu_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(gpu_mesh));
            }

            let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
            let crease_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(fr, fg, fb, 95));
            for &(a, b, is_fold) in &mesh_3d.outline_edges {
                if !is_fold {
                    continue;
                }
                if let (Some((pa, _)), Some((pb, _))) = (
                    cam.project(a, rect, eye, right, up, forward),
                    cam.project(b, rect, eye, right, up, forward),
                ) {
                    painter.line_segment([pa, pb], crease_stroke);
                }
            }
        }
    }

    // 3a. Preview glow on the hovered fold crease axis ("el eje") BEFORE clicking in Orden de doblado
    if let Some(hi) = hovered_hinge_preview {
        if let Some(hh) = mesh_3d.hinges_3d.get(hi) {
            let is_already_active = active_hinge.map_or(false, |ah| ah.canonical_face_id == hh.canonical_face_id);
            if !is_already_active {
                if let (Some((pa, _)), Some((pb, _))) = (
                    cam.project(hh.p1_3d, rect, eye, right, up, forward),
                    cam.project(hh.p2_3d, rect, eye, right, up, forward),
                ) {
                    painter.line_segment(
                        [pa, pb],
                        Stroke::new(6.0_f32, Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 70)),
                    );
                    painter.line_segment([pa, pb], Stroke::new(2.6_f32, Color32::from_rgb(0x38, 0xbd, 0xf8)));
                    let pm = Pos2::new((pa.x + pb.x) * 0.5, (pa.y + pb.y) * 0.5);
                    painter.circle_filled(pm, 4.0, Color32::from_rgb(0xfb, 0xbf, 0x24));
                }
            }
        }
    }

    // 3b. Active Blender-style 3D Hinge-Axis Rotation Gizmo ("sobre el eje, no sobre el área")
    let cur_t_norm = (*fold_progress * 0.5).clamp(0.0, 1.0);
    let cur_frame_u32 = (cur_t_norm * total_f).round() as u32;
    if let (Some(h), Some(step_i)) = (active_hinge, sel_step_idx) {
        if let Some(g_now) = build_hinge_gizmo_geom(h, cam, rect, eye, right, up, forward) {
            draw_hinge_rotation_gizmo(
                &painter,
                rect,
                cam,
                &g_now,
                step_i + 1,
                &fold_steps[step_i].label,
                cur_frame_u32,
                over_fold_gizmo,
                dragging_fold_gizmo,
                light_canvas,
                eye,
                right,
                up,
                forward,
            );
        }
    }

    // 3b. Draw 3D on-face numbered fold step badges (visible during numbering AND playback)
    if !numbered_folds.assignments.is_empty() && !mesh_3d.tris.is_empty() {
        for &(fid, step) in numbered_folds.assignments {
            if let Some(anchor) = face_3d_badge_anchor(mesh_3d, fid) {
                if let Some((sp, _depth)) = cam.project(anchor, rect, eye, right, up, forward) {
                    if rect.contains(sp) {
                        let col = step_badge_color(step);
                        let radius = if step >= 10 { 13.5_f32 } else { 12.0_f32 };
                        painter.circle_filled(
                            sp + egui::vec2(1.0, 2.0),
                            radius + 1.0,
                            Color32::from_rgba_unmultiplied(0, 0, 0, 125),
                        );
                        painter.circle_filled(sp, radius, col);
                        painter.circle_stroke(sp, radius, Stroke::new(1.8_f32, Color32::WHITE));
                        painter.text(
                            sp,
                            Align2::CENTER_CENTER,
                            format!("{step}"),
                            FontId::proportional(13.0),
                            Color32::WHITE,
                        );
                    }
                }
            }
        }
    }

    // 4. Clean 3D HUD overlay + interactive top-right 3D Axis Gizmo
    let _ = draw_3d_axis_gizmo(ui, &painter, rect, cam, light_canvas);

    // 4b. On-canvas 3D Studio & Crease Controls (Profundidad/Ancho hendido + Fuerza/Nitidez de luz)
    if show_studio_overlay {
        let panel_bg = if light_canvas {
            Color32::from_rgba_unmultiplied(0xf1, 0xf5, 0xf9, 224)
        } else {
            Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 222)
        };
        let panel_border = if !wireframe {
            Color32::from_rgba_unmultiplied(0x2d, 0xd4, 0xbf, 150)
        } else if light_canvas {
            Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 170)
        } else {
            Color32::from_rgba_unmultiplied(0x47, 0x55, 0x69, 165)
        };
        let txt_main = if light_canvas {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        } else {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        };
        let txt_sub = if light_canvas {
            Color32::from_rgb(0x47, 0x55, 0x69)
        } else {
            Color32::from_rgb(0x94, 0xa3, 0xb8)
        };

        painter.rect_filled(studio_panel_rect, 9.0, panel_bg);
        painter.rect_stroke(
            studio_panel_rect,
            9.0,
            Stroke::new(1.2_f32, panel_border),
            egui::StrokeKind::Inside,
        );

        let inner_rect = studio_panel_rect.shrink2(egui::vec2(12.0, 7.0));
        let mut s_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("canvas_3d_studio_controls")
                .max_rect(inner_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        s_ui.spacing_mut().item_spacing = egui::vec2(6.0, 7.0);
        s_ui.spacing_mut().interact_size.y = 24.0;
        s_ui.spacing_mut().slider_rail_height = 6.0;
        s_ui.visuals_mut().override_text_color = Some(txt_main);

        s_ui.horizontal(|ui| {
            let arrow = if studio.panel_open { "v" } else { ">" };
            let hdr = ui.add(
                egui::Button::new(
                    RichText::new(format!("{arrow}  Hendido y Luz"))
                        .size(14.0)
                        .strong()
                        .color(txt_main),
                )
                .frame(false),
            );
            if hdr
                .on_hover_text("Mostrar u ocultar controles de hendido, luz y sombra en el lienzo 3D")
                .clicked()
            {
                studio.panel_open = !studio.panel_open;
            }
            if studio.panel_open {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let rst = ui.add(
                        egui::Button::new(RichText::new("Restaurar").size(12.0).color(txt_sub))
                            .frame(false),
                    );
                    if rst
                        .on_hover_text("Restaurar hendido, iluminación y sombra por defecto")
                        .clicked()
                    {
                        let open = studio.panel_open;
                        *studio = StudioControls3D {
                            panel_open: open,
                            ..Default::default()
                        };
                        result.crease_changed = true;
                        ui.ctx().request_repaint();
                    }
                });
            }
        });

        if studio.panel_open {
            let lbl_w = if compact_studio { 86.0_f32 } else { 108.0_f32 };
            let val_w = 46.0_f32;
            let row_h = 25.0_f32;
            let lbl_sz = if compact_studio { 12.0_f32 } else { 13.5_f32 };
            let val_sz = if compact_studio { 12.0_f32 } else { 13.0_f32 };
            let sl_w = (inner_rect.width() - lbl_w - val_w - 14.0).max(60.0);
            s_ui.spacing_mut().slider_width = sl_w;

            // 1. Profundidad del hendido
            s_ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(lbl_w, row_h),
                    egui::Label::new(RichText::new("Prof. hendido").size(lbl_sz).color(txt_sub)),
                );
                let mut depth_pct = (studio.crease_depth * 100.0).clamp(0.0, 92.0);
                let r = ui
                    .add(egui::Slider::new(&mut depth_pct, 0.0..=92.0).show_value(false))
                    .on_hover_text("Profundidad con la que se hunden las líneas de hendido en el cartón 3D");
                if r.changed() {
                    studio.crease_depth = (depth_pct / 100.0).clamp(0.0, 0.92);
                    result.crease_changed = true;
                    ui.ctx().request_repaint();
                }
                ui.add_sized(
                    egui::vec2(val_w, row_h),
                    egui::Label::new(RichText::new(format!("{:.0}%", depth_pct)).size(val_sz).strong().color(txt_main)),
                );
            });

            // 2. Ancho del hendido
            s_ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(lbl_w, row_h),
                    egui::Label::new(RichText::new("Ancho hendido").size(lbl_sz).color(txt_sub)),
                );
                let mut w_scale = studio.crease_width_scale.clamp(0.25, 3.0);
                let r = ui
                    .add(egui::Slider::new(&mut w_scale, 0.25..=3.0).show_value(false))
                    .on_hover_text("Amplitud / anchura del surco chafado del hendido en 3D");
                if r.changed() {
                    studio.crease_width_scale = w_scale.clamp(0.25, 3.0);
                    result.crease_changed = true;
                    ui.ctx().request_repaint();
                }
                ui.add_sized(
                    egui::vec2(val_w, row_h),
                    egui::Label::new(RichText::new(format!("{:.1}x", w_scale)).size(val_sz).strong().color(txt_main)),
                );
            });

            // 3. Fuerza / Intensidad de la luz de estudio
            s_ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(lbl_w, row_h),
                    egui::Label::new(RichText::new("Luz intensidad").size(lbl_sz).color(txt_sub)),
                );
                let mut int_pct = (studio.light_intensity * 100.0).clamp(40.0, 200.0);
                let r = ui
                    .add(egui::Slider::new(&mut int_pct, 40.0..=200.0).show_value(false))
                    .on_hover_text("Intensidad / potencia de la iluminación de estudio (Foto-realismo y render JPG)");
                if r.changed() {
                    studio.light_intensity = (int_pct / 100.0).clamp(0.4, 2.0);
                    ui.ctx().request_repaint();
                }
                ui.add_sized(
                    egui::vec2(val_w, row_h),
                    egui::Label::new(RichText::new(format!("{:.0}%", int_pct)).size(val_sz).strong().color(txt_main)),
                );
            });

            // 4. Contraste / Nitidez de la iluminación
            s_ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(lbl_w, row_h),
                    egui::Label::new(RichText::new("Luz contraste").size(lbl_sz).color(txt_sub)),
                );
                let mut sharp_pct = (studio.light_sharpness * 100.0).clamp(0.0, 100.0);
                let r = ui
                    .add(egui::Slider::new(&mut sharp_pct, 0.0..=100.0).show_value(false))
                    .on_hover_text("0% = iluminación envolvente difusa · 100% = luz direccional fuerte con alto contraste");
                if r.changed() {
                    studio.light_sharpness = (sharp_pct / 100.0).clamp(0.0, 1.0);
                    ui.ctx().request_repaint();
                }
                ui.add_sized(
                    egui::vec2(val_w, row_h),
                    egui::Label::new(RichText::new(format!("{:.0}%", sharp_pct)).size(val_sz).strong().color(txt_main)),
                );
            });

            // 5. Dureza / Suavidad de la sombra (tamaño del foco de luz)
            s_ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(lbl_w, row_h),
                    egui::Label::new(RichText::new("Sombra blanda").size(lbl_sz).color(txt_sub)),
                );
                let mut soft_pct = (studio.shadow_softness * 100.0).clamp(0.0, 100.0);
                let r = ui
                    .add(egui::Slider::new(&mut soft_pct, 0.0..=100.0).show_value(false))
                    .on_hover_text("Tamaño del foco: 0% = sombra dura y muy definida · 100% = foco grande con sombra muy blanda y difusa");
                if r.changed() {
                    studio.shadow_softness = (soft_pct / 100.0).clamp(0.0, 1.0);
                    ui.ctx().request_repaint();
                }
                ui.add_sized(
                    egui::vec2(val_w, row_h),
                    egui::Label::new(RichText::new(format!("{:.0}%", soft_pct)).size(val_sz).strong().color(txt_main)),
                );
            });
        }
    }

    // 4c. Interactive Screen-Snip Crop Overlay for "Guardar 3D (.jpg)"
    if studio.jpg_crop_active {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let (esc_pressed, primary_pressed, primary_down, primary_released, secondary_clicked, ptr_pos) =
            ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.primary_released(),
                    i.pointer.secondary_clicked(),
                    i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
                )
            });

        if esc_pressed || secondary_clicked {
            studio.jpg_crop_active = false;
            cam.jpg_crop_start = None;
            result.jpg_crop_cancelled = true;
            ui.ctx().request_repaint();
        } else {
            let clamp_in_rect = |p: Pos2| -> Pos2 {
                Pos2::new(p.x.clamp(rect.min.x, rect.max.x), p.y.clamp(rect.min.y, rect.max.y))
            };
            if primary_pressed && cam.jpg_crop_start.is_none() {
                if let Some(mp) = ptr_pos.filter(|p| rect.contains(*p)) {
                    cam.jpg_crop_start = Some(mp);
                }
            }

            if let Some(p0) = cam.jpg_crop_start {
                let p1 = ptr_pos.map(clamp_in_rect).unwrap_or(p0);
                let crop_rect = Rect::from_two_pos(p0, p1);
                let mask_col = Color32::from_rgba_unmultiplied(4, 8, 16, 148);
                // 4 darkened outer bands leaving the framed JPG region 100% clear
                painter.rect_filled(
                    Rect::from_min_max(rect.min, Pos2::new(rect.max.x, crop_rect.min.y)),
                    0.0,
                    mask_col,
                );
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(rect.min.x, crop_rect.max.y), rect.max),
                    0.0,
                    mask_col,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(rect.min.x, crop_rect.min.y),
                        Pos2::new(crop_rect.min.x, crop_rect.max.y),
                    ),
                    0.0,
                    mask_col,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(crop_rect.max.x, crop_rect.min.y),
                        Pos2::new(rect.max.x, crop_rect.max.y),
                    ),
                    0.0,
                    mask_col,
                );

                // Subtle rule-of-thirds composition lines inside the crop frame
                if crop_rect.width() > 36.0 && crop_rect.height() > 36.0 {
                    let third_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 55));
                    for k in [1.0_f32 / 3.0, 2.0_f32 / 3.0] {
                        let gx = crop_rect.min.x + crop_rect.width() * k;
                        let gy = crop_rect.min.y + crop_rect.height() * k;
                        painter.line_segment(
                            [Pos2::new(gx, crop_rect.min.y), Pos2::new(gx, crop_rect.max.y)],
                            third_stroke,
                        );
                        painter.line_segment(
                            [Pos2::new(crop_rect.min.x, gy), Pos2::new(crop_rect.max.x, gy)],
                            third_stroke,
                        );
                    }
                }

                // Crisp amber-gold outer frame + white inner hairline + corner brackets
                let gold = Color32::from_rgb(0xfb, 0xbf, 0x24);
                painter.rect_stroke(crop_rect, 0.0, Stroke::new(2.0_f32, gold), egui::StrokeKind::Outside);
                painter.rect_stroke(
                    crop_rect,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 195)),
                    egui::StrokeKind::Inside,
                );
                let clen = 12.0_f32.min(crop_rect.width() * 0.3).min(crop_rect.height() * 0.3);
                if clen >= 4.0 {
                    let cs = Stroke::new(3.0_f32, Color32::WHITE);
                    let corners = [
                        (crop_rect.left_top(), 1.0_f32, 1.0_f32),
                        (crop_rect.right_top(), -1.0_f32, 1.0_f32),
                        (crop_rect.left_bottom(), 1.0_f32, -1.0_f32),
                        (crop_rect.right_bottom(), -1.0_f32, -1.0_f32),
                    ];
                    for (c, sx, sy) in corners {
                        painter.line_segment([c, Pos2::new(c.x + sx * clen, c.y)], cs);
                        painter.line_segment([c, Pos2::new(c.x, c.y + sy * clen)], cs);
                    }
                }

                // Live output resolution pill
                if crop_rect.width() >= 12.0 && crop_rect.height() >= 12.0 {
                    let aspect = (crop_rect.width() / crop_rect.height().max(1.0)) as f64;
                    let (ew, eh) = if aspect >= 1.0 {
                        (2400u32, ((2400.0 / aspect).round() as u32).clamp(256, 2400))
                    } else {
                        (((2400.0 * aspect).round() as u32).clamp(256, 2400), 2400u32)
                    };
                    let dim_txt = format!("JPG: {} × {} px", (ew / 2) * 2, (eh / 2) * 2);
                    let g = painter.layout_no_wrap(dim_txt, FontId::proportional(13.0), Color32::WHITE);
                    let pill_y = if crop_rect.min.y > rect.min.y + 34.0 {
                        crop_rect.min.y - 16.0
                    } else {
                        (crop_rect.max.y + 16.0).min(rect.max.y - 16.0)
                    };
                    let pill_c = Pos2::new(
                        crop_rect.center().x.clamp(rect.min.x + g.size().x * 0.6 + 10.0, rect.max.x - g.size().x * 0.6 - 10.0),
                        pill_y,
                    );
                    let pr = Rect::from_center_size(pill_c, g.size() + egui::vec2(16.0, 8.0));
                    painter.rect_filled(pr, 5.0, Color32::from_rgba_unmultiplied(15, 23, 42, 235));
                    painter.rect_stroke(pr, 5.0, Stroke::new(1.2_f32, gold), egui::StrokeKind::Inside);
                    painter.galley(
                        Pos2::new(pr.center().x - g.size().x * 0.5, pr.center().y - g.size().y * 0.5),
                        g,
                        Color32::WHITE,
                    );
                }

                if primary_released || !primary_down {
                    cam.jpg_crop_start = None;
                    if crop_rect.width() >= 12.0 && crop_rect.height() >= 12.0 {
                        let rw = rect.width().max(1.0);
                        let rh = rect.height().max(1.0);
                        let u0 = ((crop_rect.min.x - rect.min.x) / rw).clamp(0.0, 1.0);
                        let v0 = ((crop_rect.min.y - rect.min.y) / rh).clamp(0.0, 1.0);
                        let u1 = ((crop_rect.max.x - rect.min.x) / rw).clamp(0.0, 1.0);
                        let v1 = ((crop_rect.max.y - rect.min.y) / rh).clamp(0.0, 1.0);
                        studio.jpg_crop_active = false;
                        result.jpg_crop_finished = Some(([u0, v0, u1, v1], [rw, rh]));
                    }
                    ui.ctx().request_repaint();
                } else {
                    ui.ctx().request_repaint();
                }
            } else {
                // Waiting for user to start dragging the crop rectangle
                painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(4, 8, 16, 72));
                let msg = "RECORTE RENDER 3D (.jpg) — Haz clic y arrastra para marcar el encuadre · Esc o clic derecho: cancelar";
                let g = painter.layout_no_wrap(msg.to_string(), FontId::proportional(13.5), Color32::WHITE);
                let pr = Rect::from_center_size(
                    Pos2::new(rect.center().x, rect.min.y + 30.0),
                    g.size() + egui::vec2(22.0, 12.0),
                );
                painter.rect_filled(pr, 7.0, Color32::from_rgba_unmultiplied(15, 23, 42, 238));
                painter.rect_stroke(
                    pr,
                    7.0,
                    Stroke::new(1.5_f32, Color32::from_rgb(0xfb, 0xbf, 0x24)),
                    egui::StrokeKind::Inside,
                );
                painter.galley(
                    Pos2::new(pr.center().x - g.size().x * 0.5, pr.center().y - g.size().y * 0.5),
                    g,
                    Color32::WHITE,
                );
            }
        }
    } else {
        cam.jpg_crop_start = None;
    }

    // 4c. On-canvas lateral dock for 'Numerar dobleces' (draggable reusable step number tiles)
    if show_numbering_panel {
        let panel_bg = if light_canvas {
            Color32::from_rgba_unmultiplied(0xf1, 0xf5, 0xf9, 232)
        } else {
            Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 232)
        };
        let panel_border = Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 195);
        let txt_main = if light_canvas {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        } else {
            Color32::from_rgb(0xf1, 0xf5, 0xf9)
        };
        let txt_sub = if light_canvas {
            Color32::from_rgb(0x47, 0x55, 0x69)
        } else {
            Color32::from_rgb(0x94, 0xa3, 0xb8)
        };

        painter.rect_filled(numbering_panel_rect, 10.0, panel_bg);
        painter.rect_stroke(
            numbering_panel_rect,
            10.0,
            Stroke::new(1.4_f32, panel_border),
            egui::StrokeKind::Inside,
        );

        let inner_rect = numbering_panel_rect.shrink2(egui::vec2(8.0, 8.0));
        let mut n_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("canvas_3d_numbered_folds_panel")
                .max_rect(inner_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        n_ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);

        n_ui.label(
            RichText::new("Numerar dobleces")
                .size(12.0)
                .strong()
                .color(txt_main),
        );
        n_ui.label(
            RichText::new("Arrastra a las áreas")
                .size(10.0)
                .color(txt_sub),
        );
        n_ui.add_space(2.0);

        let scroll_h = (inner_rect.height() - 72.0).max(40.0);
        egui::ScrollArea::vertical()
            .id_salt("numbered_folds_tiles_scroll")
            .max_height(scroll_h)
            .show(&mut n_ui, |ui| {
                let mut step = 1usize;
                while step <= numbered_folds.total_numbers {
                    ui.horizontal(|ui| {
                        for _ in 0..num_cols {
                            if step > numbered_folds.total_numbers {
                                break;
                            }
                            let cur_step = step;
                            step += 1;
                            let assigned_count = numbered_folds
                                .assignments
                                .iter()
                                .filter(|&&(_, s)| s == cur_step)
                                .count();
                            let base_col = step_badge_color(cur_step);
                            let is_dragging_this = cam.dragging_fold_number == Some(cur_step);
                            let (tile_rect, tile_resp) = ui.allocate_exact_size(
                                egui::vec2(39.0, 32.0),
                                egui::Sense::click_and_drag(),
                            );
                            let hovered = tile_resp.hovered();
                            let fill = if is_dragging_this {
                                base_col
                            } else if assigned_count > 0 {
                                Color32::from_rgba_unmultiplied(
                                    base_col.r(),
                                    base_col.g(),
                                    base_col.b(),
                                    if hovered { 245 } else { 215 },
                                )
                            } else if hovered {
                                Color32::from_rgba_unmultiplied(
                                    base_col.r(),
                                    base_col.g(),
                                    base_col.b(),
                                    160,
                                )
                            } else if light_canvas {
                                Color32::from_rgb(0xe2, 0xe8, 0xf0)
                            } else {
                                Color32::from_rgb(0x1e, 0x29, 0x3b)
                            };
                            let border = if is_dragging_this || assigned_count > 0 || hovered {
                                Stroke::new(1.5_f32, Color32::WHITE)
                            } else {
                                Stroke::new(1.0_f32, base_col)
                            };
                            let p = ui.painter();
                            p.rect_filled(tile_rect, 6.0, fill);
                            p.rect_stroke(tile_rect, 6.0, border, egui::StrokeKind::Inside);
                            let num_color = if assigned_count > 0 || is_dragging_this || hovered {
                                Color32::WHITE
                            } else {
                                txt_main
                            };
                            p.text(
                                tile_rect.center(),
                                Align2::CENTER_CENTER,
                                format!("{cur_step}"),
                                FontId::proportional(14.0),
                                num_color,
                            );
                            if assigned_count > 0 {
                                let badge_c = Pos2::new(tile_rect.max.x - 6.0, tile_rect.min.y + 6.0);
                                p.circle_filled(badge_c, 6.5, Color32::from_rgb(0x0f, 0x17, 0x2a));
                                p.circle_stroke(badge_c, 6.5, Stroke::new(1.0_f32, Color32::WHITE));
                                p.text(
                                    badge_c,
                                    Align2::CENTER_CENTER,
                                    format!("{assigned_count}"),
                                    FontId::proportional(9.0),
                                    Color32::WHITE,
                                );
                            }
                            if hovered && cam.dragging_fold_number.is_none() {
                                ui.ctx().set_cursor_icon(CursorIcon::Grab);
                            }
                            if tile_resp.is_pointer_button_down_on()
                                && ui.ctx().input(|i| i.pointer.primary_down())
                                && cam.dragging_fold_number.is_none()
                            {
                                cam.dragging_fold_number = Some(cur_step);
                            }
                            tile_resp.on_hover_text(format!(
                                "Paso {cur_step} ({assigned_count} área(s)) · Arrastra sobre cualquier área (reutilizable)"
                            ));
                        }
                    });
                }
            });

        n_ui.add_space(4.0);
        let clear_enabled = !numbered_folds.assignments.is_empty();
        let clear_btn = n_ui.add_enabled(
            clear_enabled,
            egui::Button::new(
                RichText::new(if clear_enabled {
                    format!("Limpiar ({})", numbered_folds.assignments.len())
                } else {
                    "Limpiar".to_string()
                })
                .size(11.0)
                .color(if clear_enabled { Color32::WHITE } else { txt_sub }),
            )
            .fill(if clear_enabled {
                Color32::from_rgb(0xbe, 0x12, 0x3c)
            } else if light_canvas {
                Color32::from_rgb(0xcb, 0xd5, 0xe1)
            } else {
                Color32::from_rgb(0x1e, 0x29, 0x3b)
            })
            .min_size(egui::vec2(inner_rect.width(), 24.0)),
        );
        if clear_btn
            .on_hover_text("Quitar todos los números asignados (también puedes hacer clic derecho sobre un área)")
            .clicked()
        {
            result.clear_all_numbered_folds = true;
        }
    }

    // 4d. Floating ghost badge while dragging a fold step number over the 3D canvas
    if let Some(drag_num) = cam.dragging_fold_number {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        ui.ctx().request_repaint();
        if let Some(ptr) = ui.ctx().input(|i| i.pointer.latest_pos()) {
            let fg = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("drag_fold_number_ghost"),
            ));
            let col = step_badge_color(drag_num);
            let is_over_base = drag_drop_target_face.is_some()
                && drag_drop_target_face == numbered_folds.base_face_id;
            let is_over_valid = drag_drop_target_face.is_some() && !is_over_base;

            fg.circle_filled(
                ptr + egui::vec2(2.0, 3.0),
                18.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, 140),
            );
            fg.circle_filled(
                ptr,
                17.0,
                if is_over_base {
                    Color32::from_rgb(0x99, 0x1b, 0x1b)
                } else {
                    col
                },
            );
            fg.circle_stroke(
                ptr,
                17.0,
                Stroke::new(
                    2.2_f32,
                    if is_over_valid {
                        Color32::from_rgb(0x34, 0xd3, 0x99)
                    } else {
                        Color32::WHITE
                    },
                ),
            );
            fg.text(
                ptr,
                Align2::CENTER_CENTER,
                format!("{drag_num}"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );

            let tag_opt = if is_over_base {
                Some(("BASE (no se dobla)".to_string(), Color32::from_rgb(0xef, 0x44, 0x44)))
            } else if is_over_valid {
                Some((format!("Soltar → Paso {drag_num}"), Color32::from_rgb(0x10, 0xb9, 0x81)))
            } else {
                None
            };
            if let Some((tag, accent)) = tag_opt {
                let g = fg.layout_no_wrap(tag, FontId::proportional(11.5), Color32::WHITE);
                let tag_pos = ptr + egui::vec2(0.0, -30.0);
                let pr = Rect::from_center_size(tag_pos, g.size() + egui::vec2(14.0, 6.0));
                fg.rect_filled(pr, 5.0, Color32::from_rgba_unmultiplied(15, 23, 42, 235));
                fg.rect_stroke(pr, 5.0, Stroke::new(1.2_f32, accent), egui::StrokeKind::Inside);
                fg.galley(
                    Pos2::new(pr.center().x - g.size().x * 0.5, pr.center().y - g.size().y * 0.5),
                    g,
                    Color32::WHITE,
                );
            }
        }
    }

    let hud_clip = Rect::from_min_max(rect.min, Pos2::new((rect.max.x - 130.0).max(rect.min.x + 80.0), rect.max.y));
    let hud_painter = painter.with_clip_rect(hud_clip);
    let badge_pos = Pos2::new(rect.min.x + 12.0, rect.min.y + 10.0);
    let mode_tag = if wireframe {
        " (WIRE)"
    } else {
        ""
    };
    let hud_text = if has_steps {
        format!(
            "VISTA 3D{mode_tag} · Fotograma {}/{} ({:.0}%) · {} doblez(ces)",
            cur_frame_u32,
            *total_frames,
            cur_t_norm * 100.0,
            fold_steps.len(),
        )
    } else {
        format!(
            "VISTA 3D{mode_tag} · {:.0}° ({:.0}%) · {} caras",
            *fold_progress * 90.0,
            (*fold_progress * 50.0).clamp(0.0, 100.0),
            mesh_3d.folded_count
        )
    };
    let mut hud_bounds = hud_painter.text(
        badge_pos,
        Align2::LEFT_TOP,
        hud_text,
        FontId::proportional(12.0),
        if light_canvas {
            Color32::from_rgb(0x02, 0x84, 0xc7)
        } else {
            Color32::from_rgb(0x38, 0xbd, 0xf8)
        },
    );
    if let Some(banner) = pick_banner {
        hud_bounds = hud_bounds.union(hud_painter.text(
            Pos2::new(rect.min.x + 12.0, rect.min.y + 28.0),
            Align2::LEFT_TOP,
            banner,
            FontId::proportional(11.5),
            if light_canvas {
                Color32::from_rgb(0x43, 0x38, 0xca)
            } else {
                Color32::from_rgb(0xa5, 0xb4, 0xfc)
            },
        ));
    } else if let Some(lbl) = support_label {
        hud_bounds = hud_bounds.union(hud_painter.text(
            Pos2::new(rect.min.x + 12.0, rect.min.y + 27.0),
            Align2::LEFT_TOP,
            format!("Apoyo en superficie: {lbl}"),
            FontId::proportional(11.0),
            if light_canvas {
                Color32::from_rgb(0x4f, 0x46, 0xe5)
            } else {
                Color32::from_rgb(0x81, 0x8c, 0xf8)
            },
        ));
    }
    if show_studio_overlay {
        hud_bounds = hud_bounds.union(studio_panel_rect);
    }
    result.hud_bounds = Some(hud_bounds);
    painter.text(
        Pos2::new(rect.center().x, rect.max.y - 8.0),
        Align2::CENTER_BOTTOM,
        if active_hinge.is_some() {
            "Arrastra el aro del Eje: Rotar doblez (Ctrl/5° ajusta · Shift fino) · Tecla K: Fijar clave · Arrastrar fondo: Orbitar"
        } else {
            "Arrastrar izq: Orbitar · Der/Central: Pan · Rueda: Zoom · Doble clic: Centrar"
        },
        FontId::proportional(12.5),
        if light_canvas {
            Color32::from_rgba_unmultiplied(0x33, 0x41, 0x55, 224)
        } else {
            Color32::from_rgba_unmultiplied(0xcb, 0xd5, 0xe1, 232)
        },
    );

    // ========================================================================
    // 5. BOTTOM KEYFRAME ANIMATION CONTROLS & BLENDER DOPE SHEET TIMELINE
    // ========================================================================
    let bar_bg = if light_canvas {
        Color32::from_rgb(0xe2, 0xe8, 0xf0)
    } else {
        Color32::from_rgb(0x0f, 0x17, 0x2a)
    };
    let step_bar_bg = if light_canvas {
        Color32::from_rgb(0xd8, 0xe2, 0xee)
    } else {
        Color32::from_rgb(0x14, 0x1e, 0x33)
    };
    let dope_bg = if light_canvas {
        Color32::from_rgb(0xee, 0xf2, 0xf7)
    } else {
        Color32::from_rgb(0x0b, 0x11, 0x1e)
    };
    let bar_border = if light_canvas {
        Color32::from_rgb(0xcb, 0xd5, 0xe1)
    } else {
        Color32::from_rgb(0x1e, 0x29, 0x3b)
    };
    let bar_text = if light_canvas {
        Color32::from_rgb(0x0f, 0x17, 0x2a)
    } else {
        Color32::from_rgb(0xe2, 0xe8, 0xf0)
    };
    let bar_muted = if light_canvas {
        Color32::from_rgb(0x47, 0x55, 0x69)
    } else {
        Color32::from_rgb(0x94, 0xa3, 0xb8)
    };

    let step_btn = |ui: &mut Ui, lbl: &str, tip: &str, enabled: bool| -> bool {
        let b = egui::Button::new(RichText::new(lbl).size(12.5).strong().color(if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x64, 0x74, 0x8b)
        }))
        .fill(if enabled {
            Color32::from_rgb(0x33, 0x41, 0x55)
        } else {
            Color32::from_rgb(0x1e, 0x29, 0x3b)
        })
        .corner_radius(4.0)
        .min_size(egui::vec2(30.0, 28.0));
        ui.add_enabled(enabled, b).on_hover_text(tip).clicked()
    };

    // 5a. Active Fold Control Strip (Angle slider/input + 90° + "0° aquí" + "Clave" + "Borrar clave" + "×")
    if let Some(sel_idx) = sel_step_idx {
        let st = &fold_steps[sel_idx];
        let frame_eps = 0.5 / total_f;
        let kf_at_playhead = st
            .keyframes
            .iter()
            .position(|k| (k.t - cur_t_norm).abs() <= frame_eps);

        let (sbar_rect, _) =
            ui.allocate_exact_size(egui::vec2(total_avail.x, step_bar_height), egui::Sense::hover());
        ui.painter().rect_filled(sbar_rect, 0.0, step_bar_bg);
        ui.painter().line_segment(
            [sbar_rect.left_top(), sbar_rect.right_top()],
            Stroke::new(1.0_f32, bar_border),
        );

        let row_rect = |row: u32| Rect::from_min_size(
            sbar_rect.min + egui::vec2(8.0, 5.0 + row as f32 * 34.0),
            egui::vec2(sbar_rect.width() - 16.0, 34.0),
        );
        let inner = row_rect(0);
        let next_row = |ui: &mut Ui, row| {
            let mut r = ui.new_child(egui::UiBuilder::new().id_salt(("step", row))
                .max_rect(row_rect(row)).layout(egui::Layout::left_to_right(egui::Align::Center)));
            r.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
            r
        };
        let mut s_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        s_ui.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);

        let step_tag = if total_avail.x < 510.0 { format!("Eje #{}", sel_idx + 1) } else { format!("Eje #{} {}", sel_idx + 1, st.label) };
        s_ui.add(egui::Label::new(
            RichText::new(step_tag)
                .size(13.0)
                .strong()
                .color(if light_canvas {
                    Color32::from_rgb(0xb4, 0x53, 0x09)
                } else {
                    Color32::from_rgb(0xfb, 0xbf, 0x24)
                }),
        ).truncate());

        let mut ang_val = st.current_angle_deg.clamp(-180.0, 180.0);
        if step_btn(&mut s_ui, "-5°", "Restar 5° en el fotograma actual", true) {
            let next = ((ang_val / 5.0).round() * 5.0 - 5.0).clamp(-180.0, 180.0);
            result.fold_edit_started = true;
            result.set_active_step_signed_angle = Some(next);
        }

        // Exact reserved width for all controls right of the slider so nothing clips at the right edge
        let right_w = if narrow { 84.0 } else if wrap_step { 201.0 } else { 526.0 };
        let sl_w = (s_ui.available_width() - right_w).max(36.0);
        s_ui.spacing_mut().slider_width = sl_w;
        let mut sl = egui::Slider::new(&mut ang_val, -180.0..=180.0).show_value(false);
        if *fold_step_5deg {
            sl = sl.step_by(5.0);
        }
        let sl_resp = s_ui
            .add(sl)
            .on_hover_text("Ángulo de rotación sobre el eje (-180° a +180°) en el fotograma actual");
        result.fold_edit_started |= edit_started(&sl_resp);
        if sl_resp.changed() {
            let next = if *fold_step_5deg {
                (ang_val / 5.0).round() * 5.0
            } else {
                ang_val
            };
            result.set_active_step_signed_angle = Some(next.clamp(-180.0, 180.0));
        }

        if step_btn(&mut s_ui, "+5°", "Sumar 5° en el fotograma actual", true) {
            let next = ((st.current_angle_deg / 5.0).round() * 5.0 + 5.0).clamp(-180.0, 180.0);
            result.fold_edit_started = true;
            result.set_active_step_signed_angle = Some(next);
        }

        // One-click 90° fold button
        let btn_90 = egui::Button::new(RichText::new("90°").size(12.5).strong().color(Color32::WHITE))
            .fill(if (st.current_angle_deg - 90.0).abs() < 0.5 {
                Color32::from_rgb(0x02, 0x84, 0xc7)
            } else {
                Color32::from_rgb(0x33, 0x41, 0x55)
            })
            .corner_radius(4.0)
            .min_size(egui::vec2(36.0, 28.0));
        if s_ui
            .add(btn_90)
            .on_hover_text("Girar este doblez a 90° de una vez")
            .clicked()
        {
            result.fold_edit_started = true;
            result.set_active_step_signed_angle = Some(90.0);
        }

        if narrow { s_ui = next_row(ui, 1); }
        let mut num_deg = st.current_angle_deg.clamp(-180.0, 180.0);
        s_ui.visuals_mut().override_text_color = Some(bar_text);
        s_ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.0));
        let dv_resp = s_ui
            .add_sized(
                egui::vec2(58.0, 28.0),
                egui::DragValue::new(&mut num_deg)
                    .range(-180.0..=180.0)
                    .speed(if *fold_step_5deg { 5.0 } else { 1.0 })
                    .max_decimals(1)
                    .suffix("°"),
            )
            .on_hover_text("Escribe los grados exactos (-180° a +180°) o usa la rueda del ratón");
        result.fold_edit_started |= edit_started(&dv_resp);
        if dv_resp.hovered() {
            let sy = s_ui.input(|i| {
                if i.smooth_scroll_delta.y.abs() > 0.1 {
                    i.smooth_scroll_delta.y
                } else {
                    i.raw_scroll_delta.y
                }
            });
            if sy.abs() > 0.5 {
                let inc = if *fold_step_5deg { 5.0 } else { 1.0 };
                let next = (st.current_angle_deg + if sy > 0.0 { inc } else { -inc }).clamp(-180.0, 180.0);
                result.fold_edit_started = true;
                result.set_active_step_signed_angle = Some(next);
                s_ui.ctx().request_repaint();
            }
        }
        if dv_resp.changed() {
            result.set_active_step_signed_angle = Some(num_deg.clamp(-180.0, 180.0));
        }

        // Invert sign (±) button
        let inv_btn = egui::Button::new(RichText::new("±Inv").size(12.0).strong().color(Color32::WHITE))
            .fill(if st.current_angle_deg < -0.05 {
                Color32::from_rgb(0xea, 0x58, 0x0c)
            } else {
                Color32::from_rgb(0x33, 0x41, 0x55)
            })
            .corner_radius(4.0)
            .min_size(egui::vec2(42.0, 28.0));
        if s_ui
            .add(inv_btn)
            .on_hover_text("Invertir sentido de giro sobre el eje (+ / −)")
            .clicked()
        {
            result.invert_active_step_sign = true;
        }

        if wrap_step && !narrow { s_ui = next_row(ui, 1); }
        // Quick "0° aquí": sets a 0° start/hold keyframe at the current playhead frame!
        let zero_kf_btn = egui::Button::new(RichText::new("0° aquí").size(12.0).strong().color(Color32::WHITE))
            .fill(Color32::from_rgb(0x03, 0x69, 0xa1))
            .corner_radius(4.0)
            .min_size(egui::vec2(60.0, 28.0));
        if s_ui
            .add(zero_kf_btn)
            .on_hover_text("Fijar fotograma clave de inicio (0°) en el fotograma actual para que este doblez arranque aquí")
            .clicked()
        {
            result.insert_zero_keyframe_now = true;
        }

        if narrow { s_ui = next_row(ui, 2); }
        // Main Blender "Clave" button (inserts/updates keyframe at current playhead frame)
        let on_kf = kf_at_playhead.is_some();
        let kf_lbl = if on_kf {
            format!("Clave F{cur_frame_u32}")
        } else {
            format!("+Clave F{cur_frame_u32}")
        };
        let kf_btn = egui::Button::new(RichText::new(kf_lbl).size(12.0).strong().color(Color32::WHITE))
            .fill(if on_kf {
                Color32::from_rgb(0xd9, 0x77, 0x06)
            } else {
                Color32::from_rgb(0x16, 0xa3, 0x4a)
            })
            .stroke(Stroke::new(
                1.0_f32,
                if on_kf {
                    Color32::from_rgb(0xfb, 0xbf, 0x24)
                } else {
                    Color32::from_rgb(0x4a, 0xde, 0x80)
                },
            ))
            .corner_radius(4.0)
            .min_size(egui::vec2(88.0, 28.0));
        if s_ui
            .add(kf_btn)
            .on_hover_text("Insertar/actualizar fotograma clave en el fotograma actual (atajo: tecla K)")
            .clicked()
        {
            result.insert_keyframe_now = true;
        }

        // Clear "Borrar clave" button (deletes selected keyframe(s), or the keyframe under playhead!)
        let can_del_kf = !selected_keyframes.is_empty() || on_kf;
        let del_kf_lbl = if selected_keyframes.len() > 1 {
            format!("Borrar ({})", selected_keyframes.len())
        } else {
            "Borrar clave".to_string()
        };
        let del_kf_btn = egui::Button::new(RichText::new(del_kf_lbl).size(12.0).strong().color(if can_del_kf {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x64, 0x74, 0x8b)
        }))
        .fill(if can_del_kf {
            Color32::from_rgb(0xb9, 0x1c, 0x1c)
        } else {
            Color32::from_rgb(0x1e, 0x29, 0x3b)
        })
        .corner_radius(4.0)
        .min_size(egui::vec2(90.0, 28.0));
        if s_ui
            .add_enabled(can_del_kf, del_kf_btn)
            .on_hover_text("Borrar el/los fotograma(s) clave seleccionado(s) (atajo: tecla Supr / Retroceso o clic derecho sobre un rombo)")
            .clicked()
        {
            result.delete_selected_keyframes = true;
        }

        // Delete entire fold track
        let del_btn = egui::Button::new(RichText::new("×").size(14.0).strong().color(Color32::WHITE))
            .fill(Color32::from_rgb(0x7f, 0x1d, 0x1d))
            .corner_radius(4.0)
            .min_size(egui::vec2(26.0, 28.0));
        if s_ui
            .add(del_btn)
            .on_hover_text("Quitar este doblez completo de la animación")
            .clicked()
        {
            result.delete_active_step = true;
        }
    }

    // 5b. Multi-Track Keyframe Dope Sheet (Blender-style overlapping keyframe timeline!)
    if has_steps {
        let (dope_rect, _) =
            ui.allocate_exact_size(egui::vec2(total_avail.x, dope_sheet_height), egui::Sense::hover());
        ui.painter().rect_filled(dope_rect, 0.0, dope_bg);
        ui.painter().line_segment(
            [dope_rect.left_top(), dope_rect.right_top()],
            Stroke::new(1.0_f32, bar_border),
        );

        let label_col_w = 164.0_f32.min((dope_rect.width() * 0.32).max(100.0));
        let lane_x_min = dope_rect.min.x + label_col_w + 10.0;
        let lane_x_max = (dope_rect.max.x - 16.0).max(lane_x_min + 40.0);
        let lane_w = (lane_x_max - lane_x_min).max(1.0);
        let t_to_x = |t: f64| -> f32 { lane_x_min + (t.clamp(0.0, 1.0) as f32) * lane_w };
        let x_to_snapped_t = |x: f32| -> f64 {
            let raw = ((x - lane_x_min) / lane_w).clamp(0.0, 1.0) as f64;
            ((raw * total_f).round() / total_f).clamp(0.0, 1.0)
        };

        let ruler_h = 24.0_f32;
        let ruler_rect = Rect::from_min_max(
            Pos2::new(dope_rect.min.x, dope_rect.min.y),
            Pos2::new(dope_rect.max.x, dope_rect.min.y + ruler_h),
        );
        let dp = ui.painter_at(dope_rect);
        dp.rect_filled(
            ruler_rect,
            0.0,
            if light_canvas {
                Color32::from_rgb(0xe2, 0xe8, 0xf0)
            } else {
                Color32::from_rgb(0x11, 0x18, 0x27)
            },
        );
        let ruler_text_col = if light_canvas {
            Color32::from_rgb(0x33, 0x41, 0x55)
        } else {
            Color32::from_rgb(0xcb, 0xd5, 0xe1)
        };
        dp.text(
            Pos2::new(dope_rect.min.x + 8.0, ruler_rect.center().y),
            Align2::LEFT_CENTER,
            "DOBLECES / CLAVES",
            FontId::proportional(11.5),
            ruler_text_col,
        );

        // Draw frame ruler ticks & numbers
        let major_step = if *total_frames <= 60 {
            10u32
        } else if *total_frames <= 150 {
            20u32
        } else {
            50u32
        };
        let minor_step = (major_step / 4).max(1);
        let mut f_tick = 0u32;
        while f_tick <= *total_frames {
            let tx = t_to_x((f_tick as f64) / total_f);
            let is_major = f_tick % major_step == 0 || f_tick == *total_frames;
            dp.line_segment(
                [
                    Pos2::new(tx, ruler_rect.max.y - if is_major { 7.0 } else { 3.5 }),
                    Pos2::new(tx, dope_rect.max.y),
                ],
                Stroke::new(
                    1.0_f32,
                    if is_major {
                        Color32::from_rgba_unmultiplied(bar_muted.r(), bar_muted.g(), bar_muted.b(), 65)
                    } else {
                        Color32::from_rgba_unmultiplied(bar_muted.r(), bar_muted.g(), bar_muted.b(), 26)
                    },
                ),
            );
            if is_major {
                dp.text(
                    Pos2::new(tx, ruler_rect.min.y + 9.0),
                    Align2::CENTER_CENTER,
                    format!("{f_tick}"),
                    FontId::proportional(12.0),
                    ruler_text_col,
                );
            }
            f_tick += minor_step;
        }

        // Scrollable rows area for all fold tracks
        let tracks_outer = Rect::from_min_max(
            Pos2::new(dope_rect.min.x, ruler_rect.max.y),
            dope_rect.max,
        );
        let (primary_pressed, primary_down, primary_released, secondary_clicked, shift_mod, ctrl_mod, ptr_pos) =
            ui.ctx().input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.primary_released(),
                    i.pointer.secondary_clicked(),
                    i.modifiers.shift,
                    i.modifiers.ctrl,
                    i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
                )
            });

        // Ruler press starts playhead scrubbing immediately
        if primary_pressed {
            if let Some(mp) = ptr_pos {
                if ruler_rect.contains(mp) && mp.x >= lane_x_min - 6.0 {
                    cam.timeline_drag = Some(TimelineDrag::ScrubPlayhead);
                    *fold_animating = false;
                    *fold_progress = x_to_snapped_t(mp.x) * 2.0;
                    result.clear_keyframe_selection = true;
                    result.master_timeline_interacted = true;
                }
            }
        }

        let mut rows_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(tracks_outer)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("fold_dope_sheet_rows_scroll")
            .max_height(tracks_outer.height())
            .show(&mut rows_ui, |ui| {
                let row_h = 28.0_f32;
                let sel = sel_step_idx.unwrap_or(0);
                for (i, st) in fold_steps.iter().enumerate() {
                    let is_sel = i == sel;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(tracks_outer.width(), row_h), egui::Sense::click_and_drag());
                    let rp = ui.painter_at(row_rect);

                    if is_sel {
                        rp.rect_filled(
                            row_rect,
                            0.0,
                            if light_canvas {
                                Color32::from_rgba_unmultiplied(2, 132, 199, 28)
                            } else {
                                Color32::from_rgba_unmultiplied(56, 189, 248, 24)
                            },
                        );
                    }
                    rp.line_segment(
                        [row_rect.left_bottom(), row_rect.right_bottom()],
                        Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(bar_border.r(), bar_border.g(), bar_border.b(), 120),
                        ),
                    );

                    // Left label cell (click to select this fold & show its 3D Hinge Gizmo!)
                    let lbl_rect = Rect::from_min_max(
                        row_rect.min,
                        Pos2::new(dope_rect.min.x + label_col_w, row_rect.max.y),
                    );
                    let sign_ch = if st.current_angle_deg > 0.05 { "+" } else { "" };
                    let row_txt = format!("#{} {} {sign_ch}{:.0}°", i + 1, st.label, st.current_angle_deg);
                    rp.text(
                        Pos2::new(lbl_rect.min.x + 8.0, lbl_rect.center().y),
                        Align2::LEFT_CENTER,
                        row_txt,
                        FontId::proportional(13.0),
                        if is_sel {
                            if light_canvas {
                                Color32::from_rgb(0xb4, 0x53, 0x09)
                            } else {
                                Color32::from_rgb(0xfb, 0xbf, 0x24)
                            }
                        } else {
                            bar_text
                        },
                    );

                    let cy = row_rect.center().y;
                    // Draw motion & hold spans between consecutive keyframes
                    let has_neg = st.keyframes.iter().any(|k| k.angle_deg < -0.1);
                    let bar_fill = if is_sel {
                        if has_neg {
                            Color32::from_rgba_unmultiplied(0xf9, 0x73, 0x16, 175)
                        } else {
                            Color32::from_rgba_unmultiplied(0x02, 0x84, 0xc7, 185)
                        }
                    } else if has_neg {
                        Color32::from_rgba_unmultiplied(0xc2, 0x41, 0x0c, 130)
                    } else {
                        Color32::from_rgba_unmultiplied(0x33, 0x41, 0x55, 155)
                    };

                    let mut over_span = false;
                    for w in st.keyframes.windows(2) {
                        let x0 = t_to_x(w[0].t);
                        let x1 = t_to_x(w[1].t);
                        let changing = (w[1].angle_deg - w[0].angle_deg).abs() > 0.1;
                        if changing {
                            let span_rect = Rect::from_min_max(
                                Pos2::new(x0, cy - 5.5),
                                Pos2::new(x1.max(x0 + 2.0), cy + 5.5),
                            );
                            over_span |= ptr_pos.is_some_and(|p| span_rect.contains(p));
                            rp.rect_filled(span_rect, 3.5, bar_fill);
                            if is_sel {
                                rp.rect_stroke(
                                    span_rect,
                                    3.5,
                                    Stroke::new(1.0_f32, Color32::from_rgb(0x38, 0xbd, 0xf8)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        } else if w[0].angle_deg.abs() > 0.1 {
                            rp.line_segment(
                                [Pos2::new(x0, cy), Pos2::new(x1, cy)],
                                Stroke::new(2.0_f32, bar_fill),
                            );
                        }
                    }

                    // Only visible rows can pick a key. Pick the nearest of overlapping diamonds.
                    let row_pointer = ptr_pos.filter(|&mp| row_rect.contains(mp)
                        && tracks_outer.contains(mp) && ui.clip_rect().contains(mp));
                    let hovered_kf = row_pointer.and_then(|mp| {
                        st.keyframes.iter().enumerate()
                            .map(|(ki,k)| (ki, mp.distance(Pos2::new(t_to_x(k.t), cy))))
                            .filter(|&(_,dist)| dist <= 8.5)
                            .min_by(|a,b| a.1.total_cmp(&b.1))
                            .map(|(ki,_)| ki)
                    });

                    for (ki, kf) in st.keyframes.iter().enumerate() {
                        let kx = t_to_x(kf.t);
                        let on_cur = (kf.t - cur_t_norm).abs() <= 0.5 / total_f;
                        let is_hov = hovered_kf == Some(ki);
                        let is_kf_sel = selected_keyframes.contains(&(i, ki));
                        let d_col = if is_kf_sel {
                            Color32::from_rgb(0xf9, 0x73, 0x16)
                        } else if on_cur || is_hov {
                            Color32::from_rgb(0xfa, 0xcc, 0x15)
                        } else if is_sel {
                            Color32::from_rgb(0x38, 0xbd, 0xf8)
                        } else {
                            Color32::from_rgb(0xe2, 0xe8, 0xf0)
                        };
                        let r = if is_kf_sel {
                            7.2_f32
                        } else if is_hov || on_cur {
                            6.4_f32
                        } else {
                            5.4_f32
                        };
                        let border_stroke = if is_kf_sel {
                            Stroke::new(1.8_f32, Color32::WHITE)
                        } else {
                            Stroke::new(1.1_f32, Color32::from_rgb(0x0f, 0x17, 0x2a))
                        };
                        draw_diamond(&rp, Pos2::new(kx, cy), r, d_col, border_stroke);
                        if is_kf_sel || is_hov {
                            let kf_f = (kf.t * total_f).round() as u32;
                            let sgn = if kf.angle_deg > 0.05 { "+" } else { "" };
                            let tag = format!("F{kf_f} {sgn}{:.0}°", kf.angle_deg);
                            let tx = (kx + 11.0).min(lane_x_max - 60.0);
                            rp.text(
                                Pos2::new(tx, cy),
                                Align2::LEFT_CENTER,
                                tag,
                                FontId::proportional(11.5),
                                if is_kf_sel {
                                    Color32::from_rgb(0xfd, 0xba, 0x74)
                                } else {
                                    Color32::from_rgb(0xfe, 0xf0, 0x8a)
                                },
                            );
                        }
                    }

                    if hovered_kf.is_some() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }

                    // Right-click directly on any keyframe diamond deletes it immediately!
                    if secondary_clicked {
                        if let Some(ki) = hovered_kf {
                            result.delete_specific_keyframe = Some((i, ki));
                        }
                    }

                    // Start interaction on this row
                    if primary_pressed && cam.timeline_drag.is_none() {
                        if let Some(mp) = row_pointer {
                            {
                                if lbl_rect.contains(mp) {
                                    result.select_step = Some(i);
                                } else if let Some(ki) = hovered_kf {
                                    result.select_step = Some(i);
                                    result.select_keyframe = Some((i, ki, shift_mod || ctrl_mod));
                                    cam.timeline_drag = Some(TimelineDrag::MoveKeyframe {
                                        step_idx: i,
                                        kf_idx: ki,
                                        grab_x: mp.x,
                                        start_t: st.keyframes[ki].t,
                                        pushed_undo: false,
                                    });
                                } else if over_span {
                                    result.select_step = Some(i);
                                    result.clear_keyframe_selection = true;
                                    cam.timeline_drag = Some(TimelineDrag::ShiftTrack {
                                        step_idx: i,
                                        last_snapped_t: x_to_snapped_t(mp.x),
                                        pushed_undo: false,
                                    });
                                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                                } else if mp.x >= lane_x_min - 6.0 {
                                    result.select_step = Some(i);
                                    result.clear_keyframe_selection = true;
                                    cam.timeline_drag = Some(TimelineDrag::ScrubPlayhead);
                                    *fold_animating = false;
                                    *fold_progress = x_to_snapped_t(mp.x) * 2.0;
                                    result.master_timeline_interacted = true;
                                }
                            }
                        }
                    }

                    let _ = row_resp.on_hover_text(
                        "Clic en rombo: seleccionar clave (Shift+Clic multiselección) · Arrastrar: mover · Supr o Clic derecho en rombo: borrar clave",
                    );
                }
            });

        // Process active Dope Sheet drag across frames
        if let Some(td) = cam.timeline_drag {
            if primary_down {
                if let Some(mp) = ptr_pos {
                    let snapped_t = x_to_snapped_t(mp.x);
                    match td {
                        TimelineDrag::ScrubPlayhead => {
                            *fold_animating = false;
                            *fold_progress = snapped_t * 2.0;
                            result.master_timeline_interacted = true;
                            ui.ctx().request_repaint();
                        }
                        TimelineDrag::MoveKeyframe {
                            step_idx,
                            kf_idx,
                            grab_x,
                            start_t,
                            pushed_undo,
                        } => {
                            if let Some(st) = fold_steps.get(step_idx) {
                                if let Some(t) = dragged_key_time(&st.keyframes, kf_idx, total_f,
                                    start_t, mp.x - grab_x, lane_w, pushed_undo)
                                {
                                    if !pushed_undo {
                                        result.fold_edit_started = true;
                                        result.before_drag_progress = Some(*fold_progress);
                                    }
                                    result.move_keyframe_time = Some((step_idx, kf_idx, t));
                                    *fold_animating = false;
                                    *fold_progress = t * 2.0;
                                    cam.timeline_drag = Some(TimelineDrag::MoveKeyframe {
                                        step_idx, kf_idx, grab_x, start_t, pushed_undo: true,
                                    });
                                    ui.ctx().request_repaint();
                                }
                                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                            }
                        }
                        TimelineDrag::ShiftTrack {
                            step_idx,
                            last_snapped_t,
                            pushed_undo,
                        } => {
                            let Some(keys) = fold_steps.get(step_idx).map(|s| &s.keyframes) else {
                                cam.timeline_drag = None;
                                return result;
                            };
                            let dt = shift_delta(keys, snapped_t - last_snapped_t, total_f);
                            if dt.abs() >= (0.5 / total_f) {
                                if !pushed_undo {
                                    result.fold_edit_started = true;
                                }
                                result.shift_track_time = Some((step_idx, dt));
                                cam.timeline_drag = Some(TimelineDrag::ShiftTrack {
                                    step_idx,
                                    last_snapped_t: last_snapped_t + dt,
                                    pushed_undo: true,
                                });
                                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                }
            }
            if primary_released || !primary_down {
                // Clicking a keyframe diamond without dragging jumps the playhead directly to that keyframe!
                if let TimelineDrag::MoveKeyframe {
                    step_idx,
                    kf_idx,
                    pushed_undo: false,
                    ..
                } = td
                {
                    if let Some(kf) = fold_steps.get(step_idx).and_then(|s| s.keyframes.get(kf_idx)) {
                        *fold_animating = false;
                        *fold_progress = (kf.t * 2.0).clamp(0.0, 2.0);
                        result.master_timeline_interacted = true;
                    }
                }
                cam.timeline_drag = None;
            }
        }

        // Draw vertical Playhead Needle across ruler + all tracks
        let ph_x = t_to_x(cur_t_norm);
        let ph_col = Color32::from_rgb(0x38, 0xbd, 0xf8);
        dp.line_segment(
            [Pos2::new(ph_x, dope_rect.min.y), Pos2::new(ph_x, dope_rect.max.y)],
            Stroke::new(1.8_f32, ph_col),
        );
        let head_pts = vec![
            Pos2::new(ph_x - 5.0, dope_rect.min.y),
            Pos2::new(ph_x + 5.0, dope_rect.min.y),
            Pos2::new(ph_x + 5.0, dope_rect.min.y + 8.0),
            Pos2::new(ph_x, dope_rect.min.y + 13.0),
            Pos2::new(ph_x - 5.0, dope_rect.min.y + 8.0),
        ];
        dp.add(egui::Shape::convex_polygon(head_pts, ph_col, Stroke::NONE));
    } else if !ui.ctx().input(|i| i.pointer.primary_down()) {
        cam.timeline_drag = None;
    }

    // 5c. Master Transport & Frame Scrubber Bar (always at bottom)
    let (bar_rect, _) =
        ui.allocate_exact_size(egui::vec2(total_avail.x, master_bar_height), egui::Sense::hover());
    ui.painter().rect_filled(bar_rect, 0.0, bar_bg);
    ui.painter().line_segment(
        [bar_rect.left_top(), bar_rect.right_top()],
        Stroke::new(1.0_f32, bar_border),
    );

    let inner_rect = Rect::from_min_size(bar_rect.min + egui::vec2(10.0, 6.0),
        egui::vec2(bar_rect.width() - 20.0, 32.0));
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar_ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);

    if has_steps && step_btn(&mut bar_ui, "|◀", "Ir al fotograma 0 (inicio)", true) {
        *fold_animating = false;
        *fold_progress = 0.0;
        result.master_timeline_interacted = true;
    }

    let play_active = *fold_animating;
    let play_btn = egui::Button::new(
        RichText::new(if play_active { "⏸" } else { "▶" })
            .size(12.5)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(if play_active {
        Color32::from_rgb(0x02, 0x84, 0xc7)
    } else {
        Color32::from_rgb(0x33, 0x41, 0x55)
    })
    .corner_radius(5.0)
    .min_size(egui::vec2(28.0, 26.0));
    if bar_ui
        .add(play_btn)
        .on_hover_text(if play_active {
            "Pausar animación"
        } else {
            "Reproducir animación de fotogramas clave"
        })
        .clicked()
    {
        *fold_animating = !*fold_animating;
        result.master_timeline_interacted = true;
        if *fold_animating && *fold_progress >= (max_anim_progress - 0.005).max(0.05) {
            *fold_progress = 0.0;
            *fold_anim_dir = 1.0;
        }
    }

    bar_ui.label(
        RichText::new(if narrow && !has_steps { "Mont." } else if has_steps { "Fotograma" } else { "Montaje" })
            .size(13.0)
            .strong()
            .color(bar_muted),
    );

    if has_steps {
        let mut f_val = ((cur_t_norm * total_f).round() as u32).min(*total_frames) as f64;
        let max_f = *total_frames as f64;
        let right_controls_w = if narrow { 1.0 } else { 182.0 };
        let slider_w = (bar_ui.available_width() - right_controls_w).max(44.0);
        bar_ui.spacing_mut().slider_width = slider_w;
        let sl_resp = bar_ui
            .add(
                egui::Slider::new(&mut f_val, 0.0..=max_f)
                    .step_by(1.0)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .on_hover_text("Avanza o retrocede por los fotogramas para solapar dobleces y fijar claves");
        if sl_resp.changed() || sl_resp.dragged() {
            *fold_animating = false;
            *fold_progress = ((f_val / max_f) * 2.0).clamp(0.0, 2.0);
            result.master_timeline_interacted = true;
        }
    } else {
        if step_btn(&mut bar_ui, "-5°", "Retroceder 5°", true) {
            *fold_animating = false;
            let deg = ((*fold_progress * 90.0 / 5.0).round() * 5.0 - 5.0).clamp(0.0, 180.0);
            *fold_progress = deg / 90.0;
            result.master_timeline_interacted = true;
        }
        let right_controls_w = if narrow { 83.0 } else { 218.0 };
        let slider_w = (bar_ui.available_width() - right_controls_w).max(44.0);
        bar_ui.spacing_mut().slider_width = slider_w;
        let mut deg_val = (*fold_progress * 90.0).clamp(0.0, 180.0);
        let mut slider = egui::Slider::new(&mut deg_val, 0.0..=180.0)
            .show_value(false)
            .trailing_fill(true);
        if *fold_step_5deg {
            slider = slider.step_by(5.0);
        }
        let slider_resp = bar_ui.add(slider);
        if slider_resp.changed() || slider_resp.dragged() {
            *fold_animating = false;
            if *fold_step_5deg {
                deg_val = (deg_val / 5.0).round() * 5.0;
            }
            *fold_progress = (deg_val / 90.0).clamp(0.0, 2.0);
            result.master_timeline_interacted = true;
        }
        if step_btn(&mut bar_ui, "+5°", "Avanzar 5°", true) {
            *fold_animating = false;
            let deg = ((*fold_progress * 90.0 / 5.0).round() * 5.0 + 5.0).clamp(0.0, 180.0);
            *fold_progress = deg / 90.0;
            result.master_timeline_interacted = true;
        }
        let btn_90_master = egui::Button::new(RichText::new("90°").size(12.5).strong().color(Color32::WHITE))
            .fill(if (*fold_progress - 1.0).abs() < 0.01 {
                Color32::from_rgb(0x02, 0x84, 0xc7)
            } else {
                Color32::from_rgb(0x33, 0x41, 0x55)
            })
            .corner_radius(4.0)
            .min_size(egui::vec2(36.0, 28.0));
        if bar_ui
            .add(btn_90_master)
            .on_hover_text("Girar 90° de una vez")
            .clicked()
        {
            *fold_animating = false;
            *fold_progress = 1.0;
            result.master_timeline_interacted = true;
        }
    }

    if narrow {
        bar_ui = ui.new_child(egui::UiBuilder::new().id_salt("transport_bottom")
            .max_rect(inner_rect.translate(egui::vec2(0.0, 34.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)));
        bar_ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
    }
    // 5° snap toggle
    let snap_btn = egui::Button::new(
        RichText::new("5°")
            .size(12.5)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(if *fold_step_5deg {
        Color32::from_rgb(0x02, 0x84, 0xc7)
    } else {
        Color32::from_rgb(0x33, 0x41, 0x55)
    })
    .corner_radius(4.0)
    .min_size(egui::vec2(30.0, 28.0));
    if bar_ui
        .add(snap_btn)
        .on_hover_text("Ajustar el gizmo 3D y el slider de 5° en 5°")
        .clicked()
    {
        *fold_step_5deg = !*fold_step_5deg;
    }

    bar_ui.visuals_mut().override_text_color = Some(bar_text);
    bar_ui
        .style_mut()
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    if has_steps {
        let mut cur_f_num = cur_frame_u32;
        let dv_cur = bar_ui
            .add_sized(
                egui::vec2(56.0, 28.0),
                egui::DragValue::new(&mut cur_f_num)
                    .range(0..=*total_frames)
                    .speed(1.0)
                    .prefix("F"),
            )
            .on_hover_text("Fotograma actual");
        if dv_cur.changed() {
            *fold_animating = false;
            *fold_progress = ((cur_f_num as f64 / total_f) * 2.0).clamp(0.0, 2.0);
            result.master_timeline_interacted = true;
        }
        bar_ui.label(RichText::new("/").size(13.0).color(bar_muted));
        let mut tot_f_num = *total_frames;
        let frames_response = bar_ui
            .add_sized(
                egui::vec2(54.0, 28.0),
                egui::DragValue::new(&mut tot_f_num)
                    .range(20..=600)
                    .speed(1.0)
                    .suffix("f"),
            )
            .on_hover_text("Duración total de la línea de tiempo en fotogramas");
        result.fold_edit_started |= edit_started(&frames_response);
        if frames_response.changed() {
            result.set_frames = Some(tot_f_num.clamp(20, 600));
        }
    } else {
        let mut manual_deg = (*fold_progress * 90.0).clamp(0.0, 180.0);
        let dv_resp = bar_ui
            .add_sized(
                egui::vec2(64.0, 28.0),
                egui::DragValue::new(&mut manual_deg)
                    .range(0.0..=180.0)
                    .speed(if *fold_step_5deg { 5.0 } else { 1.0 })
                    .max_decimals(0)
                    .suffix("°"),
            )
            .on_hover_text("Haz clic para escribir los grados (0° – 180°) o usa la rueda del ratón");
        if dv_resp.hovered() {
            let sy = bar_ui.input(|i| {
                if i.smooth_scroll_delta.y.abs() > 0.1 {
                    i.smooth_scroll_delta.y
                } else {
                    i.raw_scroll_delta.y
                }
            });
            if sy.abs() > 0.5 {
                let step = if *fold_step_5deg { 5.0 } else { 1.0 };
                let next = (manual_deg + if sy > 0.0 { step } else { -step }).clamp(0.0, 180.0);
                *fold_animating = false;
                *fold_progress = (next / 90.0).clamp(0.0, 2.0);
                result.master_timeline_interacted = true;
                bar_ui.ctx().request_repaint();
            }
        }
        if dv_resp.changed() {
            *fold_animating = false;
            *fold_progress = (manual_deg.clamp(0.0, 180.0) / 90.0).clamp(0.0, 2.0);
            result.master_timeline_interacted = true;
        }
    }

    if result.master_timeline_interacted && result.select_keyframe.is_none()
        && cam.timeline_drag.is_none() && !primary_release_on_key {
        result.clear_keyframe_selection = true;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_3d::Tri3D;

    #[test]
    fn key_drag_preserves_grab_offset_and_handles_reduced_duration() {
        let keys = [0.1, 0.11, 0.12].map(|t| FoldKeyframe { t, angle_deg: 0.0 });
        assert_eq!(dragged_key_time(&keys, 1, 600., 0.11, 0., 300., false), None);
        assert_eq!(dragged_key_time(&keys, 1, 20., 0.11, 50., 300., false), None);
        assert_eq!(dragged_key_time(&keys, 1, 600., 0.11, 50., 300., false), Some(71.0/600.));
        assert_eq!(shift_delta(&keys, -0.5, 100.), -0.1);
        assert_eq!(shift_delta(&keys, 1.0, 100.), 0.88);
        assert_eq!(shift_delta(&keys, 0.154, 100.), 0.15);
        assert_eq!(snap_gizmo_angle(89.1, false, false, false), 90.);
        assert_eq!(snap_gizmo_angle(89.1, false, false, true), 89.1);
        assert_eq!(snap_gizmo_angle(-47.9, false, true, true), -50.);
    }

    fn render_tracks(ctx: &egui::Context, cam: &mut Camera3D, width: f32, tracks: usize,
                     progress: &mut f64, events: Vec<egui::Event>) -> (Viewport3DResult, egui::FullOutput) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 550.))),
            events, ..Default::default()
        };
        let steps = vec![FoldStepUi {
            label: "BASE".into(), canonical_face_id: Some(0), child_face_id: Some(0),
            current_angle_deg: 0., keyframes: vec![
                FoldKeyframe { t:0.20, angle_deg:0. }, FoldKeyframe { t:0.70, angle_deg:90. },
            ],
        }; tracks];
        let mut result = Viewport3DResult::default();
        let mut total = 100;
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let mut studio = StudioControls3D::default();
                result = show_3d_viewport(ui, cam, &FoldedMesh3D::default(), progress,
                    &mut false, &mut 1.0, &mut false, &mut total, 2.0, &steps,
                    Some(0), &[], true, false, NumberedFoldsUi::default(), false, false, &mut studio, None, None, None, None, None);
            });
        });
        (result, out)
    }

    #[test]
    fn controls_are_visible_in_split_and_full_viewports() {
        for width in [258., 360., 390., 460., 640., 740., 990.] {
            for tracks in [0, 1, 5] {
                let (_, out) = render_tracks(&egui::Context::default(), &mut Camera3D::default(),
                    width, tracks, &mut 0., vec![]);
                let mut found = Vec::new();
                for shape in out.shapes {
                    if let egui::Shape::Text(txt) = shape.shape {
                        let label = txt.galley.text();
                        if matches!(label, "90°" | "×" | "Borrar clave" | "+Clave F0" | "0° aquí" | "5°" | "100f") {
                            let end = txt.pos + txt.galley.size();
                            assert!(end.x <= width && end.y <= 550., "width={width} tracks={tracks} {label} at {end:?}");
                            found.push(label.to_owned());
                        }
                    }
                }
                assert!(found.iter().any(|t| t=="90°"), "{width}: {found:?}");
                if tracks > 0 {
                    for expected in ["×", "Borrar clave", "+Clave F0", "0° aquí"] {
                        assert!(found.iter().any(|t| t==expected), "{width}: {found:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn pressing_edge_of_diamond_selects_without_moving_or_starting_undo() {
        let ctx = egui::Context::default();
        let mut cam = Camera3D::default();
        let mut p = 0.0;
        let pos = Pos2::new(174. + (900. - 16. - 174.) * 0.2 + 7., 550. - 44. - 58. + 24. + 14.);
        let click = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        render_tracks(&ctx, &mut cam, 900., 1, &mut p, vec![]);
        let (down, _) = render_tracks(&ctx, &mut cam, 900., 1, &mut p, vec![egui::Event::PointerMoved(pos),click(true)]);
        assert_eq!(down.select_keyframe, Some((0,0,false)));
        assert!(!down.fold_edit_started && down.move_keyframe_time.is_none());
        let (up, _) = render_tracks(&ctx, &mut cam, 900., 1, &mut p, vec![click(false)]);
        assert_eq!(p, 0.4);
        assert!(!up.clear_keyframe_selection);
    }

    #[test]
    fn camera_3d_zoom_pins_pointer_and_pan_centers_it_without_scaling() {
        let mut mesh = FoldedMesh3D::default();
        // Flat panel on Z = 10 spanning X: [-200..200], Y: [-200..200]
        mesh.tris.push(Tri3D {
            a: Vec3::new(-200.0, -200.0, 10.0),
            b: Vec3::new(200.0, -200.0, 10.0),
            c: Vec3::new(200.0, 200.0, 10.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            na: Vec3::new(0.0, 0.0, 1.0),
            nb: Vec3::new(0.0, 0.0, 1.0),
            nc: Vec3::new(0.0, 0.0, 1.0),
            color: [200, 160, 120],
            ao_a: 1.0,
            ao_b: 1.0,
            ao_c: 1.0,
            uv_a: [0.0, 0.0],
            uv_b: [1.0, 0.0],
            uv_c: [1.0, 1.0],
            board_uv_a: [-200.0, -200.0],
            board_uv_b: [200.0, -200.0],
            board_uv_c: [200.0, 200.0],
            is_base: true,
            is_exterior: false,
            is_edge: false,
            face_id: 0,
        });
        mesh.tris.push(Tri3D {
            a: Vec3::new(-200.0, -200.0, 10.0),
            b: Vec3::new(200.0, 200.0, 10.0),
            c: Vec3::new(-200.0, 200.0, 10.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            na: Vec3::new(0.0, 0.0, 1.0),
            nb: Vec3::new(0.0, 0.0, 1.0),
            nc: Vec3::new(0.0, 0.0, 1.0),
            color: [200, 160, 120],
            ao_a: 1.0,
            ao_b: 1.0,
            ao_c: 1.0,
            uv_a: [0.0, 0.0],
            uv_b: [1.0, 1.0],
            uv_c: [0.0, 1.0],
            board_uv_a: [-200.0, -200.0],
            board_uv_b: [200.0, 200.0],
            board_uv_c: [-200.0, 200.0],
            is_base: true,
            is_exterior: false,
            is_edge: false,
            face_id: 0,
        });

        let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1000.0, 700.0));
        let focus_pt = Vec3::new(80.0, 60.0, 10.0);

        for ortho in [false, true] {
            let mut cam = Camera3D {
                orthographic: ortho,
                last_viewport_rect: Some(rect),
                distance: 400.0,
                target: Vec3::ZERO,
                ..Camera3D::default()
            };
            let (eye0, r0, u0, f0) = cam.basis();
            let (sp_before, _) = cam.project(focus_pt, rect, eye0, r0, u0, f0).unwrap();
            let dist_target_before = (cam.target - focus_pt).len();

            cam.zoom_at_screen_pos(sp_before, &mesh, 1.0 / 1.55);

            let (eye1, r1, u1, f1) = cam.basis();
            let (sp_after, _) = cam.project(focus_pt, rect, eye1, r1, u1, f1).unwrap();
            let dist_target_after = (cam.target - focus_pt).len();

            assert!(
                sp_before.distance(sp_after) < 1.0,
                "3D point under mouse must stay pinned on screen after Z-zoom (ortho={ortho}): before={sp_before:?}, after={sp_after:?}"
            );
            assert!(
                dist_target_after < dist_target_before,
                "Camera target must move closer to the pointed 3D zone (ortho={ortho})"
            );

            let distance = cam.distance;
            let (_, depth) = cam.project(focus_pt, rect, eye1, r1, u1, f1).unwrap();
            cam.center_at_screen_pos(sp_after, &mesh);
            let (eye2, r2, u2, f2) = cam.basis();
            let (centered, new_depth) = cam.project(focus_pt, rect, eye2, r2, u2, f2).unwrap();
            assert!(centered.distance(rect.center()) < 0.01);
            assert!((depth - new_depth).abs() < 1e-6);
            assert_eq!(cam.distance, distance);
        }
    }

    #[test]
    fn left_drag_orbits_3d_camera_with_studio_panel_open() {
        let ctx = egui::Context::default();
        let mut cam = Camera3D::default();
        let start_yaw = cam.yaw;
        let start_pitch = cam.pitch;
        let mut studio = StudioControls3D { panel_open: true, ..Default::default() };
        let mut total = 100;
        let mut progress = 0.0;
        let mut run_frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let _ = show_3d_viewport(
                        ui, &mut cam, &FoldedMesh3D::default(), &mut progress,
                        &mut false, &mut 1.0, &mut false, &mut total, 2.0, &[],
                        None, &[], false, false, NumberedFoldsUi::default(), false, false, &mut studio,
                        None, None, None, None, None,
                    );
                });
            });
        };
        let p0 = Pos2::new(560.0, 360.0);
        let p1 = Pos2::new(640.0, 410.0);
        run_frame(vec![egui::Event::PointerMoved(p0)]);
        run_frame(vec![egui::Event::PointerButton {
            pos: p0, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE,
        }]);
        run_frame(vec![egui::Event::PointerMoved(p1)]);
        run_frame(vec![egui::Event::PointerButton {
            pos: p1, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!((cam.yaw - start_yaw).abs() > 0.1, "Left drag must orbit yaw (was {start_yaw}, now {})", cam.yaw);
        assert!((cam.pitch - start_pitch).abs() > 0.1, "Left drag must orbit pitch (was {start_pitch}, now {})", cam.pitch);
    }
}
