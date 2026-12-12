// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The Files page: one folder of the working tree as it is on disk, beside the selected file.

use eframe::egui;
use lore::interface::LoreFileAction;

use super::Instance;
use super::LAST_CHANGES;
use super::View;
use super::changes::FileAction;
use super::changes::markdown_toggle;
use super::finder::Finder;
use super::finder::Purpose;
use super::parts::FILE_ROW;
use super::parts::LINE_HEIGHT;
use super::parts::REVEAL;
use super::parts::bar;
use super::parts::change_label;
use super::parts::divider;
use super::parts::empty_list;
use super::parts::heading;
use super::parts::inset;
use super::parts::list_progress;
use super::parts::listing_page;
use super::parts::preview_view;
use super::parts::title;
use crate::files::FolderEntry;
use crate::files::Preview;
use crate::files::split_path;
use crate::icon::Icon;
use crate::theme;
use crate::words;

/// The widths of the columns after a file's name; 0 leaves a column out.
#[derive(Clone, Copy)]
struct Columns {
    change: f32,
    by: f32,
    size: f32,
}

impl Columns {
    /// The columns a list this wide has room for.
    fn of(width: f32) -> Self {
        Self {
            change: if width < 480.0 { 0.0 } else { width * 0.28 },
            by: if width < 600.0 { 0.0 } else { 120.0 },
            size: 72.0,
        }
    }

    /// Draws a row's columns from its right end, then its name in what is left of it.
    fn draw(
        self,
        ui: &mut egui::Ui,
        size: &str,
        by: &str,
        change: &str,
        name: impl FnOnce(&mut egui::Ui),
    ) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let height = ui.available_height();
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(egui::vec2(self.size, height), layout, |ui| {
                ui.set_min_width(self.size);
                theme::line(ui, size, theme::TEXT_SOFT);
            });
            for (width, text) in [(self.by, by), (self.change, change)] {
                if width > 0.0 {
                    theme::cell(ui, width, |ui| {
                        theme::line(ui, text, theme::TEXT_SOFT);
                    });
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), name);
        });
    }
}

impl Instance {
    /// Draws the page.
    pub(super) fn files_page(&mut self, ui: &mut egui::Ui) {
        if self.browsed.is_some() {
            let width = ui.available_width();
            egui::Panel::right("file")
                .resizable(true)
                .default_size((width * 0.34).clamp(250.0, 360.0))
                .size_range(220.0..=(width * 0.7).max(230.0))
                .frame(listing_page())
                .show(ui, |ui| self.file_details(ui));
        }
        egui::CentralPanel::default()
            .frame(listing_page())
            .show(ui, |ui| {
                self.folder_bar(ui);
                ui.add_space(8.0);
                self.folder(ui);
            });
    }

    /// The way to the folder shown, with each folder on it a button, and finding a file.
    fn folder_bar(&mut self, ui: &mut egui::Ui) {
        let mut go = None;
        let mut reveal = false;
        let compact = ui.available_width() < 560.0;
        let folder = self.browser.folder.clone();
        bar(ui, |ui| {
            reveal = theme::action_or_icon(ui, Icon::FolderOut, REVEAL, compact).clicked();
            if theme::action_or_icon(ui, Icon::Search, "Find a file", compact).clicked() {
                self.finder = Some(Finder::new(Purpose::File));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let root = self.title();
                if folder.is_empty() {
                    ui.add_space(theme::ROW_MARGIN);
                    heading(ui, root);
                    return;
                }
                ui.spacing_mut().item_spacing.x = 2.0;
                if theme::quiet(ui, root).clicked() {
                    go = Some(String::new());
                }
                let ends = folder.match_indices('/').map(|(end, _)| end);
                for end in ends {
                    Icon::ChevronRight.show(ui, 12.0, theme::TEXT_WEAK);
                    let name = split_path(&folder[..end]).0;
                    if theme::quiet(ui, name.to_owned()).clicked() {
                        go = Some(folder[..end].to_owned());
                    }
                }
                Icon::ChevronRight.show(ui, 12.0, theme::TEXT_WEAK);
                ui.add_space(theme::ROW_MARGIN - 2.0);
                heading(ui, split_path(&folder).0);
            });
        });
        if reveal {
            let path = self.tree.disk_path(&folder);
            self.reveal(&path);
        }
        if let Some(folder) = go {
            self.show_folder(&folder);
        }
    }

    fn show_folder(&mut self, folder: &str) {
        self.browser.show(&self.tree, folder);
        self.browsed = None;
        self.browsed_history = None;
    }

    /// Shows the file at `path` in its folder.
    pub(super) fn browse_to(&mut self, ctx: &egui::Context, path: &str) {
        self.view = View::Files;
        self.browser.show(&self.tree, split_path(path).1);
        self.select_file(ctx, path);
    }

    /// Shows the file at `path` beside its folder, with its last commits.
    fn select_file(&mut self, ctx: &egui::Context, path: &str) {
        let before = self.browsed.take();
        self.browsed = Some(self.read_open(ctx, before, path));
        // A file not yet committed has no history to ask for.
        let added = self.is_added(path);
        self.browsed_history = (!added).then(|| self.read_file_history(ctx, path, LAST_CHANGES));
    }

    /// The file at `path` is new, so no commit holds it.
    pub(super) fn is_added(&self, path: &str) -> bool {
        let mark = self.tree.mark(path);
        mark.is_some_and(|mark| mark.action == LoreFileAction::Add)
    }

    /// The folders and files of the folder shown.
    fn folder(&mut self, ui: &mut egui::Ui) {
        let columns = Columns::of(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let header = egui::vec2(ui.available_width(), 28.0);
        let (header, _) = ui.allocate_exact_size(header, egui::Sense::hover());
        let mut header = ui.new_child(
            egui::UiBuilder::new().max_rect(header.shrink2(egui::vec2(theme::ROW_MARGIN, 0.0))),
        );
        columns.draw(&mut header, "Size", "By", "Last change", |ui| {
            theme::line(ui, "Name", theme::TEXT_SOFT);
        });
        let entries = &self.browser.entries;
        if entries.is_empty() {
            empty_list(ui, "This folder is empty");
            return;
        }
        let mut asked = None;
        let mut unread = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            FILE_ROW,
            entries.len(),
            |ui, range| {
                for entry in &entries[range] {
                    if let Some(action) = self.folder_entry(ui, entry, columns) {
                        asked = Some((entry.path.clone(), entry.folder, action));
                    }
                    if unread.is_none()
                        && !entry.folder
                        && !self.is_added(&entry.path)
                        && !self.last_changes.contains_key(&entry.path)
                    {
                        unread = Some(entry.path.clone());
                    }
                }
            },
        );
        // ponytail: one call per file in view, one at a time; ask for a whole folder at once if
        // the library learns to.
        if columns.change > 0.0
            && self.last_change.is_none()
            && let Some(path) = unread
        {
            self.last_change = Some(self.read_file_history(ui.ctx(), &path, 1));
        }
        match asked {
            Some((path, true, FileAction::Open)) => self.show_folder(&path),
            Some((path, false, FileAction::Open)) => self.select_file(ui.ctx(), &path),
            Some((path, folder, action)) => self.act_on_file(ui.ctx(), &path, folder, action),
            None => {}
        }
    }

    /// One row of the folder shown. Returns what the user asked to do with it.
    fn folder_entry(
        &self,
        ui: &mut egui::Ui,
        entry: &FolderEntry,
        columns: Columns,
    ) -> Option<FileAction> {
        let last = self.last_changes.get(&entry.path).and_then(Option::as_ref);
        let size = if entry.folder {
            String::new()
        } else {
            words::size(entry.size)
        };
        let change = last.map_or_else(String::new, |row| {
            let title = self.title_of(&row.revision);
            title.unwrap_or_else(|| row.summary().to_owned())
        });
        let by = last.map_or_else(String::new, |row| self.person(&row.created_by));
        let selected = !entry.folder
            && self
                .browsed
                .as_ref()
                .is_some_and(|file| file.path == entry.path);
        let name = split_path(&entry.path).0;
        let (response, ()) = theme::row(ui, FILE_ROW, selected, name, |ui, _| {
            let compact = ui.available_width() < 640.0;
            columns.draw(ui, &size, &by, &change, |ui| {
                theme::from_right(
                    ui,
                    |ui| {
                        ui.add_space(8.0);
                        if let Some(lock) = self.lock_on(&entry.path) {
                            self.lock_label(ui, lock, true);
                            ui.add_space(6.0);
                        }
                        if let Some(mark) = entry.mark {
                            change_label(ui, mark, compact);
                        } else if entry.holds_changes {
                            Icon::Pencil
                                .show(ui, 14.0, theme::WARNING)
                                .on_hover_text("Holds changed files");
                        }
                    },
                    |ui| {
                        let icon = if entry.folder {
                            Icon::Folder
                        } else {
                            Icon::of_file(name)
                        };
                        icon.show(ui, 17.0, theme::TEXT_SOFT);
                        ui.add_space(4.0);
                        theme::line(ui, name, theme::TEXT);
                    },
                );
            });
        });
        let mut asked = None;
        response.context_menu(|ui| asked = self.file_menu(ui, &entry.path, entry.folder));
        if response.clicked() {
            asked = asked.or(Some(FileAction::Open));
        }
        asked
    }

    /// The selected file: its preview, what can be done with it, and its last commits.
    fn file_details(&mut self, ui: &mut egui::Ui) {
        let Some(file) = &self.browsed else {
            return;
        };
        let path = file.path.clone();
        let (name, folder) = split_path(&path);
        let mut close = false;
        let mut asked = None;
        let mut source = self.markdown_source;
        bar(ui, |ui| {
            close = theme::icon_button(ui, Icon::Close, "Close").clicked();
            title(ui, |ui| {
                Icon::of_file(name).show(ui, 17.0, theme::TEXT_SOFT);
                ui.add_space(4.0);
                heading(ui, name).on_hover_text(&path);
            });
        });
        let entry = self.browser.entries.iter().find(|entry| entry.path == path);
        let size = entry.map_or_else(String::new, |entry| words::size(entry.size));
        let place = if folder.is_empty() {
            size
        } else {
            format!("{folder}, {size}")
        };
        inset(ui, |ui| theme::line(ui, place, theme::TEXT_WEAK));
        ui.add_space(8.0);
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let height = match &file.preview {
                    Preview::Text(text) => {
                        let most = (ui.ctx().content_rect().height() * 0.4).max(160.0);
                        ((text.line_count() + 1) as f32 * LINE_HEIGHT).min(most)
                    }
                    Preview::Image { .. } => 200.0,
                    Preview::Binary { .. } | Preview::Missing => 0.0,
                };
                if height > 0.0 {
                    let size = egui::vec2(ui.available_width(), height);
                    ui.allocate_ui(size, |ui| {
                        ui.set_min_size(size);
                        ui.set_max_height(height);
                        ui.push_id("preview", |ui| preview_view(ui, &file.preview, source));
                    });
                    ui.add_space(8.0);
                } else {
                    let text = match &file.preview {
                        Preview::Missing => "The file is not in the working tree",
                        _ => "No preview for this kind of file",
                    };
                    inset(ui, |ui| theme::line(ui, text, theme::TEXT_WEAK));
                    ui.add_space(8.0);
                }
                asked = self.file_actions(ui, &path, &file.preview, &mut source);
                divider(ui);
                clicked = self.last_commits(ui);
            });
        self.markdown_source = source;
        if close {
            self.browsed = None;
            self.browsed_history = None;
        } else if let Some(action) = asked {
            self.act_on_file(ui.ctx(), &path, false, action);
        } else if let Some(revision) = clicked {
            self.open_file_history(ui.ctx(), &path);
            self.select_revision(ui.ctx(), &revision);
        }
    }

    /// What can be done with the selected file. Returns what the user asked for.
    fn file_actions(
        &self,
        ui: &mut egui::Ui,
        path: &str,
        preview: &Preview,
        source: &mut bool,
    ) -> Option<FileAction> {
        let mut asked = None;
        ui.spacing_mut().interact_size.y = 32.0;
        ui.spacing_mut().item_spacing.y = 2.0;
        markdown_toggle(ui, preview, source, false);
        if self.tree.mark(path).is_some()
            && theme::action(ui, Icon::Pencil, "Show its changes").clicked()
        {
            asked = Some(FileAction::Open);
        }
        if theme::action(ui, Icon::FolderOut, REVEAL).clicked() {
            asked = Some(FileAction::Reveal);
        }
        let lock = self.lock_on(path);
        ui.add_enabled_ui(self.idle() && !self.status.local_only(), |ui| match lock {
            Some(lock) => {
                let holder = self.person(&lock.owner);
                let label = if self.holds(lock) {
                    "Unlock".to_owned()
                } else {
                    format!("Locked by {holder}")
                };
                let unlock = ui.add_enabled_ui(self.holds(lock), |ui| {
                    theme::action(ui, Icon::Unlock, &label).clicked()
                });
                if unlock.inner {
                    asked = Some(FileAction::Unlock);
                }
            }
            None => {
                if theme::action(ui, Icon::Lock, "Lock").clicked() {
                    asked = Some(FileAction::Lock);
                }
            }
        });
        if theme::action(ui, Icon::History, "File history").clicked() {
            asked = Some(FileAction::History);
        }
        asked
    }

    /// The last commits that changed the selected file. Returns the one clicked.
    fn last_commits(&self, ui: &mut egui::Ui) -> Option<String> {
        inset(ui, |ui| heading(ui, "Last changes"));
        ui.add_space(4.0);
        let Some(file) = &self.browsed_history else {
            inset(ui, |ui| {
                theme::line(ui, "Not committed yet", theme::TEXT_WEAK)
            });
            return None;
        };
        let revisions = &file.model.revisions;
        if list_progress(ui, &file.model.progress, revisions.is_empty()) {
            return None;
        }
        if revisions.is_empty() {
            inset(ui, |ui| {
                theme::line(ui, "Not committed yet", theme::TEXT_WEAK)
            });
        }
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in revisions {
            if self.commit_lines(ui, row, None) {
                clicked = Some(row.revision.clone());
            }
        }
        clicked
    }
}
