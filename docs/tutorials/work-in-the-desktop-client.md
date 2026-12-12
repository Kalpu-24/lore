# Work in the desktop client

Work through Lore's daily loop in the desktop client: commit and push a change, read the history
and a diff, branch and merge with a conflict, and lock a file. By the end you'll have done in the
client everything the [quickstart](quickstart.md) does on the command line, and seen the client
refresh on its own when someone else pushes.

## Prerequisites

- The desktop client built, as [Build and run the desktop client](../how-to/build-and-run-the-desktop-client.md)
  describes.
- A local Lore Server running and a repository created in `~/my-project`, as steps 1 and 2 of the
  [quickstart](quickstart.md) describe.

## Steps

1. **Open the repository.**

   ```bash
   target/release/lore-desktop ~/my-project
   ```

   The tab is named after the directory. The header shows the branch, `main`, in the branch
   switcher, and beside it where the repository stands against the remote, over its revision. The
   views are down the left edge: **Files**, **Revisions**, **Branches** and **Locks**. **Files**
   lists the working tree, with the commit message under it. Beside it is the selected file, or
   the branch's latest commits while none is selected.

2. **Commit a file.** Create a file in the working tree:

   ```bash
   echo "Hello, Lore" > ~/my-project/hello.txt
   ```

   Switch back to the client, which scans for changes when its window gains focus (if it kept
   focus, press the **Scan for changes** button over the tree). `hello.txt` appears in the tree,
   marked `A` for added. Tick its checkbox, which stages it. Type a commit message, such as
   `Add hello`, and press **Commit to main**. The commit appears at the top of **Latest commits**,
   and the state in the header reads **Ahead**.

   > [!TIP]
   > The checkbox above the tree ticks or clears every changed file at once. The buttons under it
   > show every file, the changed ones alone, or the changed ones in one list.

3. **Push.** Press **Push**. A progress bar shows the upload, and the state reads **Synced**.

4. **Read the history and a diff.** Change the file and commit again:

   ```bash
   echo "Hello again" >> ~/my-project/hello.txt
   ```

   Click `hello.txt` in the tree. Beside it the client shows the working tree against the current
   revision: the added line is green on the right. Tick the file and commit it with the message
   `Say hello again`.

   Press **Revisions**. Both revisions are listed, newest first. Click the newest, then click
   `hello.txt` under **Files changed** to see what that revision changed against its parent.

5. **Branch and merge with a conflict.** Press **Branches**, type `feature` in the name field and
   press **Create**. The client switches to the new branch, and marks it with a tick. Change the file
   and commit it on `feature`:

   ```bash
   echo "Hello from feature" > ~/my-project/hello.txt
   ```

   In **Files**, tick `hello.txt` and commit it. Back in **Branches**, select `main` and press
   **Switch**. Change the same file on `main` and commit it the same way:

   ```bash
   echo "Hello from main" > ~/my-project/hello.txt
   ```

   In **Branches**, select `feature` and press **Merge into current**. Both branches changed the
   same line, so the merge stops with a conflict: a banner reads **Merge in progress**, and
   **Conflicts** joins the views on the left. Press it, and click `hello.txt` to open it in the
   conflict editor. Under **Conflict 1** are your line as **Current** and `feature`'s as
   **Incoming**; press the **Take incoming** beside **Conflict 1**, and the **Result** below holds
   `feature`'s line. Press **Save and mark resolved**. The client returns to **Files**, where the
   file is ticked; type a message and commit to finish the merge.

   > [!TIP]
   > To settle every conflict at once, choose **Keep current for all** or **Take incoming for all**
   > from the menu over the list. A file resolved by mistake can go back: right-click it in
   > **Files** and choose **Return to conflict**.

   > [!TIP]
   > To back out of a merge instead, press **Abort merge…** in the banner. The client asks
   > first, since aborting discards what the merge did.

6. **Lock a file.** Press **Locks**, type `hello.txt` in the path field and press **Lock**. The
   lock appears in the list, with who holds it and since when. Select it and press
   **Unlock 1 selected** to release it.

7. **Watch the client refresh itself.** Clone the repository into a second working tree from a
   terminal, then commit and push from it:

   ```bash
   cd ~
   lore clone lore://127.0.0.1:41337/my-project my-project-2
   cd ~/my-project-2
   echo "From the second tree" > second.txt
   lore stage second.txt
   lore commit "Add second"
   lore push
   ```

   Without your doing anything, the state in the header changes to **Behind**. Press **Sync** to
   bring `second.txt` into `~/my-project`.

## Verify

The state in the header ends with `live`, and **Revisions** lists the revision from the second
working tree. `~/my-project` holds both files:

```text
hello.txt
second.txt
```

## Troubleshooting

### The client doesn't refresh on its own

The state in the header doesn't end with `live`. The client couldn't subscribe to the server's
notifications, for example because it's offline; hover over the state for the reason. Each time
you return to the window it reads everything again, and **Refresh** in the menu beside **Push**
reads it at once.

### A new file isn't marked, or can't be ticked

A file changed outside Lore is marked once the client scans, which it does when its window gains
focus. If the client kept focus while the file changed, press **Scan for changes** over the tree.

## Next steps

- [Build and run the desktop client](../how-to/build-and-run-the-desktop-client.md) — open several
  instances, and find where the client keeps them.
- [Quickstart](quickstart.md) — the same loop on the command line.
