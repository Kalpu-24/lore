// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The branches view's model: the instance's branches, folded from the events of `branch list`.

use lore::interface::LoreBranchLocation;
use lore::interface::LoreEvent;

use crate::status::Progress;

/// One branch, as one location holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    /// The branch's id, which a revision's metadata names it by.
    pub id: String,
    /// The server holds this branch, rather than the instance.
    pub remote: bool,
    pub current: bool,
    /// The repository's default branch, which every other branch descends from.
    pub default: bool,
    /// The revision the branch points at.
    pub latest: String,
}

/// What a branch list call reports, copied out of its events.
#[derive(Debug, Clone, PartialEq)]
pub enum BranchMessage {
    Branch(BranchRow),
    /// The call finished: `Err` carries the library's error message.
    Complete(Result<(), String>),
}

impl BranchMessage {
    pub fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::BranchListEntry(data) => Some(Self::Branch(BranchRow {
                name: data.name.as_str().to_owned(),
                id: data.id.to_string(),
                remote: data.location == LoreBranchLocation::Remote,
                current: data.is_current != 0,
                // Every other branch records the branch points it was created from.
                default: data.stack.is_empty(),
                latest: data.latest.to_string(),
            })),
            LoreEvent::Complete(data) => Some(Self::Complete(if data.status == 0 {
                Ok(())
            } else {
                Err(data.error.message.as_str().to_owned())
            })),
            _ => None,
        }
    }
}

/// The branches view's state.
#[derive(Debug, Default)]
pub struct BranchModel {
    pub rows: Vec<BranchRow>,
    pub progress: Progress,
    /// The index of the selected row.
    pub selected: Option<usize>,
}

impl BranchModel {
    /// Clears the last list, for a new call.
    pub fn start(&mut self) {
        self.rows.clear();
        self.selected = None;
        self.progress = Progress::Running;
    }

    pub fn apply(&mut self, message: BranchMessage) {
        match message {
            BranchMessage::Branch(row) => self.rows.push(row),
            BranchMessage::Complete(Ok(())) => {
                // By name, with the instance's own copy of a branch before the server's.
                self.rows
                    .sort_by(|a, b| a.name.cmp(&b.name).then(a.remote.cmp(&b.remote)));
                self.progress = Progress::Done;
            }
            BranchMessage::Complete(Err(error)) => self.progress = Progress::Failed(error),
        }
    }

    pub fn selected_row(&self) -> Option<&BranchRow> {
        self.rows.get(self.selected?)
    }

    /// The name of each branch once, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let mut last = None;
        self.rows.iter().filter_map(move |row| {
            let name = row.name.as_str();
            (last.replace(name) != Some(name)).then_some(name)
        })
    }

    /// The name of the branch whose id is `id`, if it is listed.
    pub fn name_of(&self, id: &str) -> Option<String> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        Some(row.name.clone())
    }
}

/// The longest branch name the library takes, in bytes.
const NAME_LIMIT: usize = 1000;

/// Whether `name` can name a new branch beside the branches in `model`: the library's rules (not
/// empty, at most [`NAME_LIMIT`] bytes, not readable as a branch id) and the client's (no
/// whitespace at either end, no control characters, not taken).
pub fn check_branch_name(name: &str, model: &BranchModel) -> Result<(), String> {
    if name.is_empty() {
        return Err("Enter a name".to_owned());
    }
    if name.trim() != name {
        return Err("A name can't start or end with a space".to_owned());
    }
    if name.chars().any(char::is_control) {
        return Err("A name can't hold control characters".to_owned());
    }
    if name.len() > NAME_LIMIT {
        return Err(format!("A name takes at most {NAME_LIMIT} bytes"));
    }
    // The library reads 32 hexadecimal digits as a branch id rather than a name.
    if name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("A name can't be 32 hexadecimal digits, which read as a branch id".to_owned());
    }
    if model.names().any(|taken| taken == name) {
        return Err("A branch of that name exists".to_owned());
    }
    Ok(())
}

/// What a branch diff reports of a merge, copied out of its events.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeCheckMessage {
    /// A file the merge changes.
    Change,
    /// A file both branches changed that the merge can't resolve on its own.
    Conflict(String),
    /// The call finished: `Err` carries the library's error message.
    Complete(Result<(), String>),
}

impl MergeCheckMessage {
    pub fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::BranchDiffChange(_) => Some(Self::Change),
            LoreEvent::BranchDiffConflict(data)
                if data.source_change.automerged == 0 && data.target_change.automerged == 0 =>
            {
                Some(Self::Conflict(data.target_change.path.as_str().to_owned()))
            }
            LoreEvent::Complete(data) => Some(Self::Complete(if data.status == 0 {
                Ok(())
            } else {
                Err(data.error.message.as_str().to_owned())
            })),
            _ => None,
        }
    }
}

/// What merging a branch into the current one would do, read before the merge is confirmed.
#[derive(Debug, Default)]
pub struct MergeCheck {
    pub progress: Progress,
    pub changes: usize,
    /// The files that will conflict, up to [`CONFLICTS_SHOWN`].
    pub conflicts: Vec<String>,
    /// How many files will conflict.
    pub conflict_count: usize,
}

/// The most conflicting files a merge check names.
pub const CONFLICTS_SHOWN: usize = 10;

impl MergeCheck {
    pub fn apply(&mut self, message: MergeCheckMessage) {
        match message {
            MergeCheckMessage::Change => self.changes += 1,
            MergeCheckMessage::Conflict(path) => {
                self.conflict_count += 1;
                if self.conflicts.len() < CONFLICTS_SHOWN {
                    self.conflicts.push(path);
                }
            }
            MergeCheckMessage::Complete(Ok(())) => self.progress = Progress::Done,
            MergeCheckMessage::Complete(Err(error)) => self.progress = Progress::Failed(error),
        }
    }
}
