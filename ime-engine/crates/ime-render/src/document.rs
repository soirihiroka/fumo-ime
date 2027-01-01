//! Native clipboard document. Android supplies InputConnection operations in
//! UTF-16; text storage, composing ranges, selection and layout stay in Rust.
use std::sync::{Arc, Mutex, Weak};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DocumentSelection {
    pub selection_start: u32,
    pub selection_end: u32,
    pub composing_start: i32,
    pub composing_end: i32,
    pub utf16_length: u32,
    pub revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DocumentSnapshot {
    pub text: String,
    pub selection: DocumentSelection,
    pub focused: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DocumentSurrounding {
    pub text: String,
    pub selection_start: u32,
    pub selection_end: u32,
    pub offset: u32,
}
#[uniffi::export(callback_interface)]
pub trait DocumentListener: Send + Sync {
    fn selection_changed(&self, selection: DocumentSelection);
}
pub trait DocumentObserver: Send + Sync {
    fn changed(&self, selection: DocumentSelection);
}
struct State {
    text: String,
    start: u32,
    end: u32,
    composing: Option<(u32, u32)>,
    revision: u64,
    focused: bool,
}
impl State {
    fn selection(&self) -> DocumentSelection {
        let (composing_start, composing_end) = self
            .composing
            .map_or((-1, -1), |(a, b)| (a as i32, b as i32));
        DocumentSelection {
            selection_start: self.start,
            selection_end: self.end,
            composing_start,
            composing_end,
            utf16_length: units(&self.text),
            revision: self.revision,
        }
    }
    fn range(&self) -> (u32, u32) {
        (self.start.min(self.end), self.start.max(self.end))
    }
    fn replace(&mut self, text: &str, cursor: i32, composing: bool) {
        let (a, b) = self.composing.unwrap_or_else(|| self.range());
        let start = byte_at(&self.text, a, false);
        let end = byte_at(&self.text, b, true);
        let a = units(&self.text[..start]);
        self.text.replace_range(start..end, text);
        let inserted = units(text);
        self.composing = if composing && inserted > 0 {
            Some((a, a + inserted))
        } else {
            None
        };
        let position = if cursor > 0 {
            a as i64 + inserted as i64 + cursor as i64 - 1
        } else {
            a as i64 + cursor as i64
        };
        let position = boundary(
            &self.text,
            position.clamp(0, units(&self.text) as i64) as u32,
            false,
        );
        self.start = position;
        self.end = position;
    }
    fn delete_range(&mut self, start: u32, end: u32) {
        let a = boundary(&self.text, start, false);
        let b = boundary(&self.text, end, true);
        if b <= a {
            return;
        }
        self.text.replace_range(
            byte_at(&self.text, a, false)..byte_at(&self.text, b, true),
            "",
        );
        let adjust = |position: u32| {
            if position <= a {
                position
            } else if position >= b {
                position - (b - a)
            } else {
                a
            }
        };
        self.start = adjust(self.start);
        self.end = adjust(self.end);
        self.composing = self
            .composing
            .map(|(c, d)| (adjust(c), adjust(d)))
            .filter(|(c, d)| c < d);
    }
}
#[derive(uniffi::Object)]
pub struct Document {
    state: Mutex<State>,
    listener: Mutex<Option<Arc<dyn DocumentListener>>>,
    observers: Mutex<Vec<Weak<dyn DocumentObserver>>>,
}
#[uniffi::export]
impl Document {
    #[uniffi::constructor]
    pub fn new(text: String) -> Arc<Self> {
        let end = units(&text);
        Arc::new(Self {
            state: Mutex::new(State {
                text,
                start: end,
                end,
                composing: None,
                revision: 1,
                focused: true,
            }),
            listener: Mutex::new(None),
            observers: Mutex::new(Vec::new()),
        })
    }
    pub fn set_listener(&self, listener: Option<Box<dyn DocumentListener>>) {
        *self.listener.lock().unwrap() = listener.map(Arc::from);
    }
    pub fn selection(&self) -> DocumentSelection {
        self.state.lock().unwrap().selection()
    }
    pub fn snapshot(&self) -> DocumentSnapshot {
        let state = self.state.lock().unwrap();
        DocumentSnapshot {
            text: state.text.clone(),
            selection: state.selection(),
            focused: state.focused,
        }
    }
    pub fn commit_text(&self, text: String, new_cursor_position: i32) -> DocumentSelection {
        self.mutate(|s| s.replace(&text, new_cursor_position, false))
    }
    pub fn set_composing_text(&self, text: String, new_cursor_position: i32) -> DocumentSelection {
        self.mutate(|s| s.replace(&text, new_cursor_position, true))
    }
    pub fn set_composing_region(&self, start: i32, end: i32) -> DocumentSelection {
        self.mutate(|s| {
            let a = boundary(&s.text, start.min(end).max(0) as u32, false);
            let b = boundary(&s.text, start.max(end).max(0) as u32, true);
            s.composing = if a < b { Some((a, b)) } else { None };
        })
    }
    pub fn finish_composition(&self) -> DocumentSelection {
        self.mutate(|s| s.composing = None)
    }
    pub fn set_selection(&self, start: i32, end: i32) -> DocumentSelection {
        self.mutate(|s| {
            s.start = boundary(&s.text, start.max(0) as u32, false);
            s.end = boundary(&s.text, end.max(0) as u32, false);
        })
    }
    pub fn set_focused(&self, focused: bool) -> DocumentSelection {
        self.mutate(|s| s.focused = focused)
    }
    pub fn delete_surrounding_text(&self, before: u32, after: u32) -> DocumentSelection {
        self.mutate(|s| {
            let (mut a, mut b) = s.range();
            // Like BaseInputConnection, composing text is protected from the
            // surrounding deletions; the selection/composing spans shift with it.
            if let Some((c, d)) = s.composing {
                a = a.min(c);
                b = b.max(d);
            }
            s.delete_range(b, b.saturating_add(after));
            s.delete_range(a.saturating_sub(before), a);
        })
    }
    pub fn delete_surrounding_codepoints(&self, before: u32, after: u32) -> DocumentSelection {
        self.mutate(|s| {
            let (mut a, mut b) = s.range();
            if let Some((c, d)) = s.composing {
                a = a.min(c);
                b = b.max(d);
            }
            let start_byte = byte_at(&s.text, a, false);
            let end_byte = byte_at(&s.text, b, true);
            let remove_before = s.text[..start_byte]
                .chars()
                .rev()
                .take(before as usize)
                .map(|c| c.len_utf16() as u32)
                .sum::<u32>();
            let remove_after = s.text[end_byte..]
                .chars()
                .take(after as usize)
                .map(|c| c.len_utf16() as u32)
                .sum::<u32>();
            s.delete_range(b, b.saturating_add(remove_after));
            s.delete_range(a.saturating_sub(remove_before), a);
        })
    }
    pub fn text_before_cursor(&self, max_units: u32) -> String {
        let s = self.state.lock().unwrap();
        let (a, _) = s.range();
        slice(&s.text, a.saturating_sub(max_units), a, false)
    }
    pub fn text_after_cursor(&self, max_units: u32) -> String {
        let s = self.state.lock().unwrap();
        let (_, b) = s.range();
        slice(&s.text, b, b.saturating_add(max_units), false)
    }
    pub fn selected_text(&self) -> String {
        let s = self.state.lock().unwrap();
        let (a, b) = s.range();
        slice(&s.text, a, b, true)
    }
    pub fn surrounding_text(&self, before: u32, after: u32) -> DocumentSurrounding {
        let s = self.state.lock().unwrap();
        let (a, b) = s.range();
        let start = boundary(&s.text, a.saturating_sub(before), true);
        let end = boundary(&s.text, b.saturating_add(after), false);
        DocumentSurrounding {
            text: slice(&s.text, start, end, true),
            selection_start: s.start - start,
            selection_end: s.end - start,
            offset: start,
        }
    }
    pub fn move_cursor(&self, delta: i32, extend: bool) -> DocumentSelection {
        self.mutate(|s| {
            let at = byte_at(&s.text, s.end, false);
            let offset = if delta < 0 {
                -s.text[..at]
                    .chars()
                    .rev()
                    .take(delta.unsigned_abs() as usize)
                    .map(|c| c.len_utf16() as i64)
                    .sum::<i64>()
            } else {
                s.text[at..]
                    .chars()
                    .take(delta as usize)
                    .map(|c| c.len_utf16() as i64)
                    .sum::<i64>()
            };
            let position = (s.end as i64 + offset).clamp(0, units(&s.text) as i64) as u32;
            if !extend {
                s.start = position;
            }
            s.end = position;
        })
    }
    pub fn select_all(&self) -> DocumentSelection {
        self.mutate(|s| {
            s.start = 0;
            s.end = units(&s.text);
        })
    }
    pub fn replace_selection(&self, text: String) -> DocumentSelection {
        self.mutate(|s| {
            s.composing = None;
            s.replace(&text, 1, false);
        })
    }
    pub fn select_word(&self, position: u32) -> DocumentSelection {
        self.mutate(|s| {
            let at = byte_at(&s.text, position, false);
            let word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '_');
            let start = s.text[..at]
                .char_indices()
                .rev()
                .take_while(|(_, c)| word(*c))
                .last()
                .map_or(at, |(i, _)| i);
            let end = s.text[at..]
                .char_indices()
                .take_while(|(_, c)| word(*c))
                .last()
                .map_or(at, |(i, c)| at + i + c.len_utf8());
            s.start = units(&s.text[..start]);
            s.end = units(&s.text[..end]);
            s.composing = None;
        })
    }
}
impl Document {
    pub(crate) fn is_focused(&self) -> bool {
        self.state.lock().unwrap().focused
    }
    fn mutate(&self, edit: impl FnOnce(&mut State)) -> DocumentSelection {
        let selection = {
            let mut state = self.state.lock().unwrap();
            edit(&mut state);
            state.revision += 1;
            state.selection()
        };
        let observers: Vec<_> = {
            let mut list = self.observers.lock().unwrap();
            list.retain(|o| o.strong_count() > 0);
            list.iter().filter_map(Weak::upgrade).collect()
        };
        for observer in observers {
            observer.changed(selection.clone());
        }
        // The platform listener can synchronously query the document: no state
        // lock is held across either a Rust observer or an Android callback.
        let listener = self.listener.lock().unwrap().clone();
        if let Some(listener) = listener {
            listener.selection_changed(selection.clone());
        }
        selection
    }
    pub fn observe(&self, observer: Arc<dyn DocumentObserver>) {
        self.observers
            .lock()
            .unwrap()
            .push(Arc::downgrade(&observer));
    }
}
fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}
fn byte_at(text: &str, position: u32, ceil: bool) -> usize {
    let mut count = 0;
    for (byte, c) in text.char_indices() {
        let next = count + c.len_utf16() as u32;
        if position <= count {
            return byte;
        }
        if position < next {
            return if ceil { byte + c.len_utf8() } else { byte };
        }
        count = next;
    }
    text.len()
}
fn boundary(text: &str, position: u32, ceil: bool) -> u32 {
    units(&text[..byte_at(text, position, ceil)])
}
fn slice(text: &str, start: u32, end: u32, expand: bool) -> String {
    let a = byte_at(text, start, !expand);
    let b = byte_at(text, end, expand);
    if a > b {
        String::new()
    } else {
        text[a..b].to_owned()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DocumentGlyph {
    pub start: u32,
    pub end: u32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub rtl: bool,
}
#[derive(Clone, Debug)]
pub struct DocumentHitMap {
    pub glyphs: Arc<Vec<DocumentGlyph>>,
    pub origin_x: f32,
    pub origin_y: f32,
    pub field: ime_layout::Bounds,
    pub caret: ime_layout::Bounds,
    pub content_height: f32,
    pub scroll: f32,
}
impl Default for DocumentHitMap {
    fn default() -> Self {
        let zero = ime_layout::Bounds {
            left: 0.,
            top: 0.,
            right: 0.,
            bottom: 0.,
        };
        Self {
            glyphs: Arc::new(Vec::new()),
            origin_x: 0.,
            origin_y: 0.,
            field: zero,
            caret: zero,
            content_height: 0.,
            scroll: 0.,
        }
    }
}
impl DocumentHitMap {
    pub fn hit(&self, x: f32, y: f32) -> u32 {
        let x = x - self.origin_x;
        let y = y - self.origin_y;
        let distance = |glyph: &DocumentGlyph| {
            let dy = if y < glyph.top {
                glyph.top - y
            } else if y > glyph.bottom {
                y - glyph.bottom
            } else {
                0.
            };
            let dx = if x < glyph.left {
                glyph.left - x
            } else if x > glyph.right {
                x - glyph.right
            } else {
                0.
            };
            (dy, dx)
        };
        let Some(g) = self.glyphs.iter().min_by(|a, b| {
            let a = distance(a);
            let b = distance(b);
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        }) else {
            return 0;
        };
        if (x < (g.left + g.right) / 2.) != g.rtl {
            g.start
        } else {
            g.end
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observers_can_query_document_without_holding_the_edit_lock() {
        struct Observer {
            document: Weak<Document>,
            revisions: Mutex<Vec<u64>>,
        }
        impl DocumentObserver for Observer {
            fn changed(&self, selection: DocumentSelection) {
                let d = self.document.upgrade().unwrap();
                assert_eq!(d.snapshot().selection.revision, selection.revision);
                self.revisions.lock().unwrap().push(selection.revision);
            }
        }
        let d = Document::new(String::new());
        let observer = Arc::new(Observer {
            document: Arc::downgrade(&d),
            revisions: Mutex::new(Vec::new()),
        });
        d.observe(observer.clone());
        d.set_composing_text("に".into(), 1);
        d.commit_text("日本".into(), 1);
        assert_eq!(*observer.revisions.lock().unwrap(), vec![2, 3]);
    }
    #[test]
    fn native_cursor_steps_skip_entire_surrogate_pairs() {
        let d = Document::new("a😀界".into());
        d.set_selection(1, 1);
        d.move_cursor(1, false);
        assert_eq!(d.selection().selection_start, 3);
        d.move_cursor(-1, false);
        assert_eq!(d.selection().selection_start, 1);
        d.move_cursor(2, true);
        assert_eq!(d.selected_text(), "😀界");
    }
    #[test]
    fn composing_replaces_the_previous_region_and_commit_retires_it() {
        let d = Document::new("prefix ".into());
        d.set_composing_text("にほん".into(), 1);
        assert_eq!(d.selection().composing_start, 7);
        d.set_composing_text("日本".into(), 1);
        assert_eq!(d.snapshot().text, "prefix 日本");
        d.commit_text("日本語".into(), 1);
        assert_eq!(d.snapshot().text, "prefix 日本語");
        assert_eq!(d.selection().composing_start, -1);
    }
    #[test]
    fn cursor_positions_follow_android_relative_insert_semantics() {
        let d = Document::new("ab".into());
        d.set_selection(1, 1);
        d.commit_text("XYZ".into(), 0);
        assert_eq!(d.snapshot().text, "aXYZb");
        assert_eq!(d.selection().selection_start, 1);
        d.set_selection(1, 4);
        d.commit_text("界".into(), 1);
        assert_eq!(d.selection().selection_start, 2);
        d.commit_text("A".into(), -1);
        assert_eq!(d.selection().selection_start, 1);
    }
    #[test]
    fn surrogate_pairs_are_never_split_and_codepoint_deletion_is_scalar_based() {
        let d = Document::new("a😀界b".into());
        d.set_selection(3, 3);
        d.delete_surrounding_codepoints(1, 1);
        assert_eq!(d.snapshot().text, "ab");
        assert_eq!(d.selection().selection_start, 1);
        let d = Document::new("😀".into());
        d.set_selection(1, 1);
        assert_eq!(d.selection().selection_start, 0);
        d.set_selection(2, 2);
        d.delete_surrounding_text(1, 0);
        assert_eq!(d.snapshot().text, "");
    }
    #[test]
    fn surrounding_deletion_keeps_selection_and_composition_and_shifts_offsets() {
        let d = Document::new("abc日本xyz".into());
        d.set_selection(4, 4);
        d.set_composing_region(3, 5);
        d.delete_surrounding_text(2, 2);
        let s = d.snapshot();
        assert_eq!(s.text, "a日本z");
        assert_eq!(
            (s.selection.composing_start, s.selection.composing_end),
            (1, 3)
        );
        assert_eq!(s.selection.selection_start, 2);
    }
    #[test]
    fn context_queries_keep_utf16_offsets_for_multilingual_selections() {
        let d = Document::new("a😀日本z".into());
        d.set_selection(3, 5);
        assert_eq!(d.selected_text(), "日本");
        assert_eq!(d.text_before_cursor(1), "");
        assert_eq!(d.text_before_cursor(2), "😀");
        assert_eq!(d.text_after_cursor(2), "z");
        let s = d.surrounding_text(2, 1);
        assert_eq!(s.text, "😀日本z");
        assert_eq!((s.selection_start, s.selection_end, s.offset), (2, 4, 1));
    }
    #[test]
    fn hit_testing_chooses_the_visual_line_before_horizontal_distance_and_handles_rtl() {
        let mut map = DocumentHitMap {
            origin_x: 10.,
            origin_y: 20.,
            glyphs: Arc::new(vec![
                DocumentGlyph {
                    start: 0,
                    end: 1,
                    left: 0.,
                    top: 0.,
                    right: 20.,
                    bottom: 20.,
                    rtl: false,
                },
                DocumentGlyph {
                    start: 2,
                    end: 3,
                    left: 0.,
                    top: 30.,
                    right: 500.,
                    bottom: 50.,
                    rtl: false,
                },
            ]),
            ..Default::default()
        };
        assert_eq!(map.hit(510., 30.), 1);
        map.glyphs = Arc::new(vec![DocumentGlyph {
            start: 0,
            end: 1,
            left: 0.,
            top: 0.,
            right: 20.,
            bottom: 20.,
            rtl: true,
        }]);
        assert_eq!(map.hit(11., 30.), 1);
        assert_eq!(map.hit(29., 30.), 0);
    }
    #[test]
    fn word_selection_and_paste_replace_the_native_selection() {
        let d = Document::new("hola niño world".into());
        d.select_word(7);
        assert_eq!(d.selected_text(), "niño");
        d.replace_selection("日本語".into());
        assert_eq!(d.snapshot().text, "hola 日本語 world");
        d.select_all();
        d.replace_selection("مرحبا\n世界".into());
        assert_eq!(d.snapshot().text, "مرحبا\n世界");
    }
}
