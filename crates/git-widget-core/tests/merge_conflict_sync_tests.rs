use git_widget_core::{
    conflict::{continue_merge, resolve_conflict_file},
    integrate::{integrate_branches, IntegrationMode},
    ops::{checkout_branch, stash_save},
    safety::{abort_merge, run_with_dirty_guard, DirtyStrategy, GuardedOpKind},
    status::get_status,
    CoreError,
};
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

fn git_sync(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("failed to execute git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn init_conflict_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_sync(dir, &["init", "-b", "main"]);
    git_sync(dir, &["config", "user.email", "test@example.com"]);
    git_sync(dir, &["config", "user.name", "Test User"]);
    fs::write(dir.join("file.txt"), "base\n").unwrap();
    git_sync(dir, &["add", "."]);
    git_sync(dir, &["commit", "-m", "base"]);

    git_sync(dir, &["checkout", "-b", "developer"]);
    fs::write(dir.join("file.txt"), "developer change\n").unwrap();
    git_sync(dir, &["commit", "-am", "developer change"]);

    git_sync(dir, &["checkout", "main"]);
    fs::write(dir.join("file.txt"), "main change\n").unwrap();
    git_sync(dir, &["commit", "-am", "main change"]);

    // User starts on developer and integrates developer -> main
    git_sync(dir, &["checkout", "developer"]);
}

#[tokio::test]
async fn active_merge_conflict_blocks_stash_checkout_and_reintegrate() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("conflict");
    init_conflict_repo(&repo);

    let outcome = integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(!outcome.blocked_dirty);
    let op = outcome.op_result.unwrap();
    assert!(!op.success);
    assert!(op.has_conflicts);

    let st = get_status(&repo).await.unwrap();
    assert_eq!(st.branch, "main");
    assert!(st.is_merging);
    assert_eq!(st.conflicts, vec!["file.txt".to_string()]);
    assert_eq!(st.conflict_states.len(), 1);
    assert_eq!(st.conflict_states[0].path, "file.txt");
    assert!(st.conflict_states[0].has_markers);

    // Even after AI removes conflict markers on disk without staging,
    // checkout / stash / re-integrate MUST be blocked cleanly (never offering StashAndPop).
    fs::write(repo.join("file.txt"), "resolved content\n").unwrap();
    let st_edited = get_status(&repo).await.unwrap();
    assert_eq!(st_edited.conflicts, vec!["file.txt".to_string()]);
    assert_eq!(st_edited.conflict_states.len(), 1);
    assert!(!st_edited.conflict_states[0].has_markers);

    let err_fail_dirty = run_with_dirty_guard(
        &repo,
        GuardedOpKind::Checkout,
        Some("developer"),
        DirtyStrategy::FailIfDirty,
    )
    .await;
    assert!(
        matches!(err_fail_dirty, Err(CoreError::InvalidInput(_))),
        "expected InvalidInput blocking checkout during merge, got {err_fail_dirty:?}"
    );

    let err_stash_pop = run_with_dirty_guard(
        &repo,
        GuardedOpKind::Checkout,
        Some("developer"),
        DirtyStrategy::StashAndPop,
    )
    .await;
    assert!(
        matches!(err_stash_pop, Err(CoreError::InvalidInput(_))),
        "expected InvalidInput blocking stash-checkout-pop during merge, got {err_stash_pop:?}"
    );

    let err_stash = stash_save(&repo, Some("wip")).await;
    assert!(
        matches!(err_stash, Err(CoreError::InvalidInput(_))),
        "expected InvalidInput blocking stash_save during merge, got {err_stash:?}"
    );

    let err_reintegrate = integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::StashAndPop,
    )
    .await;
    assert!(
        matches!(err_reintegrate, Err(CoreError::InvalidInput(_))),
        "expected InvalidInput blocking re-integration during merge, got {err_reintegrate:?}"
    );

    // MERGE_HEAD must still be intact
    assert!(get_status(&repo).await.unwrap().is_merging);
}

#[tokio::test]
async fn ai_edit_removing_markers_allows_continue_merge_and_checkout() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("resolve");
    init_conflict_repo(&repo);

    let outcome = integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(outcome.op_result.unwrap().has_conflicts);

    // Cannot continue merge while markers remain
    let still_markers = continue_merge(&repo).await;
    assert!(matches!(still_markers, Err(CoreError::InvalidInput(_))));

    // Simulate AI editing file.txt to resolve markers without running git add
    fs::write(repo.join("file.txt"), "merged main + developer\n").unwrap();

    let done = continue_merge(&repo).await.unwrap();
    assert!(done.success);
    assert!(!done.has_conflicts);

    let st = get_status(&repo).await.unwrap();
    assert!(!st.is_merging);
    assert!(st.conflicts.is_empty());
    assert!(!st.is_dirty);

    // Switching back to developer now succeeds cleanly
    let sw = checkout_branch(&repo, "developer").await.unwrap();
    assert!(sw.success);
    assert_eq!(get_status(&repo).await.unwrap().branch, "developer");
}

#[tokio::test]
async fn resolve_conflict_file_validates_markers_and_stages() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("stage_conflict");
    init_conflict_repo(&repo);

    integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();

    let rejected = resolve_conflict_file(&repo, "file.txt").await;
    assert!(matches!(rejected, Err(CoreError::InvalidInput(_))));

    fs::write(repo.join("file.txt"), "cleanly resolved\n").unwrap();
    let staged = resolve_conflict_file(&repo, "file.txt").await.unwrap();
    assert!(staged.success);

    let st = get_status(&repo).await.unwrap();
    assert!(st.conflicts.is_empty());
    assert!(st.is_merging);

    // Stashing while MERGE_HEAD is still active (even after git add) must STILL be blocked
    // so MERGE_HEAD is never silently wiped.
    let blocked_stash = run_with_dirty_guard(
        &repo,
        GuardedOpKind::Checkout,
        Some("developer"),
        DirtyStrategy::StashAndPop,
    )
    .await;
    assert!(matches!(blocked_stash, Err(CoreError::InvalidInput(_))));
    assert!(get_status(&repo).await.unwrap().is_merging);

    let done = continue_merge(&repo).await.unwrap();
    assert!(done.success);
    assert!(!get_status(&repo).await.unwrap().is_merging);
}

#[tokio::test]
async fn squash_conflict_completes_and_aborts_cleanly() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("squash_conflict");
    init_conflict_repo(&repo);

    let out = integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Squash,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(out.op_result.unwrap().has_conflicts);

    // Abort cleans up SQUASH_MSG and conflicts
    assert!(abort_merge(&repo).await.unwrap().success);
    let st = get_status(&repo).await.unwrap();
    assert!(!st.is_merging);
    assert!(st.conflicts.is_empty());
    assert!(!repo.join(".git").join("SQUASH_MSG").exists());

    // Re-trigger squash conflict, resolve, and complete
    checkout_branch(&repo, "developer").await.unwrap();
    integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Squash,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    fs::write(repo.join("file.txt"), "squash resolved\n").unwrap();
    let done = continue_merge(&repo).await.unwrap();
    assert!(done.success);
    assert!(!get_status(&repo).await.unwrap().is_dirty);
}

#[tokio::test]
async fn stash_pop_conflict_during_guarded_checkout_is_reported() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("stash_conflict");
    init_conflict_repo(&repo);

    // On developer, make an uncommitted change to file.txt that conflicts with main
    fs::write(repo.join("file.txt"), "uncommitted dev edit\n").unwrap();

    let outcome = run_with_dirty_guard(
        &repo,
        GuardedOpKind::Checkout,
        Some("main"),
        DirtyStrategy::StashAndPop,
    )
    .await
    .unwrap();

    assert!(!outcome.stash_restored);
    let op = outcome.op_result.unwrap();
    assert!(!op.success, "stash pop conflict must not report success=true");
    assert!(op.has_conflicts, "stash pop conflict must report has_conflicts=true");
}
