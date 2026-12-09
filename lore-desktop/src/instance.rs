// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! One repository instance's tab: its status, changes, sync and account.

use std::sync::mpsc;

use eframe::egui;
use egui_extras::Column;
use egui_extras::TableBuilder;
use lore::branch::LoreBranchDiffArgs;
use lore::branch::LoreBranchListArgs;
use lore::file::DEFAULT_CONTEXT_LINES;
use lore::file::LoreFileDiffArgs;
use lore::interface::LoreArray;
use lore::interface::LoreFileAction;
use lore::lock::LoreLockFileQueryArgs;
use lore::notification::LoreNotificationSubscribeArgs;
use lore::notification::LoreNotificationUnsubscribeArgs;
use lore::revision::LoreRevisionHistoryArgs;
use lore::revision::LoreRevisionInfoArgs;

use crate::branches::BranchMessage;
use crate::branches::BranchModel;
use crate::branches::CONFLICTS_SHOWN;
use crate::branches::MergeCheck;
use crate::branches::MergeCheckMessage;
use crate::branches::check_branch_name;
use crate::conflict::ConflictEditor;
use crate::conflict::Content;
use crate::conflict::Side;
use crate::conflict::marked_up;
use crate::diff::DIFF_CAP;
use crate::diff::DiffMessage;
use crate::diff::DiffModel;
use crate::diff::RowKind;
use crate::files::FileTree;
use crate::files::IgnoreFile;
use crate::files::Mark;
use crate::files::PREVIEW_CAP;
use crate::files::Preview;
use crate::files::Staged;
use crate::files::TextPreview;
use crate::files::add_ignore_rule;
use crate::files::read_preview;
use crate::history::EXPANDED_LINES;
use crate::history::GraphRow;
use crate::history::HistoryMessage;
use crate::history::HistoryModel;
use crate::home::HomeAction;
use crate::home::HomeState;
use crate::library::Library;
use crate::locks::LockMessage;
use crate::locks::LockModel;
use crate::notify::Live;
use crate::notify::LiveModel;
use crate::notify::NotifyMessage;
use crate::status::Progress;
use crate::status::RemoteState;
use crate::status::Section;
use crate::status::StatusMessage;
use crate::status::StatusModel;
use crate::status::action_label;
use crate::theme;
use crate::worker::Change;
use crate::worker::StatusRequest;
use crate::worker::absolute_path;
use crate::worker::drain;
use crate::worker::repainting_channel;
use crate::worker::spawn_read;
use crate::worker::spawn_status;

/// The height of a row in a list, which fits a checkbox or button, and of a line of text or diff.
const ROW_HEIGHT: f32 = 26.0;
const LINE_HEIGHT: f32 = 18.0;

/// The most characters a commit summary takes, so it fits one line of a revision list.
const SUMMARY_LIMIT: usize = 72;

/// The width of one lane of the history's graph.
const LANE_WIDTH: f32 = 12.0;

/// The most merged branches the history reads for its graph, and the most revisions of each.
const MERGED_BRANCHES: usize = 20;
const MERGED_LIMIT: u32 = 200;

/// Why what needs a remote is off for a repository with only local data.
const NO_REMOTE: &str = "This repository has only local data: there is no remote";

/// The colour of added lines and files.
const ADDED: egui::Color32 = egui::Color32::from_rgb(0x3f, 0xa3, 0x4d);

/// One repository instance and its status.
#[lore_macro::test_pub]
pub struct Instance {
    instance_path: String,
    status: StatusModel,
    /// Messages of the running call, sent from the library's threads.
    messages: Option<mpsc::Receiver<StatusMessage>>,
    /// The commit message's first line.
    commit_summary: String,
    /// The commit message's body, after a blank line.
    commit_description: String,
    /// The running call commits: its message is cleared once the commit succeeds.
    committing: bool,
    /// The running call moves the branch or changes which one is current, so the history and
    /// branches are read again once it succeeds.
    moves_branch: bool,
    /// The running call takes or releases locks, so the locks are read again once it succeeds.
    changes_locks: bool,
    /// A change that discards work, waiting for the user to confirm it.
    pending_confirm: Option<Change>,
    view: View,
    history: HistoryModel,
    /// The branch whose history is shown; empty for the current branch.
    history_branch: String,
    /// Messages of the running history call.
    history_messages: Option<mpsc::Receiver<HistoryMessage>>,
    /// The other parents of merges in the history whose branches are still to be read.
    merged_queue: Vec<String>,
    /// The parent whose branch is being read, and what has been read of it.
    merged_parent: String,
    merged_read: HistoryModel,
    merged_messages: Option<mpsc::Receiver<HistoryMessage>>,
    /// Messages of the running info call on the selected revision.
    changes_messages: Option<mpsc::Receiver<HistoryMessage>>,
    /// The diff shown beside the view it was opened from.
    diff: Option<(View, DiffModel)>,
    diff_messages: Option<mpsc::Receiver<DiffMessage>>,
    branches: BranchModel,
    branch_messages: Option<mpsc::Receiver<BranchMessage>>,
    /// The name typed for a new branch.
    new_branch: String,
    /// The branch a new branch is created from; empty for the current one.
    new_branch_parent: String,
    /// What the merge waiting for confirmation does, as far as it has been read.
    merge_check: MergeCheck,
    merge_check_messages: Option<mpsc::Receiver<MergeCheckMessage>>,
    locks: LockModel,
    lock_messages: Option<mpsc::Receiver<LockMessage>>,
    /// The path typed to lock, relative to the instance's root.
    lock_path: String,
    live: LiveModel,
    live_messages: Option<mpsc::Receiver<NotifyMessage>>,
    /// When the status was last read.
    updated: Option<chrono::DateTime<chrono::Local>>,
    /// The tab holds a repository; until it does, it shows the home page.
    opened: bool,
    home: HomeState,
    /// The path of a repository the tab read for the first time, for the window's list of
    /// repositories opened before.
    newly_read: Option<String>,
    /// The path last given to `newly_read`.
    recorded: Option<String>,
    tree: FileTree,
    /// The preview of the file selected in the tree.
    preview: Option<Preview>,
    /// A Markdown preview shows its source rather than the rendered text.
    markdown_source: bool,
    /// The conflicted file open in the Changes view's editor.
    conflict: Option<ConflictEditor>,
    /// The files the resolve waiting for confirmation covers that still hold conflict markers.
    still_marked: Vec<String>,
    /// The view filter's rules being edited, while the view dialog is open.
    view_rules: Option<String>,
    /// A scan waits for the running call to finish.
    scan_pending: bool,
    /// The instance's view leaves paths out of its working tree.
    custom_view: bool,
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

/// The view a tab shows below its toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Changes,
    Files,
    History,
    Branches,
    Locks,
}

impl Instance {
    pub fn new(instance_path: String) -> Self {
        Self {
            status: StatusModel::default(),
            messages: None,
            commit_summary: String::new(),
            commit_description: String::new(),
            committing: false,
            moves_branch: false,
            changes_locks: false,
            pending_confirm: None,
            view: View::Files,
            history: HistoryModel::default(),
            history_branch: String::new(),
            history_messages: None,
            merged_queue: Vec::new(),
            merged_parent: String::new(),
            merged_read: HistoryModel::default(),
            merged_messages: None,
            changes_messages: None,
            diff: None,
            diff_messages: None,
            branches: BranchModel::default(),
            branch_messages: None,
            new_branch: String::new(),
            new_branch_parent: String::new(),
            merge_check: MergeCheck::default(),
            merge_check_messages: None,
            locks: LockModel::default(),
            lock_messages: None,
            lock_path: String::new(),
            live: LiveModel::default(),
            live_messages: None,
            updated: None,
            opened: !instance_path.trim().is_empty(),
            home: HomeState::default(),
            newly_read: None,
            recorded: None,
            tree: FileTree::default(),
            preview: None,
            markdown_source: false,
            conflict: None,
            still_marked: Vec::new(),
            view_rules: None,
            scan_pending: false,
            custom_view: false,
            instance_path,
        }
    }

    /// The path of a repository the tab has read for the first time since the last call.
    pub fn take_newly_read(&mut self) -> Option<String> {
        self.newly_read.take()
    }

    /// Carries out what the home page asked for.
    fn act(&mut self, ctx: &egui::Context, action: HomeAction) {
        // What the tab showed of the repository it held before.
        self.diff = None;
        self.diff_messages = None;
        self.conflict = None;
        self.preview = None;
        self.tree = FileTree::default();
        self.history = HistoryModel::default();
        self.history_messages = None;
        self.changes_messages = None;
        self.merged_queue.clear();
        self.merged_messages = None;
        self.branches = BranchModel::default();
        self.branch_messages = None;
        self.locks = LockModel::default();
        self.lock_messages = None;
        self.view = View::Files;
        match action {
            HomeAction::Open(path) => {
                self.instance_path = path;
                self.opened = true;
                self.refresh(ctx);
            }
            HomeAction::Create { path, name } => {
                self.instance_path = path;
                self.run(ctx, false, Change::CreateLocal(name));
            }
            HomeAction::Clone {
                path,
                url,
                start_from,
                view,
            } => {
                self.instance_path = path;
                self.run(
                    ctx,
                    false,
                    Change::Clone {
                        url,
                        start_from,
                        view,
                    },
                );
            }
        }
    }

    /// Subscribes to the remote's notifications for the instance, once its status has been read,
    /// replacing a subscription for an instance the tab showed before.
    fn subscribe(&mut self, ctx: &egui::Context) {
        if self.live.path.as_deref() == Some(self.path()) {
            return;
        }
        self.unsubscribe();
        let (sink, receiver) = repainting_channel(ctx);
        let path = self.path().to_owned();
        self.live.start(&path);
        match spawn_read(
            self.path(),
            LoreNotificationSubscribeArgs {}.into(),
            NotifyMessage::from_event,
            NotifyMessage::Failed,
            sink,
        ) {
            Ok(_) => self.live_messages = Some(receiver),
            Err(err) => self.live.apply(NotifyMessage::Failed(format!(
                "could not start a thread: {err}"
            ))),
        }
    }

    /// Ends the tab's subscription, if it has one.
    // ponytail: the library keeps one subscription per repository, so two tabs on instances of
    // the same repository share it, and closing one ends the other's live updates until it
    // switches instance; track subscribers per repository if that matters.
    fn unsubscribe(&mut self) {
        self.live_messages = None;
        let Some(path) = self.live.path.take() else {
            return;
        };
        if self.live.live == Live::On {
            let _ = spawn_read(
                &path,
                LoreNotificationUnsubscribeArgs {}.into(),
                |_| None::<()>,
                |_| (),
                |()| {},
            );
        }
        self.live.live = Live::Off;
    }

    /// The window gained focus, or the tab came into view when `shown`. Without notifications the
    /// views may be out of date, and the tab in view scans for files saved elsewhere meanwhile.
    // ponytail: no file watcher, so a save while the window keeps focus waits for Scan or the
    // next focus; watch the tree (the `notify` crate) if that proves too late.
    pub fn focused(&mut self, shown: bool) {
        self.live.focused();
        self.scan_pending |= shown && self.opened;
    }

    /// Reads the status and every view the tab has read before, as Refresh does.
    fn refresh_views(&mut self, ctx: &egui::Context) {
        self.run(ctx, false, Change::None);
        if self.history.progress != Progress::Idle {
            self.load_history(ctx);
        }
        if self.branches.progress != Progress::Idle {
            self.load_branches(ctx);
        }
        if self.locks.progress != Progress::Idle {
            self.load_locks(ctx);
        }
    }

    /// Reads the locks the remote holds on the current branch, or on every branch while the
    /// current one is not yet known.
    fn load_locks(&mut self, ctx: &egui::Context) {
        if self.locks.progress == Progress::Running || self.path().is_empty() {
            return;
        }
        let branch = self
            .status
            .revision
            .as_ref()
            .map_or("", |revision| revision.branch.as_str());
        let args = LoreLockFileQueryArgs {
            branch: branch.into(),
            owner: "".into(),
            path: "".into(),
        };
        let (sink, receiver) = repainting_channel(ctx);
        self.locks.start();
        match spawn_read(
            self.path(),
            args.into(),
            LockMessage::from_event,
            |error| LockMessage::Complete(Err(error)),
            sink,
        ) {
            Ok(_) => self.lock_messages = Some(receiver),
            Err(err) => self.locks.apply(LockMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
    }

    /// Reads the instance's branches, replacing the last list read.
    fn load_branches(&mut self, ctx: &egui::Context) {
        if self.branches.progress == Progress::Running || self.path().is_empty() {
            return;
        }
        let (sink, receiver) = repainting_channel(ctx);
        self.branches.start();
        match spawn_read(
            self.path(),
            LoreBranchListArgs { archived: 0 }.into(),
            BranchMessage::from_event,
            |error| BranchMessage::Complete(Err(error)),
            sink,
        ) {
            Ok(_) => self.branch_messages = Some(receiver),
            Err(err) => self.branches.apply(BranchMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
    }

    /// Shows the diff of `path`, relative to the instance's root, from the `source` revision to
    /// the `target` one, beside the current view. An empty source is the current revision and an
    /// empty target the working tree, as for `lore file diff`.
    fn open_diff(&mut self, ctx: &egui::Context, path: &str, source: &str, target: &str) {
        let sides = match (source, target) {
            ("", "") => "current revision → working tree".to_owned(),
            (source, target) => format!("{} → {}", short(source), short(target)),
        };
        let args = LoreFileDiffArgs {
            paths: LoreArray::from_vec(vec![absolute_path(self.path(), path)]),
            source_revision: source.into(),
            target_revision: target.into(),
            diff3: 0,
            context_lines: DEFAULT_CONTEXT_LINES,
            ignore_whitespace_eol: 0,
            ignore_whitespace_inline: 0,
        };
        let (sink, receiver) = repainting_channel(ctx);
        let mut diff = DiffModel::start(path.to_owned(), sides);
        // A diff opened before is left to finish; its messages go nowhere.
        match spawn_read(
            self.path(),
            args.into(),
            DiffMessage::from_event,
            |error| DiffMessage::Complete(Err(error)),
            sink,
        ) {
            Ok(_) => self.diff_messages = Some(receiver),
            Err(err) => diff.apply(DiffMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
        self.diff = Some((self.view, diff));
    }

    /// Selects the file at `path` in the tree and reads its preview. With `changes`, a changed
    /// text file shows its diff against the current revision in place of its text.
    fn select_file(&mut self, ctx: &egui::Context, path: String, changes: bool) {
        // egui keeps a decoded image until told to forget it.
        if let Some(Preview::Image { uri, .. }) = &self.preview {
            ctx.forget_image(uri);
        }
        let preview = read_preview(&self.tree.disk_path(&path));
        let textual = matches!(preview, Preview::Text(_) | Preview::Missing);
        if changes && textual && self.tree.mark(&path).is_some() {
            self.open_diff(ctx, &path, "", "");
        } else if matches!(self.diff, Some((View::Files, _))) {
            self.diff = None;
            self.diff_messages = None;
        }
        self.tree.selected = Some(path);
        self.preview = Some(preview);
    }

    /// Reads the selected file's preview again, keeping its diff shown if it was.
    fn reread_selected(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.tree.selected.clone() {
            let changes = matches!(self.diff, Some((View::Files, _)));
            self.select_file(ctx, path, changes);
        }
    }

    /// Reads the history of the branch chosen, or of the current one, replacing the last one
    /// read. A read still running is left to finish; its messages go nowhere.
    fn load_history(&mut self, ctx: &egui::Context) {
        if self.path().is_empty() {
            return;
        }
        if self.branches.progress == Progress::Idle {
            self.load_branches(ctx);
        }
        let (sink, receiver) = repainting_channel(ctx);
        self.history.start();
        self.merged_queue.clear();
        self.merged_messages = None;
        let args = LoreRevisionHistoryArgs {
            branch: self.history_branch.as_str().into(),
            ..Default::default()
        };
        let spawned = spawn_read(
            self.path(),
            args.into(),
            HistoryMessage::from_event,
            |error| HistoryMessage::Complete(Err(error)),
            sink,
        );
        match spawned {
            Ok(_) => self.history_messages = Some(receiver),
            Err(err) => self.history.apply(HistoryMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
    }

    /// Reads the revisions of the next branch merged into the history, from the merge's other
    /// parent down to its branch point, for the graph to show beside its own line.
    fn read_next_merged(&mut self, ctx: &egui::Context) {
        if self.merged_queue.is_empty() {
            return;
        }
        let parent = self.merged_queue.remove(0);
        let (sink, receiver) = repainting_channel(ctx);
        self.merged_read = HistoryModel::default();
        self.merged_read.start();
        let args = LoreRevisionHistoryArgs {
            revision: parent.as_str().into(),
            only_branch: 1,
            length: MERGED_LIMIT,
            ..Default::default()
        };
        let spawned = spawn_read(
            self.path(),
            args.into(),
            HistoryMessage::from_event,
            |error| HistoryMessage::Complete(Err(error)),
            sink,
        );
        self.merged_parent = parent;
        // A read that cannot start leaves that branch out of the graph.
        self.merged_messages = spawned.ok().map(|_| receiver);
    }

    /// Selects the revision at `index` and reads the files it changed against its parent.
    fn select_revision(&mut self, ctx: &egui::Context, index: usize) {
        let Some(revision) = self.history.revisions.get(index) else {
            return;
        };
        let args = LoreRevisionInfoArgs {
            revision: revision.revision.as_str().into(),
            delta: 1,
            metadata: 0,
        };
        let (sink, receiver) = repainting_channel(ctx);
        self.history.select(index);
        // A call on a revision selected before is left to finish; its messages go nowhere.
        let spawned = spawn_read(
            self.path(),
            args.into(),
            HistoryMessage::from_event,
            |error| HistoryMessage::Complete(Err(error)),
            sink,
        );
        match spawned {
            Ok(_) => self.changes_messages = Some(receiver),
            Err(err) => self
                .history
                .apply_changes(HistoryMessage::Complete(Err(format!(
                    "could not start a thread: {err}"
                )))),
        }
    }

    pub fn path(&self) -> &str {
        self.instance_path.trim()
    }

    /// The tab's label: the working tree's directory name.
    pub fn title(&self) -> String {
        let path = self.path().trim_end_matches(['/', '\\']);
        match path.rsplit(['/', '\\']).next() {
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => "New instance".to_owned(),
        }
    }

    /// Reads the status, as Refresh does.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.run(ctx, false, Change::None);
    }

    /// Starts a call that makes `change`, then reads the status. One call runs at a time, so the
    /// client never runs two changes on the instance at once.
    fn run(&mut self, ctx: &egui::Context, scan: bool, change: Change) {
        if self.status.is_running() || self.instance_path.trim().is_empty() {
            return;
        }
        let (sink, receiver) = repainting_channel(ctx);
        self.committing = matches!(change, Change::Commit(_));
        self.changes_locks = matches!(change, Change::Lock(_) | Change::Unlock(_));
        self.moves_branch = !self.changes_locks
            && !matches!(
                change,
                Change::None
                    | Change::Stage(_)
                    | Change::Unstage(_)
                    | Change::Revert(_)
                    | Change::LogIn
                    | Change::LogOut
            );
        let request = StatusRequest {
            instance_path: self.instance_path.trim().to_owned(),
            scan,
            change,
        };
        self.status.start();
        match spawn_status(request, sink) {
            Ok(_) => self.messages = Some(receiver),
            Err(err) => self.status.apply(StatusMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
    }

    /// Folds the messages the running calls have sent since the last frame into the views.
    pub fn drain_messages(&mut self, ctx: &egui::Context, library: &Library) {
        let mut moved = false;
        let mut locked = false;
        let mut read = false;
        let finished = drain(&mut self.messages, |message| {
            // The status read follows only a change that succeeded.
            if message == StatusMessage::Begin {
                moved = self.moves_branch;
                locked = self.changes_locks;
                if self.committing {
                    self.commit_summary.clear();
                    self.commit_description.clear();
                }
            }
            read |= message == StatusMessage::Complete(Ok(()));
            self.status.apply(message);
        });
        if read {
            // A create or clone the home page started is done: the tab holds the repository.
            self.opened = true;
            self.updated = Some(chrono::Local::now());
            if self.recorded.as_deref() != Some(self.path()) {
                self.recorded = Some(self.path().to_owned());
                self.newly_read = self.recorded.clone();
            }
            self.subscribe(ctx);
            let view = std::path::Path::new(self.instance_path.trim()).join(".lore/view");
            self.custom_view = std::fs::read_to_string(view).is_ok_and(|rules| {
                rules.lines().any(|line| {
                    let line = line.trim();
                    !line.is_empty() && !line.starts_with('#')
                })
            });
            self.tree.open(self.instance_path.trim());
            self.tree.set_changes(
                Section::ALL
                    .into_iter()
                    .flat_map(|section| self.status.files(section)),
            );
            if self.view == View::Files {
                self.reread_selected(ctx);
            }
            // The toolbar's branch switcher lists them.
            if self.branches.progress == Progress::Idle {
                self.load_branches(ctx);
            }
        }
        if finished && self.status.is_running() {
            self.status.apply(StatusMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        // A create or clone that failed leaves the tab on the home page, with the reason.
        if !self.opened
            && let Progress::Failed(error) = &self.status.progress
        {
            self.home.error = Some(error.clone());
            self.status = StatusModel::default();
            self.instance_path.clear();
        }
        self.home.drain(ctx, library);
        let finished = drain(&mut self.history_messages, |message| {
            self.history.apply(message);
        });
        if finished && self.history.progress == Progress::Running {
            self.history.apply(HistoryMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        if finished && self.history.progress == Progress::Done {
            // ponytail: one level of merges, the first MERGED_BRANCHES; a branch merged into a
            // merged branch keeps a lane that runs to the bottom.
            self.merged_queue = self.history.merged_parents();
            self.merged_queue.truncate(MERGED_BRANCHES);
            self.read_next_merged(ctx);
        }
        let read = &mut self.merged_read;
        if drain(&mut self.merged_messages, |message| read.apply(message)) {
            if self.merged_read.progress == Progress::Done {
                let rows = std::mem::take(&mut self.merged_read.revisions);
                self.history.insert_merged(&self.merged_parent, rows);
            }
            self.read_next_merged(ctx);
        }
        let finished = drain(&mut self.changes_messages, |message| {
            self.history.apply_changes(message);
        });
        if finished && self.history.changes_progress == Progress::Running {
            self.history.apply_changes(HistoryMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        if let Some((_, diff)) = &mut self.diff {
            let finished = drain(&mut self.diff_messages, |message| diff.apply(message));
            if finished && diff.progress == Progress::Running {
                diff.apply(DiffMessage::Complete(Err(
                    "the call ended without reporting".to_owned(),
                )));
            }
        }
        let finished = drain(&mut self.merge_check_messages, |message| {
            self.merge_check.apply(message);
        });
        if finished && self.merge_check.progress == Progress::Running {
            self.merge_check.apply(MergeCheckMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        let finished = drain(&mut self.branch_messages, |message| {
            self.branches.apply(message);
        });
        if finished && self.branches.progress == Progress::Running {
            self.branches.apply(BranchMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        // A history or branch list read before the branch moved no longer shows it.
        if moved && self.history.progress != Progress::Idle {
            self.load_history(ctx);
        }
        if moved && self.branches.progress != Progress::Idle {
            self.load_branches(ctx);
        }
        let finished = drain(&mut self.lock_messages, |message| {
            self.locks.apply(message);
        });
        if finished && self.locks.progress == Progress::Running {
            self.locks.apply(LockMessage::Complete(Err(
                "the call ended without reporting".to_owned(),
            )));
        }
        // Switching branches changes which branch's locks the view lists.
        if (moved || locked) && self.locks.progress != Progress::Idle {
            self.load_locks(ctx);
        }
        drain(&mut self.live_messages, |message| self.live.apply(message));
        // A change the remote reported, or a scan asked for, waits for the tab's own call to
        // finish, so none is lost. A scan started first reads the status for the refresh, whose
        // own status read is then skipped.
        if !self.status.is_running() {
            let stale = self.live.take_stale();
            if std::mem::take(&mut self.scan_pending) {
                self.run(ctx, true, Change::None);
            }
            if stale {
                self.refresh_views(ctx);
            }
        }
    }

    /// The repository's header, as Epic's client lays it out: a breadcrumb back to the
    /// repositories, the branch switcher, Sync, Push and the view, with the settings menu at the
    /// right; then the repository's name and state, and the tabs of its views.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let idle = !self.status.is_running() && !self.path().is_empty();
        let local_only = self.status.local_only();
        let mut change = None;
        let mut refresh = None;
        ui.horizontal(|ui| {
            let home = ui
                .add(egui::Button::new(egui::RichText::new("Repositories").weak()).frame(false))
                .on_hover_text("Back to the repositories");
            if home.clicked() {
                self.unsubscribe();
                self.opened = false;
                return;
            }
            ui.weak("›");
            ui.label(self.title());
            ui.add_space(12.0);
            if let Some(name) = self.branch_switcher(ui, idle) {
                change = Some(Change::Switch(name));
            }
            if ui
                .add_enabled(idle, egui::Button::new("⟳ Sync"))
                .on_hover_text("Bring the working tree to the branch tip, merging if it diverged")
                .clicked()
            {
                change = Some(Change::Sync(String::new()));
            }
            if ui
                .add_enabled(idle && !local_only, egui::Button::new("⇡ Push"))
                .on_hover_text("Push the branch's revisions to the remote")
                .on_disabled_hover_text(NO_REMOTE)
                .clicked()
            {
                change = Some(Change::Push);
            }
            if self.custom_view {
                let pill = ui
                    .add(egui::Button::new("👁 Custom view").corner_radius(12))
                    .on_hover_text(
                        "The working tree holds only the paths the view keeps; click to edit it",
                    );
                if pill.clicked() {
                    self.edit_view();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!self.path().is_empty(), |ui| {
                    ui.menu_button("⚙", |ui| {
                        self.settings_menu(ui, idle, local_only, &mut change, &mut refresh);
                    })
                    .response
                    .on_hover_text("Settings");
                });
                if local_only {
                    ui.weak("Local only").on_hover_text(NO_REMOTE);
                } else if let Some(user) = &self.status.user {
                    ui.weak(&user.name).on_hover_text("Signed in");
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new(self.title()).strong().size(22.0));
            ui.add_space(8.0);
            self.summary(ui);
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let browsing = matches!(self.view, View::Files | View::Changes);
            if nav_tab(ui, "📁 File browser", browsing).clicked() && self.view != View::Files {
                self.view = View::Files;
                self.reread_selected(ui.ctx());
            }
            if nav_tab(ui, "◉ Revisions", self.view == View::History).clicked() {
                self.view = View::History;
                if self.history.progress == Progress::Idle {
                    self.load_history(ui.ctx());
                }
            }
            if nav_tab(ui, "🔀 Branches", self.view == View::Branches).clicked() {
                self.view = View::Branches;
                if self.branches.progress == Progress::Idle {
                    self.load_branches(ui.ctx());
                }
            }
            if nav_tab(ui, "🔒 Locks", self.view == View::Locks).clicked() {
                self.view = View::Locks;
                if self.locks.progress == Progress::Idle {
                    self.load_locks(ui.ctx());
                }
            }
        });
        if let Some(scan) = refresh {
            self.run(ui.ctx(), scan, Change::None);
            match self.view {
                View::Changes | View::Files => {}
                View::History => self.load_history(ui.ctx()),
                View::Branches => self.load_branches(ui.ctx()),
                View::Locks => self.load_locks(ui.ctx()),
            }
        }
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The settings menu: reading the instance again, the forced and view changes, and signing
    /// in or out. `refresh` is set to whether to scan, `change` to a change to run.
    fn settings_menu(
        &mut self,
        ui: &mut egui::Ui,
        idle: bool,
        local_only: bool,
        change: &mut Option<Change>,
        refresh: &mut Option<bool>,
    ) {
        if ui.add_enabled(idle, egui::Button::new("Refresh")).clicked() {
            *refresh = Some(false);
        }
        if ui
            .add_enabled(idle, egui::Button::new("Scan for changes"))
            .on_hover_text("Walk the working tree for changes made outside Lore")
            .clicked()
        {
            *refresh = Some(true);
        }
        ui.separator();
        if ui
            .add_enabled(idle, egui::Button::new("Edit view…"))
            .on_hover_text("Choose which paths the working tree holds")
            .clicked()
        {
            self.edit_view();
        }
        if ui
            .add_enabled(idle, egui::Button::new("Force sync…"))
            .on_hover_text("Sync, discarding local modifications in the way")
            .clicked()
        {
            self.pending_confirm = Some(Change::ForceSync);
        }
        if ui
            .add_enabled(idle && !local_only, egui::Button::new("Force push…"))
            .on_hover_text("Push, replacing the remote's branch where it moved on")
            .on_disabled_hover_text(NO_REMOTE)
            .clicked()
        {
            self.pending_confirm = Some(Change::ForcePush);
        }
        if local_only {
            return;
        }
        ui.separator();
        if let Some(user) = &self.status.user {
            ui.weak(format!("Signed in as {}", user.name));
            if ui
                .add_enabled(idle, egui::Button::new("Sign out"))
                .clicked()
            {
                *change = Some(Change::LogOut);
            }
        } else if ui
            .add_enabled(idle, egui::Button::new("Sign in"))
            .on_hover_text("Sign in to the instance's remote in the browser")
            .clicked()
        {
            *change = Some(Change::LogIn);
        }
    }

    /// Opens the view dialog on the instance's view rules.
    fn edit_view(&mut self) {
        let view = std::path::Path::new(self.instance_path.trim()).join(".lore/view");
        self.view_rules = Some(std::fs::read_to_string(view).unwrap_or_default());
    }

    /// The instance's state in one line beside its name: the revision, where it stands against
    /// the remote, when it was read, and the running call's progress or the last one's error.
    fn summary(&mut self, ui: &mut egui::Ui) {
        if let Some(revision) = &self.status.revision {
            ui.weak(format!("revision {}", revision.revision_number))
                .on_hover_text(&revision.revision);
            ui.weak("·");
            ui.weak(revision.remote.label());
        }
        if let Some(updated) = self.updated {
            let updated = format!("· updated {}", updated.format("%H:%M:%S"));
            match &self.live.live {
                Live::On => {
                    ui.weak(format!("{updated} · live"))
                        .on_hover_text("Refreshes when someone pushes, branches or locks");
                }
                Live::Unavailable(reason) => {
                    ui.weak(updated).on_hover_text(format!(
                        "No live updates, so it refreshes when the window gains focus: {reason}"
                    ));
                }
                Live::Off | Live::Subscribing => {
                    ui.weak(updated);
                }
            }
        }
        match &self.status.progress {
            // The library has no way to cancel a call, so a running one shows only its progress.
            Progress::Running => {
                let label = self
                    .status
                    .note
                    .as_ref()
                    .map_or("Working…", |note| note.0.as_str());
                if let Some(fraction) = self.status.note.as_ref().and_then(|note| note.1) {
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .text(label)
                            .desired_width(220.0),
                    );
                } else {
                    ui.spinner();
                    ui.weak(label);
                }
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
    }

    /// A banner over the content while a merge is in progress, with the way out of it.
    fn merge_banner(&mut self, ui: &mut egui::Ui) {
        let Some(incoming) = self
            .status
            .revision
            .as_ref()
            .and_then(|revision| revision.pending_merge.clone())
        else {
            return;
        };
        let warn = ui.visuals().warn_fg_color;
        egui::Frame::new()
            .fill(warn.gamma_multiply(0.15))
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        warn,
                        format!("Merge in progress, incoming {}.", short(&incoming)),
                    );
                    ui.label("Resolve the conflicts, then commit to finish the merge.");
                    let abort = ui
                        .add_enabled(!self.status.is_running(), egui::Button::new("Abort merge…"))
                        .on_hover_text("Discard the merge and return to the current revision");
                    if abort.clicked() {
                        self.pending_confirm = Some(Change::AbortMerge);
                    }
                });
            });
    }

    /// The buttons over a section's table, and the change the one clicked asks for. With no row
    /// selected, Stage and Unstage cover the whole instance.
    fn section_actions(&mut self, ui: &mut egui::Ui, section: Section) -> Option<Change> {
        let idle = !self.status.is_running();
        let selected = self.status.selected_paths(section);
        let scope = |paths: &[String]| match paths.len() {
            0 => "all".to_owned(),
            n => format!("{n} selected"),
        };
        let all_or_selected = || match selected.is_empty() {
            true => vec![String::new()],
            false => selected.clone(),
        };
        match section {
            Section::Unstaged => {
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Stage {}", scope(&selected))),
                    )
                    .clicked()
                {
                    return Some(Change::Stage(all_or_selected()));
                }
                let revert = ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Revert {}…", scope(&selected))),
                    )
                    .on_hover_text("Discard these files' changes");
                if revert.clicked() {
                    let paths = if selected.is_empty() {
                        self.status
                            .files(Section::Unstaged)
                            .iter()
                            .map(|file| file.path.clone())
                            .collect()
                    } else {
                        selected.clone()
                    };
                    self.pending_confirm = Some(Change::Revert(paths));
                }
            }
            Section::Staged => {
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Unstage {}", scope(&selected))),
                    )
                    .clicked()
                {
                    return Some(Change::Unstage(all_or_selected()));
                }
                let resolved: Vec<String> = self
                    .status
                    .files(Section::Staged)
                    .iter()
                    .filter(|file| file.resolved && selected.contains(&file.path))
                    .map(|file| file.path.clone())
                    .collect();
                if !resolved.is_empty()
                    && ui
                        .add_enabled(
                            idle,
                            egui::Button::new(format!("Unresolve {}", resolved.len())),
                        )
                        .on_hover_text("Return the selected resolved files to conflict")
                        .clicked()
                {
                    return Some(Change::Unresolve(resolved));
                }
            }
            Section::Unmerged => {
                let conflicts = if selected.is_empty() {
                    self.status
                        .files(Section::Unmerged)
                        .iter()
                        .map(|file| file.path.clone())
                        .collect()
                } else {
                    selected.clone()
                };
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Keep mine ({})", scope(&selected))),
                    )
                    .on_hover_text("Resolve by keeping the current branch's version")
                    .clicked()
                {
                    return Some(Change::KeepMine(conflicts));
                }
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Keep theirs ({})", scope(&selected))),
                    )
                    .on_hover_text("Resolve by taking the incoming branch's version")
                    .clicked()
                {
                    return Some(Change::KeepTheirs(conflicts));
                }
                let resolve = ui
                    .add_enabled(
                        idle,
                        egui::Button::new(format!("Mark resolved ({})", scope(&selected))),
                    )
                    .on_hover_text("Resolve with the files as they are in the working tree");
                if resolve.clicked() {
                    let root = std::path::Path::new(self.instance_path.trim());
                    self.still_marked = marked_up(root, &conflicts);
                    if self.still_marked.is_empty() {
                        return Some(Change::Resolve(conflicts));
                    }
                    self.pending_confirm = Some(Change::Resolve(conflicts));
                }
            }
        }
        let lock = ui
            .add_enabled(idle && !selected.is_empty(), egui::Button::new("Lock"))
            .on_hover_text("Lock the selected files so no one else can change them on this branch");
        if lock.clicked() {
            return Some(Change::Lock(selected));
        }
        None
    }

    fn files(&mut self, ui: &mut egui::Ui) {
        let sections: Vec<Section> = Section::ALL
            .into_iter()
            .filter(|section| !self.status.files(*section).is_empty())
            .collect();
        if sections.is_empty() {
            if self.status.progress == Progress::Done {
                ui.label("No changes.");
            }
            return;
        }
        // Each section gets an even share of the height, and its table draws only the rows in
        // view, so a status of any size costs the same to draw.
        let share = ui.available_height() / sections.len() as f32;
        let idle = !self.status.is_running();
        let mut change = None;
        let mut clicked = None;
        let mut checked = None;
        for section in sections {
            ui.push_id(section.title(), |ui| {
                let count = self.status.files(section).len();
                ui.strong(format!("{} ({count})", section.title()));
                ui.horizontal_wrapped(|ui| {
                    change = change.take().or(self.section_actions(ui, section));
                });
                let status = &self.status;
                let files = status.files(section);
                rows_table(ui)
                    .striped(true)
                    .sense(egui::Sense::click())
                    .max_scroll_height(share - 4.0 * ROW_HEIGHT)
                    .column(Column::exact(24.0))
                    .column(Column::exact(64.0))
                    .column(Column::remainder().clip(true))
                    .body(|body| {
                        body.rows(ROW_HEIGHT, files.len(), |mut row| {
                            let index = row.index();
                            let file = &files[index];
                            row.set_selected(status.is_selected(section, index));
                            row.col(|ui| {
                                // A conflict leaves Unmerged by being resolved, not unstaged.
                                let mut staged = section != Section::Unstaged;
                                let check = ui
                                    .add_enabled(
                                        idle && section != Section::Unmerged,
                                        egui::Checkbox::without_text(&mut staged),
                                    )
                                    .on_hover_text(if staged { "Unstage" } else { "Stage" });
                                if check.changed() {
                                    checked = Some((staged, file.path.clone()));
                                }
                            });
                            row.col(|ui| {
                                ui.label(action_label(file.action));
                            });
                            row.col(|ui| {
                                let path = match &file.from_path {
                                    Some(from) => format!("{from} → {}", file.path),
                                    None => file.path.clone(),
                                };
                                ui.label(path).on_hover_text(format!("{} B", file.size));
                            });
                            if row.response().clicked() {
                                clicked = Some((section, index));
                            }
                        });
                    });
            });
        }
        match checked {
            Some((true, path)) => change = Some(Change::Stage(vec![path])),
            Some((false, path)) => change = Some(Change::Unstage(vec![path])),
            None => {
                if let Some((section, index)) = clicked {
                    self.status.toggle(section, index);
                    // The content beside the list shows the file clicked: a conflict in the
                    // editor, any other change as its diff.
                    if self.status.is_selected(section, index) {
                        let path = self.status.files(section)[index].path.clone();
                        if section == Section::Unmerged {
                            let root = std::path::Path::new(self.instance_path.trim());
                            self.conflict = Some(ConflictEditor::open(root, &path));
                        } else {
                            self.conflict = None;
                            self.open_diff(ui.ctx(), &path, "", "");
                        }
                    }
                }
            }
        }
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The commit's summary and description, and the button that commits the staged files to the
    /// current branch.
    fn commit_box(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Summary");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!(
                    "{}/{SUMMARY_LIMIT}",
                    self.commit_summary.chars().count()
                ));
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.commit_summary)
                .char_limit(SUMMARY_LIMIT)
                .hint_text("What the change does")
                .desired_width(f32::INFINITY),
        );
        ui.add(
            egui::TextEdit::multiline(&mut self.commit_description)
                .hint_text("Description (optional)")
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let staged = !self.status.files(Section::Staged).is_empty();
        let ready = staged && !self.commit_summary.trim().is_empty() && !self.status.is_running();
        let label = match &self.status.revision {
            Some(revision) => format!("Commit to {}", revision.branch),
            None => "Commit".to_owned(),
        };
        let commit = ui
            .add_enabled(
                ready,
                theme::primary(label, ready).min_size(egui::vec2(ui.available_width(), 28.0)),
            )
            .on_disabled_hover_text("Stage files and write a summary to commit");
        if commit.clicked() {
            let message = commit_message(&self.commit_summary, &self.commit_description);
            self.run(ui.ctx(), false, Change::Commit(message));
        }
    }

    /// The submit flow's sidebar, as Epic lays it out: the way back to the file browser, the
    /// changed files by section, and the commit's message at the bottom.
    fn submit_sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("commit").show(ui, |ui| {
            ui.add_space(6.0);
            self.commit_box(ui);
            ui.add_space(6.0);
        });
        ui.add_space(6.0);
        let back = ui.add(
            egui::Button::new(egui::RichText::new("← Back to file browser").weak()).frame(false),
        );
        if back.clicked() {
            self.view = View::Files;
            self.reread_selected(ui.ctx());
        }
        ui.horizontal(|ui| {
            ui.heading("Changes");
            tag_label(ui, &self.changed().to_string(), theme::TEXT_WEAK);
        });
        ui.separator();
        self.files(ui);
    }

    /// How many files the instance's status lists, in all its sections.
    fn changed(&self) -> usize {
        Section::ALL
            .into_iter()
            .map(|section| self.status.files(section).len())
            .sum()
    }

    /// Asks the user to confirm a revert, which discards changes the library cannot restore.
    fn confirm(&mut self, ctx: &egui::Context) {
        let (heading, detail, action) = match &self.pending_confirm {
            Some(Change::Revert(paths)) => (
                "Revert changes?",
                format!(
                    "Discard the changes to {} file(s)? This cannot be undone. New files stay \
                     on disk.",
                    paths.len()
                ),
                "Revert",
            ),
            Some(Change::AbortMerge) => (
                "Abort the merge?",
                "Discard the merge in progress, with every conflict resolved so far, and return \
                 the files to the current revision?"
                    .to_owned(),
                "Abort merge",
            ),
            Some(Change::Sync(revision)) => (
                "Sync to this revision?",
                format!(
                    "Bring the working tree to revision {}? Its files change to match that \
                     revision. Sync again later to return to the branch's latest.",
                    self.history
                        .revisions
                        .iter()
                        .find(|row| row.revision == *revision)
                        .map_or_else(|| short(revision).to_owned(), |row| row.number.to_string())
                ),
                "Sync",
            ),
            Some(Change::ForceSync) => (
                "Force sync?",
                "Bring the working tree to the branch's latest revision, discarding local \
                 modifications that are in the way? This cannot be undone."
                    .to_owned(),
                "Force sync",
            ),
            Some(Change::ForcePush) => (
                "Force push?",
                format!(
                    "Push {} even where the remote's branch has moved on? The remote's branch is \
                     set to your latest revision, and revisions others pushed since are no \
                     longer on it.",
                    self.current_branch()
                ),
                "Force push",
            ),
            Some(Change::Resolve(paths)) => (
                "Mark resolved?",
                format!(
                    "{} of the {} file(s) still hold conflict markers, which would be committed \
                     as they are:\n{}",
                    self.still_marked.len(),
                    paths.len(),
                    self.still_marked.join("\n")
                ),
                "Mark resolved",
            ),
            Some(Change::Merge(source)) => (
                "Merge?",
                format!(
                    "Merge {source} into {}?\n\n{}",
                    self.current_branch(),
                    merge_check_summary(&self.merge_check)
                ),
                "Merge",
            ),
            _ => return,
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.heading(heading);
            ui.label(detail);
            ui.horizontal(|ui| {
                if ui.button(action).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(confirmed) = answer
            && let Some(change) = self.pending_confirm.take()
            && confirmed
        {
            self.run(ctx, false, change);
        }
    }
}

impl Instance {
    /// Draws the tab into `ui`.
    pub fn show(&mut self, ui: &mut egui::Ui, library: &mut Library) {
        if !self.opened {
            let busy = self.status.is_running().then(|| {
                self.status
                    .note
                    .as_ref()
                    .map_or_else(|| format!("Setting up {}…", self.path()), |n| n.0.clone())
            });
            let mut action = None;
            egui::CentralPanel::default().show(ui, |ui| {
                action = self.home.show(ui, library, busy.as_deref());
            });
            if let Some(action) = action {
                self.act(ui.ctx(), action);
            }
            return;
        }
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui);
            ui.add_space(4.0);
        });
        let refused = self
            .status
            .revision
            .as_ref()
            .is_some_and(|revision| revision.remote == RemoteState::Unauthorized);
        if refused && self.status.user.is_none() && !self.status.local_only() {
            let mut sign_in = false;
            egui::Panel::top("signed_out").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "You're signed out: the remote turns away sync, push and locks until you \
                         sign in.",
                    );
                    sign_in = ui
                        .add_enabled(!self.status.is_running(), egui::Button::new("Sign in"))
                        .clicked();
                });
            });
            if sign_in {
                self.run(ui.ctx(), false, Change::LogIn);
            }
        }
        let merging = self
            .status
            .revision
            .as_ref()
            .is_some_and(|revision| revision.pending_merge.is_some());
        if merging {
            egui::Panel::top("merge").show(ui, |ui| self.merge_banner(ui));
        }
        // The History view shows its diff beside the revisions; the others show theirs in place
        // of the file's content.
        if self.view == View::History && matches!(&self.diff, Some((view, _)) if *view == self.view)
        {
            egui::Panel::right("diff")
                .resizable(true)
                .default_size(ui.available_width() * 0.55)
                .min_size(240.0)
                .show(ui, |ui| self.diff_panel(ui));
        }
        // Epic's sidebar: a fifth of the window by default, resizable from 15% to 40%.
        let width = ui.available_width();
        let sidebar = |id| {
            egui::Panel::left(id)
                .resizable(true)
                .default_size(width * 0.25)
                .size_range(width * 0.15..=width * 0.4)
        };
        match self.view {
            View::Changes => {
                sidebar("submit").show(ui, |ui| self.submit_sidebar(ui));
                egui::CentralPanel::default().show(ui, |ui| {
                    if self.conflict.is_some() {
                        self.conflict_editor(ui);
                    } else if matches!(&self.diff, Some((View::Changes, _))) {
                        self.diff_panel(ui);
                    } else {
                        ui.add_space(8.0);
                        ui.weak("Select a file to see its changes.");
                    }
                });
            }
            View::Files => {
                sidebar("tree").show(ui, |ui| {
                    let changed = self.changed();
                    egui::Panel::bottom("tree_footer").show(ui, |ui| {
                        ui.add_space(6.0);
                        let commit = ui
                            .add_enabled(
                                changed > 0,
                                theme::primary(format!("Commit changes ({changed})"), changed > 0)
                                    .min_size(egui::vec2(ui.available_width(), 28.0)),
                            )
                            .on_disabled_hover_text("No changes to commit");
                        if commit.clicked() {
                            self.view = View::Changes;
                        }
                        ui.add_space(6.0);
                    });
                    self.file_tree(ui);
                });
                egui::CentralPanel::default().show(ui, |ui| self.preview_panel(ui));
            }
            View::History => {
                if self.history.selected.is_some() {
                    egui::Panel::bottom("revision")
                        .resizable(true)
                        .default_size(260.0)
                        .min_size(120.0)
                        .show(ui, |ui| self.revision_details(ui));
                }
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Revisions");
                    self.history_bar(ui);
                    ui.separator();
                    self.revisions(ui);
                });
            }
            View::Branches => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Branches");
                    self.branch_list(ui);
                });
            }
            View::Locks => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Locks");
                    self.lock_list(ui);
                });
            }
        }
        let ctx = ui.ctx().clone();
        self.confirm(&ctx);
        self.view_dialog(&ctx);
    }

    /// The view filter's rules, edited in a dialog and applied by a sync.
    fn view_dialog(&mut self, ctx: &egui::Context) {
        let Some(rules) = &mut self.view_rules else {
            return;
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("view")).show(ctx, |ui| {
            ui.heading("Edit view");
            ui.label(
                "One rule per line, as in .gitignore: a path a rule matches is left out of the \
                 working tree, and a rule starting with ! brings it back. No rules keeps \
                 everything.",
            );
            ui.weak(
                "Applying syncs to the branch's latest revision. It refuses while files are \
                 staged, or where it would delete a file you modified.",
            );
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(rules)
                            .code_editor()
                            .desired_rows(12)
                            .desired_width(480.0),
                    );
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.status.is_running(), egui::Button::new("Apply"))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(apply) = answer
            && let Some(rules) = self.view_rules.take()
            && apply
        {
            self.run(ctx, false, Change::SetView(rules));
        }
    }

    /// The branch's revisions, newest first; a click selects one to show its changes.
    fn revisions(&mut self, ui: &mut egui::Ui) {
        match &self.history.progress {
            Progress::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Reading history… {} revisions",
                        self.history.revisions.len()
                    ));
                });
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
        let mut clicked = None;
        let mut toggled = None;
        let history = &self.history;
        let user = self.status.user.as_ref();
        let branch_name = |id: &str| self.branches.name_of(id);
        let lanes = history
            .graph
            .iter()
            .flat_map(|row| row.lower.iter().chain(&row.upper).map(|(_, to)| to + 1))
            .max()
            .unwrap_or(0);
        let draw = |mut row: egui_extras::TableRow<'_, '_>| {
            let index = row.index();
            let revision = &history.revisions[index];
            row.set_selected(history.selected == Some(index));
            if lanes > 0 {
                row.col(|ui| {
                    if let Some(graph) = history.graph.get(index) {
                        graph_cell(ui, graph);
                    }
                });
            }
            row.col(|ui| {
                ui.label(revision.number.to_string());
            });
            row.col(|ui| {
                ui.label(revision.timestamp.map_or_else(String::new, format_time));
            });
            row.col(|ui| {
                if revision.made_by(user) {
                    ui.strong("You").on_hover_text(&revision.created_by);
                } else {
                    ui.label(&revision.created_by);
                }
            });
            row.col(|ui| {
                let expanded = history.expanded.contains(&index);
                if revision.has_description() {
                    let arrow = ui
                        .add(egui::Button::new(if expanded { "▾" } else { "▸" }).frame(false))
                        .on_hover_text("Show or hide the description");
                    if arrow.clicked() {
                        toggled = Some(index);
                    }
                }
                if expanded {
                    ui.vertical(|ui| {
                        for line in revision.message.trim_end().lines().take(EXPANDED_LINES) {
                            ui.label(line);
                        }
                    });
                } else if let Some(merge) = history.merge_message(index, branch_name) {
                    ui.weak(merge);
                } else {
                    ui.label(revision.summary());
                }
            });
            if row.response().clicked() {
                clicked = Some(index);
            }
        };
        let mut table = rows_table(ui).striped(true).sense(egui::Sense::click());
        if lanes > 0 {
            // Wide graphs scroll their lanes out of view rather than squeeze the message.
            table = table.column(Column::exact((lanes as f32 * LANE_WIDTH).min(240.0)).clip(true));
        }
        // The graph's column is as wide as its lanes, too narrow for a title.
        let titles = ["", "#", "Date", "Created by", "Message"];
        let table = table
            .column(Column::exact(60.0))
            .column(Column::exact(130.0))
            .column(Column::exact(140.0))
            .column(Column::remainder())
            .header(ROW_HEIGHT, |mut header| {
                for &title in &titles[usize::from(lanes == 0)..] {
                    header.col(|ui| {
                        ui.weak(title);
                    });
                }
            });
        // Rows of one height cost nothing to place; expanded ones are measured, every frame.
        if history.expanded.is_empty() {
            table.body(|body| body.rows(ROW_HEIGHT, history.revisions.len(), draw));
        } else {
            let heights = (0..history.revisions.len())
                .map(|index| ROW_HEIGHT * history.row_lines(index) as f32 + 2.0);
            table.body(|body| body.heterogeneous_rows(heights, draw));
        }
        if let Some(index) = toggled {
            self.history.toggle_expanded(index);
        } else if let Some(index) = clicked {
            self.select_revision(ui.ctx(), index);
        }
    }

    /// The branch whose history is shown, and syncing the working tree to the selected revision.
    fn history_bar(&mut self, ui: &mut egui::Ui) {
        let current = self
            .status
            .revision
            .as_ref()
            .map_or("", |revision| revision.branch.as_str())
            .to_owned();
        let mut branch = self.history_branch.clone();
        ui.horizontal(|ui| {
            ui.label("Branch");
            let shown = match branch.as_str() {
                "" => format!("{current} (current)"),
                name => name.to_owned(),
            };
            egui::ComboBox::from_id_salt("history-branch")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut branch, String::new(), format!("{current} (current)"));
                    let mut last = "";
                    // Rows sort by name, so a branch both local and remote is listed once.
                    for row in &self.branches.rows {
                        if row.name != last && row.name != current {
                            ui.selectable_value(&mut branch, row.name.clone(), &row.name);
                        }
                        last = &row.name;
                    }
                });
            if self.branches.progress == Progress::Running {
                ui.spinner();
            }
            ui.separator();
            // Syncing moves the working tree along the current branch only.
            let on_current = branch.is_empty() || branch == current;
            let selected = self
                .history
                .selected_revision()
                .map(|revision| revision.revision.clone());
            let sync = ui
                .add_enabled(
                    on_current && selected.is_some() && !self.status.is_running(),
                    egui::Button::new("Sync to this revision…"),
                )
                .on_hover_text("Bring the working tree to the selected revision")
                .on_disabled_hover_text("Select a revision of the current branch");
            if sync.clicked()
                && let Some(revision) = selected
            {
                self.pending_confirm = Some(Change::Sync(revision));
            }
        });
        if branch != self.history_branch {
            self.history_branch = branch;
            self.load_history(ui.ctx());
        }
    }

    /// The selected revision: its whole message, its parents and the files it changed.
    fn revision_details(&mut self, ui: &mut egui::Ui) {
        let Some(revision) = self.history.selected_revision() else {
            return;
        };
        let mut clicked = None;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Revision {}", revision.number));
            ui.weak(&revision.revision);
        });
        for parent in &revision.parents {
            ui.weak(format!("Parent {parent}"));
        }
        let merge = self.history.selected.and_then(|index| {
            self.history
                .merge_message(index, |id| self.branches.name_of(id))
        });
        egui::ScrollArea::vertical()
            .id_salt("message")
            .max_height(80.0)
            .show(ui, |ui| match &merge {
                Some(merge) => {
                    ui.weak(merge);
                }
                None => {
                    ui.label(&revision.message);
                }
            });
        ui.separator();
        match &self.history.changes_progress {
            Progress::Running => {
                ui.spinner();
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
        let changes = &self.history.changes;
        // The first revision has no parent to show its files' changes against.
        let parent = revision.parents.first();
        let title = ui.strong(format!("Files changed ({})", changes.len()));
        if parent.is_some() {
            title.on_hover_text("Click a file to see its changes");
        }
        ui.push_id("changes", |ui| {
            rows_table(ui)
                .striped(true)
                .sense(egui::Sense::click())
                .column(Column::exact(80.0))
                .column(Column::remainder())
                .column(Column::exact(90.0))
                .body(|body| {
                    body.rows(ROW_HEIGHT, changes.len(), |mut row| {
                        let change = &changes[row.index()];
                        row.col(|ui| {
                            ui.label(action_label(change.action));
                        });
                        row.col(|ui| match &change.from_path {
                            Some(from) => {
                                ui.label(format!("{from} → {}", change.path));
                            }
                            None => {
                                ui.label(&change.path);
                            }
                        });
                        row.col(|ui| {
                            ui.label(format!("{} B", change.size));
                        });
                        if row.response().clicked() {
                            clicked = Some(change.path.clone());
                        }
                    });
                });
        });
        if let (Some(path), Some(parent)) = (clicked, parent.cloned()) {
            let target = revision.revision.clone();
            self.open_diff(ui.ctx(), &path, &parent, &target);
        }
    }

    /// The instance's branches, with creating one, switching to one and merging one into the
    /// current branch.
    fn branch_list(&mut self, ui: &mut egui::Ui) {
        let idle = !self.status.is_running();
        let mut change = None;
        let mut merge_from = None;
        let checked = check_branch_name(&self.new_branch, &self.branches);
        ui.horizontal(|ui| {
            let name = ui.add(
                egui::TextEdit::singleline(&mut self.new_branch)
                    .hint_text("new branch name")
                    .desired_width(200.0),
            );
            let entered = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.label("from");
            let current = self.current_branch().to_owned();
            egui::ComboBox::from_id_salt("new-branch-parent")
                .selected_text(match self.new_branch_parent.as_str() {
                    "" => format!("{current} (current)"),
                    parent => parent.to_owned(),
                })
                .show_ui(ui, |ui| {
                    let parent = &mut self.new_branch_parent;
                    ui.selectable_value(parent, String::new(), format!("{current} (current)"));
                    for name in self.branches.names().filter(|name| *name != current) {
                        ui.selectable_value(parent, name.to_owned(), name);
                    }
                });
            let ready = idle && checked.is_ok();
            let create = ui
                .add_enabled(ready, egui::Button::new("Create"))
                .on_hover_text(
                    "Create a branch from the latest of the branch chosen, and switch to it",
                );
            if ready && (entered || create.clicked()) {
                change = Some(Change::CreateBranch {
                    name: self.new_branch.clone(),
                    parent: self.new_branch_parent.clone(),
                });
            }
            ui.separator();
            let selected = self.branches.selected_row().filter(|row| !row.current);
            let name = selected.map(|row| row.name.clone());
            let switch = ui
                .add_enabled(idle && name.is_some(), egui::Button::new("Switch"))
                .on_hover_text("Bring the working tree to the selected branch")
                .on_disabled_hover_text("Select a branch other than the current one");
            if let (true, Some(name)) = (switch.clicked(), &name) {
                change = Some(Change::Switch(name.clone()));
            }
            let local_only = self.status.local_only();
            let merge = ui
                .add_enabled(
                    idle && name.is_some() && !local_only,
                    egui::Button::new("Merge into current"),
                )
                .on_hover_text(
                    "Check what merging the selected branch into the current one does, then merge",
                )
                .on_disabled_hover_text(if local_only {
                    NO_REMOTE
                } else {
                    "Select a branch other than the current one"
                });
            if let (true, Some(name)) = (merge.clicked(), name) {
                merge_from = Some(name);
            }
        });
        if let (false, Err(reason)) = (self.new_branch.is_empty(), &checked) {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        }
        if let Some(name) = merge_from {
            self.check_merge(ui.ctx(), name);
        }
        match &self.status.progress {
            Progress::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.status.note.as_ref().map_or("Working…", |n| &n.0));
                });
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
        match &self.branches.progress {
            Progress::Running => {
                ui.spinner();
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
        ui.separator();
        let mut clicked = None;
        let branches = &self.branches;
        rows_table(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .column(Column::exact(20.0))
            .column(Column::remainder())
            .column(Column::exact(180.0))
            .column(Column::exact(120.0))
            .header(ROW_HEIGHT, |mut header| {
                for title in ["", "Branch", "Tags", "Latest"] {
                    header.col(|ui| {
                        ui.weak(title);
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, branches.rows.len(), |mut row| {
                    let index = row.index();
                    let branch = &branches.rows[index];
                    row.set_selected(branches.selected == Some(index));
                    row.col(|ui| {
                        if branch.current {
                            ui.strong("●").on_hover_text("The current branch");
                        }
                    });
                    row.col(|ui| {
                        if branch.current {
                            ui.strong(&branch.name);
                        } else {
                            ui.label(&branch.name);
                        }
                    });
                    row.col(|ui| {
                        let visuals = ui.visuals();
                        let mut tags = Vec::with_capacity(3);
                        if branch.default {
                            tags.push(("default", visuals.hyperlink_color));
                        }
                        if branch.current {
                            tags.push(("current", ADDED));
                        }
                        tags.push(match branch.remote {
                            true => ("remote", visuals.weak_text_color()),
                            false => ("local", visuals.text_color()),
                        });
                        for (tag, colour) in tags {
                            tag_label(ui, tag, colour);
                        }
                    });
                    row.col(|ui| {
                        ui.weak(short(&branch.latest));
                    });
                    if row.response().clicked() {
                        clicked = Some(index);
                    }
                });
            });
        if let Some(index) = clicked {
            self.branches.selected = Some(index);
        }
        if let Some(change) = change {
            if matches!(change, Change::CreateBranch { .. }) {
                self.new_branch.clear();
                self.new_branch_parent.clear();
            }
            self.run(ui.ctx(), false, change);
        }
    }

    /// The current branch, and a list of the others to switch to, which waits while files are
    /// staged: a switch would carry them to the other branch. Returns the branch picked.
    fn branch_switcher(&mut self, ui: &mut egui::Ui, idle: bool) -> Option<String> {
        let current = self.current_branch().to_owned();
        if current.is_empty() {
            return None;
        }
        let staged = !self.status.files(Section::Staged).is_empty();
        let mut picked = None;
        ui.add_enabled_ui(idle && !staged, |ui| {
            egui::ComboBox::from_id_salt("toolbar-branch")
                .selected_text(&current)
                .show_ui(ui, |ui| {
                    for name in self.branches.names() {
                        if ui.selectable_label(name == current, name).clicked() && name != current {
                            picked = Some(name.to_owned());
                        }
                    }
                })
                .response
                .on_hover_text("Switch branch")
                .on_disabled_hover_text("Commit or unstage the staged files to switch branch");
        });
        picked
    }

    /// The current branch's name, or empty before the status is read.
    fn current_branch(&self) -> &str {
        self.status
            .revision
            .as_ref()
            .map_or("", |revision| revision.branch.as_str())
    }

    /// Reads what merging `source` into the current branch does, and asks to confirm the merge
    /// with what it found.
    fn check_merge(&mut self, ctx: &egui::Context, source: String) {
        let args = LoreBranchDiffArgs {
            source: source.as_str().into(),
            target: self.current_branch().into(),
            path: "".into(),
            auto_resolve: 1,
        };
        let (sink, receiver) = repainting_channel(ctx);
        let mut check = MergeCheck {
            progress: Progress::Running,
            ..MergeCheck::default()
        };
        // A check started before is left to finish; its messages go nowhere.
        match spawn_read(
            self.path(),
            args.into(),
            MergeCheckMessage::from_event,
            |error| MergeCheckMessage::Complete(Err(error)),
            sink,
        ) {
            Ok(_) => self.merge_check_messages = Some(receiver),
            Err(err) => check.apply(MergeCheckMessage::Complete(Err(format!(
                "could not start a thread: {err}"
            )))),
        }
        self.merge_check = check;
        self.pending_confirm = Some(Change::Merge(source));
    }

    /// The locks the remote holds on the current branch, with locking a path and releasing the
    /// selected locks.
    fn lock_list(&mut self, ui: &mut egui::Ui) {
        let idle = !self.status.is_running();
        let mut change = None;
        ui.horizontal(|ui| {
            let path = ui.add(
                egui::TextEdit::singleline(&mut self.lock_path)
                    .hint_text("path to lock, from the instance's root")
                    .desired_width(280.0),
            );
            let entered = path.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = idle && !self.lock_path.trim().is_empty();
            let lock = ui
                .add_enabled(ready, egui::Button::new("Lock"))
                .on_hover_text("Lock the file so no one else can change it on this branch");
            if ready && (entered || lock.clicked()) {
                change = Some(Change::Lock(vec![self.lock_path.trim().to_owned()]));
                self.lock_path.clear();
            }
            ui.separator();
            let selected = self.locks.selected_paths();
            let unlock = ui
                .add_enabled(
                    idle && !selected.is_empty(),
                    egui::Button::new(format!("Unlock {} selected", selected.len())),
                )
                .on_hover_text(
                    "Release the selected locks; the remote refuses locks you don't hold",
                )
                .on_disabled_hover_text("Select locks to release");
            if unlock.clicked() {
                change = Some(Change::Unlock(selected));
            }
        });
        match &self.status.progress {
            Progress::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Working…");
                });
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Idle | Progress::Done => {}
        }
        match &self.locks.progress {
            Progress::Running => {
                ui.spinner();
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Done if self.locks.rows.is_empty() => {
                ui.label("No files are locked on this branch.");
            }
            Progress::Idle | Progress::Done => {}
        }
        ui.separator();
        let mut clicked = None;
        let locks = &self.locks;
        rows_table(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .column(Column::remainder())
            .column(Column::exact(180.0))
            .column(Column::exact(130.0))
            .header(ROW_HEIGHT, |mut header| {
                for title in ["Path", "Held by", "Since"] {
                    header.col(|ui| {
                        ui.weak(title);
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, locks.rows.len(), |mut row| {
                    let index = row.index();
                    let lock = &locks.rows[index];
                    row.set_selected(locks.is_selected(index));
                    row.col(|ui| {
                        ui.label(&lock.path);
                    });
                    row.col(|ui| {
                        ui.label(&lock.owner);
                    });
                    row.col(|ui| {
                        ui.label(format_time(lock.locked_at));
                    });
                    if row.response().clicked() {
                        clicked = Some(index);
                    }
                });
            });
        if let Some(index) = clicked {
            self.locks.toggle(index);
        }
        if let Some(change) = change {
            self.run(ui.ctx(), false, change);
        }
    }

    /// The open diff, side by side: the old file's lines on the left, the new file's on the right.
    fn diff_panel(&mut self, ui: &mut egui::Ui) {
        let Some((_, diff)) = &self.diff else {
            return;
        };
        let mut close = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            close = ui
                .small_button("×")
                .on_hover_text("Close the diff")
                .clicked();
            ui.strong(&diff.path);
        });
        self.diff_body(ui);
        if close {
            self.diff = None;
            self.diff_messages = None;
        }
    }

    /// The open diff's sides and rows, under a header its caller draws.
    fn diff_body(&self, ui: &mut egui::Ui) {
        let Some((_, diff)) = &self.diff else {
            return;
        };
        ui.weak(&diff.sides);
        match &diff.progress {
            Progress::Running => {
                ui.spinner();
            }
            Progress::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            Progress::Done if diff.rows.is_empty() => {
                ui.label("No differences.");
            }
            Progress::Idle | Progress::Done => {}
        }
        if diff.cut {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "The diff is cut at {} MB; the rest is not shown.",
                    DIFF_CAP >> 20
                ),
            );
        }
        ui.separator();
        let removed = ui.visuals().error_fg_color;
        let text_width = ((ui.available_width() - 2.0 * 44.0) / 2.0).max(80.0);
        let rows = &diff.rows;
        rows_table(ui)
            .striped(false)
            .column(Column::exact(40.0))
            .column(Column::exact(text_width).clip(true))
            .column(Column::exact(40.0))
            .column(Column::remainder().clip(true))
            .body(|body| {
                body.rows(LINE_HEIGHT, rows.len(), |mut row| {
                    let line = &rows[row.index()];
                    if matches!(line.kind, RowKind::Hunk | RowKind::Note) {
                        row.col(|_| {});
                        row.col(|ui| {
                            ui.weak(egui::RichText::new(&line.text).monospace());
                        });
                        row.col(|_| {});
                        row.col(|_| {});
                        return;
                    }
                    for (side, colour) in [(&line.old, removed), (&line.new, ADDED)] {
                        let changed = line.kind != RowKind::Context;
                        row.col(|ui| {
                            if let Some((number, _)) = side {
                                ui.weak(number.to_string());
                            }
                        });
                        row.col(|ui| {
                            if let Some((_, text)) = side {
                                let text = egui::RichText::new(text).monospace();
                                ui.label(if changed { text.color(colour) } else { text });
                            }
                        });
                    }
                });
            });
    }

    /// The working tree as a tree, marked with its changes; a click opens a folder or previews a
    /// file.
    fn file_tree(&mut self, ui: &mut egui::Ui) {
        let mut modified_only = self.tree.modified_only;
        if ui
            .checkbox(&mut modified_only, "Changed files only")
            .changed()
        {
            self.tree.set_modified_only(modified_only);
        }
        if let Progress::Failed(message) = &self.status.progress {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        if self.tree.rows.is_empty() && self.status.progress == Progress::Done {
            ui.label(if modified_only {
                "No changes."
            } else {
                "The working tree is empty."
            });
        }
        ui.separator();
        let mut clicked = None;
        let mut checked = None;
        let mut ignore = None;
        let idle = !self.status.is_running();
        let tree = &self.tree;
        let warn = ui.visuals().warn_fg_color;
        rows_table(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .column(Column::exact(24.0))
            .column(Column::remainder().clip(true))
            .body(|body| {
                body.rows(ROW_HEIGHT, tree.rows.len(), |mut row| {
                    let entry = &tree.rows[row.index()];
                    row.set_selected(tree.selected.as_deref() == Some(entry.path.as_str()));
                    row.col(|ui| {
                        let Some(staged) = tree.staged(&entry.path) else {
                            return;
                        };
                        let conflict = entry.mark.is_some_and(|mark| mark.conflict);
                        let mut all = staged == Staged::All;
                        let check = ui
                            .add_enabled(
                                idle && !conflict,
                                egui::Checkbox::without_text(&mut all)
                                    .indeterminate(staged == Staged::Partly),
                            )
                            .on_hover_text(if staged == Staged::All {
                                "Unstage"
                            } else {
                                "Stage"
                            });
                        if check.changed() {
                            checked = Some((entry.path.clone(), staged));
                        }
                    });
                    row.col(|ui| {
                        ui.add_space(entry.depth as f32 * 14.0);
                        if entry.folder {
                            ui.label(if entry.expanded { "▾" } else { "▸" });
                            ui.label(entry.name());
                            if let Some(mark) = entry.mark {
                                mark_label(ui, mark);
                            } else if entry.holds_changes {
                                ui.colored_label(warn, "●")
                                    .on_hover_text("Holds changed files");
                            }
                        } else {
                            ui.add_space(14.0);
                            ui.label(entry.name());
                            if let Some(mark) = entry.mark {
                                mark_label(ui, mark);
                            }
                        }
                    });
                    let response = row.response();
                    if response.clicked() {
                        clicked = Some((entry.path.clone(), entry.folder, entry.mark));
                    }
                    // Ignore rules apply only to paths Lore doesn't track: new and unstaged.
                    let untracked = entry
                        .mark
                        .is_some_and(|mark| mark.action == LoreFileAction::Add && !mark.staged);
                    response.context_menu(|ui| {
                        for (label, file) in [
                            ("Add to .loreignore", IgnoreFile::Shared),
                            ("Ignore on this instance only", IgnoreFile::Instance),
                        ] {
                            let add = ui
                                .add_enabled(idle && untracked, egui::Button::new(label))
                                .on_disabled_hover_text(
                                    "Ignore rules apply only to new files not yet staged",
                                );
                            if add.clicked() {
                                ignore = Some((entry.path.clone(), entry.folder, file));
                            }
                        }
                    });
                });
            });
        if let Some((path, folder, file)) = ignore {
            let root = std::path::Path::new(self.instance_path.trim());
            match add_ignore_rule(root, file, &path, folder) {
                Ok(()) => self.run(ui.ctx(), true, Change::None),
                Err(err) => self.status.apply(StatusMessage::Complete(Err(format!(
                    "could not add {path} to the ignore file: {err}"
                )))),
            }
            return;
        }
        if let Some((path, staged)) = checked {
            let change = match staged {
                Staged::All => Change::Unstage(self.tree.changed_under(&path, true)),
                Staged::No | Staged::Partly => Change::Stage(self.tree.changed_under(&path, false)),
            };
            self.run(ui.ctx(), false, change);
            return;
        }
        match clicked {
            Some((path, true, _)) => self.tree.toggle(&path),
            Some((path, false, mark)) => {
                // An added file's diff is all of it, so its text shows first.
                let changes = mark.is_some_and(|mark| mark.action != LoreFileAction::Add);
                self.select_file(ui.ctx(), path, changes);
            }
            None => {}
        }
    }

    /// The selected file: its changes, its text, Markdown or image, or its type and size.
    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        let (Some(path), Some(preview)) = (&self.tree.selected, &self.preview) else {
            ui.add_space(8.0);
            ui.weak("Select a file to preview it.");
            return;
        };
        let path = path.clone();
        let mark = self.tree.mark(&path);
        let showing_changes = matches!(self.diff, Some((View::Files, _)));
        let mut changes = showing_changes;
        let mut markdown_source = self.markdown_source;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong(&path);
            if let Some(mark) = mark {
                mark_label(ui, mark);
            }
        });
        let textual = matches!(preview, Preview::Text(_) | Preview::Missing);
        ui.horizontal(|ui| {
            if mark.is_some() && textual {
                ui.selectable_value(&mut changes, true, "Changes");
                ui.selectable_value(&mut changes, false, "File");
            }
            if let Preview::Text(text) = preview
                && text.markdown
                && !changes
            {
                ui.separator();
                ui.selectable_value(&mut markdown_source, false, "Rendered");
                ui.selectable_value(&mut markdown_source, true, "Source");
            }
        });
        ui.separator();
        if showing_changes {
            self.diff_body(ui);
        } else {
            preview_view(ui, preview, markdown_source);
        }
        self.markdown_source = markdown_source;
        if changes != showing_changes {
            self.select_file(ui.ctx(), path, changes);
        }
    }

    /// The conflicted file open in the editor: each conflict's sides, with buttons that settle
    /// it, over the result to save; or, for a file that is not text, its two sides to pick from.
    fn conflict_editor(&mut self, ui: &mut egui::Ui) {
        let Some(editor) = &mut self.conflict else {
            return;
        };
        let root = std::path::PathBuf::from(self.instance_path.trim());
        let idle = !self.status.is_running();
        let remaining = editor.remaining();
        let mut close = false;
        let mut change = None;
        let mut take = None;
        let mut edited = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            close = ui
                .small_button("×")
                .on_hover_text("Close the editor")
                .clicked();
            ui.strong(&editor.path);
            if remaining > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{remaining} conflict(s) left"),
                );
            }
        });
        ui.horizontal(|ui| {
            let path = vec![editor.path.clone()];
            if ui
                .add_enabled(idle, egui::Button::new("Keep current"))
                .on_hover_text("Resolve with the current branch's whole file")
                .clicked()
            {
                change = Some(Change::KeepMine(path.clone()));
            }
            if ui
                .add_enabled(idle, egui::Button::new("Take incoming"))
                .on_hover_text("Resolve with the incoming branch's whole file")
                .clicked()
            {
                change = Some(Change::KeepTheirs(path.clone()));
            }
            if let Content::Text { unsaved, .. } = editor.content {
                ui.separator();
                if ui.add_enabled(unsaved, egui::Button::new("Save")).clicked() {
                    editor.error = editor.save(&root).err().map(|err| err.to_string());
                }
                let resolve = ui
                    .add_enabled(
                        idle && remaining == 0,
                        egui::Button::new("Save and mark resolved"),
                    )
                    .on_disabled_hover_text("Settle every conflict first");
                if resolve.clicked() {
                    editor.error = editor.save(&root).err().map(|err| err.to_string());
                    if editor.error.is_none() {
                        change = Some(Change::Resolve(path));
                    }
                }
                if ui
                    .add_enabled(unsaved, egui::Button::new("Discard edits"))
                    .on_hover_text("Read the file again as it is on disk")
                    .clicked()
                {
                    *editor = ConflictEditor::open(&root, &editor.path);
                }
            }
        });
        if let Some(error) = &editor.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.separator();
        match &mut editor.content {
            Content::Text {
                result, conflicts, ..
            } => {
                egui::ScrollArea::vertical()
                    .id_salt("conflicts")
                    .max_height(ui.available_height() * 0.5)
                    .show(ui, |ui| {
                        for (index, conflict) in conflicts.iter().enumerate() {
                            ui.push_id(index, |ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(format!("Conflict {}", index + 1));
                                    for (label, side) in [
                                        ("Take current", Side::Current),
                                        ("Take incoming", Side::Incoming),
                                        ("Take both", Side::Both),
                                        ("Take base", Side::Base),
                                    ] {
                                        if ui.small_button(label).clicked() {
                                            take = Some((index, side));
                                        }
                                    }
                                });
                                ui.columns(3, |columns| {
                                    for (column, title, text) in [
                                        (0, "Current", &conflict.current),
                                        (1, "Base", &conflict.base),
                                        (2, "Incoming", &conflict.incoming),
                                    ] {
                                        columns[column].weak(title);
                                        columns[column]
                                            .label(egui::RichText::new(text).monospace());
                                    }
                                });
                                ui.separator();
                            });
                        }
                    });
                ui.strong("Result");
                egui::ScrollArea::both()
                    .id_salt("result")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        edited = ui
                            .add(
                                egui::TextEdit::multiline(result)
                                    .code_editor()
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                    });
            }
            Content::Sides { current, incoming } => {
                ui.weak("The file is not text: keep one side whole.");
                ui.columns(2, |columns| {
                    columns[0].strong("Current");
                    preview_view(&mut columns[0], current, true);
                    columns[1].strong("Incoming");
                    preview_view(&mut columns[1], incoming, true);
                });
            }
        }
        if let Some((index, side)) = take {
            editor.take(index, side);
        } else if edited {
            editor.edited();
        }
        if let Some(change) = change {
            close = true;
            self.run(ui.ctx(), false, change);
        }
        if close {
            self.conflict = None;
        }
    }
}

/// Draws one row of the history's graph into its cell: the lines through the row, each in its
/// lane's colour, and the revision's node.
/// A table whose cells lay their widgets out in a row, centred on the row's height: by default a
/// cell stacks them, so an indent or a second label falls out of a one-line row.
fn rows_table(ui: &mut egui::Ui) -> TableBuilder<'_> {
    TableBuilder::new(ui).cell_layout(egui::Layout::left_to_right(egui::Align::Center))
}

/// A tab of the repository's views: its label, strong and underlined in the accent when active.
fn nav_tab(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let text = egui::RichText::new(label);
    let text = if active { text.strong() } else { text.weak() };
    let response = ui.add(egui::Button::new(text).frame(false));
    if active {
        let rect = response.rect;
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() + 2.0,
            egui::Stroke::new(2.0, theme::ACCENT),
        );
    }
    response
}

fn graph_cell(ui: &mut egui::Ui, graph: &GraphRow) {
    const COLOURS: [egui::Color32; 6] = [
        egui::Color32::from_rgb(0x4c, 0x8b, 0xf5),
        ADDED,
        egui::Color32::from_rgb(0xe0, 0x8a, 0x2b),
        egui::Color32::from_rgb(0xb4, 0x5c, 0xd6),
        egui::Color32::from_rgb(0xd6, 0x4c, 0x5c),
        egui::Color32::from_rgb(0x3a, 0xb0, 0xb0),
    ];
    // Lines run into the spacing between rows, so a lane reads as unbroken.
    let gap = ui.spacing().item_spacing.y / 2.0;
    let cell = ui.max_rect();
    let (top, bottom) = (cell.top() - gap, cell.bottom() + gap);
    let mid = cell.top() + ROW_HEIGHT / 2.0;
    let x = |lane: usize| cell.left() + LANE_WIDTH * (lane as f32 + 0.5);
    let stroke = |lane: usize| egui::Stroke::new(1.5, COLOURS[lane % COLOURS.len()]);
    // The cell clips to its own rows, which would cut the lines at the gap.
    let mut painter = ui.painter().clone();
    let clip = ui.clip_rect();
    painter.set_clip_rect(egui::Rect::from_x_y_ranges(
        clip.x_range(),
        clip.top() - gap..=clip.bottom() + gap,
    ));
    for &(from, to) in &graph.upper {
        let lane = if from == graph.node { to } else { from };
        painter.line_segment(
            [egui::pos2(x(from), top), egui::pos2(x(to), mid)],
            stroke(lane),
        );
    }
    for &(from, to) in &graph.lower {
        painter.line_segment(
            [egui::pos2(x(from), mid), egui::pos2(x(to), bottom)],
            stroke(to),
        );
    }
    painter.circle_filled(
        egui::pos2(x(graph.node), mid),
        3.5,
        COLOURS[graph.node % COLOURS.len()],
    );
}

/// A file's preview: its text, rendered Markdown unless `markdown_source`, its image, or its type
/// and size.
fn preview_view(ui: &mut egui::Ui, preview: &Preview, markdown_source: bool) {
    match preview {
        Preview::Text(text) if text.markdown && !markdown_source => {
            egui::ScrollArea::both()
                .auto_shrink(false)
                .show(ui, |ui| markdown(ui, &text.text));
        }
        Preview::Text(text) => text_lines(ui, text),
        Preview::Image { uri, bytes } => {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(egui::Image::from_bytes(uri.clone(), bytes.clone()).shrink_to_fit());
            });
        }
        Preview::Binary { kind, size } => {
            ui.label(kind);
            ui.weak(format!("{size} B"));
        }
        Preview::Missing => {
            ui.weak("The file is not in the working tree.");
        }
    }
}

/// What a merge check found, in a sentence or two.
#[lore_macro::test_pub]
fn merge_check_summary(check: &MergeCheck) -> String {
    match &check.progress {
        Progress::Idle | Progress::Running => "Checking for conflicts…".to_owned(),
        Progress::Failed(error) => format!("The check for conflicts failed: {error}"),
        Progress::Done if check.conflict_count == 0 => {
            format!("{} file(s) change, with no conflicts.", check.changes)
        }
        Progress::Done => {
            let mut summary = format!(
                "{} file(s) merge cleanly, and {} conflict; resolve them in Changes before \
                 committing the merge:",
                check.changes, check.conflict_count
            );
            for path in &check.conflicts {
                summary.push_str("\n  ");
                summary.push_str(path);
            }
            if check.conflict_count > CONFLICTS_SHOWN {
                summary.push_str(&format!(
                    "\n  and {} more",
                    check.conflict_count - CONFLICTS_SHOWN
                ));
            }
            summary
        }
    }
}

/// A short word in a coloured frame, such as a branch's tag.
fn tag_label(ui: &mut egui::Ui, tag: &str, colour: egui::Color32) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, colour))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(4, 0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(tag).small().color(colour));
        });
}

/// A file's change as a letter in its colour, with the change named on hover.
fn mark_label(ui: &mut egui::Ui, mark: Mark) {
    let visuals = ui.visuals();
    let (letter, colour, name) = match mark.action {
        _ if mark.conflict => ("!", visuals.error_fg_color, "conflict"),
        LoreFileAction::Add => ("A", ADDED, "added"),
        LoreFileAction::Keep => ("M", visuals.warn_fg_color, "modified"),
        LoreFileAction::Delete => ("D", visuals.error_fg_color, "deleted"),
        LoreFileAction::Move => ("R", visuals.hyperlink_color, "moved"),
        LoreFileAction::Copy => ("C", visuals.hyperlink_color, "copied"),
    };
    ui.colored_label(colour, egui::RichText::new(letter).strong())
        .on_hover_text(name);
}

/// A text file's lines with their numbers, drawing only the lines in view.
fn text_lines(ui: &mut egui::Ui, text: &TextPreview) {
    if text.cut {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "The file is cut at {} MB; the rest is not shown.",
                PREVIEW_CAP >> 20
            ),
        );
    }
    rows_table(ui)
        .column(Column::exact(48.0))
        .column(Column::remainder().clip(true))
        .body(|body| {
            body.rows(LINE_HEIGHT, text.line_count(), |mut row| {
                let index = row.index();
                row.col(|ui| {
                    ui.weak((index + 1).to_string());
                });
                row.col(|ui| {
                    ui.label(egui::RichText::new(text.line(index)).monospace());
                });
            });
        });
}

/// Markdown as formatted text: headings, lists, quotes and code blocks.
// ponytail: line by line, with no inline emphasis, links or tables, and every line laid out each
// frame; use a CommonMark renderer if previews need more.
fn markdown(ui: &mut egui::Ui, text: &str) {
    let mut code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            ui.label(egui::RichText::new(line).monospace());
            continue;
        }
        let level = trimmed.bytes().take_while(|&byte| byte == b'#').count();
        if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            let size = [22.0, 19.0, 17.0, 15.0, 14.0, 13.0][level - 1];
            ui.label(
                egui::RichText::new(trimmed[level..].trim())
                    .size(size)
                    .strong(),
            );
        } else if let Some(item) = ["- ", "* ", "+ "]
            .into_iter()
            .find_map(|bullet| trimmed.strip_prefix(bullet))
        {
            let indent = (line.len() - trimmed.len()) as f32 * 6.0;
            ui.horizontal_wrapped(|ui| {
                ui.add_space(indent);
                ui.label(format!("•  {item}"));
            });
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            ui.label(egui::RichText::new(quote.trim()).italics().weak());
        } else if trimmed.is_empty() {
            ui.add_space(6.0);
        } else {
            ui.label(line);
        }
    }
}

/// A commit message from its summary and description: the summary alone, or the two parted by a
/// blank line.
#[lore_macro::test_pub]
fn commit_message(summary: &str, description: &str) -> String {
    match (summary.trim(), description.trim()) {
        (summary, "") => summary.to_owned(),
        (summary, description) => format!("{summary}\n\n{description}"),
    }
}

/// The start of a revision hash, enough to tell revisions apart in a header.
fn short(revision: &str) -> &str {
    &revision[..revision.len().min(12)]
}

/// A commit time, in milliseconds since the Unix epoch, as local date and time.
fn format_time(millis: u64) -> String {
    chrono::DateTime::from_timestamp_millis(millis as i64).map_or_else(String::new, |time| {
        time.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
}
