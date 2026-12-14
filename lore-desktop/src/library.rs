// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! What the client knows across its instances: the repositories opened before, the servers added
//! as remotes, and the repositories whose automatic sync is paused. All are kept in the per-user
//! storage with the open instances.

use std::collections::BTreeSet;
use std::path::Path;

/// How many repositories the home page lists as opened before.
pub const RECENT_LIMIT: usize = 20;

/// The URL schemes a remote may use.
const SCHEMES: [&str; 4] = ["lores://", "lore://", "grpcs://", "grpc://"];

/// A Lore server the user added, by a name of their choosing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    /// The server's URL: a scheme and a host, such as `lores://lore.example.com`.
    pub url: String,
}

/// The repositories opened before, newest first, the remotes, and the repositories that sync
/// only when asked.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Library {
    pub recent: Vec<String>,
    pub remotes: Vec<Remote>,
    /// The paths of the instances whose automatic sync is paused; the others sync on their own.
    pub paused: BTreeSet<String>,
}

impl Library {
    /// Whether the automatic sync of the instance at `path`, however it is written, is paused.
    pub fn is_paused(&self, path: &str) -> bool {
        self.paused.iter().any(|paused| same_path(paused, path))
    }

    /// Pauses the automatic sync of the instance at `path` where `paused`, or resumes it.
    pub fn set_paused(&mut self, path: &str, paused: bool) {
        self.paused.retain(|other| !same_path(other, path));
        if paused {
            self.paused.insert(path.to_owned());
        }
    }

    /// Notes `path` as the repository opened last.
    pub fn opened(&mut self, path: &str) {
        self.recent.retain(|recent| recent != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Adds a remote, or says why it can't be added.
    pub fn add_remote(&mut self, name: &str, url: &str) -> Result<(), String> {
        let (name, url) = (name.trim(), url.trim().trim_end_matches('/'));
        check_remote_name(name)?;
        if self.remotes.iter().any(|remote| remote.name == name) {
            return Err(format!("A remote named \"{name}\" already exists"));
        }
        check_remote_url(url)?;
        self.remotes.push(Remote {
            name: name.to_owned(),
            url: url.to_owned(),
        });
        Ok(())
    }

    /// Flattens the library for storage: eframe stores what serde can write, and the client keeps
    /// no serde dependency of its own for two lists.
    pub fn to_stored(&self) -> (Vec<String>, Vec<(String, String)>) {
        let remotes = self
            .remotes
            .iter()
            .map(|remote| (remote.name.clone(), remote.url.clone()))
            .collect();
        (self.recent.clone(), remotes)
    }

    pub fn from_stored((recent, remotes): (Vec<String>, Vec<(String, String)>)) -> Self {
        Self {
            recent,
            remotes: remotes
                .into_iter()
                .map(|(name, url)| Remote { name, url })
                .collect(),
            paused: BTreeSet::new(),
        }
    }
}

fn check_remote_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name the remote".to_owned());
    }
    if name.contains("://") {
        return Err("A remote's name can't be a URL".to_owned());
    }
    Ok(())
}

/// A remote's URL names a scheme Lore speaks and a host, and nothing after the host.
pub fn check_remote_url(url: &str) -> Result<(), String> {
    let Some(host) = SCHEMES.iter().find_map(|scheme| url.strip_prefix(scheme)) else {
        return Err(format!(
            "The URL must start with one of {}",
            SCHEMES.join(", ")
        ));
    };
    if host.is_empty() {
        return Err("The URL must name a host".to_owned());
    }
    if host.contains('/') {
        return Err("The URL must not contain a path".to_owned());
    }
    Ok(())
}

/// A new repository's name: letters, numbers, dots, underscores and hyphens, up to 65 of them.
pub fn check_repository_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name the repository".to_owned());
    }
    if name.chars().count() > 65 {
        return Err("A repository name can be at most 65 characters".to_owned());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Only letters, numbers, dots, underscores, and hyphens are allowed".to_owned());
    }
    Ok(())
}

/// The last segment of a path, or of a repository's name on its remote.
pub fn folder_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether paths `a` and `b` name the same folder, whatever separators end them, and on Windows
/// whichever separators and ASCII case they use.
pub fn same_path(a: &str, b: &str) -> bool {
    let (a, b) = (
        a.trim_end_matches(['/', '\\']),
        b.trim_end_matches(['/', '\\']),
    );
    if cfg!(windows) {
        let fold = |c: char| {
            if c == '\\' {
                '/'
            } else {
                c.to_ascii_lowercase()
            }
        };
        a.len() == b.len() && a.chars().map(fold).eq(b.chars().map(fold))
    } else {
        a == b
    }
}

/// The indexes of the `names`, paths or repository names, that contain `query` whatever its case,
/// in their order, or by their last segment when `by_name`.
pub fn matching(names: &[String], query: &str, by_name: bool) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<usize> = (0..names.len())
        .filter(|&index| names[index].to_lowercase().contains(&query))
        .collect();
    if by_name {
        found.sort_by_cached_key(|&index| folder_name(&names[index]).to_lowercase());
    }
    found
}

/// The folders in a working tree's root that hold Lore's own data: `.lore`, or the `.urc` older
/// instances have.
pub const METADATA_FOLDERS: [&str; 2] = [".lore", ".urc"];

/// Whether `path` is the root of a Lore working tree: it holds one of [`METADATA_FOLDERS`].
pub fn is_working_tree(path: &Path) -> bool {
    METADATA_FOLDERS
        .iter()
        .any(|folder| path.join(folder).is_dir())
}
