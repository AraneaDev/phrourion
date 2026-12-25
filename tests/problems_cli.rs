mod common;

use common::{Fixture, git_cmd};
use std::{path::Path, process::Command};

fn problems(config: &Path, args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_phro"))
        .arg("--config")
        .arg(config)
        .arg("problems")
        .args(args)
        .env("XDG_CACHE_HOME", config.parent().unwrap().join("cache"))
        // Nothing listens there, so a provider cannot be reached.
        .env("PHROURION_FORGEJO_TEST_URL", "http://127.0.0.1:1")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    (output.status.code(), text)
}

/// A registered checkout whose branch has diverged from its remote.
fn diverged() -> (Fixture, std::path::PathBuf) {
    let f = Fixture::new();
    let config = f.dir.path().join("repos.toml");
    let added = Command::new(env!("CARGO_BIN_EXE_phro"))
        .arg("--config")
        .arg(&config)
        .arg("add")
        .arg(&f.b)
        .status()
        .unwrap();
    assert!(added.success());
    f.advance();
    git_cmd(&f.b, &["commit", "--allow-empty", "-m", "local"]);
    git_cmd(&f.b, &["fetch"]);
    (f, config)
}

#[test]
fn found_problems_exit_0() {
    let (_f, config) = diverged();
    let (code, text) = problems(&config, &[]);
    assert_eq!(code, Some(0));
    assert_eq!(
        text,
        "b\n  main has 1 commit of its own and misses 1 commit of origin/main\n"
    );
    let (code, text) = problems(&config, &["b", "--json"]);
    assert_eq!(code, Some(0));
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json[0]["name"], "b");
    assert_eq!(json[0]["problems"][0]["kind"], "diverged");
}

#[test]
fn no_problems_says_so() {
    let (f, config) = diverged();
    git_cmd(&f.b, &["reset", "--hard", "origin/main"]);
    assert_eq!(
        problems(&config, &[]),
        (Some(0), "No problems in 1 repository\n".into())
    );
    assert_eq!(problems(&config, &["--json"]).1, "[]\n");
}

#[test]
fn an_unreachable_provider_exits_1() {
    let (_f, config) = diverged();
    let text = std::fs::read_to_string(&config).unwrap();
    let text = text
        .replace("kind = \"local\"", "kind = \"forgejo\"")
        .replace("host = \"\"", "host = \"forgejo.example\"");
    std::fs::write(&config, text).unwrap();
    let (code, text) = problems(&config, &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("Provider error: "), "{text}");
    assert!(text.contains("misses 1 commit"), "{text}");
}

#[test]
fn unread_providers_are_named() {
    let (f, config) = diverged();
    git_cmd(&f.b, &["reset", "--hard", "origin/main"]);
    let text = std::fs::read_to_string(&config).unwrap();
    let text = text.replace("kind = \"local\"", "kind = \"bitbucket-server\"");
    std::fs::write(&config, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_phro"))
        .arg("--config")
        .arg(&config)
        .arg("problems")
        .env("XDG_CACHE_HOME", config.parent().unwrap().join("cache"))
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&output.stderr);
    assert!(
        told.contains("Failed checks on GitLab and Bitbucket are not recognised yet: b"),
        "{told}"
    );
}

#[test]
fn an_unknown_name_is_an_error() {
    let (_f, config) = diverged();
    assert_eq!(problems(&config, &["nope"]).0, Some(1));
}
