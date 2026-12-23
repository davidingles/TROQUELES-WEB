use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

const ROOT: &str = r"D:\Dibujo\Troqueles";
const LIMIT: usize = 15;
type Files = Vec<(String, PathBuf)>;

#[derive(Default)]
struct Catalog {
    files: Files,
    recent: Vec<PathBuf>,
}

fn scan(root: &Path) -> std::io::Result<Catalog> {
    let mut modified = Vec::new();
    let mut files = Vec::new();
    for entry in root.read_dir()? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
            && entry.file_type()?.is_file()
        {
            if let Ok(date) = entry.metadata().and_then(|meta| meta.modified()) {
                modified.push((std::cmp::Reverse(date), path.clone()));
            }
            files.push((entry.file_name().to_string_lossy().to_lowercase(), path));
        }
    }
    files.sort_unstable();
    modified.sort_unstable();
    let recent = modified
        .into_iter()
        .take(LIMIT)
        .map(|(_, path)| path)
        .collect();
    Ok(Catalog { files, recent })
}

fn matches<'a>(files: &'a Files, query: &str) -> Vec<&'a PathBuf> {
    let lower = query.to_lowercase();
    let words: Vec<_> = lower.split_whitespace().collect();
    files
        .iter()
        .filter(|(name, _)| words.iter().all(|word| name.contains(word)))
        .map(|(_, path)| path)
        .collect()
}

#[derive(Default)]
pub(super) struct Search {
    query: String,
    catalog: Catalog,
    recent: bool,
    focus_requested: bool,
    receiver: Option<mpsc::Receiver<std::io::Result<Catalog>>>,
    error: Option<String>,
}

impl Search {
    fn input_id() -> egui::Id {
        egui::Id::new("dwg-search-input")
    }

    pub(super) fn focus(&mut self, ctx: &egui::Context) {
        let id = Self::input_id();
        ctx.memory_mut(|m| m.request_focus(id));
        if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(self.query.chars().count()),
                )));
            state.store(ctx, id);
        }
        self.focus_requested = true;
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let id = ui.make_persistent_id("dwg-results");
        let width = (ui.available_width() - 40.).clamp(125., 215.);
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(Self::input_id())
                    .hint_text("Buscar troquel · Ctrl+F")
                    .desired_width(width)
                    .font(egui::FontId::proportional(12.)),
            )
            .on_hover_text(ROOT);
        let (rect, clock) = ui.allocate_exact_size(egui::vec2(24., 24.), egui::Sense::click());
        let clock = clock.on_hover_text("Recientes · 15 últimos DWG modificados");
        let open = ui.memory(|m| m.is_popup_open(id));
        let visuals = ui.style().interact_selectable(&clock, open && self.recent);
        let painter = ui.painter();
        if clock.hovered() || (open && self.recent) {
            painter.rect_filled(rect, 4., visuals.weak_bg_fill);
        }
        let center = rect.center();
        let stroke = egui::Stroke::new(1.5_f32, visuals.text_color());
        painter.circle_stroke(center, 7.5, stroke);
        painter.line_segment([center + egui::vec2(0., -4.5), center], stroke);
        painter.line_segment([center, center + egui::vec2(3.5, 2.)], stroke);
        let focus = std::mem::take(&mut self.focus_requested);
        let search = focus || field.gained_focus() || field.clicked() || field.changed();
        let toggle = clock.clicked();
        if toggle && open && self.recent {
            ui.memory_mut(|m| m.close_popup());
        } else if search || toggle {
            self.recent = toggle;
            if toggle || (!open && self.receiver.is_none()) {
                self.error = None;
                let (tx, rx) = mpsc::channel();
                self.receiver = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(scan(Path::new(ROOT)));
                    ctx.request_repaint();
                });
            }
            ui.memory_mut(|m| m.open_popup(id));
        }
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(Ok(files)) => {
                    self.catalog = files;
                    self.error = None;
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => {
                    self.catalog = Catalog::default();
                    self.error = Some(format!("No se pudo leer {ROOT}"));
                    self.receiver = None;
                }
            }
        }
        let mut chosen = None;
        egui::popup_below_widget(
            ui,
            id,
            if self.recent { &clock } else { &field },
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(325.);
                if let Some(error) = &self.error {
                    ui.label(error);
                    return;
                }
                if self.receiver.is_some() && (self.recent || self.catalog.files.is_empty()) {
                    ui.label("Buscando troqueles…");
                    return;
                }
                let found = if self.recent {
                    ui.strong("Últimos DWG modificados");
                    self.catalog.recent.iter().collect()
                } else {
                    matches(&self.catalog.files, &self.query)
                };
                if found.is_empty() {
                    ui.label("Sin coincidencias");
                    return;
                }
                if !self.recent {
                    ui.small(format!("{} troqueles · Enter abre el primero", found.len()));
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    chosen = Some(found[0].clone());
                }
                let height = ui
                    .text_style_height(&egui::TextStyle::Button)
                    .max(ui.spacing().interact_size.y);
                let mut list = egui::ScrollArea::vertical()
                    .id_salt(self.recent)
                    .max_height(if self.recent { 365. } else { 240. });
                if field.changed() || toggle || focus {
                    list = list.vertical_scroll_offset(0.);
                }
                list.show_rows(ui, height, found.len(), |ui, range| {
                    for n in range {
                        let path = found[n];
                        let label = path.file_name().unwrap_or_default().to_string_lossy();
                        if ui
                            .add_sized(
                                [ui.available_width(), height],
                                egui::Button::new(label.as_ref())
                                    .truncate()
                                    .selected(n == 0),
                            )
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            chosen = Some(path.clone());
                        }
                    }
                });
            },
        );
        if chosen.is_some() {
            ui.memory_mut(|m| m.close_popup());
            field.surrender_focus();
            self.query.clear();
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_filters_extension_and_combines_words() {
        let dir = std::env::temp_dir().join(format!("troqueles-search-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["Caja 405.DWG", "Caja 405.pdf", "405.dwg", "405.dwg.bak"] {
            std::fs::write(dir.join(file), []).unwrap();
        }
        let files = scan(&dir).unwrap().files;
        assert_eq!(files.len(), 2);
        assert_eq!(matches(&files, "405 CAJA"), vec![&dir.join("Caja 405.DWG")]);
        assert!(matches(&files, "404").is_empty());
        for (_, path) in files {
            std::fs::remove_file(path).unwrap();
        }
        for file in ["Caja 405.pdf", "405.dwg.bak"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn recent_uses_modification_time_and_limits_to_fifteen() {
        let dir = std::env::temp_dir().join(format!("troqueles-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..18 {
            let path = dir.join(format!("{n}.DWG"));
            std::fs::File::create(path)
                .unwrap()
                .set_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1700000000 + n * 60),
                )
                .unwrap();
        }
        let pdf = dir.join("new.pdf");
        std::fs::write(&pdf, []).unwrap();
        let catalog = scan(&dir).unwrap();
        assert_eq!(
            catalog.recent,
            (3..18)
                .rev()
                .map(|n| dir.join(format!("{n}.DWG")))
                .collect::<Vec<_>>()
        );
        for (_, path) in catalog.files {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_file(pdf).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn ctrl_f_replaces_old_query_and_accepts_typing() {
        let ctx = egui::Context::default();
        let mut app = super::super::CadApp::default();
        app.dwg_search.query = "anterior".into();
        let mut frame = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.handle_shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            app.dwg_search.show(ui);
                        });
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![egui::Event::Key {
            key: egui::Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }]);
        assert!(ctx.memory(|m| m.has_focus(Search::input_id())));
        frame(vec![egui::Event::Text("405".into())]);
        assert_eq!(app.dwg_search.query, "405");
    }
}
