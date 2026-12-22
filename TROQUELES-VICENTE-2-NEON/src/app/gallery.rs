use super::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Hash, serde::Serialize, serde::Deserialize)]
pub struct Render {
    pub name: String,
    #[serde(with = "jpeg")]
    pub bytes: Arc<[u8]>,
}

// JPEG is already compressed. Embed the exact export, without re-encoding it.
mod jpeg {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::sync::Arc;
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<[u8]>, D::Error> {
        let bytes = STANDARD
            .decode(String::deserialize(d)?)
            .map_err(D::Error::custom)?;
        let (w, h) =
            image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg)
                .into_dimensions()
                .map_err(D::Error::custom)?;
        if w == 0 || h == 0 || w > 3840 || h > 3840 {
            return Err(D::Error::custom("Dimensiones de JPG no válidas"));
        }
        Ok(bytes.into())
    }
}

#[derive(Default)]
pub(super) struct Gallery {
    pub images: Vec<Render>,
    open: bool,
    index: usize,
    preview: Option<egui::TextureHandle>,
    thumbnails: Vec<Option<egui::TextureHandle>>,
    reveal: bool,
    delete: bool,
    message: String,
}

impl Gallery {
    pub fn add(&mut self, name: String, bytes: Vec<u8>) {
        self.images.push(Render {
            name,
            bytes: bytes.into(),
        });
        self.select(self.images.len() - 1);
        self.message.clear();
    }

    fn select(&mut self, index: usize) {
        self.index = index;
        self.reveal = true;
        self.preview = None;
        self.delete = false;
    }

    fn remove(&mut self) {
        self.images.remove(self.index);
        if self.index < self.thumbnails.len() {
            self.thumbnails.remove(self.index);
        }
        self.message.clear();
        self.select(self.index.min(self.images.len().saturating_sub(1)));
    }

    pub fn card(&mut self, ui: &mut egui::Ui, bg: Color32, text: Color32, hover: Color32) {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(80., 60.), egui::Sense::click());
        let p = ui.painter();
        let accent = Color32::from_rgb(28, 186, 164);
        p.rect_filled(rect, 8., if r.hovered() || self.open { hover } else { bg });
        let stroke = Stroke::new(1.5_f32, accent);
        p.rect_stroke(rect, 8., stroke, egui::StrokeKind::Inside);
        let frame = Rect::from_center_size(
            rect.center_top() + egui::vec2(0., 23.),
            egui::vec2(31., 21.),
        );
        p.rect_stroke(
            frame.translate(egui::vec2(4., -4.)),
            3.,
            stroke,
            egui::StrokeKind::Inside,
        );
        p.rect_filled(frame, 3., bg);
        p.rect_stroke(frame, 3., stroke, egui::StrokeKind::Inside);
        let origin = frame.left_bottom();
        p.circle_filled(origin + egui::vec2(8., -14.), 2.3, accent);
        p.add(egui::Shape::line(
            vec![
                origin + egui::vec2(2., -3.),
                origin + egui::vec2(10., -9.),
                origin + egui::vec2(15., -5.),
                origin + egui::vec2(22., -14.),
                origin + egui::vec2(29., -4.),
            ],
            stroke,
        ));
        p.text(
            rect.center_bottom() - egui::vec2(0., 11.),
            Align2::CENTER_CENTER,
            "Galería",
            FontId::proportional(12.5),
            text,
        );
        if r.on_hover_text("Ver los JPG del proyecto o generar tres vistas 3D")
            .clicked()
        {
            self.open = !self.open;
        }
    }

    fn texture(ctx: &egui::Context, img: &Render, max: u32) -> Option<egui::TextureHandle> {
        let decoded =
            image::load_from_memory_with_format(&img.bytes, image::ImageFormat::Jpeg).ok()?;
        let image = if decoded.width().max(decoded.height()) > max {
            decoded.thumbnail(max, max)
        } else {
            decoded
        };
        let rgb = image.to_rgb8();
        let pixels =
            egui::ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], rgb.as_raw());
        Some(ctx.load_texture("gallery-preview", pixels, egui::TextureOptions::LINEAR))
    }

    fn strip(&mut self, ui: &mut egui::Ui) {
        let reveal = std::mem::take(&mut self.reveal);
        self.thumbnails.resize_with(self.images.len(), || None);
        // Upload at most one visible thumbnail per frame. The full JPEG is
        // decoded at viewing size only for the selected image.
        let mut loaded = false;
        egui::ScrollArea::horizontal()
            .id_salt("shots")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..self.images.len() {
                        let (r, response) =
                            ui.allocate_exact_size(egui::vec2(102., 68.), egui::Sense::click());
                        if reveal && i == self.index {
                            ui.scroll_to_rect(r, None);
                        }
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        if self.thumbnails[i].is_none() && !loaded {
                            self.thumbnails[i] = Self::texture(ui.ctx(), &self.images[i], 192);
                            loaded = true;
                            ui.ctx().request_repaint();
                        }
                        if response.on_hover_text(&self.images[i].name).clicked() {
                            self.select(i);
                        }
                        let p = ui.painter();
                        p.rect_filled(r, 5., ui.visuals().extreme_bg_color);
                        if let Some(texture) = &self.thumbnails[i] {
                            let size = texture.size_vec2();
                            let scale = (96. / size.x).min(62. / size.y);
                            p.image(
                                texture.id(),
                                Rect::from_center_size(r.center(), size * scale),
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                Color32::WHITE,
                            );
                        }
                        if i == self.index {
                            p.rect_stroke(
                                r,
                                5.,
                                Stroke::new(2_f32, Color32::from_rgb(28, 186, 164)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                });
            });
    }

    fn show(&mut self, ctx: &egui::Context, id: usize) -> (bool, bool) {
        let mut open = self.open;
        let mut generate = false;
        let mut export = false;
        let window = egui::Window::new("Galería")
            .id(egui::Id::new(("gallery", id)))
            .open(&mut open)
            .default_size([760., 580.])
            .min_width(400.);
        window.show(ctx, |ui| self.contents(ui, ctx, &mut generate, &mut export));
        self.open = open;
        if !open {
            self.preview = None;
            self.delete = false;
        }
        (generate, export)
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        generate: &mut bool,
        export: &mut bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            let tip =
                "Orienta el frente hacia ti. Las vistas serán ligeramente elevadas y en ángulo.";
            *generate = ui.button("Generar 3 vistas").on_hover_text(tip).clicked();
            ui.label("Frontal · Lateral · Trasera");
            ui.separator();
            ui.label(format!("{} imágenes", self.images.len()));
        });
        ui.weak("La vista actual marca el frente. Ctrl+S guarda la galería en el proyecto.");
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.separator();
        if self.images.is_empty() {
            ui.label("Los renders que guardes en JPG también aparecerán aquí.");
            return;
        }
        self.controls(ui, export);
        self.preview_area(ui, ctx);
    }
    fn controls(&mut self, ui: &mut egui::Ui, export: &mut bool) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("‹").clicked() {
                self.select((self.index + self.images.len() - 1) % self.images.len());
            }
            if ui.button("›").clicked() {
                self.select((self.index + 1) % self.images.len());
            }
            let mut pick = self.index;
            egui::ComboBox::from_id_salt("images")
                .width(185.)
                .selected_text(format!(
                    "Imagen {} de {}",
                    self.index + 1,
                    self.images.len()
                ))
                .show_ui(ui, |ui| {
                    for (i, img) in self.images.iter().enumerate() {
                        ui.selectable_value(&mut pick, i, format!("{} · {}", i + 1, img.name));
                    }
                });
            if pick != self.index {
                self.select(pick);
            }
            *export = ui.button("Guardar JPG…").clicked();
            if self.delete {
                if ui.button("Confirmar borrado").clicked() {
                    self.remove();
                }
                if ui.button("Cancelar").clicked() {
                    self.delete = false;
                }
            } else if ui
                .button("Borrar")
                .on_hover_text("Quitar solo del proyecto")
                .clicked()
            {
                self.delete = true;
            }
        });
    }
    fn preview_area(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.images.is_empty() {
            return;
        }
        self.strip(ui);
        let Some(img) = self.images.get_mut(self.index) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label("Nombre");
            ui.add(
                egui::TextEdit::singleline(&mut img.name)
                    .desired_width(300.)
                    .char_limit(180),
            );
            ui.weak(format!("{:.0} KB", img.bytes.len() as f64 / 1024.));
        });
        if self.preview.is_none() {
            self.preview = Self::texture(ctx, img, ctx.input(|i| i.max_texture_side) as u32);
            if self.preview.is_none() {
                ui.label("No se puede leer esta imagen.");
            }
        }
        if let Some(texture) = &self.preview {
            let area = ui.available_size().max(egui::vec2(320., 180.));
            let size = texture.size_vec2();
            let scale = (area.x / size.x).min(area.y / size.y);
            let (rect, _) = ui.allocate_exact_size(area, egui::Sense::hover());
            ui.painter().image(
                texture.id(),
                Rect::from_center_size(rect.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

// Frame the actual projected vertices, leaving margin for perspective and shadows.
fn frame(cam: &mut Camera3D, mesh: &FoldedMesh3D, aspect: f64) {
    cam.target = mesh.center;
    cam.orthographic = false;
    let (_, right, up, forward) = cam.basis();
    let mut distance = 20.0_f64;
    for p in mesh.tris.iter().flat_map(|t| [t.a, t.b, t.c]) {
        let d = p - cam.target;
        let span = (d.dot(right).abs() / aspect).max(d.dot(up).abs());
        distance = distance.max(2.85 * span - d.dot(forward) + 5.);
    }
    cam.distance = distance;
    cam.auto_fitted = true;
}

impl CadApp {
    pub(super) fn show_gallery(&mut self, ctx: &egui::Context) {
        if !self.gallery.open {
            self.gallery.preview = None;
            return;
        }
        let (generate, export) = self.gallery.show(ctx, self.tab_number);
        if generate {
            self.gallery.message = match self.generate_views() {
                Ok(()) => "Tres vistas añadidas a la galería.".into(),
                Err(e) => e,
            };
        } else if export {
            if let Some(img) = self.gallery.images.get(self.gallery.index) {
                let name = img
                    .name
                    .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
                let name = if name.to_lowercase().ends_with(".jpg") {
                    name
                } else {
                    format!("{name}.jpg")
                };
                let dialog = rfd::FileDialog::new()
                    .set_title("Guardar imagen de la galería")
                    .set_file_name(name)
                    .add_filter("JPEG", &["jpg", "jpeg"]);
                if let Some(path) = self.folders.save(dialog) {
                    self.gallery.message = match std::fs::write(&path, &img.bytes) {
                        Ok(()) => "JPG guardado.".into(),
                        Err(e) => format!("No se pudo guardar el JPG: {e}"),
                    };
                }
            }
        }
    }

    pub(super) fn generate_views(&mut self) -> Result<(), String> {
        self.ensure_mesh_3d();
        if self.cached_mesh_3d.tris.is_empty() {
            return Err("Hace falta un troquel con caras cerradas.".into());
        }
        let mut photos = vec![];
        let mut cam = self.cam_3d.clone();
        let mut mesh = if self.pair.is_some() {
            FoldedMesh3D::default()
        } else {
            self.cached_mesh_3d.clone()
        };
        let (w, h) = if self.pair.is_some() {
            (2400, 1600)
        } else {
            (2000, 2000)
        };
        for (name, angle, elevation) in [
            ("Frontal", 18_f64, 16_f64),
            ("Lateral", 108., 20.),
            ("Trasera", 198., 16.),
        ] {
            cam.yaw = self.cam_3d.yaw + angle.to_radians();
            cam.pitch = elevation.to_radians();
            let mut key = self.mesh_3d_key;
            if let Some(pair) = &self.pair {
                // Keep both instances visible, even for the side shot.
                let mut active = FoldedMesh3D::default();
                let mut passive = FoldedMesh3D::default();
                (active.tris, passive.tris) = self
                    .cached_mesh_3d
                    .tris
                    .iter()
                    .cloned()
                    .partition(|t| t.face_id != usize::MAX);
                instances::update_bounds(&mut active);
                instances::update_bounds(&mut passive);
                let copy = pair.saved.editing_copy;
                let (a, b) = if copy {
                    (&passive, &active)
                } else {
                    (&active, &passive)
                };
                let shift = instances::separate(a, b, cam.basis().1);
                instances::join(&mut active, passive, copy, shift);
                mesh = active;
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                (key, cam.yaw.to_bits()).hash(&mut hash);
                key = hash.finish();
            }
            frame(&mut cam, &mesh, w as f64 / h as f64);
            let (bytes, _, _) = self.render_scene_jpg(Some((&cam, &mesh, key)), None, w, h)?;
            photos.push((name.to_owned(), bytes));
        }
        let first = self.gallery.images.len();
        for (name, bytes) in photos {
            self.gallery.add(name, bytes);
        }
        self.gallery.select(first);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn folded() -> CadApp {
        let mut app = CadApp::default();
        app.load_template_doc(
            templates::generate_tuck_box(&TuckBoxParams::default()),
            "Estuche",
        );
        app.view_mode = ViewMode::Mode3D;
        app.animation_cleared = false;
        app.fold_progress = 1.;
        app.light_canvas = true;
        app.ensure_mesh_3d();
        app
    }

    #[test]
    fn instances_keep_support_folds_and_history_after_switch_and_reload() {
        let mut app = folded();
        let before = app.doc.snapshot();
        let root = app.effective_support_face_id().unwrap();
        let count = app.cached_mesh_3d.tris.len();
        app.duplicate_3d();
        assert_eq!(app.cached_mesh_3d.tris.len(), 2 * count);
        let id = app
            .planar
            .faces
            .iter()
            .filter(|f| !f.is_hole && f.id != root)
            .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
            .unwrap()
            .id;
        app.set_support_face_by_id(id, None);
        app.fold_progress = 0.73;
        app.ensure_mesh_3d();
        assert_eq!(app.cached_mesh_3d.root_face_id, Some(id));
        let key = app.mesh_3d_key;
        app.switch_instance();
        assert_eq!(app.effective_support_face_id(), Some(root));
        assert_eq!(app.fold_progress, 1.);
        assert!(app.fold_undo_stack.is_empty());
        assert_ne!(app.mesh_3d_key, key);
        app.switch_instance();
        assert!(!app.fold_undo_stack.is_empty());
        assert_eq!(app.mesh_3d_key, key);
        assert_eq!(app.doc.snapshot(), before);
        let path = std::env::temp_dir().join(format!("pair-{}.json", std::process::id()));
        project::save(&path, &app.project()).unwrap();
        let saved = project::load(&path, 8192).unwrap();
        fs::remove_file(path).unwrap();
        let mut reopened = CadApp::default();
        reopened.restore_project(&egui::Context::default(), saved);
        reopened.ensure_mesh_3d();
        assert_eq!(reopened.fold_progress, 0.73);
        assert_eq!(reopened.effective_support_face_id(), Some(id));
        assert!(reopened
            .cached_mesh_3d
            .tris
            .iter()
            .any(|t| t.face_id == usize::MAX));
        reopened.switch_instance();
        assert_eq!(reopened.fold_progress, 1.);
        assert_eq!(reopened.effective_support_face_id(), Some(root));
    }

    #[test]
    fn gallery_three_gpu_views_and_jpeg_roundtrip() {
        let Some(renderer) = crate::photo_3d::tests::test_renderer() else {
            return;
        };
        let mut app = folded();
        app.photo_renderer_3d = Some(renderer);
        let bottom = app.planar.face_at_point(Vec2::new(67.5, -120.)).unwrap();
        app.set_support_face_by_id(bottom, None);
        app.cam_3d.yaw = -std::f64::consts::FRAC_PI_2;
        app.cam_3d.fit(&app.cached_mesh_3d);
        let (jpg, _, _) = app.render_scene_jpg(None, None, 640, 480).unwrap();
        app.gallery.add("Foto.jpg".into(), jpg.clone());
        app.duplicate_3d();
        let lid = app
            .cached_mesh_3d
            .hinges_3d
            .iter()
            .find(|h| h.mid_2d.dist(Vec2::new(-112.5, 90.)) < 0.1)
            .copied()
            .unwrap();
        app.preserve_instance_pose();
        app.animation_cleared = true;
        app.manual_fold_enabled = true;
        app.fold_pick_mode = FoldPickMode::ManualFold;
        app.handle_3d_hinge_pick(lid);
        assert!(app.apply_active_step_signed_angle(5.));
        app.ensure_mesh_3d();
        let angle = |app: &CadApp| {
            app.cached_mesh_3d
                .hinges_3d
                .iter()
                .find(|h| h.mid_2d == lid.mid_2d)
                .unwrap()
                .current_angle_deg
        };
        assert!((angle(&app) - 5.).abs() < 0.1);
        app.switch_instance();
        assert!((angle(&app) - 90.).abs() < 0.1);
        app.switch_instance();
        app.ensure_mesh_3d();
        let cam = app.cam_3d.clone();
        let key = app.mesh_3d_key;
        app.generate_views().unwrap();
        assert_eq!(app.mesh_3d_key, key);
        assert_eq!(app.cam_3d.yaw, cam.yaw);
        assert_eq!(app.gallery.images.len(), 4);
        for (i, img) in app.gallery.images.iter().enumerate().skip(1) {
            assert_ne!(img.bytes, app.gallery.images[i - 1].bytes);
            let image = image::load_from_memory(&img.bytes).unwrap();
            assert_eq!((image.width(), image.height()), (2400, 1600));
            if let Some(dir) = std::env::var_os("PHOTO3D_DUMP_DIR") {
                fs::create_dir_all(&dir).unwrap();
                image
                    .thumbnail(630, 420)
                    .save(std::path::Path::new(&dir).join(format!("gallery-{i}.png")))
                    .unwrap();
            }
        }
        app.gallery.images[1].name = "Frente del estuche".into();
        let path = std::env::temp_dir().join(format!("gallery-{}.json", std::process::id()));
        project::save(&path, &app.project()).unwrap();
        let saved = project::load(&path, 8192).unwrap();
        fs::remove_file(path).unwrap();
        let ctx = egui::Context::default();
        app.restore_project(&ctx, saved);
        assert_eq!(app.gallery.images[0].bytes.as_ref(), jpg.as_slice());
        assert_eq!(app.gallery.images[1].name, "Frente del estuche");
        assert!(!app.has_unsaved_changes());
        app.gallery.open = true;
        let _ = ctx.run(Default::default(), |ctx| app.show_gallery(ctx));
        assert!(app.gallery.preview.is_some());
        app.gallery.remove();
        assert!(app.has_unsaved_changes());
        assert_eq!(app.gallery.images.len(), 3);
        app.gallery.open = false;
        app.switch_instance();
        assert!((angle(&app) - 90.).abs() < 0.1);
        app.switch_instance();
        assert!((angle(&app) - 5.).abs() < 0.1);
    }
}
