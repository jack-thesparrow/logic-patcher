//! Text-editing state and pure helpers for the identity fields.
//!
//! Extracted from `ui/mod.rs`: cursor/selection operations take the
//! field value explicitly (`&str`/`&mut String`) so they are unit-tested
//! headlessly; the GPUI-facing wrappers (clipboard, invalid-flag
//! bookkeeping) stay in `mod.rs`. Grapheme/word/emoji helpers are pure
//! functions of `&str`.

use super::{Bounds, ParentElement as _, Pixels, div, emoji_font, px, text_input_font};
use gpui::Styled as _;
use unicode_segmentation::UnicodeSegmentation as _;

/// Which identity field is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveField {
    Name,
    Roll,
}

impl ActiveField {
    pub(super) fn index(self) -> usize {
        match self {
            ActiveField::Name => 0,
            ActiveField::Roll => 1,
        }
    }
}

/// Text-editing state for the two identity fields (name / roll):
/// focus, cursor and selection, plus the measured layout needed to map
/// pointer positions to grapheme indices. Kept together because every
/// identity-field interaction touches several of these at once.
pub(super) struct TextEditState {
    pub(super) active_field: Option<ActiveField>,
    pub(super) cursor_visible: bool,
    pub(super) cursor_pos: usize,
    pub(super) selection_start: Option<usize>,
    pub(super) input_bounds: [Option<Bounds<Pixels>>; 2],
    pub(super) input_scroll: [Pixels; 2],
    pub(super) grapheme_bounds: [Vec<Bounds<Pixels>>; 2],
    pub(super) space_width: Pixels,
    pub(super) space_measured: bool,
}

impl Default for TextEditState {
    fn default() -> Self {
        Self {
            active_field: Some(ActiveField::Name),
            cursor_visible: true,
            cursor_pos: 0,
            selection_start: None,
            input_bounds: [None, None],
            input_scroll: [px(0.0), px(0.0)],
            grapheme_bounds: std::array::from_fn(|_| Vec::new()),
            space_width: px(4.0),
            space_measured: false,
        }
    }
}

impl TextEditState {
    /// Map a pointer x-coordinate to a grapheme index for `field`.
    pub(super) fn cursor_for_pointer(
        &self,
        field: ActiveField,
        grapheme_len: usize,
        pointer_x: Pixels,
    ) -> usize {
        let grapheme_bounds = &self.grapheme_bounds[field.index()];
        if grapheme_bounds.len() == grapheme_len {
            for (index, bounds) in grapheme_bounds.iter().enumerate() {
                let midpoint = bounds.origin.x + bounds.size.width / 2.0;
                if pointer_x <= midpoint {
                    return index;
                }
            }
            return grapheme_len;
        }
        let Some(bounds) = self.input_bounds[field.index()] else {
            return grapheme_len;
        };
        let content_width = bounds.size.width - px(20.0);
        if content_width <= px(0.0) {
            return grapheme_len;
        }
        let fraction = ((pointer_x - bounds.origin.x - px(10.0)
            + self.input_scroll[field.index()])
            / content_width)
            .clamp(0.0, 1.0);
        (fraction * grapheme_len as f32).round() as usize
    }

    /// Current selection as a grapheme-index range, if any.
    pub(super) fn selected_range(&self, value: &str) -> Option<std::ops::Range<usize>> {
        let anchor = self.selection_start?;
        let end = self.cursor_pos.min(grapheme_count(value));
        (anchor != end).then(|| anchor.min(end)..anchor.max(end))
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection_start = None;
    }

    pub(super) fn move_cursor(&mut self, value: &str, position: usize, extend: bool) {
        let position = position.min(grapheme_count(value));
        if extend {
            self.selection_start.get_or_insert(self.cursor_pos);
        } else {
            self.clear_selection();
        }
        self.cursor_pos = position;
    }

    /// Replace the selection (or insert at the cursor) with `replacement`.
    pub(super) fn replace_selection(&mut self, value: &mut String, replacement: &str) {
        let range = self
            .selected_range(value)
            .unwrap_or(self.cursor_pos..self.cursor_pos);
        let start = grapheme_byte_offset(value, range.start);
        let end = grapheme_byte_offset(value, range.end);
        value.replace_range(start..end, replacement);
        self.cursor_pos = range.start + grapheme_count(replacement);
        self.clear_selection();
    }

    pub(super) fn delete_range(&mut self, value: &mut String, range: std::ops::Range<usize>) {
        let start = grapheme_byte_offset(value, range.start);
        let end = grapheme_byte_offset(value, range.end);
        value.replace_range(start..end, "");
        self.cursor_pos = range.start;
        self.clear_selection();
    }

    pub(super) fn backspace(&mut self, value: &mut String) {
        if let Some(range) = self.selected_range(value) {
            self.delete_range(value, range);
        } else if self.cursor_pos > 0 {
            self.delete_range(value, self.cursor_pos - 1..self.cursor_pos);
        }
    }

    pub(super) fn delete_forward(&mut self, value: &mut String) {
        if let Some(range) = self.selected_range(value) {
            self.delete_range(value, range);
        } else {
            let end = grapheme_count(value);
            if self.cursor_pos < end {
                self.delete_range(value, self.cursor_pos..self.cursor_pos + 1);
            }
        }
    }

    pub(super) fn delete_word_backward(&mut self, value: &mut String) {
        if let Some(range) = self.selected_range(value) {
            self.delete_range(value, range);
        } else {
            let start = word_backward(value, self.cursor_pos);
            self.delete_range(value, start..self.cursor_pos);
        }
    }

    pub(super) fn delete_word_forward(&mut self, value: &mut String) {
        if let Some(range) = self.selected_range(value) {
            self.delete_range(value, range);
        } else {
            let end = word_forward(value, self.cursor_pos);
            self.delete_range(value, self.cursor_pos..end);
        }
    }

    pub(super) fn select_all(&mut self, value: &str) {
        self.selection_start = Some(0);
        self.cursor_pos = grapheme_count(value);
    }
}

/// Fold pasted new-lines/tabs into spaces (single-line fields).
pub(super) fn sanitize_paste(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Pure grapheme / word / emoji helpers.
// ---------------------------------------------------------------------------

pub(super) fn is_emoji_grapheme(grapheme: &str) -> bool {
    grapheme.chars().any(|character| {
        let cp = character as u32;
        matches!(
            cp,
            0x1F000..=0x1FAFF
                | 0x2600..=0x27BF
                | 0x2300..=0x23FF
                | 0x2B00..=0x2BFF
                | 0x203C
                | 0x2049
                | 0x2122
                | 0x2139
                | 0x2194..=0x2199
                | 0x21A9..=0x21AA
                | 0x24C2
                | 0x25AA..=0x25AB
                | 0x25B6
                | 0x25C0
                | 0x25FB..=0x25FE
                | 0x2934..=0x2935
                | 0x3030
                | 0x303D
                | 0x3297
                | 0x3299
                | 0xfe0f
        )
    })
}

/// Whether a variation selector is needed to request emoji presentation
/// (color glyphs) for this grapheme. Only applies to single-codepoint
/// graphemes whose base defaults to text presentation; ZWJ sequences, keycap
/// sequences and already-qualified graphemes are left alone.
pub(super) fn needs_vs16(grapheme: &str) -> bool {
    if grapheme.contains('\u{fe0f}')
        || grapheme.contains('\u{200d}')
        || grapheme.contains('\u{20e3}')
    {
        return false;
    }
    let mut chars = grapheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }
    let cp = first as u32;
    matches!(
        cp,
        0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x2194..=0x2199
            | 0x21A9..=0x21AA
            | 0x231A..=0x231B
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x2600..=0x27BF
            | 0x2934..=0x2935
            | 0x2B00..=0x2BFF
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
    )
}

pub(super) fn display_grapheme(grapheme: &str) -> String {
    if needs_vs16(grapheme) {
        format!("{grapheme}\u{fe0f}")
    } else {
        grapheme.to_owned()
    }
}

/// Split text into consecutive non-emoji / emoji runs for rich rendering.
/// ASCII text short-circuits to a single run (the overwhelmingly common
/// case for log lines, and keeps per-frame layout cheap during resizes).
pub(super) fn emoji_runs(text: &str) -> Vec<(String, bool)> {
    if text.is_ascii() {
        return vec![(text.to_owned(), false)];
    }
    let mut runs: Vec<(String, bool)> = Vec::new();
    for grapheme in text.graphemes(true) {
        let emoji = is_emoji_grapheme(grapheme);
        let display = if emoji {
            display_grapheme(grapheme)
        } else {
            grapheme.to_owned()
        };
        match runs.last_mut() {
            Some((run, run_emoji)) if *run_emoji == emoji => run.push_str(&display),
            _ => runs.push((display, emoji)),
        }
    }
    runs
}

/// Like `emoji_runs`, but non-emoji runs are further split after each
/// space so a flex-wrap container can break lines at word boundaries
/// instead of clipping (used for log lines containing emoji).
pub(super) fn wrap_tokens(text: &str) -> Vec<(String, bool)> {
    let mut tokens: Vec<(String, bool)> = Vec::new();
    for (run, emoji) in emoji_runs(text) {
        if emoji {
            tokens.push((run, true));
            continue;
        }
        let mut cur = String::new();
        for ch in run.chars() {
            cur.push(ch);
            if ch == ' ' && !cur.is_empty() {
                tokens.push((std::mem::take(&mut cur), false));
            }
        }
        if !cur.is_empty() {
            tokens.push((cur, false));
        }
    }
    tokens
}

pub(super) fn contains_emoji(text: &str) -> bool {
    !text.is_ascii() && emoji_runs(text).iter().any(|(_, emoji)| *emoji)
}

/// Run divs with the color-emoji font applied to emoji runs (see
/// `emoji_font`). For single-line, no-wrap surfaces (path rows, status).
pub(super) fn emoji_run_elements(text: &str) -> Vec<gpui::Div> {
    emoji_runs(text)
        .into_iter()
        .map(|(text, emoji)| {
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .font(if emoji {
                    emoji_font()
                } else {
                    text_input_font()
                })
                .child(text)
        })
        .collect()
}

pub(super) fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

pub(super) fn grapheme_byte_offset(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(offset, _)| offset)
}

pub(super) fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .any(|character| character.is_alphanumeric() || character == '_')
}

pub(super) fn word_backward(text: &str, cursor: usize) -> usize {
    let graphemes: Vec<_> = text.graphemes(true).collect();
    let mut position = cursor.min(graphemes.len());
    while position > 0 && !is_word_grapheme(graphemes[position - 1]) {
        position -= 1;
    }
    while position > 0 && is_word_grapheme(graphemes[position - 1]) {
        position -= 1;
    }
    position
}

pub(super) fn word_forward(text: &str, cursor: usize) -> usize {
    let graphemes: Vec<_> = text.graphemes(true).collect();
    let mut position = cursor.min(graphemes.len());
    while position < graphemes.len() && !is_word_grapheme(graphemes[position]) {
        position += 1;
    }
    while position < graphemes.len() && is_word_grapheme(graphemes[position]) {
        position += 1;
    }
    position
}

#[cfg(test)]
mod text_editing_tests {
    use super::{
        contains_emoji, display_grapheme, emoji_runs, grapheme_byte_offset, grapheme_count,
        is_emoji_grapheme, word_backward, word_forward, wrap_tokens,
    };

    #[test]
    fn grapheme_offsets_do_not_split_combining_or_emoji_sequences() {
        let text = "a🇮🇳e\u{301}";
        assert_eq!(grapheme_count(text), 3);
        assert_eq!(&text[..grapheme_byte_offset(text, 2)], "a🇮🇳");
    }

    #[test]
    fn word_navigation_skips_punctuation_and_whitespace() {
        let text = "one, two_three!";
        assert_eq!(word_forward(text, 0), 3);
        assert_eq!(word_forward(text, 3), 14);
        assert_eq!(word_backward(text, 14), 5);
    }

    #[test]
    fn emoji_graphemes_are_detected() {
        assert!(is_emoji_grapheme("😀"));
        assert!(is_emoji_grapheme("👩‍💻"));
        assert!(is_emoji_grapheme("❤️"));
        assert!(is_emoji_grapheme("🇮🇳"));
        assert!(!is_emoji_grapheme("a"));
        assert!(!is_emoji_grapheme(" "));
        assert!(!is_emoji_grapheme("é"));
    }

    #[test]
    fn text_presentation_emoji_get_vs16_color_request() {
        assert_eq!(display_grapheme("❤"), "❤️");
        assert_eq!(display_grapheme("☀"), "☀️");
        // Already-qualified, ZWJ sequences and default-emoji bases untouched.
        assert_eq!(display_grapheme("❤️"), "❤️");
        assert_eq!(display_grapheme("👩‍💻"), "👩‍💻");
        assert_eq!(display_grapheme("😀"), "😀");
        assert_eq!(display_grapheme("a"), "a");
    }

    #[test]
    fn emoji_runs_split_and_group() {
        assert_eq!(
            emoji_runs("plain ascii"),
            vec![("plain ascii".to_string(), false)]
        );
        assert_eq!(
            emoji_runs("patched 😀 file ❤.logic"),
            vec![
                ("patched ".to_string(), false),
                ("😀".to_string(), true),
                (" file ".to_string(), false),
                ("❤️".to_string(), true),
                (".logic".to_string(), false),
            ]
        );
        // Consecutive emoji stay in one run.
        assert_eq!(
            emoji_runs("a👩‍💻🇮🇳b"),
            vec![
                ("a".to_string(), false),
                ("👩‍💻🇮🇳".to_string(), true),
                ("b".to_string(), false),
            ]
        );
    }

    #[test]
    fn wrap_tokens_split_at_spaces() {
        assert_eq!(
            wrap_tokens("patched 😀 file one two"),
            vec![
                ("patched ".to_string(), false),
                ("😀".to_string(), true),
                (" ".to_string(), false),
                ("file ".to_string(), false),
                ("one ".to_string(), false),
                ("two".to_string(), false),
            ]
        );
        assert!(!contains_emoji("plain ascii log line"));
        assert!(contains_emoji("done 😀"));
    }

    #[test]
    fn cursor_and_selection_operations() {
        use super::{ActiveField, TextEditState};
        let mut state = TextEditState::default();
        let mut value = "hello world".to_string();
        assert_eq!(state.active_field, Some(ActiveField::Name));

        state.move_cursor(&value, 5, false);
        state.replace_selection(&mut value, "!");
        assert_eq!(value, "hello! world");
        assert_eq!(state.cursor_pos, 6);

        state.backspace(&mut value);
        assert_eq!(value, "hello world");

        state.select_all(&value);
        assert_eq!(state.selected_range(&value), Some(0..11));
        state.delete_word_forward(&mut value);
        assert_eq!(value, "");
        assert_eq!(state.cursor_pos, 0);
    }

    #[test]
    fn sanitize_paste_folds_whitespace_controls() {
        assert_eq!(super::sanitize_paste("a\nb\tc\rd"), "a b c d");
    }
}
