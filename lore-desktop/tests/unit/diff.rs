// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore::interface::LoreEvent;
use lore::interface::LoreFileAction;
use lore_desktop::diff::DIFF_CAP;
use lore_desktop::diff::DiffMessage;
use lore_desktop::diff::DiffModel;
use lore_desktop::diff::RowKind;
use lore_desktop::diff::rows;
use lore_desktop::status::Progress;
use lore_revision::file::diff::LoreFileDiffEventData;

/// Each row as (kind, number, text).
fn layout(patch: &str) -> Vec<(RowKind, u32, String)> {
    rows(patch)
        .into_iter()
        .map(|row| (row.kind, row.number, row.text))
        .collect()
}

fn row(kind: RowKind, number: u32, text: &str) -> (RowKind, u32, String) {
    (kind, number, text.to_owned())
}

#[test]
fn lines_take_their_numbers_from_the_file_that_holds_them() {
    let patch = "\
--- a.txt
+++ a.txt
@@ -3,4 +3,3 @@
 keep
-old one
-old two
+new one
 tail
";
    assert_eq!(
        layout(patch),
        [
            row(RowKind::Gap(2), 0, ""),
            row(RowKind::Context, 3, "keep"),
            row(RowKind::Removed, 4, "old one"),
            row(RowKind::Removed, 5, "old two"),
            row(RowKind::Added, 4, "new one"),
            row(RowKind::Context, 5, "tail"),
        ]
    );
}

#[test]
fn the_lines_left_out_between_hunks_are_counted() {
    let patch = "\
@@ -1,1 +1,2 @@
 a
+b
@@ -10,2 +11,1 @@
-x
 y
\\ No newline at end of file
";
    assert_eq!(
        layout(patch),
        [
            row(RowKind::Context, 1, "a"),
            row(RowKind::Added, 2, "b"),
            row(RowKind::Gap(8), 0, ""),
            row(RowKind::Removed, 10, "x"),
            row(RowKind::Context, 11, "y"),
        ]
    );
    // A new file, and one emptied, leave nothing out.
    assert_eq!(layout("@@ -0,0 +1 @@\n+a\n"), [row(RowKind::Added, 1, "a")]);
    assert_eq!(
        layout("@@ -1 +0,0 @@\n-a\n"),
        [row(RowKind::Removed, 1, "a")]
    );
}

#[test]
fn text_outside_hunks_is_a_note_and_headers_are_dropped() {
    assert_eq!(
        layout("move from a.bin\nmove to b.bin\nBinary files differ\n"),
        [
            row(RowKind::Note, 0, "move from a.bin"),
            row(RowKind::Note, 0, "move to b.bin"),
            row(RowKind::Note, 0, "Binary files differ"),
        ]
    );
    assert!(rows("--- a\n+++ b\n").is_empty());
    // A blank context line keeps its leading space, so it is a line of both files.
    assert_eq!(layout("@@ -1 +1 @@\n \n"), [row(RowKind::Context, 1, "")]);
}

fn file_diff(patch: &str) -> LoreEvent {
    LoreEvent::FileDiff(LoreFileDiffEventData {
        path: "a.txt".into(),
        patch: patch.into(),
        action: LoreFileAction::Keep,
    })
}

#[test]
fn a_patch_past_the_cap_is_cut_at_a_character_and_marked() {
    // Two-byte characters, so the cap falls inside one unless the cut moves back to a boundary.
    let body: String = std::iter::repeat_n("+é\n", DIFF_CAP / 4 + 10).collect();
    let patch = format!("@@ -00,0 +1,{} @@\n{body}", DIFF_CAP / 4 + 10);
    assert!(patch.len() > DIFF_CAP);
    assert!(!patch.is_char_boundary(DIFF_CAP));

    let Some(DiffMessage::Patch(kept, true)) = DiffMessage::from_event(&file_diff(&patch)) else {
        panic!("a cut patch expected");
    };
    assert!(kept.len() <= DIFF_CAP);
    assert!(patch.starts_with(&kept));

    let mut model = DiffModel::start("a.txt", "", "");
    model.apply(DiffMessage::Patch(kept, true));
    model.apply(DiffMessage::Complete(Ok(())));
    assert!(model.cut);
    assert_eq!(model.progress, Progress::Done);
}

#[test]
fn a_patch_within_the_cap_is_kept_whole() {
    let patch = "@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(
        DiffMessage::from_event(&file_diff(patch)),
        Some(DiffMessage::Patch(patch.to_owned(), false))
    );
}

#[test]
fn a_diff_read_again_keeps_its_rows_until_the_new_ones_come() {
    let patch = |patch: &str| DiffMessage::Patch(patch.to_owned(), false);
    let mut model = DiffModel::start("a.txt", "", "");
    model.apply(patch("@@ -1 +1,2 @@\n-a\n+b\n+c\n"));
    model.apply(DiffMessage::Complete(Ok(())));
    assert_eq!((model.added, model.removed), (2, 1));

    model.read_again();
    assert_eq!(model.progress, Progress::Running);
    assert_eq!(model.rows.len(), 3);
    model.apply(patch("@@ -1 +1 @@\n-a\n+d\n"));
    assert_eq!((model.added, model.removed), (1, 1));
    assert_eq!(model.rows.len(), 2);

    // A file with no change left reports no patch.
    model.read_again();
    model.apply(DiffMessage::Complete(Ok(())));
    assert!(model.rows.is_empty());
}
