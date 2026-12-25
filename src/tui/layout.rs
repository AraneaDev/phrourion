#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Figures {
    Band,
    Line,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Workspaces {
    Sidebar,
    Strip,
    Hidden,
}

/// Where every part of the dashboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DashboardLayout {
    /// One line for name, filter and status together, or two.
    pub header_rows: u16,
    pub figures: Figures,
    pub workspaces: Workspaces,
    /// Whether there is height to spare for a blank row above the footer.
    pub airy: bool,
    /// Whether there is space for a blank row above and below the text in the panes.
    pub roomy: bool,
    /// Columns kept free at both edges of the screen.
    pub margin: u16,
    /// Columns between the edge of a pane and its text.
    pub indent: u16,
    /// Columns between two panes.
    pub gap: u16,
    pub sidebar_width: u16,
    pub main_width: u16,
    pub body_rows: u16,
    pub list_rows: u16,
    /// Rows of the cards below the list; zero when they do not fit.
    pub card_rows: u16,
    /// Width of the card with repository facts; zero puts them in the other card.
    pub facts_width: u16,
}

pub(super) const FOOTER_ROWS: u16 = 2;
const MIN_LIST: u16 = 3;
const MIN_CARDS: u16 = 3;
/// What the card with repository facts takes with its padding.
const ROOMY_CARDS: u16 = 11;

/// Rows of the figure band: padding, label, figure and remark, and a blank row when roomy.
pub(super) fn band_rows(roomy: bool) -> u16 {
    if roomy { 6 } else { 5 }
}

/// Fits the dashboard to the terminal. `workspace_columns` is the longest workspace
/// name with its count, or zero without workspaces.
pub(super) fn dashboard_layout(
    columns: u16,
    rows: u16,
    workspace_columns: usize,
) -> DashboardLayout {
    let airy = rows >= 32;
    let roomy = columns >= 150 && rows >= 42;
    // Below this width every column is needed for text.
    let (margin, indent, gap) = if roomy {
        (2, 3, 2)
    } else if columns >= 112 {
        (1, 2, 1)
    } else {
        (0, 1, 1)
    };
    let header_rows = if columns >= 112 { 1 } else { 2 };
    let figures = if rows < 18 {
        Figures::Hidden
    } else if columns >= 112 && airy {
        Figures::Band
    } else {
        Figures::Line
    };
    let workspaces = if workspace_columns == 0 || rows < 14 {
        Workspaces::Hidden
    } else if columns >= 150 && rows >= 18 {
        Workspaces::Sidebar
    } else {
        Workspaces::Strip
    };
    let sidebar_width = if workspaces == Workspaces::Sidebar {
        (workspace_columns.min(44) as u16 + if roomy { 8 } else { 5 })
            .max(24)
            .min(columns / 5)
            .min(44)
    } else {
        0
    };
    let chrome = header_rows
        + match figures {
            Figures::Band => band_rows(roomy) + 1,
            Figures::Line => 1,
            Figures::Hidden => 0,
        }
        + u16::from(workspaces == Workspaces::Strip)
        + u16::from(rows >= 18)
        + u16::from(airy)
        + FOOTER_ROWS;
    let body_rows = rows.saturating_sub(chrome);
    let beside = if sidebar_width > 0 {
        sidebar_width + gap
    } else {
        0
    };
    let main_width = columns.saturating_sub(2 * margin + beside);
    let shared = body_rows.saturating_sub(1);
    let (list_rows, card_rows) = if shared < MIN_LIST + MIN_CARDS {
        (body_rows, 0)
    } else {
        // The list is what the dashboard is for; the details keep enough to be read.
        let least = if roomy { ROOMY_CARDS } else { MIN_CARDS };
        let cards = (shared / 3).max(least);
        let list = shared - cards;
        (list, shared - list)
    };
    let facts_width = if main_width >= 100 && card_rows >= 6 {
        (main_width * 2 / 5).min(70)
    } else {
        0
    };
    DashboardLayout {
        header_rows,
        figures,
        workspaces,
        airy,
        roomy,
        margin,
        indent,
        gap,
        sidebar_width,
        main_width,
        body_rows,
        list_rows,
        card_rows,
        facts_width,
    }
}

/// Which of the `visible` rows the scroll thumb covers, as [from, to); empty when
/// everything fits.
pub(super) fn scroll_thumb(offset: usize, visible: usize, total: usize) -> (usize, usize) {
    if visible == 0 || total <= visible {
        return (0, 0);
    }
    // A single row reads as a stray mark, so the thumb keeps enough body to be a segment.
    let size = (visible * visible / total).max(2).min(visible);
    let furthest = total - visible;
    let from = (offset.min(furthest) * (visible - size) + furthest / 2) / furthest;
    (from, from + size)
}

/// Divides `width` over the counts. Every count above zero stays visible, so one
/// failing repository among many does not vanish in rounding.
pub(super) fn shares(counts: &[usize], width: usize) -> Vec<usize> {
    let total: usize = counts.iter().sum();
    let present = counts.iter().filter(|&&n| n > 0).count();
    if total == 0 || width < present {
        return vec![0; counts.len()];
    }
    let mut shares: Vec<usize> = counts
        .iter()
        .map(|&n| (n * width / total).max(usize::from(n > 0)))
        .collect();
    // The largest share takes what rounding left, or gives up what the smallest needed.
    loop {
        let sum: usize = shares.iter().sum();
        let largest = shares.iter_mut().max().expect("total is above zero");
        match sum.cmp(&width) {
            std::cmp::Ordering::Less => *largest += width - sum,
            std::cmp::Ordering::Greater => *largest -= 1,
            std::cmp::Ordering::Equal => return shares,
        }
    }
}

/// The items around the selected one that fit on one line, as [from, to).
pub(super) fn strip_window(widths: &[usize], selected: usize, columns: usize) -> (usize, usize) {
    if widths.is_empty() {
        return (0, 0);
    }
    let selected = selected.min(widths.len() - 1);
    let (mut from, mut to) = (selected, selected + 1);
    let mut room = columns.saturating_sub(widths[selected]);
    loop {
        let mut grown = false;
        if to < widths.len() && widths[to] <= room {
            room -= widths[to];
            to += 1;
            grown = true;
        }
        if from > 0 && widths[from - 1] <= room {
            from -= 1;
            room -= widths[from];
            grown = true;
        }
        if !grown {
            return (from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_fill_every_terminal_exactly() {
        for columns in 1..=260 {
            for rows in 1..=80 {
                for names in [0, 12, 60] {
                    let l = dashboard_layout(columns, rows, names);
                    let beside = if l.sidebar_width > 0 {
                        l.sidebar_width + l.gap
                    } else {
                        0
                    };
                    assert_eq!(l.main_width + beside + 2 * l.margin, columns);
                    let between = u16::from(l.card_rows > 0);
                    assert_eq!(l.list_rows + between + l.card_rows, l.body_rows);
                    assert!(l.facts_width < l.main_width);
                }
            }
        }
    }

    #[test]
    fn panes_appear_when_the_terminal_carries_them() {
        let small = dashboard_layout(80, 24, 12);
        assert_eq!(small.header_rows, 2);
        assert_eq!(small.figures, Figures::Line);
        assert_eq!(small.workspaces, Workspaces::Strip);
        assert_eq!(small.facts_width, 0);

        let wide = dashboard_layout(160, 45, 12);
        assert_eq!(wide.header_rows, 1);
        assert_eq!(wide.figures, Figures::Band);
        assert_eq!(wide.workspaces, Workspaces::Sidebar);
        assert!(wide.list_rows + 1 >= 2 * wide.card_rows);
        assert!(wide.roomy);
        assert!(wide.facts_width > 0);

        let none = dashboard_layout(160, 45, 0);
        assert_eq!(none.workspaces, Workspaces::Hidden);
        assert_eq!(none.main_width, 160 - 2 * none.margin);
    }

    #[test]
    fn scroll_thumb_reaches_both_ends_and_hides_when_everything_fits() {
        assert_eq!(scroll_thumb(0, 10, 10), (0, 0));
        assert_eq!(scroll_thumb(0, 10, 40), (0, 2));
        assert_eq!(scroll_thumb(30, 10, 40), (8, 10));
    }

    #[test]
    fn shares_fill_the_width_and_keep_small_counts_visible() {
        assert_eq!(shares(&[2, 1, 0], 9), [6, 3, 0]);
        assert_eq!(shares(&[99, 0, 1], 10), [9, 0, 1]);
        assert_eq!(shares(&[1, 1, 98], 3), [1, 1, 1]);
        assert_eq!(shares(&[0, 0], 8), [0, 0]);
    }

    #[test]
    fn strip_window_keeps_the_selected_item_in_view() {
        assert_eq!(strip_window(&[5, 5, 5], 0, 20), (0, 3));
        assert_eq!(strip_window(&[5, 5, 5], 2, 10), (1, 3));
        assert_eq!(strip_window(&[50], 0, 10), (0, 1));
        assert_eq!(strip_window(&[], 0, 10), (0, 0));
    }
}
