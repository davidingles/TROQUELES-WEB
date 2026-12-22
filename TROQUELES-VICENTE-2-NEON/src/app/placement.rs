use super::*;
use crate::fold_3d::{ObjectPose, Vec3};

impl CadApp {
    pub(super) fn start_placement(&mut self) {
        self.fold_animating = false;
        self.picking_support = false;
        self.picking_base = false;
        self.fold_pick_mode = FoldPickMode::None;
        self.cam_3d.gizmo_drag = None;
        self.cam_3d.placing = true;
        self.selected_object = None;
    }

    pub(super) fn end_placement(&mut self) {
        self.cam_3d.placing = false;
        self.cam_3d.object_drag = None;
        self.selected_object = None;
    }

    pub(super) fn select_object(&mut self, fid: usize) {
        self.selected_object = fold_3d::object_roots(&self.planar).get(fid)
            .map(|&id| self.planar.faces[id].centroid);
    }

    fn pose(&self, anchor: Vec2) -> ObjectPose {
        self.placements.iter().find(|p| p.anchor.dist(anchor) < 1e-5)
            .copied().unwrap_or_else(|| ObjectPose::new(anchor))
    }

    fn set_pose(&mut self, pose: ObjectPose, start: bool) {
        if start { self.push_fold_undo(); }
        self.placements.retain(|p| p.anchor.dist(pose.anchor) >= 1e-5);
        if pose != ObjectPose::new(pose.anchor) {
            self.placements.push(pose);
        }
    }

    pub(super) fn drag_object(&mut self, fid: usize, delta: Vec3, angle: f64, first: bool) {
        if first { self.select_object(fid); }
        let Some(anchor) = self.selected_object else {return};
        let mut pose = self.pose(anchor);
        for (v,d) in pose.offset.iter_mut().zip([delta.x,delta.y,delta.z]) { *v += d; }
        pose.degrees[2] += angle;
        self.set_pose(pose, first);
    }

    pub(super) fn draw_object_selection(ui: &egui::Ui, selected: Option<Vec2>, cam: &Camera3D, planar: &PlanarGraph, mesh: &FoldedMesh3D) {
        let Some(anchor) = selected else { return };
        let Some(rect) = cam.last_viewport_rect else {return};
        let roots = fold_3d::object_roots(planar);
        let (eye,right,up,forward) = cam.basis();
        let mut bounds = Rect::NOTHING;
        for t in &mesh.tris {
            if roots.get(t.face_id).is_none_or(|&root| planar.faces[root].centroid != anchor) { continue; }
            for p in [t.a,t.b,t.c] {
                if let Some((pos,_)) = cam.project(p,rect,eye,right,up,forward) {
                    bounds.extend_with(pos);
                }
            }
        }
        if bounds.is_positive() {
            let paint = ui.painter_at(rect);
            let c = Color32::from_rgb(0,195,255);
            let frame = bounds.expand(5.);
            paint.rect_stroke(frame,4.,Stroke::new(1.5,c),egui::StrokeKind::Outside);
            for p in [frame.left_top(),frame.left_bottom(),frame.right_top(),frame.right_bottom()] {
                paint.circle_filled(p,3.,c);
            }
        }
    }

    pub(super) fn show_placement(&mut self, ctx: &egui::Context) {
        if !self.cam_3d.placing {return;}
        let roots = fold_3d::object_roots(&self.planar);
        let pieces:Vec<_> = self.planar.faces.iter().filter(|f| !f.is_hole && roots[f.id]==f.id)
            .map(|f| f.centroid).collect();
        if self.selected_object.is_some_and(|p| !pieces.contains(&p)) { self.selected_object=None; }
        let mut open = true;
        let mut done = false;
        egui::Window::new("Colocar 3D").open(&mut open).resizable(false)
            .default_pos(egui::pos2(265.,195.)).show(ctx,|ui|{
            ui.set_width(300.);
            ui.label("Arrastra la pieza para moverla. Mayús + arrastre gira sobre Z. Arrastra el fondo para orbitar.");
            ui.separator();
            let index = pieces.iter().position(|p| Some(*p)==self.selected_object);
            egui::ComboBox::from_id_salt("object_3d").selected_text(index.map_or_else(||"Selecciona una pieza".into(),|i|format!("Pieza {} de {}",i+1,pieces.len()))).show_ui(ui,|ui|{
                for (i,p) in pieces.iter().enumerate() {
                    ui.selectable_value(&mut self.selected_object,Some(*p),format!("Pieza {}",i+1));
                }
            });
            if let Some(anchor)=self.selected_object {
                let mut pose=self.pose(anchor);
                let mut start=false;
                ui.push_id(index, |ui| {
                    for (label,values) in [("Desplazamiento (mm)", &mut pose.offset),("Giro (°)", &mut pose.degrees)] {
                        ui.label(label);
                        ui.horizontal(|ui|{
                            for (axis,value) in ["X","Y","Z"].into_iter().zip(values) {
                                ui.label(axis);
                                let response=ui.add_sized([68.,22.],crate::numeric::drag(value, f64::MIN..=f64::MAX, 0.5, |d| d.speed(0.5).max_decimals(3)));
                                start |= viewport_3d::edit_started(&response);
                            }
                        });
                    }
                });
                ui.horizontal(|ui|{
                    if ui.button("Voltear X").clicked(){pose.degrees[0]+=180.; start=true;}
                    if ui.button("Voltear Y").clicked(){pose.degrees[1]+=180.; start=true;}
                    if ui.button("Restablecer").clicked(){pose=ObjectPose::new(anchor); start=true;}
                });
                if pose != self.pose(anchor) {
                    self.set_pose(pose,start);
                    ctx.request_repaint();
                }
            }
            ui.separator();
            ui.horizontal(|ui|{
                done=ui.button("Fijar posición").clicked();
                if ui.button("Encuadrar").clicked(){self.cam_3d.auto_fitted=false;}
            });
            ui.weak("La posición se guarda en el proyecto y se incluye en GLB, web y Blender.");
        });
        if !open || done { self.end_placement(); }
    }
}
