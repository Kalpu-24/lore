// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The dialog that finds a file, a branch or a commit by what is typed, and goes to it.

use std::sync::Arc;
use std::sync::mpsc;

use eframe::egui;

use super::Instance;
use super::View;
use super::parts::empty_list;
use super::parts::file_label;
use super::parts::now;
use crate::files::find_files;
use crate::history::short;
use crate::icon::Icon;
use crate::theme;
use crate::words;
use crate::worker::Change;
use crate::worker::drain;
use crate::worker::repainting_channel;

/// The most branches and the most commits the dialog lists, so neither hides the files found.
const EACH: usize = 6;
const ROW: f32 = 36.0;

/// What the dialog is open for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Go to a branch, a commit or a file.
    Anything,
    /// Go to a file.
    File,
    /// Lock a file.
    Lock,
}

/// The dialog, while it is open.
pub struct Finder {
    purpose: Purpose,
    text: String,
    /// The files whose names match.
    files: Vec<String>,
    /// The running search, which stops once its first half is dropped.
    search: Option<(Arc<()>, mpsc::Receiver<Vec<String>>)>,
    /// The hit that Enter picks.
    at: usize,
}

/// Something found.
#[derive(Clone)]
enum Hit {
    Branch(String),
    Commit(String),
    File(String),
}

impl Finder {
    pub fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            text: String::new(),
            files: Vec::new(),
            search: None,
            at: 0,
        }
    }

    /// Takes the files the running search has found.
    pub fn drain(&mut self) {
        let Some((owner, receiver)) = self.search.take() else {
            return;
        };
        let files = &mut self.files;
        let mut receiver = Some(receiver);
        drain(&mut receiver, |found| *files = found);
        self.search = receiver.map(|receiver| (owner, receiver));
    }
}

impl Instance {
    /// Starts the search of the working tree for the text typed, in place of the one running.
    fn start_search(&mut self, ctx: &egui::Context) {
        let root = self.tree.root().to_owned();
        let Some(finder) = &mut self.finder else {
            return;
        };
        finder.at = 0;
        finder.search = None;
        // Enter must not pick a file the text typed since doesn't name.
        finder.files.clear();
        let text = finder.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let (sink, receiver) = repainting_channel(ctx);
        let owner = Arc::new(());
        let wanted = Arc::downgrade(&owner);
        let spawned = std::thread::Builder::new()
            .name("lore-desktop-search".into())
            .spawn(move || sink(find_files(&root, &text, &wanted)));
        finder.search = spawned.ok().map(|_| (owner, receiver));
    }

    /// What the text typed finds: branches, then commits, then files.
    fn hits(&self, finder: &Finder) -> Vec<Hit> {
        let wanted = finder.text.trim().to_lowercase();
        let mut hits = Vec::new();
        if finder.purpose == Purpose::Anything && !wanted.is_empty() {
            let holds = |text: &str| text.to_lowercase().contains(&wanted);
            let branches = self.branches.names().filter(|name| holds(name));
            hits.extend(branches.take(EACH).map(|name| Hit::Branch(name.to_owned())));
            let commits = self.history.revisions.iter().filter(|row| {
                holds(&row.message) || wanted.len() > 3 && row.revision.starts_with(&wanted)
            });
            hits.extend(
                commits
                    .take(EACH)
                    .map(|row| Hit::Commit(row.revision.clone())),
            );
        }
        hits.extend(finder.files.iter().cloned().map(Hit::File));
        hits
    }

    /// Draws the dialog, if it is open, and goes to what the user picks.
    pub(super) fn find(&mut self, ctx: &egui::Context) {
        let Some(mut finder) = self.finder.take() else {
            return;
        };
        let hits = self.hits(&finder);
        let mut picked = None;
        let mut changed = false;
        let modal = theme::modal(ctx, "find").show(ctx, |ui| {
            ui.set_width(520.0);
            let (title, hint) = match finder.purpose {
                Purpose::Anything => ("Search", "Find a file, a branch or a commit"),
                Purpose::File => ("Find a file", "Part of its name; * stands for anything"),
                Purpose::Lock => ("Lock a file", "Find the file to lock"),
            };
            ui.heading(title);
            ui.add_space(4.0);
            let size = egui::vec2(ui.available_width(), 34.0);
            // The arrows move through what was found, rather than the cursor.
            let (up, down, enter) = ui.input_mut(|input| {
                let mut pressed = |key| input.consume_key(egui::Modifiers::NONE, key);
                (
                    pressed(egui::Key::ArrowUp),
                    pressed(egui::Key::ArrowDown),
                    pressed(egui::Key::Enter),
                )
            });
            let field = theme::search_field(ui, &mut finder.text, hint, size);
            field.request_focus();
            changed = field.changed();
            let last = hits.len().saturating_sub(1);
            if down {
                finder.at = (finder.at + 1).min(last);
            } else if up {
                finder.at = finder.at.saturating_sub(1);
            }
            finder.at = finder.at.min(last);
            if enter {
                picked = hits.get(finder.at).cloned();
            }
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut list = egui::ScrollArea::vertical()
                .auto_shrink(false)
                .max_height(360.0);
            if up || down {
                // Keeps the hit Enter picks in view.
                let offset = (finder.at as f32 * ROW - 180.0).max(0.0);
                list = list.vertical_scroll_offset(offset);
            }
            if hits.is_empty() {
                let text = match &finder.search {
                    _ if finder.text.trim().is_empty() => "Type to search",
                    Some(_) => "Searching…",
                    None => "Nothing has that name",
                };
                list.show(ui, |ui| empty_list(ui, text));
                return;
            }
            list.show_rows(ui, ROW, hits.len(), |ui, range| {
                for at in range {
                    if self.hit_row(ui, &hits[at], at == finder.at) {
                        picked = Some(hits[at].clone());
                    }
                }
            });
        });
        let purpose = finder.purpose;
        let close = modal.should_close();
        self.finder = Some(finder);
        if changed {
            self.start_search(ctx);
        }
        if let Some(hit) = picked {
            self.finder = None;
            self.go_to(ctx, hit, purpose);
        } else if close {
            self.finder = None;
        }
    }

    /// One thing found. Returns whether it was clicked.
    fn hit_row(&self, ui: &mut egui::Ui, hit: &Hit, at: bool) -> bool {
        let (Hit::Branch(name) | Hit::Commit(name) | Hit::File(name)) = hit;
        let (response, ()) = theme::row(ui, ROW, at, name, |ui, _| match hit {
            Hit::Branch(name) => {
                let branch = self.branches.named(name);
                let colour = branch.map_or(theme::TEXT_SOFT, |row| self.branch_colour(&row.id));
                Icon::Branch.show(ui, 17.0, colour);
                ui.add_space(4.0);
                theme::line(ui, name, theme::TEXT);
            }
            Hit::Commit(revision) => {
                Icon::History.show(ui, 17.0, theme::TEXT_SOFT);
                ui.add_space(4.0);
                let when = self.revision(revision).and_then(|row| row.timestamp);
                theme::from_right(
                    ui,
                    |ui| {
                        if let Some(then) = when {
                            theme::line(ui, words::ago(then, now()), theme::TEXT_WEAK);
                        }
                    },
                    |ui| {
                        let title = self.title_of(revision);
                        let title = title.unwrap_or_else(|| short(revision).to_owned());
                        theme::line(ui, title, theme::TEXT);
                    },
                );
            }
            Hit::File(path) => file_label(ui, path, true, theme::TEXT),
        });
        response.clicked()
    }

    /// Shows what was picked on its page, or locks the file picked to be locked.
    fn go_to(&mut self, ctx: &egui::Context, hit: Hit, purpose: Purpose) {
        match hit {
            Hit::File(path) if purpose == Purpose::Lock => {
                self.run(ctx, false, Change::Lock(vec![path]));
            }
            Hit::File(path) => self.browse_to(ctx, &path),
            Hit::Commit(revision) => self.show_revision(ctx, &revision),
            Hit::Branch(name) => {
                self.view = View::Branches;
                self.select_branch(ctx, name);
            }
        }
    }
}
