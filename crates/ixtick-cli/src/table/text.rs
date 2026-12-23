//! Turns values from an untrusted document into text that is safe and readable in a
//! terminal cell.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Elements that separate blocks of text, so their tags become a space.
const BLOCK_ELEMENTS: [&str; 16] = [
    "br", "div", "p", "li", "ul", "ol", "table", "tr", "td", "th", "h1", "h2", "h3", "h4", "h5",
    "h6",
];

/// Collapses whitespace and replaces control characters, which could otherwise move
/// the cursor or rewrite earlier output, and characters that print as nothing, which
/// could reorder a line or make two different names look the same.
pub(super) fn clean(text: &str) -> String {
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

/// Cleans `text` and cuts it to `max_width` columns, ending with `…` when cut.
pub(super) fn shorten(text: &str, max_width: usize) -> String {
    let text = clean(text);
    if text.width() <= max_width {
        return text;
    }
    let mut shortened = String::new();
    let mut width = 0;
    for character in text.chars() {
        width += character.width().unwrap_or_default();
        if width >= max_width {
            break;
        }
        shortened.push(character);
    }
    shortened.push('…');
    shortened
}

/// The text a reader sees in escaped XHTML, as ixtick serializes it: tags removed and
/// the four escaped characters restored.
pub(super) fn visible_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(['<', '&']) {
        let (before, from) = rest.split_at(start);
        text.push_str(before);
        if from.starts_with('<') {
            let end = tag_end(from);
            let (tag, after) = from.split_at(end);
            if BLOCK_ELEMENTS.contains(&tag_name(tag)) {
                text.push(' ');
            }
            rest = after;
        } else {
            let (character, length) = entity(from);
            text.push(character);
            rest = from.get(length..).unwrap_or_default();
        }
    }
    text.push_str(rest);
    text
}

/// The length of the tag that `html` starts with. Attribute values are quoted and
/// may contain `>`.
fn tag_end(html: &str) -> usize {
    let mut quoted = false;
    for (index, character) in html.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '>' if !quoted => return index + 1,
            _ => {}
        }
    }
    html.len()
}

fn tag_name(tag: &str) -> &str {
    let name = tag.trim_start_matches(['<', '/']);
    let end = name
        .find(|character: char| !character.is_ascii_alphanumeric())
        .unwrap_or(name.len());
    name.get(..end).unwrap_or_default()
}

fn entity(text: &str) -> (char, usize) {
    [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
    ]
    .into_iter()
    .find(|(name, _)| text.starts_with(name))
    .map_or(('&', 1), |(name, character)| (character, name.len()))
}

/// Splits `text` into lines of at most `width` columns. Lines break at a space or
/// after `=`, `,` or `/`; failing that, after `:` or `_` or between the words of a
/// `CamelCase` name; failing that, at the width.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line: Vec<char> = Vec::new();
    let mut line_width = 0;
    for character in text.chars() {
        let character_width = character.width().unwrap_or_default();
        if character == ' ' && line_width + character_width > width {
            lines.push(line.drain(..).collect::<String>().trim_end().to_owned());
            line_width = 0;
            continue;
        }
        while line_width + character_width > width && !line.is_empty() {
            let mut rest = line.split_off(break_point(&line, character));
            lines.push(line.iter().collect::<String>().trim_end().to_owned());
            if rest.first() == Some(&' ') {
                rest.remove(0);
            }
            line = rest;
            line_width = line.iter().map(|c| c.width().unwrap_or_default()).sum();
        }
        line.push(character);
        line_width += character_width;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line.into_iter().collect());
    }
    lines
}

/// Where to end `line` so that `next` starts the following one: the last strong break,
/// else the last weak break, else the whole line.
fn break_point(line: &[char], next: char) -> usize {
    let mut strong = None;
    let mut weak = None;
    let following = line.iter().skip(1).chain(std::iter::once(&next));
    for (index, (current, after)) in line.iter().zip(following).enumerate() {
        let end = index + 1;
        if matches!(current, ' ' | '=' | ',' | '/') {
            strong = Some(end);
        } else if matches!(current, ':' | '_') || (current.is_lowercase() && after.is_uppercase()) {
            weak = Some(end);
        }
    }
    strong
        .or(weak)
        .filter(|end| *end < line.len())
        .unwrap_or(line.len())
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

    #[test]
    fn long_text_is_shortened_to_its_width() {
        let shortened = shorten(&"x".repeat(200), 60);
        assert_eq!(shortened.width(), 60);
        assert!(shortened.ends_with('…'));
        assert_eq!(shorten("short", 60), "short");
        assert!(shorten(&"表".repeat(40), 60).width() <= 60);
    }

    #[test]
    fn visible_text_drops_markup_and_restores_characters() {
        let html = r#"Revenue<div style="a>b"><span>Net sales &amp; services</span></div><p>1 &lt; 2 &gt; 0 &quot;q&quot; &copy;</p>"#;
        assert_eq!(
            clean(&visible_text(html)),
            r#"Revenue Net sales & services 1 < 2 > 0 "q" &copy;"#
        );
        assert_eq!(visible_text("<b>bold</b>er"), "bolder");
        assert_eq!(visible_text("cut <b"), "cut ");
    }

    #[test]
    fn wraps_at_punctuation_and_camel_case() {
        assert_eq!(
            wrap("us-gaap:IncomeLossFromContinuingOperations", 20),
            ["us-gaap:IncomeLoss", "FromContinuing", "Operations"]
        );
        assert_eq!(
            wrap("2025-09-28 → 2026-09-26", 12),
            ["2025-09-28 →", "2026-09-26"]
        );
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4), [""]);
        assert_eq!(wrap("short", 10), ["short"]);
    }
}
