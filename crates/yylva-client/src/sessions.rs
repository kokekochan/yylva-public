//! Protocol v10 session requests. Callers own write IDs across transport retries.

use crate::{Client, encode_component};
use serde_json::Value;
use yylva_core::{
    ContinueSessionRequest, ContinueSessionResponse, CreateSessionRequest, CreateSessionResponse,
    SessionAction, SessionListResponse, SessionMessagesResponse,
};

fn device_query(device: Option<&str>) -> String {
    device
        .map(|id| format!("&device={}", encode_component(id)))
        .unwrap_or_default()
}

impl Client {
    pub fn sessions(
        &self,
        limit: u32,
        device: Option<&str>,
    ) -> Result<SessionListResponse, String> {
        self.get(&format!(
            "/v1/sessions?limit={}{}",
            limit.clamp(1, 500),
            device_query(device)
        ))
    }

    pub fn session_messages(
        &self,
        id: &str,
        limit: u32,
        device: Option<&str>,
    ) -> Result<SessionMessagesResponse, String> {
        self.get(&format!(
            "/v1/sessions/{}/messages?limit={}&order=desc{}",
            encode_component(id),
            limit.clamp(1, 500),
            device_query(device)
        ))
    }

    pub fn create_session(
        &self,
        request: &CreateSessionRequest,
    ) -> Result<CreateSessionResponse, String> {
        self.post("/v1/sessions", request)
    }

    pub fn continue_session(
        &self,
        request: &ContinueSessionRequest,
    ) -> Result<ContinueSessionResponse, String> {
        self.post(
            &format!(
                "/v1/sessions/{}/continue",
                encode_component(&request.session_id)
            ),
            request,
        )
    }

    pub fn session_action(
        &self,
        session_id: &str,
        device: Option<&str>,
        action: &SessionAction,
        request_id: &str,
    ) -> Result<Value, String> {
        // The daemon derives the action exclusively from the URL and rejects
        // duplicate tags. Keep the enum's serde names for the remaining fields.
        let mut body = serde_json::to_value(action).map_err(|e| e.to_string())?;
        let Some(Value::String(name)) = body
            .as_object_mut()
            .and_then(|fields| fields.remove("action"))
        else {
            return Err("missing session action tag".into());
        };
        if let Some(device) = device {
            body["deviceId"] = device.into();
        }
        if !request_id.is_empty() || !action.is_read() {
            body["requestId"] = request_id.into();
        }
        self.post(
            &format!(
                "/v1/sessions/{}/action/{}",
                encode_component(session_id),
                encode_component(&name)
            ),
            &body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;
    use yylva_core::{PermissionDecision, RuntimeInfo};

    fn fixture(
        requests: Vec<(&'static str, Value, Value)>,
    ) -> (Client, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let info = RuntimeInfo::new(listener.local_addr().unwrap().port());
        let client = Client::from_runtime(info, Duration::from_secs(5)).unwrap();
        let server = std::thread::spawn(move || {
            for (route, expected, reply) in requests {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut lines = reader.by_ref().lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), format!("{route} HTTP/1.1"));
                let mut len = 0;
                for line in lines.take_while(|line| !line.is_empty()) {
                    let (key, value) = line.split_once(':').unwrap();
                    if key.eq_ignore_ascii_case("content-length") {
                        len = value.trim().parse().unwrap();
                    }
                }
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                let actual = if bytes.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes).unwrap()
                };
                assert_eq!(actual, expected);
                let body = reply.to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        (client, server)
    }

    #[test]
    fn scoped_reads_encode_components_and_bound_page_sizes() {
        let (client, server) = fixture(vec![
            (
                "GET /v1/sessions?limit=1&device=west%20%26%20east",
                Value::Null,
                json!({"revision":4,"sessions":[]}),
            ),
            (
                "GET /v1/sessions/a%2Fb/messages?limit=500&order=desc&device=a%3Db",
                Value::Null,
                json!({"revision":5,"messages":[],"cursor":"next"}),
            ),
            (
                "GET /v1/sessions?limit=30",
                Value::Null,
                json!({"revision":6,"sessions":[]}),
            ),
        ]);
        assert_eq!(client.sessions(0, Some("west & east")).unwrap().revision, 4);
        let page = client.session_messages("a/b", 501, Some("a=b")).unwrap();
        assert_eq!(page.cursor.as_deref(), Some("next"));
        assert_eq!(client.sessions(30, None).unwrap().revision, 6);
        server.join().unwrap();
    }

    #[test]
    fn create_and_continue_preserve_caller_ids_and_destination() {
        let create = json!({"workspace":"/fixture","title":"Review","device_id":"east","request_id":"create-1","permissions":[]});
        let prompt = json!({"session_id":"ses_1","text":"Inspect","files":[],"device_id":"east","model":"fixture","request_id":"prompt-1"});
        let (client, server) = fixture(vec![
            (
                "POST /v1/sessions",
                create.clone(),
                json!({"session_id":"ses_1","status":"created"}),
            ),
            (
                "POST /v1/sessions/ses_1/continue",
                prompt.clone(),
                json!({"session_id":"ses_1","message_id":"msg_1","status":"queued"}),
            ),
        ]);
        let created = client
            .create_session(&serde_json::from_value(create).unwrap())
            .unwrap();
        assert_eq!(created.session_id, "ses_1");
        let queued = client
            .continue_session(&serde_json::from_value(prompt).unwrap())
            .unwrap();
        assert_eq!(queued.message_id, "msg_1");
        server.join().unwrap();
    }

    #[test]
    fn actions_put_tag_only_in_path_and_reuse_exact_write_id() {
        let write = (
            "POST /v1/sessions/ses_1/action/permissions.reply",
            json!({"permissionId":"perm_1","decision":"reject","deviceId":"east","requestId":"reply-1"}),
            json!({"ok":true}),
        );
        let (client, server) = fixture(vec![
            (
                "POST /v1/sessions/ses_1/action/diff",
                json!({}),
                json!({"data":[]}),
            ),
            write.clone(),
            write,
        ]);
        assert_eq!(
            client
                .session_action("ses_1", None, &SessionAction::Diff {}, "")
                .unwrap(),
            json!({"data":[]})
        );
        let action = SessionAction::Reply {
            permission_id: "perm_1".into(),
            decision: PermissionDecision::Reject,
        };
        for _ in 0..2 {
            assert_eq!(
                client
                    .session_action("ses_1", Some("east"), &action, "reply-1")
                    .unwrap(),
                json!({"ok":true})
            );
        }
        server.join().unwrap();
    }
}
