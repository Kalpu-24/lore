// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::path::Path;

use lore::remote::command::LoreCommand;
use lore_desktop::worker::Change;
use lore_desktop::worker::change_command;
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

#[test]
fn force_sync_resets_and_a_view_syncs_from_its_file() {
    let Some(LoreCommand::RevisionSync(args)) = change_command("/work/game", Change::ForceSync)
    else {
        panic!("not a sync command");
    };
    assert_eq!(args.reset, 1);
    assert!(args.view.is_empty());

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

    let Some(LoreCommand::BranchPush(args)) = change_command("/work/game", Change::ForcePush)
    else {
        panic!("not a push command");
    };
    assert_eq!(args.fast_forward_merge, 0);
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
    let Some(LoreCommand::BranchMergeUnresolve(args)) =
        change_command("/work/game", Change::Unresolve(vec!["a.txt".to_owned()]))
    else {
        panic!("not an unresolve command");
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
    let steps = vec![Change::Push(String::new()), Change::ForceSync];
    assert!(Change::Several(steps).merges());
    assert!(!Change::Push(String::new()).merges());
    assert!(!Change::None.merges());
}

#[test]
fn status_alone_runs_no_change() {
    assert!(change_command("/work/game", Change::None).is_none());
}
