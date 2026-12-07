// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The home page a tab shows before it holds a repository: the repositories opened before,
//! creating a local-only repository, adding one already on disk, and the remotes, with their
//! repositories to clone.

use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;
use lore::auth::LoreAuthLoginInteractiveArgs;
use lore::interface::LoreEvent;
use lore::repository::LoreRepositoryListArgs;

use crate::library::Library;
use crate::library::check_repository_name;
use crate::library::is_working_tree;
use crate::status::Progress;
use crate::worker::drain;
use crate::worker::repainting_channel;
use crate::worker::spawn_read;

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

/// The home page's state: what the user has typed, and the selected remote's repositories.
#[derive(Default)]
pub struct HomeState {
    new_name: String,
    new_location: String,
    remote_name: String,
    remote_url: String,
    remote_error: Option<String>,
    /// The index of the remote whose repositories are listed.
    remote: Option<usize>,
    repositories: Vec<String>,
    list_progress: Progress,
    list_messages: Option<mpsc::Receiver<ListMessage>>,
    login_messages: Option<mpsc::Receiver<Result<(), String>>>,
    /// The repository chosen to clone from the listed remote.
    clone_name: Option<String>,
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

/// The folder a clone of `repository` goes into: a new folder inside `parent`, named after the
/// last segment of the repository's name.
pub fn clone_target(parent: &str, repository: &str) -> PathBuf {
    let name = repository.rsplit('/').next().unwrap_or(repository);
    Path::new(parent).join(name)
}

fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.heading(text);
    ui.add_space(2.0);
}

/// A path field with a Browse button that fills it from a folder picker.
fn folder_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(value).desired_width(320.0));
        if ui.button("Browse…").clicked()
            && let Some(folder) = pick_folder()
        {
            *value = folder;
        }
    });
}

impl HomeState {
    /// Reads the repositories on the remote at `index`.
    fn list(&mut self, ctx: &egui::Context, library: &Library, index: usize) {
        let Some(remote) = library.remotes.get(index) else {
            return;
        };
        let (sink, receiver) = repainting_channel(ctx);
        self.remote = Some(index);
        self.repositories.clear();
        self.clone_name = None;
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
        if self.new_location.is_empty() {
            self.new_location = home_dir();
        }
        if self.clone_parent.is_empty() {
            self.clone_parent = home_dir();
        }
        let mut action = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(busy) = busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(busy);
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.add_enabled_ui(busy.is_none(), |ui| {
                action = Self::recent(ui, library);
                action = action.take().or_else(|| self.create(ui));
                action = action.take().or_else(|| self.add_existing(ui));
                action = action.take().or_else(|| self.remotes(ui, library));
            });
        });
        if action.is_some() {
            self.error = None;
        }
        action
    }

    fn recent(ui: &mut egui::Ui, library: &mut Library) -> Option<HomeAction> {
        heading(ui, "Repositories");
        if library.recent.is_empty() {
            ui.weak("Repositories you open appear here.");
            return None;
        }
        let mut action = None;
        let mut forget = None;
        for (index, path) in library.recent.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Remove from this list")
                    .clicked()
                {
                    forget = Some(index);
                }
                if ui.link(path).clicked() {
                    action = Some(HomeAction::Open(path.clone()));
                }
            });
        }
        if let Some(index) = forget {
            library.recent.remove(index);
        }
        action
    }

    fn create(&mut self, ui: &mut egui::Ui) -> Option<HomeAction> {
        heading(ui, "Create a local repository");
        ui.weak("A local-only repository lives on this computer and needs no server.");
        ui.horizontal(|ui| {
            ui.label("Repository name");
            ui.add(
                egui::TextEdit::singleline(&mut self.new_name)
                    .hint_text("my-project")
                    .desired_width(220.0),
            );
        });
        folder_field(ui, "Location on disk", &mut self.new_location);
        let name = self.new_name.trim();
        let checked = check_repository_name(name);
        let target = Path::new(self.new_location.trim()).join(name);
        if let (Err(reason), false) = (&checked, name.is_empty()) {
            ui.colored_label(ui.visuals().error_fg_color, reason);
        }
        if checked.is_ok() {
            ui.weak(format!("Creates {}", target.display()));
        }
        let ready = checked.is_ok() && !self.new_location.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new("Create")).clicked() {
            if target.exists() {
                self.error = Some(format!(
                    "\"{}\" already exists. Choose a different name or location.",
                    target.display()
                ));
                return None;
            }
            let action = HomeAction::Create {
                path: target.to_string_lossy().into_owned(),
                name: name.to_owned(),
            };
            self.new_name.clear();
            return Some(action);
        }
        None
    }

    fn add_existing(&mut self, ui: &mut egui::Ui) -> Option<HomeAction> {
        heading(ui, "Add an existing repository");
        ui.weak("Pick the root folder of a working tree: the one that holds its .lore folder.");
        if !ui.button("Choose folder…").clicked() {
            return None;
        }
        let folder = pick_folder()?;
        if is_working_tree(Path::new(&folder)) {
            Some(HomeAction::Open(folder))
        } else {
            self.error = Some(format!(
                "\"{folder}\" is not the root of a Lore working tree."
            ));
            None
        }
    }

    fn remotes(&mut self, ui: &mut egui::Ui, library: &mut Library) -> Option<HomeAction> {
        heading(ui, "Remotes");
        let mut list = None;
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (index, remote) in library.remotes.iter().enumerate() {
                let label = ui
                    .selectable_label(self.remote == Some(index), &remote.name)
                    .on_hover_text(&remote.url);
                if label.clicked() {
                    list = Some(index);
                }
                label.context_menu(|ui| {
                    if ui.button("Remove remote server").clicked() {
                        remove = Some(index);
                        ui.close();
                    }
                });
            }
        });
        if let Some(index) = remove {
            library.remotes.remove(index);
            self.remote = None;
            self.repositories.clear();
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.remote_name)
                    .hint_text("Remote name")
                    .desired_width(140.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.remote_url)
                    .hint_text("lores://lore.example.com")
                    .desired_width(240.0),
            );
            if ui.button("Add remote").clicked() {
                match library.add_remote(&self.remote_name, &self.remote_url) {
                    Ok(()) => {
                        self.remote_name.clear();
                        self.remote_url.clear();
                        self.remote_error = None;
                        list = Some(library.remotes.len() - 1);
                    }
                    Err(reason) => self.remote_error = Some(reason),
                }
            }
        });
        if let Some(reason) = &self.remote_error {
            ui.colored_label(ui.visuals().error_fg_color, reason);
        }
        if let Some(index) = list {
            self.list(ui.ctx(), library, index);
        }
        let remote = self
            .remote
            .and_then(|index| library.remotes.get(index))?
            .clone();
        ui.separator();
        match &self.list_progress {
            Progress::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading repositories…");
                });
            }
            Progress::Failed(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
                if ui
                    .button("Sign in")
                    .on_hover_text("Sign in to this server in your browser, then list again")
                    .clicked()
                {
                    self.sign_in(ui.ctx(), library);
                }
            }
            Progress::Done if self.repositories.is_empty() => {
                ui.weak("No repositories found on this server.");
            }
            Progress::Idle | Progress::Done => {}
        }
        for name in &self.repositories {
            if ui
                .selectable_label(self.clone_name.as_ref() == Some(name), name)
                .clicked()
            {
                self.clone_name = Some(name.clone());
            }
        }
        let name = self.clone_name.clone()?;
        heading(ui, &format!("Clone {name}"));
        folder_field(ui, "Where to clone", &mut self.clone_parent);
        let target = clone_target(self.clone_parent.trim(), &name);
        ui.weak(format!("Clones into {}", target.display()));
        egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Start from");
                ui.add(
                    egui::TextEdit::singleline(&mut self.clone_start_from)
                        .hint_text("branch or revision; the default branch if empty"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("View file");
                ui.add(
                    egui::TextEdit::singleline(&mut self.clone_view)
                        .hint_text("everything if empty"),
                );
                if ui.button("Load file…").clicked()
                    && let Some(file) = rfd::FileDialog::new().pick_file()
                {
                    self.clone_view = file.to_string_lossy().into_owned();
                }
            });
        });
        if !ui.button("Clone").clicked() {
            return None;
        }
        if target.exists() {
            self.error = Some(format!(
                "\"{}\" already exists. Choose a different location.",
                target.display()
            ));
            return None;
        }
        Some(HomeAction::Clone {
            path: target.to_string_lossy().into_owned(),
            url: format!("{}/{name}", remote.url),
            start_from: self.clone_start_from.trim().to_owned(),
            view: self.clone_view.trim().to_owned(),
        })
    }
}
