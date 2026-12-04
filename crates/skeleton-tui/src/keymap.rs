//! Key bindings: crossterm key events to semantic [`TuiAction`] values.
//!
//! Mapping depends on the current screen, overlay, and focus, and is a pure
//! function of the model and the key. The bindings match
//! [`crate::shortcuts::SHORTCUTS`].

use crate::action::{ScrollStep, TuiAction};
use crate::editor::EditAction;
use crate::game::GridMove;
use crate::model::{Focus, Modal, Screen, TuiModel};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Returns the action for `key`, or `None` when the key does nothing here.
///
/// Key releases are ignored, so terminals that report both presses and
/// releases, such as the Windows console, act once per press.
#[must_use]
pub fn map_key(model: &TuiModel, key: KeyEvent) -> Option<TuiAction> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let control = is_control(key.modifiers);

    if control && matches!(key.code, KeyCode::Char('c' | 'C')) {
        return Some(TuiAction::Quit);
    }
    if key.code == KeyCode::F(1) {
        return Some(if model.help().is_some() {
            TuiAction::CloseHelp
        } else {
            TuiAction::OpenHelp
        });
    }
    if model.help().is_some() {
        return help_key(key);
    }
    if let Some(Modal::Confirm(_)) = model.modal() {
        return confirm_key(key);
    }
    if key.code == KeyCode::Char('?')
        && !control
        && (!model.is_typing() || model.typed_text_is_empty())
    {
        return Some(TuiAction::OpenHelp);
    }

    match model.screen() {
        Screen::Onboarding(screen) if screen.editor().is_some() => editing_key(key, control),
        Screen::Onboarding(_) => match key.code {
            KeyCode::Enter => Some(TuiAction::AcceptName),
            KeyCode::Char('r' | 'R') if !control => Some(TuiAction::RegenerateName),
            KeyCode::Char('e' | 'E') if !control => Some(TuiAction::EditName),
            KeyCode::Esc => Some(TuiAction::DismissStatus),
            _ => None,
        },
        Screen::Home => match key.code {
            KeyCode::Char('c' | 'C') if !control => Some(TuiAction::CreateSession),
            KeyCode::Char('j' | 'J') if !control => Some(TuiAction::JoinSession),
            KeyCode::Char('n' | 'N') if !control => Some(TuiAction::NearbySessions),
            KeyCode::Char('e' | 'E') if !control => Some(TuiAction::EditName),
            KeyCode::Esc => Some(TuiAction::DismissStatus),
            _ => None,
        },
        Screen::Join(_) => match key.code {
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                Some(TuiAction::FocusNext)
            }
            _ => editing_key(key, control),
        },
        Screen::Nearby => match key.code {
            KeyCode::Char('o' | 'O') if !control => Some(TuiAction::ToggleNearbySessions),
            KeyCode::Char('r' | 'R') if !control => Some(TuiAction::RefreshNearbySessions),
            KeyCode::Up => Some(TuiAction::SelectPrevious),
            KeyCode::Down => Some(TuiAction::SelectNext),
            KeyCode::Enter => Some(TuiAction::Submit),
            KeyCode::Esc => Some(TuiAction::Back),
            _ => None,
        },
        Screen::Waiting(_) => match key.code {
            KeyCode::Esc => Some(TuiAction::Back),
            _ => None,
        },
        Screen::Session => session_key(model, key, control),
    }
}

/// Returns whether Control is held without Alt. Windows reports AltGr as
/// Control+Alt, and AltGr characters must still be typed.
fn is_control(modifiers: KeyModifiers) -> bool {
    modifiers.contains(KeyModifiers::CONTROL) && !modifiers.contains(KeyModifiers::ALT)
}

fn help_key(key: KeyEvent) -> Option<TuiAction> {
    let step = match key.code {
        KeyCode::Esc | KeyCode::Char('?' | 'q' | 'Q') => return Some(TuiAction::CloseHelp),
        KeyCode::Up | KeyCode::Char('k') => ScrollStep::LineUp,
        KeyCode::Down | KeyCode::Char('j') => ScrollStep::LineDown,
        KeyCode::PageUp => ScrollStep::PageUp,
        KeyCode::PageDown | KeyCode::Char(' ') => ScrollStep::PageDown,
        KeyCode::Home => ScrollStep::Top,
        KeyCode::End => ScrollStep::Bottom,
        _ => return None,
    };
    Some(TuiAction::ScrollHelp(step))
}

fn confirm_key(key: KeyEvent) -> Option<TuiAction> {
    match key.code {
        KeyCode::Char('y' | 'Y') | KeyCode::Enter => Some(TuiAction::Confirm),
        KeyCode::Char('n' | 'N') | KeyCode::Esc => Some(TuiAction::Cancel),
        _ => None,
    }
}

fn editing_key(key: KeyEvent, control: bool) -> Option<TuiAction> {
    let edit = match key.code {
        KeyCode::Enter => return Some(TuiAction::Submit),
        KeyCode::Esc => return Some(TuiAction::Back),
        KeyCode::Char(character) if !control => EditAction::Insert(character),
        KeyCode::Backspace => EditAction::Backspace,
        KeyCode::Delete => EditAction::Delete,
        KeyCode::Left if control => EditAction::WordLeft,
        KeyCode::Right if control => EditAction::WordRight,
        KeyCode::Left => EditAction::Left,
        KeyCode::Right => EditAction::Right,
        KeyCode::Home => EditAction::Home,
        KeyCode::End => EditAction::End,
        _ => return None,
    };
    Some(TuiAction::Edit(edit))
}

fn session_key(model: &TuiModel, key: KeyEvent, control: bool) -> Option<TuiAction> {
    if control {
        let action = match key.code {
            KeyCode::Char('g' | 'G') => Some(TuiAction::TicTacToe),
            KeyCode::Char('f' | 'F') => Some(TuiAction::Files),
            KeyCode::Char('n' | 'N') => Some(TuiAction::ToggleNearbySessions),
            KeyCode::Char('l' | 'L') => Some(TuiAction::LeaveSession),
            KeyCode::Char('e' | 'E') => Some(TuiAction::EndSession),
            KeyCode::Char('p' | 'P') => Some(TuiAction::ShowParticipants),
            KeyCode::Home => Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::Top),
            )),
            KeyCode::End => Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::Bottom),
            )),
            _ => None,
        };
        if action.is_some() {
            return action;
        }
    }
    match key.code {
        KeyCode::F(2) => return Some(TuiAction::ShowParticipants),
        KeyCode::PageUp => {
            return Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::PageUp),
            ))
        }
        KeyCode::PageDown => {
            return Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::PageDown),
            ))
        }
        KeyCode::Tab | KeyCode::BackTab => return Some(TuiAction::FocusNext),
        _ => {}
    }

    let focus = if model.modal() == Some(Modal::Participants) {
        Focus::Participants
    } else {
        model.focus()
    };
    match focus {
        Focus::Input => match key.code {
            KeyCode::Up => Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::LineUp),
            )),
            KeyCode::Down => Some(TuiAction::ScrollChat(
                model.chat_scroll_for(ScrollStep::LineDown),
            )),
            KeyCode::Esc => Some(TuiAction::Back),
            _ => editing_key(key, control),
        },
        Focus::Participants => match key.code {
            KeyCode::Up => Some(TuiAction::SelectPrevious),
            KeyCode::Down => Some(TuiAction::SelectNext),
            KeyCode::Char('a' | 'A') if !control => Some(TuiAction::ApproveJoin),
            KeyCode::Char('r' | 'R') if !control => Some(TuiAction::RejectJoin),
            KeyCode::Esc => Some(TuiAction::Back),
            _ => None,
        },
        Focus::Game => match key.code {
            KeyCode::Up => Some(TuiAction::MoveGameCursor(GridMove::Up)),
            KeyCode::Down => Some(TuiAction::MoveGameCursor(GridMove::Down)),
            KeyCode::Left => Some(TuiAction::MoveGameCursor(GridMove::Left)),
            KeyCode::Right => Some(TuiAction::MoveGameCursor(GridMove::Right)),
            KeyCode::Enter | KeyCode::Char(' ') => Some(TuiAction::PlaceMark),
            KeyCode::Char(digit @ '0'..='8') if !control => digit
                .to_digit(10)
                .and_then(|cell| u8::try_from(cell).ok())
                .map(TuiAction::PlaceMarkAt),
            KeyCode::Char('y' | 'Y') if !control => Some(TuiAction::AcceptInvitation),
            KeyCode::Char('n' | 'N') if !control => Some(TuiAction::DeclineInvitation),
            KeyCode::Esc => Some(TuiAction::Back),
            _ => None,
        },
    }
}
