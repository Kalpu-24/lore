// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The branches view's model: the instance's branches, folded from the events of `branch list`.

use lore::interface::LoreBranchLocation;
use lore::interface::LoreEvent;

use crate::status::Progress;
use crate::words::count;

/// One branch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchRow {
    pub name: String,
    /// The branch's id, which a revision's metadata names it by.
    pub id: String,
    pub current: bool,
    /// The repository's default branch, which every other branch descends from.
    pub default: bool,
    /// The revision the instance's own copy of the branch points at, if it has one.
    pub local: Option<String>,
    /// The revision the server's copy points at, if it has one.
    pub remote: Option<String>,
    /// The id of the branch it was created from; empty for the default branch.
    pub parent: String,
    /// The revision it was created at, which `parent` holds too; empty for the default branch.
    pub point: String,
    pub creator: String,
    /// When it was created, in milliseconds since the Unix epoch; 0 where that isn't recorded.
    pub created: u64,
}

impl BranchRow {
    /// The revision the branch points at: the instance's copy, where it has one.
    pub fn latest(&self) -> &str {
        let latest = self.local.as_ref().or(self.remote.as_ref());
        latest.map_or("", String::as_str)
    }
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
            LoreEvent::BranchListEntry(data) => {
                let latest = Some(data.latest.to_string());
                let (local, remote) = match data.location {
                    LoreBranchLocation::Remote => (None, latest),
                    LoreBranchLocation::Local => (latest, None),
                };
                // Every branch but the default one records the branch points it was created from,
                // its own first.
                let parent = data.stack.as_slice().first();
                Some(Self::Branch(BranchRow {
                    name: data.name.as_str().to_owned(),
                    id: data.id.to_string(),
                    current: data.is_current != 0,
                    default: parent.is_none(),
                    local,
                    remote,
                    parent: parent.map_or_else(String::new, |point| point.branch.to_string()),
                    point: parent.map_or_else(String::new, |point| point.revision.to_string()),
                    creator: data.creator.as_str().to_owned(),
                    created: data.created,
                }))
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

/// The branches view's state.
#[derive(Debug, Default)]
pub struct BranchModel {
    /// Each branch once: the current one, the default one, then the others by name.
    pub rows: Vec<BranchRow>,
    /// What the running call has listed so far.
    read: Vec<BranchRow>,
    pub progress: Progress,
    /// The name of the selected branch.
    pub selected: Option<String>,
}

impl BranchModel {
    /// Marks a call running. The last list stays until the call has finished.
    pub fn start(&mut self) {
        self.read.clear();
        self.progress = Progress::Running;
    }

    pub fn apply(&mut self, message: BranchMessage) {
        match message {
            // A branch both the instance and the server hold is reported by each.
            BranchMessage::Branch(row) => {
                if let Some(known) = self.read.iter_mut().find(|known| known.name == row.name) {
                    known.local = known.local.take().or(row.local);
                    known.remote = known.remote.take().or(row.remote);
                    known.current |= row.current;
                } else {
                    self.read.push(row);
                }
            }
            BranchMessage::Complete(Ok(())) => {
                self.rows = std::mem::take(&mut self.read);
                self.rows.sort_by(|a, b| {
                    let order = |row: &BranchRow| (!row.current, !row.default);
                    order(a).cmp(&order(b)).then_with(|| a.name.cmp(&b.name))
                });
                self.progress = Progress::Done;
            }
            BranchMessage::Complete(Err(error)) => self.progress = Progress::Failed(error),
        }
    }

    pub fn selected_row(&self) -> Option<&BranchRow> {
        self.named(self.selected.as_deref()?)
    }

    /// The branch called `name`, if it is listed.
    pub fn named(&self, name: &str) -> Option<&BranchRow> {
        self.rows.iter().find(|row| row.name == name)
    }

    /// The repository's default branch.
    pub fn default_row(&self) -> Option<&BranchRow> {
        self.rows.iter().find(|row| row.default)
    }

    /// The name of each branch, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|row| row.name.as_str())
    }

    /// The name of the branch whose id is `id`, if it is listed.
    pub fn name_of(&self, id: &str) -> Option<String> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        Some(row.name.clone())
    }

    /// Where the branch whose id is `id` comes in the list, which its colour follows.
    pub fn place_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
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

    /// What the check found, in a sentence or two.
    pub fn summary(&self) -> String {
        let clean = count(self.changes, "file");
        match &self.progress {
            Progress::Idle | Progress::Running => "Checking for conflicts…".to_owned(),
            Progress::Failed(error) => format!("The check for conflicts failed: {error}"),
            Progress::Done if self.conflict_count == 0 => {
                format!("It changes {clean}, with no conflicts.")
            }
            Progress::Done => {
                let changes = match self.changes {
                    0 => String::new(),
                    _ => format!("changes {clean}, and "),
                };
                let mut summary = format!(
                    "It {changes}leaves {} in conflict for you to settle:",
                    count(self.conflict_count, "file")
                );
                for path in &self.conflicts {
                    summary.push_str("\n  ");
                    summary.push_str(path);
                }
                if self.conflict_count > CONFLICTS_SHOWN {
                    let more = self.conflict_count - CONFLICTS_SHOWN;
                    summary.push_str(&format!("\n  and {more} more"));
                }
                summary
            }
        }
    }
}
