// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use std::path::Path;

use lore_desktop::home::clone_target;
use lore_desktop::library::Library;
use lore_desktop::library::RECENT_LIMIT;
use lore_desktop::library::check_remote_url;
use lore_desktop::library::check_repository_name;
use lore_desktop::library::folder_name;
use lore_desktop::library::matching;

#[test]
fn repositories_are_found_whatever_the_case_and_sorted_by_their_last_segment() {
    let names = ["/w/Zebra", "C:\\games\\apple\\", "/w/Mango"].map(str::to_owned);
    assert_eq!(folder_name(&names[1]), "apple");
    assert_eq!(matching(&names, "", false), [0, 1, 2]);
    assert_eq!(matching(&names, " ", true), [1, 2, 0]);
    assert_eq!(matching(&names, "ZEB", false), [0]);
    // The whole path counts, so a parent folder finds what it holds.
    assert_eq!(matching(&names, "/w/", true), [2, 0]);
    assert!(matching(&names, "pear", false).is_empty());
}

#[test]
fn opening_moves_a_repository_to_the_front_once_and_keeps_the_limit() {
    let mut library = Library::default();
    library.opened("a");
    library.opened("b");
    library.opened("a");
    assert_eq!(library.recent, ["a", "b"]);

    for index in 0..RECENT_LIMIT + 5 {
        library.opened(&index.to_string());
    }
    assert_eq!(library.recent.len(), RECENT_LIMIT);
    assert_eq!(library.recent[0], (RECENT_LIMIT + 4).to_string());
}

#[test]
fn a_remote_needs_a_plain_unique_name_and_a_host_only_url() {
    let mut library = Library::default();
    assert!(library.add_remote("", "lores://a").is_err());
    assert!(library.add_remote("lores://a", "lores://a").is_err());
    assert!(library.add_remote("Team", "https://a").is_err());
    assert!(library.add_remote("Team", "lores://").is_err());
    assert!(library.add_remote("Team", "lores://a/org/repo").is_err());
    // A trailing slash is no path, and spaces around the fields don't count.
    library
        .add_remote(" Team ", " lores://lore.example.com/ ")
        .unwrap();
    assert_eq!(library.remotes[0].name, "Team");
    assert_eq!(library.remotes[0].url, "lores://lore.example.com");
    assert!(library.add_remote("Team", "lore://other").is_err());

    for url in ["lore://h:41337", "grpcs://h", "grpc://127.0.0.1:41338"] {
        assert_eq!(check_remote_url(url), Ok(()), "{url}");
    }
}

#[test]
fn repository_names_take_letters_digits_dots_underscores_and_hyphens() {
    for name in ["my-project", "a.b_c-1", &"x".repeat(65)] {
        assert_eq!(check_repository_name(name), Ok(()), "{name}");
    }
    for name in ["", "has space", "a/b", "é", &"x".repeat(66)] {
        assert!(check_repository_name(name).is_err(), "{name}");
    }
}

#[test]
fn the_library_comes_back_from_storage_as_it_was_stored() {
    let mut library = Library::default();
    library.opened("/w/game");
    library
        .add_remote("Team", "lores://lore.example.com")
        .unwrap();
    assert_eq!(Library::from_stored(library.to_stored()), library);
}

#[test]
fn a_clone_goes_into_a_folder_named_after_the_last_segment() {
    assert_eq!(
        clone_target("/work", "org/game"),
        Path::new("/work").join("game")
    );
    assert_eq!(
        clone_target("/work", "game"),
        Path::new("/work").join("game")
    );
}

#[test]
fn same_path_ignores_ending_separators_and_on_windows_case_and_separators() {
    use lore_desktop::library::same_path;
    assert!(same_path("/w/a/", "/w/a"));
    assert!(!same_path("/w/a", "/w/b"));
    assert!(!same_path("/w/a", "/w/ab"));
    if cfg!(windows) {
        assert!(same_path(r"C:\W\A\", "c:/w/a"));
        // Only ASCII letters are folded.
        assert!(!same_path(r"D:\Über", r"d:\über"));
    } else {
        assert!(!same_path("/w/A", "/w/a"));
    }
}
