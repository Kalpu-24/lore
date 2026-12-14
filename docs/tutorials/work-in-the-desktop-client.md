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

   The repository's name is at the top left, over the pages: **Home**, **History**, **Branches**
   and **Locks**. Under them the client says how the working tree stands against the server:
   **Synced**. The header shows the branch, `main`, with **Search**, **Sync** and **Push** beside
   it. **Home** lists the files that changed, with the message for the next commit under them and
   the branch's latest commits beside them.

2. **Commit a file.** Create a file in the working tree:

   ```bash
   echo "Hello, Lore" > ~/my-project/hello.txt
   ```

   Switch back to the client, which scans for changes when its window gains focus (if it kept
   focus, choose **Scan for changes** from the menu beside **Push**). `hello.txt` appears on
   **Home**, marked **Added**. Tick it. Say what you changed, such as `Add hello`, and press
   **Commit**, or Ctrl+Enter in the message field (Cmd+Enter on macOS). The commit appears at the
   top of **Latest commits**, and the client pushes it on its own: it is marked **Not pushed**
   only until the server has it.

   > [!TIP]
   > The checkbox over the list ticks or clears every changed file at once. **Folders** shows the
   > files in their folders, and **Filter** finds one by its name. **All files** beside the count
   > of changes lists every file of the working tree in its folders.

3. **Push by hand.** Open **Settings** at the bottom left and clear **Sync automatically**; the
   status reads **Sync paused**. Commit another change as in step 2: it stays **Not pushed**, and
   the header's button reads **Push 1**. Press it, and the count goes once the server has the
   commit. Tick **Sync automatically** again for the steps that follow.

4. **Read the history and a diff.** Change the file again:

   ```bash
   echo "Hello again" >> ~/my-project/hello.txt
   ```

   Click `hello.txt` on **Home**. It opens beside the list with the added line in green. Tick the
   file and commit it with the message `Say hello again`.

   Press **History**. Both commits are listed, newest first, beside the line of the branch they are
   on. Click the newest to see who made it and the files it changed, then click `hello.txt` there to
   see what the commit changed in it.

5. **Branch and merge with a conflict.** Press **Branches**, then **New branch**. Name it `feature`
   and press **Create**. The client switches to the new branch, and publishes it to the server
   on its own, as it does each commit. Change the file:

   ```bash
   echo "Hello from feature" > ~/my-project/hello.txt
   ```

   On **Home**, tick `hello.txt` and commit it. Back in **Branches**, click `main` and press
   **Switch to this branch**. Change the same file on `main` and commit it the same way:

   ```bash
   echo "Hello from main" > ~/my-project/hello.txt
   ```

   In **Branches**, click `feature` and press **Merge into main**. The client checks the merge
   first, and says that it leaves one file in conflict; press **Merge**. The **Conflicts** page
   opens on `hello.txt`, with your lines and those of `feature` side by side. Press **Keep theirs**,
   and the result holds the line from `feature`. Press **Settle file**, then **Finish merge**.
   **Latest commits** shows `feature` joining `main`.

   > [!TIP]
   > Press **Edit by hand** to write the result yourself, or use **Use one side for all** to settle
   > every file at once. To settle a file again from the start, choose **Return to conflict** from
   > its menu, on a right-click. The client asks first, since it discards how the file was settled.

   > [!TIP]
   > To back out of a merge, press **Cancel merge** beside **Finish merge**. The client asks first,
   > since it discards what the merge did.

6. **Lock a file.** Press **Locks**, then **Lock a file**, type `hello` and choose `hello.txt`. The
   lock appears in the list, with its branch, its age and who holds it. Tick it and press **Unlock 1
   selected** to release it.

7. **Watch the client sync itself.** Clone the repository into a second working tree from a
   terminal, and commit and push from it:

   ```bash
   cd ~
   lore clone lore://127.0.0.1:41337/my-project my-project-2
   cd ~/my-project-2
   echo "From the second tree" > second.txt
   lore stage second.txt
   lore commit "Add second"
   lore push
   ```

   Without your doing anything, `second.txt` arrives in `~/my-project` and **Add second** tops
   **Latest commits**. The client takes the server's commits on its own while no file is ticked
   for the next commit.

## Verify

**History** lists the commit from the second working tree, and `~/my-project` holds both files:

```text
hello.txt
second.txt
```

## Troubleshooting

### The client doesn't refresh on its own

Hover over the status at the bottom left, such as **Synced**. When the client couldn't subscribe
to the server's notifications, it says why there. Each time you return to the window it reads everything again, and
**Refresh** in the menu beside **Push**, or F5, reads it at once.

### The status reads Sync waiting

Something local stands in the way of the automatic sync. Hover over **Sync waiting** for the
reason, and the way past it:

- Files are ticked for the next commit. Untick them, and it syncs on its own.
- Your commits and the server's both moved, which a commit while files were ticked also leads to.
  Press **Sync** to merge them.
- A file you changed is one the server's commits change too. Commit it, then press **Sync**.
- The working tree is at an older version you went to. Press **Sync** to return to the latest.
- A push or sync failed, as when the server was away. It tries again when you return to the
  window.

### A changed file isn't listed

A file changed outside Lore is listed once the client scans, which it does when its window gains
focus. If the client kept focus while the file changed, choose **Scan for changes** from the menu
beside **Push**.

## Next steps

- [Build and run the desktop client](../how-to/build-and-run-the-desktop-client.md) — open several
  instances, and find where the client keeps them.
- [Quickstart](quickstart.md) — the same loop on the command line.
