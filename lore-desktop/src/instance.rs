// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! One repository instance's tab: what it holds, and the calls that read and change it. Its
//! modules draw it: the frame around the pages, each page, and the dialogs over them.

use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::mpsc;

use eframe::egui;
use lore::auth::LoreAuthUserInfoArgs;
use lore::branch::LoreBranchListArgs;
use lore::file::LoreFileDiffArgs;
use lore::file::LoreFileHistoryArgs;
use lore::interface::LoreArray;
use lore::interface::LoreEvent;
use lore::interface::LoreString;
use lore::lock::LoreLockFileQueryArgs;
use lore::notification::LoreNotificationSubscribeArgs;
use lore::notification::LoreNotificationUnsubscribeArgs;
use lore::remote::command::LoreCommand;
use lore::revision::LoreRevisionHistoryArgs;
use lore::revision::LoreRevisionInfoArgs;

use self::branches::NewBranch;
use self::finder::Finder;
use self::history::Lists;
use crate::branches::BranchMessage;
use crate::branches::BranchModel;
use crate::branches::BranchRow;
use crate::branches::MergeCheck;
use crate::branches::MergeCheckMessage;
use crate::conflict::ConflictEditor;
use crate::diff::DiffMessage;
use crate::diff::DiffModel;
use crate::files::Browser;
use crate::files::FileTree;
use crate::files::Preview;
use crate::files::read_preview;
use crate::history::HistoryMessage;
use crate::history::HistoryModel;
use crate::history::RevisionRow;
use crate::history::is_none;
use crate::home::HomeAction;
use crate::home::HomeState;
use crate::library::Library;
use crate::library::folder_name;
use crate::locks::LockMessage;
use crate::locks::LockModel;
use crate::notify::Live;
use crate::notify::LiveModel;
use crate::notify::NotifyMessage;
use crate::status::Progress;
use crate::status::Section;
use crate::status::StatusMessage;
use crate::status::StatusModel;
use crate::worker::Change;
use crate::worker::StatusRequest;
use crate::worker::absolute_path;
use crate::worker::drain;
use crate::worker::repainting_channel;
use crate::worker::spawn_read;
use crate::worker::spawn_status;

mod branches;
mod changes;
mod conflicts;
mod dialogs;
mod files;
mod finder;
mod frame;
mod history;
mod locks;
mod parts;

/// The most revisions the history reads of the current branch at first.
const HISTORY_LIMIT: u32 = 500;
/// The most other branches the history reads, and the most revisions of each.
const OTHER_BRANCHES: usize = 40;
const OTHER_LIMIT: u32 = 200;

/// The most revisions a file's history lists, and how many the file browser shows of it.
const FILE_HISTORY_LIMIT: u32 = 200;
const LAST_CHANGES: u32 = 5;

/// Why what needs a remote is off for a repository with only local data.
const NO_REMOTE: &str = "This repository has only local data: there is no remote";

/// Why what makes a commit is off while the instance is at an older version of its branch.
const BEHIND: &str = "Your files are at an older version. Sync first, or start a branch from here";

/// Why what starts a merge or an undo is off while a merge is in progress.
const MERGING: &str = "Finish the merge first, or cancel it";

/// Why a file settled in a sync's merge can't return to conflict: the library would mark its sides
/// up the other way round.
const SYNCING: &str = "To settle it again, cancel the merge and sync again";

/// One repository instance and its status.
#[lore_macro::test_pub]
pub struct Instance {
    instance_path: String,
    status: StatusModel,
    /// Messages of the running call, sent from the library's threads.
    messages: Option<mpsc::Receiver<StatusMessage>>,
    /// The message typed for the next commit.
    commit_message: String,
    /// The message the running call commits with, cleared once the commit succeeds.
    committing: Option<String>,
    /// The branches, and with them the history, are read again once the running call succeeds.
    reloads: bool,
    /// The running call takes or releases locks, so they are read again once it succeeds.
    changes_locks: bool,
    /// A change waiting for the user to confirm it.
    pending_confirm: Option<Change>,
    view: View,

    /// The history of the branches read, and the read running.
    history: HistoryModel,
    reading: HistoryRead,
    /// The most revisions to read of the current branch, and whether it has more.
    history_limit: u32,
    history_more: bool,
    /// Which of the history the pages list.
    lists: Lists,
    /// Messages of the running info call on the selected revision.
    changes_messages: Option<mpsc::Receiver<HistoryMessage>>,
    /// The file whose history takes the place of the branches'.
    file_history: Option<FileHistory>,

    /// The diff shown, and the page it was opened from.
    diff: Option<(View, DiffModel)>,
    diff_messages: Option<mpsc::Receiver<DiffMessage>>,

    branches: BranchModel,
    branch_messages: Option<mpsc::Receiver<BranchMessage>>,
    branch_filter: Option<String>,
    /// Whether the selected branch is protected, once that was read.
    protected: Option<bool>,
    protected_messages: Option<mpsc::Receiver<bool>>,
    /// The branch being named, while the dialog for a new one is open.
    new_branch: Option<NewBranch>,
    /// What the merge waiting for confirmation does, as far as it has been read.
    merge_check: MergeCheck,
    merge_check_messages: Option<mpsc::Receiver<MergeCheckMessage>>,

    locks: LockModel,
    lock_messages: Option<mpsc::Receiver<LockMessage>>,
    lock_filter: Option<String>,

    /// The names of the people whose ids the pages show, and the ids asked about.
    names: HashMap<String, String>,
    names_asked: HashSet<String>,
    name_messages: Vec<mpsc::Receiver<StatusMessage>>,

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
    /// The user asked for a tab beside this one.
    wants_tab: bool,

    /// The changed files, and the one of them open.
    tree: FileTree,
    tree_filter: Option<String>,
    open: Option<OpenFile>,
    /// The folder browsed, and the file selected in it with its last revisions.
    browser: Browser,
    browsed: Option<OpenFile>,
    browsed_history: Option<FileHistory>,
    /// The last revision of each file the browser showed, and the one being read.
    last_changes: HashMap<String, Option<RevisionRow>>,
    last_change: Option<FileHistory>,
    /// A Markdown preview shows its source rather than the rendered text.
    markdown_source: bool,
    finder: Option<Finder>,

    /// The conflicted file open in the Conflicts page, the conflict shown of it, and whether its
    /// whole text is being edited.
    conflict: Option<ConflictEditor>,
    conflict_at: usize,
    by_hand: bool,
    /// The files of the merge left with changes not saved, to go on with where they were left.
    set_aside: Vec<ConflictEditor>,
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

/// The page a tab shows beside its navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// The changed files, the next commit and the latest ones.
    #[default]
    Home,
    Files,
    History,
    Branches,
    Locks,
    /// The files a merge left in conflict.
    Conflicts,
}

/// A read of the repository's history, one branch after another.
#[lore_macro::test_pub]
#[derive(Default)]
struct HistoryRead {
    /// What the calls that finished read, in order.
    found: HistoryModel,
    /// What the running call has read.
    part: HistoryModel,
    messages: Option<mpsc::Receiver<HistoryMessage>>,
    /// The revisions whose branches are still to be read, and how many more may be.
    queue: VecDeque<String>,
    left: usize,
}

/// A file's revisions, as last read.
#[lore_macro::test_pub]
struct FileHistory {
    path: String,
    model: HistoryModel,
    /// What the running call has read, which replaces the model once it has finished.
    part: HistoryModel,
    messages: Option<mpsc::Receiver<HistoryMessage>>,
}

impl FileHistory {
    /// Takes what its call has sent. Returns whether the call has finished.
    fn drain(&mut self) -> bool {
        let part = &mut self.part;
        let finished = drain(&mut self.messages, |message| part.apply(message));
        if finished {
            settle(&mut self.part.progress);
            self.model = std::mem::take(&mut self.part);
        }
        finished
    }
}

/// A file shown, with its preview as it was last read.
#[lore_macro::test_pub]
struct OpenFile {
    path: String,
    preview: Preview,
    /// When the file was last written, as of the preview; `None` for one not on disk.
    written: Option<std::time::SystemTime>,
}

impl Instance {
    pub fn new(instance_path: String) -> Self {
        Self {
            status: StatusModel::default(),
            messages: None,
            commit_message: String::new(),
            committing: None,
            reloads: false,
            changes_locks: false,
            pending_confirm: None,
            view: View::default(),
            history: HistoryModel::default(),
            reading: HistoryRead::default(),
            history_limit: HISTORY_LIMIT,
            history_more: false,
            lists: Lists::default(),
            changes_messages: None,
            file_history: None,
            diff: None,
            diff_messages: None,
            branches: BranchModel::default(),
            branch_messages: None,
            branch_filter: None,
            protected: None,
            protected_messages: None,
            new_branch: None,
            merge_check: MergeCheck::default(),
            merge_check_messages: None,
            locks: LockModel::default(),
            lock_messages: None,
            lock_filter: None,
            names: HashMap::new(),
            names_asked: HashSet::new(),
            name_messages: Vec::new(),
            live: LiveModel::default(),
            live_messages: None,
            updated: None,
            opened: !instance_path.trim().is_empty(),
            home: HomeState::default(),
            newly_read: None,
            recorded: None,
            wants_tab: false,
            tree: FileTree::default(),
            tree_filter: None,
            open: None,
            browser: Browser::default(),
            browsed: None,
            browsed_history: None,
            last_changes: HashMap::new(),
            last_change: None,
            markdown_source: false,
            finder: None,
            conflict: None,
            conflict_at: 0,
            by_hand: false,
            set_aside: Vec::new(),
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

    /// Whether the user has asked for a tab beside this one since the last call.
    pub fn take_wants_tab(&mut self) -> bool {
        std::mem::take(&mut self.wants_tab)
    }

    /// Shows another repository, or the home page for an empty `path`, with nothing left of the
    /// one before.
    fn hold(&mut self, path: String) {
        let home = std::mem::take(&mut self.home);
        *self = Self::new(path);
        self.home = home;
    }

    /// Carries out what the home page asked for.
    fn act(&mut self, ctx: &egui::Context, action: HomeAction) {
        let (path, change) = match action {
            HomeAction::Open(path) => {
                self.hold(path);
                self.refresh(ctx);
                return;
            }
            HomeAction::Create { path, name } => (path, Change::CreateLocal(name)),
            HomeAction::Clone {
                path,
                url,
                start_from,
                view,
            } => {
                let clone = Change::Clone {
                    url,
                    start_from,
                    view,
                };
                (path, clone)
            }
        };
        self.hold(path);
        // The home page shows the call's progress until the repository is there.
        self.opened = false;
        self.run(ctx, false, change);
    }

    /// Starts a read-only call on the instance, and returns the channel its messages come
    /// through. One that cannot start sends its failure.
    fn read<M: Send + 'static>(
        &self,
        ctx: &egui::Context,
        command: LoreCommand,
        map: fn(&LoreEvent) -> Option<M>,
        fail: fn(String) -> M,
    ) -> mpsc::Receiver<M> {
        let (sink, receiver) = repainting_channel(ctx);
        match spawn_read(self.path(), command, map, fail, sink) {
            Ok(_) => receiver,
            Err(err) => {
                let (sender, receiver) = mpsc::channel();
                let _ = sender.send(fail(format!("could not start a thread: {err}")));
                receiver
            }
        }
    }

    /// Subscribes to the remote's notifications for the instance, once its status has been read.
    fn subscribe(&mut self, ctx: &egui::Context) {
        if self.live.path.is_some() {
            return;
        }
        let path = self.path().to_owned();
        self.live.start(&path);
        self.live_messages = Some(self.read(
            ctx,
            LoreNotificationSubscribeArgs {}.into(),
            NotifyMessage::from_event,
            NotifyMessage::Failed,
        ));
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
    /// pages may be out of date, and the tab in view scans for files saved elsewhere meanwhile.
    // ponytail: no file watcher, so a save while the window keeps focus waits for Scan or the
    // next focus; watch the tree (the `notify` crate) if that proves too late.
    pub fn focused(&mut self, shown: bool) {
        self.live.focused();
        self.scan_pending |= shown && self.opened;
        if shown && !self.opened {
            self.home.reread();
        }
    }

    /// Reads the locks the remote holds on every branch. A read started before may miss what
    /// changed since, so it is left to finish with its messages going nowhere.
    fn load_locks(&mut self, ctx: &egui::Context) {
        let args = LoreLockFileQueryArgs {
            branch: "".into(),
            owner: "".into(),
            path: "".into(),
        };
        self.locks.start();
        self.lock_messages = Some(
            self.read(ctx, args.into(), LockMessage::from_event, |error| {
                LockMessage::Complete(Err(error))
            }),
        );
    }

    /// Reads the instance's branches in place of a read started before, and the history once they
    /// are known.
    fn load_branches(&mut self, ctx: &egui::Context) {
        self.branches.start();
        self.branch_messages = Some(self.read(
            ctx,
            LoreBranchListArgs { archived: 0 }.into(),
            BranchMessage::from_event,
            |error| BranchMessage::Complete(Err(error)),
        ));
    }

    /// Reads the history again, the current branch's first, which joins what was read before. The
    /// rest of that stays until the whole history is there.
    fn load_history(&mut self, ctx: &egui::Context) {
        self.history.progress = Progress::Running;
        let args = LoreRevisionHistoryArgs {
            revision: self.history_start().into(),
            length: self.history_limit,
            ..Default::default()
        };
        self.reading = HistoryRead {
            left: OTHER_BRANCHES,
            messages: Some(self.read_history(ctx, args.into())),
            ..HistoryRead::default()
        };
        self.reading.part.start();
    }

    /// The revision the current branch's history is read from: its latest, which holds what the
    /// instance is behind on when it is at an older one. Empty is the instance's own revision.
    #[lore_macro::test_pub]
    fn history_start(&self) -> &str {
        let revision = self.status.revision.as_ref();
        let latest = revision.map_or("", |revision| revision.local.as_str());
        if is_none(latest) { "" } else { latest }
    }

    fn read_history(
        &self,
        ctx: &egui::Context,
        command: LoreCommand,
    ) -> mpsc::Receiver<HistoryMessage> {
        self.read(ctx, command, HistoryMessage::from_event, |error| {
            HistoryMessage::Complete(Err(error))
        })
    }

    /// Takes the branch the history's call has read, and reads the next: what the current branch
    /// doesn't hold of the instance's revision and the remote's, then the other branches, then
    /// those merged into the current one and no longer listed, for the graph to show beside its
    /// line.
    // ponytail: one level of merges, and OTHER_BRANCHES in all; a branch merged into one of those
    // keeps a lane that runs to the bottom, and branches past that show no commits.
    #[lore_macro::test_pub]
    fn history_part_read(&mut self, ctx: &egui::Context) {
        let part = std::mem::take(&mut self.reading.part);
        let current = self.reading.found.progress == Progress::Idle;
        if current {
            if let Progress::Failed(error) = part.progress {
                self.history.progress = Progress::Failed(error);
                self.relist();
                return;
            }
            self.history_more = part.revisions.len() >= self.history_limit as usize;
            self.reading.found.progress = Progress::Done;
            self.reading.found.add(part.revisions);
            let own = self.status.revision.as_ref();
            let own =
                own.map(|revision| [Some(revision.revision.clone()), revision.pushed.clone()]);
            let branches = &self.branches.rows;
            self.reading.queue = own
                .into_iter()
                .flatten()
                .flatten()
                .chain(branches.iter().map(|row| row.latest().to_owned()))
                .chain(self.reading.found.merged_parents())
                .collect();
        } else {
            // A branch that can't be read is left out.
            self.reading.found.add(part.revisions);
        }
        while self.reading.left > 0
            && let Some(tip) = self.reading.queue.pop_front()
        {
            if is_none(&tip) || self.reading.found.position(&tip).is_some() {
                continue;
            }
            self.reading.left -= 1;
            let args = LoreRevisionHistoryArgs {
                revision: tip.as_str().into(),
                only_branch: 1,
                length: OTHER_LIMIT,
                ..Default::default()
            };
            self.reading.messages = Some(self.read_history(ctx, args.into()));
            self.reading.part.start();
            break;
        }
        if self.reading.messages.is_none() {
            self.history.progress = Progress::Done;
            let found = std::mem::take(&mut self.reading.found.revisions);
            self.history.list(found);
        } else if current {
            // The branch's new commits show beside what was read before while the others are read.
            self.history.add(self.reading.found.revisions.clone());
        } else {
            return;
        }
        self.relist();
        self.ask_names(ctx);
    }

    /// Starts a read of the last `length` revisions of the file at `path`.
    fn read_file_history(&self, ctx: &egui::Context, path: &str, length: u32) -> FileHistory {
        let args = LoreFileHistoryArgs {
            path: absolute_path(self.path(), path),
            revision: "".into(),
            branch: "".into(),
            length,
            depth: 0,
        };
        let (mut model, mut part) = (HistoryModel::default(), HistoryModel::default());
        model.start();
        part.start();
        FileHistory {
            path: path.to_owned(),
            model,
            part,
            messages: Some(self.read_history(ctx, args.into())),
        }
    }

    /// Reads the histories of files shown again, keeping what was read before until the new
    /// reads have finished.
    fn reread_file_histories(&mut self, ctx: &egui::Context) {
        self.last_changes.clear();
        // One being read may miss the commit just made.
        self.last_change = None;
        if let Some(before) = self.file_history.take() {
            self.file_history = Some(FileHistory {
                model: before.model,
                ..self.read_file_history(ctx, &before.path, FILE_HISTORY_LIMIT)
            });
        }
        if let Some(path) = self.browsed.as_ref().map(|file| file.path.clone())
            && !self.is_added(&path)
        {
            let mut file = self.read_file_history(ctx, &path, LAST_CHANGES);
            if let Some(before) = self.browsed_history.take() {
                file.model = before.model;
            }
            self.browsed_history = Some(file);
        }
    }

    /// Asks the remote for the names of the people the pages show, once for each.
    fn ask_names(&mut self, ctx: &egui::Context) {
        if self.status.user.is_none() || self.status.local_only() {
            return;
        }
        let files = [&self.file_history, &self.browsed_history];
        let files = files.into_iter().flatten();
        let people: Vec<LoreString> = self
            .history
            .revisions
            .iter()
            .chain(files.flat_map(|file| &file.model.revisions))
            .map(|row| &row.created_by)
            .chain(self.branches.rows.iter().map(|row| &row.creator))
            .chain(self.locks.rows.iter().map(|row| &row.owner))
            .filter(|id| !id.is_empty() && self.names_asked.insert((*id).clone()))
            .map(|id| id.as_str().into())
            .collect();
        if people.is_empty() {
            return;
        }
        let args = LoreAuthUserInfoArgs {
            user_ids: LoreArray::from_vec(people),
        };
        let receiver = self.read(ctx, args.into(), StatusMessage::from_event, |error| {
            StatusMessage::Complete(Err(error))
        });
        self.name_messages.push(receiver);
    }

    /// Shows the diff of `path`, relative to the instance's root, from the `source` revision to
    /// the `target` one, on the current page. An empty source is the current revision and an
    /// empty target the working tree, as for `lore file diff`. Each change is shown with this many
    /// `context` lines around it.
    fn open_diff(
        &mut self,
        ctx: &egui::Context,
        path: &str,
        source: &str,
        target: &str,
        context: u32,
    ) {
        let args = LoreFileDiffArgs {
            paths: LoreArray::from_vec(vec![absolute_path(self.path(), path)]),
            source_revision: source.into(),
            target_revision: target.into(),
            diff3: 0,
            context_lines: context,
            ignore_whitespace_eol: 0,
            ignore_whitespace_inline: 0,
        };
        // A diff opened before is left to finish; its messages go nowhere.
        self.diff_messages = Some(
            self.read(ctx, args.into(), DiffMessage::from_event, |error| {
                DiffMessage::Complete(Err(error))
            }),
        );
        match &mut self.diff {
            Some((view, diff))
                if *view == self.view
                    && (&*diff.path, &*diff.source, &*diff.target) == (path, source, target) =>
            {
                diff.read_again();
            }
            _ => self.diff = Some((self.view, DiffModel::start(path, source, target))),
        }
        if let Some((_, diff)) = &mut self.diff {
            diff.context = context;
        }
    }

    fn close_diff(&mut self) {
        self.diff = None;
        self.diff_messages = None;
    }

    /// The diff shown on the current page.
    fn shown_diff(&self) -> Option<&DiffModel> {
        let (view, diff) = self.diff.as_ref()?;
        (*view == self.view).then_some(diff)
    }

    /// Reads the preview of the file at `path`, shown in place of the one `before` it. The same
    /// file is read again only if it was written since.
    fn read_open(&self, ctx: &egui::Context, before: Option<OpenFile>, path: &str) -> OpenFile {
        let disk = self.tree.disk_path(path);
        let written = std::fs::metadata(&disk).and_then(|metadata| metadata.modified());
        let written = written.ok();
        if let Some(before) = before {
            if before.path == path && before.written == written {
                return before;
            }
            // egui keeps a decoded image until told to forget it.
            if let Preview::Image { uri, .. } = before.preview {
                ctx.forget_image(&uri);
            }
        }
        OpenFile {
            path: path.to_owned(),
            preview: read_preview(&disk),
            written,
        }
    }

    /// Shows the revision of this hash in the History page, and reads the files it changed
    /// against its parent.
    fn select_revision(&mut self, ctx: &egui::Context, revision: &str) {
        let args = LoreRevisionInfoArgs {
            revision: revision.into(),
            delta: 1,
            metadata: 0,
        };
        self.view = View::History;
        self.close_diff();
        self.history.select(revision);
        // A call on a revision selected before is left to finish; its messages go nowhere.
        self.changes_messages = Some(self.read_history(ctx, args.into()));
    }

    /// Shows the history of the file at `path` in the History page.
    fn open_file_history(&mut self, ctx: &egui::Context, path: &str) {
        self.file_history = Some(self.read_file_history(ctx, path, FILE_HISTORY_LIMIT));
        self.history.selected = None;
        self.close_diff();
        self.view = View::History;
    }

    pub fn path(&self) -> &str {
        self.instance_path.trim()
    }

    /// The tab holds a repository, rather than the home page.
    pub fn opened(&self) -> bool {
        self.opened
    }

    /// The tab's label: the working tree's directory name, or the home page's.
    pub fn title(&self) -> String {
        if self.opened {
            folder_name(self.path()).to_owned()
        } else {
            "Home".to_owned()
        }
    }

    /// Reads the status, the branches, the history and the locks, as Refresh does.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.run(ctx, false, Change::None);
    }

    /// No call that changes the instance is running, so one may start.
    fn idle(&self) -> bool {
        !self.status.is_running()
    }

    /// The current branch's name, or empty before the status is read.
    fn current_branch(&self) -> &str {
        self.status
            .revision
            .as_ref()
            .map_or("", |revision| revision.branch.as_str())
    }

    /// The instance is at its branch's latest revision, the only one the library adds a commit to.
    #[lore_macro::test_pub]
    fn at_latest(&self) -> bool {
        let revision = self.status.revision.as_ref();
        revision
            .is_some_and(|revision| revision.revision == revision.local || is_none(&revision.local))
    }

    /// The revision a merge in progress brings in.
    fn merging(&self) -> Option<&str> {
        let revision = self.status.revision.as_ref()?;
        let merged = revision.pending_merge.as_deref()?;
        if self.syncing() {
            return revision.pushed.as_deref().or(Some(merged));
        }
        Some(merged)
    }

    /// The merge in progress is a sync's, of a branch that diverged from the remote's. The library
    /// makes it the other way round: it merges the instance's revision into the remote's, so its
    /// own side is the one that comes from the remote.
    #[lore_macro::test_pub]
    fn syncing(&self) -> bool {
        let revision = self.status.revision.as_ref();
        revision.is_some_and(|revision| revision.pending_merge.as_ref() == Some(&revision.revision))
    }

    /// The change that settles the files at `paths` by keeping the instance's side whole, or the
    /// incoming one.
    #[lore_macro::test_pub]
    fn keep(&self, yours: bool, paths: Vec<String>) -> Change {
        if yours == self.syncing() {
            Change::KeepTheirs(paths)
        } else {
            Change::KeepMine(paths)
        }
    }

    /// Why switching to another branch is off, if it is: the library refuses it during a merge, and
    /// files staged would go along to the other branch.
    #[lore_macro::test_pub]
    fn switch_off(&self) -> Option<&'static str> {
        if self.merging().is_some() {
            Some(MERGING)
        } else if self.status.files(Section::Staged).is_empty() {
            None
        } else {
            Some("Commit or untick your files to switch")
        }
    }

    /// The change that pushes the current branch, with what it holds past an older version the
    /// instance is at.
    #[lore_macro::test_pub]
    fn push(&self) -> Change {
        Change::Push(self.current_branch().to_owned())
    }

    /// The branch the instance is on, once it is listed. The list's own mark of the current one is
    /// as old as the list, which a switch outruns.
    fn branch(&self) -> Option<&BranchRow> {
        self.branches.named(self.current_branch())
    }

    /// Starts a call that makes `change`, then reads the status. One call runs at a time, so the
    /// client never runs two changes on the instance at once.
    fn run(&mut self, ctx: &egui::Context, scan: bool, change: Change) {
        if !self.idle() || self.path().is_empty() {
            return;
        }
        let (sink, receiver) = repainting_channel(ctx);
        let any = |wanted: fn(&Change) -> bool| change.steps().iter().any(wanted);
        self.committing = change.steps().iter().find_map(|step| match step {
            Change::Commit(message) => Some(message.clone()),
            _ => None,
        });
        self.changes_locks = any(|step| matches!(step, Change::Lock(_) | Change::Unlock { .. }));
        self.reloads = match &change {
            Change::None => !scan,
            _ => any(|step| {
                !matches!(
                    step,
                    Change::Stage(_)
                        | Change::Unstage(_)
                        | Change::Revert(_)
                        | Change::Resolve(_)
                        | Change::Restart(_)
                        | Change::KeepMine(_)
                        | Change::KeepTheirs(_)
                        | Change::Lock(_)
                        | Change::Unlock { .. }
                )
            }),
        };
        let request = StatusRequest {
            instance_path: self.path().to_owned(),
            scan: scan || self.merging().is_some() || change.merges(),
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

    /// Folds the messages the running calls have sent since the last frame into the pages.
    pub fn drain_messages(&mut self, ctx: &egui::Context, library: &Library) {
        let mut read = false;
        let clean = self.status.files(Section::Unmerged).is_empty();
        let finished = drain(&mut self.messages, |message| {
            // The status read follows a commit only once it succeeded. A message typed since is
            // the next commit's.
            if message == StatusMessage::Begin
                && self.committing.as_deref() == Some(self.commit_message.trim())
            {
                self.commit_message.clear();
            }
            read |= message == StatusMessage::Complete(Ok(()));
            self.status.apply(message);
        });
        if finished {
            settle(&mut self.status.progress);
        }
        if read {
            self.status_read(ctx, clean);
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

        let branches = &mut self.branches;
        if drain(&mut self.branch_messages, |message| branches.apply(message)) {
            settle(&mut self.branches.progress);
            self.read_protected(ctx);
            self.load_history(ctx);
        }
        let part = &mut self.reading.part;
        if drain(&mut self.reading.messages, |message| part.apply(message)) {
            settle(&mut self.reading.part.progress);
            self.history_part_read(ctx);
        }
        let history = &mut self.history;
        if drain(&mut self.changes_messages, |message| {
            history.apply_changes(message);
        }) {
            settle(&mut self.history.changes_progress);
        }
        let mut named = false;
        for file in [&mut self.file_history, &mut self.browsed_history] {
            named |= file.as_mut().is_some_and(FileHistory::drain);
        }
        if self.last_change.as_mut().is_some_and(FileHistory::drain)
            && let Some(file) = self.last_change.take()
        {
            let last = file.model.revisions.into_iter().next();
            self.last_changes.insert(file.path, last);
        }
        if let Some((_, diff)) = &mut self.diff
            && drain(&mut self.diff_messages, |message| diff.apply(message))
        {
            settle(&mut diff.progress);
        }
        let check = &mut self.merge_check;
        if drain(&mut self.merge_check_messages, |message| {
            check.apply(message);
        }) {
            settle(&mut self.merge_check.progress);
        }
        drain(&mut self.protected_messages, |protected| {
            self.protected = Some(protected);
        });
        let locks = &mut self.locks;
        if drain(&mut self.lock_messages, |message| locks.apply(message)) {
            settle(&mut self.locks.progress);
            named = true;
        }
        if named {
            self.ask_names(ctx);
        }
        self.name_messages.retain_mut(|receiver| {
            while let Ok(message) = receiver.try_recv() {
                match message {
                    StatusMessage::User(Some(user)) => {
                        self.names.insert(user.id, user.name);
                    }
                    StatusMessage::Complete(_) => return false,
                    _ => {}
                }
            }
            true
        });
        if let Some(finder) = &mut self.finder {
            finder.drain();
        }
        drain(&mut self.live_messages, |message| self.live.apply(message));
        // A change the remote reported, or a scan asked for, waits for the tab's own call to
        // finish, so none is lost. A scan started first reads the status for the refresh too.
        if self.idle() {
            let stale = self.live.take_stale();
            if std::mem::take(&mut self.scan_pending) {
                self.run(ctx, true, Change::None);
                self.reloads |= stale;
            } else if stale {
                self.refresh(ctx);
            }
        }
    }

    /// Brings the pages in line with a status just read, before which there was no conflict
    /// where `clean`.
    #[lore_macro::test_pub]
    fn status_read(&mut self, ctx: &egui::Context, clean: bool) {
        // A create or clone the home page started is done: the tab holds the repository.
        self.opened = true;
        self.updated = Some(chrono::Local::now());
        let path = self.path().to_owned();
        if self.recorded.as_ref() != Some(&path) {
            self.recorded = Some(path.clone());
            self.newly_read = Some(path.clone());
        }
        self.subscribe(ctx);
        self.custom_view = std::fs::read_to_string(dialogs::view_rules(&path)).is_ok_and(|rules| {
            rules.lines().any(|line| {
                let line = line.trim();
                !line.is_empty() && !line.starts_with('#')
            })
        });
        self.tree.open(&path);
        self.tree.set_changes(
            Section::ALL
                .into_iter()
                .flat_map(|section| self.status.files(section)),
        );
        if self.view == View::Files {
            self.browser.read(&self.tree);
        }
        self.follow_merge(clean);
        self.reread_open(ctx);
        // A commit just made, here or by another program, is not in the history yet. Until it is
        // read, the lists stay as they were rather than go empty.
        let latest = self.history_start();
        let listed = latest.is_empty() || self.history.position(latest).is_some();
        if listed {
            self.relist();
        }
        if !listed || self.reloads || self.branches.progress == Progress::Idle {
            self.reread_file_histories(ctx);
            self.load_branches(ctx);
        }
        let locks_stale =
            self.changes_locks || self.reloads || self.locks.progress == Progress::Idle;
        if locks_stale && !self.status.local_only() {
            self.load_locks(ctx);
        }
    }
}

/// Marks a call that ended without its outcome as failed.
fn settle(progress: &mut Progress) {
    if *progress == Progress::Running {
        *progress = Progress::Failed("the call ended without reporting".to_owned());
    }
}
