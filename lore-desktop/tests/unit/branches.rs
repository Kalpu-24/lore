// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore_desktop::branches::BranchMessage;
use lore_desktop::branches::BranchModel;
use lore_desktop::branches::BranchRow;
use lore_desktop::branches::CONFLICTS_SHOWN;
use lore_desktop::branches::MergeCheck;
use lore_desktop::branches::MergeCheckMessage;
use lore_desktop::branches::check_branch_name;
use lore_desktop::instance::merge_check_summary;
use lore_desktop::status::Progress;

fn branch(name: &str, remote: bool, current: bool) -> BranchMessage {
    BranchMessage::Branch(BranchRow {
        name: name.to_owned(),
        id: String::new(),
        remote,
        current,
        default: false,
        latest: String::new(),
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
    assert_eq!(model.names().collect::<Vec<_>>(), ["feature", "main"]);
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
    assert_eq!(merge_check_summary(&check), "Checking for conflicts…");
    for _ in 0..3 {
        check.apply(MergeCheckMessage::Change);
    }
    check.apply(MergeCheckMessage::Complete(Ok(())));
    assert_eq!(check.conflict_count, 0);
    assert!(merge_check_summary(&check).contains("no conflicts"));

    let mut check = MergeCheck::default();
    for index in 0..CONFLICTS_SHOWN + 2 {
        check.apply(MergeCheckMessage::Conflict(format!("f{index}")));
    }
    check.apply(MergeCheckMessage::Complete(Ok(())));
    assert_eq!(check.conflict_count, CONFLICTS_SHOWN + 2);
    assert_eq!(check.conflicts.len(), CONFLICTS_SHOWN);
    assert!(merge_check_summary(&check).ends_with("and 2 more"));
}

#[test]
fn branches_sort_by_name_with_the_local_copy_first() {
    let mut model = BranchModel::default();
    model.start();
    for message in [
        branch("main", true, false),
        branch("feature", false, false),
        branch("main", false, true),
    ] {
        model.apply(message);
    }
    model.apply(BranchMessage::Complete(Ok(())));

    let rows: Vec<_> = model
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.remote, row.current))
        .collect();
    assert_eq!(
        rows,
        [
            ("feature", false, false),
            ("main", false, true),
            ("main", true, false),
        ]
    );
    assert_eq!(model.progress, Progress::Done);
}

#[test]
fn a_new_list_clears_the_selection() {
    let mut model = BranchModel::default();
    model.start();
    model.apply(branch("main", false, true));
    model.apply(BranchMessage::Complete(Ok(())));
    model.selected = Some(0);
    assert_eq!(
        model.selected_row().map(|row| row.name.as_str()),
        Some("main")
    );

    model.start();
    assert!(model.selected_row().is_none());
    model.apply(BranchMessage::Complete(Err("offline".to_owned())));
    assert!(matches!(model.progress, Progress::Failed(_)));
}
