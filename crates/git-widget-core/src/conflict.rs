//! Conflict marker inspection, active merge/rebase guards, and merge completion.

use crate::{
    error::{CoreError, Result},
    git_cli::{run_git, run_git_raw, LOCAL_TIMEOUT_SECS},
    ops::OpResult,
    status::{get_status, resolve_git_dir_path, RepoStatus},
    validation::ensure_inside_repo,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConflictFileState {
    pub path: String,
    pub has_markers: bool,
}

/// Returns true if the file inside `repo_path` contains standard git conflict markers.
pub fn file_has_conflict_markers(repo_path: &Path, rel_path: &str) -> bool {
    let Ok(full) = ensure_inside_repo(repo_path, rel_path) else {
        return false;
    };
    let Ok(bytes) = fs::read(&full) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    text.lines().any(|line| {
        let trimmed = line.trim_end_matches('\r');
        trimmed.starts_with("<<<<<<<")
            || trimmed == "======="
            || trimmed.starts_with("======= ")
            || trimmed.starts_with(">>>>>>>")
    })
}

/// Inspects each conflicted path on disk to determine whether conflict markers remain.
pub fn inspect_conflict_states(repo_path: &Path, conflicts: &[String]) -> Vec<ConflictFileState> {
    conflicts
        .iter()
        .map(|path| ConflictFileState {
            path: path.clone(),
            has_markers: file_has_conflict_markers(repo_path, path),
        })
        .collect()
}

/// Blocks branch switching, stashing, or new integrations while a merge/rebase/conflict is active.
pub fn ensure_no_active_conflict(status: &RepoStatus, action: &str) -> Result<()> {
    if status.is_rebasing {
        return Err(CoreError::InvalidInput(format!(
            "Cannot {action} while a rebase is in progress on '{}'. Complete or abort the rebase first.",
            status.branch
        )));
    }
    if status.is_merging {
        return Err(CoreError::InvalidInput(format!(
            "Cannot {action} while a merge is in progress on '{}'. Complete or abort the merge first.",
            status.branch
        )));
    }
    if !status.conflicts.is_empty() {
        return Err(CoreError::InvalidInput(format!(
            "Cannot {action} while {} conflicted file(s) remain unmerged. Resolve or abort conflicts first.",
            status.conflicts.len()
        )));
    }
    Ok(())
}

/// Validates that conflict markers were removed from `file_path` and stages it in git index.
pub async fn resolve_conflict_file(repo_path: &Path, file_path: &str) -> Result<OpResult> {
    ensure_inside_repo(repo_path, file_path)?;
    if file_has_conflict_markers(repo_path, file_path) {
        return Err(CoreError::InvalidInput(format!(
            "Conflict markers (<<<<<<< / ======= / >>>>>>>) still present in {file_path}"
        )));
    }
    run_git(repo_path, &["add", "--", file_path], LOCAL_TIMEOUT_SECS).await?;
    Ok(OpResult {
        success: true,
        message: format!("Marked {file_path} as resolved"),
        has_conflicts: false,
    })
}

const MERGE_COMMIT_TIMEOUT_SECS: u64 = 60;
const ADD_BATCH_SIZE: usize = 50;

/// Auto-stages cleanly resolved conflict files (refusing if markers remain) and completes the merge.
pub async fn continue_merge(repo_path: &Path) -> Result<OpResult> {
    let st = get_status(repo_path).await?;
    if st.is_rebasing {
        return Err(CoreError::InvalidInput(
            "Rebase is in progress; use Continue Rebase instead.".to_string(),
        ));
    }

    let with_markers: Vec<String> = st
        .conflict_states
        .iter()
        .filter(|c| c.has_markers)
        .map(|c| c.path.clone())
        .collect();
    if !with_markers.is_empty() {
        return Err(CoreError::InvalidInput(format!(
            "Conflict markers still present in: {}",
            with_markers.join(", ")
        )));
    }

    for path in &st.conflicts {
        ensure_inside_repo(repo_path, path)?;
    }
    for chunk in st.conflicts.chunks(ADD_BATCH_SIZE) {
        let mut args: Vec<&str> = Vec::with_capacity(2 + chunk.len());
        args.push("add");
        args.push("--");
        for path in chunk {
            args.push(path.as_str());
        }
        run_git(repo_path, &args, MERGE_COMMIT_TIMEOUT_SECS).await?;
    }

    let st_after = get_status(repo_path).await?;
    if !st_after.conflicts.is_empty() {
        return Ok(OpResult {
            success: false,
            message: "Remaining unresolved conflicts".to_string(),
            has_conflicts: true,
        });
    }

    let git_dir = resolve_git_dir_path(repo_path).await;
    let has_merge_head = git_dir.join("MERGE_HEAD").exists();
    let has_cherry_pick = git_dir.join("CHERRY_PICK_HEAD").exists();
    let has_squash_msg = git_dir.join("SQUASH_MSG").exists();

    let out = if has_merge_head || has_cherry_pick || has_squash_msg {
        run_git_raw(
            repo_path,
            &["-c", "core.editor=true", "commit", "--no-edit"],
            MERGE_COMMIT_TIMEOUT_SECS,
        )
        .await?
    } else {
        return Ok(OpResult {
            success: true,
            message: "Resolved conflicts staged in index".to_string(),
            has_conflicts: false,
        });
    };

    if out.success {
        return Ok(OpResult {
            success: true,
            message: format!("Merge completed on {}", st_after.branch),
            has_conflicts: false,
        });
    }

    let st_err = get_status(repo_path).await?;
    if !st_err.conflicts.is_empty() {
        return Ok(OpResult {
            success: false,
            message: "Remaining merge conflicts".to_string(),
            has_conflicts: true,
        });
    }

    let detail = out.stderr.trim();
    let msg = if detail.is_empty() {
        out.stdout.trim().to_string()
    } else {
        detail.to_string()
    };
    Err(CoreError::GitFailed {
        code: out.code,
        stderr: msg,
    })
}

/// Removes a stale `.git/index.lock` file when no active git writer holds it.
pub async fn clear_index_lock(repo_path: &Path) -> Result<OpResult> {
    let git_dir = resolve_git_dir_path(repo_path).await;
    let lock_path = git_dir.join("index.lock");
    if !lock_path.exists() {
        return Ok(OpResult {
            success: true,
            message: "No .git/index.lock file present".to_string(),
            has_conflicts: false,
        });
    }
    fs::remove_file(&lock_path).map_err(|e| {
        CoreError::InvalidInput(format!(
            "Failed to remove {}: {e} (another git process may still be active)",
            lock_path.display()
        ))
    })?;
    Ok(OpResult {
        success: true,
        message: "Removed stale .git/index.lock".to_string(),
        has_conflicts: false,
    })
}
