//! In-app guide. The demo owns its angle and never edits the current document.
mod content;
mod illustrations;

use content::{Lesson, KEYS, LESSONS};
use egui::{vec2, Align, Button, Color32, Context, Frame, Layout, RichText, Stroke, Ui};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Shortcuts,
    Drawing,
    Folding,
    Delivery,
    Examples,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Home,
        Self::Shortcuts,
        Self::Drawing,
        Self::Folding,
        Self::Delivery,
        Self::Examples,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Home => "Inicio",
            Self::Shortcuts => "Atajos",
            Self::Drawing => "Dibujo 2D",
            Self::Folding => "Montaje 3D",
            Self::Delivery => "Archivos y palés",
            Self::Examples => "Ejemplos",
        }
    }
}

pub struct Guide {
    page: Page,
    query: String,
    angle: f32,
    scroll_to_top: bool,
}

impl Default for Guide {
    fn default() -> Self {
        Self {
            page: Page::Home,
            query: String::new(),
            angle: 65.,
            scroll_to_top: false,
        }
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|ch| match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            '×' => 'x',
            _ => ch,
        })
        .collect::<String>()
        .replace("mayus", "shift")
        .replace(" + ", "+")
}

fn matches_row(query: &str, key: &str, action: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let key = normalize(key);
    if query.contains('+') {
        return key
            .split(" / ")
            .any(|k| k == query || k.strip_prefix("l y luego ") == Some(query));
    }
    if query.len() > 1 && query.contains('x') && key.replace(' ', "").contains(query) {
        return true;
    }
    if query.len() == 1 {
        return key
            .split(" / ")
            .any(|k| k.split_whitespace().next() == Some(query));
    }
    let row = format!("{} {}", key, normalize(action));
    query.split_whitespace().all(|word| row.contains(word))
}

fn matches_lesson(query: &str, lesson: &Lesson) -> bool {
    if query.is_empty() {
        return true;
    }
    if query.len() == 1 || query.contains('+') {
        return false;
    }
    let body = normalize(&format!(
        "{} {} {} {}",
        lesson.page.label(),
        lesson.title,
        lesson.steps.join(" "),
        lesson.tip
    ));
    query.split_whitespace().all(|word| body.contains(word))
}

fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(99, 206, 255)
    } else {
        Color32::from_rgb(3, 96, 152)
    }
}

fn card(ui: &Ui) -> Frame {
    Frame::NONE
        .fill(ui.visuals().panel_fill)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(10.)
        .inner_margin(14)
}

fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).size(17.).strong().color(accent(ui)));
    ui.add_space(4.);
}

impl Guide {
    fn go(&mut self, page: Page) {
        self.page = page;
        self.query.clear();
        self.scroll_to_top = true;
    }

    /// Show before the CAD handlers so typing, pasting and Escape stay in the guide.
    pub fn show(&mut self, ctx: &Context) -> bool {
        let size = (ctx.screen_rect().size() - vec2(72., 80.)).min(vec2(840., 670.));
        let frame = Frame::window(&ctx.style())
            .inner_margin(18)
            .corner_radius(14.);
        let dialog = egui::Modal::new("cad_help".into())
            .frame(frame)
            .show(ctx, |ui| self.contents(ui, size));
        let close = dialog.should_close() || dialog.inner;
        if close {
            crate::numeric::modal_just_opened(ctx, egui::Id::new("cad_help"), false);
        }
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Copy
                )
            });
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            i.raw_scroll_delta = egui::Vec2::ZERO;
        });
        !close
    }

    fn contents(&mut self, ui: &mut Ui, size: egui::Vec2) -> bool {
        ui.set_width(size.x);
        ui.set_height(size.y);
        if ui.visuals().dark_mode {
            ui.visuals_mut().override_text_color = Some(Color32::from_rgb(222, 231, 242));
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_rgb(35, 51, 70);
            ui.visuals_mut().widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 70, 95);
        }
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        ui.spacing_mut().button_padding = vec2(10., 6.);
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ayuda").strong().size(23.));
            ui.label(
                RichText::new("Troqueles Vicente 2.0")
                    .size(14.)
                    .color(accent(ui)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Cerrar   Esc").clicked();
                if ui
                    .add_enabled(!self.query.is_empty(), Button::new("Limpiar"))
                    .clicked()
                {
                    self.query.clear();
                    self.scroll_to_top = true;
                }
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .desired_width((ui.available_width() - 22.).min(344.))
                        .margin(egui::Margin::symmetric(10, 6))
                        .hint_text("Busca una tecla, herramienta o tarea…"),
                );
                if crate::numeric::modal_just_opened(ui.ctx(), egui::Id::new("cad_help"), true) {
                    field.request_focus();
                    crate::numeric::select_all(ui.ctx(), field.id);
                }
                self.scroll_to_top |= field.changed();
            });
        });
        ui.add_space(3.);
        ui.horizontal_wrapped(|ui| {
            for page in Page::ALL {
                let active = page == self.page && self.query.trim().is_empty();
                let mut button = Button::new(RichText::new(page.label()).size(14.).strong());
                if active {
                    button = button
                        .fill(accent(ui).gamma_multiply(0.16))
                        .stroke(Stroke::new(1.0_f32, accent(ui)));
                }
                if ui.add(button).clicked() {
                    self.go(page);
                }
            }
        });
        ui.separator();
        let query = normalize(self.query.trim());
        let mut area = egui::ScrollArea::vertical()
            .id_salt("guide_content")
            .auto_shrink([false, false])
            .min_scrolled_height(size.y - 112.)
            .max_height(size.y - 112.);
        if std::mem::take(&mut self.scroll_to_top) {
            area = area.vertical_scroll_offset(0.);
        }
        area.show(ui, |ui| {
                ui.set_width(ui.available_width()-12.);
                ui.add_space(3.);
                if !query.is_empty() {
                    self.results(ui,&query);
                } else if self.page==Page::Home {
                    self.home(ui,size.y);
                } else if self.page==Page::Shortcuts {
                    ui.label("Pulsa las teclas sobre el lienzo, fuera de los campos de texto. ×2 indica dos pulsaciones seguidas y + indica teclas simultáneas.");
                    shortcut_groups(ui,"");
                } else {
                    for lesson in LESSONS.iter().filter(|l|l.page==self.page) {
                        show_lesson(ui,lesson);
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("David Inglés  ·  Diciembre de 2026").size(12.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("CAD 2D y 3D  ·  Rust  ·  Aceleración por GPU").size(12.));
            });
        });
        close
    }

    fn home(&mut self, ui: &mut Ui, height: f32) {
        card(ui).show(ui, |ui| {
            heading(ui,"Del plano a la bandeja");
            ui.label("Mueve el control para doblar las cuatro paredes. El azul marca el corte y el rojo, el hendido.");
            illustrations::folding_demo(ui,self.angle,(height-446.).clamp(115.,224.));
            ui.horizontal(|ui|{
                ui.spacing_mut().slider_width=(ui.available_width()-322.).max(90.);
                ui.strong("Plegado");
                ui.add(crate::numeric::slider(&mut self.angle, 0.0..=90.0, 1., |s| s.integer().suffix("°")));
                for (title,value) in [("Plano",0.),("A mitad",45.),("Montado",90.)] {
                    if ui.button(title).clicked() { self.angle=value; ui.ctx().request_repaint(); }
                }
            });
        });
        ui.add_space(6.);
        heading(ui, "¿Qué quieres hacer?");
        use crate::app::Tool;
        ui.columns(2, |cols| {
            for (index, (page, tool, text)) in [
                (Page::Examples, Tool::Rect, "Practicar con una caja B1"),
                (Page::Shortcuts, Tool::Select, "Consultar los atajos"),
                (Page::Drawing, Tool::Dimension, "Dibujar, acotar y corregir"),
                (Page::Folding, Tool::View3D, "Plegar y colocar la gráfica"),
                (
                    Page::Delivery,
                    Tool::Texture,
                    "Importar y exportar archivos",
                ),
                (Page::Delivery, Tool::Palletize, "Comparar palés"),
            ]
            .into_iter()
            .enumerate()
            {
                let col = &mut cols[index % 2];
                let response = col.add_sized(
                    [col.available_width(), if height < 575. { 30. } else { 38. }],
                    Button::new(RichText::new(text).size(14.).strong()).corner_radius(7.),
                );
                let icon_rect = egui::Rect::from_center_size(
                    response.rect.left_center() + vec2(23., 0.),
                    vec2(21., 21.),
                );
                let tint = if col.visuals().dark_mode {
                    tool.accent()
                } else {
                    accent(col)
                };
                crate::icons::draw_tool_icon(col.painter(), icon_rect, tool, tint);
                if response.clicked() {
                    self.go(page);
                    if tool == Tool::Palletize {
                        self.query = "paletizado".into();
                    }
                }
            }
        });
        ui.add_space(6.);
        ui.label(RichText::new("¿Has perdido de vista la caja? Sitúa el puntero en el panel y pulsa Q para encuadrarla.").color(accent(ui)));
    }

    fn results(&mut self, ui: &mut Ui, query: &str) {
        heading(ui, "Resultados en toda la ayuda");
        let mut found = shortcut_groups(ui, query);
        for lesson in LESSONS.iter().filter(|l| matches_lesson(query, l)) {
            found = true;
            show_lesson(ui, lesson);
        }
        if !found {
            ui.label("No hay coincidencias. Prueba con una tecla o una palabra, como «radio», «hendido» o «PDF».");
            if ui.button("Volver al inicio").clicked() {
                self.go(Page::Home);
            }
        }
    }
}

fn shortcut_groups(ui: &mut Ui, query: &str) -> bool {
    let mut found = false;
    for group in KEYS {
        let whole_group = query.len() > 1 && normalize(group.title).contains(query);
        let mut rows = group
            .rows
            .iter()
            .filter(|(k, a)| whole_group || matches_row(query, k, a))
            .peekable();
        if rows.peek().is_none() {
            continue;
        }
        found = true;
        ui.add_space(7.);
        card(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            heading(ui, group.title);
            for (key, action) in rows {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(176., 22.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(176.);
                            Frame::NONE
                                .fill(accent(ui).gamma_multiply(0.12))
                                .corner_radius(5.)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(*key).strong().color(accent(ui)).size(13.),
                                    );
                                });
                        },
                    );
                    ui.add(egui::Label::new(RichText::new(*action).size(14.)).wrap());
                });
            }
        });
    }
    found
}

fn show_lesson(ui: &mut Ui, lesson: &Lesson) {
    card(ui).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            illustrations::thumbnail(ui, &lesson.picture);
            ui.add_space(5.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                heading(ui, lesson.title);
                for (n, step) in lesson.steps.iter().enumerate() {
                    ui.label(RichText::new(format!("{}.  {step}", n + 1)).size(14.));
                }
                ui.add_space(2.);
                let color = if ui.visuals().dark_mode {
                    Color32::from_rgb(101, 221, 193)
                } else {
                    Color32::from_rgb(0, 104, 89)
                };
                ui.label(RichText::new(lesson.tip).color(color).size(13.5));
            });
        });
    });
    ui.add_space(5.);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput, Rect};

    #[test]
    fn search_for_a_key_chord_or_task() {
        let find = |q: &str| {
            let query = normalize(q);
            KEYS.iter()
                .flat_map(|group| group.rows)
                .filter(|(k, a)| matches_row(&query, k, a))
                .count()
        };
        assert_eq!(find("G"), 1);
        assert_eq!(find("Ctrl + S"), 1);
        assert_eq!(find("Mayús+M"), 1);
        assert_eq!(find("C×2"), 1);
        assert!(LESSONS.iter().any(|l| matches_lesson("esquinas radio", l)));
        assert!(LESSONS.iter().any(|l| matches_lesson("pale europeo", l)));
        assert!(LESSONS.iter().all(|l| !matches_lesson("inexistente", l)));
    }

    #[test]
    fn keyboard_and_clipboard_stay_in_help_until_escape() {
        let ctx = Context::default();
        let mut guide = Guide::default();
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut open = true;
        let mut run = |events: Vec<Event>| {
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 620.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                open = guide.show(ctx);
                assert!(!ctx.input(|i| i.key_pressed(Key::T) || i.key_pressed(Key::Escape)));
                assert!(!ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_)))));
            });
            open
        };
        assert!(run(vec![]));
        assert!(run(vec![key(Key::T), Event::Paste("radio".into())]));
        assert!(!run(vec![key(Key::Escape)]));
    }
}
