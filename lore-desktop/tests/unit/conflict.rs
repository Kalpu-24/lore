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

/// The current and the incoming side that the file `name` in `dir` is picked from, which the
/// current side doesn't have where `added`.
fn sides(dir: &TempDir, name: &str, added: bool) -> [Preview; 2] {
    match ConflictEditor::open(dir.path(), name, added).content {
        Content::Sides { current, incoming } => [current, incoming],
        Content::Text { .. } => panic!("expected sides"),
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
    let mut editor = ConflictEditor::open(dir.path(), "a.txt", false);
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
    let editor = ConflictEditor::open(dir.path(), "a.txt", false);
    assert_eq!(editor.around(0, 3), ("top\n", "middle\n"));
    assert_eq!(editor.around(1, 3), ("middle\n", "bottom\n"));
    assert_eq!(editor.around(0, 0), ("", ""));
    assert_eq!(editor.around(2, 3), ("", ""));

    let long = format!("one\ntwo\nthree\n{MARKED_UP}");
    std::fs::write(dir.path().join("b.txt"), long).unwrap();
    let editor = ConflictEditor::open(dir.path(), "b.txt", false);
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
    let editor = ConflictEditor::open(dir.path(), "data.bin", false);
    assert_eq!(editor.remaining(), 0);
    let Content::Sides { current, incoming } = editor.content else {
        panic!("expected sides");
    };
    assert!(matches!(current, Preview::Binary { size: 5, ref kind } if kind == "BIN file"));
    assert!(matches!(incoming, Preview::Binary { size: 8, ref kind } if kind == "BIN file"));
}

#[test]
fn keeping_both_sides_keeps_each_line_as_it_ends() {
    let dir = TempDir::new("desktop-conflict-");
    let marked_up = "<<<<<<< ours\r\nmine\r\n=======\r\ntheirs\r\n>>>>>>> theirs\r\nlast";
    std::fs::write(dir.path().join("a.txt"), marked_up).unwrap();
    let mut editor = ConflictEditor::open(dir.path(), "a.txt", false);
    editor.take(0, Side::Both);
    editor.save(dir.path()).unwrap();
    let saved = std::fs::read_to_string(dir.path().join("a.txt")).unwrap();
    assert_eq!(saved, "mine\r\ntheirs\r\nlast");
}

#[test]
fn a_marker_left_on_its_own_keeps_the_file_in_conflict() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.path().join("a.txt"), "top\n>>>>>>> theirs\n").unwrap();
    let editor = ConflictEditor::open(dir.path(), "a.txt", false);
    assert_eq!(editor.remaining(), 0);
    assert!(editor.stray_marker());
    // The library refuses to settle it, so the list of files left names it too.
    assert_eq!(marked_up(dir.path(), &["a.txt".to_owned()]), ["a.txt"]);
}

#[test]
fn a_file_another_program_wrote_is_not_written_over() {
    let dir = TempDir::new("desktop-conflict-");
    let disk = dir.path().join("a.txt");
    std::fs::write(&disk, MARKED_UP).unwrap();
    let mut editor = ConflictEditor::open(dir.path(), "a.txt", false);
    editor.take(0, Side::Current);
    assert!(editor.unsaved() && !editor.outdated(dir.path()));

    let file = std::fs::File::options().write(true).open(&disk).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    file.set_modified(later).unwrap();
    assert!(editor.outdated(dir.path()));
    assert!(editor.save(dir.path()).is_err());
    assert_eq!(std::fs::read_to_string(&disk).unwrap(), MARKED_UP);
}

#[test]
fn a_text_file_the_incoming_side_deleted_is_picked_by_side() {
    let dir = TempDir::new("desktop-conflict-");
    // The merge marks nothing up, and leaves a copy of what both sides started from alone.
    std::fs::write(dir.child("a.txt"), "mine\n").unwrap();
    std::fs::write(dir.child("a.txt~base"), "base\n").unwrap();
    let [current, incoming] = sides(&dir, "a.txt", false);
    assert!(matches!(current, Preview::Text(_)));
    assert!(matches!(incoming, Preview::Missing));
}

#[test]
fn a_file_the_incoming_side_moved_here_is_not_taken_for_yours() {
    let dir = TempDir::new("desktop-conflict-");
    // The merge writes their file where they moved it, with a copy of nothing.
    std::fs::write(dir.child("moved.txt"), "theirs\n").unwrap();
    let [current, incoming] = sides(&dir, "moved.txt", true);
    assert!(matches!(current, Preview::Missing));
    assert!(matches!(incoming, Preview::Text(_)));

    // It leaves as little beside a file of yours where they have a folder.
    let [current, incoming] = sides(&dir, "moved.txt", false);
    assert!(matches!(current, Preview::Text(_)));
    assert!(matches!(incoming, Preview::Missing));
}

#[test]
fn a_marker_is_found_wherever_it_is_in_a_file() {
    let dir = TempDir::new("desktop-conflict-");
    // Around where one block read ends and the next begins.
    for before in (65_520..65_540).chain([0, 200_000]) {
        let mut bytes = vec![0xff; before];
        bytes.extend(b"\n>>>>>>> theirs\n");
        std::fs::write(dir.child("a.bin"), &bytes).unwrap();
        assert_eq!(
            marked_up(dir.path(), &["a.bin".to_owned()]),
            ["a.bin"],
            "after {before} bytes"
        );
    }
    std::fs::write(dir.child("a.bin"), "x <<<<<<< ours\n<<<<<<<\n").unwrap();
    assert!(marked_up(dir.path(), &["a.bin".to_owned()]).is_empty());
}

#[test]
fn a_file_the_merge_did_not_take_as_text_is_picked_by_side() {
    let dir = TempDir::new("desktop-conflict-");
    // The library takes an empty file as not text, so it marks nothing up and copies their side
    // alone.
    std::fs::write(dir.child("a.txt"), "").unwrap();
    std::fs::write(dir.child("a.txt~base"), "base\n").unwrap();
    std::fs::write(dir.child("a.txt~theirs"), "theirs\n").unwrap();
    let [current, incoming] = sides(&dir, "a.txt", false);
    assert!(matches!(current, Preview::Text(_)));
    assert!(matches!(incoming, Preview::Text(_)));
}

#[test]
fn a_file_whose_markers_were_taken_out_elsewhere_opens_as_text() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.child("a.txt"), "settled\n").unwrap();
    for (suffix, side) in [("~mine", "mine\n"), ("~theirs", "theirs\n")] {
        std::fs::write(dir.child(&format!("a.txt{suffix}")), side).unwrap();
    }
    let editor = ConflictEditor::open(dir.path(), "a.txt", false);
    assert_eq!(text(&editor), "settled\n");
}

#[test]
fn a_side_deleted_shows_as_missing() {
    let dir = TempDir::new("desktop-conflict-");
    std::fs::write(dir.path().join("gone.txt~theirs"), b"theirs").unwrap();
    let [current, incoming] = sides(&dir, "gone.txt", true);
    assert!(matches!(current, Preview::Missing));
    assert!(matches!(incoming, Preview::Text(_)));
}
