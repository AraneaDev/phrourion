//! Reads the reason of a failed check out of what its provider keeps: annotations and
//! the log of the job.

use crate::model::clean;
use serde_json::Value;

const LOG_LINES: usize = 200;
const LOG_BYTES: usize = 64 * 1024;
/// How much of a log is kept after its last error. What follows is mostly cleanup.
const LINES_AFTER_ERROR: usize = 20;
const MESSAGE_LINES: usize = 12;
/// What a runner reports about any failing command, which says nothing about the cause.
const EXIT_CODE: &str = "Process completed with exit code";

/// The end of a log as plain text, without escape codes and the time of every line.
pub fn tail(log: &[u8]) -> String {
    let text = without_escapes(&String::from_utf8_lossy(log));
    let lines: Vec<_> = text.lines().map(plain_line).collect();
    let end = lines
        .iter()
        .rposition(|line| marker(line).is_some())
        .map_or(lines.len(), |at| {
            lines.len().min(at + 1 + LINES_AFTER_ERROR)
        });
    let kept = lines[end.saturating_sub(LOG_LINES)..end].join("\n");
    let mut from = kept.len().saturating_sub(LOG_BYTES);
    while !kept.is_char_boundary(from) {
        from += 1;
    }
    kept[from..].trim_end().to_string()
}

/// The likely error in a log from `tail`: what its first error line says, or the lines
/// that lead up to it. With the file and line, if the log names them.
pub fn from_log(log: &str) -> Option<(String, Option<String>)> {
    let lines: Vec<_> = log.lines().collect();
    let markers: Vec<_> = lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| Some((at, marker(line)?)))
        .collect();
    let telling = markers.iter().find_map(|(_, marker)| match marker {
        Marker::Error { text, place } => Some((text.clone(), place.clone())),
        Marker::Exit => None,
    });
    if telling.is_some() {
        return telling;
    }
    let end = markers.first().map_or(lines.len(), |(at, _)| *at);
    let mut before: Vec<_> = lines[..end]
        .iter()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(MESSAGE_LINES)
        .copied()
        .collect();
    before.reverse();
    (!before.is_empty()).then(|| (before.join("\n"), None))
}

/// The first annotation that names an error, with the file and line it is about.
pub fn from_annotations(rows: &[Value]) -> Option<(String, Option<String>)> {
    rows.iter()
        .filter(|row| row["annotation_level"] == "failure")
        .find_map(|row| {
            let text = without_escapes(row["message"].as_str()?);
            // Stack traces follow on the next lines; the log has them.
            let message = text
                .lines()
                .map(clean)
                .find(|line| !line.trim().is_empty())?;
            if message.starts_with(EXIT_CODE) {
                return None;
            }
            // An annotation of the workflow itself points at the folder .github.
            let place = row["path"]
                .as_str()
                .filter(|path| !path.is_empty() && *path != ".github")
                .map(|path| match row["start_line"].as_u64() {
                    Some(line) => format!("{}:{line}", clean(path)),
                    None => clean(path),
                });
            Some((message.trim().to_string(), place))
        })
}

/// A line with which a runner marks an error.
enum Marker {
    Error {
        text: String,
        place: Option<String>,
    },
    /// Only that a command failed.
    Exit,
}

fn marker(line: &str) -> Option<Marker> {
    let line = line.trim();
    let (text, place) = if let Some(text) = line.strip_prefix("##[error]") {
        (text.to_string(), None)
    } else if let Some(command) = line.strip_prefix("::error") {
        let (properties, text) = command.split_once("::")?;
        (first_line(text), command_place(properties))
    } else {
        // Forgejo's runner speaks for itself behind a gear.
        let (gear, text) = line.split_once("[runner]: ")?;
        if gear.chars().any(char::is_alphanumeric) {
            return None;
        }
        (text.split("\\n").next()?.to_string(), None)
    };
    let text = text.trim().to_string();
    if text.is_empty() || text.starts_with(EXIT_CODE) || text.starts_with("exitcode ") {
        return Some(Marker::Exit);
    }
    Some(Marker::Error { text, place })
}

/// The first line of the text of a workflow command, which escapes line breaks.
fn first_line(text: &str) -> String {
    let line = text.split("%0A").next().unwrap_or_default();
    line.replace("%0D", "").replace("%25", "%")
}

/// The place in the properties of an error command, such as ` file=a.ts,line=3`.
fn command_place(properties: &str) -> Option<String> {
    let property = |name: &str| {
        properties
            .split(',')
            .find_map(|property| property.trim().strip_prefix(name))
    };
    let file = property("file=")?;
    // The checkout is in /workspace/owner/project.
    let file = match file.strip_prefix("/workspace/") {
        Some(path) => path.splitn(3, '/').nth(2).unwrap_or(path),
        None => file,
    };
    Some(match property("line=") {
        Some(line) => format!("{file}:{line}"),
        None => file.to_string(),
    })
}

fn plain_line(line: &str) -> String {
    let line = line.trim_start_matches('\u{feff}');
    let line = match line.split_once(' ') {
        Some((time, rest)) if is_time(time) => rest,
        _ if is_time(line) => "",
        _ => line,
    };
    clean(&line.replace('\t', "    ")).trim_end().to_string()
}

/// Whether this is a time such as 2026-12-24T00:31:57.6539730Z.
fn is_time(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 20
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && (bytes[4], bytes[7], bytes[10]) == (b'-', b'-', b'T')
        && bytes[bytes.len() - 1] == b'Z'
}

/// Drops terminal control sequences, which would otherwise leave their letters behind.
fn without_escapes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            // Colors and cursor movement end with a letter or one of @[\]^_`{|}~.
            Some('[') => {
                while chars
                    .next_if(|c| !('@'..='~').contains(c) && *c != '\n')
                    .is_some()
                {}
            }
            // Titles and links end with a bell or an escape and a backslash.
            Some(']') => {
                while chars
                    .next_if(|c| !matches!(c, '\u{7}' | '\u{1b}' | '\n'))
                    .is_some()
                {}
                if chars.next_if_eq(&'\u{1b}').is_none() {
                    chars.next_if_eq(&'\u{7}');
                    continue;
                }
                chars.next_if_eq(&'\\');
                continue;
            }
            _ => continue,
        }
        chars.next_if(|c| *c != '\n');
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Failure, FailureSource, Item, Origin, RemoteState};
    use serde_json::{Value, json};

    const LOG: &[u8] = include_bytes!("../tests/fixtures/github/job-log.txt");

    fn annotations() -> Vec<Value> {
        serde_json::from_str(include_str!("../tests/fixtures/github/annotations.json")).unwrap()
    }

    #[test]
    fn annotations_give_the_error_and_its_place() {
        assert_eq!(
            from_annotations(&annotations()),
            Some((
                "Error: a tagged pin requires a replacement tag".into(),
                Some("src/bump-pins.ts:40".into())
            ))
        );
    }

    #[test]
    fn deprecation_warnings_are_not_the_error() {
        let rows: Vec<_> = annotations().into_iter().take(2).collect();
        assert_eq!(from_annotations(&rows), None);
    }

    #[test]
    fn an_annotation_of_the_workflow_itself_has_no_place() {
        let rows = [json!({
            "annotation_level": "failure", "path": ".github", "start_line": 1,
            "message": "The job has exceeded the maximum execution time"
        })];
        assert_eq!(
            from_annotations(&rows),
            Some((
                "The job has exceeded the maximum execution time".into(),
                None
            ))
        );
    }

    #[test]
    fn a_log_gives_the_text_of_its_first_error() {
        assert_eq!(
            from_log(&tail(LOG)),
            Some((
                "Error: a tagged pin requires a replacement tag".into(),
                None
            ))
        );
    }

    #[test]
    fn a_bare_exit_code_gives_the_lines_before_it() {
        let log: String = (1..=20)
            .map(|i| format!("line {i}\n\n"))
            .collect::<String>()
            + "##[error]Process completed with exit code 101.\nPost job cleanup.\n";
        let (text, _) = from_log(&log).unwrap();
        assert!(text.starts_with("line 9\n"), "{text}");
        assert!(text.ends_with("line 20"), "{text}");
    }

    #[test]
    fn a_log_without_markers_gives_its_end() {
        assert_eq!(from_log("one\ntwo\n\n"), Some(("one\ntwo".into(), None)));
        assert_eq!(from_log(" \n"), None);
    }

    #[test]
    fn forgejo_markers_count_too() {
        assert_eq!(
            from_log("a\n::error::Out of disk space\nb"),
            Some(("Out of disk space".into(), None))
        );
    }

    #[test]
    fn a_forgejo_log_names_the_file_and_the_line() {
        let log = include_bytes!("../tests/fixtures/forgejo/job-log.txt");
        assert_eq!(
            from_log(&tail(log)),
            Some((
                "Error: Test timed out in 5000ms.".into(),
                Some("src/widget.test.ts:31".into())
            ))
        );
    }

    #[test]
    fn a_forgejo_exit_code_gives_the_lines_before_it() {
        let log = "npm error missing script: tset\n⚙️ [runner]: exitcode '1': failure\nmore";
        assert_eq!(
            from_log(log),
            Some(("npm error missing script: tset".into(), None))
        );
    }

    #[test]
    fn a_forgejo_job_that_ran_out_of_time_says_so() {
        let log = "  ✓  all good\n⚙️ [runner]: context deadline exceeded\\nunable to copy\n\
                   🏁  Job failed";
        assert_eq!(
            from_log(log),
            Some(("context deadline exceeded".into(), None))
        );
    }

    #[test]
    fn escape_codes_are_removed() {
        let log = "\u{feff}2026-12-24T00:31:57.6539730Z \u{1b}[1m\u{1b}[31mError\u{1b}[39m: no\r\n\
                   \u{1b}]8;;https://example.com\u{7}link\u{1b}]8;;\u{1b}\\\ttab\u{202e}";
        assert_eq!(tail(log.as_bytes()), "Error: no\nlink    tab");
        assert!(!tail(LOG).contains('\u{1b}'));
    }

    #[test]
    fn invalid_utf8_and_huge_logs_are_bounded() {
        let mut log = b"\xff\xfe start\n".to_vec();
        for _ in 0..3000 {
            log.extend(b"some ordinary output\n");
        }
        let text = tail(&log);
        assert_eq!(text.lines().count(), 200);
        let long = tail("é".repeat(1_000_000).as_bytes());
        assert!(long.len() <= 64 * 1024 && long.ends_with('é'));
    }

    #[test]
    fn a_long_cleanup_does_not_push_the_error_out() {
        let log = "bad thing\n##[error]Process completed with exit code 1.\n".to_string()
            + &"cleanup\n".repeat(500);
        assert!(tail(log.as_bytes()).contains("bad thing"));
    }

    #[test]
    fn old_cache_files_still_load() {
        let old = json!({"title": "test", "url": "u", "detail": "completed failure | abc"});
        let item: Item = serde_json::from_value(old.clone()).unwrap();
        assert!(item.failure.is_none() && item.origin.is_none());
        assert!(item.failed());
        // Nor does an ordinary item change what `phro status` prints.
        assert_eq!(serde_json::to_value(&item).unwrap(), old);

        let mut state = RemoteState::default();
        state.ci.data = Some(vec![Item {
            origin: Some(Origin::Job(7)),
            failure: Some(Failure {
                message: Some("no".into()),
                source: FailureSource::Log,
                ..Failure::default()
            }),
            ..item
        }]);
        let text = serde_json::to_string(&state).unwrap();
        let back: RemoteState = serde_json::from_str(&text).unwrap();
        let item = &back.ci.data.unwrap()[0];
        assert_eq!(item.origin, Some(Origin::Job(7)));
        assert_eq!(
            item.failure.as_ref().unwrap().message.as_deref(),
            Some("no")
        );
    }

    #[test]
    fn a_commit_hash_or_success_is_not_a_failure() {
        let item = |detail: &str| Item {
            detail: detail.into(),
            ..Item::default()
        };
        assert!(!item("completed success | abc").failed());
        assert!(!item("in_progress  | abc").failed());
        assert!(item("error | abc").failed());
    }
}
