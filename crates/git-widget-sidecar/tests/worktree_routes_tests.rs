use axum::{
    routing::{get, post},
    Router,
};
use git_widget_core::{
    integrate::IntegrationMode,
    scanner::ScannerConfig,
    worktrees::{WorktreeListResponse, WorktreeOpResult},
};
use git_widget_sidecar::{
    clone_routes::CloneManager,
    notifications::NotificationManager,
    routes::AppState,
    update_routes::UpdateManager,
    worktree_routes::{
        add_worktree_handler, list_worktrees_handler, prune_worktrees_handler,
        remove_worktree_handler,
    },
};
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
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

fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_sync(dir, &["init", "-b", "main"]);
    git_sync(dir, &["config", "user.email", "test@example.com"]);
    git_sync(dir, &["config", "user.name", "Test User"]);
    fs::write(dir.join("README.md"), "# Init\n").unwrap();
    git_sync(dir, &["add", "."]);
    git_sync(dir, &["commit", "-m", "initial commit"]);
}

fn make_state(ui_token: Option<&str>) -> Arc<AppState> {
    Arc::new(AppState {
        ui_token: ui_token.map(ToString::to_string),
        agentapi_exe: None,
        project_id: None,
        conversation_id: None,
        config: Arc::new(RwLock::new(ScannerConfig {
            roots: vec![],
            max_depth: 1,
            github_token: None,
            github_oauth_client_id: None,
            integration_mode: IntegrationMode::Merge,
            update_repo: None,
            last_clone_dir: None,
            email_aliases: vec![],
            notification_ref_namespace: "refs/git-widget".to_string(),
            notifications_enabled: false,
        })),
        serve_port: None,
        port_file: None,
        watch_parent_pid: None,
        update: Arc::new(UpdateManager::new()),
        clone: Arc::new(CloneManager::new()),
        notifications: Arc::new(NotificationManager::new()),
    })
}

async fn spawn_server(state: Arc<AppState>) -> SocketAddr {
    let app = Router::new()
        .route("/api/worktrees", get(list_worktrees_handler))
        .route("/api/worktrees/add", post(add_worktree_handler))
        .route("/api/worktrees/remove", post(remove_worktree_handler))
        .route("/api/worktrees/prune", post(prune_worktrees_handler))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn send_req(
    addr: SocketAddr,
    method: &str,
    path_and_query: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let body_bytes = body.unwrap_or("");
    let auth_hdr = token
        .map(|t| format!("x-sidecar-token: {t}\r\n"))
        .unwrap_or_default();
    let content_hdr = if body.is_some() {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body_bytes.len()
        )
    } else {
        String::new()
    };
    let req = format!(
        "{method} {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{auth_hdr}{content_hdr}\r\n{body_bytes}"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let code: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (code, resp_body.to_string())
}

#[tokio::test]
async fn worktree_routes_enforce_auth_and_execute_lifecycle() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("demo");
    init_repo(&repo);
    let repo_str = repo.to_string_lossy().to_string();

    let addr = spawn_server(make_state(Some("secret-token"))).await;
    let encoded_repo = repo_str.replace('\\', "%5C").replace(':', "%3A");

    // Unauthorized without token
    let (code, _) = send_req(addr, "GET", &format!("/api/worktrees?repo={encoded_repo}"), None, None).await;
    assert_eq!(code, 401);

    // Add worktree
    let add_body = serde_json::json!({
        "repo": repo_str,
        "branch": "feat/wt-route",
        "base_branch": "main"
    })
    .to_string();
    let (code, raw) = send_req(
        addr,
        "POST",
        "/api/worktrees/add",
        Some("secret-token"),
        Some(&add_body),
    )
    .await;
    assert_eq!(code, 200, "add failed: {raw}");
    let add_res: WorktreeOpResult = serde_json::from_str(&raw).unwrap();
    let wt_path = add_res.worktree_path.unwrap();
    assert!(PathBuf::from(&wt_path).exists());

    // List worktrees
    let (code, raw) = send_req(
        addr,
        "GET",
        &format!("/api/worktrees?repo={encoded_repo}"),
        Some("secret-token"),
        None,
    )
    .await;
    assert_eq!(code, 200, "list failed: {raw}");
    let list_res: WorktreeListResponse = serde_json::from_str(&raw).unwrap();
    assert_eq!(list_res.worktrees.len(), 2);

    // Cannot remove main worktree
    let main_path = list_res.worktrees.iter().find(|w| w.is_main).unwrap().path.clone();
    let bad_rm = serde_json::json!({
        "repo": repo_str,
        "worktree_path": main_path,
        "force": true,
        "delete_branch": false
    })
    .to_string();
    let (code, _) = send_req(
        addr,
        "POST",
        "/api/worktrees/remove",
        Some("secret-token"),
        Some(&bad_rm),
    )
    .await;
    assert_eq!(code, 400);

    // Remove linked worktree
    let ok_rm = serde_json::json!({
        "repo": repo_str,
        "worktree_path": wt_path,
        "force": false,
        "delete_branch": true
    })
    .to_string();
    let (code, raw) = send_req(
        addr,
        "POST",
        "/api/worktrees/remove",
        Some("secret-token"),
        Some(&ok_rm),
    )
    .await;
    assert_eq!(code, 200, "remove failed: {raw}");
    assert!(!PathBuf::from(&wt_path).exists());

    // Prune endpoint
    let prune_body = serde_json::json!({ "repo": repo_str }).to_string();
    let (code, _) = send_req(
        addr,
        "POST",
        "/api/worktrees/prune",
        Some("secret-token"),
        Some(&prune_body),
    )
    .await;
    assert_eq!(code, 200);
}
