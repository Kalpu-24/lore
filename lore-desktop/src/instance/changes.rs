// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The Home page: the changed files, the next commit, and beside them the branch's latest
//! commits or the file that is open. What can be done with a file is the same on every page.

use std::collections::HashSet;

use eframe::egui;
use lore::interface::LoreFileAction;

use super::BEHIND;
use super::Instance;
use super::NO_REMOTE;
use super::SYNCING;
use super::View;
use super::finder::Finder;
use super::finder::Purpose;
use super::parts::ANYONE;
use super::parts::CONTEXT;
use super::parts::FILE_ROW;
use super::parts::PAGE_MARGIN;
use super::parts::REVEAL;
use super::parts::TALL_ROW;
use super::parts::WHOLE_FILE;
use super::parts::bar;
use super::parts::change_label;
use super::parts::diff_counts;
use super::parts::diff_view;
use super::parts::empty_list;
use super::parts::file_label;
use super::parts::filter_button;
use super::parts::filter_field;
use super::parts::heading;
use super::parts::inset;
use super::parts::list_progress;
use super::parts::listing_page;
use super::parts::page;
use super::parts::path_label;
use super::parts::preview_view;
use super::parts::title;
use crate::files::IgnoreFile;
use crate::files::Preview;
use crate::files::Staged;
use crate::files::TreeRow;
use crate::files::add_ignore_rule;
use crate::files::split_path;
use crate::icon::Icon;
use crate::locks::LockRow;
use crate::status::Progress;
use crate::status::Section;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// How far a row of the tree is in from the folder that holds it.
const INDENT: f32 = 18.0;
/// How wide the chevron of a folder in the tree is.
const CHEVRON: f32 = 12.0;

/// Commits the ticked files from the message field.
const COMMIT_KEY: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);

/// What the user asked to do with a file or folder of the working tree.
#[derive(Clone, Copy)]
pub enum FileAction {
    /// Show a file, or open or close a folder.
    Open,
    /// Stage what changed at the path, or unstage it where all of it is staged.
    Tick,
    Revert,
    Lock,
    Unlock,
    /// Return a settled file to conflict.
    Unsettle,
    Ignore(IgnoreFile),
    History,
    Reveal,
}

impl Instance {
    /// Draws the page.
    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let rest = egui::CentralPanel::default().frame(page(egui::Margin::ZERO));
        if self.open.is_some() {
            egui::Panel::left("changes")
                .resizable(true)
                .default_size((width * 0.37).clamp(280.0, 400.0))
                .size_range(240.0..=(width * 0.6).max(250.0))
                .frame(page(egui::Margin::ZERO))
                .show(ui, |ui| self.changes(ui, true));
            rest.show(ui, |ui| self.open_file(ui));
        } else {
            egui::Panel::right("latest")
                .resizable(true)
                .default_size((width * 0.34).clamp(250.0, 360.0))
                .size_range(220.0..=(width * 0.6).max(230.0))
                .frame(listing_page())
                .show(ui, |ui| self.latest_commits(ui));
            rest.show(ui, |ui| {
                let compact = ui.available_width() < 500.0;
                self.changes(ui, compact);
            });
        }
    }

    /// The changed files or all of them, over the next commit.
    fn changes(&mut self, ui: &mut egui::Ui, compact: bool) {
        egui::Panel::bottom("commit")
            .frame(page(egui::Margin::symmetric(24, 20)))
            .show(ui, |ui| self.commit_box(ui, compact));
        egui::CentralPanel::default()
            .frame(listing_page())
            .show(ui, |ui| {
                self.changes_bar(ui, compact);
                if filter_field(ui, &mut self.tree_filter, "Find a changed file") {
                    let search = self.tree_filter.clone().unwrap_or_default();
                    self.tree.set_search(&search);
                }
                ui.add_space(8.0);
                self.changed_files(ui, compact);
            });
    }

    /// The bar over the files: ticking every changed one, whether all files are listed or the
    /// changed ones and how many there are, and how they are listed.
    fn changes_bar(&mut self, ui: &mut egui::Ui, compact: bool) {
        let staged = self.status.files(Section::Staged).len();
        let unstaged = self.status.files(Section::Unstaged).len();
        let changed = self.status.changed();
        let idle = self.idle();
        let all = self.tree.all();
        let mut change = None;
        let mut show_all = None;
        bar(ui, |ui| {
            ui.add_enabled_ui(idle && staged > 0, |ui| {
                let revert = theme::action_or_icon(ui, Icon::Undo, "Revert", compact)
                    .on_hover_text("Discard the changes to the ticked files")
                    .on_disabled_hover_text("Tick the files to revert");
                if revert.clicked() {
                    let paths = self.status.paths(Section::Staged);
                    self.pending_confirm = Some(self.revert(paths));
                }
            });
            if all {
                let find = theme::action_or_icon(ui, Icon::Search, "Find a file", compact)
                    .on_hover_text("Find a file anywhere in the working tree");
                if find.clicked() {
                    self.finder = Some(Finder::new(Purpose::File));
                }
            } else {
                let (icon, label) = if self.tree.folders() {
                    (Icon::Sort, "One list")
                } else {
                    (Icon::Folder, "Folders")
                };
                if theme::action_or_icon(ui, icon, label, compact).clicked() {
                    self.tree.set_folders(!self.tree.folders());
                }
                if filter_button(ui, &mut self.tree_filter, "Filter", compact) {
                    self.tree.set_search("");
                }
            }
            title(ui, |ui| {
                let ticked = match staged {
                    0 => Some(false),
                    _ if staged == changed => Some(true),
                    _ => None,
                };
                ui.add_enabled_ui(idle && staged + unstaged > 0, |ui| {
                    let all = theme::checkbox(ui, ticked, "Tick every changed file")
                        .on_hover_text("Tick or clear every changed file");
                    if all.clicked() {
                        // An empty path is the whole instance.
                        let everything = vec![String::new()];
                        change = Some(if unstaged == 0 {
                            Change::Unstage(everything)
                        } else {
                            Change::Stage(everything)
                        });
                    }
                });
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                let changes = if compact {
                    changed.to_string()
                } else {
                    words::count(changed, "change")
                };
                for (shows_all, label) in [(false, changes), (true, "All files".to_owned())] {
                    let label = theme::semibold(label, 13.5);
                    let button = egui::Button::selectable(all == shows_all, label);
                    let hover = if shows_all {
                        "Every file of the working tree, in its folders"
                    } else {
                        "The files changed since the last commit"
                    };
                    if ui.add(button).on_hover_text(hover).clicked() && all != shows_all {
                        show_all = Some(shows_all);
                    }
                }
                if staged > 0 && !compact {
                    ui.add_space(8.0);
                    theme::line(ui, format!("{staged} selected"), theme::TEXT_SOFT);
                }
            });
        });
        if let Some(all) = show_all {
            self.tree_filter = None;
            self.tree.set_search("");
            self.tree.set_all(all);
        }
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// Shows the file at `path` open on the Home page, among all the files in their folders.
    #[lore_macro::test_pub]
    pub(super) fn show_file(&mut self, ctx: &egui::Context, path: &str) {
        self.tree_filter = None;
        self.tree.set_search("");
        self.tree.reveal_file(path);
        self.open_changed(ctx, path);
    }

    /// The changed files in one list or in their folders, or all the files in their folders.
    fn changed_files(&mut self, ui: &mut egui::Ui, compact: bool) {
        let rows = &self.tree.rows;
        if rows.is_empty() {
            if self.tree.all() {
                empty_list(ui, "The working tree holds no files");
            } else if self.status.changed() > 0 {
                empty_list(ui, "No changed file has that name");
            } else if self.status.revision.is_some() {
                empty_list(ui, "Nothing has changed since the last commit");
            } else if self.status.is_running() {
                list_progress(ui, &Progress::Running, true);
            }
            return;
        }
        let mut asked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            FILE_ROW,
            rows.len(),
            |ui, range| {
                for row in &rows[range] {
                    if let Some(action) = self.changed_file(ui, row, compact) {
                        asked = Some((row.path.clone(), row.folder, action));
                    }
                }
            },
        );
        if let Some((path, folder, action)) = asked {
            self.act_on_file(ui.ctx(), &path, folder, action);
        }
    }

    /// One row of the files shown. Returns what the user asked to do with it.
    fn changed_file(&self, ui: &mut egui::Ui, row: &TreeRow, compact: bool) -> Option<FileAction> {
        let idle = self.idle();
        let staged = self.tree.staged(&row.path);
        let conflict = row.mark.is_some_and(|mark| mark.conflict);
        let lock = self.lock_on(&row.path);
        let others = lock.is_some_and(|lock| !self.holds(lock));
        let selected = !row.folder && self.open.as_ref().is_some_and(|file| file.path == row.path);
        let tree = !self.tree.flat();
        let mut asked = None;
        let (response, ()) = theme::row(ui, FILE_ROW, selected, &row.path, |ui, over| {
            // A conflict is not committed until it is settled.
            ui.add_enabled_ui(idle && !conflict, |ui| {
                let ticked = match staged {
                    Some(Staged::All) => Some(!conflict),
                    Some(Staged::Partly) => None,
                    Some(Staged::No) => Some(false),
                    // Nothing at or under it changed, so there is nothing to commit.
                    None => {
                        ui.add_space(theme::CHECKBOX);
                        return;
                    }
                };
                let tick = theme::checkbox(ui, ticked, &format!("Tick {}", row.path))
                    .on_hover_text("Tick to commit its changes")
                    .on_disabled_hover_text(if conflict {
                        "Settle the conflict first"
                    } else {
                        "Working…"
                    });
                if tick.clicked() {
                    asked = Some(FileAction::Tick);
                }
            });
            ui.add_space(4.0);
            if tree {
                indent_guides(ui, row.depth);
            }
            theme::from_right(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(mark) = row.mark {
                        change_label(ui, mark, compact);
                        ui.add_space(8.0);
                    }
                    if over && idle && !row.folder {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if theme::icon_button(ui, Icon::FolderOut, REVEAL).clicked() {
                            asked = Some(FileAction::Reveal);
                        }
                        // Among all files an ignored one is offered too, and its history is empty:
                        // the tree reads no ignore rules.
                        let added = row
                            .mark
                            .is_some_and(|mark| mark.action == LoreFileAction::Add);
                        if !added && theme::icon_button(ui, Icon::History, "File history").clicked()
                        {
                            asked = Some(FileAction::History);
                        }
                        asked = asked.or(self.lock_button(ui, lock));
                        if staged.is_some()
                            && !conflict
                            && theme::icon_button(ui, Icon::Undo, "Revert…").clicked()
                        {
                            asked = Some(FileAction::Revert);
                        }
                    } else if let Some(lock) = lock {
                        self.lock_label(ui, lock, compact);
                    }
                },
                |ui| {
                    if tree {
                        // Files leave the chevron's room, for their names to line up with the
                        // folders' beside them.
                        let chevron = match (row.folder, row.expanded) {
                            (false, _) => None,
                            (true, true) => Some(Icon::ChevronDown),
                            (true, false) => Some(Icon::ChevronRight),
                        };
                        match chevron {
                            Some(chevron) => chevron.show(ui, CHEVRON, theme::TEXT_WEAK),
                            None => {
                                ui.allocate_exact_size(
                                    egui::Vec2::splat(CHEVRON),
                                    egui::Sense::hover(),
                                )
                                .1
                            }
                        };
                    }
                    let colour = if others {
                        theme::TEXT_SOFT
                    } else {
                        theme::TEXT
                    };
                    let icon = if row.folder {
                        Icon::Folder
                    } else {
                        Icon::of_file(split_path(&row.path).0)
                    };
                    let parent = self.tree.flat() && !compact;
                    path_label(ui, icon, &row.path, parent, colour);
                },
            );
        });
        let response = response.on_hover_text(&row.path);
        response.context_menu(|ui| asked = asked.or(self.file_menu(ui, &row.path, row.folder)));
        if response.clicked() {
            asked = asked.or(Some(FileAction::Open));
        }
        asked
    }

    /// The lock on the file at `path`, preferring one on the current branch.
    pub(super) fn lock_on(&self, path: &str) -> Option<&LockRow> {
        let branch = self.branches.named(self.current_branch());
        self.locks
            .on(path, branch.map_or("", |branch| branch.id.as_str()))
    }

    /// Whether the user holds `lock`, as far as the remote can tell: one without sign-in takes
    /// everyone for the same person.
    pub(super) fn holds(&self, lock: &LockRow) -> bool {
        self.status.user.as_ref().map_or_else(
            || lock.owner == ANYONE,
            |user| user.id == lock.owner || user.name == lock.owner,
        )
    }

    /// Who holds `lock`, beside its icon, drawn from the right.
    pub(super) fn lock_label(&self, ui: &mut egui::Ui, lock: &LockRow, compact: bool) {
        let holder = self.person(&lock.owner);
        let branch = self.branches.name_of(&lock.branch);
        let hover = match branch {
            Some(branch) => format!("Locked by {holder} on {branch}"),
            None => format!("Locked by {holder}"),
        };
        let label = if compact || self.holds(lock) {
            holder
        } else {
            format!("Locked by {holder}")
        };
        ui.scope(|ui| {
            ui.set_max_width(150.0);
            theme::line(ui, label, theme::TEXT_SOFT).on_hover_text(&hover);
        });
        Icon::Lock
            .show(ui, 15.0, theme::TEXT_SOFT)
            .on_hover_text(hover);
    }

    /// The button that locks a file or releases its `lock`, as far as the user may.
    fn lock_button(&self, ui: &mut egui::Ui, lock: Option<&LockRow>) -> Option<FileAction> {
        if self.status.local_only() {
            return None;
        }
        match lock {
            None => theme::icon_button(ui, Icon::Lock, "Lock")
                .clicked()
                .then_some(FileAction::Lock),
            Some(lock) if self.holds(lock) => theme::icon_button(ui, Icon::Unlock, "Unlock")
                .clicked()
                .then_some(FileAction::Unlock),
            Some(lock) => {
                self.lock_label(ui, lock, true);
                None
            }
        }
    }

    /// The menu of what can be done with the file or folder at `path`. Returns what was chosen.
    pub(super) fn file_menu(
        &self,
        ui: &mut egui::Ui,
        path: &str,
        folder: bool,
    ) -> Option<FileAction> {
        let idle = self.idle();
        let local_only = self.status.local_only();
        let mark = self.tree.mark(path);
        let conflict = mark.is_some_and(|mark| mark.conflict);
        let changed = self.tree.staged(path).is_some() && !conflict;
        let resolved = self
            .status
            .files(Section::Staged)
            .iter()
            .any(|file| file.resolved && file.path == path);
        let lock = self.lock_on(path);
        let mut asked = None;
        let mut item = |ui: &mut egui::Ui, icon: Icon, label: &str, on: bool, why: &str, action| {
            let button = egui::Button::new((icon.atom(), label.to_owned()));
            let button = ui.add_enabled(on, button).on_disabled_hover_text(why);
            if button.clicked() {
                asked = Some(action);
            }
        };
        if changed {
            let label = match self.tree.staged(path) {
                Some(Staged::All) => "Untick",
                _ => "Tick to commit",
            };
            item(ui, Icon::Check, label, idle, "Working…", FileAction::Tick);
            item(
                ui,
                Icon::Undo,
                "Revert…",
                idle,
                "Working…",
                FileAction::Revert,
            );
        }
        if resolved {
            let label = "Return to conflict…";
            let syncing = self.syncing();
            let why = if syncing { SYNCING } else { "Working…" };
            let on = idle && !syncing;
            item(ui, Icon::Warning, label, on, why, FileAction::Unsettle);
        }
        if !folder {
            let why = if local_only { NO_REMOTE } else { "Working…" };
            let on = idle && !local_only;
            match lock {
                Some(_) => item(ui, Icon::Unlock, "Unlock", on, why, FileAction::Unlock),
                None => item(ui, Icon::Lock, "Lock", on, why, FileAction::Lock),
            }
            let label = "File history";
            item(ui, Icon::History, label, true, "", FileAction::History);
        }
        item(ui, Icon::FolderOut, REVEAL, true, "", FileAction::Reveal);
        // Ignore rules apply only to paths Lore doesn't track: new and unstaged.
        if mark.is_some_and(|mark| mark.action == LoreFileAction::Add && !mark.staged) {
            ui.separator();
            for (label, file) in [
                ("Ignore for everyone", IgnoreFile::Shared),
                ("Ignore on this computer only", IgnoreFile::Instance),
            ] {
                let action = FileAction::Ignore(file);
                item(ui, Icon::Close, label, idle, "Working…", action);
            }
        }
        asked
    }

    /// The change that discards the changes at `paths`: what is staged of them is unstaged
    /// first, as the library refuses to discard it.
    fn revert(&self, paths: Vec<String>) -> Change {
        let wanted: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let staged: Vec<String> = self
            .status
            .files(Section::Staged)
            .iter()
            .filter(|file| wanted.contains(file.path.as_str()))
            .map(|file| file.path.clone())
            .collect();
        if staged.is_empty() {
            Change::Revert(paths)
        } else {
            Change::Several(vec![Change::Unstage(staged), Change::Revert(paths)])
        }
    }

    /// Does what the user asked with the file or folder at `path`.
    pub(super) fn act_on_file(
        &mut self,
        ctx: &egui::Context,
        path: &str,
        folder: bool,
        action: FileAction,
    ) {
        let paths = vec![path.to_owned()];
        match action {
            FileAction::Open if folder => self.tree.toggle(path),
            FileAction::Open => self.open_changed(ctx, path),
            FileAction::Tick => {
                let change = match self.tree.staged(path) {
                    Some(Staged::All) => Change::Unstage(self.tree.changed_under(path, true)),
                    _ => Change::Stage(self.tree.changed_under(path, false)),
                };
                self.run(ctx, false, change);
            }
            FileAction::Revert => {
                let mut paths = self.tree.changed_under(path, true);
                paths.extend(self.tree.changed_under(path, false));
                self.pending_confirm = Some(self.revert(paths));
            }
            FileAction::Lock => self.run(ctx, false, Change::Lock(paths)),
            FileAction::Unlock => {
                if let Some(branch) = self.lock_on(path).map(|lock| lock.branch.clone()) {
                    self.run(ctx, false, Change::Unlock { branch, paths });
                }
            }
            FileAction::Unsettle => self.pending_confirm = Some(Change::Restart(paths)),
            FileAction::Ignore(file) => match add_ignore_rule(self.tree.root(), file, path, folder)
            {
                Ok(()) => self.run(ctx, true, Change::None),
                Err(err) => {
                    let problem = format!("could not add {path} to the ignore file: {err}");
                    self.status.warning = Some(problem);
                }
            },
            FileAction::History => self.open_file_history(ctx, path),
            FileAction::Reveal => {
                let path = self.tree.disk_path(path);
                self.reveal(&path);
            }
        }
    }

    /// Opens the changed file at `path` on the Home page: its diff where its text changed, or
    /// its preview. One in conflict opens on the Conflicts page.
    pub(super) fn open_changed(&mut self, ctx: &egui::Context, path: &str) {
        let mark = self.tree.mark(path);
        if mark.is_some_and(|mark| mark.conflict) {
            self.open_conflict(path);
            return;
        }
        self.view = View::Home;
        let before = self.open.take();
        let file = self.read_open(ctx, before, path);
        // The diff of an added file would be all of it.
        let added = mark.is_none_or(|mark| mark.action == LoreFileAction::Add);
        match &file.preview {
            Preview::Text(_) | Preview::Missing if !added => {
                // One shown whole stays so when it is read again.
                let shown = self.shown_diff().filter(|diff| diff.path == path);
                let context = shown.map_or(CONTEXT, |diff| diff.context);
                self.open_diff(ctx, path, "", "", context);
            }
            _ => self.close_diff(),
        }
        self.open = Some(file);
    }

    /// Reads the file open on the Home page again. One that is changed no more closes, unless
    /// all the files are shown and it is still on disk.
    #[lore_macro::test_pub]
    pub(super) fn reread_open(&mut self, ctx: &egui::Context) {
        let Some(file) = self.open.as_ref().map(|file| file.path.clone()) else {
            return;
        };
        let kept = match self.tree.mark(&file) {
            Some(mark) => !mark.conflict,
            None => self.tree.all() && self.tree.disk_path(&file).is_file(),
        };
        if !kept {
            self.open = None;
            if matches!(self.diff, Some((View::Home, _))) {
                self.close_diff();
            }
        } else if self.view == View::Home {
            self.open_changed(ctx, &file);
        }
    }

    /// The open file: what can be done with it, over its diff or its preview.
    fn open_file(&mut self, ui: &mut egui::Ui) {
        let Some(file) = &self.open else {
            return;
        };
        let path = file.path.clone();
        let idle = self.idle();
        let changed = self.tree.mark(&path).is_some();
        let lock = self.lock_on(&path);
        let diff = self.shown_diff();
        let mut asked = None;
        let mut close = false;
        let mut source = self.markdown_source;
        egui::Panel::top("open_file")
            .exact_size(56.0)
            .frame(page(egui::Margin::symmetric(PAGE_MARGIN, 0)))
            .show(ui, |ui| {
                let compact = ui.available_width() < 620.0;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().interact_size.y = 32.0;
                    close = theme::icon_button(ui, Icon::Close, "Close").clicked();
                    if changed {
                        ui.add_enabled_ui(idle, |ui| {
                            if theme::action_or_icon(ui, Icon::Undo, "Revert", compact).clicked() {
                                asked = Some(FileAction::Revert);
                            }
                        });
                    }
                    let holds = lock.is_some_and(|lock| self.holds(lock));
                    let (icon, label, action) = if holds {
                        (Icon::Unlock, "Unlock", FileAction::Unlock)
                    } else {
                        (Icon::Lock, "Lock", FileAction::Lock)
                    };
                    let lockable = idle && !self.status.local_only() && (holds || lock.is_none());
                    ui.add_enabled_ui(lockable, |ui| {
                        if theme::action_or_icon(ui, icon, label, compact).clicked() {
                            asked = Some(action);
                        }
                    });
                    if theme::action_or_icon(ui, Icon::History, "File history", compact).clicked() {
                        asked = Some(FileAction::History);
                    }
                    if diff.is_none() {
                        markdown_toggle(ui, &file.preview, &mut source, compact);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(theme::ROW_MARGIN);
                        file_label(ui, &path, !compact, theme::TEXT);
                        if let Some(diff) = diff {
                            ui.add_space(4.0);
                            diff_counts(ui, diff);
                        }
                    });
                });
            });
        let body = page(egui::Margin {
            left: 8,
            right: 0,
            top: 12,
            bottom: 0,
        });
        let mut whole = false;
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            if let Some(diff) = diff {
                whole = diff_view(ui, diff);
            } else {
                preview_view(ui, &file.preview, source);
            }
        });
        self.markdown_source = source;
        if whole {
            self.open_diff(ui.ctx(), &path, "", "", WHOLE_FILE);
        } else if close {
            self.open = None;
            self.close_diff();
        } else if let Some(action) = asked {
            self.act_on_file(ui.ctx(), &path, false, action);
        }
    }

    /// The message of the next commit, and committing the ticked files with it.
    fn commit_box(&mut self, ui: &mut egui::Ui, compact: bool) {
        let field = ui.add(
            egui::TextEdit::multiline(&mut self.commit_message)
                .hint_text("What did you change?")
                .margin(egui::Margin::symmetric(12, 10))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        // A dialog over the page takes the keys, though the field keeps its focus under it.
        let free = ui.memory(|memory| memory.top_modal_layer().is_none());
        let shortcut =
            field.has_focus() && free && ui.input_mut(|input| input.consume_shortcut(&COMMIT_KEY));
        ui.add_space(6.0);
        let staged = self.status.files(Section::Staged).len();
        let conflicts = !self.status.files(Section::Unmerged).is_empty();
        let message = self.commit_message.trim().to_owned();
        let latest = self.at_latest();
        let ready = staged > 0 && !conflicts && latest && !message.is_empty() && self.idle();
        let hint = if conflicts {
            "Settle the conflicts first"
        } else if !latest && self.idle() {
            BEHIND
        } else if !self.idle() {
            "Working…"
        } else if staged == 0 {
            "Tick the files to commit"
        } else {
            "Say what you changed first"
        };
        let local_only = self.status.local_only();
        let selected = format!("{} selected", words::count(staged, "file"));
        if compact {
            theme::line(ui, selected.clone(), theme::TEXT_SOFT);
        }
        let mut change = None;
        let size = egui::vec2(ui.available_width(), 32.0);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_width(size.x);
            ui.spacing_mut().interact_size.y = 32.0;
            let label = theme::semibold("Commit", 13.5);
            let button = egui::vec2(98.0, 32.0);
            let commit = theme::primary(ui, (Icon::Check.atom(), label), ready, button)
                .on_hover_ui(|ui| {
                    ui.label(ui.ctx().format_shortcut(&COMMIT_KEY));
                })
                .on_disabled_hover_text(hint);
            if commit.clicked() || (shortcut && ready) {
                change = Some(Change::Commit(message.clone()));
            }
            ui.add_space(6.0);
            if !local_only {
                ui.add_enabled_ui(ready, |ui| {
                    let both =
                        theme::action(ui, Icon::Up, "Commit and push").on_disabled_hover_text(hint);
                    if both.clicked() {
                        change = Some(Change::Several(vec![
                            Change::Commit(message.clone()),
                            self.push(),
                        ]));
                    }
                });
            }
            if !compact {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    theme::line(ui, selected, theme::TEXT_SOFT);
                });
            }
        });
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The current branch's last commits; a click on one shows it in the History page.
    fn latest_commits(&mut self, ui: &mut egui::Ui) {
        let mut all = false;
        bar(ui, |ui| {
            let label = "All history";
            all = if ui.available_width() < 240.0 {
                theme::icon_button(ui, Icon::Right, label).clicked()
            } else {
                theme::quiet(ui, (label, Icon::Right.atom())).clicked()
            };
            title(ui, |ui| heading(ui, "Latest commits"));
        });
        ui.add_space(8.0);
        let listing = &self.lists.latest;
        let mut clicked = None;
        let empty = listing.rows.is_empty();
        if list_progress(ui, &self.history.progress, empty) {
            // The list says where its read stands.
        } else if empty {
            inset(ui, |ui| {
                theme::line(ui, "No commits yet", theme::TEXT_WEAK);
            });
        } else {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                ui,
                TALL_ROW,
                listing.rows.len(),
                |ui, range| {
                    for at in range {
                        let row = &self.history.revisions[listing.rows[at]];
                        if self.commit_lines(ui, row, Some((listing, at))) {
                            clicked = Some(row.revision.clone());
                        }
                    }
                },
            );
        }
        if all {
            self.all_history();
        } else if let Some(revision) = clicked {
            self.show_revision(ui.ctx(), &revision);
        }
    }
}

/// The room a row of the tree `depth` folders down leaves before its name, with a faint line
/// under the chevron of each folder that holds it, so the lines join from row to row.
fn indent_guides(ui: &mut egui::Ui, depth: usize) {
    let left = ui.cursor().left();
    let rows = ui.max_rect().y_range();
    let stroke = egui::Stroke::new(1.0, theme::BORDER);
    for level in 0..depth {
        let x = left + level as f32 * INDENT + CHEVRON / 2.0;
        ui.painter().vline(x, rows, stroke);
    }
    ui.add_space(depth as f32 * INDENT);
}

/// The button that shows a Markdown `preview` as its source, or as formatted text.
pub fn markdown_toggle(ui: &mut egui::Ui, preview: &Preview, source: &mut bool, compact: bool) {
    if !matches!(preview, Preview::Text(text) if text.markdown) {
        return;
    }
    let (icon, label) = if *source {
        (Icon::Document, "Show formatted")
    } else {
        (Icon::Code, "Show source")
    };
    if theme::action_or_icon(ui, icon, label, compact).clicked() {
        *source = !*source;
    }
}
