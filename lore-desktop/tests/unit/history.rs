// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore::interface::LoreFileAction;
use lore_desktop::history::ChangeRow;
use lore_desktop::history::GraphRow;
use lore_desktop::history::HistoryMessage;
use lore_desktop::history::HistoryModel;
use lore_desktop::history::Line;
use lore_desktop::history::Listing;
use lore_desktop::history::RevisionRow;
use lore_desktop::history::graph;
use lore_desktop::status::Progress;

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

/// `row` as committed on the branch of this id.
fn on(branch: &str, row: RevisionRow) -> RevisionRow {
    RevisionRow {
        branch: branch.to_owned(),
        ..row
    }
}

fn model(revisions: Vec<RevisionRow>) -> HistoryModel {
    let mut model = HistoryModel::default();
    model.list(revisions);
    model
}

/// The graph's rows, each as its node's lane and its lines as (from, to).
type Lanes = (usize, Vec<(usize, usize)>, Vec<(usize, usize)>);

fn lanes(rows: &[GraphRow]) -> Vec<Lanes> {
    let ends = |lines: &[Line]| lines.iter().map(|line| (line.from, line.to)).collect();
    rows.iter()
        .map(|row| (row.node, ends(&row.upper), ends(&row.lower)))
        .collect()
}

fn laid_out(revisions: &[RevisionRow]) -> Vec<GraphRow> {
    graph(&revisions.iter().collect::<Vec<_>>())
}

#[test]
fn a_line_of_revisions_takes_one_lane() {
    let rows = laid_out(&[node("c", &["b"]), node("b", &["a"]), node("a", &[])]);
    assert_eq!(
        lanes(&rows),
        [
            (0, vec![], vec![(0, 0)]),
            (0, vec![(0, 0)], vec![(0, 0)]),
            (0, vec![(0, 0)], vec![]),
        ]
    );
}

#[test]
fn a_merge_opens_a_lane_that_rejoins_at_the_branch_point() {
    // m merges f into b; f and b both come from a.
    let rows = laid_out(&[
        on("main", node("m", &["b", "f"])),
        on("feature", node("f", &["a"])),
        on("main", node("b", &["a"])),
        on("main", node("a", &[])),
    ]);
    assert_eq!(
        lanes(&rows),
        [
            (0, vec![], vec![(0, 0), (0, 1)]),
            // f sits in the merge's lane, beside the main line.
            (1, vec![(0, 0), (1, 1)], vec![(1, 1), (0, 0)]),
            (0, vec![(0, 0), (1, 1)], vec![(0, 0), (1, 1)]),
            // Both lanes lead to a, and join there.
            (0, vec![(0, 0), (1, 0)], vec![]),
        ]
    );
    // The line to f is f's, so it takes its branch's colour from the merge on.
    assert_eq!(rows[0].lower[0].owner, Some(0));
    assert_eq!(rows[0].lower[1].owner, Some(1));
    assert_eq!(rows[3].upper[1].owner, Some(1));
}

#[test]
fn a_branch_not_merged_leaves_the_line_it_came_from() {
    let rows = laid_out(&[
        on("main", node("b", &["a"])),
        on("art", node("x", &["a"])),
        on("main", node("a", &[])),
    ]);
    assert_eq!(
        lanes(&rows),
        [
            (0, vec![], vec![(0, 0)]),
            (1, vec![(0, 0)], vec![(1, 1), (0, 0)]),
            (0, vec![(0, 0), (1, 0)], vec![]),
        ]
    );
}

#[test]
fn a_parent_outside_the_list_runs_to_the_bottom() {
    let rows = laid_out(&[node("m", &["b", "elsewhere"]), node("b", &[])]);
    assert_eq!(
        lanes(&rows),
        [
            (0, vec![], vec![(0, 0), (0, 1)]),
            (0, vec![(0, 0), (1, 1)], vec![(1, 1)]),
        ]
    );
    // The branch merged in is not listed, so no one owns its line.
    assert_eq!(rows[0].lower[1].owner, None);
}

#[test]
fn histories_read_apart_make_one_list_with_parents_last() {
    let at = |time, row: RevisionRow| RevisionRow {
        timestamp: Some(time),
        ..row
    };
    let mut model = model(vec![
        at(9, node("top", &["m"])),
        at(8, node("m", &["b", "f2"])),
        at(5, node("b", &["a"])),
        at(1, node("a", &[])),
    ]);
    model.select("b");
    assert_eq!(model.merged_parents(), ["f2"]);

    // The read reaches the branch point, which is listed already. The clock that stamped f1
    // was ahead of the one that stamped the revision that followed it.
    model.add(vec![
        at(6, node("f2", &["f1"])),
        at(7, node("f1", &["a"])),
        at(1, node("a", &[])),
    ]);
    let names: Vec<&str> = model.revisions.iter().map(|r| &*r.revision).collect();
    assert_eq!(names, ["top", "m", "f2", "f1", "b", "a"]);
    assert_eq!(model.selected.as_deref(), Some("b"));
    assert!(model.merged_parents().is_empty());
    assert_eq!(model.position("f1"), Some(3));
}

#[test]
fn revisions_are_told_apart_by_the_branches_that_hold_them() {
    // x and y left main at a; main went on to c, merging x on the way.
    let model = model(vec![
        on("main", node("c", &["b", "x"])),
        on("y", node("y2", &["y1"])),
        on("y", node("y1", &["a"])),
        on("x", node("x", &["a"])),
        on("main", node("b", &["a"])),
        on("main", node("a", &[])),
    ]);
    let main = model.held_by("c").unwrap();
    assert_eq!(main, [true, false, false, true, true, true]);
    // Of a revision that isn't listed, nothing can be told.
    assert!(model.held_by("elsewhere").is_none());
    assert!(model.beyond("elsewhere", &main).is_none());

    let beyond = |tip, held: &[bool]| {
        let found = model.beyond(tip, held).unwrap();
        (found.revisions.join(" "), found.more)
    };
    assert_eq!(beyond("y2", &main), ("y2 y1".to_owned(), false));
    assert_eq!(beyond("x", &main), (String::new(), false));
    let first = model.held_by("a").unwrap();
    assert_eq!(beyond("c", &first), ("c b".to_owned(), false));
    assert_eq!(beyond("c", &[false; 6]), ("c b a".to_owned(), false));
}

#[test]
fn a_walk_follows_the_other_side_of_a_syncs_merge_but_not_of_a_branchs() {
    // A sync of a diverged branch puts the remote's revision first and the local one second.
    let mut revisions = vec![
        node("sync", &["remote", "local2"]),
        node("local2", &["local1", "other"]),
        node("local1", &["base"]),
        node("remote", &["base"]),
        node("other", &["base"]),
        node("base", &[]),
    ];
    for row in &mut revisions {
        row.branch = if row.revision == "other" {
            "art"
        } else {
            "main"
        }
        .to_owned();
    }
    let model = model(revisions);
    let remote = model.held_by("remote").unwrap();
    let found = model.beyond("sync", &remote).unwrap();
    assert_eq!(found.revisions, ["sync", "local2", "local1"]);
    assert!(!found.more);
}

#[test]
fn a_walk_past_the_oldest_revision_read_says_there_may_be_more() {
    let model = model(vec![node("d", &["c"]), node("c", &["b"])]);
    let found = model.beyond("d", &[false; 2]).unwrap();
    assert_eq!(found.revisions, ["d", "c"]);
    assert!(found.more);
    assert_eq!(found.count().to_string(), "2+");

    // The other side of a merge that was not read may be the branch's own.
    let model = self::model(vec![node("m", &["a", "elsewhere"]), node("a", &[])]);
    assert!(model.beyond("m", &[false, true]).unwrap().more);
}

#[test]
fn a_listing_keeps_the_places_of_its_revisions() {
    let model = model(vec![
        node("d", &["c"]),
        node("c", &["b"]),
        node("b", &["a"]),
        node("a", &[]),
    ]);
    let listing = Listing::new(&model, 2, |index| index != 1);
    assert_eq!(listing.rows, [0, 2]);
    assert_eq!(listing.graph.len(), 2);
    assert_eq!(listing.lanes, 2);
    assert_eq!(Listing::new(&model, 9, |_| false).lanes, 0);
}

#[test]
fn a_merge_without_a_message_is_named_after_its_branches() {
    let mut model = model(vec![
        on("main-id", node("m", &["b", "f"])),
        on("audio-id", node("f", &["a"])),
        on("main-id", node("b", &["a"])),
        on("main-id", node("a", &[])),
    ]);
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
    model.apply(HistoryMessage::Message(
        "Add maps\n\nLong body\n".to_owned(),
    ));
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
    assert_eq!(newer.description(), "Long body");
    assert_eq!(newer.timestamp, Some(1_700_000_000_000));
    assert!(newer.created_by.is_empty());
    assert_eq!(older.created_by, "ada");
    assert_eq!(older.branch, "main-id");
    assert!(newer.branch.is_empty());
    assert!(older.message.is_empty());
    assert_eq!(older.summary(), "");
    assert_eq!(older.description(), "");
}

#[test]
fn changes_of_the_selected_revision_sort_and_reset_on_selection() {
    let mut model = HistoryModel::default();
    model.start();
    model.apply(revision(1));
    model.apply(revision(2));
    model.apply(HistoryMessage::Complete(Ok(())));

    model.select("r2");
    assert_eq!(model.changes_progress, Progress::Running);
    model.apply_changes(change("b"));
    model.apply_changes(change("a"));
    // A revision listed in the info call adds no change.
    model.apply_changes(revision(9));
    model.apply_changes(HistoryMessage::Complete(Ok(())));
    let paths: Vec<_> = model.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["a", "b"]);

    model.select("r1");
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
    model.select("r1");
    model.apply_changes(change("a"));

    model.start();
    assert!(model.revisions.is_empty());
    assert_eq!(model.selected, None);
    assert!(model.changes.is_empty());
    assert_eq!(model.changes_progress, Progress::Idle);
    assert_eq!(model.progress, Progress::Running);
}
