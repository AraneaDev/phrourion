use anyhow::{Context, Result, bail};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

pub async fn run(program: &str, args: &[&str], cwd: &Path) -> Result<String> {
    run_within(Duration::from_secs(45), program, args, cwd).await
}

/// Runs a command, and stops it when it takes longer than this.
pub async fn run_within(
    limit: Duration,
    program: &str,
    args: &[&str],
    cwd: &Path,
) -> Result<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("NO_COLOR", "1");
    // Never inherit a caller's Git directory override: every operation targets cwd.
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        command.env_remove(key);
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("Cannot start {program}"))?;
    let mut stdout = child.stdout.take().context("Missing stdout")?;
    let mut stderr = child.stderr.take().context("Missing stderr")?;
    let operation = async {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let (status, _, _) = tokio::try_join!(
            child.wait(),
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err)
        )?;
        if !status.success() {
            bail!("{program}: {}", String::from_utf8_lossy(&err).trim());
        }
        Ok(String::from_utf8_lossy(&out)
            .trim_end_matches('\n')
            .to_string())
    };
    tokio::time::timeout(limit, operation)
        .await
        .with_context(|| format!("Command timed out after {} seconds", limit.as_secs()))?
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_command_is_stopped_at_its_own_limit() {
        let run = |limit| {
            run_within(
                Duration::from_millis(limit),
                "sleep",
                &["0.3"],
                Path::new("."),
            )
        };
        assert!(run(20).await.is_err());
        assert!(run(20_000).await.is_ok());
    }
}
