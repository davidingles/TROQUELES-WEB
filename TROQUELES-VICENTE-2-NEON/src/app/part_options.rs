use super::*;
use std::fs;

pub(super) const WINDOW_ID: &str = "cad_part_options_window";

// All piece editors share a window. Store its last user-chosen position
// separately from the project and the shared model library.
#[derive(Default)]
pub(super) struct Placement {
    file: Option<PathBuf>,
    pos: Option<Pos2>,
}

impl Placement {
    pub fn load() -> Self {
        let path = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| {
                PathBuf::from(dir)
                    .join("TroquelesVicente")
                    .join("opciones_piezas.json")
            });
        Self::from_file(path)
    }

    fn from_file(file: Option<PathBuf>) -> Self {
        let pos = file
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<[f32; 2]>(&bytes).ok())
            .map(|[x, y]| Pos2::new(x, y))
            .filter(|pos| pos.is_finite());
        Self { file, pos }
    }

    pub fn start(&self) -> Pos2 {
        self.pos.unwrap_or(Pos2::new(264., 120.))
    }

    pub fn remember(&mut self, pos: Pos2) -> std::io::Result<()> {
        self.pos = Some(pos);
        if let Some(path) = &self.file {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(path, serde_json::to_vec(&[pos.x, pos.y])?)?;
        }
        Ok(())
    }
}

pub(super) fn slider_style(ui: &mut egui::Ui) {
    let dark = ui.visuals().dark_mode;
    ui.spacing_mut().slider_rail_height = 8.;
    let v = ui.visuals_mut();
    v.slider_trailing_fill = true;
    v.widgets.inactive.bg_fill = if dark {
        Color32::from_rgb(82, 105, 134)
    } else {
        Color32::from_rgb(151, 167, 188)
    };
    v.selection.bg_fill = if dark {
        Color32::from_rgb(20, 169, 230)
    } else {
        Color32::from_rgb(3, 105, 161)
    };
}

pub(super) fn style(ui: &mut egui::Ui) {
    slider_style(ui);
    let dark = ui.visuals().dark_mode;
    let style = ui.style_mut();
    for key in [egui::TextStyle::Body, egui::TextStyle::Button] {
        style.text_styles.insert(key, FontId::proportional(14.));
    }
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(14.));
    style.spacing.item_spacing = egui::vec2(8., 9.);
    style.spacing.button_padding = egui::vec2(10., 5.);
    style.spacing.interact_size.y = 28.;
    style.spacing.slider_width = 136.;
    if dark {
        style.visuals.override_text_color = Some(Color32::from_rgb(225, 233, 245));
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 56, 77);
    }
    ui.set_width(344.);
    ui.add_space(5.);
}

pub(super) fn choice(ui: &mut egui::Ui, active: bool, label: &str, width: f32) -> bool {
    let dark = ui.visuals().dark_mode;
    let border = if dark {
        Color32::from_rgb(75, 171, 222)
    } else {
        Color32::from_rgb(3, 105, 161)
    };
    let label = if active {
        RichText::new(label).strong().color(Color32::WHITE)
    } else {
        RichText::new(label)
    };
    let mut button = egui::Button::new(label)
        .min_size(egui::vec2(width, 31.))
        .corner_radius(6.)
        .stroke(Stroke::new(1.0_f32, border));
    if active {
        button = button.fill(Color32::from_rgb(3, 106, 170));
    }
    ui.add(button).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput};

    fn frame(app: &mut CadApp, ctx: &Context, events: Vec<Event>, screen: EguiVec2) -> Rect {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.show_part_options_window(ctx));
        ctx.memory(|m| m.area_rect(egui::Id::new(WINDOW_ID)))
            .unwrap()
    }

    #[test]
    fn piece_window_remembers_drag_across_sessions_and_fits_smaller_screen() {
        let file =
            std::env::temp_dir().join(format!("troqueles-options-{}.json", std::process::id()));
        let mut app = CadApp::default();
        app.load_template_doc(
            templates::generate_b1_sin_retranqueos(200., 300., 150.),
            "B1",
        );
        app.select_part_card(PartKind::DoubleFlaps);
        app.part_placement.file = Some(file.clone());
        let ctx = Context::default();
        let screen = egui::vec2(1400., 900.);
        frame(&mut app, &ctx, vec![], screen);
        let before = frame(&mut app, &ctx, vec![], screen);
        let start = before.min + egui::vec2(60., 14.);
        let end = start + egui::vec2(450., 230.);
        let mouse = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut app, &ctx, vec![Event::PointerMoved(start)], screen);
        frame(&mut app, &ctx, vec![mouse(start, true)], screen);
        frame(&mut app, &ctx, vec![Event::PointerMoved(end)], screen);
        let moved = frame(&mut app, &ctx, vec![mouse(end, false)], screen);
        assert!(moved.min.distance(before.min) > 400.);
        app.part_placement = Placement::from_file(Some(file.clone()));
        fs::remove_file(file).unwrap();
        let fresh = Context::default();
        frame(&mut app, &fresh, vec![], screen);
        let restored = frame(&mut app, &fresh, vec![], screen);
        assert!(restored.min.distance(moved.min) < 1.);
        let small = egui::vec2(680., 480.);
        let clamped = frame(&mut app, &fresh, vec![], small);
        assert!(Rect::from_min_size(Pos2::ZERO, small).contains_rect(clamped));
    }
}
