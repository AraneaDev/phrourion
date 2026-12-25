mod common;

use common::{Fixture, git_cmd};
use std::{
    path::Path,
    process::{Command, Output},
};

fn phro(config: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phro"))
        .arg("--config")
        .arg(config)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// Two checkouts with one incoming commit each, registered by the names of their folders.
struct Two {
    first: Fixture,
    second: Fixture,
    config: std::path::PathBuf,
}

fn two() -> Two {
    let (first, second) = (Fixture::new(), Fixture::new());
    let config = first.dir.path().join("repos.toml");
    let two = Two {
        config,
        first,
        second,
    };
    for (path, name) in [(&two.first.b, "one"), (&two.second.b, "two")] {
        let added = phro(&two.config, &["add", path.to_str().unwrap()]);
        assert!(added.status.success(), "{added:?}");
        // Both checkouts live in a folder called b; give them names of their own.
        let text = std::fs::read_to_string(&two.config).unwrap();
        let renamed = text.replacen("name = \"b\"", &format!("name = \"{name}\""), 1);
        std::fs::write(&two.config, renamed).unwrap();
    }
    two.first.advance();
    two.second.advance();
    two
}

#[test]
fn dry_run_moves_no_branch() {
    let two = two();
    let before = git_cmd(&two.first.b, &["rev-parse", "HEAD"]);
    let output = phro(&two.config, &["pull", "--all", "--dry-run", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let results: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for name in ["one", "two"] {
        let rows = results.as_array().unwrap();
        let result = rows.iter().find(|row| row["name"] == name).unwrap();
        assert_eq!(result["status"], "ready");
        assert_eq!(result["commits"], 1);
    }
    assert_eq!(git_cmd(&two.first.b, &["rev-parse", "HEAD"]), before);
}

#[test]
fn pulls_all_and_leaves_disabled_repositories_out() {
    let two = two();
    let text = std::fs::read_to_string(&two.config).unwrap();
    let at = text.find("name = \"two\"").unwrap();
    let (head, tail) = text.split_at(at);
    let tail = tail.replacen("enabled = true", "enabled = false", 1);
    std::fs::write(&two.config, format!("{head}{tail}")).unwrap();
    let output = phro(&two.config, &["pull", "--all"]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        stdout(&output).starts_with("1 pulled\n"),
        "{}",
        stdout(&output)
    );
    assert!(two.first.b.join("new.txt").exists());
    assert!(!two.second.b.join("new.txt").exists());
}

#[test]
fn pulls_the_repositories_of_a_workspace_or_by_name() {
    let two = two();
    for args in [
        &["workspace", "create", "Team"][..],
        &["workspace", "add", "Team", "two"],
        &["pull", "--workspace", "team"],
    ] {
        assert!(phro(&two.config, args).status.success());
    }
    assert!(two.second.b.join("new.txt").exists());
    assert!(!two.first.b.join("new.txt").exists());
    assert!(phro(&two.config, &["pull", "one", "one"]).status.success());
    assert!(two.first.b.join("new.txt").exists());
}

#[test]
fn failed_exits_1_and_skipped_exits_0() {
    let two = two();
    std::fs::write(two.first.b.join("mine.txt"), "mine").unwrap();
    let skipped = phro(&two.config, &["pull", "one"]);
    assert_eq!(skipped.status.code(), Some(0));
    assert!(
        stdout(&skipped).contains("skipped  one: Working tree has uncommitted"),
        "{}",
        stdout(&skipped)
    );
    std::fs::remove_dir_all(two.first.dir.path().join("remote.git")).unwrap();
    std::fs::remove_file(two.first.b.join("mine.txt")).unwrap();
    let failed = phro(&two.config, &["pull", "--all"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(
        stdout(&failed).contains("failed   one: "),
        "{}",
        stdout(&failed)
    );
    assert!(two.second.b.join("new.txt").exists());
}

#[test]
fn an_unknown_name_stops_before_anything_is_pulled() {
    let two = two();
    let output = phro(&two.config, &["pull", "one", "nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("nope"));
    assert!(!two.first.b.join("new.txt").exists());
}

#[test]
fn no_selection_is_a_usage_error() {
    let two = two();
    for args in [&["pull"][..], &["pull", "one", "--all"]] {
        assert_eq!(phro(&two.config, args).status.code(), Some(2), "{args:?}");
    }
}
