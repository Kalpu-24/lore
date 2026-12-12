// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore_base::test_util::TempDir;
use lore_desktop::conflict::ConflictEditor;
use lore_desktop::conflict::Content;
use lore_desktop::conflict::Side;
use lore_desktop::conflict::conflicts;
use lore_desktop::conflict::marked_up;
use lore_desktop::files::Preview;

/// Two conflicts, the first with a base and the second without, between common lines.
const MARKED_UP: &str = "top\n\
<<<<<<< ours\n\
mine 1\n\
||||||| original\n\
base 1\n\
=======\n\
theirs 1\n\
>>>>>>> theirs\n\
middle\n\
<<<<<<< ours\n\
mine 2\n\
=======\n\
theirs 2\n\
>>>>>>> theirs\n\
bottom\n";

fn text(editor: &ConflictEditor) -> &str {
    match &editor.content {
        Content::Text { result, .. } => result,
        Content::Sides { .. } => panic!("expected text"),
    }
}

#[test]
fn conflicts_are_read_with_their_sides() {
    let found = conflicts(MARKED_UP);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].current, "mine 1\n");
    assert_eq!(found[0].base, "base 1\n");
    assert_eq!(found[0].incoming, "theirs 1\n");
    assert_eq!(found[1].base, "");
    assert!(MARKED_UP[found[0].span.clone()].starts_with("<<<<<<<"));
    assert!(MARKED_UP[found[0].span.clone()].ends_with(">>>>>>> theirs\n"));
}

#[test]
fn an_unclosed_conflict_is_left_as_text() {
    assert!(conflicts("a\n<<<<<<< ours\nmine\n=======\ntheirs\n").is_empty());
    assert!(conflicts("plain\n=======\ntext\n").is_empty());
}

#[test]
fn taking_sides_settles_conflicts_in_the_result() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.path().join("a.txt"), MARKED_UP).unwrap();
    let mut editor = ConflictEditor::open(dir.path(), "a.txt");
    assert_eq!(editor.remaining(), 2);

    editor.take(1, Side::Both);
    assert_eq!(editor.remaining(), 1);
    editor.take(0, Side::Incoming);
    assert_eq!(editor.remaining(), 0);
    assert_eq!(
        text(&editor),
        "top\ntheirs 1\nmiddle\nmine 2\ntheirs 2\nbottom\n"
    );

    assert_eq!(marked_up(dir.path(), &["a.txt".to_owned()]), ["a.txt"]);
    editor.save(dir.path()).unwrap();
    assert!(marked_up(dir.path(), &["a.txt".to_owned()]).is_empty());
    let Content::Text { unsaved, .. } = editor.content else {
        panic!("expected text");
    };
    assert!(!unsaved);
}

#[test]
fn the_lines_around_a_conflict_stop_at_the_next_one() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.path().join("a.txt"), MARKED_UP).unwrap();
    let editor = ConflictEditor::open(dir.path(), "a.txt");
    assert_eq!(editor.around(0, 3), ("top\n", "middle\n"));
    assert_eq!(editor.around(1, 3), ("middle\n", "bottom\n"));
    assert_eq!(editor.around(0, 0), ("", ""));
    assert_eq!(editor.around(2, 3), ("", ""));

    let long = format!("one\ntwo\nthree\n{MARKED_UP}");
    std::fs::write(dir.path().join("b.txt"), long).unwrap();
    let editor = ConflictEditor::open(dir.path(), "b.txt");
    assert_eq!(editor.around(0, 2).0, "three\ntop\n");
}

#[test]
fn a_file_that_is_not_text_is_picked_by_side() {
    let dir = TempDir::new("desktop-conflict-");
    // Marked up as text all the same, its current side kept in a copy.
    std::fs::write(
        dir.path().join("data.bin"),
        b"<<<<<<< ours\n\0mine\n=======\n\0theirs!\n>>>>>>> theirs\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("data.bin~mine"), b"\0mine").unwrap();
    std::fs::write(dir.path().join("data.bin~theirs"), b"\0theirs!").unwrap();
    assert_eq!(
        marked_up(dir.path(), &["data.bin".to_owned()]),
        ["data.bin"]
    );
    let editor = ConflictEditor::open(dir.path(), "data.bin");
    assert_eq!(editor.remaining(), 0);
    let Content::Sides { current, incoming } = editor.content else {
        panic!("expected sides");
    };
    assert!(matches!(current, Preview::Binary { size: 5, ref kind } if kind == "BIN file"));
    assert!(matches!(incoming, Preview::Binary { size: 8, ref kind } if kind == "BIN file"));
}

#[test]
fn a_side_deleted_shows_as_missing() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.path().join("gone.txt~theirs"), b"theirs").unwrap();
    let editor = ConflictEditor::open(dir.path(), "gone.txt");
    let Content::Sides { current, incoming } = editor.content else {
        panic!("expected sides");
    };
    assert!(matches!(current, Preview::Missing));
    assert!(matches!(incoming, Preview::Text(_)));
}
