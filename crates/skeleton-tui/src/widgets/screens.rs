//! Screens shown before a session view exists.

use crate::editor::TextEditor;
use crate::events::realm_label;
use crate::features::{DiscoveryState, Feature, FeatureStatus};
use crate::join::{JoinField, JoinForm};
use crate::model::{Branding, TuiModel, Waiting};
use crate::onboarding::{NameScreen, NameScreenMode};
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use skeleton_core::identity::NamePolicy;

fn key_line<'a>(entries: &[(&'a str, &'a str)], theme: &Theme) -> Line<'a> {
    let mut spans = Vec::new();
    for (index, (keys, label)) in entries.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("    "));
        }
        spans.push(Span::styled(format!("[{keys}]"), theme.key));
        spans.push(Span::raw(format!(" {label}")));
    }
    Line::from(spans).centered()
}

fn editor_line(editor: &TextEditor, width: u16, theme: &Theme) -> Line<'static> {
    Line::styled(editor.view(width).visible, theme.text)
}

/// The first-run display-name screen.
pub struct NameScreenView<'a> {
    screen: &'a NameScreen,
    branding: &'a Branding,
    policy: NamePolicy,
    theme: &'a Theme,
}

impl<'a> NameScreenView<'a> {
    /// Creates the screen.
    #[must_use]
    pub const fn new(
        screen: &'a NameScreen,
        branding: &'a Branding,
        policy: NamePolicy,
        theme: &'a Theme,
    ) -> Self {
        Self {
            screen,
            branding,
            policy,
            theme,
        }
    }

    fn editor_row(inner: Rect) -> u16 {
        inner.y + inner.height / 2
    }

    fn editor_area(inner: Rect) -> Rect {
        let width = inner.width.saturating_sub(4).min(40);
        let x = inner.x + (inner.width.saturating_sub(width)) / 2;
        Rect::new(x, Self::editor_row(inner), width, 1)
    }

    /// Returns the cursor position while editing, when drawn in `area`.
    #[must_use]
    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        let editor = self.screen.editor()?;
        let inner = super::pane("", true, self.theme).inner(area);
        let field = Self::editor_area(inner);
        if field.is_empty() {
            return None;
        }
        let view = editor.view(field.width);
        Some(Position::new(
            field.x + view.cursor_column.min(field.width.saturating_sub(1)),
            field.y,
        ))
    }
}

impl Widget for NameScreenView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let theme = self.theme;
        let title = format!(" {} ", self.branding.welcome_title);
        let block = super::pane(title, true, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }

        match self.screen.mode() {
            NameScreenMode::Review => {
                let mut lines: Vec<Line<'_>> = Vec::new();
                let content_rows = 5;
                // A logo row wider than the screen would wrap and break the
                // drawing, so the logo appears only when it fits both ways.
                let logo_fits =
                    usize::from(inner.height) > self.branding.logo.len() + content_rows
                        && self.branding.logo.iter().all(|line| {
                            crate::text::display_width(line) <= usize::from(inner.width)
                        });
                if logo_fits {
                    lines.extend(
                        self.branding
                            .logo
                            .iter()
                            .map(|line| Line::styled(line.as_str(), theme.accent).centered()),
                    );
                    lines.push(Line::default());
                }
                lines.push(Line::styled(self.screen.origin().heading(), theme.text).centered());
                lines.push(Line::default());
                lines.push(
                    Line::styled(self.screen.candidate().to_string(), theme.title).centered(),
                );
                lines.push(Line::default());
                lines.push(key_line(
                    &[
                        ("Enter", "Use this name"),
                        ("R", "Generate a new name"),
                        ("E", "Edit name"),
                    ],
                    theme,
                ));
                let top = inner
                    .height
                    .saturating_sub(u16::try_from(lines.len()).unwrap_or(u16::MAX))
                    / 2;
                let body = Rect::new(inner.x, inner.y + top, inner.width, inner.height - top);
                Paragraph::new(Text::from(lines))
                    .wrap(Wrap { trim: false })
                    .render(body, buffer);
            }
            NameScreenMode::Editing(editor) => {
                let row = Self::editor_row(inner);
                let label_row = row.saturating_sub(2).max(inner.y);
                Paragraph::new(Line::styled("Display name", theme.title).centered())
                    .render(Rect::new(inner.x, label_row, inner.width, 1), buffer);
                let field = Self::editor_area(inner);
                let field_style = theme.selected;
                buffer.set_style(field, field_style);
                Paragraph::new(editor_line(editor, field.width, theme).patch_style(field_style))
                    .render(field, buffer);
                let hint = format!(
                    "Lowercase letters, digits, and hyphens. Up to {} bytes.",
                    self.policy.max_bytes()
                );
                let mut lines = vec![Line::styled(hint, theme.muted).centered()];
                if let Some(error) = self.screen.error() {
                    let mut text = error.error.to_string();
                    if let Some(suggestion) = &error.suggestion {
                        text.push_str(&format!(". Try {suggestion}"));
                    }
                    lines.push(Line::styled(text, theme.error).centered());
                }
                lines.push(Line::default());
                lines.push(key_line(
                    &[("Enter", "Save name"), ("Esc", "Cancel")],
                    theme,
                ));
                let below = row + 2;
                if below < inner.bottom() {
                    Paragraph::new(Text::from(lines))
                        .wrap(Wrap { trim: false })
                        .render(
                            Rect::new(inner.x, below, inner.width, inner.bottom() - below),
                            buffer,
                        );
                }
            }
        }
    }
}

/// The start screen with Create session, Join session, and Nearby sessions.
pub struct HomeView<'a> {
    model: &'a TuiModel,
}

impl<'a> HomeView<'a> {
    /// Creates the screen.
    #[must_use]
    pub const fn new(model: &'a TuiModel) -> Self {
        Self { model }
    }
}

impl Widget for HomeView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let model = self.model;
        let config = model.config();
        let theme = &config.theme;
        let block = super::pane(format!(" {} ", config.branding.title), true, theme);
        let inner = block.inner(area);
        block.render(area, buffer);

        let realm = realm_label(config.realm).to_lowercase();
        let nearby = model.feature_status(Feature::NearbySessions);
        let nearby_text = match nearby {
            FeatureStatus::Available => format!(
                "Find {realm}s on your current network. Currently {}.",
                model.discovery().label()
            ),
            FeatureStatus::Planned | FeatureStatus::DisabledByServer => {
                "Not available in this version.".to_owned()
            }
        };
        let choice = |keys: &'static str, label: &'static str, text: String, enabled: bool| {
            let (key_style, label_style, text_style) = if enabled {
                (theme.key, theme.title, theme.text)
            } else {
                (theme.disabled, theme.disabled, theme.disabled)
            };
            Line::from(vec![
                Span::styled(format!("  [{keys}] "), key_style),
                Span::styled(format!("{label:<16}"), label_style),
                Span::styled(text, text_style),
            ])
        };
        let lines = vec![
            Line::from(vec![
                Span::styled("Display name: ", theme.muted),
                Span::styled(model.display_name().to_string(), theme.accent),
            ]),
            Line::default(),
            choice(
                "C",
                "Create session",
                format!("Host a {realm} on this device."),
                true,
            ),
            choice(
                "J",
                "Join session",
                format!("Join a {realm} with the host address and PIN."),
                true,
            ),
            choice("N", "Nearby sessions", nearby_text, nearby.is_available()),
            choice(
                "E",
                "Edit name",
                "Change your display name.".to_owned(),
                true,
            ),
            Line::default(),
            Line::styled(
                "Local network sessions are separate from hosted web sessions.",
                theme.muted,
            ),
        ];
        Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .render(inner, buffer);
    }
}

/// The Nearby sessions screen: the on/off status and the results list.
pub struct NearbyView<'a> {
    model: &'a TuiModel,
}

impl<'a> NearbyView<'a> {
    /// Creates the screen.
    #[must_use]
    pub const fn new(model: &'a TuiModel) -> Self {
        Self { model }
    }

    fn result_lines(&self, theme: &Theme) -> Vec<Line<'static>> {
        let model = self.model;
        let nearby = model.nearby();
        if model.discovery() == DiscoveryState::Off {
            return vec![Line::styled(
                "Press O to turn on Nearby sessions. While it is on, this device lists nearby sessions and advertises a session you host.",
                theme.muted,
            )];
        }
        if nearby.is_empty() {
            return vec![Line::styled(
                "No nearby sessions found. Press R to refresh.",
                theme.muted,
            )];
        }
        nearby
            .sessions()
            .iter()
            .enumerate()
            .map(|(index, session)| {
                let selected = index == nearby.selected_index();
                let style = if selected { theme.selected } else { theme.text };
                let marker = if selected { "> " } else { "  " };
                Line::from(vec![
                    Span::styled(format!("{marker}{}", session.label()), style),
                    Span::styled(format!("  {}", session.host()), theme.muted),
                ])
            })
            .collect()
    }
}

impl Widget for NearbyView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let theme = &self.model.config().theme;
        let block = super::pane(" Nearby sessions ", true, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        let status_style = match self.model.discovery() {
            DiscoveryState::On => theme.accent,
            DiscoveryState::Off => theme.warning,
        };
        let mut lines = vec![
            Line::from(vec![
                Span::styled("Nearby sessions: ", theme.title),
                Span::styled(self.model.discovery().label(), status_style),
            ]),
            Line::styled(
                "Lists local network sessions on your current network only. Hosted web sessions are never listed. The host approves every join.",
                theme.muted,
            ),
            Line::default(),
        ];
        lines.extend(self.result_lines(theme));
        Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .render(inner, buffer);
    }
}

/// The Join session form.
pub struct JoinFormView<'a> {
    form: &'a JoinForm,
    theme: &'a Theme,
}

impl<'a> JoinFormView<'a> {
    /// Creates the form view.
    #[must_use]
    pub const fn new(form: &'a JoinForm, theme: &'a Theme) -> Self {
        Self { form, theme }
    }

    fn field_area(inner: Rect, field: JoinField) -> Rect {
        let row = match field {
            JoinField::Host => 3,
            JoinField::Pin => 6,
        };
        let y = inner.y.saturating_add(row);
        let width = inner.width.saturating_sub(4).min(40);
        if y >= inner.bottom() {
            return Rect::new(inner.x + 2, inner.y, 0, 0);
        }
        Rect::new(inner.x + 2, y, width, 1)
    }

    /// Returns the cursor position in the focused field, when drawn in
    /// `area`.
    #[must_use]
    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        let inner = super::pane("", true, self.theme).inner(area);
        let field = Self::field_area(inner, self.form.focus());
        if field.is_empty() {
            return None;
        }
        let editor = match self.form.focus() {
            JoinField::Host => self.form.host(),
            JoinField::Pin => self.form.pin(),
        };
        let view = editor.view(field.width);
        Some(Position::new(
            field.x + view.cursor_column.min(field.width.saturating_sub(1)),
            field.y,
        ))
    }
}

impl Widget for JoinFormView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let theme = self.theme;
        let block = super::pane(" Join session ", true, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }
        Paragraph::new(Line::styled(
            "Enter the host's address and the six-digit PIN. The host approves each request.",
            theme.muted,
        ))
        .wrap(Wrap { trim: true })
        .render(
            Rect::new(inner.x, inner.y, inner.width, 2.min(inner.height)),
            buffer,
        );

        for (field, label, editor) in [
            (JoinField::Host, "Host address", self.form.host()),
            (JoinField::Pin, "PIN", self.form.pin()),
        ] {
            let area = Self::field_area(inner, field);
            if area.is_empty() {
                continue;
            }
            let focused = self.form.focus() == field;
            let label_style = if focused { theme.accent } else { theme.title };
            Paragraph::new(Line::styled(label, label_style))
                .render(Rect::new(area.x, area.y - 1, area.width, 1), buffer);
            let style = if focused { theme.selected } else { theme.muted };
            buffer.set_style(area, style);
            Paragraph::new(editor_line(editor, area.width, theme).patch_style(style))
                .render(area, buffer);
        }

        let row = inner.y.saturating_add(8);
        if row < inner.bottom() {
            let mut lines = Vec::new();
            if let Some(error) = self.form.error() {
                lines.push(Line::styled(error.to_string(), theme.error));
            }
            lines.push(Line::from(vec![
                Span::styled("[Tab]", theme.key),
                Span::raw(" Next field  "),
                Span::styled("[Enter]", theme.key),
                Span::raw(" Join session  "),
                Span::styled("[Esc]", theme.key),
                Span::raw(" Back"),
            ]));
            Paragraph::new(Text::from(lines))
                .wrap(Wrap { trim: true })
                .render(
                    Rect::new(inner.x, row, inner.width, inner.bottom() - row),
                    buffer,
                );
        }
    }
}

/// The screen shown while a session is being created or a join awaits the
/// host.
pub struct WaitingView<'a> {
    waiting: &'a Waiting,
    theme: &'a Theme,
}

impl<'a> WaitingView<'a> {
    /// Creates the screen.
    #[must_use]
    pub const fn new(waiting: &'a Waiting, theme: &'a Theme) -> Self {
        Self { waiting, theme }
    }

    /// Returns the waiting message.
    #[must_use]
    pub fn message(&self) -> String {
        match self.waiting {
            Waiting::Creating => "Starting your local network session.".to_owned(),
            Waiting::Joining(host) => format!("Connecting to {host}."),
            Waiting::Approval(host) => {
                format!("Waiting for the host at {host} to approve your request.")
            }
        }
    }
}

impl Widget for WaitingView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let theme = self.theme;
        let block = super::pane(" Please wait ", true, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        let lines = vec![
            Line::styled(self.message(), theme.text).centered(),
            Line::default(),
            key_line(&[("Esc", "Cancel")], theme),
        ];
        let top = inner.height.saturating_sub(3) / 2;
        let body = Rect::new(inner.x, inner.y + top, inner.width, inner.height - top);
        Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: true })
            .render(body, buffer);
    }
}

/// The notice shown when the terminal is smaller than the supported minimum.
pub struct TooSmallView<'a> {
    min_width: u16,
    min_height: u16,
    theme: &'a Theme,
}

impl<'a> TooSmallView<'a> {
    /// Creates the notice.
    #[must_use]
    pub const fn new(min_width: u16, min_height: u16, theme: &'a Theme) -> Self {
        Self {
            min_width,
            min_height,
            theme,
        }
    }
}

impl Widget for TooSmallView<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let text = Text::from(vec![
            Line::styled("The terminal is too small.", self.theme.warning),
            Line::raw(format!(
                "Resize it to at least {}x{}. Press Ctrl+C to quit.",
                self.min_width, self.min_height
            )),
        ]);
        Paragraph::new(text)
            .wrap(Wrap { trim: true })
            .render(area, buffer);
    }
}
