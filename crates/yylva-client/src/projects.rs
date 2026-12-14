//! Typed project-keeping methods for `yylva-client`.

use crate::{Client, encode_component};
use serde_json::json;
use yylva_core::{ProjectListResponse, ProjectResumeResponse};

impl Client {
    pub fn projects_list(&self) -> Result<ProjectListResponse, String> {
        self.get("/v1/projects")
    }

    pub fn projects_register(
        &self,
        workspace: &str,
        name: Option<&str>,
    ) -> Result<ProjectResumeResponse, String> {
        self.post(
            "/v1/projects",
            &json!({
                "workspace": workspace,
                "name": name.unwrap_or(""),
            }),
        )
    }

    pub fn projects_resume(&self, id: &str) -> Result<ProjectResumeResponse, String> {
        self.get(&format!("/v1/projects/{}/resume", encode_component(id)))
    }

    pub fn projects_update_notes(
        &self,
        id: &str,
        note_text: &str,
        expected_revision: i64,
    ) -> Result<ProjectResumeResponse, String> {
        self.put(
            &format!("/v1/projects/{}/notes", encode_component(id)),
            &json!({
                "note_text": note_text,
                "expected_revision": expected_revision,
            }),
        )
    }

    pub fn projects_update(
        &self,
        id: &str,
        last_session_id: Option<&str>,
        last_run_id: Option<&str>,
        preferred_backend: Option<&str>,
    ) -> Result<ProjectResumeResponse, String> {
        self.put(
            &format!("/v1/projects/{}", encode_component(id)),
            &json!({
                "last_session_id": last_session_id,
                "last_run_id": last_run_id,
                "preferred_backend": preferred_backend,
            }),
        )
    }
}
