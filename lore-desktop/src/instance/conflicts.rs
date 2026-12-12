// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The Conflicts page: the files a merge left in conflict, and settling them one conflict at a
//! time.

use eframe::egui;
use lore::interface::LoreFileAction;

use super::Instance;
use super::SYNCING;
use super::View;
use super::parts::FILE_ROW;
use super::parts::LINE_HEIGHT;
use super::parts::PAGE_MARGIN;
use super::parts::bar;
use super::parts::divider;
use super::parts::empty_list;
use super::parts::file_label;
use super::parts::heading;
use super::parts::inset;
use super::parts::listing_page;
use super::parts::page;
use super::parts::preview_view;
use super::parts::title;
use crate::conflict::ConflictEditor;
use crate::conflict::Content;
use crate::conflict::Side;
use crate::conflict::marked_up;
use crate::files::Preview;
use crate::files::split_path;
use crate::icon::Icon;
use crate::status::FileRow;
use crate::status::Section;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// How many lines around a conflict are shown with each side.
const AROUND: usize = 4;

/// What the user asked to do with the file being settled.
enum Settle {
    /// Settle the conflict shown with this side.
    Take(Side),
    /// Keep one side's whole file.
    Keep(Change),
    /// Save the result and mark the file settled.
    Done,
}

/// A row of the list of files, all of one height so only those in view are drawn.
enum Row<'a> {
    Title(String),
    Open(&'a FileRow),
    Settled(&'a FileRow),
}

impl Instance {
    /// Opens the file at `path` to settle its conflicts, where it was left if it has changes not
    /// saved yet.
    #[lore_macro::test_pub]
    pub(super) fn open_conflict(&mut self, path: &str) {
        self.view = View::Conflicts;
        let root = self.tree.root();
        // One without changes is read again if another program wrote it since.
        let keeps = |editor: &ConflictEditor| editor.unsaved() || !editor.outdated(root);
        if matches!(&self.conflict, Some(editor) if editor.path == path && keeps(editor)) {
            return;
        }
        let left = self.set_aside.iter().position(|left| left.path == path);
        let editor = if let Some(at) = left {
            self.set_aside.swap_remove(at)
        } else {
            let files = self.status.files(Section::Unmerged);
            let file = files.iter().find(|file| file.path == path);
            let added = file.is_some_and(|file| file.action == LoreFileAction::Add);
            ConflictEditor::open(root, path, added)
        };
        let before = self.conflict.replace(editor);
        self.set_aside
            .extend(before.filter(ConflictEditor::unsaved));
        self.conflict_at = 0;
        self.by_hand = false;
    }

    /// Opens the file being settled if it is still in conflict, and else the first that is.
    pub(super) fn open_next_conflict(&mut self) {
        let files = self.status.files(Section::Unmerged);
        let open = self.conflict.as_ref().map(|editor| &editor.path);
        let open = files.iter().find(|file| Some(&file.path) == open);
        match open.or(files.first()).map(|file| file.path.clone()) {
            Some(path) => self.open_conflict(&path),
            None => self.conflict = None,
        }
    }

    /// Follows the merge in progress after a status read: to its next file in conflict, and away
    /// from the page once there is no merge. A merge whose conflicts were not there before,
    /// when it was `clean`, brings the page up.
    #[lore_macro::test_pub]
    pub(super) fn follow_merge(&mut self, clean: bool) {
        let files = self.status.files(Section::Unmerged);
        let conflicts = !files.is_empty();
        // What was typed for a file settled since, or for a merge that ended, is not for the next.
        let open = |editor: &ConflictEditor| files.iter().any(|file| file.path == editor.path);
        self.set_aside.retain(open);
        self.conflict = self.conflict.take().filter(open);
        if conflicts && clean {
            self.view = View::Conflicts;
        }
        if self.view != View::Conflicts {
            return;
        }
        if conflicts || self.merging().is_some() {
            self.open_next_conflict();
        } else {
            self.view = View::Home;
        }
    }

    /// Draws the page.
    pub(super) fn conflicts_page(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        egui::Panel::left("conflicts")
            .resizable(true)
            .default_size((width * 0.3).clamp(220.0, 320.0))
            .size_range(200.0..=(width * 0.5).max(210.0))
            .frame(page(egui::Margin::ZERO))
            .show(ui, |ui| {
                egui::Panel::bottom("all_conflicts")
                    .frame(page(egui::Margin::symmetric(PAGE_MARGIN, 14)))
                    .show(ui, |ui| self.settle_all(ui));
                egui::CentralPanel::default()
                    .frame(listing_page())
                    .show(ui, |ui| self.conflict_list(ui));
            });
        egui::CentralPanel::default()
            .frame(page(egui::Margin::ZERO))
            .show(ui, |ui| self.conflict_editor(ui));
    }

    /// The files still to settle, then those settled.
    fn conflict_list(&mut self, ui: &mut egui::Ui) {
        let open = self.status.files(Section::Unmerged);
        let staged = self.status.files(Section::Staged);
        let settled = &self.status.settled;
        // Each part is under its title.
        let second = 1 + open.len();
        let rows = match settled.len() {
            0 => second,
            count => second + 1 + count,
        };
        let row = |at: usize| match at {
            0 if open.is_empty() => Row::Title("Every conflict is settled".to_owned()),
            0 => Row::Title(format!("{} to settle", open.len())),
            at if at < second => Row::Open(&open[at - 1]),
            at if at == second => Row::Title("Settled".to_owned()),
            at => Row::Settled(&staged[settled[at - second - 1]]),
        };
        let shown = self.conflict.as_ref().map(|editor| editor.path.clone());
        let mut opened = None;
        let mut unsettle = None;
        let idle = self.idle();
        let syncing = self.syncing();
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            FILE_ROW,
            rows,
            |ui, range| {
                for at in range {
                    let (file, settled) = match row(at) {
                        Row::Title(text) => {
                            let size = egui::vec2(ui.available_width(), FILE_ROW);
                            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            let mut ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            ui.add_space(theme::ROW_MARGIN);
                            heading(&mut ui, text);
                            continue;
                        }
                        Row::Open(file) => (file, false),
                        Row::Settled(file) => (file, true),
                    };
                    let selected = shown.as_deref() == Some(file.path.as_str());
                    let (response, ()) = theme::row(ui, FILE_ROW, selected, &file.path, |ui, _| {
                        let (icon, colour, text) = if settled {
                            (Icon::Check, theme::ADDED, theme::TEXT_SOFT)
                        } else {
                            (Icon::Warning, theme::WARNING, theme::TEXT)
                        };
                        theme::from_right(
                            ui,
                            |ui| {
                                icon.show(ui, 16.0, colour);
                            },
                            |ui| file_label(ui, &file.path, false, text),
                        );
                    });
                    let response = response.on_hover_text(&file.path);
                    if settled {
                        response.context_menu(|ui| {
                            let back = egui::Button::new("Return to conflict…");
                            let back = ui
                                .add_enabled(idle && !syncing, back)
                                .on_disabled_hover_text(if syncing {
                                    SYNCING
                                } else {
                                    "Working…"
                                });
                            if back.clicked() {
                                unsettle = Some(file.path.clone());
                            }
                        });
                    } else if response.clicked() {
                        opened = Some(file.path.clone());
                    }
                }
            },
        );
        if let Some(path) = opened {
            self.open_conflict(&path);
        } else if let Some(path) = unsettle {
            self.pending_confirm = Some(Change::Restart(vec![path]));
        }
    }

    /// Settles every file left at once.
    fn settle_all(&mut self, ui: &mut egui::Ui) {
        let on = self.idle() && !self.status.files(Section::Unmerged).is_empty();
        ui.add_enabled_ui(on, |ui| {
            ui.spacing_mut().interact_size.y = 32.0;
            let (icon, chevron) = (Icon::CheckAll.atom(), Icon::ChevronDown.atom());
            let button = theme::quiet(
                ui,
                (
                    icon,
                    "Use one side for all".to_owned(),
                    egui::Atom::grow(),
                    chevron,
                ),
            );
            egui::Popup::menu(&button).show(|ui| {
                for (label, yours) in [
                    ("Keep yours for all…", true),
                    ("Keep theirs for all…", false),
                ] {
                    if ui.button(label).clicked() {
                        let paths = self.status.paths(Section::Unmerged);
                        self.pending_confirm = Some(self.keep(yours, paths));
                    }
                }
                ui.separator();
                let as_are = ui
                    .button("The files are right as they are")
                    .on_hover_text("For files you settled in another program");
                if as_are.clicked() {
                    self.settle_as_they_are(ui.ctx());
                }
            });
        });
    }

    /// Marks every file left as settled with what the working tree holds, or says which still hold
    /// conflict markers, as the library leaves those in conflict without a word, or have changes
    /// made here and not saved.
    #[lore_macro::test_pub]
    fn settle_as_they_are(&mut self, ctx: &egui::Context) {
        let paths = self.status.paths(Section::Unmerged);
        let marked = marked_up(self.tree.root(), &paths);
        // What was settled of these here is not in the working tree.
        let open = self.conflict.iter().chain(&self.set_aside);
        let unsaved: Vec<&str> = open
            .filter(|editor| editor.unsaved())
            .map(|editor| editor.path.as_str())
            .collect();
        if !marked.is_empty() {
            self.status.warning = Some(format!(
                "Conflict markers are left in {}. Settle those files first.",
                marked.join(", ")
            ));
        } else if !unsaved.is_empty() {
            self.status.warning = Some(format!(
                "You changed {} here and have not saved it. Settle it, or start it over, first.",
                unsaved.join(", ")
            ));
        } else {
            self.run(ctx, false, Change::Resolve(paths));
        }
    }

    /// The name of a side of the merge over its lines: whose it is, with its branch and who last
    /// committed to it. Returns the branch's colour.
    fn side_title(&self, ui: &mut egui::Ui, current: bool) -> egui::Color32 {
        let (whose, branch, revision) = if current {
            let revision = self.status.revision.as_ref();
            (
                "Yours",
                self.current_branch().to_owned(),
                revision.map(|revision| revision.revision.clone()),
            )
        } else {
            let revision = self.merging().map(str::to_owned);
            ("Theirs", self.merged_branch(), revision)
        };
        // A sync merges two copies of one branch.
        let named = self.branches.named(&branch);
        let named = named.or_else(|| self.branch().filter(|_| self.syncing()));
        let id = named.map(|row| row.id.as_str());
        let colour = id.map_or(theme::TEXT_SOFT, |id| self.branch_colour(id));
        let by = revision
            .and_then(|revision| self.revision(&revision))
            .map_or_else(String::new, |row| self.byline(row));
        ui.horizontal(|ui| {
            Icon::Branch.show(ui, 16.0, colour);
            ui.add_space(2.0);
            theme::line(
                ui,
                theme::semibold(format!("{whose}, {branch}"), 13.5),
                theme::TEXT,
            )
            .on_hover_text(by);
        });
        colour
    }

    /// The open file: the conflict shown with both sides and what keeps each, over the result.
    fn conflict_editor(&mut self, ui: &mut egui::Ui) {
        // Taken out, so the rest of the instance can be read while the text is edited.
        let Some(mut editor) = self.conflict.take() else {
            empty_list(ui, "Finish the merge to commit it");
            return;
        };
        let idle = self.idle();
        let count = editor.remaining();
        self.conflict_at = self.conflict_at.min(count.saturating_sub(1));
        let text = matches!(editor.content, Content::Text { .. });
        let mut asked = None;
        let mut reopen = false;
        egui::Panel::top("conflict_file")
            .exact_size(56.0)
            .frame(page(egui::Margin::symmetric(PAGE_MARGIN, 0)))
            .show(ui, |ui| {
                let compact = ui.available_width() < 480.0;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().interact_size.y = 32.0;
                    if text {
                        let (icon, label) = if self.by_hand {
                            (Icon::CheckCircle, "Pick a side")
                        } else {
                            (Icon::Pencil, "Edit by hand")
                        };
                        if theme::action_or_icon(ui, icon, label, compact).clicked() {
                            self.by_hand = !self.by_hand;
                        }
                    }
                    if editor.unsaved() || editor.error.is_some() {
                        reopen = theme::action_or_icon(ui, Icon::Undo, "Start over", compact)
                            .on_hover_text("Read the file again as the merge left it")
                            .clicked();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(theme::ROW_MARGIN);
                        Icon::of_file(split_path(&editor.path).0).show(ui, 17.0, theme::TEXT_SOFT);
                        ui.add_space(4.0);
                        let steps = text && count > 0 && !self.by_hand;
                        let room = ui.available_width() - if steps { 170.0 } else { 0.0 };
                        ui.scope(|ui| {
                            ui.set_max_width(room.max(60.0));
                            heading(ui, split_path(&editor.path).0).on_hover_text(&editor.path);
                        });
                        if steps {
                            let at = self.conflict_at + 1;
                            let place = format!("Conflict {at} of {count}");
                            theme::line(ui, place, theme::TEXT_SOFT);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let last = count - 1;
                            for (icon, label, on, to) in [
                                (
                                    Icon::ChevronUp,
                                    "Previous conflict",
                                    self.conflict_at > 0,
                                    self.conflict_at.saturating_sub(1),
                                ),
                                (
                                    Icon::ChevronDown,
                                    "Next conflict",
                                    self.conflict_at < last,
                                    self.conflict_at + 1,
                                ),
                            ] {
                                let button =
                                    ui.add_enabled_ui(on, |ui| theme::icon_button(ui, icon, label));
                                if button.inner.clicked() {
                                    self.conflict_at = to;
                                }
                            }
                        }
                    });
                });
            });
        let body = page(egui::Margin {
            left: PAGE_MARGIN,
            right: PAGE_MARGIN,
            top: 18,
            bottom: 12,
        });
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            if let Some(error) = &editor.error {
                inset(ui, |ui| ui.colored_label(theme::ERROR, error));
            }
            match &mut editor.content {
                Content::Text { .. } if self.by_hand || count == 0 => {
                    asked = edit_result(ui, &mut editor, self.by_hand, idle);
                }
                Content::Text { .. } => asked = self.pick_side(ui, &editor),
                Content::Sides { current, incoming } => {
                    asked = self.pick_file(ui, &editor.path, current, incoming, idle);
                }
            }
        });
        if reopen {
            editor.reopen(self.tree.root());
        }
        let mut change = None;
        match asked {
            Some(Settle::Take(side)) => editor.take(self.conflict_at, side),
            Some(Settle::Keep(keep)) => change = Some(keep),
            Some(Settle::Done) => {
                editor.error = editor.save(self.tree.root()).err();
                if editor.error.is_none() {
                    change = Some(Change::Resolve(vec![editor.path.clone()]));
                }
            }
            None => {}
        }
        self.conflict = Some(editor);
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The conflict shown, with each side among the lines around it, and what becomes of them.
    fn pick_side(&self, ui: &mut egui::Ui, editor: &ConflictEditor) -> Option<Settle> {
        let Content::Text { conflicts, .. } = &editor.content else {
            return None;
        };
        let conflict = conflicts.get(self.conflict_at)?;
        let (before, after) = editor.around(self.conflict_at, AROUND);
        let mut asked = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                inset(ui, |ui| {
                    let question =
                        "Both branches changed this part. Which one do you want to keep?";
                    ui.add(egui::Label::new(theme::semibold(question, 14.5)).wrap());
                });
                ui.add_space(12.0);
                let lines = ui.painter().add(egui::Shape::Noop);
                let sides = ui.columns(2, |columns| {
                    for (column, current, text, label, side) in [
                        (0, true, &conflict.current, "Keep yours", Side::Current),
                        (1, false, &conflict.incoming, "Keep theirs", Side::Incoming),
                    ] {
                        let ui = &mut columns[column];
                        inset(ui, |ui| {
                            let colour = self.side_title(ui, current);
                            ui.add_space(6.0);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            code(ui, before, None);
                            code(ui, text, Some(colour));
                            code(ui, after, None);
                        });
                        ui.add_space(8.0);
                        if theme::action(ui, Icon::CheckCircle, label).clicked() {
                            asked = Some(Settle::Take(side));
                        }
                    }
                    let (left, right) = (columns[0].min_rect(), columns[1].min_rect());
                    (left.union(right), (left.right() + right.left()) / 2.0)
                });
                let (rect, middle) = sides;
                let stroke = egui::Stroke::new(1.0, theme::BORDER);
                let line = egui::Shape::vline(middle, rect.y_range(), stroke);
                ui.painter().set(lines, line);
                ui.vertical_centered(|ui| {
                    let both = theme::action(ui, Icon::Merge, "Keep both")
                        .on_hover_text("Your lines, then theirs");
                    if both.clicked() {
                        asked = Some(Settle::Take(Side::Both));
                    }
                    if !conflict.base.is_empty() {
                        let base = theme::action(ui, Icon::Undo, "Keep neither")
                            .on_hover_text("The lines as they were before both changes");
                        if base.clicked() {
                            asked = Some(Settle::Take(Side::Base));
                        }
                    }
                });
                divider(ui);
                inset(ui, |ui| {
                    heading(ui, "Result");
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    code(ui, before, None);
                    let empty = egui::RichText::new("Choose a version above to fill this in")
                        .monospace()
                        .line_height(Some(LINE_HEIGHT));
                    theme::line(ui, empty, theme::TEXT_WEAK);
                    code(ui, after, None);
                });
            });
        asked
    }

    /// The two versions of a file that is not text, of which one is kept whole.
    fn pick_file(
        &self,
        ui: &mut egui::Ui,
        path: &str,
        current: &Preview,
        incoming: &Preview,
        idle: bool,
    ) -> Option<Settle> {
        let mut asked = None;
        inset(ui, |ui| {
            let deleted = [current, incoming].map(|side| matches!(side, Preview::Missing));
            let question = match deleted {
                [true, _] => {
                    "The other branch has this file here, and yours doesn't. Which one do you \
                     want to keep?"
                }
                [_, true] => {
                    "Your branch has this file here, and the other one doesn't. Which one do you \
                     want to keep?"
                }
                _ => "Both branches changed this file. Which one do you want to keep?",
            };
            ui.add(egui::Label::new(theme::semibold(question, 14.5)).wrap());
        });
        ui.add_space(12.0);
        let height = (ui.available_height() - 80.0).max(120.0);
        ui.columns(2, |columns| {
            let paths = || vec![path.to_owned()];
            for (column, yours, preview, label, keep) in [
                (0, true, current, "Keep yours", self.keep(true, paths())),
                (1, false, incoming, "Keep theirs", self.keep(false, paths())),
            ] {
                let deleted = matches!(preview, Preview::Missing);
                let label = if deleted { "Delete the file" } else { label };
                let ui = &mut columns[column];
                inset(ui, |ui| self.side_title(ui, yours));
                ui.add_space(6.0);
                let size = egui::vec2(ui.available_width(), height);
                ui.allocate_ui(size, |ui| {
                    ui.set_min_size(size);
                    if deleted {
                        empty_list(ui, "No file here");
                    } else {
                        ui.push_id(column, |ui| preview_view(ui, preview, true));
                    }
                });
                ui.add_enabled_ui(idle, |ui| {
                    if theme::action(ui, Icon::CheckCircle, label).clicked() {
                        asked = Some(Settle::Keep(keep));
                    }
                });
            }
        });
        asked
    }
}

/// The file's whole text, to edit where `by_hand`, with settling the file once no conflict is
/// marked up in it.
fn edit_result(
    ui: &mut egui::Ui,
    editor: &mut ConflictEditor,
    by_hand: bool,
    idle: bool,
) -> Option<Settle> {
    let count = editor.remaining();
    let stray = editor.stray_marker();
    let Content::Text { result, .. } = &mut editor.content else {
        return None;
    };
    let ready = idle && count == 0 && !stray;
    let mut settle = false;
    bar(ui, |ui| {
        let size = egui::vec2(0.0, 30.0);
        let label = theme::semibold("Settle file", 13.5);
        settle = theme::primary(ui, (Icon::Check.atom(), label), ready, size)
            .on_hover_text("Save the result and mark the file settled")
            .on_disabled_hover_text("Settle every conflict first")
            .clicked();
        title(ui, |ui| {
            heading(ui, "Result");
            let left = match count {
                0 if stray => "Delete the conflict marker left in it".to_owned(),
                0 => "Every conflict in it is settled".to_owned(),
                count => format!("{} left", words::count(count, "conflict")),
            };
            theme::line(ui, left, theme::TEXT_SOFT);
        });
    });
    ui.add_space(10.0);
    let mut edited = false;
    egui::ScrollArea::vertical()
        .id_salt("result")
        .auto_shrink(false)
        .show(ui, |ui| {
            let text = egui::TextEdit::multiline(result)
                .code_editor()
                .interactive(by_hand)
                .margin(egui::Margin::same(10))
                .desired_width(f32::INFINITY);
            edited = ui.add(text).changed();
        });
    if edited {
        editor.edited();
    }
    settle.then_some(Settle::Done)
}

/// Lines of text, on a fill of `colour` where they are one side of a conflict.
fn code(ui: &mut egui::Ui, text: &str, colour: Option<egui::Color32>) {
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.is_empty() {
        if colour.is_some() {
            let nothing = egui::RichText::new("The lines were removed").italics();
            theme::line(ui, nothing, theme::TEXT_WEAK);
        }
        return;
    }
    let fill = colour.map_or(egui::Color32::TRANSPARENT, |colour| {
        colour.gamma_multiply(0.12)
    });
    egui::Frame::new().fill(fill).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let text = egui::RichText::new(text).monospace();
        ui.add(egui::Label::new(text.line_height(Some(LINE_HEIGHT))).wrap());
    });
}
