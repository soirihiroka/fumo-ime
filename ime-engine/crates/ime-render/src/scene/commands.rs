use super::*;

impl Scene {
    pub(super) fn layout_notification(&self, action: LayoutAction) -> Notification {
        let action = match action {
            LayoutAction::MoveTextCursor { delta }
                if ime_core::is_rtl_language(self.layout.locale.id.language.as_str()) =>
            {
                LayoutAction::MoveTextCursor { delta: -delta }
            }
            other => other,
        };
        Notification::Layout(action)
    }
    pub(super) fn native_request(&mut self, request: ime_engine::Request) -> Notification {
        let token = self.issue_input(request);
        Notification::Swipe(token, Vec::new())
    }
    pub(super) fn native_action(&mut self, action: Action) -> Notification {
        self.native_request(ime_engine::Request::Input { action })
    }
    pub(super) fn japanese_space_control(&self) -> bool {
        self.config.request.locale.id.language.as_str() == "ja"
            && self.config.request.editor == ime_core::EditorKind::Text
            && self.config.style.mode == SurfaceMode::Keyboard
    }
    pub fn command(&mut self, command: UiCommand) -> Vec<Notification> {
        let opening_languages = matches!(&command, UiCommand::Languages);
        let was_modal = self.modal();
        let mut notices = Vec::new();
        match command {
            UiCommand::SearchEmoji => {
                if !self.emoji_searching() {
                    self.emoji_picker.search(&self.config);
                    self.picker_changed();
                    notices.push(self.geometry_request());
                }
            }
            UiCommand::BrowseEmoji => {
                if self.emoji_searching() {
                    self.emoji_picker.browse();
                    self.picker_changed();
                }
            }
            UiCommand::ClearEmojiSearch => {
                let searching = self.emoji_searching();
                self.emoji_picker.clear();
                if searching {
                    self.emoji_picker.search(&self.config);
                }
                self.picker_changed();
                if searching {
                    notices.push(self.geometry_request());
                }
            }
            UiCommand::EmojiCategory { name } => {
                let scroll = self.candidate_scroll;
                self.emoji_picker.select_category(&name);
                self.picker_changed();
                self.candidate_scroll = scroll;
                let layout = crate::emoji::EmojiLayout::new(
                    self.frame,
                    self.config.style.density,
                    self.config.style.font_scale,
                );
                if let Some(section) = layout
                    .sections(&self.emoji_picker.view(), self.config.style.density)
                    .iter()
                    .find(|s| s.category == name)
                {
                    self.panel_scroll =
                        (section.heading.top - layout.grid.top - 4. * self.config.style.density)
                            .max(0.)
                            .min(self.panel_limit);
                }
            }
            UiCommand::SelectEmoji { text } => {
                self.emoji_variants = None;
                notices.push(self.native_request(ime_engine::Request::InsertEmoji { text }));
            }
            UiCommand::OneHanded { side } => {
                self.language_picker = false;
                self.quick_language = false;
                self.japanese_modes = false;
                self.candidate_menu = None;
                self.emoji_variants = None;
                let mut config = (*self.config).clone();
                config.style.one_handed = side;
                notices.extend(self.configure_inner(config, self.frame.surface_width, true));
                if self.content.panel == Panel::Tools {
                    notices.push(Notification::Ui(UiCommand::ShowKeys));
                }
                notices.push(Notification::Ui(UiCommand::OneHanded { side }));
            }
            UiCommand::DocumentFocus => {
                if let Some(document) = &self.document {
                    document.set_focused(true);
                }
                notices.push(Notification::Ui(UiCommand::DocumentFocus));
            }
            UiCommand::ExpandCandidates => {
                self.expanded.target = 1.;
                self.panel_scroll = 0.;
            }
            UiCommand::CollapseCandidates => {
                self.expanded.target = 0.;
                self.panel_scroll = 0.;
            }
            UiCommand::Voice => {
                self.expanded.target = 0.;
                notices.push(Notification::Ui(UiCommand::Voice));
            }
            UiCommand::Languages => {
                self.language_picker = true;
                self.quick_language = false;
                self.language_hover = None;
                self.japanese_modes = false;
                self.panel_scroll = 0.;
            }
            UiCommand::JapaneseModes => {
                self.japanese_modes = true;
                self.language_picker = false;
                self.panel_scroll = 0.;
            }
            UiCommand::ClearClipboardSelection => self.selected_clipboard.clear(),
            UiCommand::NativeAction { action } => {
                if self.query_layout(&LayoutAction::Input(action.clone())) {
                    return vec![Notification::Dirty];
                }
                self.japanese_modes = false;
                let close_tools = self.content.panel == Panel::Tools
                    && matches!(action, Action::SetJapaneseMode { .. });
                notices.push(self.native_action(action));
                if close_tools {
                    notices.push(Notification::Ui(UiCommand::ShowKeys));
                }
            }
            UiCommand::KeyboardHeight { scale, revision: 0 } => {
                self.resize_drag = None;
                notices.extend(self.preview_height(scale));
            }
            UiCommand::ClosePopup => {
                self.language_picker = false;
                self.quick_language = false;
                self.language_hover = None;
                self.space_language = None;
                self.japanese_modes = false;
                self.candidate_menu = None;
                self.emoji_variants = None;
                self.panel_scroll = 0.;
            }
            UiCommand::ResizeReset => {
                self.resize_drag = None;
                notices.extend(self.preview_height(1.));
            }
            UiCommand::ResizeDone => notices.push(Notification::Ui(UiCommand::ShowKeys)),
            other => {
                self.language_picker = false;
                self.quick_language = false;
                self.language_hover = None;
                self.space_language = None;
                self.japanese_modes = false;
                self.candidate_menu = None;
                self.emoji_variants = None;
                if matches!(
                    other,
                    UiCommand::PinClipboard { .. }
                        | UiCommand::RemoveClipboard { .. }
                        | UiCommand::ClearClipboard
                        | UiCommand::EditClipboard { .. }
                ) {
                    self.selected_clipboard.clear();
                }
                notices.push(Notification::Ui(other));
            }
        }
        if !was_modal && self.modal() {
            let update = self.interaction.cancel_all();
            notices.extend(self.apply(update, self.last_frame));
        }
        if was_modal || self.modal() {
            self.ui_nodes.clear();
        }
        if was_modal != self.modal() {
            self.back_progress = Spring::spatial(0.);
        }
        self.refresh_frame();
        if opening_languages && let Some(index) = crate::languages::selected(&self.config) {
            let dialog = self.language_dialog();
            if let Some(row) = dialog.rows.get(index) {
                self.panel_scroll = (row.top
                    - dialog.body.top
                    - (dialog.body.bottom - dialog.body.top - (row.bottom - row.top)) / 2.)
                    .clamp(0., dialog.scroll_limit);
            }
        }
        self.semantics_epoch += 1;
        notices.push(Notification::Dirty);
        notices
    }
}
