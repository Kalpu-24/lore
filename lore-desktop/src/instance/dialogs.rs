// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The dialogs that ask before a change is made, and the one that edits an instance's view.

use std::path::Path;
use std::path::PathBuf;

use eframe::egui;

use super::Instance;
use crate::history::short;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// The file that holds the view filter's rules of the instance at `path`.
pub fn view_rules(path: &str) -> PathBuf {
    Path::new(path).join(".lore").join("view")
}

impl Instance {
    /// What the dialog that asks to confirm `change` says: its title, what the change does, and
    /// the label of the button that makes it. `None` for a change made without asking.
    fn question(&self, change: &Change) -> Option<(&'static str, String, &'static str)> {
        let version = |revision: &str| {
            self.title_of(revision).map_or_else(
                || short(revision).to_owned(),
                |title| format!("\u{201c}{title}\u{201d}"),
            )
        };
        let branch = self.current_branch();
        Some(match change {
            Change::Revert(paths) => {
                let what = match paths.as_slice() {
                    [path] => path.clone(),
                    paths => words::count(paths.len(), "file"),
                };
                (
                    "Revert changes?",
                    format!(
                        "Discard the changes to {what}? This cannot be undone. New files stay on \
                         disk."
                    ),
                    "Revert",
                )
            }
            Change::AbortMerge => (
                "Cancel the merge?",
                "Every conflict settled so far is discarded, and the files return to how they \
                 were before the merge."
                    .to_owned(),
                "Cancel merge",
            ),
            // Only a forced sync to the branch's latest asks first.
            Change::Sync(revision) if revision.is_empty() => (
                "Force sync?",
                "Every change you have not committed is discarded, which cannot be undone, and the \
                 branch's latest commits come in as Sync brings them. Your commits and new files \
                 stay."
                    .to_owned(),
                "Force sync",
            ),
            Change::Sync(revision) => (
                "Go to this version?",
                format!(
                    "Your files change to how they were at {}. Sync to return to the branch's \
                     latest commit.",
                    version(revision)
                ),
                "Go to version",
            ),
            Change::Switch { branch, revision } => (
                "Go to this version?",
                format!(
                    "You switch to {branch}, and your files change to how they were at {}.",
                    version(revision)
                ),
                "Go to version",
            ),
            Change::Undo { revision, .. } => (
                "Undo this commit?",
                format!(
                    "A new commit on {branch} takes back what {} changed. The commit itself stays \
                     in the history.",
                    version(revision)
                ),
                "Undo commit",
            ),
            Change::Archive(branch) => {
                let default = self.branches.default_row();
                let default = default.map_or("the default branch", |row| row.name.as_str());
                let lost = match self.lists.apart.get(branch) {
                    Some((own, _)) if own.is_empty() => String::new(),
                    Some((own, _)) => format!(
                        " {} of it not in {default}.",
                        match own.len() {
                            1 => "1 commit is".to_owned(),
                            count => format!("{count} commits are"),
                        }
                    ),
                    None => format!(" It may hold commits that are not in {default}."),
                };
                (
                    "Archive this branch?",
                    format!("{branch} leaves the list of branches, for everyone.{lost}"),
                    "Archive",
                )
            }
            Change::ForcePush(branch) => (
                "Force push?",
                format!(
                    "{branch} on the remote is set to your latest commit, which drops the commits \
                     others pushed to it that you don't have."
                ),
                "Force push",
            ),
            Change::KeepMine(paths) | Change::KeepTheirs(paths) => {
                let yours = *change == self.keep(true, paths.clone());
                let whose = if yours { "Your" } else { "Their" };
                (
                    if yours { "Keep yours?" } else { "Keep theirs?" },
                    format!(
                        "{whose} version is kept, whole, for the {} left to settle. What you settled \
                         there so far is discarded.",
                        words::count(paths.len(), "file")
                    ),
                    if yours { "Keep yours" } else { "Keep theirs" },
                )
            }
            Change::Restart(paths) => (
                "Return to conflict?",
                format!(
                    "{} is merged again, with its conflicts to settle. What you settled in it is \
                     discarded.",
                    paths.join(", ")
                ),
                "Return to conflict",
            ),
            Change::Merge(source) => (
                "Merge?",
                format!(
                    "Merge {source} into {branch}.\n\n{}",
                    self.merge_check.summary()
                ),
                "Merge",
            ),
            _ => return None,
        })
    }

    /// Asks the user to confirm a change that discards work, or moves the working tree.
    pub(super) fn confirm(&mut self, ctx: &egui::Context) {
        let last = self.pending_confirm.as_ref();
        let last = last.and_then(|change| change.steps().last());
        let Some((title, detail, action)) = last.and_then(|change| self.question(change)) else {
            return;
        };
        let idle = self.idle();
        let modal = theme::modal(ctx, "confirm").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(title);
            ui.add_space(4.0);
            ui.label(detail);
            theme::dialog_buttons(ui, action, idle)
        });
        let (confirmed, cancelled) = modal.inner;
        if confirmed {
            if let Some(change) = self.pending_confirm.take() {
                self.run(ctx, false, change);
            }
        } else if cancelled || modal.should_close() {
            self.pending_confirm = None;
        }
    }

    /// Opens the view dialog on the instance's view rules.
    pub(super) fn edit_view(&mut self) {
        let rules = std::fs::read_to_string(view_rules(self.path()));
        self.view_rules = Some(rules.unwrap_or_default());
    }

    /// The dialog that edits which paths the instance's working tree holds.
    pub(super) fn view_dialog(&mut self, ctx: &egui::Context) {
        let idle = self.idle();
        let Some(rules) = &mut self.view_rules else {
            return;
        };
        let modal = theme::modal(ctx, "view").show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading("Edit view");
            ui.add_space(4.0);
            ui.label(
                "One rule per line, as in .gitignore: a path a rule matches is left out of the \
                 working tree, and a rule starting with ! brings it back. No rules keeps \
                 everything.",
            );
            ui.weak(
                "Applying syncs to the branch's latest commit. It refuses while files are ticked, \
                 or where it would delete a file you modified.",
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(rules)
                            .code_editor()
                            .margin(egui::Margin::same(10))
                            .desired_rows(12)
                            .desired_width(f32::INFINITY),
                    );
                });
            theme::dialog_buttons(ui, "Apply", idle)
        });
        let (apply, cancelled) = modal.inner;
        if apply {
            if let Some(rules) = self.view_rules.take() {
                self.run(ctx, false, Change::SetView(rules));
            }
        } else if cancelled || modal.should_close() {
            self.view_rules = None;
        }
    }
}
