use super::*;
use std::mem::swap;

// The active document lives in the running CadApp. Only inactive documents
// occupy slots, in display order, and their own tab lists remain empty.
#[derive(Default)]
pub(super) struct Tabs {
    pub(super) active: usize,
    others: Vec<Box<CadApp>>,
    serial: usize,
    reveal: bool,
}

impl CadApp {
    fn tab_at(&self, index: usize) -> &Self {
        if index == self.tabs.active {
            self
        } else {
            &self.tabs.others[index - usize::from(index > self.tabs.active)]
        }
    }

    pub(super) fn tab_title(&self) -> String {
        if let Some(name) = self.last_project_path.as_ref().and_then(|p| p.file_name()) {
            name.to_string_lossy().into_owned()
        } else if !self.tab_label.is_empty() {
            self.tab_label.clone()
        } else {
            format!("Sin título {}", self.tab_number)
        }
    }

    pub(super) fn open_tab_for(&self, path: &std::path::Path) -> Option<usize> {
        (0..=self.tabs.others.len()).find(|&i| {
            self.tab_at(i)
                .last_project_path
                .as_deref()
                .is_some_and(|p| {
                    p == path
                        || (cfg!(windows) && p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
                })
        })
    }

    pub(super) fn prepare_tab(&mut self) {
        self.commit_text_edit();
        if self.last_project_path.is_some()
            || !self.tab_label.is_empty()
            || self.doc.can_undo()
            || self.doc.can_redo()
            || self.has_unsaved_changes()
        {
            self.new_tab();
        }
    }

    pub(super) fn new_tab(&mut self) {
        self.tabs.serial = self.tabs.serial.max(1) + 1;
        let mut blank = Box::<Self>::default();
        blank.tab_number = self.tabs.serial;
        blank.light_canvas = self.light_canvas;
        blank.show_grid = self.show_grid;
        self.tabs.others.push(blank);
        self.switch_tab(self.tabs.others.len());
    }

    pub(super) fn next_tab(&mut self) {
        self.switch_tab((self.tabs.active + 1) % (self.tabs.others.len() + 1));
    }

    pub(super) fn switch_tab(&mut self, index: usize) {
        let old = self.tabs.active;
        if old == index || index > self.tabs.others.len() {
            return;
        }
        self.commit_text_edit();
        let mut next = self.tabs.others.remove(index - usize::from(index > old));
        // Keep the renderer, library sync, preferences and clipboard in the
        // foreground. The selected model, cameras and histories are per tab.
        macro_rules! shared {
            ($($field:ident),*) => { $(swap(&mut self.$field, &mut next.$field);)* };
        }
        shared!(
            tabs,
            dwg_search,
            gpu_info,
            photo_renderer_3d,
            light_mode,
            folders,
            part_placement,
            clipboard,
            pending_os_clipboard_sync,
            recent_files,
            library,
            lib_sync_startup_done,
            lib_sync_dirty,
            lib_sync_manual,
            lib_sync_push_after,
            lib_sync_last_ok,
            lib_sync_error,
            lib_sync_rx,
            lib_sync_in_flight_mode
        );
        swap(
            &mut self.library.active_model_num,
            &mut next.library.active_model_num,
        );
        swap(self, &mut next);
        self.tabs
            .others
            .insert(old - usize::from(index < old), next);
        self.tabs.active = index;
        self.tabs.reveal = true;
        self.last_frame_time = Instant::now();
        if let Some(renderer) = &mut self.photo_renderer_3d {
            renderer.invalidate_project();
        }
    }

    pub(super) fn close_tab(&mut self, index: usize) {
        let original = self.tabs.active;
        self.switch_tab(index);
        if !self.confirm_replace() {
            self.switch_tab(original);
            return;
        }
        if self.tabs.others.is_empty() {
            self.new_tab();
        }
        let target = if original != index {
            original
        } else if index > 0 {
            index - 1
        } else {
            1
        };
        self.switch_tab(target);
        self.tabs.others.remove(index - usize::from(index > target));
        self.tabs.active -= usize::from(index < target);
    }

    pub(super) fn confirm_all_tabs(&mut self) -> bool {
        let start = self.tabs.active;
        let count = self.tabs.others.len() + 1;
        for offset in 0..count {
            self.switch_tab((start + offset) % count);
            if !self.confirm_replace() {
                return false;
            }
        }
        true
    }

    pub(super) fn project_tabs(&mut self, ctx: &egui::Context, bg: Color32, accent: Color32) {
        let mut select = None;
        let mut close = None;
        let mut new = false;
        let reveal = std::mem::take(&mut self.tabs.reveal);
        egui::TopBottomPanel::top("project_tabs")
            .frame(
                egui::Frame::NONE
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(10, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    new = ui
                        .button(RichText::new("+ Nuevo archivo").color(accent).strong())
                        .on_hover_text("Crear un proyecto en blanco (Ctrl+N)")
                        .clicked();
                    ui.separator();
                    egui::ScrollArea::horizontal()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for index in 0..=self.tabs.others.len() {
                                    let tab = self.tab_at(index);
                                    let active = index == self.tabs.active;
                                    let title = tab.tab_title();
                                    let tip = tab
                                        .last_project_path
                                        .as_ref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_else(|| title.clone());
                                    ui.push_id(tab.tab_number, |ui| {
                                        let label = ui
                                            .selectable_label(active, title)
                                            .on_hover_text(format!("{tip} · Ctrl+< para cambiar"));
                                        if label.clicked() {
                                            select = Some(index);
                                        }
                                        if label.middle_clicked()
                                            || ui
                                                .small_button("×")
                                                .on_hover_text("Cerrar proyecto (Ctrl+W)")
                                                .clicked()
                                        {
                                            close = Some(index);
                                        }
                                        if active && reveal {
                                            ui.scroll_to_rect(label.rect, None);
                                        }
                                    });
                                    ui.separator();
                                }
                            });
                        });
                });
            });
        if new {
            self.new_tab();
        } else if let Some(i) = close {
            self.close_tab(i);
        } else if let Some(i) = select {
            self.switch_tab(i);
        }
        if self.tabs.reveal || reveal {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            ctx.request_repaint();
        }
    }
}
