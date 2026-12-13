// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! What several of a tab's pages draw: bars over lists, filters, a file's name and state, a diff
//! and a preview.

use std::path::Path;

use eframe::egui;
use egui_extras::Column;
use egui_extras::TableBuilder;
use lore::file::DEFAULT_CONTEXT_LINES;
use lore::interface::LoreFileAction;

use super::Instance;
use crate::diff::DIFF_CAP;
use crate::diff::DiffModel;
use crate::diff::RowKind;
use crate::files::Mark;
use crate::files::PREVIEW_CAP;
use crate::files::Preview;
use crate::files::TextPreview;
use crate::files::split_path;
use crate::history::RevisionRow;
use crate::icon::Icon;
use crate::status::Progress;
use crate::theme;
use crate::words;

/// The space between a page's edge and its rows, whose contents start [`theme::ROW_MARGIN`]
/// further in.
pub const PAGE_MARGIN: i8 = 16;
/// The height of a row that names one file, of one with a commit on a line, and of one with two
/// lines of text.
pub const FILE_ROW: f32 = 40.0;
pub const COMMIT_ROW: f32 = 44.0;
pub const TALL_ROW: f32 = 56.0;
/// The height of a line of a text file or a diff.
pub const LINE_HEIGHT: f32 = 21.0;

/// The user that a remote without sign-in records for everyone.
pub const ANYONE: &str = "<unknown>";

/// The unchanged lines a diff shows around each change.
pub const CONTEXT: u32 = DEFAULT_CONTEXT_LINES;
/// As many unchanged lines as there are, for a diff to show the whole file.
pub const WHOLE_FILE: u32 = 1 << 24;

/// What showing a file in the system's file manager is called.
pub const REVEAL: &str = if cfg!(windows) {
    "Show in Explorer"
} else if cfg!(target_os = "macos") {
    "Show in Finder"
} else {
    "Show in folder"
};

/// A part of the window on its one background, with this space around what it holds.
pub fn page(margin: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::BACKGROUND)
        .inner_margin(margin)
}

/// The frame of a page or a panel that starts with a [`bar`].
pub fn listing_page() -> egui::Frame {
    page(egui::Margin {
        left: PAGE_MARGIN,
        right: PAGE_MARGIN,
        top: 18,
        bottom: 0,
    })
}

/// The bar over a list, which `contents` fills from the right: its actions, then its [`title`].
/// A line under it parts it from the list.
pub fn bar<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let size = egui::vec2(ui.available_width(), 32.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let bar = ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_size(size);
        contents(ui)
    });
    ui.add_space(10.0);
    theme::rule(ui, bar.response.rect.x_range(), ui.cursor().top());
    ui.add_space(1.0);
    bar.inner
}

/// The left of a [`bar`], in line with what the rows below it hold.
pub fn title<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add_space(theme::ROW_MARGIN);
        contents(ui)
    })
    .inner
}

/// The name of a page or of a part of one.
pub fn heading(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    theme::line(ui, theme::semibold(text, 14.5), theme::TEXT)
}

/// Part of a panel, in line with what the buttons and rows beside it hold.
pub fn inset<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(theme::ROW_MARGIN as i8, 0))
        .show(ui, contents)
        .inner
}

/// A line across a panel, between the parts of what it shows.
pub fn divider(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    inset(ui, |ui| ui.separator());
    ui.add_space(8.0);
}

/// Something the user should know, in a strip over the page, with what `action` draws from the
/// right to answer it.
pub fn notice<R>(
    ui: &mut egui::Ui,
    text: &str,
    colour: egui::Color32,
    action: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.add_space(theme::ROW_MARGIN);
        Icon::Warning.show(ui, 18.0, colour);
        ui.add_space(4.0);
        let room = (ui.available_width() - 110.0).max(80.0);
        ui.scope(|ui| {
            ui.set_max_width(room);
            ui.add(egui::Label::new(text).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), action)
            .inner
    })
    .inner
}

/// Says where a list's read stands while the list can't be shown: it failed, or has found nothing
/// so far. Returns whether it said so.
pub fn list_progress(ui: &mut egui::Ui, progress: &Progress, empty: bool) -> bool {
    match progress {
        Progress::Failed(error) => {
            inset(ui, |ui| ui.colored_label(theme::ERROR, error));
            true
        }
        Progress::Running | Progress::Idle if empty => {
            inset(ui, |ui| ui.spinner());
            true
        }
        _ => false,
    }
}

/// The text shown where a list would be empty.
pub fn empty_list(ui: &mut egui::Ui, text: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| ui.label(egui::RichText::new(text).color(theme::TEXT_WEAK)));
}

/// The button that turns a list's filter on and off. Returns whether it was pressed.
pub fn filter_button(
    ui: &mut egui::Ui,
    filter: &mut Option<String>,
    label: &str,
    compact: bool,
) -> bool {
    let pressed = theme::action_or_icon(ui, Icon::Search, label, compact).clicked();
    if pressed {
        *filter = match filter {
            Some(_) => None,
            None => Some(String::new()),
        };
    }
    pressed
}

/// The field of a filter that is on, which Escape turns off. Returns whether the filter changed.
pub fn filter_field(ui: &mut egui::Ui, filter: &mut Option<String>, hint: &str) -> bool {
    let Some(text) = filter else {
        return false;
    };
    ui.add_space(8.0);
    let changed = inset(ui, |ui| {
        let size = egui::vec2(ui.available_width(), 32.0);
        let field = theme::search_field(ui, text, hint, size);
        // A field just turned on takes what is typed next.
        if text.is_empty() && ui.memory(|memory| memory.focused().is_none()) {
            field.request_focus();
        }
        field.changed()
    });
    ui.add_space(4.0);
    // Escape closes a dialog over the page rather than the filter under it.
    let dialog = ui.memory(|memory| memory.top_modal_layer().is_some());
    let off = !dialog && ui.input(|input| input.key_pressed(egui::Key::Escape));
    if off {
        *filter = None;
    }
    changed || off
}

/// Whether `text` holds what the filter holds, whatever the case.
pub fn passes(filter: &Option<String>, text: &str) -> bool {
    let wanted = filter.as_deref().map_or("", str::trim);
    wanted.is_empty() || text.to_lowercase().contains(&wanted.to_lowercase())
}

/// A file's icon and name, in this colour, with the folder it is in where `folder` asks for it.
pub fn file_label(ui: &mut egui::Ui, path: &str, folder: bool, colour: egui::Color32) {
    path_label(ui, Icon::of_file(split_path(path).0), path, folder, colour);
}

/// [`file_label`] with this icon, for what may be a folder.
pub fn path_label(ui: &mut egui::Ui, icon: Icon, path: &str, folder: bool, colour: egui::Color32) {
    let (name, parent) = split_path(path);
    icon.show(ui, 17.0, theme::TEXT_SOFT);
    ui.add_space(4.0);
    theme::line(ui, name, colour);
    if folder && !parent.is_empty() {
        theme::line(ui, parent, theme::TEXT_WEAK);
    }
}

/// A file's change as an icon, its colour and its name.
pub fn change_style(action: LoreFileAction, conflict: bool) -> (Icon, egui::Color32, &'static str) {
    match action {
        _ if conflict => (Icon::Warning, theme::WARNING, "Conflict"),
        LoreFileAction::Add => (Icon::Plus, theme::ADDED, "Added"),
        LoreFileAction::Keep => (Icon::Pencil, theme::WARNING, "Modified"),
        LoreFileAction::Delete => (Icon::Trash, theme::ERROR, "Deleted"),
        LoreFileAction::Move => (Icon::Right, theme::MOVED, "Moved"),
        LoreFileAction::Copy => (Icon::Copy, theme::MOVED, "Copied"),
    }
}

/// A file's change, from the right end of a row: its icon, with its name beside it unless
/// `compact`.
pub fn change_label(ui: &mut egui::Ui, mark: Mark, compact: bool) {
    let (icon, colour, name) = change_style(mark.action, mark.conflict);
    if compact {
        icon.show(ui, 16.0, colour).on_hover_text(name);
    } else {
        theme::line(ui, name, colour);
        icon.show(ui, 16.0, colour);
    }
}

/// The rest of a row as two lines of text, one over the other.
pub fn two_lines(
    ui: &mut egui::Ui,
    first: impl FnOnce(&mut egui::Ui),
    second: impl FnOnce(&mut egui::Ui),
) {
    const LINE: f32 = 20.0;
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    let mut line = |top: f32, contents: &mut dyn FnMut(&mut egui::Ui)| {
        let min = egui::pos2(rect.left(), rect.center().y + top);
        let line = egui::Rect::from_min_size(min, egui::vec2(rect.width(), LINE));
        contents(
            &mut ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(line)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            ),
        );
    };
    let (mut first, mut second) = (Some(first), Some(second));
    line(-LINE, &mut |ui| {
        if let Some(first) = first.take() {
            first(ui);
        }
    });
    line(0.0, &mut |ui| {
        if let Some(second) = second.take() {
            second(ui);
        }
    });
}

/// How long ago a time in milliseconds since the Unix epoch was.
pub fn ago(then: u64) -> String {
    words::ago(then, now())
}

/// This moment, in milliseconds since the Unix epoch.
pub fn now() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

/// A time in milliseconds since the Unix epoch, as the day and the time of day here.
pub fn day_and_time(millis: u64) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(millis as i64) else {
        return String::new();
    };
    let time = time.with_timezone(&chrono::Local);
    let days = (chrono::Local::now().date_naive() - time.date_naive()).num_days();
    match days {
        0 => format!("Today at {}", time.format("%H:%M")),
        1 => format!("Yesterday at {}", time.format("%H:%M")),
        _ => time.format("%-d %B %Y at %H:%M").to_string(),
    }
}

impl Instance {
    /// The name to show for the person with this id.
    pub(super) fn person(&self, id: &str) -> String {
        match &self.status.user {
            Some(user) if !id.is_empty() && user.id == id => "You".to_owned(),
            _ if id == ANYONE => "Someone".to_owned(),
            _ => self.names.get(id).map_or(id, String::as_str).to_owned(),
        }
    }

    /// Who made a revision, and how long ago.
    pub(super) fn byline(&self, row: &RevisionRow) -> String {
        let when = row.timestamp.map_or_else(String::new, ago);
        match self.person(&row.created_by) {
            person if person.is_empty() => when,
            person if when.is_empty() => person,
            person => format!("{person}, {when}"),
        }
    }

    /// Shows the file or folder at `path` in the system's file manager.
    pub(super) fn reveal(&mut self, path: &Path) {
        if let Err(err) = crate::files::reveal(path) {
            self.status.warning = Some(format!("could not show {}: {err}", path.display()));
        }
    }
}

/// The lines a diff adds and removes, as counts in their colours.
pub fn diff_counts(ui: &mut egui::Ui, diff: &DiffModel) {
    if diff.progress == Progress::Done {
        theme::line(ui, format!("+{}", diff.added), theme::ADDED);
        theme::line(ui, format!("\u{2212}{}", diff.removed), theme::ERROR);
    }
}

/// A diff's lines, with the added and the removed ones on their colour. Returns whether the user
/// asked for the unchanged lines left out.
pub fn diff_view(ui: &mut egui::Ui, diff: &DiffModel) -> bool {
    const NUMBER_END: f32 = 48.0;
    const SIGN: f32 = 62.0;
    const TEXT: f32 = 82.0;
    if list_progress(ui, &diff.progress, diff.rows.is_empty()) {
        return false;
    }
    if diff.rows.is_empty() {
        empty_list(ui, "The file's text did not change");
        return false;
    }
    if diff.cut {
        let limit = DIFF_CAP >> 20;
        let text = format!("The diff is cut at {limit} MB; the rest is not shown.");
        inset(ui, |ui| ui.colored_label(theme::WARNING, text));
    }
    let mut expand = false;
    ui.spacing_mut().item_spacing.y = 0.0;
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    egui::ScrollArea::both().auto_shrink(false).show_rows(
        ui,
        LINE_HEIGHT,
        diff.rows.len(),
        |ui, range| {
            for row in &diff.rows[range] {
                let size = egui::vec2(ui.available_width(), LINE_HEIGHT);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let (sign, colour) = match row.kind {
                    RowKind::Added => ("+", theme::ADDED),
                    RowKind::Removed => ("\u{2212}", theme::ERROR),
                    RowKind::Context | RowKind::Gap(_) | RowKind::Note => ("", theme::TEXT_WEAK),
                };
                let middle = rect.center().y;
                let painter = ui.painter().clone();
                if !sign.is_empty() {
                    let across =
                        egui::Rect::from_x_y_ranges(painter.clip_rect().x_range(), rect.y_range());
                    painter.rect_filled(across, 0, colour.gamma_multiply(0.1));
                    painter.text(
                        egui::pos2(rect.left() + SIGN, middle),
                        egui::Align2::CENTER_CENTER,
                        sign,
                        font.clone(),
                        colour,
                    );
                }
                let mut line = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.with_min_x(rect.left() + TEXT))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                match row.kind {
                    RowKind::Gap(lines) => {
                        let place = egui::pos2(rect.left() + NUMBER_END - 8.0, middle);
                        let place = egui::Rect::from_center_size(place, egui::Vec2::splat(14.0));
                        Icon::Expand.paint(line.painter(), place, theme::TEXT_SOFT);
                        line.spacing_mut().interact_size.y = LINE_HEIGHT;
                        line.spacing_mut().button_padding = egui::Vec2::ZERO;
                        let text = words::count(lines as usize, "unchanged line");
                        let text = egui::RichText::new(text).color(theme::TEXT_SOFT);
                        let button = egui::Button::new(text).frame(false);
                        expand |= line
                            .add(button)
                            .on_hover_text("Show the whole file")
                            .clicked();
                    }
                    RowKind::Note => {
                        line.add(egui::Label::new(egui::RichText::new(&row.text).weak()).extend());
                    }
                    RowKind::Context | RowKind::Added | RowKind::Removed => {
                        painter.text(
                            egui::pos2(rect.left() + NUMBER_END, middle),
                            egui::Align2::RIGHT_CENTER,
                            row.number,
                            font.clone(),
                            theme::TEXT_WEAK,
                        );
                        let text = egui::RichText::new(&row.text).monospace();
                        line.add(egui::Label::new(text).extend());
                    }
                }
                // Long lines are reached by scrolling sideways.
                ui.expand_to_include_rect(line.min_rect());
            }
        },
    );
    expand
}

/// A file's preview: its text, rendered Markdown unless `markdown_source`, its image, or its type
/// and size.
pub fn preview_view(ui: &mut egui::Ui, preview: &Preview, markdown_source: bool) {
    match preview {
        Preview::Text(text) if text.markdown && !markdown_source => {
            egui::ScrollArea::both()
                .auto_shrink(false)
                .show(ui, |ui| inset(ui, |ui| markdown(ui, &text.text)));
        }
        Preview::Text(text) => inset(ui, |ui| text_lines(ui, text)),
        Preview::Image { uri, bytes } => {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(
                    egui::Image::from_bytes(uri.clone(), bytes.clone())
                        .corner_radius(6)
                        .shrink_to_fit(),
                );
            });
        }
        Preview::Binary { kind, size } => {
            let text = format!("{kind}, {}", words::size(*size));
            empty_list(ui, &text);
        }
        Preview::Missing => empty_list(ui, "The file is not in the working tree"),
    }
}

/// A text file's lines with their numbers, drawing only the lines in view.
fn text_lines(ui: &mut egui::Ui, text: &TextPreview) {
    if text.cut {
        let limit = PREVIEW_CAP >> 20;
        let text = format!("The file is cut at {limit} MB; the rest is not shown.");
        ui.colored_label(theme::WARNING, text);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    TableBuilder::new(ui)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(48.0))
        .column(Column::remainder().clip(true))
        .body(|body| {
            body.rows(LINE_HEIGHT, text.line_count(), |mut row| {
                let index = row.index();
                row.col(|ui| {
                    let number = egui::RichText::new((index + 1).to_string()).monospace();
                    theme::line(ui, number, theme::TEXT_WEAK);
                });
                row.col(|ui| {
                    ui.label(egui::RichText::new(text.line(index)).monospace());
                });
            });
        });
}

/// Markdown as formatted text: headings, lists, quotes and code blocks.
// ponytail: line by line, with no inline emphasis, links or tables, and every line laid out each
// frame; use a CommonMark renderer if previews need more.
fn markdown(ui: &mut egui::Ui, text: &str) {
    let mut code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            ui.label(egui::RichText::new(line).monospace());
            continue;
        }
        let level = trimmed.bytes().take_while(|&byte| byte == b'#').count();
        if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            let size = [22.0, 19.0, 17.0, 15.0, 14.0, 13.0][level - 1];
            ui.label(theme::semibold(trimmed[level..].trim(), size));
        } else if let Some(item) = ["- ", "* ", "+ "]
            .into_iter()
            .find_map(|bullet| trimmed.strip_prefix(bullet))
        {
            let indent = (line.len() - trimmed.len()) as f32 * 6.0;
            ui.horizontal_wrapped(|ui| {
                ui.add_space(indent);
                ui.label(format!("\u{2022}  {item}"));
            });
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            ui.label(egui::RichText::new(quote.trim()).italics().weak());
        } else if trimmed.is_empty() {
            ui.add_space(6.0);
        } else {
            ui.label(line);
        }
    }
}
