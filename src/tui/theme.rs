use ratatui::style::{Color, Modifier, Style};
use std::sync::LazyLock;

pub(super) struct Theme {
    pub accent: Color,
    pub secondary: Color,
    pub warning: Color,
    pub error: Color,
    /// Text that is there to be found, not to be read first.
    pub quiet: Color,
    /// The same on the selected row, whose background would swallow it.
    pub quiet_selected: Color,
    /// Lines between panes and around dialogs.
    pub ruled: Color,
    /// Backgrounds that set panes apart. Sixteen colors have none to spare, so there lines do it.
    pub panel: Option<Color>,
    pub zebra: Option<Color>,
    pub selection: Style,
    pub selected_text: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorDepth {
    Full,
    Indexed,
    Basic,
}

// Windows Terminal shows every color but does not set COLORTERM, so taking only
// that variable's word leaves it, and WSL inside it, with sixteen.
fn color_depth(term: &str, colorterm: &str, windows_terminal: bool) -> ColorDepth {
    if term == "dumb" {
        ColorDepth::Basic
    } else if windows_terminal
        || colorterm.eq_ignore_ascii_case("truecolor")
        || colorterm.eq_ignore_ascii_case("24bit")
    {
        ColorDepth::Full
    } else if term.ends_with("-256color") || term.ends_with("-256") {
        ColorDepth::Indexed
    } else {
        ColorDepth::Basic
    }
}

// Match Nekyia's palette, keeping the terminal's own background and foreground.
fn palette(depth: ColorDepth) -> Theme {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    match depth {
        ColorDepth::Full => Theme {
            accent: Color::Rgb(59, 255, 158),
            secondary: Color::Rgb(184, 168, 255),
            warning: Color::Rgb(229, 192, 123),
            error: Color::Rgb(240, 113, 120),
            quiet: Color::Rgb(116, 128, 138),
            quiet_selected: Color::Rgb(163, 184, 176),
            ruled: Color::Rgb(51, 59, 67),
            panel: Some(Color::Rgb(25, 29, 38)),
            zebra: Some(Color::Rgb(21, 24, 29)),
            selection: Style::default().bg(Color::Rgb(22, 53, 45)),
            selected_text: bold.fg(Color::Rgb(237, 243, 246)),
        },
        // Picked by hand: the nearest match of a dark blue-gray is a bright teal.
        ColorDepth::Indexed => Theme {
            accent: Color::Indexed(85),
            secondary: Color::Indexed(147),
            warning: Color::Indexed(180),
            error: Color::Indexed(204),
            quiet: Color::Indexed(245),
            quiet_selected: Color::Indexed(250),
            ruled: Color::Indexed(238),
            panel: Some(Color::Indexed(235)),
            zebra: Some(Color::Indexed(234)),
            selection: Style::default().bg(Color::Indexed(23)),
            selected_text: bold.fg(Color::Indexed(255)),
        },
        ColorDepth::Basic => Theme {
            accent: Color::LightGreen,
            secondary: Color::LightMagenta,
            warning: Color::Yellow,
            error: Color::Red,
            quiet: Color::DarkGray,
            quiet_selected: Color::Reset,
            ruled: Color::DarkGray,
            panel: None,
            zebra: None,
            selection: Style::default(),
            selected_text: bold,
        },
    }
}

pub(super) static THEME: LazyLock<Theme> = LazyLock::new(|| {
    let var = |name| std::env::var(name).unwrap_or_default();
    palette(color_depth(
        &var("TERM"),
        &var("COLORTERM"),
        !var("WT_SESSION").is_empty(),
    ))
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_depth_follows_the_environment() {
        for name in ["TRUECOLOR", "24bit"] {
            assert_eq!(color_depth("xterm", name, false), ColorDepth::Full);
        }
        assert_eq!(
            color_depth("xterm-256color", "", false),
            ColorDepth::Indexed
        );
        assert_eq!(color_depth("xterm-256color", "", true), ColorDepth::Full);
        assert_eq!(color_depth("xterm", "", false), ColorDepth::Basic);
        assert_eq!(color_depth("dumb", "truecolor", true), ColorDepth::Basic);
    }

    #[test]
    fn only_rich_palettes_color_backgrounds() {
        assert_eq!(palette(ColorDepth::Full).accent, Color::Rgb(59, 255, 158));
        assert!(palette(ColorDepth::Indexed).panel.is_some());
        let basic = palette(ColorDepth::Basic);
        assert_eq!(basic.accent, Color::LightGreen);
        assert_eq!(
            (basic.panel, basic.zebra, basic.selection.bg),
            (None, None, None)
        );
    }
}
