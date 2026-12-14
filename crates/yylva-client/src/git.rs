//! Typed Git workspace client methods for `yylva-client`.

use crate::{Client, encode_component};
use serde_json::json;
use yylva_core::{
    GitBranchesResponse, GitDiffResponse, GitMutationResponse, GitStatusResponse,
    GitWorktreesResponse,
};

fn operation_id(id: &str) -> String {
    if id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        id.to_owned()
    }
}

impl Client {
    pub fn git_status(&self, workspace: &str) -> Result<GitStatusResponse, String> {
        self.get(&format!(
            "/v1/git/status?workspace={}",
            encode_component(workspace)
        ))
    }

    pub fn git_diff(&self, workspace: &str, mode: &str) -> Result<GitDiffResponse, String> {
        self.get(&format!(
            "/v1/git/diff?workspace={}&mode={}",
            encode_component(workspace),
            encode_component(mode)
        ))
    }

    pub fn git_branches(&self, workspace: &str) -> Result<GitBranchesResponse, String> {
        self.get(&format!(
            "/v1/git/branches?workspace={}",
            encode_component(workspace)
        ))
    }

    pub fn git_worktrees(&self, workspace: &str) -> Result<GitWorktreesResponse, String> {
        self.get(&format!(
            "/v1/git/worktrees?workspace={}",
            encode_component(workspace)
        ))
    }

    pub fn git_stage(
        &self,
        workspace: &str,
        paths: &[String],
        expected_head: Option<&str>,
        expected_index_hash: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/stage",
            &json!({
                "workspace": workspace,
                "paths": paths,
                "expected_head": expected_head,
                "expected_index_hash": expected_index_hash,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_unstage(
        &self,
        workspace: &str,
        paths: &[String],
        expected_head: Option<&str>,
        expected_index_hash: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/unstage",
            &json!({
                "workspace": workspace,
                "paths": paths,
                "expected_head": expected_head,
                "expected_index_hash": expected_index_hash,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_commit(
        &self,
        workspace: &str,
        message: &str,
        expected_head: Option<&str>,
        expected_index_hash: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/commit",
            &json!({
                "workspace": workspace,
                "message": message,
                "expected_head": expected_head,
                "expected_index_hash": expected_index_hash,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_switch(
        &self,
        workspace: &str,
        branch: &str,
        create: bool,
        expected_head: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/switch",
            &json!({
                "workspace": workspace,
                "branch": branch,
                "create": create,
                "expected_head": expected_head,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_push(
        &self,
        workspace: &str,
        expected_head: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/push",
            &json!({
                "workspace": workspace,
                "expected_head": expected_head,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_pull(
        &self,
        workspace: &str,
        expected_head: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/pull",
            &json!({
                "workspace": workspace,
                "expected_head": expected_head,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_worktree_add(
        &self,
        workspace: &str,
        path: &str,
        branch: &str,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/worktrees",
            &json!({
                "workspace": workspace,
                "path": path,
                "branch": branch,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_worktree_remove(
        &self,
        workspace: &str,
        path: &str,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.delete_json(
            "/v1/git/worktrees",
            &json!({
                "workspace": workspace,
                "path": path,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_pr_create(
        &self,
        workspace: &str,
        title: &str,
        body: &str,
        draft: bool,
        expected_head: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.post(
            "/v1/git/pr",
            &json!({
                "workspace": workspace,
                "title": title,
                "body": body,
                "draft": draft,
                "expected_head": expected_head,
                "request_id": operation_id(request_id),
            }),
        )
    }

    pub fn git_pr_edit(
        &self,
        workspace: &str,
        number: u64,
        title: Option<&str>,
        body: Option<&str>,
        expected_repo: Option<&str>,
        request_id: &str,
    ) -> Result<GitMutationResponse, String> {
        self.patch(
            "/v1/git/pr",
            &json!({
                "workspace": workspace,
                "number": number,
                "title": title,
                "body": body,
                "expected_repo": expected_repo,
                "request_id": operation_id(request_id),
            }),
        )
    }
}
