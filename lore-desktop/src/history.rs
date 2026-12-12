// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The history's model: the revisions of a repository's branches, or of one file, and the files
//! one of them changed, folded from the events of `revision history`, `file history` and
//! `revision info`.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::collections::HashMap;
use std::collections::HashSet;

use lore::interface::LoreEvent;
use lore::interface::LoreFileAction;
use lore::interface::LoreMetadata;
use lore::interface::metadata;

use crate::status::Progress;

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

    /// What the message says below its summary.
    pub fn description(&self) -> &str {
        self.message
            .split_once('\n')
            .map_or("", |(_, description)| description.trim())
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
        let revision = |number, revision: String, parents: Vec<String>| {
            Some(Self::Revision(RevisionRow {
                number,
                revision,
                parents,
                ..Default::default()
            }))
        };
        match event {
            LoreEvent::RevisionHistoryEntry(data) => {
                let parents = data.parent.iter().filter(|parent| !parent.is_zero());
                revision(
                    data.revision_number,
                    data.revision.to_string(),
                    parents.map(ToString::to_string).collect(),
                )
            }
            LoreEvent::FileHistory(data) => {
                let parents = data.parent.iter().filter(|parent| !parent.is_zero());
                revision(
                    data.revision_number,
                    data.revision.to_string(),
                    parents.map(ToString::to_string).collect(),
                )
            }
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

/// The revisions read, and the changes of the selected one.
#[derive(Debug, Default)]
pub struct HistoryModel {
    /// Newest first, with every revision before its parents once [`HistoryModel::add`] put them
    /// in order.
    pub revisions: Vec<RevisionRow>,
    pub progress: Progress,
    /// The hash of the revision whose changes are shown.
    pub selected: Option<String>,
    pub changes: Vec<ChangeRow>,
    pub changes_progress: Progress,
}

impl HistoryModel {
    /// Clears the last history, for a new call.
    pub fn start(&mut self) {
        *self = Self {
            progress: Progress::Running,
            ..Self::default()
        };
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
            (HistoryMessage::Complete(Ok(())), _) => self.progress = Progress::Done,
            (HistoryMessage::Complete(Err(error)), _) => self.progress = Progress::Failed(error),
            // Metadata before any revision, and changes, belong to no row of the list.
            _ => {}
        }
    }

    /// Selects the revision of this hash, for its changes to be read.
    pub fn select(&mut self, revision: &str) {
        self.selected = Some(revision.to_owned());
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

    /// The index of the revision of this hash, if it is listed.
    pub fn position(&self, revision: &str) -> Option<usize> {
        self.revisions
            .iter()
            .position(|row| row.revision == revision)
    }

    /// The parents of merges that are not listed themselves, newest merge first. A branch's
    /// history follows its own line, so these lead to the branches merged in.
    pub fn merged_parents(&self) -> Vec<String> {
        let listed = self.indexes();
        let mut parents: Vec<String> = Vec::new();
        for parent in self.revisions.iter().flat_map(|r| r.parents.iter().skip(1)) {
            if !listed.contains_key(parent.as_str()) && !parents.contains(parent) {
                parents.push(parent.clone());
            }
        }
        parents
    }

    /// Adds `rows`, leaving out those listed already, and puts them all in order: newest first,
    /// with every revision before its parents whatever their clocks say.
    pub fn add(&mut self, rows: Vec<RevisionRow>) {
        let mut listed: HashSet<String> =
            self.revisions.iter().map(|r| r.revision.clone()).collect();
        let new = rows.into_iter();
        self.revisions
            .extend(new.filter(|row| listed.insert(row.revision.clone())));
        let order = {
            let parents = self.parent_indexes();
            let mut children = vec![0_usize; self.revisions.len()];
            for &parent in parents.iter().flatten() {
                children[parent] += 1;
            }
            let entry = |index: usize| (self.revisions[index].timestamp, Reverse(index));
            let mut ready: BinaryHeap<_> = (0..children.len())
                .filter(|&index| children[index] == 0)
                .map(entry)
                .collect();
            let mut order = Vec::with_capacity(children.len());
            while let Some((_, Reverse(index))) = ready.pop() {
                order.push(index);
                for &parent in &parents[index] {
                    children[parent] -= 1;
                    if children[parent] == 0 {
                        ready.push(entry(parent));
                    }
                }
            }
            order
        };
        self.revisions = order
            .into_iter()
            .map(|index| std::mem::take(&mut self.revisions[index]))
            .collect();
    }

    fn indexes(&self) -> HashMap<&str, usize> {
        let rows = self.revisions.iter().enumerate();
        rows.map(|(index, row)| (row.revision.as_str(), index))
            .collect()
    }

    /// The indexes of each revision's parents that are listed.
    fn parent_indexes(&self) -> Vec<Vec<usize>> {
        let indexes = self.indexes();
        let listed = |parent: &String| indexes.get(parent.as_str()).copied();
        self.revisions
            .iter()
            .map(|row| row.parents.iter().filter_map(listed).collect())
            .collect()
    }

    /// Which of the revisions listed `tip` holds: itself, and all that led to it.
    pub fn held_by(&self, tip: &str) -> Vec<bool> {
        let parents = self.parent_indexes();
        let mut held = vec![false; self.revisions.len()];
        let mut waiting: Vec<usize> = self.position(tip).into_iter().collect();
        while let Some(index) = waiting.pop() {
            if !std::mem::replace(&mut held[index], true) {
                waiting.extend(&parents[index]);
            }
        }
        held
    }

    /// The revisions on the line of first parents down from `tip` that `base` does not hold, or
    /// that are on the branch of `tip` where there is no base. Empty where `base` is not listed.
    pub fn beyond(&self, tip: &str, base: Option<&str>) -> Vec<String> {
        let held = match base {
            Some(base) if self.position(base).is_none() => return Vec::new(),
            Some(base) => self.held_by(base),
            None => Vec::new(),
        };
        let indexes = self.indexes();
        let mut found = Vec::new();
        let mut next = indexes.get(tip).copied();
        let branch = next.map(|index| self.revisions[index].branch.as_str());
        while let Some(index) = next {
            let row = &self.revisions[index];
            let reached = match base {
                Some(_) => held[index],
                None => Some(row.branch.as_str()) != branch,
            };
            if reached {
                break;
            }
            found.push(row.revision.clone());
            next = row
                .parents
                .first()
                .and_then(|parent| indexes.get(parent.as_str()).copied());
        }
        found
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
        let branch_of = |revision: &str| name(&self.revisions[self.position(revision)?].branch);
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

/// Some of a history's revisions, by their indexes in it, with the graph beside them.
#[derive(Debug, Default)]
pub struct Listing {
    pub rows: Vec<usize>,
    pub graph: Vec<GraphRow>,
    /// How many lanes the graph takes.
    pub lanes: usize,
}

impl Listing {
    /// The first `limit` revisions of `history` that `keep` keeps, with their graph.
    pub fn new(history: &HistoryModel, limit: usize, keep: impl Fn(usize) -> bool) -> Self {
        let rows: Vec<usize> = (0..history.revisions.len())
            .filter(|&index| keep(index))
            .take(limit)
            .collect();
        let revisions: Vec<&RevisionRow> = rows
            .iter()
            .map(|&index| &history.revisions[index])
            .collect();
        let graph = graph(&revisions);
        let lanes = graph
            .iter()
            .flat_map(|row| {
                let lines = row.lower.iter().chain(&row.upper);
                lines.map(|line| line.to).chain([row.node])
            })
            .max()
            .map_or(0, |last| last + 1);
        Self { rows, graph, lanes }
    }
}

/// One line of the graph through half a row, from a lane at its top to a lane at its bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub from: usize,
    pub to: usize,
    /// The row of the revision whose branch the line belongs to; `None` where a merge brought in
    /// a branch that is not listed.
    pub owner: Option<usize>,
}

/// The graph beside one revision of the list: lanes, numbered from the left, each the line of
/// revisions down to a parent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphRow {
    /// The lane the revision's node is drawn in.
    pub node: usize,
    /// The lines in the row's upper half, down to the node's height.
    pub upper: Vec<Line>,
    /// The lines in the row's lower half, from the node's height down.
    pub lower: Vec<Line>,
}

/// Lays out the graph of `revisions`, newest first: each revision joins the lanes that led to
/// it, continues in its lane to its first parent, and opens a lane to each other parent. A
/// revision on another branch than the lanes that led to it takes a lane of its own, so a branch
/// is seen to leave the one it came from. A parent outside the list runs to the bottom of the
/// list.
#[lore_macro::test_pub]
pub fn graph(revisions: &[&RevisionRow]) -> Vec<GraphRow> {
    /// The revision a lane leads down to, and the row its line belongs to.
    type Lane<'a> = Option<(&'a str, Option<usize>)>;
    let indexes: HashMap<&str, usize> = revisions
        .iter()
        .enumerate()
        .map(|(index, row)| (row.revision.as_str(), index))
        .collect();
    let mut lanes: Vec<Lane<'_>> = Vec::new();
    let mut rows = Vec::with_capacity(revisions.len());
    for (index, revision) in revisions.iter().enumerate() {
        let here = revision.revision.as_str();
        let node = lanes
            .iter()
            .position(|lane| {
                lane.is_some_and(|(leads_to, owner)| {
                    leads_to == here
                        && owner.is_some_and(|row| revisions[row].branch == revision.branch)
                })
            })
            .or_else(|| lanes.iter().position(Option::is_none))
            .unwrap_or(lanes.len());
        if node == lanes.len() {
            lanes.push(None);
        }
        let mut row = GraphRow {
            node,
            ..GraphRow::default()
        };
        for (from, lane) in lanes.iter_mut().enumerate() {
            let Some((leads_to, owner)) = *lane else {
                continue;
            };
            let joins = leads_to == here;
            let to = if joins { node } else { from };
            row.upper.push(Line { from, to, owner });
            if joins {
                *lane = None;
            }
        }
        for (order, parent) in revision.parents.iter().enumerate() {
            let parent = parent.as_str();
            let leads_there = |lane: &Lane<'_>| lane.is_some_and(|(to, _)| to == parent);
            // A merged branch's line is its own; the rest continue the revision's.
            let owner = if order == 0 {
                Some(index)
            } else {
                indexes.get(parent).copied()
            };
            let to = if order == 0 {
                node
            } else if let Some(lane) = lanes.iter().position(leads_there) {
                lane
            } else if let Some(free) = lanes.iter().position(Option::is_none) {
                free
            } else {
                lanes.push(None);
                lanes.len() - 1
            };
            if lanes[to].is_none() {
                lanes[to] = Some((parent, owner));
            }
            row.lower.push(Line {
                from: node,
                to,
                owner,
            });
        }
        for (lane, leads_to) in lanes.iter().enumerate() {
            if let Some((_, owner)) = *leads_to
                && !row.lower.iter().any(|line| line.to == lane)
            {
                row.lower.push(Line {
                    from: lane,
                    to: lane,
                    owner,
                });
            }
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(row);
    }
    rows
}
