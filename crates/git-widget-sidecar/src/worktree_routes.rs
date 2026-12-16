//! HTTP routes for git worktree listing, creation, removal, and pruning.

use crate::{
    git_routes::RepoBody,
    routes::{check_auth, map_err, AppState, RepoQuery},
};
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::{IntoResponse, Json, Response},
};
use git_widget_core::worktrees::{add_worktree, list_worktrees, prune_worktrees, remove_worktree};
use serde::Deserialize;
use std::{path::Path, sync::Arc};

#[derive(Deserialize)]
pub struct AddWorktreeBody {
    pub repo: String,
    pub branch: String,
    #[serde(default)]
    pub base_branch: Option<String>,
}

#[derive(Deserialize)]
pub struct RemoveWorktreeBody {
    pub repo: String,
    pub worktree_path: String,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub delete_branch: bool,
}

pub async fn list_worktrees_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<RepoQuery>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    match list_worktrees(Path::new(&q.repo)).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn add_worktree_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(b): Json<AddWorktreeBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    match add_worktree(Path::new(&b.repo), &b.branch, b.base_branch.as_deref()).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn remove_worktree_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(b): Json<RemoveWorktreeBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    match remove_worktree(Path::new(&b.repo), &b.worktree_path, b.force, b.delete_branch).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn prune_worktrees_handler(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(b): Json<RepoBody>,
) -> Response {
    if let Err(r) = check_auth(&st, &headers) {
        return r;
    }
    match prune_worktrees(Path::new(&b.repo)).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => map_err(e),
    }
}
