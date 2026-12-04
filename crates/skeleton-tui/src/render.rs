//! Top-level rendering of the model into a frame.

use crate::help::help_sections;
use crate::layout::ParticipantsPlacement;
use crate::model::{Focus, Modal, Screen, TuiModel};
use crate::widgets::dialog::{DIALOG_HEIGHT, DIALOG_WIDTH};
use crate::widgets::{
    ActionBar, ChatPane, ConfirmDialog, GamePanel, HelpOverlay, HomeView, JoinFormView,
    MessageInput, NameScreenView, NearbyView, ParticipantList, SessionHeader, StatusLine,
    TooSmallView, WaitingView,
};
use ratatui::layout::Rect;
use ratatui::Frame;

/// The placeholder shown in an empty message field.
pub const MESSAGE_PLACEHOLDER: &str = "Type a message and press Enter to send";

/// Draws the whole interface for `model` into `frame`.
///
/// The layout depends only on [`Frame::area`]. The terminal cursor is shown
/// in the focused text field and hidden otherwise.
pub fn render(frame: &mut Frame<'_>, model: &TuiModel) {
    let area = frame.area();
    let config = model.config();
    let policy = &config.layout;
    if !policy.supports(area) {
        frame.render_widget(
            TooSmallView::new(policy.min_width, policy.min_height, &config.theme),
            area,
        );
        return;
    }

    match model.screen() {
        Screen::Session => render_session(frame, area, model),
        _ => render_screen(frame, area, model),
    }

    if let Some(help) = model.help() {
        let overlay = policy.overlay(area);
        let sections = help_sections(&model.help_context());
        frame.render_widget(
            HelpOverlay::new(&sections, help.scroll, &config.theme),
            overlay,
        );
    }
}

fn status_dismissible(model: &TuiModel) -> bool {
    match model.screen() {
        Screen::Home | Screen::Nearby => true,
        Screen::Onboarding(screen) => screen.editor().is_none(),
        Screen::Session => model.modal().is_none() && model.focus() == Focus::Input,
        _ => false,
    }
}

fn render_footer(frame: &mut Frame<'_>, model: &TuiModel, status: Rect, action_bar: Rect) {
    let config = model.config();
    frame.render_widget(
        StatusLine::new(
            model.status(),
            status_dismissible(model),
            &config.theme,
            &config.symbols,
        ),
        status,
    );
    let hints = model.action_hints();
    frame.render_widget(ActionBar::new(&hints, &config.theme), action_bar);
}

fn render_screen(frame: &mut Frame<'_>, area: Rect, model: &TuiModel) {
    let config = model.config();
    let layout = config.layout.screen(area);
    let typing = model.help().is_none();
    match model.screen() {
        Screen::Onboarding(screen) => {
            let view =
                NameScreenView::new(screen, &config.branding, config.name_policy, &config.theme);
            let cursor = view.cursor_position(layout.body).filter(|_| typing);
            frame.render_widget(view, layout.body);
            if let Some(cursor) = cursor {
                frame.set_cursor_position(cursor);
            }
        }
        Screen::Home => frame.render_widget(HomeView::new(model), layout.body),
        Screen::Nearby => frame.render_widget(NearbyView::new(model), layout.body),
        Screen::Join(form) => {
            let view = JoinFormView::new(form, &config.theme);
            let cursor = view.cursor_position(layout.body).filter(|_| typing);
            frame.render_widget(view, layout.body);
            if let Some(cursor) = cursor {
                frame.set_cursor_position(cursor);
            }
        }
        Screen::Waiting(waiting) => {
            frame.render_widget(WaitingView::new(waiting, &config.theme), layout.body);
        }
        Screen::Session => {}
    }
    render_footer(frame, model, layout.status, layout.action_bar);
}

fn render_session(frame: &mut Frame<'_>, area: Rect, model: &TuiModel) {
    let config = model.config();
    let theme = &config.theme;
    let layout = config.layout.session(area, model.game_open());
    let overlay_open = model.modal().is_some() || model.help().is_some();

    frame.render_widget(SessionHeader::new(model), layout.header);
    frame.render_widget(ChatPane::new(model), layout.chat);
    if let ParticipantsPlacement::Pane(pane) = layout.participants {
        let focused = model.focus() == Focus::Participants && model.modal().is_none();
        frame.render_widget(ParticipantList::new(model, focused), pane);
    }
    if let Some(game) = layout.game {
        let focused = model.focus() == Focus::Game && model.modal().is_none();
        frame.render_widget(GamePanel::new(model, focused), game);
    }

    let input_focused = model.focus() == Focus::Input && !overlay_open;
    let input = MessageInput::new(
        model.input(),
        "Message",
        MESSAGE_PLACEHOLDER,
        input_focused,
        theme,
    );
    let cursor = input.cursor_position(layout.input);
    frame.render_widget(input, layout.input);
    if let Some(cursor) = cursor {
        frame.set_cursor_position(cursor);
    }

    match model.modal() {
        Some(Modal::Participants) => {
            frame.render_widget(ParticipantList::new(model, true).overlay(), layout.body);
        }
        Some(Modal::Confirm(confirmation)) => {
            let dialog = config.layout.dialog(area, DIALOG_WIDTH, DIALOG_HEIGHT);
            frame.render_widget(ConfirmDialog::new(confirmation, theme), dialog);
        }
        None => {}
    }
    render_footer(frame, model, layout.status, layout.action_bar);
}
