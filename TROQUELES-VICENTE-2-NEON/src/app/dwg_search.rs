use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

const ROOT: &str = r"D:\Dibujo\Troqueles";
type Files = Vec<(String, PathBuf)>;

fn scan(root: &Path) -> std::io::Result<Files> {
    let mut files = Vec::new();
    for entry in root.read_dir()? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
            && entry.file_type()?.is_file()
        {
            files.push((entry.file_name().to_string_lossy().to_lowercase(), path));
        }
    }
    files.sort_unstable();
    Ok(files)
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
    files: Files,
    receiver: Option<mpsc::Receiver<std::io::Result<Files>>>,
    error: Option<String>,
}

impl Search {
    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let id = ui.make_persistent_id("dwg-results");
        let width = (ui.available_width() - 10.).clamp(125., 215.);
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Buscar troquel DWG…")
                    .desired_width(width)
                    .font(egui::FontId::proportional(12.)),
            )
            .on_hover_text(ROOT);
        if field.gained_focus() || field.clicked() || field.changed() {
            if !ui.memory(|m| m.is_popup_open(id)) && self.receiver.is_none() {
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
                    self.files = files;
                    self.error = None;
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => {
                    self.files.clear();
                    self.error = Some(format!("No se pudo leer {ROOT}"));
                    self.receiver = None;
                }
            }
        }
        let mut chosen = None;
        egui::popup_below_widget(
            ui,
            id,
            &field,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(325.);
                if let Some(error) = &self.error {
                    ui.label(error);
                    return;
                }
                if self.receiver.is_some() && self.files.is_empty() {
                    ui.label("Buscando troqueles…");
                    return;
                }
                let found = matches(&self.files, &self.query);
                if found.is_empty() {
                    ui.label("Sin coincidencias");
                    return;
                }
                ui.small(format!("{} troqueles · Enter abre el primero", found.len()));
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    chosen = Some(found[0].clone());
                }
                let height = ui
                    .text_style_height(&egui::TextStyle::Button)
                    .max(ui.spacing().interact_size.y);
                let mut list = egui::ScrollArea::vertical().max_height(240.);
                if field.changed() {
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
        let files = scan(&dir).unwrap();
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
}
