use super::colours;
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

// The house style, keeping the terminal's own background and foreground.
fn palette(depth: ColorDepth) -> Theme {
    let kit = match depth {
        ColorDepth::Full => colours::DARK,
        ColorDepth::Indexed => colours::DARK256,
        ColorDepth::Basic => colours::BASIC,
    };
    // Reset means the terminal has no color to spare for this.
    let fill = |color: Color| (color != Color::Reset).then_some(color);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    Theme {
        accent: kit.accent,
        secondary: kit.second,
        warning: kit.look,
        error: kit.wrong,
        quiet: kit.quiet,
        quiet_selected: kit.quiet_selected,
        ruled: kit.line,
        panel: fill(kit.panel),
        zebra: fill(kit.stripe),
        selection: fill(kit.selected).map_or_else(Style::default, |c| Style::default().bg(c)),
        selected_text: fill(kit.text).map_or(bold, |c| bold.fg(c)),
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
        // A grey: the palette has no dark green, and the nearest match is a bright teal.
        assert_eq!(
            palette(ColorDepth::Indexed).selection.bg,
            Some(Color::Indexed(237))
        );
        let basic = palette(ColorDepth::Basic);
        assert_eq!(basic.accent, Color::LightGreen);
        assert_eq!(
            (basic.panel, basic.zebra, basic.selection.bg),
            (None, None, None)
        );
    }
}
