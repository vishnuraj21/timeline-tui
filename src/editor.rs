//! A small text editor and the word wrapping it shares with the table.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::model::clean_text;

/// Splits text into lines of at most `width` columns, breaking at spaces where
/// possible. Lines are half-open ranges of grapheme indexes.
fn wrap_ranges<S: AsRef<str>>(graphemes: &[S], width: usize) -> Vec<(usize, usize)> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let (mut start, mut used, mut after_space) = (0, 0, None);
    let mut i = 0;
    while i < graphemes.len() {
        let grapheme = graphemes[i].as_ref();
        if grapheme == "\n" {
            lines.push((start, i));
            (start, used, after_space) = (i + 1, 0, None);
            i += 1;
            continue;
        }
        let columns = if grapheme.len() == 1 { 1 } else { grapheme.width() };
        // A space at the end of a full line hangs past the edge instead of wrapping.
        if used + columns > width && grapheme != " " && i > start {
            let split = after_space.unwrap_or(i);
            lines.push((start, split));
            (start, used, after_space) = (split, 0, None);
            i = split;
            continue;
        }
        used += columns;
        i += 1;
        if grapheme == " " {
            after_space = Some(i);
        }
    }
    lines.push((start, graphemes.len()));
    lines
}

fn split(text: &str) -> Vec<String> {
    graphemes(text).into_iter().map(str::to_string).collect()
}

/// The characters as people see them, such as an emoji made of several code points.
fn graphemes(text: &str) -> Vec<&str> {
    // Finding them is slow, and in plain text each byte is one.
    if text.is_ascii() && !text.contains('\r') {
        text.split_inclusive(|_| true).collect()
    } else {
        text.graphemes(true).collect()
    }
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let graphemes = graphemes(text);
    wrap_ranges(&graphemes, width)
        .into_iter()
        .map(|(start, end)| graphemes[start..end].concat())
        .collect()
}

/// How many lines `wrap` gives. Runs for every day on each key press, so the usual
/// short text is answered without looking at its characters one by one.
pub fn line_count(text: &str, width: usize) -> usize {
    if text.len() <= width && text.is_ascii() && !text.contains('\n') {
        return 1;
    }
    let graphemes = graphemes(text);
    wrap_ranges(&graphemes, width).len()
}

#[derive(Clone, Debug, Default)]
pub struct Editor {
    graphemes: Vec<String>,
    cursor: usize,
}

impl Editor {
    /// Starts with the cursor at the end.
    pub fn new(text: &str) -> Self {
        let graphemes = split(&clean_text(text));
        Self { cursor: graphemes.len(), graphemes }
    }

    pub fn at_start(text: &str) -> Self {
        Self { cursor: 0, ..Self::new(text) }
    }

    pub fn text(&self) -> String {
        self.graphemes.concat()
    }

    pub fn insert(&mut self, text: &str) {
        let before = self.graphemes[..self.cursor].concat() + &clean_text(text);
        let after = self.graphemes[self.cursor..].concat();
        // Split again as a whole, since typed marks can combine with the letter before.
        self.cursor = split(&before).len();
        self.graphemes = split(&(before + &after));
        self.cursor = self.cursor.min(self.graphemes.len());
    }

    /// The cursor's line and column when wrapped to `width`.
    pub fn position(&self, width: usize) -> (usize, usize) {
        let lines = wrap_ranges(&self.graphemes, width);
        let line = lines.iter().rposition(|(start, _)| *start <= self.cursor).unwrap_or(0);
        let column = self.graphemes[lines[line].0..self.cursor].concat().width();
        (line, column.min(width))
    }

    /// Moves up or down one wrapped line. Returns false at the edge.
    pub fn move_line(&mut self, down: bool, width: usize) -> bool {
        let lines = wrap_ranges(&self.graphemes, width);
        let (line, column) = self.position(width);
        let target = if down { Some(line + 1) } else { line.checked_sub(1) };
        let Some(&(start, end)) = target.and_then(|target| lines.get(target)) else {
            return false;
        };
        // At a soft wrap the line's end is the next line's start, so stop short of it.
        let soft = lines.get(target.unwrap() + 1).is_some_and(|(next, _)| *next == end);
        let limit = if soft { end.saturating_sub(1).max(start) } else { end };
        let mut used = 0;
        self.cursor = start;
        while self.cursor < limit {
            used += self.graphemes[self.cursor].width();
            if used > column {
                break;
            }
            self.cursor += 1;
        }
        true
    }

    fn word_left(&self) -> usize {
        let mut i = self.cursor;
        while i > 0 && self.graphemes[i - 1].trim().is_empty() {
            i -= 1;
        }
        while i > 0 && !self.graphemes[i - 1].trim().is_empty() {
            i -= 1;
        }
        i
    }

    fn word_right(&self) -> usize {
        let mut i = self.cursor;
        while i < self.graphemes.len() && self.graphemes[i].trim().is_empty() {
            i += 1;
        }
        while i < self.graphemes.len() && !self.graphemes[i].trim().is_empty() {
            i += 1;
        }
        i
    }

    fn line_start(&self) -> usize {
        let before = &self.graphemes[..self.cursor];
        before.iter().rposition(|g| g == "\n").map_or(0, |i| i + 1)
    }

    fn line_end(&self) -> usize {
        let after = &self.graphemes[self.cursor..];
        after.iter().position(|g| g == "\n").map_or(self.graphemes.len(), |i| self.cursor + i)
    }

    fn delete_back_to(&mut self, start: usize) {
        self.graphemes.drain(start..self.cursor);
        self.cursor = start;
    }

    /// Handles typing, deleting and moving within a line. Returns whether the key was used.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('a') if ctrl => self.cursor = self.line_start(),
            KeyCode::Char('e') if ctrl => self.cursor = self.line_end(),
            KeyCode::Char('u') if ctrl => self.delete_back_to(self.line_start()),
            KeyCode::Char('w') if ctrl => self.delete_back_to(self.word_left()),
            // Terminals send Option+arrow as Alt+b and Alt+f.
            KeyCode::Char('b') if alt => self.cursor = self.word_left(),
            KeyCode::Char('f') if alt => self.cursor = self.word_right(),
            KeyCode::Left if ctrl || alt => self.cursor = self.word_left(),
            KeyCode::Right if ctrl || alt => self.cursor = self.word_right(),
            KeyCode::Backspace if ctrl || alt => self.delete_back_to(self.word_left()),
            KeyCode::Char(c) if !ctrl && !alt => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace if self.cursor > 0 => self.delete_back_to(self.cursor - 1),
            KeyCode::Delete if self.cursor < self.graphemes.len() => {
                self.graphemes.remove(self.cursor);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.graphemes.len()),
            KeyCode::Home => self.cursor = self.line_start(),
            KeyCode::End => self.cursor = self.line_end(),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_at_words_and_keeps_every_line() {
        assert_eq!(wrap("one two three", 7), ["one two ", "three"]);
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap("a\n\nb\n", 5), ["a", "", "b", ""]);
        assert_eq!(wrap("", 5), [""]);
        assert_eq!(wrap("日本語", 4), ["日本", "語"]);
        for text in ["", "one", "one two three", "abcdefgh", "a\n\nb\n", "日本語", "é e "] {
            for width in 1..10 {
                assert_eq!(line_count(text, width), wrap(text, width).len(), "{text:?} {width}");
            }
        }
    }

    #[test]
    fn moves_through_wrapped_lines() {
        let mut editor = Editor::at_start("one two three\nx");
        assert_eq!(editor.position(7), (0, 0));
        assert!(editor.move_line(true, 7));
        assert_eq!(editor.position(7), (1, 0));
        assert!(editor.move_line(true, 7));
        assert!(!editor.move_line(true, 7));
        assert!(editor.move_line(false, 7) && editor.move_line(false, 7));
        assert!(!editor.move_line(false, 7));
    }

    #[test]
    fn edits_whole_characters() {
        let mut editor = Editor::new("héllo wörld");
        editor.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(editor.text(), "héllo ");
        editor.insert("👩‍💻\u{1b}[31m\r\n");
        editor.handle_key(KeyCode::Backspace.into());
        assert_eq!(editor.text(), "héllo 👩‍💻[31m");
    }
}
