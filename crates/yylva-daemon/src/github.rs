//! GitHub repository routes: list, clone and publish through `gh`.

use crate::{AppState, authorized, error_response, unauthorized};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use yylva_git::github::{GitHub, PublishSpec};

/// Where clones go when the request names no root.
fn default_clone_root() -> Option<PathBuf> {
    std::env::var_os("YYLVA_CLONE_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join("Projects")))
}

/// `gh` is on PATH (or `YYLVA_GH` points at it). Cheap: no network.
pub(crate) fn installed() -> bool {
    if let Some(path) = std::env::var_os("YYLVA_GH").filter(|value| !value.is_empty()) {
        return PathBuf::from(path).is_file();
    }
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join("gh").is_file()))
        .unwrap_or(false)
}

#[derive(Deserialize)]
pub(crate) struct ReposQuery {
    #[serde(default)]
    owner: String,
    #[serde(default)]
    limit: Option<u32>,
}

pub(crate) async fn repos(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReposQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match GitHub::from_env()
        .list_repos(query.owner.trim(), query.limit.unwrap_or(100))
        .await
    {
        Ok(repos) => Json(json!({ "repos": repos })).into_response(),
        Err(error) => error_response(StatusCode::BAD_GATEWAY, error),
    }
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct CloneRequest {
    #[serde(default)]
    request_id: String,
    repo: String,
    #[serde(default)]
    root: String,
}

pub(crate) async fn clone(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CloneRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    if let Err(message) = yylva_git::github::validate_repo_name(request.repo.trim()) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let root = if request.root.trim().is_empty() {
        match default_clone_root() {
            Some(root) => root,
            None => return error_response(StatusCode::BAD_REQUEST, "no clone root"),
        }
    } else {
        PathBuf::from(request.root.trim())
    };
    if !root.is_absolute() {
        return error_response(StatusCode::BAD_REQUEST, "clone root must be absolute");
    }
    match crate::journal::run(
        &state.database,
        "github",
        &request.request_id,
        "github.clone",
        &(&request, &root),
        async {
            let path = GitHub::from_env()
                .clone_repo(request.repo.trim(), &root)
                .await?;
            Ok(json!({ "path": path.to_string_lossy() }))
        },
    )
    .await
    {
        Ok(result) => Json(result).into_response(),
        Err(error) => crate::run_error(error),
    }
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct PublishRequest {
    #[serde(default)]
    request_id: String,
    workspace: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default = "yes")]
    open_pr: bool,
}

fn yes() -> bool {
    true
}

pub(crate) async fn publish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PublishRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let workspace = match crate::validate_workspace(&request.workspace) {
        Ok(workspace) => workspace,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, error),
    };
    match crate::journal::run(
        &state.database,
        "github",
        &request.request_id,
        "github.publish",
        &request,
        async {
            let spec = PublishSpec {
                workspace,
                branch: request.branch.clone(),
                message: request.message.clone(),
                title: request.title.clone(),
                body: request.body.clone(),
                draft: request.draft,
                open_pr: request.open_pr,
            };
            GitHub::from_env()
                .publish(&spec)
                .await
                .map(|result| result.to_json())
        },
    )
    .await
    {
        Ok(result) => Json(result).into_response(),
        Err(error) => crate::run_error(error),
    }
}
