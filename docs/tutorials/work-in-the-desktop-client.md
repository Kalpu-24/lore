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
   switcher, and beside the repository's name its revision and where it stands against the remote.
   Below them are the tabs of its views: **File browser**, **Revisions**, **Branches** and
   **Locks**. The file browser lists the working tree on the left and shows the selected file on
   the right.

2. **Commit a file.** Create a file in the working tree:

   ```bash
   echo "Hello, Lore" > ~/my-project/hello.txt
   ```

   Switch back to the client, which scans for changes when its window gains focus (if it kept
   focus, choose **Scan for changes** from the settings menu beside **Push**). `hello.txt` appears in the
   tree, marked as added. Press **Commit changes (1)** under the tree. The sidebar now lists the
   changes, with `hello.txt` under **Not staged**. Press **Stage all**, and it moves to **Staged**;
   ticking or clearing a file's checkbox stages or unstages that file alone. Type a **Summary**,
   such as `Add hello`, and press **Commit to main**. The state beside the repository's name now
   reads **Ahead of remote**.

3. **Push.** Press **Push**. A progress bar shows the upload, and the state reads
   **In sync with remote**.

4. **Read the history and a diff.** Change the file and commit again:

   ```bash
   echo "Hello again" >> ~/my-project/hello.txt
   ```

   Press **Commit changes (1)** and click the `hello.txt` row. Beside the sidebar the client shows
   the working tree against the current revision: the added line is green on the right. Press
   **Stage 1 selected**, then commit with the summary `Say hello again`, and press
   the back arrow beside **Changes**.

   Press **Revisions**. Both revisions are listed, newest first. Click the newest, then click
   `hello.txt` under **Files changed** to see what that revision changed against its parent.

5. **Branch and merge with a conflict.** Press **Branches**, type `feature` in the name field and
   press **Create**. The client switches to the new branch, and marks it with a tick. Change the file
   and commit it on `feature`:

   ```bash
   echo "Hello from feature" > ~/my-project/hello.txt
   ```

   In **File browser**, press **Commit changes (1)**, **Stage all**, and commit. Back in
   **Branches**, select `main`
   and press **Switch**. Change the same file on `main` and commit it the same way:

   ```bash
   echo "Hello from main" > ~/my-project/hello.txt
   ```

   In **Branches**, select `feature` and press **Merge into current**. Both branches changed the
   same line, so the merge stops with a conflict: a banner reads **Merge in progress**, and the
   changes list `hello.txt` under **Unmerged**. Click `hello.txt` to open it in the conflict
   editor. The conflict shows your line as **Current** and `feature`'s as **Incoming**; press
   **Take incoming**, and the **Result** below holds `feature`'s line. Press
   **Save and mark resolved**. The file moves to **Staged**; commit it to finish the merge.

   > [!TIP]
   > To settle every conflict at once, press **Keep theirs (all)** or **Keep mine (all)** instead.
   > A file resolved by mistake can go back: select it under **Staged** and press **Unresolve 1**.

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

   Without your doing anything, the state beside the repository's name changes to
   **Behind remote**. Press **Sync** to bring `second.txt` into `~/my-project`.

## Verify

The state beside the repository's name ends with `live`, and **Revisions** lists the revision from
the second working tree. `~/my-project` holds both files:

```text
hello.txt
second.txt
```

## Troubleshooting

### The client doesn't refresh on its own

The state beside the repository's name doesn't end with `live`. The client couldn't subscribe to
the server's notifications, for example because it's offline; hover over the time it was updated
for the reason. Each time you return to the window it reads everything again, and **Refresh** in
the settings menu reads it at once.

### Stage all doesn't stage a new file

**Stage all** stages the changes Lore already knows about. A file changed outside Lore is listed
once the client scans, which it does when its window gains focus. If the client kept focus while
the file changed, choose **Scan for changes** from the settings menu first, then stage it.

## Next steps

- [Build and run the desktop client](../how-to/build-and-run-the-desktop-client.md) — open several
  instances, and find where the client keeps them.
- [Quickstart](quickstart.md) — the same loop on the command line.
