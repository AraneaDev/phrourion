use ratatui::style::{Color, Modifier, Style};
use std::sync::LazyLock;

pub(super) struct Theme {
    pub accent: Color,
    pub secondary: Color,
    pub selection: Style,
    pub selected_text: Style,
}

// Match Nekyia's Knossos palette, keeping the terminal background on ANSI.
fn palette(colorterm: &str) -> Theme {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    if colorterm.eq_ignore_ascii_case("truecolor") || colorterm.eq_ignore_ascii_case("24bit") {
        Theme {
            accent: Color::Rgb(59, 255, 158),
            secondary: Color::Rgb(184, 168, 255),
            selection: Style::default().bg(Color::Rgb(22, 53, 45)),
            selected_text: bold.fg(Color::Rgb(237, 243, 246)),
        }
    } else {
        Theme {
            accent: Color::LightGreen,
            secondary: Color::LightMagenta,
            selection: Style::default(),
            selected_text: bold,
        }
    }
}

pub(super) static THEME: LazyLock<Theme> =
    LazyLock::new(|| palette(&std::env::var("COLORTERM").unwrap_or_default()));

#[cfg(test)]
#[test]
fn palette_follows_terminal_support() {
    for name in ["TRUECOLOR", "24bit"] {
        let theme = palette(name);
        assert_eq!(theme.accent, Color::Rgb(59, 255, 158));
        assert_eq!(theme.selection.bg, Some(Color::Rgb(22, 53, 45)));
    }
    assert_eq!(palette("").accent, Color::LightGreen);
    assert_eq!(palette("256color").selection.bg, None);
}
