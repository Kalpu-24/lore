// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore::interface::LoreFileAction;
use lore_desktop::history::ChangeRow;
use lore_desktop::history::EXPANDED_LINES;
use lore_desktop::history::GraphRow;
use lore_desktop::history::HistoryMessage;
use lore_desktop::history::HistoryModel;
use lore_desktop::history::RevisionRow;
use lore_desktop::history::graph;
use lore_desktop::status::Progress;
use lore_desktop::status::User;

fn revision(number: u64) -> HistoryMessage {
    HistoryMessage::Revision(RevisionRow {
        number,
        revision: format!("r{number}"),
        ..Default::default()
    })
}

/// A revision named `name` with these parents.
fn node(name: &str, parents: &[&str]) -> RevisionRow {
    RevisionRow {
        revision: name.to_owned(),
        parents: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        ..Default::default()
    }
}

fn row(node: usize, upper: &[(usize, usize)], lower: &[(usize, usize)]) -> GraphRow {
    GraphRow {
        node,
        upper: upper.to_vec(),
        lower: lower.to_vec(),
    }
}

#[test]
fn a_line_of_revisions_takes_one_lane() {
    let rows = graph(&[node("c", &["b"]), node("b", &["a"]), node("a", &[])]);
    assert_eq!(
        rows,
        [
            row(0, &[], &[(0, 0)]),
            row(0, &[(0, 0)], &[(0, 0)]),
            row(0, &[(0, 0)], &[]),
        ]
    );
}

#[test]
fn a_merge_opens_a_lane_that_rejoins_at_the_branch_point() {
    // m merges f into b; f and b both come from a.
    let rows = graph(&[
        node("m", &["b", "f"]),
        node("f", &["a"]),
        node("b", &["a"]),
        node("a", &[]),
    ]);
    assert_eq!(
        rows,
        [
            row(0, &[], &[(0, 0), (0, 1)]),
            // f sits in the merge's lane, beside the main line.
            row(1, &[(0, 0), (1, 1)], &[(1, 1), (0, 0)]),
            row(0, &[(0, 0), (1, 1)], &[(0, 0), (1, 1)]),
            // Both lanes lead to a, and join there.
            row(0, &[(0, 0), (1, 0)], &[]),
        ]
    );
}

#[test]
fn a_parent_outside_the_list_runs_to_the_bottom() {
    let rows = graph(&[node("m", &["b", "elsewhere"]), node("b", &[])]);
    assert_eq!(rows[0], row(0, &[], &[(0, 0), (0, 1)]));
    assert_eq!(rows[1], row(0, &[(0, 0), (1, 1)], &[(1, 1)]));
}

#[test]
fn a_merged_branch_is_read_into_the_list_after_its_merge() {
    let mut model = HistoryModel {
        revisions: vec![
            node("top", &["m"]),
            node("m", &["b", "f2"]),
            node("b", &["a"]),
            node("a", &[]),
        ],
        selected: Some(2),
        ..Default::default()
    };
    model.expanded.insert(0);
    model.expanded.insert(3);
    assert_eq!(model.merged_parents(), ["f2"]);

    // The read reaches the branch point, which is listed already.
    model.insert_merged(
        "f2",
        vec![node("f2", &["f1"]), node("f1", &["a"]), node("a", &[])],
    );
    let names: Vec<&str> = model
        .revisions
        .iter()
        .map(|r| r.revision.as_str())
        .collect();
    assert_eq!(names, ["top", "m", "f2", "f1", "b", "a"]);
    assert_eq!(model.selected, Some(4));
    assert_eq!(model.expanded.iter().copied().collect::<Vec<_>>(), [0, 5]);
    assert!(model.merged_parents().is_empty());
    // The merged branch takes the second lane, which joins the first at the branch point.
    assert_eq!(model.graph[2].node, 1);
    assert_eq!(model.graph[5].upper, [(0, 0), (1, 0)]);
}

#[test]
fn a_merge_without_a_message_is_named_after_its_branches() {
    let on = |row: RevisionRow, branch: &str| RevisionRow {
        branch: branch.to_owned(),
        ..row
    };
    let mut model = HistoryModel {
        revisions: vec![
            on(node("m", &["b", "f"]), "main-id"),
            on(node("f", &["a"]), "audio-id"),
            on(node("b", &["a"]), "main-id"),
            on(node("a", &[]), "main-id"),
        ],
        ..Default::default()
    };
    let names = |id: &str| match id {
        "main-id" => Some("main".to_owned()),
        "audio-id" => Some("feature/audio".to_owned()),
        _ => None,
    };
    assert_eq!(
        model.merge_message(0, names).as_deref(),
        Some("Merge feature/audio into main")
    );
    // A side whose branch isn't known is named by its revision.
    assert_eq!(
        model
            .merge_message(0, |id| (id == "main-id").then(|| "main".to_owned()))
            .as_deref(),
        Some("Merge f into main")
    );
    // Neither side known, a single parent, or a message of its own: nothing to stand in.
    assert_eq!(model.merge_message(0, |_| None), None);
    assert_eq!(model.merge_message(1, names), None);
    model.revisions[0].message = "Bring audio in".to_owned();
    assert_eq!(model.merge_message(0, names), None);
}

fn change(path: &str) -> HistoryMessage {
    HistoryMessage::Change(ChangeRow {
        path: path.to_owned(),
        from_path: None,
        action: LoreFileAction::Add,
        size: 1,
    })
}

#[test]
fn metadata_belongs_to_the_revision_reported_before_it() {
    let mut model = HistoryModel::default();
    model.start();
    // Metadata with no revision before it has no row to go to.
    model.apply(HistoryMessage::Message("stray".to_owned()));
    model.apply(revision(2));
    model.apply(HistoryMessage::Message("Add maps\n\nLong body".to_owned()));
    model.apply(HistoryMessage::Timestamp(1_700_000_000_000));
    model.apply(revision(1));
    model.apply(HistoryMessage::CreatedBy("ada".to_owned()));
    model.apply(HistoryMessage::Branch("main-id".to_owned()));
    model.apply(HistoryMessage::Complete(Ok(())));

    assert_eq!(model.progress, Progress::Done);
    let [newer, older] = model.revisions.as_slice() else {
        panic!("two revisions expected: {:?}", model.revisions);
    };
    assert_eq!(newer.number, 2);
    assert_eq!(newer.summary(), "Add maps");
    assert_eq!(newer.timestamp, Some(1_700_000_000_000));
    assert!(newer.created_by.is_empty());
    assert_eq!(older.created_by, "ada");
    assert_eq!(older.branch, "main-id");
    assert!(newer.branch.is_empty());
    assert!(older.message.is_empty());
    assert_eq!(older.summary(), "");
}

#[test]
fn changes_of_the_selected_revision_sort_and_reset_on_selection() {
    let mut model = HistoryModel::default();
    model.start();
    model.apply(revision(1));
    model.apply(revision(2));
    model.apply(HistoryMessage::Complete(Ok(())));

    model.select(1);
    assert_eq!(model.selected_revision().map(|r| r.number), Some(2));
    assert_eq!(model.changes_progress, Progress::Running);
    model.apply_changes(change("b"));
    model.apply_changes(change("a"));
    // A revision listed in the info call adds no change.
    model.apply_changes(revision(9));
    model.apply_changes(HistoryMessage::Complete(Ok(())));
    let paths: Vec<_> = model.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["a", "b"]);

    model.select(0);
    assert!(model.changes.is_empty());
    model.apply_changes(HistoryMessage::Complete(Err("gone".to_owned())));
    assert!(matches!(model.changes_progress, Progress::Failed(_)));
}

#[test]
fn a_new_history_clears_the_last_one_and_its_selection() {
    let mut model = HistoryModel::default();
    model.start();
    model.apply(revision(1));
    model.apply(HistoryMessage::Complete(Ok(())));
    model.select(0);
    model.apply_changes(change("a"));

    model.toggle_expanded(0);

    model.start();
    assert!(model.revisions.is_empty());
    assert!(model.selected_revision().is_none());
    assert!(model.changes.is_empty());
    assert!(model.expanded.is_empty());
    assert_eq!(model.changes_progress, Progress::Idle);
    assert_eq!(model.progress, Progress::Running);
}

#[test]
fn an_expanded_revision_takes_a_line_per_message_line_up_to_the_limit() {
    let mut model = HistoryModel::default();
    model.start();
    for message in [
        "Summary only\n",
        "Summary\n\nBody line\n",
        &"line\n".repeat(40),
    ] {
        model.apply(revision(1));
        model.apply(HistoryMessage::Message(message.to_owned()));
    }
    assert!(!model.revisions[0].has_description());
    assert!(model.revisions[1].has_description());
    assert_eq!(model.row_lines(1), 1);
    for index in 0..3 {
        model.toggle_expanded(index);
    }
    // A trailing line ending adds no line.
    assert_eq!(model.row_lines(0), 1);
    assert_eq!(model.row_lines(1), 3);
    assert_eq!(model.row_lines(2), EXPANDED_LINES);
    model.toggle_expanded(1);
    assert_eq!(model.row_lines(1), 1);
}

#[test]
fn a_revision_is_yours_when_its_author_is_the_signed_in_id() {
    let mut model = HistoryModel::default();
    model.start();
    model.apply(revision(1));
    model.apply(HistoryMessage::CreatedBy("ada-1".to_owned()));
    let row = &model.revisions[0];
    let user = |id: &str| User {
        name: "Ada".to_owned(),
        id: id.to_owned(),
    };
    assert!(row.made_by(Some(&user("ada-1"))));
    // The name a user shows is not what revisions record.
    assert!(!row.made_by(Some(&user("Ada"))));
    assert!(!row.made_by(None));
    // A revision with no author is no one's.
    let mut anonymous = row.clone();
    anonymous.created_by.clear();
    assert!(!anonymous.made_by(Some(&user(""))));
}
