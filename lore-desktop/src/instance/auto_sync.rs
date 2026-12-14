// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! Syncing an instance with its remote on its own: pushing its commits and publishing its
//! branch as they are made, and taking the remote's commits as they come, while nothing local
//! stands in the way.

use eframe::egui;

use super::Instance;
use crate::library::Library;
use crate::status::RemoteState;
use crate::status::RevisionSummary;
use crate::status::Section;
use crate::worker::Change;

/// What the automatic sync knows of its own work.
#[derive(Debug, Default)]
pub struct AutoSync {
    /// A change it started is running.
    pub running: bool,
    /// How the instance stood when it last acted, so it doesn't try the same again.
    tried: Option<Tried>,
    /// Why it waits until something changes.
    pub waiting: Option<String>,
    /// The last change it started failed, so it tries once more when the window gains focus.
    failed: bool,
}

/// How an instance stood when the automatic sync acted on it.
#[derive(Debug, PartialEq)]
struct Tried {
    remote: RemoteState,
    revision: String,
    local: String,
    pushed: Option<String>,
    changed: usize,
    staged: usize,
}

impl Tried {
    fn of(revision: &RevisionSummary, changed: usize, staged: usize) -> Self {
        Self {
            remote: revision.remote,
            revision: revision.revision.clone(),
            local: revision.local.clone(),
            pushed: revision.pushed.clone(),
            changed,
            staged,
        }
    }

    /// Whether the instance, at `revision` with `changed` files of which `staged` are ticked,
    /// stands as it did.
    fn matches(&self, revision: &RevisionSummary, changed: usize, staged: usize) -> bool {
        self.remote == revision.remote
            && self.revision == revision.revision
            && self.local == revision.local
            && self.pushed == revision.pushed
            && self.changed == changed
            && self.staged == staged
    }
}

/// What the automatic sync does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Push,
    Sync,
    /// Nothing until something changes, for this reason.
    Wait(&'static str),
    /// Nothing: the instance is in sync, or the remote can't be reached.
    Nothing,
}

/// What the automatic sync does for a branch that stands `remote` against its remote, with files
/// ticked for the next commit where `staged`, and the instance on the branch's latest revision
/// where `at_latest`.
pub fn next_step(remote: RemoteState, staged: bool, at_latest: bool) -> Step {
    match remote {
        // A branch the remote doesn't have yet is published, as its commits would be.
        RemoteState::Ahead | RemoteState::NoBranch => Step::Push,
        // A sync goes to the latest revision, away from the older one the user went to.
        RemoteState::Behind if !at_latest => {
            Step::Wait("At an older version; Sync returns to the latest")
        }
        // The library refuses to sync over staged files.
        RemoteState::Behind if staged => Step::Wait(
            "Untick the files to take the remote's commits, or commit and press Sync to merge",
        ),
        RemoteState::Behind => Step::Sync,
        // A merge may conflict, so the user starts it.
        RemoteState::Diverged => {
            Step::Wait("Your commits and the remote's both moved. Sync merges them.")
        }
        RemoteState::InSync | RemoteState::Unavailable | RemoteState::Unauthorized => Step::Nothing,
    }
}

impl Instance {
    /// Pushes or syncs the instance where it stands apart from its remote and nothing stops it,
    /// unless its automatic sync is paused in the `library`.
    #[lore_macro::test_pub]
    pub(super) fn auto_sync(&mut self, ctx: &egui::Context, library: &Library) {
        if !self.idle()
            || !self.opened
            || self.status.local_only()
            || self.merging().is_some()
            || library.is_paused(self.path())
            // A dialog open is about the instance as it stands.
            || ctx.memory(|memory| memory.top_modal_layer().is_some())
        {
            return;
        }
        let Some(revision) = &self.status.revision else {
            return;
        };
        let changed = self.status.changed();
        let staged = self.status.files(Section::Staged).len();
        let tried = self.auto.tried.as_ref();
        if tried.is_some_and(|tried| tried.matches(revision, changed, staged)) {
            return;
        }
        let tried = Tried::of(revision, changed, staged);
        let change = match next_step(revision.remote, staged > 0, self.at_latest()) {
            Step::Push => self.push(),
            Step::Sync => Change::Sync(String::new()),
            Step::Wait(reason) => {
                self.auto.tried = Some(tried);
                self.auto.waiting = Some(reason.to_owned());
                return;
            }
            // A return to the standing before is a new one, after the remote was away.
            Step::Nothing => {
                self.auto_sync_again();
                return;
            }
        };
        self.auto.tried = Some(tried);
        self.auto.waiting = None;
        self.auto.failed = false;
        self.run(ctx, false, change);
        self.auto.running = self.status.is_running();
    }

    /// Keeps what a change the automatic sync started failed at out of the way, as the reason it
    /// waits. It tries again once the instance stands otherwise, or the window gains focus.
    #[lore_macro::test_pub]
    pub(super) fn auto_sync_finished(&mut self) {
        if !std::mem::take(&mut self.auto.running) {
            return;
        }
        if let Some(problem) = self.status.problem() {
            self.auto.waiting = Some(problem.to_owned());
            self.auto.failed = true;
            self.status.dismiss_problem();
        }
    }

    /// Lets the automatic sync try once more what failed, as the window gained focus.
    pub(super) fn auto_sync_focused(&mut self) {
        if self.auto.failed {
            self.auto_sync_again();
        }
    }

    /// Asks the automatic sync to look again, as after it is resumed.
    pub(super) fn auto_sync_again(&mut self) {
        self.auto = AutoSync {
            running: self.auto.running,
            ..AutoSync::default()
        };
    }
}
