// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The application window: a tab per open repository instance.

use eframe::egui;

use crate::instance::Instance;
use crate::library::Library;

/// The key the open instances are stored under, in eframe's per-user storage.
const OPEN_INSTANCES: &str = "open_instances";
/// The key the repositories opened before and the remotes are stored under.
const LIBRARY: &str = "library";

/// The desktop client's window.
#[lore_macro::test_pub]
pub struct LoreDesktop {
    tabs: Vec<Instance>,
    active: usize,
    /// The window had focus last frame.
    focused: bool,
    library: Library,
}

impl LoreDesktop {
    /// A window on the instances open when the client last closed, and on `opened`, the path
    /// given on the command line, which becomes the active tab.
    pub fn new(remembered: Vec<String>, opened: Option<String>) -> Self {
        let mut paths = remembered;
        paths.retain(|path| !path.trim().is_empty());
        let mut active = 0;
        if let Some(opened) = opened {
            active = if let Some(index) = paths.iter().position(|path| *path == opened) {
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

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut close = None;
        ui.horizontal_wrapped(|ui| {
            for (index, tab) in self.tabs.iter().enumerate() {
                let title = ui
                    .selectable_label(index == self.active, tab.title())
                    .on_hover_text(tab.path());
                if title.clicked() {
                    self.active = index;
                }
                let close_button = egui::Button::new(egui::RichText::new("×").weak()).frame(false);
                if ui.add(close_button).on_hover_text("Close").clicked() {
                    close = Some(index);
                }
                ui.add_space(8.0);
            }
            if ui
                .button("+")
                .on_hover_text("Open, create or clone another repository")
                .clicked()
            {
                self.tabs.push(Instance::new(String::new()));
                self.active = self.tabs.len() - 1;
            }
        });
        if let Some(index) = close {
            self.close(index);
        }
    }

    /// Closes the tab at `index`. A call it was running finishes on its own; nothing is left to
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
        // The tabs sit on the window's darkest shade, above the repository's panels.
        let frame = egui::Frame::new()
            .fill(crate::theme::BACKGROUND)
            .inner_margin(egui::Margin::symmetric(8, 4));
        egui::Panel::top("tabs")
            .frame(frame)
            .show(ui, |ui| self.tab_bar(ui));
        if self.active != active && self.active < self.tabs.len() {
            self.tabs[self.active].focused(true);
        }
        self.tabs[self.active].show(ui, &mut self.library);
    }
}

impl eframe::App for LoreDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, OPEN_INSTANCES, &self.open_paths());
        eframe::set_value(storage, LIBRARY, &self.library.to_stored());
    }
}

/// The repositories opened before and the remotes, as they were stored.
pub fn remembered_library(storage: Option<&dyn eframe::Storage>) -> Library {
    storage
        .and_then(|storage| eframe::get_value(storage, LIBRARY))
        .map_or_else(Library::default, Library::from_stored)
}

/// The instances open when the client last closed.
pub fn remembered_instances(storage: Option<&dyn eframe::Storage>) -> Vec<String> {
    storage
        .and_then(|storage| eframe::get_value(storage, OPEN_INSTANCES))
        .unwrap_or_default()
}
