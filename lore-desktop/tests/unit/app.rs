// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::collections::HashSet;
use std::time::Duration;
use std::time::Instant;

use eframe::egui;
use lore::interface::LoreFileAction;
use lore_base::test_util::TempDir;
use lore_desktop::app::LoreDesktop;
use lore_desktop::branches::BranchMessage;
use lore_desktop::branches::BranchRow;
use lore_desktop::conflict::ConflictEditor;
use lore_desktop::files::read_preview;
use lore_desktop::history::HistoryMessage;
use lore_desktop::history::RevisionRow;
use lore_desktop::instance::OpenFile;
use lore_desktop::instance::View;
use lore_desktop::library::Library;
use lore_desktop::status::FileRow;
use lore_desktop::status::RemoteState;
use lore_desktop::status::RevisionSummary;
use lore_desktop::status::Section;
use lore_desktop::status::StatusMessage;

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_owned()).collect()
}

/// A window whose one tab's status holds `rows` unstaged files.
fn window_with(rows: usize) -> LoreDesktop {
    let mut app = LoreDesktop::new(paths(&["instance"]), None);
    let status = &mut app.tabs[0].status;
    status.start();
    status.apply(StatusMessage::Begin);
    for i in 0..rows {
        status.apply(StatusMessage::File(FileRow {
            path: format!("Content/Maps/Level{i:07}.umap"),
            from_path: None,
            action: LoreFileAction::Keep,
            size: 1 << 20,
            section: Section::Unstaged,
            folder: false,
            resolved: false,
        }));
    }
    status.apply(StatusMessage::Complete(Ok(())));
    let tab = &mut app.tabs[0];
    tab.tree.set_changes(tab.status.files(Section::Unstaged));
    app
}

fn titles(app: &LoreDesktop) -> Vec<String> {
    app.tabs.iter().map(|tab| tab.title()).collect()
}

#[test]
fn remembered_instances_open_as_tabs_with_the_opened_one_active() {
    let app = LoreDesktop::new(paths(&["/w/a", "", "/w/b"]), Some("/w/b".to_owned()));
    assert_eq!(titles(&app), ["a", "b"]);
    assert_eq!(app.active, 1);

    let app = LoreDesktop::new(paths(&["/w/a"]), Some("/w/c/".to_owned()));
    assert_eq!(titles(&app), ["a", "c"]);
    assert_eq!(app.active, 1);
    assert_eq!(app.open_paths(), ["/w/a", "/w/c/"]);
}

#[test]
fn no_instances_open_one_empty_tab_and_none_is_remembered() {
    let app = LoreDesktop::new(Vec::new(), None);
    assert_eq!(titles(&app), ["Home"]);
    assert!(app.open_paths().is_empty());
}

#[test]
fn closing_a_tab_keeps_the_active_one_in_view() {
    let mut app = LoreDesktop::new(paths(&["a", "b", "c"]), Some("c".to_owned()));
    // Closing a tab before the active one keeps the same tab active.
    app.close(0);
    assert_eq!(titles(&app), ["b", "c"]);
    assert_eq!(app.active, 1);
    // Closing the active last tab moves to the one before it.
    app.close(1);
    assert_eq!(titles(&app), ["b"]);
    assert_eq!(app.active, 0);
    // Closing the only tab leaves an empty one.
    app.close(0);
    assert_eq!(titles(&app), ["Home"]);
    assert_eq!(app.active, 0);
}

#[test]
fn focus_scans_the_open_tab_in_view_alone() {
    let mut app = LoreDesktop::new(paths(&["a", "b", ""]), Some("a".to_owned()));
    app.tabs
        .push(lore_desktop::instance::Instance::new(String::new()));
    for (index, tab) in app.tabs.iter_mut().enumerate() {
        tab.focused(index == 0);
    }
    assert!(app.tabs[0].scan_pending);
    assert!(!app.tabs[1].scan_pending);
    // A tab with no repository yet has nothing to scan.
    let last = app.tabs.len() - 1;
    app.tabs[last].focused(true);
    assert!(!app.tabs[last].scan_pending);
}

/// Draws `frames` frames of a 960 × 640 window, and returns the shapes the last one drew and the
/// mean time of a frame.
fn draw(app: &mut LoreDesktop, frames: u32) -> (usize, Duration) {
    let ctx = egui::Context::default();
    lore_desktop::theme::apply(&ctx);
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(960.0, 640.0),
        )),
        ..Default::default()
    };
    let mut frame = || {
        let mut output = ctx.run_ui(input(), |ui| app.show(ui));
        // No renderer takes the font atlas here.
        output.textures_delta.clear();
        output.shapes.len()
    };
    // The first frames lay out fonts and sizes; time only the frames after.
    frame();
    frame();
    let start = Instant::now();
    let mut shapes = 0;
    for _ in 0..frames {
        shapes = frame();
    }
    (shapes, start.elapsed() / frames)
}

#[test]
fn an_empty_tab_draws_the_home_page_with_the_library() {
    let mut library = Library::default();
    library.opened("/w/game");
    library
        .add_remote("Team", "lores://lore.example.com")
        .unwrap();
    let mut app = LoreDesktop::new(Vec::new(), None).with_library(library);
    let (shapes, _) = draw(&mut app, 1);
    assert!(shapes > 0);
    // Drawing the page neither opens a repository nor forgets one.
    assert!(app.open_paths().is_empty());
    assert_eq!(app.library.recent, ["/w/game"]);
}

#[test]
fn the_files_view_draws_its_tree_and_a_markdown_preview() {
    let dir = TempDir::new("desktop-files-view-");
    let readme = dir.child("README.md");
    std::fs::write(
        &readme,
        "# Title\n\n- item\n```\ncode\n```\n> quote\ntext\n",
    )
    .unwrap();
    let root = dir.path().to_str().unwrap().to_owned();
    let mut app = LoreDesktop::new(vec![root.clone()], None);
    let tab = &mut app.tabs[0];
    tab.view = View::Files;
    tab.tree.open(&root);
    tab.browser.show(&tab.tree, "");
    tab.browsed = Some(OpenFile {
        path: "README.md".to_owned(),
        preview: read_preview(&readme),
        written: None,
    });
    for source in [false, true] {
        app.tabs[0].markdown_source = source;
        let (shapes, _) = draw(&mut app, 1);
        assert!(shapes > 0);
    }
    assert_eq!(app.tabs[0].browser.entries.len(), 1);
}

#[test]
fn status_draws_only_the_rows_in_view() {
    let (small_shapes, small_time) = draw(&mut window_with(100), 20);
    let (large_shapes, large_time) = draw(&mut window_with(1_000_000), 20);
    eprintln!(
        "100 rows: {small_shapes} shapes, {small_time:?}/frame; \
         1,000,000 rows: {large_shapes} shapes, {large_time:?}/frame"
    );
    // Both fill the window, so a frame draws the same rows whatever the status holds.
    assert!(
        large_shapes <= small_shapes + 16,
        "{large_shapes} shapes for 1M rows against {small_shapes} for 100"
    );
}

#[test]
fn every_view_draws_with_a_merge_in_conflict_and_commits_to_list() {
    let dir = TempDir::new("desktop-views-");
    let marked_up = "top\n<<<<<<< ours\nred\n=======\nblue\n>>>>>>> theirs\nbottom\n";
    std::fs::write(dir.child("door.txt"), marked_up).unwrap();
    let root = dir.path().to_str().unwrap().to_owned();
    let mut app = LoreDesktop::new(vec![root.clone()], None);
    let tab = &mut app.tabs[0];
    let status = &mut tab.status;
    status.start();
    status.apply(StatusMessage::Begin);
    status.apply(StatusMessage::Revision(RevisionSummary {
        repository: String::new(),
        branch: "main".to_owned(),
        revision_number: 3,
        revision: "merge".to_owned(),
        local: "merge".to_owned(),
        pushed: Some("base".to_owned()),
        remote: RemoteState::Ahead,
        pending_merge: Some("art".to_owned()),
    }));
    for (path, section) in [
        ("door.txt", Section::Unmerged),
        ("Maps/a.umap", Section::Staged),
        ("b.txt", Section::Unstaged),
    ] {
        status.apply(StatusMessage::File(FileRow {
            path: path.to_owned(),
            from_path: None,
            action: LoreFileAction::Keep,
            size: 1,
            section,
            folder: false,
            resolved: false,
        }));
    }
    status.apply(StatusMessage::Complete(Ok(())));
    tab.tree.open(&root);
    tab.tree.set_changes(
        Section::ALL
            .into_iter()
            .flat_map(|section| tab.status.files(section)),
    );
    tab.conflict = Some(ConflictEditor::open(dir.path(), "door.txt"));

    // A merge of `art`, which left `main` at `base`.
    tab.history.start();
    for (revision, parents, branch) in [
        ("merge", &["base", "art"] as &[&str], "main-id"),
        ("art", &["base"], "art-id"),
        ("base", &[], "main-id"),
    ] {
        tab.history.apply(HistoryMessage::Revision(RevisionRow {
            revision: revision.to_owned(),
            parents: paths(parents),
            branch: branch.to_owned(),
            ..Default::default()
        }));
        tab.history
            .apply(HistoryMessage::Message("Fix the door".to_owned()));
    }
    tab.history.apply(HistoryMessage::Complete(Ok(())));
    tab.branches.start();
    for (name, latest) in [("main", "merge"), ("art", "art")] {
        tab.branches.apply(BranchMessage::Branch(BranchRow {
            name: name.to_owned(),
            id: format!("{name}-id"),
            current: name == "main",
            default: name == "main",
            local: Some(latest.to_owned()),
            ..Default::default()
        }));
    }
    tab.branches.apply(BranchMessage::Complete(Ok(())));
    tab.relist();
    assert_eq!(tab.lists.latest.rows, [0, 1, 2]);
    // The commit merged in is the remote's to get too, but the branch's own line counts.
    assert_eq!(tab.lists.unpushed, HashSet::from(["merge".to_owned()]));
    assert_eq!(tab.lists.to_sync, 0);
    assert_eq!(tab.lists.apart.get("art"), Some(&(0, 1)));

    // Back at an older version, the branch's own commits are there to sync to.
    tab.status.revision.as_mut().unwrap().revision = "base".to_owned();
    tab.relist();
    assert_eq!(tab.lists.to_sync, 1);

    for view in [
        View::Home,
        View::Files,
        View::History,
        View::Branches,
        View::Locks,
        View::Conflicts,
    ] {
        app.tabs[0].view = view;
        let (shapes, _) = draw(&mut app, 1);
        assert!(shapes > 0, "{view:?}");
    }
}
