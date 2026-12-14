//! Only this adapter constructs upstream paths. Neither client-supplied headers
//! nor routing metadata are included in a provider request.
use super::{Error, OpenCodeClient, session_path};
use reqwest::Method;
use serde_json::{Value, json};
use yylva_core::{OpenCodeOperation, PermissionRule, SessionAction, encode_component as encode};

type Call = (Method, String, Option<Value>);

fn read(path: String) -> Call {
    (Method::GET, path, None)
}

fn post(path: String, body: Value) -> Call {
    (Method::POST, path, Some(body))
}

fn session_call(id: &str, action: &SessionAction) -> Result<Call, Error> {
    use SessionAction::*;
    let base = session_path(id, "")?;
    if !action.valid() {
        return Err(Error::InvalidRequest);
    }
    let experimental = |suffix: &str| format!("/api/experimental/session/{id}/{suffix}");
    Ok(match action {
        Get {} => read(base),
        Diff {} => read(format!("{base}/diff")),
        Rename { title } => (Method::PATCH, base, Some(json!({"title":title}))),
        Delete {} => (Method::DELETE, base, None),
        Fork {} => post(format!("{base}/fork"), json!({})),
        Interrupt {} => post(format!("{base}/interrupt"), json!({})),
        Compact {} => post(format!("{base}/compact"), json!({})),
        Archive { archived } => (Method::PATCH, base, Some(json!({"archived":archived}))),
        Command { name, text } => {
            post(format!("{base}/command"), json!({"name":name, "text":text}))
        }
        Agent { agent } => post(format!("{base}/agent"), json!({"agent":agent})),
        Model { model } => post(format!("{base}/model"), json!({"model":model})),
        Skill { id } => post(experimental("skill"), json!({"id":id})),
        Permissions {} => read(format!("{base}/permission")),
        RemoveWildcard { permissions } => (
            Method::PATCH,
            base,
            Some(json!({"permissions":permissions})),
        ),
        Reply {
            permission_id,
            decision,
        } => post(
            format!("{base}/permission/{permission_id}/reply"),
            json!({"decision":decision}),
        ),
        Forms {} => read(format!("{base}/form")),
        Form { form_id } => read(format!("{base}/form/{form_id}")),
        FormReply { form_id, answer } => post(
            format!("{base}/form/{form_id}/reply"),
            json!({"answer":answer}),
        ),
        FormCancel { form_id, message } => {
            let mut path = format!("{base}/form/{form_id}");
            if !message.is_empty() {
                path.push_str(&format!("?message={}", encode(message)));
            }
            (Method::DELETE, path, None)
        }
        Export {} => read(experimental("export")),
        ContextUsage {} => read(experimental("context/usage")),
        StageRevert { message_id } => post(
            format!("{base}/revert/stage"),
            json!({"messageID":message_id}),
        ),
        CommitRevert {} => post(format!("{base}/revert/commit"), json!({})),
        ClearRevert {} => (Method::DELETE, format!("{base}/revert"), None),
    })
}

fn operation_call(op: &OpenCodeOperation) -> Result<Call, Error> {
    use OpenCodeOperation::*;
    if !op.valid() {
        return Err(Error::InvalidRequest);
    }
    let location = |directory: &str| format!("location[directory]={}", encode(directory));
    let local = |path: &str, directory: &str| format!("/api/{path}?{}", location(directory));
    let mcp = |name: &str, suffix: &str, directory: &str| {
        local(&format!("experimental/mcp/{name}{suffix}"), directory)
    };
    Ok(match op {
        FindFiles {
            directory,
            query,
            limit,
        } => read(format!(
            "/api/fs/find?query={}&type=file&limit={limit}&{}",
            encode(query),
            location(directory)
        )),
        Import { info, messages } => post(
            "/api/experimental/session/import".into(),
            json!({"info":info,"messages":messages}),
        ),
        Stats {} => read("/api/experimental/session/stats?tools=summary".into()),
        Integrations { directory } => read(local("integration", directory)),
        Credentials {} => read("/api/credential".into()),
        DeleteCredential { credential_id } => (
            Method::DELETE,
            format!("/api/credential/{credential_id}"),
            None,
        ),
        ActivateCredential { credential_id } => post(
            format!("/api/credential/{credential_id}/activate"),
            json!({}),
        ),
        McpList { directory } => read(local("mcp", directory)),
        McpConnect { name, directory } => post(mcp(name, "/connect", directory), json!({})),
        McpDisconnect { name, directory } => post(mcp(name, "/disconnect", directory), json!({})),
        McpAdd {
            name,
            directory,
            command,
        } => (
            Method::PUT,
            mcp(name, "", directory),
            Some(json!({"config":{"type":"local","command":command}})),
        ),
        McpRemove { name, directory } => (Method::DELETE, mcp(name, "", directory), None),
        Plugins { directory } => read(local("plugin", directory)),
        UpdatePlugins { directory, targets } => post(
            local("plugin/update", directory),
            json!({"targets":targets}),
        ),
        ConfigSources { directory } => read(local("config", directory)),
        Location { directory } => read(local("location", directory)),
        Reload {} => post("/api/location/reload".into(), json!({})),
        Worktrees { project_id } => read(format!("/api/worktree?projectID={project_id}")),
        CreateWorktree { project_id, name } => {
            let mut spec = json!({"projectID":project_id});
            if let Some(name) = name {
                spec["name"] = json!(name);
            }
            post("/api/worktree".into(), spec)
        }
        DeleteWorktree {
            project_id,
            directory,
        } => (
            Method::DELETE,
            "/api/worktree".into(),
            Some(json!({"projectID":project_id,"directory":directory,"force":false})),
        ),
        RefreshWorktrees { project_id } => post(
            "/api/worktree/refresh".into(),
            json!({"projectID":project_id}),
        ),
        Vcs { directory } => read(local("vcs", directory)),
        VcsStatus { directory } => read(local("vcs/status", directory)),
        StartShell { directory, command } => post(
            local("shell", directory),
            json!({"command":command,"cwd":directory,"timeout":120000}),
        ),
        Shell {
            directory,
            shell_id,
        } => read(local(&format!("shell/{shell_id}"), directory)),
        ShellOutput {
            directory,
            shell_id,
            cursor,
        } => read(format!(
            "/api/shell/{shell_id}/output?cursor={cursor}&limit=65536&{}",
            location(directory)
        )),
        KillShell {
            directory,
            shell_id,
        } => (
            Method::DELETE,
            local(&format!("shell/{shell_id}"), directory),
            None,
        ),
    })
}

// A response is untrusted even on HTTP 200. Copy only display scalars, never
// arbitrary nested objects, credential values, commands or plugin config.
fn fields(value: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|&key| {
                let v = value.get(key)?;
                (v.is_string() || v.is_boolean() || v.is_number())
                    .then(|| (key.to_owned(), v.clone()))
            })
            .collect(),
    )
}

fn display_list(value: &Value, project: impl Fn(&Value) -> Value) -> Result<Value, Error> {
    let list = value
        .as_array()
        .ok_or_else(|| Error::Decode("expected a list".into()))?;
    if list.iter().any(|entry| !entry.is_object()) {
        return Err(Error::Decode("invalid list entry".into()));
    }
    Ok(Value::Array(list.iter().map(project).collect()))
}

pub(super) fn check_response(value: &Value) -> Result<(), Error> {
    let data = value.get("data").unwrap_or(value);
    if value.get("error").is_some_and(|e| !e.is_null())
        || value["ok"] == false
        || data == false
        || data["ok"] == false
        || data.get("error").is_some_and(|e| !e.is_null())
    {
        return Err(Error::Decode("service rejected the operation".into()));
    }
    Ok(())
}

fn project(op: &OpenCodeOperation, value: Value) -> Result<Value, Error> {
    use OpenCodeOperation::*;
    check_response(&value)?;
    let data = value.get("data").unwrap_or(&value);
    let list = match op {
        ConfigSources { .. } => return display_list(data, |v| fields(v, &["type", "path"])),
        Credentials {} => display_list(data, |v| {
            fields(v, &["id", "integrationID", "label", "active"])
        })?,
        Integrations { .. } => display_list(data, |v| {
            let mut item = fields(v, &["id", "name"]);
            item["connections"] = display_list(&v["connections"], |c| {
                fields(c, &["id", "name", "type", "label"])
            })
            .unwrap_or_else(|_| json!([]));
            item
        })?,
        Plugins { .. } => display_list(data, |v| {
            let mut item = fields(v, &["id"]);
            item["source"] = fields(&v["source"], &["type"]);
            item["state"] = fields(&v["state"], &["status"]);
            item
        })?,
        McpList { .. } => display_list(data, |v| {
            let mut item = fields(v, &["name"]);
            item["status"] = fields(&v["status"], &["status"]);
            item
        })?,
        // The UI only needs success for these operations. Never retain echoed
        // tokens, plugin settings, environment variables or MCP command lines.
        DeleteCredential { .. }
        | ActivateCredential { .. }
        | McpConnect { .. }
        | McpDisconnect { .. }
        | McpAdd { .. }
        | McpRemove { .. }
        | UpdatePlugins { .. }
        | Reload {}
        | DeleteWorktree { .. }
        | RefreshWorktrees { .. }
        | KillShell { .. } => return Ok(json!({"ok":true})),
        StartShell { .. } | Import { .. } => {
            let id = data["id"]
                .as_str()
                .filter(|id| yylva_core::valid_resource_id(id))
                .ok_or_else(|| Error::Decode("missing result ID".into()))?;
            return Ok(json!({"data":{"id":id}}));
        }
        Shell { .. } => fields(data, &["id", "status"]),
        ShellOutput { .. } => fields(data, &["output", "cursor"]),
        CreateWorktree { .. } => {
            return Ok(fields(
                data,
                &["id", "name", "directory", "branch", "projectID"],
            ));
        }
        FindFiles { .. }
        | Stats {}
        | Location { .. }
        | Worktrees { .. }
        | Vcs { .. }
        | VcsStatus { .. } => return Ok(value),
    };
    Ok(json!({"data":list}))
}

impl OpenCodeClient {
    pub async fn session_action(&self, id: &str, action: &SessionAction) -> Result<Value, Error> {
        let (method, path, body) = session_call(id, action)?;
        if let SessionAction::RemoveWildcard { permissions } = action {
            // The migration RPC may only remove the historical wildcard grant.
            // Never install a caller-supplied set of new permissions.
            let session = self.session(id).await?;
            check_response(&session)?;
            let old = &session.get("data").unwrap_or(&session)["permissions"];
            let mut rules: Vec<PermissionRule> =
                serde_json::from_value(old.clone()).map_err(|_| Error::InvalidRequest)?;
            rules.retain(|rule| {
                !(rule.action == "*" && rule.resource == "*" && rule.effect == "allow")
            });
            if &rules != permissions {
                return Err(Error::InvalidRequest);
            }
        }
        let value = self.request_json(method, &path, body).await?;
        if !action.is_read() {
            check_response(&value)?;
        }
        Ok(value)
    }

    pub async fn operation(&self, op: &OpenCodeOperation) -> Result<Value, Error> {
        let (method, path, body) = operation_call(op)?;
        project(op, self.request_json(method, &path, body).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_RESPONSE, bounded_bytes};

    #[test]
    fn exact_v10_requests_match_the_independent_wire_inventory() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v10.json"))
                .unwrap();
        let compare = |case: &Value, (method, path, body): Call| {
            assert_eq!(method.as_str(), case["method"].as_str().unwrap(), "{case}");
            assert_eq!(path, case["path"], "{case}");
            assert_eq!(json!(body), case["body"], "{case}");
        };
        for case in cases["sessionActions"].as_array().unwrap() {
            let mut input = case["args"].clone();
            input["action"] = case["action"].clone();
            compare(
                case,
                session_call("s1", &serde_json::from_value(input).unwrap()).unwrap(),
            );
        }
        for case in cases["operations"].as_array().unwrap() {
            compare(
                case,
                operation_call(&serde_json::from_value(case["operation"].clone()).unwrap())
                    .unwrap(),
            );
        }
    }

    #[test]
    fn configuration_and_credentials_expose_only_display_fields() {
        use OpenCodeOperation::*;
        let raw = json!({"data":[{"id":"id","label":"A","active":true,"integrationID":"i",
            "token":"private","password":"private","config":{"token":"private"},"name":"x",
            "connections":[{"id":"x","label":"y","password":"private"}],
            "state":{"status":"ok","config":"private"},"source":{"type":"local","env":"private"},
            "status":{"status":"up","credential":"private"}}],"headers":{"secret":"private"}});
        assert_eq!(
            project(&Credentials {}, raw.clone()).unwrap(),
            json!({"data":[{"id":"id","label":"A","active":true,"integrationID":"i"}]})
        );
        for operation in [
            Integrations {
                directory: "".into(),
            },
            Plugins {
                directory: "".into(),
            },
            McpList {
                directory: "".into(),
            },
        ] {
            let projected = project(&operation, raw.clone()).unwrap();
            assert!(!projected.to_string().contains("private"));
            assert!(
                projected["data"][0]
                    .as_object()
                    .is_some_and(|o| !o.is_empty())
            );
        }
        let config = ConfigSources {
            directory: "".into(),
        };
        assert_eq!(
            project(
                &config,
                json!([{"path":"file","type":"local","env":"private","token":"private"}])
            )
            .unwrap(),
            json!([{"path":"file","type":"local"}])
        );
        assert_eq!(
            project(
                &Credentials {},
                json!({"data":[{"label":{"secret":"private"}}]})
            )
            .unwrap(),
            json!({"data":[{}]})
        );
        assert!(project(&config, json!({"data":["wrong"]})).is_err());
    }

    #[test]
    fn successful_empty_mutations_never_mask_negative_acknowledgements() {
        use OpenCodeOperation::*;
        for bad in [
            json!(false),
            json!({"ok":false}),
            json!({"data":{"ok":false}}),
            json!({"data":false}),
            json!({"error":"private"}),
        ] {
            assert!(project(&Reload {}, bad).is_err());
        }
        assert_eq!(
            project(&Reload {}, Value::Null).unwrap(),
            json!({"ok":true})
        );
        assert_eq!(
            project(&Reload {}, json!({"token":"private"})).unwrap(),
            json!({"ok":true})
        );
        let shell = StartShell {
            directory: "/src".into(),
            command: "date".into(),
        };
        assert!(project(&shell, Value::Null).is_err());
        assert!(project(&shell, json!({"data":{"id":".."}})).is_err());
        assert_eq!(
            project(&shell, json!({"data":{"id":"sh","env":"private"}})).unwrap(),
            json!({"data":{"id":"sh"}})
        );
    }

    #[tokio::test]
    async fn bound_decoded_bytes_independently_of_content_length_and_redact_errors() {
        let response = |status: u16, body: Vec<u8>| {
            reqwest::Response::from(
                axum::http::Response::builder()
                    .status(status)
                    .body(body)
                    .unwrap(),
            )
        };
        assert!(matches!(
            bounded_bytes(response(200, vec![42; MAX_RESPONSE + 1])).await,
            Err(Error::TooLarge)
        ));
        assert_eq!(
            bounded_bytes(response(200, vec![0; MAX_RESPONSE]))
                .await
                .unwrap()
                .len(),
            MAX_RESPONSE
        );
        let err = bounded_bytes(response(500, b"hidden response".to_vec()))
            .await
            .unwrap_err();
        assert!(!err.to_string().contains("hidden"));
        assert!(bounded_bytes(response(302, Vec::new())).await.is_err());
    }

    #[tokio::test]
    async fn invalid_ids_queries_and_fractional_urls_stop_before_network_io() {
        for url in [
            "https://example.invalid/?access=secret",
            "http://localhost:9000/#fragment",
            "https://name:secret@example.invalid",
        ] {
            assert!(OpenCodeClient::new(url, "fixture").is_err());
        }
        let local = OpenCodeClient::new("http://127.0.0.1:1", "fixture").unwrap();
        for bad in ["..", "%2f", "aa/bb", ""] {
            assert!(matches!(
                local.continue_session(bad, "test", &[]).await,
                Err(Error::InvalidRequest)
            ));
            assert!(matches!(
                local.session_messages(bad, 5, "asc").await,
                Err(Error::InvalidRequest)
            ));
            assert!(matches!(
                local.event_stream(&[bad.into()]).await,
                Err(Error::InvalidRequest)
            ));
            assert!(
                session_call(
                    "x",
                    &SessionAction::Form {
                        form_id: bad.into()
                    }
                )
                .is_err()
            );
        }
    }
}
