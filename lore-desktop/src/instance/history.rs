// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The History page: the commits of the repository's branches, or of one file, beside what the
//! selected one changed and what can be done with it. Other pages draw their commits with the
//! same graph and wording.

use std::collections::HashMap;
use std::collections::HashSet;

use eframe::egui;

use super::BEHIND;
use super::Instance;
use super::MERGING;
use super::View;
use super::branches::NewBranch;
use super::parts::COMMIT_ROW;
use super::parts::CONTEXT;
use super::parts::FILE_ROW;
use super::parts::TALL_ROW;
use super::parts::WHOLE_FILE;
use super::parts::ago;
use super::parts::bar;
use super::parts::change_style;
use super::parts::day_and_time;
use super::parts::diff_counts;
use super::parts::diff_view;
use super::parts::divider;
use super::parts::empty_list;
use super::parts::file_label;
use super::parts::heading;
use super::parts::inset;
use super::parts::list_progress;
use super::parts::listing_page;
use super::parts::passes;
use super::parts::title;
use super::parts::two_lines;
use crate::history::Count;
use crate::history::HistoryModel;
use crate::history::Line;
use crate::history::Listing;
use crate::history::RevisionRow;
use crate::history::short;
use crate::icon::Icon;
use crate::status::Progress;
use crate::status::RemoteState;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// The space between the graph's lanes in the History page and in a panel beside another, and
/// the widest the graph gets.
const LANE: f32 = 24.0;
const NARROW_LANE: f32 = 18.0;
const GRAPH_WIDTH: f32 = 200.0;
/// The most commits the Home page lists.
const LATEST: usize = 30;

/// What the pages list of the history, worked out each time it, the branches or the status is
/// read.
#[derive(Default)]
pub struct Lists {
    /// The commits the History page shows, and the filters it shows them through: a branch's
    /// name, a person's id, and text.
    pub history: Listing,
    pub branch: Option<String>,
    pub person: Option<String>,
    pub search: Option<String>,
    /// The current branch's last commits.
    pub latest: Listing,
    /// Which of the history's revisions the current branch holds.
    pub held: Vec<bool>,
    /// The places in the branch list of the branches whose latest each revision is.
    pub tips: HashMap<String, Vec<usize>>,
    /// The current branch's revisions that the remote doesn't hold, and how many there are.
    pub unpushed: HashSet<String>,
    pub to_push: Count,
    /// How many revisions of the current branch the working tree doesn't have.
    pub to_sync: Count,
    /// For each branch read back to the default one, by name, the revisions of its own line that
    /// the default branch doesn't hold, and how many of the default branch's it doesn't.
    pub apart: HashMap<String, (Vec<String>, Count)>,
    /// The selected branch's revisions in `apart`.
    pub selected: Listing,
}

impl Lists {
    /// Whether the history is searched for a person or text, which leaves gaps in its graph.
    fn searched(&self) -> bool {
        self.person.is_some() || self.search.as_ref().is_some_and(|s| !s.trim().is_empty())
    }
}

impl Instance {
    /// Works out [`Lists`] again.
    #[lore_macro::test_pub]
    pub(super) fn relist(&mut self) {
        let history = &self.history;
        let branches = &self.branches.rows;
        let lists = &mut self.lists;
        lists.unpushed.clear();
        lists.to_push = Count::default();
        lists.to_sync = Count::default();
        lists.held.clear();
        if let Some(revision) = &self.status.revision {
            let pushed = revision.pushed.as_deref();
            lists.held = history.held_by(&revision.local).unwrap_or_default();
            let remote = match pushed {
                _ if self.status.local_only() => None,
                Some(pushed) => history.held_by(pushed),
                // Of a branch the remote doesn't have, it may hold what was there before it.
                None if revision.remote == RemoteState::NoBranch => {
                    self.branches.named(&revision.branch).and_then(|branch| {
                        if branch.default {
                            Some(vec![false; history.revisions.len()])
                        } else {
                            history.held_by(&branch.point)
                        }
                    })
                }
                // A branch the remote was not asked about may or may not be there.
                None => None,
            };
            let unpushed = remote.and_then(|held| history.beyond(&revision.local, &held));
            if let Some(unpushed) = unpushed {
                lists.to_push = unpushed.count();
                lists.unpushed = unpushed.revisions.into_iter().collect();
            }
            // The working tree can be behind the instance's own copy of the branch too.
            if let Some(here) = history.held_by(&revision.revision) {
                let behind = |latest| Some(history.beyond(latest, &here)?.count());
                let counts = [behind(&revision.local), pushed.and_then(behind)];
                let counts = counts.into_iter().flatten();
                lists.to_sync = counts.max_by_key(|count| count.read).unwrap_or_default();
            }
        }
        let held = &lists.held;
        lists.latest = Listing::new(history, LATEST, |index| held.get(index) == Some(&true));
        lists.tips.clear();
        for (place, branch) in branches.iter().enumerate() {
            let tips = lists.tips.entry(branch.latest().to_owned()).or_default();
            tips.push(place);
        }
        lists.apart.clear();
        if let Some(default) = self.branches.default_row()
            && let Some(base) = history.held_by(default.latest())
        {
            for branch in branches.iter().filter(|branch| !branch.default) {
                // Where the branch was not read back to the default one, that one may hold its
                // commits by a merge older than those read.
                if let Some(ahead) = history.beyond(branch.latest(), &base)
                    && !ahead.more
                    && let Some(held) = history.held_by(branch.latest())
                    && let Some(behind) = history.beyond(default.latest(), &held)
                {
                    let apart = (ahead.revisions, behind.count());
                    lists.apart.insert(branch.name.clone(), apart);
                }
            }
        }
        self.list_selected_branch();
        self.filter_history();
    }

    /// Lists the selected branch's commits that the default one doesn't hold.
    pub(super) fn list_selected_branch(&mut self) {
        let name = self.branches.selected.as_ref();
        let own = name.and_then(|name| self.lists.apart.get(name));
        let own: HashSet<usize> = own
            .into_iter()
            .flat_map(|(revisions, _)| revisions)
            .filter_map(|revision| self.history.position(revision))
            .collect();
        self.lists.selected = Listing::new(&self.history, usize::MAX, |index| own.contains(&index));
    }

    /// Lists the commits the History page's filters let through.
    fn filter_history(&mut self) {
        let history = &self.history;
        let lists = &self.lists;
        let branch = lists.branch.as_deref();
        let held = branch
            .and_then(|name| self.branches.named(name))
            .map(|branch| history.held_by(branch.latest()).unwrap_or_default());
        let listing = Listing::new(history, usize::MAX, |index| {
            let row = &history.revisions[index];
            held.as_ref()
                .is_none_or(|held| held.get(index) == Some(&true))
                && lists.person.as_ref().is_none_or(|id| *id == row.created_by)
                && (passes(&lists.search, &row.message)
                    || passes(&lists.search, short(&row.revision))
                    || row.message.is_empty() && passes(&lists.search, &self.title_at(index)))
        });
        self.lists.history = listing;
    }

    /// The revision of this hash, from the history or from that of a file shown.
    #[lore_macro::test_pub]
    pub(super) fn revision(&self, revision: &str) -> Option<&RevisionRow> {
        let files = self.file_history.iter().map(|file| &file.model);
        std::iter::once(&self.history)
            .chain(files)
            .find_map(|model| model.revisions.get(model.position(revision)?))
    }

    /// What the revision at `index` of the history is called.
    fn title_at(&self, index: usize) -> String {
        let row = &self.history.revisions[index];
        match row.summary() {
            "" => self
                .history
                .merge_message(index, |id| self.branches.name_of(id))
                .unwrap_or_else(|| "No message".to_owned()),
            summary => summary.to_owned(),
        }
    }

    /// What the revision of this hash is called, if it has been read.
    pub(super) fn title_of(&self, revision: &str) -> Option<String> {
        match self.history.position(revision) {
            Some(index) => Some(self.title_at(index)),
            None => Some(self.revision(revision)?.summary().to_owned()),
        }
    }

    /// The colour that tells the branch of this id apart.
    pub(super) fn branch_colour(&self, id: &str) -> egui::Color32 {
        let others = &theme::BRANCHES[2..];
        match self.branches.place_of(id) {
            Some(place @ 0..2) => theme::BRANCHES[place],
            Some(place) => others[(place - 2) % others.len()],
            None => theme::TEXT_WEAK,
        }
    }

    /// Draws the graph beside the row at `at` of `listing`, with this much space between its
    /// lanes, or less for a graph of many.
    pub(super) fn graph_cell(&self, ui: &mut egui::Ui, listing: &Listing, at: usize, lane: f32) {
        let lanes = listing.lanes as f32;
        let lane = lane.min(GRAPH_WIDTH / lanes);
        let size = egui::vec2(lane * lanes, ui.available_height());
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let graph = &listing.graph[at];
        let row = |row: usize| &self.history.revisions[listing.rows[row]];
        let stroke = |line: &Line| {
            let colour = line.owner.map_or(theme::TEXT_WEAK, |owner| {
                self.branch_colour(&row(owner).branch)
            });
            egui::Stroke::new(1.8, colour)
        };
        let x = |lane_at: usize| rect.left() + lane * (lane_at as f32 + 0.5);
        let middle = rect.center().y;
        let painter = ui.painter();
        for (lines, edge) in [(&graph.upper, rect.top()), (&graph.lower, rect.bottom())] {
            for line in lines {
                // A lane meets the node from the side, and the row's edge straight.
                let (node, away) = if edge < middle {
                    (line.to, line.from)
                } else {
                    (line.from, line.to)
                };
                let corner = egui::pos2(x(away), middle);
                let (start, end) = (egui::pos2(x(node), middle), egui::pos2(x(away), edge));
                if node == away {
                    painter.line_segment([start, end], stroke(line));
                } else {
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [start, corner, corner, end],
                        false,
                        egui::Color32::TRANSPARENT,
                        stroke(line),
                    ));
                }
            }
        }
        let node = egui::pos2(x(graph.node), middle);
        let colour = self.branch_colour(&row(at).branch);
        if row(at).parents.len() > 1 {
            let ring = egui::Stroke::new(1.8, colour);
            painter.circle(node, 4.5, theme::BACKGROUND, ring);
        } else {
            painter.circle_filled(node, 4.5, colour);
        }
    }

    /// Shows the revision of this hash in the history of the branches.
    pub(super) fn show_revision(&mut self, ctx: &egui::Context, revision: &str) {
        self.file_history = None;
        self.select_revision(ctx, revision);
    }

    /// Draws the page.
    pub(super) fn history_page(&mut self, ui: &mut egui::Ui) {
        if self.history.selected.is_some() {
            let width = ui.available_width();
            egui::Panel::right("commit")
                .resizable(true)
                .default_size((width * 0.37).clamp(270.0, 400.0))
                .size_range(240.0..=(width * 0.6).max(250.0))
                .frame(listing_page())
                .show(ui, |ui| self.commit_details(ui));
        }
        egui::CentralPanel::default()
            .frame(listing_page())
            .show(ui, |ui| {
                if self.shown_diff().is_some() {
                    self.commit_diff(ui);
                } else if self.file_history.is_some() {
                    self.file_commits(ui);
                } else {
                    self.commits(ui);
                }
            });
    }

    /// The commits of every branch, with their filters over them.
    fn commits(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 520.0;
        let mut changed = false;
        bar(ui, |ui| {
            let search = &mut self.lists.search;
            changed |= super::parts::filter_button(ui, search, "Find a commit", compact);
            let chosen = match &self.lists.person {
                Some(id) => self.person(id),
                None => "Everyone".to_owned(),
            };
            let person = filter_menu(ui, Icon::Person, &chosen, compact);
            egui::Popup::menu(&person).show(|ui| changed |= self.person_menu(ui));
            let chosen = self.lists.branch.as_deref().unwrap_or("All branches");
            let branch = filter_menu(ui, Icon::Branch, chosen, compact);
            egui::Popup::menu(&branch).show(|ui| changed |= self.branch_filter_menu(ui));
            title(ui, |ui| heading(ui, "History"));
        });
        let hint = "Find a commit by its message or its hash";
        changed |= super::parts::filter_field(ui, &mut self.lists.search, hint);
        if changed {
            self.filter_history();
        }
        ui.add_space(8.0);
        if list_progress(
            ui,
            &self.history.progress,
            self.history.revisions.is_empty(),
        ) {
            return;
        }
        let listing = &self.lists.history;
        if listing.rows.is_empty() {
            let text = if self.history.revisions.is_empty() {
                "No commits yet"
            } else {
                "No commit matches"
            };
            empty_list(ui, text);
            return;
        }
        let graph = !self.lists.searched();
        let more = self.history_more && self.lists.branch.is_none() && graph;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut clicked = None;
        let mut older = false;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            COMMIT_ROW,
            listing.rows.len() + usize::from(more),
            |ui, range| {
                for at in range {
                    let Some(&index) = listing.rows.get(at) else {
                        let size = egui::vec2(ui.available_width(), COMMIT_ROW);
                        let layout = egui::Layout::left_to_right(egui::Align::Center);
                        ui.allocate_ui_with_layout(size, layout, |ui| {
                            older =
                                theme::action(ui, Icon::History, "Show older commits").clicked();
                        });
                        break;
                    };
                    let row = &self.history.revisions[index];
                    let graph = graph.then_some((listing, at));
                    if self.commit_row(ui, row, &self.title_at(index), graph) {
                        clicked = Some(row.revision.clone());
                    }
                }
            },
        );
        if older {
            self.history_limit = self.history_limit.saturating_mul(4);
            self.load_history(ui.ctx());
        }
        if let Some(revision) = clicked {
            self.select_revision(ui.ctx(), &revision);
        }
    }

    /// A commit on one line: its place in the graph, its title, the branches whose latest it is,
    /// who made it and when. Returns whether it was clicked.
    fn commit_row(
        &self,
        ui: &mut egui::Ui,
        row: &RevisionRow,
        title: &str,
        graph: Option<(&Listing, usize)>,
    ) -> bool {
        const WHEN: f32 = 100.0;
        /// What a branch's name takes beside its text: its icon, and the space around both.
        const TAG: f32 = 40.0;
        let who = if ui.available_width() < 520.0 {
            0.0
        } else {
            130.0
        };
        let selected = self.history.selected.as_deref() == Some(row.revision.as_str());
        let from = Some(past_graph(ui, graph, LANE, 8.0));
        let (response, ()) = theme::row_from(ui, COMMIT_ROW, selected, title, from, |ui, _| {
            theme::from_right(
                ui,
                |ui| {
                    let size = egui::vec2(WHEN, ui.available_height());
                    let layout = egui::Layout::right_to_left(egui::Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        ui.set_min_width(WHEN);
                        if let Some(then) = row.timestamp {
                            theme::line(ui, ago(then), theme::TEXT_WEAK);
                        }
                    });
                    if who > 0.0 {
                        theme::cell(ui, who, |ui| {
                            if self.lists.unpushed.contains(&row.revision) {
                                Icon::Up
                                    .show(ui, 14.0, theme::TEXT_SOFT)
                                    .on_hover_text("Not pushed yet");
                            } else {
                                ui.add_space(14.0 + ui.spacing().item_spacing.x);
                            }
                            theme::line(ui, self.person(&row.created_by), theme::TEXT_SOFT);
                        });
                    }
                },
                |ui| {
                    if let Some((listing, at)) = graph {
                        self.graph_cell(ui, listing, at, LANE);
                        ui.add_space(8.0);
                    }
                    let tips = self.lists.tips.get(&row.revision).into_iter().flatten();
                    let tips = tips.filter_map(|&place| self.branches.rows.get(place));
                    // A list of branches read since holds others at those places.
                    let tips = tips.filter(|branch| branch.latest() == row.revision);
                    let tips: Vec<_> = tips.collect();
                    // The title leaves room for the branches' names, up to half the row.
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let names = tips.iter().map(|branch| {
                        let name = branch.name.clone();
                        let name = ui.painter().layout_no_wrap(name, font.clone(), theme::TEXT);
                        name.size().x + TAG
                    });
                    let space = ui.available_width();
                    let room = space - names.sum::<f32>().min(space / 2.0);
                    ui.scope(|ui| {
                        ui.set_max_width(room);
                        theme::line(ui, title, theme::TEXT);
                    });
                    for branch in tips {
                        if ui.available_width() < TAG + 16.0 {
                            break;
                        }
                        let colour = self.branch_colour(&branch.id);
                        ui.add_space(4.0);
                        Icon::Branch.show(ui, 14.0, colour);
                        theme::line(ui, &branch.name, colour);
                    }
                },
            );
        });
        response.clicked()
    }

    /// A commit's title over who made it and when, beside its place in a graph. Returns whether
    /// it was clicked.
    pub(super) fn commit_lines(
        &self,
        ui: &mut egui::Ui,
        row: &RevisionRow,
        graph: Option<(&Listing, usize)>,
    ) -> bool {
        let title = self.title_of(&row.revision).unwrap_or_default();
        let from = Some(past_graph(ui, graph, NARROW_LANE, 6.0));
        let (response, ()) = theme::row_from(ui, TALL_ROW, false, &title, from, |ui, _| {
            if let Some((listing, at)) = graph {
                self.graph_cell(ui, listing, at, NARROW_LANE);
                ui.add_space(6.0);
            }
            two_lines(
                ui,
                |ui| {
                    theme::line(ui, &title, theme::TEXT);
                },
                |ui| {
                    let wide = ui.available_width() > 180.0;
                    theme::from_right(
                        ui,
                        |ui| {
                            if self.lists.unpushed.contains(&row.revision) {
                                if wide {
                                    theme::line(ui, "Not pushed", theme::TEXT_SOFT);
                                }
                                Icon::Up
                                    .show(ui, 14.0, theme::TEXT_SOFT)
                                    .on_hover_text("Not pushed yet");
                            }
                        },
                        |ui| {
                            theme::line(ui, self.byline(row), theme::TEXT_WEAK);
                        },
                    );
                },
            );
        });
        response.clicked()
    }

    /// Whose commits the page lists. Returns whether that changed.
    fn person_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.lists.person.clone();
        ui.selectable_value(&mut self.lists.person, None, "Everyone");
        let mut people: Vec<(String, &str)> = self
            .history
            .revisions
            .iter()
            .map(|row| row.created_by.as_str())
            .filter(|id| !id.is_empty())
            .collect::<HashSet<_>>()
            .into_iter()
            .map(|id| (self.person(id), id))
            .collect();
        people.sort_unstable();
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for (name, id) in people {
                    let wanted = Some(id.to_owned());
                    ui.selectable_value(&mut self.lists.person, wanted, name);
                }
            });
        self.lists.person != before
    }

    /// Which branch's commits the page lists. Returns whether that changed.
    fn branch_filter_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.lists.branch.clone();
        ui.selectable_value(&mut self.lists.branch, None, "All branches");
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for name in self.branches.names() {
                    let wanted = Some(name.to_owned());
                    ui.selectable_value(&mut self.lists.branch, wanted, name);
                }
            });
        self.lists.branch != before
    }

    /// The commits that changed one file.
    fn file_commits(&mut self, ui: &mut egui::Ui) {
        let Some(file) = &self.file_history else {
            return;
        };
        let close = bar(ui, |ui| {
            let close = theme::icon_button(ui, Icon::Close, "Show every commit").clicked();
            title(ui, |ui| {
                file_label(ui, &file.path, true, theme::TEXT);
            });
            close
        });
        ui.add_space(8.0);
        let HistoryModel {
            revisions,
            progress,
            ..
        } = &file.model;
        let mut clicked = None;
        if !list_progress(ui, progress, revisions.is_empty()) {
            if revisions.is_empty() {
                empty_list(ui, "No commit holds this file yet");
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                ui,
                COMMIT_ROW,
                revisions.len(),
                |ui, range| {
                    for row in &revisions[range] {
                        let title = self.title_of(&row.revision).unwrap_or_default();
                        if self.commit_row(ui, row, &title, None) {
                            clicked = Some(row.revision.clone());
                        }
                    }
                },
            );
        }
        if close {
            self.file_history = None;
        } else if let Some(revision) = clicked {
            self.select_revision(ui.ctx(), &revision);
        }
    }

    /// One file's changes in the selected commit.
    fn commit_diff(&mut self, ui: &mut egui::Ui) {
        let Some(diff) = self.shown_diff() else {
            return;
        };
        let close = bar(ui, |ui| {
            let close = theme::action(ui, Icon::Close, "Close").clicked();
            title(ui, |ui| {
                file_label(ui, &diff.path, true, theme::TEXT);
                ui.add_space(4.0);
                diff_counts(ui, diff);
            });
            close
        });
        ui.add_space(8.0);
        if diff_view(ui, diff) {
            let (path, source, target) =
                (diff.path.clone(), diff.source.clone(), diff.target.clone());
            self.open_diff(ui.ctx(), &path, &source, &target, WHOLE_FILE);
        } else if close {
            self.close_diff();
        }
    }

    /// The selected commit: what it says, who made it, what can be done with it, and the files
    /// it changed.
    fn commit_details(&mut self, ui: &mut egui::Ui) {
        let selected = self.history.selected.clone().unwrap_or_default();
        let title = self.title_of(&selected).unwrap_or_default();
        let Some(row) = self.revision(&selected).cloned() else {
            // A history read again without it leaves nothing to show of it.
            if self.history.progress != Progress::Running {
                self.history.selected = None;
            }
            return;
        };
        let mut close = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            close = theme::icon_button(ui, Icon::Close, "Close").clicked();
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                inset(ui, |ui| {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(theme::semibold(&title, 15.5)).wrap());
                });
            });
        });
        ui.add_space(4.0);
        inset(ui, |ui| {
            let who = self.person(&row.created_by);
            if !who.is_empty() {
                theme::line(ui, who, theme::TEXT_SOFT);
            }
            if let Some(then) = row.timestamp {
                theme::line(ui, day_and_time(then), theme::TEXT_WEAK);
            }
            ui.horizontal(|ui| {
                theme::line(
                    ui,
                    format!("{}   {}", row.number, short(&row.revision)),
                    theme::TEXT_WEAK,
                );
                if theme::icon_button(ui, Icon::Copy, "Copy the commit's hash").clicked() {
                    ui.copy_text(row.revision.clone());
                }
            });
            if !row.description().is_empty() {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("description")
                    .max_height(160.0)
                    .show(ui, |ui| ui.label(row.description()));
            }
        });
        ui.add_space(8.0);
        self.commit_actions(ui, &row, &title);
        divider(ui);
        let file = self.commit_files(ui);
        if close {
            self.history.selected = None;
            self.close_diff();
        } else if let Some(path) = file
            && let Some(parent) = row.parents.first()
        {
            self.open_diff(ui.ctx(), &path, parent, &row.revision, CONTEXT);
        }
    }

    /// The change that brings the files to how they were at the commit `row`: on the current
    /// branch where it was committed there or the branch starts at it, and otherwise on its own,
    /// which the library moves to whatever the branch asked from. `None` where that branch isn't
    /// listed.
    #[lore_macro::test_pub]
    pub(super) fn going_to(&self, row: &RevisionRow) -> Option<Change> {
        let revision = row.revision.clone();
        let current = self.branch();
        if current.is_some_and(|branch| branch.id == row.branch || branch.point == revision) {
            return Some(Change::Sync(revision));
        }
        let branch = self.branches.name_of(&row.branch)?;
        Some(Change::Switch { branch, revision })
    }

    /// What can be done with the commit `row`, called `title`.
    fn commit_actions(&mut self, ui: &mut egui::Ui, row: &RevisionRow, title: &str) {
        let idle = self.idle();
        let at = self.history.position(&row.revision);
        let held = at.is_some_and(|at| self.lists.held.get(at) == Some(&true));
        let here = self
            .status
            .revision
            .as_ref()
            .is_some_and(|current| current.revision == row.revision);
        let go = self.going_to(row);
        let off = if !self.at_latest() {
            Some(BEHIND)
        } else if self.merging().is_some() {
            Some(MERGING)
        } else {
            None
        };
        ui.spacing_mut().interact_size.y = 32.0;
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_enabled_ui(idle && !here && go.is_some(), |ui| {
            let button = theme::action(ui, Icon::History, "Go to this version")
                .on_hover_text("Change your files to how they were at this commit")
                .on_disabled_hover_text(if here {
                    "Your files are at this version"
                } else if idle {
                    "The commit's branch is archived"
                } else {
                    "Working…"
                });
            if button.clicked() {
                self.pending_confirm.clone_from(&go);
            }
        });
        ui.add_enabled_ui(idle && (here || go.is_some()), |ui| {
            let button = theme::action(ui, Icon::Branch, "New branch from here");
            if button.clicked() {
                self.new_branch = Some(NewBranch {
                    from: Some((title.to_owned(), go.filter(|_| !here))),
                    ..NewBranch::default()
                });
            }
        });
        let simple = row.parents.len() == 1;
        ui.add_enabled_ui(idle && held && simple && off.is_none(), |ui| {
            let button = theme::action(ui, Icon::Undo, "Undo this commit")
                .on_hover_text("Make a commit that takes back what this one changed")
                .on_disabled_hover_text(if !simple {
                    "A merge and the first commit can't be undone"
                } else if !held {
                    "The commit is on another branch"
                } else {
                    off.unwrap_or("Working…")
                });
            if button.clicked() {
                self.pending_confirm = Some(Change::Undo {
                    revision: row.revision.clone(),
                    message: format!("Undo \"{title}\""),
                });
            }
        });
    }

    /// The files the selected commit changed. Returns the path of the one clicked.
    fn commit_files(&self, ui: &mut egui::Ui) -> Option<String> {
        let changes = &self.history.changes;
        let progress = &self.history.changes_progress;
        if *progress == Progress::Done {
            inset(ui, |ui| heading(ui, words::count(changes.len(), "file")));
            ui.add_space(4.0);
        }
        if list_progress(ui, progress, changes.is_empty()) {
            return None;
        }
        let open = self.shown_diff().map(|diff| diff.path.as_str());
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("files")
            .auto_shrink(false)
            .show_rows(ui, FILE_ROW, changes.len(), |ui, range| {
                for change in &changes[range] {
                    let selected = open == Some(change.path.as_str());
                    let (response, ()) =
                        theme::row(ui, FILE_ROW, selected, &change.path, |ui, _| {
                            let (icon, colour, name) = change_style(change.action, false);
                            theme::from_right(
                                ui,
                                |ui| {
                                    icon.show(ui, 16.0, colour).on_hover_text(name);
                                },
                                |ui| file_label(ui, &change.path, true, theme::TEXT),
                            );
                        });
                    let mut hover = match &change.from_path {
                        Some(from) => format!("{from}\nto {}", change.path),
                        None => change.path.clone(),
                    };
                    if change.size > 0 {
                        hover.push_str(&format!("\n{}", words::size(change.size)));
                    }
                    if response.on_hover_text(hover).clicked() {
                        clicked = Some(change.path.clone());
                    }
                }
            });
        clicked
    }

    /// Goes back to the History page as it first opens, with every filter off.
    pub(super) fn all_history(&mut self) {
        self.lists.branch = None;
        self.lists.person = None;
        self.lists.search = None;
        self.file_history = None;
        self.history.selected = None;
        self.close_diff();
        self.filter_history();
        self.view = View::History;
    }
}

/// How wide a graph of `listing` is drawn with lanes up to `lane` wide.
fn graph_width(listing: &Listing, lane: f32) -> f32 {
    let lanes = listing.lanes as f32;
    lane.min(GRAPH_WIDTH / lanes) * lanes
}

/// Where the line under a row starts past its `graph`, drawn with lanes up to `lane` wide and
/// `gap` and the item spacing before the text.
fn past_graph(ui: &egui::Ui, graph: Option<(&Listing, usize)>, lane: f32, gap: f32) -> f32 {
    graph.map_or(0.0, |(listing, _)| {
        theme::ROW_MARGIN + graph_width(listing, lane) + ui.spacing().item_spacing.x + gap
    })
}

/// A filter that opens a menu: its icon, what it is set to, and a chevron.
fn filter_menu(ui: &mut egui::Ui, icon: Icon, chosen: &str, compact: bool) -> egui::Response {
    if compact {
        return theme::icon_button(ui, icon, chosen);
    }
    let chevron = Icon::ChevronDown.atom();
    theme::quiet(ui, (icon.atom(), chosen.to_owned(), chevron))
}
