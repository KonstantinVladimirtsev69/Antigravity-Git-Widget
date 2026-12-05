//! Axum HTTP handlers for `/api/notifications/*`.

use crate::routes::{check_auth, map_err, scan_with_cfg, AppState, RepoQuery};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
};
use git_widget_core::{
    notifications::{
        delete_ping_refs, get_repo_user_email, list_repo_authors, matches_identity, publish_ack,
        read_local_notifications, resolve_notification_remote, send_ping, AckRequest, AckStatus,
        RepoAuthor, SendPingRequest,
    },
    scanner::RepoInfo,
};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

#[derive(Deserialize)]
pub struct PollRequest {
    #[serde(default)]
    pub repo: Option<String>,
}

#[derive(Serialize)]
pub struct AuthorsResponse {
    pub authors: Vec<RepoAuthor>,
    pub user_email: Option<String>,
}

#[derive(Deserialize)]
pub struct SendNotificationBody {
    pub repo: String,
    #[serde(default)]
    pub remote: Option<String>,
    pub branch: String,
    pub to: Vec<String>,
    #[serde(default)]
    pub message: String,
}

#[derive(Deserialize)]
pub struct AckNotificationBody {
    pub repo: String,
    #[serde(default)]
    pub remote: Option<String>,
    pub ping_id: String,
    pub status: AckStatus,
    #[serde(default)]
    pub reply: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteNotificationBody {
    pub repo: String,
    #[serde(default)]
    pub remote: Option<String>,
    pub ping_id: String,
}

#[derive(Deserialize)]
pub struct FocusBody {
    pub focused: bool,
    #[serde(default)]
    pub is_mobile: bool,
    #[serde(default)]
    pub active_repo: Option<String>,
}

fn repo_display_name(repo_path: &str) -> String {
    Path::new(repo_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| repo_path.to_string())
}

pub async fn get_notifications_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    Json(st.notifications.snapshot().await).into_response()
}

pub async fn poll_notifications_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Option<Json<PollRequest>>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    let cfg = st.config.read().await.clone();
    if let Some(repo_path) = body.and_then(|b| b.0.repo).filter(|s| !s.trim().is_empty()) {
        let info = RepoInfo {
            name: repo_display_name(&repo_path),
            path: repo_path,
            is_worktree: false,
        };
        st.notifications.poll_single_repo(&info, &cfg, false, false).await;
        st.notifications.refresh_repo_local(&info.path, &info.name, &cfg).await;
    } else if let Ok(repos) = scan_with_cfg(&cfg).await {
        st.notifications.poll_repos_now(&repos, &cfg, false).await;
    }
    Json(st.notifications.snapshot().await).into_response()
}

pub async fn authors_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<RepoQuery>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    let path = Path::new(&q.repo);
    let user_email = get_repo_user_email(path).await;
    match list_repo_authors(path, 500).await {
        Ok(authors) => Json(AuthorsResponse { authors, user_email }).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn send_notification_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<SendNotificationBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    let cfg = st.config.read().await.clone();
    let path = Path::new(&body.repo);
    let Some(remote) = resolve_notification_remote(path, body.remote.as_deref()).await else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "repository has no configured remote" })),
        )
            .into_response();
    };
    let req = SendPingRequest {
        to: body.to,
        branch: body.branch,
        message: body.message,
    };
    match send_ping(path, &remote, &cfg.notification_ref_namespace, req, &cfg.email_aliases).await {
        Ok(ping) => {
            st.notifications
                .refresh_repo_local(&body.repo, &repo_display_name(&body.repo), &cfg)
                .await;
            Json(ping).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn ack_notification_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AckNotificationBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    let cfg = st.config.read().await.clone();
    let path = Path::new(&body.repo);
    let Some(remote) = resolve_notification_remote(path, body.remote.as_deref()).await else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "repository has no configured remote" })),
        )
            .into_response();
    };

    // Idempotent check: skip redundant Seen if Seen or Done is already published locally.
    if body.status == AckStatus::Seen {
        if let Ok(local) = read_local_notifications(path, &cfg.notification_ref_namespace).await {
            let user_email = get_repo_user_email(path).await;
            if let Some(existing) = local.acks.into_iter().find(|a| {
                a.ping_id == body.ping_id
                    && matches_identity(&a.by.email, user_email.as_deref(), &cfg.email_aliases)
            }) {
                return Json(existing).into_response();
            }
        }
    }

    let req = AckRequest {
        ping_id: body.ping_id,
        status: body.status,
        reply: body.reply,
    };
    match publish_ack(path, &remote, &cfg.notification_ref_namespace, req).await {
        Ok(ack) => {
            st.notifications
                .refresh_repo_local(&body.repo, &repo_display_name(&body.repo), &cfg)
                .await;
            Json(ack).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn delete_notification_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<DeleteNotificationBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    let cfg = st.config.read().await.clone();
    let path = Path::new(&body.repo);

    // AC-11: Only the ping sender may manually delete their own ping.
    let local = match read_local_notifications(path, &cfg.notification_ref_namespace).await {
        Ok(l) => l,
        Err(e) => return map_err(e),
    };
    let user_email = get_repo_user_email(path).await;
    if let Some(ping) = local.pings.iter().find(|p| p.id == body.ping_id) {
        if !matches_identity(&ping.from.email, user_email.as_deref(), &cfg.email_aliases) {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "only the ping author can delete this notification" })),
            )
                .into_response();
        }
    }

    let Some(remote) = resolve_notification_remote(path, body.remote.as_deref()).await else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "repository has no configured remote" })),
        )
            .into_response();
    };
    match delete_ping_refs(path, &remote, &cfg.notification_ref_namespace, &body.ping_id).await {
        Ok(deleted_acks) => {
            st.notifications
                .refresh_repo_local(&body.repo, &repo_display_name(&body.repo), &cfg)
                .await;
            Json(serde_json::json!({ "ok": true, "deleted_acks": deleted_acks })).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn focus_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<FocusBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    st.notifications.set_focus(body.focused, body.is_mobile).await;
    if let Some(repo) = body.active_repo {
        st.notifications
            .set_active_repo(if repo.trim().is_empty() { None } else { Some(repo) })
            .await;
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}
