//! Typed OpenCode capability & session action methods for `yylva-client`.

use crate::{Client, encode_component};
use serde_json::{Value, json};
use yylva_core::{
    OpenCodeActionResponse, OpenCodeCapabilitiesResponse, OpenCodeOperation, OpenCodeRequest,
    valid_resource_id,
};

impl Client {
    /// Inspect the selected device through the same closed set of operations
    /// as the desktop. This helper cannot send a mutating request.
    pub fn opencode_read(
        &self,
        device: &str,
        operation: OpenCodeOperation,
    ) -> Result<Value, String> {
        if !valid_resource_id(device) || !operation.is_read() || !operation.valid() {
            return Err("Invalid OpenCode read.".into());
        }
        let request = OpenCodeRequest {
            device_id: device.to_owned(),
            operation,
            request_id: uuid::Uuid::new_v4().to_string(),
        };
        self.post("/v1/opencode/operations", &request)
    }

    pub fn server_info(&self, device: &str) -> Result<Value, String> {
        if !valid_resource_id(device) {
            return Err("Invalid device.".into());
        }
        self.get(&format!("/v1/info?device={}", encode_component(device)))
    }

    pub fn opencode_capabilities(&self) -> Result<OpenCodeCapabilitiesResponse, String> {
        self.get("/v1/opencode/capabilities")
    }

    pub fn opencode_permission_reply(
        &self,
        session_id: &str,
        permission_id: &str,
        decision: &str,
    ) -> Result<OpenCodeActionResponse, String> {
        self.post(
            &format!(
                "/v1/opencode/sessions/{}/permission",
                encode_component(session_id)
            ),
            &json!({
                "permission_id": permission_id,
                "request_id": uuid::Uuid::new_v4().to_string(),
                "decision": decision,
            }),
        )
    }

    pub fn opencode_session_diff(&self, session_id: &str) -> Result<Value, String> {
        self.get(&format!(
            "/v1/opencode/sessions/{}/diff",
            encode_component(session_id)
        ))
    }

    pub fn opencode_interrupt(&self, session_id: &str) -> Result<OpenCodeActionResponse, String> {
        self.post(
            &format!(
                "/v1/opencode/sessions/{}/interrupt",
                encode_component(session_id)
            ),
            &json!({"request_id":uuid::Uuid::new_v4().to_string()}),
        )
    }

    pub fn opencode_share(&self, session_id: &str) -> Result<Value, String> {
        self.post(
            &format!(
                "/v1/opencode/sessions/{}/share",
                encode_component(session_id)
            ),
            &json!({}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use yylva_core::RuntimeInfo;

    #[test]
    fn inspection_rejects_writes_and_invalid_devices_before_transport() {
        let client = Client::from_runtime(RuntimeInfo::new(0), Duration::from_secs(1)).unwrap();
        for (device, op) in [
            ("local", OpenCodeOperation::Reload {}),
            (
                "local",
                OpenCodeOperation::DeleteCredential {
                    credential_id: "c1".into(),
                },
            ),
            ("edge/other", OpenCodeOperation::Stats {}),
            (
                "local",
                OpenCodeOperation::Worktrees {
                    project_id: "".into(),
                },
            ),
        ] {
            assert_eq!(
                client.opencode_read(device, op).unwrap_err(),
                "Invalid OpenCode read."
            );
        }
        assert_eq!(client.server_info("..").unwrap_err(), "Invalid device.");
    }
}
