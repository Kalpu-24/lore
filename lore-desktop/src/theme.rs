// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The client's look: a dark grey theme with one muted blue, the system's interface font, thin
//! outlines, and the widgets its pages share.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use egui::Color32;
use egui::CornerRadius;
use egui::FontData;
use egui::FontDefinitions;
use egui::FontFamily;
use egui::FontId;
use egui::Stroke;
use egui::TextStyle;

use crate::icon;
use crate::icon::Icon;

/// The fill of a primary button, and of one under the pointer.
pub const ACCENT: Color32 = Color32::from_rgb(0x3d, 0x6c, 0x9b);
const ACCENT_HOVER: Color32 = Color32::from_rgb(0x48, 0x7b, 0xae);
/// The accent as text and lines, on a panel: the active tab, links and the selection.
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x7a, 0xa7, 0xdc);
/// Text, and text that matters less.
pub const TEXT: Color32 = Color32::from_rgb(0xe4, 0xe7, 0xea);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0xa2, 0xa8, 0xad);
/// The bar of open repositories, and the panels below it.
pub const BACKGROUND: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);
pub const PANEL: Color32 = Color32::from_rgb(0x1c, 0x1e, 0x1f);
/// Fields, buttons and lists, one under the pointer, and one pressed or open.
pub const FIELD: Color32 = Color32::from_rgb(0x1e, 0x20, 0x21);
pub const HOVER: Color32 = Color32::from_rgb(0x26, 0x29, 0x2a);
pub const PRESSED: Color32 = Color32::from_rgb(0x2e, 0x31, 0x33);
/// Menus, dialogs and tooltips.
const MENU: Color32 = Color32::from_rgb(0x24, 0x27, 0x28);
/// The line between regions, and the one around fields and buttons.
pub const BORDER: Color32 = Color32::from_rgb(0x2e, 0x30, 0x32);
const OUTLINE: Color32 = Color32::from_rgb(0x3d, 0x3f, 0x41);
/// What needs the user's attention, and what failed.
pub const WARNING: Color32 = Color32::from_rgb(0xd9, 0xa4, 0x4e);
pub const ERROR: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x6c);
/// What is added, and what is in sync.
pub const ADDED: Color32 = Color32::from_rgb(0x62, 0xae, 0x5c);

/// The corner radius of buttons, fields and menus.
const RADIUS: u8 = 6;
/// The height of a row of tabs.
const TAB_HEIGHT: f32 = 34.0;
/// The name of the font family for headings and names.
const SEMIBOLD: &str = "semibold";

/// Sets the theme on `ctx`, whatever theme the system prefers.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
            (TextStyle::Heading, semibold_font(16.0)),
        ]
        .into();
        let radius = CornerRadius::same(RADIUS);
        let visuals = &mut style.visuals;
        visuals.dark_mode = true;
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(TEXT_WEAK);
        visuals.hyperlink_color = ACCENT_TEXT;
        visuals.panel_fill = PANEL;
        visuals.window_fill = MENU;
        visuals.window_stroke = Stroke::new(1.0, OUTLINE);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = radius;
        visuals.extreme_bg_color = FIELD;
        visuals.text_edit_bg_color = Some(FIELD);
        visuals.faint_bg_color = FIELD;
        visuals.code_bg_color = HOVER;
        visuals.warn_fg_color = WARNING;
        visuals.error_fg_color = ERROR;
        visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x3d, 0x6c, 0x9b, 0x80);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT_TEXT);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = PANEL;
        widgets.noninteractive.weak_bg_fill = PANEL;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.corner_radius = radius;
        for (state, fill) in [
            (&mut widgets.inactive, FIELD),
            (&mut widgets.hovered, HOVER),
            (&mut widgets.active, PRESSED),
            (&mut widgets.open, HOVER),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, OUTLINE);
            state.fg_stroke = Stroke::new(1.0, TEXT);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }

        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.menu_margin = egui::Margin::same(6);
        spacing.window_margin = egui::Margin::same(20);
        spacing.interact_size.y = 26.0;
    });
}

/// The system's interface font, its semibold and its monospace font, before egui's own, which
/// draw what those lack.
// ponytail: Windows alone; macOS and Linux keep egui's fonts until a font is bundled.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let semibold = FontFamily::Name(SEMIBOLD.into());
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(semibold.clone(), proportional);
    let folder = std::env::var_os("WINDIR").map(|windows| PathBuf::from(windows).join("Fonts"));
    for (family, files) in [
        (FontFamily::Proportional, ["segoeui.ttf", "segoeui.ttf"]),
        (semibold, ["seguisb.ttf", "segoeuib.ttf"]),
        (FontFamily::Monospace, ["CascadiaMono.ttf", "consola.ttf"]),
    ] {
        let found = folder.as_ref().and_then(|folder| {
            files
                .into_iter()
                .find_map(|file| Some((file, std::fs::read(folder.join(file)).ok()?)))
        });
        if let Some((file, data)) = found {
            // These sit low in their lines: lifted, they line up with an icon beside them.
            let data = FontData::from_owned(data).tweak(egui::FontTweak {
                y_offset_factor: -0.07,
                ..Default::default()
            });
            fonts.font_data.insert(file.to_owned(), Arc::new(data));
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, file.to_owned());
        }
    }
    fonts
}

fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Text in the semibold font, for headings and names. The font is registered by [`apply`].
pub fn semibold(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text).font(semibold_font(size))
}

/// A button in the accent colour, for the one action a region leads to; a plain one while it is
/// off, since egui fades a disabled button's text but not its fill.
pub fn primary(
    ui: &mut egui::Ui,
    contents: impl egui::IntoAtoms<'static>,
    enabled: bool,
    size: egui::Vec2,
) -> egui::Response {
    ui.scope(|ui| {
        let enabled = enabled && ui.is_enabled();
        if enabled {
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            let widgets = &mut ui.visuals_mut().widgets;
            for (state, fill) in [
                (&mut widgets.inactive, ACCENT),
                (&mut widgets.hovered, ACCENT_HOVER),
                (&mut widgets.active, ACCENT),
            ] {
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
            }
        }
        ui.add_enabled(enabled, egui::Button::new(contents).min_size(size))
    })
    .inner
}

/// A button that is only `icon`, framed while the pointer is over it. `label` names it on hover
/// and to assistive technology.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let size = egui::Vec2::splat(ui.spacing().interact_size.y);
    let enabled = ui.is_enabled();
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding.x = 4.0;
            let button = egui::Button::new(icon.atom())
                .frame_when_inactive(false)
                .min_size(size);
            ui.add(button)
        })
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response.on_hover_text(label)
}

/// An [`icon_button`] for one of a few choices, filled while it is the `chosen` one.
pub fn icon_toggle(ui: &mut egui::Ui, icon: Icon, label: &str, chosen: bool) -> egui::Response {
    let size = egui::vec2(32.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, chosen, label)
    });
    let lit = response.hovered() || response.has_focus();
    let (fill, outline, colour) = match (chosen, lit) {
        (true, _) => (ACCENT.gamma_multiply(0.3), ACCENT, ACCENT_TEXT),
        (false, true) => (HOVER, OUTLINE, TEXT),
        (false, false) => (FIELD, OUTLINE, TEXT_WEAK),
    };
    let stroke = Stroke::new(1.0, outline);
    let painter = ui.painter();
    painter.rect(rect, RADIUS, fill, stroke, egui::StrokeKind::Inside);
    let place = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(icon::SIZE));
    icon.paint(painter, place, colour);
    response.on_hover_text(label)
}

/// A one-line field of this size to search with, with its icon at its start.
pub fn search_field(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    size: egui::Vec2,
) -> egui::Response {
    let response = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin {
                left: 36,
                right: 10,
                top: 4,
                bottom: 4,
            })
            .min_size(egui::vec2(0.0, size.y))
            .desired_width(size.x),
    );
    let place = response.rect.left_center() + egui::vec2(21.0, 0.0);
    let place = egui::Rect::from_center_size(place, egui::Vec2::splat(14.0));
    Icon::Search.paint(ui.painter(), place, TEXT_WEAK);
    response
}

/// The width of a [`rail_item`].
pub const RAIL_WIDTH: f32 = 64.0;

/// A page in the column of pages beside a repository: its icon over its label, filled while it is
/// the `active` one, with how many items wait on it.
pub fn rail_item(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    waiting: usize,
    active: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(RAIL_WIDTH, 50.0), egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, enabled, active, label));
    let lit = response.hovered() || response.has_focus();
    let colour = match (active, lit) {
        (true, _) => ACCENT_TEXT,
        (false, true) => TEXT,
        (false, false) => TEXT_WEAK,
    };
    let painter = ui.painter();
    if active || lit {
        painter.rect_filled(rect, RADIUS, HOVER);
    }
    let centre = egui::pos2(rect.center().x, rect.top() + 17.0);
    let square = egui::Rect::from_center_size(centre, egui::Vec2::splat(17.0));
    icon.paint(painter, square, colour);
    let font = semibold_font(11.0);
    let place = egui::pos2(rect.center().x, rect.bottom() - 13.0);
    painter.text(place, egui::Align2::CENTER_CENTER, label, font, colour);
    if waiting > 0 {
        let text = painter.layout_no_wrap(waiting.to_string(), semibold_font(9.5), Color32::WHITE);
        let size = egui::vec2((text.size().x + 7.0).max(14.0), 14.0);
        let place = egui::Rect::from_center_size(square.right_top() + egui::vec2(3.0, 1.0), size);
        painter.rect_filled(place, size.y / 2.0, ACCENT);
        painter.galley(place.center() - text.size() / 2.0, text, Color32::WHITE);
    }
    response
}

/// A dialog over the page, with room around its contents.
pub fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(20))
}

/// A list to choose from, with a chevron, as wide as what is chosen.
pub fn combo_box(id: &str) -> egui::ComboBox<'_> {
    egui::ComboBox::from_id_salt(id)
        .width(0.0)
        .icon(|ui, rect, _, _| {
            let place = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(12.0));
            Icon::ChevronDown.paint(ui.painter(), place, TEXT_WEAK);
        })
}

/// A row of tabs above a page, with a line under it.
pub fn nav_bar<R>(ui: &mut egui::Ui, tabs: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let line = ui.painter().add(egui::Shape::Noop);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        tabs(ui)
    });
    let y = row.response.rect.bottom() - 0.5;
    ui.painter().set(
        line,
        egui::Shape::hline(ui.max_rect().x_range(), y, Stroke::new(1.0, BORDER)),
    );
    row.inner
}

/// A tab of a [`nav_bar`]: its label, and how many items it holds. The active one is in the
/// accent colour and underlined.
pub fn nav_tab(
    ui: &mut egui::Ui,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> egui::Response {
    const GAP: f32 = 7.0;
    let body = TextStyle::Body.resolve(ui.style());
    let painter = ui.painter().clone();
    let label_galley = painter.layout_no_wrap(label.to_owned(), body, Color32::PLACEHOLDER);
    let count = count.map(|count| {
        let font = TextStyle::Small.resolve(ui.style());
        painter.layout_no_wrap(count.to_string(), font, Color32::PLACEHOLDER)
    });
    let width =
        label_galley.size().x + count.as_ref().map_or(0.0, |count| pill_size(count).x + GAP);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, TAB_HEIGHT), egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, enabled, active, label));
    let colour = if active {
        ACCENT_TEXT
    } else if response.hovered() || response.has_focus() {
        TEXT
    } else {
        TEXT_WEAK
    };
    let mut x = rect.left();
    let middle = rect.center().y;
    let place = egui::pos2(x, middle - label_galley.size().y / 2.0);
    x += label_galley.size().x + GAP;
    painter.galley(place, label_galley, colour);
    if let Some(count) = count {
        let size = pill_size(&count);
        let place = egui::Rect::from_min_size(egui::pos2(x, middle - size.y / 2.0), size);
        pill(&painter, place, count, OUTLINE, colour);
    }
    if active {
        painter.hline(
            rect.x_range(),
            rect.bottom() - 1.0,
            Stroke::new(2.0, ACCENT_TEXT),
        );
    }
    response
}

/// A short tag in a border of its colour, such as a count.
pub fn tag_label(ui: &mut egui::Ui, tag: &str, colour: Color32) {
    let font = TextStyle::Small.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(tag.to_owned(), font, colour);
    let (rect, response) = ui.allocate_exact_size(pill_size(&text), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tag));
    pill(ui.painter(), rect, text, colour.gamma_multiply(0.6), colour);
}

/// How large the pill around `text` is: round where the text is a single digit.
fn pill_size(text: &egui::Galley) -> egui::Vec2 {
    let height = text.size().y + 4.0;
    egui::vec2((text.size().x + 12.0).max(height), height)
}

/// Draws `text` in a pill that fills `rect`.
fn pill(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: Arc<egui::Galley>,
    outline: Color32,
    colour: Color32,
) {
    painter.rect_stroke(
        rect,
        rect.height() / 2.0,
        Stroke::new(1.0, outline),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - text.size() / 2.0, text, colour);
}
