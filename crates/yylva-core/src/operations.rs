//! Closed command vocabulary shared by the daemon and the execution adapters.
//! The wire carries no upstream path, HTTP method, headers or authentication.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Resource identifiers are single opaque URL segments, never subpaths.
pub fn valid_resource_id(id: &str) -> bool {
    (1..=256).contains(&id.len())
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelRef {
    #[serde(rename = "providerID")]
    pub provider_id: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PermissionRule {
    pub action: String,
    pub resource: String,
    pub effect: String,
}

impl PermissionRule {
    pub fn new(action: &str, resource: &str, effect: &str) -> Self {
        Self {
            action: action.to_owned(),
            resource: resource.to_owned(),
            effect: effect.to_owned(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionDecision {
    Once,
    Reject,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SessionAction {
    Get {},
    Diff {},
    Rename {
        title: String,
    },
    Delete {},
    Fork {},
    Interrupt {},
    Compact {},
    Archive {
        archived: bool,
    },
    Command {
        name: String,
        text: String,
    },
    Agent {
        agent: String,
    },
    Model {
        model: ModelRef,
    },
    Skill {
        id: String,
    },
    #[serde(rename = "permissions.get")]
    Permissions {},
    #[serde(rename = "permissions.update")]
    RemoveWildcard {
        permissions: Vec<PermissionRule>,
    },
    #[serde(rename = "permissions.reply")]
    Reply {
        permission_id: String,
        decision: PermissionDecision,
    },
    #[serde(rename = "forms.get")]
    Forms {},
    #[serde(rename = "form.get")]
    Form {
        form_id: String,
    },
    #[serde(rename = "form.reply")]
    FormReply {
        form_id: String,
        answer: Map<String, Value>,
    },
    #[serde(rename = "form.cancel")]
    FormCancel {
        form_id: String,
        #[serde(default)]
        message: String,
    },
    Export {},
    #[serde(rename = "context.usage")]
    ContextUsage {},
    #[serde(rename = "revert.stage")]
    StageRevert {
        #[serde(rename = "messageID")]
        message_id: String,
    },
    #[serde(rename = "revert.commit")]
    CommitRevert {},
    #[serde(rename = "revert.clear")]
    ClearRevert {},
}

impl SessionAction {
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::Get {}
                | Self::Diff {}
                | Self::Permissions {}
                | Self::Forms {}
                | Self::Form { .. }
                | Self::Export {}
                | Self::ContextUsage {}
        )
    }

    pub fn allowed_in_plan(&self) -> bool {
        self.is_read()
            || matches!(
                self,
                Self::Interrupt {}
                    | Self::Rename { .. }
                    | Self::Archive { .. }
                    | Self::Delete {}
                    | Self::Reply {
                        decision: PermissionDecision::Reject,
                        ..
                    }
            )
    }

    pub fn valid(&self) -> bool {
        match self {
            Self::Reply { permission_id, .. } => valid_resource_id(permission_id),
            Self::Form { form_id }
            | Self::FormReply { form_id, .. }
            | Self::FormCancel { form_id, .. } => valid_resource_id(form_id),
            Self::StageRevert { message_id } => valid_resource_id(message_id),
            Self::Command { name, .. } => label(name),
            Self::Agent { agent } => label(agent),
            Self::Skill { id } => label(id),
            Self::Model { model } => {
                label(&model.provider_id)
                    && label(&model.id)
                    && model.variant.as_deref().is_none_or(label)
            }
            Self::Rename { title } => !title.trim().is_empty() && title.len() <= 4096,
            Self::RemoveWildcard { permissions } => permissions.iter().all(|rule| {
                matches!(rule.effect.as_str(), "ask" | "deny" | "allow")
                    && !(rule.action == "*" && rule.resource == "*" && rule.effect == "allow")
            }),
            _ => true,
        }
    }
}

fn label(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenCodeRequest {
    pub device_id: String,
    pub request_id: String,
    pub operation: OpenCodeOperation,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum OpenCodeOperation {
    #[serde(rename = "files.find")]
    FindFiles {
        directory: String,
        query: String,
        limit: u32,
    },
    #[serde(rename = "session.import")]
    Import {
        info: Map<String, Value>,
        messages: Vec<Map<String, Value>>,
    },
    #[serde(rename = "session.stats")]
    Stats {},
    #[serde(rename = "integrations.list")]
    Integrations { directory: String },
    #[serde(rename = "credentials.list")]
    Credentials {},
    #[serde(rename = "credentials.delete")]
    DeleteCredential { credential_id: String },
    #[serde(rename = "credentials.activate")]
    ActivateCredential { credential_id: String },
    #[serde(rename = "mcp.list")]
    McpList { directory: String },
    #[serde(rename = "mcp.connect")]
    McpConnect { name: String, directory: String },
    #[serde(rename = "mcp.disconnect")]
    McpDisconnect { name: String, directory: String },
    #[serde(rename = "mcp.add")]
    McpAdd {
        name: String,
        directory: String,
        command: Vec<String>,
    },
    #[serde(rename = "mcp.remove")]
    McpRemove { name: String, directory: String },
    #[serde(rename = "plugins.list")]
    Plugins { directory: String },
    #[serde(rename = "plugins.update")]
    UpdatePlugins {
        directory: String,
        targets: Vec<String>,
    },
    #[serde(rename = "config.sources")]
    ConfigSources { directory: String },
    #[serde(rename = "location.get")]
    Location { directory: String },
    #[serde(rename = "location.reload")]
    Reload {},
    #[serde(rename = "worktrees.list")]
    Worktrees {
        #[serde(rename = "projectID")]
        project_id: String,
    },
    #[serde(rename = "worktrees.create")]
    CreateWorktree {
        #[serde(rename = "projectID")]
        project_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    #[serde(rename = "worktrees.delete")]
    DeleteWorktree {
        #[serde(rename = "projectID")]
        project_id: String,
        directory: String,
    },
    #[serde(rename = "worktrees.refresh")]
    RefreshWorktrees {
        #[serde(rename = "projectID")]
        project_id: String,
    },
    #[serde(rename = "vcs.info")]
    Vcs { directory: String },
    #[serde(rename = "vcs.status")]
    VcsStatus { directory: String },
    #[serde(rename = "shell.start")]
    StartShell { directory: String, command: String },
    #[serde(rename = "shell.get")]
    Shell { directory: String, shell_id: String },
    #[serde(rename = "shell.output")]
    ShellOutput {
        directory: String,
        shell_id: String,
        cursor: u64,
    },
    #[serde(rename = "shell.kill")]
    KillShell { directory: String, shell_id: String },
}

impl OpenCodeOperation {
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::FindFiles { .. }
                | Self::Stats {}
                | Self::Integrations { .. }
                | Self::Credentials {}
                | Self::McpList { .. }
                | Self::Plugins { .. }
                | Self::ConfigSources { .. }
                | Self::Location { .. }
                | Self::Worktrees { .. }
                | Self::Vcs { .. }
                | Self::VcsStatus { .. }
                | Self::Shell { .. }
                | Self::ShellOutput { .. }
        )
    }

    pub fn valid(&self) -> bool {
        use OpenCodeOperation::*;
        let path = |value: &str| value.len() <= 4096 && !value.contains('\0');
        let absolute = |value: &str| path(value) && value.starts_with('/');
        match self {
            FindFiles {
                directory,
                query,
                limit,
            } => path(directory) && path(query) && (1..=500).contains(limit),
            Integrations { directory }
            | McpList { directory }
            | Plugins { directory }
            | ConfigSources { directory }
            | Location { directory }
            | Vcs { directory }
            | VcsStatus { directory } => path(directory),
            DeleteCredential { credential_id } | ActivateCredential { credential_id } => {
                valid_resource_id(credential_id)
            }
            McpConnect { name, directory }
            | McpDisconnect { name, directory }
            | McpRemove { name, directory } => valid_resource_id(name) && path(directory),
            McpAdd {
                name,
                directory,
                command,
            } => {
                valid_resource_id(name)
                    && path(directory)
                    && (1..=256).contains(&command.len())
                    && label(&command[0])
                    && command.iter().all(|arg| !arg.contains('\0'))
            }
            UpdatePlugins { directory, targets } => {
                path(directory)
                    && (1..=128).contains(&targets.len())
                    && targets.iter().all(|target| label(target))
            }
            Worktrees { project_id } | RefreshWorktrees { project_id } => {
                valid_resource_id(project_id)
            }
            CreateWorktree { project_id, name } => {
                valid_resource_id(project_id) && name.as_deref().is_none_or(valid_resource_id)
            }
            DeleteWorktree {
                project_id,
                directory,
            } => valid_resource_id(project_id) && absolute(directory) && directory != "/",
            StartShell { directory, command } => {
                absolute(directory)
                    && !command.trim().is_empty()
                    && command.len() <= 128 * 1024
                    && !command.contains('\0')
            }
            Shell {
                directory,
                shell_id,
            }
            | ShellOutput {
                directory,
                shell_id,
                ..
            }
            | KillShell {
                directory,
                shell_id,
            } => absolute(directory) && valid_resource_id(shell_id),
            Import { info, .. } => !info.is_empty(),
            Stats {} | Credentials {} | Reload {} => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn v10_rejects_transport_fields_and_classifies_every_operation() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v10.json"))
                .unwrap();
        assert_eq!(cases["protocol"], 10);
        let mut count = 0;
        for case in cases["operations"].as_array().unwrap() {
            let mut input =
                json!({"deviceId":"device","requestId":"op-1","operation":case["operation"]});
            let cmd: OpenCodeRequest = serde_json::from_value(input.clone()).unwrap();
            assert!(cmd.operation.valid());
            assert_eq!(cmd.operation.is_read(), case["method"] == "GET");
            assert_eq!(json!(cmd), input);
            input["operation"]["path"] = json!("/anything");
            assert!(serde_json::from_value::<OpenCodeRequest>(input).is_err());
            count += 1;
        }
        assert_eq!(count, 27);
        for case in cases["sessionActions"].as_array().unwrap() {
            let mut input = case["args"].clone();
            input["action"] = case["action"].clone();
            let action: SessionAction = serde_json::from_value(input.clone()).unwrap();
            assert!(action.valid());
            assert_eq!(action.is_read(), case["method"] == "GET");
            assert_eq!(json!(action), input);
            input["method"] = json!("POST");
            assert!(serde_json::from_value::<SessionAction>(input).is_err());
            count += 1;
        }
        assert_eq!(count, 51);
    }

    #[test]
    fn resource_ids_and_permission_decisions_are_closed() {
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a?b",
            "id%2Fchild",
            "id#next",
            " space",
        ] {
            assert!(!valid_resource_id(bad));
            assert!(
                !SessionAction::Form {
                    form_id: bad.into()
                }
                .valid()
            );
            assert!(
                !OpenCodeOperation::ActivateCredential {
                    credential_id: bad.into()
                }
                .valid()
            );
        }
        assert!(!valid_resource_id(&"x".repeat(257)));
        assert!(valid_resource_id("a-1._~"));
        assert!(
            serde_json::from_value::<SessionAction>(
                json!({"action":"permissions.reply","permissionId":"p","decision":"always"})
            )
            .is_err()
        );
        let reply = |decision| SessionAction::Reply {
            permission_id: "p".into(),
            decision,
        };
        assert!(!reply(PermissionDecision::Once).allowed_in_plan());
        assert!(reply(PermissionDecision::Reject).allowed_in_plan());
        assert!(
            !SessionAction::RemoveWildcard {
                permissions: vec![PermissionRule::new("*", "*", "allow")]
            }
            .valid()
        );
    }

    #[test]
    fn unsafe_or_incomplete_arguments_do_not_reach_a_backend() {
        for op in [
            json!({"kind":"mcp.add","name":"m","directory":"/src","command":[]}),
            json!({"kind":"worktrees.create","projectID":"p","name":"../out"}),
            json!({"kind":"plugins.update","targets":[],"directory":"/src"}),
            json!({"kind":"files.find","directory":"/src","query":"x","limit":501}),
            json!({"kind":"shell.start","directory":"relative","command":"date"}),
            json!({"kind":"shell.start","directory":"/src","command":"  "}),
            json!({"kind":"worktrees.delete","projectID":"p","directory":"/"}),
            json!({"kind":"credentials.delete","credentialId":".."}),
            json!({"kind":"config.sources","directory":"\0"}),
        ] {
            assert!(
                !serde_json::from_value::<OpenCodeOperation>(op)
                    .unwrap()
                    .valid()
            );
        }
        for op in [
            json!({"kind":"session.stats","query":"anything"}),
            json!({"kind":"external.request","method":"POST","path":"anything"}),
            json!({"kind":"worktrees.delete","projectID":"p","directory":"/src","force":true}),
            json!({"kind":"session.import","info":{},"messages":["malformed"]}),
        ] {
            assert!(serde_json::from_value::<OpenCodeOperation>(op).is_err());
        }
    }
}
