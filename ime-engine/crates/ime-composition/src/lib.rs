//! Shared editable composition. Positions are UTF-8 byte offsets; movement and
//! deletion operate on Unicode scalar characters, independently of language.
use ime_core::Operation;
use unicode_segmentation::UnicodeSegmentation;

/// Number of Unicode scalar values in the requested user-perceived characters.
/// Keep combining marks and emoji sequences together when selecting for deletion.
pub fn character_deletion_count(before: &str, characters: u32) -> usize {
    before
        .graphemes(true)
        .rev()
        .take(characters as usize)
        .map(|grapheme| grapheme.chars().count())
        .sum()
}

/// Number of Unicode scalar values in the requested words before the caret,
/// including their trailing punctuation/whitespace. The host maps to its offsets.
pub fn word_deletion_count(before: &str, words: u32) -> usize {
    if words == 0 {
        return 0;
    }
    let start = before
        .unicode_word_indices()
        .rev()
        .nth(words.saturating_sub(1) as usize)
        .map_or(0, |(offset, _)| offset);
    before[start..].chars().count()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBuffer {
    text: String,
    cursor: usize,
}

impl TextBuffer {
    pub fn as_str(&self) -> &str {
        &self.text
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }
    pub fn after_cursor(&self) -> &str {
        &self.text[self.cursor..]
    }

    pub fn insert(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
    }
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }
    pub fn set(&mut self, text: String) {
        self.cursor = text.len();
        self.text = text;
    }
    pub fn move_by(&mut self, delta: i32) {
        self.cursor = if delta < 0 {
            self.before_cursor()
                .char_indices()
                .rev()
                .nth(delta.unsigned_abs() as usize - 1)
                .map_or(0, |(index, _)| index)
        } else {
            self.after_cursor()
                .char_indices()
                .nth(delta as usize)
                .map_or(self.text.len(), |(index, _)| self.cursor + index)
        };
    }
    pub fn previous(&self) -> Option<&str> {
        let start = self.before_cursor().char_indices().next_back()?.0;
        Some(&self.text[start..self.cursor])
    }
    pub fn replace_previous(&mut self, text: &str) -> bool {
        let Some((start, _)) = self.before_cursor().char_indices().next_back() else {
            return false;
        };
        self.text.replace_range(start..self.cursor, text);
        self.cursor = start + text.len();
        true
    }
    pub fn delete_previous(&mut self) -> bool {
        self.replace_previous("")
    }

    /// A language decoder supplies a consumed prefix ending at a character boundary.
    pub fn consume_prefix(&mut self, bytes: usize) {
        self.text.drain(..bytes);
        self.cursor = self.text.len();
    }
}

impl From<String> for TextBuffer {
    fn from(text: String) -> Self {
        Self {
            cursor: text.len(),
            text,
        }
    }
}

/// Publish the same editor lifecycle for every language, including empty buffers.
pub fn compose(text: String, cursor: usize) -> Vec<Operation> {
    let empty = text.is_empty();
    let mut operations = vec![Operation::Compose { text, cursor }];
    if empty {
        operations.push(Operation::FinishComposition);
    }
    operations
}

pub fn commit(text: String) -> Vec<Operation> {
    vec![Operation::Commit { text }, Operation::FinishComposition]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_deletion_counts_letters_spaces_and_whole_graphemes() {
        assert_eq!(character_deletion_count("one two", 1), 1);
        assert_eq!(character_deletion_count("one two", 4), 4);
        assert_eq!(character_deletion_count("a cafe\u{301}", 1), 2);
        assert_eq!(character_deletion_count("a 😀", 1), 1);
        assert_eq!(character_deletion_count("a 👩🏽‍💻", 1), 4);
        assert_eq!(character_deletion_count("a 🇯🇵", 1), 2);
        assert_eq!(character_deletion_count("日本語", 2), 2);
        assert_eq!(character_deletion_count("a 😀", u32::MAX), 3);
        assert_eq!(character_deletion_count("abc", 0), 0);
        assert_eq!(character_deletion_count("", 5), 0);
    }

    #[test]
    fn word_deletion_includes_trailing_separators_and_preserves_unicode_boundaries() {
        assert_eq!(word_deletion_count("one two!  ", 1), 6);
        assert_eq!(word_deletion_count("one two!  ", 2), 10);
        assert_eq!(word_deletion_count("we can't ", 1), 6);
        assert_eq!(word_deletion_count("a cafe\u{301}", 1), 5);
        assert_eq!(word_deletion_count("a 日本語", 1), 1);
        assert_eq!(word_deletion_count("a 😀", 10), 3);
        assert_eq!(word_deletion_count("abc", 0), 0);
        assert_eq!(word_deletion_count("", 5), 0);
    }

    #[test]
    fn unicode_cursor_and_replacement_share_one_boundary_rule() {
        let mut text = TextBuffer::from("a日本😀z".to_owned());
        text.move_by(-2);
        assert_eq!(text.previous(), Some("本"));
        text.replace_previous("語");
        text.insert("é");
        assert_eq!(text.as_str(), "a日語é😀z");
        assert_eq!(text.cursor(), "a日語é".len());
        assert!(text.delete_previous());
        text.move_by(i32::MIN);
        assert_eq!(text.cursor(), 0);
        assert!(!text.delete_previous());
        text.move_by(i32::MAX);
        assert_eq!(text.cursor(), text.len());
        text.move_by(0);
        assert_eq!(text.cursor(), text.len());
    }
}
