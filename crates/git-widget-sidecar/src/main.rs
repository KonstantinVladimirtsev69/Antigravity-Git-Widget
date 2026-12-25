//! Antigravity 2.0 & T3 Code Sidecar HTTP server with embedded React Web UI.

mod diff_routes;
mod github_routes;
mod installer;
mod workspace;

use axum::{
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use diff_routes::{
    accept_hunk_handler, ask_ai_handler, commits_list_handler, diff_list_handler,
    discard_file_handler, reject_hunk_handler, stage_file_handler, unstage_file_handler,
};
use git_widget_sidecar::{
    branch_routes::{
        checkout_remote_handler, cherry_pick_handler, create_branch_handler, delete_branch_handler,
        discard_all_handler, list_stashes_handler, stage_all_handler, stash_apply_handler,
        stash_drop_handler, stash_pop_at_handler, undo_commit_handler, unstage_all_handler,
    },
    cli::{parse_cli_args, CliMode},
    clone_routes::{
        cancel_clone_handler, clone_status_handler, start_clone_handler, CloneManager,
    },
    config,
    fs_routes::{open_explorer_handler, pick_folder_handler},
    git_routes::{
        abort_merge_handler, add_remote_handler, commit_handler, fetch_handler, guarded_handler,
        init_repo_handler, preview_merge_handler, preview_push_handler, publish_handler,
        pull_handler, push_handler, send_conflict_to_chat_handler, stash_pop_handler,
        stash_save_handler, switch_remote_handler,
    },
    graph_routes::{commit_details_handler, graph_handler, prs_handler, suggest_commit_handler},
    integrate_routes::{
        abort_rebase_handler, clear_index_lock_handler, continue_merge_handler,
        continue_rebase_handler, integrate_handler, preview_integrate_handler, pull_both_handler,
        resolve_conflict_handler, save_integration_mode_handler, scan_sync_handler,
    },
    notifications::{
        ack_notification_handler, authors_handler, delete_notification_handler, focus_handler,
        get_notifications_handler, poll_notifications_handler, send_notification_handler,
        NotificationManager,
    },
    parent_watch,
    routes::{self, get_repos, init_config, post_config, status_handler, AppState},
    self_update, t3_installer, t3_watch, update_routes,
    worktree_routes::{
        add_worktree_handler, list_worktrees_handler, prune_worktrees_handler,
        remove_worktree_handler,
    },
};
use github_routes::{
    create_github_repo_handler, oauth_logout_handler, oauth_poll_handler, oauth_start_handler,
};
use rust_embed::Embed;
use std::{fs, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::net::TcpListener;
use update_routes::{
    check_update_handler, install_update_handler, update_status_handler, UpdateManager,
};
use workspace::resolve_workspace;

#[derive(Embed)]
#[folder = "../../ui/dist"]
struct UiAssets;

async fn static_handler(uri: Uri) -> Response {
    let raw = uri.path().trim_start_matches('/');
    let path = if raw.is_empty() { "index.html" } else { raw };

    if let Some(file) = UiAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime.as_ref())],
            file.data,
        )
            .into_response();
    }
    if !path.contains('.') {
        if let Some(index) = UiAssets::get("index.html") {
            return (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                index.data,
            )
                .into_response();
        }
    }
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

/// Strictly binds on 127.0.0.1 (Prohibition P2: never 0.0.0.0).
/// Falls back to an OS-assigned ephemeral loopback port if `preferred` is occupied.
async fn bind_loopback(preferred: u16) -> TcpListener {
    let primary = SocketAddr::from(([127, 0, 0, 1], preferred));
    if let Ok(listener) = TcpListener::bind(primary).await {
        return listener;
    }
    let fallback = SocketAddr::from(([127, 0, 0, 1], 0));
    TcpListener::bind(fallback)
        .await
        .expect("failed to bind loopback address 127.0.0.1")
}

async fn run_server(
    port: u16,
    port_file: Option<PathBuf>,
    watch_parent: Option<u32>,
    has_ag_env: bool,
    is_serve_mode: bool,
) {
    let resolved_watch_parent = parent_watch::resolve_watch_parent_pid(
        watch_parent,
        has_ag_env,
        port_file.as_deref(),
    );
    if let Some(pid) = resolved_watch_parent {
        parent_watch::spawn_parent_watchdog(pid, watch_parent.is_none());
    }

    self_update::cleanup_stale_update_dirs();
    tokio::task::spawn_blocking(|| {
        let _ = t3_installer::ensure_t3_patched(None);
    });
    let listener = bind_loopback(port).await;
    let addr = listener.local_addr().expect("failed reading local_addr");

    let config = init_config();
    let notifications = Arc::new(NotificationManager::new());
    Arc::clone(&notifications).spawn_background_poller(Arc::clone(&config));

    let state = Arc::new(AppState {
        ui_token: std::env::var("ANTIGRAVITY_SIDECAR_UI_TOKEN").ok(),
        agentapi_exe: std::env::var("ANTIGRAVITY_AGENTAPI_EXE").ok(),
        project_id: std::env::var("ANTIGRAVITY_PROJECT_ID").ok(),
        conversation_id: std::env::var("ANTIGRAVITY_CONVERSATION_ID").ok(),
        config,
        serve_port: if is_serve_mode { Some(addr.port()) } else { None },
        port_file: port_file.clone(),
        watch_parent_pid: resolved_watch_parent,
        update: Arc::new(UpdateManager::new()),
        clone: Arc::new(CloneManager::new()),
        notifications,
    });

    let app = Router::new()
        .route("/api/repos", get(get_repos))
        .route("/api/config", post(post_config))
        .route("/api/config/integration-mode", post(save_integration_mode_handler))
        .route("/api/clone", post(start_clone_handler))
        .route("/api/clone/status", get(clone_status_handler))
        .route("/api/clone/cancel", post(cancel_clone_handler))
        .route("/api/fs/pick-folder", post(pick_folder_handler))
        .route("/api/fs/open-explorer", post(open_explorer_handler))
        .route("/api/update/check", get(check_update_handler))
        .route("/api/update/status", get(update_status_handler))
        .route("/api/update/install", post(install_update_handler))
        .route("/api/resolve-workspace", post(resolve_workspace))
        .route("/api/status", get(status_handler))
        .route("/api/git/guarded", post(guarded_handler))
        .route("/api/git/scan-sync", post(scan_sync_handler))
        .route("/api/git/pull-both", post(pull_both_handler))
        .route("/api/git/preview-integrate", post(preview_integrate_handler))
        .route("/api/git/integrate", post(integrate_handler))
        .route("/api/git/abort-rebase", post(abort_rebase_handler))
        .route("/api/git/continue-rebase", post(continue_rebase_handler))
        .route("/api/git/fetch", post(fetch_handler))
        .route("/api/git/switch-remote", post(switch_remote_handler))
        .route("/api/git/pull", post(pull_handler))
        .route("/api/git/push", post(push_handler))
        .route("/api/git/publish", post(publish_handler))
        .route("/api/git/add-remote", post(add_remote_handler))
        .route("/api/git/init-repo", post(init_repo_handler))
        .route("/api/git/commit", post(commit_handler))
        .route("/api/git/stash-save", post(stash_save_handler))
        .route("/api/git/stash-pop", post(stash_pop_handler))
        .route("/api/git/stashes", get(list_stashes_handler))
        .route("/api/git/stash-apply", post(stash_apply_handler))
        .route("/api/git/stash-pop-at", post(stash_pop_at_handler))
        .route("/api/git/stash-drop", post(stash_drop_handler))
        .route("/api/git/branch-create", post(create_branch_handler))
        .route("/api/git/branch-delete", post(delete_branch_handler))
        .route("/api/git/branch-checkout-remote", post(checkout_remote_handler))
        .route("/api/worktrees", get(list_worktrees_handler))
        .route("/api/worktrees/add", post(add_worktree_handler))
        .route("/api/worktrees/remove", post(remove_worktree_handler))
        .route("/api/worktrees/prune", post(prune_worktrees_handler))
        .route("/api/git/undo-commit", post(undo_commit_handler))
        .route("/api/git/cherry-pick", post(cherry_pick_handler))
        .route("/api/git/stage-all", post(stage_all_handler))
        .route("/api/git/unstage-all", post(unstage_all_handler))
        .route("/api/git/discard-all", post(discard_all_handler))
        .route("/api/git/abort-merge", post(abort_merge_handler))
        .route("/api/git/continue-merge", post(continue_merge_handler))
        .route("/api/git/resolve-conflict", post(resolve_conflict_handler))
        .route("/api/git/clear-index-lock", post(clear_index_lock_handler))
        .route("/api/git/preview-merge", post(preview_merge_handler))
        .route("/api/git/preview-push", post(preview_push_handler))
        .route("/api/git/send-conflict-to-chat", post(send_conflict_to_chat_handler))
        .route("/api/commits", get(commits_list_handler))
        .route("/api/graph", get(graph_handler))
        .route("/api/commit-details", get(commit_details_handler))
        .route("/api/prs", get(prs_handler))
        .route("/api/github/create-repo", post(create_github_repo_handler))
        .route("/api/github/oauth/start", post(oauth_start_handler))
        .route("/api/github/oauth/poll", post(oauth_poll_handler))
        .route("/api/github/oauth/logout", post(oauth_logout_handler))
        .route("/api/ai/suggest-commit", post(suggest_commit_handler))
        .route("/api/diff", get(diff_list_handler))
        .route("/api/diff/accept-hunk", post(accept_hunk_handler))
        .route("/api/diff/reject-hunk", post(reject_hunk_handler))
        .route("/api/diff/stage-file", post(stage_file_handler))
        .route("/api/diff/unstage-file", post(unstage_file_handler))
        .route("/api/diff/discard-file", post(discard_file_handler))
        .route("/api/diff/ask-ai", post(ask_ai_handler))
        .route("/api/notifications", get(get_notifications_handler))
        .route("/api/notifications/poll", post(poll_notifications_handler))
        .route("/api/notifications/authors", get(authors_handler))
        .route("/api/notifications/send", post(send_notification_handler))
        .route("/api/notifications/ack", post(ack_notification_handler))
        .route("/api/notifications/delete", post(delete_notification_handler))
        .route("/api/notifications/focus", post(focus_handler))
        .fallback(static_handler)
        .with_state(state);

    if let Some(pf) = port_file {
        if let Some(parent) = pf.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&pf, addr.port().to_string());
    }
    println!("[git-widget-sidecar] listening on http://{addr}");
    axum::serve(listener, app).await.expect("server error");
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has_ag_env = std::env::var_os("ANTIGRAVITY_SIDECAR_WEB_PORT").is_some();

    let mode = match parse_cli_args(&args, has_ag_env) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("[git-widget] {err}");
            std::process::exit(2);
        }
    };

    let is_serve_mode = args.iter().any(|a| a == "--serve")
        || matches!(&mode, CliMode::Serve { port_file: Some(_), .. })
        || !has_ag_env;

    match mode {
        CliMode::Serve {
            port,
            port_file,
            watch_parent,
        } => run_server(port, port_file, watch_parent, has_ag_env, is_serve_mode).await,
        CliMode::Install {
            target,
            t3_dir,
            explicit_flag,
            auto_close_t3,
        } => {
            if let Err(err) = installer::run_install(
                target,
                t3_dir.as_deref(),
                explicit_flag,
                auto_close_t3,
            ) {
                eprintln!("[git-widget] {err}");
                std::process::exit(1);
            }
        }
        CliMode::UninstallT3 { t3_dir } => {
            if let Err(err) = t3_installer::uninstall_t3_code(t3_dir.as_deref()) {
                eprintln!("[git-widget] {err}");
                std::process::exit(1);
            }
        }
        CliMode::EnsureT3Patched {
            t3_dir,
            watch_update,
        } => {
            let res = if watch_update {
                t3_watch::watch_and_repatch_t3(t3_dir.as_deref()).map(|_| ())
            } else {
                t3_installer::ensure_t3_patched(t3_dir.as_deref())
            };
            if let Err(err) = res {
                eprintln!("[git-widget] {err}");
            }
        }
        CliMode::SelfUpdate {
            parent_pid,
            serve_port,
            port_file,
            watch_parent,
            ag_dir,
            t3_local_dir,
        } => {
            if let Err(err) = self_update::run_self_update(
                None,
                parent_pid,
                serve_port,
                port_file.as_deref(),
                watch_parent,
                ag_dir.as_deref(),
                t3_local_dir.as_deref(),
            ) {
                eprintln!("[git-widget] {err}");
                std::process::exit(1);
            }
        }
    }
}
