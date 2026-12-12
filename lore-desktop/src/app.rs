// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The application window: a tab per open repository instance.

use eframe::egui;

use crate::icon::Icon;
use crate::instance::Instance;
use crate::library::Library;
use crate::theme;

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
                let active = index == self.active;
                let (fill, colour) = if active {
                    (theme::PRESSED, theme::TEXT)
                } else {
                    (egui::Color32::TRANSPARENT, theme::TEXT_WEAK)
                };
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(4, 2))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.visuals_mut().override_text_color = Some(colour);
                        let icon = if tab.opened() { Icon::Box } else { Icon::Home };
                        let title = egui::Button::new((icon.atom(), tab.title())).frame(false);
                        let title = ui.add(title);
                        title.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Tab, true, active, tab.title())
                        });
                        let title = if tab.opened() {
                            title.on_hover_text(tab.path())
                        } else {
                            title
                        };
                        if title.clicked() {
                            self.active = index;
                        }
                        if theme::icon_button(ui, Icon::Close, "Close").clicked() {
                            close = Some(index);
                        }
                    });
            }
            let add =
                theme::icon_button(ui, Icon::Plus, "Open, create or clone another repository");
            if add.clicked() {
                self.add_tab();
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
        // One repository needs no tabs: its own menu opens another.
        if self.tabs.len() > 1 {
            let frame = egui::Frame::new()
                .fill(theme::BACKGROUND)
                .inner_margin(egui::Margin::symmetric(10, 6));
            egui::Panel::top("tabs")
                .frame(frame)
                .show(ui, |ui| self.tab_bar(ui));
        }
        if self.active != active && self.active < self.tabs.len() {
            self.tabs[self.active].focused(true);
        }
        let tab = &mut self.tabs[self.active];
        tab.show(ui, &mut self.library);
        if tab.take_wants_tab() {
            self.add_tab();
        }
    }

    /// Opens a tab on the home page, to pick, create or clone its repository.
    fn add_tab(&mut self) {
        self.tabs.push(Instance::new(String::new()));
        self.active = self.tabs.len() - 1;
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
