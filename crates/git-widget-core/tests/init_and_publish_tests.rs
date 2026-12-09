use git_widget_core::{
    error::CoreError,
    github::bind_remote_and_publish,
    ops::{add_remote, init_repo, publish_branch},
    status::get_status,
};
use std::{path::Path, process::Command};

fn run_git_sync(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn unborn_head_status_includes_current_branch_in_local_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("fresh-repo");
    init_repo(&repo).await.unwrap();
    run_git_sync(&repo, &["checkout", "-b", "feat/overseer-mvp"]);

    let st = get_status(&repo).await.unwrap();
    assert_eq!(st.branch, "feat/overseer-mvp");
    assert!(
        st.local_branches.contains(&"feat/overseer-mvp".to_string()),
        "expected unborn current branch in local_branches, got {:?}",
        st.local_branches
    );
}

#[tokio::test]
async fn publish_branch_on_unborn_repo_returns_clear_error() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("unborn-repo");
    let bare = tmp.path().join("remote.git");
    init_repo(&repo).await.unwrap();
    std::fs::create_dir_all(&bare).unwrap();
    run_git_sync(&bare, &["init", "--bare"]);
    add_remote(&repo, "origin", &bare.to_string_lossy()).await.unwrap();

    let err = publish_branch(&repo, Some("origin"))
        .await
        .expect_err("publishing an unborn branch must return an actionable error");
    match err {
        CoreError::InvalidInput(msg) => {
            assert!(
                msg.to_lowercase().contains("no commits"),
                "expected 'no commits' in error message, got: {msg}"
            );
        }
        other => panic!("expected InvalidInput, got: {other:?}"),
    }
}

#[tokio::test]
async fn bind_remote_and_publish_on_unborn_repo_succeeds_without_push_error() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("unborn-gh");
    let bare = tmp.path().join("remote.git");
    init_repo(&repo).await.unwrap();
    std::fs::create_dir_all(&bare).unwrap();
    run_git_sync(&bare, &["init", "--bare"]);

    let remote_url = bare.to_string_lossy().to_string();
    let res = bind_remote_and_publish(&repo, &remote_url).await.unwrap();
    assert!(res.success);
    assert!(
        res.message.contains("Created on GitHub"),
        "expected Created on GitHub notice, got: {}",
        res.message
    );
    assert!(
        res.message.to_lowercase().contains("commit"),
        "expected initial commit instruction, got: {}",
        res.message
    );

    let st = get_status(&repo).await.unwrap();
    assert_eq!(st.remotes, vec!["origin".to_string()]);
}

#[tokio::test]
async fn bind_remote_and_publish_reports_warning_when_push_fails_after_remote_set() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("commit-bad-remote");
    init_repo(&repo).await.unwrap();
    run_git_sync(&repo, &["config", "user.name", "Test"]);
    run_git_sync(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("README.md"), "# hi\n").unwrap();
    run_git_sync(&repo, &["add", "README.md"]);
    run_git_sync(&repo, &["commit", "-m", "init"]);

    let missing_remote = tmp.path().join("does-not-exist.git").to_string_lossy().to_string();
    let res = bind_remote_and_publish(&repo, &missing_remote).await.unwrap();
    assert!(res.success);
    assert!(res.message.contains("Created on GitHub"));
    assert!(
        res.message.to_lowercase().contains("push"),
        "expected push warning in message, got: {}",
        res.message
    );

    let st = get_status(&repo).await.unwrap();
    assert_eq!(st.remotes, vec!["origin".to_string()]);
}

#[tokio::test]
async fn bind_remote_and_publish_pushes_when_repo_has_commits() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("commit-ok");
    let bare = tmp.path().join("remote.git");
    init_repo(&repo).await.unwrap();
    std::fs::create_dir_all(&bare).unwrap();
    run_git_sync(&bare, &["init", "--bare"]);

    run_git_sync(&repo, &["config", "user.name", "Test"]);
    run_git_sync(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("README.md"), "# hi\n").unwrap();
    run_git_sync(&repo, &["add", "README.md"]);
    run_git_sync(&repo, &["commit", "-m", "init"]);

    let remote_url = bare.to_string_lossy().to_string();
    let res = bind_remote_and_publish(&repo, &remote_url).await.unwrap();
    assert!(res.success);
    assert!(res.message.contains("published!"), "got: {}", res.message);

    let st = get_status(&repo).await.unwrap();
    assert_eq!(st.upstream.as_deref(), Some("origin/main"));
}
