//! The conflict editor's model: the conflicts a merge left marked up in a file, each settled by
//! taking a side or by editing the file's text, which is the result the merge commits.

use std::ops::Range;
use std::path::Path;

use crate::files::Preview;
use crate::files::read_preview;

/// The suffixes of the copies a merge leaves beside a conflicted file with each side's content.
const CURRENT_SUFFIX: &str = "~mine";
const INCOMING_SUFFIX: &str = "~theirs";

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
    /// A file that is not text, or that one side deleted: the two sides to pick from.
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
}

impl ConflictEditor {
    /// Reads the conflicted file `path` below `root`, and the incoming side's copy beside it when
    /// the file is not text.
    // ponytail: read on the UI thread; move to a worker if large files stall the frame.
    pub fn open(root: &Path, path: &str) -> Self {
        let disk = root.join(path);
        let content = match std::fs::read(&disk).map(String::from_utf8) {
            Ok(Ok(result)) if !result.contains('\0') => Content::Text {
                conflicts: conflicts(&result),
                result,
                unsaved: false,
            },
            _ => {
                let copy = |suffix| {
                    let mut copy = disk.clone().into_os_string();
                    copy.push(suffix);
                    std::path::PathBuf::from(copy)
                };
                // A file the merge marked up keeps the current side in a copy of its own.
                let mine = copy(CURRENT_SUFFIX);
                Content::Sides {
                    current: read_preview(if mine.exists() { &mine } else { &disk }),
                    incoming: read_preview(&copy(INCOMING_SUFFIX)),
                }
            }
        };
        Self {
            path: path.to_owned(),
            content,
            error: None,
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

    /// Writes the result to the file below `root`.
    pub fn save(&mut self, root: &Path) -> std::io::Result<()> {
        if let Content::Text {
            result, unsaved, ..
        } = &mut self.content
        {
            std::fs::write(root.join(&self.path), result.as_bytes())?;
            *unsaved = false;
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

/// Which of `paths` below `root` still hold conflict markers.
#[lore_macro::test_pub]
pub fn marked_up(root: &Path, paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|path| {
            std::fs::read(root.join(path))
                .is_ok_and(|bytes| !conflicts(&String::from_utf8_lossy(&bytes)).is_empty())
        })
        .cloned()
        .collect()
}
