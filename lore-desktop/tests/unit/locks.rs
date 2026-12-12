// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore_desktop::locks::LockMessage;
use lore_desktop::locks::LockModel;
use lore_desktop::locks::LockRow;
use lore_desktop::status::Progress;

/// A lock as "path@branch".
fn lock(lock: &str) -> LockMessage {
    let (path, branch) = lock.split_once('@').unwrap_or((lock, "main"));
    LockMessage::Lock(LockRow {
        path: path.to_owned(),
        branch: branch.to_owned(),
        owner: "ada".to_owned(),
        locked_at: 0,
    })
}

fn finished(locks: &[&str]) -> LockModel {
    let mut model = LockModel::default();
    model.start();
    for path in locks {
        model.apply(lock(path));
    }
    model.apply(LockMessage::Complete(Ok(())));
    model
}

fn selected(model: &LockModel) -> Vec<&str> {
    model.selected().map(|row| row.path.as_str()).collect()
}

#[test]
fn locks_sort_by_path_and_selection_follows_display_order() {
    let mut model = finished(&["c.umap", "a.uasset", "b.uasset"]);
    assert_eq!(model.progress, Progress::Done);
    let paths: Vec<_> = model.rows.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(paths, ["a.uasset", "b.uasset", "c.umap"]);

    model.toggle(2);
    model.toggle(0);
    assert_eq!(selected(&model), ["a.uasset", "c.umap"]);
    model.toggle(2);
    assert_eq!(selected(&model), ["a.uasset"]);
    assert!(model.is_selected(0));
}

#[test]
fn a_new_query_replaces_the_locks_once_it_succeeds() {
    let mut model = finished(&["a.uasset"]);
    model.toggle(0);

    model.start();
    model.apply(lock("b.uasset"));
    model.apply(LockMessage::Complete(Err("offline".to_owned())));
    assert!(matches!(model.progress, Progress::Failed(_)));
    assert_eq!(selected(&model), ["a.uasset"]);

    model.start();
    model.apply(lock("c.uasset"));
    assert_eq!(model.rows[0].path, "a.uasset");
    model.apply(LockMessage::Complete(Ok(())));
    assert_eq!(model.rows.len(), 1);
    assert_eq!(model.rows[0].path, "c.uasset");
    assert!(selected(&model).is_empty());
}

#[test]
fn a_files_lock_on_the_asked_branch_comes_before_another() {
    let model = finished(&["a", "b@art", "b@main", "b/c"]);
    let branch = |path, branch| model.on(path, branch).map(|lock| lock.branch.as_str());
    assert_eq!(branch("b", "main"), Some("main"));
    assert_eq!(branch("b", "audio"), Some("art"));
    assert_eq!(branch("c", "main"), None);
    assert_eq!(branch("z", "main"), None);
}
