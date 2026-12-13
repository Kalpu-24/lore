// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The client's look: one flat dark background divided by thin lines, ivory text, colour only
//! where it says something, the system's interface font, and the widgets the pages share.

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

use crate::icon::Icon;

/// Text, text beside it, and text that matters less.
pub const TEXT: Color32 = Color32::from_rgb(0xed, 0xea, 0xe0);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0xc9, 0xc6, 0xbd);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x97, 0x95, 0x8b);
/// What every page is drawn on.
pub const BACKGROUND: Color32 = Color32::from_rgb(0x12, 0x13, 0x14);
/// Fields and the row or button under the pointer, and one pressed or open.
pub const HOVER: Color32 = Color32::from_rgb(0x1f, 0x21, 0x23);
pub const PRESSED: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x30);
/// Menus, dialogs and tooltips.
const MENU: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x1f);
/// The line between regions, and the one around a checkbox.
pub const BORDER: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x30);
const OUTLINE: Color32 = Color32::from_rgb(0x55, 0x55, 0x50);
/// The fill of a primary button and a ticked checkbox, of one under the pointer, and what is
/// written on it.
const FILLED: Color32 = Color32::from_rgb(0xe5, 0xe2, 0xd9);
const FILLED_HOVER: Color32 = Color32::from_rgb(0xf6, 0xf4, 0xec);
const ON_FILLED: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x1c);
/// What is modified or needs the user's attention, and what is deleted or failed.
pub const WARNING: Color32 = Color32::from_rgb(0xdf, 0xa5, 0x4a);
pub const ERROR: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x6c);
/// What is added or in sync, and what is moved.
pub const ADDED: Color32 = Color32::from_rgb(0x5f, 0xb5, 0x78);
pub const MOVED: Color32 = Color32::from_rgb(0xa8, 0x7f, 0xd8);
/// The colours that tell branches apart: the current one's, the default one's, and the others'.
pub const BRANCHES: [Color32; 6] = [
    WARNING,
    Color32::from_rgb(0x57, 0xb0, 0xb4),
    MOVED,
    Color32::from_rgb(0xdb, 0x84, 0x9c),
    Color32::from_rgb(0x7f, 0xa8, 0xd9),
    Color32::from_rgb(0x9d, 0xb8, 0x6b),
];

/// The corner radius of rows, buttons, fields and menus.
const RADIUS: u8 = 5;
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
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
            (TextStyle::Heading, semibold_font(16.0)),
        ]
        .into();
        let radius = CornerRadius::same(RADIUS);
        let visuals = &mut style.visuals;
        visuals.dark_mode = true;
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(TEXT_WEAK);
        visuals.hyperlink_color = TEXT;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = MENU;
        visuals.window_stroke = Stroke::new(1.0, BORDER);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = radius;
        visuals.extreme_bg_color = HOVER;
        visuals.text_edit_bg_color = Some(HOVER);
        visuals.faint_bg_color = HOVER;
        visuals.code_bg_color = HOVER;
        visuals.warn_fg_color = WARNING;
        visuals.error_fg_color = ERROR;
        visuals.selection.bg_fill = Color32::from_rgb(0x45, 0x46, 0x43);
        visuals.selection.stroke = Stroke::new(1.0, TEXT_WEAK);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = BACKGROUND;
        widgets.noninteractive.weak_bg_fill = BACKGROUND;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.corner_radius = radius;
        for (state, fill) in [
            (&mut widgets.inactive, HOVER),
            (&mut widgets.hovered, PRESSED),
            (&mut widgets.active, PRESSED),
            (&mut widgets.open, PRESSED),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, TEXT);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }

        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.icon_spacing = 7.0;
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.menu_margin = egui::Margin::same(6);
        spacing.window_margin = egui::Margin::same(20);
        spacing.interact_size.y = 28.0;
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

/// A filled button, for the one action a page leads to; a faded one while it is off.
pub fn primary(
    ui: &mut egui::Ui,
    contents: impl egui::IntoAtoms<'static>,
    enabled: bool,
    size: egui::Vec2,
) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = None;
        ui.spacing_mut().button_padding.x = 14.0;
        let widgets = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            // A button that is off is drawn as a noninteractive one.
            (&mut widgets.noninteractive, FILLED),
            (&mut widgets.inactive, FILLED),
            (&mut widgets.hovered, FILLED_HOVER),
            (&mut widgets.active, FILLED),
        ] {
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke.color = ON_FILLED;
        }
        ui.add_enabled(enabled, egui::Button::new(contents).min_size(size))
    })
    .inner
}

/// A button without a frame: `icon` beside `label`, lit while the pointer is over it.
pub fn action(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    quiet(ui, (icon.atom(), label.to_owned()))
}

/// A button without a frame, of any `contents`, lit while the pointer is over it.
pub fn quiet(ui: &mut egui::Ui, contents: impl egui::IntoAtoms<'static>) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = None;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.noninteractive.fg_stroke.color = TEXT_SOFT;
        widgets.inactive.fg_stroke.color = TEXT_SOFT;
        ui.spacing_mut().button_padding.x = 8.0;
        ui.add(egui::Button::new(contents).frame_when_inactive(false))
    })
    .inner
}

/// An [`action`] that is only its icon while `compact`, with its label on hover.
pub fn action_or_icon(ui: &mut egui::Ui, icon: Icon, label: &str, compact: bool) -> egui::Response {
    if compact {
        icon_button(ui, icon, label)
    } else {
        action(ui, icon, label)
    }
}

/// A button that is only `icon`, framed while the pointer is over it. `label` names it on hover
/// and to assistive technology.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let size = egui::Vec2::splat(ui.spacing().interact_size.y);
    let enabled = ui.is_enabled();
    let response = ui
        .scope(|ui| {
            ui.visuals_mut().override_text_color = None;
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.noninteractive.fg_stroke.color = TEXT_SOFT;
            widgets.inactive.fg_stroke.color = TEXT_SOFT;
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

/// How wide a [`checkbox`] is.
pub const CHECKBOX: f32 = 16.0;

/// A checkbox without a label: ticked, clear, or `None` for partly ticked.
pub fn checkbox(ui: &mut egui::Ui, ticked: Option<bool>, label: &str) -> egui::Response {
    const SIDE: f32 = CHECKBOX;
    let size = egui::vec2(SIDE, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            enabled,
            ticked.unwrap_or_default(),
            label,
        )
    });
    let painter = ui.painter();
    let square = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(SIDE));
    let lit = enabled && (response.hovered() || response.has_focus());
    if ticked == Some(false) {
        let colour = match (enabled, lit) {
            (false, _) => BORDER,
            (true, true) => TEXT_SOFT,
            (true, false) => OUTLINE,
        };
        let stroke = Stroke::new(1.0, colour);
        painter.rect_stroke(square, 2, stroke, egui::StrokeKind::Inside);
        return response;
    }
    painter.rect_filled(square, 2, if lit { FILLED_HOVER } else { FILLED });
    if ticked.is_some() {
        Icon::Check.paint(painter, square.shrink(1.0), ON_FILLED);
    } else {
        let line = Stroke::new(2.0, ON_FILLED);
        painter.hline(square.shrink(3.5).x_range(), square.center().y, line);
    }
    response
}

/// A row of a list, as wide as the list and `height` high, filled while it is `selected` or the
/// pointer is over it, over a line that parts it from the next. `contents` draws in it from the
/// left and is told whether the pointer is. The whole row is a button named `label`; what
/// `contents` adds to it takes clicks of its own.
pub fn row<R>(
    ui: &mut egui::Ui,
    height: f32,
    selected: bool,
    label: &str,
    contents: impl FnOnce(&mut egui::Ui, bool) -> R,
) -> (egui::Response, R) {
    row_from(ui, height, selected, label, Some(0.0), contents)
}

/// A [`row`] whose line starts `from` in from its left, past what lines up with the rows beside
/// it, such as a graph. A row that stands alone rather than in a list, with `None`, has none.
pub fn row_from<R>(
    ui: &mut egui::Ui,
    height: f32,
    selected: bool,
    label: &str,
    from: Option<f32>,
    contents: impl FnOnce(&mut egui::Ui, bool) -> R,
) -> (egui::Response, R) {
    let size = egui::vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    let over = enabled && response.contains_pointer();
    if selected || over || response.has_focus() {
        ui.painter().rect_filled(rect, RADIUS, HOVER);
    }
    if let Some(from) = from.filter(|from| *from < rect.width()) {
        // Halfway to the next row.
        let y = rect.bottom() + ui.spacing().item_spacing.y / 2.0;
        rule(ui, (rect.left() + from)..=rect.right(), y);
    }
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(response.id)
            .max_rect(rect.shrink2(egui::vec2(ROW_MARGIN, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    // A selectable label would take the row's clicks.
    row.style_mut().interaction.selectable_labels = false;
    let inner = contents(&mut row, over);
    (response, inner)
}

/// Draws a thin line across `x` at `y`, between the parts of a list.
pub fn rule(ui: &egui::Ui, x: impl Into<egui::Rangef>, y: f32) {
    ui.painter().hline(x, y, egui::Stroke::new(1.0, BORDER));
}

/// The space between the edge of a [`row`] and what it holds.
pub const ROW_MARGIN: f32 = 8.0;

/// A part of a row `width` wide, whose contents run from its left and are cut at its end.
pub fn cell(ui: &mut egui::Ui, width: f32, contents: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(width, ui.available_height());
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    cell.shrink_clip_rect(rect);
    contents(&mut cell);
}

/// Draws `contents` from the right end of a row, for what is left of it to be filled from the
/// left by `rest`.
pub fn from_right(
    ui: &mut egui::Ui,
    contents: impl FnOnce(&mut egui::Ui),
    rest: impl FnOnce(&mut egui::Ui),
) {
    let spacing = ui.spacing().item_spacing;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        contents(ui);
        // What `contents` sets for itself does not move the rest.
        ui.spacing_mut().item_spacing = spacing;
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), rest);
    });
}

/// A line of text cut with an ellipsis where the space ends, in this colour.
pub fn line(ui: &mut egui::Ui, text: impl Into<egui::RichText>, colour: Color32) -> egui::Response {
    let text: egui::RichText = text.into();
    ui.add(egui::Label::new(text.color(colour)).truncate())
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
                left: 32,
                right: 10,
                top: 4,
                bottom: 4,
            })
            .min_size(egui::vec2(0.0, size.y))
            .desired_width(size.x),
    );
    let place = response.rect.left_center() + egui::vec2(18.0, 0.0);
    let place = egui::Rect::from_center_size(place, egui::Vec2::splat(14.0));
    Icon::Search.paint(ui.painter(), place, TEXT_WEAK);
    response
}

/// The width of the column of pages beside a repository.
pub const NAV_WIDTH: f32 = 200.0;

/// An item in the column beside a repository: its icon and label, filled while it is the `active`
/// page, with how many items wait on it. `tint` colours the icon of one that needs attention.
pub fn nav_item(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tint: Option<Color32>,
    waiting: usize,
    active: bool,
) -> egui::Response {
    let (response, ()) = row_from(ui, 36.0, active, label, None, |ui, over| {
        let colour = if active || over { TEXT } else { TEXT_SOFT };
        ui.add_space(3.0);
        icon.show(ui, 18.0, tint.unwrap_or(colour));
        ui.add_space(3.0);
        from_right(
            ui,
            |ui| {
                if waiting > 0 {
                    line(ui, waiting.to_string(), TEXT_SOFT);
                }
            },
            |ui| {
                line(ui, label, colour);
            },
        );
    });
    response
}

/// A dialog over the page, with room around its contents.
pub fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(20))
}

/// A dialog's buttons from its right: the one that does what the dialog is for, and Cancel.
/// Returns whether each was pressed.
pub fn dialog_buttons(ui: &mut egui::Ui, label: &str, ready: bool) -> (bool, bool) {
    ui.add_space(6.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        let size = egui::vec2(0.0, 30.0);
        let done = primary(ui, label.to_owned(), ready, size).clicked();
        let cancel = egui::Button::new("Cancel").min_size(size);
        (done, ui.add(cancel).clicked())
    })
    .inner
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

/// A tab of a [`nav_bar`]: its label, and how many items it holds. The active one is underlined.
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
        painter.layout_no_wrap(count.to_string(), font, TEXT_WEAK)
    });
    let width = label_galley.size().x + count.as_ref().map_or(0.0, |count| count.size().x + GAP);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, TAB_HEIGHT), egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, enabled, active, label));
    let colour = if active || response.hovered() || response.has_focus() {
        TEXT
    } else {
        TEXT_WEAK
    };
    let middle = rect.center().y;
    let place = egui::pos2(rect.left(), middle - label_galley.size().y / 2.0);
    let end = rect.left() + label_galley.size().x + GAP;
    painter.galley(place, label_galley, colour);
    if let Some(count) = count {
        painter.galley(
            egui::pos2(end, middle - count.size().y / 2.0),
            count,
            colour,
        );
    }
    if active {
        painter.hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(2.0, TEXT));
    }
    response
}
