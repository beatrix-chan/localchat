//! First-run display-name screen state.
//!
//! Before the first session action, the user accepts, regenerates, or edits
//! the offered display name. Names are generated and validated only through
//! `skeleton-core`; this module keeps the screen state.

use crate::editor::{CharacterFilter, TextEditor};
use skeleton_core::identity::{
    sanitize_display_name, validate_display_name, DisplayName, InitialDisplayName, NameError,
    NamePolicy,
};

/// Where the offered display name came from.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NameOrigin {
    /// Restored from product-local storage.
    Preserved,
    /// Newly generated.
    Generated,
    /// The name the user already confirmed in this run.
    Current,
}

impl NameOrigin {
    /// Returns the heading shown above the name.
    #[must_use]
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Preserved => "Your saved name:",
            Self::Generated => "Your suggested name:",
            Self::Current => "Your display name:",
        }
    }
}

/// A display-name edit that did not validate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameEditError {
    /// The typed validation failure.
    pub error: NameError,
    /// A valid suggestion derived from the input, if one exists.
    pub suggestion: Option<DisplayName>,
}

/// Whether the name screen shows the offered name or an editor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NameScreenMode {
    /// The offered name with accept, regenerate, and edit choices.
    Review,
    /// A text editor for a custom name.
    Editing(TextEditor),
}

/// The first-run display-name screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameScreen {
    candidate: DisplayName,
    origin: NameOrigin,
    mode: NameScreenMode,
    error: Option<NameEditError>,
}

impl NameScreen {
    /// Offers the startup name chosen by
    /// [`initial_display_name`](skeleton_core::identity::initial_display_name).
    #[must_use]
    pub fn new(initial: InitialDisplayName) -> Self {
        let origin = match &initial {
            InitialDisplayName::Preserved(_) => NameOrigin::Preserved,
            InitialDisplayName::Generated(_) => NameOrigin::Generated,
        };
        Self::review(initial.into_name(), origin)
    }

    /// Offers `candidate` for review.
    #[must_use]
    pub const fn review(candidate: DisplayName, origin: NameOrigin) -> Self {
        Self {
            candidate,
            origin,
            mode: NameScreenMode::Review,
            error: None,
        }
    }

    /// Returns the offered name.
    #[must_use]
    pub const fn candidate(&self) -> &DisplayName {
        &self.candidate
    }

    /// Returns where the offered name came from.
    #[must_use]
    pub const fn origin(&self) -> NameOrigin {
        self.origin
    }

    /// Returns the current mode.
    #[must_use]
    pub const fn mode(&self) -> &NameScreenMode {
        &self.mode
    }

    /// Returns the editor while editing.
    #[must_use]
    pub const fn editor(&self) -> Option<&TextEditor> {
        match &self.mode {
            NameScreenMode::Editing(editor) => Some(editor),
            NameScreenMode::Review => None,
        }
    }

    /// Returns the last validation failure, if any.
    #[must_use]
    pub const fn error(&self) -> Option<&NameEditError> {
        self.error.as_ref()
    }

    /// Replaces the offered name with a newly generated one.
    pub fn offer_generated(&mut self, name: DisplayName) {
        self.candidate = name;
        self.origin = NameOrigin::Generated;
        self.mode = NameScreenMode::Review;
        self.error = None;
    }

    /// Opens the editor with the offered name.
    pub fn start_editing(&mut self, policy: &NamePolicy) {
        self.mode = NameScreenMode::Editing(TextEditor::with_text(
            self.candidate.as_str(),
            policy.max_bytes(),
            CharacterFilter::Text,
        ));
        self.error = None;
    }

    /// Closes the editor without changing the offered name.
    pub fn cancel_editing(&mut self) {
        self.mode = NameScreenMode::Review;
        self.error = None;
    }

    pub(crate) fn editor_mut(&mut self) -> Option<&mut TextEditor> {
        match &mut self.mode {
            NameScreenMode::Editing(editor) => Some(editor),
            NameScreenMode::Review => None,
        }
    }

    /// Validates the edited name with Core's rules.
    ///
    /// On success the name becomes the offered name and the screen returns to
    /// review. On failure the editor stays open with a typed error and, when
    /// sanitizing the input yields a valid name, a suggestion.
    pub fn submit_edit(&mut self, policy: &NamePolicy) -> Result<DisplayName, NameEditError> {
        let Some(editor) = self.editor() else {
            return Ok(self.candidate.clone());
        };
        match validate_display_name(editor.text(), policy) {
            Ok(name) => {
                self.candidate = name.clone();
                self.mode = NameScreenMode::Review;
                self.error = None;
                Ok(name)
            }
            Err(error) => {
                let failure = NameEditError {
                    error,
                    suggestion: sanitize_display_name(editor.text(), policy).ok(),
                };
                self.error = Some(failure.clone());
                Err(failure)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NameOrigin, NameScreen, NameScreenMode};
    use crate::editor::EditAction;
    use crate::test_support::{name, TestResult};
    use skeleton_core::identity::{
        InitialDisplayName, InvalidCharacterClass, NameError, NamePolicy,
    };

    #[test]
    fn editing_validates_with_core_rules() -> TestResult {
        let policy = NamePolicy::DEFAULT;
        let mut screen = NameScreen::new(InitialDisplayName::Generated(name("brave-otter-42")?));
        assert_eq!(screen.origin(), NameOrigin::Generated);

        screen.start_editing(&policy);
        if let Some(editor) = screen.editor_mut() {
            editor.apply(EditAction::Insert(' '));
            editor.apply(EditAction::Insert('X'));
        }
        let failure = screen
            .submit_edit(&policy)
            .err()
            .ok_or("edit should fail")?;
        assert_eq!(
            failure.error,
            NameError::InvalidCharacter {
                class: InvalidCharacterClass::Whitespace,
                byte_offset: 14,
            }
        );
        assert_eq!(
            failure.suggestion.as_ref().map(|name| name.as_str()),
            Some("brave-otter-42-x")
        );
        assert!(matches!(screen.mode(), NameScreenMode::Editing(_)));

        if let Some(editor) = screen.editor_mut() {
            editor.apply(EditAction::Backspace);
            editor.apply(EditAction::Backspace);
            editor.apply(EditAction::Insert('9'));
        }
        let accepted = screen
            .submit_edit(&policy)
            .map_err(|failure| failure.error)?;
        assert_eq!(accepted.as_str(), "brave-otter-429");
        assert_eq!(screen.candidate(), &accepted);
        assert!(matches!(screen.mode(), NameScreenMode::Review));
        Ok(())
    }

    #[test]
    fn regeneration_and_cancel_return_to_review() -> TestResult {
        let policy = NamePolicy::DEFAULT;
        let mut screen = NameScreen::new(InitialDisplayName::Preserved(name("calm-fox-07")?));
        assert_eq!(screen.origin(), NameOrigin::Preserved);
        screen.start_editing(&policy);
        screen.cancel_editing();
        assert_eq!(screen.candidate().as_str(), "calm-fox-07");
        screen.offer_generated(name("swift-penguin-83")?);
        assert_eq!(screen.origin(), NameOrigin::Generated);
        assert_eq!(screen.candidate().as_str(), "swift-penguin-83");
        Ok(())
    }
}
