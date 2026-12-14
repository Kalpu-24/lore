// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::sync::Arc;

use lore::interface::LoreFileAction;
use lore_base::test_util::TempDir;
use lore_desktop::files::FileTree;
use lore_desktop::files::IgnoreFile;
use lore_desktop::files::Mark;
use lore_desktop::files::PREVIEW_CAP;
use lore_desktop::files::Preview;
use lore_desktop::files::Staged;
use lore_desktop::files::TextPreview;
use lore_desktop::files::add_ignore_rule;
use lore_desktop::files::find_files;
use lore_desktop::files::name_matches;
use lore_desktop::files::read_preview;
use lore_desktop::files::split_path;
use lore_desktop::status::FileRow;
use lore_desktop::status::Section;

fn change(path: &str, action: LoreFileAction, section: Section) -> FileRow {
    FileRow {
        path: path.to_owned(),
        from_path: None,
        action,
        size: 0,
        section,
        folder: false,
        resolved: false,
    }
}

fn folder_change(path: &str, action: LoreFileAction) -> FileRow {
    FileRow {
        folder: true,
        ..change(path, action, Section::Unstaged)
    }
}

/// A working tree of `a/one.txt`, `a/two.txt`, `b/three.txt` and `top.txt`, with Lore's own
/// data in `.lore`.
fn working_tree() -> TempDir {
    let dir = TempDir::new("desktop-files-");
    for folder in ["a", "b", ".lore"] {
        std::fs::create_dir(dir.child(folder)).unwrap();
    }
    for file in [
        "a/one.txt",
        "a/two.txt",
        "b/three.txt",
        "top.txt",
        ".lore/data",
    ] {
        std::fs::write(dir.child(file), b"text").unwrap();
    }
    dir
}

/// The letter that stands for a mark in these tests.
fn letter(mark: Option<Mark>) -> &'static str {
    match mark {
        None => "",
        Some(mark) if mark.conflict => "!",
        Some(mark) => match mark.action {
            LoreFileAction::Add => "A",
            LoreFileAction::Delete => "D",
            _ => "M",
        },
    }
}

/// The tree's rows as `(depth, name, mark)`.
fn rows(tree: &FileTree) -> Vec<(usize, &str, &'static str)> {
    tree.rows
        .iter()
        .map(|row| (row.depth, split_path(&row.path).0, letter(row.mark)))
        .collect()
}

fn changes() -> Vec<FileRow> {
    vec![
        change("a/one.txt", LoreFileAction::Keep, Section::Unstaged),
        change("a/gone.txt", LoreFileAction::Delete, Section::Staged),
        // The status lists a folder added or deleted whole, before or after what it held.
        change("a/old/x.txt", LoreFileAction::Delete, Section::Unstaged),
        folder_change("a/old", LoreFileAction::Delete),
        folder_change("c/d", LoreFileAction::Add),
        change("c/d/new.txt", LoreFileAction::Add, Section::Unstaged),
    ]
}

#[test]
fn all_files_list_what_is_on_disk_and_the_changes_that_are_not() {
    let dir = working_tree();
    let mut tree = FileTree::default();
    tree.open(dir.path().to_str().unwrap());
    tree.set_changes(&changes());
    tree.set_all(true);
    // Folders come first, closed, and `.lore` is left out.
    assert_eq!(
        rows(&tree),
        [(0, "a", ""), (0, "b", ""), (0, "c", ""), (0, "top.txt", "")]
    );

    tree.toggle("a");
    assert_eq!(
        rows(&tree),
        [
            (0, "a", ""),
            (1, "old", "D"),
            (1, "gone.txt", "D"),
            (1, "one.txt", "M"),
            (1, "two.txt", ""),
            (0, "b", ""),
            (0, "c", ""),
            (0, "top.txt", "")
        ]
    );
    // Folded rows tick what they hold; one with no change under it has nothing to tick.
    assert!(tree.staged("a").is_some());
    assert!(tree.staged("b").is_none());
    assert!(!tree.flat());

    // The changes alone leave out what is unchanged.
    tree.set_all(false);
    assert_eq!(
        rows(&tree),
        [
            (0, "gone.txt", "D"),
            (0, "old", "D"),
            (0, "x.txt", "D"),
            (0, "one.txt", "M"),
            (0, "d", "A"),
            (0, "new.txt", "A")
        ]
    );
}

#[test]
fn a_file_revealed_opens_its_folders_and_all_files_read_the_disk_again() {
    let dir = working_tree();
    let mut tree = FileTree::default();
    tree.open(dir.path().to_str().unwrap());
    std::fs::create_dir(dir.child("b/deep")).unwrap();
    std::fs::write(dir.child("b/deep/later.txt"), b"text").unwrap();
    tree.reveal_file("b/deep/later.txt");
    assert!(tree.all());
    assert_eq!(
        rows(&tree),
        [
            (0, "a", ""),
            (0, "b", ""),
            (1, "deep", ""),
            (2, "later.txt", ""),
            (1, "three.txt", ""),
            (0, "top.txt", "")
        ]
    );

    std::fs::remove_dir_all(dir.child("b")).unwrap();
    tree.reread();
    assert_eq!(rows(&tree), [(0, "a", ""), (0, "top.txt", "")]);
}

#[test]
fn changed_files_show_in_their_folders_which_open_and_close() {
    let mut tree = tree_of(&changes());
    tree.set_folders(true);
    assert_eq!(
        rows(&tree),
        [
            (0, "a", ""),
            (1, "old", "D"),
            (2, "x.txt", "D"),
            (1, "gone.txt", "D"),
            (1, "one.txt", "M"),
            (0, "c", ""),
            (1, "d", "A"),
            (2, "new.txt", "A"),
        ]
    );
    tree.toggle("a");
    assert_eq!(rows(&tree)[..2], [(0, "a", ""), (0, "c", "")]);
    // Another status leaves the folder closed.
    tree.set_changes(&changes());
    assert!(!tree.rows[0].expanded);
    tree.toggle("a");
    assert_eq!(tree.rows.len(), 8);
}

/// The paths of the rows shown.
fn shown(tree: &FileTree) -> Vec<&str> {
    tree.rows.iter().map(|row| row.path.as_str()).collect()
}

#[test]
fn a_list_shows_every_changed_file_by_its_whole_path() {
    let tree = tree_of(&changes());
    assert_eq!(
        shown(&tree),
        [
            "a/gone.txt",
            "a/old",
            "a/old/x.txt",
            "a/one.txt",
            "c/d",
            "c/d/new.txt"
        ]
    );
    let folders: Vec<bool> = tree.rows.iter().map(|row| row.folder).collect();
    assert_eq!(folders, [false, true, false, false, true, false]);
}

#[test]
fn a_search_lists_the_changed_files_it_matches_without_their_folders() {
    let mut tree = tree_of(&changes());
    tree.set_folders(true);
    tree.set_search(" o*.TXT ");
    assert!(tree.flat());
    assert_eq!(shown(&tree), ["a/gone.txt", "a/one.txt"]);
    tree.set_search("");
    assert!(!tree.flat());
}

#[test]
fn files_are_found_by_name_anywhere_in_the_working_tree() {
    let dir = working_tree();
    let owner = Arc::new(());
    let mut found = find_files(dir.path(), "o*.TXT", &Arc::downgrade(&owner));
    found.sort();
    // Lore's own data is never searched.
    assert_eq!(found, ["a/one.txt", "a/two.txt", "top.txt"]);

    // A search no one waits for any more stops.
    let wanted = Arc::downgrade(&owner);
    drop(owner);
    assert!(find_files(dir.path(), "txt", &wanted).is_empty());
}

#[test]
fn a_search_reads_names_and_whole_paths_only_with_a_slash() {
    assert!(name_matches("Maps/Level1.umap", "level"));
    assert!(name_matches("Maps/Level1.umap", "*.umap"));
    assert!(name_matches("Maps/Level1.umap", ""));
    assert!(!name_matches("Maps/Level1.umap", "maps*level"));
    assert!(name_matches("Maps/Level1.umap", "maps/*1"));
    assert!(!name_matches("Maps/Level1.umap", "umap*level"));
}

#[test]
fn a_file_listed_twice_keeps_its_conflict() {
    for sections in [
        [Section::Unmerged, Section::Unstaged],
        [Section::Unstaged, Section::Unmerged],
    ] {
        let tree = tree_of(&sections.map(|section| change("f.txt", LoreFileAction::Keep, section)));
        assert_eq!(rows(&tree), [(0, "f.txt", "!")]);
    }
}

#[test]
fn text_splits_into_lines_without_their_endings() {
    let text = TextPreview::new("one\r\ntwo\n\nfour".to_owned(), false, false);
    let lines: Vec<&str> = (0..text.line_count()).map(|i| text.line(i)).collect();
    assert_eq!(lines, ["one", "two", "", "four"]);
    assert_eq!(
        TextPreview::new("end\n".to_owned(), false, false).line_count(),
        1
    );
    assert_eq!(
        TextPreview::new(String::new(), false, false).line_count(),
        0
    );
}

#[test]
fn a_preview_tells_text_markdown_images_and_binaries_apart() {
    let dir = TempDir::new("desktop-preview-");
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.child(name), bytes).unwrap();
        read_preview(&dir.child(name))
    };
    match write("notes.txt", b"hello\nworld\n") {
        Preview::Text(text) => {
            assert_eq!(text.line(1), "world");
            assert!(!text.cut && !text.markdown);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(write("README.md", b"# Title\n"), Preview::Text(text) if text.markdown));
    assert!(matches!(
        write("photo.PNG", b"not decoded here"),
        Preview::Image { .. }
    ));
    match write("mesh.uasset", b"bin\0ary") {
        Preview::Binary { kind, size } => assert_eq!((kind.as_str(), size), ("UASSET file", 7)),
        other => panic!("{other:?}"),
    }
    assert!(matches!(write("noext", b"\0"), Preview::Binary { kind, .. } if kind == "Binary file"));
    // Bytes that aren't UTF-8 make a file binary.
    assert!(matches!(
        write("latin1.txt", b"caf\xe9 au lait"),
        Preview::Binary { .. }
    ));
    assert!(matches!(
        read_preview(&dir.child("absent.txt")),
        Preview::Missing
    ));
}

#[test]
fn a_long_text_file_is_cut_at_the_cap_on_a_character_boundary() {
    let dir = TempDir::new("desktop-preview-cap-");
    // The cap falls inside the two bytes of the `é` that starts at the cap's last byte.
    let mut bytes = vec![b'a'; PREVIEW_CAP - 1];
    bytes.extend("é and more".as_bytes());
    std::fs::write(dir.child("long.txt"), &bytes).unwrap();
    match read_preview(&dir.child("long.txt")) {
        Preview::Text(text) => {
            assert!(text.cut);
            assert_eq!(text.text.len(), PREVIEW_CAP - 1);
        }
        other => panic!("{other:?}"),
    }
}

/// A tree marked with `changes` alone, read from no disk.
fn tree_of(changes: &[FileRow]) -> FileTree {
    let mut tree = FileTree::default();
    tree.set_changes(changes);
    tree
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

#[test]
fn a_folder_is_staged_when_everything_it_holds_is() {
    let tree = tree_of(&[
        change("a/one.txt", LoreFileAction::Keep, Section::Staged),
        change("a/b/two.txt", LoreFileAction::Add, Section::Staged),
        change("a/b/three.txt", LoreFileAction::Keep, Section::Unstaged),
        change("c/four.txt", LoreFileAction::Delete, Section::Unstaged),
        // Staged, then changed again: the change since is not staged.
        change("d/five.txt", LoreFileAction::Keep, Section::Staged),
        change("d/five.txt", LoreFileAction::Keep, Section::Unstaged),
    ]);
    assert_eq!(tree.staged("a/one.txt"), Some(Staged::All));
    assert_eq!(tree.staged("a/b/three.txt"), Some(Staged::No));
    assert_eq!(tree.staged("a/b"), Some(Staged::Partly));
    assert_eq!(tree.staged("a"), Some(Staged::Partly));
    assert_eq!(tree.staged("c"), Some(Staged::No));
    assert_eq!(tree.staged("d"), Some(Staged::No));
    assert_eq!(tree.staged("e"), None);
}

#[test]
fn a_folder_deleted_whole_counts_with_what_it_held() {
    let mut deleted = folder_change("gone", LoreFileAction::Delete);
    deleted.section = Section::Staged;
    let tree = tree_of(&[
        deleted,
        change("gone/x.txt", LoreFileAction::Delete, Section::Unstaged),
    ]);
    assert_eq!(tree.staged("gone"), Some(Staged::Partly));
    assert_eq!(tree.changed_under("gone", false), ["gone/x.txt"]);
    assert_eq!(tree.changed_under("gone", true), ["gone"]);
}

#[test]
fn a_checkbox_takes_the_changes_under_its_path_alone() {
    let tree = tree_of(&[
        change("a/one.txt", LoreFileAction::Keep, Section::Unstaged),
        change("a/b/two.txt", LoreFileAction::Add, Section::Unstaged),
        change("a/staged.txt", LoreFileAction::Keep, Section::Staged),
        change("a/conflict.txt", LoreFileAction::Keep, Section::Unmerged),
        // Shares the folder's name as a prefix, but isn't under it.
        change("ab/three.txt", LoreFileAction::Keep, Section::Unstaged),
    ]);
    assert_eq!(
        sorted(tree.changed_under("a", false)),
        ["a/b/two.txt", "a/one.txt"]
    );
    assert_eq!(tree.changed_under("a", true), ["a/staged.txt"]);
    assert_eq!(tree.changed_under("a/one.txt", false), ["a/one.txt"]);
    assert_eq!(tree.staged("a/conflict.txt"), Some(Staged::All));
}

#[test]
fn ignore_rules_are_appended_from_the_root_and_escaped() {
    let dir = TempDir::new("desktop-ignore-");
    std::fs::create_dir(dir.path().join(".lore")).unwrap();
    // An existing file without a final newline keeps its last rule whole.
    std::fs::write(dir.path().join(".loreignore"), "*.tmp").unwrap();
    add_ignore_rule(dir.path(), IgnoreFile::Shared, "build", true).unwrap();
    add_ignore_rule(dir.path(), IgnoreFile::Shared, "a/[1]*?.txt", false).unwrap();
    add_ignore_rule(dir.path(), IgnoreFile::Shared, r"!#{x,y}\", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".loreignore")).unwrap(),
        r"*.tmp
/build/
/a/\[1\]\*\?.txt
/\!\#\{x,y\}\\
"
    );

    // The instance's own file is made when missing.
    add_ignore_rule(dir.path(), IgnoreFile::Instance, "local.log", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".lore/ignore")).unwrap(),
        "/local.log\n"
    );
}

#[test]
fn all_files_read_the_disk_when_asked_and_not_at_each_status() {
    let dir = working_tree();
    let mut tree = FileTree::default();
    tree.open(dir.path().to_str().unwrap());
    tree.set_all(true);
    std::fs::write(dir.child("new.txt"), b"text").unwrap();
    tree.set_changes(&changes());
    assert!(!shown(&tree).contains(&"new.txt"));
    tree.reread();
    assert!(shown(&tree).contains(&"new.txt"));
}
