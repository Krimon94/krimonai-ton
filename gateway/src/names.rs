//! Names typed by users: docs/user-journey.md, 3b.

use unicode_segmentation::UnicodeSegmentation;

pub const CHAT: usize = 60;
pub const API_KEY: usize = 32;
const MAX_BYTES: usize = 1024;

#[derive(Debug, PartialEq)]
pub enum NameError {
    Empty,
    TooLong,
}

/// Line breaks become spaces, spaces at the ends go. `max` counts characters as
/// people see them: an emoji is one.
pub fn clean(name: &str, max: usize) -> Result<String, NameError> {
    let name = name.replace("\r\n", " ").replace(
        |c: char| c.is_control() || c == '\u{2028}' || c == '\u{2029}',
        " ",
    );
    let name = name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > MAX_BYTES || name.graphemes(true).count() > max {
        return Err(NameError::TooLong);
    }
    Ok(name.into())
}

/// A chat's first name: the start of its first message, cut at a whole word.
pub fn from_message(message: &str) -> String {
    const MAX: usize = 40;
    let words = message
        .split_whitespace()
        .take(MAX + 1)
        .collect::<Vec<_>>()
        .join(" ");
    let all: Vec<&str> = words.graphemes(true).take(MAX + 1).collect();
    let mut name = if all.len() <= MAX {
        all.concat()
    } else {
        let cut = all
            .iter()
            .rposition(|g| *g == " ")
            .filter(|&i| i > 0)
            .unwrap_or(MAX);
        all[..cut].concat()
    };
    while name.len() > MAX_BYTES {
        name.pop();
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_people_see() {
        let family = "👨‍👩‍👧";
        assert_eq!(clean(&family.repeat(30), 32).unwrap(), family.repeat(30));
        assert_eq!(clean(&"好".repeat(60), CHAT).unwrap().chars().count(), 60);
        assert_eq!(clean(&"a".repeat(61), CHAT), Err(NameError::TooLong));
        // 60 visible characters, but far too many bytes
        assert_eq!(clean(&family.repeat(60), CHAT), Err(NameError::TooLong));
    }

    #[test]
    fn trims_and_flattens() {
        assert_eq!(clean("  two\r\nlines \n", CHAT).unwrap(), "two lines");
        assert_eq!(clean(" \n\t ", CHAT), Err(NameError::Empty));
    }

    #[test]
    fn first_name_ends_at_a_word() {
        assert_eq!(
            from_message("Explain   payment\nchannels"),
            "Explain payment channels"
        );
        assert_eq!(
            from_message("Explain payment channels in two lines please"),
            "Explain payment channels in two lines"
        );
        assert_eq!(from_message(&"好".repeat(50)).chars().count(), 40);
        assert_eq!(from_message("  "), "");
    }
}
