//! The session header: hosting context, host, PIN, discovery, and connection.

use crate::connection::ConnectionState;
use crate::events::realm_label;
use crate::model::TuiModel;
use crate::text::truncate_to_width;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

/// The two-line session header.
pub struct SessionHeader<'a> {
    model: &'a TuiModel,
}

impl<'a> SessionHeader<'a> {
    /// Creates the header.
    #[must_use]
    pub const fn new(model: &'a TuiModel) -> Self {
        Self { model }
    }

    /// Returns the header fields shown on the second line, in order.
    #[must_use]
    pub fn fields(&self) -> Vec<String> {
        let model = self.model;
        let mut fields = Vec::new();
        if let Some(session) = model.session() {
            let host = session.host().map_or_else(
                || "Host: unknown".to_owned(),
                |host| {
                    if model.is_host() {
                        "Host: you".to_owned()
                    } else {
                        format!("Host: {}", host.display_name)
                    }
                },
            );
            fields.push(host);
            if let Some(pin) = session.pin() {
                fields.push(format!("PIN: {}", pin.expose_secret()));
            }
        }
        fields.push(format!("Nearby sessions: {}", model.discovery().label()));
        fields
    }
}

impl Widget for SessionHeader<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let model = self.model;
        let config = model.config();
        let (theme, symbols) = (&config.theme, &config.symbols);
        let width = usize::from(area.width);
        let realm = model
            .session()
            .map_or(config.realm, |session| session.realm());

        let connection = model.connection();
        let (symbol, style) = match connection {
            ConnectionState::Connected => (symbols.connected, theme.success),
            ConnectionState::Connecting | ConnectionState::Reconnecting => {
                (symbols.grace_period, theme.warning)
            }
            ConnectionState::Offline | ConnectionState::Disconnected => {
                (symbols.offline, theme.error)
            }
        };
        let status = format!("{} {symbol}", connection.label());
        let title = format!(
            "{}{}{}",
            config.branding.title,
            symbols.separator,
            realm_label(realm)
        );
        let title_width = width.saturating_sub(crate::text::display_width(&status) + 1);
        let first = Line::from(vec![
            Span::styled(
                truncate_to_width(&title, title_width, symbols.ellipsis),
                theme.title,
            ),
            Span::raw(" "),
            Span::styled(status, style),
        ]);
        let details = self.fields().join(symbols.separator);
        let second = Line::styled(
            truncate_to_width(&details, width, symbols.ellipsis),
            theme.text,
        );
        Paragraph::new(Text::from(vec![first, second])).render(area, buffer);
    }
}
