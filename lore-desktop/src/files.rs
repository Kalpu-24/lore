// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The models of the files shown: the changed files the last status call reported, alone or in
//! the working tree's folders as they are on disk, and a preview of one file.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Weak;

use lore::interface::LoreFileAction;

use crate::library::METADATA_FOLDERS;
use crate::status::FileRow;
use crate::status::Section;

/// The most of a text file a preview reads.
pub const PREVIEW_CAP: usize = 1 << 20;

/// The largest image a preview decodes.
pub const IMAGE_CAP: u64 = 64 << 20;

/// The extensions of the images a preview decodes.
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "bmp", "webp"];

/// A file's change, as the status reported it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub action: LoreFileAction,
    /// The file is in a merge conflict not yet resolved.
    pub conflict: bool,
    /// The change is staged, with no change since.
    pub staged: bool,
}

/// How much of what changed at or under a path is staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staged {
    No,
    Partly,
    All,
}

/// A file or folder in a folder. Folders order before files, then by name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    is_file: bool,
    name: String,
}

/// The name and the folder of the file at `path`; the folder is empty at the root.
pub fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/')
        .map_or((path, ""), |(folder, name)| (name, folder))
}

/// One row of the files as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
    /// The path from the working tree's root, with `/` between names.
    pub path: String,
    pub depth: usize,
    pub folder: bool,
    pub expanded: bool,
    pub mark: Option<Mark>,
}

/// The changed files of the working tree, in one list or in their folders, or all its files in
/// their folders.
#[derive(Debug, Default)]
pub struct FileTree {
    root: PathBuf,
    /// The entries the changed files put in each folder: their own, and the folders that hold
    /// them; `""` is the root. These include files deleted from disk.
    changed: HashMap<String, BTreeSet<Entry>>,
    marks: HashMap<String, Mark>,
    /// For each folder holding changes, how many of them are staged and how many there are.
    staged_under: HashMap<String, (usize, usize)>,
    /// The folders closed; a folder not among them is open.
    closed: BTreeSet<String>,
    folders: bool,
    /// Every file of the working tree is shown, as it is on disk, rather than only the changed
    /// ones.
    all: bool,
    /// The folders open while every file is shown; the others are closed.
    opened: BTreeSet<String>,
    /// What each open folder held on disk when it was last read; `""` is the root.
    on_disk: HashMap<String, BTreeSet<Entry>>,
    /// What the names shown are searched for; empty shows them all.
    search: String,
    /// The rows shown, in order.
    pub rows: Vec<TreeRow>,
}

impl FileTree {
    /// Shows the working tree at `root`, forgetting what was shown of another one.
    pub fn open(&mut self, root: &str) {
        if self.root != Path::new(root) {
            *self = Self {
                root: root.into(),
                folders: self.folders,
                all: self.all,
                ..Self::default()
            };
            self.reread();
        }
    }

    /// Shows the changed `files`, in place of those shown before.
    pub fn set_changes<'a>(&mut self, files: impl IntoIterator<Item = &'a FileRow>) {
        self.marks.clear();
        self.changed.clear();
        self.staged_under.clear();
        for file in files {
            let mark = Mark {
                action: file.action,
                conflict: file.section == Section::Unmerged,
                staged: file.section != Section::Unstaged,
            };
            // A file listed in two sections keeps the mark of its unresolved conflict, and is
            // staged only if its changes since are too.
            self.marks
                .entry(file.path.clone())
                .and_modify(|known| {
                    known.conflict |= mark.conflict;
                    known.staged &= mark.staged;
                })
                .or_insert(mark);
            add_change(&mut self.changed, &file.path, file.folder);
        }
        for (path, mark) in &self.marks {
            let mut rest = path.as_str();
            while let Some((folder, _)) = rest.rsplit_once('/') {
                let staged = usize::from(mark.staged);
                if let Some(count) = self.staged_under.get_mut(folder) {
                    count.0 += staged;
                    count.1 += 1;
                } else {
                    self.staged_under.insert(folder.to_owned(), (staged, 1));
                }
                rest = folder;
            }
        }
        self.rebuild();
    }

    /// How much of what changed at or under `path` is staged, or `None` if nothing did.
    pub fn staged(&self, path: &str) -> Option<Staged> {
        let (mut staged, mut changed) = self.staged_under.get(path).copied().unwrap_or_default();
        if let Some(mark) = self.marks.get(path) {
            staged += usize::from(mark.staged);
            changed += 1;
        }
        match (staged, changed) {
            (_, 0) => None,
            (0, _) => Some(Staged::No),
            (staged, changed) if staged == changed => Some(Staged::All),
            _ => Some(Staged::Partly),
        }
    }

    /// The changed paths at or under `path` that are staged, or that are not, leaving out
    /// unresolved conflicts.
    // ponytail: scans every change; index by folder if clicks on huge statuses lag.
    pub fn changed_under(&self, path: &str, staged: bool) -> Vec<String> {
        self.marks
            .iter()
            .filter(|(changed, mark)| {
                mark.staged == staged
                    && !mark.conflict
                    && changed
                        .strip_prefix(path)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .map(|(changed, _)| changed.clone())
            .collect()
    }

    /// Closes the folder at `path`, or opens it if it was closed.
    pub fn toggle(&mut self, path: &str) {
        let set = if self.all {
            &mut self.opened
        } else {
            &mut self.closed
        };
        if !set.remove(path) {
            set.insert(path.to_owned());
            if self.all {
                self.read_disk(path);
            }
        }
        self.rebuild();
    }

    /// Whether every file of the working tree is shown, rather than only the changed ones.
    pub fn all(&self) -> bool {
        self.all
    }

    /// Shows every file of the working tree when `all`, read from disk again, or the changed ones
    /// alone.
    pub fn set_all(&mut self, all: bool) {
        if self.all != all {
            self.all = all;
            if all {
                self.reread();
            } else {
                self.rebuild();
            }
        }
    }

    /// Shows every file, with the folders that hold the one at `path` open, read from disk again.
    pub fn reveal_file(&mut self, path: &str) {
        self.all = true;
        let mut rest = path;
        while let Some((folder, _)) = rest.rsplit_once('/') {
            self.opened.insert(folder.to_owned());
            rest = folder;
        }
        self.reread();
    }

    /// Reads the open folders from disk again, while every file is shown. Nothing else reads
    /// them, so a status read lays out what was read before.
    pub fn reread(&mut self) {
        if !self.all {
            return;
        }
        self.on_disk.clear();
        self.read_disk("");
        for folder in self.opened.clone() {
            self.read_disk(&folder);
        }
        self.rebuild();
    }

    /// Reads what `folder` holds on disk, in place of what was read of it before.
    fn read_disk(&mut self, folder: &str) {
        let entries = read_folder(&self.root, folder).collect();
        self.on_disk.insert(folder.to_owned(), entries);
    }

    /// Whether the files are shown in their folders, rather than in one list.
    pub fn folders(&self) -> bool {
        self.folders
    }

    pub fn set_folders(&mut self, folders: bool) {
        self.folders = folders;
        self.rebuild();
    }

    /// Shows only the files whose names match `search`, in one list.
    pub fn set_search(&mut self, search: &str) {
        let search = search.trim();
        if self.search != search {
            self.search = search.to_owned();
            self.rebuild();
        }
    }

    /// The working tree's root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn mark(&self, path: &str) -> Option<Mark> {
        self.marks.get(path).copied()
    }

    /// The file at `path` from the root, on disk.
    pub fn disk_path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// Lays out the rows shown.
    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        if self.all {
            self.push_disk_rows("", 0, &mut rows);
        } else if self.flat() {
            rows.extend(
                self.marks
                    .iter()
                    .filter(|(path, _)| name_matches(path, &self.search))
                    .map(|(path, mark)| TreeRow {
                        path: path.clone(),
                        depth: 0,
                        folder: self.is_folder(path),
                        expanded: false,
                        mark: Some(*mark),
                    }),
            );
            rows.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        } else {
            self.push_rows("", 0, &mut rows);
        }
        self.rows = rows;
    }

    /// Whether the changed path is a folder, added or deleted with what it holds.
    fn is_folder(&self, path: &str) -> bool {
        let (name, folder) = split_path(path);
        let entry = Entry {
            is_file: false,
            name: name.to_owned(),
        };
        self.changed
            .get(folder)
            .is_some_and(|entries| entries.contains(&entry))
    }

    /// Whether the rows are one list, rather than a tree.
    pub fn flat(&self) -> bool {
        !self.all && (!self.folders || !self.search.is_empty())
    }

    /// Appends the rows of what `folder` held on disk when last read and the changes in it that
    /// are not there, and of the open folders among them, depth first.
    fn push_disk_rows(&self, folder: &str, depth: usize, rows: &mut Vec<TreeRow>) {
        let read = self.on_disk.get(folder).into_iter().flatten();
        let changed = self.changed.get(folder).into_iter().flatten();
        let entries: BTreeSet<&Entry> = read.chain(changed).collect();
        for entry in entries {
            let path = join(folder, &entry.name);
            let expanded = !entry.is_file && self.opened.contains(&path);
            rows.push(TreeRow {
                depth,
                folder: !entry.is_file,
                expanded,
                mark: self.marks.get(&path).copied(),
                path,
            });
            if expanded {
                let path = rows[rows.len() - 1].path.clone();
                self.push_disk_rows(&path, depth + 1, rows);
            }
        }
    }

    /// Appends the rows of `folder`'s entries, and of the open folders among them, depth first.
    fn push_rows(&self, folder: &str, depth: usize, rows: &mut Vec<TreeRow>) {
        for entry in self.changed.get(folder).into_iter().flatten() {
            let path = join(folder, &entry.name);
            let expanded = !entry.is_file && !self.closed.contains(&path);
            rows.push(TreeRow {
                depth,
                folder: !entry.is_file,
                expanded,
                mark: self.marks.get(&path).copied(),
                path,
            });
            if expanded {
                let path = rows[rows.len() - 1].path.clone();
                self.push_rows(&path, depth + 1, rows);
            }
        }
    }
}

/// The path of `name` in `folder`, from the root.
fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

/// Shows the file or folder at `path` in the system's file manager.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let spawned = {
        use std::os::windows::process::CommandExt;
        // Explorer reads the rest of its command line as the path, so it takes no escaping, and
        // only with backslashes. A name on Windows can't hold the quotes around it.
        let path = path.display().to_string().replace('/', "\\");
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let spawned = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    spawned.map(drop)
}

/// Adds the changed file or folder at `path` to the entries of its folder, and each folder above
/// it to the entries of its own, up to the first one already there.
fn add_change(changed: &mut HashMap<String, BTreeSet<Entry>>, path: &str, folder: bool) {
    let mut rest = path;
    let mut is_file = !folder;
    loop {
        let (folder, name) = rest.rsplit_once('/').unwrap_or(("", rest));
        let entry = Entry {
            is_file,
            name: name.to_owned(),
        };
        let added = if let Some(entries) = changed.get_mut(folder) {
            entries.insert(entry)
        } else {
            changed.insert(folder.to_owned(), BTreeSet::from([entry]));
            true
        };
        if !added || folder.is_empty() {
            return;
        }
        rest = folder;
        is_file = false;
    }
}

/// The entries of `folder`, from the working tree's `root`, leaving out Lore's own data. A folder
/// that can't be read has none, and names that aren't UTF-8 are left out.
// ponytail: reads the open folders on the UI thread when opened, at a focus and after a write;
// move to a thread if folders of hundreds of thousands of files or slow network drives stall it.
fn read_folder(root: &Path, folder: &str) -> impl Iterator<Item = Entry> {
    let dir = std::fs::read_dir(root.join(folder)).into_iter().flatten();
    let at_root = folder.is_empty();
    dir.flatten().filter_map(move |item| {
        let name = item.file_name().into_string().ok()?;
        if at_root && METADATA_FOLDERS.contains(&name.as_str()) {
            return None;
        }
        let is_file = !item.file_type().ok()?.is_dir();
        Some(Entry { is_file, name })
    })
}

/// The most files a search of the working tree lists.
pub const FOUND_LIMIT: usize = 1000;

/// Whether the name of the file at `path` matches `search`, whatever the case: it holds the text
/// between the `*`s in order. A search with a `/` matches the whole path.
pub fn name_matches(path: &str, search: &str) -> bool {
    let path = path.to_lowercase();
    let mut rest = if search.contains('/') {
        path.as_str()
    } else {
        path.rsplit('/').next().unwrap_or(&path)
    };
    search.to_lowercase().split('*').all(|part| {
        rest.find(part).is_some_and(|at| {
            rest = &rest[at + part.len()..];
            true
        })
    })
}

/// The files below the working tree's `root` whose names match `search`, up to [`FOUND_LIMIT`].
/// Walks every folder, so it belongs on a thread of its own; it stops once `wanted` has no owner.
pub fn find_files(root: &Path, search: &str, wanted: &Weak<()>) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        if wanted.strong_count() == 0 {
            break;
        }
        for entry in read_folder(root, &folder) {
            let path = join(&folder, &entry.name);
            if !entry.is_file {
                folders.push(path);
            } else if name_matches(&path, search) {
                found.push(path);
                if found.len() == FOUND_LIMIT {
                    return found;
                }
            }
        }
    }
    found
}

/// What the preview of a file shows.
#[derive(Debug, Clone)]
pub enum Preview {
    /// A text file, up to [`PREVIEW_CAP`].
    Text(TextPreview),
    /// An image, decoded by egui from the bytes under the URI.
    Image { uri: String, bytes: Arc<[u8]> },
    /// Any other file: its type, from its extension, and its size.
    Binary { kind: String, size: u64 },
    /// Nothing is at the path: the file was deleted or moved away.
    Missing,
}

/// The start of a text file, split into lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPreview {
    pub text: String,
    /// The byte offset each line starts at.
    starts: Vec<usize>,
    /// The file is longer than the text read.
    pub cut: bool,
    pub markdown: bool,
}

impl TextPreview {
    pub fn new(text: String, cut: bool, markdown: bool) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(index, _)| index + 1))
            .filter(|&start| start < text.len())
            .collect();
        Self {
            text,
            starts,
            cut,
            markdown,
        }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The line at `index`, without its line ending.
    pub fn line(&self, index: usize) -> &str {
        let end = self
            .starts
            .get(index + 1)
            .map_or(self.text.len(), |&end| end);
        self.text[self.starts[index]..end].trim_end_matches(['\n', '\r'])
    }
}

/// Reads the preview of the file at `path`: text up to [`PREVIEW_CAP`], an image up to
/// [`IMAGE_CAP`], and the type and size of anything else.
// ponytail: reads on the UI thread when a file is selected, bounded by the caps; move to a
// thread if slow drives stall the window.
pub fn read_preview(path: &Path) -> Preview {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Preview::Missing;
    };
    // A merge's copy, such as `logo.png~theirs`, takes the type of the file it copies.
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(|extension| extension.split('~').next())
        .map_or_else(String::new, str::to_ascii_lowercase);
    let binary = || Preview::Binary {
        kind: match extension.as_str() {
            "" => "Binary file".to_owned(),
            extension => format!("{} file", extension.to_ascii_uppercase()),
        },
        size: metadata.len(),
    };
    let image = IMAGE_EXTENSIONS.contains(&extension.as_str());
    if image && metadata.len() > IMAGE_CAP {
        return binary();
    }
    let cap = if image { IMAGE_CAP } else { PREVIEW_CAP as u64 };
    let mut bytes = Vec::with_capacity(metadata.len().min(cap) as usize);
    if std::fs::File::open(path)
        .and_then(|file| file.take(cap).read_to_end(&mut bytes))
        .is_err()
    {
        return binary();
    }
    if image {
        return Preview::Image {
            uri: format!("bytes://{}", path.display()),
            bytes: bytes.into(),
        };
    }
    if bytes.contains(&0) {
        return binary();
    }
    let cut = metadata.len() > PREVIEW_CAP as u64;
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        // The cap can fall inside a character; only bytes that aren't UTF-8 make it binary.
        Err(err) if cut && err.utf8_error().error_len().is_none() => {
            let valid = err.utf8_error().valid_up_to();
            let mut bytes = err.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).unwrap_or_default()
        }
        Err(_) => return binary(),
    };
    let markdown = matches!(extension.as_str(), "md" | "markdown");
    Preview::Text(TextPreview::new(text, cut, markdown))
}

/// Which ignore file a rule goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreFile {
    /// `.loreignore` at the root, committed to share it.
    Shared,
    /// `.lore/ignore`, for this instance alone.
    Instance,
}

/// Adds to `file` below `root` the rule that ignores the file or folder `path`, from the root,
/// with the filter syntax's special characters escaped so the rule matches the name as it is.
pub fn add_ignore_rule(
    root: &Path,
    file: IgnoreFile,
    path: &str,
    folder: bool,
) -> std::io::Result<()> {
    use std::io::Write;
    let target = match file {
        IgnoreFile::Shared => root.join(".loreignore"),
        IgnoreFile::Instance => root.join(".lore").join("ignore"),
    };
    let ends_open = match std::fs::read(&target) {
        Ok(bytes) => bytes.last().is_some_and(|last| *last != b'\n'),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => return Err(err),
    };
    let mut rule = String::from(if ends_open { "\n/" } else { "/" });
    for c in path.chars() {
        if "\\*?[]{}!#".contains(c) {
            rule.push('\\');
        }
        rule.push(c);
    }
    if folder {
        rule.push('/');
    }
    rule.push('\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(target)?
        .write_all(rule.as_bytes())
}
