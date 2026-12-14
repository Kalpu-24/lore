// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! Runs library calls off the UI thread.
//!
//! `lore::call_delegation::run_command` blocks on the library's runtime, so each call runs on a
//! thread of its own. Its events arrive on the library's worker threads and are passed on, as
//! messages, to a sink the caller supplies.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::JoinHandle;

use eframe::egui;
use lore::auth::LoreAuthLocalUserInfoArgs;
use lore::auth::LoreAuthLoginInteractiveArgs;
use lore::auth::LoreAuthLogoutArgs;
use lore::branch::LoreBranchArchiveArgs;
use lore::branch::LoreBranchCreateArgs;
use lore::branch::LoreBranchMergeAbortArgs;
use lore::branch::LoreBranchMergeResolveArgs;
use lore::branch::LoreBranchMergeResolveMineArgs;
use lore::branch::LoreBranchMergeResolveTheirsArgs;
use lore::branch::LoreBranchMergeRestartArgs;
use lore::branch::LoreBranchMergeStartArgs;
use lore::branch::LoreBranchProtectArgs;
use lore::branch::LoreBranchPushArgs;
use lore::branch::LoreBranchSwitchArgs;
use lore::branch::LoreBranchUnprotectArgs;
use lore::call_delegation::run_command;
use lore::file::LoreFileResetArgs;
use lore::file::LoreFileStageArgs;
use lore::file::LoreFileUnstageArgs;
use lore::interface::LoreArray;
use lore::interface::LoreEvent;
use lore::interface::LoreGlobalArgs;
use lore::interface::LoreRepositoryStatusArgs;
use lore::interface::LoreSharedStoreMode;
use lore::interface::LoreString;
use lore::lock::LoreLockFileAcquireArgs;
use lore::lock::LoreLockFileReleaseArgs;
use lore::remote::command::LoreCommand;
use lore::repository::LoreRepositoryCloneArgs;
use lore::repository::LoreRepositoryConfigGetArgs;
use lore::repository::LoreRepositoryCreateArgs;
use lore::repository::LoreVfsType;
use lore::revision::LoreRevisionCommitArgs;
use lore::revision::LoreRevisionRevertAbortArgs;
use lore::revision::LoreRevisionRevertArgs;
use lore::revision::LoreRevisionSyncArgs;
use parking_lot::Mutex;

use crate::status::StatusMessage;
use crate::status::User;

/// What a request changes in the instance before its status is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Change nothing: only read the status.
    None,
    /// Stage these paths, relative to the instance's root; the root stages every dirty file.
    Stage(Vec<String>),
    /// Unstage these paths, relative to the instance's root; the root unstages everything.
    Unstage(Vec<String>),
    /// Reset these paths, relative to the instance's root, to the current revision, discarding
    /// their changes.
    Revert(Vec<String>),
    /// Commit the staged files with this message.
    Commit(String),
    /// Bring the instance to this revision of its branch, or to the branch's tip when empty,
    /// merging when local and remote have diverged.
    Sync(String),
    /// Bring the instance to its branch's tip under a view filter of these rules, which
    /// exclude as `.gitignore` does; empty rules keep everything.
    SetView(String),
    /// Push the branch of this name and its revisions to the remote. The library takes an unnamed
    /// branch to end at the instance's revision, and drops what the branch holds after it.
    Push(String),
    /// Push the branch of this name even where the remote's has moved on, replacing it.
    ForcePush(String),
    /// Sign in to the instance's remote in the browser.
    LogIn,
    /// Remove every stored identity for the instance's auth service.
    LogOut,
    /// Create a branch of this name at the current revision; the instance moves to it.
    CreateBranch(String),
    /// Switch the instance to a branch, at this revision or at its latest when empty.
    Switch {
        branch: String,
        revision: String,
    },
    /// Commit the inverse of a revision's changes on the current branch. Where later revisions
    /// changed the same lines, nothing changes and the request fails.
    Undo {
        revision: String,
        message: String,
    },
    /// Archive the branch of this name, here and on the remote.
    Archive(String),
    /// Stop anyone from pushing to the branch of this name, or let them again.
    Protect(String),
    Unprotect(String),
    /// Merge the branch of this name into the current one, committing when nothing conflicts.
    Merge(String),
    /// Resolve these conflicted paths with the side the library merges into: the current branch's,
    /// or the remote's where a sync merges.
    KeepMine(Vec<String>),
    /// Resolve these conflicted paths with the side the library merges from.
    KeepTheirs(Vec<String>),
    /// Resolve these conflicted paths with what the working tree holds.
    Resolve(Vec<String>),
    /// Merge these paths again, with their conflicts marked up as when the merge started.
    Restart(Vec<String>),
    /// Abandon the merge in progress, returning the files to the current revision.
    AbortMerge,
    /// Lock these paths, relative to the instance's root, on the current branch.
    Lock(Vec<String>),
    /// Release the locks on these paths, relative to the instance's root, on the branch of this
    /// name or id; empty for the current one.
    Unlock {
        branch: String,
        paths: Vec<String>,
    },
    /// Create a local-only repository of this name at the instance's path, which needs no server.
    CreateLocal(String),
    /// Clone the repository at this URL into the instance's path, which must not exist yet.
    Clone {
        url: String,
        /// The branch or revision to start from; empty for the default branch's latest.
        start_from: String,
        /// A view file limiting which folders are cloned; empty for everything.
        view: String,
    },
    /// Make these changes one after the other, up to the first that fails. Once one of them is
    /// made the status is read, and a later one's failure is reported beside it.
    Several(Vec<Change>),
}

impl Change {
    /// Discard every change not committed, then bring the instance to its branch's tip as `Sync`
    /// does. The library's own ways to force a sync don't do this: its `force` also drops the
    /// commits the remote doesn't have, and its `reset` is passed over where the branch diverged.
    pub fn force_sync() -> Self {
        let root = || vec![String::new()];
        Self::Several(vec![
            Self::Unstage(root()),
            Self::Revert(root()),
            Self::Sync(String::new()),
        ])
    }

    /// The changes to make, one after the other.
    pub fn steps(&self) -> &[Self] {
        match self {
            Self::Several(steps) => steps,
            step => std::slice::from_ref(step),
        }
    }

    /// Whether the change can start or end a merge. A merge with conflicts forgets the files
    /// marked as changed before it, so only a scan lists them.
    pub fn merges(&self) -> bool {
        self.steps()
            .iter()
            .any(|step| matches!(step, Self::Merge(_) | Self::AbortMerge | Self::Sync(_)))
    }

    /// Whether the change writes files of the working tree, so can fail with some written.
    pub(crate) fn writes_files(&self) -> bool {
        self.merges()
            || matches!(
                self,
                Self::Undo { .. }
                    | Self::Switch { .. }
                    | Self::SetView(_)
                    | Self::Revert(_)
                    | Self::KeepMine(_)
                    | Self::KeepTheirs(_)
                    | Self::Restart(_)
            )
    }
}

/// A call on one repository instance: an optional change, then a status read.
#[derive(Debug, Clone)]
pub struct StatusRequest {
    /// The path of the instance's working tree.
    pub instance_path: String,
    /// Walk the working tree and reconcile it against the current revision, as
    /// `lore status --scan` does, rather than report the tracked state.
    pub scan: bool,
    pub change: Change,
}

/// Runs a request on a thread of its own and passes each message it produces to `sink`, ending
/// with one [`StatusMessage::Complete`].
///
/// A change that fails with nothing made ends the request with its error before
/// [`StatusMessage::Begin`], so the view keeps the status it had. After any other, the status is
/// read again rather than inferred.
pub fn spawn_status(
    request: StatusRequest,
    sink: impl Fn(StatusMessage) + Send + Sync + 'static,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("lore-desktop-call".into())
        .spawn(move || run_request(request, sink))
}

/// Runs a read-only `command` on the instance at `instance_path`, on a thread of its own, and
/// passes the message `map` makes of each event to `sink`. Its last message is the one `map`
/// makes of the `Complete` event, or the one `fail` makes of the error when the arguments are
/// refused before the call starts.
///
/// Reads may run beside the instance's status call, as the library allows read-only operations
/// to run concurrently.
pub fn spawn_read<M: 'static>(
    instance_path: &str,
    command: LoreCommand,
    map: fn(&LoreEvent) -> Option<M>,
    fail: fn(String) -> M,
    sink: impl Fn(M) + Send + Sync + 'static,
) -> std::io::Result<JoinHandle<()>> {
    let mut globals = LoreGlobalArgs {
        repository_path: instance_path.into(),
        ..Default::default()
    };
    std::thread::Builder::new()
        .name("lore-desktop-read".into())
        .spawn(move || {
            if let Err(err) = globals.validate() {
                sink(fail(err.to_string()));
                return;
            }
            let callback: Box<dyn Fn(&LoreEvent) + Send + Sync> = Box::new(move |event| {
                if let Some(message) = map(event) {
                    sink(message);
                }
            });
            run_command(globals, command, Some(callback));
        })
}

/// Takes every message waiting in `slot`'s channel and passes it to `apply`. Once the call's
/// thread has ended and its messages are taken, empties `slot` and returns true.
pub fn drain<M>(slot: &mut Option<mpsc::Receiver<M>>, mut apply: impl FnMut(M)) -> bool {
    let Some(receiver) = slot else {
        return false;
    };
    loop {
        match receiver.try_recv() {
            Ok(message) => apply(message),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                *slot = None;
                return true;
            }
        }
    }
}

/// A channel whose sender asks `ctx` to repaint after each message, so the window draws it.
pub fn repainting_channel<M: Send + 'static>(
    ctx: &egui::Context,
) -> (impl Fn(M) + Send + Sync + 'static, mpsc::Receiver<M>) {
    let (sender, receiver) = mpsc::channel();
    let repaint = ctx.clone();
    let sink = move |message| {
        // The tab may have closed; nothing is left to show the message then.
        let _ = sender.send(message);
        repaint.request_repaint();
    };
    (sink, receiver)
}

type Sink = Arc<dyn Fn(StatusMessage) + Send + Sync>;

fn run_request(request: StatusRequest, sink: impl Fn(StatusMessage) + Send + Sync + 'static) {
    let sink: Sink = Arc::new(sink);
    let mut globals = LoreGlobalArgs {
        repository_path: request.instance_path.as_str().into(),
        ..Default::default()
    };
    if let Err(err) = globals.validate() {
        sink(StatusMessage::Complete(Err(err.to_string())));
        return;
    }
    for (made, step) in request.change.steps().iter().enumerate() {
        match run_step(&request.instance_path, globals.clone(), step, &sink) {
            Ok(()) => {}
            Err(message) if made == 0 && !step.writes_files() => {
                sink(StatusMessage::Complete(Err(message)));
                return;
            }
            Err(message) => {
                sink(StatusMessage::Warning(message));
                break;
            }
        }
    }
    sink(StatusMessage::User(read_user(globals.clone())));
    sink(StatusMessage::Remote(read_remote_url(globals.clone())));
    sink(StatusMessage::Begin);
    let args = LoreRepositoryStatusArgs {
        staged: 1,
        scan: request.scan.into(),
        check_dirty: 0,
        reset: 0,
        sync_point: 0,
        revision_only: 0,
        count: 0,
        paths: LoreArray::default(),
    };
    let callback: Box<dyn Fn(&LoreEvent) + Send + Sync> = Box::new(move |event| {
        if let Some(message) = StatusMessage::from_event(event) {
            sink(message);
        }
    });
    // The call reports its outcome, success or failure, through its `Complete` event.
    run_command(globals, args.into(), Some(callback));
}

/// Makes one `change` to the instance, and returns the error it ends with.
fn run_step(
    instance_path: &str,
    mut globals: LoreGlobalArgs,
    change: &Change,
    sink: &Sink,
) -> Result<(), String> {
    match change {
        Change::CreateLocal(_) => {
            // Named rather than given a URL, a repository made with only local data needs no
            // server.
            globals.local = 1;
            std::fs::create_dir_all(instance_path)
                .map_err(|err| format!("could not make {instance_path}: {err}"))?;
        }
        Change::ForcePush(_) => globals.force = 1,
        _ => {}
    }
    // The sync reads the view's rules from a file, removed once it has.
    let view = match change {
        Change::SetView(rules) => {
            let file = view_file(instance_path);
            std::fs::write(&file, rules)
                .map_err(|err| format!("could not write the view to {}: {err}", file.display()))?;
            Some(file)
        }
        _ => None,
    };
    let (outcome, undo) = match change_command(instance_path, change.clone()) {
        Some(command) => run_change(globals.clone(), command, sink),
        None => (Ok(()), None),
    };
    if let Some(file) = view {
        let _ = std::fs::remove_file(file);
    }
    let Some(in_conflict) = undo else {
        return outcome;
    };
    // An undo that staged its changes without committing them would leave them in the way.
    if in_conflict || outcome.is_err() {
        let aborted = run_change(globals, LoreRevisionRevertAbortArgs {}.into(), sink).0;
        let why = outcome.err().unwrap_or_else(|| {
            "Later commits changed the same lines, so this commit can't be undone on its own"
                .to_owned()
        });
        return Err(match aborted {
            Ok(()) => format!("{why}. Nothing was changed."),
            Err(error) => {
                format!("{why}. The undo is left half made, as ending it failed: {error}")
            }
        });
    }
    Ok(())
}

/// `path`, relative to the instance's root, as the absolute path the library takes: it resolves
/// a relative path against the process's working directory. The empty path is the root.
pub fn absolute_path(instance_path: &str, path: &str) -> LoreString {
    match path {
        "" => LoreString::from(instance_path),
        path => LoreString::from(
            Path::new(instance_path)
                .join(path)
                .to_string_lossy()
                .as_ref(),
        ),
    }
}

/// The revision specifier a clone starts from, for what the user typed: a full revision hash or a
/// specifier as it is, and anything else as a branch name, at its latest revision, as
/// `lore clone --branch` does. Empty stays empty: the default branch's latest.
pub fn start_revision(start_from: &str) -> String {
    let start_from = start_from.trim();
    let is_hash = start_from.len() == 64 && start_from.chars().all(|c| c.is_ascii_hexdigit());
    if start_from.is_empty() || is_hash || start_from.contains('@') {
        start_from.to_owned()
    } else {
        format!("{start_from}@latest")
    }
}

/// The library command for `change`, with its paths made absolute under `instance_path`.
#[lore_macro::test_pub]
fn change_command(instance_path: &str, change: Change) -> Option<LoreCommand> {
    let paths = |paths: Vec<String>| {
        LoreArray::from_vec(
            paths
                .iter()
                .map(|path| absolute_path(instance_path, path))
                .collect(),
        )
    };
    Some(match change {
        Change::None | Change::Several(_) => return None,
        Change::Stage(list) => LoreFileStageArgs {
            paths: paths(list),
            case_change: 0,
            scan: 0,
        }
        .into(),
        Change::Unstage(list) => LoreFileUnstageArgs { paths: paths(list) }.into(),
        Change::Revert(list) => LoreFileResetArgs {
            paths: paths(list),
            // Empty resets to the current revision, as `lore file reset` does without
            // `--revision`.
            revision: LoreString::from(""),
            purge: 0,
        }
        .into(),
        Change::Commit(message) => LoreRevisionCommitArgs {
            message: message.as_str().into(),
            ..Default::default()
        }
        .into(),
        // Empty syncs to the branch tip, as `lore sync` does without a revision.
        Change::Sync(revision) => LoreRevisionSyncArgs {
            revision: revision.as_str().into(),
            ..Default::default()
        }
        .into(),
        Change::SetView(_) => LoreRevisionSyncArgs {
            view: view_file(instance_path).to_string_lossy().as_ref().into(),
            ..Default::default()
        }
        .into(),
        Change::Push(branch) | Change::ForcePush(branch) => LoreBranchPushArgs {
            branch: branch.as_str().into(),
            fast_forward_merge: 0,
        }
        .into(),
        Change::Undo { revision, message } => LoreRevisionRevertArgs {
            revision: revision.as_str().into(),
            message: message.as_str().into(),
            no_commit: 0,
        }
        .into(),
        Change::Archive(branch) => LoreBranchArchiveArgs {
            branch: branch.as_str().into(),
            layer: LoreString::from(""),
            include_layers: 0,
            link: LoreString::from(""),
            include_links: 0,
        }
        .into(),
        Change::Protect(branch) => LoreBranchProtectArgs {
            branch: branch.as_str().into(),
        }
        .into(),
        Change::Unprotect(branch) => LoreBranchUnprotectArgs {
            branch: branch.as_str().into(),
        }
        .into(),
        // Empty URLs resolve from the instance's remote.
        Change::LogIn => LoreAuthLoginInteractiveArgs {
            remote_url: LoreString::from(""),
            no_browser: 0,
            reuse_session: 0,
        }
        .into(),
        Change::LogOut => LoreAuthLogoutArgs {
            auth_url: LoreString::from(""),
            resource: LoreString::from(""),
            user_id: LoreString::from(""),
        }
        .into(),
        Change::CreateBranch(name) => LoreBranchCreateArgs {
            branch: name.as_str().into(),
            category: LoreString::from(""),
            id: LoreString::from(""),
        }
        .into(),
        Change::Switch { branch, revision } => LoreBranchSwitchArgs {
            branch: branch.as_str().into(),
            revision: revision.as_str().into(),
            reset: 0,
            bare: 0,
        }
        .into(),
        // An empty message lets the library write the merge's own, as `lore merge` does.
        Change::Merge(name) => LoreBranchMergeStartArgs {
            branch: name.as_str().into(),
            message: LoreString::from(""),
            no_commit: 0,
            link: LoreString::from(""),
            ignore_links: 0,
            inherit_metadata: LoreArray::default(),
            link_paths: LoreArray::default(),
            link_messages: LoreArray::default(),
        }
        .into(),
        Change::KeepMine(list) => LoreBranchMergeResolveMineArgs { paths: paths(list) }.into(),
        Change::KeepTheirs(list) => LoreBranchMergeResolveTheirsArgs { paths: paths(list) }.into(),
        Change::Resolve(list) => LoreBranchMergeResolveArgs { paths: paths(list) }.into(),
        Change::Restart(list) => LoreBranchMergeRestartArgs { paths: paths(list) }.into(),
        Change::AbortMerge => LoreBranchMergeAbortArgs {
            link: LoreString::from(""),
            ignore_links: 0,
        }
        .into(),
        // An empty branch is the current one.
        Change::Lock(list) => LoreLockFileAcquireArgs {
            paths: paths(list),
            branch: LoreString::from(""),
        }
        .into(),
        Change::CreateLocal(name) => LoreRepositoryCreateArgs {
            repository_url: name.as_str().into(),
            description: LoreString::from(""),
            id: LoreString::from(""),
            vfs: LoreVfsType::default(),
            use_shared_store: LoreSharedStoreMode::default(),
            shared_store_path: LoreString::from(""),
        }
        .into(),
        Change::Clone {
            url,
            start_from,
            view,
        } => LoreRepositoryCloneArgs {
            repository_url: url.as_str().into(),
            revision: start_revision(&start_from).as_str().into(),
            view: view.as_str().into(),
            ..Default::default()
        }
        .into(),
        // With no owner named, the remote releases only what this user may release.
        Change::Unlock {
            branch,
            paths: list,
        } => LoreLockFileReleaseArgs {
            paths: paths(list),
            branch: branch.as_str().into(),
            owner: LoreString::from(""),
            owner_id: LoreString::from(""),
        }
        .into(),
    })
}

/// Runs `command` to completion, passing its progress to `sink`. Returns the outcome its
/// `Complete` event reports and, once an undo has staged its changes, whether they conflict.
fn run_change(
    globals: LoreGlobalArgs,
    command: LoreCommand,
    sink: &Sink,
) -> (Result<(), String>, Option<bool>) {
    let unreported = Err("the call ended without reporting".to_owned());
    let found = Arc::new(Mutex::new((unreported, None)));
    let reported = Arc::clone(&found);
    let sink = Arc::clone(sink);
    let callback: Box<dyn Fn(&LoreEvent) + Send + Sync> = Box::new(move |event| {
        if let LoreEvent::RevertStartEnd(data) = event {
            reported.lock().1 = Some(data.has_conflicts != 0);
        }
        match StatusMessage::from_event(event) {
            Some(StatusMessage::Complete(result)) => reported.lock().0 = result,
            Some(message @ StatusMessage::Progress(..)) => sink(message),
            _ => {}
        }
    });
    run_command(globals, command, Some(callback));
    found.lock().clone()
}

/// Where a view's rules are written for the sync that applies them, one file per instance.
#[lore_macro::test_pub]
fn view_file(instance_path: &str) -> std::path::PathBuf {
    use std::hash::Hash;
    use std::hash::Hasher;
    // `DefaultHasher::new` hashes alike on every call, so the writer and the sync agree.
    let mut hasher = std::hash::DefaultHasher::new();
    instance_path.hash(&mut hasher);
    let hash = hasher.finish();
    std::env::temp_dir().join(format!("lore-desktop-{}-{hash:x}.view", std::process::id()))
}

/// The URL of the instance's remote, empty for a repository with only local data, or `None` when
/// the instance's config could not be read.
fn read_remote_url(globals: LoreGlobalArgs) -> Option<String> {
    let url = Arc::new(Mutex::new(None));
    let found = Arc::clone(&url);
    let callback: Box<dyn Fn(&LoreEvent) + Send + Sync> = Box::new(move |event| {
        if let LoreEvent::RepositoryConfigGet(data) = event {
            *found.lock() = Some(data.value.as_str().to_owned());
        }
    });
    let args = LoreRepositoryConfigGetArgs {
        key: LoreString::from("remote_url"),
    };
    run_command(globals, args.into(), Some(callback));
    url.lock().take()
}

/// The user the instance's remote knows this client as, from the locally stored token, or
/// `None` when no one is signed in or the call fails.
fn read_user(globals: LoreGlobalArgs) -> Option<User> {
    let user = Arc::new(Mutex::new(None));
    let found = Arc::clone(&user);
    let callback: Box<dyn Fn(&LoreEvent) + Send + Sync> = Box::new(move |event| {
        if let Some(StatusMessage::User(name)) = StatusMessage::from_event(event) {
            *found.lock() = name;
        }
    });
    let args = LoreAuthLocalUserInfoArgs {
        auth_endpoint: LoreString::from(""),
        user_ids: LoreArray::default(),
        with_identity_token: 0,
        with_access_token: 0,
        with_claims: 0,
    };
    // Without a stored token the call fails; that reads as signed out.
    run_command(globals, args.into(), Some(callback));
    user.lock().take()
}
