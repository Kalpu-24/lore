// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The frame around a tab's pages: the column of pages, the bar with the branch and what syncs
//! it, and the strips that say what needs the user.

use eframe::egui;

use super::Instance;
use super::MERGING;
use super::NO_REMOTE;
use super::View;
use super::Wanted;
use super::already_open;
use super::branches::NewBranch;
use super::finder::Finder;
use super::finder::Purpose;
use super::parts::PAGE_MARGIN;
use super::parts::REVEAL;
use super::parts::heading;
use super::parts::notice;
use super::parts::page;
use crate::history::Count;
use crate::home::HomeAction;
use crate::home::remote_state;
use crate::icon::Icon;
use crate::library::Library;
use crate::library::folder_name;
use crate::notify::Live;
use crate::status::RemoteState;
use crate::status::Section;
use crate::status::StatusModel;
use crate::theme;
use crate::words;
use crate::worker::Change;

/// The height of the bar over the pages, and of a strip below it.
const HEAD: f32 = 64.0;
const STRIP: f32 = 56.0;

/// Opens Search from any page.
const SEARCH_KEY: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::P);
/// Reads the instance again.
const REFRESH_KEY: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::F5);

/// The change that brings the working tree to the latest revision of `branch`.
pub fn switch_to(branch: &str) -> Change {
    Change::Switch {
        branch: branch.to_owned(),
        revision: String::new(),
    }
}

/// How the instance stands against its remote: whether the remote answers, and whether it is in
/// sync, or its automatic sync is `paused` or `waiting`. The Sync and Push buttons count what
/// there is to exchange.
fn standing(
    status: &StatusModel,
    paused: bool,
    waiting: bool,
) -> Option<(Icon, &'static str, egui::Color32)> {
    match status.revision.as_ref()?.remote {
        RemoteState::Unavailable | RemoteState::Unauthorized => remote_state(status),
        _ if status.local_only() => remote_state(status),
        _ if paused => Some((Icon::Cloud, "Sync paused", theme::TEXT_SOFT)),
        _ if waiting => Some((Icon::Warning, "Sync waiting", theme::WARNING)),
        RemoteState::InSync => Some((Icon::CloudCheck, "Synced", theme::ADDED)),
        _ => Some((Icon::CloudCheck, "Online", theme::ADDED)),
    }
}

/// Buttons for the open repositories: the `others` before and after the one at `here`, which is
/// shown selected where it is a repository. The path of the one clicked, other than `here`.
fn repository_buttons(ui: &mut egui::Ui, others: [&[Instance]; 2], here: &str) -> Option<String> {
    let [before, after] = others;
    let paths = before.iter().map(Instance::path);
    let paths = paths
        .chain(std::iter::once(here))
        .chain(after.iter().map(Instance::path));
    let mut wanted = None;
    for path in paths.filter(|path| !path.is_empty()) {
        let selected = path == here;
        let item = egui::Button::selectable(selected, (Icon::Box.atom(), folder_name(path)));
        if ui.add(item).on_hover_text(path).clicked() && !selected {
            wanted = Some(path.to_owned());
        }
    }
    wanted
}

impl Instance {
    /// Draws the instance into `ui`, with the window's other instances, those shown before it
    /// and those after, for its menu to switch to.
    pub fn show(&mut self, ui: &mut egui::Ui, library: &mut Library, others: [&[Instance]; 2]) {
        if !self.opened {
            let busy = self.status.is_running().then(|| {
                let note = self.status.note.as_ref();
                note.map_or_else(|| format!("Setting up {}…", self.path()), |n| n.0.clone())
            });
            // The page is disabled while busy, so the open repositories stay in reach above it.
            let any_open = others.iter().flat_map(|tabs| tabs.iter());
            if busy.is_some() && any_open.clone().any(|tab| !tab.path().is_empty()) {
                egui::Panel::top("open repositories")
                    .show_separator_line(false)
                    .frame(page(egui::Margin::symmetric(24, 12)))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.weak("Open");
                            if let Some(path) = repository_buttons(ui, others, "") {
                                self.wanted = Some(Wanted::Repository(path));
                            }
                        });
                    });
            }
            let mut action = None;
            egui::CentralPanel::default().show(ui, |ui| {
                action = self.home.show(ui, library, busy.as_deref());
            });
            // A repository open already is shown as it is, rather than read again here.
            let shown = match &action {
                Some(HomeAction::Open(path)) => already_open(others, path),
                _ => None,
            };
            if let Some(path) = shown {
                self.wanted = Some(Wanted::Repository(path.to_owned()));
            } else if let Some(action) = action {
                self.act(ui.ctx(), action);
            }
            return;
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(theme::NAV_WIDTH)
            .frame(page(egui::Margin::symmetric(14, 0)))
            .show(ui, |ui| self.nav(ui, others, library));
        egui::Panel::top("head")
            .exact_size(HEAD)
            .frame(page(egui::Margin::symmetric(PAGE_MARGIN, 0)))
            .show(ui, |ui| self.head(ui));
        self.strips(ui);
        match self.view {
            View::Home => self.home_page(ui),
            View::History => self.history_page(ui),
            View::Branches => self.branches_page(ui),
            View::Locks => self.locks_page(ui),
            View::Conflicts => self.conflicts_page(ui),
        }
        let ctx = ui.ctx().clone();
        self.confirm(&ctx);
        self.view_dialog(&ctx);
        self.new_branch_dialog(&ctx);
        self.find(&ctx);
    }

    /// The strips under the bar, each only while there is something to say: what the last call
    /// failed at, that the user is signed out, and the merge in progress.
    fn strips(&mut self, ui: &mut egui::Ui) {
        let frame = || page(egui::Margin::symmetric(PAGE_MARGIN, 10));
        if let Some(problem) = self.status.problem().map(str::to_owned) {
            egui::Panel::top("problem").frame(frame()).show(ui, |ui| {
                let dismissed = notice(ui, &problem, theme::ERROR, |ui| {
                    theme::icon_button(ui, Icon::Close, "Dismiss").clicked()
                });
                if dismissed {
                    self.status.dismiss_problem();
                }
            });
        }
        let refused = self
            .status
            .revision
            .as_ref()
            .is_some_and(|revision| revision.remote == RemoteState::Unauthorized);
        if refused && self.status.user.is_none() && !self.status.local_only() {
            let idle = self.idle();
            egui::Panel::top("signed_out")
                .frame(frame())
                .show(ui, |ui| {
                    let hint = "You're signed out. Sign in to sync, push and lock files.";
                    let sign_in = notice(ui, hint, theme::WARNING, |ui| {
                        ui.add_enabled_ui(idle, |ui| theme::action(ui, Icon::Person, "Sign in"))
                            .inner
                            .clicked()
                    });
                    if sign_in {
                        self.run(ui.ctx(), false, Change::LogIn);
                    }
                });
        }
        if self.merging().is_some() {
            egui::Panel::top("merge")
                .exact_size(STRIP)
                .frame(page(egui::Margin::symmetric(PAGE_MARGIN, 0)))
                .show(ui, |ui| self.merge_strip(ui));
        }
    }

    /// The column beside the pages: the repository with the window's `others` to switch to, the
    /// pages, and below them how it stands against its remote and the settings, which the
    /// `library` keeps.
    fn nav(&mut self, ui: &mut egui::Ui, others: [&[Instance]; 2], library: &mut Library) {
        let below = egui::Margin {
            top: 8,
            bottom: 18,
            ..egui::Margin::ZERO
        };
        egui::Panel::bottom("standing")
            .show_separator_line(false)
            .frame(page(below))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                self.standing(ui, library.is_paused(self.path()));
                let settings = theme::nav_item(ui, Icon::Settings, "Settings", None, 0, false);
                egui::Popup::menu(&settings).show(|ui| self.settings_menu(ui, library));
            });
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(12.0);
        self.repository_menu(ui, others);
        ui.add_space(20.0);
        let conflicts = self.status.files(Section::Unmerged).len();
        for (view, icon, label) in [
            (View::Home, Icon::Home, "Home"),
            (View::History, Icon::History, "History"),
            (View::Branches, Icon::Branch, "Branches"),
            (View::Locks, Icon::Lock, "Locks"),
            (View::Conflicts, Icon::Warning, "Conflicts"),
        ] {
            let active = self.view == view;
            let (tint, waiting) = if view != View::Conflicts {
                (None, 0)
            } else if conflicts > 0 || active {
                (Some(theme::WARNING), conflicts)
            } else {
                continue;
            };
            if theme::nav_item(ui, icon, label, tint, waiting, active).clicked() {
                self.go(ui.ctx(), view);
            }
        }
    }

    /// Shows the page `view`, or its start where it is shown already.
    pub(super) fn go(&mut self, ctx: &egui::Context, view: View) {
        if self.view == view && view == View::History {
            self.all_history();
        }
        self.view = view;
        match view {
            View::Home => {
                self.tree.reread();
                self.reread_open(ctx);
            }
            View::Conflicts => self.open_next_conflict(),
            View::History | View::Branches | View::Locks => {}
        }
    }

    /// The repository's name, over a menu of the window's `others` to switch to and of what to
    /// do with this one.
    fn repository_menu(&mut self, ui: &mut egui::Ui, others: [&[Instance]; 2]) {
        let name = self.title();
        let (button, ()) = theme::row_from(ui, 40.0, false, &name, None, |ui, _| {
            ui.add_space(3.0);
            Icon::Box.show(ui, 18.0, theme::TEXT_SOFT);
            ui.add_space(3.0);
            theme::from_right(
                ui,
                |ui| {
                    Icon::ChevronDown.show(ui, 13.0, theme::TEXT_SOFT);
                },
                |ui| {
                    heading(ui, &name);
                },
            );
        });
        let button = button.on_hover_text(self.path());
        egui::Popup::menu(&button).show(|ui| {
            if let Some(path) = repository_buttons(ui, others, self.path()) {
                self.wanted = Some(Wanted::Repository(path));
            }
            ui.separator();
            if ui.button((Icon::Home.atom(), "All repositories")).clicked() {
                self.wanted = Some(Wanted::Home);
            }
            if ui.button((Icon::FolderOut.atom(), REVEAL)).clicked() {
                let path = std::path::PathBuf::from(self.path());
                self.reveal(&path);
            }
            if ui.button((Icon::Copy.atom(), "Copy path")).clicked() {
                ui.copy_text(self.path().to_owned());
            }
            ui.separator();
            // A change left running would report to no one, and another could start beside it
            // once the repository opens again.
            let close = egui::Button::new((Icon::Close.atom(), "Close repository"));
            let close = ui
                .add_enabled(self.idle(), close)
                .on_hover_text("Its files stay on disk, and it stays among All repositories")
                .on_disabled_hover_text("Working…");
            if close.clicked() {
                self.wanted = Some(Wanted::Close);
            }
        });
    }

    /// How the instance stands against its remote and syncs with it, unless `paused`, or the
    /// running call's progress.
    fn standing(&self, ui: &mut egui::Ui, paused: bool) {
        let size = egui::vec2(ui.available_width(), 36.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(theme::ROW_MARGIN + 3.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        // The library has no way to cancel a call, so a running one shows only its progress.
        if self.status.is_running() {
            ui.add(egui::Spinner::new().size(18.0).color(theme::TEXT_SOFT));
            ui.add_space(3.0);
            let note = self.status.note.as_ref();
            let label = note.map_or("Working…", |note| &note.0);
            let label = theme::line(&mut ui, label, theme::TEXT_SOFT);
            if let Some(fraction) = note.and_then(|note| note.1) {
                let mut bar = egui::Rect::from_min_max(
                    egui::pos2(label.rect.left(), rect.bottom() - 4.0),
                    egui::pos2(rect.right() - theme::ROW_MARGIN, rect.bottom() - 2.0),
                );
                ui.painter().rect_filled(bar, 1, theme::PRESSED);
                bar.set_width(bar.width() * fraction);
                ui.painter().rect_filled(bar, 1, theme::TEXT_SOFT);
            }
        } else if let Some((icon, label, colour)) =
            standing(&self.status, paused, self.auto.waiting.is_some())
        {
            icon.show(&mut ui, 18.0, colour);
            ui.add_space(3.0);
            theme::line(&mut ui, label, theme::TEXT_SOFT);
        }
        let Some(revision) = &self.status.revision else {
            return;
        };
        response.on_hover_ui(|ui| {
            if let Some(waiting) = &self.auto.waiting {
                ui.label(waiting);
            }
            if !self.status.local_only() {
                ui.label(if paused {
                    "Automatic sync is paused; turn it on in Settings"
                } else {
                    "Pushes your commits and takes the remote's as they come"
                });
            }
            ui.label(revision.remote.label());
            ui.label(format!("Revision {}", revision.revision_number));
            if let Some(updated) = self.updated {
                ui.label(format!("Updated {}", updated.format("%H:%M:%S")));
                match &self.live.live {
                    Live::On => {
                        ui.label("Refreshes when someone pushes, branches or locks");
                    }
                    Live::Unavailable(reason) => {
                        ui.label(format!(
                            "No live updates, so it refreshes when the window gains focus: \
                             {reason}"
                        ));
                    }
                    Live::Off | Live::Subscribing => {}
                }
            }
        });
    }

    /// Whether the instance syncs on its own, which the `library` keeps, what it keeps in its
    /// working tree, and signing in or out.
    fn settings_menu(&mut self, ui: &mut egui::Ui, library: &mut Library) {
        if !self.status.local_only() {
            let mut on = !library.is_paused(self.path());
            let toggle = ui.checkbox(&mut on, "Sync automatically").on_hover_text(
                "Push each commit and publish a new branch, and take the remote's commits as they \
                 come while nothing local stands in the way",
            );
            if toggle.changed() {
                library.set_paused(self.path(), !on);
                if on {
                    self.auto_sync_again();
                }
            }
            ui.separator();
        }
        let idle = self.idle();
        let label = if self.custom_view {
            "Edit view (some paths left out)…"
        } else {
            "Edit view…"
        };
        if ui
            .add_enabled(idle, egui::Button::new(label))
            .on_hover_text("Choose which paths the working tree holds")
            .clicked()
        {
            self.edit_view();
        }
        if self.status.local_only() {
            return;
        }
        ui.separator();
        let (label, change) = if let Some(user) = &self.status.user {
            ui.weak(format!("Signed in as {}", user.name));
            ("Sign out", Change::LogOut)
        } else {
            ("Sign in", Change::LogIn)
        };
        if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
            self.run(ui.ctx(), false, change);
        }
    }

    /// Over every page: the current branch, and from the right the menu, Push, Sync and Search.
    fn head(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 640.0;
        let idle = self.idle();
        let local_only = self.status.local_only();
        let mut change = None;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.spacing_mut().interact_size.y = 32.0;
            let menu = theme::icon_button(ui, Icon::More, "More");
            egui::Popup::menu(&menu).show(|ui| self.more_menu(ui));
            let counted = |label: &str, count: Count| match count.read {
                0 => label.to_owned(),
                _ => format!("{label} {count}"),
            };
            ui.add_enabled_ui(idle && !local_only, |ui| {
                let label = counted("Push", self.lists.to_push);
                let push = theme::action_or_icon(ui, Icon::Up, &label, compact)
                    .on_hover_text("Send your commits to the remote")
                    .on_disabled_hover_text(if local_only { NO_REMOTE } else { "Working…" });
                if push.clicked() {
                    change = Some(self.push());
                }
            });
            ui.add_enabled_ui(idle, |ui| {
                let label = counted("Sync", self.lists.to_sync);
                let sync = theme::action_or_icon(ui, Icon::Down, &label, compact).on_hover_text(
                    "Get the branch's latest commits, merging them with yours if you have some",
                );
                if sync.clicked() {
                    change = Some(Change::Sync(String::new()));
                }
            });
            // A dialog over the page takes the keys.
            let free = ui.memory(|memory| memory.top_modal_layer().is_none());
            let (find, reload) = ui.input_mut(|input| {
                let find = free && input.consume_shortcut(&SEARCH_KEY);
                (find, free && input.consume_shortcut(&REFRESH_KEY))
            });
            let search =
                theme::action_or_icon(ui, Icon::Search, "Search", compact).on_hover_ui(|ui| {
                    let keys = ui.ctx().format_shortcut(&SEARCH_KEY);
                    ui.label(format!("Find a file, a branch or a commit ({keys})"));
                });
            if search.clicked() || find {
                self.finder = Some(Finder::new(Purpose::Anything));
            }
            if reload && idle {
                self.refresh(ui.ctx());
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                self.branch_menu(ui);
            });
        });
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// Reading the instance again, and the forced changes.
    fn more_menu(&mut self, ui: &mut egui::Ui) {
        let idle = self.idle();
        let refresh =
            egui::Button::new("Refresh").shortcut_text(ui.ctx().format_shortcut(&REFRESH_KEY));
        if ui
            .add_enabled(idle, refresh)
            .on_hover_text("Read the files, the history, the branches and the locks again")
            .clicked()
        {
            self.refresh(ui.ctx());
        }
        if ui
            .add_enabled(idle, egui::Button::new("Scan for changes"))
            .on_hover_text("Walk the working tree for changes made outside Lore")
            .clicked()
        {
            self.run(ui.ctx(), true, Change::None);
        }
        ui.separator();
        let merging = self.merging().is_some();
        if ui
            .add_enabled(idle && !merging, egui::Button::new("Force sync…"))
            .on_hover_text("Sync, discarding the changes you have not committed")
            .on_disabled_hover_text(if merging { MERGING } else { "Working…" })
            .clicked()
        {
            self.pending_confirm = Some(Change::force_sync());
        }
        let push = egui::Button::new("Force push…");
        if ui
            .add_enabled(idle && !self.status.local_only(), push)
            .on_hover_text("Push, replacing the remote's branch where it moved on")
            .on_disabled_hover_text(if idle { NO_REMOTE } else { "Working…" })
            .clicked()
        {
            self.pending_confirm = Some(Change::ForcePush(self.current_branch().to_owned()));
        }
    }

    /// The current branch, over a list of the others to switch to.
    fn branch_menu(&mut self, ui: &mut egui::Ui) {
        let current = self.current_branch().to_owned();
        if current.is_empty() {
            return;
        }
        let name = theme::semibold(&current, 20.0).color(theme::TEXT);
        let button = theme::quiet(ui, (Icon::Branch.atom(), name, Icon::ChevronDown.atom()))
            .on_hover_text("Switch branch");
        let (idle, off) = (self.idle(), self.switch_off());
        let mut picked = None;
        egui::Popup::menu(&button).width(240.0).show(|ui| {
            if let Some(why) = off {
                ui.weak(why);
            }
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.add_enabled_ui(idle && off.is_none(), |ui| {
                        for name in self.branches.names() {
                            let branch = ui.selectable_label(name == current, name);
                            if branch.clicked() && name != current {
                                picked = Some(switch_to(name));
                            }
                        }
                    });
                });
            ui.separator();
            let new = egui::Button::new((Icon::Plus.atom(), "New branch…"));
            if ui.add_enabled(idle, new).clicked() {
                self.new_branch = Some(NewBranch::default());
            }
        });
        if let Some(change) = picked {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The branch being merged, or its revision where the branch isn't known.
    pub(super) fn merged_branch(&self) -> String {
        if self.syncing() {
            return format!("{} on the remote", self.current_branch());
        }
        let incoming = self.merging().unwrap_or_default();
        self.revision(incoming)
            .and_then(|row| self.branches.name_of(&row.branch))
            .or_else(|| {
                let tip = |row: &&crate::branches::BranchRow| {
                    [&row.local, &row.remote]
                        .into_iter()
                        .flatten()
                        .any(|latest| latest == incoming)
                };
                Some(self.branches.rows.iter().find(tip)?.name.clone())
            })
            .unwrap_or_else(|| crate::history::short(incoming).to_owned())
    }

    /// The merge in progress: what merges into what, how many files are settled, and the ways out
    /// of it.
    fn merge_strip(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 680.0;
        let left = self.status.files(Section::Unmerged).len();
        let settled = self.status.settled.len();
        let message = format!(
            "Merge {} into {}",
            self.merged_branch(),
            self.current_branch()
        );
        let idle = self.idle();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_space(theme::ROW_MARGIN);
            let size = egui::vec2(0.0, 30.0);
            let label = theme::semibold("Finish merge", 13.5);
            let finish = theme::primary(ui, (Icon::Check.atom(), label), idle && left == 0, size)
                .on_hover_text("Commit the merge")
                .on_disabled_hover_text("Settle every file first");
            if finish.clicked() {
                self.run(ui.ctx(), false, Change::Commit(message.clone()));
            }
            ui.add_enabled_ui(idle, |ui| {
                let cancel = theme::action_or_icon(ui, Icon::Close, "Cancel merge", compact);
                if cancel.clicked() {
                    self.pending_confirm = Some(Change::AbortMerge);
                }
            });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(theme::ROW_MARGIN);
                Icon::Merge.show(ui, 18.0, theme::TEXT_SOFT);
                ui.add_space(4.0);
                heading(ui, message.replacen("Merge", "Merging", 1));
                let detail = match (left, settled) {
                    (0, 0) => "No conflicts".to_owned(),
                    _ => format!(
                        "{settled} of {} settled",
                        words::count(left + settled, "file")
                    ),
                };
                theme::line(ui, detail, theme::TEXT_SOFT);
            });
        });
    }
}
