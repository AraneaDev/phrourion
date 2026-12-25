use super::theme::THEME;
use super::{
    app::{App, AttentionPriority, AuthField, Mode, RowState, ci_failed_confirmed, known_count},
    keys,
    layout::{
        DashboardLayout, FOOTER_ROWS, Figures, Workspaces, band_rows, dashboard_layout,
        scroll_thumb, shares, strip_window,
    },
};
use crate::{
    cache::CACHE_PLACEHOLDER,
    model::{Observation, RemoteState, clean},
    problems::{Kind, problems},
    pull::{self, Outcome, PullResult},
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    prelude::Alignment,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Cell, Clear, HighlightSpacing, Paragraph, Row, Table, TableState, Wrap},
};

pub(super) fn attention_priority_color(priority: AttentionPriority) -> Color {
    match priority {
        AttentionPriority::Problem => THEME.error,
        AttentionPriority::Pending | AttentionPriority::LocalWork => THEME.warning,
        AttentionPriority::Quiet => Color::Reset,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum CellState {
    Data,
    Loading,
    Error,
    Unsupported,
}

// Always prefer showing real data when present, even if a stale-cache
// placeholder or a real error is also set (retain_previous backfills data
// from a prior successful fetch without clearing the accompanying error).
pub(super) fn cell_state<T>(value: &Observation<T>) -> CellState {
    if !value.supported {
        CellState::Unsupported
    } else if value.data.is_some() {
        CellState::Data
    } else if value.error.is_none() || value.error.as_deref() == Some(CACHE_PLACEHOLDER) {
        CellState::Loading
    } else {
        CellState::Error
    }
}

// The more attention-worthy of two states, for a cell that combines two
// observations (e.g. "proposals / drafts") into one displayed value.
pub(super) fn worse_state(a: CellState, b: CellState) -> CellState {
    fn rank(s: CellState) -> u8 {
        match s {
            CellState::Error => 0,
            CellState::Loading => 1,
            CellState::Unsupported => 2,
            CellState::Data => 3,
        }
    }
    if rank(a) <= rank(b) { a } else { b }
}

// Placeholder states (loading/error/unsupported) get a muted, consistent
// treatment regardless of column; only real data earns the column's own
// color, so a wall of "…" or "n/a" doesn't compete visually with real counts.
pub(super) fn state_color(cell: CellState, data_color: Color) -> Color {
    match cell {
        CellState::Data => data_color,
        CellState::Loading | CellState::Unsupported => THEME.quiet,
        CellState::Error => THEME.error,
    }
}

// A real-but-empty count ("0") is calm, informational data, not something
// worth the column's accent color — only a nonzero, actionable count earns
// it. Combines two observations (e.g. proposals + drafts) by taking the
// more attention-worthy of the two states first.
pub(super) fn count_color<T>(value: &Observation<Vec<T>>, accent: Color) -> Color {
    match cell_state(value) {
        CellState::Data if value.data.as_ref().is_some_and(|v| !v.is_empty()) => accent,
        CellState::Data => THEME.quiet,
        other => state_color(other, accent),
    }
}

pub(super) fn count_color_combined<T, U>(
    a: &Observation<Vec<T>>,
    b: &Observation<Vec<U>>,
    accent: Color,
) -> Color {
    match worse_state(cell_state(a), cell_state(b)) {
        CellState::Data => {
            let any_nonempty = a.data.as_ref().is_some_and(|v| !v.is_empty())
                || b.data.as_ref().is_some_and(|v| !v.is_empty());
            if any_nonempty { accent } else { THEME.quiet }
        }
        other => state_color(other, accent),
    }
}

pub(super) fn count<T>(value: &Observation<Vec<T>>) -> String {
    match cell_state(value) {
        CellState::Unsupported => "n/a".into(),
        CellState::Loading => "…".into(),
        CellState::Error => "!".into(),
        CellState::Data => value.data.as_ref().unwrap().len().to_string(),
    }
}

pub(super) fn spinner_frame(frame: usize) -> &'static str {
    ["·", "∘", "○", "◌", "○", "∘"][frame % 6]
}

pub(super) fn action_message(
    dirty: usize,
    behind: usize,
    failures: usize,
    releases: usize,
    prs: usize,
) -> String {
    if failures > 0 {
        return format!(
            "inspect {failures} failing check{}",
            if failures == 1 { "" } else { "s" }
        );
    }
    if dirty > 0 {
        return format!(
            "clean {dirty} dirty checkout{}",
            if dirty == 1 { "" } else { "s" }
        );
    }
    if behind > 0 {
        return format!(
            "pull {behind} repositor{}",
            if behind == 1 { "y" } else { "ies" }
        );
    }
    if releases > 0 && prs > 0 {
        return format!(
            "review {releases} release{} and {prs} pull request{}",
            if releases == 1 { "" } else { "s" },
            if prs == 1 { "" } else { "s" }
        );
    }
    if releases > 0 {
        return format!(
            "review {releases} release{}",
            if releases == 1 { "" } else { "s" }
        );
    }
    if prs > 0 {
        return format!(
            "review {prs} pull request{}",
            if prs == 1 { "" } else { "s" }
        );
    }
    "all clear".into()
}

pub(super) fn triage(app: &App) -> (usize, usize, usize, usize, usize, usize, String) {
    let mut dirty = 0;
    let mut behind = 0;
    let mut failures = 0;
    let mut prs = 0;
    let mut releases = 0;
    for row in &app.rows {
        if let Some(local) = &row.local.data {
            dirty += usize::from(local.dirty());
            behind += usize::from(local.behind > 0);
        }
        failures += usize::from(ci_failed_confirmed(&row.remote));
        prs += known_count(&row.remote.prs);
        releases += known_count(&row.remote.proposals) + known_count(&row.remote.drafts);
    }
    let actionable = failures + dirty + behind + prs + releases;
    (
        dirty,
        behind,
        failures,
        prs,
        releases,
        actionable,
        action_message(dirty, behind, failures, releases, prs),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Health {
    Error,
    Dirty,
    Behind,
    Loading,
    Calm,
}

pub(super) fn health(row: &RowState) -> Health {
    if cell_state(&row.local) == CellState::Error
        || cell_state(&row.remote.default_branch) == CellState::Error
        || cell_state(&row.remote.ci) == CellState::Error
    {
        return Health::Error;
    }
    match &row.local.data {
        None => Health::Loading,
        Some(local) if local.dirty() => Health::Dirty,
        Some(local) if local.behind > 0 => Health::Behind,
        Some(_) => Health::Calm,
    }
}

pub(super) fn health_glyph(row: &RowState) -> &'static str {
    match health(row) {
        Health::Error => "!",
        Health::Dirty => "◆",
        Health::Behind => "↓",
        Health::Loading if row.local_busy || row.remote_busy => spinner_frame(animation_frame()),
        Health::Loading => "·",
        Health::Calm => "●",
    }
}

pub(super) fn animation_frame() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .saturating_div(140) as usize
}

pub(super) fn status_color(row: &RowState) -> Color {
    match health(row) {
        Health::Error => THEME.error,
        Health::Dirty | Health::Behind => THEME.warning,
        Health::Loading => THEME.quiet,
        Health::Calm => THEME.accent,
    }
}

pub(super) fn ci_color(label: &str) -> Color {
    match label {
        "fail" => THEME.error,
        "running" => THEME.warning,
        "pass" => THEME.accent,
        "!" => THEME.error,
        _ => THEME.quiet, // "n/a", "…", "absent", "other"
    }
}

const CI_RUNNING_MARKERS: &[&str] = &["queued", "pending", "in_progress", "waiting", "requested"];

pub(super) fn ci_label(state: &RemoteState) -> String {
    let observation = &state.ci;
    let v = match cell_state(observation) {
        CellState::Unsupported => return "n/a".into(),
        CellState::Loading => return "…".into(),
        CellState::Error => return "!".into(),
        CellState::Data => observation.data.as_ref().unwrap(),
    };
    if v.is_empty() {
        return "absent".into();
    }
    if v.iter().any(|item| item.failed()) {
        return "fail".into();
    }
    if v.iter()
        .any(|i| CI_RUNNING_MARKERS.iter().any(|s| i.detail.contains(s)))
    {
        return "running".into();
    }
    if v.iter().all(|i| {
        ["success", "neutral", "skipped"]
            .iter()
            .any(|s| i.detail.contains(s))
    }) {
        return "pass".into();
    }
    // Real CI data that doesn't map cleanly to a known conclusion string
    // (e.g. a status context this matcher doesn't recognize yet) — distinct
    // from a fetch failure, so it gets its own label rather than "unknown".
    "other".into()
}

/// The outcome of a check or workflow run, whose detail starts with "status conclusion".
fn check_color(item: &crate::model::Item) -> Color {
    let mut words = item.detail.split_whitespace().take(2);
    if item.failed() {
        THEME.error
    } else if words.any(|word| CI_RUNNING_MARKERS.contains(&word)) {
        THEME.warning
    } else {
        THEME.accent
    }
}

pub(super) fn items(
    label: &str,
    observation: &Observation<Vec<crate::model::Item>>,
) -> Vec<Line<'static>> {
    section(label, observation, |_| THEME.accent)
}

/// A section of the details: a heading with its age, then every item with a bullet.
fn section(
    label: &str,
    observation: &Observation<Vec<crate::model::Item>>,
    color: fn(&crate::model::Item) -> Color,
) -> Vec<Line<'static>> {
    let (title, remark) = match label.find(" (") {
        Some(at) => label.split_at(at),
        None => (label, ""),
    };
    let mut lines = vec![Line::from(vec![
        Span::styled(title.to_string(), heading_style()),
        Span::styled(format!("{remark}  {}", observation.label()), quiet()),
    ])];
    if let Some(error) = &observation.error {
        lines.push(Line::styled(clean(error), Style::default().fg(THEME.error)));
    }
    if let Some(items) = &observation.data {
        if items.is_empty() {
            lines.push(Line::styled("None observed", quiet()));
        }
        for item in items {
            lines.push(Line::from(vec![
                Span::styled("● ", Style::default().fg(color(item))),
                Span::raw(clean(&item.title)),
            ]));
            for text in [&item.detail, &item.url] {
                if !text.is_empty() {
                    lines.push(Line::styled(format!("  {}", clean(text)), quiet()));
                }
            }
        }
    }
    lines
}

const HELP_MAX_WIDTH: u16 = 102;
const HELP_COLUMN_GAP: u16 = 3;
// At this width the modal has enough room for two readable binding columns.
const HELP_TWO_COLUMN_MIN_WIDTH: u16 = 96;

pub(super) fn help_rect(area: Rect, content_height: u16) -> Rect {
    dialog_rect(area, HELP_MAX_WIDTH, content_height)
}

fn dialog_rect(area: Rect, max_width: u16, content_height: u16) -> Rect {
    let available_width = if area.width > 2 {
        area.width - 2
    } else {
        area.width
    };
    let available_height = if area.height > 2 {
        area.height - 2
    } else {
        area.height
    };
    let width = max_width.min(available_width);
    let height = content_height.saturating_add(3).min(available_height);
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

fn draw_accounts_modal(frame: &mut Frame, app: &App) {
    let Mode::Accounts(form) = &app.mode else {
        return;
    };
    let available_width = frame.area().width.saturating_sub(4);
    let available_height = frame.area().height.saturating_sub(4);
    let width = 78.min(available_width);
    let height = 16.min(available_height);
    if width < 30 || height < 8 {
        return;
    }
    let area = Rect::new(
        frame.area().x + frame.area().width.saturating_sub(width) / 2,
        frame.area().y + frame.area().height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .title(" Provider accounts ")
        .title_style(
            Style::default()
                .fg(THEME.accent)
                .add_modifier(Modifier::BOLD),
        )
        .style(pane_style())
        .title_alignment(Alignment::Center)
        .border_style(Style::default().fg(THEME.ruled));
    let mut inner = block.inner(area);
    if width >= 60 && height >= 14 {
        inner = Rect::new(inner.x + 3, inner.y + 1, inner.width - 6, inner.height - 1);
    }
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let rows = app
        .auth_accounts
        .iter()
        .map(|account| {
            format!(
                "{:?}  {}  {}",
                account.provider,
                account.host,
                if account.username.is_empty() {
                    "configured"
                } else {
                    &account.username
                }
            )
        })
        .collect::<Vec<_>>();
    let token_display: String = if form.token.is_empty() {
        "(token hidden)".into()
    } else {
        "(token entered)".into()
    };
    let field = |label: &str, value: &str, active: bool| {
        Line::from(vec![
            Span::styled(
                format!("{label:<9}"),
                Style::default().fg(if active { THEME.accent } else { THEME.quiet }),
            ),
            Span::raw(value.to_string()),
        ])
    };
    let mut lines = vec![Line::styled(
        if rows.is_empty() {
            "No saved accounts".into()
        } else {
            rows.join("\n")
        },
        Style::default().fg(THEME.quiet),
    )];
    lines.push(Line::default());
    lines.push(field(
        "Provider",
        &form.provider,
        form.field == AuthField::Provider,
    ));
    lines.push(field("Host", &form.host, form.field == AuthField::Host));
    lines.push(field(
        "Token",
        &token_display,
        form.field == AuthField::Token,
    ));
    lines.push(Line::default());
    lines.push(Line::styled(
        "Tab/Shift-Tab fields · Enter save · Esc close",
        Style::default().fg(THEME.quiet),
    ));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn help_lines(groups: &[keys::BindingGroup], app: &App, stack_rows: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for group in groups {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(
            group.title,
            Style::default()
                .fg(THEME.secondary)
                .add_modifier(Modifier::BOLD),
        ));
        for binding in group.bindings {
            let available = binding.is_available(app.current().is_some(), app.action_busy);
            let tone = if available { Color::Reset } else { THEME.quiet };
            let description = if available {
                binding.description.to_string()
            } else {
                format!("{} (unavailable)", binding.description)
            };
            let key = Span::styled(
                binding.keys,
                Style::default().fg(if available { THEME.accent } else { THEME.quiet }),
            );
            let description = Span::styled(description, Style::default().fg(tone));
            if stack_rows {
                lines.push(Line::from(key));
                lines.push(Line::from(vec![Span::raw("  "), description]));
            } else {
                lines.push(Line::from(vec![key, Span::raw(" "), description]));
            }
        }
    }
    lines
}

fn wrapped_line_count(lines: &[Line<'static>], width: u16) -> u16 {
    Paragraph::new(lines.to_vec())
        .wrap(Wrap { trim: false })
        .line_count(width) as u16
}

fn draw_help_modal(frame: &mut Frame, app: &mut App) {
    let requested_scroll = match &app.mode {
        Mode::Help { scroll, .. } => *scroll,
        _ => return,
    };
    let two_columns = frame.area().width >= HELP_TWO_COLUMN_MIN_WIDTH;
    let groups = keys::catalog();
    let (left_groups, right_groups) = if two_columns {
        groups.split_at(3)
    } else {
        (groups, &[][..])
    };
    let left_lines = help_lines(left_groups, app, !two_columns);
    let right_lines = help_lines(right_groups, app, false);
    let widest = |lines: &[Line]| lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let left_width = widest(&left_lines);
    let panel_width = help_rect(frame.area(), 0).width;
    let inside = panel_width.saturating_sub(2);
    // Padding only takes columns the text does not need.
    let needed = if two_columns {
        left_width + HELP_COLUMN_GAP + widest(&right_lines)
    } else {
        left_width
    };
    let pad = (inside.saturating_sub(needed) / 2).min(3);
    let content_width = inside - 2 * pad;
    let content_height = if two_columns {
        left_lines.len().max(right_lines.len()) as u16
    } else {
        wrapped_line_count(&left_lines, content_width)
    };
    // A blank row below the title and one above the controls, if all still fits.
    let air = u16::from(content_height + 7 <= frame.area().height);
    let area = help_rect(frame.area(), content_height + 2 * air);
    if area.is_empty() {
        return;
    }

    let panel = Block::bordered()
        .title(" Keyboard help ")
        .title_style(
            Style::default()
                .fg(THEME.accent)
                .add_modifier(Modifier::BOLD),
        )
        .style(pane_style())
        .title_alignment(Alignment::Center)
        .border_style(Style::default().fg(THEME.ruled));
    let inner = panel.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(panel, area);
    let inner = Rect::new(
        inner.x + pad,
        inner.y + air,
        inner.width.saturating_sub(2 * pad),
        inner.height.saturating_sub(air),
    );

    let initial_body_height = inner.height.saturating_sub(1);
    let overflow = content_height > initial_body_height;
    let controls_height = if overflow { 2 } else { 1 }.min(inner.height);
    let body_height = inner.height.saturating_sub(controls_height);
    let max_scroll = content_height.saturating_sub(body_height);
    let scroll = requested_scroll.min(max_scroll);
    if let Mode::Help { scroll: stored, .. } = &mut app.mode {
        *stored = scroll;
    }
    let vertical = Layout::vertical([
        Constraint::Length(body_height),
        Constraint::Length(controls_height),
    ])
    .split(inner);

    if two_columns {
        let columns = Layout::horizontal([
            Constraint::Min(left_width),
            Constraint::Length(HELP_COLUMN_GAP),
            Constraint::Length(widest(&right_lines)),
        ])
        .split(vertical[0]);
        frame.render_widget(Paragraph::new(left_lines).scroll((scroll, 0)), columns[0]);
        frame.render_widget(Paragraph::new(right_lines).scroll((scroll, 0)), columns[2]);
    } else {
        frame.render_widget(
            Paragraph::new(left_lines)
                .wrap(Wrap { trim: false })
                .scroll((scroll, 0)),
            vertical[0],
        );
    }

    let mut controls = vec![Line::styled(
        keys::help_close_hint(),
        Style::default().fg(THEME.accent),
    )];
    if overflow {
        controls.push(Line::styled("↑/↓ scroll", Style::default().fg(THEME.quiet)));
    }
    frame.render_widget(
        Paragraph::new(controls).alignment(Alignment::Center),
        vertical[1],
    );
}

/// Draws text in a bordered dialog in the middle of the screen, with its keys below it.
/// Returns the scroll position brought back within the text.
fn draw_text_dialog(
    frame: &mut Frame,
    title: &str,
    lines: Vec<Line<'static>>,
    controls: &str,
    max_width: u16,
    scroll: u16,
) -> u16 {
    let width = dialog_rect(frame.area(), max_width, 0).width;
    let pad = 2.min(width.saturating_sub(2) / 8);
    let height = wrapped_line_count(&lines, width.saturating_sub(2 + 2 * pad));
    let area = dialog_rect(frame.area(), max_width, height.saturating_add(1));
    if area.height < 3 || area.width < 3 {
        return 0;
    }
    let panel = Block::bordered()
        .title(format!(" {title} "))
        .title_style(
            Style::default()
                .fg(THEME.accent)
                .add_modifier(Modifier::BOLD),
        )
        .title_alignment(Alignment::Center)
        .style(pane_style())
        .border_style(Style::default().fg(THEME.ruled));
    let inner = panel
        .inner(area)
        .inner(ratatui::layout::Margin::new(pad, 0));
    frame.render_widget(Clear, area);
    frame.render_widget(panel, area);
    let [body, last] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
    let furthest = height.saturating_sub(body.height);
    let scroll = scroll.min(furthest);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        body,
    );
    let more = if furthest > 0 {
        " · ↑/↓ scroll"
    } else {
        ""
    };
    frame.render_widget(
        Paragraph::new(Line::styled(
            format!("{controls}{more}"),
            Style::default().fg(THEME.accent),
        ))
        .alignment(Alignment::Center),
        last,
    );
    scroll
}

fn draw_pull_plan(frame: &mut Frame, app: &mut App) {
    let Mode::ConfirmAll(plan) = &mut app.mode else {
        return;
    };
    let count = plan.ready.len();
    let title = format!(
        "Pull {count} repositor{}?",
        if count == 1 { "y" } else { "ies" }
    );
    let entry = |name: &str, detail: String, color: Color| {
        Line::from(vec![
            Span::styled("● ", Style::default().fg(color)),
            Span::styled(clean(name), Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(format!("  {detail}")),
        ])
    };
    let mut lines: Vec<_> = plan
        .ready
        .iter()
        .map(|preview| {
            let branch = clean(&preview.before.branch);
            let detail = format!("{} on {branch}", pull::commits(preview.before.behind));
            entry(&preview.repo.name, detail, THEME.accent)
        })
        .collect();
    let current = |result: &&PullResult| result.outcome == Outcome::UpToDate;
    let up_to_date = plan.others.iter().filter(current).count();
    if plan.others.len() > up_to_date {
        lines.push(Line::default());
        lines.push(Line::styled("Not pulled", heading_style()));
        lines.extend(plan.others.iter().filter(|r| !current(r)).map(|result| {
            let color = match result.outcome {
                Outcome::Failed { .. } => THEME.error,
                _ => THEME.warning,
            };
            entry(&result.name, result.describe().1, color)
        }));
    }
    if up_to_date > 0 {
        lines.push(Line::default());
        lines.push(Line::styled(format!("{up_to_date} up to date"), quiet()));
    }
    let controls = "y pull · n cancel";
    plan.scroll = draw_text_dialog(frame, &title, lines, controls, HELP_MAX_WIDTH, plan.scroll);
}

fn draw_log(frame: &mut Frame, app: &mut App) {
    let Mode::Log { text, scroll } = &mut app.mode else {
        return;
    };
    let lines = text.iter().map(|line| Line::from(line.clone())).collect();
    // Logs have long lines, so this takes the width there is.
    *scroll = draw_text_dialog(
        frame,
        "Failed checks",
        lines,
        "Esc close",
        u16::MAX,
        *scroll,
    );
}

/// What a pane is filled with, if the terminal has backgrounds.
fn pane_style() -> Style {
    THEME
        .panel
        .map_or_else(Style::default, |color| Style::default().bg(color))
}

fn quiet() -> Style {
    Style::default().fg(THEME.quiet)
}

fn heading_style() -> Style {
    Style::default()
        .fg(THEME.secondary)
        .add_modifier(Modifier::BOLD)
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The row between two parts of the screen, drawn as a line where there are no backgrounds.
fn draw_between(frame: &mut Frame, area: Rect) {
    if THEME.panel.is_none() {
        frame.render_widget(
            Paragraph::new("─".repeat(area.width.into())).style(Style::default().fg(THEME.ruled)),
            area,
        );
    }
}

/// What stands between two panes: nothing where their backgrounds differ, else a line.
fn draw_gap(frame: &mut Frame, area: Rect) {
    if THEME.panel.is_none() {
        for y in area.top()..area.bottom() {
            frame
                .buffer_mut()
                .set_string(area.x, y, "│", Style::default().fg(THEME.ruled));
        }
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let repositories = app.visible().len();
    let name = vec![
        Span::styled(" 守", Style::default().fg(THEME.accent)),
        Span::styled(" phrourion", Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(format!(" v{}", env!("CARGO_PKG_VERSION")), quiet()),
    ];
    let status = vec![
        Span::styled(
            clean(app.active_workspace.as_deref().unwrap_or("All")),
            Style::default().fg(THEME.secondary),
        ),
        Span::styled(" · ", quiet()),
        Span::raw(plural(repositories, "repository", "repositories")),
    ];
    let mut field = vec![Span::styled(" ▸ ", Style::default().fg(THEME.accent))];
    let typing = matches!(app.mode, Mode::Filter);
    if app.filter.is_empty() && !typing {
        field.push(Span::styled("/ to filter", quiet()));
    } else {
        field.push(Span::raw(clean(&app.filter)));
    }
    if typing {
        field.push(Span::styled("█", Style::default().fg(THEME.accent)));
    }
    if area.height >= 2 {
        let mut top = name;
        top.push(Span::styled(" · ", quiet()));
        top.extend(status);
        frame.render_widget(
            Paragraph::new(vec![Line::from(top), Line::from(field)]),
            area,
        );
        return;
    }
    let mut left = name;
    left.push(Span::raw("  "));
    left.extend(field);
    let mut status = Line::from(status);
    status.push_span(" ");
    let columns = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(status.width() as u16),
    ])
    .split(area);
    frame.render_widget(Paragraph::new(Line::from(left)), columns[0]);
    frame.render_widget(Paragraph::new(status), columns[1]);
}

/// Repositories per state of health, in the order the bar shows them.
fn health_counts(app: &App) -> [(usize, Color, &'static str); 4] {
    let count = |wanted: &[Health]| {
        app.rows
            .iter()
            .filter(|row| wanted.contains(&health(row)))
            .count()
    };
    [
        (count(&[Health::Calm]), THEME.accent, "calm"),
        (
            count(&[Health::Dirty, Health::Behind]),
            THEME.warning,
            "pending",
        ),
        (count(&[Health::Error]), THEME.error, "error"),
        (count(&[Health::Loading]), THEME.quiet, "loading"),
    ]
}

pub(super) fn health_bar(app: &App, width: usize) -> Line<'static> {
    let counts = health_counts(app);
    shares(&counts.map(|(count, ..)| count), width)
        .into_iter()
        .zip(counts)
        .filter(|(width, _)| *width > 0)
        .map(|(width, (_, color, _))| {
            Span::styled(
                "━".repeat(width),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            )
        })
        .collect()
}

fn health_names(app: &App) -> Line<'static> {
    let mut line = Line::default();
    for (count, color, name) in health_counts(app) {
        if count > 0 {
            if !line.spans.is_empty() {
                line.push_span("  ");
            }
            line.push_span(Span::styled(
                format!("{count} {name}"),
                Style::default().fg(color),
            ));
        }
    }
    line
}

/// A count that is only colored when there is something to do about it.
fn figure(count: usize, text: String, color: Color) -> Span<'static> {
    Span::styled(
        text,
        Style::default().fg(if count > 0 { color } else { THEME.quiet }),
    )
}

fn next_action(app: &App) -> Span<'static> {
    let (_, _, failures, _, _, actionable, action) = triage(app);
    Span::styled(
        action,
        Style::default()
            .fg(if failures > 0 {
                THEME.error
            } else if actionable > 0 {
                THEME.warning
            } else {
                THEME.accent
            })
            .add_modifier(Modifier::BOLD),
    )
}

/// The figures above the list: as many tiles as the width carries.
fn draw_figure_band(frame: &mut Frame, app: &App, area: Rect, layout: &DashboardLayout) {
    let (dirty, behind, failures, prs, releases, ..) = triage(app);
    let bold = |text: String| Line::styled(text, Style::default().add_modifier(Modifier::BOLD));
    let running = app
        .rows
        .iter()
        .filter(|row| ci_label(&row.remote) == "running")
        .count();
    let checkouts = (
        THEME.secondary,
        "CHECKOUTS",
        vec![
            bold(app.rows.len().to_string()),
            Line::styled(
                plural(app.workspaces.len(), "workspace", "workspaces"),
                quiet(),
            ),
        ],
    );
    let checks = (
        if failures > 0 {
            THEME.error
        } else {
            THEME.accent
        },
        "CHECKS",
        vec![
            bold(format!("{failures} failing")),
            Line::styled(format!("{running} running"), quiet()),
        ],
    );
    let mut tiles = vec![
        (THEME.accent, "HEALTH", Vec::new()),
        (
            THEME.warning,
            "LOCAL WORK",
            vec![
                bold(format!("{dirty} dirty")),
                Line::from(figure(behind, format!("{behind} behind"), THEME.warning)),
            ],
        ),
        (
            THEME.secondary,
            "REVIEW",
            vec![
                bold(plural(prs, "PR", "PRs")),
                Line::from(figure(
                    releases,
                    plural(releases, "release", "releases"),
                    THEME.warning,
                )),
            ],
        ),
    ];
    let columns = area.width + 2 * layout.margin;
    if columns >= 140 {
        tiles.push(checks);
    }
    if columns >= 190 {
        tiles.insert(0, checkouts);
    }
    tiles.push((THEME.accent, "NEXT", vec![Line::from(next_action(app))]));

    let shown = tiles.len() as u16;
    let width = (area.width.saturating_sub((shown - 1) * layout.gap)) / shown;
    let indent = layout.indent;
    for (at, (color, label, mut body)) in (0u16..).zip(tiles) {
        let x = area.x + at * (width + layout.gap);
        let wide = if at == shown - 1 {
            area.right().saturating_sub(x)
        } else {
            width
        };
        let tile = Rect::new(x, area.y, wide, area.height);
        frame.render_widget(Block::new().style(pane_style()), tile);
        let inner = Rect::new(
            x + indent,
            tile.y + 1,
            wide.saturating_sub(indent + 1),
            tile.height.saturating_sub(2),
        );
        if label == "HEALTH" {
            let bar = inner.width.saturating_sub(indent - 1);
            body = vec![health_bar(app, bar.into()), health_names(app)];
        }
        for y in tile.top()..tile.bottom() {
            frame
                .buffer_mut()
                .set_string(x, y, "▎", Style::default().fg(color));
        }
        let rows = Layout::vertical([Constraint::Fill(1), Constraint::Length(2)]).split(inner);
        frame.render_widget(Paragraph::new(Line::styled(label, quiet())), rows[0]);
        frame.render_widget(Paragraph::new(body).wrap(Wrap { trim: true }), rows[1]);
    }
}

/// The same figures on one line, the least telling ones last because they are cut first.
fn draw_figure_line(frame: &mut Frame, app: &App, area: Rect) {
    let (dirty, behind, failures, prs, releases, ..) = triage(app);
    let mut line = Line::from(vec![Span::styled(" NEXT ", quiet()), next_action(app)]);
    for span in [
        figure(failures, format!("{failures} failing"), THEME.error),
        figure(dirty, format!("{dirty} dirty"), THEME.warning),
        figure(behind, format!("{behind} behind"), THEME.warning),
        figure(prs, plural(prs, "PR", "PRs"), THEME.secondary),
        figure(
            releases,
            plural(releases, "release", "releases"),
            THEME.warning,
        ),
    ] {
        line.push_span("  ");
        line.push_span(span);
    }
    line.push_span("  ");
    line.extend(health_bar(app, 16));
    frame.render_widget(Paragraph::new(line), area);
}

/// Workspaces with the number of checkouts choosing them lists, and which one is
/// marked: the active one, or the one the picker points at.
fn workspace_counts(app: &App) -> (Vec<(String, usize)>, usize) {
    let counts = app
        .workspace_options()
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let count = app
                .rows
                .iter()
                .filter(|row| {
                    index == 0
                        || row
                            .repo
                            .workspaces
                            .iter()
                            .any(|membership| membership.eq_ignore_ascii_case(&name))
                })
                .count();
            (clean(&name), count)
        })
        .collect();
    let selected = match app.mode {
        Mode::Workspace(index) => index,
        _ => app.active_workspace_index(),
    };
    (counts, selected)
}

fn draw_sidebar(frame: &mut Frame, app: &App, area: Rect, roomy: bool) {
    let (workspaces, selected) = workspace_counts(app);
    frame.render_widget(Block::new().style(pane_style()), area);
    let (pad, blank, end) = if roomy { (1, 3, 2) } else { (0, 2, 1) };
    let inner = Rect::new(
        area.x,
        area.y + pad,
        area.width,
        area.height.saturating_sub(2 * pad),
    );
    let digits = workspaces
        .iter()
        .map(|(_, count)| count.to_string().len())
        .max()
        .unwrap_or(1);
    let room = usize::from(area.width).saturating_sub(blank + end + 1 + digits);
    let mut lines = vec![Line::styled(
        format!("{}WORKSPACES", " ".repeat(blank)),
        heading_style(),
    )];
    lines.extend((0..pad).map(|_| Line::default()));
    let visible = usize::from(inner.height).saturating_sub(lines.len()).max(1);
    let start = selected
        .saturating_sub(visible / 2)
        .min(workspaces.len().saturating_sub(visible));
    for (index, (name, count)) in workspaces.iter().enumerate().skip(start).take(visible) {
        let active = index == selected;
        let mark = if active { "▌" } else { " " };
        let text = if active {
            THEME.selected_text
        } else if *count == 0 {
            quiet()
        } else {
            Style::default()
        };
        lines.push(
            Line::from(vec![
                Span::styled(format!("{mark:<blank$}"), Style::default().fg(THEME.accent)),
                Span::styled(fit(name, room), text),
                Span::styled(
                    format!(" {count:>digits$}{}", " ".repeat(end)),
                    if active {
                        Style::default().fg(THEME.accent)
                    } else {
                        quiet()
                    },
                ),
            ])
            .style(if active {
                THEME.selection
            } else {
                Style::default()
            }),
        );
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Pads or cuts to exactly this many columns.
fn fit(text: &str, columns: usize) -> String {
    let width = Span::raw(text).width();
    if width <= columns {
        return format!("{text}{}", " ".repeat(columns - width));
    }
    let mut cut = String::new();
    for ch in text.chars() {
        let next = format!("{cut}{ch}…");
        if Span::raw(next.as_str()).width() > columns {
            break;
        }
        cut.push(ch);
    }
    if columns > 0 {
        cut.push('…');
    }
    let width = Span::raw(cut.as_str()).width();
    format!("{cut}{}", " ".repeat(columns.saturating_sub(width)))
}

/// One line of entries around the selected one, marking what lies beyond either edge.
fn strip(items: &[String], selected: usize, columns: usize) -> Line<'static> {
    let items: Vec<_> = items.iter().map(|item| format!(" {item} ")).collect();
    let widths: Vec<_> = items
        .iter()
        .map(|item| Span::raw(item.as_str()).width())
        .collect();
    let (from, to) = strip_window(&widths, selected, columns.saturating_sub(2));
    let mut line = Line::from(Span::styled(if from > 0 { "‹" } else { "" }, quiet()));
    for (index, item) in items[from..to].iter().enumerate() {
        line.push_span(if from + index == selected {
            Span::styled(
                item.clone(),
                THEME
                    .selection
                    .fg(THEME.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(item.clone())
        });
    }
    if to < items.len() {
        line.push_span(Span::styled("›", quiet()));
    }
    line
}

fn draw_list(frame: &mut Frame, app: &App, visible: &[usize], area: Rect, roomy: bool) {
    let narrow = area.width < 110;
    struct RowText {
        name: String,
        /// The job behind a failed check, shown when there is room.
        failed_job: Option<String>,
        attention: String,
        attention_color: Color,
        branch: String,
        local: String,
        sync: String,
        prs: String,
        prs_color: Color,
        review: String,
        review_color: Color,
        issues: String,
        issues_color: Color,
        rel_draft: String,
        rel_draft_color: Color,
        ci: String,
        ci_color: Color,
        glyph: &'static str,
        tone: Color,
    }
    let row_texts: Vec<RowText> = visible
        .iter()
        .map(|&i| {
            let r = &app.rows[i];
            let (branch, local, sync) = match &r.local.data {
                Some(s) => (
                    clean(&s.branch),
                    if s.dirty() {
                        format!(
                            "S{} M{} ?{} !{}",
                            s.staged, s.modified, s.untracked, s.conflicts
                        )
                    } else {
                        "clean".into()
                    },
                    s.sync(),
                ),
                None => {
                    let placeholder = match cell_state(&r.local) {
                        CellState::Error => "!",
                        _ => "…",
                    };
                    ("?".into(), r.local.label(), placeholder.into())
                }
            };
            let local = if r.local.error.is_some() {
                r.local.label()
            } else {
                local
            };
            let ci = ci_label(&r.remote);
            let ci_color = ci_color(&ci);
            let (attention_priority, attention) = r.attention();
            RowText {
                name: clean(&r.repo.name),
                failed_job: r.failed_job().filter(|_| attention == "CI failed"),
                attention,
                attention_color: attention_priority_color(attention_priority),
                branch,
                local,
                sync,
                prs: count(&r.remote.prs),
                prs_color: count_color(&r.remote.prs, THEME.secondary),
                review: count(&r.remote.review_requests),
                review_color: count_color(&r.remote.review_requests, THEME.secondary),
                issues: count(&r.remote.issues),
                issues_color: count_color(&r.remote.issues, THEME.accent),
                rel_draft: format!(
                    "{} / {}",
                    count(&r.remote.proposals),
                    count(&r.remote.drafts)
                ),
                rel_draft_color: count_color_combined(
                    &r.remote.proposals,
                    &r.remote.drafts,
                    THEME.warning,
                ),
                ci,
                ci_color,
                glyph: health_glyph(r),
                tone: status_color(r),
            }
        })
        .collect();
    let column_width = |header: &str, get: fn(&RowText) -> &str| -> u16 {
        row_texts
            .iter()
            .map(|r| Span::raw(get(r)).width())
            .max()
            .unwrap_or(0)
            .max(header.len()) as u16
    };
    let left = |s: &'static str| Cell::from(s);
    let right_heading = |s: &'static str| Cell::from(Line::from(s).alignment(Alignment::Right));
    // Every column but the first two, which take what these leave.
    let mut headings = Vec::new();
    let mut fixed = Vec::new();
    for (name, get, wide_only) in [
        ("LOCAL", (|r| &r.local) as fn(&RowText) -> &str, true),
        ("SYNC*", |r| &r.sync, false),
        ("PRS", |r| &r.prs, true),
        ("REVIEW", |r| &r.review, true),
        ("ISSUES", |r| &r.issues, true),
        ("REL / DRAFT", |r| &r.rel_draft, true),
        ("CI", |r| &r.ci, true),
    ] {
        if !narrow || !wide_only {
            headings.push(right_heading(name));
            fixed.push(column_width(name, get));
        }
    }
    let attention_width = column_width("ATTENTION", |r| &r.attention);
    let spacing = if area.width >= 125 || (narrow && area.width >= 60) {
        2
    } else {
        1
    };
    let mut names = vec![left("  REPOSITORY"), left("ATTENTION")];
    let mut widths = vec![Constraint::Fill(1), Constraint::Length(attention_width)];
    if !narrow {
        // The name is whole before the branch gets anything beyond a readable minimum.
        let taken = 2 + 1 + attention_width + fixed.iter().sum::<u16>() + 9 * spacing;
        let wanted = column_width("REPOSITORY", |r| &r.name).saturating_add(2);
        let most = area.width.saturating_sub(taken + 8).max(12);
        widths[0] = Constraint::Length(wanted.min(most).min(40));
        names.push(left("BRANCH"));
        widths.push(Constraint::Fill(1));
    }
    names.extend(headings);
    // What the fixed columns leave to the one that fills the row: the branch, else the name.
    let gaps = spacing * names.len().saturating_sub(1) as u16;
    let taken = 1 + 2 + attention_width + fixed.iter().sum::<u16>() + gaps;
    let rest = area.width.saturating_sub(taken);
    let (name_columns, branch_columns) = match widths[0] {
        Constraint::Length(name) => (name, rest.saturating_sub(name)),
        _ => (rest, 0),
    };
    // What a long branch does not need tells which job failed.
    let branch_width = column_width("BRANCH", |r| &r.branch).min(30);
    let spare = branch_columns.saturating_sub(branch_width);
    let detail_width = row_texts
        .iter()
        .filter_map(|r| r.failed_job.as_ref())
        .map(|job| Span::raw(format!("CI failed · {job}")).width() as u16)
        .max()
        .map_or(0, |wanted| {
            wanted.saturating_sub(attention_width).min(spare)
        });
    let detail_width = if detail_width < 12 { 0 } else { detail_width };
    let branch_columns = branch_columns - detail_width;
    widths[1] = Constraint::Length(attention_width + detail_width);
    widths.extend(fixed.into_iter().map(Constraint::Length));

    let rows = row_texts.into_iter().enumerate().map(|(index, r)| {
        let selected = index == app.selected;
        let tone = |color: Color| {
            Style::default().fg(if selected && color == THEME.quiet {
                THEME.quiet_selected
            } else {
                color
            })
        };
        let right = |s: String, color: Color| {
            Cell::from(Line::from(s).alignment(Alignment::Right).style(tone(color)))
        };
        let name_style = if selected {
            THEME.selected_text
        } else {
            Style::default()
        };
        let mut cells = vec![
            Cell::from(Line::from(vec![
                Span::styled(format!("{} ", r.glyph), tone(r.tone)),
                Span::styled(
                    fit(&r.name, name_columns.saturating_sub(2).into()),
                    name_style,
                ),
            ])),
            Cell::from(match r.failed_job.filter(|_| detail_width > 0) {
                Some(job) => fit(
                    &format!("{} · {job}", r.attention),
                    (attention_width + detail_width).into(),
                ),
                None => r.attention,
            })
            .style(tone(r.attention_color)),
        ];
        // A calm row has nothing to say, so its state stays in the background.
        let state = if r.tone == THEME.accent {
            THEME.quiet
        } else {
            r.tone
        };
        if !narrow {
            cells.push(
                Cell::from(fit(&r.branch, branch_columns.into())).style(tone(THEME.secondary)),
            );
            cells.push(right(r.local, state));
        }
        cells.push(right(r.sync, state));
        if !narrow {
            cells.extend([
                right(r.prs, r.prs_color),
                right(r.review, r.review_color),
                right(r.issues, r.issues_color),
                right(r.rel_draft, r.rel_draft_color),
                right(r.ci, r.ci_color),
            ]);
        }
        let row = Row::new(cells);
        match THEME.zebra {
            Some(color) if index % 2 == 1 => row.style(Style::default().bg(color)),
            _ => row,
        }
    });
    let pad = u16::from(roomy);
    let table_area = Rect::new(
        area.x,
        area.y + pad.min(area.height),
        area.width,
        area.height.saturating_sub(pad),
    );
    // One column stays free, so nothing touches the edge of the pane.
    let inside = Rect::new(
        table_area.x,
        table_area.y,
        table_area.width.saturating_sub(1),
        table_area.height,
    );
    let table = Table::new(rows, widths)
        .header(Row::new(names).style(heading_style()).bottom_margin(pad))
        .column_spacing(spacing)
        .row_highlight_style(THEME.selection)
        .highlight_spacing(HighlightSpacing::Always)
        .highlight_symbol(Span::styled("▌ ", Style::default().fg(THEME.accent)));
    let mut state = TableState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(table, inside, &mut state);

    let first = table_area.y + 1 + pad;
    let shown = usize::from(table_area.bottom().saturating_sub(first));
    let (from, to) = scroll_thumb(state.offset(), shown, visible.len());
    for row in 0..shown.min(visible.len()) {
        let y = first + row as u16;
        // Carry the background of the row over the free column.
        if inside.width > 0 && table_area.width > inside.width {
            let background = frame.buffer_mut()[(inside.right() - 1, y)].bg;
            frame.buffer_mut()[(inside.right(), y)].set_bg(background);
        }
        if (from..to).contains(&row) && state.offset() + row != app.selected {
            frame.buffer_mut().set_string(table_area.x, y, "┃", quiet());
        }
    }
}

fn fact(label: &str, value: impl Into<String>) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label}: "), quiet()),
        Span::raw(value.into()),
    ])
}

fn repository_facts(row: &RowState) -> Vec<Line<'static>> {
    let default_branch = &row.remote.default_branch;
    let placeholder = match cell_state(default_branch) {
        CellState::Error => "!",
        _ => "…",
    };
    let mut branch = fact(
        "Default branch",
        clean(default_branch.data.as_deref().unwrap_or(placeholder)),
    );
    branch.push_span(Span::styled(
        format!("  {}", default_branch.label()),
        quiet(),
    ));
    vec![
        fact("Folder", clean(&row.repo.path.display().to_string())),
        fact("Remote", clean(&row.repo.remote)),
        fact(
            "Project",
            format!(
                "{}/{}",
                clean(&row.repo.identity.host),
                clean(&row.repo.identity.project)
            ),
        ),
        branch,
        fact(
            "Workspaces",
            if row.repo.workspaces.is_empty() {
                "-".into()
            } else {
                clean(&row.repo.workspaces.join(", "))
            },
        ),
        fact(
            "Last fetch",
            row.fetched
                .map(|t| format!("{}s ago", t.elapsed().as_secs()))
                .unwrap_or_else(|| "not fetched this session".into()),
        ),
        Line::styled("*Sync uses Git tracking refs.", quiet()),
    ]
}

const TABS: [&str; 6] = [
    "1 State",
    "2 Branches",
    "3 PRs",
    "4 Issues",
    "5 Releases",
    "6 Actions",
];

/// The problems of the repository, for the top of the State tab.
fn problem_lines(row: &RowState) -> Vec<Line<'static>> {
    // Problems of Git itself follow with the local state.
    let found: Vec<_> = problems(&row.local, &row.remote)
        .into_iter()
        .filter(|problem| problem.kind != Kind::LocalError)
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let logs = found.iter().any(|problem| problem.failure.is_some());
    let hint = if logs { "  e shows the log" } else { "" };
    let mut lines = vec![Line::from(vec![
        Span::styled("Problems", heading_style()),
        Span::styled(hint, quiet()),
    ])];
    for problem in found {
        let mut told = problem.lines().into_iter();
        lines.extend(told.next().map(|heading| {
            Line::from(vec![
                Span::styled("● ", Style::default().fg(THEME.error)),
                Span::raw(heading),
            ])
        }));
        lines.extend(told.map(Line::from));
    }
    lines
}

fn tab_lines(app: &App, row: &RowState) -> Vec<Line<'static>> {
    let error = |text: &str| Line::styled(clean(text), Style::default().fg(THEME.error));
    let bullet = |text: &str, color: Color| {
        Line::from(vec![
            Span::styled("● ", Style::default().fg(color)),
            Span::raw(clean(text)),
        ])
    };
    let mut sections: Vec<Vec<Line<'static>>> = Vec::new();
    match app.tab {
        0 => {
            let mut lines = Vec::new();
            if let Some(s) = &row.local.data {
                lines.push(fact("HEAD", clean(&s.head)));
                lines.push(fact("Upstream", clean(&s.upstream)));
                lines.push(fact("Operation in progress", s.operation.to_string()));
                lines.extend(s.changes.iter().map(|c| bullet(c, THEME.warning)));
            }
            lines.extend(row.local.error.as_deref().map(error));
            sections.push(lines);
            sections.push(section(
                "Default branch checks",
                &row.remote.ci,
                check_color,
            ));
        }
        1 => {
            let mut lines = vec![Line::styled(
                "Local and cached remote-tracking branches",
                heading_style(),
            )];
            if let Some(s) = &row.local.data {
                lines.extend(s.branches.iter().map(|b| bullet(b, THEME.secondary)));
            }
            sections.push(lines);
            sections.push(items("Remote branches", &row.remote.branches));
        }
        2 => {
            sections.push(items(
                "Open pull requests (open in browser for head checks)",
                &row.remote.prs,
            ));
            sections.push(items("Awaiting your review", &row.remote.review_requests));
        }
        3 => {
            let label = if row.repo.issue_labels.is_empty() {
                "Open issues (configure issue_labels to filter)".to_string()
            } else {
                format!(
                    "Open issues (filtered by label: {})",
                    clean(&row.repo.issue_labels.join(", "))
                )
            };
            sections.push(items(&label, &row.remote.issues));
        }
        4 => {
            sections.push(items("Release proposals", &row.remote.proposals));
            sections.push(items("Draft releases", &row.remote.drafts));
            sections.push(section(
                "Publication workflows (configure release_workflows to enable)",
                &row.remote.publication,
                check_color,
            ));
            sections.push(items("Published releases", &row.remote.published));
        }
        _ if app.log.is_empty() => {
            sections.push(vec![Line::styled("No actions this session", quiet())]);
        }
        _ => sections.extend(
            app.log
                .iter()
                .map(|entry| entry.lines().map(|l| Line::from(clean(l))).collect()),
        ),
    }
    join_sections(sections)
}

fn join_sections(sections: Vec<Vec<Line<'static>>>) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for section in sections.into_iter().filter(|section| !section.is_empty()) {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(section);
    }
    lines
}

/// Fills a card and returns the part of it that holds text.
fn draw_card(frame: &mut Frame, area: Rect, layout: &DashboardLayout) -> Rect {
    frame.render_widget(Block::new().style(pane_style()), area);
    let (x, y) = (layout.indent, u16::from(layout.roomy));
    Rect::new(
        area.x + x,
        area.y + y,
        area.width.saturating_sub(2 * x),
        area.height.saturating_sub(2 * y),
    )
}

/// Draws the text of a card from this line on. What goes on below it is counted on the
/// last row, with the key that gets there.
fn draw_card_text(
    frame: &mut Frame,
    lines: Vec<Line<'static>>,
    scroll: u16,
    key: &str,
    area: Rect,
) {
    let text = Paragraph::new(lines).wrap(Wrap { trim: false });
    let left = text
        .line_count(area.width)
        .saturating_sub(usize::from(scroll) + usize::from(area.height));
    if left == 0 || area.is_empty() {
        frame.render_widget(text.scroll((scroll, 0)), area);
        return;
    }
    let [above, last] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    frame.render_widget(text.scroll((scroll, 0)), above);
    frame.render_widget(
        Paragraph::new(Line::styled(
            format!("… {} more lines{key}", left + 1),
            quiet(),
        )),
        last,
    );
}

fn draw_cards(frame: &mut Frame, app: &App, row: &RowState, area: Rect, layout: &DashboardLayout) {
    let mut details_area = area;
    let beside = layout.facts_width > 0;
    if beside {
        let columns = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(layout.gap),
            Constraint::Length(layout.facts_width),
        ])
        .split(area);
        details_area = columns[0];
        draw_gap(frame, columns[1]);
        let inner = draw_card(frame, columns[2], layout);
        let mut lines = vec![Line::styled("REPOSITORY", heading_style()), Line::default()];
        lines.extend(repository_facts(row));
        draw_card_text(frame, lines, 0, "", inner);
    }
    let inner = draw_card(frame, details_area, layout);
    let mut head = Vec::new();
    if inner.height >= 8 {
        let mut title = Line::from(Span::styled(
            clean(&row.repo.name),
            Style::default().add_modifier(Modifier::BOLD),
        ));
        if let Some(local) = &row.local.data {
            title.push_span(Span::styled(" · ", quiet()));
            title.push_span(Span::styled(
                clean(&local.branch),
                Style::default().fg(THEME.secondary),
            ));
        }
        let (priority, reason) = row.attention();
        if !reason.is_empty() {
            title.push_span(Span::styled(" · ", quiet()));
            title.push_span(Span::styled(
                reason,
                Style::default().fg(attention_priority_color(priority)),
            ));
        }
        head.push(title);
    }
    head.push(strip(
        &TABS.map(String::from),
        app.tab.min(TABS.len() - 1),
        inner.width.into(),
    ));
    if inner.height >= 6 {
        head.push(Line::default());
    }
    let parts =
        Layout::vertical([Constraint::Length(head.len() as u16), Constraint::Fill(1)]).split(inner);
    frame.render_widget(Paragraph::new(head), parts[0]);
    let mut lines = tab_lines(app, row);
    if !beside {
        lines = join_sections(vec![repository_facts(row), lines]);
    }
    if app.tab == 0 {
        // First, so that they show without scrolling on a small screen.
        lines = join_sections(vec![problem_lines(row), lines]);
    }
    draw_card_text(frame, lines, app.scroll, ", PageDown scrolls", parts[1]);
}

fn draw_empty(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines = vec![
        Line::default(),
        Line::styled(
            " No repositories in this view",
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Line::default(),
    ];
    let mut hints = vec![
        ("w", "switch workspace"),
        ("n", "create a workspace"),
        ("a", "add a checkout"),
    ];
    if !app.filter.is_empty() {
        hints.insert(0, ("/", "change the filter"));
    }
    for (key, label) in hints {
        lines.push(Line::from(vec![
            Span::styled(format!(" {key}"), Style::default().fg(THEME.accent)),
            Span::styled(format!("  {label}"), quiet()),
        ]));
    }
    lines.push(Line::default());
    lines.push(Line::styled(
        " Or run phrourion discover PATH to find checkouts.",
        quiet(),
    ));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

/// What the footer says while something other than browsing goes on.
fn prompt_line(app: &App) -> Option<Line<'static>> {
    let accent = Style::default().fg(THEME.accent);
    let warning = Style::default().fg(THEME.warning);
    let (text, style) = match &app.mode {
        Mode::Add(s) => (
            format!(
                "Add: PATH | REMOTE (Tab completes): {}  [Enter save / Esc cancel]",
                clean(s)
            ),
            accent,
        ),
        Mode::Filter => ("Type filter, Enter done, Esc clear".into(), accent),
        Mode::Workspace(index) => (
            format!(
                "Workspace: {}  [j/k select / Enter switch / Esc cancel]",
                app.workspace_options()
                    .iter()
                    .enumerate()
                    .map(|(i, name)| if i == *index {
                        format!("[{}]", clean(name))
                    } else {
                        clean(name)
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            accent,
        ),
        Mode::CreateWorkspace(s) => (
            format!("Create workspace: {}  [Enter save / Esc cancel]", clean(s)),
            accent,
        ),
        Mode::AddWorkspace(s) => (
            format!(
                "Add selected repo to workspace (blank = active): {}  [Enter save / Esc cancel]",
                clean(s)
            ),
            accent,
        ),
        Mode::RemoveWorkspace(s) => (
            format!(
                "Remove selected repo from workspace (blank = active): {}  [Enter save / Esc cancel]",
                clean(s)
            ),
            accent,
        ),
        Mode::Confirm(p) => (
            format!(
                "Pull {} [{}] {} -> {} ({} commits)? y / n",
                clean(&p.repo.path.display().to_string()),
                clean(&p.before.branch),
                &p.before.head[..7.min(p.before.head.len())],
                &p.target[..7.min(p.target.len())],
                p.before.behind
            ),
            warning,
        ),
        Mode::ConfirmAll(_) => ("Pull the listed repositories? y / n".into(), warning),
        Mode::Log { .. } => ("Esc close / Up Down PageUp PageDown scroll".into(), accent),
        Mode::Checkout(s) => (
            format!(
                "Checkout PR number: {}  [Enter preview / Esc cancel]",
                clean(s)
            ),
            accent,
        ),
        Mode::ConfirmCheckout(p) => (
            format!(
                "Checkout PR #{} as {} in {}? y / n",
                p.number,
                clean(&p.branch),
                clean(&p.repo.path.display().to_string())
            ),
            warning,
        ),
        Mode::Remove(name) => (
            format!("Remove {} from registry only? y / n", clean(name)),
            warning,
        ),
        Mode::Accounts(_) => (
            "Accounts: Tab fields / Enter save / Esc close".into(),
            accent,
        ),
        Mode::Help { .. } => (keys::help_close_hint(), accent),
        Mode::Normal if app.quitting => (
            "Quitting when the pull is done; press q again to stop it now".into(),
            warning,
        ),
        Mode::Normal if app.action_busy => (
            format!(
                "{} action running... monitoring remains available",
                spinner_frame(animation_frame())
            ),
            accent,
        ),
        Mode::Normal => return None,
    };
    Some(Line::styled(format!(" {text}"), style))
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let prompt = prompt_line(app);
    let last = match prompt {
        Some(_) => String::new(),
        None => app
            .log
            .last()
            .map(|s| clean(s.lines().next().unwrap_or("")))
            .unwrap_or_default(),
    };
    let status = Line::styled(format!(" {last}"), quiet());
    let hints = prompt.unwrap_or_else(|| {
        let mut line = Line::from(" ");
        for (index, shortcut) in keys::compact_footer_hint().split(" · ").enumerate() {
            if index > 0 {
                line.push_span("   ");
            }
            let (key, label) = shortcut.split_at(shortcut.find(' ').unwrap_or(shortcut.len()));
            line.push_span(Span::styled(
                key.to_string(),
                Style::default().fg(THEME.accent),
            ));
            line.push_span(Span::styled(label.to_string(), quiet()));
        }
        line
    });
    let signature = Line::styled("aranea.dev ", quiet());
    // The signature goes where it is not in the way: beside the hints, else beside the status.
    let free = |line: &Line| usize::from(area.width) >= line.width() + 2 + signature.width();
    let row = if free(&hints) {
        Some(1)
    } else if free(&status) {
        Some(0)
    } else {
        None
    };
    frame.render_widget(Paragraph::new(vec![status, hints]), area);
    if let Some(row) = row.filter(|row| *row < area.height) {
        let width = signature.width() as u16;
        frame.render_widget(
            Paragraph::new(signature),
            Rect::new(area.right() - width, area.y + row, width, 1),
        );
    }
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let screen = frame.area();
    let visible = app.visible();
    let workspace_columns = if app.workspaces.is_empty() {
        0
    } else {
        workspace_counts(app)
            .0
            .iter()
            .map(|(name, count)| Span::raw(name.as_str()).width() + count.to_string().len())
            .max()
            .unwrap_or(0)
    };
    let layout = dashboard_layout(screen.width, screen.height, workspace_columns);
    // Header and footer bring a column of space of their own, which ends at the margin.
    let inset = layout.margin.saturating_sub(1);
    let inside = |area: Rect| Rect {
        x: screen.x + layout.margin,
        width: screen.width - 2 * layout.margin,
        ..area
    };
    let mut y = screen.y;
    // Hands out the next rows from the top, never beyond the bottom of the screen.
    let mut take = |rows: u16| {
        let height = rows.min(screen.bottom() - y);
        let area = Rect::new(screen.x + inset, y, screen.width - 2 * inset, height);
        y += height;
        area
    };
    draw_header(frame, app, take(layout.header_rows));
    if layout.figures == Figures::Line {
        draw_figure_line(frame, app, take(1));
    }
    if layout.workspaces == Workspaces::Strip {
        let (workspaces, selected) = workspace_counts(app);
        let items: Vec<_> = workspaces
            .iter()
            .map(|(name, count)| format!("{name} {count}"))
            .collect();
        let area = take(1);
        frame.render_widget(
            Paragraph::new(strip(&items, selected, area.width.into())),
            area,
        );
    }
    if screen.height >= 18 {
        draw_between(frame, inside(take(1)));
    }
    if layout.figures == Figures::Band {
        draw_figure_band(frame, app, inside(take(band_rows(layout.roomy))), &layout);
        draw_between(frame, inside(take(1)));
    }
    let body = inside(take(layout.body_rows));
    if layout.airy {
        draw_between(frame, inside(take(1)));
    }
    draw_footer(frame, app, take(FOOTER_ROWS));

    let mut main = Rect {
        width: layout.main_width,
        ..body
    };
    if layout.workspaces == Workspaces::Sidebar {
        let sidebar = Rect::new(main.x, body.y, layout.sidebar_width, body.height);
        draw_sidebar(frame, app, sidebar, layout.roomy);
        draw_gap(
            frame,
            Rect::new(sidebar.right(), body.y, layout.gap, body.height),
        );
        main.x = sidebar.right() + layout.gap;
    }
    if let Some(index) = app.current() {
        let list = Rect::new(main.x, main.y, main.width, layout.list_rows);
        draw_list(frame, app, &visible, list, layout.roomy);
        if layout.card_rows > 0 {
            draw_between(frame, Rect::new(main.x, list.bottom(), main.width, 1));
            let cards = Rect::new(main.x, list.bottom() + 1, main.width, layout.card_rows);
            draw_cards(frame, app, &app.rows[index], cards, &layout);
        }
    } else {
        draw_empty(frame, app, main);
    }
    draw_help_modal(frame, app);
    draw_accounts_modal(frame, app);
    draw_pull_plan(frame, app);
    draw_log(frame, app);
}
