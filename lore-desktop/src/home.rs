// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The home page a tab shows before it holds a repository: the repositories opened before, each
//! with its branch and state, and the remotes with their repositories to clone. Dialogs create a
//! local-only repository, add a remote and clone.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;
use lore::auth::LoreAuthLoginInteractiveArgs;
use lore::interface::LoreEvent;
use lore::repository::LoreRepositoryListArgs;

use crate::icon::Icon;
use crate::library::Library;
use crate::library::check_repository_name;
use crate::library::folder_name;
use crate::library::is_working_tree;
use crate::library::matching;
use crate::status::Progress;
use crate::status::RemoteState;
use crate::status::StatusMessage;
use crate::status::StatusModel;
use crate::theme;
use crate::worker::Change;
use crate::worker::StatusRequest;
use crate::worker::drain;
use crate::worker::repainting_channel;
use crate::worker::spawn_read;
use crate::worker::spawn_status;

/// The widest the page's column grows.
const COLUMN_WIDTH: f32 = 840.0;
/// The height of a repository's row, the space around what it holds, and the width of its state.
const CARD_HEIGHT: f32 = 70.0;
const CARD_MARGIN: egui::Vec2 = egui::vec2(26.0, 15.0);
const STATE_WIDTH: f32 = 108.0;
/// The height of the search field and the buttons beside it.
const TOOL_HEIGHT: f32 = 34.0;

/// What the home page asks its tab to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeAction {
    /// Open the working tree at this path.
    Open(String),
    /// Create a local-only repository named `name` at `path`.
    Create { path: String, name: String },
    /// Clone the repository at `url` into `path`.
    Clone {
        path: String,
        url: String,
        start_from: String,
        view: String,
    },
}

/// What a repository list call reports.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ListMessage {
    Repository(String),
    Complete(Result<(), String>),
}

impl ListMessage {
    fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::RepositoryListEntry(data) => {
                Some(Self::Repository(data.name.as_str().to_owned()))
            }
            LoreEvent::Complete(data) => Some(Self::Complete(outcome(data))),
            _ => None,
        }
    }
}

fn outcome(data: &lore::interface::LoreCompleteEventData) -> Result<(), String> {
    if data.status == 0 {
        Ok(())
    } else {
        Err(data.error.message.as_str().to_owned())
    }
}

/// The list the page shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[lore_macro::test_pub]
enum Tab {
    Remote,
    #[default]
    Local,
}

/// The dialog open over the page.
#[derive(Debug, Clone, PartialEq, Eq)]
#[lore_macro::test_pub]
enum Dialog {
    /// Create a local-only repository.
    Create,
    AddRemote,
    /// Clone the repository of this name from the listed remote.
    Clone(String),
}

/// A repository opened before: the status last read of it.
#[derive(Default)]
#[lore_macro::test_pub]
struct Card {
    status: StatusModel,
    messages: Option<mpsc::Receiver<StatusMessage>>,
    /// The path holds no working tree.
    missing: bool,
}

/// The home page's state: what the user has typed, what has been read of the repositories opened
/// before, and the selected remote's repositories.
#[derive(Default)]
#[lore_macro::test_pub]
pub struct HomeState {
    tab: Tab,
    search: String,
    /// The repositories opened before are sorted by name rather than newest first.
    by_name: bool,
    dialog: Option<Dialog>,
    /// What has been read of the repositories opened before, by path.
    cards: HashMap<String, Card>,
    /// The statuses in `cards` may be out of date.
    stale: bool,
    new_name: String,
    new_location: String,
    remote_name: String,
    remote_url: String,
    /// The index of the remote whose repositories are listed.
    remote: Option<usize>,
    repositories: Vec<String>,
    list_progress: Progress,
    list_messages: Option<mpsc::Receiver<ListMessage>>,
    login_messages: Option<mpsc::Receiver<Result<(), String>>>,
    clone_parent: String,
    clone_view: String,
    clone_start_from: String,
    /// Why the last thing the page started failed.
    pub error: Option<String>,
}

/// The user's home folder, the default parent of new and cloned repositories.
fn home_dir() -> String {
    std::env::home_dir().map_or_else(String::new, |home| home.to_string_lossy().into_owned())
}

/// The page's greeting, by the name the user has on this computer.
fn greeting() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .map_or_else(|_| "Hello".to_owned(), |name| format!("Hello, {name}"))
}

/// The folder a clone of `repository` goes into: a new folder inside `parent`, named after the
/// last segment of the repository's name.
pub fn clone_target(parent: &str, repository: &str) -> PathBuf {
    Path::new(parent).join(folder_name(repository))
}

/// The one thing to say of a repository opened before, with its icon and the icon's colour: what
/// is in the way of working in it, else how it stands against its remote, else its changed
/// files. `None` while its status has not been read.
pub fn card_state(status: &StatusModel) -> Option<(Icon, String, egui::Color32)> {
    let state = |icon, text: &str, colour| Some((icon, text.to_owned(), colour));
    if let Progress::Failed(_) = &status.progress {
        return state(Icon::Warning, "Can't be read", theme::ERROR);
    }
    let revision = status.revision.as_ref()?;
    if revision.pending_merge.is_some() {
        return state(Icon::Branch, "Merging", theme::WARNING);
    }
    if status.local_only() || revision.remote == RemoteState::InSync {
        match status.changed() {
            0 => {}
            1 => return state(Icon::Pencil, "1 change", theme::ACCENT_TEXT),
            changed => {
                let text = format!("{changed} changes");
                return state(Icon::Pencil, &text, theme::ACCENT_TEXT);
            }
        }
    }
    if status.local_only() {
        return state(Icon::Computer, "Local only", theme::TEXT_WEAK);
    }
    match revision.remote {
        RemoteState::InSync => state(Icon::CloudCheck, "Synced", theme::ADDED),
        RemoteState::Ahead => state(Icon::Up, "Ahead", theme::ACCENT_TEXT),
        RemoteState::Behind => state(Icon::Down, "Behind", theme::ACCENT_TEXT),
        RemoteState::Diverged => state(Icon::UpDown, "Diverged", theme::WARNING),
        RemoteState::NoBranch => state(Icon::Cloud, "Not pushed", theme::TEXT_WEAK),
        RemoteState::Unauthorized => state(Icon::Lock, "Signed out", theme::WARNING),
        RemoteState::Unavailable => state(Icon::Cloud, "Offline", theme::TEXT_WEAK),
    }
}

fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
}

/// A labelled field over the dialog's width.
fn text_field(ui: &mut egui::Ui, label: &str, hint: &str, value: &mut String) {
    let label = ui.label(label);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
    ui.add_space(6.0);
}

/// A labelled path field with a button that fills it from a picker.
fn path_field(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    value: &mut String,
    pick: fn() -> Option<String>,
) {
    let label = ui.label(label);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Browse…").clicked()
                && let Some(path) = pick()
            {
                *value = path;
            }
            ui.add(
                egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
        });
    });
    ui.add_space(6.0);
}

/// A dialog's buttons: the one that does what the dialog is for, and Cancel. Returns whether each
/// was pressed.
fn dialog_buttons(ui: &mut egui::Ui, label: &str, ready: bool) -> (bool, bool) {
    ui.add_space(6.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        let size = egui::vec2(0.0, 30.0);
        let done = theme::primary(ui, label.to_owned(), ready, size).clicked();
        let cancel = egui::Button::new("Cancel").min_size(size);
        (done, ui.add(cancel).clicked())
    })
    .inner
}

/// A repository's row in a list: an icon, its name over its branch if it has one and a line of
/// detail, and what `trailing` draws from the right. The whole row is a button.
fn card_row(
    ui: &mut egui::Ui,
    icon: Icon,
    name: &str,
    branch: Option<&str>,
    detail: &str,
    trailing: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{name}, {detail}"))
    });
    if response.has_focus() || (enabled && ui.rect_contains_pointer(rect)) {
        ui.painter().rect_filled(rect.shrink(1.0), 7, theme::HOVER);
    }
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(name)
            .max_rect(rect.shrink2(CARD_MARGIN))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    // A selectable label would take the row's clicks.
    row.style_mut().interaction.selectable_labels = false;
    trailing(&mut row);
    row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        icon.show(ui, 17.0, theme::TEXT_WEAK);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
            ui.spacing_mut().interact_size.y = 0.0;
            ui.add(egui::Label::new(theme::semibold(name, 13.5)).truncate());
            ui.horizontal(|ui| {
                let detail = if let Some(branch) = branch {
                    Icon::Branch.show(ui, 11.0, theme::TEXT_WEAK);
                    format!("{branch} · {detail}")
                } else {
                    detail.to_owned()
                };
                let detail = egui::RichText::new(detail).monospace().size(11.0).weak();
                ui.add(egui::Label::new(detail).truncate());
            });
        });
    });
    response
}

/// A bordered list of the rows `row` draws for each of `indexes`, with a line between them.
fn card_list(ui: &mut egui::Ui, indexes: &[usize], mut row: impl FnMut(&mut egui::Ui, usize)) {
    egui::Frame::new()
        .fill(theme::FIELD)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(8)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (position, &index) in indexes.iter().enumerate() {
                if position > 0 {
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        ui.cursor().top(),
                        egui::Stroke::new(1.0, theme::BORDER),
                    );
                }
                ui.push_id(index, |ui| row(ui, index));
            }
        });
}

/// The text shown where a list would be empty.
fn empty_list(ui: &mut egui::Ui, text: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| ui.weak(text));
    ui.add_space(24.0);
}

impl HomeState {
    /// Has the repositories' statuses read again when the page is next drawn.
    pub fn reread(&mut self) {
        self.stale = true;
    }

    /// Starts reading the status of each repository opened before that has not been read, or of
    /// all of them when they are stale.
    // ponytail: one thread per repository, up to `RECENT_LIMIT` at once; queue them if the limit
    // grows.
    fn read_cards(&mut self, ctx: &egui::Context, library: &Library) {
        let stale = std::mem::take(&mut self.stale);
        for path in &library.recent {
            if !stale && self.cards.contains_key(path) {
                continue;
            }
            let card = self.cards.entry(path.clone()).or_default();
            card.missing = !is_working_tree(Path::new(path));
            if card.missing || card.status.is_running() {
                continue;
            }
            let (sink, receiver) = repainting_channel(ctx);
            let request = StatusRequest {
                instance_path: path.clone(),
                scan: false,
                change: Change::None,
            };
            card.status.start();
            match spawn_status(request, sink) {
                Ok(_) => card.messages = Some(receiver),
                Err(err) => card
                    .status
                    .apply(StatusMessage::Complete(Err(err.to_string()))),
            }
        }
    }

    /// Reads the repositories on the remote at `index`.
    fn list(&mut self, ctx: &egui::Context, library: &Library, index: usize) {
        let Some(remote) = library.remotes.get(index) else {
            return;
        };
        let (sink, receiver) = repainting_channel(ctx);
        self.remote = Some(index);
        self.repositories.clear();
        self.list_progress = Progress::Running;
        let args = LoreRepositoryListArgs {
            url: remote.url.as_str().into(),
        };
        match spawn_read(
            "",
            args.into(),
            ListMessage::from_event,
            |error| ListMessage::Complete(Err(error)),
            sink,
        ) {
            Ok(_) => self.list_messages = Some(receiver),
            Err(err) => self.list_progress = Progress::Failed(err.to_string()),
        }
    }

    /// Signs in to the listed remote in the browser; the list is read again once it succeeds.
    fn sign_in(&mut self, ctx: &egui::Context, library: &Library) {
        let Some(remote) = self.remote.and_then(|index| library.remotes.get(index)) else {
            return;
        };
        let (sink, receiver) = repainting_channel(ctx);
        let args = LoreAuthLoginInteractiveArgs {
            remote_url: remote.url.as_str().into(),
            no_browser: 0,
            reuse_session: 0,
        };
        self.list_progress = Progress::Running;
        match spawn_read(
            "",
            args.into(),
            |event| match event {
                LoreEvent::Complete(data) => Some(outcome(data)),
                _ => None,
            },
            Err,
            sink,
        ) {
            Ok(_) => self.login_messages = Some(receiver),
            Err(err) => self.list_progress = Progress::Failed(err.to_string()),
        }
    }

    /// Folds in what the page's calls have sent since the last frame.
    pub fn drain(&mut self, ctx: &egui::Context, library: &Library) {
        for card in self.cards.values_mut() {
            let status = &mut card.status;
            if drain(&mut card.messages, |message| status.apply(message)) && status.is_running() {
                status.apply(StatusMessage::Complete(Err(
                    "the call ended without reporting".to_owned(),
                )));
            }
        }
        let finished = drain(&mut self.list_messages, |message| match message {
            ListMessage::Repository(name) => self.repositories.push(name),
            ListMessage::Complete(Ok(())) => {
                self.repositories.sort();
                self.list_progress = Progress::Done;
            }
            ListMessage::Complete(Err(error)) => self.list_progress = Progress::Failed(error),
        });
        if finished && self.list_progress == Progress::Running {
            self.list_progress = Progress::Failed("the call ended without reporting".to_owned());
        }
        let mut signed_in = None;
        drain(&mut self.login_messages, |result| signed_in = Some(result));
        match (signed_in, self.remote) {
            (Some(Ok(())), Some(index)) => self.list(ctx, library, index),
            (Some(Err(error)), _) => self.list_progress = Progress::Failed(error),
            _ => {}
        }
    }

    /// Draws the page, and returns what the user asked the tab to do.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        library: &mut Library,
        busy: Option<&str>,
    ) -> Option<HomeAction> {
        self.read_cards(ui.ctx(), library);
        let mut action = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let area = ui.available_rect_before_wrap();
                let width = (area.width() - 48.0).min(COLUMN_WIDTH);
                let column = egui::Rect::from_min_size(
                    egui::pos2(area.center().x - width / 2.0, area.top()),
                    egui::vec2(width, area.height()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    action = self.page(ui, library, busy);
                });
            });
        if busy.is_none() {
            action = action.or_else(|| self.dialog(ui.ctx(), library));
        }
        if action.is_some() {
            self.error = None;
        }
        action
    }

    fn page(
        &mut self,
        ui: &mut egui::Ui,
        library: &mut Library,
        busy: Option<&str>,
    ) -> Option<HomeAction> {
        ui.add_space(30.0);
        ui.label(theme::semibold(greeting(), 20.0));
        ui.add_space(14.0);
        if let Some(busy) = busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(busy);
            });
        }
        if let (Some(error), None) = (&self.error, &self.dialog) {
            ui.colored_label(theme::ERROR, error);
        }
        ui.add_enabled_ui(busy.is_none(), |ui| {
            let action = self.tools(ui);
            ui.add_space(8.0);
            self.tabs(ui, library);
            ui.add_space(10.0);
            action.or_else(|| match self.tab {
                Tab::Local => self.local(ui, library),
                Tab::Remote => {
                    self.remotes(ui, library);
                    None
                }
            })
        })
        .inner
    }

    /// The search field, the order of the list, and the ways to add a repository.
    fn tools(&mut self, ui: &mut egui::Ui) -> Option<HomeAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = TOOL_HEIGHT;
            ui.spacing_mut().button_padding.x = 14.0;
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search repositories…")
                    .align(egui::Align2::LEFT_CENTER)
                    .margin(egui::Margin {
                        left: 36,
                        right: 10,
                        top: 4,
                        bottom: 4,
                    })
                    .min_size(egui::vec2(0.0, TOOL_HEIGHT))
                    .desired_width(210.0),
            );
            let place = search.rect.left_center() + egui::vec2(21.0, 0.0);
            let place = egui::Rect::from_center_size(place, egui::Vec2::splat(14.0));
            Icon::Search.paint(ui.painter(), place, theme::TEXT_WEAK);
            if self.tab == Tab::Local {
                let sort =
                    egui::Button::new(Icon::Sort.atom()).min_size(egui::Vec2::splat(TOOL_HEIGHT));
                let sort = ui
                    .scope(|ui| {
                        ui.spacing_mut().button_padding.x = 0.0;
                        ui.add(sort)
                    })
                    .inner
                    .on_hover_text("Sort");
                egui::Popup::menu(&sort).show(|ui| {
                    ui.radio_value(&mut self.by_name, false, "Last opened");
                    ui.radio_value(&mut self.by_name, true, "Name");
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = egui::vec2(0.0, TOOL_HEIGHT);
                if theme::primary(ui, (Icon::Plus.atom(), "New repository"), true, size)
                    .on_hover_text("Create a repository on this computer, which needs no server")
                    .clicked()
                {
                    self.open_dialog(Dialog::Create);
                }
                let add = egui::Button::new((Icon::Link.atom(), "Add existing")).min_size(size);
                if ui
                    .add(add)
                    .on_hover_text(
                        "Pick the root folder of a working tree: the one that holds its .lore \
                         folder",
                    )
                    .clicked()
                {
                    action = self.add_existing();
                }
            });
        });
        action
    }

    fn open_dialog(&mut self, dialog: Dialog) {
        self.error = None;
        if self.new_location.is_empty() {
            self.new_location = home_dir();
        }
        if self.clone_parent.is_empty() {
            self.clone_parent = home_dir();
        }
        self.dialog = Some(dialog);
    }

    fn add_existing(&mut self) -> Option<HomeAction> {
        let folder = pick_folder()?;
        if is_working_tree(Path::new(&folder)) {
            return Some(HomeAction::Open(folder));
        }
        self.error = Some(format!(
            "\"{folder}\" is not the root of a Lore working tree."
        ));
        None
    }

    fn tabs(&mut self, ui: &mut egui::Ui, library: &Library) {
        theme::nav_bar(ui, |ui| {
            let remote = self.tab == Tab::Remote;
            let listed = (self.list_progress == Progress::Done).then_some(self.repositories.len());
            if theme::nav_tab(ui, None, "Remote repositories", listed, remote).clicked() {
                self.tab = Tab::Remote;
                // The first remote is listed unless the user has chosen another.
                if self.remote.is_none() {
                    self.list(ui.ctx(), library, 0);
                }
            }
            let recent = Some(library.recent.len());
            if theme::nav_tab(ui, None, "Local repositories", recent, !remote).clicked() {
                self.tab = Tab::Local;
            }
        });
    }

    /// The repositories opened before.
    fn local(&mut self, ui: &mut egui::Ui, library: &mut Library) -> Option<HomeAction> {
        let indexes = matching(&library.recent, &self.search, self.by_name);
        if library.recent.is_empty() {
            empty_list(ui, "Repositories you open, create or clone appear here.");
            return None;
        }
        if indexes.is_empty() {
            empty_list(ui, "No repository matches the search.");
            return None;
        }
        let mut action = None;
        let mut forget = None;
        card_list(ui, &indexes, |ui, index| {
            let path = &library.recent[index];
            let Some(card) = self.cards.get(path) else {
                return;
            };
            let branch = card
                .status
                .revision
                .as_ref()
                .filter(|_| !card.missing)
                .map(|revision| revision.branch.as_str());
            let row = card_row(ui, Icon::Folder, folder_name(path), branch, path, |ui| {
                let more = theme::icon_button(ui, Icon::More, "More");
                ui.add_space(6.0);
                egui::Popup::menu(&more).show(|ui| {
                    if ui
                        .add_enabled(!card.missing, egui::Button::new("Open"))
                        .clicked()
                    {
                        action = Some(HomeAction::Open(path.clone()));
                    }
                    if ui.button("Copy path").clicked() {
                        ui.ctx().copy_text(path.clone());
                    }
                    if ui
                        .button("Remove from this list")
                        .on_hover_text("The files stay on disk")
                        .clicked()
                    {
                        forget = Some(index);
                    }
                });
                card_status(ui, card);
            });
            if row.clicked() && !card.missing {
                action = Some(HomeAction::Open(path.clone()));
            }
        });
        if let Some(index) = forget {
            library.recent.remove(index);
        }
        action
    }

    /// The remotes, and the selected one's repositories.
    fn remotes(&mut self, ui: &mut egui::Ui, library: &mut Library) {
        let Some((index, remote)) = self
            .remote
            .and_then(|index| Some((index, library.remotes.get(index)?)))
        else {
            empty_list(ui, "Add a remote to list its repositories and clone them.");
            ui.vertical_centered(|ui| {
                if ui.button((Icon::Plus.atom(), "Add remote")).clicked() {
                    self.open_dialog(Dialog::AddRemote);
                }
            });
            return;
        };
        let mut list = None;
        let mut remove = false;
        ui.horizontal(|ui| {
            theme::combo_box("remote")
                .selected_text(&remote.name)
                .show_ui(ui, |ui| {
                    for (other, remote) in library.remotes.iter().enumerate() {
                        if ui.selectable_label(other == index, &remote.name).clicked() {
                            list = Some(other);
                        }
                    }
                });
            ui.weak(&remote.url);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = theme::icon_button(ui, Icon::More, "More");
                egui::Popup::menu(&more).show(|ui| {
                    if ui.button("Add remote…").clicked() {
                        self.open_dialog(Dialog::AddRemote);
                    }
                    remove = ui
                        .button("Remove this remote")
                        .on_hover_text("The client forgets it; the server keeps its data")
                        .clicked();
                });
                if theme::icon_button(ui, Icon::Refresh, "List again").clicked() {
                    list = Some(index);
                }
            });
        });
        if remove {
            library.remotes.remove(index);
            self.remote = None;
            self.repositories.clear();
            self.list_messages = None;
            self.list_progress = Progress::Idle;
            list = Some(0);
        }
        if let Some(index) = list {
            self.list(ui.ctx(), library, index);
        }
        ui.add_space(6.0);
        match &self.list_progress {
            Progress::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading repositories…");
                });
                return;
            }
            Progress::Failed(error) => {
                ui.colored_label(theme::ERROR, error);
                if ui
                    .button("Sign in")
                    .on_hover_text("Sign in to this server in your browser, then list again")
                    .clicked()
                {
                    self.sign_in(ui.ctx(), library);
                }
                return;
            }
            Progress::Idle | Progress::Done => {}
        }
        let indexes = matching(&self.repositories, &self.search, false);
        if indexes.is_empty() {
            let empty = if self.repositories.is_empty() {
                "No repositories found on this server."
            } else {
                "No repository matches the search."
            };
            empty_list(ui, empty);
            return;
        }
        let mut clone = None;
        card_list(ui, &indexes, |ui, index| {
            let name = &self.repositories[index];
            let mut pressed = false;
            let row = card_row(ui, Icon::Cloud, folder_name(name), None, name, |ui| {
                pressed = ui.button((Icon::Down.atom(), "Clone")).clicked();
            });
            if pressed || row.clicked() {
                clone = Some(name.clone());
            }
        });
        if let Some(name) = clone {
            self.open_dialog(Dialog::Clone(name));
        }
    }

    /// Draws the open dialog, and closes it once it is done or dismissed.
    fn dialog(&mut self, ctx: &egui::Context, library: &mut Library) -> Option<HomeAction> {
        let dialog = self.dialog.clone()?;
        let mut action = None;
        let mut cancelled = false;
        let modal = theme::modal(ctx, "home_dialog").show(ctx, |ui| {
            ui.set_width(440.0);
            (action, cancelled) = match &dialog {
                Dialog::Create => self.create(ui),
                Dialog::AddRemote => (None, self.add_remote(ui, library)),
                Dialog::Clone(name) => self.clone_repository(ui, library, name),
            };
            if let Some(error) = &self.error {
                ui.colored_label(theme::ERROR, error);
            }
        });
        if action.is_some() || cancelled || modal.should_close() {
            self.dialog = None;
            self.error = None;
        }
        action
    }

    fn create(&mut self, ui: &mut egui::Ui) -> (Option<HomeAction>, bool) {
        ui.heading("New repository");
        ui.weak("A local-only repository lives on this computer and needs no server.");
        ui.add_space(8.0);
        text_field(ui, "Repository name", "my-project", &mut self.new_name);
        path_field(
            ui,
            "Location on disk",
            "",
            &mut self.new_location,
            pick_folder,
        );
        let name = self.new_name.trim();
        let checked = check_repository_name(name);
        let target = Path::new(self.new_location.trim()).join(name);
        match &checked {
            Ok(()) => {
                ui.weak(format!("Creates {}", target.display()));
            }
            Err(reason) if !name.is_empty() => {
                ui.colored_label(theme::ERROR, reason);
            }
            Err(_) => {}
        }
        let ready = checked.is_ok() && !self.new_location.trim().is_empty();
        let (done, cancelled) = dialog_buttons(ui, "Create", ready);
        if !done {
            return (None, cancelled);
        }
        if target.exists() {
            self.error = Some(format!(
                "\"{}\" already exists. Choose a different name or location.",
                target.display()
            ));
            return (None, false);
        }
        let action = HomeAction::Create {
            path: target.to_string_lossy().into_owned(),
            name: name.to_owned(),
        };
        self.new_name.clear();
        (Some(action), false)
    }

    /// Draws the dialog that adds a remote, and returns whether it is done or dismissed.
    fn add_remote(&mut self, ui: &mut egui::Ui, library: &mut Library) -> bool {
        ui.heading("Add remote");
        ui.add_space(8.0);
        text_field(ui, "Name", "Team", &mut self.remote_name);
        text_field(ui, "URL", "lores://lore.example.com", &mut self.remote_url);
        let (done, cancelled) = dialog_buttons(ui, "Add remote", true);
        if !done {
            return cancelled;
        }
        match library.add_remote(&self.remote_name, &self.remote_url) {
            Ok(()) => {
                self.remote_name.clear();
                self.remote_url.clear();
                self.list(ui.ctx(), library, library.remotes.len() - 1);
                true
            }
            Err(reason) => {
                self.error = Some(reason);
                false
            }
        }
    }

    fn clone_repository(
        &mut self,
        ui: &mut egui::Ui,
        library: &Library,
        name: &str,
    ) -> (Option<HomeAction>, bool) {
        let Some(remote) = self.remote.and_then(|index| library.remotes.get(index)) else {
            return (None, true);
        };
        ui.heading(format!("Clone {name}"));
        ui.add_space(8.0);
        path_field(
            ui,
            "Where to clone",
            "",
            &mut self.clone_parent,
            pick_folder,
        );
        let target = clone_target(self.clone_parent.trim(), name);
        ui.weak(format!("Clones into {}", target.display()));
        egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
            text_field(
                ui,
                "Start from",
                "branch or revision; the default branch if empty",
                &mut self.clone_start_from,
            );
            path_field(
                ui,
                "View file",
                "everything if empty",
                &mut self.clone_view,
                || {
                    rfd::FileDialog::new()
                        .pick_file()
                        .map(|path| path.to_string_lossy().into_owned())
                },
            );
        });
        let ready = !self.clone_parent.trim().is_empty();
        let (done, cancelled) = dialog_buttons(ui, "Clone", ready);
        if !done {
            return (None, cancelled);
        }
        if target.exists() {
            self.error = Some(format!(
                "\"{}\" already exists. Choose a different location.",
                target.display()
            ));
            return (None, false);
        }
        let action = HomeAction::Clone {
            path: target.to_string_lossy().into_owned(),
            url: format!("{}/{name}", remote.url),
            start_from: self.clone_start_from.trim().to_owned(),
            view: self.clone_view.trim().to_owned(),
        };
        (Some(action), false)
    }
}

/// A repository's state, in a column as wide for every row, with the whole of it on hover.
fn card_status(ui: &mut egui::Ui, card: &Card) {
    let (state, hover) = if card.missing {
        let state = (Icon::Warning, "Not found".to_owned(), theme::TEXT_WEAK);
        let hover = "The folder was moved or deleted, or its drive is not connected";
        (Some(state), hover.to_owned())
    } else {
        let status = &card.status;
        let hover = match (&status.progress, &status.revision) {
            (Progress::Failed(error), _) => error.clone(),
            (_, Some(_)) if status.local_only() => {
                format!("Only local data, {} changed files", status.changed())
            }
            (_, Some(revision)) => {
                let remote = revision.remote.label();
                format!("{remote}, {} changed files", status.changed())
            }
            _ => "Reading its status…".to_owned(),
        };
        (card_state(status), hover)
    };
    let size = egui::vec2(STATE_WIDTH, ui.available_height());
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(STATE_WIDTH);
        if let Some((icon, text, colour)) = state {
            icon.show(ui, 16.0, colour);
            ui.label(egui::RichText::new(text).size(12.5).weak());
        } else {
            ui.add(egui::Spinner::new().size(14.0));
        }
    })
    .response
    .on_hover_text(hover);
}
