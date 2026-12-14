//! Typed Agent Manager client methods for `yylva-client`.

use crate::{Client, encode_component};
use serde_json::{Value, json};
use yylva_core::{ManagerListResponse, ManagerRunCard, ManagerSteerResponse};

impl Client {
    pub fn manager_list(&self) -> Result<ManagerListResponse, String> {
        self.get("/v1/manager")
    }

    pub fn manager_detail(&self, id: &str) -> Result<ManagerRunCard, String> {
        self.get(&format!("/v1/manager/{}", encode_component(id)))
    }

    pub fn manager_steer(
        &self,
        id: &str,
        message: &str,
        expected_generation: u64,
        request_id: &str,
    ) -> Result<ManagerSteerResponse, String> {
        self.post(
            &format!("/v1/manager/{}/steer", encode_component(id)),
            &json!({
                "message": message,
                "expected_generation": expected_generation,
                "request_id": request_id,
            }),
        )
    }

    pub fn manager_pause(&self, id: &str) -> Result<Value, String> {
        self.post(
            &format!("/v1/runs/{}/pause", encode_component(id)),
            &json!({}),
        )
    }

    pub fn manager_resume(&self, id: &str) -> Result<Value, String> {
        self.post(
            &format!("/v1/runs/{}/resume", encode_component(id)),
            &json!({}),
        )
    }

    pub fn manager_cancel(&self, id: &str) -> Result<Value, String> {
        self.post(
            &format!("/v1/runs/{}/cancel", encode_component(id)),
            &json!({}),
        )
    }

    pub fn manager_inbox(&self) -> Result<Value, String> {
        self.get("/v1/attention")
    }
}
