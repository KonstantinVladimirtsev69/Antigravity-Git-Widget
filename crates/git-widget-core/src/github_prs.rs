//! GitHub Pull Request listing via REST API (using OAuth/PAT token) with `gh` CLI fallback.

use crate::{
    github_oauth::curl_binary,
    graph::{get_github_url_for_remote},
};
use serde::{Deserialize, Serialize};
use std::{path::Path, process::{Output, Stdio}, time::Duration};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio::time::timeout;

const PRS_CURL_CONNECT_TIMEOUT_SECS: u64 = 5;
const PRS_CURL_MAX_TIME_SECS: u64 = 8;
const PRS_PROCESS_TIMEOUT_SECS: u64 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullRequestInfo {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub url: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrListResponse {
    pub gh_available: bool,
    pub github_url: Option<String>,
    pub prs: Vec<PullRequestInfo>,
}

pub fn extract_github_owner_repo(github_url: &str) -> Option<(String, String)> {
    let rest = github_url
        .trim()
        .trim_end_matches('/')
        .strip_prefix("https://github.com/")?;
    let (owner, repo) = rest.split_once('/')?;
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

pub fn parse_github_rest_prs_json(raw: &str) -> Option<Vec<PullRequestInfo>> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let arr = val.as_array()?;
    let prs = arr
        .iter()
        .filter_map(|item| {
            Some(PullRequestInfo {
                number: item.get("number")?.as_u64()?,
                title: item.get("title")?.as_str()?.to_string(),
                author: item
                    .get("user")
                    .and_then(|u| u.get("login"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                head_ref: item.get("head")?.get("ref")?.as_str()?.to_string(),
                base_ref: item.get("base")?.get("ref")?.as_str()?.to_string(),
                url: item.get("html_url")?.as_str()?.to_string(),
                updated_at: item.get("updated_at").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect();
    Some(prs)
}

pub fn build_prs_curl_args(url: &str, has_stdin_cfg: bool) -> Vec<String> {
    let mut args = vec![
        "--connect-timeout".to_string(),
        PRS_CURL_CONNECT_TIMEOUT_SECS.to_string(),
        "--max-time".to_string(),
        PRS_CURL_MAX_TIME_SECS.to_string(),
        "-sS".to_string(),
        "-H".to_string(),
        "Accept: application/vnd.github+json".to_string(),
        "-H".to_string(),
        "User-Agent: antigravity-git-widget".to_string(),
    ];
    if has_stdin_cfg {
        args.push("-K".to_string());
        args.push("-".to_string());
    }
    args.push(url.to_string());
    args
}

pub async fn wait_command_output_with_timeout(
    mut child: Child,
    stdin_bytes: Option<&[u8]>,
    limit: Duration,
) -> Option<Output> {
    if let (Some(bytes), Some(mut stdin)) = (stdin_bytes, child.stdin.take()) {
        let _ = stdin.write_all(bytes).await;
        drop(stdin);
    }
    match timeout(limit, child.wait_with_output()).await {
        Ok(Ok(out)) => Some(out),
        Ok(Err(_)) | Err(_) => None,
    }
}

async fn fetch_prs_via_rest(owner: &str, repo: &str, token: Option<&str>) -> Option<Vec<PullRequestInfo>> {
    let url = format!("https://api.github.com/repos/{owner}/{repo}/pulls?state=open&per_page=15");
    let cfg_stdin = token.map(|t| {
        let sanitized = t.trim().replace(['\r', '\n', '"'], "");
        format!("header = \"Authorization: Bearer {sanitized}\"\n")
    });
    let args = build_prs_curl_args(&url, cfg_stdin.is_some());
    let mut cmd = Command::new(curl_binary());
    cmd.args(&args)
        .stdin(if cfg_stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn().ok()?;
    let out = wait_command_output_with_timeout(
        child,
        cfg_stdin.as_deref().map(str::as_bytes),
        Duration::from_secs(PRS_PROCESS_TIMEOUT_SECS),
    )
    .await?;
    if !out.status.success() {
        return None;
    }
    parse_github_rest_prs_json(&String::from_utf8_lossy(&out.stdout))
}

async fn fetch_prs_via_gh_cli(repo_path: &Path, owner_repo: &str) -> Option<Vec<PullRequestInfo>> {
    let mut cmd = Command::new("gh");
    cmd.current_dir(repo_path)
        .args([
            "pr",
            "list",
            "-R",
            owner_repo,
            "--limit",
            "15",
            "--json",
            "number,title,author,headRefName,baseRefName,url,updatedAt",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn().ok()?;
    let out = wait_command_output_with_timeout(
        child,
        None,
        Duration::from_secs(PRS_PROCESS_TIMEOUT_SECS),
    )
    .await?;
    if !out.status.success() {
        return None;
    }
    let val = serde_json::from_slice::<serde_json::Value>(&out.stdout).ok()?;
    let prs = val
        .as_array()?
        .iter()
        .filter_map(|item| {
            Some(PullRequestInfo {
                number: item.get("number")?.as_u64()?,
                title: item.get("title")?.as_str()?.to_string(),
                author: item
                    .get("author")
                    .and_then(|a| a.get("login"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                head_ref: item.get("headRefName")?.as_str()?.to_string(),
                base_ref: item.get("baseRefName")?.as_str()?.to_string(),
                url: item.get("url")?.as_str()?.to_string(),
                updated_at: item.get("updatedAt").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect();
    Some(prs)
}

/// Lists open GitHub PRs for an optional `remote` via REST API with `gh -R owner/repo` fallback.
/// Never invokes `gh` CLI when `remote` does not resolve to a GitHub repository.
pub async fn list_github_prs_for_remote_with_token(
    repo_path: &Path,
    token: Option<&str>,
    remote: Option<&str>,
) -> PrListResponse {
    let github_url = get_github_url_for_remote(repo_path, remote).await;
    let Some((owner, repo)) = github_url.as_deref().and_then(extract_github_owner_repo) else {
        return PrListResponse {
            gh_available: false,
            github_url: None,
            prs: Vec::new(),
        };
    };

    let env_tok = std::env::var("GH_TOKEN")
        .ok()
        .or_else(|| std::env::var("GITHUB_TOKEN").ok());
    let effective_tok = token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_tok.as_deref().map(str::trim).filter(|s| !s.is_empty()));

    if let Some(prs) = fetch_prs_via_rest(&owner, &repo, effective_tok).await {
        return PrListResponse {
            gh_available: true,
            github_url,
            prs,
        };
    }

    let owner_repo = format!("{owner}/{repo}");
    if let Some(prs) = fetch_prs_via_gh_cli(repo_path, &owner_repo).await {
        return PrListResponse {
            gh_available: true,
            github_url,
            prs,
        };
    }

    PrListResponse {
        gh_available: false,
        github_url,
        prs: Vec::new(),
    }
}

/// Lists open GitHub PRs via GitHub REST API (OAuth/PAT or public) and falls back to `gh` CLI.
pub async fn list_github_prs_with_token(repo_path: &Path, token: Option<&str>) -> PrListResponse {
    list_github_prs_for_remote_with_token(repo_path, token, None).await
}

pub async fn list_github_prs(repo_path: &Path) -> PrListResponse {
    list_github_prs_with_token(repo_path, None).await
}
