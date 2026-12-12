// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The locks view's model: the file locks the remote holds, folded from the events of `lock file
//! query`.

use std::collections::BTreeSet;

use lore::interface::LoreEvent;

use crate::status::Progress;

/// One file lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockRow {
    /// The locked path, relative to the instance's root.
    pub path: String,
    /// The id of the branch the lock is on.
    pub branch: String,
    /// The identity of the user holding the lock.
    pub owner: String,
    /// When the lock was taken, in milliseconds since the Unix epoch.
    pub locked_at: u64,
}

/// What a lock query reports, copied out of its events.
#[derive(Debug, Clone, PartialEq)]
pub enum LockMessage {
    Lock(LockRow),
    /// The call finished: `Err` carries the library's error message.
    Complete(Result<(), String>),
}

impl LockMessage {
    pub fn from_event(event: &LoreEvent) -> Option<Self> {
        match event {
            LoreEvent::LockFileQuery(data) => Some(Self::Lock(LockRow {
                path: data.path.as_str().to_owned(),
                branch: data.branch.to_string(),
                owner: data.owner.as_str().to_owned(),
                locked_at: data.locked_at,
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

/// The locks view's state: the last query's locks, and the rows selected among them.
#[derive(Debug, Default)]
pub struct LockModel {
    /// The locks on every branch, by path.
    pub rows: Vec<LockRow>,
    /// What the running query has reported so far.
    read: Vec<LockRow>,
    pub progress: Progress,
    /// Indexes into `rows`, cleared whenever those change.
    selected: BTreeSet<usize>,
}

impl LockModel {
    /// Marks a query running. The last one's locks stay until it has finished.
    pub fn start(&mut self) {
        self.read.clear();
        self.progress = Progress::Running;
    }

    pub fn apply(&mut self, message: LockMessage) {
        match message {
            LockMessage::Lock(row) => self.read.push(row),
            LockMessage::Complete(Ok(())) => {
                self.rows = std::mem::take(&mut self.read);
                self.rows
                    .sort_unstable_by(|a, b| (&a.path, &a.branch).cmp(&(&b.path, &b.branch)));
                self.selected.clear();
                self.progress = Progress::Done;
            }
            LockMessage::Complete(Err(error)) => self.progress = Progress::Failed(error),
        }
    }

    /// The lock on the file at `path`: the one on `branch` where there are several.
    pub fn on(&self, path: &str, branch: &str) -> Option<&LockRow> {
        let first = self.rows.partition_point(|row| row.path.as_str() < path);
        let locks = self.rows[first..].iter().take_while(|row| row.path == path);
        let mut locks = locks.peekable();
        let any = locks.peek().copied();
        locks.find(|row| row.branch == branch).or(any)
    }

    /// Selects the row at `index`, or clears it if it was selected.
    pub fn toggle(&mut self, index: usize) {
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    /// The selected locks, by path.
    pub fn selected(&self) -> impl Iterator<Item = &LockRow> {
        self.selected.iter().map(|&index| &self.rows[index])
    }
}
