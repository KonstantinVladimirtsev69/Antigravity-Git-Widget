use git_widget_core::{
    integrate::{integrate_branches, IntegrationMode},
    safety::DirtyStrategy,
    scanner::scan_repositories,
    status::get_status,
    sync::pull_both_branches,
    worktrees::{add_worktree, list_worktrees, prune_worktrees, remove_worktree},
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
        .expect("failed to run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_sync(dir, &["init", "-b", "main"]);
    git_sync(dir, &["config", "user.email", "test@example.com"]);
    git_sync(dir, &["config", "user.name", "Test User"]);
    fs::write(dir.join("README.md"), "# Init\n").unwrap();
    git_sync(dir, &["add", "."]);
    git_sync(dir, &["commit", "-m", "initial commit"]);
}

fn is_dd_mm(val: &str) -> bool {
    let bytes = val.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'.'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
}

#[tokio::test]
async fn scanner_resolves_main_repo_path_and_status_includes_dd_mm_and_branch_worktrees() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    fs::create_dir_all(&bare).unwrap();
    git_sync(&bare, &["init", "--bare", "-b", "main"]);

    let repo = tmp.path().join("my-app");
    init_repo(&repo);
    git_sync(&repo, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git_sync(&repo, &["push", "-u", "origin", "main"]);

    let wt_dir = tmp.path().join("_worktrees").join("my-app-feat");
    fs::create_dir_all(wt_dir.parent().unwrap()).unwrap();
    git_sync(
        &repo,
        &["worktree", "add", "-b", "ai/123-feat", wt_dir.to_str().unwrap(), "main"],
    );

    let scanned = scan_repositories(&[tmp.path().to_path_buf()], 3).unwrap();
    let wt_info = scanned.iter().find(|r| r.name == "my-app-feat").unwrap();
    assert!(wt_info.is_worktree);
    let expected_main = repo.canonicalize().unwrap();
    let actual_main = Path::new(wt_info.main_repo_path.as_deref().unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(actual_main, expected_main);

    let st = get_status(&repo).await.unwrap();
    let main_date = st
        .branch_tracking
        .get("main")
        .and_then(|t| t.last_commit_date.as_deref())
        .unwrap();
    assert!(is_dd_mm(main_date), "expected dd.mm, got {main_date}");
    let remote_date = st.remote_branch_dates.get("origin/main").unwrap();
    assert!(is_dd_mm(remote_date), "expected dd.mm, got {remote_date}");

    let wt_bound = st.branch_worktrees.get("ai/123-feat").unwrap();
    assert_eq!(
        Path::new(wt_bound).canonicalize().unwrap(),
        wt_dir.canonicalize().unwrap()
    );
}

#[tokio::test]
async fn worktree_add_list_dirty_merged_remove_and_prune_lifecycle() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("globaldriveUI");
    init_repo(&repo);

    // Add worktree using auto path ../_worktrees/<repo>-<slug>
    let added = add_worktree(&repo, "feat/ui-fix", Some("main")).await.unwrap();
    assert!(added.success);
    let wt_path = Path::new(added.worktree_path.as_deref().unwrap()).to_path_buf();
    assert!(wt_path.exists());
    assert!(wt_path.to_string_lossy().contains("_worktrees"));

    // Dirty the new worktree
    fs::write(wt_path.join("wip.txt"), "dirty\n").unwrap();

    // List from both main and linked worktree
    let listed = list_worktrees(&wt_path).await.unwrap();
    assert_eq!(listed.worktrees.len(), 2);
    let main_wt = listed.worktrees.iter().find(|w| w.is_main).unwrap();
    let feat_wt = listed.worktrees.iter().find(|w| !w.is_main).unwrap();
    assert!(is_dd_mm(&main_wt.last_commit_date));
    assert!(is_dd_mm(&feat_wt.last_commit_date));
    assert!(feat_wt.is_current);
    assert!(feat_wt.is_dirty);
    assert_eq!(feat_wt.dirty_count, 1);
    assert_eq!(feat_wt.branch.as_deref(), Some("feat/ui-fix"));
    assert!(feat_wt.is_merged); // no unique commits ahead of main yet

    // Cannot remove main worktree
    assert!(remove_worktree(&repo, &main_wt.path, true, false).await.is_err());

    // Force remove linked worktree + delete its branch
    let removed = remove_worktree(&wt_path, &feat_wt.path, true, true).await.unwrap();
    assert!(removed.success);
    assert!(!wt_path.exists());

    // Create another worktree, delete folder manually, then prune
    let added2 = add_worktree(&repo, "feat/stale", Some("main")).await.unwrap();
    let wt2_path = Path::new(added2.worktree_path.as_deref().unwrap()).to_path_buf();
    fs::remove_dir_all(&wt2_path).unwrap();

    let listed_stale = list_worktrees(&repo).await.unwrap();
    assert!(listed_stale.has_prunable);
    assert!(listed_stale.worktrees.iter().any(|w| w.is_prunable));

    let pruned = prune_worktrees(&repo).await.unwrap();
    assert!(pruned.success);
    let listed_after_prune = list_worktrees(&repo).await.unwrap();
    assert!(!listed_after_prune.has_prunable);
    assert_eq!(listed_after_prune.worktrees.len(), 1);
}

#[tokio::test]
async fn cross_worktree_merge_and_pull_both_work_when_target_is_in_main_worktree() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    fs::create_dir_all(&bare).unwrap();
    git_sync(&bare, &["init", "--bare", "-b", "main"]);

    let main_wt = tmp.path().join("app");
    init_repo(&main_wt);
    git_sync(&main_wt, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git_sync(&main_wt, &["push", "-u", "origin", "main"]);

    // Second clone pushes an update to remote main
    let peer = tmp.path().join("peer");
    Command::new("git")
        .args(["clone", bare.to_str().unwrap(), peer.to_str().unwrap()])
        .output()
        .unwrap();
    git_sync(&peer, &["config", "user.email", "test@example.com"]);
    git_sync(&peer, &["config", "user.name", "Test User"]);
    fs::write(peer.join("peer.txt"), "from peer\n").unwrap();
    git_sync(&peer, &["add", "."]);
    git_sync(&peer, &["commit", "-m", "peer main update"]);
    git_sync(&peer, &["push"]);

    // Create worktree for ai/task while main_wt stays on main
    let added = add_worktree(&main_wt, "ai/56f-task", Some("main")).await.unwrap();
    let task_wt = Path::new(added.worktree_path.as_deref().unwrap()).to_path_buf();
    fs::write(task_wt.join("feature.txt"), "new feature\n").unwrap();
    git_sync(&task_wt, &["add", "."]);
    git_sync(&task_wt, &["commit", "-m", "implement feature"]);

    // Pull both branches from inside task_wt (main is checked out in main_wt!)
    let pulled = pull_both_branches(&task_wt, "ai/56f-task", "main", Some("origin"))
        .await
        .unwrap();
    assert!(pulled.success);
    assert!(main_wt.join("peer.txt").exists());

    // Dirty target worktree blocks integration cleanly with dirty_repo_path
    fs::write(main_wt.join("dirty_main.txt"), "uncommitted\n").unwrap();
    let blocked = integrate_branches(
        &task_wt,
        "ai/56f-task",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(blocked.blocked_dirty);
    assert!(blocked.dirty_files.contains(&"dirty_main.txt".to_string()));
    assert_eq!(
        Path::new(blocked.dirty_repo_path.as_deref().unwrap())
            .canonicalize()
            .unwrap(),
        main_wt.canonicalize().unwrap()
    );

    // Clean dirty file, then merge ai/56f-task -> main while viewing task_wt
    fs::remove_file(main_wt.join("dirty_main.txt")).unwrap();
    let merged = integrate_branches(
        &task_wt,
        "ai/56f-task",
        "main",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(!merged.blocked_dirty);
    assert!(merged.op_result.unwrap().success);
    assert!(main_wt.join("feature.txt").exists());
    assert_eq!(
        Path::new(merged.target_repo_path.as_deref().unwrap())
            .canonicalize()
            .unwrap(),
        main_wt.canonicalize().unwrap()
    );
}

#[tokio::test]
async fn linked_worktree_merge_into_unopened_target_runs_in_main_worktree_and_returns_target_path() {
    let tmp = TempDir::new().unwrap();
    let main_wt = tmp.path().join("app");
    init_repo(&main_wt);
    git_sync(&main_wt, &["branch", "developer", "main"]);

    // main_wt stays on `main`; linked task_wt works on `ai/77-feat`
    let added = add_worktree(&main_wt, "ai/77-feat", Some("developer"))
        .await
        .unwrap();
    let task_wt = Path::new(added.worktree_path.as_deref().unwrap()).to_path_buf();
    fs::write(task_wt.join("wt-feat.txt"), "feature work\n").unwrap();
    git_sync(&task_wt, &["add", "."]);
    git_sync(&task_wt, &["commit", "-m", "feat in linked wt"]);

    // Integrating ai/77-feat -> developer from task_wt must execute in main_wt (root)
    // and return target_repo_path = Some(main_wt), keeping task_wt untouched on ai/77-feat.
    let merged = integrate_branches(
        &task_wt,
        "ai/77-feat",
        "developer",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(!merged.blocked_dirty);
    assert!(merged.op_result.as_ref().unwrap().success);
    assert_eq!(
        Path::new(merged.target_repo_path.as_deref().expect("target_repo_path must point to root"))
            .canonicalize()
            .unwrap(),
        main_wt.canonicalize().unwrap()
    );
    assert_eq!(get_status(&main_wt).await.unwrap().branch, "developer");
    assert!(main_wt.join("wt-feat.txt").exists());
    assert_eq!(get_status(&task_wt).await.unwrap().branch, "ai/77-feat");

    // Merging developer -> ai/77-feat (← into current) from task_wt stays inside task_wt.
    fs::write(main_wt.join("dev-extra.txt"), "from dev\n").unwrap();
    git_sync(&main_wt, &["add", "."]);
    git_sync(&main_wt, &["commit", "-m", "dev update"]);
    let synced_back = integrate_branches(
        &task_wt,
        "developer",
        "ai/77-feat",
        IntegrationMode::Merge,
        DirtyStrategy::FailIfDirty,
    )
    .await
    .unwrap();
    assert!(synced_back.op_result.as_ref().unwrap().success);
    assert!(task_wt.join("dev-extra.txt").exists());
    assert_eq!(get_status(&task_wt).await.unwrap().branch, "ai/77-feat");
}
