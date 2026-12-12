// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore_desktop::branches::BranchMessage;
use lore_desktop::branches::BranchModel;
use lore_desktop::branches::BranchRow;
use lore_desktop::branches::CONFLICTS_SHOWN;
use lore_desktop::branches::MergeCheck;
use lore_desktop::branches::MergeCheckMessage;
use lore_desktop::branches::check_branch_name;
use lore_desktop::status::Progress;

/// The copy of a branch that the instance holds, or that the remote does.
fn branch(name: &str, remote: bool, current: bool) -> BranchMessage {
    let place = if remote { "remote" } else { "local" };
    let latest = format!("{place} {name}");
    BranchMessage::Branch(BranchRow {
        name: name.to_owned(),
        id: format!("{name}-id"),
        current,
        default: name == "main",
        local: (!remote).then(|| latest.clone()),
        remote: remote.then_some(latest),
        ..BranchRow::default()
    })
}

fn listed(names: &[&str]) -> BranchModel {
    let mut model = BranchModel::default();
    model.start();
    for name in names {
        model.apply(branch(name, false, false));
        model.apply(branch(name, true, false));
    }
    model.apply(BranchMessage::Complete(Ok(())));
    model
}

#[test]
fn a_branch_held_locally_and_remotely_is_named_once() {
    let model = listed(&["main", "feature"]);
    assert_eq!(model.names().collect::<Vec<_>>(), ["main", "feature"]);
    let main = model.named("main").unwrap();
    assert_eq!(main.local.as_deref(), Some("local main"));
    assert_eq!(main.remote.as_deref(), Some("remote main"));
    // The instance's own copy is the one shown.
    assert_eq!(main.latest(), "local main");
    assert_eq!(model.name_of("feature-id").as_deref(), Some("feature"));
    assert_eq!(model.place_of("feature-id"), Some(1));
    assert_eq!(model.name_of("gone"), None);
}

#[test]
fn a_new_branch_name_follows_the_library_and_is_not_taken() {
    let model = listed(&["main"]);
    for good in ["feature", "Feature/Doors v2", "ünïcode", &"a".repeat(1000)] {
        assert_eq!(check_branch_name(good, &model), Ok(()), "{good:?}");
    }
    for bad in [
        "",
        "main",
        " leading",
        "trailing ",
        "tab\there",
        &"a".repeat(1001),
        // Reads as a branch id.
        "0123456789abcdef0123456789ABCDEF",
    ] {
        assert!(check_branch_name(bad, &model).is_err(), "{bad:?}");
    }
    // Hexadecimal of another length is a name.
    assert_eq!(check_branch_name("0123456789abcdef", &model), Ok(()));
}

#[test]
fn a_merge_check_counts_changes_and_names_the_first_conflicts() {
    let mut check = MergeCheck {
        progress: Progress::Running,
        ..MergeCheck::default()
    };
    assert_eq!(check.summary(), "Checking for conflicts…");
    for _ in 0..3 {
        check.apply(MergeCheckMessage::Change);
    }
    check.apply(MergeCheckMessage::Complete(Ok(())));
    assert_eq!(check.conflict_count, 0);
    assert_eq!(check.summary(), "It changes 3 files, with no conflicts.");

    let mut check = MergeCheck::default();
    for index in 0..CONFLICTS_SHOWN + 2 {
        check.apply(MergeCheckMessage::Conflict(format!("f{index}")));
    }
    check.apply(MergeCheckMessage::Complete(Ok(())));
    assert_eq!(check.conflict_count, CONFLICTS_SHOWN + 2);
    assert_eq!(check.conflicts.len(), CONFLICTS_SHOWN);
    let summary = check.summary();
    assert!(
        summary.starts_with("It leaves 12 files in conflict"),
        "{summary}"
    );
    assert!(summary.ends_with("and 2 more"), "{summary}");
}

#[test]
fn the_current_branch_and_the_default_one_come_before_the_rest() {
    let mut model = BranchModel::default();
    model.start();
    for message in [
        branch("main", true, false),
        branch("feature", true, false),
        branch("art", true, false),
        branch("feature", false, true),
    ] {
        model.apply(message);
    }
    model.apply(BranchMessage::Complete(Ok(())));
    assert_eq!(
        model.names().collect::<Vec<_>>(),
        ["feature", "main", "art"]
    );
    assert!(model.rows[0].current);
    assert_eq!(model.progress, Progress::Done);
}

#[test]
fn a_new_list_keeps_the_last_one_and_the_selection_until_it_succeeds() {
    let mut model = listed(&["main", "art"]);
    model.selected = Some("art".to_owned());

    model.start();
    model.apply(branch("main", false, true));
    assert!(model.selected_row().is_some());
    model.apply(BranchMessage::Complete(Err("offline".to_owned())));
    assert!(matches!(model.progress, Progress::Failed(_)));
    assert_eq!(model.rows.len(), 2);

    model.start();
    model.apply(branch("main", false, true));
    model.apply(BranchMessage::Complete(Ok(())));
    // The selected branch is gone.
    assert!(model.selected_row().is_none());
}
