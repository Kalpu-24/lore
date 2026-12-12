//! The conflict editor's model: the conflicts a merge left marked up in a file, each settled by
//! taking a side or by editing the file's text, which is the result the merge commits.

use std::io::BufRead;
use std::ops::Range;
use std::path::Path;
use std::time::SystemTime;

use crate::files::Preview;
use crate::files::read_preview;

/// The largest text file opened to edit; a larger one is picked by side.
const TEXT_CAP: u64 = 4 << 20;

/// The suffixes of the copies a merge leaves beside a conflicted file with each side's content.
const CURRENT_SUFFIX: &str = "~mine";
const INCOMING_SUFFIX: &str = "~theirs";

/// How the lines start that keep the library from settling a file.
const MARKERS: [&str; 3] = ["<<<<<<< ", "||||||| ", ">>>>>>> "];

/// One conflict a merge left marked up in a file's text.
#[lore_macro::test_pub]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conflict {
    /// The bytes of the text the conflict spans, its markers included.
    pub span: Range<usize>,
    /// The current branch's lines.
    pub current: String,
    /// The lines both sides started from; empty where the markers carry no base.
    pub base: String,
    /// The incoming branch's lines.
    pub incoming: String,
}

/// What settles a conflict.
#[lore_macro::test_pub]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Current,
    Base,
    Incoming,
    /// The current lines, then the incoming ones.
    Both,
}

impl Conflict {
    /// The lines that replace the conflict when `side` settles it.
    pub fn text(&self, side: Side) -> String {
        match side {
            Side::Current => self.current.clone(),
            Side::Base => self.base.clone(),
            Side::Incoming => self.incoming.clone(),
            Side::Both => format!("{}{}", self.current, self.incoming),
        }
    }
}

/// The conflicts marked up in `text`, in order. An opening marker with no closing one is left as
/// text, as is a marker inside a conflict that is out of place.
#[lore_macro::test_pub]
pub fn conflicts(text: &str) -> Vec<Conflict> {
    #[derive(PartialEq)]
    enum Part {
        Outside,
        Current,
        Base,
        Incoming,
    }
    let mut found = Vec::new();
    let mut part = Part::Outside;
    let mut open = Conflict::default();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let start = offset;
        offset += line.len();
        if bare.starts_with("<<<<<<<") {
            part = Part::Current;
            open = Conflict {
                span: start..start,
                ..Conflict::default()
            };
            continue;
        }
        match part {
            Part::Outside => {}
            Part::Current if bare.starts_with("|||||||") => part = Part::Base,
            Part::Current | Part::Base if bare == "=======" => part = Part::Incoming,
            Part::Incoming if bare.starts_with(">>>>>>>") => {
                open.span.end = offset;
                found.push(std::mem::take(&mut open));
                part = Part::Outside;
            }
            Part::Current => open.current.push_str(line),
            Part::Base => open.base.push_str(line),
            Part::Incoming => open.incoming.push_str(line),
        }
    }
    found
}

/// What the editor shows of a conflicted file.
#[lore_macro::test_pub]
pub enum Content {
    /// A text file: the result to commit, as on disk until saved, and the conflicts still marked
    /// up in it.
    Text {
        result: String,
        conflicts: Vec<Conflict>,
        /// The result differs from the file on disk.
        unsaved: bool,
    },
    /// A file that is not text, is too large to edit, or that one side deleted or moved: the two
    /// sides to pick from.
    Sides { current: Preview, incoming: Preview },
}

/// A conflicted file open in the editor.
#[lore_macro::test_pub]
pub struct ConflictEditor {
    /// The file's path, relative to the instance's root.
    pub path: String,
    pub content: Content,
    /// Why the last save failed.
    pub error: Option<String>,
    /// When the file was last written, as of its read; `None` for one not on disk.
    written: Option<SystemTime>,
    /// The current side has no file at the path.
    added: bool,
}

impl ConflictEditor {
    /// Reads the conflicted file `path` below `root`, and the incoming side's copy beside it when
    /// the file is not text. `added` tells that the current side has no file at `path`.
    // ponytail: read on the UI thread; move to a worker if files under the cap stall the frame.
    pub fn open(root: &Path, path: &str, added: bool) -> Self {
        let disk = root.join(path);
        let copy = |suffix| {
            let mut copy = disk.clone().into_os_string();
            copy.push(suffix);
            std::path::PathBuf::from(copy)
        };
        let (mine, theirs) = (copy(CURRENT_SUFFIX), copy(INCOMING_SUFFIX));
        let written = last_written(&disk);
        let text = match std::fs::metadata(&disk) {
            Ok(metadata) if metadata.len() <= TEXT_CAP => std::fs::read(&disk).ok(),
            _ => None,
        };
        let text = text.and_then(|bytes| String::from_utf8(bytes).ok());
        // The merge keeps a copy of the current side only of a file it took as text. Without one, a
        // file with no markers is not settled: nothing of the incoming side is in it.
        let text = text.filter(|text| !text.contains('\0') && (marked(text) || mine.exists()));
        let content = match text {
            Some(result) => Content::Text {
                conflicts: conflicts(&result),
                result,
                unsaved: false,
            },
            // The incoming side moved the file here, so it is on disk rather than in a copy.
            None if added && !theirs.exists() => Content::Sides {
                current: Preview::Missing,
                incoming: read_preview(&disk),
            },
            None => Content::Sides {
                current: read_preview(if mine.exists() { &mine } else { &disk }),
                incoming: read_preview(&theirs),
            },
        };
        Self {
            path: path.to_owned(),
            content,
            error: None,
            written,
            added,
        }
    }

    /// Reads the file again, dropping what was settled of it and not saved.
    pub fn reopen(&mut self, root: &Path) {
        *self = Self::open(root, &self.path, self.added);
    }

    /// Whether the file below `root` was written since it was read.
    pub fn outdated(&self, root: &Path) -> bool {
        last_written(&root.join(&self.path)) != self.written
    }

    /// Whether the result holds changes not saved yet.
    pub fn unsaved(&self) -> bool {
        matches!(self.content, Content::Text { unsaved: true, .. })
    }

    /// Whether the result holds a conflict marker that is not part of a whole conflict, with which
    /// the library refuses to settle the file.
    pub fn stray_marker(&self) -> bool {
        match &self.content {
            Content::Text {
                result, conflicts, ..
            } => conflicts.is_empty() && marked(result),
            Content::Sides { .. } => false,
        }
    }

    /// Settles the conflict at `index` with `side`.
    pub fn take(&mut self, index: usize, side: Side) {
        if let Content::Text {
            result, conflicts, ..
        } = &mut self.content
            && let Some(conflict) = conflicts.get(index)
        {
            result.replace_range(conflict.span.clone(), &conflict.text(side));
            self.edited();
        }
    }

    /// Reads the conflicts again after the result changed.
    pub fn edited(&mut self) {
        if let Content::Text {
            result,
            conflicts: found,
            unsaved,
        } = &mut self.content
        {
            *found = conflicts(result);
            *unsaved = true;
        }
    }

    /// Writes the result to the file below `root`, unless another program wrote the file since it
    /// was read.
    pub fn save(&mut self, root: &Path) -> Result<(), String> {
        if self.outdated(root) {
            return Err(
                "Another program changed the file since it was opened here. Start over to read it \
                 again."
                    .to_owned(),
            );
        }
        if let Content::Text {
            result, unsaved, ..
        } = &mut self.content
        {
            let disk = root.join(&self.path);
            std::fs::write(&disk, result.as_bytes())
                .map_err(|err| format!("could not save the file: {err}"))?;
            *unsaved = false;
            self.written = last_written(&disk);
        }
        Ok(())
    }

    /// Up to `count` lines of the text before the conflict at `index` and as many after it, none of
    /// them of another conflict.
    pub fn around(&self, index: usize, count: usize) -> (&str, &str) {
        let Content::Text {
            result, conflicts, ..
        } = &self.content
        else {
            return ("", "");
        };
        let Some(conflict) = conflicts.get(index) else {
            return ("", "");
        };
        let from = index.checked_sub(1).map_or(0, |at| conflicts[at].span.end);
        let to = conflicts
            .get(index + 1)
            .map_or(result.len(), |next| next.span.start);
        let before = &result[from..conflict.span.start];
        let after = &result[conflict.span.end..to];
        let skipped: usize = {
            let lines: Vec<&str> = before.split_inclusive('\n').collect();
            let skipped = lines.len().saturating_sub(count);
            lines[..skipped].iter().map(|line| line.len()).sum()
        };
        let kept: usize = after.split_inclusive('\n').take(count).map(str::len).sum();
        (&before[skipped..], &after[..kept])
    }

    /// How many conflicts are still marked up; none for a file picked by side.
    pub fn remaining(&self) -> usize {
        match &self.content {
            Content::Text { conflicts, .. } => conflicts.len(),
            Content::Sides { .. } => 0,
        }
    }
}

fn last_written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// Whether a line of `text` starts as the conflict markers do that keep the library from settling
/// a file.
fn marked(text: &str) -> bool {
    text.lines()
        .any(|line| MARKERS.iter().any(|marker| line.starts_with(marker)))
}

/// [`marked`] for the file at `path`, of any size, of which it holds one block at a time.
fn file_marked(path: &Path) -> std::io::Result<bool> {
    let mut file = std::io::BufReader::with_capacity(64 << 10, std::fs::File::open(path)?);
    // The start of the line read, up to the length of a marker, which two blocks may share.
    let mut start = String::new();
    loop {
        let block = file.fill_buf()?;
        if block.is_empty() {
            return Ok(false);
        }
        for &byte in block {
            if byte == b'\n' {
                start.clear();
            } else if start.len() < MARKERS[0].len() {
                start.push(byte.into());
                if MARKERS.contains(&start.as_str()) {
                    return Ok(true);
                }
            }
        }
        let read = block.len();
        file.consume(read);
    }
}

/// Which of `paths` below `root` still hold conflict markers.
#[lore_macro::test_pub]
pub fn marked_up(root: &Path, paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|path| file_marked(&root.join(path)).unwrap_or(false))
        .cloned()
        .collect()
}
