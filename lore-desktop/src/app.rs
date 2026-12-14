// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The application window: the repository instances open in it, one shown at a time, which its
//! menu switches between.

use eframe::egui;

use crate::instance::Instance;
use crate::instance::Wanted;
use crate::library::Library;
use crate::library::same_path;

/// The key the open instances are stored under, in eframe's per-user storage.
const OPEN_INSTANCES: &str = "open_instances";
/// The key the repositories opened before and the remotes are stored under.
const LIBRARY: &str = "library";
/// The key the repositories whose automatic sync is paused are stored under, apart from the
/// library so that what older clients stored still reads.
const PAUSED: &str = "auto_sync_paused";

/// The desktop client's window.
#[lore_macro::test_pub]
pub struct LoreDesktop {
    /// The repository instances open, kept while another is shown so their calls finish and
    /// they come back as they were; one with no path is the page of all the repositories.
    tabs: Vec<Instance>,
    /// The one shown.
    active: usize,
    /// The window had focus last frame.
    focused: bool,
    library: Library,
}

impl LoreDesktop {
    /// A window on the instances open when the client last closed, and on `opened`, the path
    /// given on the command line, which is the one shown.
    pub fn new(remembered: Vec<String>, opened: Option<String>) -> Self {
        let mut paths: Vec<String> = Vec::new();
        for path in remembered {
            if !path.trim().is_empty() && !paths.iter().any(|kept| same_path(kept, &path)) {
                paths.push(path);
            }
        }
        let mut active = 0;
        if let Some(opened) = opened {
            active = if let Some(index) = paths.iter().position(|path| same_path(path, &opened)) {
                index
            } else {
                paths.push(opened);
                paths.len() - 1
            };
        }
        let mut tabs: Vec<Instance> = paths.into_iter().map(Instance::new).collect();
        if tabs.is_empty() {
            tabs.push(Instance::new(String::new()));
        }
        Self {
            tabs,
            active,
            focused: true,
            library: Library::default(),
        }
    }

    /// Gives the window the repositories opened before and the remotes, as they were stored.
    pub fn with_library(mut self, library: Library) -> Self {
        self.library = library;
        self
    }

    /// Reads every open instance's status.
    pub fn refresh_all(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            tab.refresh(ctx);
        }
    }

    /// The paths of the open instances, as they are remembered.
    pub fn open_paths(&self) -> Vec<String> {
        self.tabs
            .iter()
            .map(|tab| tab.path().to_owned())
            .filter(|path| !path.is_empty())
            .collect()
    }

    /// Closes the instance at `index`. A call it was running finishes on its own; nothing is left to
    /// show its result.
    pub fn close(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.tabs.push(Instance::new(String::new()));
        }
        if self.active > index || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    /// Draws one frame of the window into `ui`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        // Every tab takes its messages, so a call in a tab out of view still finishes.
        let ctx = ui.ctx().clone();
        let focused = ui.input(|input| input.focused);
        let gained_focus = focused && !self.focused;
        self.focused = focused;
        let active = self.active;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if gained_focus {
                tab.focused(index == active);
            }
            tab.drain_messages(&ctx, &self.library);
            if let Some(path) = tab.take_newly_read() {
                self.library.opened(&path);
            }
        }
        let (before, rest) = self.tabs.split_at_mut(self.active);
        let Some((tab, after)) = rest.split_first_mut() else {
            return;
        };
        tab.show(ui, &mut self.library, [before, after]);
        let wanted = tab.take_wanted();
        let mut switched = wanted.is_some();
        match wanted {
            Some(Wanted::Home) => self.show_home(),
            Some(Wanted::Repository(path)) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.path() == path) {
                    self.active = index;
                }
            }
            Some(Wanted::Close) => self.close(self.active),
            None => {}
        }
        switched |= self.keep_one_per_path();
        // Another instance may stand at the same index once one is closed or dropped.
        if switched || self.active != active {
            self.tabs[self.active].focused(true);
        }
    }

    /// Shows the page of all the repositories, leaving the open ones as they are.
    fn show_home(&mut self) {
        self.active = self
            .tabs
            .iter()
            .position(|tab| tab.path().is_empty())
            .unwrap_or_else(|| {
                self.tabs.push(Instance::new(String::new()));
                self.tabs.len() - 1
            });
    }

    /// Where the instance shown has opened a repository open in another, shows that one in its
    /// place, rather than the same repository twice. Returns whether it did. One still running a
    /// create or clone is left to finish.
    #[lore_macro::test_pub]
    fn keep_one_per_path(&mut self) -> bool {
        let shown = &self.tabs[self.active];
        let path = shown.path();
        if path.is_empty() || !shown.opened() {
            return false;
        }
        let other = self.tabs.iter().enumerate().position(|(index, tab)| {
            index != self.active && !tab.path().is_empty() && same_path(tab.path(), path)
        });
        let Some(other) = other else {
            return false;
        };
        self.tabs.remove(self.active);
        self.active = if other > self.active {
            other - 1
        } else {
            other
        };
        true
    }
}

impl eframe::App for LoreDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, OPEN_INSTANCES, &self.open_paths());
        eframe::set_value(storage, LIBRARY, &self.library.to_stored());
        eframe::set_value(storage, PAUSED, &self.library.paused);
    }
}

/// The repositories opened before, the remotes and the paused repositories, as they were stored.
pub fn remembered_library(storage: Option<&dyn eframe::Storage>) -> Library {
    let Some(storage) = storage else {
        return Library::default();
    };
    let library = eframe::get_value(storage, LIBRARY);
    Library {
        paused: eframe::get_value(storage, PAUSED).unwrap_or_default(),
        ..library.map_or_else(Library::default, Library::from_stored)
    }
}

/// The instances open when the client last closed.
pub fn remembered_instances(storage: Option<&dyn eframe::Storage>) -> Vec<String> {
    storage
        .and_then(|storage| eframe::get_value(storage, OPEN_INSTANCES))
        .unwrap_or_default()
}
