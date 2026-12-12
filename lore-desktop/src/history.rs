// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The history view's model: a branch's revisions, and the files one of them changed, folded from
//! the events of `revision history` and `revision info`.

use std::collections::BTreeSet;

use lore::interface::LoreEvent;
use lore::interface::LoreFileAction;
use lore::interface::LoreMetadata;
use lore::interface::metadata;

use crate::status::Progress;
use crate::status::User;

/// One revision of the history.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionRow {
    pub number: u64,
    pub revision: String,
    /// The direct parent, and the other parent of a merge.
    pub parents: Vec<String>,
    pub message: String,
    /// When the revision was committed, in milliseconds since the Unix epoch.
    pub timestamp: Option<u64>,
    pub created_by: String,
    /// The id of the branch the revision was committed on.
    pub branch: String,
}

impl RevisionRow {
    /// The first line of the message, for the list.
    pub fn summary(&self) -> &str {
        self.message.lines().next().unwrap_or("")
    }
}

/// One file a revision changed against its parent.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeRow {
    pub path: String,
    /// The previous path of a moved file.
    pub from_path: Option<String>,
    pub action: LoreFileAction,
    pub size: u64,
}

/// What a history or revision info call reports, copied out of its events.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryMessage {
    Revision(RevisionRow),
    /// A metadata entry of the revision reported last.
    Message(String),
    Timestamp(u64),
    CreatedBy(String),
    /// The id of the branch the revision reported last was committed on.
    Branch(String),
    Change(ChangeRow),
    /// The call finished: `Err` carries the library's error message.
    Complete(Result<(), String>),
}

impl HistoryMessage {
    /// The message for `event`, or `None` for an event the history view does not show.
    pub fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::RevisionHistoryEntry(data) => Some(Self::Revision(RevisionRow {
                number: data.revision_number,
                revision: data.revision.to_string(),
                parents: data
                    .parent
                    .iter()
                    .filter(|parent| !parent.is_zero())
                    .map(ToString::to_string)
                    .collect(),
                ..Default::default()
            })),
            LoreEvent::Metadata(data) => match (data.key.as_str(), &data.value) {
                (metadata::MESSAGE, LoreMetadata::String(value)) => {
                    Some(Self::Message(value.as_str().to_owned()))
                }
                (metadata::TIMESTAMP, LoreMetadata::Numeric(value)) => {
                    Some(Self::Timestamp(*value))
                }
                (metadata::CREATED_BY, LoreMetadata::String(value)) => {
                    Some(Self::CreatedBy(value.as_str().to_owned()))
                }
                (metadata::BRANCH, LoreMetadata::Context(id)) => Some(Self::Branch(id.to_string())),
                _ => None,
            },
            // A directory's entry repeats what its files say.
            LoreEvent::RevisionInfoDelta(data) if data.flag_file != 0 => {
                Some(Self::Change(ChangeRow {
                    path: data.path.as_str().to_owned(),
                    from_path: (!data.from_path.is_empty())
                        .then(|| data.from_path.as_str().to_owned()),
                    action: data.action,
                    size: data.size,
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

/// The history view's state: the revisions of the last history call, and the changes of the
/// selected one.
#[derive(Debug, Default)]
pub struct HistoryModel {
    pub revisions: Vec<RevisionRow>,
    pub progress: Progress,
    /// The index of the revision whose changes are shown.
    pub selected: Option<usize>,
    pub changes: Vec<ChangeRow>,
    pub changes_progress: Progress,
    /// The indexes of the revisions whose whole message the list shows.
    pub expanded: BTreeSet<usize>,
    /// The graph beside each revision, laid out once the history is read.
    pub graph: Vec<GraphRow>,
}

impl HistoryModel {
    /// Clears the last history, for a new call.
    pub fn start(&mut self) {
        self.revisions.clear();
        self.expanded.clear();
        self.graph.clear();
        self.selected = None;
        self.changes.clear();
        self.changes_progress = Progress::Idle;
        self.progress = Progress::Running;
    }

    /// Folds one message of the history call into the state.
    pub fn apply(&mut self, message: HistoryMessage) {
        let last = self.revisions.last_mut();
        match (message, last) {
            (HistoryMessage::Revision(row), _) => self.revisions.push(row),
            (HistoryMessage::Message(text), Some(row)) => row.message = text,
            (HistoryMessage::Timestamp(time), Some(row)) => row.timestamp = Some(time),
            (HistoryMessage::CreatedBy(user), Some(row)) => row.created_by = user,
            (HistoryMessage::Branch(id), Some(row)) => row.branch = id,
            (HistoryMessage::Complete(Ok(())), _) => {
                self.graph = graph(&self.revisions);
                self.progress = Progress::Done;
            }
            (HistoryMessage::Complete(Err(error)), _) => self.progress = Progress::Failed(error),
            // Metadata before any revision, and changes, belong to no row of the list.
            _ => {}
        }
    }

    /// Selects the revision at `index`, for its changes to be read.
    pub fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.changes.clear();
        self.changes_progress = Progress::Running;
    }

    /// Folds one message of the selected revision's info call into the state.
    pub fn apply_changes(&mut self, message: HistoryMessage) {
        match message {
            HistoryMessage::Change(row) => self.changes.push(row),
            HistoryMessage::Complete(Ok(())) => {
                self.changes.sort_unstable_by(|a, b| a.path.cmp(&b.path));
                self.changes_progress = Progress::Done;
            }
            HistoryMessage::Complete(Err(error)) => {
                self.changes_progress = Progress::Failed(error);
            }
            _ => {}
        }
    }

    pub fn selected_revision(&self) -> Option<&RevisionRow> {
        self.revisions.get(self.selected?)
    }

    /// The other parents of the merges listed that are not listed themselves, newest merge first.
    /// A branch's history follows its own line, so these lead to the branches merged in.
    pub fn merged_parents(&self) -> Vec<String> {
        let listed: BTreeSet<&str> = self.revisions.iter().map(|r| r.revision.as_str()).collect();
        let mut parents: Vec<String> = Vec::new();
        for parent in self.revisions.iter().flat_map(|r| r.parents.iter().skip(1)) {
            if !listed.contains(parent.as_str()) && !parents.contains(parent) {
                parents.push(parent.clone());
            }
        }
        parents
    }

    /// Inserts `rows`, a merged branch's revisions read from `parent` down, after the merge that
    /// has `parent` as its other parent, leaving out those listed already. The selection and the
    /// expanded rows stay on their revisions, and the graph is laid out again.
    pub fn insert_merged(&mut self, parent: &str, rows: Vec<RevisionRow>) {
        let Some(merge) = self
            .revisions
            .iter()
            .position(|r| r.parents.iter().skip(1).any(|p| p == parent))
        else {
            return;
        };
        let listed: BTreeSet<String> = self.revisions.iter().map(|r| r.revision.clone()).collect();
        let rows: Vec<RevisionRow> = rows
            .into_iter()
            .filter(|row| !listed.contains(&row.revision))
            .collect();
        let at = merge + 1;
        let count = rows.len();
        let shift = |index: usize| if index >= at { index + count } else { index };
        self.selected = self.selected.map(shift);
        self.expanded = self.expanded.iter().map(|&index| shift(index)).collect();
        self.revisions.splice(at..at, rows);
        self.graph = graph(&self.revisions);
    }

    /// Shows the revision at `index` with its whole message, or with its summary alone if it was.
    pub fn toggle_expanded(&mut self, index: usize) {
        if !self.expanded.remove(&index) {
            self.expanded.insert(index);
        }
    }

    /// How many lines the revision at `index` takes in the list: its message's, up to
    /// [`EXPANDED_LINES`], once expanded, and one otherwise.
    pub fn row_lines(&self, index: usize) -> usize {
        if !self.expanded.contains(&index) {
            return 1;
        }
        self.revisions[index]
            .message
            .trim_end()
            .lines()
            .count()
            .clamp(1, EXPANDED_LINES)
    }

    /// The message shown for a merge committed without one, worded as the CLI words it:
    /// `Merge <source> into <target>`. Each side is named by its branch, with `name` giving a
    /// branch's name from its id, or by its revision where that isn't known. `None` for a
    /// revision with a message or a single parent, or when neither branch is known.
    pub fn merge_message(
        &self,
        index: usize,
        name: impl Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let row = self.revisions.get(index)?;
        let [parent, merged] = row.parents.as_slice() else {
            return None;
        };
        if !row.message.is_empty() {
            return None;
        }
        let branch_of = |revision: &str| {
            let row = self
                .revisions
                .iter()
                .find(|row| row.revision == *revision)?;
            name(&row.branch)
        };
        let target = branch_of(parent);
        let source = branch_of(merged);
        if target.is_none() && source.is_none() {
            return None;
        }
        let source = source.unwrap_or_else(|| short(merged).to_owned());
        let target = target.unwrap_or_else(|| short(parent).to_owned());
        Some(format!("Merge {source} into {target}"))
    }
}

/// The start of a revision hash, enough to tell revisions apart in a line of text.
pub fn short(revision: &str) -> &str {
    &revision[..revision.len().min(12)]
}

/// The most lines of a message an expanded revision shows in the list; the details below it show
/// the rest.
pub const EXPANDED_LINES: usize = 12;

/// The graph beside one revision of the list: lanes, numbered from the left, each the line of
/// revisions down to a parent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphRow {
    /// The lane the revision's node is drawn in.
    pub node: usize,
    /// The lines in the row's upper half, from a lane at the top to a lane at the node's height.
    pub upper: Vec<(usize, usize)>,
    /// The lines in the row's lower half, from a lane at the node's height to a lane at the
    /// bottom.
    pub lower: Vec<(usize, usize)>,
}

/// Lays out the graph of `revisions`, newest first: each revision joins the lanes that led to
/// it, continues in its lane to its first parent, and opens a lane to each other parent. A parent
/// outside the list runs to the bottom of the list.
#[lore_macro::test_pub]
pub fn graph(revisions: &[RevisionRow]) -> Vec<GraphRow> {
    // Each lane holds the revision it leads down to; `None` is free.
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::with_capacity(revisions.len());
    for revision in revisions {
        let here = Some(revision.revision.as_str());
        let node = lanes
            .iter()
            .position(|lane| *lane == here)
            .or_else(|| lanes.iter().position(Option::is_none))
            .unwrap_or(lanes.len());
        if node == lanes.len() {
            lanes.push(None);
        }
        let mut row = GraphRow {
            node,
            ..GraphRow::default()
        };
        for (lane, leads_to) in lanes.iter_mut().enumerate() {
            match *leads_to {
                Some(_) if *leads_to == here => {
                    row.upper.push((lane, node));
                    *leads_to = None;
                }
                Some(_) => row.upper.push((lane, lane)),
                None => {}
            }
        }
        for (index, parent) in revision.parents.iter().enumerate() {
            let parent = Some(parent.as_str());
            let lane = if index == 0 && lanes[node].is_none() {
                node
            } else if let Some(lane) = lanes.iter().position(|lane| *lane == parent) {
                lane
            } else if let Some(free) = lanes.iter().position(Option::is_none) {
                free
            } else {
                lanes.push(None);
                lanes.len() - 1
            };
            lanes[lane] = parent;
            row.lower.push((node, lane));
        }
        for (lane, leads_to) in lanes.iter().enumerate() {
            if leads_to.is_some() && !row.lower.iter().any(|(_, to)| *to == lane) {
                row.lower.push((lane, lane));
            }
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(row);
    }
    rows
}

impl RevisionRow {
    /// Whether the message holds more than its summary.
    pub fn has_description(&self) -> bool {
        self.message.trim_end().lines().nth(1).is_some()
    }

    /// Whether `user` made the revision.
    pub fn made_by(&self, user: Option<&User>) -> bool {
        user.is_some_and(|user| !user.id.is_empty() && user.id == self.created_by)
    }
}
