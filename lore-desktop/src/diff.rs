// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The diff view's model: the lines of one file's unified diff, from `file diff`.

use lore::interface::LoreEvent;

use crate::status::Progress;

/// The most patch text kept for one file. A larger diff is cut here, so the client never holds
/// more than this of any file's content.
pub const DIFF_CAP: usize = 1 << 20;

/// What a row of the diff shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A line both files hold.
    Context,
    /// A line only the old file holds.
    Removed,
    /// A line only the new file holds.
    Added,
    /// This many unchanged lines left out before the next change.
    Gap(u32),
    /// Text that is no line of either file, such as a move or "Binary files differ".
    Note,
}

/// One row of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    /// The line's number: in the new file, or in the old one for a removed line.
    pub number: u32,
    pub text: String,
}

/// The rows of a unified diff, with the lines left out between its hunks counted.
pub fn rows(patch: &str) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    let (mut old_line, mut new_line) = (1, 1);
    let mut in_hunk = false;
    for line in patch.lines() {
        let mut push = |kind, number, text: &str| {
            rows.push(DiffRow {
                kind,
                number,
                text: text.to_owned(),
            });
        };
        if let Some((old_start, new_start)) = hunk_starts(line) {
            // A file that did not exist starts at line 0.
            let skipped = u32::saturating_sub(new_start, new_line);
            if skipped > 0 {
                push(RowKind::Gap(skipped), 0, "");
            }
            (old_line, new_line) = (old_start, new_start);
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            // The `---` and `+++` headers name the two sides, which the view names itself.
            if !line.starts_with("--- ") && !line.starts_with("+++ ") {
                push(RowKind::Note, 0, line);
            }
            continue;
        }
        match line.split_at_checked(1) {
            Some(("-", text)) => {
                push(RowKind::Removed, old_line, text);
                old_line += 1;
            }
            Some(("+", text)) => {
                push(RowKind::Added, new_line, text);
                new_line += 1;
            }
            Some((" ", text)) => {
                push(RowKind::Context, new_line, text);
                old_line += 1;
                new_line += 1;
            }
            // "\ No newline at end of file" qualifies the line before it.
            Some(("\\", _)) => {}
            _ => push(RowKind::Note, 0, line),
        }
    }
    rows
}

/// The first old and new line numbers of a hunk header such as `@@ -3,7 +3,8 @@`.
fn hunk_starts(line: &str) -> Option<(u32, u32)> {
    let ranges = line.strip_prefix("@@ -")?.split(" @@").next()?;
    let (old, new) = ranges.split_once(" +")?;
    let start = |range: &str| range.split(',').next()?.parse().ok();
    Some((start(old)?, start(new)?))
}

/// What a diff call reports, copied out of its events.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffMessage {
    /// A file's patch, cut at [`DIFF_CAP`]; `true` when it was cut.
    Patch(String, bool),
    /// The call finished: `Err` carries the library's error message.
    Complete(Result<(), String>),
}

impl DiffMessage {
    pub fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::FileDiff(data) => {
                let patch = data.patch.as_str();
                let cut = patch.len() > DIFF_CAP;
                let end = patch.floor_char_boundary(DIFF_CAP.min(patch.len()));
                Some(Self::Patch(patch[..end].to_owned(), cut))
            }
            LoreEvent::Complete(data) => Some(Self::Complete(if data.status == 0 {
                Ok(())
            } else {
                Err(data.error.message.as_str().to_owned())
            })),
            _ => None,
        }
    }
}

/// The diff view's state: one file's diff between two revisions.
#[derive(Debug, Default)]
pub struct DiffModel {
    pub path: String,
    /// The revisions the diff is between: empty for the current one and for the working tree.
    pub source: String,
    pub target: String,
    /// How many lines are shown around each change.
    pub context: u32,
    pub rows: Vec<DiffRow>,
    /// How many lines the new file adds and the old one loses.
    pub added: usize,
    pub removed: usize,
    /// The patch was cut at [`DIFF_CAP`].
    pub cut: bool,
    /// The rows are an earlier call's, shown until the running one reports its own.
    outdated: bool,
    pub progress: Progress,
}

impl DiffModel {
    /// A diff of `path` from `source` to `target`, to be filled by its call.
    pub fn start(path: &str, source: &str, target: &str) -> Self {
        Self {
            path: path.to_owned(),
            source: source.to_owned(),
            target: target.to_owned(),
            progress: Progress::Running,
            ..Self::default()
        }
    }

    /// Waits for another call on the same file and revisions, showing the rows read before.
    pub fn read_again(&mut self) {
        self.outdated = true;
        self.progress = Progress::Running;
    }

    pub fn apply(&mut self, message: DiffMessage) {
        if std::mem::take(&mut self.outdated) {
            self.rows.clear();
            (self.added, self.removed, self.cut) = (0, 0, false);
        }
        match message {
            DiffMessage::Patch(patch, cut) => {
                let rows = rows(&patch);
                let count = |kind| rows.iter().filter(|row| row.kind == kind).count();
                self.added += count(RowKind::Added);
                self.removed += count(RowKind::Removed);
                self.rows.extend(rows);
                self.cut |= cut;
            }
            DiffMessage::Complete(Ok(())) => self.progress = Progress::Done,
            DiffMessage::Complete(Err(error)) => self.progress = Progress::Failed(error),
        }
    }
}
