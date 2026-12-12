// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The Branches page: every branch with where it stands against the default one, beside what can
//! be done with the selected one.

use eframe::egui;
use lore::branch::LoreBranchDiffArgs;
use lore::branch::LoreBranchMetadataGetArgs;
use lore::interface::LoreEvent;
use lore::interface::LoreMetadata;

use super::BEHIND;
use super::Instance;
use super::MERGING;
use super::NO_REMOTE;
use super::frame::switch_to;
use super::parts::TALL_ROW;
use super::parts::ago;
use super::parts::bar;
use super::parts::divider;
use super::parts::empty_list;
use super::parts::filter_button;
use super::parts::filter_field;
use super::parts::heading;
use super::parts::inset;
use super::parts::list_progress;
use super::parts::listing_page;
use super::parts::passes;
use super::parts::title;
use super::parts::two_lines;
use crate::branches::BranchRow;
use crate::branches::MergeCheck;
use crate::branches::MergeCheckMessage;
use crate::branches::check_branch_name;
use crate::history::Count;
use crate::icon::Icon;
use crate::status::Progress;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// The key of a branch's metadata that says whether it is protected.
const PROTECT: &str = "protect";

/// A branch being named in the dialog that creates it.
#[derive(Default)]
pub struct NewBranch {
    pub name: String,
    /// The commit it starts from, by its title, with what brings the working tree there first;
    /// `None` starts it where the working tree is.
    pub from: Option<(String, Option<Change>)>,
}

impl Instance {
    /// Reads whether the selected branch is protected.
    pub(super) fn read_protected(&mut self, ctx: &egui::Context) {
        self.protected = None;
        self.protected_messages = None;
        let Some(branch) = self.branches.selected_row() else {
            return;
        };
        if self.status.local_only() {
            return;
        }
        let args = LoreBranchMetadataGetArgs {
            branch: branch.name.as_str().into(),
            key: PROTECT.into(),
        };
        self.protected_messages = Some(self.read(
            ctx,
            args.into(),
            |event| match event {
                LoreEvent::Metadata(data) if data.key.as_str() == PROTECT => {
                    Some(matches!(data.value, LoreMetadata::Boolean(set) if set != 0))
                }
                _ => None,
            },
            |_| false,
        ));
    }

    /// Reads what merging `source` into the current branch does, and asks to confirm the merge
    /// with what it found.
    fn check_merge(&mut self, ctx: &egui::Context, source: String) {
        let args = LoreBranchDiffArgs {
            source: source.as_str().into(),
            target: self.current_branch().into(),
            path: "".into(),
            auto_resolve: 1,
        };
        // A check started before is left to finish; its messages go nowhere.
        self.merge_check_messages = Some(self.read(
            ctx,
            args.into(),
            MergeCheckMessage::from_event,
            |error| MergeCheckMessage::Complete(Err(error)),
        ));
        self.merge_check = MergeCheck {
            progress: Progress::Running,
            ..MergeCheck::default()
        };
        self.pending_confirm = Some(Change::Merge(source));
    }

    /// Selects the branch called `name` on the page.
    pub(super) fn select_branch(&mut self, ctx: &egui::Context, name: String) {
        self.branches.selected = Some(name);
        self.list_selected_branch();
        self.read_protected(ctx);
    }

    /// Draws the page.
    pub(super) fn branches_page(&mut self, ui: &mut egui::Ui) {
        if let Some(branch) = self.branches.selected_row().cloned() {
            let width = ui.available_width();
            egui::Panel::right("branch")
                .resizable(true)
                .default_size((width * 0.34).clamp(250.0, 360.0))
                .size_range(230.0..=(width * 0.6).max(240.0))
                .frame(listing_page())
                .show(ui, |ui| self.branch_details(ui, &branch));
        }
        egui::CentralPanel::default()
            .frame(listing_page())
            .show(ui, |ui| self.branch_list(ui));
    }

    /// The branches, with the filter over them and creating one.
    fn branch_list(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 460.0;
        let count = self.branches.rows.len();
        bar(ui, |ui| {
            let label = theme::semibold("New branch", 13.5);
            let size = egui::vec2(0.0, 30.0);
            if theme::primary(ui, (Icon::Plus.atom(), label), self.idle(), size).clicked() {
                self.new_branch = Some(NewBranch::default());
            }
            ui.add_space(4.0);
            filter_button(ui, &mut self.branch_filter, "Filter", compact);
            title(ui, |ui| {
                let label = match count {
                    0 => "Branches".to_owned(),
                    count => words::count(count, "branch"),
                };
                heading(ui, label)
            });
        });
        filter_field(ui, &mut self.branch_filter, "Find a branch");
        ui.add_space(8.0);
        if list_progress(ui, &self.branches.progress, count == 0) {
            return;
        }
        let rows: Vec<&BranchRow> = self
            .branches
            .rows
            .iter()
            .filter(|branch| passes(&self.branch_filter, &branch.name))
            .collect();
        if rows.is_empty() {
            empty_list(ui, "No branch matches");
            return;
        }
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            TALL_ROW,
            rows.len(),
            |ui, range| {
                for branch in &rows[range] {
                    if self.branch_row(ui, branch) {
                        clicked = Some(branch.name.clone());
                    }
                }
            },
        );
        if let Some(name) = clicked {
            // A second click closes the branch.
            if self.branches.selected.as_ref() == Some(&name) {
                self.branches.selected = None;
            } else {
                self.select_branch(ui.ctx(), name);
            }
        }
    }

    /// One branch over its latest commit. Returns whether it was clicked.
    fn branch_row(&self, ui: &mut egui::Ui, branch: &BranchRow) -> bool {
        const APART: f32 = 130.0;
        const BY: f32 = 170.0;
        let wide = ui.available_width() > 540.0;
        let selected = self.branches.selected.as_ref() == Some(&branch.name);
        let latest = self.revision(branch.latest());
        let (response, ()) = theme::row(ui, TALL_ROW, selected, &branch.name, |ui, _| {
            theme::from_right(
                ui,
                |ui| {
                    if wide {
                        let size = egui::vec2(BY, ui.available_height());
                        let layout = egui::Layout::right_to_left(egui::Align::Center);
                        ui.allocate_ui_with_layout(size, layout, |ui| {
                            ui.set_min_width(BY);
                            if let Some(latest) = latest {
                                theme::line(ui, self.byline(latest), theme::TEXT_WEAK);
                            }
                        });
                    }
                    theme::cell(ui, APART, |ui| self.branch_apart(ui, &branch.name));
                },
                |ui| {
                    Icon::Branch.show(ui, 18.0, self.branch_colour(&branch.id));
                    ui.add_space(6.0);
                    two_lines(
                        ui,
                        |ui| {
                            let current = if branch.current { 90.0 } else { 0.0 };
                            ui.scope(|ui| {
                                ui.set_max_width((ui.available_width() - current).max(40.0));
                                let name = theme::semibold(&branch.name, 13.5);
                                theme::line(ui, name, theme::TEXT);
                            });
                            if branch.current {
                                Icon::Check.show(ui, 14.0, theme::TEXT_SOFT);
                                theme::line(ui, "Current", theme::TEXT_SOFT);
                            }
                        },
                        |ui| {
                            let title = self.title_of(branch.latest());
                            theme::line(ui, title.unwrap_or_default(), theme::TEXT_WEAK);
                        },
                    );
                },
            );
        });
        response.clicked()
    }

    /// How many commits the branch called `name` lacks of the default one's, and has beside them.
    fn branch_apart(&self, ui: &mut egui::Ui, name: &str) {
        let Some((own, behind)) = self.lists.apart.get(name) else {
            return;
        };
        let (ahead, behind) = (own.len(), *behind);
        let default = self.default_branch();
        if ahead == 0 {
            if behind.read > 0 {
                Icon::Merge.show(ui, 14.0, theme::TEXT_SOFT);
                theme::line(ui, "Merged", theme::TEXT_SOFT)
                    .on_hover_text(format!("{default} holds all its commits"));
            }
            return;
        }
        for (icon, count, hover) in [
            (
                Icon::Down,
                behind,
                format!("{behind} of {default}'s commits are not in it"),
            ),
            (
                Icon::Up,
                Count {
                    read: ahead,
                    more: false,
                },
                format!("{} not in {default}", words::count(ahead, "commit")),
            ),
        ] {
            theme::cell(ui, 54.0, |ui| {
                if count.read > 0 {
                    icon.show(ui, 14.0, theme::TEXT_SOFT);
                    theme::line(ui, count.to_string(), theme::TEXT_SOFT).on_hover_text(hover);
                }
            });
        }
    }

    /// The name of the repository's default branch.
    fn default_branch(&self) -> &str {
        let default = self.branches.default_row();
        default.map_or("the default branch", |row| row.name.as_str())
    }

    /// The selected branch: where it came from, what can be done with it, and its commits that
    /// the default branch doesn't hold.
    fn branch_details(&mut self, ui: &mut egui::Ui, branch: &BranchRow) {
        let mut close = false;
        bar(ui, |ui| {
            close = theme::icon_button(ui, Icon::Close, "Close").clicked();
            title(ui, |ui| {
                Icon::Branch.show(ui, 18.0, self.branch_colour(&branch.id));
                ui.add_space(4.0);
                theme::line(ui, theme::semibold(&branch.name, 15.5), theme::TEXT)
                    .on_hover_text(&branch.name);
            });
        });
        if let Some(origin) = self.branch_origin(branch) {
            inset(ui, |ui| theme::line(ui, origin, theme::TEXT_WEAK));
        }
        ui.add_space(8.0);
        self.branch_actions(ui, branch);
        let clicked = self.branch_commits(ui, branch);
        if close {
            self.branches.selected = None;
        } else if let Some(revision) = clicked {
            self.show_revision(ui.ctx(), &revision);
        }
    }

    /// Who started `branch`, from which one, and when, as far as that is recorded.
    fn branch_origin(&self, branch: &BranchRow) -> Option<String> {
        if branch.default {
            return Some("The repository's default branch".to_owned());
        }
        let mut origin = match self.person(&branch.creator) {
            person if person.is_empty() => "Started".to_owned(),
            person => format!("{person} started it"),
        };
        if let Some(parent) = self.branches.name_of(&branch.parent) {
            origin.push_str(&format!(" from {parent}"));
        }
        if branch.created > 0 {
            origin.push_str(&format!(" {}", ago(branch.created)));
        }
        (origin != "Started").then_some(origin)
    }

    /// What can be done with `branch`.
    fn branch_actions(&mut self, ui: &mut egui::Ui, branch: &BranchRow) {
        let idle = self.idle();
        let local_only = self.status.local_only();
        let current = self.current_branch().to_owned();
        let here = branch.name == current;
        let name = || branch.name.clone();
        let mut change = None;
        let mut confirm = None;
        let mut merge = false;
        ui.spacing_mut().interact_size.y = 32.0;
        ui.spacing_mut().item_spacing.y = 2.0;
        let item = |ui: &mut egui::Ui, icon, label: &str, why: Option<&str>| {
            let on = idle && why.is_none();
            ui.add_enabled_ui(on, |ui| theme::action(ui, icon, label))
                .inner
                .on_disabled_hover_text(why.unwrap_or("Working…"))
                .clicked()
        };
        let remote = local_only.then_some(NO_REMOTE);
        if !here {
            if item(ui, Icon::Right, "Switch to this branch", self.switch_off()) {
                change = Some(switch_to(&branch.name));
            }
            let why = if self.merging().is_some() {
                Some(MERGING)
            } else {
                (!self.at_latest()).then_some(BEHIND)
            };
            let label = format!("Merge into {current}");
            if item(ui, Icon::Merge, &label, remote.or(why)) {
                merge = true;
            }
        }
        let held = branch.local.is_none();
        let why = held.then_some("You have no copy of it, so there is nothing to push");
        if item(ui, Icon::Up, "Push", remote.or(why)) {
            change = Some(Change::Push(name()));
        }
        if self.protected == Some(true) {
            if item(ui, Icon::Unlock, "Let anyone push to it", remote) {
                change = Some(Change::Unprotect(name()));
            }
        } else if item(ui, Icon::Lock, "Protect from pushes", remote) {
            change = Some(Change::Protect(name()));
        }
        let why = if here {
            Some("Switch to another branch first")
        } else if branch.default {
            Some("The default branch can't be archived")
        } else {
            None
        };
        if item(ui, Icon::Archive, "Archive…", why) {
            confirm = Some(Change::Archive(name()));
        }
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        } else if confirm.is_some() {
            self.pending_confirm = confirm;
        } else if merge {
            self.check_merge(ui.ctx(), name());
        }
    }

    /// The commits of `branch` that the default branch doesn't hold. Returns the one clicked.
    fn branch_commits(&self, ui: &mut egui::Ui, branch: &BranchRow) -> Option<String> {
        if branch.default {
            return None;
        }
        divider(ui);
        inset(ui, |ui| {
            let default = self.default_branch();
            let title = match self.lists.apart.get(&branch.name) {
                Some((own, _)) if own.is_empty() => format!("All its commits are in {default}"),
                Some((own, _)) => {
                    format!("{} not in {default}", words::count(own.len(), "commit"))
                }
                None if self.history.progress == Progress::Running => {
                    "Reading its commits…".to_owned()
                }
                // It left the default branch before the oldest commit read, holds a merge of
                // commits not read, or could not be read.
                None => format!("Not compared with {default}"),
            };
            heading(ui, title)
        });
        ui.add_space(4.0);
        let listing = &self.lists.selected;
        let mut clicked = None;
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
        clicked
    }

    /// The dialog that names and creates a branch.
    pub(super) fn new_branch_dialog(&mut self, ctx: &egui::Context) {
        let idle = self.idle();
        let current = self.current_branch().to_owned();
        let Some(branch) = &mut self.new_branch else {
            return;
        };
        let refused = check_branch_name(&branch.name, &self.branches).err();
        let modal = theme::modal(ctx, "new_branch").show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("New branch");
            ui.add_space(4.0);
            let from = match &branch.from {
                Some((title, _)) => format!("It starts from \u{201c}{title}\u{201d}."),
                None => format!("It starts from the version of {current} you have."),
            };
            ui.add(egui::Label::new(egui::RichText::new(from).color(theme::TEXT_SOFT)).wrap());
            ui.add_space(4.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut branch.name)
                    .hint_text("feature/harbor")
                    .margin(egui::Margin::symmetric(12, 7))
                    .desired_width(f32::INFINITY),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() && !entered {
                field.request_focus();
            }
            let reason = refused.as_deref().filter(|_| !branch.name.is_empty());
            theme::line(ui, reason.unwrap_or(" "), theme::ERROR);
            let ready = idle && refused.is_none();
            let (create, cancel) = theme::dialog_buttons(ui, "Create", ready);
            (ready && (create || entered), cancel)
        });
        let (create, cancelled) = modal.inner;
        if create {
            if let Some(NewBranch { name, from }) = self.new_branch.take() {
                let create = Change::CreateBranch(name);
                let change = match from.and_then(|(_, go)| go) {
                    Some(go) => Change::Several(vec![go, create]),
                    None => create,
                };
                self.run(ctx, false, change);
            }
        } else if cancelled || modal.should_close() {
            self.new_branch = None;
        }
    }
}
