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
use lore_desktop::conflict::Side;
use lore_desktop::files::read_preview;
use lore_desktop::history::Count;
use lore_desktop::history::HistoryMessage;
use lore_desktop::history::RevisionRow;
use lore_desktop::instance::Instance;
use lore_desktop::instance::OpenFile;
use lore_desktop::instance::View;
use lore_desktop::instance::Wanted;
use lore_desktop::library::Library;
use lore_desktop::status::FileRow;
use lore_desktop::status::Progress;
use lore_desktop::status::RemoteState;
use lore_desktop::status::RevisionSummary;
use lore_desktop::status::Section;
use lore_desktop::status::StatusMessage;
use lore_desktop::worker::Change;

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_owned()).collect()
}

/// A window whose one tab's status holds `rows` unstaged files.
fn window_with(rows: usize) -> LoreDesktop {
    window_at("instance", rows)
}

/// A window on the instance at `path`, as [`window_with`] gives.
fn window_at(path: &str, rows: usize) -> LoreDesktop {
    let mut app = LoreDesktop::new(paths(&[path]), None);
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

    // A path given again, ending in a separator or not, opens once.
    let app = LoreDesktop::new(paths(&["/w/a", "/w/b", "/w/a/"]), Some("/w/b/".to_owned()));
    assert_eq!(titles(&app), ["a", "b"]);
    assert_eq!(app.active, 1);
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
fn home_draws_all_the_files_and_a_markdown_preview() {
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
    tab.tree.open(&root);
    tab.tree.set_all(true);
    tab.open = Some(OpenFile {
        path: "README.md".to_owned(),
        preview: read_preview(&readme),
        written: None,
    });
    for source in [false, true] {
        app.tabs[0].markdown_source = source;
        let (shapes, _) = draw(&mut app, 1);
        assert!(shapes > 0);
    }
    assert_eq!(app.tabs[0].tree.rows.len(), 1);
}

#[test]
fn the_repository_menu_switches_without_opening_one_twice() {
    // The instances read their folders' status as they come into view.
    let dir = TempDir::new("desktop-menu-");
    let (a, b) = (dir.child("a"), dir.child("b"));
    let [a, b] = [a.to_str().unwrap(), b.to_str().unwrap()].map(str::to_owned);
    let mut app = LoreDesktop::new(vec![a.clone(), b.clone()], Some(a.clone()));
    app.tabs[0].wanted = Some(Wanted::Repository(b.clone()));
    draw(&mut app, 1);
    assert_eq!(app.active, 1);

    // All repositories leaves the open ones open.
    app.tabs[1].wanted = Some(Wanted::Home);
    draw(&mut app, 1);
    assert_eq!(titles(&app), ["a", "b", "Home"]);
    assert_eq!(app.active, 2);
    assert_eq!(app.open_paths(), [a.clone(), b]);

    // Opening one already open from there shows it, rather than a second of it.
    let others = [&app.tabs[..2], &[][..]];
    assert_eq!(
        lore_desktop::instance::already_open(others, &format!("{a}/")),
        Some(a.as_str())
    );
    assert_eq!(lore_desktop::instance::already_open(others, "c"), None);
    // A create or clone into its path is left to finish first.
    app.tabs[2] = lore_desktop::instance::Instance::new(format!("{a}/"));
    app.tabs[2].opened = false;
    assert!(!app.keep_one_per_path());
    app.tabs[2].opened = true;
    assert!(app.keep_one_per_path());
    assert_eq!(titles(&app), ["a", "b"]);
    assert_eq!(app.active, 0);
    assert!(!app.keep_one_per_path());

    app.tabs[0].wanted = Some(Wanted::Close);
    draw(&mut app, 1);
    assert_eq!(titles(&app), ["b"]);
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

/// This many commits, with none left unread.
fn count(read: usize) -> Count {
    Count { read, more: false }
}

/// A tab on `feature`, at its latest revision, with `main` beside it: `main` is a, b and c, and
/// `feature` left it at b, where the history read of it starts unless `whole`.
fn tab_on_feature(whole: bool) -> Instance {
    tab_on_feature_at("instance", whole)
}

/// A tab on the instance at `path`, as [`tab_on_feature`] gives.
fn tab_on_feature_at(path: &str, whole: bool) -> Instance {
    let mut tab = Instance::new(path.to_owned());
    tab.status.revision = Some(RevisionSummary {
        repository: String::new(),
        branch: "feature".to_owned(),
        revision_number: 4,
        revision: "y".to_owned(),
        local: "y".to_owned(),
        pushed: None,
        remote: RemoteState::NoBranch,
        pending_merge: None,
    });
    let row = |revision: &str, parents: &[&str], branch: &str| RevisionRow {
        revision: revision.to_owned(),
        parents: paths(parents),
        branch: branch.to_owned(),
        ..Default::default()
    };
    let mut rows = vec![
        row("y", &["x"], "feature-id"),
        row("x", &["b"], "feature-id"),
        row("c", &["b"], "main-id"),
    ];
    if whole {
        rows.push(row("b", &["a"], "main-id"));
        rows.push(row("a", &[], "main-id"));
    }
    tab.history.list(rows);
    tab.branches.start();
    for (name, latest, point) in [("main", "c", ""), ("feature", "y", "b")] {
        tab.branches.apply(BranchMessage::Branch(BranchRow {
            name: name.to_owned(),
            id: format!("{name}-id"),
            current: name == "feature",
            default: name == "main",
            local: Some(latest.to_owned()),
            point: point.to_owned(),
            ..Default::default()
        }));
    }
    tab.branches.apply(BranchMessage::Complete(Ok(())));
    tab.relist();
    tab
}

#[test]
fn a_branch_the_remote_lacks_has_only_its_own_commits_to_push() {
    let mut tab = tab_on_feature(true);
    assert_eq!(tab.lists.to_push, count(2));
    assert_eq!(
        tab.lists.unpushed,
        HashSet::from(["x", "y"].map(String::from))
    );

    // One with no commit of its own yet is where it started, on main.
    for row in &mut tab.branches.rows {
        row.local = Some(if row.default { "c" } else { "b" }.to_owned());
    }
    let revision = tab.status.revision.as_mut().unwrap();
    revision.local = "b".to_owned();
    revision.revision = "b".to_owned();
    tab.relist();
    assert_eq!(tab.lists.to_push, count(0));
}

#[test]
fn a_branch_is_compared_only_where_it_was_read_back_to_the_default_one() {
    let apart = tab_on_feature(true).lists.apart.remove("feature");
    assert_eq!(apart, Some((paths(&["y", "x"]), count(1))));
    // main may hold its commits by a merge older than those read.
    assert!(tab_on_feature(false).lists.apart.is_empty());
}

#[test]
fn the_history_is_read_from_the_branchs_latest_at_an_older_version_too() {
    let mut tab = tab_on_feature(true);
    tab.status.revision.as_mut().unwrap().revision = "x".to_owned();
    assert_eq!(tab.history_start(), "y");
    // A new repository's branch has no revision yet.
    tab.status.revision.as_mut().unwrap().local = "0".repeat(64);
    assert_eq!(tab.history_start(), "");
}

#[test]
fn going_to_a_version_names_the_branch_it_moves_to() {
    let tab = tab_on_feature(true);
    let going = |revision: &str| tab.going_to(tab.revision(revision).unwrap());
    assert_eq!(going("x"), Some(Change::Sync("x".to_owned())));
    // Where the branch starts is on it too.
    assert_eq!(going("b"), Some(Change::Sync("b".to_owned())));
    // feature holds a, but the library goes to it on main.
    let main = Change::Switch {
        branch: "main".to_owned(),
        revision: "a".to_owned(),
    };
    assert_eq!(going("a"), Some(main));
}

#[test]
fn a_switch_counts_before_the_branches_are_listed_again() {
    let mut tab = tab_on_feature(true);
    // The instance went from feature to main, and the list still marks feature as current.
    let revision = tab.status.revision.as_mut().unwrap();
    revision.branch = "main".to_owned();
    revision.revision = "c".to_owned();
    revision.local = "c".to_owned();
    tab.relist();
    assert_eq!(tab.lists.to_push, count(3));
    let there = Change::Switch {
        branch: "feature".to_owned(),
        revision: "x".to_owned(),
    };
    let going = |revision: &str| tab.going_to(tab.revision(revision).unwrap());
    assert_eq!(going("x"), Some(there));
    assert_eq!(going("a"), Some(Change::Sync("a".to_owned())));

    // Of a branch just created, where it left the others isn't known yet.
    tab.status.revision.as_mut().unwrap().branch = "new".to_owned();
    tab.relist();
    assert_eq!(tab.lists.to_push, count(0));
}

#[test]
fn a_commit_just_made_leaves_the_lists_as_they_were_until_it_is_read() {
    let ctx = egui::Context::default();
    let mut tab = tab_on_feature(true);
    let latest = |tab: &Instance| -> Vec<String> {
        let rows = tab.lists.latest.rows.iter();
        rows.map(|&at| tab.history.revisions[at].revision.clone())
            .collect()
    };
    assert_eq!(latest(&tab), ["y", "x", "b", "a"]);

    let revision = tab.status.revision.as_mut().unwrap();
    revision.revision = "z".to_owned();
    revision.local = "z".to_owned();
    tab.status_read(&ctx, true);
    // It is read whoever made it: another program's commit asks for no reload.
    assert!(!tab.reloads);
    assert_eq!(tab.branches.progress, Progress::Running);
    assert_eq!(latest(&tab), ["y", "x", "b", "a"]);
    assert_eq!(tab.lists.to_push, count(2));

    // The current branch is read, and others are still to be.
    let mut read = tab_on_feature(true);
    let part = &mut read.history;
    part.add(vec![RevisionRow {
        revision: "z".to_owned(),
        parents: paths(&["y"]),
        branch: "feature-id".to_owned(),
        ..Default::default()
    }]);
    let held = part.revisions.drain(..).filter(|row| row.revision != "c");
    tab.reading.part.list(held.collect());
    tab.reading.left = 1;
    tab.history_part_read(&ctx);
    assert!(tab.reading.messages.is_some());
    assert_eq!(latest(&tab), ["z", "y", "x", "b", "a"]);
    assert_eq!(tab.lists.to_push, count(3));
    assert!(tab.history.position("c").is_some());
}

#[test]
fn a_push_and_a_commit_follow_the_branch_at_an_older_version() {
    let mut tab = tab_on_feature(true);
    assert!(tab.at_latest());
    tab.status.revision.as_mut().unwrap().revision = "x".to_owned();
    // The library would push up to x for a push without a name, and takes no commit on it.
    assert_eq!(tab.push(), Change::Push("feature".to_owned()));
    assert!(!tab.at_latest());
}

#[test]
fn a_commit_clears_its_own_message_and_not_the_next_ones() {
    let ctx = egui::Context::default();
    let mut tab = tab_on_feature(true);
    tab.commit_message = "Fix the door".to_owned();
    for (committing, left) in [
        ("Merge art into main", "Fix the door"),
        ("Fix the door", ""),
    ] {
        tab.committing = Some(committing.to_owned());
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(StatusMessage::Begin).unwrap();
        tab.messages = Some(receiver);
        tab.drain_messages(&ctx, &Library::default());
        assert_eq!(tab.commit_message, left);
    }
}

#[test]
fn a_switch_waits_for_a_merge_and_for_staged_files() {
    let mut tab = tab_on_feature(true);
    assert_eq!(tab.switch_off(), None);
    // Nothing is staged while every file is in conflict, and the library refuses all the same.
    in_conflict(&mut tab, &["a.txt"]);
    assert!(tab.switch_off().is_some());
}

#[test]
fn escape_closes_a_dialog_before_the_filter_under_it() {
    let mut app = window_with(3);
    let tab = &mut app.tabs[0];
    tab.tree_filter = Some("Level".to_owned());
    tab.pending_confirm = Some(Change::AbortMerge);
    let ctx = egui::Context::default();
    lore_desktop::theme::apply(&ctx);
    let frame = |app: &mut LoreDesktop, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 640.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).textures_delta.clear();
    };
    let escape = |pressed| egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    for (dialog, filter) in [(false, true), (false, false)] {
        frame(&mut app, Vec::new());
        frame(&mut app, Vec::new());
        frame(&mut app, vec![escape(true)]);
        frame(&mut app, vec![escape(false)]);
        assert_eq!(app.tabs[0].pending_confirm.is_some(), dialog);
        assert_eq!(app.tabs[0].tree_filter.is_some(), filter);
    }
}

/// Draws a frame of `app` in `ctx`, with `key` and `modifiers` pressed and let go in it when
/// given.
fn frame_with_key(
    ctx: &egui::Context,
    app: &mut LoreDesktop,
    key: Option<(egui::Key, egui::Modifiers)>,
) {
    let events = key.map_or_else(Vec::new, |(key, modifiers)| {
        [true, false]
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .to_vec()
    });
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(960.0, 640.0),
        )),
        events,
        ..Default::default()
    };
    ctx.run_ui(input, |ui| app.show(ui)).textures_delta.clear();
}

#[test]
fn the_search_shortcut_waits_for_a_dialog_to_close() {
    let mut app = window_with(3);
    app.tabs[0].pending_confirm = Some(Change::AbortMerge);
    let ctx = egui::Context::default();
    lore_desktop::theme::apply(&ctx);
    let find = Some((egui::Key::P, egui::Modifiers::COMMAND));
    frame_with_key(&ctx, &mut app, None);
    frame_with_key(&ctx, &mut app, find);
    assert!(app.tabs[0].finder.is_none());
    app.tabs[0].pending_confirm = None;
    frame_with_key(&ctx, &mut app, None);
    frame_with_key(&ctx, &mut app, find);
    assert!(app.tabs[0].finder.is_some());
}

#[test]
fn f5_refreshes_once_no_dialog_is_open() {
    let dir = TempDir::new("desktop-f5-");
    let mut app = window_at(dir.path().to_str().unwrap(), 3);
    app.tabs[0].pending_confirm = Some(Change::AbortMerge);
    let ctx = egui::Context::default();
    lore_desktop::theme::apply(&ctx);
    let refresh = Some((egui::Key::F5, egui::Modifiers::NONE));
    frame_with_key(&ctx, &mut app, None);
    frame_with_key(&ctx, &mut app, refresh);
    assert!(!app.tabs[0].status.is_running());
    app.tabs[0].pending_confirm = None;
    frame_with_key(&ctx, &mut app, None);
    frame_with_key(&ctx, &mut app, refresh);
    assert!(app.tabs[0].status.is_running());
}

#[test]
fn a_file_found_opens_among_all_files_and_stays_open_while_on_disk() {
    let dir = TempDir::new("desktop-show-file-");
    std::fs::create_dir(dir.child("a")).unwrap();
    std::fs::write(dir.child("a/b.txt"), "text").unwrap();
    std::fs::write(dir.child("top.txt"), "text").unwrap();
    let root = dir.path().to_str().unwrap().to_owned();
    let mut tab = Instance::new(root.clone());
    tab.tree.open(&root);
    let ctx = egui::Context::default();

    tab.show_file(&ctx, "a/b.txt");
    assert!(tab.tree.all());
    let rows: Vec<_> = tab.tree.rows.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(rows, ["a", "a/b.txt", "top.txt"]);
    assert_eq!(
        tab.open.as_ref().map(|file| file.path.as_str()),
        Some("a/b.txt")
    );

    // Unchanged, it stays open while all the files are shown and it is on disk.
    tab.reread_open(&ctx);
    assert!(tab.open.is_some());
    std::fs::remove_file(dir.child("a/b.txt")).unwrap();
    tab.reread_open(&ctx);
    assert!(tab.open.is_none());
}

#[test]
fn files_changed_here_are_not_settled_as_they_are_on_disk() {
    let dir = TempDir::new("desktop-as-they-are-");
    let marked_up = "<<<<<<< ours\nred\n=======\nblue\n>>>>>>> theirs\n";
    std::fs::write(dir.child("a.txt"), marked_up).unwrap();
    let mut tab = tab_on_feature(true);
    tab.tree.open(dir.path().to_str().unwrap());
    in_conflict(&mut tab, &["a.txt"]);
    tab.open_conflict("a.txt");
    tab.conflict.as_mut().unwrap().take(0, Side::Current);
    // Another program took the markers out meanwhile.
    std::fs::write(dir.child("a.txt"), "blue\n").unwrap();
    tab.settle_as_they_are(&egui::Context::default());
    assert!(tab.status.warning.is_some());
    assert!(!tab.status.is_running());
}

#[test]
fn keeping_your_side_of_a_sync_takes_what_the_library_calls_theirs() {
    let mut tab = tab_on_feature(true);
    let files = || paths(&["a.txt"]);
    let revision = tab.status.revision.as_mut().unwrap();
    revision.pending_merge = Some("c".to_owned());
    assert_eq!(tab.keep(true, files()), Change::KeepMine(files()));
    assert_eq!(tab.keep(false, files()), Change::KeepTheirs(files()));

    // A sync merges the instance's revision into the remote's.
    let revision = tab.status.revision.as_mut().unwrap();
    revision.pending_merge = Some("y".to_owned());
    assert!(tab.syncing());
    assert_eq!(tab.keep(true, files()), Change::KeepTheirs(files()));
    assert_eq!(tab.keep(false, files()), Change::KeepMine(files()));
}

/// Gives `tab` a status whose files in conflict are at `files`.
fn in_conflict(tab: &mut Instance, files: &[&str]) {
    let revision = tab.status.revision.clone().unwrap();
    tab.status.start();
    tab.status.apply(StatusMessage::Begin);
    tab.status.apply(StatusMessage::Revision(RevisionSummary {
        pending_merge: (!files.is_empty()).then(|| "c".to_owned()),
        ..revision
    }));
    for path in files {
        tab.status.apply(StatusMessage::File(FileRow {
            path: (*path).to_owned(),
            from_path: None,
            action: LoreFileAction::Keep,
            size: 1,
            section: Section::Unmerged,
            folder: false,
            resolved: false,
        }));
    }
    tab.status.apply(StatusMessage::Complete(Ok(())));
}

#[test]
fn what_is_settled_of_a_file_lasts_as_long_as_its_merge() {
    let dir = TempDir::new("desktop-merge-");
    let marked_up = "<<<<<<< ours\nred\n=======\nblue\n>>>>>>> theirs\n";
    for name in ["a.txt", "b.txt"] {
        std::fs::write(dir.child(name), marked_up).unwrap();
    }
    let mut tab = tab_on_feature(true);
    tab.tree.open(dir.path().to_str().unwrap());
    in_conflict(&mut tab, &["a.txt", "b.txt"]);
    tab.follow_merge(true);
    assert_eq!(tab.view, View::Conflicts);
    tab.conflict.as_mut().unwrap().take(0, Side::Current);

    // Another file opened meanwhile leaves the first one as it was.
    tab.open_conflict("b.txt");
    assert_eq!(tab.conflict.as_ref().unwrap().remaining(), 1);
    tab.open_conflict("a.txt");
    assert_eq!(tab.conflict.as_ref().unwrap().remaining(), 0);

    // The merge is cancelled from another page, and the next one conflicts in the same file.
    tab.view = View::Home;
    in_conflict(&mut tab, &[]);
    tab.follow_merge(false);
    assert!(tab.conflict.is_none() && tab.set_aside.is_empty());
    in_conflict(&mut tab, &["a.txt"]);
    tab.follow_merge(true);
    assert_eq!(tab.conflict.as_ref().unwrap().remaining(), 1);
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
    tab.conflict = Some(ConflictEditor::open(dir.path(), "door.txt", false));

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
    assert_eq!(tab.lists.to_sync.to_string(), "0");
    assert_eq!(tab.lists.apart.get("art"), Some(&(Vec::new(), count(1))));

    // Back at an older version, the branch's own commits are there to sync to.
    tab.status.revision.as_mut().unwrap().revision = "base".to_owned();
    tab.relist();
    assert_eq!(tab.lists.to_sync, count(1));

    for view in [
        View::Home,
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

#[test]
fn auto_sync_pushes_and_syncs_but_leaves_a_merge_to_the_user() {
    use lore_desktop::instance::auto_sync::Step;
    use lore_desktop::instance::auto_sync::next_step;
    assert_eq!(next_step(RemoteState::Ahead, false, true), Step::Push);
    assert_eq!(next_step(RemoteState::NoBranch, true, false), Step::Push);
    assert_eq!(next_step(RemoteState::Behind, false, true), Step::Sync);
    // Ticked files, or an older version gone to, wait for the user.
    for (staged, at_latest) in [(true, true), (false, false)] {
        assert!(matches!(
            next_step(RemoteState::Behind, staged, at_latest),
            Step::Wait(_)
        ));
    }
    assert!(matches!(
        next_step(RemoteState::Diverged, false, true),
        Step::Wait(_)
    ));
    for remote in [
        RemoteState::InSync,
        RemoteState::Unavailable,
        RemoteState::Unauthorized,
    ] {
        assert_eq!(next_step(remote, false, true), Step::Nothing);
    }
}

/// A tab opened at `path` on a branch that stands `remote` against its remote.
fn tab_standing(path: &str, remote: RemoteState) -> Instance {
    let mut tab = tab_on_feature_at(path, true);
    tab.opened = true;
    tab.status.remote_url = Some("lore://localhost".to_owned());
    tab.status.revision.as_mut().unwrap().remote = remote;
    tab
}

#[test]
fn auto_sync_acts_once_for_how_the_instance_stands_unless_paused() {
    // The pushes and syncs it starts run on an empty folder, and fail there.
    let dir = TempDir::new("desktop-auto-sync-");
    let path = dir.path().to_str().unwrap();
    let ctx = egui::Context::default();
    let mut paused = Library::default();
    paused.paused.insert(path.to_owned());
    let mut tab = tab_standing(path, RemoteState::Ahead);
    tab.auto_sync(&ctx, &paused);
    assert!(!tab.status.is_running());
    tab.auto_sync(&ctx, &Library::default());
    assert!(tab.status.is_running());
    assert!(tab.auto.running);

    // A merge waits for the user, with the reason, and is not asked again while nothing changes.
    let mut tab = tab_standing(path, RemoteState::Diverged);
    tab.auto_sync(&ctx, &Library::default());
    assert!(!tab.status.is_running());
    assert!(tab.auto.waiting.is_some());
    tab.auto.waiting = None;
    tab.auto_sync(&ctx, &Library::default());
    assert!(tab.auto.waiting.is_none());

    // What a change it started failed at is its reason to wait, rather than a problem shown.
    let mut tab = tab_standing(path, RemoteState::Behind);
    tab.auto_sync(&ctx, &Library::default());
    tab.status.apply(StatusMessage::Complete(Err(
        "Local modifications prevent synchronization".into(),
    )));
    tab.auto_sync_finished();
    assert!(tab.status.problem().is_none());
    assert_eq!(
        tab.auto.waiting.as_deref(),
        Some("Local modifications prevent synchronization")
    );
}

/// Gives the `tab` a status that lists the file at `path` in `section` alone, at the same revision.
fn list_one(tab: &mut Instance, path: &str, section: Section) {
    let revision = tab.status.revision.clone();
    tab.status.start();
    tab.status.apply(StatusMessage::Begin);
    tab.status.apply(StatusMessage::File(FileRow {
        path: path.to_owned(),
        from_path: None,
        action: LoreFileAction::Keep,
        size: 1,
        section,
        folder: false,
        resolved: false,
    }));
    tab.status.apply(StatusMessage::Complete(Ok(())));
    tab.status.revision = revision;
}

#[test]
fn auto_sync_holds_off_during_a_merge_on_a_local_repository_and_before_one_opens() {
    let dir = TempDir::new("desktop-auto-sync-gates-");
    let path = dir.path().to_str().unwrap();
    let ctx = egui::Context::default();
    let library = Library::default();
    let mut merging = tab_standing(path, RemoteState::Ahead);
    merging.status.revision.as_mut().unwrap().pending_merge = Some("x".to_owned());
    let mut local = tab_standing(path, RemoteState::Ahead);
    local.status.remote_url = Some(String::new());
    let mut cloning = tab_standing(path, RemoteState::Ahead);
    cloning.opened = false;
    for mut tab in [merging, local, cloning] {
        tab.auto_sync(&ctx, &library);
        assert!(!tab.status.is_running());
    }
}

#[test]
fn auto_sync_starts_once_the_ticked_files_are_unticked() {
    let dir = TempDir::new("desktop-auto-sync-untick-");
    let path = dir.path().to_str().unwrap();
    let ctx = egui::Context::default();
    let mut tab = tab_standing(path, RemoteState::Behind);
    list_one(&mut tab, "a.txt", Section::Staged);
    tab.auto_sync(&ctx, &Library::default());
    assert!(!tab.status.is_running());
    assert!(tab.auto.waiting.is_some());
    // The same file, unticked, leaves the count of changes as it was.
    list_one(&mut tab, "a.txt", Section::Unstaged);
    tab.auto_sync(&ctx, &Library::default());
    assert!(tab.status.is_running());
}

#[test]
fn auto_sync_leaves_an_older_version_gone_to_where_it_is() {
    let dir = TempDir::new("desktop-auto-sync-older-");
    let path = dir.path().to_str().unwrap();
    let ctx = egui::Context::default();
    let mut tab = tab_standing(path, RemoteState::Behind);
    tab.status.revision.as_mut().unwrap().revision = "x".to_owned();
    tab.auto_sync(&ctx, &Library::default());
    assert!(!tab.status.is_running());
    assert!(tab.auto.waiting.is_some());
}

#[test]
fn auto_sync_tries_a_failed_push_again_once_the_remote_is_back_or_at_a_focus() {
    let dir = TempDir::new("desktop-auto-sync-retry-");
    let path = dir.path().to_str().unwrap();
    let ctx = egui::Context::default();
    let failed_push = || {
        let mut tab = tab_standing(path, RemoteState::Ahead);
        tab.auto_sync(&ctx, &Library::default());
        tab.status
            .apply(StatusMessage::Complete(Err("The remote is away".into())));
        tab.auto_sync_finished();
        tab.auto_sync(&ctx, &Library::default());
        assert!(!tab.status.is_running());
        tab
    };

    // The remote away, then back, at the same standing.
    let mut tab = failed_push();
    let remote = |tab: &mut Instance, remote| tab.status.revision.as_mut().unwrap().remote = remote;
    remote(&mut tab, RemoteState::Unavailable);
    tab.auto_sync(&ctx, &Library::default());
    remote(&mut tab, RemoteState::Ahead);
    tab.auto_sync(&ctx, &Library::default());
    assert!(tab.status.is_running());

    // The window gaining focus.
    let mut tab = failed_push();
    tab.focused(false);
    tab.auto_sync(&ctx, &Library::default());
    assert!(tab.status.is_running());
}
