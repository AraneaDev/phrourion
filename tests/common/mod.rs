#![allow(dead_code)] // Each test binary uses its own part of this.

use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

pub fn git_cmd(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().into()
}

pub struct Fixture {
    pub dir: TempDir,
    pub a: PathBuf,
    pub b: PathBuf,
}
impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        git_cmd(
            dir.path(),
            &["init", "--bare", "--initial-branch=main", "remote.git"],
        );
        git_cmd(dir.path(), &["clone", "remote.git", "a"]);
        let a = dir.path().join("a");
        git_cmd(&a, &["commit", "--allow-empty", "-m", "initial"]);
        git_cmd(&a, &["push", "-u", "origin", "main"]);
        git_cmd(dir.path(), &["clone", "remote.git", "b"]);
        let b = dir.path().join("b");
        Self { dir, a, b }
    }
    pub fn advance(&self) {
        std::fs::write(self.a.join("new.txt"), "remote content").unwrap();
        git_cmd(&self.a, &["add", "new.txt"]);
        git_cmd(&self.a, &["commit", "-m", "feat: new content"]);
        git_cmd(&self.a, &["push"]);
    }
    // Simulates a GitHub PR: a commit reachable only via refs/pull/{number}/head,
    // the same special ref GitHub itself publishes on every open pull request.
    pub fn open_pr(&self, number: u64) -> String {
        git_cmd(&self.a, &["checkout", "-b", &format!("topic-{number}")]);
        std::fs::write(self.a.join(format!("pr{number}.txt")), "pr content").unwrap();
        git_cmd(&self.a, &["add", "."]);
        git_cmd(&self.a, &["commit", "-m", &format!("feat: pr {number}")]);
        let sha = git_cmd(&self.a, &["rev-parse", "HEAD"]);
        git_cmd(
            &self.a,
            &["push", "origin", &format!("HEAD:refs/pull/{number}/head")],
        );
        git_cmd(&self.a, &["checkout", "main"]);
        git_cmd(&self.a, &["branch", "-D", &format!("topic-{number}")]);
        sha
    }
}
