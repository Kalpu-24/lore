// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore::interface::LoreFileAction;
use lore_desktop::status::FileRow;
use lore_desktop::status::Progress;
use lore_desktop::status::RemoteState;
use lore_desktop::status::Section;
use lore_desktop::status::StatusMessage;
use lore_desktop::status::StatusModel;
use lore_desktop::status::User;

fn file(path: &str, section: Section) -> StatusMessage {
    StatusMessage::File(FileRow {
        path: path.to_owned(),
        from_path: None,
        action: LoreFileAction::Keep,
        size: 0,
        section,
        folder: false,
        resolved: false,
    })
}

fn paths(model: &StatusModel, section: Section) -> Vec<&str> {
    model
        .files(section)
        .iter()
        .map(|f| f.path.as_str())
        .collect()
}

#[test]
fn section_follows_staged_and_unresolved_flags() {
    assert_eq!(Section::classify(true, false), Section::Staged);
    assert_eq!(Section::classify(true, true), Section::Unmerged);
    assert_eq!(Section::classify(false, false), Section::Unstaged);
    // An unstaged file is listed as not staged whatever its conflict flag says.
    assert_eq!(Section::classify(false, true), Section::Unstaged);
}

#[test]
fn ahead_and_behind_take_precedence_over_reachability() {
    assert_eq!(
        RemoteState::classify(true, true, true, true, true),
        RemoteState::Diverged
    );
    assert_eq!(
        RemoteState::classify(true, true, true, true, false),
        RemoteState::Ahead
    );
    assert_eq!(
        RemoteState::classify(true, true, true, false, true),
        RemoteState::Behind
    );
    // Offline, a branch with local revisions still reads as ahead, as `lore status` says.
    assert_eq!(
        RemoteState::classify(false, false, false, true, false),
        RemoteState::Ahead
    );
}

#[test]
fn remote_state_without_divergence() {
    assert_eq!(
        RemoteState::classify(false, false, false, false, false),
        RemoteState::Unavailable
    );
    assert_eq!(
        RemoteState::classify(true, false, false, false, false),
        RemoteState::Unauthorized
    );
    assert_eq!(
        RemoteState::classify(true, true, false, false, false),
        RemoteState::NoBranch
    );
    assert_eq!(
        RemoteState::classify(true, true, true, false, false),
        RemoteState::InSync
    );
}

#[test]
fn files_go_to_their_section_and_sort_on_completion() {
    let mut model = StatusModel::default();
    model.start();
    model.apply(StatusMessage::Begin);
    for message in [
        file("b", Section::Staged),
        file("c", Section::Unstaged),
        file("a", Section::Staged),
        file("m", Section::Unmerged),
    ] {
        model.apply(message);
    }
    assert!(model.is_running());
    model.apply(StatusMessage::Complete(Ok(())));

    assert_eq!(model.progress, Progress::Done);
    assert_eq!(paths(&model, Section::Staged), ["a", "b"]);
    assert_eq!(paths(&model, Section::Unmerged), ["m"]);
    assert_eq!(paths(&model, Section::Unstaged), ["c"]);
}

/// A model holding `files` from a finished call, each with its section.
fn finished(files: &[(&str, Section)]) -> StatusModel {
    let mut model = StatusModel::default();
    model.start();
    model.apply(StatusMessage::Begin);
    for (path, section) in files {
        model.apply(file(path, *section));
    }
    model.apply(StatusMessage::Complete(Ok(())));
    model
}

#[test]
fn settled_conflicts_are_counted_by_file() {
    let mut model = StatusModel::default();
    model.start();
    model.apply(StatusMessage::Begin);
    // The library marks the folder of a settled file as settled with it.
    for (path, resolved, folder) in [
        ("Dir/z.txt", true, false),
        ("Dir", true, true),
        ("a.txt", false, false),
    ] {
        let StatusMessage::File(row) = file(path, Section::Staged) else {
            panic!("not a file");
        };
        model.apply(StatusMessage::File(FileRow {
            resolved,
            folder,
            ..row
        }));
    }
    model.apply(StatusMessage::Complete(Ok(())));
    let staged = model.files(Section::Staged);
    let settled = model.settled.iter().map(|&place| &staged[place].path);
    assert_eq!(settled.collect::<Vec<_>>(), ["Dir/z.txt"]);
}

#[test]
fn a_change_that_fails_keeps_the_last_status() {
    let mut model = finished(&[("a", Section::Unstaged)]);

    model.start();
    assert_eq!(model.progress, Progress::Running);
    model.apply(StatusMessage::Complete(Err("no instance".to_owned())));

    assert!(matches!(model.progress, Progress::Failed(_)));
    assert_eq!(paths(&model, Section::Unstaged), ["a"]);
}

#[test]
fn progress_shows_while_running_and_clears_when_the_call_ends() {
    for outcome in [Ok(()), Err("offline".to_owned())] {
        let mut model = StatusModel::default();
        model.start();
        model.apply(StatusMessage::Progress(
            "Syncing 1/4 files".to_owned(),
            Some(0.25),
        ));
        assert_eq!(
            model.note,
            Some(("Syncing 1/4 files".to_owned(), Some(0.25)))
        );
        model.apply(StatusMessage::Complete(outcome));
        assert!(model.note.is_none());
    }
}

#[test]
fn the_user_outlives_the_status_read_it_preceded() {
    let mut model = StatusModel::default();
    model.start();
    let ada = User {
        name: "Ada".to_owned(),
        id: "ada-1".to_owned(),
    };
    model.apply(StatusMessage::User(Some(ada.clone())));
    model.apply(StatusMessage::Begin);
    model.apply(StatusMessage::Complete(Ok(())));
    assert_eq!(model.user, Some(ada));

    model.start();
    model.apply(StatusMessage::User(None));
    assert!(model.user.is_none());
}

#[test]
fn only_an_empty_remote_url_is_local_only() {
    let mut model = StatusModel::default();
    // Unread, the remote is not taken to be missing.
    assert!(!model.local_only());
    model.apply(StatusMessage::Remote(Some(String::new())));
    assert!(model.local_only());
    model.apply(StatusMessage::Remote(Some(
        "lore://127.0.0.1:41337".to_owned(),
    )));
    assert!(!model.local_only());
    model.apply(StatusMessage::Remote(None));
    assert!(!model.local_only());
}

#[test]
fn a_status_replaces_the_last_one_once_it_is_read_whole() {
    let mut model = finished(&[("a", Section::Unstaged)]);

    // A read that fails halfway leaves the last status, and nothing of itself.
    model.start();
    model.apply(StatusMessage::Begin);
    model.apply(file("b", Section::Unstaged));
    assert_eq!(paths(&model, Section::Unstaged), ["a"]);
    model.apply(StatusMessage::Complete(Err("offline".to_owned())));
    assert_eq!(paths(&model, Section::Unstaged), ["a"]);

    model.start();
    model.apply(StatusMessage::Begin);
    model.apply(file("c", Section::Staged));
    model.apply(StatusMessage::Complete(Ok(())));
    assert!(model.files(Section::Unstaged).is_empty());
    assert_eq!(paths(&model, Section::Staged), ["c"]);
}
