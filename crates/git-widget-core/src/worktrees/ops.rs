//! Worktree mutation commands: add, remove, and prune.

use super::{clean_win_path, list_worktrees, normalize_win_key, WorktreeOpResult};
use crate::{
    branches::delete_branch,
    error::{CoreError, Result},
    git_cli::{run_git, LOCAL_TIMEOUT_SECS},
    status::get_status,
    validation::validate_ref_name,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn sanitize_slug(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn next_auto_worktree_path(main_repo: &Path, branch: &str) -> Result<PathBuf> {
    let parent = main_repo.parent().ok_or_else(|| {
        CoreError::InvalidInput("Cannot determine parent folder of main repository".to_string())
    })?;
    let repo_name = main_repo
        .file_name()
        .map(|n| sanitize_slug(&n.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "repo".to_string());
    let branch_slug = sanitize_slug(branch);
    let slug = if branch_slug.is_empty() {
        format!("{repo_name}-wt")
    } else {
        format!("{repo_name}-{branch_slug}")
    };
    let root = parent.join("_worktrees");
    fs::create_dir_all(&root)?;

    let mut candidate = root.join(&slug);
    let mut n = 2usize;
    while candidate.exists() {
        candidate = root.join(format!("{slug}-{n}"));
        n += 1;
    }
    Ok(candidate)
}

/// Creates a new worktree under `../_worktrees/<repo>-<branch>` for a new or existing branch.
pub async fn add_worktree(
    repo_path: &Path,
    branch: &str,
    base_branch: Option<&str>,
) -> Result<WorktreeOpResult> {
    let b = validate_ref_name(branch, "branch name")?.to_string();
    let base = match base_branch.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => Some(validate_ref_name(v, "base branch")?.to_string()),
        None => None,
    };

    let listed = list_worktrees(repo_path).await?;
    if let Some(existing_wt) = listed
        .worktrees
        .iter()
        .find(|w| !w.is_prunable && w.branch.as_deref() == Some(b.as_str()))
    {
        return Err(CoreError::InvalidInput(format!(
            "Branch '{b}' is already checked out in worktree '{}'",
            existing_wt.name
        )));
    }

    let main_repo = PathBuf::from(&listed.main_repo_path);
    let target_dir = next_auto_worktree_path(&main_repo, &b)?;
    let target_str = target_dir.to_string_lossy().to_string();

    let st = get_status(&main_repo).await?;
    let branch_exists = st.local_branches.iter().any(|lb| lb == &b);
    if branch_exists {
        run_git(&main_repo, &["worktree", "add", &target_str, &b], LOCAL_TIMEOUT_SECS).await?;
    } else if let Some(ref base_ref) = base {
        run_git(
            &main_repo,
            &["worktree", "add", "-b", &b, &target_str, base_ref],
            LOCAL_TIMEOUT_SECS,
        )
        .await?;
    } else {
        run_git(
            &main_repo,
            &["worktree", "add", "-b", &b, &target_str],
            LOCAL_TIMEOUT_SECS,
        )
        .await?;
    }

    let final_path = clean_win_path(&target_dir);
    Ok(WorktreeOpResult {
        success: true,
        message: format!("Created worktree for {b}"),
        worktree_path: Some(final_path),
        branch: Some(b),
    })
}

/// Removes a linked worktree (never main) and optionally deletes its branch.
pub async fn remove_worktree(
    repo_path: &Path,
    worktree_path: &str,
    force: bool,
    delete_wt_branch: bool,
) -> Result<WorktreeOpResult> {
    let listed = list_worktrees(repo_path).await?;
    let target_key = normalize_win_key(Path::new(worktree_path));
    let target = listed
        .worktrees
        .iter()
        .find(|w| normalize_win_key(Path::new(&w.path)) == target_key)
        .ok_or_else(|| CoreError::InvalidInput("Worktree not found".to_string()))?;

    if target.is_main {
        return Err(CoreError::InvalidInput(
            "Cannot remove the main repository worktree".to_string(),
        ));
    }

    let main_repo = PathBuf::from(&listed.main_repo_path);
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&target.path);
    run_git(&main_repo, &args, LOCAL_TIMEOUT_SECS).await?;

    let mut message = format!("Removed worktree {}", target.name);
    if delete_wt_branch {
        if let Some(ref b) = target.branch {
            match delete_branch(&main_repo, b, force).await {
                Ok(_) => message.push_str(&format!(" and deleted branch {b}")),
                Err(_) => message.push_str(&format!(" (kept unmerged branch {b})")),
            }
        }
    }

    Ok(WorktreeOpResult {
        success: true,
        message,
        worktree_path: Some(listed.main_repo_path),
        branch: target.branch.clone(),
    })
}

/// Prunes stale/missing worktree metadata from the repository.
pub async fn prune_worktrees(repo_path: &Path) -> Result<WorktreeOpResult> {
    let listed = list_worktrees(repo_path).await?;
    let main_repo = PathBuf::from(&listed.main_repo_path);
    let out = run_git(&main_repo, &["worktree", "prune", "--verbose"], LOCAL_TIMEOUT_SECS).await?;
    let text = out.stdout.trim();
    let message = if text.is_empty() {
        "Worktrees pruned".to_string()
    } else {
        text.to_string()
    };
    Ok(WorktreeOpResult {
        success: true,
        message,
        worktree_path: Some(listed.main_repo_path),
        branch: None,
    })
}
