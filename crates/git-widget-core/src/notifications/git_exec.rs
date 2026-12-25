//! Non-interactive git execution helpers for notifications (without GIT_SSH_COMMAND override).

use super::types::RepoAuthor;
use crate::{
    error::{CoreError, Result},
    git_cli::{GitOutput, LOCAL_TIMEOUT_SECS},
};
use std::{collections::HashSet, path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

/// Non-interactive git runner that intentionally does NOT override `GIT_SSH_COMMAND` on Windows
/// (Spike 003 finding: overriding with bare ssh caused parallel host-key verification contention).
pub(crate) async fn run_git_notif_raw_env(
    repo_path: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<GitOutput> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo_path)
        .args(["-c", "core.quotePath=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_MESSAGES", "C")
        .env("GCM_INTERACTIVE", "never")
        .envs(envs.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let mut child = cmd.spawn()?;
    let _job = child.id().and_then(crate::win_job::assign_child_to_kill_on_drop_job);
    if let Some(bytes) = stdin_bytes {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(bytes).await?;
            stdin.shutdown().await?;
        }
    }

    let output = timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
        .map_err(|_| CoreError::Timeout(timeout_secs, args.join(" ")))??;

    Ok(GitOutput {
        success: output.status.success(),
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
    })
}

pub(crate) async fn run_git_notif_raw(
    repo_path: &Path,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<GitOutput> {
    run_git_notif_raw_env(repo_path, args, &[], stdin_bytes, timeout_secs).await
}

pub(crate) async fn run_git_notif_with_env(
    repo_path: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<GitOutput> {
    let out = run_git_notif_raw_env(repo_path, args, envs, stdin_bytes, timeout_secs).await?;
    if !out.success {
        return Err(CoreError::GitFailed {
            code: out.code,
            stderr: crate::clone_validation::redact_url_credentials(out.stderr.trim()),
        });
    }
    Ok(out)
}

pub(crate) async fn run_git_notif(
    repo_path: &Path,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<GitOutput> {
    run_git_notif_with_env(repo_path, args, &[], stdin_bytes, timeout_secs).await
}

/// Returns `true` if the repo has at least one configured Git remote (0ms local check).
pub async fn has_any_remote(repo_path: &Path) -> bool {
    run_git_notif_raw(repo_path, &["remote"], None, LOCAL_TIMEOUT_SECS)
        .await
        .map(|o| o.success && !o.stdout.trim().is_empty())
        .unwrap_or(false)
}

/// Picks preferred remote (`origin` if present, otherwise first configured remote).
pub async fn resolve_notification_remote(repo_path: &Path, preferred: Option<&str>) -> Option<String> {
    let out = run_git_notif_raw(repo_path, &["remote"], None, LOCAL_TIMEOUT_SECS)
        .await
        .ok()?;
    if !out.success {
        return None;
    }
    let remotes: Vec<String> = out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    if let Some(pref) = preferred {
        if remotes.iter().any(|r| r == pref) {
            return Some(pref.to_string());
        }
    }
    if remotes.iter().any(|r| r == "origin") {
        return Some("origin".to_string());
    }
    remotes.into_iter().next()
}

/// Reads repo-effective `git config user.email`.
pub async fn get_repo_user_email(repo_path: &Path) -> Option<String> {
    let out = run_git_notif_raw(repo_path, &["config", "--get", "user.email"], None, LOCAL_TIMEOUT_SECS)
        .await
        .ok()?;
    let trimmed = out.stdout.trim();
    if out.success && !trimmed.is_empty() {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub(crate) async fn get_repo_user_name(repo_path: &Path) -> String {
    run_git_notif_raw(repo_path, &["config", "--get", "user.name"], None, LOCAL_TIMEOUT_SECS)
        .await
        .ok()
        .filter(|o| o.success && !o.stdout.trim().is_empty())
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_else(|| "Unknown".to_string())
}

/// Lists unique `(name, email)` authors from recent `git log` commits (capped at `max_commits`).
pub async fn list_repo_authors(repo_path: &Path, max_commits: usize) -> Result<Vec<RepoAuthor>> {
    let limit = max_commits.clamp(1, 2000).to_string();
    let out = run_git_notif_raw(
        repo_path,
        &["log", "-n", &limit, "--format=%an%x00%ae"],
        None,
        LOCAL_TIMEOUT_SECS,
    )
    .await?;
    if !out.success {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let mut authors = Vec::new();
    for line in out.stdout.lines() {
        let Some((name, email)) = line.split_once('\0') else {
            continue;
        };
        let email_trimmed = email.trim();
        if email_trimmed.is_empty() || !email_trimmed.contains('@') {
            continue;
        }
        if seen.insert(email_trimmed.to_ascii_lowercase()) {
            authors.push(RepoAuthor {
                name: name.trim().to_string(),
                email: email_trimmed.to_string(),
            });
        }
    }
    authors.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(authors)
}
