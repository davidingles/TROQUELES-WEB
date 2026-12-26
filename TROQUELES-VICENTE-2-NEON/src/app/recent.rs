use super::*;
use std::path::Path;
use std::{fs, io};

const LIMIT: usize = 10;
const FILE: &str = "recent_files.json";

pub(super) fn supported(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["svg", "dxf", "dwg", "cim", "json", "ai", "pdf"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}

// Use the same path comparison for open tabs and the recent list.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && Path::new(&a.to_string_lossy().to_lowercase()) == Path::new(&b.to_string_lossy().to_lowercase()))
}

#[derive(Default)]
pub(super) struct History {
    pub(super) entries: Vec<PathBuf>,
    file: Option<PathBuf>,
    write_failed: bool,
}

impl History {
    pub(super) fn load() -> Self {
        let legacy = std::env::current_exe().map(|exe| exe.with_file_name(FILE)).unwrap_or_else(|_| FILE.into());
        let file = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| PathBuf::from(dir).join("TroquelesVicente").join(FILE))
            .unwrap_or_else(|| legacy.clone());
        Self::from_file(file, &legacy)
    }

    pub(super) fn from_file(file: PathBuf, legacy: &Path) -> Self {
        let migrate = !file.exists() && legacy.is_file();
        let mut history = Self {
            entries: Self::read(if migrate { legacy } else { &file }).unwrap_or_default(),
            file: Some(file),
            write_failed: false,
        };
        if migrate && !history.entries.is_empty() {
            history.persist();
        }
        history
    }

    fn read(path: &Path) -> Option<Vec<PathBuf>> {
        let saved: Vec<PathBuf> = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        let mut entries = Vec::<PathBuf>::new();
        for path in saved {
            if supported(&path) && !entries.iter().any(|p| same_file(p, &path)) {
                entries.push(path);
                if entries.len() == LIMIT {
                    break;
                }
            }
        }
        Some(entries)
    }

    fn reload(&mut self) {
        // Another instance may have opened a file. Never discard newer in-memory
        // entries when this process could not write its last update.
        if !self.write_failed {
            if let Some(entries) = self.file.as_deref().and_then(Self::read) {
                self.entries = entries;
            }
        }
    }

    fn persist(&mut self) {
        let Some(file) = &self.file else { return };
        let save = || -> io::Result<()> {
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            project::write_atomic(file, |out| {
                serde_json::to_writer_pretty(out, &self.entries).map_err(io::Error::other)
            })
        };
        self.write_failed = save().is_err();
    }

    pub(super) fn opened(&mut self, path: &Path) {
        if !supported(path) {
            return;
        }
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        self.reload();
        self.entries.retain(|p| !same_file(p, &path));
        self.entries.insert(0, path);
        self.entries.truncate(LIMIT);
        self.persist();
    }

    pub(super) fn button(&mut self, ui: &mut egui::Ui, name: &str, stopwatch: bool) -> Option<PathBuf> {
        let id = egui::Id::new(name);
        let popup = id.with("popup");
        let selection = id.with("selection");
        let open = ui.memory(|m| m.is_popup_open(popup));
        let (_, rect) = ui.allocate_space(egui::vec2(if stopwatch { 28. } else { 24. }, 24.));
        let response = ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_text(format!("Recientes · Últimos {LIMIT} archivos abiertos"));
        let visuals = ui.style().interact_selectable(&response, open);
        let painter = ui.painter();
        if stopwatch || response.hovered() || open {
            painter.rect_filled(rect, 5., visuals.weak_bg_fill);
        }
        if stopwatch {
            let color = if response.hovered() || open {
                visuals.text_color()
            } else if ui.visuals().dark_mode {
                Color32::from_rgb(56, 189, 248)
            } else {
                Color32::from_rgb(3, 105, 161)
            };
            painter.rect_stroke(rect, 5., visuals.bg_stroke, egui::StrokeKind::Inside);
            icons::draw_recent_stopwatch_icon(painter, rect.shrink(2.5), color);
        } else {
            let center = rect.center();
            let stroke = Stroke::new(1.5_f32, visuals.text_color());
            painter.circle_stroke(center, 7.5, stroke);
            painter.line_segment([center + egui::vec2(0., -4.5), center], stroke);
            painter.line_segment([center, center + egui::vec2(3.5, 2.)], stroke);
        }
        if response.clicked() {
            self.reload();
            ui.data_mut(|d| d.insert_temp(selection, 0usize));
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let mut chosen = None;
        egui::popup_below_widget(ui, popup, &response, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            ui.set_width((ui.ctx().screen_rect().width() - 32.).clamp(220., 395.));
            // ScrollArea otherwise inherits egui's 400-point default area height,
            // clipping the last two rows even on large displays.
            ui.set_max_height((ui.ctx().screen_rect().bottom() - rect.bottom() - 24.).max(96.));
            ui.horizontal(|ui| {
                ui.strong("Archivos recientes");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small("Flechas / Tab · Enter");
                });
            });
            ui.separator();
            if self.write_failed {
                ui.small("No se pudo guardar el historial en disco.");
            }
            let count = self.entries.len();
            if count == 0 {
                ui.label("Todavía no has abierto ningún archivo.");
                return;
            }
            let mut selected = ui.data(|d| d.get_temp::<usize>(selection)).unwrap_or(0).min(count - 1);
            let (next, prev, enter) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)
                        || i.consume_key(egui::Modifiers::NONE, Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)
                        || i.consume_key(egui::Modifiers::SHIFT, Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, Key::Enter),
                )
            });
            if next {
                selected = (selected + 1) % count;
            }
            if prev {
                selected = (selected + count - 1) % count;
            }
            if enter {
                chosen = Some(self.entries[selected].clone());
            }
            let mut list = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, true]);
            if response.clicked() {
                list = list.vertical_scroll_offset(0.);
            }
            list.show(ui, |ui| {
                for (idx, path) in self.entries.iter().enumerate() {
                    let (r, row) =
                        ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.), egui::Sense::click());
                    if row.hovered() && ui.input(|i| i.pointer.delta() != EguiVec2::ZERO) {
                        selected = idx;
                    }
                    if idx == selected && (next || prev) {
                        row.scroll_to_me(None);
                    }
                    let visuals = ui.style().interact_selectable(&row, idx == selected);
                    let p = ui.painter();
                    p.rect_filled(r, 5., visuals.weak_bg_fill);
                    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
                    let badge =
                        Rect::from_center_size(Pos2::new(r.left() + 29., r.center().y), egui::vec2(44., 24.));
                    let accent = match ext.as_str() {
                        "JSON" => Color32::from_rgb(22, 163, 74),
                        "AI" | "PDF" => Color32::from_rgb(225, 85, 68),
                        "SVG" => Color32::from_rgb(14, 165, 233),
                        _ => Color32::from_rgb(217, 119, 6),
                    };
                    p.rect_stroke(badge, 5., Stroke::new(1_f32, accent), egui::StrokeKind::Inside);
                    p.text(badge.center(), Align2::CENTER_CENTER, ext, FontId::proportional(11.), accent);
                    let p = p.with_clip_rect(r.shrink(3.));
                    let x = badge.right() + 9.;
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    p.text(
                        Pos2::new(x, r.top() + 13.),
                        Align2::LEFT_CENTER,
                        format!("{}.  {file}", idx + 1),
                        FontId::proportional(13.5),
                        visuals.text_color(),
                    );
                    let folder = path.parent().unwrap_or(Path::new("")).display().to_string();
                    let label = match folder.char_indices().rev().nth(42) {
                        Some((at, _)) if at > 0 => format!("…{}", &folder[at..]),
                        _ => folder,
                    };
                    p.text(
                        Pos2::new(x, r.top() + 30.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(11.),
                        ui.visuals().weak_text_color(),
                    );
                    if row.on_hover_text(path.display().to_string()).clicked() {
                        chosen = Some(path.clone());
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(selection, selected));
        });
        if chosen.is_some() {
            ui.memory_mut(|m| m.close_popup());
        }
        chosen
    }
}
