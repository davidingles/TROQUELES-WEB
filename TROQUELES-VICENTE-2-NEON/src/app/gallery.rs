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
    pub(super) open: bool,
    index: usize,
    preview: Option<egui::TextureHandle>,
    thumbnails: Vec<Option<egui::TextureHandle>>,
    reveal: bool,
    undo_stack: Vec<(Vec<Render>, usize)>,
    redo_stack: Vec<(Vec<Render>, usize)>,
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

    fn push_undo(&mut self) {
        self.undo_stack.push((self.images.clone(), self.index));
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some((images, index)) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push((self.images.clone(), self.index));
        self.images = images;
        self.thumbnails.clear();
        let target = index.min(self.images.len().saturating_sub(1));
        self.select(target);
        self.message = "Acción deshecha en la galería.".into();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((images, index)) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push((self.images.clone(), self.index));
        self.images = images;
        self.thumbnails.clear();
        let target = index.min(self.images.len().saturating_sub(1));
        self.select(target);
        self.message = "Acción rehecha en la galería.".into();
        true
    }

    pub(super) fn handle_history_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.open || ctx.wants_keyboard_input() {
            return;
        }
        let redo = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
        });
        if redo {
            self.redo();
            return;
        }
        let undo = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        if undo {
            self.undo();
        }
    }

    fn select(&mut self, index: usize) {
        self.index = index;
        self.reveal = true;
        self.preview = None;
    }

    fn select_prev(&mut self) {
        if !self.images.is_empty() {
            self.select((self.index + self.images.len() - 1) % self.images.len());
        }
    }

    fn select_next(&mut self) {
        if !self.images.is_empty() {
            self.select((self.index + 1) % self.images.len());
        }
    }

    fn remove(&mut self) {
        if self.images.is_empty() {
            return;
        }
        self.push_undo();
        self.images.remove(self.index);
        if self.index < self.thumbnails.len() {
            self.thumbnails.remove(self.index);
        }
        self.message = "Imagen eliminada. Pulsa Ctrl+Z para deshacer.".into();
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
        if r.on_hover_text("Ver los JPG del proyecto o generar cuatro vistas 3D")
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
                            ui.allocate_exact_size(egui::vec2(116., 76.), egui::Sense::click());
                        if reveal && i == self.index {
                            ui.scroll_to_rect(r, None);
                        }
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        if self.thumbnails[i].is_none() && !loaded {
                            self.thumbnails[i] = Self::texture(ui.ctx(), &self.images[i], 220);
                            loaded = true;
                            ui.ctx().request_repaint();
                        }
                        if response.on_hover_text(&self.images[i].name).clicked() {
                            self.select(i);
                        }
                        let p = ui.painter();
                        let card_fill = if ui.visuals().dark_mode {
                            Color32::from_rgb(0x0b, 0x11, 0x1c)
                        } else {
                            Color32::from_rgb(0xe2, 0xe8, 0xf0)
                        };
                        p.rect_filled(r, 6., card_fill);
                        if let Some(texture) = &self.thumbnails[i] {
                            let size = texture.size_vec2();
                            let scale = (108. / size.x).min(68. / size.y);
                            p.image(
                                texture.id(),
                                Rect::from_center_size(r.center(), size * scale),
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                Color32::WHITE,
                            );
                        }
                        let stroke = if i == self.index {
                            Stroke::new(2.0_f32, Color32::from_rgb(249, 115, 22))
                        } else {
                            Stroke::new(
                                1.0_f32,
                                if ui.visuals().dark_mode {
                                    Color32::from_rgb(0x23, 0x32, 0x4a)
                                } else {
                                    Color32::from_rgb(0xc2, 0xc9, 0xd4)
                                },
                            )
                        };
                        p.rect_stroke(r, 6., stroke, egui::StrokeKind::Inside);
                    }
                });
            });
    }

    fn show(&mut self, ctx: &egui::Context, id: usize) -> GalleryAction {
        let mut open = self.open;
        let mut action = GalleryAction::None;

        self.handle_history_shortcuts(ctx);

        if open && self.images.len() > 1 && !ctx.wants_keyboard_input() {
            let (prev, next) = ctx.input_mut(|i| {
                let prev = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
                let next = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                (prev, next)
            });
            if prev {
                self.select_prev();
            } else if next {
                self.select_next();
            }
        }

        let dark = ctx.style().visuals.dark_mode;
        let window_bg = if dark {
            Color32::from_rgb(0x0f, 0x17, 0x24)
        } else {
            Color32::from_rgb(0xf1, 0xf5, 0xf9)
        };
        let border_orange = Color32::from_rgb(249, 115, 22);
        let header_orange = Color32::from_rgb(194, 65, 12);
        let frame = egui::Frame::window(&ctx.style())
            .fill(window_bg)
            .stroke(Stroke::new(2.0_f32, border_orange))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::ZERO);

        let window = egui::Window::new("Galería")
            .id(egui::Id::new(("gallery", id)))
            .title_bar(false)
            .collapsible(false)
            .frame(frame)
            .default_size([860., 660.])
            .min_width(540.);
        window.show(ctx, |ui| {
            // Cabecera naranja personalizada coherente con la app
            egui::Frame::NONE
                .fill(header_orange)
                .corner_radius(egui::CornerRadius {
                    nw: 8,
                    ne: 8,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let header_h = 24.0;
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), header_h),
                        egui::Sense::hover(),
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Galería",
                        FontId::proportional(17.5),
                        Color32::WHITE,
                    );
                    let close_rect = Rect::from_center_size(
                        Pos2::new(rect.right() - 12.0, rect.center().y),
                        egui::vec2(28.0, 28.0),
                    );
                    let close_resp = ui.interact(
                        close_rect,
                        ui.id().with("gallery_close"),
                        egui::Sense::click(),
                    );
                    if close_resp.hovered() {
                        ui.painter().rect_filled(
                            close_rect,
                            6.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 45),
                        );
                    }
                    let c = close_rect.center();
                    let arm = 5.5;
                    let x_stroke = Stroke::new(2.0_f32, Color32::WHITE);
                    ui.painter().line_segment(
                        [c + egui::vec2(-arm, -arm), c + egui::vec2(arm, arm)],
                        x_stroke,
                    );
                    ui.painter().line_segment(
                        [c + egui::vec2(-arm, arm), c + egui::vec2(arm, -arm)],
                        x_stroke,
                    );
                    if close_resp.on_hover_text("Cerrar galería").clicked() {
                        open = false;
                    }
                });

            // Línea divisoria fina bajo la cabecera
            let (sep_rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 1.0),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(sep_rect, 0.0, border_orange);

            egui::Frame::NONE
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(10., 10.);
                    ui.spacing_mut().button_padding = egui::vec2(14., 8.);
                    self.contents(ui, ctx, &mut action);
                });
        });
        self.open = open;
        if !open {
            self.preview = None;
        }
        action
    }

    fn contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, action: &mut GalleryAction) {
        let dark = ui.visuals().dark_mode;
        let text_primary = if dark {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        } else {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        };
        let text_muted = if dark {
            Color32::from_rgb(0x94, 0xa3, 0xb8)
        } else {
            Color32::from_rgb(0x47, 0x55, 0x69)
        };
        let accent_info = if dark {
            Color32::from_rgb(0x38, 0xbd, 0xf8)
        } else {
            Color32::from_rgb(0x02, 0x84, 0xc7)
        };

        ui.horizontal_wrapped(|ui| {
            let tip =
                "Orienta el frente hacia ti. Las vistas serán ligeramente elevadas y en ángulo.";
            let gen_btn = egui::Button::new(
                RichText::new("Generar 4 vistas")
                    .size(15.0)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(0x02, 0x84, 0xc7))
            .corner_radius(6.0)
            .min_size(egui::vec2(170., 36.));
            if ui.add(gen_btn).on_hover_text(tip).clicked() {
                *action = GalleryAction::Generate;
            }
            ui.label(
                RichText::new("Frontal · Lateral der. · Trasera · Lateral izq.")
                    .size(14.5)
                    .color(text_primary),
            );
            ui.separator();
            let count_txt = if self.images.len() == 1 {
                "1 imagen".to_owned()
            } else {
                format!("{} imágenes", self.images.len())
            };
            ui.label(
                RichText::new(count_txt)
                    .size(14.5)
                    .strong()
                    .color(accent_info),
            );
        });
        ui.label(
            RichText::new(
                "La vista actual marca el frente · Usa las flechas del teclado para navegar · Ctrl+Z deshace · Ctrl+S guarda en el proyecto.",
            )
            .size(13.0)
            .color(text_muted),
        );
        if !self.message.is_empty() {
            ui.label(
                RichText::new(&self.message)
                    .size(13.5)
                    .strong()
                    .color(accent_info),
            );
        }
        ui.separator();
        if self.images.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Los renders que guardes en JPG también aparecerán aquí.")
                    .size(14.5)
                    .color(text_muted),
            );
            return;
        }
        self.controls(ui, action);
        self.preview_area(ui, ctx);
    }

    fn nav_button(ui: &mut egui::Ui, right: bool, tip: &str) -> bool {
        let dark = ui.visuals().dark_mode;
        let bg = if dark {
            Color32::from_rgb(0x16, 0x20, 0x32)
        } else {
            Color32::from_rgb(0xd5, 0xda, 0xe2)
        };
        let hover_bg = if dark {
            Color32::from_rgb(0x1e, 0x2c, 0x42)
        } else {
            Color32::from_rgb(0xc6, 0xcd, 0xd8)
        };
        let border = if dark {
            Color32::from_rgb(0x28, 0x35, 0x48)
        } else {
            Color32::from_rgb(0xb2, 0xba, 0xc7)
        };
        let fg = if dark {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        } else {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(38., 34.), egui::Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, if resp.hovered() { hover_bg } else { bg });
        p.rect_stroke(
            rect,
            6.0,
            Stroke::new(
                1.0_f32,
                if resp.hovered() {
                    Color32::from_rgb(249, 115, 22)
                } else {
                    border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let c = rect.center();
        let dx = if right { 3.5 } else { -3.5 };
        let dy = 6.0;
        let stroke = Stroke::new(2.0_f32, fg);
        p.line_segment([c + egui::vec2(-dx, -dy), c + egui::vec2(dx, 0.0)], stroke);
        p.line_segment([c + egui::vec2(dx, 0.0), c + egui::vec2(-dx, dy)], stroke);
        resp.on_hover_text(tip).clicked()
    }

    fn controls(&mut self, ui: &mut egui::Ui, action: &mut GalleryAction) {
        let dark = ui.visuals().dark_mode;
        let btn_bg = if dark {
            Color32::from_rgb(0x16, 0x20, 0x32)
        } else {
            Color32::from_rgb(0xd5, 0xda, 0xe2)
        };
        let btn_border = if dark {
            Color32::from_rgb(0x28, 0x35, 0x48)
        } else {
            Color32::from_rgb(0xb2, 0xba, 0xc7)
        };
        let text_primary = if dark {
            Color32::from_rgb(0xe2, 0xe8, 0xf0)
        } else {
            Color32::from_rgb(0x0f, 0x17, 0x2a)
        };

        ui.horizontal_wrapped(|ui| {
            if Self::nav_button(ui, false, "Foto anterior (flecha izquierda)") {
                self.select_prev();
            }
            if Self::nav_button(ui, true, "Foto siguiente (flecha derecha)") {
                self.select_next();
            }
            let mut pick = self.index;
            egui::ComboBox::from_id_salt("images")
                .width(215.)
                .height(260.)
                .selected_text(
                    RichText::new(format!(
                        "Imagen {} de {}",
                        self.index + 1,
                        self.images.len()
                    ))
                    .size(14.5),
                )
                .show_ui(ui, |ui| {
                    for (i, img) in self.images.iter().enumerate() {
                        ui.selectable_value(
                            &mut pick,
                            i,
                            RichText::new(format!("{} · {}", i + 1, img.name)).size(14.0),
                        );
                    }
                });
            if pick != self.index {
                self.select(pick);
            }

            let save_one_btn = egui::Button::new(
                RichText::new("Guardar JPG...")
                    .size(14.5)
                    .strong()
                    .color(text_primary),
            )
            .fill(btn_bg)
            .stroke(Stroke::new(1.0_f32, btn_border))
            .corner_radius(6.0)
            .min_size(egui::vec2(134., 34.));
            if ui.add(save_one_btn).clicked() {
                *action = GalleryAction::ExportOne;
            }

            let save_all_btn = egui::Button::new(
                RichText::new("Guardar todas")
                    .size(14.5)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(0x15, 0x80, 0x3d))
            .corner_radius(6.0)
            .min_size(egui::vec2(140., 34.));
            if ui
                .add(save_all_btn)
                .on_hover_text("Guardar todas las imágenes de la galería en una carpeta")
                .clicked()
            {
                *action = GalleryAction::ExportAll;
            }

            let del_btn = egui::Button::new(
                RichText::new("Borrar")
                    .size(14.5)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(0xb9, 0x1c, 0x1c))
            .corner_radius(6.0)
            .min_size(egui::vec2(92., 34.));
            if ui
                .add(del_btn)
                .on_hover_text("Quitar del proyecto (Ctrl+Z para deshacer)")
                .clicked()
            {
                self.remove();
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
            ui.label(RichText::new("Nombre").size(14.5).strong());
            ui.add(
                egui::TextEdit::singleline(&mut img.name)
                    .font(FontId::proportional(15.0))
                    .margin(egui::Margin::symmetric(10, 6))
                    .desired_width(340.)
                    .char_limit(180),
            );
            ui.label(
                RichText::new(format!("{:.0} KB", img.bytes.len() as f64 / 1024.))
                    .size(13.5)
                    .color(if ui.visuals().dark_mode {
                        Color32::from_rgb(0x94, 0xa3, 0xb8)
                    } else {
                        Color32::from_rgb(0x47, 0x55, 0x69)
                    }),
            );
        });
        if self.preview.is_none() {
            self.preview = Self::texture(ctx, img, ctx.input(|i| i.max_texture_side) as u32);
            if self.preview.is_none() {
                ui.label(RichText::new("No se puede leer esta imagen.").size(14.0));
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum GalleryAction {
    None,
    Generate,
    ExportOne,
    ExportAll,
}

fn sanitized_jpg_stem(raw: &str, index: usize) -> String {
    let cleaned = raw
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
        .trim()
        .to_owned();
    let lower = cleaned.to_lowercase();
    let stem = if lower.ends_with(".jpeg") {
        &cleaned[..cleaned.len() - 5]
    } else if lower.ends_with(".jpg") {
        &cleaned[..cleaned.len() - 4]
    } else {
        cleaned.as_str()
    }
    .trim();
    if stem.is_empty() || stem.chars().all(|c| c == '.') {
        format!("imagen_{}", index + 1)
    } else {
        stem.to_owned()
    }
}

fn save_all_images(dir: &std::path::Path, images: &[Render]) -> Result<usize, String> {
    let mut used = std::collections::HashSet::new();
    let mut saved = 0usize;
    for (i, img) in images.iter().enumerate() {
        let stem = sanitized_jpg_stem(&img.name, i);
        let mut candidate = format!("{stem}.jpg");
        let mut n = 2usize;
        while !used.insert(candidate.to_lowercase()) {
            candidate = format!("{stem}_{n}.jpg");
            n += 1;
        }
        let path = dir.join(&candidate);
        std::fs::write(&path, &img.bytes)
            .map_err(|e| format!("No se pudo guardar {candidate}: {e}"))?;
        saved += 1;
    }
    Ok(saved)
}

impl CadApp {
    pub(super) fn show_gallery(&mut self, ctx: &egui::Context) {
        if !self.gallery.open {
            self.gallery.preview = None;
            return;
        }
        match self.gallery.show(ctx, self.tab_number) {
            GalleryAction::None => {}
            GalleryAction::Generate => {
                self.gallery.message = match self.generate_views() {
                    Ok(()) => "Cuatro vistas añadidas a la galería.".into(),
                    Err(e) => e,
                };
            }
            GalleryAction::ExportOne => {
                if let Some(img) = self.gallery.images.get(self.gallery.index) {
                    let stem = sanitized_jpg_stem(&img.name, self.gallery.index);
                    let dialog = rfd::FileDialog::new()
                        .set_title("Guardar imagen de la galería")
                        .set_file_name(format!("{stem}.jpg"))
                        .add_filter("JPEG", &["jpg", "jpeg"]);
                    if let Some(path) = self.folders.save(dialog) {
                        self.gallery.message = match std::fs::write(&path, &img.bytes) {
                            Ok(()) => "JPG guardado.".into(),
                            Err(e) => format!("No se pudo guardar el JPG: {e}"),
                        };
                    }
                }
            }
            GalleryAction::ExportAll => {
                if !self.gallery.images.is_empty() {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Elegir carpeta para guardar todas las imágenes");
                    if let Some(dir) = self.folders.save_folder(dialog) {
                        self.gallery.message = match save_all_images(&dir, &self.gallery.images) {
                            Ok(1) => format!("1 imagen guardada en {}.", dir.display()),
                            Ok(n) => format!("{n} imágenes guardadas en {}.", dir.display()),
                            Err(e) => e,
                        };
                    }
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
            ("Lateral derecho", 108., 20.),
            ("Trasera", 198., 16.),
            ("Lateral izquierdo", 288., 20.),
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
        self.gallery.push_undo();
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
    fn gallery_four_gpu_views_and_jpeg_roundtrip() {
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
        assert_eq!(app.gallery.images.len(), 5);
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
        assert_eq!(app.gallery.images.len(), 4);
        app.gallery.open = false;
        app.switch_instance();
        assert!((angle(&app) - 90.).abs() < 0.1);
        app.switch_instance();
        assert!((angle(&app) - 5.).abs() < 0.1);
    }

    #[test]
    fn gallery_arrow_keys_navigate_and_wrap() {
        let mut gallery = Gallery::default();
        gallery.add("Frontal".into(), vec![1, 2, 3]);
        gallery.add("Lateral derecho".into(), vec![4, 5, 6]);
        gallery.add("Trasera".into(), vec![7, 8, 9]);
        gallery.add("Lateral izquierdo".into(), vec![10, 11, 12]);
        gallery.select(0);
        gallery.open = true;

        let ctx = egui::Context::default();
        let press = |key: egui::Key| egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };

        let _ = ctx.run(press(egui::Key::ArrowRight), |ctx| {
            gallery.show(ctx, 0);
        });
        assert_eq!(gallery.index, 1);

        let _ = ctx.run(press(egui::Key::ArrowLeft), |ctx| {
            gallery.show(ctx, 0);
        });
        assert_eq!(gallery.index, 0);

        let _ = ctx.run(press(egui::Key::ArrowLeft), |ctx| {
            gallery.show(ctx, 0);
        });
        assert_eq!(gallery.index, 3);

        let _ = ctx.run(press(egui::Key::ArrowRight), |ctx| {
            gallery.show(ctx, 0);
        });
        assert_eq!(gallery.index, 0);
    }

    #[test]
    fn gallery_save_all_deduplicates_and_sanitizes() {
        let dir = std::env::temp_dir().join(format!("gallery-all-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let images = vec![
            Render {
                name: "Frontal".into(),
                bytes: vec![1u8; 4].into(),
            },
            Render {
                name: "Frontal.jpg".into(),
                bytes: vec![2u8; 4].into(),
            },
            Render {
                name: "Vista: trasera/1".into(),
                bytes: vec![3u8; 4].into(),
            },
            Render {
                name: "   ".into(),
                bytes: vec![4u8; 4].into(),
            },
        ];
        let count = save_all_images(&dir, &images).unwrap();
        assert_eq!(count, 4);
        assert_eq!(fs::read(dir.join("Frontal.jpg")).unwrap(), vec![1u8; 4]);
        assert_eq!(fs::read(dir.join("Frontal_2.jpg")).unwrap(), vec![2u8; 4]);
        assert_eq!(
            fs::read(dir.join("Vista_ trasera_1.jpg")).unwrap(),
            vec![3u8; 4]
        );
        assert_eq!(fs::read(dir.join("imagen_4.jpg")).unwrap(), vec![4u8; 4]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gallery_ctrl_z_undoes_delete_without_confirmation() {
        let mut gallery = Gallery::default();
        gallery.add("Frontal".into(), vec![1, 2, 3]);
        gallery.add("Trasera".into(), vec![4, 5, 6]);
        gallery.select(0);
        gallery.open = true;

        gallery.remove();
        assert_eq!(gallery.images.len(), 1);
        assert_eq!(gallery.images[0].name, "Trasera");

        let ctx = egui::Context::default();
        let ctrl_z = egui::RawInput {
            modifiers: egui::Modifiers::COMMAND,
            events: vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let _ = ctx.run(ctrl_z, |ctx| {
            gallery.show(ctx, 0);
        });
        assert_eq!(gallery.images.len(), 2);
        assert_eq!(gallery.images[0].name, "Frontal");
        assert_eq!(gallery.index, 0);
    }
}
