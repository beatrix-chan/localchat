//! LocalChat TUI branding: the product title, welcome copy, and logo.
//!
//! The shared widgets in `skeleton-tui` show these values but never define
//! them, so all product copy lives here.

use skeleton_tui::Branding;

/// The application title shown in headers.
pub const TITLE: &str = "LocalChat TUI";

/// The heading of the first-run display-name screen.
pub const WELCOME_TITLE: &str = "Welcome to LocalChat";

/// The minimalist ASCII logo. It uses only plain ASCII characters, so it
/// renders in every terminal; the welcome screen always uses it.
const MINIMALIST_LOGO: &str = include_str!("../assets/logo_ascii_minimalist.txt");

/// Returns the product branding for the terminal interface.
#[must_use]
pub fn branding() -> Branding {
    Branding {
        title: TITLE.to_owned(),
        welcome_title: WELCOME_TITLE.to_owned(),
        logo: logo_lines(MINIMALIST_LOGO),
    }
}

/// Removes the blank rows and the blank margin shared by every row of an
/// ASCII logo, then pads each row to the same width.
///
/// The welcome screen centers every row on its own, so the rows must share
/// one width to keep the drawing aligned. The asset file is not changed.
#[must_use]
pub fn logo_lines(source: &str) -> Vec<String> {
    let rows: Vec<&str> = source.lines().collect();
    let is_blank = |row: &&str| row.trim().is_empty();
    let (Some(first), Some(last)) = (
        rows.iter().position(|row| !is_blank(row)),
        rows.iter().rposition(|row| !is_blank(row)),
    ) else {
        return Vec::new();
    };
    let rows = &rows[first..=last];
    let indent = rows
        .iter()
        .filter(|row| !is_blank(row))
        .map(|row| row.len() - row.trim_start().len())
        .min()
        .unwrap_or(0);
    let trimmed: Vec<&str> = rows
        .iter()
        .map(|row| row.get(indent..).unwrap_or_default().trim_end())
        .collect();
    let width = trimmed
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0);
    trimmed.iter().map(|row| format!("{row:<width$}")).collect()
}

#[cfg(test)]
mod tests {
    use super::{branding, logo_lines, TITLE, WELCOME_TITLE};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use skeleton_core::identity::{validate_display_name, InitialDisplayName, NamePolicy};
    use skeleton_core::Realm;
    use skeleton_tui::{render, TuiConfig, TuiModel};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    #[test]
    fn the_minimalist_logo_is_trimmed_and_aligned() {
        let logo = branding().logo;
        assert!(logo.len() > 10, "the logo has {} rows", logo.len());
        let width = logo[0].chars().count();
        assert!(width > 10 && width <= 100, "the logo is {width} columns");
        for row in &logo {
            assert_eq!(row.chars().count(), width, "{row:?}");
            assert!(row.is_ascii(), "{row:?}");
        }
        let blank = |row: &String| row.trim().is_empty();
        assert!(!blank(&logo[0]) && !logo.last().is_some_and(blank));
        assert!(logo.iter().any(|row| !row.starts_with(' ')));
        assert!(logo.iter().any(|row| !row.ends_with(' ')));
    }

    #[test]
    fn logo_rows_lose_shared_margins_but_keep_their_shape() {
        assert_eq!(logo_lines("\r\n  ab\r\n   c \r\n\r\n"), ["ab", " c"]);
        assert_eq!(logo_lines("x\n"), ["x"]);
        assert!(logo_lines("   \n\n").is_empty());
    }

    fn screen_text(
        model: &mut TuiModel,
        width: u16,
        height: u16,
    ) -> Result<String, Box<dyn Error>> {
        model.set_terminal_size(width, height);
        let mut terminal = Terminal::new(TestBackend::new(width, height))?;
        terminal.draw(|frame| render(frame, model))?;
        let buffer = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }
        Ok(text)
    }

    #[test]
    fn the_welcome_screen_shows_the_logo_when_it_fits() -> TestResult {
        let name = validate_display_name("brave-otter-42", &NamePolicy::DEFAULT)?;
        let config = TuiConfig::new(Realm::LocalNetwork, branding());
        let mut model = TuiModel::new(config, InitialDisplayName::Generated(name));
        let logo = branding().logo;
        let marker = logo
            .iter()
            .find(|row| row.contains('#'))
            .map(|row| row.trim().to_owned())
            .ok_or("the logo has a row with #")?;

        let tall = screen_text(&mut model, 120, 60)?;
        assert!(tall.contains(WELCOME_TITLE), "{tall}");
        assert!(tall.contains(&marker), "{tall}");
        assert!(tall.contains("brave-otter-42"), "{tall}");

        let short = screen_text(&mut model, 80, 24)?;
        assert!(short.contains(WELCOME_TITLE), "{short}");
        assert!(!short.contains(&marker), "{short}");
        assert!(short.contains("Your suggested name:"), "{short}");
        assert!(!TITLE.is_empty());
        Ok(())
    }
}
