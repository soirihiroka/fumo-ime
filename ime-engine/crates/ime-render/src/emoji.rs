//! Native emoji picker lifetime and query document. Android only owns the host
//! InputConnection; query edits can never produce host editor operations.
use crate::{Document, SurfaceConfiguration, SurfaceEmoji};
use ime_core::{EngineSettings, Language, Operation, Session, Update};
use ime_emoji::Category;
use ime_engine::{ImeEngine, Request, Response, SharedInputEngine};
use std::sync::{Arc, Mutex};

pub const CATEGORIES: [(&str, &str, &str); 10] = [
    ("RECENT", "Recently used", "schedule"),
    ("SMILEYS", "Smileys and emotions", "sentiment_satisfied"),
    ("PEOPLE", "People", "emoji_people"),
    ("ANIMALS", "Animals and nature", "pets"),
    ("FOOD", "Food and drink", "local_cafe"),
    ("TRAVEL", "Travel and places", "location_city"),
    ("ACTIVITIES", "Activities", "sports_soccer"),
    ("OBJECTS", "Objects", "emoji_objects"),
    ("SYMBOLS", "Symbols", "favorite"),
    ("FLAGS", "Flags", "flag"),
];
fn category(name: &str) -> Category {
    match name {
        "RECENT" => Category::Recent,
        "PEOPLE" => Category::People,
        "ANIMALS" => Category::Animals,
        "FOOD" => Category::Food,
        "TRAVEL" => Category::Travel,
        "ACTIVITIES" => Category::Activities,
        "OBJECTS" => Category::Objects,
        "SYMBOLS" => Category::Symbols,
        "FLAGS" => Category::Flags,
        _ => Category::Smileys,
    }
}
#[derive(Clone)]
pub struct PickerSection {
    pub category: String,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Default)]
pub struct PickerView {
    pub faces: bool,
    pub searching: bool,
    pub page: Option<ime_layout::Page>,
    pub shift: u32,
    pub query: String,
    pub query_cursor: u32,
    pub category: String,
    pub items: Arc<Vec<SurfaceEmoji>>,
    pub sections: Arc<Vec<PickerSection>>,
    pub update: Arc<Update>,
    pub error: Option<String>,
}
struct Picker {
    view: PickerView,
    open: bool,
    last_shift: Option<u64>,
    host: Option<Arc<SharedInputEngine>>,
    query_engine: Option<ImeEngine>,
    document: Arc<Document>,
    profile: Option<(ime_core::Locale, ime_layout::Arrangement)>,
}
impl Default for Picker {
    fn default() -> Self {
        Self {
            view: PickerView {
                category: "SMILEYS".into(),
                ..Default::default()
            },
            open: false,
            last_shift: None,
            host: None,
            query_engine: None,
            document: Document::new(String::new()),
            profile: None,
        }
    }
}
/// This object outlives a GPU surface, keeping search intact through renderer
/// recovery. It has no Android callbacks and no persisted query history.
#[derive(uniffi::Object, Default)]
pub struct EmojiPicker {
    state: Mutex<Picker>,
}
#[uniffi::export]
impl EmojiPicker {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }
}
pub(crate) fn quick_entries(recents: Vec<ime_emoji::Emoji>) -> Arc<Vec<SurfaceEmoji>> {
    Arc::new(
        ime_emoji::quick_access(recents)
            .into_iter()
            .map(|entry| SurfaceEmoji {
                text: entry.text,
                name: entry.name,
                variants: entry.variants,
            })
            .collect(),
    )
}

impl EmojiPicker {
    pub fn quick_access(&self, personalized: bool) -> Arc<Vec<SurfaceEmoji>> {
        let host = self.state.lock().unwrap().host.clone();
        let recents = if personalized
            && let Some(host) = host
            && let Ok(Response::Emoji(entries)) = host.request(Request::Emoji {
                category: Category::Recent,
                query: String::new(),
            }) {
            entries
        } else {
            Vec::new()
        };
        quick_entries(recents)
    }
    pub fn searching(&self) -> bool {
        self.state.lock().unwrap().view.searching
    }
    pub fn view(&self) -> PickerView {
        let p = self.state.lock().unwrap();
        let mut view = p.view.clone();
        view.query_cursor = p.document.selection().selection_end;
        view
    }
    pub fn attach(&self, host: Arc<SharedInputEngine>) {
        let mut p = self.state.lock().unwrap();
        p.host = Some(host);
        if p.open {
            p.refresh();
        }
    }
    pub fn open(&self) {
        let mut p = self.state.lock().unwrap();
        if !p.open {
            p.open = true;
            p.refresh();
        }
    }
    pub fn close(&self) {
        let mut p = self.state.lock().unwrap();
        p.open = false;
        p.view.faces = false;
        p.clear();
        p.view.searching = false;
    }
    pub fn show_faces(&self, enabled: bool) {
        let mut p = self.state.lock().unwrap();
        p.clear();
        p.view.searching = false;
        p.view.faces = enabled;
        p.view.category = if enabled { "Classic" } else { "RECENT" }.into();
        if enabled {
            let mut items = Vec::new();
            let mut sections = Vec::new();
            for group in ime_emoji::faces::groups() {
                let start = items.len();
                items.extend(group.entries.iter().map(|text| SurfaceEmoji {
                    name: text.clone(),
                    text: text.clone(),
                    variants: Vec::new(),
                }));
                sections.push(PickerSection {
                    category: group.title.into(),
                    start,
                    end: items.len(),
                });
            }
            p.view.items = Arc::new(items);
            p.view.sections = Arc::new(sections);
        } else {
            p.refresh();
        }
    }
    pub fn refresh(&self) {
        self.state.lock().unwrap().refresh();
    }
    pub fn search(&self, config: &SurfaceConfiguration) {
        let mut p = self.state.lock().unwrap();
        p.view.searching = true;
        if let Err(error) = p.prepare(config) {
            p.view.error = Some(error.to_string());
        }
        p.refresh();
    }
    pub fn browse(&self) {
        let mut p = self.state.lock().unwrap();
        p.finish();
        p.view.searching = false;
        p.refresh();
    }
    pub fn clear(&self) {
        let mut p = self.state.lock().unwrap();
        p.clear();
        p.refresh();
    }
    pub fn request(&self, request: Request) {
        let mut p = self.state.lock().unwrap();
        let previous = p.view.query.clone();
        let consume_shift = matches!(&request,Request::Input{action:ime_core::Action::Text{text,..}} if !text.is_empty())
            || matches!(&request,Request::Input{action:ime_core::Action::Swipe{strokes}} if strokes.iter().any(|s|s.finished));
        let result = p
            .query_engine
            .as_mut()
            .map(|engine| engine.request(request));
        match result {
            Some(Ok(Response::Update(update))) => {
                p.apply(update);
                if consume_shift && p.view.shift == 1 {
                    p.view.shift = 0;
                    p.last_shift = None;
                }
            }
            Some(Err(error)) => p.view.error = Some(error.to_string()),
            _ => {}
        }
        if p.view.query != previous {
            p.refresh();
        }
    }
    pub fn visible_category(&self, name: &str) -> bool {
        let mut p = self.state.lock().unwrap();
        if p.view.category == name {
            return false;
        }
        p.view.category = name.into();
        true
    }
    pub fn keyboard_control(&self, action: &ime_layout::LayoutAction, now: u64) {
        let mut p = self.state.lock().unwrap();
        match action {
            ime_layout::LayoutAction::Page(page) => p.view.page = Some(*page),
            ime_layout::LayoutAction::Shift => {
                p.view.shift = match p.view.shift {
                    0 => 1,
                    1 if p.last_shift.is_some_and(|at| now.saturating_sub(at) <= 400) => 2,
                    _ => 0,
                };
                p.last_shift = if p.view.shift == 1 { Some(now) } else { None };
            }
            ime_layout::LayoutAction::CapsLock => p.view.shift = 2,
            _ => {}
        }
    }
    pub fn move_cursor(&self, delta: i32) {
        let mut p = self.state.lock().unwrap();
        p.document.move_cursor(delta, false);
        let surrounding = p.document.surrounding_text(u32::MAX, u32::MAX);
        let at = surrounding.selection_end as usize;
        // Document offsets are UTF-16. Split only at the actual native caret.
        let before =
            String::from_utf16_lossy(&surrounding.text.encode_utf16().take(at).collect::<Vec<_>>());
        let after =
            String::from_utf16_lossy(&surrounding.text.encode_utf16().skip(at).collect::<Vec<_>>());
        if let Some(engine) = p.query_engine.as_mut()
            && let Ok(Response::Update(update)) =
                engine.request(Request::SelectionChanged { before, after })
        {
            p.apply(update);
        }
    }
}
impl Picker {
    fn prepare(&mut self, config: &SurfaceConfiguration) -> Result<(), ime_engine::Error> {
        let profile = (config.request.locale.clone(), config.request.arrangement);
        if self.profile.as_ref() == Some(&profile) {
            return Ok(());
        }
        let language = match profile.0.id.language.as_str() {
            "ja" => Language::Japanese,
            "zh" => Language::Chinese,
            "ko" => Language::Korean,
            _ => Language::Latin,
        };
        let mut engine = ImeEngine::new(None)?;
        engine.request(Request::Configure {
            settings: EngineSettings {
                auto_correction: false,
                personalized_suggestions: false,
                double_space_period: false,
                auto_space_after_candidate: false,
                auto_space_between_swipes: false,
                ..Default::default()
            },
        })?;
        engine.request(Request::InputScheme {
            language,
            scheme: profile.1.input_scheme().into(),
        })?;
        let Response::Update(update) = engine.request(Request::Start {
            language,
            session: Session {
                generation: -1,
                locale: profile.0.clone(),
                private_mode: true,
                allow_auto_correction: false,
                allow_auto_space: false,
                surrounding_before: self.view.query.clone(),
                ..Default::default()
            },
        })?
        else {
            unreachable!()
        };
        self.query_engine = Some(engine);
        self.profile = Some(profile);
        self.view.update = Arc::new(update);
        Ok(())
    }
    fn apply(&mut self, update: Update) {
        for operation in &update.operations {
            match operation {
                Operation::Compose { text, cursor, .. } => {
                    self.document.set_composing_text(text.clone(), 1);
                    let prefix = &text[..(*cursor).min(text.len())];
                    let end = self.document.selection().selection_end;
                    let position = end.saturating_sub(text.encode_utf16().count() as u32)
                        + prefix.encode_utf16().count() as u32;
                    self.document
                        .set_selection(position as i32, position as i32);
                }
                Operation::Commit { text } => {
                    self.document.commit_text(text.clone(), 1);
                }
                Operation::FinishComposition => {
                    self.document.finish_composition();
                }
                Operation::DeleteSurrounding { before, after } => {
                    self.document
                        .delete_surrounding_codepoints(*before as u32, *after as u32);
                }
                Operation::MoveCursor { delta } => {
                    self.document.move_cursor(*delta, false);
                }
                Operation::PerformEnter => {
                    self.view.searching = false;
                }
            }
        }
        self.view.query = self.document.snapshot().text;
        self.view.update = Arc::new(update);
        self.view.error = None;
    }
    fn finish(&mut self) {
        if let Some(engine) = self.query_engine.as_mut()
            && let Ok(Response::Update(update)) = engine.request(Request::Finish)
        {
            self.apply(update);
        }
    }
    fn clear(&mut self) {
        self.query_engine = None;
        self.profile = None;
        self.document.select_all();
        self.document.replace_selection(String::new());
        self.view.page = None;
        self.view.shift = 0;
        self.last_shift = None;
        self.view.query.clear();
        self.view.update = Arc::new(Update::default());
        self.view.error = None;
    }
    fn refresh(&mut self) {
        if self.view.faces {
            return;
        }
        let Some(host) = &self.host else {
            return;
        };
        let mut items = Vec::new();
        let mut sections = Vec::new();
        let quick = self.view.searching && self.view.query.is_empty();
        let categories = if quick {
            vec!["RECENT"]
        } else if self.view.query.is_empty() {
            CATEGORIES
                .iter()
                .map(|(name, _, _)| *name)
                .collect::<Vec<_>>()
        } else {
            vec!["RESULTS"]
        };
        for name in categories {
            match host.request(Request::Emoji {
                category: category(name),
                query: self.view.query.clone(),
            }) {
                Ok(Response::Emoji(found)) => {
                    let found = if quick {
                        ime_emoji::quick_access(found)
                    } else {
                        found
                    };
                    let start = items.len();
                    items.extend(found.into_iter().map(|e| SurfaceEmoji {
                        text: e.text,
                        name: e.name,
                        variants: e.variants,
                    }));
                    sections.push(PickerSection {
                        category: name.into(),
                        start,
                        end: items.len(),
                    });
                }
                Err(error) => {
                    self.view.error = Some(error.to_string());
                    self.view.items = Arc::default();
                    self.view.sections = Arc::default();
                    return;
                }
                _ => {}
            }
        }
        self.view.items = Arc::new(items);
        self.view.sections = Arc::new(sections);
        self.view.error = None;
    }
}

/// Portrait search scrolls by columns. Words and conversions have a
/// separate horizontal viewport. Short displays retain the compact strip.
#[derive(Clone, Copy)]
pub struct SearchGrid {
    pub area: ime_layout::Bounds,
    pub rows: usize,
    pub width: f32,
}
impl SearchGrid {
    pub fn new(frame: crate::FrameLayout, d: f32, cell_width: f32) -> Self {
        use ime_layout::Bounds;
        if frame.search_height > 100. * d {
            let area = Bounds {
                left: 8. * d,
                top: frame.toolbar_top + 10. * d,
                right: frame.width - 8. * d,
                bottom: frame.grid_top - 2. * frame.toolbar_height,
            };
            Self {
                area,
                rows: 2,
                width: cell_width.clamp(44. * d, 64. * d),
            }
        } else {
            Self {
                area: Bounds {
                    left: 0.,
                    top: frame.search_top,
                    right: frame.width,
                    bottom: frame.grid_top,
                },
                rows: 1,
                width: cell_width,
            }
        }
    }
    pub fn cell(&self, index: usize, offset: f32) -> ime_layout::Bounds {
        let height = (self.area.bottom - self.area.top) / self.rows as f32;
        let left = self.area.left + (index / self.rows) as f32 * self.width - offset;
        let top = self.area.top + (index % self.rows) as f32 * height;
        ime_layout::Bounds {
            left,
            top,
            right: left + self.width,
            bottom: top + height,
        }
    }
    pub fn limit(&self, count: usize) -> f32 {
        (count.div_ceil(self.rows) as f32 * self.width - (self.area.right - self.area.left)).max(0.)
    }
}

/// One layout shared by painting, control masks and accessibility. Glyph size
/// is bounded by cell size, including when Android's text scale is very large.
#[derive(Clone, Copy)]
pub struct EmojiLayout {
    pub header: ime_layout::Bounds,
    pub back: ime_layout::Bounds,
    pub search: ime_layout::Bounds,
    pub clear: ime_layout::Bounds,
    pub grid: ime_layout::Bounds,
    pub categories: ime_layout::Bounds,
    pub footer: ime_layout::Bounds,
    pub cell_width: f32,
    pub cell_height: f32,
    pub glyph_size: f32,
}
impl EmojiLayout {
    /// The search field and the category row share the header. Animate their
    /// common edge, keeping the magnifier and the outer margins stationary.
    pub fn browse_header(&mut self, progress: f32, d: f32) -> f32 {
        let margin = 8. * d;
        let gap = 4. * d;
        let diameter = self.search.bottom - self.search.top;
        let right = self.header.right - margin;
        let available = (right - margin - diameter - gap).max(diameter);
        let expanded = available.min(48. * d * CATEGORIES.len() as f32);
        let width = diameter + (expanded - diameter) * progress.clamp(0., 1.);
        self.categories.left = right - width;
        self.categories.right = right;
        self.search.left = margin;
        self.search.right = self.categories.left - gap;
        (expanded / CATEGORIES.len() as f32).max(32. * d)
    }
    pub fn new(frame: crate::FrameLayout, style: &crate::SurfaceStyle) -> Self {
        let density = style.density;
        use ime_layout::Bounds;
        let d = density.max(0.1);
        let width = frame.width;
        let end = frame.grid_top + frame.grid_height;
        let footer = Bounds {
            left: 0.,
            top: end - 44. * d,
            right: width,
            bottom: end,
        };
        let header = Bounds {
            left: 0.,
            top: frame.toolbar_top,
            right: width,
            bottom: frame.toolbar_top + frame.toolbar_height,
        };
        let side = (48. * d).min(width / 4.);
        let back = Bounds {
            left: 0.,
            right: side,
            ..header
        };
        let search = Bounds {
            left: side + 2. * d,
            top: header.top + 6. * d,
            right: (side + 112. * d).min(width - 8. * d),
            bottom: header.bottom - 6. * d,
        };
        let categories = Bounds {
            left: search.right + 4. * d,
            top: header.top,
            right: width,
            bottom: header.bottom,
        };
        let clear = Bounds {
            left: width - side - 8. * d,
            right: width - 8. * d,
            ..header
        };
        let grid = Bounds {
            left: 0.,
            top: frame.grid_top,
            right: width,
            bottom: footer.top,
        };
        let scale = style.key_options.emoji_scale.clamp(0.75, 1.35);
        let glyph_size = 34. * d * scale * style.font_scale.clamp(0.85, 1.15);
        let cell_height = (glyph_size + 14. * d).max(40. * d);
        let columns = (width / cell_height).floor().max(1.);
        Self {
            header,
            back,
            search,
            clear,
            grid,
            categories,
            footer,
            cell_width: width / columns,
            cell_height,
            glyph_size,
        }
    }
}

#[derive(Clone)]
#[cfg_attr(
    not(target_os = "android"),
    expect(
        dead_code,
        reason = "paint bounds are consumed by the Android renderer"
    )
)]
pub struct SectionLayout {
    pub columns: usize,
    pub category: String,
    pub heading: ime_layout::Bounds,
    pub cells: ime_layout::Bounds,
    pub start: usize,
    pub end: usize,
}
impl EmojiLayout {
    pub fn for_picker(
        frame: crate::FrameLayout,
        style: &crate::SurfaceStyle,
        view: &PickerView,
    ) -> Self {
        let mut layout = Self::new(frame, style);
        if view.searching {
            let grid = SearchGrid::new(frame, style.density, layout.cell_width);
            if grid.rows == 2 {
                let shift = grid.area.bottom - layout.header.top;
                for r in [
                    &mut layout.header,
                    &mut layout.back,
                    &mut layout.search,
                    &mut layout.clear,
                ] {
                    r.top += shift;
                    r.bottom += shift;
                }
            }
        }
        if view.faces {
            let d = style.density.max(0.1);
            let scale = style.font_scale.clamp(0.9, 1.4);
            layout.glyph_size = 18. * d * scale;
            layout.cell_height = 62. * d * scale;
            let columns = (frame.width / (88. * d * scale)).floor().max(1.);
            layout.cell_width = frame.width / columns;
            layout.categories = ime_layout::Bounds {
                left: 10. * d,
                right: (frame.width - 10. * d).max(11. * d),
                ..layout.header
            };
        }
        layout
    }
    /// Localized text tabs share their coordinates with the moving indicator,
    /// gesture limits and accessibility, including at large font scales.
    pub fn face_tabs(&self, style: &crate::SurfaceStyle) -> Vec<ime_layout::Bounds> {
        let d = style.density.max(0.1);
        let mut left = self.categories.left;
        let available = (self.categories.right - left).max(d);
        ime_emoji::faces::groups()
            .iter()
            .map(|group| {
                let units: f32 = style
                    .text(group.title)
                    .chars()
                    .map(|c| if c as u32 >= 0x2e80 { 1. } else { 0.54 })
                    .sum();
                let width = (units * 16. * style.font_scale.clamp(0.9, 1.4) + 22.).max(60.) * d;
                let right = left + width.min(available);
                let r = ime_layout::Bounds {
                    left,
                    right,
                    ..self.categories
                };
                left = right;
                r
            })
            .collect()
    }
    pub fn columns(&self) -> usize {
        ((self.grid.right - self.grid.left) / self.cell_width)
            .round()
            .max(1.) as usize
    }
    pub fn sections(&self, view: &PickerView, density: f32) -> Vec<SectionLayout> {
        let d = density.max(0.1);
        let columns = self.columns();
        let mut top = self.grid.top;
        let mut result = Vec::new();
        for section in view.sections.iter() {
            let heading = ime_layout::Bounds {
                left: 12. * d,
                top: top + 4. * d,
                right: self.grid.right - 12. * d,
                bottom: top + 32. * d,
            };
            let columns =
                if view.faces && matches!(section.category.as_str(), "More" | "Table flip") {
                    (columns / 2).max(1)
                } else {
                    columns
                };
            let rows = (section.end - section.start).div_ceil(columns);
            let bottom = heading.bottom + rows as f32 * self.cell_height;
            let cells = ime_layout::Bounds {
                left: self.grid.left,
                top: heading.bottom,
                right: self.grid.right,
                bottom,
            };
            result.push(SectionLayout {
                columns,
                category: section.category.clone(),
                heading,
                cells,
                start: section.start,
                end: section.end,
            });
            top = bottom + 8. * d;
        }
        result
    }
}

/// Compact tone menu anchored to the held emoji. Painting and hit targets share
/// these bounds rather than placing a dialog over the keyboard.
#[cfg(any(target_os = "android", test))]
pub struct ToneLayout {
    pub body: ime_layout::Bounds,
    pub cells: Vec<ime_layout::Bounds>,
    pub close: ime_layout::Bounds,
}
#[cfg(any(target_os = "android", test))]
impl ToneLayout {
    pub fn new(
        viewport: ime_layout::Bounds,
        anchor: ime_layout::Bounds,
        count: usize,
        density: f32,
    ) -> Self {
        use ime_layout::Bounds;
        let d = density.max(0.1);
        let gap = 4. * d;
        let available = (viewport.right - viewport.left - 16. * d).max(48. * d);
        let columns = (((available - 40. * d) / (44. * d)).floor().max(1.) as usize)
            .min(6)
            .min(count.max(1));
        let width = (columns as f32 * 44. * d + 40. * d).min(available);
        let cell = (width - 40. * d) / columns as f32;
        let rows = count.div_ceil(columns);
        let height = rows as f32 * 44. * d + 8. * d;
        let left = ((anchor.left + anchor.right - width) / 2.).clamp(
            viewport.left + 8. * d,
            (viewport.right - width - 8. * d).max(viewport.left + 8. * d),
        );
        let above = anchor.top - height - gap;
        let top = if above >= viewport.top {
            above
        } else {
            (anchor.bottom + gap).min((viewport.bottom - height).max(viewport.top))
        };
        let body = Bounds {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        let cells = (0..count)
            .map(|i| {
                let x = left + gap + (i % columns) as f32 * cell;
                let y = top + gap + (i / columns) as f32 * 44. * d;
                Bounds {
                    left: x,
                    top: y,
                    right: x + cell,
                    bottom: y + 44. * d,
                }
            })
            .collect();
        let close = Bounds {
            left: body.right - 36. * d,
            top: top + gap,
            right: body.right - gap,
            bottom: top + gap + 44. * d,
        };
        Self { body, cells, close }
    }
}
#[cfg(test)]
mod tone_tests {
    use super::*;
    #[test]
    fn tone_menus_stay_inside_viewport_without_overlapping_choices() {
        use ime_layout::Bounds;
        for width in [280., 393., 800.] {
            let viewport = Bounds {
                left: 0.,
                top: 0.,
                right: width,
                bottom: 600.,
            };
            for (x, y) in [(0., 0.), (width - 44., 400.), (width / 2., 550.)] {
                for count in [6, 26] {
                    let l = ToneLayout::new(
                        viewport,
                        Bounds {
                            left: x,
                            top: y,
                            right: x + 44.,
                            bottom: y + 48.,
                        },
                        count,
                        1.,
                    );
                    assert!(
                        l.body.left >= 0.
                            && l.body.right <= width
                            && l.body.top >= 0.
                            && l.body.bottom <= 600.
                    );
                    assert!(l.cells.iter().all(|r| r.left >= l.body.left
                        && r.right <= l.close.left + 0.01
                        && r.top >= l.body.top
                        && r.bottom <= l.body.bottom));
                    for pair in l.cells.windows(2) {
                        assert!(
                            pair[0].right <= pair[1].left + 0.01
                                || pair[0].bottom <= pair[1].top + 0.01
                        );
                    }
                }
            }
        }
    }
}
