//! Git worktree inspection, branch bindings, and lifecycle operations.

mod ops;

pub use ops::{add_worktree, prune_worktrees, remove_worktree};

use crate::{
    error::Result,
    git_cli::{run_git, LOCAL_TIMEOUT_SECS},
    validation::validate_ref_name,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
use tokio::task::JoinSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub head_short: String,
    pub is_main: bool,
    pub is_current: bool,
    pub is_locked: bool,
    pub is_prunable: bool,
    pub prunable_reason: Option<String>,
    pub is_dirty: bool,
    pub dirty_count: usize,
    pub is_merged: bool,
    pub last_commit_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeListResponse {
    pub main_repo_path: String,
    pub current_path: String,
    pub base_branch: String,
    pub has_prunable: bool,
    pub worktrees: Vec<WorktreeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeOpResult {
    pub success: bool,
    pub message: String,
    pub worktree_path: Option<String>,
    pub branch: Option<String>,
}

#[derive(Default)]
struct RawWorktree {
    path: String,
    head: String,
    branch: Option<String>,
    is_locked: bool,
    is_prunable: bool,
    prunable_reason: Option<String>,
}

pub(crate) fn clean_win_path(p: &Path) -> String {
    let resolved = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let text = resolved.to_string_lossy().replace('/', "\\");
    text.strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .trim_end_matches('\\')
        .to_string()
}

pub(crate) fn normalize_win_key(p: &Path) -> String {
    clean_win_path(p).to_lowercase()
}

fn parse_porcelain_worktrees(stdout: &str) -> Vec<RawWorktree> {
    let mut items = Vec::new();
    let mut cur: Option<RawWorktree> = None;
    for raw_line in stdout.lines() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            if let Some(item) = cur.take() {
                if !item.path.is_empty() {
                    items.push(item);
                }
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(item) = cur.take() {
                if !item.path.is_empty() {
                    items.push(item);
                }
            }
            cur = Some(RawWorktree {
                path: path.trim().to_string(),
                ..Default::default()
            });
        } else if let Some(ref mut item) = cur {
            if let Some(head) = line.strip_prefix("HEAD ") {
                item.head = head.trim().to_string();
            } else if let Some(b) = line.strip_prefix("branch ") {
                let short = b.trim().strip_prefix("refs/heads/").unwrap_or(b.trim());
                item.branch = Some(short.to_string());
            } else if line == "locked" || line.starts_with("locked ") {
                item.is_locked = true;
            } else if line == "prunable" {
                item.is_prunable = true;
            } else if let Some(reason) = line.strip_prefix("prunable ") {
                item.is_prunable = true;
                item.prunable_reason = Some(reason.trim().to_string());
            }
        }
    }
    if let Some(item) = cur {
        if !item.path.is_empty() {
            items.push(item);
        }
    }
    items
}

async fn branch_dates_map(repo_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(out) = run_git(
        repo_path,
        &[
            "for-each-ref",
            "--format=%(refname:short)\t%(committerdate:format:%d.%m)",
            "refs/heads",
        ],
        LOCAL_TIMEOUT_SECS,
    )
    .await
    {
        for line in out.stdout.lines() {
            let mut parts = line.splitn(2, '\t');
            let name = parts.next().unwrap_or("").trim();
            let date = parts.next().unwrap_or("").trim();
            if !name.is_empty() && !date.is_empty() {
                map.insert(name.to_string(), date.to_string());
            }
        }
    }
    map
}

async fn detect_base_and_merged(
    repo_path: &Path,
    branch_dates: &HashMap<String, String>,
) -> (String, HashSet<String>) {
    let base = ["main", "master", "developer"]
        .into_iter()
        .find(|b| branch_dates.contains_key(*b))
        .map(ToString::to_string)
        .or_else(|| branch_dates.keys().next().cloned())
        .unwrap_or_else(|| "main".to_string());

    let mut merged = HashSet::new();
    if branch_dates.contains_key(&base) {
        if let Ok(out) = run_git(repo_path, &["branch", "--merged", &base], LOCAL_TIMEOUT_SECS).await {
            for line in out.stdout.lines() {
                let name = line.trim().trim_start_matches(['*', '+']).trim();
                if !name.is_empty() {
                    merged.insert(name.to_string());
                }
            }
        }
    }
    (base, merged)
}

/// Lists all git worktrees attached to `repo_path`'s repository with dirty/merged/date info.
pub async fn list_worktrees(repo_path: &Path) -> Result<WorktreeListResponse> {
    let (wt_out, dates) = tokio::join!(
        run_git(repo_path, &["worktree", "list", "--porcelain"], LOCAL_TIMEOUT_SECS),
        branch_dates_map(repo_path),
    );
    let raw = parse_porcelain_worktrees(&wt_out?.stdout);
    let (base_branch, merged_set) = detect_base_and_merged(repo_path, &dates).await;
    let current_key = normalize_win_key(repo_path);
    let current_path = clean_win_path(repo_path);
    let main_repo_path = raw
        .first()
        .map(|w| clean_win_path(Path::new(&w.path)))
        .unwrap_or_else(|| current_path.clone());

    let mut dirty_map: HashMap<usize, (bool, usize)> = HashMap::new();
    let mut date_fallback: HashMap<usize, String> = HashMap::new();
    let mut set = JoinSet::new();

    for (idx, item) in raw.iter().enumerate() {
        let p = PathBuf::from(&item.path);
        let needs_date = item.branch.as_ref().and_then(|b| dates.get(b)).is_none();
        if item.is_prunable || !p.exists() {
            continue;
        }
        let head = item.head.clone();
        set.spawn(async move {
            let dirty = match run_git(&p, &["status", "--porcelain"], LOCAL_TIMEOUT_SECS).await {
                Ok(out) => {
                    let count = out.stdout.lines().filter(|l| !l.trim().is_empty()).count();
                    (count > 0, count)
                }
                Err(_) => (false, 0),
            };
            let date = if needs_date && !head.is_empty() {
                run_git(
                    &p,
                    &["log", "-1", "--format=%cd", "--date=format:%d.%m", &head],
                    LOCAL_TIMEOUT_SECS,
                )
                .await
                .ok()
                .map(|o| o.stdout.trim().to_string())
                .filter(|s| !s.is_empty())
            } else {
                None
            };
            (idx, dirty, date)
        });
    }

    while let Some(res) = set.join_next().await {
        if let Ok((idx, dirty, date)) = res {
            dirty_map.insert(idx, dirty);
            if let Some(d) = date {
                date_fallback.insert(idx, d);
            }
        }
    }

    let mut has_prunable = false;
    let mut worktrees = Vec::with_capacity(raw.len());
    for (idx, item) in raw.into_iter().enumerate() {
        let p = PathBuf::from(&item.path);
        let is_prunable = item.is_prunable || !p.exists();
        if is_prunable {
            has_prunable = true;
        }
        let clean_path = if is_prunable {
            item.path.replace('/', "\\")
        } else {
            clean_win_path(&p)
        };
        let is_current = normalize_win_key(Path::new(&clean_path)) == current_key;
        let name = Path::new(&clean_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| clean_path.clone());
        let (is_dirty, dirty_count) = dirty_map.get(&idx).copied().unwrap_or((false, 0));
        let is_merged = item
            .branch
            .as_deref()
            .is_some_and(|b| b != base_branch && merged_set.contains(b));
        let last_commit_date = item
            .branch
            .as_ref()
            .and_then(|b| dates.get(b).cloned())
            .or_else(|| date_fallback.remove(&idx))
            .unwrap_or_else(|| "--.--".to_string());

        worktrees.push(WorktreeInfo {
            path: clean_path,
            name,
            branch: item.branch,
            head_short: item.head.chars().take(7).collect(),
            is_main: idx == 0,
            is_current,
            is_locked: item.is_locked,
            is_prunable,
            prunable_reason: item.prunable_reason,
            is_dirty,
            dirty_count,
            is_merged,
            last_commit_date,
        });
    }

    Ok(WorktreeListResponse {
        main_repo_path,
        current_path,
        base_branch,
        has_prunable,
        worktrees,
    })
}

/// Maps `branch -> worktree_path` for all currently checked-out worktree branches.
pub(crate) async fn map_branch_worktrees(repo_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(out) = run_git(repo_path, &["worktree", "list", "--porcelain"], LOCAL_TIMEOUT_SECS).await {
        for item in parse_porcelain_worktrees(&out.stdout) {
            if item.is_prunable {
                continue;
            }
            if let Some(branch) = item.branch {
                let p = PathBuf::from(&item.path);
                if p.exists() {
                    map.insert(branch, clean_win_path(&p));
                }
            }
        }
    }
    map
}

/// Returns the path of the worktree where `branch` is currently checked out, if any.
pub async fn resolve_branch_worktree(repo_path: &Path, branch: &str) -> Result<Option<PathBuf>> {
    let b = validate_ref_name(branch, "branch")?;
    let map = map_branch_worktrees(repo_path).await;
    Ok(map.get(b).map(PathBuf::from))
}
