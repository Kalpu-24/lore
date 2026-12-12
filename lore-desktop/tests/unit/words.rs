// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use lore_desktop::words::ago;
use lore_desktop::words::count;
use lore_desktop::words::size;

#[test]
fn a_count_puts_its_noun_in_the_plural() {
    assert_eq!(count(1, "file"), "1 file");
    assert_eq!(count(0, "file"), "0 files");
    assert_eq!(count(2, "branch"), "2 branches");
    assert_eq!(count(3, "repository"), "3 repositories");
    assert_eq!(count(3, "day"), "3 days");
}

#[test]
fn a_size_takes_the_largest_unit_it_fills() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(1023), "1023 B");
    assert_eq!(size(1024), "1.0 KB");
    assert_eq!(size(42 << 10), "42 KB");
    // Close enough to a megabyte to be written as one.
    assert_eq!(size((1 << 20) - 1), "1.0 MB");
}

#[test]
fn a_time_is_as_long_ago_as_its_largest_unit() {
    const MINUTE: u64 = 60_000;
    const DAY: u64 = 24 * 60 * MINUTE;
    let now = 1000 * DAY;
    for (before, expected) in [
        (0, "just now"),
        (59 * MINUTE, "59 min ago"),
        (60 * MINUTE, "1 hour ago"),
        (DAY, "yesterday"),
        (3 * DAY, "3 days ago"),
        (15 * DAY, "2 weeks ago"),
        (70 * DAY, "2 months ago"),
        (800 * DAY, "2 years ago"),
    ] {
        assert_eq!(ago(now - before, now), expected);
    }
    // Another computer's clock can be ahead.
    assert_eq!(ago(now + DAY, now), "just now");
}
