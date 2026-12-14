# Plan: Rust desktop client (`lore-desktop`)

Design and rationale: `docs/proposals/2026-11-19-open-source-rust-desktop-client.md`.
Toolkit: egui/eframe, recorded in `docs/developing/decisions/00042-desktop-client-toolkit-egui.md`.
This fork is for personal use: no upstream review, sign-off or LEP acceptance gates.

## Phase 0 — Proposal

- [x] Draft the LEP.
- [ ] Fill its remaining `{TODO}`s.

## Phase 1 — Skeleton

- [x] `lore-desktop` crate in the workspace; depends on `lore` only (plus egui).
- [x] Toolkit ADR: egui.
- [x] Plumbing: each call on its own thread via `run_command`, events copied into messages on a
      channel, UI repaints on each; errors from the `Complete` event shown in the window.
- [x] Read-only status view: refresh / scan, branch and remote state, virtualised file tables.
- [x] Measure frame time on a large instance. `tests/unit/app.rs` draws the status headless: 100 and
      1,000,000 rows both draw 136 shapes, at 0.14 and 0.22 ms of CPU a frame (release, Windows).
- [x] `cargo deny` passes with egui's dependency tree: edition 2024 like the workspace, and a
      `deny.toml` exception for `epaint_default_fonts` (OFL-1.1, Ubuntu-font-1.0).

## Phase 2 — Daily loop

- [x] Open/close instances, remembered in per-user config: eframe's `persistence` storage, saved
      on exit; the path given on the command line opens as the one shown. No tab strip: the
      repository's menu switches between the open instances, and opening one already open shows it.
- [x] Changes view: status (virtualised), stage/unstage, revert, commit with message. Rows select
      by click; Stage/Unstage take the selection or, with none, the whole instance; Revert asks
      first. A change that fails keeps the last status; after one that succeeds the status is read
      again. Checked by hand against a local `loreserver`.
- [x] Sync and push, with progress (files synced, fragments uploaded). No cancel: the library has
      no way to cancel a single call yet.
- [x] Accounts: login/logout via `lore::auth`. The signed-in user is read from the stored token
      before each status read; Log in runs the browser login, Log out removes the stored
      identities for the instance's auth service. Sync, push and the remote state checked by hand
      against a local `loreserver`; login needs a server with auth configured and is unchecked.

## Phase 3 — History and branches

- [x] History view; revision details. Built on `revision history` (entries with their message,
      time and creator) and `revision info` with deltas for the selected revision's files, both
      read beside the status call. Reloads after a commit, sync or push. Checked by hand against a
      local `loreserver`.
- [x] Diff view: text side-by-side, binary as metadata; size cap. `file diff` patches laid out
      side by side, cut at 1 MB per file. Opened with Diff on one selected file in Changes (working
      tree against the current revision), or by clicking a file of a revision in History
      (against its parent). Checked by hand against a local `loreserver`.
- [x] Branches: list, create, switch; merge with conflict list and resolve mine/theirs. A
      Branches view lists local and remote branches; Create (which moves the instance to the new
      branch), Switch, and Merge into current. Conflicts list as Unmerged in Changes, with Keep
      mine / Keep theirs, and Abort merge (confirmed) beside the merge notice; a commit finishes
      the merge. Checked by hand against a local `loreserver`: create, switch, merge with a
      conflict, abort, merge again, keep theirs, commit.

## Phase 4 — Collaboration

- [x] Locks view: holders, lock/unlock. A Locks view lists the current branch's locks (path,
      holder, since), locks a typed path and releases the selected locks; Changes locks the
      selected files. Release names no owner, so the remote refuses locks the user doesn't hold.
      Checked by hand against a local `loreserver`.
- [x] Live updates through `lore::notification`; refresh-on-focus fallback. Each open instance
      subscribes once its status is read; a push, branch change or lock marks it stale, and it
      reads its views again when its own call is done. Without notifications it refreshes when the
      window gains focus, and each instance shows when it was last updated. Checked by hand
      against a local `loreserver`: a clone's push, lock and unlock each arrived.
- [x] Automatic sync, on for each repository unless paused in Settings. When idle, an instance
      pushes commits the remote lacks, a branch it doesn't have included, and syncs the remote's
      commits while nothing is ticked and the working tree is at the latest revision. A merge,
      when both moved, and a sync the library refuses wait for the user, with the reason beside
      Sync waiting, as does anything while a dialog is open. The same standing isn't tried twice;
      a failed push or sync is tried again at a focus. There is no upload of uncommitted work:
      the library has nothing to keep it in. Checked by hand against a local `loreserver`: three
      commits pushed on opening, a commit pushed after a scan, a clone's pushes synced in, a sync
      over a modified file waited, and Sync paused held.

## Phase 5 — Ship

- [ ] Packaging per platform; CI build of the client. Not done: the fork carries no workflow for
      the client. A release build on Windows opens no console window. Installers, signing and a
      macOS application bundle are left for when the client ships to others.
- [x] Docs: how-to page and tutorial; release note in `docs/release-notes/`.
      `docs/how-to/build-and-run-the-desktop-client.md`,
      `docs/tutorials/work-in-the-desktop-client.md` and `docs/release-notes/desktop-client.md`.

## Phase 6 — Parity with Epic's client

Epic published its own open source client, [EpicGames/lore-desktop](https://github.com/EpicGames/lore-desktop)
(Electron, React and TypeScript on `@lore-vcs/sdk`). This phase brings ours to its level; later
phases go past it. Ours already has what it lacks: a locks view, live updates from notifications,
million-row lists, and one native binary. In build order, foundations first:

- [x] Repositories home: the repositories you've opened, create a local-only repository, add an
      existing one, named remotes with their repositories listed, and clone (server, repository,
      location, view, start from). All repositories shows the home page; the repositories opened
      before, the remotes and the open ones are kept. Start from takes a branch name or a revision.
      A failed list offers Sign in. No Cancel clone: the library can't cancel a call. Checked by
      hand against a local `loreserver`: create local and commit, list a server, clone a branch.
      The page is a greeting, a search field with a sort menu, and one list under two tabs, the
      remote and the local repositories. A local repository's row shows its branch, its path and
      the one thing to know about it (a merge under way, its changes, or where it stands against
      its remote), read when the page opens and when the window gains focus. Creating, cloning and
      adding a remote open as dialogs.
- [x] File browser: a tree with change marks, a checkbox on each folder holding changes, and a
      switch between the changes and all files; previews of text (with its changes inline),
      Markdown (rendered or code) and images; type and size for other binaries. The tree is on
      Home, under All files beside the changes; it reads a folder from disk when it opens, at a
      focus, on Home and after a call that writes files, and deleted files and folders stay in it from the status.
      A changed text file opens on its side-by-side diff, with a Changes / File switch.
      Text is read up to 1 MB and images up to 64 MB. Markdown is rendered line by line: headings,
      lists, quotes and code blocks, without inline emphasis, links or tables. Checked by hand
      against a local `loreserver`: modified, deleted, added and whole-folder changes marked, and
      text, Markdown, PNG and binary previews read. Later changed: the rows have no file icons, the
      filter is three modes (every file, the changed ones as a tree, the changed ones as a list),
      and a search by name with `*` as a wildcard looks through the whole tree on disk in the
      background, listing up to 1000 matches.
- [x] Commit: each row has a checkbox, which stages or unstages a changed file or everything
      changed under a folder, and is mixed when part of it is staged. One over the tree does so
      for the whole instance. Conflicts are left out until resolved. The commit message is one
      field under the tree, over a button naming the branch. Reverting, from a row's menu or for
      every file not staged, asks first and leaves new files on disk, as `lore file reset` does;
      the library refuses to revert a staged file. Checked by hand on a local-only repository:
      folder checkboxes over modified, added and deleted files and a deleted folder, and a merge
      resolved and committed.
- [x] Revisions: another branch's history through a branch selector, descriptions expanded in
      place, "You" for your own revisions, and sync to a chosen revision. A revision with more
      than a summary has an arrow that shows up to 12 lines of its message in the list. "You"
      matches the signed-in user's id against the revision's author; a local-only repository
      records none. Sync to this revision asks first and works on the current branch's history;
      the library refuses it while files are modified, and Sync returns to the latest. Checked by
      hand on a local-only repository: a second branch's history, a sync to the first revision
      and back, and the refusal with a local edit.
- [x] Branches: a parent branch and name rules on create, a branch switcher in the toolbar that
      waits while files are staged, a conflict check before a merge is confirmed, and tags for
      the default, current, local and remote branches. Create takes a parent, switched to first,
      and checks the name as it is typed: the library's rules (not empty, at most 1000 bytes, not
      32 hexadecimal digits, which read as a branch id), no space at either end or control
      character, and not taken. Merge reads a branch diff with automatic resolution and confirms
      with how many files merge cleanly and the first ten that conflict. The default branch is the
      one with no branch points. Checked by hand on a local-only repository: a branch from another
      while on main, the default tag, and the check before a clean and a conflicting merge. The
      merge itself fails there with "No remote configured", which the Server item handles.
- [x] Conflicts: a three-way editor (Current, Base, Incoming, Result) that accepts either side per
      block, takes edits, and marks the file resolved; binary files picked side by side; several
      files resolved or unresolved at once. The editor reads the conflict markers the merge
      writes into the file, so each conflict shows its current, base and incoming lines with
      buttons that take one, both or the base, and the result is the file's text, edited in
      place and saved. A file that is not text shows its `~mine` (or the file) and `~theirs`
      copies side by side, kept whole. Mark resolved covers the selected Unmerged files and asks
      first when any still holds markers; Unresolve returns selected resolved files from Staged.
      Checked by hand against a local `loreserver`: a text and a binary conflict, a side taken
      and saved, resolve, unresolve, and take incoming.
- [x] Server: Sync and Push off for a local-only repository, force sync and force push behind a
      confirmation, edit the repository view, and a signed-out banner with Sign in. Each status
      read also reads the instance's `remote_url`; empty means local only, which turns off Push,
      Force push, Sign in and Merge (the library merges only with a remote). Sync stays on
      there, as it is how the tree returns to the tip after syncing to an older revision. Force
      sync unstages and resets every file, then syncs: the library's `force` also drops the commits
      not pushed yet, and its `reset` does nothing where the branch diverged. Force push sets the
      remote's tip with `force`. Edit view shows `.lore/view` and applies the rules with
      `sync --view`, through a temporary file. The banner shows when the remote refuses and no
      user is signed in. Checked by hand against a local `loreserver`: a force push over a
      diverged branch, a view that drops a folder and its clearing, a force sync over an edit,
      and a local-only repository. Not checked: the banner, as the local server runs without
      auth.
- [x] Watch the working tree and scan on its own after a save; Add to ignore from the tree. There
      is no file watcher, which would be a new dependency: the one shown scans when the window
      gains focus and when it comes into view, which is when a save made in another program
      reaches the client. A save while the client keeps focus waits for Scan. A new file or
      folder not yet staged has, on right-click in the tree, Add to .loreignore and Ignore on
      this instance only (`.lore/ignore`), each a rule from the root with the filter syntax's
      special characters escaped; it scans after. Checked by hand on a local-only
      repository: a folder and a file named `a[1]!.txt` leave the status once ignored.
- [x] Branch graph. A Graph column in History draws each revision's node and the lines to its
      parents in lanes. A branch's history follows its own line, so once it is read the client
      reads each merged branch (up to 20, each from the merge's other parent down to its branch
      point, up to 200 revisions) and lists those revisions after their merge, where they take a
      lane that joins the main line at the branch point. Only one level is read: a branch merged
      into a merged branch keeps a lane that runs to the bottom. Checked by hand against a local
      `loreserver`: a feature branch of two revisions merged into main lays out in a second lane
      that joins at the base. A merge committed without a message reads as the CLI words it,
      `Merge <source> into <target>`, each side named by the branch its parent was committed on
      (from the revision's `branch` metadata and the branch list), or by its revision where that
      branch isn't listed.
- [x] Look and layout: a quiet look of our own, without boxes, with thin dividers between the parts
      of a page. Designed first as seven screens in Stitch, which the owner approved. This item
      describes the client as it is; where an item above names another place for something, this
      one holds.
      - `theme.rs` holds the look: near-black greys, off-white for the one main button of a page,
        the system's interface font on Windows (Segoe UI; macOS and Linux keep egui's until a font
        is bundled). `icon.rs` draws every icon as single-colour lines, so none is an emoji or a
        font's glyph. Each branch keeps one colour on every page.
      - `instance/frame.rs`: the navigation on the left holds the repository's name with its menu,
        the pages, the state against the remote, and Settings (edit view, sign in or out). The
        header holds the branch switcher, Search, Sync and Push with their counts, and a menu of
        Refresh, Scan and the forced changes. A merge under way shows as a strip under it.
      - Home (`changes.rs`): the changed files as a list or in folders, or all the files of the
        working tree in their folders; the commit message with Commit (Ctrl+Enter) and Commit and
        push; and the latest commits with their graph. A row shows its actions under the pointer.
        A file opens beside the list, which gives way to its names alone.
      - History (`history.rs`): the commits of every branch in one graph, newest first. The client
        reads up to 500 commits of the current branch, and up to 200 of each of 40 others. A commit
        shows its files, Go to this version, New branch from here and Undo this commit. A count
        that reaches the oldest commit read shows as `500+`.
      - Branches (`branches.rs`): how many commits each branch and the default one hold apart, and
        for the one selected, its actions and the commits the default branch lacks. A branch that
        left the default one before the oldest commit read, or holds a merge of a branch that isn't
        listed, is not compared.
      - Conflicts (`conflicts.rs`): the files to settle and those settled, and one conflict at a
        time with both sides over the result. A Sync of a diverged branch makes the library merge
        the local revision into the remote's, so the client swaps its `mine` and `theirs` there for
        Keep yours to keep the local side. Return to conflict merges the file again, and is off in
        such a merge, where the library would mark the sides the other way round. The copies the
        merge leaves beside a file tell what happened to it: `~mine` only where it was merged as
        text, and no `~theirs` where the other branch deleted it, or moved it there, which the
        status reports as added.
      - Locks (`locks.rs`): the locks of every branch, yours apart from the others'.
      - Search (`finder.rs`): files, branches and commits by name, from any page.

      The library adds a commit only to a branch's latest revision, so Commit, Merge and Undo are
      off while the files are at an older version, with a hint to sync first. Starting a merge that
      conflicts, or cancelling one, makes the library forget which files were
      marked as changed before it, though the files stay as they were on disk, so the client scans
      after either. Windows gives no cheap way to tell a file that is not downloaded, so the tree
      doesn't mark them. Checked by hand against a local `loreserver`, at the default and the
      smallest window: each page, a commit, push, undo, an older version and back, a merge settled
      by side, by hand and for all files, protecting and archiving a branch, locking and unlocking.
      Not checked: what needs a signed-in user.
- [ ] Installers per platform, and updates. Waiting on the owner's choices, as each one
      publishes something or needs credentials: where releases are hosted (the fork's GitHub
      Releases, or elsewhere), whether builds are signed (an Authenticode certificate on Windows,
      a Developer ID and notarization on macOS), and an update feed the client checks. With no CI
      in the fork, a release is built by hand on each platform. The likely route is
      `cargo-packager` metadata in `lore-desktop/Cargo.toml`, giving an NSIS installer on Windows,
      a `.app` in a `.dmg` on macOS, and an AppImage and `.deb` on Linux, plus an update check
      against the release host's latest version that links to the download rather than replacing
      the binary in place.
- [x] Extensions: decide what plays the part of Epic's plugins in a native client. Decided: no
      plugin runtime. Epic's plugins are JavaScript loaded into Electron; a native binary would
      need a scripting engine or a dynamic-library interface to match, and either is a large
      surface to keep stable and secure. The extension point instead is custom actions: commands
      the user configures, run on the selected files or revision with their paths passed as
      arguments, shown in the context menus. Built when a user asks for one.

## Each change

Follow the repo's code standards: tests in `tests/unit/`, `cargo clippy --all-targets -- -D warnings --no-deps`.

Run: `cargo run --release -p lore-desktop -- <instance path>`
