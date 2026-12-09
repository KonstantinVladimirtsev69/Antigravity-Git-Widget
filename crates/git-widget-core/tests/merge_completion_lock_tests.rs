use git_widget_core::{
    conflict::{clear_index_lock, continue_merge},
    integrate::{integrate_branches, IntegrationMode},
    safety::DirtyStrategy,
    status::get_status,
    CoreError,
};
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .expect("git failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_many_conflict_repo(repo: &Path, count: usize) {
    fs::create_dir_all(repo).unwrap();
    git(repo, &["init", "-b", "main"]);
    git(repo, &["config", "user.name", "Test"]);
    git(repo, &["config", "user.email", "test@example.com"]);
    for i in 0..count {
        fs::write(repo.join(format!("f_{i:03}.txt")), format!("base {i}\n")).unwrap();
    }
    git(repo, &["add", "."]);
    git(repo, &["commit", "-m", "init"]);

    git(repo, &["checkout", "-b", "developer"]);
    for i in 0..count {
        fs::write(repo.join(format!("f_{i:03}.txt")), format!("dev {i}\n")).unwrap();
    }
    git(repo, &["commit", "-am", "dev"]);

    git(repo, &["checkout", "main"]);
    for i in 0..count {
        fs::write(repo.join(format!("f_{i:03}.txt")), format!("main {i}\n")).unwrap();
    }
    git(repo, &["commit", "-am", "main"]);
}

#[tokio::test]
async fn batch_stages_over_fifty_resolved_conflicts_and_completes_merge() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("many_conflicts");
    let count = 65;
    init_many_conflict_repo(&repo, count);

    let out = integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(out.op_result.unwrap().has_conflicts);
    assert_eq!(get_status(&repo).await.unwrap().conflicts.len(), count);

    for i in 0..count {
        fs::write(repo.join(format!("f_{i:03}.txt")), format!("merged {i}\n")).unwrap();
    }

    let done = continue_merge(&repo).await.unwrap();
    assert!(done.success);
    let st = get_status(&repo).await.unwrap();
    assert!(!st.is_merging);
    assert!(st.conflicts.is_empty());
}

#[tokio::test]
async fn stale_index_lock_is_reported_in_status_and_cleared_safely() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("index_lock");
    init_many_conflict_repo(&repo, 2);

    integrate_branches(
        &repo,
        "developer",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    fs::write(repo.join("f_000.txt"), "resolved 0\n").unwrap();
    fs::write(repo.join("f_001.txt"), "resolved 1\n").unwrap();

    let lock_path = repo.join(".git").join("index.lock");
    fs::write(&lock_path, b"").unwrap();

    let st_locked = get_status(&repo).await.unwrap();
    assert!(st_locked.has_index_lock);

    let err = continue_merge(&repo).await.unwrap_err();
    assert!(
        matches!(err, CoreError::GitFailed { .. }),
        "expected GitFailed on index.lock, got: {err:?}"
    );

    let cleared = clear_index_lock(&repo).await.unwrap();
    assert!(cleared.success);
    assert!(!lock_path.exists());
    assert!(!get_status(&repo).await.unwrap().has_index_lock);

    let done = continue_merge(&repo).await.unwrap();
    assert!(done.success);
    assert!(!get_status(&repo).await.unwrap().is_merging);
}
