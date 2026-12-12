// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::path::Path;

use lore::remote::command::LoreCommand;
use lore_base::test_util::TempDir;
use lore_desktop::status::Section;
use lore_desktop::status::StatusModel;
use lore_desktop::worker::Change;
use lore_desktop::worker::StatusRequest;
use lore_desktop::worker::change_command;
use lore_desktop::worker::spawn_status;
use lore_desktop::worker::start_revision;
use lore_desktop::worker::view_file;

fn stage_paths(command: Option<LoreCommand>) -> Vec<String> {
    let Some(LoreCommand::FileStage(args)) = command else {
        panic!("not a stage command: {command:?}");
    };
    args.paths
        .as_slice()
        .iter()
        .map(|p| p.as_str().to_owned())
        .collect()
}

#[test]
fn change_paths_are_made_absolute_under_the_instance() {
    let paths = stage_paths(change_command(
        "/work/game",
        Change::Stage(vec!["Content/a.uasset".to_owned(), String::new()]),
    ));
    let expected = Path::new("/work/game").join("Content/a.uasset");
    // The root is the instance itself, which stages every dirty file.
    assert_eq!(paths, [expected.to_string_lossy().as_ref(), "/work/game"]);
}

#[test]
fn sync_goes_to_the_revision_given_or_to_the_tip() {
    for revision in ["", "0123abcd"] {
        let Some(LoreCommand::RevisionSync(args)) =
            change_command("/work/game", Change::Sync(revision.to_owned()))
        else {
            panic!("not a sync command");
        };
        assert_eq!(args.revision.as_str(), revision);
        assert_eq!(args.reset, 0);
    }
}

/// Makes `change` to the instance at `dir` and reads its status. Returns the status, and what went
/// wrong with the change.
fn make(dir: &TempDir, change: Change) -> (StatusModel, Option<String>) {
    let request = StatusRequest {
        instance_path: dir.path().to_str().unwrap().to_owned(),
        scan: true,
        change,
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let call = spawn_status(request, move |message| sender.send(message).unwrap());
    call.unwrap().join().unwrap();
    let mut status = StatusModel::default();
    status.start();
    for message in receiver {
        status.apply(message);
    }
    let problem = status.problem().map(str::to_owned);
    (status, problem)
}

/// A repository with only local data in `dir`, whose file `a.txt` was committed with each of
/// `contents` in turn.
fn committed(dir: &TempDir, contents: &[&str]) -> StatusModel {
    let (_, problem) = make(dir, Change::CreateLocal("unit".to_owned()));
    assert_eq!(problem, None);
    let mut status = StatusModel::default();
    for text in contents {
        std::fs::write(dir.child("a.txt"), text).unwrap();
        let mut problem;
        (_, problem) = make(dir, Change::Stage(vec!["a.txt".to_owned()]));
        assert_eq!(problem, None);
        (status, problem) = make(dir, Change::Commit((*text).trim().to_owned()));
        assert_eq!(problem, None);
    }
    status
}

#[test]
fn a_forced_sync_discards_what_is_not_committed_and_keeps_the_rest() {
    let dir = TempDir::new("desktop-force-sync-");
    let before = committed(&dir, &["one\n", "two\n"]);
    std::fs::write(dir.child("a.txt"), "staged\n").unwrap();
    std::fs::write(dir.child("new.txt"), "new\n").unwrap();
    make(&dir, Change::Stage(vec!["a.txt".to_owned()]));

    let (status, problem) = make(&dir, Change::force_sync());
    assert_eq!(problem, None);
    let text = |name: &str| std::fs::read_to_string(dir.child(name)).unwrap();
    assert_eq!(text("a.txt"), "two\n");
    assert_eq!(text("new.txt"), "new\n");
    assert!(status.files(Section::Staged).is_empty());
    let revision = |status: &StatusModel| status.revision.clone().unwrap().revision;
    assert_eq!(revision(&status), revision(&before));
}

#[test]
fn an_undo_that_conflicts_says_so_and_changes_nothing() {
    let dir = TempDir::new("desktop-undo-");
    committed(&dir, &["one\n"]);
    let undone = {
        std::fs::write(dir.child("a.txt"), "two\n").unwrap();
        make(&dir, Change::Stage(vec!["a.txt".to_owned()]));
        make(&dir, Change::Commit("two".to_owned())).0
    };
    std::fs::write(dir.child("a.txt"), "three\n").unwrap();
    make(&dir, Change::Stage(vec!["a.txt".to_owned()]));
    let (before, _) = make(&dir, Change::Commit("three".to_owned()));

    let undo = Change::Undo {
        revision: undone.revision.unwrap().revision,
        message: "Undo two".to_owned(),
    };
    let (status, problem) = make(&dir, undo);
    assert!(problem.is_some());
    assert_eq!(
        std::fs::read_to_string(dir.child("a.txt")).unwrap(),
        "three\n"
    );
    assert_eq!(status.changed(), 0);
    let (before, after) = (before.revision.unwrap(), status.revision.unwrap());
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.pending_merge, None);
}

#[test]
fn a_view_syncs_from_its_file() {
    let Some(LoreCommand::RevisionSync(args)) =
        change_command("/work/game", Change::SetView("/Engine/\n".to_owned()))
    else {
        panic!("not a sync command");
    };
    assert_eq!(args.reset, 0);
    // The worker writes the rules to the file the sync names, so both must find the same one.
    let file = view_file("/work/game");
    assert_eq!(args.view.as_str(), file.to_string_lossy());
    assert_eq!(view_file("/work/game"), file);
    assert_ne!(view_file("/work/other"), file);
}

#[test]
fn a_push_names_its_branch() {
    // Without a name the library pushes up to the instance's revision, and drops the later ones.
    let main = || "main".to_owned();
    for change in [Change::Push(main()), Change::ForcePush(main())] {
        let Some(LoreCommand::BranchPush(args)) = change_command("/work/game", change) else {
            panic!("not a push command");
        };
        assert_eq!(args.branch.as_str(), "main");
        assert_eq!(args.fast_forward_merge, 0);
    }
}

#[test]
fn resolving_conflicts_names_each_path_absolutely() {
    let Some(LoreCommand::BranchMergeResolveTheirs(args)) = change_command(
        "/work/game",
        Change::KeepTheirs(vec!["a.txt".to_owned(), "Maps/b.umap".to_owned()]),
    ) else {
        panic!("not a resolve-theirs command");
    };
    let paths: Vec<_> = args.paths.as_slice().iter().map(|p| p.as_str()).collect();
    let expected = |path| {
        Path::new("/work/game")
            .join(path)
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(paths, [expected("a.txt"), expected("Maps/b.umap")]);

    let Some(LoreCommand::BranchMergeResolve(args)) =
        change_command("/work/game", Change::Resolve(vec!["a.txt".to_owned()]))
    else {
        panic!("not a resolve command");
    };
    assert_eq!(args.paths.as_slice()[0].as_str(), expected("a.txt"));
    let Some(LoreCommand::BranchMergeRestart(args)) =
        change_command("/work/game", Change::Restart(vec!["a.txt".to_owned()]))
    else {
        panic!("not a restart command");
    };
    assert_eq!(args.paths.as_slice()[0].as_str(), expected("a.txt"));

    let Some(LoreCommand::BranchMergeStart(args)) =
        change_command("/work/game", Change::Merge("feature".to_owned()))
    else {
        panic!("not a merge command");
    };
    assert_eq!(args.branch.as_str(), "feature");
    assert_eq!(args.no_commit, 0);
}

#[test]
fn create_names_the_repository_and_clone_carries_its_choices() {
    let Some(LoreCommand::RepositoryCreate(args)) =
        change_command("/work/game", Change::CreateLocal("game".to_owned()))
    else {
        panic!("not a create command");
    };
    assert_eq!(args.repository_url.as_str(), "game");

    let Some(LoreCommand::RepositoryClone(args)) = change_command(
        "/work/game",
        Change::Clone {
            url: "lore://h:41337/game".to_owned(),
            start_from: "feature".to_owned(),
            view: String::new(),
        },
    ) else {
        panic!("not a clone command");
    };
    assert_eq!(args.repository_url.as_str(), "lore://h:41337/game");
    assert_eq!(args.revision.as_str(), "feature@latest");
    assert_eq!(args.view.as_str(), "");
}

#[test]
fn a_clone_starts_from_a_branch_name_hash_or_specifier() {
    let hash = "ab".repeat(32);
    assert_eq!(start_revision(""), "");
    assert_eq!(start_revision(" feature "), "feature@latest");
    assert_eq!(start_revision(&hash), hash);
    assert_eq!(start_revision("main@3"), "main@3");
    // Too short to be a full hash, so it names a branch.
    assert_eq!(start_revision("abcdef"), "abcdef@latest");
}

#[test]
fn a_change_that_can_touch_a_merge_says_so_wherever_it_comes() {
    assert!(Change::Merge("art".to_owned()).merges());
    assert!(Change::AbortMerge.merges());
    assert!(Change::Sync(String::new()).merges());
    assert!(Change::force_sync().merges());
    assert!(!Change::Push(String::new()).merges());
    assert!(!Change::None.merges());
}

#[test]
fn status_alone_runs_no_change() {
    assert!(change_command("/work/game", Change::None).is_none());
}
