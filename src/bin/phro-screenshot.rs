use anyhow::{Context, Result, bail};
use phrourion::{
    git::{self, LocalState},
    model::{Item, Observation, ProviderKind, Remote, RemoteState, Repo, clean},
    registry, tui,
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Cell,
    style::{Color, Modifier},
};
use serde::Deserialize;
use std::{env, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScreenshotMode {
    Dashboard,
    Help,
}

impl ScreenshotMode {
    fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "dashboard" => Ok(Self::Dashboard),
            "help" => Ok(Self::Help),
            other => anyhow::bail!("unknown screenshot mode: {other}"),
        }
    }
}

#[derive(Debug, Deserialize)]
struct ScreenshotFixture {
    dashboard: Vec<ScreenshotFrame>,
    help: Vec<ScreenshotFrame>,
}

#[derive(Debug, Deserialize)]
struct ScreenshotFrame {
    label: String,
    repos: Vec<ScreenshotRepo>,
}

#[derive(Debug, Deserialize)]
struct ScreenshotRepo {
    name: String,
    #[serde(default)]
    workspaces: Vec<String>,
    local: Option<ScreenshotLocalState>,
    remote: ScreenshotRemoteState,
}

#[derive(Debug, Deserialize)]
struct ScreenshotLocalState {
    branch: String,
    head: String,
    #[serde(default)]
    upstream: String,
    #[serde(default)]
    ahead: usize,
    #[serde(default)]
    behind: usize,
    #[serde(default)]
    modified: usize,
    #[serde(default)]
    untracked: usize,
    #[serde(default)]
    conflicts: usize,
}

#[derive(Debug, Deserialize)]
struct ScreenshotRemoteState {
    #[serde(default)]
    prs: usize,
    #[serde(default)]
    review_requests: usize,
    #[serde(default)]
    issues: usize,
    #[serde(default)]
    proposals: usize,
    #[serde(default)]
    drafts: usize,
    ci: String,
}

impl ScreenshotFixture {
    fn frame(&self, mode: ScreenshotMode, index: usize) -> Result<&ScreenshotFrame> {
        let frames = match mode {
            ScreenshotMode::Dashboard => &self.dashboard,
            ScreenshotMode::Help => &self.help,
        };
        frames.get(index).with_context(|| {
            format!(
                "Screenshot frame {index} is out of range for {} ({} frames)",
                match mode {
                    ScreenshotMode::Dashboard => "dashboard",
                    ScreenshotMode::Help => "help",
                },
                frames.len()
            )
        })
    }
}

impl ScreenshotFrame {
    fn app_for_mode(&self, mode: ScreenshotMode, frame_index: usize) -> tui::App {
        let _frame_label = &self.label;
        let mut workspaces: Vec<String> = self
            .repos
            .iter()
            .flat_map(|repo| repo.workspaces.clone())
            .collect();
        workspaces.sort();
        workspaces.dedup();
        let repos = self
            .repos
            .iter()
            .map(|repo| Repo {
                id: format!("fixture-{}", repo.name),
                name: repo.name.clone(),
                path: PathBuf::from(format!("/fixtures/{}", repo.name)),
                remote: "origin".into(),
                identity: Remote {
                    kind: ProviderKind::Github,
                    host: "github.com".into(),
                    project: format!("AraneaDev/{}", repo.name),
                },
                enabled: true,
                release_workflows: Vec::new(),
                release_labels: Vec::new(),
                issue_labels: Vec::new(),
                workspaces: repo.workspaces.clone(),
            })
            .collect();
        let mut app = tui::App::with_registry(registry::Registry {
            repos,
            workspaces,
            ..registry::Registry::default()
        });
        for (row, fixture_repo) in app.rows.iter_mut().zip(&self.repos) {
            row.local = fixture_repo
                .local
                .as_ref()
                .map(|state| observed(state.local_state()))
                .unwrap_or_default();
            row.remote = fixture_repo.remote.remote_state();
        }
        if mode == ScreenshotMode::Help && frame_index > 0 {
            app.open_help();
        }
        app
    }
}

/// A fixture value from the near future, so its age stays "0s ago" however long drawing takes.
fn observed<T>(value: T) -> Observation<T> {
    let mut observation = Observation::success(value);
    observation.observed = observation.observed.map(|seconds| seconds + 3600);
    observation
}

impl ScreenshotLocalState {
    fn local_state(&self) -> LocalState {
        LocalState {
            branch: self.branch.clone(),
            head: self.head.clone(),
            upstream: self.upstream.clone(),
            ahead: self.ahead,
            behind: self.behind,
            modified: self.modified,
            untracked: self.untracked,
            conflicts: self.conflicts,
            ..LocalState::default()
        }
    }
}

impl ScreenshotRemoteState {
    fn remote_state(&self) -> RemoteState {
        let observation = |count: usize, prefix: &str| {
            observed(
                (0..count)
                    .map(|index| Item {
                        title: format!("{prefix} {index}"),
                        detail: "fixture".into(),
                        url: "https://example.invalid/fixture".into(),
                        ..Default::default()
                    })
                    .collect(),
            )
        };
        let ci = match self.ci.as_str() {
            "loading" => Observation::default(),
            state => {
                let check = |name: &str, conclusion: &str| Item {
                    title: name.into(),
                    detail: format!("completed {conclusion}"),
                    url: "https://example.com/checks".into(),
                    ..Default::default()
                };
                let tests = if state == "fail" {
                    "failure"
                } else {
                    "success"
                };
                observed(vec![
                    check("ci / test", tests),
                    check("ci / lint", "success"),
                    check("ci / docs", "success"),
                ])
            }
        };
        RemoteState {
            default_branch: if self.ci == "loading" {
                Observation::default()
            } else {
                observed("main".into())
            },
            branches: observation(0, "branch"),
            prs: observation(self.prs, "PR"),
            review_requests: observation(self.review_requests, "review"),
            issues: observation(self.issues, "issue"),
            proposals: observation(self.proposals, "release"),
            drafts: observation(self.drafts, "draft"),
            published: observation(0, "published"),
            ci,
            publication: observation(0, "publication"),
        }
    }
}

fn load_fixture() -> Result<ScreenshotFixture> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/screenshots/frames.json");
    let text = fs::read_to_string(&path)
        .with_context(|| format!("Cannot read screenshot fixture {}", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| format!("Cannot parse screenshot fixture {}", path.display()))
}

fn color(value: Color) -> String {
    match value {
        Color::Reset | Color::White => "#edf3f6",
        Color::Black => "#20252e",
        Color::Red => "#bf616a",
        Color::Green => "#a3be8c",
        Color::Yellow => "#ebcb8b",
        Color::Blue => "#81a1c1",
        Color::Magenta => "#b48ead",
        Color::Cyan => "#88c0d0",
        Color::Gray => "#7b88a1",
        Color::DarkGray => "#4c566a",
        Color::LightRed => "#d08770",
        Color::LightGreen => "#a3be8c",
        Color::LightYellow => "#ebcb8b",
        Color::LightBlue => "#81a1c1",
        Color::LightMagenta => "#b48ead",
        Color::LightCyan => "#8fbcbb",
        Color::Rgb(r, g, b) => return format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(index @ 16..=231) => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
            let index = index - 16;
            let (r, g, b) = (level(index / 36), level(index / 6 % 6), level(index % 6));
            return format!("#{r:02x}{g:02x}{b:02x}");
        }
        Color::Indexed(index @ 232..) => {
            let gray = 8 + 10 * (index - 232);
            return format!("#{gray:02x}{gray:02x}{gray:02x}");
        }
        Color::Indexed(_) => "#d8dee9",
    }
    .into()
}

fn escape(cell: &Cell) -> String {
    clean(cell.symbol())
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Columns and rows to draw, from a value such as 80x24.
fn screen_size(value: Option<&str>) -> Result<(u16, u16)> {
    let Some(value) = value else {
        return Ok((192, 54));
    };
    let (columns, rows) = value
        .split_once('x')
        .context("Screenshot size must look like 160x45")?;
    Ok((columns.parse()?, rows.parse()?))
}

fn render_svg(app: &mut tui::App) -> Result<String> {
    let (columns, rows) = screen_size(env::var("PHROURION_SCREENSHOT_SIZE").ok().as_deref())?;
    // The default is exactly 16:9, so it scales to 1920x1080 without borders.
    let backend = TestBackend::new(columns, rows);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| tui::draw(frame, app))?;
    let buffer = terminal.backend().buffer();
    let width = buffer.area.width as usize * 8;
    let height = buffer.area.height as usize * 16;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    svg.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#08090b\"/>");
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let cell = &buffer[(x, y)];
            if cell.bg != Color::Reset {
                svg.push_str(&format!(
                    r#"<rect x="{}" y="{}" width="8" height="16" fill="{}"/>"#,
                    x * 8,
                    y * 16,
                    color(cell.bg)
                ));
            }
            if cell.symbol() != " " {
                svg.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" fill=\"{}\" font-family=\"monospace\" font-size=\"13\" font-weight=\"{}\">{}</text>",
                    x * 8,
                    y * 16 + 13,
                    color(cell.fg),
                    if cell.modifier.contains(Modifier::BOLD) {
                        "bold"
                    } else {
                        "normal"
                    },
                    escape(cell)
                ));
            }
        }
    }
    svg.push_str("</svg>\n");
    Ok(svg)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let fixture_mode = args.first().map(String::as_str) == Some("--fixture");
    let (output, mut app, live) = if fixture_mode {
        if args.len() != 5 || args[2] != "--frame" {
            bail!("Usage: --fixture <dashboard|help> --frame <index> <output>");
        }
        let mode = ScreenshotMode::parse(&args[1])?;
        let frame_index: usize = args[3].parse().context("Frame index must be an integer")?;
        let fixture = load_fixture()?;
        let app = fixture
            .frame(mode, frame_index)?
            .app_for_mode(mode, frame_index);
        (PathBuf::from(&args[4]), app, false)
    } else {
        let mut positional = args.into_iter();
        let config = match positional.next() {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => registry::config_path()?,
        };
        let output = positional
            .next()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("docs/screenshots/dashboard.svg"));
        let mode = ScreenshotMode::parse(positional.next().as_deref().unwrap_or("dashboard"))?;
        let mut app = tui::App::with_registry(registry::load(&config)?);
        if mode == ScreenshotMode::Help {
            app.open_help();
        }
        (
            output,
            app,
            env::var_os("PHROURION_SCREENSHOT_LIVE").is_some(),
        )
    };
    if live {
        for row in &mut app.rows {
            row.local = match git::snapshot(&row.repo).await {
                Ok(state) => Observation::success(state),
                Err(error) => Observation::failure(error),
            };
        }
    } else if !fixture_mode {
        for row in &mut app.rows {
            row.local = Observation::success(LocalState {
                branch: "main".into(),
                head: "0000000".into(),
                upstream: "origin/main".into(),
                ..LocalState::default()
            });
        }
    }
    let svg = render_svg(&mut app)?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Cannot create {}", parent.display()))?;
    }
    fs::write(&output, svg).with_context(|| format!("Cannot write {}", output.display()))?;
    println!("Wrote {}", output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ScreenshotMode, load_fixture, screen_size};
    use phrourion::tui::draw;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn a_slow_capture_shows_the_same_ages() {
        let remote = load_fixture().unwrap().dashboard[1].repos[0]
            .remote
            .remote_state();
        for observed in [remote.ci.observed, remote.default_branch.observed] {
            assert!(observed.unwrap() >= phrourion::model::now() + 60);
        }
    }

    #[test]
    fn fixture_has_four_dashboard_states_in_order() {
        let frames = load_fixture().unwrap().dashboard;
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[0].label, "loading");
        assert_eq!(frames[1].label, "healthy");
        assert_eq!(frames[2].label, "attention");
        assert_eq!(frames[3].label, "recovered");
    }

    #[test]
    fn fixture_rejects_an_out_of_range_frame() {
        let fixture = load_fixture().unwrap();
        assert!(fixture.frame(ScreenshotMode::Dashboard, 4).is_err());
    }

    #[test]
    fn renders_fixture_frames_with_version_and_state_progression() {
        let fixture = load_fixture().unwrap();
        let render = |index| {
            let mut app = fixture
                .frame(ScreenshotMode::Dashboard, index)
                .unwrap()
                .app_for_mode(ScreenshotMode::Dashboard, index);
            let mut terminal = Terminal::new(TestBackend::new(140, 42)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };

        let loading = render(0);
        let healthy = render(1);
        let attention = render(2);
        let recovered = render(3);
        assert!(loading.contains(concat!("守  phrourion v", env!("CARGO_PKG_VERSION"))));
        assert!(loading.contains("loading"));
        assert!(healthy.contains("all clear"));
        assert!(attention.contains("CI failed"));
        assert!(recovered.contains("all clear"));
    }

    #[test]
    fn help_frames_start_closed_then_show_the_modal() {
        let fixture = load_fixture().unwrap();
        let render = |index| {
            let mut app = fixture
                .frame(ScreenshotMode::Help, index)
                .unwrap()
                .app_for_mode(ScreenshotMode::Help, index);
            let mut terminal = Terminal::new(TestBackend::new(140, 42)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };

        assert!(!render(0).contains("Keyboard help"));
        assert!(render(1).contains("Keyboard help"));
    }

    #[test]
    fn screen_size_reads_columns_and_rows() {
        assert_eq!(screen_size(None).unwrap(), (192, 54));
        assert_eq!(screen_size(Some("80x24")).unwrap(), (80, 24));
        assert!(screen_size(Some("wide")).is_err());
    }

    #[test]
    fn screenshot_mode_accepts_dashboard_and_help() {
        assert_eq!(
            ScreenshotMode::parse("dashboard").unwrap(),
            ScreenshotMode::Dashboard
        );
        assert_eq!(ScreenshotMode::parse("help").unwrap(), ScreenshotMode::Help);
        assert!(ScreenshotMode::parse("unknown").is_err());
    }
}
