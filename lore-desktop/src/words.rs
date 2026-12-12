// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! Numbers as the pages word them: counts, sizes and how long ago something was.

/// `count` of `noun`, with the noun in the plural unless there is one.
pub fn count(count: usize, noun: &str) -> String {
    let ending = match (count, noun.strip_suffix('y')) {
        (1, _) => return format!("1 {noun}"),
        (_, Some(stem)) if !stem.ends_with(['a', 'e', 'o', 'u']) => {
            return format!("{count} {stem}ies");
        }
        _ if noun.ends_with("ch") => "es",
        _ => "s",
    };
    format!("{count} {noun}{ending}")
}

/// A file's size in the largest unit it fills, as the system's file manager counts them.
pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for larger in ["KB", "MB", "GB", "TB"] {
        // A value that would round up to 1024 takes the larger unit.
        if value < 1023.5 {
            break;
        }
        value /= 1024.0;
        unit = larger;
    }
    if unit != "B" && value < 9.95 {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

/// How long before `now` the time `then` was, both in milliseconds since the Unix epoch. A time
/// that has not come yet, by another computer's clock, is just now.
pub fn ago(then: u64, now: u64) -> String {
    const HOUR: u64 = 60;
    const DAY: u64 = 24 * HOUR;
    let minutes = now.saturating_sub(then) / 60_000;
    let (number, unit) = match minutes {
        0 => return "just now".to_owned(),
        1..HOUR => return format!("{minutes} min ago"),
        HOUR..DAY => (minutes / HOUR, "hour"),
        _ => match minutes / DAY {
            1 => return "yesterday".to_owned(),
            days @ 0..14 => (days, "day"),
            days @ 14..60 => (days / 7, "week"),
            days @ 60..730 => (days / 30, "month"),
            days => (days / 365, "year"),
        },
    };
    format!("{} ago", count(number as usize, unit))
}
