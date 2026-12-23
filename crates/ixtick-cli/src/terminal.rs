//! Turns text from an untrusted document into text that is safe to print on a
//! terminal, in tables, findings and messages alike.

/// Collapses whitespace and replaces control characters, which could otherwise move
/// the cursor or rewrite earlier output, and characters that print as nothing, which
/// could reorder a line or make two different names look the same.
pub(crate) fn clean(text: &str) -> String {
    text.split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .map(|character| {
            if character.is_control() || is_invisible(character) {
                '\u{FFFD}'
            } else {
                character
            }
        })
        .collect()
}

/// Whether `character` is one of the format characters of Unicode (general category
/// Cf), such as bidirectional overrides, zero-width spaces and tags, or a Hangul
/// filler, which is a letter but prints blank.
fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{115F}'..='\u{1160}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(clean("a\u{1b}[2Jb\u{9b}c"), "a\u{FFFD}[2Jb\u{FFFD}c");
        assert_eq!(clean("  one \n\t two  "), "one two");
    }

    #[test]
    fn invisible_characters_never_reach_the_terminal() {
        assert_eq!(clean("ex:Assets\u{200B}"), "ex:Assets\u{FFFD}");
        assert_eq!(
            clean("a\u{202E}b\u{2066}c\u{FEFF}"),
            "a\u{FFFD}b\u{FFFD}c\u{FFFD}"
        );
        assert_eq!(
            clean("co\u{00AD}op\u{E0041}\u{3164}"),
            "co\u{FFFD}op\u{FFFD}\u{FFFD}"
        );
        assert_eq!(clean("Revenue – café"), "Revenue – café");
    }
}
