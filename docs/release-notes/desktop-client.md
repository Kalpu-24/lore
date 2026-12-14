---
type: feature
---

- `lore-desktop`: Added a graphical desktop client for Windows, macOS and Linux, built from this
  repository on the `lore` library. It keeps several repository instances open and remembers them,
  switching between them from the repository's menu; opening one already open shows it rather
  than a second copy. A page searches and sorts the repositories, shows each one's branch and
  whether it has changes or is in sync, creates local repositories and clones from named remotes.
  In a repository:
  - The home page lists the changed files, in one list or in their folders, or all the files of
    the working tree in their folders, with a checkbox on each changed one. Beside them are the
    commit message and the branch's latest commits with their graph. A file opens beside the list
    with its changes, or a preview of text, Markdown or an image. Files can be reverted, locked,
    or added to an ignore file.
  - The history draws the commits of every branch as a graph, filtered by branch, person or text. A
    commit shows its files and their diffs, and can be undone, returned to or branched from.
  - The branches page shows how far each branch is from the default one, and creates, switches,
    merges, pushes, protects and archives branches. A merge is checked for conflicts before it is
    confirmed.
  - The conflicts page settles a merge one conflict at a time, with both sides and the result in
    view, by hand, or for every file at once.
  - The locks page lists who holds which file on which branch, and takes and releases locks.
  - A search finds files, branches and commits from any page. Sync and Push say how many commits
    wait. Force sync discards local modifications but keeps commits not pushed yet, and it and
    force push ask first. An editable view leaves paths out of the working tree.

  Lists draw a line between their rows and under their headers. A file's row shows its most used
  actions when the pointer is over it. Ctrl+Enter commits from the message field, Ctrl+P opens the
  search and F5 refreshes; on macOS Cmd takes the place of Ctrl.

  The client syncs each repository on its own unless it is paused in Settings: it pushes each
  commit, publishes a new branch, and takes the remote's commits while no file is ticked for the
  next commit. A merge, a sync over a modified file, and a working tree at an older version wait
  for the user, with the reason beside Sync waiting; a push or sync that failed is tried again
  when the window gains focus.

  The client scans for changes when its window gains focus, and refreshes when someone pushes,
  branches or locks, or on focus where the remote sends no notifications. A repository with only
  local data has what needs a remote turned off, and a signed-out banner offers Sign in.
