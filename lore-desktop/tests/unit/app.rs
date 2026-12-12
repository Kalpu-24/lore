// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::time::Duration;
use std::time::Instant;

use eframe::egui;
use lore::interface::LoreFileAction;
use lore_base::test_util::TempDir;
use lore_desktop::app::LoreDesktop;
use lore_desktop::files::read_preview;
use lore_desktop::history::HistoryMessage;
use lore_desktop::history::RevisionRow;
use lore_desktop::instance::View;
use lore_desktop::library::Library;
use lore_desktop::status::FileRow;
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
    tab.tree.set_changes(&[]);
    tab.tree.selected = Some("README.md".to_owned());
    tab.preview = Some(read_preview(&readme));
    for source in [false, true] {
        app.tabs[0].markdown_source = source;
        let (shapes, _) = draw(&mut app, 1);
        assert!(shapes > 0);
    }
    assert_eq!(app.tabs[0].tree.rows.len(), 1);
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
    let mut app = window_with(3);
    let tab = &mut app.tabs[0];
    tab.status.apply(StatusMessage::File(FileRow {
        path: "door.txt".to_owned(),
        from_path: None,
        action: LoreFileAction::Keep,
        size: 1,
        section: Section::Unmerged,
        folder: false,
        resolved: false,
    }));
    let latest = &mut tab.latest;
    latest.start();
    for number in [2, 1] {
        latest.apply(HistoryMessage::Revision(RevisionRow {
            number,
            ..Default::default()
        }));
        latest.apply(HistoryMessage::Message("Fix the door".to_owned()));
    }
    latest.apply(HistoryMessage::Complete(Ok(())));
    for view in [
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
