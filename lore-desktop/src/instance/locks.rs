// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The Locks page: the files that are locked on any branch, the user's own first.

use std::collections::BTreeMap;

use eframe::egui;

use super::Instance;
use super::NO_REMOTE;
use super::finder::Finder;
use super::finder::Purpose;
use super::parts::COMMIT_ROW;
use super::parts::ago;
use super::parts::bar;
use super::parts::empty_list;
use super::parts::file_label;
use super::parts::filter_button;
use super::parts::filter_field;
use super::parts::heading;
use super::parts::list_progress;
use super::parts::listing_page;
use super::parts::now;
use super::parts::passes;
use super::parts::title;
use crate::icon::Icon;
use crate::locks::LockRow;
use crate::status::Progress;
use crate::theme;
use crate::worker::Change;

/// How long a lock is held before it stands out, in milliseconds: three days.
const LONG: u64 = 3 * 24 * 60 * 60 * 1000;

/// A row of the page, all of one height so only those in view are drawn.
enum Row {
    /// The name of a part of the list, with how many locks are in it.
    Title(&'static str, usize),
    /// The lock at this index.
    Lock(usize),
}

impl Instance {
    /// Draws the page.
    pub(super) fn locks_page(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(listing_page())
            .show(ui, |ui| {
                let compact = ui.available_width() < 640.0;
                let local_only = self.status.local_only();
                bar(ui, |ui| {
                    let label = theme::semibold("Lock a file", 13.5);
                    let size = egui::vec2(0.0, 30.0);
                    let ready = self.idle() && !local_only;
                    let lock = theme::primary(ui, (Icon::Lock.atom(), label), ready, size)
                        .on_hover_text("So no one else can change it on this branch")
                        .on_disabled_hover_text(if local_only { NO_REMOTE } else { "Working…" });
                    if lock.clicked() {
                        self.finder = Some(Finder::new(Purpose::Lock));
                    }
                    ui.add_space(4.0);
                    filter_button(ui, &mut self.lock_filter, "Filter", compact);
                    title(ui, |ui| {
                        heading(ui, "Locked files");
                        ui.add_space(4.0);
                        let hint = "Only the person who holds a lock can change the file";
                        theme::line(ui, hint, theme::TEXT_WEAK);
                    });
                });
                filter_field(
                    ui,
                    &mut self.lock_filter,
                    "Find a file, a branch or a person",
                );
                ui.add_space(8.0);
                if local_only {
                    empty_list(ui, NO_REMOTE);
                } else if !list_progress(ui, &self.locks.progress, self.locks.rows.is_empty()) {
                    self.lock_list(ui);
                }
            });
    }

    /// The branch of `lock`, by name where it is listed.
    fn lock_branch(&self, lock: &LockRow) -> String {
        let name = self.branches.name_of(&lock.branch);
        name.unwrap_or_else(|| "An archived branch".to_owned())
    }

    /// The user's locks, to release the selected ones, over those others hold.
    fn lock_list(&mut self, ui: &mut egui::Ui) {
        let (mut mine, mut others) = (Vec::new(), Vec::new());
        for (index, lock) in self.locks.rows.iter().enumerate() {
            if passes(&self.lock_filter, &lock.path)
                || passes(&self.lock_filter, &self.person(&lock.owner))
                || passes(&self.lock_filter, &self.lock_branch(lock))
            {
                let part = if self.holds(lock) {
                    &mut mine
                } else {
                    &mut others
                };
                part.push(Row::Lock(index));
            }
        }
        if mine.is_empty() && others.is_empty() {
            let text = match self.locks.progress {
                Progress::Done if self.locks.rows.is_empty() => "No file is locked",
                _ => "No lock matches",
            };
            empty_list(ui, text);
            return;
        }
        let mut rows = Vec::with_capacity(mine.len() + others.len() + 2);
        for (name, part) in [("Yours", mine), ("Held by others", others)] {
            if !part.is_empty() {
                rows.push(Row::Title(name, part.len()));
                rows.extend(part);
            }
        }
        let selected = self.locks.selected().count();
        let mut toggled = None;
        let mut unlock = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            COMMIT_ROW,
            rows.len(),
            |ui, range| {
                for at in range {
                    match &rows[at] {
                        Row::Title(name, count) => {
                            let mine = *name == "Yours";
                            if self.lock_title(ui, name, *count, mine.then_some(selected), at > 0) {
                                unlock = Some(self.locks.selected().cloned().collect());
                            }
                        }
                        Row::Lock(index) => {
                            let lock = &self.locks.rows[*index];
                            match self.lock_row(ui, *index, lock) {
                                (true, _) => toggled = Some(*index),
                                (_, true) => unlock = Some(vec![lock.clone()]),
                                _ => {}
                            }
                        }
                    }
                }
            },
        );
        if let Some(index) = toggled {
            self.locks.toggle(index);
        }
        if let Some(locks) = unlock {
            self.unlock(ui.ctx(), locks);
        }
    }

    /// The name of a part of the list, under a line where `divided`, with releasing the
    /// `selected` locks in it. Returns whether the user asked for that.
    fn lock_title(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        count: usize,
        selected: Option<usize>,
        divided: bool,
    ) -> bool {
        let size = egui::vec2(ui.available_width(), COMMIT_ROW);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if divided {
            let line = egui::Stroke::new(1.0, theme::BORDER);
            ui.painter().hline(rect.x_range(), rect.top() + 2.0, line);
        }
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let mut unlock = false;
        if let Some(selected) = selected.filter(|count| *count > 0) {
            ui.add_enabled_ui(self.idle(), |ui| {
                let label = format!("Unlock {selected} selected");
                unlock = theme::action(ui, Icon::Unlock, &label).clicked();
            });
        }
        title(&mut ui, |ui| {
            heading(ui, name);
            theme::line(ui, count.to_string(), theme::TEXT_WEAK);
        });
        unlock
    }

    /// One lock: its file, its branch, since when it is held and by whom. Returns whether it was
    /// ticked or cleared, and whether to release it.
    fn lock_row(&self, ui: &mut egui::Ui, index: usize, lock: &LockRow) -> (bool, bool) {
        let mine = self.holds(lock);
        let selected = self.locks.is_selected(index);
        let idle = self.idle();
        let (response, ticked) = theme::row(ui, COMMIT_ROW, selected, &lock.path, |ui, _| {
            let width = ui.available_width();
            let mut ticked = false;
            if mine {
                let label = format!("Select {}", lock.path);
                ticked = theme::checkbox(ui, Some(selected), &label).clicked();
            } else {
                ui.add_space(16.0 + ui.spacing().item_spacing.x);
            }
            ui.add_space(4.0);
            theme::from_right(
                ui,
                |ui| {
                    theme::cell(ui, width * 0.18, |ui| {
                        Icon::Person.show(ui, 14.0, theme::TEXT_SOFT);
                        theme::line(ui, self.person(&lock.owner), theme::TEXT);
                    });
                    theme::cell(ui, width * 0.16, |ui| {
                        let colour = if now().saturating_sub(lock.locked_at) >= LONG {
                            theme::WARNING
                        } else {
                            theme::TEXT_SOFT
                        };
                        theme::line(ui, ago(lock.locked_at), colour);
                    });
                    theme::cell(ui, width * 0.22, |ui| {
                        Icon::Branch.show(ui, 14.0, theme::TEXT_SOFT);
                        theme::line(ui, self.lock_branch(lock), theme::TEXT_SOFT);
                    });
                },
                |ui| file_label(ui, &lock.path, true, theme::TEXT),
            );
            ticked
        });
        let mut unlock = false;
        response.context_menu(|ui| {
            let label = if mine { "Unlock" } else { "Unlock for them" };
            let button = egui::Button::new((Icon::Unlock.atom(), label));
            unlock = ui
                .add_enabled(idle, button)
                .on_hover_text("The remote refuses this unless you may release the lock")
                .clicked();
            if ui.button((Icon::Copy.atom(), "Copy path")).clicked() {
                ui.copy_text(lock.path.clone());
            }
        });
        (ticked || mine && response.clicked(), unlock)
    }

    /// Releases `locks`, each on its branch.
    fn unlock(&mut self, ctx: &egui::Context, locks: Vec<LockRow>) {
        let mut branches: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for lock in locks {
            branches.entry(lock.branch).or_default().push(lock.path);
        }
        let steps = branches
            .into_iter()
            .map(|(branch, paths)| Change::Unlock { branch, paths });
        self.run(ctx, false, Change::Several(steps.collect()));
    }
}
