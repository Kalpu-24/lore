// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The client's look, after Epic's desktop client: a dark theme with a blue accent, subtle
//! borders, and spacing on a grid of four pixels.

use eframe::egui;
use egui::Color32;
use egui::CornerRadius;
use egui::Stroke;

/// The accent, for the active tab, primary buttons and the selection.
pub const ACCENT: Color32 = Color32::from_rgb(0x00, 0x70, 0xe0);
/// Text, and text that matters less.
pub const TEXT: Color32 = Color32::from_rgb(0xe7, 0xe7, 0xe7);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x9a, 0x9a, 0x9a);
/// The window behind everything, and the panels on it.
pub const BACKGROUND: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);
/// Fields, lists and the code view: darker than the panel they sit on.
pub const FIELD: Color32 = Color32::from_rgb(0x10, 0x10, 0x10);
/// Menus, dialogs and tooltips.
pub const MENU: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);
pub const MENU_BORDER: Color32 = Color32::from_rgb(0x4c, 0x4c, 0x4c);
/// The line between regions.
pub const BORDER: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
/// A button at rest, under the pointer, and pressed.
const BUTTON: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
const BUTTON_HOVER: Color32 = Color32::from_rgb(0x36, 0x36, 0x36);
const BUTTON_PRESSED: Color32 = Color32::from_rgb(0x42, 0x42, 0x42);

/// The corner radius of buttons, fields and menus.
const RADIUS: u8 = 4;

/// Sets the theme on `ctx`, whatever theme the system prefers.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let radius = CornerRadius::same(RADIUS);
        let visuals = &mut style.visuals;
        visuals.dark_mode = true;
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(TEXT_WEAK);
        visuals.hyperlink_color = ACCENT;
        visuals.panel_fill = PANEL;
        visuals.window_fill = MENU;
        visuals.window_stroke = Stroke::new(1.0, MENU_BORDER);
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = radius;
        visuals.extreme_bg_color = FIELD;
        visuals.text_edit_bg_color = Some(FIELD);
        visuals.faint_bg_color = Color32::from_rgb(0x1f, 0x1f, 0x1f);
        visuals.code_bg_color = Color32::from_rgb(0x26, 0x26, 0x26);
        visuals.warn_fg_color = Color32::from_rgb(0xf0, 0xa0, 0x30);
        visuals.error_fg_color = Color32::from_rgb(0xf0, 0x5a, 0x5a);
        visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x00, 0x70, 0xe0, 0x70);
        visuals.selection.stroke = Stroke::new(1.0, TEXT);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = PANEL;
        widgets.noninteractive.weak_bg_fill = PANEL;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.corner_radius = radius;
        for (state, fill) in [
            (&mut widgets.inactive, BUTTON),
            (&mut widgets.hovered, BUTTON_HOVER),
            (&mut widgets.active, BUTTON_PRESSED),
            (&mut widgets.open, BUTTON_HOVER),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, TEXT);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        widgets.hovered.bg_stroke = Stroke::new(1.0, MENU_BORDER);
        widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);

        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.menu_margin = egui::Margin::same(6);
        spacing.window_margin = egui::Margin::same(16);
        spacing.interact_size.y = 24.0;
    });
}

/// A button in the accent colour, for the one action a region leads to; a plain one while it is
/// off, since egui fades a disabled button's text but not its fill.
pub fn primary(text: impl Into<egui::WidgetText>, enabled: bool) -> egui::Button<'static> {
    if enabled {
        egui::Button::new(text.into().color(Color32::WHITE)).fill(ACCENT)
    } else {
        egui::Button::new(text)
    }
}
