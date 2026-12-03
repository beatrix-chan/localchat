//! Terminal-safe text helpers: display width, sanitization, and wrapping.
//!
//! Chat content and other peer-supplied text are untrusted. Before rendering,
//! [`terminal_safe`] replaces characters that could change terminal state or
//! reorder displayed text. Wrapping works on display columns so wide
//! characters keep layouts aligned.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;

/// The character shown in place of an unsafe control or format character.
pub const REPLACEMENT_CHARACTER: char = '\u{FFFD}';

/// Returns the terminal display width of `text` in columns.
#[must_use]
pub fn display_width(text: &str) -> usize {
    Span::raw(text).width()
}

/// Returns the terminal display width of one character in columns.
#[must_use]
pub fn char_width(character: char) -> usize {
    let mut buffer = [0_u8; 4];
    display_width(character.encode_utf8(&mut buffer))
}

/// Returns whether `character` is a bidirectional control that can reorder
/// how surrounding text is displayed.
pub(crate) const fn is_bidi_control(character: char) -> bool {
    matches!(
        character,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Returns `text` with every unsafe character replaced.
///
/// Tabs become one space and carriage returns are dropped. Newlines are kept
/// when `keep_newlines` is true and replaced otherwise. Every other control
/// character and every bidirectional control becomes
/// [`REPLACEMENT_CHARACTER`], so peer text cannot move the cursor, emit
/// escape sequences, or visually reorder a line.
#[must_use]
pub fn terminal_safe(text: &str, keep_newlines: bool) -> String {
    text.chars()
        .filter_map(|character| match character {
            '\n' if keep_newlines => Some('\n'),
            '\t' => Some(' '),
            '\r' => None,
            _ if character.is_control() || is_bidi_control(character) => {
                Some(REPLACEMENT_CHARACTER)
            }
            _ => Some(character),
        })
        .collect()
}

/// Returns the longest prefix of `text` that fits in `width` columns.
///
/// When text is cut, the last column holds `ellipsis` if it fits.
#[must_use]
pub fn truncate_to_width(text: &str, width: usize, ellipsis: &str) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let ellipsis_width = display_width(ellipsis);
    let budget = width.saturating_sub(ellipsis_width);
    let mut kept = String::new();
    let mut used = 0;
    for character in text.chars() {
        let character_width = char_width(character);
        if used + character_width > budget {
            break;
        }
        kept.push(character);
        used += character_width;
    }
    if ellipsis_width <= width {
        kept.push_str(ellipsis);
    }
    kept
}

/// Wraps `text` into lines of at most `width` columns.
///
/// Returns byte ranges into `text`, one per displayed line. Newlines always
/// start a new line. Lines break at the last space that fits, and words
/// wider than `width` break between characters. The space at a break is not
/// part of either line. A single character wider than `width` occupies a line
/// of its own. A zero `width` produces no lines.
#[must_use]
pub fn wrap_ranges(text: &str, width: usize) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    let mut base = 0;
    for line in text.split('\n') {
        wrap_line(line, base, width, &mut lines);
        base += line.len() + 1;
    }
    lines
}

fn wrap_line(line: &str, base: usize, width: usize, lines: &mut Vec<Range<usize>>) {
    let mut start = 0;
    let mut column = 0;
    let mut last_space: Option<usize> = None;
    let mut width_after_space = 0;

    for (position, character) in line.char_indices() {
        let character_width = char_width(character);
        if column + character_width > width && position > start {
            match last_space {
                Some(space) if character != ' ' => {
                    lines.push(base + start..base + space);
                    start = space + 1;
                    column = width_after_space;
                }
                _ => {
                    lines.push(base + start..base + position);
                    start = position;
                    column = 0;
                }
            }
            last_space = None;
            if column + character_width > width && position > start {
                lines.push(base + start..base + position);
                start = position;
                column = 0;
            }
            if character == ' ' && position == start {
                start = position + 1;
                continue;
            }
        }
        if character == ' ' {
            last_space = Some(position);
            width_after_space = 0;
        } else {
            width_after_space += character_width;
        }
        column += character_width;
    }
    lines.push(base + start..base + line.len());
}

/// Builds styled lines from wrapped ranges of `text`.
///
/// Each byte of `text` takes the style of the first run in `runs` that
/// contains it, or `default` when none does.
#[must_use]
pub fn styled_lines(
    text: &str,
    ranges: &[Range<usize>],
    runs: &[(Range<usize>, Style)],
    default: Style,
) -> Vec<Line<'static>> {
    ranges
        .iter()
        .map(|range| {
            let mut cuts = vec![range.start, range.end];
            for (run, _) in runs {
                for cut in [run.start, run.end] {
                    if range.start < cut && cut < range.end {
                        cuts.push(cut);
                    }
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            let spans: Vec<Span<'static>> = cuts
                .windows(2)
                .filter_map(|pair| match pair {
                    [from, to] => text.get(*from..*to).map(|segment| {
                        let style = runs
                            .iter()
                            .find(|(run, _)| run.contains(from))
                            .map_or(default, |(_, style)| *style);
                        Span::styled(segment.to_owned(), style)
                    }),
                    _ => None,
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        char_width, display_width, styled_lines, terminal_safe, truncate_to_width, wrap_ranges,
        REPLACEMENT_CHARACTER,
    };
    use ratatui::style::{Modifier, Style};

    fn wrapped(text: &str, width: usize) -> Vec<&str> {
        wrap_ranges(text, width)
            .into_iter()
            .filter_map(|range| text.get(range))
            .collect()
    }

    #[test]
    fn widths_count_terminal_columns() {
        assert_eq!(display_width("otter"), 5);
        assert_eq!(char_width('a'), 1);
        assert_eq!(char_width('界'), 2);
        assert_eq!(display_width("界界"), 4);
    }

    #[test]
    fn unsafe_characters_are_replaced() {
        let raw = "hi\u{1b}[31m\tthere\r\n\u{202E}evil\u{0007}";
        let safe = terminal_safe(raw, true);
        assert_eq!(
            safe,
            format!("hi{REPLACEMENT_CHARACTER}[31m there\n{REPLACEMENT_CHARACTER}evil{REPLACEMENT_CHARACTER}")
        );
        assert_eq!(
            terminal_safe("a\nb", false),
            format!("a{REPLACEMENT_CHARACTER}b")
        );
        assert!(!safe.chars().any(|character| character == '\u{1b}'));
    }

    #[test]
    fn wrapping_prefers_spaces_and_breaks_long_words() {
        assert_eq!(wrapped("hello brave otter", 11), ["hello brave", "otter"]);
        assert_eq!(wrapped("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped("ab cdefghijk", 4), ["ab", "cdef", "ghij", "k"]);
        assert_eq!(wrapped("one\n\ntwo", 10), ["one", "", "two"]);
        assert_eq!(wrapped("", 5), [""]);
        assert!(wrap_ranges("text", 0).is_empty());
    }

    #[test]
    fn wrapped_lines_never_exceed_the_width() {
        let text = "a quick 界界界 brown fox jumps over the lazy dog with loooooooooong words";
        for width in 2..20 {
            for line in wrapped(text, width) {
                assert!(display_width(line) <= width, "{line:?} at {width}");
            }
        }
    }

    #[test]
    fn truncation_adds_an_ellipsis_only_when_cut() {
        assert_eq!(truncate_to_width("short", 10, "…"), "short");
        assert_eq!(truncate_to_width("longer text", 6, "…"), "longe…");
        assert_eq!(truncate_to_width("abc", 0, "…"), "");
    }

    #[test]
    fn styled_lines_split_spans_at_run_boundaries() {
        let text = "12:00 otter: hello";
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let lines = styled_lines(text, &wrap_ranges(text, 40), &[(6..11, bold)], Style::new());
        assert_eq!(lines.len(), 1);
        let spans: Vec<(&str, Style)> = lines
            .first()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| (span.content.as_ref(), span.style))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            spans,
            [
                ("12:00 ", Style::new()),
                ("otter", bold),
                (": hello", Style::new())
            ]
        );
    }
}
