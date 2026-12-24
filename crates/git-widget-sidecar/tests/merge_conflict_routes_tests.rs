use axum::{
    routing::{get, post},
    Router,
};
use git_widget_core::{
    integrate::IntegrationMode, ops::OpResult, scanner::ScannerConfig, status::RepoStatus,
};
use git_widget_sidecar::{
    clone_routes::CloneManager,
    git_routes::guarded_handler,
    integrate_routes::{
        clear_index_lock_handler, continue_merge_handler, integrate_handler,
        resolve_conflict_handler,
    },
    notifications::NotificationManager,
    routes::{status_handler, AppState},
    update_routes::UpdateManager,
};
use std::{
    fs,
    net::SocketAddr,
    path::Path,
    process::Command as StdCommand,
    sync::Arc,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::RwLock,
};

fn git_sync(dir: &Path, args: &[&str]) {
    let out = StdCommand::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn make_state() -> Arc<AppState> {
    Arc::new(AppState {
        ui_token: Some("secret-tok".to_string()),
        agentapi_exe: None,
        project_id: None,
        conversation_id: None,
        config: Arc::new(RwLock::new(ScannerConfig::default())),
        serve_port: Some(41234),
        port_file: None,
        watch_parent_pid: None,
        update: Arc::new(UpdateManager::new_for_tests(
            "http://127.0.0.1:0",
            vec![],
            None,
            None,
            true,
        )),
        clone: Arc::new(CloneManager::new_for_tests()),
        notifications: Arc::new(NotificationManager::new()),
    })
}

async fn spawn_sidecar() -> SocketAddr {
    let app = Router::new()
        .route("/api/status", get(status_handler))
        .route("/api/git/guarded", post(guarded_handler))
        .route("/api/git/integrate", post(integrate_handler))
        .route("/api/git/resolve-conflict", post(resolve_conflict_handler))
        .route("/api/git/continue-merge", post(continue_merge_handler))
        .route("/api/git/clear-index-lock", post(clear_index_lock_handler))
        .with_state(make_state());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn http_post(addr: SocketAddr, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nX-Sidecar-Token: secret-tok\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, resp_body) = text.split_once("\r\n\r\n").unwrap();
    let status: u16 = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, resp_body.to_string())
}

async fn http_get(addr: SocketAddr, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nX-Sidecar-Token: secret-tok\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, resp_body) = text.split_once("\r\n\r\n").unwrap();
    let status: u16 = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, resp_body.to_string())
}

#[tokio::test]
async fn conflict_routes_enforce_markers_block_checkout_and_complete_merge() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    git_sync(&repo, &["init", "-b", "main"]);
    git_sync(&repo, &["config", "user.email", "test@example.com"]);
    git_sync(&repo, &["config", "user.name", "Test User"]);
    fs::write(repo.join("app.txt"), "base\n").unwrap();
    git_sync(&repo, &["add", "."]);
    git_sync(&repo, &["commit", "-m", "base"]);
    git_sync(&repo, &["checkout", "-b", "developer"]);
    fs::write(repo.join("app.txt"), "dev\n").unwrap();
    git_sync(&repo, &["commit", "-am", "dev"]);
    git_sync(&repo, &["checkout", "main"]);
    fs::write(repo.join("app.txt"), "main\n").unwrap();
    git_sync(&repo, &["commit", "-am", "main"]);
    git_sync(&repo, &["checkout", "developer"]);

    let addr = spawn_sidecar().await;
    let repo_str = repo.to_string_lossy().to_string();

    let (st_code, _) = http_post(
        addr,
        "/api/git/integrate",
        &serde_json::json!({
            "repo": repo_str,
            "source": "developer",
            "target": "main",
            "mode": IntegrationMode::Merge,
            "strategy": { "mode": "fail_if_dirty" }
        })
        .to_string(),
    )
    .await;
    assert_eq!(st_code, 200);

    // Checkout during active merge must be 400 (never blocked_dirty offering stash-pop)
    let (chk_code, _) = http_post(
        addr,
        "/api/git/guarded",
        &serde_json::json!({
            "repo": repo_str,
            "kind": "checkout",
            "target": "developer",
            "strategy": { "mode": "fail_if_dirty" }
        })
        .to_string(),
    )
    .await;
    assert_eq!(chk_code, 400);

    // Resolving while markers still exist must fail 400
    let (res_bad, _) = http_post(
        addr,
        "/api/git/resolve-conflict",
        &serde_json::json!({ "repo": repo_str, "file": "app.txt" }).to_string(),
    )
    .await;
    assert_eq!(res_bad, 400);

    // Simulate AI removing conflict markers
    fs::write(repo.join("app.txt"), "merged\n").unwrap();

    let (res_ok, _) = http_post(
        addr,
        "/api/git/resolve-conflict",
        &serde_json::json!({ "repo": repo_str, "file": "app.txt" }).to_string(),
    )
    .await;
    assert_eq!(res_ok, 200);

    let (cont_code, cont_body) = http_post(
        addr,
        "/api/git/continue-merge",
        &serde_json::json!({ "repo": repo_str }).to_string(),
    )
    .await;
    assert_eq!(cont_code, 200);
    let cont_res: OpResult = serde_json::from_str(&cont_body).unwrap();
    assert!(cont_res.success);

    let encoded_repo: String = repo_str
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let (status_code, status_body) = http_get(addr, &format!("/api/status?repo={encoded_repo}")).await;
    assert_eq!(status_code, 200);
    let st: RepoStatus = serde_json::from_str(&status_body).unwrap();
    assert!(!st.is_merging);
    assert!(st.conflicts.is_empty());
    assert!(st.conflict_states.is_empty());
}

#[tokio::test]
async fn clear_index_lock_route_removes_stale_lock_and_unblocks_continue_merge() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo_lock");
    fs::create_dir_all(&repo).unwrap();
    git_sync(&repo, &["init", "-b", "main"]);
    git_sync(&repo, &["config", "user.email", "test@example.com"]);
    git_sync(&repo, &["config", "user.name", "Test User"]);
    fs::write(repo.join("app.txt"), "base\n").unwrap();
    git_sync(&repo, &["add", "."]);
    git_sync(&repo, &["commit", "-m", "base"]);
    git_sync(&repo, &["checkout", "-b", "developer"]);
    fs::write(repo.join("app.txt"), "dev\n").unwrap();
    git_sync(&repo, &["commit", "-am", "dev"]);
    git_sync(&repo, &["checkout", "main"]);
    fs::write(repo.join("app.txt"), "main\n").unwrap();
    git_sync(&repo, &["commit", "-am", "main"]);
    git_sync(&repo, &["checkout", "developer"]);

    let addr = spawn_sidecar().await;
    let repo_str = repo.to_string_lossy().to_string();

    let _ = http_post(
        addr,
        "/api/git/integrate",
        &serde_json::json!({
            "repo": repo_str,
            "source": "developer",
            "target": "main",
            "mode": IntegrationMode::Merge,
            "strategy": { "mode": "fail_if_dirty" }
        })
        .to_string(),
    )
    .await;
    fs::write(repo.join("app.txt"), "resolved\n").unwrap();
    fs::write(repo.join(".git").join("index.lock"), b"").unwrap();

    let (clr_code, clr_body) = http_post(
        addr,
        "/api/git/clear-index-lock",
        &serde_json::json!({ "repo": repo_str }).to_string(),
    )
    .await;
    assert_eq!(clr_code, 200);
    let clr_res: OpResult = serde_json::from_str(&clr_body).unwrap();
    assert!(clr_res.success);

    let (cont_code, cont_body) = http_post(
        addr,
        "/api/git/continue-merge",
        &serde_json::json!({ "repo": repo_str }).to_string(),
    )
    .await;
    assert_eq!(cont_code, 200);
    let cont_res: OpResult = serde_json::from_str(&cont_body).unwrap();
    assert!(cont_res.success);
}
