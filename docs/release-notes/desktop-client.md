---
type: feature
---

- `lore-desktop`: Added a graphical desktop client for Windows, macOS and Linux, built from this
  repository on the `lore` library. It has a dark theme, a header with the branch switcher, Sync,
  Push and a settings menu, and tabs for the file browser, revisions, branches and locks, with the
  file browser and the commit flow in a resizable sidebar beside the selected file. It opens
  repository instances in tabs it remembers, from a home page that searches and sorts them, shows
  each one's branch and whether it has changes or is in sync, creates local repositories and
  clones from named remotes. It browses the
  working tree with each change marked, adds new files to an ignore file, and previews text,
  Markdown and images, or a changed file's diff. It scans for changes when its window gains
  focus. It covers the daily loop: status with scan, stage, unstage, revert and commit;
  sync and push with progress, force sync and force push behind a confirmation, and an editable
  view; history with a branch graph that lists merged branches' revisions in lanes of their
  own, a merge committed without a message named after its branches as the CLI names it, and
  each revision's files and side-by-side diffs; branches with create, switch
  and merge, resolving conflicts in a three-way editor, by keeping mine or theirs, or aborting,
  and returning resolved files to conflict; and file locks. A repository with only local data
  has what needs a remote turned off, and a signed-out banner offers Sign in. It refreshes when
  someone pushes, branches or locks, or when its window gains focus where the remote sends no
  notifications.
